// VODKA Continued, 2026-12-28. Apply skuzadev's XeLL wait and recovery handling (0e53bc94) to Native.
// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt Sanjxz's DLSS-G extent checks (626106f7) and pause on missing inputs.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Qualify the generation sample with the host present result.
// VODKA Continued, 2026-12-26. Apply frame generation Off at present.
// VODKA Continued, 2026-12-26. Skip the monitor lookup when waiting for a refresh.
//! The screen: what the engine shows goes into the buffer its window shows next (`docs/PC_RENDER.md`, "Present").
//!
//! The engine presents its picture and, in most modes, a second one over it: the interface, in a size of its own, its colours multiplied by how
//! much they cover. The console's display lays one over the other. Here a draw does, straight into the swap chain's buffer, when the engine's
//! thread that feeds the queues comes to the present: what drew the pictures is on its way by then, on the same queue, and it is certain which
//! buffer is next.
//!
//! Over both lie the panels of ours that are open ([`crate::panels`]): the draw reads their texels from ordinary memory, as they were painted.
//!
//! The window is the engine's own ([`crate::system`] makes it); [`frames`] counts what it shows, and [`pictures`] of it are for whoever asks.
use std::collections::BTreeMap;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{BOOL, Interface};

use super::slow::{self, On};
use super::submit::lock;
use super::textures::{Tex, Textures};
use super::framegen::{Generator, Owner};
use super::{framegen, frames, framewarp, nr, fsrfg, hdr, pictures, reflex, streamline, xefg};
use crate::d3d::err;
use crate::panels::Pane;
use crate::system::{self, window};
use crate::title::get;

/// Buffers of the window: one is on the screen, one waits for it, one is drawn into.
const BUFFERS: u32 = 3;
/// Presents the card may not be through with. The next one waits.
const IN_THE_AIR: usize = 8;
const CORNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_corner.dxil"));
const TEXEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_texel.dxil"));
const PANE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_pane.dxil"));

static REDUCTION: AtomicU32 = AtomicU32::new(0.0_f32.to_bits());
static EXPOSURE_SCALE: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());

/// A fraction up to one, or a percentage above one.
pub(crate) fn set_color_filter(percent_or_part: Option<f64>) {
    let value = percent_or_part.filter(|v| v.is_finite()).unwrap_or(0.0);
    let reduction = if value > 1.0 { value / 100.0 } else { value };
    REDUCTION.store((reduction.clamp(0.0, 1.0) as f32).to_bits(), Relaxed);
}

pub(crate) fn set_exposure_ev(ev: Option<f64>) {
    let ev = ev.filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-2.0, 2.0);
    EXPOSURE_SCALE.store(2.0_f32.powf(ev as f32).to_bits(), Relaxed);
}

/// One of the pictures of a present, as the engine describes it. (Each covers the whole screen: it asks for nothing else.)
#[repr(C)]
pub(crate) struct Plane {
    token: u64,
    count: u32,
    resources: *const usize,
    part: [usize; 2],
    colours: u32,
    rest: [u32; 7],
}
const _: () = assert!(size_of::<Plane>() == 72);
/// The colours of a picture for a screen in HDR (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`).
const BRIGHT: u32 = 12;

/// Somebody who wants to have what the window shows.
pub(crate) trait Shots: Send {
    fn wants(&self, frame: u64) -> bool;
    fn take(&self, frame: u64, shot: Shot);
}

/// What the window showed.
#[derive(Clone)]
pub(crate) struct Shot {
    pub(crate) size: [u32; 2],
    pub(crate) format: DXGI_FORMAT,
    /// From one row to the next.
    pub(crate) pitch: usize,
    pub(crate) rows: Vec<u8>,
    /// As [`Laid::white`].
    pub(crate) white: f32,
}

pub(crate) struct Screen(Mutex<State>);

struct State {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    textures: Arc<Textures>,
    shots: Box<dyn Shots>,
    /// The window for pictures of a size, once there is one.
    window: fn([u32; 2]) -> Option<usize>,
    /// What of ours lies over a picture of a size.
    over: fn([u32; 2]) -> Vec<Arc<Pane>>,
    sheets: Vec<Sheet>,
    pass: Pass,
    air: Air,
    nr: nr::State,
    /// For frame generation.
    bare: Option<framegen::Bare>,
    fsr: fsrfg::Generator,
    chain: Option<Chain>,
    /// The window is gone, and the run ends.
    lost: bool,
    shown: u64,
    covered: u64,
    microseconds: u64,
    whys: BTreeMap<String, u64>,
}

impl Screen {
    /// `queue`: the one the engine's graphics lists run on.
    pub(crate) fn new(
        device: &ID3D12Device,
        queue: ID3D12CommandQueue,
        textures: Arc<Textures>,
        shots: Box<dyn Shots>,
        window: fn([u32; 2]) -> Option<usize>,
        over: fn([u32; 2]) -> Vec<Arc<Pane>>,
    ) -> Result<Screen, String> {
        Ok(Screen(Mutex::new(State {
            device: device.clone(),
            queue,
            textures,
            shots,
            window,
            over,
            sheets: Vec::new(),
            pass: Pass::new(device)?,
            air: Air::new(device)?,
            nr: nr::State::default(),
            bare: None,
            fsr: fsrfg::Generator::default(),
            chain: None,
            lost: false,
            shown: 0,
            covered: 0,
            microseconds: 0,
            whys: BTreeMap::new(),
        })))
    }

    /// The engine shows a frame of `count` pictures.
    ///
    /// # Safety
    /// So many of them are at `first`, as the engine describes them. What draws them was given to the queue.
    pub(crate) unsafe fn show(&self, count: u32, first: *const Plane) {
        let mut s = lock(&self.0);
        if s.lost || count == 0 || first.is_null() {
            drop(framegen::take());
            s.fsr.reset();
            framegen::missed();
            framewarp::missed_present();
            return;
        }
        let began = Instant::now();
        // SAFETY: the caller's.
        let done = s.show(unsafe { std::slice::from_raw_parts(first, count as usize) });
        s.microseconds += began.elapsed().as_micros() as u64;
        slow::spent(On::Screen, began.elapsed());
        if let Err(why) = done {
            s.fsr.reset();
            framegen::missed();
            s.nr.discard();
            framewarp::missed_present();
            // (A device that is gone does not come back.)
            // SAFETY: a plain query.
            if unsafe { s.device.GetDeviceRemovedReason() }.is_err() {
                system::lost(&format!("a present: {why}{}", super::crash::told(&s.device)));
            }
            note(&mut s.whys, why);
        }
    }

