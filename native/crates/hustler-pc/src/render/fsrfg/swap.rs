//! AMD's own swap chain, which makes, paces and shows the pictures between two of the title's on threads of its own, so the next frame need not
//! wait for them. After larp-gpu's fsrfg.rs (GPL-3.0). The present thread owns all SDK calls.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{Common::*, DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4};
use windows::core::Interface;

use super::super::submit::lock;
use super::*;

const CREATE_FOR_HWND: u64 = 0x0003_0006;
const WAIT_FOR_PRESENTS: u64 = 0x0003_0007;
const CREATE_VERSION: u64 = 0x0003_000B;
/// `FFX_FRAMEGENERATION_SWAPCHAIN_DX12_VERSION` (4.0.0).
const SWAP_CHAIN_VERSION: u32 = 4 << 22;
const ASYNC_WORKLOAD_SUPPORT: u32 = 1 << 0;
const ERROR: u32 = 1;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// Pictures without the interface: more than are ever on their way.
const HUDLESS: usize = 4;

/// `ffxCreateContextDescFrameGenerationSwapChainForHwndDX12`.
#[repr(C)]
struct CreateForHwnd {
    header: Header,
    swap_chain: *mut *mut c_void,
    window: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    fullscreen: *const c_void,
    factory: *mut c_void,
    queue: *mut c_void,
}

const _: () = {
    assert!(size_of::<CreateForHwnd>() == 64);
    assert!(size_of::<CreateVersion>() == 24);
};

static PRESENTS: AtomicBool = AtomicBool::new(false);

/// The window belongs to AMD's swap chain.
pub(in crate::render) fn presents() -> bool {
    PRESENTS.load(Acquire)
}

/// It may have the window. (`LARP_FSR_SWAP_CHAIN=0`: never.)
pub(in crate::render) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("LARP_FSR_SWAP_CHAIN").map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")))
}

/// What [`generate`] needs; it runs inside the present.
struct Now {
    context: Option<Arc<Context>>,
    reset: bool,
    /// Whether it generated, or how the runtime refused.
    done: Option<Result<(), u32>>,
}
static NOW: Mutex<Now> = Mutex::new(Now { context: None, reset: false, done: None });

unsafe extern "C" fn generate(asked: *mut Generate, _: *mut c_void) -> u32 {
    let mut now = lock(&NOW);
    let Some(context) = now.context.clone() else { return ERROR };
    if asked.is_null() {
        return ERROR;
    }
    let (transfer, luminance) = transfer_and_luminance(context.key.format, context.key.pq);
    let mut handle = context.handle;
    // SAFETY: the swap chain's own description, writable for the call.
    let code = unsafe {
        (*asked).reset |= now.reset;
        (*asked).transfer = transfer;
        (*asked).luminance = luminance;
        (context.api.dispatch)(&mut handle, &(*asked).header)
    };
    now.done = Some(if code == 0 { Ok(()) } else { Err(code) });
    code
}

pub(in crate::render) struct Running {
    api: &'static Api,
    handle: *mut c_void,
    /// The swap chain, which the window's side of this owns.
    swap: *mut c_void,
    context: Option<Arc<Context>>,
    hudless: Vec<ID3D12Resource>,
    next: usize,
    frame: u64,
    /// As the runtime was last told: a pause it refused is asked for again.
    pub(in crate::render) enabled: bool,
    /// Nothing was generated since the last pause, so there is no picture before.
    paused: bool,
    failures: u8,
}

// SAFETY: used under the screen lock alone.
unsafe impl Send for Running {}
// SAFETY: shared by the present thread and the callback inside its present.
unsafe impl Sync for Context {}

impl Drop for Running {
    /// After [`Running::quiet`] and after the swap chain's last reference.
    fn drop(&mut self) {
        PRESENTS.store(false, Release);
        // SAFETY: a context of the runtime's, used by nobody any more.
        let code = unsafe { (self.api.destroy)(&mut self.handle, std::ptr::null()) };
        if code != 0 {
            tracing::warn!(code, "FSR frame generation: the swap chain could not be destroyed");
        }
        #[cfg(test)]
        assert_eq!(code, 0, "swap chain teardown");
    }
}

