// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
use super::*;

#[test]
fn live_warp_switch_discards_motion_and_respects_unavailable_ngx() {
    // The callbacks and the predictor belong to a process. Other tests may
    // be using them or initializing a real NGX device in parallel.
    const CHILD: &str = "HUSTLER_TEST_WARP_SWITCH";
    if std::env::var_os(CHILD).is_none() {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "render::framewarp::tests::live_warp_switch_discards_motion_and_respects_unavailable_ngx"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && log.contains("1 passed"), "{log} {}", String::from_utf8_lossy(&run.stderr));
        return;
    }
    assert!(menu_status().is_none());
    enable(true);
    assert!(!wants_inputs());
    assert!(matches!(current_state(), Some(WarpState::MissingDll | WarpState::NotRequested)));
    enable(false);
    arm();
    install();
    assert!(!wants_inputs());
    assert!(menu_status().is_none());
    assert!(crate::render::dlss::instead("ffxDispatch").is_some());
    enable(true);
    assert!(wants_inputs());
    POSE.lock().unwrap().live_mouse = (17, -35);
    let previous = GENERATION.load(Ordering::Acquire);
    enable(true);
    assert_eq!(GENERATION.load(Ordering::Acquire), previous);
    assert_eq!(POSE.lock().unwrap().live_mouse, (17, -35));
    enable(false);
    assert!(!wants_inputs());
    enable(true);
    assert!(wants_inputs());
    assert_ne!(GENERATION.load(Ordering::Acquire), previous);
    assert_eq!(POSE.lock().unwrap().live_mouse, (0, 0));
    assert_eq!(STATE.load(Ordering::Relaxed), WarpState::Ready as u8);
    failed();
    assert!(!wants_inputs());
    enable(false);
    enable(true);
    assert!(!wants_inputs());
}

#[test]
fn experimental_paths_preserve_default_and_reject_failed_fields() {
    assert_eq!(
        WarpPath::for_generation(true, false, false),
        Some(WarpPath::FrameGeneration)
    );
    assert_eq!(
        WarpPath::for_generation(true, true, false),
        Some(WarpPath::RotationField)
    );
    assert_eq!(WarpPath::for_generation(true, true, true), None);
    assert_eq!(WarpPath::for_generation(false, false, false), None);
    assert_eq!(WarpPath::for_generation(false, true, false), None);
    assert_eq!(WarpPath::Direct.radius(2.0), 2.0);
    assert_eq!(WarpPath::FrameGeneration.radius(2.0), 2.0);
    assert_eq!(WarpPath::RotationField.radius(2.0), 0.0);
    // Unset or not a whole number: the 96 px default. Explicit 0 disables.
    for value in [None, Some(""), Some("-96"), Some("NaN"), Some("bad")] {
        assert_eq!(margin_pixels(value), 96, "{value:?}");
    }
    for value in [Some("0"), Some(" 0 "), Some("1"), Some("7")] {
        assert_eq!(margin_pixels(value), 0, "{value:?}");
    }
    assert_eq!(margin_pixels(Some(" 96 ")), 96);
    assert_eq!(margin_pixels(Some("99")), 96);
    assert_eq!(margin_pixels(Some("1024")), 256);
}

#[test]
fn reach_prefers_a_valid_environment_value_then_the_setting_then_1_9() {
    assert_eq!(resolve_reach(None, None), 1.9);
    assert_eq!(resolve_reach(None, Some(3.0)), 3.0);
    assert_eq!(resolve_reach(Some(" 2.5 "), Some(3.0)), 2.5);
    assert_eq!(resolve_reach(Some("bad"), Some(3.0)), 3.0);
    assert_eq!(resolve_reach(Some("NaN"), None), 1.9);
    assert_eq!(resolve_reach(None, Some(f32::INFINITY)), 1.9);
    assert_eq!(resolve_reach(None, Some(0.1)), 0.5);
    assert_eq!(resolve_reach(Some("40"), None), 15.0);
}