    pub(crate) fn line(&self) -> String {
        let s = lock(&self.0);
        let chain = s.chain.as_ref().map_or("no window yet".into(), |c| {
            let white = if c.white > 0.0 { format!(", in HDR with white at {} nits", c.white) } else { String::new() };
            format!("{}x{} of format {}{}{white}", c.size[0], c.size[1], c.format.0, if c.tears { ", not held by the screen's refresh" } else { "" })
        });
        format!(
            "screen: {} frames shown, {} with something laid over the picture ({chain}); {:.1} ms in that; {} lists; not shown: {:?}",
            s.shown,
            s.covered,
            s.microseconds as f64 / 1000.0,
            s.air.all.len(),
            s.whys
        )
    }
}

/// Something was not shown. The log has it once.
fn note(whys: &mut BTreeMap<String, u64>, why: String) {
    if !whys.contains_key(&why) {
        tracing::warn!("PC renderer: not shown: {why}");
    }
    *whys.entry(why).or_default() += 1;
}

/// The formats a window shows, without what they say of how colours are kept: what the display is given is what lies in the texture.
fn shown_as(format: u32) -> Option<DXGI_FORMAT> {
    Some(match format {
        27..=29 => DXGI_FORMAT_R8G8B8A8_UNORM,
        87 | 90 | 91 => DXGI_FORMAT_B8G8R8A8_UNORM,
        23 | 24 => DXGI_FORMAT_R10G10B10A2_UNORM,
        9 | 10 => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => return None,
    })
}

// A zero dimension would ask DXGI to infer a size from the window.
// Reject it before creating or resizing the swap chain.
fn picture_size(width: u64, height: u32) -> Option<[u32; 2]> {
    let size = [u32::try_from(width).ok()?, height];
    (!size.contains(&0)).then_some(size)
}

#[test]
fn picture_size_rejects_empty_or_truncated_surfaces() {
    assert_eq!(picture_size(5120, 1440), Some([5120, 1440]));
    assert_eq!(picture_size(0, 1440), None);
    assert_eq!(picture_size(3840, 0), None);
    assert_eq!(picture_size((1 << 32) + 3840, 1080), None);
}

impl State {
    fn show(&mut self, planes: &[Plane]) -> Result<(), String> {
        super::sharpen::trim_disabled();
        let ((generator, owner), _pair) = reflex::nvapi::plan();
        self.show_with(planes, generator, framegen::take(), owner)
    }

