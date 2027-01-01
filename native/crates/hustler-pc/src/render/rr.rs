// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Native G-buffer capture and DLSS Ray Reconstruction guide conversion.
//! The graphics queue executes conversion and evaluation together in one aside list.
use std::mem::ManuallyDrop;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::layouts::{self, Bound};
use super::recorder::Renderer;
use super::textures::{Tex, Textures};
use crate::d3d::err;

pub(crate) mod amd;
pub(in crate::render) mod raw;

const BUILT_IN: &str = "pass:29/28/28/28/34/28,albedo:0,specular:2f0sq,normals:1oct24,roughness:1gloss";
const MAX_FRESH_FRAMES: u64 = 4;
const MAX_SIZES: usize = 8;
pub(super) const DESCRIPTORS: u32 = 9;

struct Mapping {
    formats: Vec<u32>,
    slots: [usize; 4],
    // Specular decode, oct24, roughness channel, gloss.
    decode: [u32; 4],
}

impl Mapping {
    fn parse(text: &str) -> Option<Self> {
        let mut pass = None;
        let mut fields = [None; 4];
        let lower = text.to_ascii_lowercase();
        for item in lower.split(',') {
            let (name, value) = item.split_once(':')?;
            let value = value.trim();
            if name.trim() == "pass" {
                if pass.is_some() {
                    return None;
                }
                pass = Some(value.split('/').map(|s| s.trim().parse().ok()).collect::<Option<Vec<u32>>>()?);
                continue;
            }
            let index = ["albedo", "specular", "normals", "roughness"].iter().position(|&s| s == name.trim())?;
            let digits = value.bytes().take_while(u8::is_ascii_digit).count();
            let slot = value[..digits].parse::<usize>().ok()?;
            if fields[index].replace((slot, value[digits..].trim())).is_some() {
                return None;
            }
        }
        let formats = pass?;
        let [Some((a, "")), Some((s, spec)), Some((n, normal)), Some((r, rough))] = fields else { return None };
        let slots = [a, s, n, r];
        if formats.len() > 8 || formats.contains(&0) || slots.iter().any(|&i| i >= formats.len()) {
            return None;
        }
        let spec = match spec {
            "" => 0,
            "f0" => 1,
            "f0sq" => 2,
            _ => return None,
        };
        let oct = match normal {
            "" => 0,
            "oct24" => 1,
            _ => return None,
        };
        let (channel, gloss) = match rough {
            "a" if r == n && oct == 0 => (3, 0),
            "" | "gloss" if r != n || oct == 1 => (0, u32::from(rough == "gloss")),
            _ => return None,
        };
        Some(Self { formats, slots, decode: [spec, oct, channel, gloss] })
    }
}

fn mapping() -> Option<&'static Mapping> {
    static MAP: OnceLock<Option<Mapping>> = OnceLock::new();
    MAP.get_or_init(|| {
        let raw = std::env::var("LARP_RR_GBUFFER").unwrap_or_default();
        let map = Mapping::parse(if raw.trim().is_empty() { BUILT_IN } else { &raw });
        if map.is_none() {
            tracing::warn!("DLSS RR: invalid LARP_RR_GBUFFER, using SR");
        }
        map
    })
    .as_ref()
}

struct Capture {
    frame: u64,
    size: [u32; 2],
    targets: [(usize, Weak<Tex>); 4],
}

#[derive(Default)]
struct Cache {
    entries: Vec<Capture>,
    first_frame: u64,
}

impl Cache {
    fn record(&mut self, entry: Capture) {
        if entry.frame < self.first_frame {
            return;
        }
        if let Some(old) = self.entries.iter_mut().find(|e| e.size == entry.size) {
            if entry.frame >= old.frame {
                *old = entry;
            }
            return;
        }
        if self.entries.len() == MAX_SIZES {
            let (i, oldest) = self.entries.iter().enumerate().min_by_key(|(_, e)| e.frame).unwrap();
            if oldest.frame > entry.frame {
                return;
            }
            self.entries.swap_remove(i);
        }
        self.entries.push(entry);
    }

