use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::models::{CurrentUser, DEFAULT_API_BASE_URL, Note};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionData {
    pub api_base_url: String,
    pub user: Option<CurrentUser>,
}

impl Default for SessionData {
    fn default() -> Self {
        Self {
            api_base_url: DEFAULT_API_BASE_URL.to_string(),
            user: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalStore {
    config_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
}

impl LocalStore {
    pub fn new() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("zenotes");
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("zenotes");
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("zenotes");
        Self {
            config_dir,
            data_dir,
            cache_dir,
        }
    }

    #[cfg(test)]
    pub fn with_root(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
        }
    }

    pub fn session_path(&self) -> PathBuf {
        self.config_dir.join("session.json")
    }

    pub fn notes_cache_path(&self) -> PathBuf {
        self.data_dir.join("notes_cache.json")
    }

    pub fn media_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("media")
    }

    pub fn find_cached_media(&self, note_id: &str, media_id: &str) -> Option<PathBuf> {
        let dir = self.media_cache_dir();
        let prefix = format!(
            "{}_{}.",
            sanitize_filename_segment(note_id),
            sanitize_filename_segment(media_id)
        );
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str()
                    && name.starts_with(&prefix)
                {
                    return Some(entry.path());
                }
            }
        }
        None
    }

    pub fn save_cached_media(
        &self,
        note_id: &str,
        media_id: &str,
        content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<PathBuf> {
        let ext = match content_type.unwrap_or("").to_ascii_lowercase().as_str() {
            ct if ct.contains("png") => "png",
            ct if ct.contains("jpeg") || ct.contains("jpg") => "jpg",
            ct if ct.contains("webp") => "webp",
            ct if ct.contains("gif") => "gif",
            ct if ct.contains("bmp") => "bmp",
            _ => sniff_image_ext(bytes).unwrap_or("png"),
        };
        let path = self.media_cache_dir().join(format!(
            "{}_{}.{ext}",
            sanitize_filename_segment(note_id),
            sanitize_filename_segment(media_id)
        ));
        write_atomic(&path, bytes, false)?;
        Ok(path)
    }

    pub fn load_session(&self) -> SessionData {
        let path = self.session_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return SessionData::default();
        };
        let mut data: SessionData = serde_json::from_str(&raw).unwrap_or_default();
        data.api_base_url = normalize_api_url(&data.api_base_url);
        data
    }

    pub fn save_session(&self, session: &SessionData) -> Result<()> {
        let mut clean = session.clone();
        clean.api_base_url = normalize_api_url(&clean.api_base_url);
        let bytes = serde_json::to_vec_pretty(&clean)?;
        write_atomic(&self.session_path(), &bytes, true)
    }

    pub fn load_cached_notes(&self) -> Vec<Note> {
        let path = self.notes_cache_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_cached_notes(&self, notes: &[Note]) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(notes)?;
        write_atomic(&self.notes_cache_path(), &bytes, false)
    }

    pub fn clear_cached_notes(&self) {
        let _ = fs::remove_file(self.notes_cache_path());
    }
}

pub fn normalize_api_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_API_BASE_URL.to_string()
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

fn sanitize_filename_segment(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn sniff_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("jpg");
    }
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return Some("png");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("bmp");
    }
    None
}

/// Write bytes atomically (temp file beside target + rename) so sudden power
/// loss or crashes never corrupt session credentials or the local notes cache.
fn write_atomic(path: &Path, bytes: &[u8], secret: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).with_context(|| format!("failed to write {}", tmp.display()))?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path)
        .with_context(|| format!("failed to atomically replace {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn session_and_notes_cache_roundtrip() {
        let dir = tempdir().unwrap();
        let store = LocalStore::with_root(dir.path());

        let session = SessionData {
            api_base_url: "https://api.zenotes.site/api/".into(),
            user: Some(CurrentUser {
                id: 42,
                username: "lipi".into(),
                email: "lipi@example.com".into(),
                token: Some("tok_123".into()),
            }),
        };
        store.save_session(&session).unwrap();
        let loaded = store.load_session();
        assert_eq!(loaded.api_base_url, "https://api.zenotes.site/api");
        assert_eq!(loaded.user.as_ref().unwrap().username, "lipi");

        let note = Note {
            id: "abc".into(),
            title: Some("Test".into()),
            content: "Body".into(),
            color: "green".into(),
            tags: vec!["tag1".into()],
            pinned: true,
            position: 1,
            created_at: "2026-12-28".into(),
            updated_at: "2026-12-28".into(),
        };
        store.save_cached_notes(&[note.clone()]).unwrap();
        assert_eq!(store.load_cached_notes(), vec![note]);
    }
}