    fn show_with(&mut self, planes: &[Plane], generator: Option<Generator>, inputs: Option<framegen::Inputs>, owner: Owner) -> Result<(), String> {
        let inputs = framegen::checked(inputs, generator);
        let frame = frames::so_far() + 1;
        // The picture is the one for a bright screen, if there is one (it comes second then); else the first.
        let under = planes.iter().position(|p| p.colours == BRIGHT).unwrap_or(0);
        let texture = |p: &Plane| -> Result<(Arc<Tex>, DXGI_FORMAT), String> {
            if p.count == 0 || p.resources.is_null() {
                return Err("a present without a picture".into());
            }
            // SAFETY: the engine's array of as many resources.
            let object = unsafe { get::<usize>(p.resources as usize) };
            let tex = self.textures.get(object).ok_or("nothing was drawn into its picture")?;
            let format = shown_as(tex.format).ok_or_else(|| format!("no window shows format {}", tex.format))?;
            Ok((tex, format))
        };
        let (picture, source) = texture(&planes[under])?;
        let bright = planes[under].colours == BRIGHT;
        let format = if bright { DXGI_FORMAT_R10G10B10A2_UNORM } else { source };
        // (More than one over the picture never comes.)
        let over = planes.iter().enumerate().find(|&(i, _)| i != under).map(|(_, p)| texture(p).map(|(t, f)| (t, f, p.colours == BRIGHT))).transpose()?;
        let size = picture_size(picture.title.width, picture.title.height).ok_or("invalid picture size for presentation")?;
        // A Streamline proxy owns its factory and queue for the run. Never put a
        // second proxy on it. Native chains may change owner after the queue drains.
        debug_assert!(owner == Owner::Plain || !streamline::ready());
        let window = match &self.chain {
            Some(chain) => chain.window,
            None => (self.window)(size).ok_or("there is no window")?,
        };
        if self.chain.as_ref().is_some_and(|c| c.asked != owner) {
            framegen::missed();
            self.air.settle(&self.queue)?;
            if let Some(x) = self.chain.as_mut().and_then(|c| c.intel.as_mut()) {
                x.disable()?;
            }
            if let Some(amd) = self.chain.as_mut().and_then(|c| c.amd.as_mut()) {
                amd.quiet()?;
            }
            self.chain = None;
            self.fsr.reset();
        }
        if self.chain.is_none() {
            self.chain = Some(Chain::new(&self.device, &self.queue, window, size, format, owner)?);
        }
        if !window::lives(window) {
            framegen::missed();
            self.lost = true;
            system::end("its window is gone");
            return Ok(());
        }
        let chain = self.chain.as_mut().ok_or("there is no window")?;
        if (chain.size, chain.format) != (size, format) {
            self.air.settle(&self.queue)?;
            for flight in &mut self.air.all {
                flight.warp = None;
            }
            framewarp::resized();
            chain.change(&self.device, size, format)?;
            self.fsr.reset();
        }
        chain.white = chain.colour.update(&chain.swap, window, format)?;
        let panes = (self.over)(size);
        let number = reflex::prepare_present();
        let dlss = match generator {
            Some(Generator::Dlss(count)) if streamline::ready() && window::drawable(window) => count,
            _ => 0,
        };
        // Shut down the previous generator before even the first of a manual pair.
        let mut sample = dlss == 0 && framegen::present(number, 0, None, None, None, size, BUFFERS);
        let fsr = generator == Some(Generator::Fsr) && streamline::generating() == 0;
        // (By hand where AMD's swap chain does not have the window.)
        let by_hand = fsr && chain.amd.is_none();
        let wants_bare = fsr || (chain.intel.is_some() && generator.is_some()) || (dlss != 0 && over.is_some());
        let bare = if wants_bare && inputs.is_some() {
            framegen::Bare::next(&mut self.bare, &self.device, size, format).map_err(|why| note(&mut self.whys, why)).ok()
        } else {
            None
        };
        if !by_hand {
            // In-flight lists still hold their own context, including all UAVs.
            self.fsr = fsrfg::Generator::default();
        } else if bare.is_none() {
            self.fsr.reset();
        }
        // Both flips share a single snapshot. The generated image already has the scene adjustments.
        let original = Laid::new(Part { texture: &picture.resource, format: source, bright: planes[under].colours == BRIGHT }, chain.white);
        let mut enhanced = None;
        let mut second_nr = None;
        let mut due = None;
        let mut shown = 1;
        let mut warped = framewarp::Picture::default();
        let n = loop {
            let n = self.air.open(&self.device)?;
            let flight = &mut self.air.all[n];
            let list = flight.list.clone();
            // SAFETY: a plain query, repeated after each flip.
            let turn = unsafe { chain.swap.GetCurrentBackBufferIndex() } as usize;
            let (buffer, view) = &chain.targets[turn];
            let bright = planes[under].colours == BRIGHT;
            if due.is_none() {
                enhanced = self.nr.present(&self.device, &list, &picture.resource, size, source, bright, inputs.as_ref(), &mut flight.nr);
            } else {
                flight.nr = second_nr.take();
            }
            let (texture, format_in) = enhanced.as_ref().map_or((&picture.resource, source), |(t, f)| (t, *f));
            if due.is_none() {
                if framewarp::wants_inputs() {
                    flight.copies = inputs.as_ref().map(|i| i.copies.clone());
                    warped = flight.warp.get_or_insert_with(Default::default).record(
                        &self.device, &self.queue, &list, texture,
                        if enhanced.is_some() { D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE } else { D3D12_RESOURCE_STATE_COMMON },
                        format_in, size, over.is_some(), inputs.as_ref(),
                        // A rejected Off request leaves the previous DLSS-G options active.
                        generator.is_some() || streamline::generating() != 0, dlss != 0 && bare.is_some(),
                    );
                } else {
                    flight.warp = None;
                }
            }
            let texture = warped.scene.as_ref().unwrap_or(texture);
            let scene = Laid { under: Part { texture, format: format_in, bright }, over: None, ..original };
            let mut generated = None;
            if due.is_none() && let (Some((target, rtv)), Some(input)) = (&bare, &inputs) {
                // Use a typed, separate picture even with no interface. The title's own
                // texture can be typeless and rests in COMMON, outside our barriers.
                flight.inputs = Some((input.copies.clone(), target.clone()));
                unsafe {
                    framegen::Bare::begins(&list, target);
                    self.pass.draw(&self.device, &list, 2 * n as u32, *rtv, size, format, &scene)?;
                    framegen::Bare::ends(&list, target);
                }
                if by_hand {
                    generated = self.fsr.record(&self.device, &list, &chain.swap, input, target, size, format, chain.white > 0.0);
                    // A failed dispatch can already have recorded work.
                    flight.fsr = self.fsr.context.clone();
                }
            }
            let scene_shot = generated.is_none() && self.shots.wants(frame);
            let photo = if generated.is_none() { pictures::claim_photo() } else { None };
            let [before_panels, after_panels] = readback_passes(photo.is_some(), scene_shot, !panes.is_empty());
            // SAFETY: the submitter holds both engine planes through the two submissions.
            // Each flight retains its resources, sheets and private descriptor slots.
            let reads = unsafe {
                if let Some(t) = &generated {
                    framegen::turn(&list, t, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
                }
                barrier(&list, buffer, Use::Shown, Use::Target);
                let laid = Laid {
                    under: match &generated {
                        Some(texture) => Part { texture, format, bright: chain.white > 0.0 },
                        None => Part { texture, format: format_in, bright },
                    },
                    over: over.as_ref().map(|(t, f, bright)| Part { texture: &t.resource, format: *f, bright: *bright }),
                    white: chain.white,
                    reduction: if generated.is_some() { 0.0 } else { scene.reduction },
                    exposure_scale: if generated.is_some() { 1.0 } else { scene.exposure_scale },
                };
                self.pass.draw(&self.device, &list, 2 * n as u32 + 1, *view, size, format, &laid)?;
                if let Some(t) = &generated {
                    framegen::turn(&list, t, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
                }
                let before = if before_panels {
                    barrier(&list, buffer, Use::Target, Use::CopiedFrom);
                    let read = read_back(&self.device, &list, buffer).ok();
                    barrier(&list, buffer, Use::CopiedFrom, Use::Target);
                    read
                } else {
                    None
                };
                for pane in &panes {
                    let sheet = Sheet::of(&mut self.sheets, &self.device, pane, self.air.fence.GetCompletedValue());
                    let laid = sheet.and_then(|at| self.pass.lay(&self.device, &list, format, pane, at, chain.white));
                    if let Err(why) = laid { note(&mut self.whys, format!("a panel: {why}")); }
                }
                let mut now = Use::Target;
                let after = if after_panels {
                    barrier(&list, buffer, now, Use::CopiedFrom);
                    now = Use::CopiedFrom;
                    match read_back(&self.device, &list, buffer) {
                        Ok(read) => Some(read),
                        Err(why) if scene_shot => return Err(why),
                        Err(_) => None,
                    }
                } else {
                    None
                };
                barrier(&list, buffer, now, Use::Shown);
                [before, after]
            };
            if let Some(amd) = &mut chain.amd {
                let given = match (&inputs, &bare) {
                    (Some(i), Some((t, _))) if fsr => Some((i, t)),
                    _ => None,
                };
                amd.record(&self.device, &list, given, size, format, chain.white > 0.0);
            }
            let reading = reads.iter().any(Option::is_some);
            // A failed Signal or wait can leave submitted copies in progress.
            // Their destinations stay with this list until fence completion.
            flight.readbacks = reads;
            if let Some(intel) = &mut chain.intel {
                let tags = match (generator, &inputs, &bare) {
                    (Some(Generator::Xess(n)), Some(i), Some((t, _))) => Some((i, t, n)),
                    _ => None,
                };
                if let Err(why) = intel.tag(&list, tags, size) {
                    intel.warn(why);
                    intel.disable()?;
                }
            }
            // FSR draws the real picture on a second list. Air::open can
            // retire the first flight before that list has even been recorded.
            if generated.is_some() && enhanced.is_some() {
                second_nr = flight.nr.clone();
            }
            flight.pictures.push(picture.clone());
            flight.pictures.extend(over.as_ref().map(|(t, ..)| t.clone()));
            if generated.is_none() && crate::settings::raw_running()
                && let Some(passes) = super::dlss::raw::passes()
            {
                passes.next_frame(&list);
            }
            self.air.fly(n, &self.queue)?;
            self.sheets.iter_mut().filter(|s| s.until == u64::MAX).for_each(|s| s.until = self.air.n);
            if generated.is_some() {
                let first = Instant::now();
                chain.present(number)?;
                // Queue the real draw before sleeping. No other frame can be submitted
                // on this thread in between, and a blocking flip consumes the wait.
                let ms = inputs.as_ref().unwrap().said.frame_ms.clamp(1.0, 100.0);
                due = Some(first + Duration::from_secs_f32(ms * 0.0005));
                shown = 2;
                continue;
            }
            if reading {
                self.air.settle(&self.queue)?;
                let [before, after] = std::mem::take(&mut self.air.all[n].readbacks);
                let shot = |(bytes, footprint): Readback| {
                    mapped(&bytes).map(|rows| Shot { size, format, pitch: footprint.RowPitch as usize, rows, white: chain.white })
                };
                let mut composed = after.map(shot);
                if let Some(send) = photo {
                    let result = if before_panels {
                        before.map(shot)
                    } else if scene_shot {
                        composed.clone()
                    } else {
                        composed.take()
                    };
                    if let Some(Ok(picture)) = result {
                        let _ = send.send(picture);
                    }
                }
                if let Some(picture) = composed {
                    self.shots.take(frame, picture?);
                }
            }
            if let Some(deadline) = due {
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            }
            break n;
        };
        // A later F10 edit cannot revoke this frame's loan to the proxy.
        let tagged_field = warped.field.is_some();
        if dlss != 0 {
            sample = framegen::present(number, dlss, inputs, bare.map(|(t, _)| t), warped.field, size, BUFFERS);
        }
        if let Some(intel) = &mut chain.intel {
            intel.before_present()?;
        }
        if let Some(amd) = &chain.amd {
            amd.before_present();
        }
        super::antilag::end_of_frame();
        let done = chain.present(number);
        if let Some(amd) = &mut chain.amd {
            shown = amd.after_present();
        }
        // A tagged field can be consumed by the proxy during Present, after
        // the drawing list's signal. Retire that flight behind both uses.
        let retired = if tagged_field {
            self.air.n += 1;
            self.air.all[n].until = self.air.n;
            // SAFETY: the same queue, monotonically increasing Air fence.
            unsafe { self.queue.Signal(&self.air.fence, self.air.n) }.map_err(err("warp present"))
        } else { Ok(()) };
        // Present was attempted. Close its markers even if the fence signal failed.
        if let Some(intel) = &mut chain.intel {
            match intel.after_present(done.is_ok()) {
                Ok(each) if intel.enabled => shown = each,
                Ok(_) => {}
                Err(why) => {
                    intel.warn(why);
                    intel.disable()?;
                }
            }
        }
        if sample {
            streamline::presented(done.is_ok());
        }
        super::dlss::raw::presented(done.is_ok());
        retired?;
        done?;
        reflex::nvapi::presented(number, generator.is_some());
        self.covered += u64::from(over.is_some());
        self.shown += 1;
        // Use the same completed frame for both overlays. Read the accepted
        // counts before another frame can change options or take ownership.
        let dlss = sample.then(streamline::generation);
        let intel = chain.intel.as_ref().filter(|i| i.enabled).map(|i| i.generation(shown));
        let counts = dlss.map(|g| (g.accepted.saturating_sub(1), g.shown));
        // A failed FSR dispatch or missing inputs break the sample window.
        // A primed context is accepted even when it only showed the base frame.
        let accepted = fsr && chain.amd.as_ref().map_or_else(|| self.fsr.accepted(), |amd| amd.enabled);
        let (each, source) = displayed(counts, generator, accepted, intel.map(|g| g.accepted), shown);
        framegen::observed(framegen::Output::completed(source, dlss, accepted, intel, each));
        frames::shown(each, source);
        Ok(())
    }
}

/// A failed Off leaves DLSS in control of this present, even if the
/// requested generator has already changed. Never estimate the frame count.
fn displayed(dlss: Option<(u32, u32)>, wanted: Option<Generator>, fsr: bool, intel: Option<u32>, shown: u32) -> (u32, Option<Generator>) {
    if let Some((applied, count)) = dlss && applied != 0 {
        return (count.max(1), Some(Generator::Dlss(applied)));
    }
    let source = match wanted {
        Some(Generator::Fsr) if fsr => wanted,
        Some(Generator::Xess(_)) => intel.filter(|&rate| rate > 1).map(|rate| Generator::Xess(rate - 1)),
        _ => None,
    };
    // The real picture counts for frame pacing. Preserve a missing driver
    // report as zero in the F10 snapshot taken before this adjustment.
    (shown.max(1), source)
}

#[test]
fn the_generator_that_actually_presented_wins_when_off_is_refused() {
    use Generator::*;
    assert_eq!(displayed(Some((3, 4)), Some(Fsr), false, None, 1), (4, Some(Dlss(3))));
    assert_eq!(displayed(Some((3, 0)), None, false, None, 1), (1, Some(Dlss(3))));
    assert_eq!(displayed(Some((0, 0)), Some(Fsr), true, None, 2), (2, Some(Fsr)));
    assert_eq!(displayed(None, Some(Fsr), false, None, 1), (1, None));
    assert_eq!(displayed(None, Some(Fsr), true, None, 1), (1, Some(Fsr)));
    assert_eq!(displayed(None, Some(Xess(3)), false, Some(4), 0), (1, Some(Xess(3))));
    assert_eq!(displayed(None, Some(Xess(3)), false, Some(4), 3), (3, Some(Xess(3))));
    assert_eq!(displayed(None, Some(Xess(3)), false, Some(2), 1), (1, Some(Xess(1))));
    assert_eq!(displayed(None, Some(Xess(3)), false, Some(0), 1), (1, None));
    assert_eq!(displayed(None, Some(Xess(3)), false, None, 1), (1, None));
    assert_eq!(displayed(Some((0, 0)), None, false, None, 1), (1, None));
}

impl Drop for State {
    fn drop(&mut self) {
        if self.air.settle(&self.queue).is_err() {
            // A failed signal or wait does not prove completion. On a live
            // device retain any outstanding lists and their NGX leases until
            // process exit. A removed device reports u64::MAX.
            // SAFETY: the fence belongs to this Air.
            let done = unsafe { self.air.fence.GetCompletedValue() };
            for flight in self.air.all.drain(..) {
                if flight.until > done {
                    std::mem::forget(flight);
                }
            }
        }
    }
}

/// What a buffer of the window's is used for.
#[derive(Clone, Copy)]
enum Use {
    Shown,
    Target,
    CopiedFrom,
}

impl Use {
    fn api(self) -> (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS, D3D12_BARRIER_LAYOUT) {
        match self {
            Use::Shown => (D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_ACCESS_NO_ACCESS, D3D12_BARRIER_LAYOUT_PRESENT),
            Use::Target => (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET),
            Use::CopiedFrom => (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE, D3D12_BARRIER_LAYOUT_COPY_SOURCE),
        }
    }
}

/// # Safety
/// An open list; `buffer` lives until it has run.
unsafe fn barrier(list: &ID3D12GraphicsCommandList7, buffer: &ID3D12Resource, from: Use, to: Use) {
    let ((sync, access, layout), (next, wants, then)) = (from.api(), to.api());
    let one = [D3D12_TEXTURE_BARRIER {
        SyncBefore: sync,
        SyncAfter: next,
        AccessBefore: access,
        AccessAfter: wants,
        LayoutBefore: layout,
        LayoutAfter: then,
        // SAFETY: a borrowed pointer the barrier never releases.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }];
    let group = [D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: one.as_ptr() },
    }];
    // SAFETY: the caller's.
    unsafe { list.Barrier(&group) };
}

// Title photos exclude Native panels. Scene captures include them. Without
// panels a single readback serves both callers.
fn readback_passes(photo: bool, scene: bool, panels: bool) -> [bool; 2] {
    [photo && panels, scene || (photo && !panels)]
}

#[test]
fn photo_and_scene_share_only_when_no_panels_intervene() {
    for panels in [false, true] {
        assert_eq!(readback_passes(false, false, panels), [false, false]);
        assert_eq!(readback_passes(false, true, panels), [false, true]);
        assert_eq!(readback_passes(true, false, panels), [panels, !panels]);
        assert_eq!(readback_passes(true, true, panels), [panels, true]);
    }
}

type Readback = (ID3D12Resource, D3D12_SUBRESOURCE_FOOTPRINT);

/// Records a copy of `buffer`, which is to be copied from, into memory of the processor's.
///
/// # Safety
/// As [`barrier`].
pub(super) unsafe fn read_back(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList7,
    buffer: &ID3D12Resource,
) -> Result<(ID3D12Resource, D3D12_SUBRESOURCE_FOOTPRINT), String> {
    let (mut at, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
    let mut to: Option<ID3D12Resource> = None;
    // SAFETY: questions about a live texture, a plain creation, and a copy of all of it into a buffer made for that.
    unsafe {
        device.GetCopyableFootprints(&buffer.GetDesc(), 0, 1, 0, Some(&mut at), None, None, Some(&mut bytes));
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut to)
            .map_err(err("memory for a picture of the window"))?;
        let to = to.as_ref().ok_or("no memory for a picture of the window")?;
        let place = |r: &ID3D12Resource, kind, what| D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(r),
            Type: kind,
            Anonymous: what,
        };
        let from = place(buffer, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
        let into = place(to, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: at });
        list.CopyTextureRegion(&into, 0, 0, 0, &from, None);
    }
    Ok((to.ok_or("no memory for a picture of the window")?, at.Footprint))
}

/// What is in memory of the processor's that the card wrote.
pub(super) fn mapped(from: &ID3D12Resource) -> Result<Vec<u8>, String> {
    let mut p = std::ptr::null_mut();
    // SAFETY: the card is through with it (the caller waited); read within its size.
    unsafe {
        from.Map(0, None, Some(&mut p)).map_err(err("a picture of the window"))?;
        let bytes = std::slice::from_raw_parts(p.cast::<u8>(), from.GetDesc().Width as usize).to_vec();
        from.Unmap(0, None);
        Ok(bytes)
    }
}

// ---------------------------------------------------------------------------
// The panels
// ---------------------------------------------------------------------------

/// Memory of the processor's that the card reads a panel from.
struct Sheet {
    buffer: ID3D12Resource,
    /// Where it lies for the processor, and how many texels fit.
    at: *mut u32,
    texels: usize,
    has: Arc<Pane>,
    /// The present that read it last ([`Air`]); [`u64::MAX`]: the one that is made now.
    until: u64,
}

// SAFETY: `at` is the buffer's own memory, which anybody may write who has the sheet.
unsafe impl Send for Sheet {}

impl Sheet {
    /// Where the card finds `pane`; the card is through with every present up to `done`. A sheet has a panel for as long as that is shown; then
    /// another gets it.
    fn of(all: &mut Vec<Sheet>, device: &ID3D12Device, pane: &Arc<Pane>, done: u64) -> Result<u64, String> {
        // (The card reads as many as the size says, whether they are there or not.)
        if pane.texels.len() != pane.size.iter().map(|&n| n as usize).product::<usize>() {
            return Err(format!("{} texels for {:?}", pane.texels.len(), pane.size));
        }
        let i = match all.iter().position(|s| Arc::ptr_eq(&s.has, pane)) {
            Some(i) => i,
            None => {
                let texels = pane.texels.len();
                let free = all.iter().position(|s| s.until <= done && s.texels >= texels);
                let i = match free {
                    Some(i) => i,
                    None => {
                        // (One that is too small is of no use any more.)
                        all.retain(|s| s.until > done);
                        all.push(Sheet::new(device, texels, pane.clone())?);
                        all.len() - 1
                    }
                };
                // SAFETY: there is room for as many; nobody reads it now.
                unsafe { std::ptr::copy_nonoverlapping(pane.texels.as_ptr(), all[i].at, texels) };
                all[i].has = pane.clone();
                i
            }
        };
        all[i].until = u64::MAX;
        // SAFETY: a plain question.
        Ok(unsafe { all[i].buffer.GetGPUVirtualAddress() })
    }

