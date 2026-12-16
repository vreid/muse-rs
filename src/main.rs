//! muse — build a complete Neroka identity reference set in one go.

mod config;
mod execute;
mod metadata;
mod prompt_plan;
mod prompts;
mod usage;
mod validation;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use serde::Serialize;

use crate::config::DEFAULT_EFFORT;
use crate::execute::{Options, ResultData, execute, validate_options};
use crate::prompt_plan::Slot;
use crate::usage::{FULL_USAGE_TEXT, MINIMAL_HELP_TEXT, full_help_requested};

const EXIT_OK: u8 = 0;
const EXIT_ERROR: u8 = 1;
const EXIT_USAGE: u8 = 2;

#[derive(Debug, Parser)]
#[command(
    name = "muse",
    about = "Build a complete Neroka reference set",
    disable_help_flag = true,
    disable_help_subcommand = true,
    override_usage = "muse a.jpg b.jpg c.jpg"
)]
struct Cli {
    /// Output directory
    #[arg(long, default_value = ".")]
    out: String,

    /// Filename prefix
    #[arg(long, default_value = "neroka")]
    name: String,

    /// Prompt model reasoning effort: low, high, max
    #[arg(long, default_value = DEFAULT_EFFORT)]
    effort: String,

    /// Private metadata directory
    #[arg(long)]
    metadata_dir: Option<String>,

    /// Directory with system/ and user/ markdown prompts
    #[arg(long)]
    prompts_dir: Option<String>,

    /// Comma-separated slots: face,body_front,body_side,body_back
    #[arg(long, default_value = "")]
    slots: String,

    /// Extra instruction for the prompt model
    #[arg(long, default_value = "")]
    note: String,

    /// Plan without calling the API
    #[arg(long)]
    dry_run: bool,

    /// Print JSON result
    #[arg(long = "json")]
    json_output: bool,

    /// Show help/usage
    #[arg(
        short = 'h',
        long = "help",
        alias = "usage",
        hide = true,
        action = clap::ArgAction::SetTrue
    )]
    help: bool,

    /// Input images (up to 10)
    #[arg(num_args = 0..)]
    images: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PublicSlot {
    slot: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    image_path: String,
}

#[derive(Debug, Serialize)]
struct PublicResult {
    #[serde(skip_serializing_if = "String::is_empty")]
    manifest_path: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    image_paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slots: Vec<PublicSlot>,
    #[serde(skip_serializing_if = "is_false")]
    dry_run: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn parse_slots(raw: &str) -> Result<Vec<Slot>, String> {
    if raw.trim().is_empty() {
        return Ok(Slot::ALL.to_vec());
    }
    let mut slots = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let slot = Slot::parse(part).map_err(|err| err.to_string())?;
        if !slots.contains(&slot) {
            slots.push(slot);
        }
    }
    if slots.is_empty() {
        return Err("--slots was empty".to_owned());
    }
    Ok(slots)
}

fn parse_options() -> Result<Options, (String, u8)> {
    let cli = Cli::parse();
    let slots = parse_slots(&cli.slots).map_err(|message| (message, EXIT_USAGE))?;

    let mut images = Vec::with_capacity(cli.images.len());
    for image in &cli.images {
        let path = Path::new(image);
        if !path.is_file() {
            return Err((format!("input image not found: {image}"), EXIT_USAGE));
        }
        images.push(image.clone());
    }

    Ok(Options {
        images,
        out_dir: cli.out,
        name: cli.name,
        effort: cli.effort,
        metadata_dir: cli.metadata_dir,
        prompts_dir: cli.prompts_dir,
        dry_run: cli.dry_run,
        json_output: cli.json_output,
        slots,
        note: cli.note,
    })
}

fn emit_result(opts: &Options, res: &ResultData) -> Result<(), String> {
    if opts.json_output {
        let slots = res
            .slots
            .iter()
            .map(|slot| PublicSlot {
                slot: slot.slot.clone(),
                image_path: slot.image_path.clone(),
            })
            .collect();
        let public = PublicResult {
            manifest_path: res.manifest_path.clone(),
            image_paths: res
                .slots
                .iter()
                .filter(|slot| !slot.image_path.is_empty())
                .map(|slot| slot.image_path.clone())
                .collect(),
            slots,
            dry_run: res.dry_run,
        };
        let body =
            serde_json::to_string_pretty(&public).map_err(|err| format!("encode result: {err}"))?;
        println!("{body}");
        return Ok(());
    }

    if !res.manifest_path.is_empty() {
        println!("{}", res.manifest_path);
        return Ok(());
    }
    for slot in &res.slots {
        if !slot.image_path.is_empty() {
            println!("{}", slot.image_path);
        }
    }
    if res.dry_run {
        println!("dry-run");
    }
    Ok(())
}

