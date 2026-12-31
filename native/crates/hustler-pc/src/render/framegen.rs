// VODKA Continued, 2026-12-28. Match skuza-oss's XeSS startup overrides (8c65543e) in Native.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt Sanjxz's DLSS-G extent checks (626106f7) and pause on missing inputs.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Keep the F9 readings and the frame history on the same clock.
// VODKA Continued, 2026-12-28. Address Sinkleberg's #340 report on F9 and multiplier overrides.
// VODKA Continued, 2026-12-28. Allow higher DLSS-G rates only within Streamline's reported limit.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Finish the resize pause when switching Off.
// VODKA Continued, 2026-12-26. Apply frame generation Off at present.
//! What frame generation has to know of each of the engine's frames, from its upscaler's call to its present.
//!
//! The call comes on a thread that records, the present on the one that feeds the queues, and the next frame is recorded meanwhile. So copies of
//! depth and motion are made where the upscaler is called ([`copies`]), they travel with the list that recorded them ([`recorded`])
//! until that goes to the card ([`went`]), and the present takes them ([`present`]). (As in larp-dilih 1.2.2, whose code much of this is: GPL-3.0.)
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

use super::streamline::Generation;
use super::{dlss, framewarp, fsrfg, streamline, xefg};
use crate::d3d::err;

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// What a picture without the interface is in between its uses.
const BARE_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
/// Copies taken in turn: Streamline reads a frame's after its present, in work of its own.
pub(super) const SETS: usize = 4;
/// And so many presents nothing it was given goes.
const KEPT: usize = 8;

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Generator {
    Dlss(u32),
    Fsr,
    Xess(u32),
}

/// Whose swap chain the window has. (Streamline's stays a plain one here.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Owner {
    #[default]
    Plain,
    Amd,
    Intel,
}

static CHOICE: AtomicU32 = AtomicU32::new(0);

/// Only an explicit LARP_XESS_FG overrides the profile. The desktop's
/// regular Native launch passes settings.ini, so F10 can still change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Xess {
    Profile,
    Disabled,
    Rate(u32),
}

impl Xess {
    fn from_env(text: Option<&str>) -> Self {
        match text.map(str::trim) {
            None | Some("") => Self::Profile,
            Some(value) => match value.trim_end_matches(['x', 'X']).parse() {
                Ok(rate @ 2..=4) => Self::Rate(rate),
                _ => Self::Disabled,
            },
        }
    }

    fn current() -> Self {
        static REQUEST: std::sync::OnceLock<Xess> = std::sync::OnceLock::new();
        *REQUEST.get_or_init(|| {
            let request = Self::from_env(std::env::var("LARP_XESS_FG").ok().as_deref());
            match request {
                Self::Rate(n) => tracing::info!("LARP_XESS_FG requests XeSS {n}x for this run"),
                Self::Disabled => tracing::info!("LARP_XESS_FG disables XeSS frame generation for this run"),
                Self::Profile => {}
            }
            request
        })
    }

    fn rate(self) -> Option<u32> {
        if let Self::Rate(rate) = self { Some(rate) } else { None }
    }

    // These are extra frames, not the multiplier displayed in the menu.
    fn request(self) -> (u32, u32) {
        match self {
            Self::Rate(rate) => (3, rate - 1),
            _ => (CHOICE.load(Relaxed), streamline::requested()),
        }
    }

    fn available(self) -> bool {
        self != Self::Disabled && !xefg::failed() && xefg::there()
    }
}

pub(crate) fn choose(value: Option<f64>) {
    CHOICE.store(value.unwrap_or_default() as u32, Relaxed);
}

pub(crate) fn available() -> bool {
    let xess = Xess::current();
    dlss::any() && (xess.available() || (xess.rate().is_none() && (streamline::frames_there() || fsrfg::there())))
}

pub(super) fn intel_requested() -> bool {
    let xess = Xess::current();
    let (choice, count) = xess.request();
    choice == 3 && count != 0 && xess.available()
}

pub(super) fn allows_dlss() -> bool {
    Xess::current().request().0 <= 1
}

fn select(choice: u32, count: u32, active: bool, dlss: bool, fsr: bool, intel: bool) -> Option<Generator> {
    if !active || count == 0 {
        return None;
    }
    match choice {
        0 | 1 if dlss => Some(Generator::Dlss(count)),
        0 | 2 if fsr => Some(Generator::Fsr),
        0 | 3 if intel => Some(Generator::Xess(count.min(3))),
        _ => None,
    }
}

/// The owner is independent of the count. Turning generation off leaves the
/// Intel proxy in place, including when Auto chose it before the first upscale.
fn owner(choice: u32, dlss: bool, fsr: bool, intel: bool) -> bool {
    choice == 3 || (choice == 0 && !dlss && !fsr && intel)
}

/// Direct Reflex has no DLSS-G backend. Protect a runnable request even
/// before the first upscale selects the title's active render path.
pub(super) fn direct_pacing() -> bool {
    let xess = Xess::current();
    let (choice, count) = xess.request();
    direct_request(choice, count, fsrfg::there(), xess.available())
}

fn direct_request(choice: u32, count: u32, fsr: bool, intel: bool) -> bool {
    select(choice, count, true, false, fsr, intel).is_some()
}