    fn cut(&mut self, frame: u64) {
        // A dispatch reset follows the new scene's bindings. Keep those but no earlier scene.
        self.first_frame = self.first_frame.max(frame);
        self.entries.retain(|e| e.frame >= frame);
    }

    fn latest(&self, size: [u32; 2], now: u64) -> Option<&Capture> {
        self.entries.iter().find(|e| e.size == size && now.checked_sub(e.frame).is_some_and(|age| age <= MAX_FRESH_FRAMES))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub size: [u32; 2],
    pub output: [u32; 2],
    pub reset: bool,
    pub jitter: [f32; 2],
}

pub(super) struct Sources {
    pub textures: [Arc<Tex>; 4],
    views: [[u32; 10]; 5],
    constants: [u32; 6],
}

fn flat(tex: &Tex) -> bool {
    tex.title.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D.0 as u32
        && tex.title.samples == 1
        && tex.title.slices() == 1
        && tex.flags & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 as u32 == 0
}

fn srv(tex: &Tex, format: u32) -> Option<[u32; 10]> {
    // Reject integer views, which cannot be read by Texture2D<float4>.
    if !matches!(format, 2 | 10 | 11 | 16 | 24 | 26 | 28 | 29 | 34 | 35 | 41 | 54 | 56 | 61 | 67 | 87 | 91) {
        return None;
    }
    let words = [format, 4, D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, 0, 0, 1, 0, 0, 0, 0];
    tex.view(Some(&words), false).map(|v| v.0)
}

#[derive(Default)]
pub(super) struct State {
    pub amd: amd::State,
    pub raw: raw::State,
    captures: Mutex<Cache>,
    pipeline: OnceLock<Result<Pipeline, String>>,
    outputs: Mutex<Outputs>,
}

impl State {
    pub fn capture(&self, frame: u64, targets: &[(usize, u32)], bound: &[Bound]) {
        let Some(map) = mapping() else { return };
        if targets.len() != map.formats.len() || targets.iter().map(|t| t.1).ne(map.formats.iter().copied()) {
            return;
        }
        let first = bound[0].tex.title;
        if first.width < 640
            || first.height < 360
            || bound[..targets.len()]
                .iter()
                .any(|b| !flat(&b.tex) || b.range.mips[0] != 0 || b.tex.title.width != first.width || b.tex.title.height != first.height)
        {
            return;
        }
        let size = [first.width as u32, first.height];
        let targets = map.slots.map(|i| (targets[i].0, Arc::downgrade(&bound[i].tex)));
        self.captures.lock().unwrap_or_else(PoisonError::into_inner).record(Capture { frame, size, targets });
    }

    /// The specular mask and the normals with gloss of the picture being drawn, with views of them, in the encoding the title has of its own.
    pub fn materials(&self, textures: &Textures, size: [u32; 2], frame: u64) -> Option<[(Arc<Tex>, [u32; 10]); 2]> {
        let map = mapping().filter(|m| m.decode == [2, 1, 0, 1] && m.slots[2] == m.slots[3])?;
        let cache = self.captures.lock().unwrap_or_else(PoisonError::into_inner);
        let capture = cache.latest(size, frame)?;
        let find = |i: usize| {
            let (object, weak) = &capture.targets[i];
            let tex = weak.upgrade()?;
            let view = srv(&tex, map.formats[map.slots[i]])?;
            // (Given back, and another at its address.)
            Arc::ptr_eq(&textures.get(*object)?, &tex).then_some((tex, view))
        };
        Some([find(1)?, find(2)?])
    }

