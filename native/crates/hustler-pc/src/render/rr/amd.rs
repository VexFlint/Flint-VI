// SPDX-License-Identifier: GPL-3.0-or-later
// Flint, 2027-01-01. AMD Ray Regeneration for Native, after crates/larp-gpu/src/rr/fsr.rs.
//! AMD's denoiser for the title's ray-traced reflections (FidelityFX 2.4.0, RDNA 4).
//!
//! It runs in front of the title's own spatial filter, once a frame, and writes its result where that filter reads the noisy reflections:
//! the filter and the title's history stay as they are. Whatever is missing, the picture is the title's own.
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::Pipeline;
use super::raw::Surface;
use crate::render::fsr::{self, BackendDx12, CREATE_BACKEND_DX12, Header, Resource};
use crate::render::layouts;
use crate::render::textures::Tex;
use crate::render::views::Views;

/// The title's two spatial filters of reflections: SpatialFilter_Std and SpatialFilter.
const FILTERS: [u64; 2] = [0x6338_1c32_50b2_87fa, 0xff6f_df23_ce0b_9048];

// ffx_denoiser.h of the SDK.
const CREATE_DENOISER: u64 = 0x0005_0001;
const DISPATCH_DENOISER: u64 = 0x0005_0041;
const DISPATCH_INDIRECT_SPECULAR: u64 = 0x0005_0048;
/// 1.2.1.
const DENOISER_VERSION: u32 = (1 << 22) | (2 << 12) | 1;
const SIGNAL_INDIRECT_SPECULAR: u32 = 1 << 5;
const DISPATCH_RESET: u32 = 1 << 0;
const DISPATCH_NON_ENCODED_ALBEDO: u32 = 1 << 1;
/// States of a resource as the SDK names them.
const READ: u32 = 1 << 2;
const WRITE: u32 = 1 << 1;

const PREPARE_READS: u32 = 7;
const PREPARE_WRITES: u32 = 5;
const COMPOSE_READS: u32 = 5;
pub(in crate::render) const DESCRIPTORS: u32 = PREPARE_READS + PREPARE_WRITES + COMPOSE_READS + 1;

type List = ID3D12GraphicsCommandList7;

#[repr(C)]
struct CreateDenoiser {
    header: Header,
    version: u32,
    max_render: [u32; 2],
    signals: u32,
    checkerboard_signals: u32,
    flags: u32,
}

#[repr(C)]
struct Signal {
    input: Resource,
    output: Resource,
    checkerboard_origin: u32,
}

#[repr(C)]
struct DispatchIndirectSpecular {
    header: Header,
    signal: Signal,
}

#[repr(C)]
struct DispatchDenoiser {
    header: Header,
    command_list: *mut c_void,
    linear_depth: Resource,
    motion_vectors: Resource,
    normals: Resource,
    specular_albedo: Resource,
    diffuse_albedo: Resource,
    motion_vector_scale: [f32; 3],
    jitter_offsets: [f32; 2],
    camera_position_delta: [f32; 3],
    view: [[f32; 4]; 4],
    projection: [[f32; 4]; 4],
    linear_depth_bounds: [f32; 2],
    render_size: [u32; 2],
    frame_index: u32,
    flags: u32,
}

const _: () = {
    assert!(std::mem::size_of::<CreateDenoiser>() == 40);
    assert!(std::mem::size_of::<DispatchIndirectSpecular>() == 120);
    assert!(std::mem::offset_of!(DispatchIndirectSpecular, signal) == 16);
    assert!(std::mem::offset_of!(Signal, output) == 48);
    assert!(std::mem::offset_of!(Signal, checkerboard_origin) == 96);
    assert!(std::mem::size_of::<DispatchDenoiser>() == 448);
    assert!(std::mem::offset_of!(DispatchDenoiser, linear_depth) == 24);
    assert!(std::mem::offset_of!(DispatchDenoiser, view) == 296);
    assert!(std::mem::offset_of!(DispatchDenoiser, render_size) == 432);
    assert!(std::mem::offset_of!(DispatchDenoiser, flags) == 444);
};

// ---- What the player asked for, and what became of it ------------------------------------------------------------------------------------

