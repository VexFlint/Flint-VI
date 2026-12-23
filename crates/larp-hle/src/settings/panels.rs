//! The overlay settings (F9 and F10). They share the PanelScale target's live,
//! out-of-block routing. The key selects the individual panel property.

use super::Setting;
use larp_gpu::overlay::{self, PanelPosition};

pub(super) fn apply(def: &Setting, value: Option<f64>) {
    let value = value.unwrap_or_else(|| {
        def.choices.iter().find(|c| Some(c.text) == def.layer_default()).unwrap().value
    });
    let percent = (value * 100.0).round() as u32;
    match def.key {
        "panel_position" => overlay::ask_panel_position(PanelPosition::from_index(value as u32)),
        "overlay_opacity" => overlay::ask_overlay_opacity(percent),
        "menu_scale" => overlay::ask_menu_scale(percent),
        "panel_scale" => overlay::ask_panel_scale(percent),
        _ => unreachable!("unknown panel property"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SETTINGS, Target, parse, parse_panel_scale_env};

    #[test]
    fn positions_in_the_file_match_the_overlay() {
        let def = SETTINGS.iter().find(|s| s.key == "panel_position").unwrap();
        let positions = def.choices.iter().map(|c| (c.text, PanelPosition::from_index(c.value as u32)));
        assert_eq!(positions.collect::<Vec<_>>(), [
            ("top-left", PanelPosition::TopLeft),
            ("top-right", PanelPosition::TopRight),
            ("bottom-left", PanelPosition::BottomLeft),
            ("bottom-right", PanelPosition::BottomRight),
        ]);
    }

    #[test]
    fn percentage_ranges_and_all_file_choices_are_unambiguous() {
        for def in SETTINGS.iter().filter(|s| s.target == Target::PanelScale && s.key != "panel_scale") {
            assert_eq!(parse(def, "default"), Some(None));
            assert_eq!(parse(def, "unknown"), None);
            assert!(def.choices.iter().any(|c| Some(c.text) == def.layer_default()));
            for (i, choice) in def.choices.iter().enumerate() {
                assert_eq!(parse(def, choice.text), Some(Some(i)));
            }
            if def.key == "panel_position" {
                assert_eq!(parse(def, "middle"), None);
                continue;
            }
            let (lo, hi) = if def.key == "menu_scale" { (75, 115) } else { (40, 100) };
            for n in lo..=hi {
                let factor = f64::from(n) / 100.0;
                for text in [format!("{n}"), format!("{n}%"), factor.to_string()] {
                    assert_eq!(parse_panel_scale_env(&text, lo, hi), Some(factor));
                }
                assert_eq!(parse(def, &format!("{n}%")).is_some(), n % 5 == 0);
            }
            for text in [format!("{}%", lo - 1), format!("{}", hi + 1), "NaN".into(), "inf".into()] {
                assert_eq!(parse_panel_scale_env(&text, lo, hi), None);
            }
        }
    }
}
