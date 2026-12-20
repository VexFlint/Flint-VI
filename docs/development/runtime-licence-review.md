# Runtime licence review (2026-12-19)

Which third-party runtime may travel inside the Windows zip, which condition of its
licence decides that, and whether we meet it. Written from the licence texts saved
beside the pinned downloads (SHA-256 in `THIRD-PARTY-NOTICES.md`, `scripts/get-runtimes.ps1`
and `.github/workflows/release.yml`). **Not legal advice.** If a condition cannot be shown
to be met, the component stays out of the zip and the player downloads it from the publisher
(`Get-Optional-Runtimes.bat`).

Legend: **Met** = shown by what the zip contains or by a file in the repository.
**Not met** = cannot be met by us today. **Vex** = a personal decision of the maintainer
that no file can make.

## Result

| Component | In the zip? | Why |
|---|---|---|
| AMD FidelityFX (FSR 4) | Yes | All conditions met |
| Intel XeSS 3.0.2 | Yes | All conditions met |
| SDL3 3.4.20 (zlib) | Yes | All conditions met |
| NVIDIA DLSS (`nvngx_dlss`, `dlssd`, `dlssg`) | **No, download** | NVIDIA Marks / attribution in the game's credits not met; NVIDIA-GPU-only scope; open-source clause unclear |
| NVIDIA Streamline 2.14.16 | **No, download** | Same licence family for `nvngx_dlssg.dll`; Reflex licence asks for UI attribution; sl.* are MIT but useless without dlssg |
| Microsoft Direct3D 12 Agility SDK 1.620.2 | **No, download** | Distributor must indemnify Microsoft (Vex decision) |
| Microsoft VC++ runtime | **No, download from Microsoft** | Same distributable-code family; licence text not available to read here |
| DLSS INT8, MFG Unlocker, Frame Warp, Neural Rendering | No (always download) | Third-party or unlicensed redistribution |

## AMD FidelityFX SDK 2.4.0 (`bin\fsr\`)

Text: `LICENSE.md` of the SDK (`licenses\AMD-FidelityFX-LICENSE.md`). It has two licences:
a binary-only redistribution licence for "all files except as noted", and an MIT licence for
a list of files. The three DLLs we ship (`signedbin\amd_fidelityfx_loader_dx12.dll`,
`upscaler_dx12.dll`, `framegeneration_dx12.dll`) are on the MIT list; we comply with the stricter text anyway.
The Ray Regeneration denoiser (`signedbin\amd_fidelityfx_denoiser_dx12.dll`) is on the same MIT list. It is not
in the release zip: the launcher, `get-runtimes.ps1` and `linux/setup.sh` download it with a pinned SHA-256.

| Condition | Met? | How |
|---|---|---|
| Redistribute in binary form only | Met | DLLs only, unmodified, pinned SHA-256 and AMD signature checked in the build |
| No reverse engineering, decompilation, disassembly | Met | `THIRD-PARTY-NOTICES.md` section 4 item 2 |
| Reproduce copyright notice, permission notice and disclaimers in the documentation or other materials | Met | `licenses\AMD-FidelityFX-LICENSE.md` and `bin\fsr\LICENSE.md` |
| (MIT) copyright and permission notice in all copies | Met | same files |

## Intel XeSS SDK 3.0.2 (`bin\xess\`)

Text: Intel Simplified Software License (October 2022), `LICENSE.txt` in the SDK.

| Condition | Met? | How |
|---|---|---|
| Redistribute the binary without modification | Met | pinned SHA-256 and Intel signature checked in the build |
| Reproduce the copyright notice and these terms in the Software and in the documentation or other materials | Met | `bin\xess\LICENSE.txt` beside the DLLs, `licenses\Intel-XeSS-LICENSE.txt`, plus Intel's `third-party-programs.txt` |
| Do not use Intel's or its suppliers' names to endorse or promote | Met | notices section 4 item 4; no Intel marks in the app |
| No reverse engineering, decompilation, disassembly, or modification, also during execution | Met | notices section 4 item 2. Not checked: whether any of our code patches XeSS memory at run time |
| Terms for end users | Not required by the text | (the licence has no pass-on clause) |

## SDL3 3.4.20 (`bin\SDL3.dll`)

Text: zlib licence, `licenses\SDL3-zlib-LICENSE.txt`.