static ASKED: AtomicBool = AtomicBool::new(false);
/// Given up for the rest of the run.
static OFF: OnceLock<String> = OnceLock::new();
/// Filter passes seen, and those denoised; the frame (from 1) of the last of each.
static SEEN: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static DENOISED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static NOW: AtomicU64 = AtomicU64::new(0);
static SKIPPED: Mutex<String> = Mutex::new(String::new());

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn choose(value: Option<f64>) {
    ASKED.store(value == Some(1.0), Relaxed);
}

pub(in crate::render) fn wanted() -> bool {
    ASKED.load(Relaxed) && OFF.get().is_none() && crate::render::card::get().is_some_and(|card| card.rdna4)
}

/// A filter of reflections that wants its input denoised.
pub(in crate::render) fn filter(hash: Option<u64>) -> Option<u64> {
    hash.filter(|h| FILTERS.contains(h))
}

/// Why the option cannot be chosen on this PC; `None`: it can. Once it has run, what stopped it is the status' to say.
pub(crate) fn missing() -> Option<&'static str> {
    missing_of(crate::render::card::get().is_some_and(|card| card.rdna4), fsr::denoiser_there())
}

fn missing_of(rdna4: bool, runtime: bool) -> Option<&'static str> {
    match (rdna4, runtime) {
        (false, _) => Some("Needs a Radeon RX 9000"),
        (_, false) => Some("Download it in the launcher"),
        _ => None,
    }
}

pub(crate) fn status() -> String {
    if !ASKED.load(Relaxed) {
        return String::new();
    }
    if let Some(why) = missing() {
        return format!("{why}. The game's own denoiser is used.");
    }
    if let Some(why) = OFF.get() {
        return format!("Stopped for this run: {why}. The game's own denoiser is used.");
    }
    let recent = |of: &[AtomicU64; 2]| {
        let at = of[1].load(Relaxed);
        at != 0 && NOW.load(Relaxed).saturating_sub(at) <= 60
    };
    status_of(recent(&DENOISED), recent(&SEEN), &lock(&SKIPPED))
}

fn status_of(denoised: bool, seen: bool, why: &str) -> String {
    if denoised {
        "Active on ray-traced reflections.".into()
    } else if seen {
        format!("On, but the game's own denoiser is used: {why}.")
    } else {
        "On. Waiting for ray-traced reflections.".into()
    }
}

fn give_up(why: String) {
    if OFF.set(why.clone()).is_ok() {
        tracing::warn!("FSR Ray Regeneration: {why}; the title's denoiser is used for the rest of this run");
    }
}

// ---- The title's camera ------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub(in crate::render) struct Camera {
    frame: u64,
    position: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    forward: [f32; 3],
    scale: [f32; 2],
    near: f32,
    far: f32,
    /// The ray through the middle of the picture: it is off `forward` by the jitter.
    middle: [f32; 3],
    /// The size the picture is drawn in.
    pub full: [u32; 2],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `to - from`.
fn way(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| to[i] - from[i])
}

impl Camera {
    pub const LENS: usize = 19;
    pub const VIEW: usize = 51;

