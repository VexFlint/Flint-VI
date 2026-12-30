// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Native D3D12 Reflex 2. A feature belongs to one fence-retired presentation slot.
use super::*;
use crate::render::framegen::View;
use crate::render::framewarp::to_f32_16;
use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;

/// NVIDIA NGX Feature ID 15 (`NVSDK_NGX_Feature_Reserved15` = Reflex 2 Latewarp).
const NGX_FEATURE_LATEWARP: i32 = 15;
pub(in crate::render) struct NgxLatewarpState {
    params: *mut Params,
    handle: *mut c_void,
    width: u32,
    height: u32,
    frame_id: u32,
    /// Stable storage for the 4 camera matrices passed by pointer to NGX Evaluate.
    mats: [[f32; 16]; 4],
    failed: bool,
}

// SAFETY: Accessed strictly under the screen mutex and the shared NGX lock.
unsafe impl Send for NgxLatewarpState {}

impl NgxLatewarpState {
    pub(in crate::render) fn new() -> Option<Self> {
        let ngx = ngx()?;
        let _guard = lock();
        let mut params = std::ptr::null_mut();
        // SAFETY: NGX core export, writes valid parameter block pointer.
        let r = unsafe { (ngx.allocate)(&mut params) };
        if !succeeded(r) || params.is_null() {
            tracing::warn!(
                result = format_args!("{r:#x}"),
                "frame warp (Reflex 2): AllocateParameters failed"
            );
            return None;
        }
        Some(Self {
            params,
            handle: std::ptr::null_mut(),
            width: 0,
            height: 0,
            frame_id: 0,
            mats: [[0.0; 16]; 4],
            failed: false,
        })
    }

