use gpui::{App, Hsla, Pixels, px, rgb};
use gpui_component::{Theme, ThemeMode};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub struct OmarchyPalette {
    pub is_dark: bool,
    pub background: Hsla,
    pub surface: Hsla,
    pub sidebar: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub border: Hsla,
    pub danger: Hsla,
    pub selection: Hsla,
    pub radius: Pixels,
}

impl Default for OmarchyPalette {
    fn default() -> Self {
        let bg = parse_hex("#16161a").unwrap();
        let fg = parse_hex("#f4f4f5").unwrap();
        let accent = parse_hex("#ffd60a").unwrap();
        Self::from_raw(true, bg, fg, accent, None, None, None, 0.0)
    }
}

impl OmarchyPalette {
    #[allow(clippy::too_many_arguments)]
    fn from_raw(
        is_dark: bool,
        background: Hsla,
        foreground: Hsla,
        accent: Hsla,
        selection_bg: Option<Hsla>,
        danger: Option<Hsla>,
        muted_fg: Option<Hsla>,
        rounding_px: f32,
    ) -> Self {
        let surface = if is_dark {
            shift_lightness(background, 0.035)
        } else {
            shift_lightness(background, 0.025)
        };
        let sidebar = if is_dark {
            shift_lightness(background, -0.02)
        } else {
            shift_lightness(background, -0.03)
        };
        let muted = if is_dark {
            shift_lightness(background, 0.07)
        } else {
            shift_lightness(background, -0.055)
        };
        let border = if is_dark {
            shift_lightness(background, 0.12)
        } else {
            shift_lightness(background, -0.11)
        };
        let muted_foreground = muted_fg.unwrap_or_else(|| {
            let mut c = foreground;
            c.a = 0.62;
            c
        });
        let accent_foreground = contrasting_foreground(accent);
        let danger = danger.unwrap_or_else(|| parse_hex("#dc2626").unwrap());
        let mut selection = selection_bg.unwrap_or(accent);
        selection.a = 0.28;

        Self {
            is_dark,
            background,
            surface,
            sidebar,
            foreground,
            muted,
            muted_foreground,
            accent,
            accent_foreground,
            border,
            danger,
            selection,
            radius: px(rounding_px.clamp(0.0, 16.0)),
        }
    }

    pub fn load_from_system() -> Self {
        let theme_dir = omarchy_theme_dir();
        let rounding = query_hyprland_rounding().unwrap_or(0.0);
        if let Some(dir) = theme_dir {
            if let Some(palette) = Self::load_from_dir(&dir, rounding) {
                return palette;
            }
        }
        Self::default()
    }