    /// From the filter's constants: the first words of its entry 1 (the lens) and of its entry 11 (the view).
    pub fn of(frame: u64, lens: &[u32; Self::LENS], view: &[u32; Self::VIEW]) -> Result<Self, &'static str> {
        let p = lens.map(f32::from_bits);
        if !p[..=14].iter().chain(&p[17..]).all(|v| v.is_finite()) || !(p[0] > 0.0 && p[1] > 0.0 && p[13] > 0.0 && p[14] > p[13]) {
            return Err("the lens constants are not understood");
        }
        let full = [p[17] as u32, p[18] as u32];
        if full.contains(&0) || full.map(|n| n as f32) != [p[17], p[18]] {
            return Err("the picture's size is not understood");
        }
        let v = view.map(f32::from_bits);
        let row = |at: usize| -> [f32; 3] { std::array::from_fn(|i| v[at + i]) };
        let (turn, back) = ([row(0), row(4), row(8)], [row(32), row(36), row(40)]);
        let plain = |at: usize| [v[at + 3], v[at + 7], v[at + 11]] == [0.0; 3] && v[at + 12..at + 16] == [0.0, 0.0, 0.0, 1.0];
        let inverse = (0..3).all(|i| {
            (0..3).all(|j| (dot(turn[i], turn[j]) - f32::from(u8::from(i == j))).abs() < 1e-3 && (turn[i][j] - back[j][i]).abs() < 1e-4)
        });
        // (The title keeps the origin as seen from the eye.)
        let position = [48, 49, 50].map(|i| -v[i]);
        if !plain(0) || !plain(32) || !inverse || !position.iter().all(|p| p.is_finite()) {
            return Err("the view constants are not understood");
        }
        Ok(Self {
            frame,
            position,
            right: back[0],
            up: back[1],
            forward: back[2].map(|n| -n),
            scale: [p[0], p[1]],
            near: p[13],
            far: p[14],
            middle: [p[6], p[9], p[12]],
            full,
        })
    }

    /// Whether the history of the frame `before` is one for this.
    fn follows(&self, before: &Self) -> bool {
        let same = |a: f32, b: f32, by: f32| (a / b - 1.0).abs() < by;
        let moved = way(before.position, self.position);
        self.frame.checked_sub(before.frame).is_some_and(|gap| gap <= 2)
            && same(self.near, before.near, 0.01)
            && same(self.far, before.far, 0.01)
            && dot(moved, moved) < 25.0
            && dot(before.forward, self.forward) > 0.94
            && dot(before.up, self.up) > 0.94
            && (0..2).all(|i| same(self.scale[i], before.scale[i], 0.05))
    }

    /// World to view (a row times a matrix; x right, y up, z forward) and the projection, near at 1 and far at 0.
    fn matrices(&self) -> [[[f32; 4]; 4]; 2] {
        let (r, u, f, p) = (self.right, self.up, self.forward, self.position);
        let depth = self.near - self.far;
        [
            [
                [r[0], u[0], f[0], 0.0],
                [r[1], u[1], f[1], 0.0],
                [r[2], u[2], f[2], 0.0],
                [-dot(p, r), -dot(p, u), -dot(p, f), 1.0],
            ],
            [
                [1.0 / self.scale[0], 0.0, 0.0, 0.0],
                [0.0, 1.0 / self.scale[1], 0.0, 0.0],
                [0.0, 0.0, self.near / depth, 1.0],
                [0.0, 0.0, -self.far * self.near / depth, 0.0],
            ],
        ]
    }

    /// In pixels of a picture of this size.
    fn jitter(&self, [w, h]: [u32; 2]) -> [f32; 2] {
        [-dot(self.middle, self.right) * w as f32 * 0.5 / self.scale[0], dot(self.middle, self.up) * h as f32 * 0.5 / self.scale[1]]
    }
}

// ---- One pass a frame --------------------------------------------------------------------------------------------------------------------

/// The last frame denoised on one texture.
struct Pass {
    texture: usize,
    frame: u64,
    camera: Vec<u32>,
    filters: Vec<u64>,
}

/// Whether this is the first filter of its frame on `texture`. The count of frames alone does not say: the title records ahead, so two frames can
/// have one count, and one frame two. The camera's constants name the frame (the jitter moves each time); where they stay, the same filter again does.
fn first_of_frame(passes: &mut Vec<Pass>, frame: u64, texture: usize, filter: u64, camera: &[u32]) -> bool {
    if let Some(last) = passes.iter_mut().find(|p| p.texture == texture) {
        let seen = last.filters.contains(&filter);
        if last.camera == camera && (frame == last.frame || (frame == last.frame + 1 && !seen)) {
            if !seen {
                last.filters.push(filter);
            }
            return false;
        }
    }
    passes.retain(|p| p.texture != texture && frame.saturating_sub(p.frame) <= 2);
    passes.push(Pass { texture, frame, camera: camera.to_vec(), filters: vec![filter] });
    true
}

/// AMD's context and the textures between the title and it. A list keeps it until the card is through.
/// The last owner may be the thread that follows the card, so none of them ends it itself.
struct Context(Option<Denoiser>);

impl std::ops::Deref for Context {
    type Target = Denoiser;
    fn deref(&self) -> &Denoiser {
        self.0.as_ref().expect("a context has its denoiser until it goes")
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        self.0.take().map(let_go);
    }
}

struct Denoiser {
    handle: fsr::Handle,
    size: [u32; 2],
    /// Linear depth, motion with the change of depth, normals with roughness, specular albedo, noisy reflections: as [`PREPARE_WRITES`] has them.
    inputs: [ID3D12Resource; PREPARE_WRITES as usize],
    clean: ID3D12Resource,
    prepare: Pipeline,
    compose: Pipeline,
}

