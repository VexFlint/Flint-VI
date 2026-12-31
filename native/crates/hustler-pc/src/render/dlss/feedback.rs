// VODKA Continued, 2026-12-28. Report active features for Native performance advice.
// VODKA Continued, 2026-12-28. Honor the desktop NVIDIA default choice for Sinkleberg's Native Ray Reconstruction (53a195d9).
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
//! F10 reads existing renderer state. It must not latch a new backend,
//! request a size reset, initialize a runtime or probe the filesystem.

use super::*;
use crate::render::Unavailable;

static LAST: AtomicU32 = AtomicU32::new(0);

// One successful recorder submission. A missing filter is meaningful when
// the current output cannot serve as a sharpening target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pass {
    pub(super) rr: bool,
    pub(super) filter: Option<sharpen::Mode>,
}

impl Pass {
    fn pack(self, id: u32) -> u32 {
        let filter = match self.filter {
            None => 0,
            Some(sharpen::Mode::Rcas) => 1,
            Some(sharpen::Mode::Cas) => 2,
            Some(sharpen::Mode::Nis) => 3,
        };
        (id << 3) | (u32::from(self.rr) << 2) | filter
    }

    fn unpack(word: u32, id: u32) -> Option<Self> {
        if id == 0 || word >> 3 != id { return None; }
        let filter = match word & 3 {
            1 => Some(sharpen::Mode::Rcas),
            2 => Some(sharpen::Mode::Cas),
            3 => Some(sharpen::Mode::Nis),
            _ => None,
        };
        Some(Self { rr: word & 4 != 0, filter })
    }

    pub(super) fn recorded(self, id: u32) {
        LAST.store(self.pack(id), Relaxed);
    }
}

pub(super) fn clear() {
    LAST.store(0, Relaxed);
}

/// A requested RR pass can fall back to Super Resolution on the same provider.
pub(crate) fn advisor_features() -> [bool; 3] {
    let rr = active_dlss() && rr_on() && Pass::unpack(LAST.load(Relaxed), DLSS).is_some_and(|pass| pass.rr);
    [active(), nr::applied(), rr]
}

fn provider(id: u32) -> &'static str {
    match id { DLSS => "DLSS", FSR => "FSR", XESS => "XeSS", _ => "TAAU" }
}

fn filter(mode: sharpen::Mode) -> &'static str {
    match mode { sharpen::Mode::Rcas => "RCAS", sharpen::Mode::Cas => "CAS", sharpen::Mode::Nis => "NIS" }
}

struct Status {
    asked: u32,
    wanted: u64,
    taken: u64,
    prepared: bool,
    fallback: bool,
    live: bool,
    missing: Option<Unavailable>,
    preset: Option<u32>,
    rr: bool,
    sharpening: bool,
    filter: sharpen::Mode,
    last: u32,
}

impl Status {
    fn unavailable(&self) -> &'static str {
        match self.asked {
            DLSS => match self.missing {
                Some(Unavailable::NotRequested) => "DLSS disabled. Enable NVIDIA support and restart.",
                Some(Unavailable::MissingRuntime) => "DLSS runtime missing. Prepare with NVIDIA support.",
                Some(Unavailable::NoDlss) => "DLSS unavailable. Check the GPU, driver and model.",
                _ => "DLSS unavailable. Check the play log.",
            },
            FSR => "FSR unavailable. Check the FSR runtime and play log.",
            XESS => "XeSS unavailable. Check the XeSS runtime and play log.",
            AUTO => "No external upscaler available.",
            _ => "",
        }
    }

    fn text(&self, key: &str) -> String {
        let id = backend(self.wanted);
        let rr = key == "ray_reconstruction";
        let sharp = matches!(key, "upscaler_sharpening" | "upscaler_sharpener");
        if !self.prepared {
            return "Waiting for upscaler preparation.".into();
        }
        let missing = if id == 0 { self.unavailable() } else { "" };
        if self.taken != NOTHING && self.taken != self.wanted {
            let when = if self.live { "Waits for the title's frame reset." } else { "Taken at the next start." };
            return format!("{missing} {when}").trim_start().to_owned();
        }
        if id == 0 {
            let fallback = if rr { "Ray Reconstruction needs DLSS." }
                else if sharp && self.wanted == NATIVE_CAPTURE { "Frame Warp capture is not sharpened." }
                else if sharp { "TAAU is not sharpened." }
                else if self.wanted == NATIVE_CAPTURE { "Frame Warp capture only." }
                else { "Using TAAU." };
            return format!("{missing} {fallback}").trim_start().to_owned();
        }
        if self.fallback && !rr && !sharp {
            return "Series S native mode unavailable. Using Quality.".into();
        }
        if rr && id != DLSS {
            return format!("Ray Reconstruction needs DLSS. Current selection is {}.", provider(id));
        }
        if rr && self.preset.is_none() {
            return "Ray Reconstruction unavailable. Check the driver and nvngx_dlssd.dll.".into();
        }
        if sharp && !self.sharpening {
            return format!("Off (filter: {}).", filter(self.filter));
        }
        let Some(pass) = Pass::unpack(self.last, id).filter(|_| self.taken != NOTHING) else {
            return format!("Waiting for the first {} frame.", provider(id));
        };
        if rr {
            let preset = preset_name(self.preset.unwrap());
            return match (self.rr, pass.rr) {
                (true, true) => format!("RR preset {preset} used on the last DLSS frame."),
                (true, false) => format!("RR preset {preset} requested. Last frame used DLSS Super Resolution."),
                (false, _) => "Ray Reconstruction off.".into(),
            };
        }
        if sharp {
            return match pass.filter {
                Some(mode) => format!("Last frame used {} with {}.", filter(mode), provider(id)),
                None => format!("Last {} frame was not sharpened.", provider(id)),
            };
        }
        format!("{} is active.", provider(id))
    }
}

