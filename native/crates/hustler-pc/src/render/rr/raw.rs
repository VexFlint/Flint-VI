// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// Prepass lifetime by recompdev, https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/69a68df2fc9bf3bc81f4ddb73f27052fee35beef
// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-renderer raw reflection capture. A GPU resource pointer alone does
//! not identify a view, and a recorded dispatch alone does not prove a write.
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{Guides, Pipeline, Request};
use crate::render::dlss::raw::{Frame, Ticket};
use crate::render::layouts;
use crate::render::textures::{Tex, Textures};
use crate::render::views::Views;

mod camera;
mod gpu;
mod indirect;
pub(in crate::render) use camera::Camera;
pub(in crate::render) use gpu::{DESCRIPTORS, Source};
pub(in crate::render) use indirect::Predicate;

type List = ID3D12GraphicsCommandList7;
type Resource = ID3D12Resource;
type Size = [u32; 2];
type Result<T> = std::result::Result<T, &'static str>;

pub(in crate::render) struct Context<'a> {
    pub device: &'a ID3D12Device,
    pub views: &'a Views,
    pub frame: Frame,
}

#[cfg(test)]
pub(in crate::render) fn empty_guides(device: &ID3D12Device, size: Size) -> Arc<Guides> {
    super::Outputs::default().get(device, size).expect("base guides")
}

pub(in crate::render) struct Passes {
    clock: Resource,
    next: std::sync::atomic::AtomicU32,
    indirect: Pipeline,
    mask: Pipeline,
    energy: Pipeline,
    layers: Pipeline,
    distance: Pipeline,
    water: Pipeline,
    glass: Pipeline,
}

impl Passes {
    pub fn new(device: &ID3D12Device) -> std::result::Result<Self, String> {
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
        // SAFETY: the options structure and its exact size match the feature query.
        unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS3,
                std::ptr::from_mut(&mut options).cast(),
                std::mem::size_of_val(&options) as u32,
            )
        }.map_err(crate::d3d::err("raw reflection graphics clock"))?;
        if !options.WriteBufferImmediateSupportFlags.contains(D3D12_COMMAND_LIST_SUPPORT_FLAG_DIRECT) {
            return Err("raw reflections require graphics queue immediate writes".to_owned());
        }
        macro_rules! pass {
            ($name:literal) => {
                Pipeline::from_code(
                    device,
                    include_bytes!(concat!(env!("OUT_DIR"), "/rr_raw_", $name, ".dxil")),
                )?
            };
        }
        Ok(Self {
            clock: crate::render::sheet::buffer(device, 4, D3D12_HEAP_TYPE_DEFAULT)?,
            next: std::sync::atomic::AtomicU32::new(1),
            indirect: pass!("indirect"),
            mask: pass!("mask"),
            energy: pass!("energy"),
            layers: pass!("layers"),
            distance: pass!("distance"),
            water: pass!("water"),
            glass: pass!("glass"),
        })
    }
}

pub(super) fn run(
    p: &Pipeline,
    views: &Views,
    list: &List,
    first: u32,
    words: &[u32],
    [w, h]: Size,
    tile: u32,
) {
    // SAFETY: the root signature is embedded in each shared shader. Its table
    // follows the constants and occupies this list's contiguous ring slots.
    unsafe {
        list.SetComputeRootSignature(&p.root);
        list.SetPipelineState(&p.state);
        list.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, views.card(first));
        list.Dispatch(w.div_ceil(tile), h.div_ceil(tile), 1);
    }
}

/// The title object and actual typed view at a dispatch.
#[derive(Clone)]
pub(in crate::render) struct Surface {
    pub tex: Arc<Tex>,
    pub object: usize,
    pub view: [u32; 10],
}

impl Surface {
    pub fn checked(
        object: usize,
        tex: Arc<Tex>,
        desc: Option<[u32; 10]>,
        write: bool,
    ) -> Option<Self> {
        let (view, part) = tex.view(desc.as_ref(), write)?;
        if !super::flat(&tex)
            || tex.title.mips != 1
            || tex.in_place.is_some()
            || view[1] != 4
            || part.first_mip != 0
            || part.first_slice != 0
            || part.plane != 0
            || part.mips != 1
            || part.slices != 1
            || tex.twins.iter().any(Option::is_some)
            || (write && tex.flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32 == 0)
        {
            return None;
        }
        Some(Self { tex, object, view })
    }

    pub fn matches(&self, size: Size, formats: &[u32]) -> bool {
        self.tex.title.width == u64::from(size[0])
            && self.tex.title.height == size[1]
            && formats.contains(&self.view[0])
    }

