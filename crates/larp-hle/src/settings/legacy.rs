//! Old names of options, for both renderers.

/// Legacy `settings.ini` keys, from LARP v0.4.5.1 but for the last, mapped to
/// their names now.
/// Unconfirmed keys (`hdr_peak_nits`, `fov_*`) are intentionally omitted.
pub(super) const LEGACY_KEY_ALIASES: &[(&str, &str)] = &[
    ("object_detail_distance", "lod_scale"),
    ("texture_distance_all", "tex_lod_scale_global"),
    ("texture_distance_high_mat", "tex_lod_scale_mat_high"),
    ("texture_distance_medium_mat", "tex_lod_scale_mat_med"),
    ("texture_distance_low_mat", "tex_lod_scale_mat_low"),
    ("texture_distance_buildings", "tex_lod_scale_buildings"),
    ("texture_distance_objects", "tex_lod_scale_objects"),
    ("texture_distance_hd_models", "tex_lod_scale_hd"),
    ("texture_distance_lone_hd", "tex_lod_scale_orphan_hd"),
    ("texture_distance_distant", "tex_lod_scale_lod"),
    ("texture_distance_far_1", "tex_lod_scale_slod1"),
    ("texture_distance_far_2", "tex_lod_scale_slod2"),
    ("texture_distance_far_3", "tex_lod_scale_slod3"),
    ("texture_distance_far_4", "tex_lod_scale_slod4"),
    ("texture_upgrades_a_frame", "max_tex_upgrades_per_frame"),
    ("decoration_texture_shift", "decoration_resolution_shift"),
    ("texture_level_bias", "manual_mip_bias"),
    ("people_texture_limit", "ped_max_texture_quality"),
    ("people_props_texture_limit", "ped_prop_max_texture_quality"),
    ("vehicle_texture_limit", "vehicle_max_texture_quality"),
    ("weapon_texture_limit", "weapon_max_texture_quality"),
    // Flint 0.5's name for it, before the one shared with VODKA Continued.
    ("antilag2", "anti_lag"),
];

pub(super) fn legacy_alias(key: &str) -> Option<&'static str> {
    LEGACY_KEY_ALIASES
        .iter()
        .find(|&&(old, _)| old == key)
        .map(|&(_, new)| new)
}
