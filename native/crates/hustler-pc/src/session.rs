// VODKA Continued, 2026-12-28. Count saved Render scale with the other Native options.
// VODKA Continued, 2026-12-28. Separate saved and fixed settings as in Normal's startup report (ce75e9b6).
//! What the launcher reads of a session. When the game has ended, it looks through the log for which version ran, with which console's settings, how fast
//! it was and what stopped it, and shows that. It knows the words of the programs it was first made for: the lines here have them, and must keep them.
//! (What else there is to know the log says in its own words.)
use std::path::Path;
use std::time::Duration;

use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

use crate::system::Game;

/// Under this name it looks for figures.
const NAME: &str = "larp_gpu::host";
/// By these words it knows that the card was lost.
pub(crate) const LOST: &str = "host GPU device removed";

/// A line of the log's head: what it is about, and what there is to know. (Lines without a time are the head's.)
fn head(about: &str, text: &str) {
    eprintln!("{}", line(about, text));
}

fn line(about: &str, text: &str) -> String {
    format!("{about:<15}{text}")
}

/// A session of this game begins, with the player's things in `data`.
pub(crate) fn begins(game: &Game, data: &Path) {
    head("console", game.model);
    head("title", &format!("{:08X}, storage {}/storage ({} MB)", game.id, data.display(), game.storage_bytes >> 20));
    // (A sum over all of the program takes a moment, for which nobody has to wait.)
    let sums_up = || {
        if let Some(text) = program() {
            head("exe", &text);
        }
    };
    let _ = std::thread::Builder::new().name("program's sum".into()).spawn(sums_up);
}

/// The program's file. Its sum is how the launcher tells versions apart.
fn program() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    let bytes = std::fs::read(&path).ok()?;
    let sum: String = sum(&bytes)?.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(format!("{} {} bytes, SHA-256 {sum}", path.file_name()?.display(), bytes.len()))
}

/// SHA-256, which Windows has.
fn sum(bytes: &[u8]) -> Option<[u8; 32]> {
    let mut sum = [0; 32];
    // SAFETY: a plain calculation over bytes of ours, into a place of ours.
    let answer = unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, bytes.as_ptr(), bytes.len().try_into().ok()?, sum.as_mut_ptr(), sum.len() as u32)
    };
    (answer == 0).then_some(sum)
}

/// The first list is the player's file. Other sources follow the launcher's
/// semicolon delimiter so a fixed value cannot masquerade as a saved choice.
#[derive(Default)]
pub(crate) struct Settings {
    pub total: usize,
    pub saved: Vec<String>,
    pub desktop: Vec<String>,
    pub fixed: Vec<String>,
    pub output: Option<String>,
}

impl Settings {
    pub(crate) fn report(&self, file: &Path) {
        head("settings", &self.options(file));
        let output = self.output.as_deref().unwrap_or("the title's own, its saved setting");
        head("resolution", &format!("the title's output size this run: {output}"));
    }

    fn options(&self, file: &Path) -> String {
        let mut text = if self.saved.is_empty() {
            format!("{}: no active choices in the file", file.display())
        } else {
            format!("{}: {} of {} options set: {}", file.display(), self.saved.len(), self.total, self.saved.join(", "))
        };
        for (label, entries) in [
            ("desktop defaults", &self.desktop),
            ("fixed by the environment", &self.fixed),
        ] {
            if !entries.is_empty() {
                text += &format!("; {label}: {}", entries.join(", "));
            }
        }
        text
    }
}

/// How many bytes NVIDIA's driver has for this program's programs (0: nobody has told it).
pub(crate) fn room_for_programs(bytes: u32) {
    const UNTOLD: u32 = 512 << 20;
    head("nvidia", &format!("shader heap: {} MiB, from the driver profile", if bytes == 0 { UNTOLD } else { bytes } >> 20));
}

