// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Adapt skuza-oss's Frame Warp GPU time
// (09a4fe7e, Normal b2676aa6) to the Native presenter's existing fences.
//! A pair of timestamps belongs to a presentation slot, just like its Warp target.
//! A failed or abandoned list cannot publish. No queue flush or extra wait.

use std::sync::Mutex;
use std::sync::atomic::Ordering::Acquire;
use windows::Win32::Graphics::Direct3D12::*;

use super::WarpPath;

#[derive(Clone, Copy)]
pub(super) struct Ticket {
    generation: u64,
    serial: u64,
}

struct Samples {
    source: Option<(u64, WarpPath)>,
    next: u64,
    first: u64,
    last: Option<(u64, u32)>,
}

impl Samples {
    const fn new() -> Self {
        Self { source: None, next: 0, first: 0, last: None }
    }

    fn reset(&mut self) {
        self.source = None;
        self.first = self.next;
        self.last = None;
    }

    fn due(&mut self, generation: u64, path: WarpPath) -> Option<Ticket> {
        let source = Some((generation, path));
        if self.source != source {
            self.reset();
            self.source = source;
        }
        let serial = self.next;
        self.next += 1;
        ((serial - self.first) % 8 == 0).then_some(Ticket { generation, serial })
    }

    fn accept(&mut self, ticket: Ticket, us: u32) {
        if ticket.serial >= self.first
            && self.source.is_some_and(|(generation, _)| generation == ticket.generation)
            && self.last.is_none_or(|(serial, _)| ticket.serial > serial)
        {
            self.last = Some((ticket.serial, us));
        }
    }
}

static SAMPLES: Mutex<Samples> = Mutex::new(Samples::new());

pub(super) fn due(generation: u64, path: WarpPath) -> Option<Ticket> {
    if !crate::panels::full_overlay() {
        return None;
    }
    SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).due(generation, path)
}

pub(crate) fn reset() {
    SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).reset();
}

pub(super) fn latest() -> Option<u32> {
    let samples = SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
    let (generation, _) = samples.source?;
    (generation == super::GENERATION.load(Acquire)).then_some(samples.last?.1)
}

struct Query {
    heap: ID3D12QueryHeap,
    readback: ID3D12Resource,
    frequency: u64,
}