// SAFETY: the handle is used under the state's lock, and freed by the last owner; the textures are D3D12's own, free-threaded.
unsafe impl Send for Denoiser {}
// SAFETY: as above.
unsafe impl Sync for Denoiser {}

impl Drop for Denoiser {
    fn drop(&mut self) {
        let Some(api) = fsr::api() else { return };
        // SAFETY: made by `create`, and no list holds it any more.
        let code = unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) };
        if code != 0 {
            tracing::warn!("FSR Ray Regeneration: destroy failed ({code})");
        }
    }
}

impl Denoiser {
    fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Self, String> {
        let began = Instant::now();
        let api = fsr::api().ok_or("the FidelityFX runtime is not there")?;
        if api.versions(device, CREATE_DENOISER).is_empty() {
            return Err("this driver or runtime offers no denoiser".into());
        }
        // (AMD's last: another one that fails leaves no context behind.)
        let make = |format| super::raw::texture(device, size, format, true).map_err(str::to_owned);
        let wide = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let inputs = [make(DXGI_FORMAT_R32_FLOAT)?, make(wide)?, make(wide)?, make(wide)?, make(wide)?];
        let clean = make(wide)?;
        let prepare = Pipeline::from_code(device, include_bytes!(concat!(env!("OUT_DIR"), "/rr_amd_prepare.dxil")))?;
        let compose = Pipeline::from_code(device, include_bytes!(concat!(env!("OUT_DIR"), "/rr_amd_compose.dxil")))?;
        let mut backend = BackendDx12 { header: Header::new(CREATE_BACKEND_DX12), device: device.as_raw() };
        let mut desc = CreateDenoiser {
            header: Header { kind: CREATE_DENOISER, next: &mut backend.header },
            version: DENOISER_VERSION,
            max_render: size,
            signals: SIGNAL_INDIRECT_SPECULAR,
            checkerboard_signals: 0,
            flags: 0,
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: the SDK's chain of descriptions, alive for the call.
        let code = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
        if code != 0 || handle.is_null() {
            return Err(format!("the denoiser does not start ({code})"));
        }
        tracing::info!(?size, "FSR Ray Regeneration: ready for reflections after {:.1} s beside the game", began.elapsed().as_secs_f32());
        Ok(Self { handle, size, inputs, clean, prepare, compose })
    }
}

/// Nobody knows how long AMD takes to end one: a thread of its own, not one that draws or follows the card.
fn let_go(of: impl Send + 'static) {
    let _ = std::thread::Builder::new().name("ray regeneration".into()).spawn(move || drop(of));
}

#[derive(Default)]
struct Run {
    passes: Vec<Pass>,
    context: Option<Arc<Context>>,
    /// The next one, on a thread of its own: AMD's takes seconds, and the title draws on meanwhile.
    making: Option<([u32; 2], JoinHandle<Result<Denoiser, String>>)>,
    frames: u32,
    before: Option<Camera>,
}

impl Run {
    fn forget(&mut self) {
        (self.frames, self.before) = (0, None);
    }

    /// The context for reflections of this size. `Ok(None)`: it is being made, one at a time.
    fn context(&mut self, size: [u32; 2], make: impl FnOnce() -> Result<Denoiser, String> + Send + 'static) -> Result<Option<Arc<Context>>, String> {
        if let Some((of, thread)) = self.making.take_if(|(_, thread)| thread.is_finished()) {
            if of == size {
                let made = thread.join().unwrap_or_else(|_| Err("the denoiser's start broke off".into()));
                self.forget();
                self.context = Some(Arc::new(Context(Some(made?))));
            } else {
                // (Whatever became of it says nothing of this size.)
                let_go(thread);
            }
        }
        if let Some(context) = self.context.as_ref().filter(|c| c.size == size) {
            return Ok(Some(context.clone()));
        }
        self.context = None;
        self.forget();
        if self.making.is_none() {
            let thread = std::thread::Builder::new().name("ray regeneration".into());
            self.making = Some((size, thread.spawn(make).map_err(|e| format!("no thread for the denoiser: {e}"))?));
        }
        Ok(None)
    }
}

#[derive(Default)]
pub(in crate::render) struct State {
    run: Mutex<Run>,
    said: Mutex<(HashSet<String>, Option<Instant>, [u64; 2])>,
}

/// What the title has bound for its filter, all of it at home, and the two materials of the picture.
pub(in crate::render) struct Inputs {
    pub camera: Camera,
    pub radiance: Surface,
    pub hits: Surface,
    pub depth: Surface,
    pub motion: Surface,
    pub rays: Surface,
    pub normals: (Arc<Tex>, [u32; 10]),
    pub specular: (Arc<Tex>, [u32; 10]),
}

impl Inputs {
    pub fn textures(&self) -> [&Arc<Tex>; 7] {
        [&self.radiance.tex, &self.hits.tex, &self.depth.tex, &self.motion.tex, &self.normals.0, &self.specular.0, &self.rays.tex]
    }