    pub fn sources(&self, textures: &Textures, Request { size, reset, .. }: Request, frame: u64, color: &Tex, output: &Tex) -> Option<Sources> {
        let map = mapping()?;
        if !flat(color) || color.title.width < u64::from(size[0]) || color.title.height < size[1] {
            return None;
        }
        let targets = {
            let mut cache = self.captures.lock().unwrap_or_else(PoisonError::into_inner);
            if reset {
                cache.cut(frame);
            }
            let capture = cache.latest(size, frame)?;
            if crate::settings::raw_running() && capture.frame != frame {
                return None;
            }
            capture.targets.clone()
        };
        let mut views = [[0; 10]; 5];
        let mut resolve = |i: usize| {
            let (object, weak) = &targets[i];
            let tex = weak.upgrade()?;
            // Retired textures can still be alive for older lists, even at a recycled object address.
            if !Arc::ptr_eq(&textures.get(*object)?, &tex) || tex.id == output.id {
                return None;
            }
            let mut format = map.formats[map.slots[i]];
            if i == 0 && tex.format == 27 {
                format = 29;
            }
            views[i] = srv(&tex, format)?;
            Some(tex)
        };
        let textures = [resolve(0)?, resolve(1)?, resolve(2)?, resolve(3)?];
        let color_format = match color.title.format {
            1 => 2,
            9 => 10,
            27 => 28,
            f => f,
        };
        views[4] = srv(color, color_format)?;
        let [spec, oct, channel, gloss] = map.decode;
        Some(Sources { textures, views, constants: [size[0], size[1], spec, oct, channel, gloss] })
    }

    pub fn convert(
        &self,
        r: &Renderer,
        list: &ID3D12GraphicsCommandList7,
        first: u32,
        sources: &Sources,
        color: &Tex,
    ) -> Result<Arc<Guides>, String> {
        let pipeline = self.pipeline.get_or_init(|| Pipeline::new(&r.device)).as_ref().map_err(Clone::clone)?;
        let [w, h, ..] = sources.constants;
        let guides = self.outputs.lock().unwrap_or_else(PoisonError::into_inner).get(&r.device, [w, h])?;
        let inputs = sources.textures.iter().map(Arc::as_ref).chain([color]);
        for (i, (tex, view)) in inputs.zip(&sources.views).enumerate() {
            r.views.texture(first + i as u32, &tex.resource, Some(view), false);
        }
        for (i, out) in guides.resources.iter().enumerate() {
            r.views.texture(first + 5 + i as u32, out, None, true);
        }
        let resources = guides.resources.each_ref();
        layouts::writable(list, &resources, true);
        // SAFETY: the recorder bound the renderer's heap. These nine consecutive ring slots
        // belong to this list, with the types and ordering of the shader's embedded signature.
        unsafe {
            list.SetComputeRootSignature(&pipeline.root);
            list.SetPipelineState(&pipeline.state);
            list.SetComputeRootDescriptorTable(0, r.views.card(first));
            list.SetComputeRoot32BitConstants(1, 6, sources.constants.as_ptr().cast(), 0);
            list.Dispatch(w.div_ceil(8), h.div_ceil(8), 1);
        }
        layouts::writable(list, &resources, false);
        Ok(guides)
    }

    pub fn frame(&self, r: &Renderer) {
        self.raw.advance(r.ends.all());
        self.amd.frame(r.ends.all());
        let mut outputs = self.outputs.lock().unwrap_or_else(PoisonError::into_inner);
        if !super::dlss::rr_on() {
            outputs.retire();
            if !amd::wanted() {
                self.captures.lock().unwrap_or_else(PoisonError::into_inner).entries.clear();
            }
        }
        outputs.old.retain(|(when, _)| !r.lists.through(*when));
    }
}

struct Pipeline {
    root: ID3D12RootSignature,
    state: ID3D12PipelineState,
}

impl Pipeline {
    fn new(device: &ID3D12Device) -> Result<Self, String> {
        Self::from_code(device, include_bytes!(concat!(env!("OUT_DIR"), "/rr_guides.dxil")))
    }

    fn from_code(device: &ID3D12Device, code: &[u8]) -> Result<Self, String> {
        // SAFETY: DXC embeds the signature in this compute shader.
        let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, code) }.map_err(err("RR root signature"))?;
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        // SAFETY: the description is live for the call, then we release its one extra reference.
        let state = unsafe { device.CreateComputePipelineState(&desc) };
        unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
        Ok(Self { root, state: state.map_err(err("RR guide pipeline"))? })
    }
}

