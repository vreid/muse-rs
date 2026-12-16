//! Private metadata storage for rich muse traces.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Serialize;

const METADATA_DIR_MODE: u32 = 0o700;
const METADATA_FILE_MODE: u32 = 0o600;

pub(crate) fn resolve_metadata_dir(flag_dir: Option<&str>) -> Result<PathBuf> {
    let mut dir = flag_dir
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    if dir.is_none() {
        dir = env::var("MUSE_METADATA_DIR")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
    }

    if dir.is_none()
        && let Ok(root) = env::var("NEROKA_METADATA_DIR")
    {
        let root = root.trim();
        if !root.is_empty() {
            dir = Some(PathBuf::from(root).join("muse").display().to_string());
        }
    }

    let dir = if let Some(dir) = dir {
        PathBuf::from(dir)
    } else {
        let home = env::home_dir()
            .ok_or_else(|| anyhow::anyhow!("metadata dir: cannot locate home dir"))?;
        home.join(".local")
            .join("state")
            .join("neroka")
            .join("metadata")
            .join("muse")
    };

    fs::create_dir_all(&dir).with_context(|| format!("create metadata dir {}", dir.display()))?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(METADATA_DIR_MODE))
        .with_context(|| format!("secure metadata dir {}", dir.display()))?;

    Ok(dir)
}

pub(crate) fn write_metadata_file<T: Serialize>(
    flag_dir: Option<&str>,
    base: &str,
    meta: &T,
) -> Result<()> {
    let dir = resolve_metadata_dir(flag_dir)?;
    let body = serde_json::to_vec_pretty(meta).context("encode metadata")?;
    let path = dir.join(format!("{base}.json"));

    fs::write(&path, &body).with_context(|| format!("write metadata {}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(METADATA_FILE_MODE))
        .with_context(|| format!("secure metadata {}", path.display()))?;

    Ok(())
}
