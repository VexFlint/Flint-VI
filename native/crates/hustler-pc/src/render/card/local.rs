// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Live local allocations for the F9 and F10 memory bars.
//! Follow the allocation rather than the engine handle. Heaps held for an
//! in-flight list and temporary heaps from a failed allocation can outlive it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Default)]
pub(crate) struct Counter(Arc<AtomicU64>);

pub(crate) struct Allocation {
    live: Arc<AtomicU64>,
    size: u64,
}

impl Counter {
    pub(crate) fn allocate(&self, size: u64) -> Allocation {
        self.0.fetch_add(size, Relaxed);
        Allocation { live: self.0.clone(), size }
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.0.load(Relaxed)
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        self.live.fetch_sub(self.size, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_each_held_allocation_until_its_final_reference_drops() {
        let counter = Counter::default();
        let heap = Arc::new(counter.allocate(17));
        let flight = heap.clone();
        drop(heap);
        assert_eq!(counter.bytes(), 17);
        let replacement = counter.allocate(25);
        assert_eq!(counter.bytes(), 42);
        std::thread::spawn(move || drop(flight)).join().unwrap();
        assert_eq!(counter.bytes(), 25);
        drop(replacement);
        assert_eq!(counter.bytes(), 0);
    }

    #[test]
    fn allocations_can_outlive_the_renderer_and_never_mix_devices() {
        let live = Counter::default();
        let old = Counter::default().allocate(128);
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    for _ in 0..10_000 {
                        let _held = live.allocate(1024);
                    }
                });
            }
        });
        drop(old);
        assert_eq!(live.bytes(), 0);
    }
}
