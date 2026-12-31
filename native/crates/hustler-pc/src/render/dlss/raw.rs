// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
//! A raw program is valid only for this boot. A command recorded under an
//! earlier filter configuration is never evidence of stock recovery.
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Release},
};
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use crate::render::pipelines::{Made, Pipelines, RawReflections};
use crate::render::{rr, sheet};
use crate::settings::RawReceipt;

mod history;
pub(in crate::render) use history::presented;

pub(in crate::render) const RESOLVE: u64 = 0x4031_c6c0_5fa7_ec48;
pub(in crate::render) const WATER_RESOLVE: u64 = 0x441c_0b39_40dd_fa2d;
pub(in crate::render) const ALPHA_RESOLVE: u64 = 0x1069_ceb5_74bc_92ca;
pub(in crate::render) const COMPUTE_TRACE: u64 = 0x6338_1c32_50b2_87fa;
const SPATIAL_FILTER: u64 = 0xff6f_df23_ce0b_9048;
const SSR_VARIANT: u64 = 0x7168_dd78_1ca7_efb9;

static GENERATION: AtomicU64 = AtomicU64::new(1);
static RENDER: AtomicU64 = AtomicU64::new(0);
static READY: OnceLock<Result<Runtime, &'static str>> = OnceLock::new();

struct Runtime {
    shaders: RawReflections,
    passes: rr::raw::Passes,
}

pub(crate) fn prepare(pipelines: &Pipelines) -> Result<(), &'static str> {
    READY.get_or_init(|| {
        if !super::raw_ready() {
            return Err("Raw reflections require an active DLSS Ray Reconstruction runtime and a reset hook.");
        }
        let shaders = pipelines.prepare_raw_reflections().map_err(|why| {
            tracing::warn!("DLSS RR: {why}");
            "The Native shader pack lacks compatible raw reflection programs."
        })?;
        let passes = rr::raw::Passes::new(pipelines.device()).map_err(|why| {
            tracing::warn!("DLSS RR: {why}");
            "The GPU could not prepare all raw reflection guide passes."
        })?;
        Ok(Runtime { shaders, passes })
    }).as_ref().map(|_| ()).map_err(|&why| why)
}

pub(in crate::render) fn passes() -> Option<&'static rr::raw::Passes> {
    READY.get()?.as_ref().ok().map(|r| &r.passes)
}

pub(in crate::render) fn sibling(hash: u64) -> Option<&'static Made> {
    READY
        .get()?
        .as_ref()
        .ok()?
        .shaders
        .get(hash)
        .map(Arc::as_ref)
}

pub(super) fn reset() {
    RENDER.store(0, Release);
    GENERATION.fetch_add(1, AcqRel);
}

pub(super) fn render_size([width, height]: [u32; 2]) {
    RENDER.store(u64::from(width) << 32 | u64::from(height), Release);
}

pub(in crate::render) fn size() -> Option<[u32; 2]> {
    let size = RENDER.load(Acquire);
    let pair = [(size >> 32) as u32, size as u32];
    pair.iter().all(|n| (1..=16384).contains(n)).then_some(pair)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::render) struct Frame {
    pub generation: u64,
    pub present: u64,
}

impl Frame {
    pub fn now(present: u64) -> Self {
        Self {
            generation: GENERATION.load(Acquire),
            present,
        }
    }

    pub fn accepts(self, producer: Self) -> bool {
        self.generation == producer.generation
            && self
                .present
                .checked_sub(producer.present)
                .is_some_and(|n| n <= 1)
    }

    pub fn current(self) -> bool {
        self.generation == GENERATION.load(Acquire) && crate::settings::raw_running()
    }
}

// The zero state is recording. Queue 0 is graphics. Compute lists can go
// to four different queues, so a kind alone cannot establish a dependency.
const COMPLETE: usize = usize::MAX;
const EMPTY: usize = usize::MAX - 1;
#[derive(Default)]
pub(in crate::render) struct Ticket(AtomicUsize);

impl Ticket {
    pub fn ran(&self) -> Option<bool> {
        match self.0.load(Acquire) {
            COMPLETE => Some(true),
            EMPTY => Some(false),
            _ => None,
        }
    }

    pub fn finish_predicate(&self, nonempty: bool) {
        self.0.store(if nonempty { COMPLETE } else { EMPTY }, Release);
    }

    pub fn submitted(&self, queue: usize) {
        self.0.store(queue + 1, Release);
    }

    pub fn precedes(&self, next: &Self, compute: bool) -> bool {
        let state = self.0.load(Acquire);
        state != EMPTY && (std::ptr::eq(self, next) || state == COMPLETE || (state == 1 && !compute))
    }
}

enum Count {
    Direct,
    Indirect(ID3D12Resource),
}

