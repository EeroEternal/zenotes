use anyhow::{Result, anyhow};
use reqwest::StatusCode;
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

use crate::models::{AnalyzeNoteResult, CurrentUser, Note, NoteColor, NoteShare};
use crate::storage::normalize_api_url;

#[derive(Debug, Clone)]
pub struct ZeNotesApi {
    client: Client,
    base_url: String,
    token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NotesPage {
    pub notes: Vec<Note>,
    pub total: usize,
    pub total_pages: usize,
}

#[derive(Debug, Deserialize)]
struct NotesPageResponse {
    #[serde(default)]
    notes: Vec<Note>,
    pagination: Option<PaginationInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaginationInfo {
    #[serde(default)]
    total: usize,
    #[serde(default = "default_one")]
    total_pages: usize,
}

fn default_one() -> usize {
    1
}

#[derive(Debug, Deserialize)]
struct MediaUploadResponse {
    id: String,
}

impl ZeNotesApi {
    pub fn new(base_url: &str, token: Option<String>) -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(90))
            .user_agent("zenotes-desktop/0.1.0 (Linux; GPUI)")
            .build()
            .expect("reqwest blocking client");
        Self {
            client,
            base_url: normalize_api_url(base_url),
            token,
        }
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        if let Some(tok) = self.token.as_deref().filter(|t| !t.trim().is_empty()) {
            req.header("Authorization", format!("Bearer {tok}"))
        } else {
            req
        }
    }

    pub fn login(&self, username: &str, password: &str) -> Result<CurrentUser> {
        let url = format!("{}/auth/login", self.base_url);
        let res = self
            .client
            .post(url)
            .json(&json!({
                "username": username.trim(),
                "password": password,
            }))
            .send()?;
        parse_json(res)
    }

    pub fn register(&self, username: &str, email: &str, password: &str) -> Result<CurrentUser> {
        let url = format!("{}/auth/register", self.base_url);
        let res = self
            .client
            .post(url)
            .json(&json!({
                "username": username.trim(),
                "email": email.trim(),
                "password": password,
            }))
            .send()?;
        parse_json(res)
    }

    pub fn fetch_me(&self) -> Result<Option<CurrentUser>> {
        if self.token.as_deref().unwrap_or("").is_empty() {
            return Ok(None);
        }
        let url = format!("{}/auth/me", self.base_url);
        let res = self.auth(self.client.get(url)).send()?;
        if res.status() == StatusCode::UNAUTHORIZED {
            return Ok(None);
        }
        let mut user: CurrentUser = parse_json(res)?;
        if user.token.is_none() {
            user.token = self.token.clone();
        }
        Ok(Some(user))
    }

    pub fn logout(&self) {
        if self.token.as_deref().unwrap_or("").is_empty() {
            return;
        }
        let url = format!("{}/auth/logout", self.base_url);
        let _ = self.auth(self.client.post(url)).json(&json!({})).send();
    }

    pub fn fetch_notes_page(&self, page: usize, page_size: usize) -> Result<NotesPage> {
        let url = format!("{}/notes?page={page}&pageSize={page_size}", self.base_url);
        let res = self.auth(self.client.get(url)).send()?;
        if res.status() == StatusCode::UNAUTHORIZED {
            return Err(anyhow!("Session expired (401). Please sign in again."));
        }
        let data: NotesPageResponse = parse_json(res)?;
        let (total, total_pages) = match data.pagination {
            Some(p) => (p.total.max(data.notes.len()), p.total_pages.max(1)),
            None => (data.notes.len(), 1),
        };
        Ok(NotesPage {
            notes: data.notes,
            total,
            total_pages,
        })
    }

    pub fn create_note(
        &self,
        title: Option<&str>,
        content: &str,
        color: NoteColor,
        tags: &[String],
        pinned: bool,
    ) -> Result<Note> {
        let url = format!("{}/notes", self.base_url);
        let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
        let body = json!({
            "title": clean_title,
            "content": content,
            "color": color.api_value(),
            "tags": tags,
            "pinned": pinned,
        });
        let res = self.auth(self.client.post(url)).json(&body).send()?;
        parse_json(res)
    }

