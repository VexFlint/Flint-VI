# Third-party notices

Flint-VI's own code is licensed under the GNU GPL v3 (see `LICENSE`). Flint-VI also
uses software from other publishers. This file says what is in the release zip, where
it comes from, under which licence, and what you agree to when you use it.

The licence texts are in the `licenses\` folder of the zip, and beside each binary
(`bin\fsr\`, `bin\xess\`, `bin\sdl3-license.txt`).

> **Not legal advice.** This file is the maintainer's reading of the publishers' texts.
> The texts themselves are what binds you and us.

Flint-VI is **not sponsored, endorsed or approved by** NVIDIA, Microsoft, AMD, Intel or
the SDL project. All product and company names are trademarks of their owners and
appear here only to say what a file is.

## 1. Binaries in the Windows zip (redistributed unmodified)

Each file is downloaded by the release build from the publisher's own release, checked
against a pinned SHA-256 (and its Authenticode signature, when it has one), and copied
into the zip without change.

| Component | Version | Origin | Licence | Files in the zip |
|---|---|---|---|---|
| AMD FidelityFX SDK (FSR 4 upscaler, frame generation) | 2.4.0 (commit `7539ae8b6568`) | https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK | AMD licence (binary-only redistribution; the three DLLs are also on the MIT list of that same file); `licenses\AMD-FidelityFX-LICENSE.md` | `bin\fsr\amd_fidelityfx_loader_dx12.dll`, `…upscaler_dx12.dll`, `…framegeneration_dx12.dll`, `bin\fsr\LICENSE.md` |
| Intel XeSS SDK (XeSS 3 upscaler, frame generation, low latency) | 3.0.2 | https://github.com/intel/xess/releases/tag/v3.0.2 | Intel Simplified Software License (Oct 2022); `licenses\Intel-XeSS-LICENSE.txt`, `licenses\Intel-XeSS-third-party-programs.txt` | `bin\xess\libxess.dll`, `libxess_fg.dll`, `libxell.dll`, `bin\xess\LICENSE.txt` |
| SDL3 | 3.4.20 | https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20 | zlib licence; `licenses\SDL3-zlib-LICENSE.txt` | `bin\SDL3.dll`, `bin\sdl3-license.txt` |

SHA-256 of the shipped files:

| File | SHA-256 |
|---|---|
| `amd_fidelityfx_loader_dx12.dll` | `e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb` |
| `amd_fidelityfx_upscaler_dx12.dll` | `aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace` |
| `amd_fidelityfx_framegeneration_dx12.dll` | `e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6` |
| `libxess.dll` | `251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7` |
| `libxess_fg.dll` | `ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27` |
| `libxell.dll` | `d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7` |
| `SDL3.dll` | `66844f10251cc1c10619ed5d8e4e3224f564900ee6d69ba87d63de782addae40` |

## 2. Code built into `flint-vi.exe`

| Component | Licence text |
|---|---|
| Outfit font (The Outfit Project Authors) | `licenses\Outfit-OFL.txt` (SIL OFL 1.1) |
| D3D12 Memory Allocator (AMD) | `licenses\D3D12MA-LICENSE.txt`, `licenses\D3D12MA-NOTICES.txt` (MIT) |
| NVIDIA Image Scaling shader (NVIDIA) | `licenses\NIS-LICENSE.txt` (MIT) |
| VI-Ultrawide (outcome) | `licenses\VI-Ultrawide-CREDITS.txt` |
| libdeflate (Eric Biggers, Google) | `licenses\libdeflate-COPYING.txt` (MIT) |
| Opus (Xiph.Org and contributors) | `licenses\opus-COPYING.txt` (BSD) |

The native renderer in `bin\native\` comes from Hustler by CoinTosser and contributors, by way of
Vodka Continued (GPL-3.0-or-later). Its credits, changes and the licences of what is built into it are
beside it: `NOTICE.md`, `CREDITS.md`, `THIRD-PARTY-LICENSES.txt` and `licenses\`.

The licences of the Rust crates the executable is built from are **not** listed here
yet. `Cargo.lock` names every one of them.

## 3. NOT in the zip: you download these from their publishers

These runtimes are never copied into our zip, because their licences ask for things we
cannot promise (see `docs\development\runtime-licence-review.md`). Flint-Launcher
(System → Runtimes) lists them and downloads one only when you ask for it.
The download goes straight from the publisher to your PC, checked against a pinned SHA-256.
Nothing downloaded is ever run. **By downloading and using them you accept the publisher's
own licence, which is saved beside the files.**

| Component | Version | Origin | Licence |
|---|---|---|---|
| NVIDIA DLSS (`nvngx_dlss.dll`, `nvngx_dlssd.dll`) | 310.9.16 | https://github.com/NVIDIA/DLSS | NVIDIA RTX SDKs LICENSE + RTX Supplement (`LICENSE.txt` in `bin\dlss\`) |
| NVIDIA Streamline (`sl.*.dll`, `nvngx_dlssg.dll`) | 2.14.16 | https://github.com/NVIDIA-RTX/Streamline | MIT for Streamline itself; NVIDIA RTX SDKs LICENSE for `nvngx_dlssg.dll`; NVIDIA Reflex SDK licence (files in `bin\streamline\`) |
| Microsoft DirectX 12 Agility SDK (`D3D12Core.dll`) | 1.620.2 | https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2 | Microsoft DirectX software licence terms (`LICENSE.txt` in `bin\D3D12\`) |
| Microsoft Visual C++ Redistributable 2015-2022 x64 | current | https://aka.ms/vs/17/release/vc_redist.x64.exe | Microsoft's own installer terms; you install it yourself |
| DLSS INT8 accelerator, MFG Unlocker, Reflex 2 Frame Warp, DLSS Neural Rendering | see `scripts\get-runtimes.ps1` | community and NVIDIA releases named there | each publisher's own terms |

## 4. Terms that apply to you for the third-party binaries in section 1

This section covers **only** the third-party binaries listed in section 1. It does not
change the GPL-3.0 terms of Flint-VI's own code, and the GPL does not apply to those
binaries: they stay under their publishers' licences, which are in `licenses\`.

By using the Windows zip you agree that, for those binaries:

1. You use them only under their publisher's licence text in `licenses\`. Those texts
   control, and these terms are meant to be at least as protective of the publishers as
   they are.
2. You will not reverse engineer, decompile or disassemble them, modify them, remove their
   copyright or licence notices, or try to bypass any technical limit in them.
3. You will not redistribute them on their own, or sell, rent or sublicense them. You may
   hand on the whole Flint-VI zip unchanged, with this file and `licenses\`.
4. You will not say or suggest that NVIDIA, Microsoft, AMD, Intel or the SDL project
   sponsors, endorses or supports Flint-VI, or use their names or logos for that.
5. The binaries are provided "as is", with no warranty from the publishers or from us,
   and the publishers are not liable to you for damages from their use, as their licences say.
6. If you hand on a copy to someone else, you pass these terms on to them.
7. The maintainer commits to protect the privacy, security and legal rights of the people
   who use these binaries through Flint-VI. If you find something that does not, report it
   as described below.

**Notice of non-compliance.** If you know or suspect that anyone is using or distributing
one of these binaries in breach of its licence or of these terms, open an issue at
https://github.com/VexFlint/Flint-VI/issues (do not attach binaries or personal data).
The maintainer will notify the publisher in writing and act on it.

## 5. What was not checked

- The licence texts were read as of 2026-12-19. Publishers can change them; the pinned
  versions above are the ones we read.
- Crate licences (section 2) and the trademark guidelines of each publisher were not
  reviewed in full.