/// Take one decision for both presents. F10 can change it concurrently.
pub(super) fn plan() -> (Option<Generator>, Owner) {
    let xess = Xess::current();
    let (choice, count) = xess.request();
    let dlss = streamline::frames_there() && dlss::active_dlss();
    let (fsr, intel) = (fsrfg::there(), xess.available());
    // Off never reserves the Intel proxy at startup. Keep an existing
    // proxy across live disables and menus until another provider takes over.
    let wants_intel = intel && owner(choice, dlss, fsr, intel) && (count != 0 || xefg::presents());
    if wants_intel && streamline::ready() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("Streamline already owns the swap chain. Restart with frame_generator = xess for XeSS frame generation");
        }
        return (None, Owner::Plain);
    }
    let generator = select(choice, count, dlss::active(), dlss, fsr, intel);
    let amd = fsrfg::swap::presents() || (count != 0 && fsr && (choice == 2 || (choice == 0 && !dlss)) && fsrfg::swap::wanted());
    (generator, window(wants_intel, amd, streamline::ready()))
}

/// AMD's swap chain keeps the window once it has it (it shows the title's pictures alone just as well), unless Intel's is to have it.
fn window(intel: bool, amd: bool, streamline: bool) -> Owner {
    match (intel, amd) {
        (true, _) => Owner::Intel,
        (_, true) if !streamline => Owner::Amd,
        _ => Owner::Plain,
    }
}

pub(super) fn on() -> bool {
    Xess::current().request().1 != 0 && plan().0.is_some()
}

/// Facts about one completed base frame. A pending F10 edit must never
/// relabel a present already in flight, or a refused DLSS-G Off request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) name: &'static str,
    pub(crate) frames: Generation,
}

impl Output {
    pub(crate) const NONE: Self = Self { name: "", frames: Generation { limit: 0, accepted: 0, shown: 0 } };

    pub(super) fn completed(generator: Option<Generator>, dlss: Option<Generation>, fsr: bool, intel: Option<Generation>, shown: u32) -> Self {
        // A refused disable leaves the last accepted NVIDIA options active.
        if let Some(frames) = dlss.filter(|g| g.accepted != 0) {
            return Self { name: "DLSS-G", frames };
        }
        match generator {
            Some(Generator::Fsr) if fsr => Self {
                name: "FSR",
                frames: Generation { limit: 2, accepted: 2, shown },
            },
            Some(Generator::Xess(_)) => intel.filter(|g| g.accepted != 0).map_or(Self::NONE, |frames| Self { name: "XeSS", frames }),
            _ => Self::NONE,
        }
    }

    fn running(self) -> bool {
        self.frames.accepted > 1 && self.frames.shown > 1
    }
}

static LAST: Mutex<Output> = Mutex::new(Output::NONE);

/// Publish only a completed present. No device or driver calls under this lock.
pub(super) fn observed(current: Output) {
    *held(&LAST) = current;
}

pub(super) fn missed() {
    *held(&EARLIER) = None;
    streamline::missed();
    super::frames::missed();
    observed(Output::NONE);
}

/// F10 skips this refresh if the presenting thread is publishing.
pub(crate) fn last_output() -> Option<Output> {
    LAST.try_lock().ok().map(|last| *last)
}

#[cfg(test)]
pub(crate) fn shown_for_one() -> Option<f32> {
    let last = *held(&LAST);
    if !last.running() { return None; }
    if last.name == "DLSS-G" {
        streamline::shown_for_one().filter(|n| *n > 1.0).or(Some(last.frames.shown as f32))
    } else {
        Some(last.frames.shown as f32)
    }
}

/// The settings panel reads one completed present and never queries vendor
/// APIs. A provider can be ready without having produced a single frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MenuState {
    pub(crate) live: larp_overlay::generation::Live,
    pub(crate) frames: Generation,
    pub(crate) rate: u32,
    pub(crate) presenting: &'static str,
    pub(crate) provider: Option<larp_overlay::generation::Backend>,
    pub(crate) forced_xess: Option<u32>,
}

// Report the renderer's selection only if that path can present.
// An unavailable proxy does not make plan() fall through to FSR.
fn available_auto(selected: Option<Generator>, ready: bool, intel_failed: bool) -> Option<larp_overlay::generation::Backend> {
    use larp_overlay::generation::Backend;
    match selected {
        Some(Generator::Dlss(_)) if ready => Some(Backend::Dlss),
        Some(Generator::Fsr) => Some(Backend::Fsr),
        Some(Generator::Xess(_)) if !ready && !intel_failed => Some(Backend::Xess),
        _ => None,
    }
}

