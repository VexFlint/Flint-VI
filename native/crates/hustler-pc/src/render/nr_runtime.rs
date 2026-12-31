// VODKA Continued, 2026-12-28. Share skuzadev's DLSS mode, adapter and exposure choices (a7faaf53, 90aeb8ff, 01a10509).
// VODKA Continued, 2026-12-28. Adapt the Normal RR preset F guard from larp-more-better b72e757d06 via skuzadev (07f9db80, fed3bf99).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Device-specific routing. File pins, map ownership and the direct ABI are
//! shared with the original renderer so both enforce the same checks.
use crate::render::{dlss, driver_profile, streamline};
use dlss::{CreateFeature, DestroyParams, EvaluateFeature, Map, Ngx, ReleaseFeature, succeeded};
use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::Graphics::Dxgi::*;

#[path = "../../../../../crates/larp-gpu/src/dlss/nr/runtime/caller.rs"]
mod caller;
#[path = "../../../../../crates/larp-gpu/src/dlss/nr/runtime/digest.rs"]
mod digest;
#[path = "../../../../../crates/larp-gpu/src/dlss/nr/runtime/direct.rs"]
mod direct;
include!("../../../../../crates/larp-gpu/src/dlss/nr/runtime/shared.rs");

const SIGNED: &str = "2BC19BC09A7B89DD44F73E2AC0108FCC586E2154BDD0830F242F4F040E28789F";

pub(in crate::render::dlss) struct Models {
    signed: Vec<LocalCopy>,
    compat: Option<Compatibility>,
    card: Card,
    direct: bool,
    driver: Option<u32>,
}

#[path = "../../../../../crates/larp-gpu/src/overlay/adapter.rs"]
mod adapter_info;

fn adapter(device: &ID3D12Device) -> Result<DXGI_ADAPTER_DESC1, &'static str> {
    // SAFETY: query the adapter selected for the live device.
    let desc = unsafe {
        CreateDXGIFactory1::<IDXGIFactory4>()
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid()))
            .and_then(|a| a.GetDesc1())
            .map_err(|_| "Cannot identify the selected GPU")?
    };
    if desc.VendorId != driver_profile::NVIDIA {
        return Err("Requires NVIDIA RTX");
    }
    Ok(desc)
}

#[cfg(test)]
pub(super) fn blackwell(device: &ID3D12Device) -> bool {
    adapter(device).is_ok_and(|desc| architecture(&String::from_utf16_lossy(&desc.Description)) == Some(Card::Blackwell))
}

/// Preset selection needs the card even if the optional models are absent.
/// Keep the driver check and Neural Rendering limited to native Windows.
pub(in crate::render::dlss) fn discover(
    device: &ID3D12Device,
    dirs: &[String],
) -> (Option<u32>, bool, Result<Models, &'static str>) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    let desc = match adapter(device) {
        Ok(desc) => desc,
        Err(why) => return (None, true, Err(why)),
    };
    let arch = adapter_info::architecture(&String::from_utf16_lossy(&desc.Description));
    let without_fp8 = adapter_info::without_fp8(arch);
    // SAFETY: inspect the already loaded ntdll without loading any new libraries.
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if ntdll.is_null() || GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some() {
            return (None, without_fp8, Err("Requires native Windows"));
        }
    }
    let driver = driver_profile::version();
    (driver, without_fp8, models(&desc, driver, dirs))
}

