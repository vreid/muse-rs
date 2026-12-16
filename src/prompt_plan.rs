//! Slots, prompt JSON parsing, retries, and reasoning traces for muse.

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::{CHAT_MODEL, PROMPT_TIMEOUT, load_api_key, nanogpt_base, post_json};
use crate::prompts::extract_json_object;
use crate::validation::{MAX_PROMPT_ATTEMPTS, prompt_correction_message, validate_slot_prompt};

pub(crate) const PROMPT_TEMPERATURE: f64 = 0.7;
pub(crate) const PROMPT_MAX_TOKENS: u32 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Slot {
    #[serde(rename = "face")]
    Face,
    #[serde(rename = "body_front")]
    BodyFront,
    #[serde(rename = "body_side")]
    BodySide,
    #[serde(rename = "body_back")]
    BodyBack,
}

impl Slot {
    pub(crate) const ALL: [Self; 4] = [Self::Face, Self::BodyFront, Self::BodySide, Self::BodyBack];

    pub(crate) fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "face" => Ok(Self::Face),
            "body_front" | "body-front" | "front" => Ok(Self::BodyFront),
            "body_side" | "body-side" | "side" | "body_profile" | "profile" => Ok(Self::BodySide),
            "body_back" | "body-back" | "back" => Ok(Self::BodyBack),
            other => {
                bail!("unknown slot {other:?} (allowed: face, body_front, body_side, body_back)")
            }
        }
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Face => "face",
            Self::BodyFront => "body_front",
            Self::BodySide => "body_side",
            Self::BodyBack => "body_back",
        }
    }

    pub(crate) const fn ratio(self) -> &'static str {
        match self {
            Self::Face => "1:1",
            Self::BodyFront | Self::BodySide | Self::BodyBack => "2:3",
        }
    }

    pub(crate) const fn orientation_phrase(self) -> &'static str {
        match self {
            Self::Face => "square 1:1 image",
            Self::BodyFront | Self::BodySide | Self::BodyBack => "vertical 2:3 image",
        }
    }

    pub(crate) fn file_stem(self, prefix: &str) -> String {
        match self {
            Self::Face => format!("{prefix}_face_ref_clean_v1"),
            Self::BodyFront => format!("{prefix}_body_ref_front_v1"),
            Self::BodySide => format!("{prefix}_body_ref_side_v1"),
            Self::BodyBack => format!("{prefix}_body_ref_back_v1"),
        }
    }

    pub(crate) const fn ref_id(self) -> &'static str {
        match self {
            Self::Face => "clean_v1",
            Self::BodyFront => "body_front",
            Self::BodySide => "body_side",
            Self::BodyBack => "body_back",
        }
    }

    pub(crate) const fn ref_description(self) -> &'static str {
        match self {
            Self::Face => {
                "Default identity face reference: clean front-facing head-and-shoulders reference, neutral expression, plain gray studio background, soft even light. Attach for any photo that should show the subject."
            }
            Self::BodyFront => {
                "Front full-body reference: standing straight facing camera, topless in plain white cotton panties, neutral A-pose, head to toe, plain gray studio background, soft even lighting. Use when the shot needs the full body, proportions, or torso/hip/leg shape: breasts, waist, hips, thighs, legs."
            }
            Self::BodySide => {
                "Three-quarter profile full-body reference: standing turned slightly toward camera, topless in plain white cotton panties, arms relaxed, head to toe, plain gray studio background, soft even lighting. Use for side-profile poses, silhouette, breasts in profile, waist-to-hip curve and leg shape."
            }
            Self::BodyBack => {
                "Rear full-body reference: standing facing away with head turned over shoulder, topless in plain white cotton panties, head to toe including legs and feet, plain gray studio background, soft even lighting. Use for back views, rear poses, spine/back/shoulder/glute and leg proportions."
            }
        }
    }

    pub(crate) const fn tags(self) -> &'static [&'static str] {
        match self {
            Self::Face => &["identity", "face", "default"],
            Self::BodyFront => &["identity", "body", "front"],
            Self::BodySide => &["identity", "body", "side"],
            Self::BodyBack => &["identity", "body", "back"],
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SlotPrompt {
    pub(crate) prompt: String,
    pub(crate) expression: String,
    pub(crate) aspect_ratio: String,
}

#[derive(Debug, Clone)]
pub(crate) struct PlannedSlot {
    pub(crate) slot: Slot,
    pub(crate) prompt: SlotPrompt,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PromptTrace {
    pub(crate) attempt: u8,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) reasoning: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) issues: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct PromptPlanResult {
    pub(crate) slots: Vec<PlannedSlot>,
    pub(crate) attempts: u8,
    pub(crate) reasoning: Vec<PromptTrace>,
    pub(crate) system_prompt: String,
    pub(crate) user_prompt: String,
}

#[derive(Debug, Serialize)]
struct ChatMessageOut<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessageOut<'a>>,
    temperature: f64,
    max_tokens: u32,
    reasoning_effort: Option<&'a str>,
}

#[derive(Debug, Deserialize)]
struct ChatMessageIn {
    #[serde(default)]
    content: String,
    #[serde(default)]
    reasoning: String,
    #[serde(default)]
    reasoning_content: String,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessageIn,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct SlotPlan {
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    expression: String,
}

#[derive(Debug, Deserialize, Default)]
struct RawPlan {
    #[serde(default)]
    face: Option<SlotPlan>,
    #[serde(default)]
    body_front: Option<SlotPlan>,
    #[serde(default)]
    body_side: Option<SlotPlan>,
    #[serde(default)]
    body_back: Option<SlotPlan>,
}

impl RawPlan {
    fn get(&self, slot: Slot) -> Option<&SlotPlan> {
        match slot {
            Slot::Face => self.face.as_ref(),
            Slot::BodyFront => self.body_front.as_ref(),
            Slot::BodySide => self.body_side.as_ref(),
            Slot::BodyBack => self.body_back.as_ref(),
        }
    }
}

pub(crate) fn plan_prompts(
    system_prompt: &str,
    user_prompt: &str,
    slots: &[Slot],
    effort: &str,
) -> Result<PromptPlanResult> {
    let key = load_api_key()?;
    let mut messages = vec![
        (system_prompt.to_owned(), "system"),
        (user_prompt.to_owned(), "user"),
    ];
    let mut traces = Vec::new();
    let mut last_err = None;

    for attempt in 1..=MAX_PROMPT_ATTEMPTS {
        let mut chat_messages = Vec::with_capacity(messages.len());
        for (content, role) in &messages {
            chat_messages.push(ChatMessageOut { role, content });
        }
        let request = ChatRequest {
            model: CHAT_MODEL,
            messages: chat_messages,
            temperature: PROMPT_TEMPERATURE,
            max_tokens: PROMPT_MAX_TOKENS,
            reasoning_effort: Some(effort),
        };

        let mut trace = PromptTrace {
            attempt,
            reasoning: String::new(),
            issues: Vec::new(),
        };

        let url = format!("{}/api/v1/chat/completions", nanogpt_base());
        let response: ChatResponse = match post_json(&url, &key, &request, PROMPT_TIMEOUT, true) {
            Ok(response) => response,
            Err(err) => {
                trace.issues.push(err.to_string());
                traces.push(trace);
                last_err = Some(err);
                continue;
            }
        };

        let Some(choice) = response.choices.into_iter().next() else {
            let err = anyhow!("prompt model returned no choices");
            trace.issues.push(err.to_string());
            traces.push(trace);
            last_err = Some(err);
            continue;
        };

        trace.reasoning = message_reasoning(&choice.message);
        let mut issues = Vec::new();
        match parse_plan(&choice.message.content, slots) {
            Ok(planned) => {
                for item in &planned {
                    for issue in validate_slot_prompt(item.slot, &item.prompt.prompt) {
                        issues.push(format!("{}: {issue}", item.slot.key()));
                    }
                }
                if issues.is_empty() {
                    traces.push(trace);
                    return Ok(PromptPlanResult {
                        slots: planned,
                        attempts: attempt,
                        reasoning: traces,
                        system_prompt: system_prompt.to_owned(),
                        user_prompt: user_prompt.to_owned(),
                    });
                }
            }
            Err(err) => issues.push(err.to_string()),
        }

        trace.issues.clone_from(&issues);
        traces.push(trace);
        last_err = Some(anyhow!(
            "prompt failed validation (attempt {attempt}/{MAX_PROMPT_ATTEMPTS}): {}",
            issues.join("; ")
        ));

        let mut correction = prompt_correction_message_for(&issues);
        correction.push_str("\nReturn only the JSON object.");
        messages.push((choice.message.content, "assistant"));
        messages.push((correction, "user"));
    }

    Err(last_err.unwrap_or_else(|| anyhow!("prompt model failed to produce usable prompts")))
}

fn prompt_correction_message_for(issues: &[String]) -> String {
    let slot_issues: Vec<(Slot, Vec<String>)> = Slot::ALL
        .iter()
        .filter_map(|slot| {
            let matching: Vec<String> = issues
                .iter()
                .filter_map(|issue| issue.strip_prefix(&format!("{}: ", slot.key())))
                .map(str::to_owned)
                .collect();
            if matching.is_empty() {
                None
            } else {
                Some((*slot, matching))
            }
        })
        .collect();
    if slot_issues.is_empty() {
        prompt_correction_message(&[(Slot::Face, issues.to_vec())])
    } else {
        prompt_correction_message(&slot_issues)
    }
}

fn message_reasoning(message: &ChatMessageIn) -> String {
    let reasoning = message.reasoning.trim();
    if !reasoning.is_empty() {
        return reasoning.to_owned();
    }
    message.reasoning_content.trim().to_owned()
}

pub(crate) fn parse_plan(raw: &str, slots: &[Slot]) -> Result<Vec<PlannedSlot>> {
    let json = extract_json_object(raw);
    let plan: RawPlan = serde_json::from_str(&json).context("parse prompt model JSON")?;
    let mut out = Vec::with_capacity(slots.len());
    for slot in slots {
        let entry = plan
            .get(*slot)
            .ok_or_else(|| anyhow!("missing slot {:?}", slot.key()))?;
        let prompt = entry.prompt.trim().to_owned();
        if prompt.is_empty() {
            bail!("slot {:?} has an empty prompt", slot.key());
        }
        let expression = if entry.expression.trim().is_empty() {
            "neutral".to_owned()
        } else {
            entry.expression.trim().to_owned()
        };
        out.push(PlannedSlot {
            slot: *slot,
            prompt: SlotPrompt {
                prompt,
                expression,
                aspect_ratio: slot.ratio().to_owned(),
            },
        });
    }
    Ok(out)
}
