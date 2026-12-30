// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/8cb94504c5146be37b8916d68f2817874227627f
//! Native changes own a complete button layout. With no native choice the
//! desktop profile supplies it, just as a seat without choices follows foot.
use super::*;
use crate::start::desktop::shortcuts::BUTTON_KEYS;
use hustler_input::remap::{self, Layout};

const EMPTY: Layout = [[0; 16]; 5];
const VALUES: [&str; 16] = [
    "cross / A",
    "circle / B",
    "square / X",
    "triangle / Y",
    "L1 / LB",
    "R1 / RB",
    "L2 / LT",
    "R2 / RT",
    "L3 / LS",
    "R3 / RS",
    "d-pad up",
    "d-pad down",
    "d-pad left",
    "d-pad right",
    "options / Menu",
    "touchpad click / View",
];

fn position(key: &str) -> Option<(usize, usize)> {
    key.strip_prefix("controller_remap_")?;
    BUTTON_KEYS.iter().enumerate().find_map(|(set, row)| {
        row.iter().position(|&k| k == key).map(|at| (set, at))
    })
}

pub(super) fn known(key: &str) -> bool {
    position(key).is_some()
}

fn read_layout(file: &file::File) -> Layout {
    let mut layout = EMPTY;
    for e in file.entries() {
        let Some((set, at)) = position(e.key) else { continue };
        let choice = VALUES.iter().position(|s| s.eq_ignore_ascii_case(e.value)).or_else(|| {
            let n = e.value.parse::<f64>().ok()?;
            (0..16).find(|&i| (i as f64 + 1.0 - n).abs() < 1e-4)
        });
        if let Some(i) = choice {
            layout[set][at] = i as u8 + 1;
        } else if e.value.eq_ignore_ascii_case("default") {
            layout[set][at] = 0;
        } else {
            tracing::warn!("settings: invalid controller button on line {}", e.line);
        }
    }
    layout
}

#[derive(Clone, Copy, Default)]
pub(super) struct Buttons {
    native: Layout,
    desktop: Option<Layout>,
}

impl Buttons {
    pub(super) fn load(file: &file::File, desktop: Option<Layout>) -> Self {
        Self { native: read_layout(file), desktop }
    }

    fn current(&self) -> Layout {
        if self.native == EMPTY { self.desktop.unwrap_or(EMPTY) } else { self.native }
    }

    fn bind(&self, seat: Option<usize>, action: usize, at: usize) -> Layout {
        let current = self.current();
        let next = moved(current, seat, action, at);
        if (0..next.len()).all(|set| remap::presses(&next, set) == remap::presses(&current, set)) {
            // Resetting an unchanged action must not stop desktop inheritance.
            self.native
        } else {
            next
        }
    }

    fn reset(&self, follow: bool) -> Result<Layout, String> {
        match (self.desktop, follow) {
            (None, true) => Err("No separate desktop layout.".into()),
            (Some(_), false) => Ok([std::array::from_fn(|i| i as u8 + 1); 5]),
            _ => Ok(EMPTY),
        }
    }

    pub(super) fn publish(&self) {
        remap::publish(&self.current());
    }

    fn save(&self, path: &Path, next: &Layout) -> std::io::Result<()> {
        let before = read(path)?;
        let mut file = file::File::parse(&before.clone().unwrap_or_else(file::default_text));
        if read_layout(&file) != self.native {
            return Err(std::io::Error::other("Controller layout changed on disk. Restart to load it."));
        }
        for (set, keys) in BUTTON_KEYS.iter().enumerate() {
            for (i, key) in keys.iter().enumerate() {
                let value = next[set][i];
                if self.native[set][i] != value {
                    let text = if value == 0 { "default" } else { VALUES[usize::from(value - 1)] };
                    file.set_in(key, text, "controller");
                }
            }
        }
        write(path, before.as_deref(), &file.text())
    }
}

pub(crate) fn has_desktop() -> bool {
    state().as_ref().is_some_and(|s| s.buttons.desktop.is_some())
}

pub(crate) fn layout() -> Layout {
    state().as_ref().map_or(EMPTY, |s| s.buttons.current())
}

