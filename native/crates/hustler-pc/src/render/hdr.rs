// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! The display the title asks about and the colour space the window actually accepted.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use crate::system::window;

const PQ: DXGI_COLOR_SPACE_TYPE = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
const SDR: DXGI_COLOR_SPACE_TYPE = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
static ON: AtomicBool = AtomicBool::new(false);
static WHITE: AtomicU32 = AtomicU32::new(150.0f32.to_bits());
static GENERATION: AtomicU64 = AtomicU64::new(1);
static REFUSED: AtomicU64 = AtomicU64::new(0);
// A positive peak means the window actually accepted PQ for a ten-bit frame.
// F10 reads this snapshot without taking the display lock or calling DXGI.
static ACTIVE_PEAK: AtomicU32 = AtomicU32::new(0);

pub(crate) fn active_peak() -> u32 {
    ACTIVE_PEAK.load(Relaxed)
}

pub(crate) fn calibration_status(key: &str, peak: u32) -> Option<String> {
    match key {
        "hdr_peak_brightness" | "hdr_black_level" | "hdr_brightness" | "hdr_paper_white" if peak == 0 => {
            Some("No effect while HDR10 is inactive.".into())
        }
        "hdr_peak_brightness" => Some(format!("HDR10 display peak used by the game is {peak} nits.")),
        _ => None,
    }
}

pub(crate) fn changed() {
    GENERATION.fetch_add(1, Relaxed);
}

pub(crate) fn enable(on: bool) {
    if ON.swap(on, Relaxed) != on {
        changed();
    }
}

pub(crate) fn set_white(value: Option<f32>) {
    let nits = value.filter(|v| v.is_finite()).unwrap_or(150.0).clamp(80.0, 500.0);
    WHITE.store(nits.to_bits(), Relaxed);
}

pub(super) fn paper_white() -> f32 {
    f32::from_bits(WHITE.load(Relaxed))
}

type Nits = [f32; 3];

fn luminance(d: &DXGI_OUTPUT_DESC1, peak: Option<f32>) -> Nits {
    let valid = |v: f32| v.is_finite() && v > 100.0;
    let min = if d.MinLuminance.is_finite() && d.MinLuminance > 0.0 { d.MinLuminance.min(1.0) } else { 0.001 };
    let max = if valid(d.MaxLuminance) { d.MaxLuminance.min(10000.0) } else { 1000.0 };
    let full = if valid(d.MaxFullFrameLuminance) { d.MaxFullFrameLuminance } else { max };
    let max = peak.filter(|v| v.is_finite()).map_or(max, |v| v.clamp(200.0, 10000.0));
    [min, max, full.min(max)]
}

fn pick_output(all: &[DXGI_OUTPUT_DESC1], name: Option<[u16; 32]>) -> Option<&DXGI_OUTPUT_DESC1> {
    let device = |s: [u16; 32]| String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]);
    if let Some(name) = name {
        let wanted = device(name);
        return all.iter().find(|d| device(d.DeviceName).eq_ignore_ascii_case(&wanted));
    }
    all.iter()
        .find(|d| d.ColorSpace == PQ)
        .or_else(|| {
            all.iter().find(|d| {
                let r = d.DesktopCoordinates;
                r.left == 0 && r.top == 0
            })
        })
        .or_else(|| all.first())
}

struct Display {
    generation: u64,
    window: Option<usize>,
    factory: IDXGIFactory1,
    info: Option<Nits>,
}

impl Display {
    fn query(window: Option<usize>, generation: u64) -> Result<Self, ()> {
        let mut all = Vec::new();
        // SAFETY: enumeration and queries on live DXGI objects.
        let factory = unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|_| ())?;
            for i in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(i) else {
                    break;
                };
                for j in 0.. {
                    let Ok(output) = adapter.EnumOutputs(j) else {
                        break;
                    };
                    if let Ok(d) = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1())
                        && d.AttachedToDesktop.as_bool()
                    {
                        all.push(d);
                    }
                }
            }
            factory
        };
        let name = match window {
            Some(w) => Some(window::display_name(w).ok_or(())?),
            None => window::first_display(),
        };
        let d = pick_output(&all, name).ok_or(())?;
        let peak = std::env::var("LARP_HDR_MAX_NITS").ok().and_then(|s| s.trim().parse().ok());
        Ok(Self { generation, window, factory, info: (d.ColorSpace == PQ).then(|| luminance(d, peak)) })
    }
}