| Condition | Met? | How |
|---|---|---|
| Do not misrepresent the origin | Met | notices name SDL and its version |
| Altered versions marked as such | Met | the DLL is unmodified (pinned SHA-256) |
| Notice may not be removed | Met | licence shipped beside the DLL and in `licenses\` |

## NVIDIA DLSS 310.9.16 (`nvngx_dlss.dll`, `nvngx_dlssd.dll`, `nvngx_dlssg.dll`)

Text: NVIDIA RTX SDKs LICENSE (v. March 14, 2024) with the RTX Supplement, `LICENSE.txt` in
NVIDIA/DLSS. The copy that Streamline ships as `nvngx_dlss.license.txt` is the same text.

| Condition | Met? | How / why not |
|---|---|---|
| 1(c) distribute only as incorporated in object code into an application | Met | unmodified DLLs inside the app package |
| 2(a) application has material additional functionality | Met | the application is a full compatibility layer |
| 2(b) "This software contains source code provided by NVIDIA Corporation." in modified source | Not applicable | no NVIDIA source is distributed |
| 2(c) distribute under terms at least as protective, and protect users' privacy, security, legal rights | Partly | notices section 4 would do it, but it is not a click-through the user accepts; the GPL-3.0 grants recipients rights the NVIDIA licence does not |
| 2(d) notify NVIDIA in writing of known or suspected non-compliance, and enforce | **Vex** | a standing promise only the maintainer can keep |
| 4(a) no reverse engineering, no removing notices | Met | notices section 4 |
| 4(b) no stand-alone distribution | Met | only inside the app package |
| 4(c) do not imply NVIDIA sponsorship | Met | notices say so |
| 4(e) the SDK must not become subject to an open-source licence (source disclosure, derivative works, "redistributable at no charge") | **Unclear** | Flint-VI is GPL-3.0 and free. The DLLs are separate files loaded at run time and stay under NVIDIA's text, but NVIDIA's wording on "redistributable at no charge" has not been checked with NVIDIA |
| Supplement 1: DLSS/NGX licensed only for use in systems with NVIDIA GPUs | Not met | our zip goes to AMD and Intel PCs too, and to Linux |
| Supplement 4: notify NVIDIA before the commercial release of an application, including a plug-in to a commercial application | **Vex** | form at https://developer.nvidia.com/sw-notification; not done |
| Supplement 7.1(b): attribute the use of DLSS and include the NVIDIA Marks on splash screens, about box (if present) and in credits | **Not met** | the app has no credits or splash with NVIDIA Marks |
| Supplement 7.2(c): use of NVIDIA Marks follows NVIDIA's guidelines, and a sample of each use goes to NVIDIA at least two weeks before for written approval (no answer in 10 business days = not approved) | **Not met** | no approval; cannot be had before a release |

Decision: out of the zip. The player downloads the files from NVIDIA/DLSS and accepts NVIDIA's licence.

## NVIDIA Streamline 2.14.16 (`bin\streamline\`)

Texts: `license.txt` (MIT, for Streamline itself), `nvngx_dlss.license.txt` (RTX SDKs LICENSE, same as above, covers `nvngx_dlssg.dll`),
`reflex.license.txt` (NVIDIA SDK licence v. December 9, 2020 with the Reflex supplement), `3rd-party-licenses.md`.

| Condition | Met? | How / why not |
|---|---|---|
| MIT: copyright and permission notice in copies of `sl.*.dll` | Would be met | `license.txt` beside them |
| Everything in the DLSS table above for `nvngx_dlssg.dll` | Not met | same reasons (Marks in credits, NVIDIA GPUs only) |
| Reflex SDK licence 1.2(ii): distributable parts only accessed by our application | Unclear | the distributable list there names the NVAPIs, `.lib`, `.h`, the Linux wrapper and samples, not `sl.reflex.dll` |
| Reflex supplement 1: licensed for use in systems with NVIDIA GPUs | Not met | same as DLSS |
| Reflex supplement 3.1: attribute the use of Reflex with an "NVIDIA Reflex" reference in the UI, following the guidelines in the Reflex SDK package | Not verified | not checked in the F10 menu |

Decision: out of the zip as a whole. Keeping only the MIT `sl.*` files would buy nothing, they do nothing without `nvngx_dlssg.dll`.

## Microsoft DirectX 12 Agility SDK 1.620.2 (`D3D12Core.dll`)

Texts: `LICENSE.txt` (Microsoft DirectX software licence terms), `LICENSE-CODE.txt` (MIT, for the
sample code in the package), `distributable files.txt` (names `D3D12Core.dll`, `d3d12SDKLayers.dll`, `d3dconfig.exe`).

| Condition | Met? | How / why not |
|---|---|---|
| File is on the distributables list | Met | `D3D12Core.dll` is named in `distributable files.txt` |
| Use solely on Windows | Met | only the Windows zip would carry it |
| Add significant primary functionality | Met | full application |
| Require distributors and end users to agree to terms that protect Microsoft at least as much | Partly | notices section 4, but "agree" means an acceptance step: only `Install-Flint-VI.bat` could ask; someone who copies the zip never sees it |
| Indemnify, defend and hold harmless Microsoft from claims related to the distribution or use of the application (except claims based solely on the unmodified code) | **Vex** | a personal legal promise by the distributor; no file can satisfy it |
| No Microsoft trademarks suggesting endorsement | Met | |
| Do not make any of the code subject to a licence that requires source disclosure | Met | the DLL stays separate under Microsoft's text |
| No reverse engineering, notices kept | Met | notices section 4 |

Decision: out of the zip until the maintainer decides to accept the indemnity.
To ship it again: add the D3D12 download block back to `release.yml` (git history, commit before this one) and the files to `Get-Optional-Runtimes.bat`'s skip list.

## Microsoft Visual C++ runtime (`msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`)

Before this change they were copied from the build machine's Visual Studio. That licence text
was never saved with the build, so none of its conditions could be shown; the usual Microsoft
"distributable code" terms carry the same indemnity and "terms at least as protective" conditions as the Agility SDK
(not verified in this review). Out of the zip. `Install-Flint-VI.bat` already checks for the runtime and opens Microsoft's
official download page when it is missing; the player installs it from Microsoft.

## What nobody checked

- The licences themselves are English legal texts read by an engineer.
- No lawyer, and no contact with NVIDIA, Microsoft, AMD, Intel or SDL.
- Whether Flint-VI's own code patches or hooks any third-party binary in memory (this would matter for the "no modification" clauses of Intel and AMD).
- The Rust crates' licences.