    pub fn current(&self, textures: &Textures) -> bool {
        textures
            .get(self.object)
            .is_some_and(|t| Arc::ptr_eq(&self.tex, &t))
    }

    pub fn same(&self, other: &Self) -> bool {
        self.object == other.object && Arc::ptr_eq(&self.tex, &other.tex)
    }

    pub fn snapshot(&self, device: &ID3D12Device, list: &List) -> Result<Frozen> {
        // Only whole, single-plane, non-aliased resources are accepted here.
        // Channel reinterpretations and array slices need explicit copy views.
        if self.tex.planes != 1 {
            return Err("raw reflection input has multiple planes");
        }
        let size = [self.tex.title.width as u32, self.tex.title.height];
        let format = DXGI_FORMAT(self.tex.format as i32);
        let target = texture(device, size, format, false)?;
        // SAFETY: the tracker brought the source to COMMON. The destination
        // has the same shape and format, and starts in COPY_DEST.
        unsafe { list.CopyResource(&target, &self.tex.resource) };
        transition(
            list,
            &target,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COMMON,
        );
        Ok(Frozen {
            resource: target,
            format: self.view[0],
        })
    }
}

pub(in crate::render) fn transition(
    list: &List,
    resource: &Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    use std::mem::ManuallyDrop;
    let mut change = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(resource.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    // SAFETY: the transition is the active union member and owns exactly one
    // cloned reference. The producer and the consuming list both keep it.
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&change));
        let mut transition = ManuallyDrop::take(&mut change.Anonymous.Transition);
        ManuallyDrop::drop(&mut transition.pResource);
    }
}

pub(super) fn texture(
    device: &ID3D12Device,
    [w, h]: Size,
    format: DXGI_FORMAT,
    writable: bool,
) -> Result<Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(w),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: if writable {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
        ..Default::default()
    };
    let state = if writable {
        D3D12_RESOURCE_STATE_COMMON
    } else {
        D3D12_RESOURCE_STATE_COPY_DEST
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut texture = None;
    // SAFETY: a private resource described by these stack values.
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut texture,
        )
    }
    .map_err(|_| "raw reflection texture allocation failed")?;
    texture.ok_or("no raw reflection texture")
}

#[derive(Clone)]
pub(in crate::render) struct Frozen {
    pub resource: Resource,
    format: u32,
}

fn srv(format: u32) -> [u32; 10] {
    [
        format,
        4,
        D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
    ]
}

impl Frozen {
    fn bind(&self, views: &Views, slot: u32) {
        views.texture(slot, &self.resource, Some(&srv(self.format)), false);
    }
}

#[derive(Clone)]
pub(in crate::render) struct Produced<T> {
    pub ticket: Arc<Ticket>,
    pub data: T,
}

impl<T> Produced<T> {
    pub fn ordered(&self, consumer: &Ticket, compute: bool) -> bool {
        self.ticket.precedes(consumer, compute)
    }
}

#[derive(Clone)]
pub(in crate::render) struct Trace {
    pub depth: Surface,
    pub camera: Camera,
    pub distance: Frozen,
    pub owners: Frozen,
    pub stamp: Resource,
}

#[derive(Clone)]
pub(in crate::render) struct Water {
    pub surface: Frozen,
    pub depth: Frozen,
    pub hit: Frozen,
    pub bias: f32,
}

#[derive(Clone)]
pub(in crate::render) struct Glass {
    pub layer: Frozen,
    pub hit: Frozen,
    pub owners: Frozen,
}

#[derive(Clone)]
pub(in crate::render) struct Rays {
    pub source: Surface,
    pub culled: Option<Frozen>,
}

// Predication skips GPU commands only. Preserve the preceding value until
// the fence also tells the CPU whether the conditional write or take ran.
pub(in crate::render) struct Recorded<T> {
    current: Option<T>,
    pending: Vec<(Arc<Ticket>, Option<T>)>,
}

impl<T> Default for Recorded<T> {
    fn default() -> Self {
        Self { current: None, pending: Vec::new() }
    }
}

impl<T> Recorded<T> {
    pub fn set(&mut self, condition: Option<&Arc<Ticket>>, value: Option<T>) {
        if let Some(ticket) = condition {
            self.pending.push((ticket.clone(), value));
        } else {
            self.pending.clear();
            self.current = value;
        }
    }

    fn get(&self) -> Result<Option<&T>> {
        for (ticket, value) in self.pending.iter().rev() {
            match ticket.ran() {
                Some(true) => return Ok(value.as_ref()),
                Some(false) => continue,
                None => return Err("An indirect reflection producer is still pending."),
            }
        }
        Ok(self.current.as_ref())
    }