impl Count {
    fn ran(&self) -> bool {
        let Self::Indirect(buffer) = self else {
            return true;
        };
        let mut data = std::ptr::null_mut();
        let read = D3D12_RANGE { Begin: 0, End: 12 };
        // SAFETY: a twelve-byte readback retained through the actual queue fence.
        unsafe {
            if buffer.Map(0, Some(&read), Some(&mut data)).is_err() {
                return false;
            }
            let ran = !data.is_null() && !data.cast::<[u32; 3]>().read_unaligned().contains(&0);
            buffer.Unmap(0, Some(&D3D12_RANGE::default()));
            ran
        }
    }
}

#[derive(Default)]
pub(in crate::render) struct Flight {
    /// Every reference here follows the list from recording until its fence.
    pub keep: Vec<Box<dyn Send + Sync>>,
    pub ticket: Arc<Ticket>,
    pub opaque: Vec<(Frame, Arc<Ticket>)>,
    pub predicates: Vec<Arc<rr::raw::Predicate>>,
    refusals: Vec<(Frame, Arc<Ticket>, &'static str)>,
    picture: Option<Arc<history::Picture>>,
    filters: Vec<(RawReceipt, Count)>,
}

pub(in crate::render) fn filter(hash: u64) -> Option<RawReceipt> {
    match hash {
        SPATIAL_FILTER | COMPUTE_TRACE => crate::settings::raw_receipt(true),
        crate::render::pack::rr_raw::OPAQUE | SSR_VARIANT => crate::settings::raw_receipt(false),
        _ => None,
    }
}

impl Flight {
    pub fn refused(&mut self, frame: Frame, condition: &Arc<Ticket>, reason: &'static str) {
        self.refusals.push((frame, condition.clone(), reason));
    }

    fn refusal(&self, generation: u64) -> Option<&'static str> {
        self.refusals.iter().find_map(|(frame, ticket, reason)| {
            (frame.generation == generation && ticket.ran() == Some(true)).then_some(*reason)
        })
    }

    pub fn direct(&mut self, receipt: RawReceipt, groups: [u32; 3]) {
        if !groups.contains(&0) {
            self.filters.push((receipt, Count::Direct));
        }
    }

    pub fn indirect(
        &mut self,
        receipt: RawReceipt,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        buffer: &ID3D12Resource,
        offset: u64,
    ) {
        // The recorder uses exactly one DISPATCH record and no count buffer.
        // Snapshot its three GPU words in order, never trust a CPU mirror.
        // SAFETY: the argument buffer is retained by the renderer's Space.
        let bytes = unsafe { buffer.GetDesc() }.Width;
        if offset & 3 != 0 || offset.checked_add(12).is_none_or(|end| end > bytes) {
            return;
        }
        let Ok(read) = sheet::buffer(device, 12, D3D12_HEAP_TYPE_READBACK) else {
            return;
        };
        // SAFETY: both views of the argument buffer are read-only. No title work
        // occurs between ExecuteIndirect and this copy. The fence owns read.
        unsafe { list.CopyBufferRegion(&read, 0, buffer, offset, 12) };
        self.filters.push((receipt, Count::Indirect(read)));
    }

