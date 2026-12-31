// VODKA Continued, 2026-12-28. Use skuzadev's grouped VRAM and transfer readings (47fa12ac).
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-28. Show F9 with the normal renderer's own panel (larp-overlay), and name this renderer on it.
// VODKA Continued, 2026-12-27. Label the effective VRAM budget on F9.
//! How the game runs, in a corner of the picture: the panel is the one the normal renderer shows (`larp-overlay`), with this renderer's numbers.
use larp_overlay::perf::{Cpu, FrameGeneration, FrameWarp, Full, Lows, Pipelines};
use larp_overlay::{Limiter, PerfView, Picture, Size, Vram};

/// The numbers. Whatever is not known has no line.
#[derive(Clone, Default, Debug)]
pub(super) struct Figures {
    /// How long a frame took on average in the last second (milliseconds, as all of them here).
    pub(super) frame: Option<f32>,
    /// So many frames the screen gets for one of the engine's, where some are generated between them, and by whom.
    pub(super) shown: Option<(f32, &'static str)>,
    /// ... on average the slowest hundredth of the frames of the last minute, the slowest thousandth, and the longest.
    pub(super) slow: Option<[f32; 3]>,
    /// The frames of the graph, one after the other.
    pub(super) last: Vec<f32>,
    /// The size that is drawn and the size it becomes, while something upscales.
    pub(super) sizes: Option<([u32; 2], [u32; 2])>,
    /// How busy the graphics card is (percent), and its memory: what the game has of it, and what it may have.
    pub(super) card: Option<f32>,
    pub(super) card_memory: Option<Vram>,
    pub(super) copied_mb: Option<f32>,
    /// The PC's memory the card uses as well: what the game has of it, and what it may have.
    pub(super) shared: Option<[u64; 2]>,
    /// How busy the processor is: with the game, with everything. And the game's busiest thread, of one processor.
    pub(super) processor: Option<[f32; 2]>,
    pub(super) thread: Option<f32>,
    /// Ordinary memory: game usage, available physical memory and total physical memory.
    pub(super) memory: Option<[u64; 3]>,
    /// Successful pipelines since launch, work in progress and work still queued.
    pub(super) pipelines: [u64; 3],
    pub(super) warp: Option<FrameWarp>,
}

pub(super) fn vram([used, target, budget]: [u64; 3], local: Option<[(&'static str, u64); 5]>) -> Vram {
    let pools = local.map_or_else(Vec::new, |mut parts| {
        parts.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
        let total = parts.iter().fold(0u64, |sum, &(_, bytes)| sum.saturating_add(bytes));
        larp_overlay::perf::group_pools(used.max(total), parts)
    });
    Vram { used, target: Some(target), budget, pools }
}

/// The graph is of the last twelve seconds, and of no more frames than this. (Both as in the normal renderer.)
const GRAPH_MS: f32 = 12_000.0;
const GRAPH_MOST: usize = 3072;
/// Fewer frames than this say nothing of a slowest hundredth.
const LOWS_FROM: usize = 100;
/// Shared memory below this is ordinary traffic between the PC and its card.
const SHARED_FROM: u64 = 1 << 29;

/// The last frames that take so long together, and how many they are.
fn within(times: &[f32], ms: f32) -> &[f32] {
    let mut sum = 0.0;
    let frames = times.iter().rev().take_while(|&&t| {
        let more = sum < ms;
        sum += t;
        more
    });
    &times[times.len() - frames.count()..]
}

impl Figures {
    /// What the times of the last minute's frames say, the oldest first.
    #[cfg(test)]
    pub(super) fn of_frames(times: &[f32]) -> Figures {
        Self::of_interval(times, within(times, 1000.0).len())
    }

    pub(super) fn of_interval(times: &[f32], count: usize) -> Figures {
        let mean = |of: &[f32]| of.iter().sum::<f32>() / of.len() as f32;
        let recent = &times[times.len().saturating_sub(count)..];
        let graph = within(times, GRAPH_MS);
        let mut sorted = times.to_vec();
        sorted.sort_unstable_by(|a, b| b.total_cmp(a));
        let slowest = |part: usize| mean(&sorted[..sorted.len().div_ceil(part)]);
        Figures {
            frame: (!recent.is_empty()).then(|| mean(recent)),
            slow: (sorted.len() >= LOWS_FROM).then(|| [slowest(100), slowest(1000), sorted[0]]),
            last: graph[graph.len().saturating_sub(GRAPH_MOST)..].to_vec(),
            ..Figures::default()
        }
    }

    /// The panel: all of it, or only how fast the game runs.
    pub(super) fn view(self, all: bool, limiter: Option<Limiter>) -> PerfView {
        let fps = self.frame.filter(|&ms| ms > 0.0).map(|ms| 1000.0 / ms);
        let frame_generation = self.shown.and_then(|(ratio, by)| {
            let base = f64::from(fps?);
            FrameGeneration::from_rates(by, base * f64::from(ratio), base)
        });
        let generated_fps = frame_generation.as_ref().zip(fps).map(|(fg, base)| (fg.fps - base).max(0.0));
        PerfView {
            version: version().into(),
            fps,
            frame_ms: self.frame,
            frames_ms: self.last,
            frame_generation,
            render: self.sizes,
            lows: self.slow.map(|[one_percent_ms, tenth_percent_ms, longest_ms]| Lows { one_percent_ms, tenth_percent_ms, longest_ms }),
            limiter,
            full: all.then(|| {
                let [ram, _, ram_total] = self.memory.unwrap_or_default();
                Box::new(Full {
                    gpu_percent: self.card,
                    copied_mb: self.copied_mb,
                    cpu: self.processor.map(|[own, pc]| Cpu { own, pc, busiest_thread: self.thread }),
                    ram,
                    ram_total,
                    ram_free: self.memory.filter(|m| m[2] != 0).map(|m| m[1]),
                    generated_fps,
                    vram: self.card_memory,
                    shared: self.shared.filter(|&[used, _]| used >= SHARED_FROM).map(|[used, budget]| (used, budget)),
                    frame_warp: self.warp,
                    pipelines: Pipelines { ready: self.pipelines[0], making: self.pipelines[1], queued: self.pipelines[2] },
                })
            }),
        }
    }
}

/// The version of Vodka Continued this belongs to.
fn version() -> &'static str {
    const PROGRAM: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps/larp/Cargo.toml"));
    PROGRAM.lines().find_map(|line| line.strip_prefix("version = \"")?.split('"').next()).unwrap_or_default()
}

/// Where the panel lies and how large it is, as in the normal renderer (`larp-gpu`, `overlay/fit.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub(super) at: [u32; 2],
    pub(super) size: [u32; 2],
    pub(super) scale: f32,
}

/// `top`: how much of the picture's upper end is taken. None where it cannot be read.
pub(super) fn fit(picture: [u32; 2], top: u32, size: Size, zoom: f32, position: u8) -> Option<Fit> {
    let [width, height] = [picture[0], picture[1].checked_sub(top)?];
    let unit = picture[1] as f32 / 720.0;
    let inset = (11.0 * unit).round() as u32;
    let scale = (0.64 * unit * (zoom * 100.0).round() / 100.0)
        .max(11.0 / 13.5)
        .min(width.checked_sub(2 * inset)? as f32 / size.width)
        .min(height.checked_sub(2 * inset)? as f32 / size.height);
    if !scale.is_finite() || scale < 0.5 {
        return None;
    }
    let [w, h] = [size.width, size.height].map(|n| (n * scale).round() as u32);
    let x = match position {
        1 | 3 => width - inset - w,
        4 | 5 => (width - w) / 2,
        _ => inset,
    };
    let y = if matches!(position, 2 | 3 | 5) { height - inset - h } else { inset };
    Some(Fit { at: [x, y + top], size: [w, h], scale })
}

/// A picture of the panel as [`super::Pane`] has its texels.
pub(super) fn texels(picture: &Picture) -> Vec<u32> {
    let texel = |(&[r, g, b], &a): (&[u8; 3], &u8)| u32::from_le_bytes([b, g, r, a]);
    picture.pixels.iter().zip(&picture.alpha).map(texel).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_second_and_the_slowest_frames_of_a_minute() {
        // A minute of sixty a second, of which three frames are late, then a second of a hundred.
        let mut times = vec![1000.0 / 60.0; 3600];
        (times[7], times[900], times[1800]) = (300.0, 60.0, 90.0);
        times.extend([10.0; 100]);
        let f = Figures::of_frames(&times);
        assert_eq!(f.frame, Some(10.0));
        let [hundredth, thousandth, longest] = f.slow.unwrap();
        // Thirty-seven of 3700, and four.
        let usual = 1000.0 / 60.0;
        assert!((hundredth - (450.0 + 34.0 * usual) / 37.0).abs() < 1e-2, "{hundredth}");
        assert!((thousandth - (450.0 + usual) / 4.0).abs() < 1e-2, "{thousandth}");
        // (Eleven seconds of sixty and one of a hundred.)
        assert!(longest == 300.0 && (759..=762).contains(&f.last.len()), "{longest} {}", f.last.len());
        // One frame longer than a second is the last second's; and before the first there is nothing.
        assert_eq!(Figures::of_frames(&[5.0, 2000.0]).frame, Some(2000.0));
        let none = Figures::of_frames(&[]);
        assert!(none.frame.is_none() && none.slow.is_none() && none.last.is_empty());
        assert_eq!(Figures::of_frames(&[0.1; 20_000]).last.len(), GRAPH_MOST);
    }

    #[test]
    fn a_missing_system_total_keeps_the_game_reading_without_reporting_zero_free() {
        let f = Figures { memory: Some([123, 0, 0]), ..Default::default() };
        let full = f.view(true, None).full.unwrap();
        assert_eq!((full.ram, full.ram_total, full.ram_free), (123, 0, None));
    }

    #[test]
    fn local_pools_are_sorted_and_only_unclassified_bytes_become_other() {
        const GB: u64 = 1 << 30;
        let parts = [("Streamed", GB), ("Textures", 3 * GB), ("Buffers", 2 * GB), ("Bindings", 10), ("Ray tracing", 0)];
        for used in [5 * GB, 8 * GB] {
            let v = vram([used, 7 * GB, 9 * GB], Some(parts));
            assert_eq!(v.used, used);
            let names: Vec<_> = v.pools.iter().map(|p| p.name.as_str()).collect();
            if used == 8 * GB {
                assert_eq!(names, ["Textures", "Buffers", "Other", "Streamed"]);
            } else {
                assert_eq!(names, ["Textures", "Buffers", "Streamed", "Other"]);
            }
            assert_eq!(v.pools.iter().map(|p| p.bytes).sum::<u64>(), used.max(6 * GB + 10));
        }
        assert!(vram([GB, 7 * GB, 9 * GB], None).pools.is_empty());
    }

    #[test]
    fn it_feeds_the_normal_panel_with_native_readings() {
        let mut f = Figures::of_frames(&[20.0; 100]);
        f.sizes = Some(([2560, 1440], [3840, 2160]));
        let small = f.clone().view(false, None);
        assert_eq!((small.fps, small.render), (Some(50.0), f.sizes));
        assert!(small.full.is_none() && small.frame_generation.is_none() && small.lows.is_some());
        assert!(small.version.starts_with(|c: char| c.is_ascii_digit()) && small.version.contains('.'), "{}", small.version);
        f.shown = Some((3.0, "FSR"));
        f.card_memory = Some(vram([11 << 30, 10 << 30, 12 << 30], None));
        f.copied_mb = Some(12.5);
        f.processor = Some([41.6, 55.0]);
        f.thread = Some(88.0);
        f.memory = Some([13 << 30, 6 << 30, 32 << 30]);
        f.shared = Some([1 << 28, 16 << 30]);
        f.pipelines = [4069, 2, 10];
        let all = f.clone().view(true, None);
        let generated = all.frame_generation.as_ref().unwrap();
        assert_eq!((generated.backend.as_str(), generated.ratio, generated.fps), ("FSR", 3.0, 150.0));
        let full = all.full.as_ref().unwrap();
        assert_eq!((full.ram, full.ram_total, full.shared), (13 << 30, 32 << 30, None), "a little shared memory is no news");
        assert_eq!(full.ram_free, Some(6 << 30));
        assert_eq!(full.generated_fps, Some(100.0));
        assert_eq!(full.copied_mb, Some(12.5));
        let vram = full.vram.as_ref().unwrap();
        assert_eq!((vram.used, vram.target, vram.budget), (11 << 30, Some(10 << 30), 12 << 30));
        assert_eq!(full.cpu, Some(Cpu { own: 41.6, pc: 55.0, busiest_thread: Some(88.0) }));
        assert_eq!(full.pipelines, Pipelines { ready: 4069, making: 2, queued: 10 });
        assert!(all.size().height > small.size().height);
        // One frame for one is no generation, and without a frame there are no numbers.
        f.shown = Some((1.0, "FSR"));
        assert!(f.view(true, None).frame_generation.is_none());
        let none = Figures { shown: Some((2.0, "DLSS")), ..Figures::default() }.view(true, None);
        assert!(none.fps.is_none() && none.frame_generation.is_none());
    }

    #[test]
    fn a_slower_new_generator_is_not_multiplied_by_the_previous_rate() {
        let mut times = vec![10.0; 100];
        times.extend([50.0; 10]);
        let mut f = Figures::of_interval(&times, 10);
        f.shown = Some((4.0, "DLSS"));
        let v = f.view(true, None);
        assert_eq!(v.fps, Some(20.0));
        assert_eq!(v.frame_generation.unwrap().fps, 80.0);
        assert_eq!(v.frames_ms, times);
        assert_eq!(v.lows.unwrap().longest_ms, 50.0);
    }

    #[test]
    fn generation_uses_the_same_threshold_as_normal_and_keeps_the_engine_rate() {
        for (by, count) in [("DLSS", 6.0), ("DLSS", 5.0), ("XeSS", 4.0), ("FSR", 2.0)] {
            let mut f = Figures::of_frames(&[20.0; 120]);
            f.shown = Some((count, by));
            let v = f.view(true, None);
            assert_eq!(v.fps, Some(50.0));
            assert_eq!(v.frame_generation, FrameGeneration::from_rates(by, count as f64 * 50.0, 50.0));
            assert_eq!(v.full.unwrap().generated_fps, Some((count - 1.0) * 50.0));
            assert_eq!(v.lows.unwrap().one_percent_ms, 20.0);
        }
        for count in [1.0, 1.05, 1.099, f32::NAN, f32::INFINITY] {
            let mut f = Figures::of_frames(&[20.0; 120]);
            f.shown = Some((count, "DLSS"));
            let v = f.view(true, None);
            assert!(v.frame_generation.is_none() && v.full.unwrap().generated_fps.is_none());
        }
    }

    #[test]
    fn it_lies_whole_in_the_picture_below_what_is_at_the_top() {
        let sizes = [Size::new(280.0, 192.0), Size::new(316.0, 700.0)];
        for picture in [[640, 480], [1280, 720], [1920, 1200], [2560, 1440], [3440, 1440], [3840, 1080], [5120, 1440], [3840, 2160]] {
            for (size, position, zoom, top) in sizes.iter().flat_map(|&s| (0..=5).flat_map(move |p| [0.5, 1.0, 2.5].into_iter().flat_map(move |z| [0, 90].map(|t| (s, p, z, t))))) {
                let Some(f) = fit(picture, top, size, zoom, position) else { continue };
                assert!(f.at[1] >= top && (0..2).all(|i| f.at[i] + f.size[i] <= picture[i]), "{picture:?} {f:?}");
            }
        }
        // At 1440p it is where the normal renderer has it.
        let f = fit([2560, 1440], 0, sizes[0], 1.0, 0).unwrap();
        assert_eq!((f.at, f.scale), ([22, 22], 1.28));
        assert_eq!(fit([2560, 1440], 0, sizes[0], 1.0, 1).unwrap().at, [2560 - 22 - 358, 22]);
        assert_eq!(fit([100, 40], 0, sizes[0], 1.0, 0), None);
        assert_eq!(fit([1280, 720], 721, sizes[0], 1.0, 0), None);
    }

    #[test]
    fn a_texel_has_blue_first_and_how_much_it_covers_last() {
        let picture = Picture { width: 2, height: 1, pixels: vec![[1, 2, 3], [0; 3]], alpha: vec![4, 0], corner: 0 };
        assert_eq!(texels(&picture), [0x0401_0203, 0]);
    }
}
