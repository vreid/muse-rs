//! Shared configuration, environment loading, and HTTP helpers for muse.

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) const CHAT_MODEL: &str = "yetalabs/kimi-k3.1-pro-abliterated";
pub(crate) const IMAGE_MODEL: &str = "bytedance/seedream-v5.0-pro";
pub(crate) const NANOGPT_BASE_URL: &str = "https://api.nano-gpt.com";
pub(crate) const EXT_PNG: &str = ".png";
pub(crate) const EXT_JPG: &str = ".jpg";
pub(crate) const ERR_BODY_LIMIT: usize = 2000;
pub(crate) const DECODE_BODY_LIMIT: usize = 1000;
pub(crate) const DEFAULT_EFFORT: &str = "max";
pub(crate) const MAX_INPUT_IMAGES: usize = 10;
pub(crate) const PROMPT_TIMEOUT: Duration = Duration::from_secs(600);
pub(crate) const IMAGE_TIMEOUT: Duration = Duration::from_secs(600);

pub(crate) fn nanogpt_base() -> String {
    match env::var("NANO_GPT_BASE_URL") {
        Ok(value) if !value.trim().is_empty() => value.trim().trim_end_matches('/').to_owned(),
        _ => NANOGPT_BASE_URL.to_owned(),
    }
}

pub(crate) fn load_api_key() -> Result<String> {
    load_key_from_names(&["NANO_GPT_API_KEY", "NANOGPT_API_KEY"], "NANO_GPT_API_KEY")
}

fn load_key_from_names(names: &[&str], label: &str) -> Result<String> {
    for name in names {
        if let Ok(value) = env::var(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_owned());
            }
        }
    }

    let home =
        env::home_dir().ok_or_else(|| anyhow!("{label} not set and cannot locate home dir"))?;
    read_env_key(&home.join(".env"), names, label)
}

fn read_env_key(path: &Path, names: &[&str], label: &str) -> Result<String> {
    let file = File::open(path)
        .with_context(|| format!("{label} not set and cannot read {}", path.display()))?;
    let reader = BufReader::new(file);

    for line in reader.lines() {
        let line = line.with_context(|| format!("read {}", path.display()))?;
        if let Some(key) = parse_env_line(&line, names) {
            return Ok(key);
        }
    }

    bail!("{label} not found in environment or {}", path.display())
}

fn parse_env_line(line: &str, names: &[&str]) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    if !names.contains(&key) {
        return None;
    }
    let value = value.trim();
    Some(strip_quotes(value).to_owned())
}

fn strip_quotes(value: &str) -> &str {
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

pub(crate) fn post_json<T: Serialize, R: DeserializeOwned>(
    url: &str,
    api_key: &str,
    payload: &T,
    timeout: Duration,
    auth_bearer: bool,
) -> Result<R> {
    let body = serde_json::to_vec(payload).context("encode request")?;
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if auth_bearer {
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {api_key}")).context("build auth header")?,
        );
    } else {
        headers.insert(
            "X-Api-Key",
            HeaderValue::from_str(api_key).context("build auth header")?,
        );
    }

    let client = Client::builder()
        .timeout(timeout)
        .build()
        .context("build http client")?;
    let response = client
        .post(url)
        .headers(headers)
        .body(body)
        .send()
        .with_context(|| format!("request {url}"))?;

    let status = response.status();
    let raw = response.text().context("read response")?;
    if !status.is_success() {
        bail!(
            "HTTP {} from {url}: {}",
            status.as_u16(),
            truncate(&raw, ERR_BODY_LIMIT)
        );
    }

    serde_json::from_str(&raw).map_err(|err| {
        anyhow!(
            "decode response: {err} (body: {})",
            truncate(&raw, DECODE_BODY_LIMIT)
        )
    })
}

pub(crate) fn truncate(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

pub(crate) fn valid_effort(effort: &str) -> bool {
    matches!(effort, "low" | "high" | "max")
}
