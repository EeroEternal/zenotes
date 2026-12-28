use gpui::{Hsla, rgba};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub const DEFAULT_API_BASE_URL: &str = "https://api.zenotes.site/api";
pub const NOTE_MEDIA_PREFIX: &str = "zenotes:media:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteColor {
    #[default]
    White,
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
}

impl NoteColor {
    pub const ALL: [NoteColor; 6] = [
        NoteColor::White,
        NoteColor::Yellow,
        NoteColor::Green,
        NoteColor::Blue,
        NoteColor::Pink,
        NoteColor::Purple,
    ];

    pub fn from_api(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "pink" => Self::Pink,
            "purple" => Self::Purple,
            _ => Self::White,
        }
    }

    pub fn api_value(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Pink => "pink",
            Self::Purple => "purple",
        }
    }

    pub fn swatch(self) -> Hsla {
        match self {
            Self::White => Hsla::from(rgba(0xd6d1c7ff)),
            Self::Yellow => Hsla::from(rgba(0xf6d87aff)),
            Self::Green => Hsla::from(rgba(0x7cd4a8ff)),
            Self::Blue => Hsla::from(rgba(0x7cc4f2ff)),
            Self::Pink => Hsla::from(rgba(0xf29bb2ff)),
            Self::Purple => Hsla::from(rgba(0xb99bf2ff)),
        }
    }

    pub fn card_tint(self, is_dark: bool) -> Option<Hsla> {
        if matches!(self, Self::White) {
            return None;
        }
        let color = if is_dark {
            match self {
                Self::White => unreachable!(),
                Self::Yellow => rgba(0x332b19ff),
                Self::Green => rgba(0x192e26ff),
                Self::Blue => rgba(0x172836ff),
                Self::Pink => rgba(0x371b23ff),
                Self::Purple => rgba(0x281d35ff),
            }
        } else {
            match self {
                Self::White => unreachable!(),
                Self::Yellow => rgba(0xfbf3d8ff),
                Self::Green => rgba(0xe3f4ebff),
                Self::Blue => rgba(0xe2f1fbff),
                Self::Pink => rgba(0xf9e8edff),
                Self::Purple => rgba(0xf0e9f9ff),
            }
        };
        Some(Hsla::from(color))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteShare {
    pub share_id: String,
    pub is_public: bool,
    pub share_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Note {
    pub fn note_color(&self) -> NoteColor {
        NoteColor::from_api(&self.color)
    }

    pub fn embedded_media_ids(&self) -> Vec<String> {
        extract_media_ids(&self.content)
    }

    pub fn has_media(&self) -> bool {
        MEDIA_ID_RE.is_match(&self.content)
    }

    pub fn display_title(&self) -> String {
        if let Some(t) = self.title.as_deref() {
            let trimmed = strip_inline_markdown(t.trim());
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
        let preview = self.preview_text(80);
        if let Some(first_line) = preview.lines().find(|l| !l.trim().is_empty()) {
            let clean = first_line.trim();
            if clean.chars().count() > 60 {
                return format!("{}…", clean.chars().take(60).collect::<String>());
            }
            return clean.to_string();
        }
        if self.has_media() {
            "Photo Note".to_string()
        } else {
            "Untitled".to_string()
        }
    }

    pub fn preview_text(&self, max_chars: usize) -> String {
        let without_fm = strip_yaml_frontmatter(&self.content);
        let mut s = AI_COMMENT_RE.replace_all(without_fm, "").into_owned();
        s = MEDIA_IMAGE_TAG_RE.replace_all(&s, "").into_owned();
        s = s.trim().to_string();

        if let Some(m) = AI_SUMMARY_HEADING_RE.find(&s) {
            let before = s[..m.start()].trim_end();
            let after_raw = &s[m.end()..];
            let after_clean = OCR_SECTION_RE.replace(after_raw, "");
            let mut after = after_clean.trim().to_string();
            if after.chars().count() > 240 {
                after = format!("{}…", after.chars().take(240).collect::<String>().trim_end());
            }
            let parts: Vec<&str> = [before, after.as_str()]
                .into_iter()
                .filter(|p| !p.trim().is_empty())
                .collect();
            s = parts.join("\n\n");
        }

        s = HEADING_PREFIX_RE.replace_all(&s, "").into_owned();
        s = strip_inline_markdown(&s);
        s = s.trim().to_string();

        if s.chars().count() <= max_chars {
            return s;
        }
        let cut: String = s.chars().take(max_chars).collect();
        let sliced = match cut.rfind('\n') {
            Some(idx) if idx > cut.len() / 2 => &cut[..idx],
            _ => cut.as_str(),
        };
        format!("{}…", sliced.trim_end())
    }

    /// Compact single-line snippet for virtualized fixed-height list rows.
    pub fn compact_snippet(&self, max_chars: usize) -> String {
        let preview = self.preview_text(max_chars + 40);
        let collapsed: String = preview
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if collapsed.chars().count() <= max_chars {
            collapsed
        } else {
            format!(
                "{}…",
                collapsed
                    .chars()
                    .take(max_chars)
                    .collect::<String>()
                    .trim_end()
            )
        }
    }

    pub fn short_date(&self) -> String {
        let trimmed = self.updated_at.trim();
        if trimmed.len() >= 10 {
            trimmed[..10].to_string()
        } else {
            trimmed.to_string()
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeNoteResult {
    pub note: Option<Note>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartFilter {
    All,
    Pinned,
    WithMedia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorViewMode {
    Edit,
    Preview,
}

impl EditorViewMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Edit => Self::Preview,
            Self::Preview => Self::Edit,
        }
    }
}

static MEDIA_ID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:mynotes|zenotes):media:([0-9a-fA-F-]{8,64})").expect("valid regex")
});
static MEDIA_IMAGE_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)!\[[^\]]*\]\((?:mynotes|zenotes):media:([0-9a-fA-F-]{8,64})\)")
        .expect("valid regex")
});
static AI_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<!--\s*zenotes:ai-summary\s*-->").expect("valid regex")
});
static AI_SUMMARY_HEADING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^##\s*AI\s*总结\s*$").expect("valid regex")
});
static OCR_SECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)\n###\s*OCR\s*原文.*$").expect("valid regex")
});
static HEADING_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^#{1,6}\s+").expect("valid regex")
});
static MARKDOWN_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[([^\]]+)\]\([^)]+\)").expect("valid regex")
});
#[cfg(test)]
static MULTI_BLANK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\n{3,}").expect("valid regex")
});