    fn new(device: &ID3D12Device, texels: usize, has: Arc<Pane>) -> Result<Sheet, String> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 4 * texels.max(1) as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let (mut buffer, mut at): (Option<ID3D12Resource>, _) = (None, std::ptr::null_mut());
        // SAFETY: a plain creation; it stays mapped as long as it lives.
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer)
                .map_err(err("memory for a panel"))?;
            let buffer = buffer.ok_or("no memory for a panel")?;
            buffer.Map(0, Some(&D3D12_RANGE::default()), Some(&mut at)).map_err(err("memory for a panel"))?;
            Ok(Sheet { buffer, at: at.cast(), texels, has, until: 0 })
        }
    }
}

// ---------------------------------------------------------------------------
// The lists
// ---------------------------------------------------------------------------

/// One list, and what it needs until it has run.
struct Flight {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    /// It is open: it was opened for a present that has not sent it yet, or never will.
    open: bool,
    until: u64,
    pictures: Vec<Arc<Tex>>,
    readbacks: [Option<Readback>; 2],
    inputs: Option<(Arc<framegen::Copies>, ID3D12Resource)>,
    fsr: Option<fsrfg::Held>,
    nr: Option<nr::Held>,
    warp: Option<framewarp::Slot>,
    copies: Option<Arc<framegen::Copies>>,
}

