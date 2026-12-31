//! Flint's options in PengVIn's words, and back.
//!
//! `settings.ini` holds the player's choices for both engines. PengVIn gets them in a
//! config file of Flint's own, with every default spelled out, so an option left alone
//! means the same in both. What the player changes in PengVIn's in-game menu lands in
//! that file; [`read_back`] turns it into Flint's choices again. A row only says how a
//! choice is written. The way back is a search over the option's choices, so the two
//! directions cannot disagree.
use crate::settings::{DEFAULT, SETTINGS, Values};
use anyhow::{Context, Result};
use serde_json::{Map, Value as Json, json};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table};

/// What the choices are read from while a row is written.
pub(super) struct Look<'a> {
    pub saved: &'a Values,
    pub pins: &'a Values,
    pub series_x: bool,
    /// `hardware::architecture`.
    pub card: &'a str,
}

impl Look<'_> {
    fn get(&self, key: &str) -> &str {
        self.pins.get(key).or_else(|| self.saved.get(key)).map_or(DEFAULT, String::as_str)
    }
    fn on(&self, key: &str, default: bool) -> Json {
        json!(match self.get(key) {
            "on" => true,
            "off" => false,
            _ => default,
        })
    }
    /// The choice's number, with `100%` as 1.
    fn number(&self, key: &str) -> Option<f64> {
        let text = self.get(key);
        match text.strip_suffix('%') {
            Some(percent) => Some(percent.parse::<f64>().ok()? / 100.0),
            None => text.parse().ok(),
        }
    }
    fn radeon(&self) -> bool {
        self.card.starts_with("rdna") || self.card == "unknown"
    }
}

/// One option, or a few that only make sense together.
pub(super) struct Row {
    pub ours: &'static [&'static str],
    pub theirs: &'static [&'static str],
    /// A value for each of `theirs`. Null leaves the key to PengVIn, which then follows the console.
    write: fn(&Look) -> Vec<Json>,
}

macro_rules! row {
    ([$($ours:literal),+] => [$($theirs:literal),+], $write:expr) => {
        Row { ours: &[$($ours),+], theirs: &[$($theirs),+], write: $write }
    };
}

