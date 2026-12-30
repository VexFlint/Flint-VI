// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Without super sampling we still need the dispatch that supplies depth,
//! motion and a validated camera. Use native size and zero jitter. This
//! pass also handles the small render grid rounding and format conversion.
use super::Given;
use crate::d3d::err;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub(in crate::render) struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
}

impl Pass {
    pub(in crate::render) fn new(device: &ID3D12Device) -> Result<Self, String> {
        let code = include_bytes!(concat!(env!("OUT_DIR"), "/warp_resolve.dxil"));
        // SAFETY: the shader includes its signature. The description borrows
        // the live signature and bytecode only during pipeline creation.
        unsafe {
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, code)
                .map_err(err("resolve signature"))?;
            let pipeline = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(err("resolve pipeline"))?;
            let heap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 2,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(err("resolve views"))?;
            Ok(Self {
                root,
                pipeline,
                heap,
            })
        }
    }

    pub(in crate::render) fn record(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        given: &Given,
        render: [u32; 2],
        output: [u32; 2],
    ) -> Result<(), String> {
        let typed = |t: &ID3D12Resource, size: [u32; 2]| {
            // SAFETY: live textures on the current list.
            let d = unsafe { t.GetDesc() };
            if size.contains(&0)
                || u64::from(size[0]) > d.Width
                || size[1] > d.Height
                || d.SampleDesc.Count != 1
            {
                return Err("invalid resolve extent".to_owned());
            }
            Ok(match d.Format {
                DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
                DXGI_FORMAT_R32G32B32A32_TYPELESS => DXGI_FORMAT_R32G32B32A32_FLOAT,
                DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
                DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
                format => format,
            })
        };
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: typed(given.color, render)?,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: typed(given.output, output)?,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV::default(),
            },
        };
        let sizes = [render, output];
        // SAFETY: the copies lease owns this descriptor heap until both
        // fences pass. Recorder leaves the input at home and output writable.
        unsafe {
            let mut at = self.heap.GetCPUDescriptorHandleForHeapStart();
            device.CreateShaderResourceView(given.color, Some(&srv), at);
            at.ptr += device
                .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
                as usize;
            device.CreateUnorderedAccessView(given.output, None, Some(&uav), at);
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, 4, sizes.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, self.heap.GetGPUDescriptorHandleForHeapStart());
            list.Dispatch(output[0].div_ceil(8), output[1].div_ceil(8), 1);
        }
        Ok(())
    }
}