/// The present's lists.
struct Air {
    fence: ID3D12Fence,
    n: u64,
    all: Vec<Flight>,
}

// A successful wait can also mean that the device was removed. Never
// recycle a slot or read its timestamps without a completed fence value.
fn wait_for_present(n: u64, mut completed: impl FnMut() -> u64, wait: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut done = completed();
    if done < n {
        wait()?;
        done = completed();
    }
    if done == u64::MAX {
        return Err("device lost at present".into());
    }
    if done < n {
        return Err("presentation fence did not complete".into());
    }
    Ok(())
}

impl Air {
    fn new(device: &ID3D12Device) -> Result<Air, String> {
        // SAFETY: a plain creation.
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(err("a fence for the present"))?;
        Ok(Air { fence, n: 0, all: Vec::new() })
    }

    /// Until the card has come to `n`.
    fn wait(&self, n: u64) -> Result<(), String> {
        // SAFETY: a fence of ours. (Without an event the call itself waits.)
        unsafe {
            wait_for_present(n, || self.fence.GetCompletedValue(), || {
                let since = Instant::now();
                self.fence.SetEventOnCompletion(n, Default::default()).map_err(err("a present"))?;
                reflex::nvapi::waited(since.elapsed().as_micros() as u64);
                Ok(())
            })
        }
    }

