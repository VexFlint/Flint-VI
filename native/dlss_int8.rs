// VODKA Continued, 2026-12-28. Check standalone generation choices against the installed SDK.
// SPDX-License-Identifier: GPL-3.0-or-later
// Mode names from ciborg900's Native Streamline support (68fca4cd, c399870b).
// https://git.gtahub.st/ClemEsBot1/vodka-continued/pulls/448
/// The package's modes of upscaling and ray reconstruction for `LARP_DLSS_INT8`; `None` for off.
pub(crate) fn dlss_int8_modes(value: &str) -> Result<Option<(&'static str, &'static str)>, ()> {
    let modes = match value.trim().to_ascii_lowercase().as_str() {
        "off" => return Ok(None),
        "auto-precision" | "auto-int8" => ("Auto-INT8", "Mixed"),
        "auto-performance" | "auto-perf" => ("Auto-PERF", "Performance"),
        "m-int8" | "preset-m-precision" => ("M-INT8", "Mixed"),
        "m-perf" | "preset-m-performance" => ("M-PERF", "Performance"),
        "l-int8" | "preset-l-precision" => ("L-INT8", "Mixed"),
        "l-perf" | "preset-l-performance" => ("L-PERF", "Performance"),
        _ => return Err(()),
    };
    Ok(Some(modes))
}