#[test]
fn slow_fade_suppresses_invisible_leads_and_keeps_visible_ones() {
    let deg = |d: f64| d.to_radians();
    assert_eq!(slow_fade(0.0), 0.0);
    assert_eq!(slow_fade(deg(0.9)), 0.0);
    assert_eq!(slow_fade(deg(1.0)), 0.0);
    assert!((slow_fade(deg(2.5)) - 0.5).abs() < 1e-9);
    assert_eq!(slow_fade(deg(4.0)), 1.0);
    assert_eq!(slow_fade(deg(90.0)), 1.0);
    assert_eq!(slow_fade(-deg(90.0)), 0.0, "callers pass a magnitude");
    let mut last = 0.0;
    for d in 0..=50 {
        let f = slow_fade(deg(f64::from(d) * 0.1));
        assert!(f >= last);
        last = f;
    }
}

#[test]
fn calibrator_weight_eases_up_and_down_without_jumps() {
    let mut cal = AxisCalibrator::new(6.0, 4000.0, 2e-5);
    let scale = 0.001;
    let mut last = 0.0;
    let mut steps = 0;
    for _ in 0..40 {
        cal.measure(20.0, 20.0 * scale);
        let w = cal.weighted_scale() / scale;
        assert!(
            w >= last - 1e-12 && w - last <= 0.35 + 1e-9,
            "{last} -> {w}"
        );
        if w > 0.0 && w < 0.95 {
            steps += 1;
        }
        last = w;
    }
    assert!(
        cal.is_trusted() && last > 0.99 && steps >= 4,
        "{last} after {steps} steps"
    );
    // Misses cut trust by 3 a frame; the weight then decays at most
    // halfway a frame instead of dropping to zero.
    let mut fell = false;
    for _ in 0..24 {
        cal.measure(20.0, -20.0 * scale);
        let w = cal.weighted_scale() / scale;
        // Trust above the gate still holds the weight for the first misses.
        assert!(w >= 0.5 * last - 1e-12, "{last} -> {w}");
        fell |= w < last;
        last = w;
    }
    assert!(fell && last < 0.01, "{last}");
    cal.reset();
    assert_eq!(cal.eased, 0.0);
}
pub(super) fn test_view(pos: [f64; 3], yaw_right: f64, pitch_up: f64) -> View {
    let base = View {
        to_world: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0, 0.0],
            [pos[0], pos[1], pos[2], 1.0],
        ],
        from_world: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [-pos[0], -pos[2], pos[1], 1.0],
        ],
        to_clip: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.7777778, 0.0, 0.0],
            [0.0, 0.0, 0.0001, -1.0],
            [0.0, 0.0, 0.1, 0.0],
        ],
        from_clip: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.5625, 0.0, 0.0],
            [0.0, 0.0, 0.0, 10.0],
            [0.0, 0.0, -1.0, 0.001],
        ],
        near: 0.1,
        far: 1000.0,
        fov: 1.0,
        aspect: 16.0 / 9.0,
    };
    if yaw_right == 0.0 && pitch_up == 0.0 {
        base
    } else {
        build_target_view(&base, yaw_right, pitch_up)
    }
}

#[test]
fn axis_calibrator_learns_scale_and_gates_trust() {
    let mut cal = AxisCalibrator::new(6.0, 4000.0, 2e-5);
    assert!(!cal.is_trusted());
    let true_scale = 0.0018_f64;
    for _ in 0..20 {
        cal.measure(20.0, 20.0 * true_scale);
    }
    assert!(cal.is_trusted());
    assert!((cal.per_unit() - true_scale).abs() < 1e-6);

    // Sudden unpredicted camera jump (cutscene / smoothing mismatch) cuts trust.
    for _ in 0..5 {
        cal.measure(20.0, 20.0 * true_scale * 2.5);
    }
    assert!(!cal.is_trusted());
}