    /// Until the card is through with all, the last present as well: it comes after its list, and has the window's buffer until it is done.
    fn settle(&mut self, queue: &ID3D12CommandQueue) -> Result<(), String> {
        self.n += 1;
        // SAFETY: a fence of ours.
        unsafe { queue.Signal(&self.fence, self.n) }.map_err(err("a present"))?;
        self.wait(self.n)
    }

    /// An open list: its place.
    fn open(&mut self, device: &ID3D12Device) -> Result<usize, String> {
        // SAFETY: a plain query.
        let done = unsafe { self.fence.GetCompletedValue() };
        if done == u64::MAX {
            return Err("device lost at present".into());
        }
        for flight in &mut self.all {
            if flight.until <= done {
                flight.nr = None;
            }
        }
        let oldest = (0..self.all.len()).min_by_key(|&i| self.all[i].until);
        let i = match oldest {
            Some(i) if self.all[i].until <= done || self.all.len() >= IN_THE_AIR => i,
            _ => {
                // SAFETY: plain creations. (A new list is open; it is closed so that both kinds begin alike.)
                let (allocator, list) = unsafe {
                    let allocator: ID3D12CommandAllocator =
                        device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(err("memory for the present's list"))?;
                    let list: ID3D12GraphicsCommandList =
                        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(err("the present's list"))?;
                    list.Close().map_err(err("the present's list"))?;
                    (allocator, list.cast::<ID3D12GraphicsCommandList7>().map_err(err("a list that knows barriers"))?)
                };
                self.all.push(Flight { warp: None, copies: None, nr: None, allocator, list, open: false, until: 0, pictures: Vec::new(),
                    readbacks: [None, None], inputs: None, fsr: None });
                self.all.len() - 1
            }
        };
        self.wait(self.all[i].until)?;
        let f = &mut self.all[i];
        f.copies = None;
        f.pictures.clear();
        f.readbacks = [None, None];
        f.inputs = None;
        f.fsr = None;
        f.nr = None;
        // SAFETY: the card is through with both.
        unsafe {
            // (A present that failed left it open, and one that is open does not begin anew. What is in it goes nowhere.)
            if std::mem::take(&mut f.open) {
                let _ = f.list.Close();
                // Feature creation on an abandoned list was never executed.
                f.warp = None;
            } else if let Some(warp) = &mut f.warp {
                // VODKA Continued, 2026-12-28. Only this slot's completed
                // presentation may supply the GPU time for F9.
                warp.completed();
            }
            f.allocator.Reset().map_err(err("the present's list again"))?;
            f.list.Reset(&f.allocator, None).map_err(err("the present's list again"))?;
        }
        f.open = true;
        Ok(i)
    }

    /// The list at `i` goes to the card.
    fn fly(&mut self, i: usize, queue: &ID3D12CommandQueue) -> Result<(), String> {
        let f = &mut self.all[i];
        // SAFETY: a list of ours, closed here; what it uses is kept with it.
        unsafe {
            f.list.Close().map_err(err("the present's list closes"))?;
            let list = f.list.cast().map_err(err("the present's list"))?;
            // (Only now: nobody is to wait for a list the card never gets.)
            self.n += 1;
            f.until = self.n;
            queue.ExecuteCommandLists(&[Some(list)]);
            f.open = false;
            queue.Signal(&self.fence, self.n).map_err(err("a present"))
        }
    }
}

// ---------------------------------------------------------------------------
// The window's buffers
// ---------------------------------------------------------------------------

struct Chain {
    window: usize,
    size: [u32; 2],
    format: DXGI_FORMAT,
    /// A present need not wait for the screen's refresh (one of variable refresh follows it).
    tears: bool,
    views: ID3D12DescriptorHeap,
    targets: Vec<(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE)>,
    /// As [`Laid::white`].
    white: f32,
    asked: Owner,
    // Drop order: back buffers, proxy, then what made it (AMD; XeFG, XeLL).
    swap: IDXGISwapChain3,
    amd: Option<fsrfg::swap::Running>,
    intel: Option<xefg::Running>,
    colour: hdr::Colour,
}

impl Drop for Chain {
    fn drop(&mut self) {
        if let Some(mut amd) = self.amd.take() {
            match amd.quiet() {
                Ok(()) => self.amd = Some(amd),
                // Its threads may still use all of it, and nobody is left to ask again: it stays for the rest of the run.
                Err(why) => {
                    tracing::warn!(why, "AMD's swap chain is left alone, not destroyed");
                    std::mem::forget((self.swap.clone(), amd));
                }
            }
        }
    }
}