pub(crate) fn generation() -> Option<MenuState> {
    use larp_overlay::generation::{Backend, Blocked, Cap, Live};
    let last = last_output()?;
    let xess = Xess::current();
    let (dlss, fsr, intel) = (streamline::frames_there(), fsrfg::there(), xess.available());
    let ready = streamline::ready();
    // Match plan(), including its DLSS upscaler requirement and proxy ownership.
    let active = dlss::active();
    let nvidia = dlss && dlss::active_dlss();
    let selected = select(0, 1, active, nvidia, fsr, intel);
    let auto = available_auto(selected, ready, xefg::failed());
    let backend = match last.name {
        "DLSS-G" => Some(Backend::Dlss),
        "FSR" => Some(Backend::Fsr),
        "XeSS" => Some(Backend::Xess),
        _ => None,
    };
    let measured = |provider| Cap {
        most: last.frames.limit.clamp(2, if provider == Backend::Dlss { 6 } else { 4 }),
        known: backend == Some(provider) && last.frames.limit >= 2 && last.frames.accepted > 1,
    };
    let mut generators = [
        if ready && nvidia {
            Ok(measured(Backend::Dlss))
        } else if ready && dlss {
            Err(Blocked::Unsupported("Select DLSS upscaling for DLSS frame generation."))
        } else {
            Err(Blocked::Unsupported(streamline::generation_notice()))
        },
        if fsr {
            Ok(Cap { most: 2, known: true })
        } else if fsrfg::failed() {
            Err(Blocked::Stopped)
        } else {
            Err(Blocked::NotInstalled)
        },
        if xess == Xess::Disabled {
            Err(Blocked::Unsupported("LARP_XESS_FG disables XeSS frame generation. Remove it and restart."))
        } else if xefg::failed() {
            Err(Blocked::Stopped)
        } else if !intel {
            Err(Blocked::NotInstalled)
        } else if ready {
            Err(Blocked::Startup)
        } else {
            Ok(measured(Backend::Xess))
        },
    ];
    let auto = if xess.rate().is_some() {
        // A missing Intel runtime cannot fall through to another generator.
        generators[..2].fill(Err(Blocked::Unsupported("LARP_XESS_FG requests XeSS for this run.")));
        generators[2].is_ok().then_some(Backend::Xess)
    } else { auto };
    Some(MenuState {
        live: Live {
            generators,
            auto,
            dlss_stack: streamline::stack(),
            switch_xess: true,
            running: backend.filter(|_| last.running()).map(|b| (b, last.frames.shown)),
            upscaling: active,
        },
        frames: last.frames,
        presenting: last.name,
        rate: streamline::requested() + 1,
        forced_xess: xess.rate(),
        provider: Backend::from_setting(CHOICE.load(Relaxed) as f64),
    })
}

/// A texture's change of state in the older kind of barrier, which Streamline's own are of as well.
///
/// # Safety
/// An open list; the texture is ours, in `from`, and lives until the list has run.
pub(super) unsafe fn turn(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    };
    // SAFETY: the caller's.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

pub(super) fn texture(device: &ID3D12Device, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.map_err(err("a texture for frame generation"))?;
    made.ok_or_else(|| "no texture for frame generation".into())
}

/// Copies of a frame's depth and motion.
pub(super) struct Copies {
    pub(super) depth: ID3D12Resource,
    pub(super) motion: ID3D12Resource,
    of: [(u64, u32, i32); 2],
    pub(super) resolve: std::sync::OnceLock<super::dlss::resolve::Pass>,
}

#[derive(Default)]
pub(super) struct Sets {
    all: Vec<Arc<Copies>>,
    next: usize,
}
static SETS_MADE: Mutex<Sets> = Mutex::new(Sets { all: Vec::new(), next: 0 });

/// What the upscaler's call says of a frame.
#[derive(Clone, Copy)]
pub(super) struct Said {
    pub(super) render: [u32; 2],
    pub(super) frame_ms: f32,
    /// The part of the motion texture that is used.
    pub(super) motion_size: [u32; 2],
    pub(super) motion_scale: [f32; 2],
    pub(super) jitter: [f32; 2],
    pub(super) reset: bool,
    pub(super) planes: [f32; 2],
    pub(super) fov: f32,
    pub(super) depth_inverted: bool,
    pub(super) motion_jittered: bool,
}

/// A frame, from its upscaler's call to its present.
pub(super) struct Inputs {
    pub(super) copies: Arc<Copies>,
    pub(super) said: Said,
    view: Option<View>,
    consumed: framewarp::ConsumedInput,
}

impl Inputs {
    pub(super) fn view(&self) -> Option<View> {
        self.view
    }

    pub(super) fn fits(&self) -> bool {
        let s = self.said;
        s.frame_ms.is_finite() && streamline::fit(s.jitter, s.motion_scale, s.planes, [s.render, s.motion_size], self.copies.of.map(|(w, h, _)| (w, h)))
    }

    #[cfg(test)]
    pub(super) fn synthetic(copies: Arc<Copies>, said: Said) -> Self {
        Self { copies, said, consumed: framewarp::snapshot_consumed(), view: View::of(&tests::at(0.0), said.planes, said.fov, said.depth_inverted) }
    }
}

impl Inputs {
    #[cfg(test)]
    pub(super) fn test(depth: ID3D12Resource, motion: ID3D12Resource, said: Said) -> Self {
        let copies = Arc::new(Copies { depth, motion, resolve: Default::default(), of: [(0, 0, 0); 2] });
        Self { copies, said, consumed: framewarp::snapshot_consumed(), view: None }
    }
}

impl Inputs {
    pub(super) fn warp(&self) -> Option<framewarp::WarpFrameInputs> {
        let s = self.said;
        let (width, height, _) = self.copies.of[0];
        if s.render.contains(&0) || u64::from(s.render[0]) > width || s.render[1] > height {
            return None;
        }
        Some(framewarp::WarpFrameInputs {
            view: self.view?,
            consumed: self.consumed,
            depth: self.copies.depth.clone(),
            depth_size: s.render,
            depth_inverted: s.depth_inverted,
            reset: s.reset,
            scale: [0, 1].map(|i| if s.motion_scale[i] == 0.0 { 1.0 } else { s.motion_scale[i] / s.motion_size[i].max(1) as f32 }),
        })
    }
}