#[test]
fn target_view_rotation_matches_observed_delta() {
    let v0 = test_view([10.0, 20.0, 1.8], 0.0, 0.0);
    let v1 = build_target_view(&v0, 0.03, 0.015);
    let (dyaw, dpitch, pos_jump) = observed_camera_delta(&v0, &v1);
    assert!((dyaw - 0.03).abs() < 1e-5, "dyaw={dyaw}");
    assert!((dpitch - 0.015).abs() < 1e-5, "dpitch={dpitch}");
    assert!(pos_jump < 1e-9);
}

#[test]
fn diagonal_turn_respects_radial_limit() {
    let limit = 1.9_f64.to_radians();
    let [x, y] = radial_clamp([0.2, -0.1], limit);
    assert!(x.hypot(y) < limit && x.hypot(y) > 0.95 * limit);
    assert!((x + 2.0 * y).abs() < 1e-10);
    assert_eq!(radial_clamp([f64::NAN, 0.0], limit), [0.0; 2]);
}

#[test]
fn orbit_preserves_pivot_and_rejects_unrelated_translation() {
    let mut v = test_view([15.0, 10.0, 2.0], 0.0, 0.0);
    let mut orbit = Orbit::default();
    for _ in 0..12 {
        let next = orbit_view(&v, 0.01, 0.003, 3.0);
        for i in 0..3 {
            let pivot = |v: &View| v.to_world[3][i] - 3.0 * v.to_world[2][i];
            assert!((pivot(&v) - pivot(&next)).abs() < 1e-9);
            assert!((dot3(axis(&next, 3), axis(&next, i)) + next.from_world[3][i]).abs() < 1e-9);
        }
        orbit.observe(&v, &next, true);
        v = next;
    }
    assert!((orbit.effective() - 3.0).abs() < 1e-8);
    let mut bad = orbit_view(&v, 0.01, 0.0, 0.0);
    bad.to_world[3][2] += 0.5;
    for _ in 0..3 {
        orbit.observe(&v, &bad, true);
    }
    assert_eq!(orbit.effective(), 0.0);
    let far = orbit_view(&v, 0.2, 0.1, 5.5);
    assert!(observed_camera_delta(&v, &far).2 <= 0.050001);
}

#[test]
fn steep_pitch_and_yaw_wrap_use_world_z() {
    let v = test_view([0.0; 3], 3.13, -1.16);
    let next = build_target_view(&v, 0.04, -0.01);
    let (yaw, pitch, _) = observed_camera_delta(&v, &next);
    assert!((yaw - 0.04).abs() < 1e-8 && (pitch + 0.01).abs() < 1e-8);
}

#[test]
fn delayed_input_never_rewinds_past_the_consumed_packet() {
    let mut t = PoseTracker::new(CameraTuning::parse(None, None));
    t.push_mouse(10, 3, 5);
    t.consume_mouse(11);
    let base = t.consumed;
    t.push_mouse(12, 10, 20);
    t.push_mouse(13, 20, 30);
    assert_eq!(t.live_mouse_at(5, base), (3, 5));
    assert_eq!(t.live_mouse_at(12, base), (10, 20));
    assert_eq!(t.live_mouse_at(14, base), (20, 30));
    assert_eq!((t.consumed.mouse_x, t.consumed.mouse_y), (3, 5));
}