    pub fn load_from_dir(dir: &Path, rounding_px: f32) -> Option<Self> {
        let colors_path = dir.join("colors.toml");
        let content = fs::read_to_string(&colors_path).ok()?;
        let map = parse_colors_toml(&content);
        let bg = map.get("background").and_then(|s| parse_hex(s))?;
        let fg = map
            .get("foreground")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| contrasting_foreground(bg));
        let accent = map
            .get("accent")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| parse_hex("#ffd60a").unwrap());
        let selection = map.get("selection_background").and_then(|s| parse_hex(s));
        let danger = map.get("color1").and_then(|s| parse_hex(s));
        let muted_fg = map.get("color8").and_then(|s| parse_hex(s));

        // Omarchy drops a `light.mode` marker file in light themes; fall back to
        // background lightness if the marker is absent.
        let is_dark = if dir.join("light.mode").exists() {
            false
        } else {
            bg.l < 0.5
        };

        Some(Self::from_raw(
            is_dark,
            bg,
            fg,
            accent,
            selection,
            danger,
            muted_fg,
            rounding_px,
        ))
    }

    pub fn apply_to_gpui_theme(&self, cx: &mut App) {
        let mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, None, cx);
        let palette = self.clone();
        Theme::update(cx, move |theme| {
            theme.mode = mode;
            theme.background = palette.background;
            theme.foreground = palette.foreground;
            theme.popover = palette.surface;
            theme.popover_foreground = palette.foreground;
            theme.secondary = palette.muted;
            theme.secondary_foreground = palette.foreground;
            theme.secondary_hover = if palette.is_dark {
                shift_lightness(palette.muted, 0.05)
            } else {
                shift_lightness(palette.muted, -0.05)
            };
            theme.muted = palette.muted;
            theme.muted_foreground = palette.muted_foreground;
            theme.primary = palette.accent;
            theme.primary_hover = if palette.is_dark {
                shift_lightness(palette.accent, 0.06)
            } else {
                shift_lightness(palette.accent, -0.06)
            };
            theme.primary_active = if palette.is_dark {
                shift_lightness(palette.accent, -0.05)
            } else {
                shift_lightness(palette.accent, -0.1)
            };
            theme.primary_foreground = palette.accent_foreground;
            theme.colors.button_primary = palette.accent;
            theme.colors.button_primary_hover = theme.primary_hover;
            theme.colors.button_primary_active = theme.primary_active;
            theme.colors.button_primary_foreground = palette.accent_foreground;
            theme.tokens.primary = palette.accent.into();
            theme.accent = palette.muted;
            theme.accent_foreground = palette.foreground;
            theme.border = palette.border;
            theme.input = palette.border;
            theme.ring = palette.accent;
            theme.danger = palette.danger;
            theme.danger_foreground = contrasting_foreground(palette.danger);
            theme.sidebar = palette.sidebar;
            theme.sidebar_foreground = palette.foreground;
            theme.sidebar_border = palette.border;
            theme.sidebar_accent = palette.muted;
            theme.sidebar_accent_foreground = palette.foreground;
            theme.sidebar_primary = palette.accent;
            theme.sidebar_primary_foreground = palette.accent_foreground;
            theme.selection = palette.selection;
            theme.colors.list = palette.background;
            theme.list_hover = palette.muted;
            theme.list_active = palette.selection;
            theme.list_active_border = palette.accent;
            theme.link = palette.accent;
            theme.link_hover = theme.primary_hover;
            theme.radius = palette.radius;
            theme.radius_lg = if palette.radius > px(0.) {
                palette.radius + px(2.)
            } else {
                px(0.)
            };
            theme.window_radius = palette.radius;
        });
    }
}

pub fn omarchy_watch_root() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let state_dir = home.join(".local/state/omarchy/current");
    if state_dir.exists() {
        return Some(state_dir);
    }
    let config_dir = home.join(".config/omarchy/current");
    if config_dir.exists() {
        return Some(config_dir);
    }
    None
}

pub fn omarchy_theme_dir() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let candidates = [
        home.join(".local/state/omarchy/current/theme"),
        home.join(".config/omarchy/current/theme"),
    ];
    candidates
        .into_iter()
        .find(|p| p.join("colors.toml").exists())
}

pub fn query_hyprland_rounding() -> Option<f32> {
    let out = Command::new("hyprctl")
        .args(["getoption", "decoration:rounding", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    json.get("int").and_then(|v| v.as_f64()).map(|n| n as f32)
}

pub fn parse_colors_toml(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(table) = content.parse::<toml::Table>() {
        for (k, v) in table {
            if let Some(s) = v.as_str() {
                map.insert(k, s.trim().to_string());
            }
        }
    }
    map
}

pub fn parse_hex(hex: &str) -> Option<Hsla> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let val = u32::from_str_radix(clean, 16).ok()?;
    Some(Hsla::from(rgb(val)))
}

fn shift_lightness(mut color: Hsla, delta: f32) -> Hsla {
    color.l = (color.l + delta).clamp(0.0, 1.0);
    color
}

fn contrasting_foreground(bg: Hsla) -> Hsla {
    if bg.l > 0.55 {
        Hsla::from(rgb(0x16161a))
    } else {
        Hsla::from(rgb(0xfafafa))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn loads_omarchy_light_theme_from_dir() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("colors.toml"),
            r##"
accent = "#85b34c"
foreground = "#22211d"
background = "#fdf6ee"
color1 = "#df2b0d"
color8 = "#a09080"
"##,
        )
        .unwrap();
        fs::write(dir.path().join("light.mode"), "").unwrap();

        let palette = OmarchyPalette::load_from_dir(dir.path(), 0.0).unwrap();
        assert!(!palette.is_dark);
        assert_eq!(palette.radius, px(0.0));
        assert!(palette.background.l > 0.9);
    }

    #[test]
    fn loads_omarchy_dark_theme_with_rounding() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("colors.toml"),
            r##"
accent = "#7aa2f7"
foreground = "#c0caf5"
background = "#1a1b26"
"##,
        )
        .unwrap();

        let palette = OmarchyPalette::load_from_dir(dir.path(), 8.0).unwrap();
        assert!(palette.is_dark);
        assert_eq!(palette.radius, px(8.0));
    }
}