pub fn strip_yaml_frontmatter(content: &str) -> &str {
    let trimmed = content.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---\n").or_else(|| trimmed.strip_prefix("---\r\n")) {
        if let Some(end_idx) = rest.find("\n---") {
            let after = &rest[end_idx + 4..];
            return after.trim_start_matches(['\r', '\n', ' ', '\t']);
        }
    }
    content
}

pub fn strip_inline_markdown(s: &str) -> String {
    let no_links = MARKDOWN_LINK_RE.replace_all(s, "$1");
    no_links
        .replace("**", "")
        .replace("__", "")
        .replace('`', "")
}

pub fn extract_media_ids(content: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for cap in MEDIA_ID_RE.captures_iter(content) {
        if let Some(m) = cap.get(1) {
            let id = m.as_str().to_string();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

pub fn append_media_markdown(content: &str, media_id: &str, alt: &str) -> String {
    let tag = format!("![{alt}]({NOTE_MEDIA_PREFIX}{media_id})");
    let trimmed = content.trim_end();
    if trimmed.is_empty() {
        tag
    } else {
        format!("{trimmed}\n\n{tag}")
    }
}

#[cfg(test)]
pub fn remove_media_markdown(content: &str, media_id: &str) -> String {
    let escaped = regex::escape(media_id);
    let pattern = format!(r"(?i)!\[[^\]]*\]\((?:mynotes|zenotes):media:{escaped}\)");
    if let Ok(re) = Regex::new(&pattern) {
        let stripped = re.replace_all(content, "");
        MULTI_BLANK_RE.replace_all(&stripped, "\n\n").trim().to_string()
    } else {
        content.to_string()
    }
}

pub fn parse_tags_csv(input: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for part in input.split(|c| c == ',' || c == '，' || c == '#') {
        let clean = part.trim();
        if !clean.is_empty() && !tags.iter().any(|t: &String| t.eq_ignore_ascii_case(clean)) {
            tags.push(clean.to_string());
        }
    }
    tags
}

pub fn aggregate_tag_counts(notes: &[Note]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for note in notes {
        for tag in &note.tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                *counts.entry(trimmed.to_string()).or_insert(0) += 1;
            }
        }
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

#[cfg(test)]
pub fn filter_and_sort_notes<'a>(
    notes: &'a [Note],
    smart: SmartFilter,
    color_filter: Option<NoteColor>,
    tag_filter: Option<&str>,
    query: &str,
) -> Vec<&'a Note> {
    let q = query.trim().to_ascii_lowercase();
    let mut filtered: Vec<&'a Note> = notes
        .iter()
        .filter(|n| match smart {
            SmartFilter::All => true,
            SmartFilter::Pinned => n.pinned,
            SmartFilter::WithMedia => n.has_media(),
        })
        .filter(|n| color_filter.is_none_or(|c| n.note_color() == c))
        .filter(|n| {
            tag_filter.is_none_or(|tf| n.tags.iter().any(|t| t.eq_ignore_ascii_case(tf)))
        })
        .filter(|n| {
            if q.is_empty() {
                return true;
            }
            let title_hit = n
                .title
                .as_deref()
                .is_some_and(|t| t.to_ascii_lowercase().contains(&q));
            let content_hit = n.content.to_ascii_lowercase().contains(&q);
            let tag_hit = n.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q));
            title_hit || content_hit || tag_hit
        })
        .collect();

    filtered.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.position.cmp(&b.position))
    });
    filtered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_note(id: &str, title: Option<&str>, content: &str, pinned: bool, updated_at: &str) -> Note {
        Note {
            id: id.into(),
            title: title.map(Into::into),
            content: content.into(),
            color: "yellow".into(),
            tags: vec!["rust".into(), "omarchy".into()],
            pinned,
            position: 0,
            created_at: updated_at.into(),
            updated_at: updated_at.into(),
        }
    }

    #[test]
    fn media_markdown_roundtrip() {
        let base = "Hello world";
        let with_img = append_media_markdown(base, "12345678-1234-4123-8123-123456789abc", "photo");
        assert!(with_img.contains("![photo](zenotes:media:12345678-1234-4123-8123-123456789abc)"));
        let ids = extract_media_ids(&with_img);
        assert_eq!(ids, vec!["12345678-1234-4123-8123-123456789abc"]);
        let cleaned = remove_media_markdown(&with_img, "12345678-1234-4123-8123-123456789abc");
        assert_eq!(cleaned, "Hello world");
    }

    #[test]
    fn preview_strips_media_and_ai_ocr() {
        let n = sample_note(
            "1",
            None,
            "# Heading\n\nBody text\n\n![img](zenotes:media:12345678-1234-4123-8123-123456789abc)\n\n## AI 总结\nShort summary\n### OCR 原文\nLong raw ocr text",
            false,
            "2026-12-28T10:00:00Z",
        );
        let preview = n.preview_text(200);
        assert!(preview.contains("Heading"));
        assert!(preview.contains("Short summary"));
        assert!(!preview.contains("Long raw ocr text"));
        assert!(!preview.contains("zenotes:media:"));
        assert_eq!(n.display_title(), "Heading");
    }

    #[test]
    fn filter_and_sort_orders_pinned_first() {
        let n1 = sample_note("1", Some("Older Pinned"), "alpha", true, "2026-12-01T00:00:00Z");
        let n2 = sample_note("2", Some("Newer Unpinned"), "alpha", false, "2026-12-28T00:00:00Z");
        let notes = vec![n2, n1];
        let result = filter_and_sort_notes(&notes, SmartFilter::All, None, None, "alpha");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].id, "1");
        assert_eq!(result[1].id, "2");
    }

    #[test]
    fn parse_tags_deduplicates_and_trims() {
        assert_eq!(
            parse_tags_csv("rust, #omarchy, Rust，gpui "),
            vec!["rust", "omarchy", "gpui"]
        );
    }

    #[test]
    fn preview_strips_yaml_frontmatter_and_markdown_links() {
        let n = sample_note(
            "3",
            Some("[x.com](http://x.com) recovery code"),
            "---\ntitle: \"Daily\"\ndate: \"2026-12-28\"\n---\n\n# Real Summary\nCheck [docs](https://example.com) now.",
            false,
            "2026-12-28",
        );
        assert_eq!(n.display_title(), "x.com recovery code");
        assert_eq!(n.compact_snippet(80), "Real Summary Check docs now.");
    }
}