impl Query {
    fn new(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> Option<Self> {
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let buffer = super::super::space::buffer_desc(16, D3D12_RESOURCE_FLAG_NONE);
        let (mut heap, mut readback) = (None, None);
        // SAFETY: valid descriptions for two timestamps on the actual presentation queue.
        unsafe {
            let frequency = queue.GetTimestampFrequency().ok().filter(|&f| f != 0)?;
            device.CreateQueryHeap(&desc, &mut heap).ok()?;
            device.CreateCommittedResource(
                &props, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut readback,
            ).ok()?;
            Some(Self { heap: heap?, readback: readback?, frequency })
        }
    }

    /// The list that resolved these two timestamps has passed its fence.
    unsafe fn ticks(&self) -> Option<[u64; 2]> {
        let mut ptr = std::ptr::null_mut();
        let range = D3D12_RANGE { Begin: 0, End: 16 };
        // SAFETY: completed GPU writes, a single reader, no writes from the CPU.
        unsafe {
            self.readback.Map(0, Some(&range), Some(&mut ptr)).ok()?;
            let ticks = (!ptr.is_null()).then(|| ptr.cast::<[u64; 2]>().read_unaligned());
            self.readback.Unmap(0, Some(&D3D12_RANGE::default()));
            ticks
        }
    }
}

fn sample_us([start, end]: [u64; 2], frequency: u64) -> Option<u32> {
    if frequency == 0 || end <= start {
        return None;
    }
    let us = ((end - start) as f64 * 1_000_000.0 / frequency as f64).round() as u32;
    (us <= 50_000).then_some(us)
}

#[derive(Default)]
pub(super) struct Timer {
    // Keep a successful query until resize. Allocation failures can be transient.
    query: Option<Query>,
    pending: Option<Ticket>,
}

impl Timer {
    /// Bracket just the Warp operation. Keep allocations and the outer barriers outside it.
    pub(super) fn measure(
        &mut self,
        device: &ID3D12Device,
        timed: Option<(&ID3D12CommandQueue, Ticket)>,
        list: &ID3D12GraphicsCommandList7,
        record: impl FnOnce() -> bool,
    ) -> bool {
        let Some((queue, ticket)) = timed else { return record() };
        if self.query.is_none() {
            self.query = Query::new(device, queue);
        }
        let Some(q) = &self.query else { return record() };
        // SAFETY: the slot owns both indices and the readback through the list's fence.
        unsafe { list.EndQuery(&q.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0) };
        let success = record();
        // SAFETY: the same open list has the first mark. The buffer holds two u64s.
        unsafe {
            list.EndQuery(&q.heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResolveQueryData(&q.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &q.readback, 0);
        }
        self.pending = success.then_some(ticket);
        success
    }

    /// The caller has proved the current slot complete.
    unsafe fn read(&mut self, generation: u64) -> Option<u32> {
        if self.pending.take()?.generation != generation {
            return None;
        }
        let q = self.query.as_ref()?;
        // SAFETY: the caller has proved completion for this slot.
        sample_us(unsafe { q.ticks() }?, q.frequency)
    }

    /// # Safety
    /// The owning presentation slot has passed the resolve's fence. A list
    /// abandoned before submission drops its whole slot without calling this.
    pub(super) unsafe fn complete(&mut self) {
        let Some(ticket) = self.pending else { return };
        if !crate::panels::full_overlay() {
            self.pending = None;
            return;
        }
        let generation = super::GENERATION.load(Acquire);
        // SAFETY: the caller waited for this slot, including the timestamp resolve.
        if let Some(us) = unsafe { self.read(generation) } {
            SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).accept(ticket, us);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_completed_slots_can_supply_the_panel() {
        let mut s = Samples::new();
        let old = s.due(7, WarpPath::Direct).unwrap();
        for _ in 1..8 {
            assert!(s.due(7, WarpPath::Direct).is_none());
        }
        let current = s.due(7, WarpPath::Direct).unwrap();
        s.accept(current, 104);
        s.accept(old, 191);
        assert_eq!(s.last, Some((8, 104)));
        s.reset();
        let next = s.due(7, WarpPath::Direct).unwrap();
        s.accept(current, 42);
        assert_eq!(s.last, None);
        let field = s.due(7, WarpPath::RotationField).unwrap();
        s.accept(next, 30);
        assert_eq!(s.last, None);
        s.accept(field, 120);
        assert_eq!(s.last, Some((10, 120)));
        let latest = s.due(8, WarpPath::RotationField).unwrap();
        s.accept(field, 203);
        assert_eq!(s.last, None);
        s.accept(latest, 330);
        assert_eq!(s.last, Some((11, 330)));
    }

    #[test]
    fn reject_unavailable_reversed_and_implausible_timestamps() {
        assert_eq!(sample_us([10, 10], 1), None);
        assert_eq!(sample_us([10, 9], 1), None);
        assert_eq!(sample_us([10, 20], 0), None);
        assert_eq!(sample_us([10, 20], 1_000_000), Some(10));
        assert_eq!(sample_us([10, 50_010], 1_000_000), Some(50_000));
        assert_eq!(sample_us([10, 50_011], 1_000_000), None);
        assert_eq!(sample_us([u64::MAX - 30, u64::MAX], 2_000_000), Some(15));
    }

    #[test]
    fn completed_copy_has_measured_gpu_time() {
        use crate::render::testgpu::{Gpu, committed};
        let _guard = crate::d3d::tests::one_at_a_time();
        let Some(gpu) = Gpu::get() else {
            eprintln!("skipped: no D3D12 device");
            return;
        };
        const BYTES: u64 = 1 << 20;
        let buffer = |kind| committed(&gpu.device, kind, BYTES, D3D12_RESOURCE_FLAG_NONE);
        let (src, dst) = (buffer(D3D12_HEAP_TYPE_UPLOAD), buffer(D3D12_HEAP_TYPE_READBACK));
        let mut timer = Timer::default();
        for (measure, accepted, generation) in [(false, true, 7), (true, false, 7), (true, true, 8), (true, true, 7)] {
            gpu.run(|list| {
                let timed = measure.then_some((&gpu.queue, Ticket { generation: 7, serial: 0 }));
                assert_eq!(timer.measure(&gpu.device, timed, list, || {
                    // SAFETY: equally sized buffers in their fixed copy states.
                    unsafe { list.CopyBufferRegion(&dst, 0, &src, 0, BYTES) };
                    accepted
                }), accepted);
            });
            if !measure { assert!(timer.query.is_none()); }
            // SAFETY: Gpu::run signals and waits for its direct queue before returning.
            let us = unsafe { timer.read(generation) };
            assert_eq!(us.is_some(), measure && accepted && generation == 7);
            // SAFETY: the same fence, no more submissions. A sample is consumed once.
            assert!(unsafe { timer.read(generation) }.is_none());
        }
    }
}