    fn views(&self) -> [&[u32; 10]; 7] {
        [&self.radiance.view, &self.hits.view, &self.depth.view, &self.motion.view, &self.normals.1, &self.specular.1, &self.rays.view]
    }
}

/// Whether reflections of this size are ones of a picture of that size.
pub(in crate::render) fn part_of(full: [u32; 2], size: [u32; 2]) -> bool {
    !size.contains(&0) && (0..2).all(|i| full[i] >= size[i] && full[i].is_multiple_of(size[i]))
}

impl State {
    /// The first filter of a frame on this texture: the one to denoise in front of.
    pub fn claims(&self, frame: u64, texture: usize, filter: u64, camera: &[u32]) -> bool {
        first_of_frame(&mut lock(&self.run).passes, frame, texture, filter, camera)
    }

    /// The pass was seen; an error says why the title's own denoiser has it.
    pub fn told(&self, frame: u64, done: Result<(), String>) {
        let count = |of: &[AtomicU64; 2]| {
            of[0].fetch_add(1, Relaxed);
            of[1].store(frame + 1, Relaxed);
        };
        count(&SEEN);
        let mut said = lock(&self.said);
        match done {
            Ok(()) => count(&DENOISED),
            Err(why) => {
                // After a frame without it the history is one too old for the title's motion.
                lock(&self.run).forget();
                if said.0.len() < 32 && said.0.insert(why.clone()) {
                    tracing::warn!("FSR Ray Regeneration: {why}; the title's denoiser has this frame");
                }
                *lock(&SKIPPED) = why;
            }
        }
        let now = Instant::now();
        if now.duration_since(*said.1.get_or_insert(now)) >= Duration::from_secs(10) {
            let totals = [&DENOISED, &SEEN].map(|n| n[0].load(Relaxed));
            tracing::info!("FSR Ray Regeneration: {} of {} reflection passes denoised", totals[0] - said.2[0], totals[1] - said.2[1]);
            (said.1, said.2) = (Some(now), totals);
        }
    }

    /// The engine ended a frame.
    pub fn frame(&self, frame: u64) {
        NOW.store(frame + 1, Relaxed);
        if !wanted() {
            let mut run = lock(&self.run);
            run.forget();
            run.passes.clear();
            // (The lists under way hold it until they are through.)
            run.context = None;
            // (One still under way stays, so that there are never two.)
            run.making.take_if(|(_, thread)| thread.is_finished()).map(let_go);
        }
    }

