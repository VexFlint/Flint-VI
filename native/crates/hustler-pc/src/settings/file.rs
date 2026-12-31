// VODKA Continued, 2026-12-28. Explain profile defaults in new Native settings files.
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
//! The settings file: an ini of `key = value` lines under `[section]`
//! headers, with `;` or `#` comments. Kept as its lines, so that a value
//! changed from the menu replaces only the value and every comment stays.

// VODKA Continued, 2026-12-26. Adapt skuzadev's value-only edits (ed4f9fb65) to native settings.
use larp_game::settings::{Page, SETTINGS, Setting, When};

pub(super) struct File {
    bom: bool,
    newline: &'static str,
    lines: Vec<String>,
}

/// One `key = value` line: its number (from 1), the key and the value,
/// trimmed, without an inline comment.
pub(super) struct Entry<'a> {
    pub(super) line: usize,
    pub(super) key: &'a str,
    pub(super) value: &'a str,
}

/// The key and the byte range of its value, excluding whitespace and comments.
fn entry(line: &str) -> Option<(&str, std::ops::Range<usize>)> {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = t.split_once('=')?;
    let value = value.trim_start();
    let start = line.len() - value.len();
    let value = value.split([';', '#']).next()?.trim_end();
    Some((key.trim(), start..start + value.len()))
}

/// The section a page's options are in.
pub(super) fn section(page: Page) -> &'static str {
    match page {
        Page::Picture => "picture",
        Page::Controller => "controller",
        Page::Untested => "untested",
    }
}

impl File {
    pub(super) fn parse(text: &str) -> File {
        let bom = text.starts_with('\u{feff}');
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        File {
            bom,
            newline: if text.contains("\r\n") { "\r\n" } else { "\n" },
            lines: text.lines().map(str::to_owned).collect(),
        }
    }

    /// Lines that are not entries, comments, blank or a section header.
    pub(super) fn strays(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            let t = l.trim();
            let plain = t.is_empty()
                || t.starts_with([';', '#'])
                || (t.starts_with('[') && t.ends_with(']'));
            (!plain && entry(l).is_none()).then_some(i + 1)
        })
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            entry(l).map(|(key, value)| Entry {
                line: i + 1,
                key,
                value: &l[value],
            })
        })
    }

    /// Update the last occurrence in place. Append missing keys to their
    /// section and missing sections to the end of the file.
    pub(super) fn set(&mut self, key: &str, value: &str, page: Page) {
        self.set_in(key, value, section(page));
    }

    pub(super) fn set_in(&mut self, key: &str, value: &str, section: &str) {
        for line in self.lines.iter_mut().rev() {
            if let Some((k, range)) = entry(line)
                && (k == key || (key == "anti_lag" && k == "antilag2"))
            {
                if k != key {
                    line.replace_range(range, value);
                    let at = line.find("antilag2").unwrap();
                    line.replace_range(at..at + 8, key);
                    return;
                }
                // With an empty value the comment starts exactly at the insertion point.
                if range.is_empty() && line[range.end..].starts_with([';', '#']) {
                    line.insert(range.end, ' ');
                }
                line.replace_range(range, value);
                return;
            }
        }
        let line = format!("{key} = {value}");
        let header = format!("[{section}]");
        match self.lines.iter().position(|l| l.trim() == header) {
            Some(start) => {
                // After the section's last entry, or its header.
                let end = self.lines[start + 1..]
                    .iter()
                    .position(|l| l.trim().starts_with('['))
                    .map_or(self.lines.len(), |n| start + 1 + n);
                let after = (start + 1..end)
                    .rev()
                    .find(|&i| entry(&self.lines[i]).is_some())
                    .unwrap_or(start);
                self.lines.insert(after + 1, line);
            }
            None => {
                self.lines.push(String::new());
                self.lines.push(header);
                self.lines.push(line);
            }
        }
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::from(if self.bom { "\u{feff}" } else { "" });
        text.push_str(&self.lines.join(self.newline));
        text.push_str(self.newline);
        text
    }
}