pub(super) const ROWS: &[Row] = &[
    row!(["display_mode"] => ["display.fullscreen"], |l| vec![json!(l.get("display_mode") != "windowed")]),
    row!(["frame_rate"] => ["display.frame_interval"], |l| {
        let fps = l.number("frame_rate").filter(|fps| *fps > 0.0).unwrap_or(120.0);
        vec![json!((1_000_000.0 / fps).round() / 1000.0)]
    }),
    row!(["upscaler"] => ["display.upscaler"], |l| {
        let fsr = if matches!(l.card, "rdna2" | "rdna3" | "rdna4") { "fsr4" } else { "fsr3" };
        vec![json!(match l.get("upscaler") {
            // Off leaves the game's own upscaler in both.
            "off" => "title",
            "dlss" => "dlss",
            "xess" => "xess",
            DEFAULT if !l.radeon() => "dlss",
            _ => fsr,
        })]
    }),
    row!(["upscaler_mode"] => ["display.upscaler_quality"], |l| {
        vec![json!(match l.get("upscaler_mode") {
            DEFAULT if l.series_x => "performance".into(),
            DEFAULT => "quality".into(),
            mode => mode.replace(' ', "_"),
        })]
    }),
    row!(["upscaler_sharpening"] => ["display.fsr_sharpness"], |l| {
        vec![json!(if l.get("upscaler_sharpening") == "off" { 0.0 } else { l.number("upscaler_sharpening").unwrap_or(0.2) })]
    }),
    row!(["frame_generation", "frame_generator"] => ["display.frame_generation", "display.frame_generation_frames"], |l| {
        let Some(frames) = l.get("frame_generation").strip_suffix('x').and_then(|n| n.parse::<u32>().ok()) else {
            return vec![json!("off"), Json::Null];
        };
        let generator = match l.get("frame_generator") {
            "dlss" => "full",
            "xess" => "xefg",
            DEFAULT if !l.radeon() => "full",
            _ => "fsr",
        };
        vec![json!(generator), json!(frames)]
    }),
    row!(["ray_regeneration"] => ["display.ray_regeneration"], |l| vec![l.on("ray_regeneration", false)]),
    row!(["neural_rendering"] => ["display.neural_rendering"], |l| vec![l.on("neural_rendering", false)]),
    row!(["hdr"] => ["display.hdr"], |l| vec![l.on("hdr", false)]),
    row!(["hdr_peak_brightness"] => ["display.hdr_peak"], |l| vec![json!(l.number("hdr_peak_brightness"))]),
    row!(["hdr_paper_white"] => ["display.hdr_ui_white"], |l| vec![json!(l.number("hdr_paper_white").unwrap_or(150.0))]),
    row!(["gamma"] => ["display.gamma"], |l| vec![json!(l.number("gamma").map(|v| v as i64))]),
    row!(["full_reflections"] => ["display.full_reflections"], |l| vec![l.on("full_reflections", false)]),
    row!(["depth_of_field"] => ["display.depth_of_field"], |l| vec![l.on("depth_of_field", true)]),
    row!(["vignette"] => ["display.vignette"], |l| vec![l.on("vignette", true)]),
    row!(["heat_haze"] => ["display.heat_haze"], |l| vec![l.on("heat_haze", true)]),
    // PengVIn has the filter only whole.
    row!(["color_filter"] => ["display.colour_filter"], |l| vec![json!(l.number("color_filter").is_some_and(|v| v >= 0.5))]),
    row!(["frame_warp"] => ["display.frame_warp"], |l| vec![l.on("frame_warp", false)]),
    row!(["anti_lag", "reflex"] => ["display.frame_start"], |l| {
        // Left alone, each engine picks what is best for the card.
        vec![match (l.radeon(), l.get("anti_lag"), l.get("reflex")) {
            (true, "on", _) => json!("anti_lag"),
            (false, _, "on" | "boost") => json!("reflex"),
            (true, "off", _) | (false, _, "off") => json!("off"),
            _ => Json::Null,
        }]
    }),
    row!(["texture_detail"] => ["display.texture_detail"], |l| {
        vec![json!(match l.get("texture_detail") {
            "1 level down" => "half",
            "2 levels down" => "quarter",
            _ => "full",
        })]
    }),
    row!(["taa"] => ["display.anti_aliasing"], |l| {
        vec![match l.get("taa") {
            "0" => json!("off"),
            "1" => json!("taa"),
            "2" => json!("taa2"),
            _ => Json::Null,
        }]
    }),
    row!(["first_person_fov"] => ["display.fov_first_person_foot", "display.fov_first_person_vehicle"], |l| {
        let fov = json!(l.number("first_person_fov").map(|v| v as i64));
        vec![fov.clone(), fov]
    }),
    // As in Vodka: a distance set by itself wins over the overall draw distance.
    row!(["draw_scale", "lod_scale", "grass_lod"] => ["graphics.lod_scale", "graphics.grass_lod", "display.small_objects"], |l| {
        let scale = l.number("draw_scale").filter(|scale| *scale != 1.0);
        let grass = if l.series_x { 1.0 } else { 0.8 };
        let small = match scale {
            Some(s) if s <= 0.5 => "fewest",
            Some(s) if s < 0.8 => "fewer",
            _ => "default",
        };
        vec![
            json!(l.number("lod_scale").or(scale)),
            json!(l.number("grass_lod").or(scale.map(|s| (s * grass * 1000.0).round() / 1000.0))),
            json!(small),
        ]
    }),
    row!(["perf_overlay"] => ["display.perf_hud"], |l| {
        // `mini` has no 1% low, which Flint's simple panel shows.
        vec![json!(match l.get("perf_overlay") {
            "simple" => "fps",
            "full" => "full",
            _ => "off",
        })]
    }),
    row!(["panel_position"] => ["display.perf_hud_corner"], |l| {
        vec![json!(match l.get("panel_position") {
            DEFAULT => PANEL_CORNER.into(),
            corner => corner.replace("center", "middle").replace('-', "_"),
        })]
    }),
    row!(["panel_scale"] => ["display.perf_hud_scale"], |l| vec![json!(l.number("panel_scale").unwrap_or(1.0))]),
    row!(["overlay_opacity"] => ["display.perf_hud_background"], |l| vec![json!(l.number("overlay_opacity").unwrap_or(0.8))]),
    row!(["directional_shadow_quality"] => ["graphics.sun_shadow_quality"], |l| vec![field(l, "directional_shadow_quality")]),
    row!(["vrs_enabled"] => ["graphics.coarse_shading"], |l| vec![field(l, "vrs_enabled")]),
];