pub(super) struct Guides {
    size: [u32; 2],
    pub raw: Option<raw::Guide>,
    // Diffuse, integrated specular, normal with roughness, sanitized scene color.
    pub resources: [ID3D12Resource; 4],
}

#[derive(Default)]
struct Outputs {
    current: Option<Arc<Guides>>,
    old: Vec<(Instant, Arc<Guides>)>,
}

impl Outputs {
    fn retire(&mut self) {
        if let Some(old) = self.current.take() {
            self.old.push((Instant::now(), old));
        }
    }

    fn get(&mut self, device: &ID3D12Device, size: [u32; 2]) -> Result<Arc<Guides>, String> {
        if let Some(current) = &self.current
            && current.size == size
        {
            return Ok(current.clone());
        }
        self.retire();
        let make = || {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: size[0].into(),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let mut texture = None;
            // SAFETY: the descriptors live for the call and the resource starts at home.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut texture) }
                .map_err(err("RR guide texture"))?;
            texture.ok_or_else(|| "missing RR guide texture".to_owned())
        };
        let guides = Arc::new(Guides { size, raw: None, resources: [make()?, make()?, make()?, make()?] });
        self.current = Some(guides.clone());
        Ok(guides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_layout_validates_formats_slots_and_encodings() {
        let m = Mapping::parse(BUILT_IN).unwrap();
        assert_eq!(m.formats, [29, 28, 28, 28, 34, 28]);
        assert_eq!(m.slots, [0, 2, 1, 1]);
        assert_eq!(m.decode, [2, 1, 0, 1]);
        let other = Mapping::parse("pass:28/29/10, albedo:1, specular:0f0, normals:2, roughness:2a").unwrap();
        assert_eq!(other.slots, [1, 0, 2, 2]);
        assert_eq!(other.decode, [1, 0, 3, 0]);
        for bad in
            ["", "albedo:0", "pass:1/2,albedo:0,specular:1,normals:2,roughness:2a", "pass:0/28,albedo:0,specular:1,normals:1oct24,roughness:1gloss"]
        {
            assert!(Mapping::parse(bad).is_none(), "{bad}");
        }
        for bad in ["1a", "1unknown", "9", "1gloss,albedo:1"] {
            assert!(Mapping::parse(&BUILT_IN.replace("1gloss", bad)).is_none());
        }
    }

    fn capture(width: u32, frame: u64) -> Capture {
        Capture { frame, size: [width, 720], targets: std::array::from_fn(|_| (0, Weak::new())) }
    }

    #[test]
    fn captures_are_size_specific_ordered_and_bounded() {
        let mut cache = Cache::default();
        cache.record(capture(1280, 8));
        cache.record(capture(1920, 9));
        cache.record(capture(1280, 7));
        assert!(cache.latest([1280, 720], 7).is_none());
        assert_eq!(cache.latest([1280, 720], 12).unwrap().frame, 8);
        assert!(cache.latest([1280, 720], 13).is_none());
        assert!(cache.latest([1280, 721], 9).is_none());
        assert_eq!(cache.latest([1920, 720], 13).unwrap().frame, 9);
        cache.cut(9);
        cache.record(capture(1280, 8));
        assert!(cache.latest([1280, 720], 9).is_none());
        assert!(cache.latest([1920, 720], 9).is_some());
        for i in 0..MAX_SIZES {
            cache.record(capture(640 + i as u32, 10));
        }
        assert_eq!(cache.entries.len(), MAX_SIZES);
        assert!(cache.latest([1920, 720], 10).is_none());
    }

    #[test]
    fn a_late_recording_thread_cannot_replace_a_newer_frame() {
        let state = State::default();
        std::thread::scope(|scope| {
            for frame in 0..8 {
                let state = &state;
                scope.spawn(move || state.captures.lock().unwrap().record(capture(1280, frame)));
            }
        });
        assert_eq!(state.captures.lock().unwrap().latest([1280, 720], 8).unwrap().frame, 7);
    }
}