/// The values an option takes, for its comment and for a warning.
pub(super) fn values(setting: &Setting) -> String {
    let numbers: Vec<Option<i64>> = setting
        .choices
        .iter()
        .map(|c| c.text.parse::<i64>().ok().filter(|&n| n as f64 == c.value))
        .collect();
    let consecutive = numbers.len() > 4
        && numbers.iter().all(Option::is_some)
        && numbers
            .windows(2)
            .all(|w| w[1].unwrap() == w[0].unwrap() + 1);
    if consecutive {
        return format!(
            "default, {} to {}",
            setting.choices[0].text,
            setting.choices[setting.choices.len() - 1].text
        );
    }
    let mut out = String::from("default");
    for c in setting.choices {
        out.push_str(", ");
        out.push_str(c.text);
    }
    out
}

/// When a change takes effect, as the file's comments and the menu say it.
pub(super) fn when(when: When) -> String {
    match when {
        When::Now => "Takes effect at once.".into(),
        When::Reset => "Takes effect at once: the title makes its renderer's resources again.".into(),
        When::Start(why) => format!("Takes effect at the next start ({why})."),
    }
}

/// The file as it is written when there is none: every option at its
/// default, including any defaults supplied for this launch.
pub(super) fn default_text() -> String {
    let mut out = String::from(
        "; The settings of this game's PC version: those of the game's own graphics that its console version has no menu
; for, and ours.
;
; `default` uses the launcher's saved preference when supplied, otherwise the game or Native default.
; For example, Play native uses the active profile's HDR brightness. Without a saved value, the title sets it.
; An explicit choice here overrides that preference. Named environment variables still take priority.
; The log reports unknown keys and invalid values.
",
    );
    for page in [Page::Picture, Page::Untested, Page::Controller] {
        out.push('\n');
        match page {
            Page::Picture => out.push_str("; Settings whose effect was read in the title's code.\n"),
            Page::Controller => out.push_str("; Controller assignments for this computer.\n"),
            Page::Untested => out.push_str(
                "; Untested: settings the title reads whose effect on this host is not known. Quality levels:\n\
                 ; low, medium, high, ultra.\n",
            ),
        }
        out.push_str(&format!("[{}]\n", section(page)));
        for s in SETTINGS.iter().filter(|s| s.page == page && !s.at_launch() && !s.ini_only()) {
            out.push('\n');
            out.push_str(&format!("; {}. {}\n", s.label, s.about));
            let mut tail = format!("Values: {}. {}", values(s), when(s.when));
            if let Some(var) = s.env {
                tail.push_str(&format!(" {var} wins over it."));
            }
            out.push_str(&format!("; {tail}\n"));
            out.push_str(&format!("{} = default\n", s.key));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_updates_only_the_last_value_and_keeps_player_notes() {
        let text = concat!(
            "\u{feff}[picture]\r\nframe_generation = off ; earlier\r\n",
            "\tframe_generation\t=  4x\t# écran = 120 Hz\r\n",
            "first_person=on; keep\r\n",
        );
        let mut file = File::parse(text);
        file.set("frame_generation", "default", Page::Picture);
        file.set("first_person", "off", Page::Picture);
        let saved = file.text();
        assert_eq!(saved, text.replace("4x", "default").replace("=on", "=off"));
        let file = File::parse(&saved);
        let values: Vec<_> = file.entries().map(|e| e.value).collect();
        assert_eq!(values, ["off", "default", "off"]);
    }

    #[test]
    fn menu_fills_an_empty_value_without_joining_it_to_the_comment() {
        let mut file = File::parse("[picture]\nfirst_person =  ; note\n");
        file.set("first_person", "on", Page::Picture);
        file.set("first_person", "off", Page::Picture);
        assert_eq!(file.text(), "[picture]\nfirst_person =  off ; note\n");
    }
}
