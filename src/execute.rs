//! End-to-end muse execution: Kimi prompt plan, Seedream generation, manifest, sidecar metadata.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::{
    CHAT_MODEL, EXT_JPG, EXT_PNG, IMAGE_MODEL, IMAGE_TIMEOUT, MAX_INPUT_IMAGES, load_api_key,
    nanogpt_base, post_json,
};
use crate::metadata::write_metadata_file;
use crate::prompt_plan::{PlannedSlot, PromptPlanResult, PromptTrace, Slot, plan_prompts};
use crate::prompts::{load_prompt_set, render_system_prompt, render_user_prompt};

const FILE_MODE: u32 = 0o600;

#[derive(Debug, Clone)]
pub(crate) struct Options {
    pub(crate) images: Vec<String>,
    pub(crate) out_dir: String,
    pub(crate) name: String,
    pub(crate) effort: String,
    pub(crate) metadata_dir: Option<String>,
    pub(crate) prompts_dir: Option<String>,
    pub(crate) dry_run: bool,
    pub(crate) json_output: bool,
    pub(crate) slots: Vec<Slot>,
    pub(crate) note: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SlotResult {
    pub(crate) slot: String,
    pub(crate) prompt: String,
    pub(crate) expression: String,
    pub(crate) aspect_ratio: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) image_path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) request_id: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) cost_usd: f64,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ManifestRef {
    pub(crate) id: String,
    pub(crate) file: String,
    pub(crate) description: String,
    pub(crate) default: bool,
    pub(crate) tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Manifest {
    pub(crate) refs: Vec<ManifestRef>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ResultData {
    pub(crate) tool: &'static str,
    pub(crate) images: Vec<String>,
    pub(crate) note: String,
    pub(crate) slots: Vec<SlotResult>,
    pub(crate) manifest_path: String,
    pub(crate) prompt_model: String,
    pub(crate) image_model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) effort: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) dry_run: bool,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub(crate) prompt_attempts: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) prompt_reasoning: Vec<PromptTrace>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) system_prompt: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) user_prompt: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

#[derive(Debug, Serialize)]
struct ImageUrlPart {
    url: String,
}

#[derive(Debug, Serialize)]
struct ImageRequest {
    model: String,
    prompt: String,
    resolution: String,
    #[serde(skip_serializing_if = "is_false")]
    show_explicit_content: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    input_references: Vec<InputReference>,
}

#[derive(Debug, Serialize)]
struct InputReference {
    r#type: String,
    image_url: ImageUrlPart,
}

#[derive(Debug, Deserialize)]
struct ImageResponse {
    #[serde(default)]
    data: Vec<ImageDatum>,
    #[serde(default)]
    cost: f64,
    #[serde(rename = "requestId", default)]
    request_id: String,
}

#[derive(Debug, Deserialize)]
struct ImageDatum {
    #[serde(default)]
    b64_json: String,
}

pub(crate) fn validate_options(opts: &Options) -> Result<()> {
    if opts.images.is_empty() {
        bail!("at least one input image is required");
    }
    if opts.images.len() > MAX_INPUT_IMAGES {
        bail!(
            "too many input images: {} (Seedream accepts at most {MAX_INPUT_IMAGES})",
            opts.images.len()
        );
    }
    if opts.slots.is_empty() {
        bail!("at least one slot is required");
    }
    if !crate::config::valid_effort(&opts.effort) {
        bail!(
            "invalid --effort {:?} (allowed: low, high, max)",
            opts.effort
        );
    }
    Ok(())
}

pub(crate) fn execute(opts: &Options) -> Result<ResultData> {
    validate_options(opts)?;
    let prompts = load_prompt_set(opts.prompts_dir.as_deref())?;
    let system_prompt = render_system_prompt(&prompts);
    let user_prompt = render_user_prompt(&prompts, &opts.images, &opts.note);

    let plan = if opts.dry_run {
        dry_run_plan(&system_prompt, &user_prompt, &opts.slots)
    } else {
        plan_prompts(&system_prompt, &user_prompt, &opts.slots, &opts.effort)?
    };

    let mut result = ResultData {
        tool: "muse",
        images: opts.images.clone(),
        note: opts.note.trim().to_owned(),
        slots: Vec::new(),
        manifest_path: String::new(),
        prompt_model: CHAT_MODEL.to_owned(),
        image_model: IMAGE_MODEL.to_owned(),
        effort: opts.effort.clone(),
        dry_run: opts.dry_run,
        prompt_attempts: plan.attempts,
        prompt_reasoning: plan.reasoning.clone(),
        system_prompt: plan.system_prompt.clone(),
        user_prompt: plan.user_prompt.clone(),
    };

    let key = if opts.dry_run {
        String::new()
    } else {
        load_api_key()?
    };

    if !opts.dry_run {
        fs::create_dir_all(&opts.out_dir)
            .with_context(|| format!("create output dir {}", opts.out_dir))?;
    }

    let prefix = prefix_name(&opts.name);
    let mut slot_results = Vec::with_capacity(plan.slots.len());
    for planned in &plan.slots {
        let mut item = SlotResult {
            slot: planned.slot.key().to_owned(),
            prompt: planned.prompt.prompt.clone(),
            expression: planned.prompt.expression.clone(),
            aspect_ratio: planned.prompt.aspect_ratio.clone(),
            image_path: String::new(),
            request_id: String::new(),
            cost_usd: 0.0,
        };
        if !opts.dry_run {
            generate_slot(opts, &key, planned, &prefix, &mut item)?;
        }
        slot_results.push(item);
    }

    let manifest = build_manifest(&prefix, opts, &slot_results);
    let manifest_path = if opts.dry_run {
        String::new()
    } else {
        write_manifest(&opts.out_dir, &manifest)?
    };

    result.slots = slot_results;
    result.manifest_path = manifest_path;

    let base = metadata_base(&prefix);
    write_metadata_file(opts.metadata_dir.as_deref(), &base, &result)?;
    Ok(result)
}