const PANEL_CORNER: &str = "top_left";

/// Fields of the game's own settings block that both engines write, under the same name
/// and at the same place in it.
pub(super) const FIELDS: &[&str] = &[
    "global_illumination_quality", "lighting_quality", "local_shadow_quality", "mirror_quality",
    "particle_quality", "reflection_quality", "subsurface_scatter_quality", "tessellation", "texture_quality",
    "alpha_transmission", "bvh_quality", "damage_models_enabled", "decal_quality", "decoration_resolution_shift",
    "deepsurface_quality", "directional_screen_space_shadow_quality", "fur_display_quality",
    "hair_gpu_memory_budget", "hair_simulation_quality", "max_tex_upgrades_per_frame", "texture_streaming_quality",
    "motion_blur", "motion_blur_limit", "motion_blur_scale", "pom_quality", "rt_directional_shadows",
    "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows", "shadow_alpha_shadow_quality",
    "shadow_alpha_tinted_shadows", "shadow_grass_shadows", "shadow_long_shadows", "shadow_particle_shadows",
    "shadow_soft_shadows", "ssro_sample_count", "transfer_queues_enabled", "tree_quality",
    "tree_tessellation_enabled", "imposter_quality", "vehicle_lod_bias", "vehicle_max_texture_quality",
    "vehicle_hd_count", "volumetrics_lighting_quality", "volumetrics_raymarch_resolution_unclamped",
    "water_lighting_quality", "water_reflection_res_x", "water_reflection_res_y", "water_reflection_ssr",
    "water_simulation_quality", "water_surface_wave_sim_quality", "water_tessellation_quality",
    "weapon_max_texture_quality", "world_height_shadow_quality", "timecycle_quality", "manual_mip_bias",
];

/// These PengVIn reads as numbers with a fraction, and TOML tells `2` from `2.0`.
const FRACTIONS: &[&str] = &[
    "directional_screen_space_shadow_quality", "motion_blur_limit", "motion_blur_scale", "vehicle_lod_bias",
    "world_height_shadow_quality", "manual_mip_bias",
];

fn field(look: &Look, key: &str) -> Json {
    match look.get(key) {
        DEFAULT => Json::Null,
        "on" => json!(true),
        "off" => json!(false),
        text => match text.parse::<f64>() {
            Ok(number) if FRACTIONS.contains(&key) => json!(number),
            Ok(number) => json!(number as i64),
            Err(_) => json!(text),
        },
    }
}

/// Whether PengVIn has an equal for this option.
pub(crate) fn supported(key: &str) -> bool {
    key == "resolution" || FIELDS.contains(&key) || ROWS.iter().any(|row| row.ours.contains(&key))
}

/// Every key Flint writes, with the options it comes from.
fn all(look: &Look) -> Vec<(Vec<&'static str>, Vec<(String, Json)>)> {
    let rows = ROWS.iter().map(|row| {
        let values = (row.write)(look);
        debug_assert_eq!(values.len(), row.theirs.len());
        (row.ours.to_vec(), row.theirs.iter().map(|key| (*key).to_owned()).zip(values).collect())
    });
    let fields = FIELDS.iter().map(|key| (vec![*key], vec![(format!("graphics.{key}"), field(look, key))]));
    rows.chain(fields).collect()
}

/// The keys of options pinned for this launch.
pub(super) fn pinned(look: &Look) -> Vec<(String, Json)> {
    let rows = all(look).into_iter().filter(|(ours, _)| ours.iter().any(|key| look.pins.contains_key(*key)));
    rows.flat_map(|(_, theirs)| theirs).filter(|(_, value)| !value.is_null()).collect()
}