impl Chain {
    fn new(device: &ID3D12Device, queue: &ID3D12CommandQueue, window: usize, size: [u32; 2], format: DXGI_FORMAT, owner: Owner) -> Result<Chain, String> {
        let hwnd = HWND(window as *mut _);
        // SAFETY: plain creations for a window of this process.
        let mut chain = unsafe {
            let factory: IDXGIFactory5 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(err("a window's buffers"))?;
            let mut can = BOOL(0);
            let asked = factory.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, (&raw mut can).cast(), size_of::<BOOL>() as u32);
            let tears = asked.is_ok() && can.as_bool() && !on("LARP_NO_TEARING");
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size[0],
                Height: size[1],
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: BUFFERS,
                // The fullscreen client area already fits the picture's aspect ratio.
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: flags(tears).0 as u32,
                ..Default::default()
            };
            let (mut amd, mut intel) = (None, None);
            let through = if owner == Owner::Amd {
                match fsrfg::swap::swap_chain(&factory, queue, hwnd, &desc) {
                    Ok((proxy, running)) => {
                        amd = Some(running);
                        Some(proxy)
                    }
                    Err(why) => {
                        tracing::warn!(why, "FSR frame generation: plain DXGI instead of AMD's swap chain");
                        None
                    }
                }
            } else if owner == Owner::Intel {
                match xefg::swap_chain(&factory, device, queue, hwnd, &desc) {
                    Ok((proxy, running)) => {
                        intel = Some(running);
                        Some(proxy)
                    }
                    Err(why) => {
                        xefg::declined();
                        tracing::warn!(why, "XeSS declined the swap chain, using plain DXGI");
                        None
                    }
                }
            } else {
                streamline::swap_chain_factory(&factory).and_then(|(proxy, on)| {
                    let made = proxy.CreateSwapChainForHwnd(&on, hwnd, &desc, None, None).and_then(|c| c.cast());
                    streamline::swap_chain_made(made.is_ok(), made.as_ref().err());
                    made.ok()
                })
            };
            let swap = match through {
                Some(swap) => swap,
                None => factory.CreateSwapChainForHwnd(queue, hwnd, &desc, None, None).and_then(|c| c.cast()).map_err(err("a window's buffers"))?,
            };
            // (Alt+Enter is the window's own affair: what DXGI makes of it shows nothing of a chain like this.)
            if let Err(e) = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) {
                tracing::warn!("PC renderer: DXGI still handles Alt+Enter: {e}");
            }
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: BUFFERS, ..Default::default() };
            let views = device.CreateDescriptorHeap(&desc).map_err(err("views of a window's buffers"))?;
            Chain { swap, amd, intel, asked: owner, window, size, format, tears, views, targets: Vec::new(), white: 0.0, colour: hdr::Colour::default() }
        };
        chain.take(device)?;
        window::shows(window, size);
        tracing::info!(
            "PC renderer: the window shows {}x{} of format {}{}",
            size[0],
            size[1],
            format.0,
            if chain.past_refresh() { ", not held by the screen's refresh" } else { "" }
        );
        Ok(chain)
    }

    /// The buffers as they are now.
    fn take(&mut self, device: &ID3D12Device) -> Result<(), String> {
        // SAFETY: views of live buffers in a heap that has room for them.
        unsafe {
            let first = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            for i in 0..BUFFERS {
                let buffer: ID3D12Resource = self.swap.GetBuffer(i).map_err(err("a window's buffer"))?;
                let view = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i as usize };
                let desc = D3D12_RENDER_TARGET_VIEW_DESC { Format: self.format, ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
                device.CreateRenderTargetView(&buffer, Some(&desc), view);
                self.targets.push((buffer, view));
            }
        }
        Ok(())
    }

    /// The engine's picture has another size or format. (The card is through with every present.)
    fn change(&mut self, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<(), String> {
        if let Some(intel) = &mut self.intel { intel.disable()?; }
        framegen::missed();
        if let Some(amd) = &mut self.amd { amd.quiet()?; }
        streamline::resizing();
        self.targets.clear();
        // (It has no size before it has all its buffers: if one cannot be had, the next present asks again.)
        self.size = [0; 2];
        // SAFETY: nobody has a buffer any more.
        unsafe { self.swap.ResizeBuffers(BUFFERS, size[0], size[1], format, flags(self.tears)) }.map_err(err("a window's buffers in another size"))?;
        self.colour = hdr::Colour::default();
        self.format = format;
        self.take(device)?;
        self.size = size;
        window::shows(self.window, size);
        tracing::info!("PC renderer: the window shows {}x{} of format {} now", size[0], size[1], format.0);
        Ok(())
    }

    /// Whether a present goes past the screen's refresh. Pictures larger than the screen the window is on now are left to the desktop, which makes them
    /// smaller.
    fn past_refresh(&self) -> bool {
        self.tears && !window::larger_than_screen(self.size)
    }

    fn present(&self, number: u64) -> Result<(), String> {
        let (interval, how) = presented(super::frames::refreshes(), || self.past_refresh());
        // SAFETY: the window's own buffers, which nothing draws into now but what was sent.
        reflex::present_call(number, || unsafe { self.swap.Present(interval, how) }).ok().map_err(err("a present"))
    }
}

fn on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

/// Windows refuses a present that both waits and allows tearing. Only query the current
/// monitor when the interval permits tearing, so moving the window still takes effect immediately.
fn presented(refreshes: u32, past: impl FnOnce() -> bool) -> (u32, DXGI_PRESENT) {
    (refreshes, if refreshes == 0 && past() { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) })
}

fn flags(tears: bool) -> DXGI_SWAP_CHAIN_FLAG {
    if tears { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING } else { DXGI_SWAP_CHAIN_FLAG(0) }
}

// ---------------------------------------------------------------------------
// The draw
// ---------------------------------------------------------------------------

/// A picture of the engine's.
struct Part<'a> {
    texture: &'a ID3D12Resource,
    format: DXGI_FORMAT,
    /// It is made for a screen in HDR.
    bright: bool,
}

/// What the window is to show.
struct Laid<'a> {
    /// As large as the window's buffer.
    under: Part<'a>,
    over: Option<Part<'a>>,
    /// On a screen in HDR: how bright white is that nobody made for it (nits). 0: the screen is none.
    white: f32,
    reduction: f32,
    exposure_scale: f32,
}

impl<'a> Laid<'a> {
    fn new(under: Part<'a>, white: f32) -> Self {
        Self {
            under,
            over: None,
            white,
            reduction: f32::from_bits(REDUCTION.load(Relaxed)),
            exposure_scale: f32::from_bits(EXPOSURE_SCALE.load(Relaxed)),
        }
    }
}