pub(crate) fn status(key: &str) -> String {
    let asked = ASKED.load(Relaxed);
    let prepared = PREPARED.load(Acquire);
    let wanted = choice();
    Status {
        asked, wanted, taken: TAKEN.load(Acquire), prepared,
        fallback: backend(wanted) != 0 && requested_scale() >= NEAR_NATIVE
            && (wanted as u32 == QUALITY.to_bits() || !native_available()),
        live: REQUEST.load(Acquire) != 0,
        missing: if asked == DLSS && backend(wanted) == 0 { dlss_unavailable() } else { None },
        preset: ngx().filter(|n| n.rr_available).map(|n| n.rr_preset),
        rr: rr_requested(),
        sharpening: sharpen::strength() > 0.0,
        filter: sharpen::mode(),
        last: LAST.load(Relaxed),
    }.text(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: u32) -> Status {
        let wanted = (u64::from(id) << 32) | u64::from(0.5f32.to_bits());
        Status {
            asked: id, wanted, taken: wanted, prepared: true, fallback: false, live: true, missing: None,
            preset: Some(4), rr: true, sharpening: true, filter: sharpen::Mode::Rcas, last: 0,
        }
    }

    #[test]
    fn rr_zero_is_the_nvidia_default_even_when_the_last_frame_fell_back() {
        let mut s = state(DLSS);
        s.preset = Some(0);
        for rr in [false, true] {
            s.last = Pass { rr, filter: None }.pack(DLSS);
            let text = s.text("ray_reconstruction");
            assert!(text.contains("NVIDIA default"));
            assert_eq!(text.contains("used on the last DLSS frame"), rr);
        }
    }

    #[test]
    fn availability_distinguishes_selection_from_the_last_recorded_pass() {
        for id in [DLSS, FSR, XESS] {
            let mut s = state(id);
            assert!(s.text("upscaler").contains("Waiting"));
            for mode in [None, Some(sharpen::Mode::Rcas), Some(sharpen::Mode::Cas), Some(sharpen::Mode::Nis)] {
                let pass = Pass { rr: id == DLSS, filter: mode };
                s.last = pass.pack(id);
                assert_eq!(Pass::unpack(s.last, id), Some(pass));
                assert_eq!(Pass::unpack(s.last, id % 3 + 1), None);
                assert!(s.text("upscaler_mode").contains(provider(id)));
                let label = mode.map(filter).unwrap_or("not sharpened");
                for key in ["upscaler_sharpener", "upscaler_sharpening"] {
                    assert!(s.text(key).contains(label));
                }
                assert!(s.text("ray_reconstruction").contains(if id == DLSS { "preset D used" } else { "needs DLSS" }));
            }
            s.sharpening = false;
            assert!(s.text("upscaler_sharpening").contains("Off"));
            s.taken = NOTHING;
            assert!(s.text("upscaler").contains("Waiting"));
            s.taken = 0;
            assert!(s.text("upscaler").contains("frame reset"));
            s.live = false;
            assert!(s.text("upscaler").contains("next start"));
        }
    }

    #[test]
    fn fallback_and_model_requirements_are_explicit() {
        let mut s = state(DLSS);
        s.last = Pass::default().pack(DLSS);
        s.fallback = true;
        for key in ["upscaler", "upscaler_mode"] {
            assert!(s.text(key).contains("Using Quality"));
        }
        assert!(s.text("ray_reconstruction").contains("Super Resolution"));
        s.rr = false;
        assert!(s.text("ray_reconstruction").contains("off"));
        s.preset = None;
        assert!(s.text("ray_reconstruction").contains("nvngx_dlssd.dll"));
        s.wanted = 0;
        s.missing = Some(Unavailable::NotRequested);
        assert!(s.text("upscaler").contains("NVIDIA support"));
        assert!(s.text("upscaler").contains("frame reset"));
        s.taken = 0;
        for id in [DLSS, FSR, XESS, AUTO] {
            s.asked = id;
            let line = s.text("upscaler");
            assert!(line.contains("TAAU"));
            assert!(line.contains(if id == AUTO { "No external" } else { provider(id) }));
            assert!(s.text("ray_reconstruction").contains("needs DLSS"));
        }
        s.asked = 0;
        s.taken = NATIVE_CAPTURE;
        s.wanted = NATIVE_CAPTURE;
        assert!(s.text("upscaler").contains("Frame Warp"));
        s.asked = FSR;
        for key in ["upscaler_sharpening", "upscaler_sharpener"] {
            let line = s.text(key);
            assert!(line.contains("FSR unavailable") && line.contains("Frame Warp") && !line.contains("TAAU"));
        }
        s.prepared = false;
        assert!(s.text("upscaler").contains("preparation"));
    }
}
