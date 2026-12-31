// VODKA Continued, 2026-12-27. Follow the desktop RX 6000 startup restriction
// (ClemEsBot1, main 0d4c0d1e) and RX family detection (skuzadev, 164d9fa0).
// Device feature queries can succeed on these cards despite startup crashes.
pub(super) fn native_startup_limit(vendor: u32, description: &[u16]) -> Option<&'static str> {
    if vendor != 0x1002 {
        return None;
    }
    let name = String::from_utf16_lossy(description.split(|&c| c == 0).next()?);
    let lower = name.to_ascii_lowercase();
    let (_, suffix) = lower.split_once("rx")?;
    let model = suffix.trim_start().as_bytes();
    (model.starts_with(b"6") && model.iter().take_while(|b| b.is_ascii_digit()).count() == 4)
        .then_some("Native cannot start on Radeon RX 6000 cards yet. Use the Legacy renderer.")
}

#[test]
fn native_startup_limit_matches_the_desktop_rx_family() {
    let blocked = |vendor, name: &str| native_startup_limit(vendor, &name.encode_utf16().collect::<Vec<_>>()).is_some();
    for name in ["AMD Radeon RX 6700 XT", "rx6600M", "RX  6950XT\0ignored"] {
        assert!(blocked(0x1002, name));
        assert!(!blocked(0x10de, name));
    }
    for name in ["", "RX", "RX 600", "RX 60000", "Radeon Pro W6800", "Radeon Graphics\0RX 6800", "RX 7900XTX", "RX 9070 XT"] {
        assert!(!blocked(0x1002, name));
    }
}

/// What this renderer cannot do without, as far as a device says it can.
#[derive(Clone, Copy, Debug, Default)]
struct Can {
    /// Shader models, 0x66 and so on; the tiers of the rest.
    model: i32,
    binding: i32,
    tiles: i32,
    mesh: i32,
    rays: i32,
    barriers: bool,
}

/// What the device says about one group of what it can; noughts if it does not know the group.
///
/// # Safety
/// `T` is the structure for `group`.
unsafe fn asked<T: Default>(device: &ID3D12Device, group: D3D12_FEATURE) -> T {
    let mut said = T::default();
    // SAFETY: the caller's: a structure of the size the query writes.
    let known = unsafe { device.CheckFeatureSupport(group, (&raw mut said).cast(), size_of::<T>() as u32) }.is_ok();
    if known { said } else { T::default() }
}

impl Can {
    fn of(device: &ID3D12Device) -> Can {
        // (This one says how much of what it is asked for there is.)
        let mut model = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL_6_6 };
        // SAFETY: plain queries, each with the structure it is for.
        unsafe {
            let known = device.CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut model).cast(), size_of_val(&model) as u32).is_ok();
            let plain: D3D12_FEATURE_DATA_D3D12_OPTIONS = asked(device, D3D12_FEATURE_D3D12_OPTIONS);
            Can {
                model: if known { model.HighestShaderModel.0 } else { 0 },
                binding: plain.ResourceBindingTier.0,
                tiles: plain.TiledResourcesTier.0,
                mesh: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>(device, D3D12_FEATURE_D3D12_OPTIONS7).MeshShaderTier.0,
                rays: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>(device, D3D12_FEATURE_D3D12_OPTIONS5).RaytracingTier.0,
                barriers: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>(device, D3D12_FEATURE_D3D12_OPTIONS12).EnhancedBarriersSupported.as_bool(),
            }
        }
    }

    fn lacks(&self) -> Vec<&'static str> {
        [
            (self.model >= D3D_SHADER_MODEL_6_6.0, "programs of shader model 6.6"),
            (self.binding >= D3D12_RESOURCE_BINDING_TIER_3.0, "room for a million views at once (resource binding tier 3)"),
            (self.tiles >= D3D12_TILED_RESOURCES_TIER_2.0, "memory filled in piece by piece (tiled resources tier 2)"),
            (self.mesh >= D3D12_MESH_SHADER_TIER_1.0, "mesh shaders"),
            (self.rays >= D3D12_RAYTRACING_TIER_1_1.0, "ray tracing out of ordinary programs (DXR 1.1)"),
            (self.barriers, "enhanced barriers"),
        ]
        .into_iter()
        .filter(|(can, _)| !can)
        .map(|(_, what)| what)
        .collect()
    }
}