fn same(a: &Json, b: &Json) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 0.002,
        _ => a == b,
    }
}

fn current(document: &DocumentMut, key: &str) -> Json {
    let mut item = document.as_item();
    for name in key.split('.') {
        match item.get(name) {
            Some(inner) => item = inner,
            // PengVIn takes these three out of the file when they are on.
            None if matches!(key, "display.vignette" | "display.depth_of_field" | "display.heat_haze") => return json!(true),
            None => return Json::Null,
        }
    }
    let number = item.as_integer().map(|v| json!(v)).or_else(|| item.as_float().map(|v| json!(v)));
    number
        .or_else(|| item.as_bool().map(|v| json!(v)))
        .or_else(|| item.as_str().map(|v| json!(v)))
        .unwrap_or(Json::Null)
}

fn put(document: &mut DocumentMut, key: &str, value: &Json) -> Result<()> {
    let (table, leaf) = key.split_once('.').context("a key without its table")?;
    let table = document
        .entry(table)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .with_context(|| format!("{table} is not a table"))?;
    let value = match value {
        Json::Null => {
            table.remove(leaf);
            return Ok(());
        }
        Json::Bool(on) => toml_edit::value(*on),
        Json::String(text) => toml_edit::value(text),
        Json::Number(number) if number.is_i64() || number.is_u64() => toml_edit::value(number.as_i64().unwrap_or_default()),
        Json::Number(number) => toml_edit::value(number.as_f64().unwrap_or_default()),
        _ => anyhow::bail!("{key} has no plain value"),
    };
    table.insert(leaf, value);
    Ok(())
}