    pub fn update_note(
        &self,
        id: &str,
        title: Option<&str>,
        content: &str,
        color: NoteColor,
        tags: &[String],
        pinned: bool,
    ) -> Result<Note> {
        let encoded = urlencoding::encode(id);
        let url = format!("{}/notes/{encoded}", self.base_url);
        let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
        let body = json!({
            "title": clean_title,
            "content": content,
            "color": color.api_value(),
            "tags": tags,
            "pinned": pinned,
        });
        let res = self.auth(self.client.patch(url)).json(&body).send()?;
        parse_json(res)
    }

    pub fn delete_note(&self, id: &str) -> Result<()> {
        let encoded = urlencoding::encode(id);
        let url = format!("{}/notes/{encoded}", self.base_url);
        let res = self.auth(self.client.delete(url)).send()?;
        ensure_ok(res)?;
        Ok(())
    }

    pub fn upload_note_media(
        &self,
        note_id: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<String> {
        let encoded = urlencoding::encode(note_id);
        let url = format!("{}/notes/{encoded}/media", self.base_url);
        let res = self
            .auth(self.client.post(url))
            .header("Content-Type", content_type)
            .body(bytes)
            .send()?;
        let data: MediaUploadResponse = parse_json(res)?;
        if data.id.trim().is_empty() {
            return Err(anyhow!("Upload succeeded without returning media id"));
        }
        Ok(data.id)
    }

    pub fn download_note_media(
        &self,
        note_id: &str,
        media_id: &str,
    ) -> Result<(Vec<u8>, Option<String>)> {
        let enc_note = urlencoding::encode(note_id);
        let enc_media = urlencoding::encode(media_id);
        let url = format!("{}/notes/{enc_note}/media/{enc_media}", self.base_url);
        let res = self.auth(self.client.get(url)).send()?;
        let res = ensure_ok(res)?;
        let content_type = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let bytes = res.bytes()?.to_vec();
        Ok((bytes, content_type))
    }

    pub fn analyze_note(&self, note_id: &str) -> Result<AnalyzeNoteResult> {
        let encoded = urlencoding::encode(note_id);
        let url = format!("{}/notes/{encoded}/analyze", self.base_url);
        let res = self
            .auth(self.client.post(url))
            .timeout(Duration::from_secs(120))
            .json(&json!({ "append": true, "lang": "zh" }))
            .send()?;
        parse_json(res)
    }

    pub fn toggle_share_note(&self, note_id: &str, is_public: bool) -> Result<NoteShare> {
        let encoded = urlencoding::encode(note_id);
        let url = format!("{}/notes/{encoded}/share", self.base_url);
        let res = self
            .auth(self.client.post(url))
            .json(&json!({ "isPublic": is_public }))
            .send()?;
        parse_json(res)
    }

    pub fn fetch_note_share(&self, note_id: &str) -> Result<Option<NoteShare>> {
        let encoded = urlencoding::encode(note_id);
        let url = format!("{}/notes/{encoded}/share", self.base_url);
        let res = self.auth(self.client.get(url)).send()?;
        if res.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(parse_json(res)?))
    }
}

fn ensure_ok(res: Response) -> Result<Response> {
    let status = res.status();
    if status.is_success() {
        return Ok(res);
    }
    let body = res.text().unwrap_or_default();
    if let Ok(val) = serde_json::from_str::<Value>(&body) {
        if let Some(msg) = val
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| val.get("error").and_then(|v| v.as_str()))
            .filter(|s| !s.trim().is_empty())
        {
            return Err(anyhow!("{msg}"));
        }
    }
    if status == StatusCode::UNAUTHORIZED {
        return Err(anyhow!("Invalid credentials or session expired (401)"));
    }
    Err(anyhow!("Request failed (HTTP {})", status.as_u16()))
}

fn parse_json<T: for<'de> Deserialize<'de>>(res: Response) -> Result<T> {
    let res = ensure_ok(res)?;
    let text = res.text()?;
    if text.trim().is_empty() {
        return Err(anyhow!("Empty response from server"));
    }
    serde_json::from_str(&text).map_err(|e| anyhow!("Failed to parse server response: {e}"))
}