#[cfg(test)]
pub(super) fn synthetic(depth: &ID3D12Resource, size: [u32; 2], view: View, consumed: framewarp::ConsumedInput) -> Inputs {
    // No generation in the hidden-window test. Only the depth is sampled.
    let copies = Arc::new(Copies {
        depth: depth.clone(), motion: depth.clone(), resolve: Default::default(),
        of: [(size[0].into(), size[1], 41); 2],
    });
    let said = Said {
        frame_ms: 16.0, render: size, motion_size: size, motion_scale: [1.0; 2], jitter: [0.0; 2], reset: false,
        planes: [view.near, view.far], fov: view.fov, depth_inverted: true, motion_jittered: false,
    };
    Inputs { copies, said, view: Some(view), consumed }
}

static WENT: Mutex<Option<Inputs>> = Mutex::new(None);
/// Frames with nothing of this at their present; with it but without a camera.
static WITHOUT: AtomicU64 = AtomicU64::new(0);
static NO_CAMERA: AtomicU64 = AtomicU64::new(0);


/// Records copies of depth and motion.
///
/// # Safety
/// An open list, which both textures are at home for; they live until it has run.
pub(super) unsafe fn copies(list: &ID3D12GraphicsCommandList7, depth: &ID3D12Resource, motion: &ID3D12Resource) -> Result<Arc<Copies>, String> {
    let device = &super::card::get().ok_or("there is no device")?.device;
    // SAFETY: the caller's. The lock protects rotation across recorder threads.
    unsafe { copy_into(&mut held(&SETS_MADE), device, list, depth, motion) }
}

/// # Safety
/// As for `copies`. The set belongs to the device recording this list.
pub(super) unsafe fn copy_into(
    sets: &mut Sets, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, depth: &ID3D12Resource, motion: &ID3D12Resource,
) -> Result<Arc<Copies>, String> {
    // SAFETY: descriptions of live textures.
    let descs = unsafe { [depth.GetDesc(), motion.GetDesc()] };
    let of = descs.each_ref().map(|d| (d.Width, d.Height, d.Format.0));
    let set = {
        if sets.all.first().is_some_and(|c| c.of != of) {
            // (Who still has one keeps it.)
            (sets.all, sets.next) = (Vec::new(), 0);
        }
        if let Some(free) = sets.all.iter().find(|set| Arc::strong_count(set) == 1) {
            free.clone()
        } else if sets.all.len() < KEPT + SETS {
            let like = |mut desc: D3D12_RESOURCE_DESC| {
                desc.Alignment = 0;
                desc.Layout = D3D12_TEXTURE_LAYOUT_UNKNOWN;
                desc.Flags &= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
                desc
            };
            let [d, m] = descs.map(like);
            let made = Arc::new(Copies {
                depth: texture(device, &d, REST)?, motion: texture(device, &m, REST)?, of, resolve: Default::default(),
            });
            sets.all.push(made.clone());
            made
        } else {
            return Err("all depth and motion copies are still in use".into());
        }
    };
    // SAFETY: the caller's; ours are at rest between lists.
    unsafe {
        for (to, from) in [(&set.depth, depth), (&set.motion, motion)] {
            turn(list, to, REST, D3D12_RESOURCE_STATE_COPY_DEST);
            list.CopyResource(to, from);
            turn(list, to, D3D12_RESOURCE_STATE_COPY_DEST, REST);
        }
    }
    Ok(set)
}

/// Latch camera and consumed look together on the recording thread.
pub(super) fn recorded(copies: Arc<Copies>, said: Said) -> Box<Inputs> {
    let consumed = framewarp::snapshot_consumed();
    let view = camera().and_then(|c| View::of(&c, said.planes, said.fov, said.depth_inverted));
    // The recording thread can already be a frame ahead. Only a validated
    // camera with a newer compatible watermark can supply a residual.
    if framewarp::wants_inputs() {
        framewarp::publish_view(view.filter(|_| !said.reset), consumed);
    }
    Box::new(Inputs { copies, said, view, consumed })
}

/// Only submitted lists supply presentation inputs. Keep a producer lease until the
/// submission fence passes even if a later list replaces this before present.
pub(super) fn went(mut inputs: Inputs) -> Arc<Copies> {
    let mut went = held(&WENT);
    inputs.said.reset |= went.as_ref().is_some_and(|before| before.said.reset);
    let lease = inputs.copies.clone();
    *went = Some(inputs);
    lease
}

/// The frame that is about to be shown.
pub(super) fn take() -> Option<Inputs> {
    held(&WENT).take()
}

/// Validate the input sizes before passing them to any vendor.
pub(super) fn checked(inputs: Option<Inputs>, generator: Option<Generator>) -> Option<Inputs> {
    let inputs = inputs.filter(Inputs::fits);
    if generator.is_some() {
        match &inputs {
            None => WITHOUT.fetch_add(1, Relaxed),
            Some(i) => NO_CAMERA.fetch_add(i.view().is_none().into(), Relaxed),
        };
    }
    inputs
}

/// Pictures without the interface, taken in turn: what is generated is generated from them, and the interface stays as it is.
pub(super) struct Bare {
    of: ([u32; 2], DXGI_FORMAT),
    all: Vec<(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE)>,
    _views: ID3D12DescriptorHeap,
    next: usize,
}

impl Bare {
    pub(super) fn next(there: &mut Option<Bare>, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE), String> {
        if there.as_ref().is_none_or(|b| b.of != (size, format)) {
            *there = Some(Bare::new(device, size, format)?);
        }
        let b = there.as_mut().ok_or("just made")?;
        b.next = (b.next + 1) % b.all.len();
        Ok(b.all[b.next].clone())
    }