fn display(window: Option<usize>) -> Result<(u64, Option<Nits>), ()> {
    static LAST: Mutex<Option<Display>> = Mutex::new(None);
    if !ON.load(Relaxed) {
        return Ok((0, None));
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = last.as_ref() {
        // SAFETY: the factory is held by the cache. A stale factory can still report the old colour space.
        if d.window == window && d.generation == GENERATION.load(Relaxed) && unsafe { d.factory.IsCurrent().as_bool() } {
            return Ok((d.generation, d.info));
        }
        changed();
    }
    *last = None;
    let d = Display::query(window, GENERATION.load(Relaxed))?;
    let result = (d.generation, d.info);
    *last = Some(d);
    Ok(result)
}

#[cfg(test)]
pub(super) fn on_display(window: usize) -> Result<Option<Nits>, ()> {
    display(Some(window)).map(|(_, info)| info)
}

pub(crate) fn title_info() -> Result<Option<Nits>, ()> {
    let (generation, info) = display(window::handle())?;
    Ok(advertised(info, generation, REFUSED.load(Relaxed)))
}

fn advertised(info: Option<Nits>, generation: u64, refused: u64) -> Option<Nits> {
    info.filter(|_| refused != generation)
}

fn metadata([min, max, full]: Nits) -> DXGI_HDR_METADATA_HDR10 {
    // BT.2020 primaries and D65 in units of 1/50000.
    DXGI_HDR_METADATA_HDR10 {
        RedPrimary: [35400, 14600],
        GreenPrimary: [8500, 39850],
        BluePrimary: [6550, 2300],
        WhitePoint: [15635, 16450],
        MaxMasteringLuminance: max.round() as u32,
        MinMasteringLuminance: (min * 10000.0).round() as u32,
        MaxContentLightLevel: max.round() as u16,
        MaxFrameAverageLightLevel: full.round() as u16,
    }
}

fn select(want: bool, mut set: impl FnMut(DXGI_COLOR_SPACE_TYPE) -> bool) -> Result<bool, String> {
    if want && (set(PQ) || set(PQ)) {
        return Ok(true);
    }
    if !set(SDR) {
        return Err("the window refused the SDR colour space".into());
    }
    Ok(false)
}

#[derive(Default)]
pub(super) struct Colour {
    applied: Option<(u64, bool)>,
    active: bool,
}

impl Drop for Colour {
    fn drop(&mut self) {
        if self.active {
            ACTIVE_PEAK.store(0, Relaxed);
        }
    }
}

impl Colour {
    pub(super) fn update(&mut self, swap: &IDXGISwapChain3, window: usize, format: DXGI_FORMAT) -> Result<f32, String> {
        let (generation, info) = display(Some(window)).unwrap_or_default();
        self.apply(
            generation,
            info,
            format,
            |space| {
                // SAFETY: a query and a change on the live chain.
                unsafe {
                    if space == PQ
                        && !swap.CheckColorSpaceSupport(space).is_ok_and(|flags| flags & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT.0 as u32 != 0)
                    {
                        return false;
                    }
                    swap.SetColorSpace1(space).is_ok()
                }
            },
            |nits| send_metadata(swap, nits),
        )
    }

    fn apply(
        &mut self,
        generation: u64,
        info: Option<Nits>,
        format: DXGI_FORMAT,
        set: impl FnMut(DXGI_COLOR_SPACE_TYPE) -> bool,
        send: impl FnOnce(Option<Nits>),
    ) -> Result<f32, String> {
        let want = info.is_some() && format == DXGI_FORMAT_R10G10B10A2_UNORM;
        if self.applied != Some((generation, want)) {
            self.applied = None;
            let result = select(want, set);
            if want {
                let accepted = matches!(result, Ok(true));
                REFUSED.store(if accepted { 0 } else { generation }, Relaxed);
                if !accepted {
                    tracing::warn!("the window refused HDR10, returning to SDR");
                }
            }
            self.active = matches!(result, Ok(true));
            let accepted = info.filter(|_| self.active);
            ACTIVE_PEAK.store(accepted.map_or(0, |[_, peak, _]| peak.round() as u32), Relaxed);
            result?;
            send(accepted);
            self.applied = Some((generation, want));
        }
        Ok(if self.active { paper_white() } else { 0.0 })
    }
}

fn send_metadata(swap: &IDXGISwapChain3, info: Option<Nits>) {
    let Ok(chain) = swap.cast::<IDXGISwapChain4>() else { return };
    // SAFETY: the chain is live. The metadata consists entirely of initialized integer fields.
    let result = unsafe {
        if let Some(nits) = info {
            let m = metadata(nits);
            let bytes = std::slice::from_raw_parts((&raw const m).cast(), size_of_val(&m));
            chain.SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, Some(bytes))
        } else {
            chain.SetHDRMetaData(DXGI_HDR_METADATA_TYPE_NONE, None)
        }
    };
    if let Err(e) = result {
        tracing::warn!("the window refused display metadata: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_screen_wins_even_when_another_is_in_hdr() {
        let mut primary = DXGI_OUTPUT_DESC1::default();
        primary.DeviceName[0] = b'A' as u16;
        let mut other = primary;
        other.DeviceName[0] = b'B' as u16;
        other.DesktopCoordinates.left = 1920;
        let mut all = [other, primary];
        assert_eq!(pick_output(&all, None), Some(&primary));
        all[0].ColorSpace = PQ;
        assert_eq!(pick_output(&all, None), Some(&all[0]));
        primary.DeviceName[0] = b'a' as u16;
        assert_eq!(pick_output(&all, Some(primary.DeviceName)), Some(&all[1]));
        assert_eq!(pick_output(&all, Some(other.DeviceName)), Some(&all[0]));
        assert!(pick_output(&all, Some([0; 32])).is_none());
        assert!(pick_output(&[], None).is_none());
    }

    #[test]
    fn luminance_is_finite_and_metadata_uses_the_right_units() {
        let mut d = DXGI_OUTPUT_DESC1 { MinLuminance: f32::NAN, MaxLuminance: f32::INFINITY, MaxFullFrameLuminance: -1.0, ..Default::default() };
        assert_eq!(luminance(&d, Some(f32::NAN)), [0.001, 1000.0, 1000.0]);
        d.MinLuminance = 0.005;
        d.MaxLuminance = 800.0;
        d.MaxFullFrameLuminance = 350.0;
        assert_eq!(luminance(&d, Some(50.0)), [0.005, 200.0, 200.0]);
        assert_eq!(luminance(&d, Some(20000.0)), [0.005, 10000.0, 350.0]);
        let m = metadata(luminance(&d, None));
        assert_eq!((m.MinMasteringLuminance, m.MaxMasteringLuminance), (50, 800));
        assert_eq!((m.MaxContentLightLevel, m.MaxFrameAverageLightLevel), (800, 350));
    }

    #[test]
    fn a_chain_remembers_refusal_and_reads_white_every_frame() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let mut colour = Colour::default();
        let nits = Some([0.001, 800.0, 350.0]);
        let ten = DXGI_FORMAT_R10G10B10A2_UNORM;
        let eight = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut sent = Vec::new();
        let mut apply = |generation, format, accept| colour.apply(generation, nits, format, |space| space == SDR || accept, |info| sent.push(info)).unwrap();
        assert_eq!(apply(4, ten, false), 0.0);
        assert_eq!(active_peak(), 0);
        for key in ["hdr_peak_brightness", "hdr_black_level", "hdr_brightness", "hdr_paper_white"] {
            assert_eq!(calibration_status(key, active_peak()).as_deref(), Some("No effect while HDR10 is inactive."));
        }
        assert_eq!(calibration_status("gamma", active_peak()), None);
        assert_eq!(apply(4, ten, true), 0.0);
        assert_eq!(apply(4, eight, true), 0.0);
        assert_eq!(advertised(nits, 4, REFUSED.load(Relaxed)), None);
        assert_eq!(advertised(nits, 5, REFUSED.load(Relaxed)), nits);
        set_white(Some(50.0));
        assert_eq!(apply(5, ten, true), 80.0);
        assert_eq!(active_peak(), 800);
        assert_eq!(calibration_status("hdr_peak_brightness", active_peak()).as_deref(),
            Some("HDR10 display peak used by the game is 800 nits."));
        assert_eq!(calibration_status("hdr_black_level", active_peak()), None);
        set_white(Some(600.0));
        assert_eq!(apply(5, ten, true), 500.0);
        set_white(None);
        assert_eq!(apply(5, ten, true), 150.0);
        assert_eq!(apply(5, eight, true), 0.0);
        assert_eq!(active_peak(), 0);
        assert_eq!(sent, [None, None, nits, None]);
        colour.apply(6, nits, ten, |_| true, |_| {}).unwrap();
        assert_eq!(active_peak(), 800);
        assert!(colour.apply(7, nits, ten, |_| false, |_| {}).is_err());
        assert_eq!(active_peak(), 0);
        colour.apply(8, nits, ten, |_| true, |_| {}).unwrap();
        drop(colour);
        assert_eq!(active_peak(), 0);
    }

    #[test]
    fn only_pq_retries_and_failure_restores_sdr() {
        for (want, succeeds, expected, active) in
            [(true, 1, vec![PQ], true), (true, 2, vec![PQ, PQ], true), (true, 3, vec![PQ, PQ, SDR], false), (false, 1, vec![SDR], false)]
        {
            let mut calls = Vec::new();
            let result = select(want, |space| {
                calls.push(space);
                calls.len() == succeeds
            });
            assert_eq!(result, Ok(active));
            assert_eq!(calls, expected);
        }
        assert!(select(true, |_| false).is_err());
    }
}
