//! KS·JIS·ISO 11종 볼트·작은나사·무두볼트·아이볼트·와셔·너트 솔리드 모델링 및 3D 어셈블리 배치

use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::PluginError;
use serde_json::{json, Value};
use crate::specs::{
    FastenerSpec, cap_nut_dims, effective_pitch, find_fastener, flange_nut_dims, large_washer_dims,
    snap_std_length, std_thread_length, thread_designation_str,
};
use crate::geom::{Axis, build_pose_matrix_3x4_flat, build_pose_matrix_3x4_rows, build_pose_matrix_row_major, coord_tag, extract_pose_from_matrix_value, parse_u64_path, span_1d};
use crate::{FastenerRecord, invalid_input, run_cmd, run_named_cmd, run_new_body_direct};

fn extract_created_curve_id(res: &Value) -> String {
    for key in ["id", "curve", "entity", "created_curve"] {
        if let Some(s) = res.get(key).and_then(|v| v.as_str()) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    for arr_key in ["created", "curves", "created_curves", "entities"] {
        if let Some(s) = res
            .get(arr_key)
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
        {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    "c1".to_string()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_cyl_axis(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    diameter: f64,
    operation: &str,
    body_name: Option<&str>,
    targets: Option<&[String]>,
    feat_label: &str,
) -> Result<(Option<String>, Option<u64>), PluginError> {
    let (start, h) = span_1d(a0, a1);
    if axis == Axis::Z {
        if operation == "new" {
            let b = body_name.unwrap_or(feat_label);
            let (actual, fid, _) = run_new_body_direct(
                "solid.cylinder",
                json!({
                    "diameter": diameter,
                    "height": h,
                    "base": [pos[0], pos[1], start],
                    "operation": "new"
                }),
                b,
                feat_label,
            )?;
            return Ok((Some(actual), fid));
        } else {
            let mut args = json!({
                "diameter": diameter,
                "height": h,
                "base": [pos[0], pos[1], start],
                "operation": operation
            });
            if let Some(t) = targets { args["targets"] = json!(t); }
            let v = run_named_cmd("solid.cylinder", args, feat_label)?;
            return Ok((None, v.get("feature").and_then(|x| x.as_u64())));
        }
    }

    let uv = axis.uv(pos);
    run_named_cmd(
        "sketch.create",
        json!({ "plane": axis.sketch_plane(), "offset": start }),
        &format!("{feat_label} Sk"),
    )?;
    run_cmd("sketch.circle.center", json!({ "center": uv, "radius": diameter / 2.0 }))?;
    run_cmd("sketch.finish", json!({}))?;

    if operation == "new" {
        let b = body_name.unwrap_or(feat_label);
        let (actual, fid, _) = run_new_body_direct(
            "solid.extrude",
            json!({ "distance": h, "operation": "new" }),
            b,
            feat_label,
        )?;
        Ok((Some(actual), fid))
    } else {
        let mut args = json!({ "distance": h, "operation": operation });
        if let Some(t) = targets { args["targets"] = json!(t); }
        let v = run_named_cmd("solid.extrude", args, feat_label)?;
        Ok((None, v.get("feature").and_then(|x| x.as_u64())))
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_cone_axis(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    r_at_min: f64,
    r_at_max: f64,
    operation: &str,
    targets: &[String],
    feat_label: &str,
) -> Result<(), PluginError> {
    let (start, h) = span_1d(a0, a1);
    if axis == Axis::Z {
        run_named_cmd(
            "solid.cone",
            json!({
                "radius": r_at_min.max(0.05),
                "top_radius": r_at_max.max(0.05),
                "height": h,
                "base": [pos[0], pos[1], start],
                "operation": operation,
                "targets": targets
            }),
            feat_label,
        )?;
        return Ok(());
    }

    let uv = axis.uv(pos);
    let taper_deg = ((r_at_max - r_at_min) / h).atan().to_degrees();
    run_named_cmd(
        "sketch.create",
        json!({ "plane": axis.sketch_plane(), "offset": start }),
        &format!("{feat_label} Sk"),
    )?;
    run_cmd("sketch.circle.center", json!({ "center": uv, "radius": r_at_min.max(0.05) }))?;
    run_cmd("sketch.finish", json!({}))?;
    run_named_cmd(
        "solid.extrude",
        json!({
            "distance": h,
            "taper": taper_deg,
            "operation": operation,
            "targets": targets
        }),
        feat_label,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn make_hex_axis(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    across_flats: f64,
    operation: &str,
    body_name: Option<&str>,
    target_body: Option<&str>,
    feat_label: &str,
) -> Result<Option<String>, PluginError> {
    let (start, h) = span_1d(a0, a1);
    let uv = axis.uv(pos);
    run_named_cmd(
        "sketch.create",
        json!({ "plane": axis.sketch_plane(), "offset": start }),
        &format!("{feat_label} Sk"),
    )?;
    run_cmd(
        "sketch.draw.dimensioned",
        json!({
            "command": "sketch.polygon.circumscribed",
            "params": { "center": uv, "radius": across_flats / 2.0, "sides": 6 },
            "dimensions": { "radius": format!("{:.4}", across_flats / 2.0) }
        }),
    )?;
    let _ = run_cmd("sketch.constraint.horizontal_vertical", json!({ "line": "l1", "mode": "horizontal" }));
    run_cmd("sketch.finish", json!({}))?;

    if operation == "new" {
        let b = body_name.unwrap_or(feat_label);
        let (actual, _, _) = run_new_body_direct(
            "solid.extrude",
            json!({ "distance": h, "operation": "new" }),
            b,
            feat_label,
        )?;
        Ok(Some(actual))
    } else {
        let mut args = json!({ "distance": h, "operation": operation });
        if let Some(tb) = target_body { args["targets"] = json!([tb]); }
        run_named_cmd("solid.extrude", args, feat_label)?;
        Ok(None)
    }
}

#[allow(clippy::too_many_arguments)]
fn cut_drive_recess(
    axis: Axis,
    pos: [f64; 3],
    a_top: f64,
    dir_sign: f64,
    dk: f64,
    depth: f64,
    drive_type: &str,
    spec: &FastenerSpec,
    hex_s: f64,
    bolt_body: &str,
    uid: &str,
) -> Result<(), PluginError> {
    let a_out = a_top - dir_sign * 0.8;
    let a_in = a_top + dir_sign * depth.max(0.4);
    let a_mid = 0.5 * (a_out + a_in);
    let a_span = (a_in - a_out).abs().max(0.5);

    match drive_type {
        "hex_socket" => {
            make_hex_axis(axis, pos, a_out, a_in, hex_s, "cut", None, Some(bolt_body), &format!("{uid} HexDrive"))?;
        }
        "slotted" => {
            let slot_len = dk + 1.5;
            let slot_w = spec.slot_w;
            let (lx, ly, lz, center) = match axis {
                Axis::Z => (slot_len, slot_w, a_span, [pos[0], pos[1], a_mid]),
                Axis::X => (a_span, slot_len, slot_w, [a_mid, pos[1], pos[2]]),
                Axis::Y => (slot_len, a_span, slot_w, [pos[0], a_mid, pos[2]]),
            };
            run_named_cmd(
                "solid.box",
                json!({ "length": lx, "width": ly, "height": lz, "center": center, "operation": "cut", "targets": [bolt_body] }),
                &format!("{uid} Slot"),
            )?;
        }
        _ => {
            let cross_len = spec.cross_m.min(dk * 0.78).max(spec.slot_w * 2.2);
            let cross_w = (spec.slot_w * 0.92).max(0.5);
            let pairs = [(cross_len, cross_w, "Cross1"), (cross_w, cross_len, "Cross2")];
            for (u_dim, v_dim, tag) in pairs {
                let (lx, ly, lz, center) = match axis {
                    Axis::Z => (u_dim, v_dim, a_span, [pos[0], pos[1], a_mid]),
                    Axis::X => (a_span, u_dim, v_dim, [a_mid, pos[1], pos[2]]),
                    Axis::Y => (u_dim, a_span, v_dim, [pos[0], a_mid, pos[2]]),
                };
                run_named_cmd(
                    "solid.box",
                    json!({ "length": lx, "width": ly, "height": lz, "center": center, "operation": "cut", "targets": [bolt_body] }),
                    &format!("{uid} {tag}"),
                )?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn make_domed_head(
    axis: Axis,
    pos: [f64; 3],
    a_seat: f64,
    a_top: f64,
    dir_sign: f64,
    dk: f64,
    k: f64,
    rim_ratio: f64,
    bolt_body: &str,
    uid: &str,
) -> Result<(), PluginError> {
    if axis == Axis::Z {
        let r = dk / 2.0;
        let h_dome = (k * (1.0 - rim_ratio)).max(0.2);
        let r_sph = (r * r + h_dome * h_dome) / (2.0 * h_dome);
        let (zb, kh) = span_1d(a_seat, a_top);
        if let Ok((tool, _, _)) = run_new_body_direct(
            "solid.cylinder",
            json!({ "diameter": dk, "height": kh, "base": [pos[0], pos[1], zb], "operation": "new" }),
            &format!("{uid}_dome"),
            &format!("{uid} DomeBlank"),
        ) {
            let cz = if dir_sign < 0.0 { zb + kh - r_sph } else { zb + r_sph };
            let _ = run_named_cmd(
                "solid.sphere",
                json!({ "radius": r_sph, "center": [pos[0], pos[1], cz], "operation": "intersect", "targets": [tool] }),
                &format!("{uid} Dome"),
            );
            let _ = run_named_cmd(
                "solid.combine",
                json!({ "target": bolt_body, "tools": [tool], "operation": "join" }),
                &format!("{uid} Head"),
            );
            return Ok(());
        }
    }
    let bolt_target = [bolt_body.to_string()];
    let _ = make_cyl_axis(axis, pos, a_seat, a_top, dk, "join", None, Some(&bolt_target), &format!("{uid} Head"))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn make_eyebolt_body(
    axis: Axis,
    pos: [f64; 3],
    surface_a: f64,
    dir_sign: f64,
    shank_len: f64,
    spec: &FastenerSpec,
    ring_rot_90: bool,
    include_chamfer: bool,
    bolt_body_name: &str,
    init_uid: &str,
) -> Result<(String, String), PluginError> {
    let a_at = |s: f64| -> f64 { surface_a + dir_sign * s };

    let undercut_h = (spec.pitch * 1.4).min(shank_len * 0.25).max(0.6);
    let tip_ch = (spec.pitch * 0.65).min(shank_len * 0.2).max(0.4);
    let d_undercut = (spec.d - spec.pitch * 1.15).max(spec.d * 0.78);
    let d_tip = (spec.d - 2.0 * tip_ch).max(spec.d * 0.65);

    let main_s0 = undercut_h;
    let main_s1 = (shank_len - tip_ch).max(main_s0 + 0.5);

    let (bolt_body_opt, fid_opt) = make_cyl_axis(
        axis,
        pos,
        a_at(main_s0),
        a_at(main_s1),
        spec.d,
        "new",
        Some(bolt_body_name),
        None,
        &format!("{init_uid} Shank"),
    )?;
    let bolt_body = bolt_body_opt.unwrap_or_else(|| bolt_body_name.to_string());
    let uid = fid_opt
        .map(|f| format!("IFX_F{f}"))
        .unwrap_or_else(|| init_uid.to_string());
    let bolt_target = [bolt_body.clone()];

    let _ = make_cyl_axis(axis, pos, a_at(-0.3), a_at(main_s0 + 0.2), d_undercut, "join", None, Some(&bolt_target), &format!("{uid} Undercut"))?;

    let (tip_r_min, tip_r_max) = if dir_sign < 0.0 {
        (d_tip * 0.5, spec.d * 0.5)
    } else {
        (spec.d * 0.5, d_tip * 0.5)
    };
    make_cone_axis(axis, pos, a_at(main_s1 - 0.05), a_at(shank_len), tip_r_min, tip_r_max, "join", &bolt_target, &format!("{uid} TipChamfer"))?;

    let k_seat = spec.eye_k_seat;
    let h_cyl = (k_seat * 0.52).max(1.2);
    let h_bevel = (k_seat * 0.48).max(1.0);
    let d_bevel_top = spec.eye_d3 * 0.78;

    let _ = make_cyl_axis(axis, pos, a_at(0.0), a_at(-h_cyl), spec.eye_d3, "join", None, Some(&bolt_target), &format!("{uid} CollarBase"))?;

    let (bv_r_min, bv_r_max) = if dir_sign < 0.0 {
        (spec.eye_d3 * 0.5, d_bevel_top * 0.5)
    } else {
        (d_bevel_top * 0.5, spec.eye_d3 * 0.5)
    };
    make_cone_axis(axis, pos, a_at(-h_cyl + 0.05), a_at(-h_cyl - h_bevel), bv_r_min, bv_r_max, "join", &bolt_target, &format!("{uid} CollarBevel"))?;

    let ring_d = ((spec.eye_d1 - spec.eye_d2) * 0.5).max(2.5);
    let r_out = spec.eye_d1 * 0.5;
    let r_in = spec.eye_d2 * 0.5;
    let r_mean = 0.5 * (r_out + r_in);

    let boss_s0 = -(h_cyl + h_bevel) + 0.1;
    let boss_h = (ring_d * 0.65).max(1.5);
    let d_boss_top = (ring_d * 1.12).min(d_bevel_top * 0.96);
    let (bs_r_min, bs_r_max) = if dir_sign < 0.0 {
        (d_bevel_top * 0.5, d_boss_top * 0.5)
    } else {
        (d_boss_top * 0.5, d_bevel_top * 0.5)
    };
    make_cone_axis(axis, pos, a_at(boss_s0), a_at(boss_s0 - boss_h), bs_r_min, bs_r_max, "join", &bolt_target, &format!("{uid} ForgedBoss"))?;

    let ring_center_dist = (h_cyl + h_bevel) + boss_h * 0.35 + r_mean - ring_d * 0.15;
    let a_ring_c = a_at(-ring_center_dist);

    let (ring_plane, ring_center_offset, ring_uv) = match (axis, ring_rot_90) {
        (Axis::Z, false) => ("YZ", pos[0], [pos[1], a_ring_c]),
        (Axis::Z, true) => ("XZ", pos[1], [pos[0], -a_ring_c]),
        (Axis::X, false) => ("XY", pos[2], [a_ring_c, pos[1]]),
        (Axis::X, true) => ("XZ", pos[1], [a_ring_c, -pos[2]]),
        (Axis::Y, false) => ("XY", pos[2], [pos[0], a_ring_c]),
        (Axis::Y, true) => ("YZ", pos[0], [a_ring_c, pos[2]]),
    };

    let mut torus_ok = false;
    let sk_name = format!("{uid} RingPathSk");
    if let Ok(sk_res) = run_named_cmd(
        "sketch.create",
        json!({ "plane": ring_plane, "offset": ring_center_offset }),
        &sk_name,
    ) {
        if let Ok(circ_res) = run_cmd("sketch.circle.center", json!({ "center": ring_uv, "radius": r_mean })) {
            let curve_id = extract_created_curve_id(&circ_res);
            let _ = run_cmd("sketch.finish", json!({}));
            let sk_ref = sk_res
                .get("sketch")
                .or_else(|| sk_res.get("feature"))
                .cloned()
                .unwrap_or_else(|| json!(sk_name));

            if let Ok((ring_body, _, _)) = run_new_body_direct(
                "solid.pipe",
                json!({
                    "path_sketch": sk_ref,
                    "path": [curve_id],
                    "diameter": ring_d,
                    "operation": "new"
                }),
                &format!("{uid}_ring"),
                &format!("{uid} Torus"),
            ) {
                if run_named_cmd(
                    "solid.combine",
                    json!({ "target": bolt_body, "tools": [ring_body], "operation": "join" }),
                    &format!("{uid} RingJoin"),
                )
                .is_ok()
                {
                    torus_ok = true;
                }
            }
        } else {
            let _ = run_cmd("sketch.finish", json!({}));
        }
    }

    if !torus_ok {
        let half_t = ring_d * 0.5;
        run_named_cmd("sketch.create", json!({ "plane": ring_plane, "offset": ring_center_offset - half_t }), &format!("{uid} RingOuterSk"))?;
        run_cmd("sketch.circle.center", json!({ "center": ring_uv, "radius": r_out }))?;
        run_cmd("sketch.finish", json!({}))?;
        run_named_cmd("solid.extrude", json!({ "distance": ring_d, "operation": "join", "targets": [bolt_body] }), &format!("{uid} RingOuter"))?;

        run_named_cmd("sketch.create", json!({ "plane": ring_plane, "offset": ring_center_offset - half_t - 1.0 }), &format!("{uid} RingInnerSk"))?;
        run_cmd("sketch.circle.center", json!({ "center": ring_uv, "radius": r_in }))?;
        run_cmd("sketch.finish", json!({}))?;
        run_named_cmd("solid.extrude", json!({ "distance": ring_d + 2.0, "operation": "cut", "targets": [bolt_body] }), &format!("{uid} RingHole"))?;

        if include_chamfer {
            let fr = (ring_d * 0.42).min(4.0);
            let edges: Vec<[f64; 3]> = match (axis, ring_rot_90) {
                (Axis::Z, false) => vec![
                    [pos[0] + half_t, pos[1], a_ring_c - dir_sign * r_out],
                    [pos[0] - half_t, pos[1], a_ring_c - dir_sign * r_out],
                    [pos[0] + half_t, pos[1], a_ring_c - dir_sign * r_in],
                    [pos[0] - half_t, pos[1], a_ring_c - dir_sign * r_in],
                ],
                (Axis::Z, true) => vec![
                    [pos[0], pos[1] + half_t, a_ring_c - dir_sign * r_out],
                    [pos[0], pos[1] - half_t, a_ring_c - dir_sign * r_out],
                    [pos[0], pos[1] + half_t, a_ring_c - dir_sign * r_in],
                    [pos[0], pos[1] - half_t, a_ring_c - dir_sign * r_in],
                ],
                _ => vec![],
            };
            if !edges.is_empty() {
                let _ = run_named_cmd(
                    "solid.fillet",
                    json!({ "edges": edges, "radius": fr, "body": bolt_body }),
                    &format!("{uid} RingFullRound"),
                );
            }
        }
    }

    Ok((bolt_body, uid))
}

fn apply_hex_chamfer_z(
    body: &str,
    pos: [f64; 3],
    z_flat: f64,
    k: f64,
    s: f64,
    top_is_max_z: bool,
    uid_label: &str,
) {
    let t30 = (std::f64::consts::PI / 6.0).tan();
    let h = k + 1.0;
    let z_base = if top_is_max_z { z_flat - k } else { z_flat - 1.0 };
    let (r_bot, r_top) = if top_is_max_z {
        (s / 2.0 + k / t30, (s / 2.0 - 1.0 / t30).max(0.1))
    } else {
        ((s / 2.0 - 1.0 / t30).max(0.1), s / 2.0 + k / t30)
    };

    if let Ok((tool_body, _, _)) = run_new_body_direct(
        "solid.cylinder",
        json!({ "radius": s, "height": h, "base": [pos[0], pos[1], z_base], "operation": "new" }),
        &format!("{uid_label}_chtool"),
        &format!("{uid_label} ChRing"),
    ) {
        let _ = run_named_cmd(
            "solid.cone",
            json!({
                "radius": r_bot,
                "top_radius": r_top,
                "height": h,
                "base": [pos[0], pos[1], z_base],
                "operation": "cut",
                "targets": [tool_body]
            }),
            &format!("{uid_label} ChCone"),
        );
        let _ = run_named_cmd(
            "solid.combine",
            json!({ "target": body, "tools": [tool_body], "operation": "cut" }),
            &format!("{uid_label} Chamfer"),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_washer_body(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    id: f64,
    od: f64,
    body_name: &str,
    uid_label: &str,
) -> Result<String, PluginError> {
    let (actual_opt, _) = make_cyl_axis(axis, pos, a0, a1, od, "new", Some(body_name), None, &format!("{uid_label} Outer"))?;
    let actual_body = actual_opt.unwrap_or_else(|| body_name.to_string());
    let (mn, h) = span_1d(a0, a1);
    let _ = make_cyl_axis(
        axis,
        pos,
        mn - 1.0,
        mn + h + 1.0,
        id,
        "cut",
        None,
        Some(std::slice::from_ref(&actual_body)),
        &format!("{uid_label} Bore"),
    )?;
    Ok(actual_body)
}

/// JIS B 1251 스프링와셔(분할 락와셔): 링 한쪽에 절개 홈(Split Gap)을 가공해
/// 평와셔와 육안으로 명확히 구분되는 실제 스프링와셔 형상을 생성합니다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_spring_washer_body(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    id: f64,
    od: f64,
    body_name: &str,
    uid_label: &str,
) -> Result<String, PluginError> {
    let body = make_washer_body(axis, pos, a0, a1, id, od, body_name, uid_label)?;
    let (mn, h) = span_1d(a0, a1);
    let mid_a = mn + h * 0.5;
    let r_mid = (id + od) * 0.25;
    let wall = ((od - id) * 0.5).max(1.0);
    let cut_r_len = wall + 2.0;
    let gap_w = (h * 0.45).clamp(0.45, 1.8);
    let cut_h = h + 2.0;
    let (lx, ly, lz, center) = match axis {
        Axis::Z => (cut_r_len, gap_w, cut_h, [pos[0] + r_mid, pos[1], mid_a]),
        Axis::X => (cut_h, cut_r_len, gap_w, [mid_a, pos[1] + r_mid, pos[2]]),
        Axis::Y => (cut_r_len, cut_h, gap_w, [pos[0] + r_mid, mid_a, pos[2]]),
    };
    let _ = run_named_cmd(
        "solid.box",
        json!({
            "length": lx,
            "width": ly,
            "height": lz,
            "center": center,
            "operation": "cut",
            "targets": [body]
        }),
        &format!("{uid_label} Split"),
    );
    Ok(body)
}

pub(crate) fn nut_height(nut_type: &str, spec: &FastenerSpec) -> f64 {
    match nut_type {
        "type1" => spec.nut1_m,
        "type3" => spec.nut3_m,
        "nyloc" => spec.nyloc_h,
        "flange_nut" => flange_nut_dims(spec).1,
        "cap_nut" => cap_nut_dims(spec).2,
        "double_nut" => spec.nut3_m + spec.nut1_m,
        _ => 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_nut_body(
    axis: Axis,
    pos: [f64; 3],
    a0: f64,
    a1: f64,
    spec: &FastenerSpec,
    nut_type: &str,
    include_chamfer: bool,
    body_name: &str,
    uid_label: &str,
) -> Result<String, PluginError> {
    let (mn, total_h) = span_1d(a0, a1);
    let collar_is_max = a1 >= a0;

    // 더블 너트(3종 잼너트 + 1종 육각너트 풀림방지 적층)
    if nut_type == "double_nut" {
        let j_h = spec.nut3_m.min(total_h * 0.45);
        let (j_a0, j_a1, m_a0, m_a1) = if collar_is_max {
            (a0, a0 + j_h, a0 + j_h - 0.05, a1)
        } else {
            (a0 - j_h, a0, a1, a0 - j_h + 0.05)
        };
        let actual_body = make_hex_axis(axis, pos, j_a0, j_a1, spec.nut_s, "new", Some(body_name), None, &format!("{uid_label} JamHex"))?
            .unwrap_or_else(|| body_name.to_string());
        let _ = make_hex_axis(axis, pos, m_a0, m_a1, spec.nut_s, "join", None, Some(&actual_body), &format!("{uid_label} MainHex"))?;
        if include_chamfer && axis == Axis::Z {
            let (j_min, j_len) = span_1d(j_a0, j_a1);
            let (m_min, m_len) = span_1d(m_a0, m_a1);
            apply_hex_chamfer_z(&actual_body, pos, j_min, j_len * 0.35, spec.nut_s, false, &format!("{uid_label} JamBot"));
            apply_hex_chamfer_z(&actual_body, pos, m_min + m_len, m_len * 0.35, spec.nut_s, true, &format!("{uid_label} MainTop"));
        }
        let _ = make_cyl_axis(
            axis,
            pos,
            mn - 1.0,
            mn + total_h + 1.0,
            spec.tap_drill,
            "cut",
            None,
            Some(std::slice::from_ref(&actual_body)),
            &format!("{uid_label} NutBore"),
        )?;
        return Ok(actual_body);
    }

    // JIS B 1190 육각 플랜지 너트
    if nut_type == "flange_nut" {
        let (flg_s, _, flg_dc, flg_c) = flange_nut_dims(spec);
        let actual_body = make_hex_axis(axis, pos, a0, a1, flg_s, "new", Some(body_name), None, &format!("{uid_label} FlgNutHex"))?
            .unwrap_or_else(|| body_name.to_string());
        let (fl_a0, fl_a1, cone_a0, cone_a1) = if collar_is_max {
            (a0, a0 + flg_c, a0 + flg_c - 0.05, a0 + flg_c + (total_h * 0.32).max(0.5))
        } else {
            (a0 - flg_c, a0, a0 - flg_c - (total_h * 0.32).max(0.5), a0 - flg_c + 0.05)
        };
        let target = [actual_body.clone()];
        let _ = make_cyl_axis(axis, pos, fl_a0, fl_a1, flg_dc, "join", None, Some(&target), &format!("{uid_label} NutFlange"))?;
        let (r_min, r_max) = if collar_is_max {
            (flg_dc * 0.5, flg_s * 0.5)
        } else {
            (flg_s * 0.5, flg_dc * 0.5)
        };
        let _ = make_cone_axis(axis, pos, cone_a0, cone_a1, r_min, r_max, "join", &target, &format!("{uid_label} NutFlangeCone"));
        if include_chamfer && axis == Axis::Z {
            let (h_min, h_len) = span_1d(a0, a1);
            if collar_is_max {
                apply_hex_chamfer_z(&actual_body, pos, h_min + h_len, h_len * 0.32, flg_s, true, &format!("{uid_label} FlgNutTop"));
            } else {
                apply_hex_chamfer_z(&actual_body, pos, h_min, h_len * 0.32, flg_s, false, &format!("{uid_label} FlgNutBot"));
            }
        }
        let _ = make_cyl_axis(
            axis,
            pos,
            mn - 1.0,
            mn + total_h + 1.0,
            spec.tap_drill,
            "cut",
            None,
            Some(&target),
            &format!("{uid_label} NutBore"),
        )?;
        return Ok(actual_body);
    }

    // JIS B 1183 캡 너트 (도토리 너트 / Acorn Cap Nut — 블라인드 내경 + 구형 돔)
    if nut_type == "cap_nut" {
        let (nut_s, m_hex, _) = cap_nut_dims(spec);
        let hex_h = m_hex.min(total_h * 0.65);
        let dome_h = (total_h - hex_h).max(1.0);
        let (hex_a0, hex_a1, dome_base, dome_tip) = if collar_is_max {
            (a0, a0 + hex_h, a0 + hex_h, a1)
        } else {
            (a0 - hex_h, a0, a0 - hex_h, a1)
        };
        let actual_body = make_hex_axis(axis, pos, hex_a0, hex_a1, nut_s, "new", Some(body_name), None, &format!("{uid_label} CapHex"))?
            .unwrap_or_else(|| body_name.to_string());
        let dome_d = nut_s * 0.96;
        let dir_s = if collar_is_max { -1.0 } else { 1.0 };
        let _ = make_domed_head(axis, pos, dome_base, dome_tip, dir_s, dome_d, dome_h, 0.20, &actual_body, &format!("{uid_label} Cap"));
        // 블라인드 암나사(돔 벽두께 확보)
        let bore_depth = (total_h - (spec.d * 0.25).clamp(1.2, 4.0)).max(hex_h * 0.85);
        let (b0, b1) = if collar_is_max {
            (a0 - 1.0, a0 + bore_depth)
        } else {
            (a0 - bore_depth, a0 + 1.0)
        };
        let _ = make_cyl_axis(
            axis,
            pos,
            b0,
            b1,
            spec.tap_drill,
            "cut",
            None,
            Some(std::slice::from_ref(&actual_body)),
            &format!("{uid_label} CapBore"),
        )?;
        return Ok(actual_body);
    }

    let hex_h = if nut_type == "nyloc" {
        spec.nut1_m.min(total_h * 0.72)
    } else {
        total_h
    };
    let (hex_a0, hex_a1, collar_span) = if nut_type == "nyloc" {
        if collar_is_max {
            (a0, a0 + hex_h, Some((a0 + hex_h - 0.1, a1)))
        } else {
            (a0 - hex_h, a0, Some((a1, a0 - hex_h + 0.1)))
        }
    } else {
        (a0, a1, None)
    };

    let actual_body = make_hex_axis(axis, pos, hex_a0, hex_a1, spec.nut_s, "new", Some(body_name), None, &format!("{uid_label} NutHex"))?
        .unwrap_or_else(|| body_name.to_string());

    if let Some((c0, c1)) = collar_span {
        let _ = make_cyl_axis(axis, pos, c0, c1, spec.nut_s * 0.94, "join", None, Some(std::slice::from_ref(&actual_body)), &format!("{uid_label} NutCollar"))?;
    }

    if include_chamfer && axis == Axis::Z {
        let (h_min, h_len) = span_1d(hex_a0, hex_a1);
        if nut_type == "nyloc" {
            if collar_is_max {
                apply_hex_chamfer_z(&actual_body, pos, h_min, h_len * 0.35, spec.nut_s, false, &format!("{uid_label} NutBot"));
            } else {
                apply_hex_chamfer_z(&actual_body, pos, h_min + h_len, h_len * 0.35, spec.nut_s, true, &format!("{uid_label} NutTop"));
            }
        } else {
            apply_hex_chamfer_z(&actual_body, pos, h_min + h_len, h_len * 0.35, spec.nut_s, true, &format!("{uid_label} NutTop"));
            apply_hex_chamfer_z(&actual_body, pos, h_min, h_len * 0.35, spec.nut_s, false, &format!("{uid_label} NutBot"));
        }
    }

    let _ = make_cyl_axis(
        axis,
        pos,
        mn - 1.0,
        mn + total_h + 1.0,
        spec.tap_drill,
        "cut",
        None,
        Some(std::slice::from_ref(&actual_body)),
        &format!("{uid_label} NutBore"),
    )?;

    if include_chamfer {
        let d_cs = (spec.d * 1.06).min(spec.nut_s * 0.85);
        let cs_h = ((d_cs - spec.tap_drill) * 0.5).clamp(0.2, (total_h * 0.25).max(0.2));
        if d_cs > spec.tap_drill + 0.25 && total_h > cs_h * 2.5 {
            let nut_target = [actual_body.clone()];
            let _ = make_cone_axis(
                axis,
                pos,
                mn - 0.1,
                mn + cs_h,
                d_cs * 0.5 + 0.1,
                spec.tap_drill * 0.5,
                "cut",
                &nut_target,
                &format!("{uid_label} BoreCsBot"),
            );
            let _ = make_cone_axis(
                axis,
                pos,
                mn + total_h - cs_h,
                mn + total_h + 0.1,
                spec.tap_drill * 0.5,
                d_cs * 0.5 + 0.1,
                "cut",
                &nut_target,
                &format!("{uid_label} BoreCsTop"),
            );
        }
    }
    Ok(actual_body)
}

pub(crate) fn effective_top_washer_mode<'a>(head_type: &str, top_washer: &'a str) -> &'a str {
    if matches!(head_type, "csk" | "flange" | "set_screw" | "eyebolt" | "dowel_pin") {
        "none"
    } else {
        top_washer
    }
}

pub(crate) fn effective_bottom_washer_mode<'a>(
    assembly_type: &str,
    head_type: &str,
    bottom_washer: &'a str,
) -> &'a str {
    if assembly_type == "through" && !matches!(head_type, "set_screw" | "dowel_pin") {
        bottom_washer
    } else {
        "none"
    }
}

pub(crate) fn bolt_seat_axial_offset(
    head_type: &str,
    cb_recess: f64,
    top_washer_mode: &str,
    spec: &FastenerSpec,
) -> f64 {
    if matches!(head_type, "csk" | "set_screw" | "eyebolt" | "dowel_pin") {
        0.0
    } else {
        cb_recess - washer_stack_thickness(top_washer_mode, spec)
    }
}

pub(crate) fn apply_flip_uv(pos: [f64; 3], axis: Axis, flip_u: bool, flip_v: bool) -> [f64; 3] {
    let mut out = pos;
    match axis {
        Axis::Z => {
            if flip_u { out[0] = -out[0]; }
            if flip_v { out[1] = -out[1]; }
        }
        Axis::X => {
            if flip_u { out[1] = -out[1]; }
            if flip_v { out[2] = -out[2]; }
        }
        Axis::Y => {
            if flip_u { out[0] = -out[0]; }
            if flip_v { out[2] = -out[2]; }
        }
    }
    out
}

pub(crate) fn washer_stack_thickness(mode: &str, spec: &FastenerSpec) -> f64 {
    let (_, _, lpw_t) = large_washer_dims(spec);
    match mode {
        "plain" => spec.pw_t,
        "large_plain" => lpw_t,
        "spring" => spec.sw_t,
        "plain_spring" => spec.pw_t + spec.sw_t,
        "large_plain_spring" => lpw_t + spec.sw_t,
        _ => 0.0,
    }
}

/// SolidCraft 규격: 숫자 ID(`"5"`)는 JSON 정수(`5`)로, 이름은 문자열(`"IFX_Fasteners"`)로 전달해야
/// ID 조회와 이름 조회가 정확히 구분됩니다.
pub(crate) fn comp_ref_json(comp_ref: &str) -> Value {
    if let Ok(num) = comp_ref.trim().parse::<u64>() {
        json!(num)
    } else {
        json!(comp_ref)
    }
}

/// JSON 컴포넌트 객체/값에서 숫자 컴포넌트 ID만 안전하게 추출합니다.
/// 동일 표시 이름(`IFX_SW_M8` 등)이 2개 이상일 때 문자열 이름으로 `component.metadata` 등을 호출해
/// `ambiguous component` 트랜잭션 오류가 나는 현상을 원천 차단합니다.
fn extract_explicit_def_id(v: &Value) -> Option<String> {
    for key in ["component_id", "definition_id", "component", "definition"] {
        if let Some(fv) = v.get(key) {
            if let Some(n) = fv.as_u64() {
                return Some(n.to_string());
            }
            if let Some(s) = fv.as_str() {
                if s.trim().parse::<u64>().is_ok() {
                    return Some(s.trim().to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn extract_numeric_comp_id(v: &Value) -> Option<String> {
    if let Some(id) = extract_explicit_def_id(v) {
        return Some(id);
    }
    // `"id"`는 occurrence/tree 노드에서 인스턴스 ID인 경우가 있으므로,
    // path/transform/matrix를 가진 순수 occurrence 객체에서는 컴포넌트 정의 ID로 오인하지 않습니다.
    if let Some(fv) = v.get("id") {
        let id_num = fv
            .as_u64()
            .or_else(|| fv.as_str().and_then(|s| s.trim().parse::<u64>().ok()));
        if let Some(n) = id_num {
            let is_occ_only = v
                .as_object()
                .map(|obj| {
                    let has_occ_fields = obj.contains_key("path")
                        || obj.contains_key("transform")
                        || obj.contains_key("matrix");
                    let has_def_fields = obj.contains_key("occurrences")
                        || obj.contains_key("placements")
                        || obj.contains_key("bodies")
                        || obj.contains_key("is_linked")
                        || obj.contains_key("external_path");
                    has_occ_fields && !has_def_fields
                })
                .unwrap_or(false);
            if !is_occ_only {
                return Some(n.to_string());
            }
        }
    }
    None
}

pub(crate) fn is_numeric_comp_id(comp_ref: &str) -> bool {
    comp_ref.trim().parse::<u64>().is_ok()
}

fn collect_components_inner(v: &Value, depth: usize, in_children: bool, out: &mut Vec<Value>) {
    if depth > 8 {
        return;
    }
    if let Some(arr) = v.as_array() {
        for item in arr {
            collect_components_inner(item, depth + 1, in_children, out);
        }
    } else if let Some(obj) = v.as_object() {
        // 최상위 응답에 `components` / `definitions` 배열이 있으면 정의 목록을 우선 수집하고,
        // 인스턴스 트리(`children`/`subcomponents`)의 occurrence ID를 정의 ID로 오인하지 않도록 보호합니다.
        if depth == 0 {
            let mut handled_top = false;
            for key in ["components", "definitions", "items"] {
                if let Some(sub) = obj.get(key).filter(|x| x.is_array()) {
                    collect_components_inner(sub, depth + 1, false, out);
                    handled_top = true;
                }
            }
            if handled_top {
                return;
            }
        }

        let cid_opt = if in_children {
            // `children`/`subcomponents` 하위 노드는 명시적 정의 ID가 있거나
            // 순수 정의 구조(`occurrences`/`bodies`)를 갖춘 경우에만 수집합니다.
            extract_explicit_def_id(v).or_else(|| {
                if obj.contains_key("occurrences") || obj.contains_key("bodies") {
                    extract_numeric_comp_id(v)
                } else {
                    None
                }
            })
        } else {
            extract_numeric_comp_id(v)
        };

        let is_comp_obj = cid_opt.is_some()
            && (obj.contains_key("name")
                || obj.contains_key("occurrences")
                || obj.contains_key("occurrence")
                || obj.contains_key("bodies"));
        if is_comp_obj {
            let dup = cid_opt
                .as_ref()
                .map(|id| {
                    out.iter()
                        .any(|e| extract_numeric_comp_id(e).as_deref() == Some(id.as_str()))
                })
                .unwrap_or(false);
            if !dup {
                out.push(v.clone());
            }
        }
        for key in ["components", "definitions", "items"] {
            if let Some(sub) = obj.get(key) {
                collect_components_inner(sub, depth + 1, false, out);
            }
        }
        for key in ["children", "subcomponents"] {
            if let Some(sub) = obj.get(key) {
                collect_components_inner(sub, depth + 1, true, out);
            }
        }
    }
}

/// `component.list` 응답이 평탄 목록이든 중첩 트리(`children` / `subcomponents`)이든
/// 모든 고유 컴포넌트 정의를 누락 없이 안전하게 수집합니다.
pub(crate) fn collect_components_recursive(v: &Value, depth: usize, out: &mut Vec<Value>) {
    collect_components_inner(v, depth, false, out);
}

pub(crate) fn activate_root_or_path(prev_path: Option<&Value>) {
    if let Some(p) = prev_path {
        if let Some(n) = p.as_u64() {
            let target = if n == 0 { json!("root") } else { json!(n) };
            if run_cmd("component.activate", json!({ "component": target })).is_ok() {
                return;
            }
        } else if let Some(s) = p.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                let target = if trimmed == "0" {
                    json!("root")
                } else {
                    comp_ref_json(trimmed)
                };
                if run_cmd("component.activate", json!({ "component": target })).is_ok() {
                    return;
                }
            }
        }
    }
    // 루트(최상위 어셈블리) 복귀: 문자열 "root" 사용 (SolidCraft component.activate는 `component` 필수)
    let _ = run_cmd("component.activate", json!({ "component": "root" }));
}

/// 새 어셈블리 컴포넌트를 생성(grounded=false)하고 활성화합니다.
/// 성공 시 `(component_id, occurrence_ref)`를 반환합니다.
pub(crate) fn create_and_activate_component(comp_name: &str) -> Option<(String, Value)> {
    let res = match run_cmd("component.create", json!({ "name": comp_name, "grounded": false })) {
        Ok(v) => v,
        Err(e) => {
            log::log(Level::Warn, &tr!(format!("[IFX] component.create 실패({e:?}), 루트에 생성합니다."), format!("[IFX] component.create failed ({e:?}), falling back to root.")));
            return None;
        }
    };

    let comp_id = extract_numeric_comp_id(&res).unwrap_or_else(|| comp_name.to_string());

    let occ_ref = res
        .get("occurrence")
        .or_else(|| res.get("occurrence_id"))
        .cloned()
        .unwrap_or_else(|| json!(comp_name));

    // 디자인의 첫 최상위 컴포넌트가 SolidCraft에 의해 자동 고정(Ground)되는 경우를 대비해 즉시 해제
    unground_occurrence(&occ_ref, None);

    // 숫자 ID는 JSON 정수로 우선 활성화하고, 숫자 ID 미확보 시 컴포넌트 이름으로 폴백
    let act_ok = run_cmd("component.activate", json!({ "component": comp_ref_json(&comp_id) })).is_ok()
        || (!is_numeric_comp_id(&comp_id)
            && comp_id != comp_name
            && run_cmd("component.activate", json!({ "component": comp_name })).is_ok());

    if act_ok {
        Some((comp_id, occ_ref))
    } else {
        log::log(Level::Warn, &tr!(format!("[IFX] component.activate 실패({comp_id}/{comp_name}), 루트에 생성합니다."), format!("[IFX] component.activate failed ({comp_id}/{comp_name}), falling back to root.")));
        None
    }
}

fn unground_occurrence(occ_ref: &Value, _path_opt: Option<&[u64]>) {
    let occ_id_val = extract_occurrence_id_u64(occ_ref)
        .map(|n| json!(n))
        .unwrap_or_else(|| occ_ref.clone());
    let _ = run_cmd(
        "occurrence.ground",
        json!({ "occurrence": occ_id_val, "grounded": false }),
    );
}

pub(crate) const IFX_SUBASM_NAME: &str = "IFX_Fasteners";

#[derive(Debug, Clone)]
pub(crate) struct SubAsmRef {
    pub(crate) comp_id: String,
    pub(crate) occ_id: Option<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct MasterCompRef {
    pub(crate) comp_id: String,
    pub(crate) proto_occ: Value,
    pub(crate) proto_path: Option<Vec<u64>>,
}

pub(crate) fn extract_occurrence_id_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        .or_else(|| {
            v.get("occurrence")
                .or_else(|| v.get("occurrence_id"))
                .or_else(|| v.get("id"))
                .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse::<u64>().ok())))
        })
}

pub(crate) fn activate_component_by_id(comp_id: &str) -> bool {
    let trimmed = comp_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let target = if trimmed == "0" {
        json!("root")
    } else {
        comp_ref_json(trimmed)
    };
    run_cmd("component.activate", json!({ "component": target })).is_ok()
}

pub(crate) fn activate_subassembly(sa: &SubAsmRef) -> bool {
    run_cmd("component.activate", json!({ "component": comp_ref_json(&sa.comp_id) })).is_ok()
        || (!is_numeric_comp_id(&sa.comp_id)
            && run_cmd("component.activate", json!({ "component": IFX_SUBASM_NAME })).is_ok())
}

/// 모든 IFX 체결 부품을 담는 단일 상위 서브어셈블리(`IFX_Fasteners`)를 찾거나 루트에 1회 생성합니다.
/// 원점에 고정(grounded=true)되어 내부 인스턴스의 로컬/월드 변환이 1:1로 일치합니다.
pub(crate) fn find_or_create_ifx_subassembly_with_comps(
    prev_active: Option<&Value>,
    existing_comps: Option<&[Value]>,
) -> Option<SubAsmRef> {
    let owned_comps: Vec<Value>;
    let comps: &[Value] = if let Some(ec) = existing_comps {
        ec
    } else {
        let mut tmp: Vec<Value> = Vec::new();
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            collect_components_recursive(&list_res, 0, &mut tmp);
        }
        owned_comps = tmp;
        &owned_comps
    };

    for c in comps {
        let cname = c.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if cname == IFX_SUBASM_NAME {
            let comp_id = extract_numeric_comp_id(c)
                .unwrap_or_else(|| IFX_SUBASM_NAME.to_string());
            let occ_id = c
                .get("occurrence")
                .or_else(|| c.get("occurrence_id"))
                .and_then(extract_occurrence_id_u64)
                .or_else(|| {
                    c.get("occurrences")
                        .or_else(|| c.get("placements"))
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(extract_occurrence_id_u64)
                });
            return Some(SubAsmRef { comp_id, occ_id });
        }
    }

    // 루트에 IFX_Fasteners 상위 서브어셈블리 1회 생성 (원점 고정)
    let _ = run_cmd("component.activate", json!({ "component": "root" }));
    match run_cmd(
        "component.create",
        json!({ "name": IFX_SUBASM_NAME, "grounded": true }),
    ) {
        Ok(res) => {
            let comp_id = extract_numeric_comp_id(&res).unwrap_or_else(|| IFX_SUBASM_NAME.to_string());
            let occ_id = res
                .get("occurrence")
                .or_else(|| res.get("occurrence_id"))
                .and_then(extract_occurrence_id_u64);
            activate_root_or_path(prev_active);
            Some(SubAsmRef { comp_id, occ_id })
        }
        Err(e) => {
            log::log(
                Level::Warn,
                &tr!(
                    format!("[IFX] {IFX_SUBASM_NAME} 서브어셈블리 생성 실패({e:?}), 루트에 직접 배치합니다."),
                    format!("[IFX] {IFX_SUBASM_NAME} subassembly create failed ({e:?}); placing in root.")
                ),
            );
            activate_root_or_path(prev_active);
            None
        }
    }
}

/// 마스터 볼트 정의 컴포넌트 내부의 스케치·돌출·컷 히스토리를 메인 타임라인에서 숨깁니다.
pub(crate) fn hide_component_history(comp_id: &str) {
    if !is_numeric_comp_id(comp_id) || comp_id.trim() == "0" {
        return;
    }
    let _ = run_cmd(
        "component.hide_history",
        json!({ "component": comp_ref_json(comp_id) }),
    );
}

/// 이동된 모든 인스턴스 위치를 단 1회의 타임라인 스텝으로 일괄 확정합니다.
pub(crate) fn capture_positions_once() {
    let _ = run_cmd("component.capture_position", json!({}));
}

/// 현재 활성 컨텍스트(`IFX_Fasteners`) 안에서 동일 규격 마스터 인스턴스를 `occurrence.copy`로 복제합니다.
pub(crate) fn copy_occurrence_in_active(
    proto_occ: &Value,
    proto_path: Option<&[u64]>,
    subasm_occ_id: Option<u64>,
) -> Option<(Value, Option<Vec<u64>>)> {
    let mut payloads: Vec<Value> = Vec::new();
    if let Some(path) = proto_path {
        if !path.is_empty() {
            payloads.push(json!({ "occurrence": proto_occ, "path": path }));
        }
    }
    payloads.push(json!({ "occurrence": proto_occ }));

    for pl in payloads {
        if let Ok(res) = run_cmd("occurrence.copy", pl) {
            let new_occ = res
                .get("occurrence")
                .or_else(|| res.get("occurrence_id"))
                .or_else(|| res.get("id"))
                .cloned()?;
            let new_path = res
                .get("path")
                .and_then(parse_u64_path)
                .or_else(|| {
                    let leaf = extract_occurrence_id_u64(&new_occ)?;
                    if let Some(p_id) = subasm_occ_id {
                        if p_id != leaf {
                            return Some(vec![p_id, leaf]);
                        }
                    }
                    Some(vec![leaf])
                });
            unground_occurrence(&new_occ, new_path.as_deref());
            return Some((new_occ, new_path));
        }
    }
    None
}

/// `occurrence.properties`로 개별 인스턴스의 현재 월드 3D 위치와 삽입 방향(`inward_vec`)을 조회합니다.
pub(crate) fn query_occurrence_world_pose(
    occ_ref: &Value,
    path_opt: Option<&[u64]>,
) -> Option<([f64; 3], [f64; 3])> {
    if crate::in_dialog_hook() {
        return None;
    }
    let mut payloads: Vec<Value> = Vec::new();
    if let Some(path) = path_opt {
        if !path.is_empty() {
            payloads.push(json!({
                "occurrence": occ_ref,
                "path": path,
                "descendants": false
            }));
            payloads.push(json!({
                "occurrence": occ_ref,
                "path": path
            }));
        }
    }
    payloads.push(json!({ "occurrence": occ_ref, "descendants": false }));
    payloads.push(json!({ "occurrence": occ_ref }));

    for pl in payloads {
        if let Ok(res) = run_cmd("occurrence.properties", pl) {
            let mat_opt = res
                .get("placement")
                .and_then(|p| p.get("world").or_else(|| p.get("in_parent")))
                .and_then(|w| w.get("matrix"))
                .or_else(|| res.get("world").and_then(|w| w.get("matrix")))
                .or_else(|| res.get("matrix"));
            if let Some(mv) = mat_opt {
                if let Some(pose) = extract_pose_from_matrix_value(mv) {
                    return Some(pose);
                }
            }
        }
    }
    None
}

/// 공유 정의를 유지한 채 선택한 단일 인스턴스(occurrence) 1개만 정밀 삭제합니다.
/// SolidCraft `selection.delete`는 `occurrences: [id]`를 직접 받습니다(`select.set` + 빈 `{}`는 `nothing to delete` 오류 발생).
pub(crate) fn delete_single_occurrence(
    occ_ref: &Value,
    path_opt: Option<&[u64]>,
) -> bool {
    let occ_id_val = extract_occurrence_id_u64(occ_ref)
        .or_else(|| path_opt.and_then(|p| p.last().copied()))
        .map(|n| json!(n))
        .unwrap_or_else(|| occ_ref.clone());
    run_cmd("selection.delete", json!({ "occurrences": [occ_id_val] })).is_ok()
}

/// 어셈블리 인스턴스(`occ_ref` / 선택적 `path`)를 4×4 또는 3×4 강체 행렬로 월드 위치·방향에 배치합니다.
pub(crate) fn move_occurrence_to_pose_ex(
    occ_ref: &Value,
    path_opt: Option<&[u64]>,
    origin: [f64; 3],
    inward_dir: [f64; 3],
    commit_capture: bool,
) -> bool {
    unground_occurrence(occ_ref, path_opt);

    let mat_4x4_flat = build_pose_matrix_row_major(origin, inward_dir);
    let mat_3x4_rows = build_pose_matrix_3x4_rows(origin, inward_dir);

    let mut candidates: Vec<(Value, &str)> = Vec::new();
    if let Some(path) = path_opt.filter(|p| !p.is_empty()) {
        candidates.push((
            json!({
                "occurrence": occ_ref,
                "path": path,
                "space": "world",
                "to_matrix": mat_3x4_rows,
                "capture": false,
                "move_grounded": true
            }),
            "path-world-3x4",
        ));
        candidates.push((
            json!({
                "occurrence": occ_ref,
                "path": path,
                "space": "world",
                "to_matrix": mat_4x4_flat,
                "capture": false,
                "move_grounded": true
            }),
            "path-world-4x4",
        ));
    }
    candidates.push((
        json!({
            "occurrence": occ_ref,
            "to_matrix": mat_4x4_flat,
            "move_grounded": true
        }),
        "4x4",
    ));
    candidates.push((
        json!({
            "occurrence": occ_ref,
            "to_matrix": mat_3x4_rows,
            "move_grounded": true
        }),
        "3x4",
    ));

    let mut last_err: Option<String> = None;
    for (payload, mode_tag) in candidates {
        match run_cmd("occurrence.move", payload) {
            Ok(_) => {
                if commit_capture {
                    capture_positions_once();
                    log::log(
                        Level::Info,
                        &tr!(
                            format!("[IFX 배치 확정] occ={occ_ref}, 모드={mode_tag}"),
                            format!("[IFX Pose Committed] occ={occ_ref}, mode={mode_tag}")
                        ),
                    );
                }
                return true;
            }
            Err(e) => {
                last_err = Some(format!("{mode_tag}: {e:?}"));
            }
        }
    }

    log::log(
        Level::Warn,
        &tr!(
            format!(
                "[IFX] occurrence.move 실패(occ={occ_ref}): {}",
                last_err.unwrap_or_else(|| "unknown".to_string())
            ),
            format!(
                "[IFX] occurrence.move failed (occ={occ_ref}): {}",
                last_err.unwrap_or_else(|| "unknown".to_string())
            )
        ),
    );
    false
}

pub(crate) fn move_occurrence_to_pose(
    occ_ref: &Value,
    origin: [f64; 3],
    inward_dir: [f64; 3],
    commit_capture: bool,
) -> bool {
    move_occurrence_to_pose_ex(occ_ref, None, origin, inward_dir, commit_capture)
}

/// `solid.move` 3D 강체 행렬 폴백:
/// `occurrence.move`가 거부되거나 어셈블리 컴포넌트 OFF 상태에서 경사면 볼트·와셔·너트를
/// 로컬 (0,0,0)/-Z에서 정확한 3D 경사 위치와 각도로 직접 이동·회전시킵니다.
pub(crate) fn move_bodies_to_pose_3d(
    bodies: &[String],
    origin: [f64; 3],
    inward_dir: [f64; 3],
    feat_name: &str,
) -> bool {
    let unique_bodies: Vec<&str> = bodies
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    if unique_bodies.is_empty() {
        return false;
    }

    let mat_4x4_flat = build_pose_matrix_row_major(origin, inward_dir);
    let mat_3x4_flat = build_pose_matrix_3x4_flat(origin, inward_dir);
    let mat_3x4_rows = build_pose_matrix_3x4_rows(origin, inward_dir);

    let payloads = [
        json!({ "bodies": unique_bodies, "matrix": mat_4x4_flat }),
        json!({ "bodies": unique_bodies, "matrix": mat_3x4_flat }),
        json!({ "bodies": unique_bodies, "matrix": mat_3x4_rows }),
    ];

    let mut last_err: Option<String> = None;
    for pl in payloads {
        match run_named_cmd("solid.move", pl, feat_name) {
            Ok(_) => {
                log::log(
                    Level::Info,
                    &tr!(
                        format!("[IFX solid.move 3D 배치] 바디 {}개 경사면 정렬 완료", unique_bodies.len()),
                        format!("[IFX solid.move 3D Pose] Aligned {} bodies to inclined face", unique_bodies.len())
                    ),
                );
                return true;
            }
            Err(e) => {
                last_err = Some(format!("{e:?}"));
            }
        }
    }

    log::log(
        Level::Warn,
        &tr!(
            format!(
                "[IFX] solid.move 3D 폴백 실패: {}",
                last_err.unwrap_or_else(|| "unknown".to_string())
            ),
            format!(
                "[IFX] solid.move 3D fallback failed: {}",
                last_err.unwrap_or_else(|| "unknown".to_string())
            )
        ),
    );
    false
}

/// FastenerRecord의 파라미터와 좌표를 바탕으로 현재 활성 컴포넌트 안에 볼트·와셔·너트 솔리드를 생성합니다.
pub(crate) fn build_fastener_solids(
    rec: &FastenerRecord,
    run_id: u32,
    is_auto_rec: bool,
) -> Result<(String, Vec<String>, String), PluginError> {
    let spec = find_fastener(&rec.size)
        .ok_or_else(|| invalid_input("size", tr!(format!("지원하지 않는 규격: {}", rec.size), format!("Unsupported nominal size: {}", rec.size))))?;
    let axis = Axis::from_code(&rec.axis);
    let ax_i = axis.idx();
    let dir_sign = rec.dir_sign;
    let pos = apply_flip_uv(rec.origin, axis, rec.flip_u, rec.flip_v);
    let surface_a = pos[ax_i];
    let a_at = |s: f64| -> f64 { surface_a + dir_sign * s };

    let is_set_screw = rec.head_type == "set_screw";
    let is_eyebolt = rec.head_type == "eyebolt";
    let is_dowel_pin = rec.head_type == "dowel_pin";
    let is_stud = rec.head_type == "stud";
    let ring_rot_90 = rec.eye_ring_rot == "90";

    let top_w_mode = effective_top_washer_mode(&rec.head_type, &rec.top_washer);
    let bot_w_mode = effective_bottom_washer_mode(&rec.assembly_type, &rec.head_type, &rec.bottom_washer);
    let nut_t = if rec.assembly_type == "through" && !is_set_screw && !is_dowel_pin {
        nut_height(&rec.nut_type, spec)
    } else {
        0.0
    };
    let eff_pitch = effective_pitch(spec, &rec.pitch_series);
    let (_, _, lpw_t) = large_washer_dims(spec);
    let top_plain_t = if matches!(top_w_mode, "large_plain" | "large_plain_spring") {
        lpw_t
    } else {
        spec.pw_t
    };

    let ctag = coord_tag(pos);
    let init_uid = format!(
        "IFX_R{}_{}_{}_{}_{}x{:.0}",
        run_id, rec.entity_tag, ctag, rec.head_type, spec.name, rec.bolt_len
    );
    let body_prefix = if is_auto_rec {
        format!("IFX_{}x{:.0}_AUTO_{}_R{}", spec.name, rec.bolt_len, rec.entity_tag, run_id)
    } else {
        format!("IFX_{}x{:.0}_{}_R{}", spec.name, rec.bolt_len, rec.entity_tag, run_id)
    };

    let s_pw_top = rec.cb_recess;
    let s_sw_top = if matches!(top_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
        s_pw_top - top_plain_t
    } else {
        s_pw_top
    };
    let s_head_seat = if matches!(top_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
        s_sw_top - spec.sw_t
    } else {
        s_sw_top
    };

    let stud_top_nut_h = if is_stud {
        let nt = if rec.nut_type != "none" { nut_height(&rec.nut_type, spec) } else { spec.nut1_m };
        nt.max(spec.nut1_m)
    } else {
        0.0
    };
    let stud_top_ext = if is_stud {
        stud_top_nut_h + 2.0 * eff_pitch
    } else {
        0.0
    };

    let bolt_body_base = format!("{body_prefix}_{}", rec.head_type);
    let shank_len = if rec.head_type == "csk" {
        (rec.bolt_len - spec.csk_k).max(1.0)
    } else {
        rec.bolt_len
    };
    let s_shank_start = if rec.head_type == "csk" {
        spec.csk_k
    } else if is_set_screw || is_eyebolt || is_dowel_pin {
        0.0
    } else if is_stud {
        s_head_seat - stud_top_ext
    } else {
        s_head_seat
    };
    let s_shank_end = if is_stud {
        s_head_seat + shank_len
    } else {
        s_shank_start + shank_len
    };

    let tip_ch = if !is_eyebolt && rec.include_chamfer {
        let c = if is_dowel_pin {
            (spec.d * 0.14).clamp(0.4, 2.5)
        } else {
            (eff_pitch * 0.65).min(shank_len * 0.18).max(0.35)
        };
        if shank_len > c + 1.0 { c } else { 0.0 }
    } else {
        0.0
    };
    let set_top_ch = if (is_set_screw || is_dowel_pin || is_stud) && rec.include_chamfer {
        let c = if is_dowel_pin {
            (spec.d * 0.14).clamp(0.4, 2.5)
        } else if is_stud {
            (eff_pitch * 0.65).clamp(0.35, 2.0)
        } else {
            let radial_margin = ((spec.d - spec.set_s * 1.155) * 0.35).max(0.0);
            (eff_pitch * 0.4).min(radial_margin).min(0.8)
        };
        if c >= 0.15 && shank_len > tip_ch + c + 1.0 { c } else { 0.0 }
    } else {
        0.0
    };
    let thread_tip_ch = if is_eyebolt {
        (spec.pitch * 0.65).min(shank_len * 0.2).max(0.4)
    } else {
        tip_ch
    };
    let s_cyl_start = if rec.head_type == "csk" {
        // 접시머리 원뿔 바닥(s=csk_k)과 축 상단이 0.05mm 겹치도록 확장해 공면 Boolean 실패 방지
        (s_shank_start - 0.05).max(0.1)
    } else {
        s_shank_start + set_top_ch
    };
    let s_cyl_end = s_shank_end - tip_ch;
    let s_thread_cyl_end = (s_shank_end - thread_tip_ch).max(s_cyl_start + 0.5);

    let (bolt_body, uid) = if is_eyebolt {
        make_eyebolt_body(
            axis,
            pos,
            surface_a,
            dir_sign,
            shank_len,
            spec,
            ring_rot_90,
            rec.include_chamfer,
            &bolt_body_base,
            &init_uid,
        )?
    } else {
        let (bb_opt, fid_opt) = make_cyl_axis(
            axis,
            pos,
            a_at(s_cyl_start),
            a_at(s_cyl_end),
            spec.d,
            "new",
            Some(&bolt_body_base),
            None,
            &format!("{init_uid} Shank"),
        )?;
        let bb = bb_opt.unwrap_or_else(|| bolt_body_base.clone());
        let u = fid_opt
            .map(|f| format!("IFX_F{f}"))
            .unwrap_or_else(|| init_uid.clone());
        let bolt_target = [bb.clone()];

        // 볼트 끝 45° 표준 모따기 (KS/JIS 나사부 선단 챔퍼)
        if tip_ch > 0.0 {
            let d_tip = (spec.d - 2.0 * tip_ch).max(spec.d * 0.65);
            let (tip_r_min, tip_r_max) = if dir_sign < 0.0 {
                (d_tip * 0.5, spec.d * 0.5)
            } else {
                (spec.d * 0.5, d_tip * 0.5)
            };
            let _ = make_cone_axis(
                axis,
                pos,
                a_at(s_cyl_end - 0.05),
                a_at(s_shank_end),
                tip_r_min,
                tip_r_max,
                "join",
                &bolt_target,
                &format!("{u} TipChamfer"),
            );
        }
        // 무두렌치볼트 상단 드라이브 끝 45° 모따기
        if set_top_ch > 0.0 {
            let d_top = (spec.d - 2.0 * set_top_ch).max(spec.d * 0.72);
            let (top_r_min, top_r_max) = if dir_sign < 0.0 {
                (spec.d * 0.5, d_top * 0.5)
            } else {
                (d_top * 0.5, spec.d * 0.5)
            };
            let _ = make_cone_axis(
                axis,
                pos,
                a_at(s_shank_start),
                a_at(s_cyl_start + 0.05),
                top_r_min,
                top_r_max,
                "join",
                &bolt_target,
                &format!("{u} TopChamfer"),
            );
        }

        match rec.head_type.as_str() {
            "hex" => {
                make_hex_axis(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.hex_k), spec.hex_s, "join", None, Some(&bb), &format!("{u} Head"))?;
                if rec.include_chamfer && axis == Axis::Z {
                    apply_hex_chamfer_z(&bb, pos, a_at(s_head_seat - spec.hex_k), spec.hex_k, spec.hex_s, dir_sign < 0.0, &format!("{u} Head"));
                }
            }
            "flange" => {
                make_hex_axis(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.flg_k), spec.flg_s, "join", None, Some(&bb), &format!("{u} Head"))?;
                let _ = make_cyl_axis(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.flg_c), spec.flg_dc, "join", None, Some(&bolt_target), &format!("{u} Flange"))?;
                let cone_h = (spec.flg_k * 0.35).max(0.5);
                let (r_min, r_max) = if dir_sign < 0.0 {
                    (spec.flg_dc / 2.0, spec.flg_s / 2.0)
                } else {
                    (spec.flg_s / 2.0, spec.flg_dc / 2.0)
                };
                make_cone_axis(axis, pos, a_at(s_head_seat - spec.flg_c), a_at(s_head_seat - spec.flg_c - cone_h), r_min, r_max, "join", &bolt_target, &format!("{u} FlangeCone"))?;
                if rec.include_chamfer && axis == Axis::Z {
                    apply_hex_chamfer_z(&bb, pos, a_at(s_head_seat - spec.flg_k), spec.flg_k * 0.6, spec.flg_s, dir_sign < 0.0, &format!("{u} Head"));
                }
            }
            "socket" | "low" | "ultralow" => {
                let (dk, k, s_hex, t_hex) = match rec.head_type.as_str() {
                    "low" => (spec.low_dk, spec.low_k, spec.low_s, spec.low_t),
                    "ultralow" => (spec.ulow_dk, spec.ulow_k, spec.ulow_s, spec.ulow_t),
                    _ => (spec.shcs_dk, spec.shcs_k, spec.shcs_s, spec.shcs_t),
                };
                let radial_margin = ((dk - s_hex * 1.155) * 0.42).max(0.0);
                let head_ch = if rec.include_chamfer {
                    (k * 0.12).min(radial_margin).min(1.5)
                } else {
                    0.0
                };
                if head_ch >= 0.18 && k > head_ch + 0.35 {
                    let k_cyl = k - head_ch;
                    let _ = make_cyl_axis(axis, pos, a_at(s_head_seat), a_at(s_head_seat - k_cyl), dk, "join", None, Some(&bolt_target), &format!("{u} Head"))?;
                    let r_base = dk * 0.5;
                    let r_top = (dk * 0.5 - head_ch).max(s_hex * 0.58);
                    let (ch_r_min, ch_r_max) = if dir_sign < 0.0 {
                        (r_base, r_top)
                    } else {
                        (r_top, r_base)
                    };
                    let _ = make_cone_axis(
                        axis,
                        pos,
                        a_at(s_head_seat - k_cyl + 0.03),
                        a_at(s_head_seat - k),
                        ch_r_min,
                        ch_r_max,
                        "join",
                        &bolt_target,
                        &format!("{u} HeadChamfer"),
                    );
                } else {
                    let _ = make_cyl_axis(axis, pos, a_at(s_head_seat), a_at(s_head_seat - k), dk, "join", None, Some(&bolt_target), &format!("{u} Head"))?;
                }
                make_hex_axis(axis, pos, a_at(s_head_seat - k - 0.5), a_at(s_head_seat - k + t_hex), s_hex, "cut", None, Some(&bb), &format!("{u} HexSocket"))?;
            }
            "button" => {
                make_domed_head(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.btn_k), dir_sign, spec.btn_dk, spec.btn_k, 0.28, &bb, &u)?;
                make_hex_axis(axis, pos, a_at(s_head_seat - spec.btn_k - 0.5), a_at(s_head_seat - spec.btn_k + spec.btn_t), spec.btn_s, "cut", None, Some(&bb), &format!("{u} HexSocket"))?;
            }
            "pan" => {
                make_domed_head(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.pan_k), dir_sign, spec.pan_dk, spec.pan_k, 0.58, &bb, &u)?;
                cut_drive_recess(axis, pos, a_at(s_head_seat - spec.pan_k), dir_sign, spec.pan_dk, spec.pan_k * 0.52, &rec.drive_type, spec, spec.btn_s, &bb, &u)?;
            }
            "truss" => {
                make_domed_head(axis, pos, a_at(s_head_seat), a_at(s_head_seat - spec.truss_k), dir_sign, spec.truss_dk, spec.truss_k, 0.22, &bb, &u)?;
                cut_drive_recess(axis, pos, a_at(s_head_seat - spec.truss_k), dir_sign, spec.truss_dk, spec.truss_k * 0.55, &rec.drive_type, spec, spec.btn_s, &bb, &u)?;
            }
            "csk" => {
                let (r_min, r_max) = if dir_sign < 0.0 {
                    (spec.d / 2.0, spec.csk_dk / 2.0)
                } else {
                    (spec.csk_dk / 2.0, spec.d / 2.0)
                };
                make_cone_axis(axis, pos, a_at(0.0), a_at(spec.csk_k), r_min, r_max, "join", &bolt_target, &format!("{u} Head"))?;
                cut_drive_recess(axis, pos, a_at(0.0), dir_sign, spec.csk_dk, spec.csk_k * 0.58, &rec.drive_type, spec, spec.btn_s, &bb, &u)?;
            }
            "set_screw" => {
                let drv = if rec.drive_type == "slotted" { "slotted" } else { "hex_socket" };
                cut_drive_recess(axis, pos, a_at(0.0), dir_sign, spec.d, spec.set_t.min(shank_len * 0.45), drv, spec, spec.set_s, &bb, &u)?;
            }
            "dowel_pin" | "stud" => {}
            other => return Err(invalid_input("head_type", tr!(format!("알 수 없는 볼트 종류: {other}"), format!("Unknown bolt/screw type: {other}")))),
        }
        (bb, u)
    };

    // 나사산 적용 (SolidCraft v0.71.0 규격: 보통/세목 나사 + 왼나사 hand 지원)
    if rec.thread_mode != "none" && !is_dowel_pin {
        let is_full_thread = rec.thread_mode == "full" || is_set_screw || is_eyebolt || is_stud;
        let cyl_len = (s_thread_cyl_end - s_cyl_start).max(1.0);
        let t_len = if is_full_thread {
            cyl_len
        } else {
            (std_thread_length(spec.d, shank_len) - thread_tip_ch).clamp(1.0, cyl_len)
        };
        let a_near_tip = a_at(s_thread_cyl_end - (t_len * 0.35).clamp(0.5, 3.0));
        let face_pt = match axis {
            Axis::Z => [pos[0] + spec.d / 2.0, pos[1], a_near_tip],
            Axis::X => [a_near_tip, pos[1] + spec.d / 2.0, pos[2]],
            Axis::Y => [pos[0] + spec.d / 2.0, a_near_tip, pos[2]],
        };
        let thread_feat = format!("{uid} Thread");
        let face_sel = json!([{ "body": bolt_body, "point": face_pt }]);
        let desig = thread_designation_str(spec, &rec.pitch_series);
        let series = if rec.pitch_series.eq_ignore_ascii_case("fine") && desig.contains('x') {
            "iso_metric_fine"
        } else {
            "iso_metric_coarse"
        };
        let hand_str = if rec.thread_hand.eq_ignore_ascii_case("left") { "left" } else { "right" };
        let build_thread_payload = |modeled: bool| {
            let mut pl = if is_full_thread || t_len >= cyl_len - 0.5 {
                json!({
                    "faces": face_sel,
                    "series": series,
                    "designation": desig,
                    "extent": "full",
                    "modeled": modeled
                })
            } else {
                json!({
                    "faces": face_sel,
                    "series": series,
                    "designation": desig,
                    "extent": "length",
                    "length": t_len,
                    "modeled": modeled
                })
            };
            if hand_str == "left" {
                pl["hand"] = json!("left");
            }
            pl
        };
        if run_named_cmd("solid.thread", build_thread_payload(true), &thread_feat).is_err() {
            if let Err(e) = run_named_cmd("solid.thread", build_thread_payload(false), &thread_feat) {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX] 나사산(solid.thread) 생략됨: {e:?}"),
                        format!("[IFX] Thread modeling (solid.thread) skipped: {e:?}")
                    ),
                );
            }
        }
    }

    // 상단 와셔 (+ 스터드볼트 상단 체결 너트)
    let mut top_washer_bodies: Vec<String> = Vec::new();
    let mut bot_washer_bodies: Vec<String> = Vec::new();
    let mut nut_body_opt: Option<String> = None;
    let ov = if rec.merge_set_body { 0.03 } else { 0.0 };

    if matches!(top_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
        let is_lg = matches!(top_w_mode, "large_plain" | "large_plain_spring");
        let (wid, wod, wt) = if is_lg {
            large_washer_dims(spec)
        } else {
            (spec.pw_id, spec.pw_od, spec.pw_t)
        };
        let b = make_washer_body(
            axis, pos, a_at(s_pw_top), a_at(s_pw_top - wt - ov),
            wid, wod, &format!("{body_prefix}_{}_Top", if is_lg { "LPW" } else { "PW" }), &format!("{uid} PWTop"),
        )?;
        top_washer_bodies.push(b);
    }
    if matches!(top_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
        let b = make_spring_washer_body(
            axis, pos, a_at(s_sw_top), a_at(s_sw_top - spec.sw_t - ov),
            spec.sw_id, spec.sw_od, &format!("{body_prefix}_SW_Top"), &format!("{uid} SWTop"),
        )?;
        top_washer_bodies.push(b);
    }
    if is_stud && stud_top_nut_h > 0.1 {
        let top_nt = if rec.nut_type != "none" { rec.nut_type.as_str() } else { "type1" };
        let nb = make_nut_body(
            axis, pos, a_at(s_head_seat), a_at(s_head_seat - stud_top_nut_h),
            spec, top_nt, rec.include_chamfer,
            &format!("{body_prefix}_TopNut_{top_nt}"), &format!("{uid} TopNut"),
        )?;
        top_washer_bodies.push(nb);
    }

    // 하단 와셔 및 너트
    if rec.assembly_type == "through" && !is_set_screw && !is_dowel_pin {
        let mut s_bot = rec.grip_t;
        if matches!(bot_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
            let is_lg = matches!(bot_w_mode, "large_plain" | "large_plain_spring");
            let (wid, wod, wt) = if is_lg {
                large_washer_dims(spec)
            } else {
                (spec.pw_id, spec.pw_od, spec.pw_t)
            };
            let s0 = s_bot;
            let s1 = s_bot + wt;
            let b = make_washer_body(
                axis, pos, a_at(s0), a_at(s1 + ov),
                wid, wod, &format!("{body_prefix}_{}_Bot", if is_lg { "LPW" } else { "PW" }), &format!("{uid} PWBot"),
            )?;
            bot_washer_bodies.push(b);
            s_bot = s1;
        }
        if matches!(bot_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
            let s0 = s_bot;
            let s1 = s_bot + spec.sw_t;
            let b = make_spring_washer_body(
                axis, pos, a_at(s0), a_at(s1 + ov),
                spec.sw_id, spec.sw_od, &format!("{body_prefix}_SW_Bot"), &format!("{uid} SWBot"),
            )?;
            bot_washer_bodies.push(b);
            s_bot = s1;
        }
        if rec.nut_type != "none" && nut_t > 0.1 {
            let b = make_nut_body(
                axis, pos, a_at(s_bot), a_at(s_bot + nut_t),
                spec, &rec.nut_type, rec.include_chamfer,
                &format!("{body_prefix}_Nut_{}", rec.nut_type), &uid,
            )?;
            nut_body_opt = Some(b);
        }
    }

    let mut ordered_merge: Vec<String> = Vec::new();
    for b in top_washer_bodies.iter().rev() {
        ordered_merge.push(b.clone());
    }
    if let Some(ref nb) = nut_body_opt {
        ordered_merge.push(nb.clone());
    }
    for b in bot_washer_bodies.iter().rev() {
        ordered_merge.push(b.clone());
    }

    let mut surviving_aux: Vec<String> = Vec::new();
    if rec.merge_set_body && !ordered_merge.is_empty() {
        for (m_i, aux) in ordered_merge.iter().enumerate() {
            if let Err(e) = run_named_cmd(
                "solid.combine",
                json!({ "target": bolt_body, "tools": [aux], "operation": "join" }),
                &format!("{uid} SetMerge{}", m_i + 1),
            ) {
                log::log(Level::Warn, &tr!(format!("[IFX] 세트 결합 건너뜀({aux}): {e:?}"), format!("[IFX] Set merge skipped ({aux}): {e:?}")));
                surviving_aux.push(aux.clone());
            }
        }
    } else {
        surviving_aux = ordered_merge;
    }

    let mut all_created_bodies = vec![bolt_body.clone()];
    all_created_bodies.extend(surviving_aux.iter().cloned());
    apply_fastener_finish(&all_created_bodies, &rec.head_type, &rec.finish);

    Ok((bolt_body, surviving_aux, uid))
}

/// 강종/표면처리 옵션(`finish`)을 SolidCraft 기본 재질(`material.assign`)과
/// Starter PBR 외관(`appearance.assign`) 쌍으로 해석합니다.
pub(crate) fn resolve_finish_material_appearance(
    head_type: &str,
    finish: &str,
) -> (&'static str, &'static str) {
    match finish {
        "scm435_black" => ("Steel", "starter.metal.titanium-matte"),
        "steel_zinc" => ("Steel", "starter.metal.silver-cool"),
        "sus304" => ("Stainless Steel", "starter.metal.stainless-soft-satin"),
        "brass" => ("Brass", "starter.metal.brass-champagne"),
        "titanium" => ("Titanium", "starter.metal.titanium-matte"),
        _ => match head_type {
            "socket" | "low" | "ultralow" | "set_screw" | "spring" => {
                ("Steel", "starter.metal.carbon-steel-polished")
            }
            _ => ("Stainless Steel", "starter.metal.stainless-soft-satin"),
        },
    }
}

pub(crate) fn apply_fastener_finish(bodies: &[String], head_type: &str, finish: &str) {
    if bodies.is_empty() {
        return;
    }
    let (mat_fallback, app) = resolve_finish_material_appearance(head_type, finish);
    // SolidCraft v0.70+ SI 공학 물성 카드(physical_card) 재질 생성/배정 (미지원 호스트에서는 기본 재질 폴백)
    let (card_name, density, e_pa, nu, color, desig) = match finish {
        "scm435_black" => ("SCM435 (12.9)", 7.85, 210.0e9, 0.29, "#2E3338", "JIS G 4053 SCM435 (12.9)"),
        "steel_zinc" => ("Carbon Steel (8.8)", 7.85, 205.0e9, 0.29, "#C5CCD3", "KS D 3503 / ISO 898-1 8.8"),
        "sus304" => ("SUS304 (A2-70)", 7.93, 193.0e9, 0.29, "#D8DDE2", "JIS G 4303 SUS304 (A2-70)"),
        "brass" => ("Brass (C3604)", 8.50, 100.0e9, 0.34, "#D4AF37", "JIS H 3250 C3604"),
        "titanium" => ("Ti-6Al-4V (Gr5)", 4.43, 114.0e9, 0.34, "#8E969E", "ASTM B348 Ti-6Al-4V"),
        _ => match head_type {
            "socket" | "low" | "ultralow" | "set_screw" | "spring" | "dowel_pin" => {
                ("SCM435 (12.9)", 7.85, 210.0e9, 0.29, "#363C42", "JIS G 4053 SCM435 (12.9)")
            }
            _ => ("SUS304 (A2-70)", 7.93, 193.0e9, 0.29, "#D8DDE2", "JIS G 4303 SUS304 (A2-70)"),
        },
    };
    let card = json!({
        "schema_version": 1,
        "designation": desig,
        "family": "metal",
        "sources": [{
            "id": "ks_jis_ref",
            "kind": "public_reference",
            "title": "KS / JIS Fastener Engineering Reference"
        }],
        "properties": [
            { "source_id": "ks_jis_ref", "data": { "kind": "density", "kg_m3": density * 1000.0 } },
            { "source_id": "ks_jis_ref", "data": { "kind": "elasticity", "model": { "symmetry": "isotropic", "young_modulus_pa": e_pa, "poisson_ratio": nu } } }
        ]
    });
    let _ = run_cmd(
        "material.create",
        json!({
            "name": card_name,
            "density_g_cm3": density,
            "color": color,
            "pbr": { "metallic": 0.90, "roughness": 0.32, "dielectric_ior": 1.50 },
            "physical_card": card
        }),
    );
    if run_cmd("material.assign", json!({ "material": card_name, "bodies": bodies })).is_err() {
        let _ = run_cmd("material.assign", json!({ "material": mat_fallback, "bodies": bodies }));
    }
    let _ = run_cmd("appearance.assign", json!({ "appearance": app, "bodies": bodies }));
}

/// 대상 바디명이 속한 어셈블리 occurrence ID(루트 바디이면 0)를 찾습니다.
pub(crate) fn find_occurrence_for_body(body_name: &str, comps: &[Value]) -> u64 {
    if body_name.is_empty() {
        return 0;
    }
    for c in comps {
        let has_body = c
            .get("bodies")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter().any(|b| {
                    b.as_str() == Some(body_name)
                        || b.get("name").and_then(|n| n.as_str()) == Some(body_name)
                })
            });
        if has_body {
            if let Some(oid) = c
                .get("occurrence")
                .or_else(|| c.get("occurrence_id"))
                .and_then(extract_occurrence_id_u64)
                .or_else(|| {
                    c.get("occurrences")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(extract_occurrence_id_u64)
                })
            {
                return oid;
            }
        }
    }
    0
}

/// SolidCraft v0.71.0 어셈블리 조인트 자동 연동 (`joint.as_built(rigid)` + `joint.rigid_group`):
/// - 모재(호스트 occurrence 또는 루트 0)와 볼트 occurrence를 강체 조인트로 묶어 모재 이동/수정 시 자동 추종
/// - 동일 세트의 볼트·와셔·너트를 `joint.rigid_group`으로 일체화
pub(crate) fn bind_fastener_set_joints(
    host_occ: u64,
    bolt_occ: u64,
    aux_occs: &[u64],
    seat_pt: [f64; 3],
    _inward_vec: [f64; 3],
    joint_name: &str,
) -> bool {
    if bolt_occ == 0 || host_occ == bolt_occ {
        return false;
    }
    let res = run_cmd(
        "joint.as_built",
        json!({
            "type": "rigid",
            "a": host_occ,
            "b": bolt_occ,
            "at": { "point": seat_pt },
            "name": joint_name
        }),
    );
    if res.is_err() {
        return false;
    }
    if !aux_occs.is_empty() {
        let mut group: Vec<u64> = Vec::with_capacity(aux_occs.len() + 1);
        group.push(bolt_occ);
        for &a in aux_occs {
            if a > 0 && !group.contains(&a) {
                group.push(a);
            }
        }
        if group.len() >= 2 {
            let _ = run_cmd("joint.rigid_group", json!({ "occurrences": group }));
        }
    }
    true
}

/// SolidCraft v0.70+ `storage@0.1` 도면 내 IFX 구조화 저장소 읽기.
pub(crate) fn load_ifx_storage() -> Option<Value> {
    let res = run_cmd("storage.get", json!({})).ok()?;
    let doc = res.get("document")?;
    if doc.is_null() { None } else { Some(doc.clone()) }
}

/// SolidCraft v0.70+ `storage@0.1` 도면 내 IFX 구조화 저장소에 RFC 7396 병합 패치 기록.
pub(crate) fn save_ifx_storage_patch(patch: Value, is_preview: bool) {
    if is_preview {
        return;
    }
    if run_cmd("storage.patch", json!({ "patch": patch })).is_err() {
        let _ = run_cmd("storage.set", json!({ "document": patch }));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_bolt_len(
    spec: &FastenerSpec,
    assembly_type: &str,
    head_type: &str,
    length_mode: &str,
    manual_length: f64,
    grip_t: f64,
    cb_recess: f64,
    top_washer: &str,
    bottom_washer: &str,
    nut_type: &str,
    tap_depth_factor: f64,
) -> f64 {
    let is_set_screw = head_type == "set_screw";
    let is_eyebolt = head_type == "eyebolt";
    let is_dowel_pin = head_type == "dowel_pin";
    let top_w_mode = effective_top_washer_mode(head_type, top_washer);
    let bot_w_mode = effective_bottom_washer_mode(assembly_type, head_type, bottom_washer);
    let top_w_t = washer_stack_thickness(top_w_mode, spec);
    let bot_w_t = washer_stack_thickness(bot_w_mode, spec);
    let nut_t = if assembly_type == "through" && !is_set_screw && !is_dowel_pin {
        nut_height(nut_type, spec)
    } else {
        0.0
    };
    let eff_grip = (grip_t - cb_recess).max(1.0);

    if length_mode == "manual" {
        manual_length
    } else if is_eyebolt {
        spec.eye_l
    } else if is_dowel_pin {
        snap_std_length((grip_t * 0.92).max(spec.d * 2.0))
    } else if is_set_screw {
        snap_std_length((spec.d * tap_depth_factor).min(grip_t).max(spec.d))
    } else {
        let req = if assembly_type == "through" {
            eff_grip + top_w_t + bot_w_t + nut_t + 2.5 * spec.pitch
        } else {
            eff_grip + top_w_t + (spec.d * tap_depth_factor)
        };
        snap_std_length(req)
    }
}

pub(crate) fn compute_bolt_len_for_record(rec: &FastenerRecord) -> f64 {
    let spec = find_fastener(&rec.size).unwrap_or_else(|| find_fastener("M8").unwrap());
    compute_bolt_len(
        spec,
        &rec.assembly_type,
        &rec.head_type,
        &rec.length_mode,
        rec.manual_length,
        rec.grip_t,
        rec.cb_recess,
        &rec.top_washer,
        &rec.bottom_washer,
        &rec.nut_type,
        rec.tap_depth_factor,
    )
}