#[test]
fn missed_present_discards_prediction_even_within_the_camera_time_limit() {
    let mut tracker = PoseTracker::new(CameraTuning::parse(None, None));
    let v = test_view([0.0; 3], 0.0, 0.0);
    let c = ConsumedInput {
        first: true,
        frame_ns: 10_000_000,
        ..Default::default()
    };
    tracker.predict(&v, c, c.frame_ns, 0, false);
    tracker.correction = [0.01, -0.02];
    tracker.latest = Some((v, c));
    tracker.cam_rate = [0.4, -0.1];
    tracker.cam_rate_ns = c.frame_ns;
    tracker.stick_mean = [0.5, 0.2];
    tracker.frame_s = 0.02;
    tracker.span = 0.008;
    tracker.missed_present();
    assert!(
        tracker.prev_view.is_none() && tracker.prev_consumed.is_none() && tracker.latest.is_none()
    );
    assert_eq!(tracker.correction, [0.0; 2]);
    assert_eq!((tracker.cam_rate, tracker.cam_rate_ns), ([0.0; 2], 0));
    assert_eq!(
        (tracker.stick_mean, tracker.frame_s, tracker.span),
        ([0.0; 2], 0.0, 0.0)
    );
    let c2 = ConsumedInput {
        frame_ns: 30_000_000,
        mouse_x: 10,
        ..c
    };
    let p = tracker.predict(&build_target_view(&v, 0.01, 0.0), c2, c2.frame_ns, 0, false);
    assert_eq!(p.observed, [0.0; 2]);
    assert_eq!(p.turn, [0.0; 2]);
    assert_eq!(tracker.prev_consumed.unwrap().frame_ns, c2.frame_ns);
}

#[test]
fn newer_view_consumes_its_input_once_and_cuts_clear_prediction() {
    let mut tracker = PoseTracker::new(CameraTuning::parse(None, None));
    let v = test_view([0.0; 3], 0.0, 0.0);
    let c = ConsumedInput {
        first: true,
        frame_ns: 10_000_000,
        mouse_ts: 9_000_000,
        scale: [0.001, -0.001],
        ..Default::default()
    };
    tracker.predict(&v, c, c.frame_ns, 0, false);
    let c2 = ConsumedInput {
        frame_ns: 30_000_000,
        mouse_ts: 29_000_000,
        mouse_x: 10,
        ..c
    };
    let c3 = ConsumedInput {
        frame_ns: 50_000_000,
        mouse_ts: 49_000_000,
        mouse_x: 20,
        ..c
    };
    tracker.latest = Some((build_target_view(&v, 0.02, 0.0), c3));
    tracker.push_mouse(48_000_000, 20, 0);
    let pred = tracker.predict(&build_target_view(&v, 0.01, 0.0), c2, 51_000_000, 0, false);
    assert!(pred.newer && (pred.raw[0] - 0.01).abs() < 1e-8);
    assert!(pred.turn[0] > 0.0 && pred.radius == 0.0);
    assert_eq!(tracker.predict(&v, c3, 52_000_000, 0, true).turn, [0.0; 2]);
}

#[test]
fn confidence_and_zoom_recalibrate_without_an_on_off_threshold() {
    let mut a = AxisCalibrator::new(6.0, 4000.0, 2e-5);
    a.observe_mouse(10.0, 0.01, 0.001, 0.0);
    assert!(a.weighted_scale() > 0.0 && a.weighted_scale() < 0.001);
    a.observe_mouse(10.0, -0.005, -0.0005, 0.001);
    assert!(a.weighted_scale() < 0.0 && a.weighted_scale() > -0.0005);
}

#[test]
fn soft_clamp_stays_below_gather_threshold() {
    let lim = 1.9_f64.to_radians();
    assert!((soft_clamp(0.01, lim) - 0.01).abs() < 1e-9);
    assert!(soft_clamp(0.5, lim) < lim);
    assert!(soft_clamp(-0.5, lim) > -lim);
}

#[test]
fn single_plane_never_warps_even_when_generation_is_enabled() {
    for generating in [false, true] {
        assert_eq!(
            path(false, false, generating, true, true, false),
            Err(WarpState::NoUiPlane)
        );
    }
    assert_eq!(
        path(true, true, false, true, false, false),
        Err(WarpState::Stretched)
    );
    assert_eq!(
        path(true, false, true, false, true, false),
        Err(WarpState::BlockedByFg)
    );
    assert_eq!(
        path(true, false, true, true, true, true),
        Err(WarpState::FieldRefused)
    );
    assert_eq!(
        path(true, false, false, true, true, true),
        Ok(WarpPath::Direct)
    );
}