pub(in crate::render) fn swap_chain(
    factory: &IDXGIFactory2,
    queue: &ID3D12CommandQueue,
    window: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Result<(IDXGISwapChain3, Running), String> {
    let api = API.get_or_init(load).as_ref().map_err(Clone::clone)?;
    let mut made = std::ptr::null_mut();
    let mut version = CreateVersion { header: Header::new(CREATE_VERSION), version: SWAP_CHAIN_VERSION };
    let mut create = CreateForHwnd {
        header: Header { kind: CREATE_FOR_HWND, next: &mut version.header },
        swap_chain: &mut made,
        window,
        desc,
        fullscreen: std::ptr::null(),
        factory: factory.as_raw(),
        queue: queue.as_raw(),
    };
    let mut handle = std::ptr::null_mut();
    // SAFETY: live objects and descriptions for the call.
    let code = unsafe { (api.create)(&mut handle, &mut create.header, std::ptr::null()) };
    if code != 0 || handle.is_null() || made.is_null() {
        return Err(format!("AMD's swap chain could not be made ({code})"));
    }
    // SAFETY: a reference handed over by the call.
    let proxy = unsafe { IDXGISwapChain4::from_raw(made) };
    let running =
        Running { api, handle, swap: made, context: None, hudless: Vec::new(), next: 0, frame: 0, enabled: false, paused: true, failures: 0 };
    let chain = proxy.cast().map_err(|e| format!("AMD's swap chain: {e}"))?;
    PRESENTS.store(true, Release);
    tracing::info!("FSR frame generation: AMD's swap chain presents");
    Ok((chain, running))
}

impl Running {
    fn configure(&self, context: &Context, hudless: Option<&ID3D12Resource>) -> Result<(), String> {
        let on = hudless.is_some();
        let size = context.key.size;
        let configure = Configure {
            header: Header::new(CONFIGURE_FRAMEGENERATION),
            swap_chain: self.swap,
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: if on { generate as *const c_void } else { std::ptr::null() },
            // (One that changed would have the runtime wait for its presents.)
            generation_callback_context: if on { (&raw const NOW).cast_mut().cast() } else { std::ptr::null_mut() },
            enabled: on,
            allow_async: on && context.key.flags & ASYNC_WORKLOAD_SUPPORT != 0,
            hudless: hudless.map_or(Resource::NONE, |t| fsr::resource(t, STATE_COMPUTE_READ)),
            flags: 0,
            only_generated: false,
            rect: [0, 0, size[0] as i32, size[1] as i32],
            frame: self.frame,
        };
        let mut handle = context.handle;
        // SAFETY: live contexts and swap chain; the description lives through the call.
        match unsafe { (self.api.configure)(&mut handle, &configure.header) } {
            0 => Ok(()),
            code => Err(format!("configuring returned FidelityFX {code}")),
        }
    }

    /// The title's pictures alone from now on. If the runtime refuses, the next frame asks again.
    pub(in crate::render) fn pause(&mut self) {
        if let Err(why) = self.try_pause() {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(why, "FSR frame generation could not be paused, trying again each frame (said once)");
            }
        }
    }

    fn try_pause(&mut self) -> Result<(), String> {
        self.paused = true;
        if self.enabled && let Some(context) = &self.context {
            self.configure(context, None)?;
        }
        self.enabled = false;
        Ok(())
    }

    /// Nothing of ours is in use when this succeeds: before the buffers change or go. If it fails, a present may still read the context and the
    /// pictures, so all of them stay.
    pub(in crate::render) fn quiet(&mut self) -> Result<(), String> {
        self.try_pause()?;
        let wait = Header::new(WAIT_FOR_PRESENTS);
        // SAFETY: the live swap chain context.
        let code = unsafe { (self.api.dispatch)(&mut self.handle, &wait) };
        if code != 0 {
            return Err(format!("FSR frame generation: its presents could not be waited for (FidelityFX {code})"));
        }
        lock(&NOW).context = None;
        self.context = None;
        self.hudless.clear();
        Ok(())
    }

    /// Records what the coming present generates from. `picture`: this frame without the interface, at rest for a pixel shader.
    pub(in crate::render) fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        given: Option<(&Inputs, &ID3D12Resource)>,
        size: [u32; 2],
        format: DXGI_FORMAT,
        pq: bool,
    ) {
        let Some((input, picture)) = given else { return self.pause() };
        let Some(view) = input.view() else { return self.pause() };
        let key = Key { size, format, render: input.said.render, flags: flags(input, format, pq) | ASYNC_WORKLOAD_SUPPORT, pq };
        match self.prepare(device, list, input, picture, view, key) {
            Ok(()) => self.failures = 0,
            Err(why) => {
                self.pause();
                self.failures = self.failures.saturating_add(1);
                if self.failures == 8 {
                    FAILED.store(true, Relaxed);
                    tracing::warn!(why, "FSR frame generation stopped after eight consecutive failures");
                }
            }
        }
    }

    fn prepare(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        input: &Inputs,
        picture: &ID3D12Resource,
        view: framegen::View,
        key: Key,
    ) -> Result<(), String> {
        if self.context.as_ref().is_none_or(|c| c.key != key) {
            self.quiet()?;
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: key.size[0].into(),
                Height: key.size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: key.format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            self.hudless = (0..HUDLESS).map(|_| framegen::texture(device, &desc, REST)).collect::<Result<_, _>>()?;
            self.context = Some(Arc::new(Context::new(device, key)?));
        }
        let context = self.context.clone().ok_or("no context")?;
        let reset = self.paused || input.said.reset;
        self.next = (self.next + 1) % HUDLESS;
        self.frame += 1;
        let hudless = self.hudless[self.next].clone();
        // SAFETY: an open list; both textures are ours and outlive it (this ring, and the flight).
        unsafe {
            framegen::turn(list, picture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE);
            framegen::turn(list, &hudless, REST, D3D12_RESOURCE_STATE_COPY_DEST);
            list.CopyResource(&hudless, picture);
            framegen::turn(list, &hudless, D3D12_RESOURCE_STATE_COPY_DEST, REST);
            framegen::turn(list, picture, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        }
        {
            let mut now = lock(&NOW);
            now.context = Some(context.clone());
            now.reset = reset;
        }
        self.configure(&context, Some(&hudless))?;
        self.enabled = true;
        self.paused = false;
        let mut handle = context.handle;
        let prepare = prepared(list, input, view, self.frame, 0, reset);
        // SAFETY: live context, open list, live textures.
        match unsafe { (self.api.dispatch)(&mut handle, &prepare.header) } {
            0 => Ok(()),
            code => Err(format!("the preparation returned FidelityFX {code}")),
        }
    }

    pub(in crate::render) fn before_present(&self) {
        lock(&NOW).done = None;
    }

    /// How many pictures the present showed.
    pub(in crate::render) fn after_present(&mut self) -> u32 {
        match lock(&NOW).done.take() {
            Some(Ok(())) if self.enabled => 2,
            Some(Err(code)) => {
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Relaxed) {
                    tracing::warn!(code, "FSR frame generation: a present generated nothing (said once)");
                }
                1
            }
            _ => 1,
        }
    }
}

