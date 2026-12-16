# muse

Build a complete identity reference set in one go. Give `muse` up to ten
photos of the same adult woman (Seedream's input-image limit), and it:

1. Sends all photos to Kimi (`yetalabs/kimi-k3.1-pro-abliterated` on NanoGPT) with an
   uncensored studio-reference prompt.
2. Gets back one consistent JSON plan containing an explicit Seedream 5.0 Pro
   prompt for each slot: `face`, `body_front`, `body_side`, `body_back`.
3. Validates and retries the plan (single woman, no phones/cameras, no
   partner, body refs topless in plain white cotton panties, never fully nude
   or focusing on genitals, correct orientation phrases).
4. Generates every slot with Seedream 5.0 Pro, using all input photos as
   identity references.
5. Writes `<prefix>_face_ref_clean_v1`, `<prefix>_body_ref_front_v1`,
   `<prefix>_body_ref_side_v1`, `<prefix>_body_ref_back_v1`, and a
   `manifest.json` that `photobooth-rs` can embed as its `assets/refs/` set.
6. Writes private sidecar metadata (prompts, reasoning traces, attempts, exact
   paths) to `~/.local/state/neroka/metadata/muse/`.

## Build

```bash
cargo build --release
cargo clippy --all-targets -- -D warnings
cargo test
```

The binary is `target/release/muse`. Prompts are embedded with `rust-embed`;
the CLI uses `clap`.

## Usage

```bash
muse jiyu.jpg jiwoo.jpg gaeul.jpg
muse --name neroka --out refs photos/*.jpg
muse --slots face,body_front photos/*.jpg
muse --dry-run --json photo1.jpg photo2.jpg
```

`--help` prints the short Neroka-facing text; `MUSE_FULL_HELP=1 muse --help`
prints the full flag reference.

| Flag | Meaning |
|---|---|
| `--out DIR` | output directory (default `.`) |
| `--name PREFIX` | filename prefix (default `neroka`) |
| `--effort LEVEL` | prompt-model reasoning effort: `low`, `high`, `max` (default `max`) |
| `--slots LIST` | comma-separated slots (`face`, `body_front`, `body_side`, `body_back`) |
| `--note TEXT` | extra instruction for the prompt model |
| `--prompts-dir DIR` | directory with `system/` and `user/` markdown prompts |
| `--metadata-dir DIR` | private metadata directory |
| `--dry-run` | plan without calling the API |
| `--json` | print only the manifest path, image paths, and dry-run flag |

## Using the result with photobooth-rs

The generated `manifest.json` matches `photobooth-rs/assets/refs/manifest.json`.
Copy the four images and manifest into `photobooth-rs/assets/refs/` and rebuild
photobooth-rs. The manifest uses the standard ids `clean_v1` (face, default),
`body_front`, `body_side`, and `body_back`.

## API and environment

`NANO_GPT_API_KEY` (from the environment or `~/.env`) is used for both the
Kimi chat call and the Seedream image calls. `NANO_GPT_BASE_URL` overrides the
default `https://api.nano-gpt.com`. Prompt overrides: `--prompts-dir` or
`MUSE_PROMPTS_DIR`.

Private metadata stays outside the agent workspace: default
`~/.local/state/neroka/metadata/muse/`, overridable with `--metadata-dir`,
`MUSE_METADATA_DIR`, or `NEROKA_METADATA_DIR`.