struct Pass {
    signature: ID3D12RootSignature,
    /// Separate view pairs for the HUD-less and composited draws on each list.
    views: ID3D12DescriptorHeap,
    /// The pipelines for each format of a window: for the pictures, for a panel (true).
    made: Vec<((DXGI_FORMAT, bool), ID3D12PipelineState)>,
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let parameters = [
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: 8, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            // A panel's texels.
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1::default() },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let stretch = [D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: D3D12_FLOAT32_MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        }];
        let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
            Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
            Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
                Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                    NumParameters: parameters.len() as u32,
                    pParameters: parameters.as_ptr(),
                    NumStaticSamplers: 1,
                    pStaticSamplers: stretch.as_ptr(),
                    Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
                },
            },
        };
        // SAFETY: descriptions that live for the calls.
        unsafe {
            let mut blob = None;
            D3D12SerializeVersionedRootSignature(&desc, &mut blob, None).map_err(err("the present's root signature"))?;
            let blob = blob.ok_or("no root signature for the present")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let heap = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 4 * IN_THE_AIR as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            };
            Ok(Pass {
                signature: device.CreateRootSignature(0, bytes).map_err(err("the present's root signature"))?,
                views: device.CreateDescriptorHeap(&heap).map_err(err("views for the present"))?,
                made: Vec::new(),
            })
        }
    }

    fn pipeline(&mut self, device: &ID3D12Device, format: DXGI_FORMAT, pane: bool) -> Result<ID3D12PipelineState, String> {
        if let Some((_, p)) = self.made.iter().find(|(of, _)| *of == (format, pane)) {
            return Ok(p.clone());
        }
        let code = |c: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: c.as_ptr().cast(), BytecodeLength: c.len() };
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(self.signature.clone())),
            VS: code(CORNER),
            PS: code(if pane { PANE } else { TEXEL }),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        desc.RTVFormats[0] = format;
        let blend = &mut desc.BlendState.RenderTarget[0];
        blend.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        if pane {
            // (Its colours are multiplied by how much it covers.)
            blend.BlendEnable = true.into();
            (blend.SrcBlend, blend.DestBlend, blend.BlendOp) = (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD);
            (blend.SrcBlendAlpha, blend.DestBlendAlpha, blend.BlendOpAlpha) = (D3D12_BLEND_ZERO, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD);
        }
        // SAFETY: a description that lives for the call, with programs of ours.
        let made = unsafe { device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) };
        // SAFETY: the reference it took above, once.
        unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
        let made = made.map_err(err("the present's pipeline"))?;
        self.made.push(((format, pane), made.clone()));
        Ok(made)
    }

    /// Lays a panel over what [`Self::draw`] has drawn; its texels are at `sheet` for the card. `white`: as [`Laid::white`].
    ///
    /// # Safety
    /// The list [`Self::draw`] was called with last, still open; the sheet lives until it has run.
    unsafe fn lay(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        format: DXGI_FORMAT,
        pane: &Pane,
        sheet: u64,
        white: f32,
    ) -> Result<(), String> {
        let pipeline = self.pipeline(device, format, true)?;
        let ([x, y], [width, height]) = (pane.at, pane.size);
        let constants = [x, y, width, height, white.to_bits()];
        let room = RECT { left: x as i32, top: y as i32, right: (x + width) as i32, bottom: (y + height) as i32 };
        // SAFETY: the caller's.
        unsafe {
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootShaderResourceView(1, sheet);
            list.RSSetScissorRects(&[room]);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }

    /// Draws it into `target`, a buffer of `size` and `format`. `n`: the list's place.
    ///
    /// # Safety
    /// An open list; the pictures lie as the renderer leaves them (`layouts.rs`), and live until it has run.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        n: u32,
        target: D3D12_CPU_DESCRIPTOR_HANDLE,
        size: [u32; 2],
        format: DXGI_FORMAT,
        laid: &Laid,
    ) -> Result<(), String> {
        const COVERED: u32 = 1;
        const UNDER_IS_PLAIN: u32 = 2;
        const OVER_IS_PLAIN: u32 = 4;
        const UNDER_IS_PQ: u32 = 8;
        const OVER_IS_PQ: u32 = 16;
        const UNDER_IS_LINEAR: u32 = 32;
        let pipeline = self.pipeline(device, format, false)?;
        let slot = 2 * n;
        // SAFETY: the caller's; the slots are this list's alone.
        unsafe {
            let first = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            for (i, part) in [Some(&laid.under), laid.over.as_ref()].into_iter().enumerate() {
                let Some(part) = part else { continue };
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: part.format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * (slot as usize + i) };
                device.CreateShaderResourceView(part.texture, Some(&desc), at);
            }
            let bright = laid.white > 0.0;
            let mut what = 0;
            if bright && !laid.under.bright {
                what |= UNDER_IS_PLAIN;
            } else if !bright && laid.under.bright {
                what |= UNDER_IS_PQ;
            } else if !bright && !laid.under.bright && laid.under.format == DXGI_FORMAT_R16G16B16A16_FLOAT {
                what |= UNDER_IS_LINEAR;
            }
            if let Some(over) = &laid.over {
                what |= COVERED;
                if bright && !over.bright {
                    what |= OVER_IS_PLAIN;
                } else if !bright && over.bright {
                    what |= OVER_IS_PQ;
                }
            }
            let constants = [
                slot,
                slot + 1,
                what,
                laid.white.to_bits(),
                (size[0] as f32).to_bits(),
                (size[1] as f32).to_bits(),
                laid.reduction.to_bits(),
                laid.exposure_scale.to_bits(),
            ];
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.signature);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: size[0] as f32, Height: size[1] as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { right: size[0] as i32, bottom: size[1] as i32, ..Default::default() }]);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Pictures of the window for the test scenes
// ---------------------------------------------------------------------------

/// For whoever asked for one ([`pictures`]).
pub(super) struct Asked;

impl Shots for Asked {
    fn wants(&self, frame: u64) -> bool {
        pictures::wanted(frame)
    }

    fn take(&self, frame: u64, shot: Shot) {
        let [width, height] = shot.size.map(|n| n as usize);
        let order = if shot.format == DXGI_FORMAT_B8G8R8A8_UNORM { [2, 1, 0] } else { [0, 1, 2] };
        let texels = plain(&shot).map(|rows| {
            let rows = rows.chunks(shot.pitch).take(height).flat_map(|row| row[..4 * width].chunks_exact(4));
            rows.flat_map(|t| order.map(|c| t[c])).collect()
        });
        let why = || format!("a picture of format {} is not written down", shot.format.0);
        pictures::give(frame, texels.map(|texels| (shot.size, texels)).ok_or_else(why));
    }
}

/// The picture with eight bits a colour, as an ordinary screen would show it.
fn plain(shot: &Shot) -> Option<Vec<u8>> {
    match shot.format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM => Some(shot.rows.clone()),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let word = |w: &[u8]| {
                let w = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                let c = [w & 1023, w >> 10 & 1023, w >> 20 & 1023].map(|c| f64::from(c) / 1023.0);
                let [r, g, b] = if shot.white > 0.0 { dimmed(c, f64::from(shot.white)) } else { c }.map(|c| (c * 255.0).round() as u8);
                [r, g, b, 255]
            };
            Some(shot.rows.chunks_exact(4).flat_map(word).collect())
        }
        _ => None,
    }
}

/// A colour for a screen in HDR as an ordinary one shows it, where white is `white` nits: brighter ones are white.
fn dimmed(c: [f64; 3], white: f64) -> [f64; 3] {
    let nits = c.map(|c| {
        let p = c.powf(1.0 / 78.84375);
        10000.0 * ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125)
    });
    // BT.2020 to BT.709.
    const NARROW: [[f64; 3]; 3] = [[1.6604910, -0.5876411, -0.0728499], [-0.1245505, 1.1328999, -0.0083494], [-0.0181508, -0.1005789, 1.1187297]];
    NARROW.map(|row| (row.iter().zip(nits).map(|(m, n)| m * n).sum::<f64>() / white).clamp(0.0, 1.0).powf(1.0 / 2.2))
}

#[cfg(test)]
#[path = "screen_tests.rs"]
pub(super) mod tests;
