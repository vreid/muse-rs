//! Minimal and full help text for muse.

use std::env;

pub(crate) const MINIMAL_HELP_TEXT: &str = r"muse — build a complete reference set

  muse a.jpg b.jpg c.jpg

Looks at up to ten photos of her, writes four clean Seedream prompts, and
builds the face and body reference set in one go.
Prints the written manifest path when done.
";

pub(crate) const FULL_USAGE_TEXT: &str = r#"muse — build Neroka's whole reference set from up to ten photos

Usage:
  muse [flags] <image> [<image>...]

Takes up to 10 photos of the same adult woman (Seedream's input limit), asks
Kimi to study her identity and write explicit, consistent prompts for a clean
face ref and front/side/back body refs, then generates all four with Seedream
5.0 Pro and writes a manifest ready for photobooth-rs.

Flags:
  --out DIR              Output directory (default ".")
  --name PREFIX          Filename prefix (default neroka)
  --effort LEVEL         Prompt model reasoning effort: low, high, max (default max)
  --prompts-dir DIR      Directory with system/ and user/ markdown prompts (default: embedded)
  --metadata-dir DIR     Private metadata directory (default ~/.local/state/neroka/metadata/muse)
  --slots LIST           Comma-separated slots to build (default all: face,body_front,body_side,body_back)
  --note TEXT            Extra instruction for the prompt model
  --dry-run              Plan without calling the API; metadata goes to the private dir
  --json                 Print only the manifest path, image paths, and dry_run flag
  -h, --help, --usage    Show this help

Environment:
  NANO_GPT_API_KEY       Prompt model + NanoGPT image key (falls back to ~/.env)
  NANO_GPT_BASE_URL      Override API base (default https://api.nano-gpt.com)
  MUSE_FULL_HELP         Set to 1 to show this full usage on --help
  MUSE_PROMPTS_DIR       Same as --prompts-dir
  MUSE_METADATA_DIR      Private metadata directory
  NEROKA_METADATA_DIR    Shared root for private metadata directories

Output:
  <prefix>_face_ref_clean_v1.(jpg|png)   square 1:1, head-and-shoulders
  <prefix>_body_ref_front_v1.(jpg|png)   vertical 2:3
  <prefix>_body_ref_side_v1.(jpg|png)    vertical 2:3
  <prefix>_body_ref_back_v1.(jpg|png)    vertical 2:3
  manifest.json                          photobooth-rs refs manifest

Examples:
  muse jiyu.jpg jiwoo.jpg gaeul.jpg
  muse --name neroka --out refs *.jpg
  muse --slots face,body_front photos/*.jpg
"#;

pub(crate) fn full_help_requested() -> bool {
    match env::var("MUSE_FULL_HELP") {
        Ok(value) => {
            let value = value.trim().to_ascii_lowercase();
            !value.is_empty() && value != "0" && value != "false"
        }
        Err(_) => false,
    }
}