/// Some seconds of play: how long each of their frames took (milliseconds), how long all of them, how many draws they had; and of the card's memory
/// what is in use, how much there is, and what lies beside it (bytes).
pub(crate) fn figures(times: &mut [f32], all: Duration, draws: u64, memory: Option<[u64; 3]>) {
    for line in rate(times, all, draws).into_iter().flatten().chain(memory.map(in_use)) {
        tracing::info!(target: NAME, "{line}");
    }
}

/// (The times come before the rate they belong to.)
fn rate(times: &mut [f32], all: Duration, draws: u64) -> Option<[String; 2]> {
    let (n, last) = (times.len(), times.len().checked_sub(1)?);
    times.sort_by(f32::total_cmp);
    let at = |hundredths: usize| times[(last * hundredths + 50) / 100];
    let (seconds, each) = (all.as_secs_f64(), n as f64);
    Some([
        format!(
            "times between presents over {n} frames: shortest {:.1} ms, median {:.1}, 95th percentile {:.1}, 99th {:.1}, longest {:.1}",
            times[0],
            at(50),
            at(95),
            at(99),
            times[last]
        ),
        format!("{:.1} fps, {:.1} ms/frame, {} draws/frame", each / seconds, seconds * 1000.0 / each, draws / n as u64),
    ])
}

fn in_use([used, room, beside]: [u64; 3]) -> String {
    let mb = |bytes: u64| bytes >> 20;
    format!("card memory: the card's own in use {} MB of a budget of {} MB, the PC's shared with the card in use {} MB", mb(used), mb(room), mb(beside))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_has_the_words_the_launcher_looks_for() {
        let mut report = Settings {
            total: 60,
            saved: vec!["frame_rate=60".into(), "upscaler=dlss".into()],
            ..Default::default()
        };
        let settings = |s: &Settings| line("settings", &s.options(Path::new("settings.ini")));
        assert_eq!(settings(&Settings::default()), "settings       settings.ini: no active choices in the file");
        let saved = "settings       settings.ini: 2 of 60 options set: frame_rate=60, upscaler=dlss";
        assert_eq!(settings(&report), saved);
        report.desktop.push("hdr=off".into());
        report.fixed.push("upscaler=fsr (LARP_UPSCALER)".into());
        let text = settings(&report);
        assert_eq!(text.split(';').next().unwrap(), saved);
        assert_eq!(text, format!("{saved}; desktop defaults: hdr=off; fixed by the environment: upscaler=fsr (LARP_UPSCALER)"));
        assert_eq!(line("console", "Xbox Series S"), "console        Xbox Series S");
        // The program of these tests, as Windows' own tool for such sums has it.
        let text = program().unwrap();
        let (name, sum) = (std::env::current_exe().unwrap(), text.split("SHA-256 ").nth(1).unwrap());
        assert!(text.starts_with(&*name.file_name().unwrap().to_string_lossy()) && sum.len() == 64, "{text}");
        let known = super::sum(b"abc").unwrap();
        assert_eq!(known[..4], [0xba, 0x78, 0x16, 0xbf]);
    }

    #[test]
    fn the_figures_have_the_words_the_launcher_looks_for() {
        // A hundred frames: 95 of 20 ms, four of 40, one of 300.
        let mut times: Vec<f32> = (0..100).map(|n| if n == 50 { 300.0 } else if n % 25 == 3 { 40.0 } else { 20.0 }).collect();
        let [presents, fps] = rate(&mut times, Duration::from_secs(5), 512_345).unwrap();
        assert_eq!(presents, "times between presents over 100 frames: shortest 20.0 ms, median 20.0, 95th percentile 20.0, 99th 40.0, longest 300.0");
        assert_eq!(fps, "20.0 fps, 50.0 ms/frame, 5123 draws/frame");
        assert!(rate(&mut [], Duration::from_secs(5), 1).is_none());
        let memory = in_use([7249 << 20, 11175 << 20, 898 << 20]);
        assert_eq!(memory, "card memory: the card's own in use 7249 MB of a budget of 11175 MB, the PC's shared with the card in use 898 MB");
    }
}