    pub(in crate::render) fn release(&mut self) -> bool {
        let Some(ngx) = ngx() else { return false };
        let _guard = lock();
        // SAFETY: only called once the flight's fence passed, or the list was abandoned.
        unsafe {
            let released = self.handle.is_null() || succeeded((ngx.release)(self.handle));
            self.handle = std::ptr::null_mut();
            let destroyed = self.params.is_null() || succeeded((ngx.destroy)(self.params));
            self.params = std::ptr::null_mut();
            released && destroyed
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(in crate::render) fn evaluate(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        hudless: &ID3D12Resource,
        depth: &ID3D12Resource,
        output: &ID3D12Resource,
        out_size: [u32; 2],
        depth_size: [u32; 2],
        depth_inverted: bool,
        reset: bool,
        target: &View,
        rendered: &View,
    ) -> bool {
        if self.failed {
            return false;
        }
        let Some(ngx) = ngx() else {
            self.failed = true;
            return false;
        };
        let _guard = lock();
        let map = Map {
            params: self.params,
            layout: ngx.layout,
        };

        // Handles never change size. A layout change replaces the whole
        // owner only after its presentation fence has completed.
        if !self.handle.is_null() && [self.width, self.height] != out_size {
            return false;
        }
        if self.handle.is_null() {
            map.set_u32(c"Latewarp.Output.Width", out_size[0]);
            map.set_u32(c"Latewarp.Output.Height", out_size[1]);
            let mut handle = std::ptr::null_mut();
            // SAFETY: valid command list, feature ID 15, live params.
            let r = unsafe {
                (ngx.create)(
                    list.as_raw(),
                    NGX_FEATURE_LATEWARP,
                    self.params,
                    &mut handle,
                )
            };
            if !succeeded(r) || handle.is_null() {
                tracing::warn!(
                    result = format_args!("{r:#x}"),
                    width = out_size[0],
                    height = out_size[1],
                    "frame warp (Reflex 2): CreateFeature(15) failed"
                );
                self.failed = true;
                return false;
            }
            self.handle = handle;
            self.width = out_size[0];
            self.height = out_size[1];
            tracing::info!(
                width = out_size[0],
                height = out_size[1],
                "frame warp (Reflex 2): NGX feature 15 created"
            );
        }

        // Populate the 4 row-major camera matrices and leave `Latewarp.MatrixBuffer`
        // null so `nvngx_latewarp.dll` selects Kernel D (clean single-pass gather,
        // no scatter holes or blue-noise dither) whenever rotation < 2.0 deg.
        self.mats[0] = to_f32_16(&target.from_world);
        self.mats[1] = to_f32_16(&target.to_clip);
        self.mats[2] = to_f32_16(&rendered.from_world);
        self.mats[3] = to_f32_16(&rendered.to_clip);

        // Expose the generic keys too. The 310.7 runtime reads the Latewarp
        // keys below, with WorldToView meaning the *new* camera.
        for key in [c"Color", c"Warp.Color", c"Latewarp.HudlessColor"] {
            map.set_resource(key, hudless.as_raw());
        }
        for key in [c"OutColor", c"Warp.OutColor"] {
            map.set_resource(key, output.as_raw());
        }
        for (key, m) in [
            c"Warp.NextWorldToView",
            c"Warp.NextViewToClip",
            c"Warp.WorldToView",
            c"Warp.ViewToClip",
        ]
        .iter()
        .zip(&mut self.mats)
        {
            map.set_pointer(key, m.as_mut_ptr().cast());
        }
        map.set_i32(c"Reset", i32::from(reset || self.frame_id == 0));
        map.set_f32(c"Sharpness", 0.0);
        map.set_resource(c"Depth", depth.as_raw());
        map.set_resource(c"Output", output.as_raw());
        map.set_resource(c"Latewarp.Backbuffer", std::ptr::null_mut());
        map.set_resource(c"Latewarp.UIColorAlpha", std::ptr::null_mut());
        map.set_resource(c"MotionVectors", std::ptr::null_mut());
        map.set_resource(c"Latewarp.NoWarpMask", std::ptr::null_mut());
        map.set_resource(c"Latewarp.MatrixBuffer", std::ptr::null_mut());

        map.set_pointer(
            c"Latewarp.WorldToViewMatrix",
            self.mats[0].as_ptr().cast_mut().cast(),
        );
        map.set_pointer(
            c"Latewarp.ViewToClipMatrix",
            self.mats[1].as_ptr().cast_mut().cast(),
        );
        map.set_pointer(
            c"Latewarp.PrevRenderedWorldToViewMatrix",
            self.mats[2].as_ptr().cast_mut().cast(),
        );
        map.set_pointer(
            c"Latewarp.PrevRenderedViewToClipMatrix",
            self.mats[3].as_ptr().cast_mut().cast(),
        );

        let set_rect = |bx: &std::ffi::CStr,
                        by: &std::ffi::CStr,
                        bw: &std::ffi::CStr,
                        bh: &std::ffi::CStr,
                        w: u32,
                        h: u32| {
            map.set_u32(bx, 0);
            map.set_u32(by, 0);
            map.set_u32(bw, w);
            map.set_u32(bh, h);
        };
        set_rect(
            c"Latewarp.HudlessColor.Subrect.Base.X",
            c"Latewarp.HudlessColor.Subrect.Base.Y",
            c"Latewarp.HudlessColor.Subrect.Width",
            c"Latewarp.HudlessColor.Subrect.Height",
            out_size[0],
            out_size[1],
        );
        set_rect(
            c"Latewarp.Output.Subrect.Base.X",
            c"Latewarp.Output.Subrect.Base.Y",
            c"Latewarp.Output.Subrect.Width",
            c"Latewarp.Output.Subrect.Height",
            out_size[0],
            out_size[1],
        );
        set_rect(
            c"Latewarp.Depth.Subrect.Base.X",
            c"Latewarp.Depth.Subrect.Base.Y",
            c"Latewarp.Depth.Subrect.Width",
            c"Latewarp.Depth.Subrect.Height",
            depth_size[0],
            depth_size[1],
        );

        map.set_i32(c"Latewarp.DepthInverted", i32::from(depth_inverted));
        map.set_i32(c"Latewarp.IsRenderedFrame", 0);
        map.set_u32(c"Latewarp.EvalFlags", 0);
        map.set_u32(c"Latewarp.UsePremultiplyUIAlpha", 0);
        self.frame_id = self.frame_id.wrapping_add(1);
        map.set_u32(c"Latewarp.FrameID", self.frame_id);

        // SAFETY: inputs in NON_PIXEL_SHADER_RESOURCE, output in UNORDERED_ACCESS,
        // `self.mats` lives throughout the evaluate call.
        let r =
            unsafe { (ngx.evaluate)(list.as_raw(), self.handle, self.params, std::ptr::null()) };
        if !succeeded(r) {
            tracing::warn!(
                result = format_args!("{r:#x}"),
                "frame warp (Reflex 2): EvaluateFeature failed"
            );
            self.failed = true;
            return false;
        }
        true
    }
}

impl Drop for NgxLatewarpState {
    fn drop(&mut self) {
        if !self.params.is_null() && !self.release() {
            tracing::warn!("frame warp: could not release NGX feature or parameters");
        }
    }
}