/// The runtime with calls that can be made to fail.
#[cfg(test)]
pub(in crate::render) mod faults {
    use super::*;

    pub(in crate::render) static PAUSE: AtomicBool = AtomicBool::new(false);
    pub(in crate::render) static WAIT: AtomicBool = AtomicBool::new(false);
    static FAULTY: OnceLock<Api> = OnceLock::new();

    unsafe extern "C" fn configure(handle: *mut *mut c_void, header: *const Header) -> u32 {
        // SAFETY: only [`Running::configure`] calls this.
        let on = unsafe { (*header.cast::<Configure>()).enabled };
        if !on && PAUSE.load(Relaxed) {
            return 3;
        }
        // SAFETY: the caller's.
        unsafe { (API.get().unwrap().as_ref().unwrap().configure)(handle, header) }
    }

    unsafe extern "C" fn dispatch(handle: *mut *mut c_void, header: *const Header) -> u32 {
        // SAFETY: a live description.
        if unsafe { (*header).kind } == WAIT_FOR_PRESENTS && WAIT.load(Relaxed) {
            return 3;
        }
        // SAFETY: the caller's.
        unsafe { (API.get().unwrap().as_ref().unwrap().dispatch)(handle, header) }
    }

    impl Running {
        pub(in crate::render) fn can_fail(&mut self) {
            let Api { create, destroy, query, .. } = *self.api;
            self.api = FAULTY.get_or_init(|| Api { create, destroy, query, configure, dispatch });
        }

        /// Whether it has a context, and how many pictures.
        pub(in crate::render) fn holds(&self) -> (bool, usize) {
            (self.context.is_some(), self.hudless.len())
        }
    }
}
