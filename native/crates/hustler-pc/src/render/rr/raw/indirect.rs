// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Native issues one dispatch record with no count buffer. Let the card
//! examine the same arguments immediately before the engine's command.
use super::*;
use crate::render::sheet;

pub(in crate::render) struct Predicate {
    value: Resource,
    read: Resource,
    pub ticket: Arc<Ticket>,
}

impl Passes {
    pub fn predicate(
        &self,
        device: &ID3D12Device,
        list: &List,
        arguments: &Resource,
        offset: u64,
    ) -> Result<Arc<Predicate>> {
        // SAFETY: the recorder owns a reference to this argument buffer.
        let desc = unsafe { arguments.GetDesc() };
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER
            || offset & 3 != 0
            || offset.checked_add(12).is_none_or(|end| end > desc.Width)
            || desc
                .Flags
                .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        {
            return Err("The indirect reflection argument range is invalid.");
        }
        let value = sheet::buffer(device, 8, D3D12_HEAP_TYPE_DEFAULT)
            .map_err(|_| "No GPU reflection predicate.")?;
        let read = sheet::buffer(device, 8, D3D12_HEAP_TYPE_READBACK)
            .map_err(|_| "No reflection predicate readback.")?;
        transition(
            list,
            &value,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        let ask = [1u32, 3, 0, 0];
        // SAFETY: four root words, one DISPATCH record at the checked byte
        // offset, and two writable dwords. has_count is zero, as on the title.
        unsafe {
            let source = arguments.GetGPUVirtualAddress() + offset;
            list.SetComputeRootSignature(&self.indirect.root);
            list.SetPipelineState(&self.indirect.state);
            list.SetComputeRoot32BitConstants(0, 4, ask.as_ptr().cast(), 0);
            list.SetComputeRootShaderResourceView(1, source);
            list.SetComputeRootShaderResourceView(2, source);
            list.SetComputeRootUnorderedAccessView(3, value.GetGPUVirtualAddress());
            list.Dispatch(1, 1, 1);
        }
        transition(
            list,
            &value,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        // SAFETY: two private buffers of eight bytes, retained through this list's fence.
        unsafe { list.CopyBufferRegion(&read, 0, &value, 0, 8) };
        transition(
            list,
            &value,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_PREDICATION,
        );
        Ok(Arc::new(Predicate {
            value,
            read,
            ticket: Arc::default(),
        }))
    }
}

impl Predicate {
    pub fn when_nonempty<T>(&self, list: &List, run: impl FnOnce() -> T) -> T {
        struct Restore<'a>(&'a List);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                // SAFETY: the list is open and borrowed for this call alone.
                unsafe {
                    self.0
                        .SetPredication(None::<&Resource>, 0, D3D12_PREDICATION_OP_EQUAL_ZERO)
                };
            }
        }
        // SAFETY: the shader wrote a full eight-byte predicate and the
        // recorder holds its buffer until the GPU completes the list.
        unsafe { list.SetPredication(&self.value, 0, D3D12_PREDICATION_OP_EQUAL_ZERO) };
        let _guard = Restore(list);
        run()
    }

    pub fn nonempty(&self) -> bool {
        let mut data = std::ptr::null_mut();
        let read = D3D12_RANGE { Begin: 0, End: 8 };
        // SAFETY: the owner calls this after the fence, never from recording.
        unsafe {
            if self.read.Map(0, Some(&read), Some(&mut data)).is_err() {
                return false;
            }
            let positive = !data.is_null() && data.cast::<u64>().read_unaligned() == 1;
            self.read.Unmap(0, Some(&D3D12_RANGE::default()));
            positive
        }
    }
}
