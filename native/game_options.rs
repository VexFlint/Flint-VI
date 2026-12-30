//! Active game settings shared by the desktop and standalone launchers.
use std::process::Command;

// VODKA Continued, 2026-12-29. Share the launcher's overlay theme checks with standalone Play.
const THEME_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "surface",
    "surface-hover",
    "border",
    "border-strong",
    "fg",
    "fg-muted",
    "fg-subtle",
    "accent",
    "accent-fg",
    "ok",
    "warn",
    "danger",
];

#[derive(Clone, Debug, serde::Deserialize, PartialEq, serde::Serialize)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    pub colors: std::collections::BTreeMap<String, String>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "ember".into(),
            colors: Default::default(),
        }
    }
}

pub(crate) fn theme_preset_supported(value: &str) -> bool {
    matches!(
        value,
        "ember" | "obsidian" | "paper" | "vice" | "ocean" | "leonida" | "zinc" | "chalk"
    )
}

pub(crate) fn valid_theme_color(key: &str, value: &str) -> bool {
    let digits = value.strip_prefix('#').unwrap_or("");
    THEME_TOKENS.contains(&key)
        && digits.len() == 6
        && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
}

impl Theme {
    pub(crate) fn overlay(&self) -> String {
        let mut value = if theme_preset_supported(&self.preset) { self.preset.clone() } else { Self::default().preset };
        for (key, color) in &self.colors {
            if valid_theme_color(key, color) {
                value.push_str(&format!(";{key}={color}"));
            }
        }
        value
    }
}

pub const SUPPORTED_GAME_LANGUAGES: &[&str] = &[
    "auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU",
    "pl-PL", "ko-KR", "zh-CN", "zh-TW",
];

pub(crate) const ULTIMATE: &str = "9PN4LLBR8RCH";
pub(crate) const VICE_CITY: &str = "9PLVSSH8849X";

#[derive(serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct GameOptions {
    pub ultimate_edition: bool,
    pub vice_city_pack: bool,
    pub subrender_workers: u8,
    pub game_language: String,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub mip_bias: Option<f32>,
    pub resizable_bar: bool,
    pub async_compute: bool,
    pub no_letterbox: bool,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            ultimate_edition: false,
            vice_city_pack: false,
            subrender_workers: 0,
            game_language: "auto".into(),
            allow_tearing: true,
            vsync: false,
            mip_bias: None,
            resizable_bar: true,
            async_compute: true,
            no_letterbox: false,
        }
    }
}

pub(crate) fn mip_bias(value: Option<f32>) -> Option<f32> {
    value.filter(|n| n.is_finite()).map(|n| n.clamp(-16.0, 16.0))
}

impl GameOptions {
    pub(crate) fn apply(&self, child: &mut Command) {
        for key in ["LARP_OWNED", "LARP_XSTORE_LOCAL_DURABLE_IDS", "LARP_SUBRENDER_WORKERS", "LARP_GAME_LANGUAGE", "LARP_NO_TEARING",
            "LARP_VSYNC", "LARP_MIP_BIAS", "LARP_RESIZABLE_BAR", "LARP_ASYNC_COMPUTE", "LARP_NO_LETTERBOX"] {
            child.env_remove(key);
        }
        let owned = [(self.ultimate_edition, ULTIMATE), (self.vice_city_pack, VICE_CITY)]
            .into_iter()
            .filter_map(|(owned, id)| owned.then_some(id))
            .collect::<Vec<_>>();
        if !owned.is_empty() {
            child.env("LARP_OWNED", owned.join(","));
        }
        if self.subrender_workers != 0 {
            child.env("LARP_SUBRENDER_WORKERS", self.subrender_workers.clamp(5, 8).to_string());
        }
        if self.game_language != "auto" && SUPPORTED_GAME_LANGUAGES.contains(&self.game_language.as_str()) {
            child.env("LARP_GAME_LANGUAGE", &self.game_language);
        }
        if !self.allow_tearing {
            child.env("LARP_NO_TEARING", "1");
        }
        if self.vsync {
            child.env("LARP_VSYNC", "1");
        }
        if let Some(bias) = mip_bias(self.mip_bias) {
            child.env("LARP_MIP_BIAS", bias.to_string());
        }
        if !self.resizable_bar {
            child.env("LARP_RESIZABLE_BAR", "off");
        }
        if !self.async_compute {
            child.env("LARP_ASYNC_COMPUTE", "0");
        }
        if self.no_letterbox {
            child.env("LARP_NO_LETTERBOX", "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn desktop_mip_bias_keeps_finite_offsets_in_range() {
        for (offset, expected) in [
            (-17.0, Some("-16")), (17.0, Some("16")), (-0.35, Some("-0.35")),
            (f32::NAN, None), (f32::INFINITY, None), (f32::NEG_INFINITY, None),
        ] {
            let mut cmd = Command::new("unused");
            GameOptions { mip_bias: Some(offset), ..GameOptions::default() }.apply(&mut cmd);
            let (_, value) = cmd.get_envs().find(|(key, _)| *key == "LARP_MIP_BIAS").unwrap();
            assert_eq!(value, expected.map(OsStr::new));
        }
    }

    #[test]
    fn disabled_add_ons_clear_the_inherited_fallback() {
        let mut cmd = Command::new("unused");
        let alias = "LARP_XSTORE_LOCAL_DURABLE_IDS";
        cmd.env(alias, VICE_CITY).env("LARP_OWNED", ULTIMATE);
        GameOptions::default().apply(&mut cmd);
        for key in [alias, "LARP_OWNED"] {
            assert!(cmd.get_envs().any(|(k, value)| k == key && value.is_none()), "{key}");
        }
    }

    #[test]
    fn game_options_keep_each_choice_independent() {
        for language in SUPPORTED_GAME_LANGUAGES.iter().copied().chain(["unknown", ""]) {
            for workers in [0, 1, 5, 6, 7, 8, 9] {
                for flags in 0..8 {
                    let options = GameOptions {
                        game_language: language.into(),
                        allow_tearing: flags & 4 == 0,
                        ultimate_edition: flags & 1 != 0,
                        vice_city_pack: flags & 2 != 0,
                        subrender_workers: workers,
                        ..GameOptions::default()
                    };
                    let mut cmd = Command::new("unused");
                    options.apply(&mut cmd);
                    let get = |key: &str| cmd.get_envs().find(|(k, _)| *k == key).unwrap().1.and_then(OsStr::to_str);
                    let explicit = !matches!(language, "auto" | "unknown" | "");
                    assert_eq!(get("LARP_GAME_LANGUAGE"), explicit.then_some(language));
                    assert_eq!(get("LARP_NO_TEARING"), (flags & 4 != 0).then_some("1"));
                    let count = workers.clamp(5, 8).to_string();
                    assert_eq!(get("LARP_SUBRENDER_WORKERS"), (workers != 0).then_some(count.as_str()));
                    let ids = [None, Some("9PN4LLBR8RCH"), Some("9PLVSSH8849X"), Some("9PN4LLBR8RCH,9PLVSSH8849X")];
                    assert_eq!(get("LARP_OWNED"), ids[flags & 3]);
                }
            }
        }
    }
}