    fn new(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<Bare, String> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: size[0].into(),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let heap = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: SETS as u32, ..Default::default() };
        // SAFETY: plain creations; as many views as the heap has room for.
        unsafe {
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&heap).map_err(err("views for frame generation"))?;
            let first = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let one = |i: usize| {
                let made = texture(device, &desc, BARE_REST)?;
                let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i };
                device.CreateRenderTargetView(&made, None, at);
                Ok::<_, String>((made, at))
            };
            Ok(Bare { of: (size, format), all: (0..SETS).map(one).collect::<Result<_, _>>()?, _views: views, next: 0 })
        }
    }

    /// # Safety
    /// As [`turn`].
    pub(super) unsafe fn begins(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource) {
        // SAFETY: the caller's.
        unsafe { turn(list, texture, BARE_REST, D3D12_RESOURCE_STATE_RENDER_TARGET) };
    }

    /// # Safety
    /// As [`turn`].
    pub(super) unsafe fn ends(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource) {
        // SAFETY: the caller's.
        unsafe { turn(list, texture, D3D12_RESOURCE_STATE_RENDER_TARGET, BARE_REST) };
    }
}

type Given = Option<(Arc<Copies>, Option<ID3D12Resource>, Option<(ID3D12Resource, [u32; 2])>)>;
static GIVEN: Mutex<VecDeque<Given>> = Mutex::new(VecDeque::new());
static EARLIER: Mutex<Option<View>> = Mutex::new(None);

/// Right before the present of the frame `number`: Streamline is given what there is of it. `bare`: its picture without the interface.
/// Returns whether to ask Streamline for its counters after this present.
pub(super) fn present(number: u64, count: u32, inputs: Option<Inputs>, bare: Option<ID3D12Resource>, field: Option<(ID3D12Resource, [u32; 2])>, size: [u32; 2], buffers: u32) -> bool {
    if count == 0 {
        // Finish the resize pause or retry Off while the last accepted options
        // are still On, even if there is no new upscaler input.
        if !streamline::ready() || !streamline::needs_off() {
            return false;
        }
        *held(&EARLIER) = None;
        streamline::present(number, None, size, buffers, 0);
        return true;
    }
    if !streamline::reflex_ready() {
        return false;
    }
    let mut earlier = held(&EARLIER);
    let view = inputs.as_ref().and_then(Inputs::view);
    let camera = view.as_ref().map(|view| for_streamline(view, earlier.as_ref().unwrap_or(view)));
    let frame = inputs.as_ref().map(|i| streamline::Frame {
        depth: &i.copies.depth,
        vectors: &i.copies.motion,
        render: i.said.render,
        vectors_size: i.said.motion_size,
        vectors_scale: i.said.motion_scale,
        jitter: i.said.jitter,
        // (Also where there is no frame before that the camera came from.)
        reset: i.said.reset || (camera.is_some() && earlier.is_none()),
        planes: i.said.planes,
        fov: i.said.fov,
        depth_inverted: i.said.depth_inverted,
        vectors_jittered: i.said.motion_jittered,
        camera,
        distortion: field.as_ref().map(|(resource, size)| (resource, *size)),
        hudless: bare.as_ref().map(|t| (t, BARE_REST.0 as u32)),
    });
    let generated = streamline::present(number, frame.as_ref(), size, buffers, count);
    *earlier = if generated { view } else { None };
    let mut given = held(&GIVEN);
    given.push_back(inputs.map(|i| (i.copies, bare, field)));
    while given.len() > KEPT {
        given.pop_front();
    }
    true
}

/// What the log says of it now and then.
pub(super) fn line() -> Option<String> {
    let last = *held(&LAST);
    let said = match last.name {
        name @ ("FSR" | "XeSS") => {
            format!("{name} frame generation: {} shown for the last frame", last.frames.shown.max(1))
        }
        _ => streamline::line()?,
    };
    let [without, blind] = [&WITHOUT, &NO_CAMERA].map(|n| n.load(Relaxed));
    Some(format!("{said}; {without} frames had no depth and motion, {blind} no camera"))
}

/// The engine's camera: its place in the world (rows: right, up, back, position), and how it sees.
#[derive(Clone, Copy, Debug)]
struct Camera {
    matrix: [[f32; 4]; 4],
    near: f32,
    far: f32,
    fov_degrees: f32,
    aspect: f32,
}

/// The one the calling thread draws with: that of the engine's viewport its last pass takes the upscaler's planes from.
fn camera() -> Option<Camera> {
    let base = super::hooks::base()?;
    let v = crate::engine::places().ok()?.viewports?;
    let block = crate::engine::thread_block();
    if block == 0 {
        return None;
    }
    // SAFETY: the thread's own data and the engine's, where the table for this build says they are; the number is held to what there is.
    unsafe {
        let flags = ((block + v.thread_flags) as *const u32).read_unaligned();
        let index = ((base + v.index[usize::from(flags & v.thread_mask != 0)]) as *const i32).read_volatile();
        if !(0..16).contains(&index) {
            return None;
        }
        let record = base + v.table + index as usize * v.record;
        let matrix = ((record + v.camera) as *const [[f32; 4]; 4]).read_volatile();
        let [near, far, fov_degrees, aspect] = ((record + v.perspective) as *const [f32; 4]).read_volatile();
        Some(Camera { matrix, near, far, fov_degrees, aspect })
    }
}