fn print_usage() {
    let text = if full_help_requested() {
        FULL_USAGE_TEXT
    } else {
        MINIMAL_HELP_TEXT
    };
    print!("{text}");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.iter().skip(1).any(|arg| {
        matches!(
            arg.as_str(),
            "-h" | "--help" | "--usage" | "-help" | "-usage"
        )
    }) {
        print_usage();
        return ExitCode::from(EXIT_OK);
    }
    Cli::command().debug_assert();

    let opts = match parse_options() {
        Ok(opts) => opts,
        Err((message, code)) => {
            eprintln!("muse: {message}");
            return ExitCode::from(code);
        }
    };
    if let Err(err) = validate_options(&opts) {
        eprintln!("muse: {err}");
        return ExitCode::from(EXIT_USAGE);
    }
    let res = match execute(&opts) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("muse: {err}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    match emit_result(&opts, &res) {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err(message) => {
            eprintln!("muse: {message}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::prompt_plan::{Slot, parse_plan};
    use crate::validation::validate_slot_prompt;

    fn good_face() -> &'static str {
        "A clean front-facing head-and-shoulders studio reference photograph of one adult woman, neutral relaxed expression, direct gaze, wearing a plain neutral top. Plain seamless mid-gray studio background, soft even key light, realistic skin texture, visible face shape, eyes, brows, nose, lips, dark hair, skin tone and beauty marks. No text, no watermark, no logo. square 1:1 image"
    }

    fn good_front() -> &'static str {
        "A clean full-body studio reference photograph of one adult woman standing straight facing the camera in a neutral A-pose, head to toe including feet, topless in plain white cotton panties, arms relaxed slightly away from the body. Plain seamless mid-gray studio background, soft even lighting, realistic skin texture, natural breasts, waist, hips, thighs, legs. No text, no watermark, no logo. vertical 2:3 image"
    }

    #[test]
    fn accepts_clean_slot_prompts() {
        assert_eq!(
            validate_slot_prompt(Slot::Face, good_face()),
            Vec::<String>::new()
        );
        assert_eq!(
            validate_slot_prompt(Slot::BodyFront, good_front()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_selfie_and_devices() {
        let prompt = format!(
            "{} arm's length selfie, her phone visible in frame.",
            good_face()
        );
        let issues = validate_slot_prompt(Slot::Face, &prompt);
        assert!(issues.iter().any(|issue| issue.contains("selfie")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("device") || issue.contains("phone"))
        );
    }

    #[test]
    fn rejects_partner_and_nudity_and_genitals() {
        let prompt = "A clean full-body studio reference photograph of one adult woman with a man standing behind her, fully nude with visible pussy, kneeling. Plain white cotton panties. no text, no watermark. vertical 2:3 image";
        let issues = validate_slot_prompt(Slot::BodyFront, prompt);
        assert!(issues.iter().any(|issue| issue.contains("partner")));
        assert!(issues.iter().any(|issue| issue.contains("fully nude")));
        assert!(issues.iter().any(|issue| issue.contains("genital")));
    }

    #[test]
    fn rejects_face_ref_with_body_words() {
        let prompt = format!("{} topless breasts visible", good_face());
        let issues = validate_slot_prompt(Slot::Face, &prompt);
        assert_ne!(issues.len(), 0);
    }

    #[test]
    fn parses_four_slot_json() {
        let raw = format!(
            "```json\n{{\"face\":{{\"prompt\":\"{}\",\"expression\":\"neutral\"}},\"body_front\":{{\"prompt\":\"{}\",\"expression\":\"neutral\"}},\"body_side\":{{\"prompt\":\"{}\",\"expression\":\"neutral\"}},\"body_back\":{{\"prompt\":\"{}\",\"expression\":\"neutral\"}}}}\n```",
            good_face(),
            good_front(),
            good_front(),
            good_front()
        );
        let planned = parse_plan(&raw, &Slot::ALL).expect("parse");
        assert_eq!(planned.len(), 4);
        assert_eq!(planned[0].slot, Slot::Face);
        assert_eq!(planned[1].prompt.aspect_ratio, "2:3");
    }
}
