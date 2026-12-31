// VODKA Continued, 2026-12-28. Reuse S3RAPH-1M's shared-mode stereo bridge (086ac7e1).
// VODKA Continued, 2026-12-28. Adapt skuzadev's Steadier sound controls (d0a59948, 5935fb30).
//! The game's sound on a PC.
//!
//! The engine mixes on the processor and plays through Windows by itself; that stays as it is. Three things it had left to sound hardware of the
//! console: decoding the waves of its sounds (XMA2, [`xma`]), decoding its streams of music and speech (Opus, [`opus`]), and its reverb
//! ([`reverb`]). The engine's own functions that asked the hardware for them are replaced by ours, which do the work on two or three threads
//! ([`crew`]). Two small changes make the engine's way out to Windows safe on a PC: [`endpoint`], and a lock that was not given back.
//!
//! The rule for all of it: the engine's threads never wait for a decoder. They leave an order and take what is there; only when a voice is about to
//! fall silent does the mixer decode a frame itself.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// Says something in the log, the first time only. (The modules below see it because it stands before them.)
macro_rules! once {
    ($level:ident, $($text:tt)+) => {{
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::$level!($($text)+);
        }
    }};
}

mod counts;
mod crew;
mod endpoint;
mod imports;
mod memory;
mod opus;
mod program;
mod record;
mod reverb;
#[path = "../../../../crates/larp-hle/src/modules/spatial.rs"]
mod spatial;
#[path = "../../../../crates/larp-hle/src/modules/spatial_core.rs"]
mod spatial_core;
#[path = "../../../../crates/larp-hle/src/modules/apu/workers/timing.rs"]
mod timing;
mod xma;

pub use crew::ProAudio;
pub use imports::imports;
pub use timing::{timed_sleep, timing_enabled};

/// What the library needs from the program around it.
#[derive(Default)]
pub struct Host {
    /// Where recordings of the first voices go, for listening to what the decoder gives; `None` for none.
    pub record: Option<PathBuf>,
    /// Optional setup on each shared decoder worker before it starts receiving jobs.
    pub decoder_thread: Option<fn()>,
}

impl Host {
    /// As the environment says: `LARP_PC_SOUND_RECORD=<folder>`.
    pub fn from_env() -> Host {
        Host { record: std::env::var_os("LARP_PC_SOUND_RECORD").filter(|folder| !folder.is_empty()).map(PathBuf::from), ..Host::default() }
    }
}

#[derive(Default)]
struct Tuning {
    lead_ms: Option<u32>,
    mmcss: bool,
    decoder_priority_off: bool,
}

impl Tuning {
    // Match Normal's duration and switch words. With no duration override
    // Native keeps its original four-frame queue.
    fn parse(buffer: Option<&str>, mmcss: Option<&str>, priority: Option<&str>) -> Self {
        let lead_ms = buffer.map(|value| match value.trim() {
            "off" => 0,
            "on" | "1" => 60,
            ms => ms.parse::<u32>().unwrap_or(60).min(500),
        });
        let mmcss = mmcss.is_some_and(|value| {
            ["1", "on", "true", "yes"].iter().any(|word| value.trim().eq_ignore_ascii_case(word))
        });
        // Normal's XMA opt-out applies to both priority and Pro Audio on decoder workers.
        let decoder_priority_off = matches!(priority.map(str::trim), Some("0" | "off"));
        Self { lead_ms, mmcss, decoder_priority_off }
    }
}

/// Everything there is one of.
struct Sound {
    crew: crew::Crew,
    mmcss: bool,
    decoder_priority_off: bool,
    voices: xma::Voices,
    streams: opus::Streams,
    rooms: reverb::Rooms,
    counts: counts::Counts,
    record: Option<record::Recorder>,
    decoder_thread: Option<fn()>,
}

impl Sound {
    fn new(record: Option<PathBuf>) -> Sound {
        Self::with_tuning(record, Tuning::default())
    }

    fn with_tuning(record: Option<PathBuf>, tuning: Tuning) -> Sound {
        Sound {
            crew: crew::Crew::new(),
            mmcss: tuning.mmcss,
            decoder_priority_off: tuning.decoder_priority_off,
            voices: xma::Voices::new(tuning.lead_ms),
            streams: opus::Streams::new(),
            rooms: reverb::Rooms::new(),
            counts: counts::Counts::default(),
            record: record.map(record::Recorder::new),
            decoder_thread: None,
        }
    }
}

static SOUND: OnceLock<Sound> = OnceLock::new();

fn sound() -> &'static Sound {
    SOUND.get_or_init(|| Sound::new(None))
}