fn sent(path: &Path) -> Result<Map<String, Json>> {
    let text = crate::settings::read_optional(&path.with_extension("sent.json"))?;
    // Without it every key counts as new, so Flint's choices are written again.
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn remember(path: &Path, sent: &Map<String, Json>) -> Result<()> {
    crate::settings::atomic_write(&path.with_extension("sent.json"), &serde_json::to_vec_pretty(sent)?)
}

fn document(path: &Path) -> Result<DocumentMut> {
    crate::settings::read_optional(path)?.parse().with_context(|| format!("Reading {}", path.display()))
}

/// Write the choices, only the keys whose choice changed since the last time: a value the
/// game's menu set and Flint has no choice for stays until the player picks another here.
/// `extra` are keys without a choice of ours in the way back.
pub(super) fn write(path: &Path, look: &Look, extra: &[(&str, Json)]) -> Result<()> {
    let mut document = document(path)?;
    let mut sent = sent(path)?;
    let extra = extra.iter().map(|(key, value)| ((*key).to_owned(), value.clone()));
    for (key, value) in all(look).into_iter().flat_map(|(_, theirs)| theirs).chain(extra) {
        if !sent.get(&key).is_some_and(|before| same(before, &value)) {
            put(&mut document, &key, &value)?;
            sent.insert(key, value);
        }
    }
    crate::settings::atomic_write(path, document.to_string().as_bytes())?;
    remember(path, &sent)
}

/// The choices the player made in PengVIn's menu since [`write`]. Call it before anything
/// is written again. Reading twice gives nothing the second time.
pub(super) fn read_back(path: &Path, look: &Look) -> Result<Values> {
    let mut sent = sent(path)?;
    let mut changes = Values::new();
    if sent.is_empty() {
        return Ok(changes);
    }
    let document = document(path)?;
    for (ours, theirs) in all(look) {
        let now: Vec<(&String, Json)> = theirs.iter().map(|(key, _)| (key, current(&document, key))).collect();
        if now.iter().all(|(key, value)| sent.get(*key).is_none_or(|before| same(before, value))) {
            continue;
        }
        if ours.iter().any(|key| look.pins.contains_key(*key)) {
            continue;
        }
        if let Some(found) = matching(&ours, look, &now) {
            changes.extend(found);
            sent.extend(now.into_iter().map(|(key, value)| (key.clone(), value)));
        }
    }
    if !changes.is_empty() {
        remember(path, &sent)?;
    }
    Ok(changes)
}

/// Choices of `ours` that would write `now`, with as few of them changed as possible.
fn matching(ours: &[&'static str], look: &Look, now: &[(&String, Json)]) -> Option<Values> {
    let mut tries: Vec<Values> = vec![Values::new()];
    for key in ours {
        let def = SETTINGS.iter().find(|def| def.key == *key)?;
        let choices = def.choices.iter().map(|choice| choice.text).chain([DEFAULT]);
        let more: Vec<Values> = choices
            .filter(|choice| *choice != look.get(key))
            .flat_map(|choice| {
                tries.iter().map(move |before| {
                    let mut next = before.clone();
                    next.insert((*key).into(), choice.into());
                    next
                })
            })
            .collect();
        tries.extend(more);
    }
    tries.sort_by_key(Values::len);
    tries.into_iter().filter(|attempt| !attempt.is_empty()).find(|attempt| {
        let mut saved = look.saved.clone();
        saved.extend(attempt.clone());
        let look = Look { saved: &saved, ..*look };
        let wrote = all(&look).into_iter().find(|(keys, _)| keys == ours).map(|(_, theirs)| theirs).unwrap_or_default();
        wrote.len() == now.len() && wrote.iter().zip(now).all(|((_, wrote), (_, now))| same(wrote, now))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look<'a>(saved: &'a Values, pins: &'a Values) -> Look<'a> {
        Look { saved, pins, series_x: true, card: "rdna4" }
    }

    fn written(saved: &Values) -> Map<String, Json> {
        all(&look(saved, &Values::new())).into_iter().flat_map(|(_, theirs)| theirs).collect()
    }

    /// Options PengVIn has no equal for. A new option must be put here or in the table.
    const VODKA_ONLY: &[&str] = &[
        "hdr_black_level", "hdr_brightness", "frame_pacing", "upscaler_sharpener", "ray_reconstruction",
        "raw_reflections", "neural_rendering_scale", "neural_rendering_passes", "neural_rendering_style",
        "neural_rendering_strength", "neural_rendering_detail", "neural_rendering_local_tone",
        "neural_rendering_skin_detail", "neural_rendering_auto_mask", "neural_rendering_preset", "frame_warp_reach",
        "texture_sharpness", "anisotropic_filtering", "shadow_smoothing", "first_person", "first_person_key",
        "aim_vignette", "dark_edges", "crowd_density", "traffic_density", "scaling_mode", "sync_interval", "menu_key",
        "menu_scale", "panel_key", "perf_alerts",
    ];

    #[test]
    fn every_option_has_a_row_or_is_known_as_vodkas() {
        for def in SETTINGS {
            let vodka = VODKA_ONLY.contains(&def.key)
                || def.key.starts_with("controller_") || def.key.contains("_stick_")
                || def.key == "rain_fix"
                || (def.page == crate::settings::Page::Untested && !supported(def.key));
            assert!(vodka != supported(def.key), "{}", def.key);
        }
        for key in FIELDS.iter().chain(ROWS.iter().flat_map(|row| row.ours)) {
            assert!(SETTINGS.iter().any(|def| def.key == *key), "{key} is not an option of Flint's");
        }
    }

    #[test]
    fn defaults_are_spelled_out() {
        let plain = written(&Values::new());
        for (key, value) in [
            ("display.fullscreen", json!(true)), ("display.frame_interval", json!(8.333)),
            ("display.upscaler", json!("fsr4")), ("display.upscaler_quality", json!("performance")),
            ("display.frame_generation", json!("off")), ("display.ray_regeneration", json!(false)),
            ("display.perf_hud_background", json!(0.8)), ("graphics.lod_scale", Json::Null),
        ] {
            assert_eq!(plain[key], value, "{key}");
        }
    }

    #[test]
    fn every_choice_comes_back_as_it_went() {
        let none = Values::new();
        for def in SETTINGS.iter().filter(|def| supported(def.key) && def.key != "resolution") {
            for choice in def.choices {
                let mut saved = Values::from([(def.key.to_owned(), choice.text.to_owned())]);
                // A generator says nothing while frame generation is off.
                if def.key == "frame_generator" {
                    saved.insert("frame_generation".into(), "2x".into());
                }
                let temp = tempfile::tempdir().unwrap();
                let file = temp.path().join("pengvin.toml");
                write(&file, &look(&none, &none), &[]).unwrap();
                // The game's menu writes the values this choice stands for.
                let mut document = document(&file).unwrap();
                for (key, value) in written(&saved) {
                    put(&mut document, &key, &value).unwrap();
                }
                std::fs::write(&file, document.to_string()).unwrap();
                let back = read_back(&file, &look(&none, &none)).unwrap();
                assert_eq!(written(&back), written(&saved), "{} = {}", def.key, choice.text);
                assert!(read_back(&file, &look(&back, &none)).unwrap().is_empty(), "{} read twice", def.key);
            }
        }
    }

    #[test]
    fn the_last_change_wins_and_unknown_values_stay() {
        let none = Values::new();
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("pengvin.toml");
        std::fs::write(&file, "# mine\n[display]\nmonitor = \"DP-1\"\nframe_interval = 10.0\n").unwrap();
        write(&file, &look(&none, &none), &[("display.output", json!("1920x1080"))]).unwrap();
        let edit = |from: &str, to: &str| {
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains(from), "{from} in {text}");
            std::fs::write(&file, text.replace(from, to)).unwrap();
        };
        assert!(std::fs::read_to_string(&file).unwrap().starts_with("# mine\n[display]\nmonitor = \"DP-1\""));
        // 75 FPS is no choice of Flint's: it stays, and Flint's own is as it was.
        edit("frame_interval = 8.333", "frame_interval = 13.333");
        // PengVIn takes the key out when the effect is on, and puts it in when it is off.
        edit("vignette = true", "vignette = false");
        let back = read_back(&file, &look(&none, &none)).unwrap();
        assert_eq!(back, Values::from([("vignette".into(), "off".into())]));
        write(&file, &look(&back, &none), &[]).unwrap();
        edit("frame_interval = 13.333", "frame_interval = 13.333");
        edit("vignette = false\n", "");
        let on = read_back(&file, &look(&back, &none)).unwrap();
        assert_eq!(on, Values::from([("vignette".into(), "on".into())]));
        // Another choice in Flint replaces the game's own value.
        let sixty = Values::from([("frame_rate".into(), "60".into())]);
        write(&file, &look(&sixty, &none), &[]).unwrap();
        edit("frame_interval = 16.667", "frame_interval = 16.667");
        // A pinned option is not taken from the file.
        edit("upscaler = \"fsr4\"", "upscaler = \"xess\"");
        let pins = Values::from([("upscaler".into(), "fsr".into())]);
        assert!(read_back(&file, &look(&sixty, &pins)).unwrap().is_empty());
    }

    /// Asks the real program: `FLINT_PENGVIN=/path/to/pengvin cargo test -- --ignored pengvin_takes`.
    #[test]
    #[ignore = "needs the PengVIn program"]
    fn pengvin_takes_every_choice() {
        let program = std::env::var_os("FLINT_PENGVIN").expect("FLINT_PENGVIN");
        let none = Values::new();
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("pengvin.toml");
        let most = SETTINGS.iter().map(|def| def.choices.len()).max().unwrap();
        for index in 0..most {
            let mut saved = Values::new();
            for def in SETTINGS.iter().filter(|def| supported(def.key) && def.key != "resolution") {
                let choice = def.choices.get(index).or(def.choices.last()).unwrap();
                saved.insert(def.key.into(), choice.text.into());
            }
            write(&file, &look(&saved, &none), &[("graphics.preset", Json::Null)]).unwrap();
            let out = std::process::Command::new(&program)
                .args(["run", "--dry-run", "--json", "--config"]).arg(&file).output().unwrap();
            let plan: Json = serde_json::from_slice(&out.stdout).unwrap();
            assert!(plan["config"].is_object(), "choice {index}: {plan}");
            let entries = plan["config"]["entries"].as_array().unwrap();
            for (key, value) in written(&saved).into_iter().filter(|(_, value)| !value.is_null()) {
                let entry = entries.iter().find(|entry| entry["key"] == *key).unwrap_or_else(|| panic!("{key} unknown"));
                assert!(same(&entry["value"], &value), "{key}: {} for {value}", entry["value"]);
            }
        }
    }
}