    fn take(&mut self, condition: Option<&Arc<Ticket>>) -> Result<Option<T>> where T: Clone {
        let value = self.get()?.cloned();
        if value.is_some() {
            self.set(condition, None);
        }
        Ok(value)
    }
}

#[test]
fn an_empty_indirect_dispatch_preserves_the_last_valid_producer() {
    for ran in [false, true] {
        let mut record = Recorded::default();
        let gate = Arc::new(Ticket::default());
        record.set(None, Some(17));
        assert_eq!(record.take(Some(&gate)), Ok(Some(17)));
        assert!(record.get().is_err());
        gate.finish_predicate(ran);
        assert_eq!(record.take(None), Ok((!ran).then_some(17)));
        assert_eq!(record.take(None), Ok(None));
        record.set(None, Some(19));
        record.set(Some(&gate), Some(23));
        assert_eq!(record.take(None), Ok(Some(if ran { 23 } else { 19 })));
    }
}

#[derive(Default)]
pub(in crate::render) struct Observed {
    pub rays: Recorded<Produced<Rays>>,
    pub material: Recorded<Arc<Ticket>>,
    pub energy: Recorded<Arc<Ticket>>,
    pub water: Recorded<Produced<Water>>,
    pub owners: Recorded<Produced<Frozen>>,
    pub glass: Recorded<Produced<Glass>>,
    pub traces: Vec<Produced<Trace>>,
}

#[derive(Default)]
pub(in crate::render) struct State {
    frames: Mutex<Vec<(Frame, Size, Observed)>>,
}

impl State {
    pub fn advance(&self, present: u64) {
        if !crate::settings::raw_armed() {
            return;
        }
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        if !crate::settings::raw_running() {
            frames.clear();
        } else {
            let now = Frame::now(present);
            frames.retain(|(frame, ..)| now.accepts(*frame));
        }
    }

    pub fn note(&self, key: Frame, size: Size, note: impl FnOnce(&mut Observed)) {
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        if key != Frame::now(key.present) {
            return;
        }
        if let Some((_, _, frame)) = frames.iter_mut().find(|(f, s, _)| *f == key && *s == size) {
            note(frame);
        } else if frames.len() < 8 {
            let mut frame = Observed::default();
            note(&mut frame);
            frames.push((key, size, frame));
        }
    }

    fn with_rays<T>(&self, key: Frame, size: Size, use_rays: impl FnOnce(&mut Recorded<Produced<Rays>>) -> Result<T>) -> Result<Option<T>> {
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        for age in 0..=1 {
            let Some(sequence) = key.present.checked_sub(age) else { break };
            if let Some((_, _, view)) = frames.iter_mut().find(|(f, s, _)| {
                f.present == sequence && key.accepts(*f) && *s == size
            }) && view.rays.get()?.is_some() {
                return use_rays(&mut view.rays).map(Some);
            }
        }
        Ok(None)
    }

    pub fn take_rays(&self, key: Frame, size: Size, condition: Option<&Arc<Ticket>>) -> Result<Option<Produced<Rays>>> {
        self.with_rays(key, size, |rays| rays.take(condition)).map(Option::flatten)
    }

    pub fn cull(
        &self, key: Frame, size: Size, list: &Arc<Ticket>, compute: bool,
        source: Option<Surface>, freeze: impl FnOnce(Surface) -> Option<Frozen>,
    ) -> Result<()> {
        self.with_rays(key, size, |rays| {
            let original = rays.get()?.ok_or("The prepass is missing.")?;
            let source = source.ok_or("The culled ray output is missing.")?;
            if !original.ordered(list, compute) || !source.same(&original.data.source) {
                return Err("The culled rays did not match the opaque prepass.");
            }
            // This copy runs after ExecuteIndirect for both possible counts.
            // Its own list orders the resolve without waiting for a CPU fence.
            let frozen = freeze(source.clone()).ok_or("The culled rays could not be retained.")?;
            rays.set(None, Some(Produced {
                ticket: list.clone(),
                data: Rays { source, culled: Some(frozen) },
            }));
            Ok(())
        })?;
        Ok(())
    }
}

pub(in crate::render) struct Guide {
    pub hit: Resource,
    pub matrices: [[[f32; 4]; 4]; 2],
    pub reactive: Resource,
    pub frame: Frame,
    pub mismatch: Resource,
    pub evaluated: std::sync::atomic::AtomicBool,
    _lease: gpu::Lease,
}