/// Puts ours in the place of the engine's functions. The program is compared with the table first, all of it, and not touched if anything in it is
/// different; an error after that (Windows refused the memory) must stop the start, for then a part is ours and a part not.
///
/// # Safety
/// `base` is where the program of this build is mapped, and nothing of it runs yet.
pub unsafe fn install(base: usize, host: Host) -> Result<(), String> {
    if !(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")) {
        return Err("the sound needs a processor with AVX2 and FMA, as the game itself does".into());
    }
    if let Some(folder) = &host.record {
        tracing::info!("sound: the first voices are recorded in {}", folder.display());
    }
    let tuning = Tuning::parse(
        std::env::var("LARP_AUDIO_BUFFER_MS").ok().as_deref(),
        std::env::var("LARP_AUDIO_MMCSS").ok().as_deref(),
        std::env::var("LARP_AUDIO_PRIORITY").ok().as_deref(),
    );
    tracing::info!(lead_ms = ?tuning.lead_ms, mmcss_requested = tuning.mmcss, decoder_priority_off = tuning.decoder_priority_off, "sound: decoder settings");
    let mut sound = Sound::with_tuning(host.record, tuning);
    sound.decoder_thread = host.decoder_thread;
    SOUND.set(sound).map_err(|_| "the sound is installed already")?;
    // SAFETY: by contract.
    let count = unsafe { program::install(base) }?;
    tracing::info!("sound: {count} places of the game's program are ours");
    Ok(())
}

/// What happened since it was asked last, for the log, every ten seconds or so.
pub fn line() -> String {
    SOUND.get().map_or_else(|| "sound: not installed".into(), |sound| sound.counts.line())
}

/// Runs ours where the engine called: nothing may unwind into it.
fn guard<T>(otherwise: T, ours: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(ours)).unwrap_or_else(|_| {
        once!(error, "sound: something the engine asked for was left undone after an error of ours");
        otherwise
    })
}