    /// Records it: our inputs out of the title's, AMD's denoiser, and the result into the title's reflections. The list has the renderer's heaps
    /// set, and [`DESCRIPTORS`] slots from `first` on; afterwards it has others. What is given back has to live as long as the list.
    pub fn record(&self, device: &ID3D12Device, views: &Views, list: &List, first: u32, of: &Inputs) -> Result<Box<dyn Send + Sync>, String> {
        // (The runtimes are prepared beside the first frames.)
        if fsr::api().is_none() {
            if crate::render::dlss::prepared() {
                give_up("AMD's FidelityFX runtime did not start".into());
            }
            return Err("the FidelityFX runtime is not ready".into());
        }
        let size = [of.radiance.tex.title.width as u32, of.radiance.tex.title.height];
        let camera = of.camera;
        let jitter = camera.jitter(size);
        if !jitter.iter().all(|v| v.is_finite()) {
            return Err("the jitter is not understood".into());
        }
        let mut run = lock(&self.run);
        let device = device.clone();
        let context = run.context(size, move || Denoiser::new(&device, size)).inspect_err(|why| give_up(why.clone()))?;
        let context = context.ok_or("the denoiser is being prepared")?;
        let before = run.before.filter(|b| run.frames != 0 && camera.follows(b));
        let reset = before.is_none();
        let before = before.unwrap_or(camera);
        // From this eye to the last one.
        let moved = way(camera.position, before.position);

        let inputs = context.inputs.each_ref();
        let [depth, motion, normals, albedo, noisy] = inputs;
        for (i, (tex, view)) in of.textures().into_iter().zip(of.views()).enumerate() {
            views.texture(first + i as u32, &tex.resource, Some(view), false);
        }
        for (i, texture) in inputs.into_iter().enumerate() {
            views.texture(first + PREPARE_READS + i as u32, texture, None, true);
        }
        let second = first + PREPARE_READS + PREPARE_WRITES;
        for (i, texture) in [&context.clean, noisy, normals].into_iter().enumerate() {
            views.texture(second + i as u32, texture, None, false);
        }
        views.texture(second + 3, &of.rays.tex.resource, Some(&of.rays.view), false);
        // (Our depth: nought there says that the title's own radiance stays.)
        views.texture(second + 4, depth, None, false);
        views.texture(second + COMPOSE_READS, &of.radiance.tex.resource, None, true);

        let f = |v: [f32; 3], w: f32| [v[0], v[1], v[2], w].map(f32::to_bits);
        let ahead = before.forward;
        let words = [
            [size[0], size[1], camera.full[0], camera.full[1]],
            [camera.scale[0], camera.scale[1], f32::from(u8::from(reset)), 0.0].map(f32::to_bits),
            f([camera.right, camera.up, camera.forward].map(|v| dot(v, ahead)), -dot(moved, ahead)),
            f(camera.right, 0.0),
            f(camera.up, 0.0),
            f(camera.forward, 0.0),
        ];
        layouts::writable(list, &inputs, true);
        super::raw::run(&context.prepare, views, list, first, words.as_flattened(), size, 8);
        layouts::writable(list, &inputs, false);

        layouts::writable(list, &[&context.clean], true);
        let code = self.denoise(list, &context, DispatchDenoiser {
            header: Header::new(DISPATCH_DENOISER),
            command_list: list.as_raw(),
            linear_depth: fsr::resource(depth, READ),
            motion_vectors: fsr::resource(motion, READ),
            normals: fsr::resource(normals, READ),
            specular_albedo: fsr::resource(albedo, READ),
            diffuse_albedo: Resource::NONE,
            motion_vector_scale: [1.0; 3],
            jitter_offsets: jitter,
            camera_position_delta: moved,
            view: camera.matrices()[0],
            projection: camera.matrices()[1],
            linear_depth_bounds: [0.01, 5000.0],
            render_size: size,
            frame_index: run.frames,
            flags: DISPATCH_NON_ENCODED_ALBEDO | if reset { DISPATCH_RESET } else { 0 },
        });
        layouts::writable(list, &[&context.clean], false);
        // (It sets heaps of its own.)
        // SAFETY: the renderer's heaps, which outlive every list.
        unsafe { list.SetDescriptorHeaps(&views.heaps()) };
        if code != 0 {
            run.forget();
            give_up(format!("the denoiser stopped ({code})"));
        } else {
            layouts::to_write(list, &of.radiance.tex, true);
            super::raw::run(&context.compose, views, list, second, &[size[0], size[1], 0, 0], size, 8);
            layouts::to_write(list, &of.radiance.tex, false);
            (run.frames, run.before) = (run.frames.wrapping_add(1), Some(camera));
        }
        Ok(Box::new(context))
    }

    fn denoise(&self, _list: &List, context: &Context, mut desc: DispatchDenoiser) -> u32 {
        let [.., noisy] = &context.inputs;
        let mut signal = DispatchIndirectSpecular {
            header: Header::new(DISPATCH_INDIRECT_SPECULAR),
            signal: Signal { input: fsr::resource(noisy, READ), output: fsr::resource(&context.clean, WRITE), checkerboard_origin: 0 },
        };
        desc.header.next = &mut signal.header;
        let Some(api) = fsr::api() else { return u32::MAX };
        let mut handle = context.handle;
        // SAFETY: an open list, descriptions that live for the call, textures in the states they are said to be in; the caller has the lock.
        unsafe { (api.dispatch)(&mut handle, &desc.header) }
    }
}

#[cfg(test)]
mod tests;