    pub fn complete(&self) {
        for predicate in &self.predicates {
            predicate.ticket.finish_predicate(predicate.nonempty());
        }
        if let Some(reason) = self.refusal(GENERATION.load(Acquire)) {
            crate::settings::stand_down_raw(reason);
        }
        if let Some(picture) = &self.picture {
            picture.complete();
        }
        self.ticket.0.store(COMPLETE, Release);
        for (receipt, count) in &self.filters {
            if crate::settings::raw_watching() && count.ran() {
                crate::settings::raw_completed(*receipt);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepass_survives_a_single_present_only_in_its_generation() {
        let producer = Frame {
            generation: 7,
            present: 20,
        };
        for (generation, present, kept) in [
            (7, 19, false),
            (7, 20, true),
            (7, 21, true),
            (7, 22, false),
            (8, 21, false),
        ] {
            assert_eq!(
                Frame {
                    generation,
                    present
                }
                .accepts(producer),
                kept
            );
        }
    }

    #[test]
    fn recorded_lists_are_not_completed_lists() {
        let work = Flight::default();
        let next = Ticket::default();
        assert!(work.ticket.precedes(&work.ticket, true));
        assert!(!work.ticket.precedes(&next, false));
        work.ticket.submitted(3);
        assert!(!work.ticket.precedes(&next, false));
        assert!(!work.ticket.precedes(&next, true));
        work.complete();
        assert!(work.ticket.precedes(&next, false));
        assert!(work.ticket.precedes(&next, true));
        let graphics = Ticket::default();
        graphics.submitted(0);
        assert!(graphics.precedes(&next, false));
        assert!(!graphics.precedes(&next, true));
    }

    #[test]
    fn a_missing_indirect_producer_is_only_a_failure_if_the_dispatch_ran() {
        let mut flight = Flight::default();
        let frame = Frame::now(2);
        for ran in [false, true] {
            let gate = Arc::new(Ticket::default());
            flight.refused(frame, &gate, "missing producer");
            assert_eq!(flight.refusal(frame.generation), None);
            gate.finish_predicate(ran);
            assert_eq!(flight.refusal(frame.generation), ran.then_some("missing producer"));
            assert_eq!(flight.refusal(frame.generation + 1), None);
        }
    }

    #[test]
    fn empty_dispatch_cannot_restore_stock_filtering() {
        let mut work = Flight::default();
        for counts in [[0, 2, 3], [1, 0, 3], [1, 2, 0]] {
            work.direct(RawReceipt::Filter(3), counts);
        }
        assert!(work.filters.is_empty());
        work.direct(RawReceipt::Filter(3), [1, 2, 3]);
        assert_eq!(work.filters.len(), 1);
    }

    #[test]
    #[ignore = "requires an isolated D3D12 device"]
    fn raw_passes_and_indirect_filter_counts_on_the_card() {
        use crate::render::testgpu::{Gpu, committed};
        use windows::core::Interface;
        let _card_test = crate::d3d::tests::one_at_a_time();
        let gpu = Gpu::get().expect("D3D12 device");
        let passes = rr::raw::Passes::new(&gpu.device).expect("raw guide PSOs");
        let input = committed(
            &gpu.device,
            D3D12_HEAP_TYPE_DEFAULT,
            48,
            D3D12_RESOURCE_FLAG_NONE,
        );
        let words = [0u32, 2, 1, 2, 0, 1, 2, 2, 0, 2, 2, 1];
        let bytes: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        gpu.write_buffer(&input, 0, &bytes);
        let output = committed(
            &gpu.device,
            D3D12_HEAP_TYPE_DEFAULT,
            16,
            D3D12_RESOURCE_FLAG_NONE,
        );
        gpu.write_buffer(&output, 0, &[0; 16]);
        let mut work = Flight::default();
        let prepass = rr::raw::Produced { ticket: work.ticket.clone(), data: () };
        gpu.run(|list| {
            for at in [0, 12, 24, 36, 40, 1, u64::MAX] {
                work.indirect(RawReceipt::Filter(5), &gpu.device, list, &input, at);
            }
            for i in 0..4 {
                let predicate = passes.predicate(&gpu.device, list, &input, i * 12).unwrap();
                assert!(prepass.ordered(&work.ticket, false));
                assert!(!prepass.ordered(&predicate.ticket, false));
                assert!(!predicate.ticket.precedes(&work.ticket, false));
                predicate.when_nonempty(list, || {
                    // SAFETY: one source dword equal to one, one destination
                    // dword per dispatch. Only the fourth dispatch has work.
                    unsafe { list.CopyBufferRegion(&output, 4 * i, &input, 8, 4) };
                });
                work.predicates.push(predicate);
            }
            assert!(passes.predicate(&gpu.device, list, &input, 1).is_err());
            assert!(passes.predicate(&gpu.device, list, &input, 40).is_err());
        });
        // The fixture waited for the queue fence. No title state is changed.
        work.complete();
        for (i, predicate) in work.predicates.iter().enumerate() {
            assert_eq!(predicate.ticket.precedes(&work.ticket, false), i == 3);
        }
        assert_eq!(
            work.filters
                .iter()
                .map(|(_, count)| count.ran())
                .collect::<Vec<_>>(),
            [false, false, false, true]
        );
        assert_eq!(
            work.predicates
                .iter()
                .map(|p| p.nonempty())
                .collect::<Vec<_>>(),
            [false, false, false, true]
        );
        assert_eq!(
            gpu.read_buffer(&output, 0, 16),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]
        );
        // Repeat the count on a real async queue. Its recording and submit
        // callbacks cannot qualify a graphics guide before the fence lands.
        let mut on_compute = Flight::default();
        let consumer = Ticket::default();
        // SAFETY: the direct fixture finished before submitting this list.
        // Its inputs, allocator and command list stay live through the signal.
        unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_COMPUTE;
            let queue: ID3D12CommandQueue = gpu
                .device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: kind,
                    ..Default::default()
                })
                .expect("async queue");
            let allocator: ID3D12CommandAllocator =
                gpu.device.CreateCommandAllocator(kind).unwrap();
            let list: ID3D12GraphicsCommandList7 = gpu
                .device
                .CreateCommandList(0, kind, &allocator, None)
                .unwrap();
            for offset in [0, 36] {
                let gate = passes
                    .predicate(&gpu.device, &list, &input, offset)
                    .unwrap();
                on_compute.predicates.push(gate);
            }
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            on_compute.submitted(1);
            assert!(!on_compute.ticket.precedes(&consumer, false));
            let fence: ID3D12Fence = gpu.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, Default::default()).unwrap();
            gpu.device.GetDeviceRemovedReason().expect("device alive");
        }
        on_compute.complete();
        assert!(on_compute.ticket.precedes(&consumer, false));
        assert!(!on_compute.predicates[0].ticket.precedes(&consumer, false));
        assert!(on_compute.predicates[1].ticket.precedes(&consumer, false));
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }
}