fn dry_run_plan(system_prompt: &str, user_prompt: &str, slots: &[Slot]) -> PromptPlanResult {
    let mut planned = Vec::with_capacity(slots.len());
    for slot in slots {
        planned.push(PlannedSlot {
            slot: *slot,
            prompt: crate::prompt_plan::SlotPrompt {
                prompt: format!("dry-run {}", slot.key()),
                expression: "neutral".to_owned(),
                aspect_ratio: slot.ratio().to_owned(),
            },
        });
    }
    PromptPlanResult {
        slots: planned,
        attempts: 0,
        reasoning: Vec::new(),
        system_prompt: system_prompt.to_owned(),
        user_prompt: user_prompt.to_owned(),
    }
}

fn prefix_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "neroka".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn metadata_base(prefix: &str) -> String {
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    format!("muse-{stamp}-{prefix}")
}

fn generate_slot(
    opts: &Options,
    key: &str,
    planned: &PlannedSlot,
    prefix: &str,
    item: &mut SlotResult,
) -> Result<()> {
    let references = opts
        .images
        .iter()
        .map(|path| image_data_url(path))
        .collect::<Result<Vec<_>>>()?;

    let prompt = format!(
        "{} {}",
        planned.prompt.prompt.trim(),
        planned.slot.orientation_phrase()
    );
    let payload = ImageRequest {
        model: IMAGE_MODEL.to_owned(),
        prompt,
        resolution: planned.slot.ratio().to_owned(),
        show_explicit_content: true,
        input_references: references
            .into_iter()
            .map(|url| InputReference {
                r#type: "image_url".to_owned(),
                image_url: ImageUrlPart { url },
            })
            .collect(),
    };

    let url = format!("{}/api/v1/images", nanogpt_base());
    let response: ImageResponse = post_json(&url, key, &payload, IMAGE_TIMEOUT, false)?;
    let datum = response
        .data
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("image API returned no images for {}", planned.slot.key()))?;
    let raw = BASE64
        .decode(&datum.b64_json)
        .with_context(|| format!("decode image for {}", planned.slot.key()))?;
    if raw.is_empty() {
        bail!("image API returned empty bytes for {}", planned.slot.key());
    }

    fs::create_dir_all(&opts.out_dir)
        .with_context(|| format!("create output dir {}", opts.out_dir))?;
    let stem = planned.slot.file_stem(prefix);
    let path = Path::new(&opts.out_dir).join(format!("{stem}{}", ext_for_bytes(&raw)));
    fs::write(&path, &raw).with_context(|| format!("write image {}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(FILE_MODE))
        .with_context(|| format!("secure image {}", path.display()))?;

    item.image_path = path.display().to_string();
    item.request_id = response.request_id;
    item.cost_usd = response.cost;
    Ok(())
}

fn build_manifest(_prefix: &str, opts: &Options, slots: &[SlotResult]) -> Manifest {
    let refs = slots
        .iter()
        .filter_map(|item| {
            let slot = Slot::parse(&item.slot).ok()?;
            let file = if item.image_path.is_empty() {
                String::new()
            } else {
                Path::new(&item.image_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_owned()
            };
            Some(ManifestRef {
                id: slot.ref_id().to_owned(),
                file,
                description: slot.ref_description().to_owned(),
                default: matches!(slot, Slot::Face),
                tags: slot.tags().iter().map(|tag| (*tag).to_owned()).collect(),
            })
        })
        .collect();
    let _ = opts;
    Manifest { refs }
}

fn write_manifest(out_dir: &str, manifest: &Manifest) -> Result<String> {
    let path = Path::new(out_dir).join("manifest.json");
    let body = serde_json::to_vec_pretty(manifest).context("encode manifest")?;
    fs::write(&path, &body).with_context(|| format!("write manifest {}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(FILE_MODE))
        .with_context(|| format!("secure manifest {}", path.display()))?;
    Ok(path.display().to_string())
}

fn image_data_url(path: &str) -> Result<String> {
    let data = fs::read(path).with_context(|| format!("read image {path}"))?;
    if data.is_empty() {
        bail!("empty image {path}");
    }
    let mime = detect_mime(&data);
    Ok(format!("data:{mime};base64,{}", BASE64.encode(&data)))
}

fn detect_mime(data: &[u8]) -> &'static str {
    if data.len() > 8 && data.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if data.len() > 3 && data[0] == 0xFF && data[1] == 0xD8 {
        "image/jpeg"
    } else if data.len() > 12 && &data[8..12] == b"WEBP" {
        "image/webp"
    } else if data.len() > 6 && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        "image/gif"
    } else {
        "application/octet-stream"
    }
}

fn ext_for_bytes(bytes: &[u8]) -> &'static str {
    switch_ext(bytes)
}

const fn switch_ext(bytes: &[u8]) -> &'static str {
    if bytes.len() > 3
        && bytes[0] == 0x89
        && bytes[1] == b'P'
        && bytes[2] == b'N'
        && bytes[3] == b'G'
    {
        EXT_PNG
    } else if bytes.len() > 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        EXT_JPG
    } else if bytes.len() > 11
        && bytes[8] == b'W'
        && bytes[9] == b'E'
        && bytes[10] == b'B'
        && bytes[11] == b'P'
    {
        ".webp"
    } else {
        EXT_PNG
    }
}