/// NGX uses the same row-vector convention. Supply only a validated camera from this dispatch.
pub(super) fn rr_matrices(said: &Said) -> Option<[[[f32; 4]; 4]; 2]> {
    let view = View::of(&camera()?, said.planes, said.fov, said.depth_inverted)?;
    Some([single(&view.from_world), single(&view.to_clip)])
}

fn for_streamline(view: &View, before: &View) -> streamline::Camera {
    let [right, up, forward, position] = view.axes();
    streamline::Camera {
        view_to_clip: single(&view.to_clip),
        clip_to_view: single(&view.from_clip),
        clip_to_prev_clip: single(&view.clip_to_clip_of(before)),
        prev_clip_to_clip: single(&before.clip_to_clip_of(view)),
        position,
        up,
        right,
        forward,
        near: view.near,
        far: view.far,
        fov: view.fov,
        aspect: view.aspect,
    }
}

type M4 = [[f64; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn single(m: &M4) -> [[f32; 4]; 4] {
    m.map(|row| row.map(|v| v as f32))
}

/// A camera as the feature wants it. Vectors are rows and a matrix stands
/// to their right, as in the title: translation in the fourth row.
#[derive(Clone, Copy)]
pub(super) struct View {
    /// Camera space to the world, and back.
    pub(super) to_world: M4,
    pub(super) from_world: M4,
    /// Camera space to clip space without jitter, and back.
    pub(super) to_clip: M4,
    pub(super) from_clip: M4,
    pub(super) near: f32,
    pub(super) far: f32,
    /// Radians.
    pub(super) fov: f32,
    pub(super) aspect: f32,
}

impl View {
    /// From the title's camera, if it is one: finite, its axes of length
    /// one and at right angles, and its projection the one the dispatch
    /// names.
    fn of(camera: &Camera, planes: [f32; 2], fov_given: f32, depth_inverted: bool) -> Option<View> {
        let m = camera.matrix;
        let axis = |i: usize| [f64::from(m[i][0]), f64::from(m[i][1]), f64::from(m[i][2])];
        let (right, up, back, at) = (axis(0), axis(1), axis(2), axis(3));
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let all = [right, up, back, at];
        if !all.iter().flatten().all(|v| v.is_finite()) {
            return None;
        }
        let unit = |a: [f64; 3]| (dot(a, a) - 1.0).abs() < 0.02;
        let square = |a: [f64; 3], b: [f64; 3]| dot(a, b).abs() < 0.02;
        if !(unit(right) && unit(up) && unit(back) && square(right, up) && square(up, back) && square(back, right)) {
            return None;
        }
        // Whichever way round the record has them (the title swaps the
        // dispatch's two when its depth is inverted).
        let (near, far) = (f64::from(camera.near.min(camera.far)), f64::from(camera.near.max(camera.far)));
        let fov = f64::from(camera.fov_degrees).to_radians();
        let aspect = f64::from(camera.aspect);
        if !(near > 0.0 && far > near && far.is_finite() && fov > 0.01 && fov < 3.1 && aspect > 0.1 && aspect < 10.0) {
            return None;
        }
        // The dispatch's planes and field of view come from this record.
        let (least, most) = (f64::from(planes[0].min(planes[1])), f64::from(planes[0].max(planes[1])));
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-3 * a.abs().max(b.abs());
        if !(close(near, least) && close(far, most) && close(fov, f64::from(fov_given))) {
            return None;
        }
        let to_world = [
            [right[0], right[1], right[2], 0.0],
            [up[0], up[1], up[2], 0.0],
            [back[0], back[1], back[2], 0.0],
            [at[0], at[1], at[2], 1.0],
        ];
        // The inverse of a rotation and a translation.
        let from_world = [
            [right[0], up[0], back[0], 0.0],
            [right[1], up[1], back[1], 0.0],
            [right[2], up[2], back[2], 0.0],
            [-dot(at, right), -dot(at, up), -dot(at, back), 1.0],
        ];
        // The camera looks down its negative third axis; depth runs from 0
        // at the near plane to 1 at the far one, or the other way round.
        let (sx, sy) = (1.0 / ((fov / 2.0).tan() * aspect), 1.0 / (fov / 2.0).tan());
        let (a, b) = if depth_inverted {
            (near / (far - near), near * far / (far - near))
        } else {
            (far / (near - far), near * far / (near - far))
        };
        let to_clip = [[sx, 0.0, 0.0, 0.0], [0.0, sy, 0.0, 0.0], [0.0, 0.0, a, -1.0], [0.0, 0.0, b, 0.0]];
        let from_clip = [[1.0 / sx, 0.0, 0.0, 0.0], [0.0, 1.0 / sy, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0 / b], [0.0, 0.0, -1.0, a / b]];
        Some(View { to_world, from_world, to_clip, from_clip, near: near as f32, far: far as f32, fov: fov as f32, aspect: aspect as f32 })
    }

    /// This camera's clip space to `other`'s.
    pub(super) fn clip_to_clip_of(&self, other: &View) -> M4 {
        mul(&mul(&mul(&self.from_clip, &self.to_world), &other.from_world), &other.to_clip)
    }

    /// Row-major camera matrices for XeSS.
    pub(super) fn matrices(&self) -> ([f32; 16], [f32; 16]) {
        (single(&self.from_world).as_flattened().try_into().unwrap(), single(&self.to_clip).as_flattened().try_into().unwrap())
    }

    /// World-space right, up, forward and position for FSR and Streamline.
    pub(super) fn axes(&self) -> [[f32; 3]; 4] {
        let row = |i: usize, sign: f64| [0, 1, 2].map(|j| (self.to_world[i][j] * sign) as f32);
        [row(0, 1.0), row(1, 1.0), row(2, -1.0), row(3, 1.0)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f9_reads_the_last_present_for_fsr_and_xess() {
        // Run in a child so the global presentation counters cannot race other tests.
        const CASE: &str = "VODKA_TEST_F9_PRESENT";
        if std::env::var_os(CASE).is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env(CASE, "1")
                .output().unwrap();
            let log = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && log.contains("1 passed"), "{log}");
            return;
        }
        for each in [2, 3, 4, 1] {
            let sample = Output::completed(Some(Generator::Xess(3)), None, false,
                Some(Generation { limit: 4, accepted: 4, shown: each }), each);
            observed(sample);
            assert_eq!(last_output(), Some(sample));
            assert_eq!(shown_for_one(), (each > 1).then_some(each as f32));
        }
        observed(Output::completed(Some(Generator::Fsr), None, true, None, 2));
        assert_eq!(last_output().unwrap().name, "FSR");
        assert_eq!(shown_for_one(), Some(2.0));
        missed();
        assert_eq!(last_output(), Some(Output::NONE));
        assert_eq!(shown_for_one(), None);
        let _publishing = held(&LAST);
        assert_eq!(last_output(), None);
    }

    #[test]
    fn auto_in_the_menu_does_not_advertise_an_unused_fallback() {
        use larp_overlay::generation::Backend;
        let all = select(0, 1, true, true, true, true);
        assert_eq!(available_auto(all, false, false), None);
        assert_eq!(available_auto(all, true, false), Some(Backend::Dlss));
        let intel = select(0, 1, true, false, false, true);
        assert_eq!(available_auto(intel, true, false), None);
        assert_eq!(available_auto(intel, false, true), None);
        assert_eq!(available_auto(intel, false, false), Some(Backend::Xess));
        assert_eq!(available_auto(select(0, 1, true, false, true, true), true, true), Some(Backend::Fsr));
    }

    #[test]
    fn auto_reserves_the_intel_chain_even_before_interpolation_is_enabled() {
        assert!(owner(0, false, false, true));
        assert!(owner(3, true, true, true));
        assert!(!owner(0, true, false, true));
        assert!(!owner(0, false, true, true));
        assert!(!owner(2, false, false, true));
    }

    #[test]
    fn xess_startup_uses_normal_multipliers_without_replacing_saved_preferences() {
        // Each process gets one startup decision and its own presentation globals.
        const CASE: &str = "VODKA_TEST_XESS_OVERRIDE";
        if let Ok(case) = std::env::var(CASE) {
            let request = Xess::current();
            let forced = match case.as_str() {
                "profile" => None,
                "disabled" => Some(0),
                rate => Some(rate.parse::<u32>().unwrap()),
            };
            assert_eq!(request, match forced {
                None => Xess::Profile,
                Some(0) => Xess::Disabled,
                Some(n) => Xess::Rate(n),
            });
            for provider in 0..=3 {
                choose(Some(provider as f64));
                for count in 0..=5 {
                    streamline::generate(Some(count as f64));
                    let (which, extra) = match forced {
                        Some(rate @ 2..=4) => (3, rate - 1),
                        _ => (provider, count),
                    };
                    assert_eq!(request.request(), (which, extra));
                    assert_eq!(allows_dlss(), which <= 1);
                    let intel = forced != Some(0) && xefg::there();
                    assert_eq!(intel_requested(), which == 3 && extra > 0 && intel);
                    let selected = select(which, extra, true, true, true, request.available());
                    if which == 3 {
                        assert_eq!(selected, (extra > 0 && intel).then_some(Generator::Xess(extra.min(3))));
                        assert_eq!(plan().1 == Owner::Intel, extra > 0 && intel);
                    } else if extra != 0 {
                        assert_eq!(selected, Some(if which == 2 { Generator::Fsr } else { Generator::Dlss(extra) }));
                    }
                    let menu = generation().unwrap();
                    assert_eq!(menu.forced_xess, forced.filter(|&n| n != 0));
                    assert_eq!(menu.rate, count + 1);
                    assert_eq!(menu.provider, larp_overlay::generation::Backend::from_setting(provider as f64));
                    if forced == Some(0) {
                        assert!(matches!(menu.live.generators[2], Err(larp_overlay::generation::Blocked::Unsupported(_))));
                    }
                }
            }
            return;
        }
        let root = std::env::temp_dir().join(format!("native-xess-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for file in ["libxess_fg.dll", "libxell.dll"] {
            std::fs::write(root.join(file), b"discovery fixture only").unwrap();
        }
        for (text, expected) in [("", "profile"), ("  ", "profile"), ("0", "disabled"), ("off", "disabled"),
            ("junk", "disabled"), ("1", "disabled"), ("5x", "disabled"), ("6", "disabled"),
            (" 2X ", "2"), ("3x", "3"), ("4", "4")] {
            for present in ["0", "1"] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", std::thread::current().name().unwrap()])
                    .env(CASE, expected).env("LARP_XESS_FG", text)
                    .env("LARP_PC_XESS", present).env("LARP_XESS_PATH", &root)
                    .output().unwrap();
                let log = String::from_utf8_lossy(&output.stdout);
                assert!(output.status.success() && log.contains("1 passed"), "{text:?} {present}: {log}");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn direct_reflex_holds_sleep_before_the_first_usable_upscale() {
        for choice in [0, 2] {
            assert!(select(choice, 1, false, false, true, false).is_none());
            assert!(direct_request(choice, 1, true, false));
            assert!(!direct_request(choice, 0, true, false));
            assert!(!direct_request(choice, 1, false, false));
        }
        assert!(!direct_request(1, 1, true, true));
        assert!(!direct_request(3, 1, true, false));
        assert!(direct_request(3, 1, false, true));
    }

    #[test]
    fn one_swap_chain_has_the_window_and_none_lies_over_streamlines() {
        assert_eq!(window(false, true, false), Owner::Amd);
        assert_eq!(window(true, true, false), Owner::Intel);
        assert_eq!(window(false, true, true), Owner::Plain);
        assert_eq!(window(false, false, false), Owner::Plain);
    }

    #[test]
    fn only_one_generator_for_each_upscaler_and_explicit_choices_never_fall_through() {
        use Generator::*;
        for n in 1..=5 {
            assert_eq!(select(0, n, true, true, true, true), Some(Dlss(n)));
            assert_eq!(select(0, n, true, false, true, true), Some(Fsr));
            assert_eq!(select(0, n, true, false, false, true), Some(Xess(n.min(3))));
            assert_eq!(select(1, n, true, false, true, true), None);
            assert_eq!(select(2, n, true, true, true, true), Some(Fsr));
            assert_eq!(select(3, n, true, true, true, true), Some(Xess(n.min(3))));
            for choice in 0..=3 {
                assert_eq!(select(choice, n, false, true, true, true), None);
                assert_eq!(select(choice, 0, true, true, true, true), None);
            }
        }
    }

    #[test]
    fn a_provider_switch_reports_accepted_options_and_actual_presents_separately() {
        let off = Output::NONE.frames;
        let dlss = Generation { limit: 4, accepted: 3, shown: 3 };
        let intel = Generation { limit: 2, accepted: 2, shown: 2 };
        let refused = Output::completed(Some(Generator::Fsr), Some(dlss), false, None, 1);
        assert_eq!(refused, Output { name: "DLSS-G", frames: dlss });
        assert!(refused.running());
        let priming = Output::completed(Some(Generator::Fsr), Some(off), true, None, 1);
        assert_eq!(priming.frames, Generation { limit: 2, accepted: 2, shown: 1 });
        assert!(!priming.running());
        let pair = Output::completed(Some(Generator::Fsr), None, true, None, 2);
        assert!(pair.running());
        assert_eq!(pair.name, "FSR");
        let limited = Output::completed(Some(Generator::Xess(3)), None, false, Some(intel), 2);
        assert_eq!(limited, Output { name: "XeSS", frames: intel });
        assert!(limited.running());
        assert_eq!(Output::completed(None, Some(off), true, Some(intel), 1), Output::NONE);
        assert_eq!(Output::completed(Some(Generator::Fsr), None, false, None, 1), Output::NONE);
        let missing = Generation { shown: 0, ..intel };
        let last = Output::completed(Some(Generator::Xess(3)), None, false, Some(missing), 1);
        assert_eq!(last.frames, missing);
        assert!(!last.running());
    }

    #[test]
    fn missing_or_failed_provider_output_cannot_inflate_the_hud() {
        for sample in [
            Output::completed(Some(Generator::Dlss(3)), None, false, None, 1),
            Output::completed(Some(Generator::Fsr), None, false, None, 1),
            Output::completed(Some(Generator::Xess(3)), None, false, None, 1),
            Output::completed(None, None, false, None, 1),
        ] {
            assert!(!sample.running());
            assert_eq!(sample.frames.accepted, 0);
            assert_eq!(sample.frames.shown.max(1), 1);
        }
    }

    pub(super) fn at(x: f32) -> Camera {
        let matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [x, 0.0, 0.0, 1.0]];
        Camera { matrix, near: 0.1, far: 1000.0, fov_degrees: 60.0, aspect: 16.0 / 9.0 }
    }

    fn seen(p: [f64; 3], view: &View) -> [f64; 4] {
        let v = mul(&[[p[0], p[1], p[2], 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], &mul(&view.from_world, &view.to_clip))[0];
        [v[0] / v[3], v[1] / v[3], v[2] / v[3], v[3]]
    }

    #[test]
    fn a_point_is_found_where_it_was_the_frame_before() {
        let view = |x| View::of(&at(x), [0.1, 1000.0], 60f32.to_radians(), true).unwrap();
        let (now, before) = (view(1.0), view(0.0));
        let point = [2.0, 1.0, -10.0];
        let [x, y, z, _] = seen(point, &now);
        let there = mul(&[[x, y, z, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], &now.clip_to_clip_of(&before))[0];
        let was = seen(point, &before);
        assert!((0..3).all(|i| (there[i] / there[3] - was[i]).abs() < 1e-6), "{there:?} {was:?}");
        assert!(was[0] > x, "it was further to the right before the camera went there");
    }

    #[test]
    fn a_camera_of_another_picture_is_none() {
        assert!(View::of(&at(0.0), [0.1, 500.0], 60f32.to_radians(), true).is_none());
        assert!(View::of(&at(0.0), [1000.0, 0.1], 50f32.to_radians(), true).is_none());
    }
}