// As in Normal, split the seats before making a change. Move the displaced
// action back onto the old button(s) so a swap cannot strand it.
fn moved(mut next: Layout, seat: Option<usize>, action: usize, at: usize) -> Layout {
    let foot = remap::presses(&next, 0).map(|to| to as u8 + 1);
    for row in &mut next[1..] {
        if *row == [0; 16] {
            *row = foot;
        }
    }
    for set in 0..next.len() {
        if seat.is_some_and(|s| s != set) {
            continue;
        }
        let presses = remap::presses(&next, set);
        let before = presses[at];
        let mut assign = |from: usize, to: usize| {
            next[set][from] = if set == 0 && from == to { 0 } else { to as u8 + 1 };
        };
        for (from, &to) in presses.iter().enumerate() {
            if from != at && to == action {
                assign(from, if before == action { from } else { before });
            }
        }
        if before != action {
            assign(at, action);
        }
    }
    next
}

fn change(edit: impl FnOnce(&Buttons) -> Result<Layout, String>) -> Result<(), String> {
    let _one = SAVE.lock().unwrap_or_else(PoisonError::into_inner);
    let (buttons, path) = {
        let guard = state();
        let s = guard.as_ref().ok_or("Settings unavailable.")?;
        if s.unread.is_some() {
            return Err("Cannot read settings.ini.".into());
        }
        (s.buttons, s.path.clone())
    };
    let next = edit(&buttons)?;
    if next == buttons.native {
        return Ok(());
    }
    buttons.save(&path, &next).map_err(|e| e.to_string())?;
    if let Some(s) = state().as_mut() {
        s.buttons.native = next;
        s.buttons.publish();
    }
    Ok(())
}

pub(crate) fn bind(seat: Option<usize>, action: usize, at: usize) -> Result<(), String> {
    change(|buttons| Ok(buttons.bind(seat, action, at)))
}

pub(crate) fn reset(follow: bool) -> Result<(), String> {
    change(|buttons| buttons.reset(follow))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_and_standalone_profiles_cannot_clear_buttons_by_following_themselves() {
        let file = file::File::parse("controller_remap_cross=4");
        let shared = Buttons::load(&file, None);
        assert!(shared.reset(true).is_err());
        assert_eq!(shared.current()[0][0], 4);
        assert_eq!(shared.reset(false).unwrap(), EMPTY);
        let separate = Buttons::load(&file, Some(EMPTY));
        assert_eq!(separate.reset(true).unwrap(), EMPTY);
        assert_eq!(separate.reset(false).unwrap()[0][0], 1);
    }

    #[test]
    fn choosing_the_current_button_does_not_pin_the_desktop_layout() {
        let mut desktop = EMPTY;
        desktop[0][0] = 4;
        desktop[0][3] = 1;
        let buttons = Buttons { desktop: Some(desktop), native: EMPTY };
        assert_eq!(buttons.bind(Some(0), 0, 3), EMPTY);
        assert_eq!(buttons.bind(None, 15, 15), EMPTY);
        assert_ne!(buttons.bind(Some(1), 0, 0), EMPTY);
    }

    #[test]
    fn a_swap_freezes_the_other_seats_and_shared_actions_move_in_every_seat() {
        let mut start = EMPTY;
        start[0][0] = 4;
        start[0][3] = 1;
        start[2][4] = 6;
        let next = moved(start, Some(0), 0, 2);
        assert_eq!(remap::presses(&next, 0)[..4], [3, 1, 0, 2]);
        for seat in 1..5 {
            assert_eq!(remap::presses(&start, seat), remap::presses(&next, seat));
        }
        let all = moved(next, None, 15, 7);
        for seat in 0..5 {
            assert_eq!(remap::presses(&all, seat)[7], 15);
            assert_eq!(remap::presses(&all, seat)[15], 7);
        }
    }

    #[test]
    fn invalid_values_do_not_hide_valid_lines_and_a_stale_save_changes_nothing() {
        let mut text = String::from("[controller]\r\n; keep\r\nother = kept\r\n");
        for (i, key) in BUTTON_KEYS[0].iter().enumerate() {
            text.push_str(&format!("{key}={}\r\n{key}=invalid\r\n", i + 1));
        }
        let buttons = Buttons::load(&file::File::parse(&text), None);
        assert_eq!(buttons.native[0], std::array::from_fn(|i| i as u8 + 1));
        let path = std::env::temp_dir().join(format!("native-pad-{}.ini", std::process::id()));
        let mut file = std::fs::File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file, text.as_bytes()).unwrap();
        drop(file);
        let next = moved(buttons.current(), Some(0), 3, 0);
        buttons.save(&path, &next).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("; keep\r\nother = kept\r\n"));
        assert_eq!(read_layout(&file::File::parse(&saved)), next);
        assert!(buttons.save(&path, &EMPTY).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        std::fs::remove_file(path).unwrap();
    }
}