fn models(desc: &DXGI_ADAPTER_DESC1, driver: Option<u32>, dirs: &[String]) -> Result<Models, &'static str> {
    let card = architecture(&String::from_utf16_lossy(&desc.Description)).ok_or("Requires RTX 20 through 50")?;
    if driver.is_some_and(|v| v < MIN_DRIVER) {
        return Err(UPDATE);
    }
    let exe = std::env::current_exe().map_err(|_| NOT_LOCAL)?;
    let program = exe.parent().ok_or(NOT_LOCAL)?;
    let sl = streamline::folder();
    let mut signed = Vec::new();
    for dir in std::iter::once(program)
        .chain(dirs.iter().map(Path::new))
        .chain([sl.as_path()])
    {
        if let Some(copy) = local_copy(dir)? {
            let path = dir.join(RUNTIME);
            if digest::sha256(&copy.model).as_deref() != Some(SIGNED) {
                streamline::verify_signed_by(&path, SIGNER).map_err(|_| INVALID)?;
            }
            copy.recheck(&path)?;
            signed.push(copy);
        }
    }
    let mut compat = None;
    if card != Card::Blackwell && driver.is_some() {
        for root in dirs.iter().filter_map(|dir| Path::new(dir).parent()) {
            match compatibility(root) {
                Ok(copy) => {
                    compat = Some(copy);
                    break;
                }
                Err(MISSING) => (),
                Err(why) if signed.is_empty() => return Err(why),
                Err(_) => break,
            }
        }
    }
    if signed.is_empty() && compat.is_none() {
        return Err(MISSING);
    }
    Ok(Models {
        signed,
        compat,
        card,
        driver,
        direct: false,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Route {
    Ngx,
    OpenNr,
}

fn route(card: Card, driver: Option<u32>, signed: bool, compat: bool, probe: Capabilities) -> Result<Route, &'static str> {
    if driver.is_some_and(|v| v < MIN_DRIVER) || probe.needs_update() {
        return Err(UPDATE);
    }
    // Only the signed model goes through the core. An older core can omit
    // all three keys on Blackwell. In that case require a known driver.
    if signed && (probe.available == Some(1) || (card == Card::Blackwell && driver.is_some() && probe.silent())) {
        if probe.init_result.is_some_and(|v| !succeeded(v)) {
            return Err("Feature 18 initialization failed");
        }
        return Ok(Route::Ngx);
    }
    if compat && driver.is_some() && card != Card::Blackwell {
        return Ok(Route::OpenNr);
    }
    Err("NGX did not offer DLSS NR")
}

fn conflicts(card: Card, generated: u32) -> bool {
    match card {
        Card::Legacy => generated != 0,
        Card::Ada => generated > 1,
        Card::Blackwell => false,
    }
}

impl Models {
    pub(in crate::render::dlss) fn select(mut self, map: &Map) -> Result<Self, &'static str> {
        let probe = Capabilities::read(map);
        self.direct = self.route(probe)? == Route::OpenNr;
        tracing::info!(?probe, driver = ?self.driver, direct = self.direct, "DLSS NR capability probe");
        Ok(self)
    }

    fn route(&self, probe: Capabilities) -> Result<Route, &'static str> {
        route(self.card, self.driver, !self.signed.is_empty(), self.compat.is_some(), probe)
    }

    // The present changes FG after NR runs. Cover both sides of the switch.
    pub(super) fn blocked(&self) -> bool {
        self.direct && streamline::helper_loaded() && conflicts(self.card, streamline::count().max(streamline::generating()))
    }
}

impl Backend {
    pub(super) fn open(device: &ID3D12Device) -> Result<Self, String> {
        let ngx = dlss::ngx().ok_or(NO_NGX)?;
        let models = ngx.nr.as_ref().map_err(|e| *e)?;
        let caps = Parameters::new(ngx)?;
        let probe = caps.probe();
        #[cfg(test)]
        eprintln!("DLSS NR: {:?}, driver {:?}, {probe:?}", models.card, models.driver);
        if models.route(probe)? == Route::Ngx {
            return Ok(Self::SignedNgx(Calls {
                create: ngx.create,
                evaluate: ngx.evaluate,
                release: ngx.release,
            }));
        }
        if !models.direct || models.blocked() {
            return Err("openNR unavailable with current frame generation settings".into());
        }
        let compat = models.compat.as_ref().ok_or(MISSING)?;
        let (calls, session) = direct::Session::open(compat, device, caps)?;
        Ok(Self::Direct(calls, session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_backends_on_eligible_hardware() {
        let silent = Capabilities::default();
        let offered = Capabilities {
            available: Some(1),
            ..silent
        };
        let old = Some(MIN_DRIVER - 1);
        let new = Some(MIN_DRIVER);
        for card in [Card::Legacy, Card::Ada, Card::Blackwell] {
            assert_eq!(route(card, new, true, true, offered), Ok(Route::Ngx));
            assert_eq!(route(card, old, true, true, offered), Err(UPDATE));
            assert!(route(card, None, false, true, silent).is_err());
            assert!(route(card, new, false, false, offered).is_err());
            let update = Capabilities {
                needs_driver: Some(1),
                ..offered
            };
            assert_eq!(route(card, new, true, true, update), Err(UPDATE));
        }
        assert_eq!(route(Card::Blackwell, new, true, false, silent), Ok(Route::Ngx));
        assert!(route(Card::Blackwell, new, false, true, silent).is_err());
        assert!(route(Card::Blackwell, None, true, false, silent).is_err());
        for card in [Card::Legacy, Card::Ada] {
            assert_eq!(route(card, new, false, true, silent), Ok(Route::OpenNr));
            assert!(!conflicts(card, 0));
            assert!(conflicts(card, 2));
        }
        assert!(conflicts(Card::Legacy, 1));
        assert!(!conflicts(Card::Ada, 1));
    }
}