/// (An error of ours in the middle of something is said where it is caught; what the lock guards is still good enough to go on with.)
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn decoder_settings_are_optional_and_bounded() {
        for (value, expected) in [
            (None, None), (Some("off"), Some(0)), (Some("0"), Some(0)),
            (Some("1"), Some(60)), (Some("on"), Some(60)), (Some(" 150 "), Some(150)),
            (Some("501"), Some(500)), (Some("4294967295"), Some(500)), (Some("-8"), Some(60)),
        ] {
            let settings = Tuning::parse(value, None, None);
            assert_eq!(settings.lead_ms, expected);
            assert!(!settings.mmcss);
        }
        for enabled in ["1", "ON ", "true", " Yes"] {
            assert!(Tuning::parse(None, Some(enabled), None).mmcss);
        }
        for disabled in ["", "0", "off", "no", "false", "2", "maybe"] {
            assert!(!Tuning::parse(None, Some(disabled), None).mmcss);
        }
        for (priority, off) in [
            (None, false), (Some("1"), false), (Some("other"), false),
            (Some(" 0 "), true), (Some(" off "), true),
        ] {
            let settings = Tuning::parse(Some("150"), Some("on"), priority);
            assert_eq!(settings.decoder_priority_off, off);
            assert!(settings.mmcss, "game threads keep their own Pro Audio choice");
            assert_eq!(settings.lead_ms, Some(150));
        }
    }

    #[test]
    fn a_folder_for_recordings_is_there_only_if_it_is_named() {
        assert_eq!(Host::default().record, None);
        assert!(Sound::new(None).record.is_none() && Sound::new(Some("folder".into())).record.is_some());
        assert!(line().starts_with("sound: "));
    }

    /// Runs `one` for half a second and longer: how long each took.
    fn each(mut one: impl FnMut()) -> Duration {
        let (begun, mut count) = (Instant::now(), 0);
        while begun.elapsed() < Duration::from_millis(500) {
            one();
            count += 1;
        }
        begun.elapsed() / count
    }

    /// What the three cost, with as many of each a second as were counted in a busy street with the program's older sound.
    /// `cargo test --release -p hustler-sound -- --ignored --nocapture what_the_three_cost`
    #[test]
    #[ignore = "measures; in a release build, with nothing else going on"]
    fn what_the_three_cost() {
        use crate::reverb::convolver::{BLOCK, Convolver, testing::spectra};
        use crate::xma::testing::{Dice, RATE, heavy};
        use crate::xma::wave::Wave;
        let data = heavy(400);
        let mut sum = 0.0;
        let mut say = |what: &str, one: Duration, a_second: f64| {
            let share = one.as_secs_f64() * a_second * 100.0;
            sum += share;
            println!("{what}: {:.1} us each, {a_second} a second: {share:.1} % of a processor", one.as_secs_f64() * 1e6);
        };
        let sound = Sound::new(None);
        let (mut heard, mut number) = (0, -1);
        let frame = each(|| {
            if number < 0 {
                let wave = Wave::new(0, 400 * 512, None);
                // SAFETY: the data stay.
                number = unsafe { sound.queue_in_voice(None, 0, wave, &*data, RATE, RATE) }.unwrap();
            }
            while let Some(job) = sound.crew.take() {
                sound.work(job);
            }
            heard += sound.take_from_voice(number, 512, |_| {});
            if heard == 400 * 512 {
                sound.wave_over(number);
                (heard, number) = (0, -1);
            }
        });
        say("a frame of a wave", frame, 6000.0);
        let mut beginnings = 0;
        let begin = each(|| {
            beginnings += 1;
            let wave = Wave::new(512 * (beginnings % 300), 400 * 512, None);
            // SAFETY: the data stay.
            let number = unsafe { sound.queue_in_voice(None, 0, wave, &*data, RATE, RATE) }.unwrap();
            sound.work(sound.crew.take().unwrap());
            sound.stop_voice(number);
            while let Some(job) = sound.crew.take() {
                sound.work(job);
            }
        });
        say("a wave begun in its middle, with its first frame", begin, 375.0);
        let packets = opus::testing::packets(200, 2, 1);
        let mut decoder = larp_opus::Decoder::new(48_000, 2).unwrap();
        let (mut samples, mut at) = (vec![0.0; 1920], 0);
        let packet = each(|| {
            decoder.decode(&packets[at % packets.len()][2..], 960, &mut samples).unwrap();
            at += 1;
        });
        say("an Opus packet in stereo", packet, 7000.0);
        println!("(packets of {} bytes)", packets.iter().map(|packet| packet.len()).sum::<usize>() / packets.len());
        let mut dice = Dice(5);
        let response = spectra(&(0..233 * BLOCK).map(|_| dice.below(1000) as f32 * 1e-6).collect::<Vec<_>>());
        let mut block = [0.25; BLOCK];
        let mut convolver = Convolver::new();
        convolver.begin(response.len());
        let one = each(|| {
            // SAFETY: a processor as the game needs it.
            let echo = unsafe { convolver.block(&response, &block, [1.0; 2]) };
            block[0] = echo[5].clamp(-1.0, 1.0);
        });
        say("a block of a reverb of five seconds", one, 467.0);
        println!("in all: {sum:.0} % of one processor");
    }

    /// What the engine's own thread pays for a hundred voices in each step of its mixer, with our threads at work.
    /// `cargo test --release -p hustler-sound -- --ignored --nocapture what_the_mixer_pays`
    #[test]
    #[ignore = "measures; in a release build, with nothing else going on"]
    fn what_the_mixer_pays() {
        use crate::xma::testing::{RATE, heavy};
        use crate::xma::wave::Wave;
        let sound: &'static Sound = Box::leak(Box::new(Sound::new(None)));
        sound.begin();
        let data = heavy(400);
        // SAFETY: the data stay as long as the program.
        let begin = |_| unsafe { sound.queue_in_voice(None, 0, Wave::new(0, 400 * 512, Some(512)), &*data, RATE, RATE) }.unwrap();
        let voices: Vec<i32> = (0..100).map(begin).collect();
        std::thread::sleep(Duration::from_millis(50));
        // Once with nothing between one voice and the next, and once with ten microseconds, for the mixer has something to do with each.
        for between in [0, 10].map(Duration::from_micros) {
            let (mut spent, mut longest, mut missing) = (Duration::ZERO, Duration::ZERO, 0);
            const STEPS: u32 = 600;
            for _ in 0..STEPS {
                let step = Instant::now();
                for &voice in &voices {
                    let begun = Instant::now();
                    missing += (sound.take_from_voice(voice, 256, |_| {}) < 256) as u32;
                    let took = begun.elapsed();
                    (spent, longest) = (spent + took, longest.max(took));
                    while begun.elapsed() < between {}
                }
                std::thread::sleep(counts::STEP.saturating_sub(step.elapsed()));
            }
            let (step, longest) = (spent.as_secs_f64() * 1e6 / STEPS as f64, longest.as_secs_f64() * 1e6);
            println!("{between:?} between: a step with 100 voices {step:.0} us, the longest voice {longest:.0} us, {missing} times too few samples");
            println!("{}", sound.counts.line());
        }
        voices.iter().for_each(|&voice| sound.stop_voice(voice));
    }
}
