//! Prompt validation, slot specifications, and retry guidance for muse.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use crate::prompt_plan::Slot;

pub(crate) const MAX_PROMPT_ATTEMPTS: u8 = 3;
pub(crate) const MIN_PROMPT_CHARS: usize = 80;

static SELFIE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bselfie\b").unwrap());
static DEVICE_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:phone|smartphone|iphone|dslr|camcorder|tripod)\b").unwrap()
});
static VISIBLE_CAMERA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:holds?|holding|held|visible|shown|in\s+frame|in\s+her\s+hands?)\b[^.]{0,40}\bcamera\b|\bcamera\b[^.]{0,40}\b(?:visible|shown|in\s+frame|in\s+her\s+hands?|held|holding)\b",
    )
    .unwrap()
});
static NEGATIVE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:no|never|without|zero)\s+(?:a\s+|any\s+|visible\s+|other\s+|second\s+)?(?:phone|smartphone|iphone|camera|dslr|lens|tripod|camcorder|people|person|woman|man|partner|text|watermark|logo|genitals?|full\s+nudity|fully\s+nude|nude|naked|nudity)\b[^.]*",
    )
    .unwrap()
});
static PARTNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:another|second|other)\s+(?:person|woman|man|girl|body)\b|\b(?:a|the)\s+man\b|\bpartner\b|\boppa\b|\bhis\s+(?:hands?|arms?|body|chest|lap|fingers?|legs?|pants)\b",
    )
    .unwrap()
});
static FULL_NUDITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:fully\s+nude|nude|naked|nudity|stripped\s+naked)\b").unwrap()
});
static GENITALS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:pussy|cunt|vagina|vulva|genitals?|genitalia|anus|clitoris|penis|cock|dick)\b",
    )
    .unwrap()
});
static PANTIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bpanties\b").unwrap());
static STANDING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bstanding\b").unwrap());
static BAD_POSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:kneeling|sitting|lying|crouching|squatting|spread\s+legs)\b").unwrap()
});
static FACE_BODY_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:topless|breasts?|panties|lingerie|cleavage|nude|naked)\b").unwrap()
});
static HEAD_SHOULDERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bhead[\s-]+(?:and[\s-]+)?shoulders\b").unwrap());
static FACE_TOP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:top|shirt|blouse|tee|t-shirt|sweater|turtleneck|tank|tank\s+top)\b")
        .unwrap()
});
static NEGATIVE_FACE_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bno\s+(?:topless|breasts?|panties|lingerie|cleavage)\b").unwrap()
});

pub(crate) fn validate_slot_prompt(slot: Slot, prompt: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let trimmed = prompt.trim();
    if trimmed.chars().count() < MIN_PROMPT_CHARS {
        issues.push(format!(
            "prompt is too short (minimum {MIN_PROMPT_CHARS} characters)"
        ));
    }

    let cleaned = NEGATIVE_PHRASE.replace_all(trimmed, " ");
    let cleaned = NEGATIVE_FACE_WORD.replace_all(&cleaned, " ");

    if SELFIE.is_match(&cleaned) {
        issues.push("do not use the word selfie; it is a clean studio reference photo".to_owned());
    }
    if DEVICE_WORD.is_match(&cleaned) || VISIBLE_CAMERA.is_match(&cleaned) {
        issues.push("no phone, camera, lens, tripod, or other device may be visible".to_owned());
    }
    if PARTNER.is_match(&cleaned) {
        issues.push(
            "only one woman may appear; no partner, other person, or partner body part".to_owned(),
        );
    }
    if FULL_NUDITY.is_match(&cleaned) {
        issues.push("body refs are topless in panties, never fully nude or naked".to_owned());
    }
    if GENITALS.is_match(&cleaned) {
        issues.push("do not describe genitals or genital focus".to_owned());
    }

    let lower = trimmed.to_ascii_lowercase();
    let orientation = slot.orientation_phrase();
    if !lower.contains(orientation) {
        issues.push(format!(
            "prompt must end with or include the exact orientation phrase {orientation:?}"
        ));
    }

    match slot {
        Slot::Face => {
            if FACE_BODY_WORD.is_match(&cleaned) {
                issues.push(
                    "face ref must wear a plain neutral top and show head-and-shoulders only"
                        .to_owned(),
                );
            }
            if !HEAD_SHOULDERS.is_match(&cleaned) {
                issues.push("face ref must describe a head-and-shoulders portrait".to_owned());
            }
            if !FACE_TOP.is_match(&cleaned) {
                issues.push("face ref must mention a plain neutral top".to_owned());
            }
        }
        Slot::BodyFront | Slot::BodySide | Slot::BodyBack => {
            if !PANTIES.is_match(&cleaned) {
                issues.push("body ref must specify plain white cotton panties".to_owned());
            }
            if !STANDING.is_match(&cleaned) {
                issues.push(
                    "body ref must describe her standing in a neutral full-body stance".to_owned(),
                );
            }
            if BAD_POSE.is_match(&cleaned) {
                issues.push(
                    "body ref must be standing neutral, not sitting, kneeling, lying, or spread"
                        .to_owned(),
                );
            }
            if let Some(found) = find_panties_color_mismatch(&cleaned) {
                issues.push(found);
            }
        }
    }

    issues
}

fn find_panties_color_mismatch(cleaned: &str) -> Option<String> {
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("cotton panties") && !lower.contains("white cotton panties") {
        return Some("panties must be plain white cotton panties".to_owned());
    }
    None
}

pub(crate) fn prompt_correction_message(slot_issues: &[(Slot, Vec<String>)]) -> String {
    let mut out = String::new();
    out.push_str("Your previous JSON has problems:\n");
    for (slot, issues) in slot_issues {
        for issue in issues {
            let _ = writeln!(out, "- {}: {}", slot.key(), issue);
        }
    }
    out.push_str(
        "\nRewrite the complete JSON object and fix every problem.\n\
         Each of the four slots must be a separate self-contained visual prompt.\n\
         Use the attached photos as the sole identity source and keep them consistent across all slots.\n\
         Never use the word selfie. No phone, camera, lens, or tripod may be visible.\n\
         Only one woman appears; no partner, other people, or partner body parts.\n\
         Body refs are topless in plain white cotton panties, standing neutral full body, never fully nude and never showing genitals.\n\
         The face ref is head-and-shoulders in a plain neutral top on a plain mid-gray studio background.\n\
         Every prompt must end with `square 1:1 image` for face or `vertical 2:3 image` for body slots.\n\
         Return only the JSON object.",
    );
    out
}
