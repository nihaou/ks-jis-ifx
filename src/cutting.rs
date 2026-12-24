//! 카운터보어 규격 계산, 경사면 네이티브 절삭 및 3D 임시 툴 홀·블라인드 탭 가공

use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::PluginError;
use serde_json::{json, Value};
use std::collections::HashMap;
use crate::specs::FastenerSpec;
use crate::fastener::{activate_root_or_path, comp_ref_json, create_and_activate_component, make_cone_axis, make_cyl_axis, move_occurrence_to_pose, washer_stack_thickness};
use crate::geom::{Axis, dist3, parse_vec3, vec_cross, vec_dot, vec_neg, vec_norm};
use crate::{invalid_input, run_cmd, run_named_cmd};
use crate::selection::{BodyFaceInfo, SketchPlaneFrame, frame_from_origin_normal, get_body_faces_cached, parse_plane_frame_from_value};

pub(crate) struct CounterboreCalc {
    pub(crate) base_d: f64,
    pub(crate) dia_extra: f64,
    pub(crate) final_d: f64,
    pub(crate) base_h: f64,
    pub(crate) top_w_t: f64,
    pub(crate) depth_extra: f64,
    pub(crate) final_h: f64,
    pub(crate) clamped: bool,
    pub(crate) washer_label: &'static str,
}

/// 방안 A: 상단 와셔 선택(없음 / 스프링와셔 / 평와셔 / 평+스프링)에 따른
/// KS/JIS 표준 카운터보어 지름·깊이와 사용자 추가 여유(지름·깊이)를 계산합니다.
pub(crate) fn calc_counterbore_spec(
    spec: &FastenerSpec,
    head_type: &str,
    top_w_mode: &str,
    cb_dia_extra: f64,
    cb_depth_extra: f64,
    has_bottom_face: bool,
    grip_t: f64,
) -> CounterboreCalc {
    let (base_d, washer_label) = match top_w_mode {
        "plain" => (spec.cb_d_pw, tr!("평와셔", "Plain W")),
        "spring" => (spec.cb_d_sw, tr!("스프링와셔", "Spring W")),
        "plain_spring" => (spec.cb_d_pw, tr!("평+스프링", "Plain+Spring W")),
        _ => (spec.cb_d, tr!("와셔없음", "No Washer")),
    };
    let dia_extra = cb_dia_extra.max(0.0);
    let final_d = base_d + dia_extra;

    let base_h = if head_type == "low" {
        spec.low_cb_h
    } else {
        spec.cb_h
    };
    let top_w_t = washer_stack_thickness(top_w_mode, spec);
    let depth_extra = cb_depth_extra.max(0.0);
    let req_h = base_h + top_w_t + depth_extra;
    let (final_h, clamped) = if has_bottom_face {
        let cap = (grip_t - 1.5).max(1.0);
        if req_h > cap + 0.01 {
            (cap, true)
        } else {
            (req_h, false)
        }
    } else {
        (req_h, false)
    };
    CounterboreCalc {
        base_d,
        dia_extra,
        final_d,
        base_h,
        top_w_t,
        depth_extra,
        final_h,
        clamped,
        washer_label,
    }
}

pub(crate) fn format_cb_preview_line(
    spec: &FastenerSpec,
    head_type: &str,
    top_w_mode: &str,
    cb_dia_extra: f64,
    cb_depth_extra: f64,
    has_bottom_face: bool,
    grip_t: f64,
) -> (f64, f64, String) {
    let c = calc_counterbore_spec(
        spec,
        head_type,
        top_w_mode,
        cb_dia_extra,
        cb_depth_extra,
        has_bottom_face,
        grip_t,
    );
    let dia_desc = if c.dia_extra > 0.01 {
        tr!(
            format!("지름 {:.1}+여유{:.1}", c.base_d, c.dia_extra),
            format!("Dia {:.1}+{:.1}", c.base_d, c.dia_extra)
        )
    } else {
        tr!(
            format!("지름표준 {:.1}", c.base_d),
            format!("Std Dia {:.1}", c.base_d)
        )
    };
    let mut depth_parts: Vec<String> = vec![tr!(
        format!("깊이 {:.1}", c.base_h),
        format!("Depth {:.1}", c.base_h)
    )];
    if c.top_w_t > 0.01 {
        depth_parts.push(tr!(
            format!("와셔{:.1}", c.top_w_t),
            format!("W{:.1}", c.top_w_t)
        ));
    }
    if c.depth_extra > 0.01 {
        depth_parts.push(tr!(
            format!("여유{:.1}", c.depth_extra),
            format!("+{:.1}", c.depth_extra)
        ));
    }
    let clamp_note = if c.clamped {
        tr!(" · 하판두께제한", " · Clamped by plate")
    } else {
        ""
    };
    let depth_joined = depth_parts.join("+");
    let text = tr!(
        format!(
            "Ø{:.1} × 깊이 {:.1}mm ({} {} · {} / {}{})",
            c.final_d, c.final_h, spec.name, c.washer_label, dia_desc, depth_joined, clamp_note
        ),
        format!(
            "Ø{:.1} x Depth {:.1}mm ({} {} · {} / {}{})",
            c.final_d, c.final_h, spec.name, c.washer_label, dia_desc, depth_joined, clamp_note
        )
    );
    (c.final_d, c.final_h, text)
}

fn park_tool_occurrence(occ: &Value) {
    let parked = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, -100000.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let _ = run_cmd("occurrence.move", json!({ "occurrence": occ, "to_matrix": parked }));
}

/// 3D 임시 절삭 툴 컴포넌트를 `component.delete`로 즉시 정리합니다.
/// 삭제에 실패하고 툴 바디가 아직 남아 있는 경우에만 모델 외곽으로 격리합니다.
fn cleanup_tool_component(comp_id: &str, comp_name: &str, occ: &Value, body_consumed: bool) {
    let deleted = (!comp_id.is_empty()
        && run_cmd("component.delete", json!({ "component": comp_ref_json(comp_id) })).is_ok())
        || (!comp_name.is_empty()
            && comp_name != comp_id
            && run_cmd("component.delete", json!({ "component": comp_name })).is_ok());

    if !deleted && !body_consumed {
        log::log(
            Level::Warn,
            &tr!(
                format!("[IFX] 임시 툴 컴포넌트 삭제 건너뜀({comp_name}), 외곽으로 격리합니다."),
                format!("[IFX] Temp tool component delete skipped ({comp_name}); parking outside model.")
            ),
        );
        park_tool_occurrence(occ);
    }
}

/// 임의의 경사 평면 위에서 루트 활성 컨텍스트로 직접 스케치(`sketch.create`) + `solid.extrude(cut)`을 실행해
/// 메인 홀과 카운터보어/카운터싱크를 네이티브 절삭합니다. (SolidCraft 0.51.2 규격 준수)
/// - 1순위: 커스텀 3D 평면 `{"plane": {"origin": ..., "x_dir": ..., "y_dir": ...}}` (표면 바깥 2mm 오프셋으로 공면 간섭·홀 공백 회피)
/// - 2순위: 유한 3D 월드 좌표 면 참조 `{"plane": {"face": [x, y, z]}}` (및 `{face, body, index}` 형제 형식)
///
/// 반환: `(main_ok, cb_or_csk_ok)` — 단계별 성공 여부를 분리해 중복 절삭을 방지합니다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cut_hole_on_inclined_face_native(
    pos: [f64; 3],
    inward_vec: [f64; 3],
    hole_d: f64,
    hole_depth: f64,
    is_blind: bool,
    drill_tip_h: f64,
    cb_d_opt: Option<(f64, f64)>,      // (diameter, depth)
    csk_opt: Option<(f64, f64, f64)>, // (r_bottom, r_top, depth)
    tb_target: &str,
    explicit_top_face: Option<&Value>,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
    hole_uid: &str,
) -> (bool, bool) {
    let needs_cb_or_csk = cb_d_opt.map(|(_, d)| d > 0.1).unwrap_or(false)
        || csk_opt.map(|(_, _, h)| h > 0.1).unwrap_or(false);
    let Some(n) = vec_norm(inward_vec) else {
        return (false, !needs_cb_or_csk);
    };

    // 경사면 법선 n(판재 안쪽 방향)에 대한 오른손 직교 기저 (u x v = +n)
    let ref_v = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u_tan = vec_norm(vec_cross(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v_tan = vec_norm(vec_cross(n, u_tan)).unwrap_or([0.0, 1.0, 0.0]);

    // 1) tb_target 위에서 법선이 ±n과 평행하고 pos와 가장 가까운 경사 평면 탐색
    let faces = get_body_faces_cached(tb_target, face_cache);
    let mut best_face: Option<(f64, BodyFaceInfo)> = None;
    for f in faces {
        if f.is_cylindrical {
            continue;
        }
        let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
            continue;
        };
        let align = vec_dot(fnorm, n).abs();
        if align < 0.985 {
            continue;
        }
        let dv = [pos[0] - fref[0], pos[1] - fref[1], pos[2] - fref[2]];
        let pdist = vec_dot(dv, fnorm).abs();
        if pdist <= 25.0 {
            let dir_bonus = if vec_dot(fnorm, vec_neg(n)) > 0.985 { 0.0 } else { 2.0 };
            let score = pdist + dir_bonus;
            if best_face.as_ref().map(|(bs, _)| score < *bs).unwrap_or(true) {
                best_face = Some((score, f.clone()));
            }
        }
    }

    // 2) `sketch.create { plane: { face: [x, y, z] } }`용 유한 3D 월드 좌표 후보 수집
    //    (홀을 뚫은 직후에도 pos 공백을 피할 수 있도록 실제 솔리드 면 위 점을 우선 배치)
    let mut face_world_pts: Vec<[f64; 3]> = Vec::new();
    let mut push_wpt = |pt: [f64; 3]| {
        if pt[0].is_finite()
            && pt[1].is_finite()
            && pt[2].is_finite()
            && !face_world_pts.iter().any(|p| dist3(*p, pt) < 0.25)
        {
            face_world_pts.push(pt);
        }
    };

    if let Some(raw_f) = explicit_top_face {
        if raw_f.get("body").and_then(|v| v.as_str()) == Some(tb_target) {
            if let Some(p) = raw_f.get("point").and_then(parse_vec3) {
                push_wpt(p);
            }
        }
    }
    let best_face_idx: Option<u64> = best_face
        .as_ref()
        .map(|(_, bf)| bf.explicit_index.unwrap_or(bf.arr_index as u64));
    if let Some((_, ref bf)) = best_face {
        if let Some(p) = bf.point {
            push_wpt(p);
        }
        if let Some(c) = bf.centroid {
            push_wpt(c);
        }
    }
    let max_d = cb_d_opt.map(|(d, _)| d).unwrap_or(hole_d).max(hole_d);
    let r_probe = max_d * 0.5 + 1.5;
    push_wpt([
        pos[0] + u_tan[0] * r_probe,
        pos[1] + u_tan[1] * r_probe,
        pos[2] + u_tan[2] * r_probe,
    ]);
    push_wpt([
        pos[0] - u_tan[0] * r_probe,
        pos[1] - u_tan[1] * r_probe,
        pos[2] - u_tan[2] * r_probe,
    ]);
    push_wpt([
        pos[0] + v_tan[0] * r_probe,
        pos[1] + v_tan[1] * r_probe,
        pos[2] + v_tan[2] * r_probe,
    ]);
    push_wpt(pos);

    // 단일 원형 프로파일을 경사 평면에 스케치해 tb_target 안쪽으로 extrude-cut 실행
    let extrude_circle_cut =
        |dia: f64, depth: f64, taper_deg: Option<f64>, lead_out: f64, tag: &str| -> bool {
            if dia <= 0.1 || depth <= 0.05 {
                return false;
            }
            let sk_name = format!("{hole_uid}_{tag}_Sk");

            // 1순위: 커스텀 3D 평면 (u_tan x v_tan = +n, 표면 바깥 lead_out 만큼 이동)
            let custom_origin = [
                pos[0] - lead_out * n[0],
                pos[1] - lead_out * n[1],
                pos[2] - lead_out * n[2],
            ];
            let mut plane_candidates: Vec<(Value, SketchPlaneFrame)> = Vec::new();
            let custom_frame = SketchPlaneFrame {
                origin: custom_origin,
                x_dir: u_tan,
                y_dir: v_tan,
                normal: n,
            };
            plane_candidates.push((
                json!({
                    "plane": {
                        "origin": custom_origin,
                        "x_dir": u_tan,
                        "y_dir": v_tan
                    }
                }),
                custom_frame,
            ));

            // 2순위: 유한 3D 월드 좌표 배열 [x, y, z] 면 부착 (SolidCraft 0.51.2 공식 형식)
            let fallback_face_frame = frame_from_origin_normal(pos, vec_neg(n)).unwrap_or(SketchPlaneFrame {
                origin: pos,
                x_dir: u_tan,
                y_dir: vec_neg(v_tan),
                normal: vec_neg(n),
            });
            for wpt in &face_world_pts {
                plane_candidates.push((
                    json!({ "plane": { "face": [wpt[0], wpt[1], wpt[2]] } }),
                    fallback_face_frame.clone(),
                ));
                if let Some(fidx) = best_face_idx {
                    plane_candidates.push((
                        json!({
                            "plane": {
                                "face": [wpt[0], wpt[1], wpt[2]],
                                "body": tb_target,
                                "index": fidx,
                                "fixed": true
                            }
                        }),
                        fallback_face_frame.clone(),
                    ));
                }
            }

            let mut created: Option<(Value, SketchPlaneFrame)> = None;
            let mut last_sk_err: Option<String> = None;
            for (attempt, (cand_args, default_frame)) in plane_candidates.into_iter().enumerate() {
                let attempt_sk_name = if attempt == 0 {
                    sk_name.clone()
                } else {
                    format!("{sk_name}_{attempt}")
                };
                match run_named_cmd("sketch.create", cand_args, &attempt_sk_name) {
                    Ok(sk_res) => {
                        let sk_ref = sk_res
                            .get("sketch")
                            .or_else(|| sk_res.get("feature"))
                            .cloned()
                            .unwrap_or_else(|| json!(attempt_sk_name));
                        let pf = parse_plane_frame_from_value(&sk_res)
                            .or_else(|| {
                                run_cmd("sketch.inspect", json!({ "sketch": sk_ref }))
                                    .ok()
                                    .and_then(|res| parse_plane_frame_from_value(&res))
                            })
                            .unwrap_or(default_frame);

                        // 다른 면(측벽 등)에 잘못 붙었는지 법선 평행성 검증
                        if vec_dot(pf.normal, n).abs() < 0.96 {
                            let _ = run_cmd("sketch.finish", json!({}));
                            continue;
                        }
                        created = Some((sk_res, pf));
                        break;
                    }
                    Err(e) => {
                        last_sk_err = Some(format!("{e:?}"));
                    }
                }
            }

            let Some((_sk_res, pf)) = created else {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!(
                            "[IFX 경사면 스케치 실패] tag={tag}, target={tb_target}, err={}",
                            last_sk_err.unwrap_or_else(|| "unknown".to_string())
                        ),
                        format!(
                            "[IFX Inclined Sketch Failed] tag={tag}, target={tb_target}, err={}",
                            last_sk_err.unwrap_or_else(|| "unknown".to_string())
                        )
                    ),
                );
                return false;
            };

            let dp = [
                pos[0] - pf.origin[0],
                pos[1] - pf.origin[1],
                pos[2] - pf.origin[2],
            ];
            let uv = [vec_dot(dp, pf.x_dir), vec_dot(dp, pf.y_dir)];
            // 스케치 원점이 실제 경사면 바깥쪽에 있는 거리(lead_along_n)만큼 절삭 깊이 자동 보정
            let lead_along_n = vec_dot(dp, n).max(0.0);
            let eff_depth = (depth + lead_along_n).max(0.1);
            // 접시머리(taper_deg < 0)인 경우 바깥쪽 오프셋만큼 상단 반지름 자동 확장
            let eff_radius = if let Some(tp_deg) = taper_deg {
                (dia * 0.5 + lead_along_n * (-tp_deg).to_radians().tan()).max(0.2)
            } else {
                dia * 0.5
            };

            if let Err(e) = run_cmd(
                "sketch.circle.center",
                json!({ "center": uv, "radius": eff_radius }),
            ) {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 경사면 원 스케치 실패] tag={tag}: {e:?}"),
                        format!("[IFX Inclined Circle Failed] tag={tag}: {e:?}")
                    ),
                );
                let _ = run_cmd("sketch.finish", json!({}));
                return false;
            }
            let _ = run_cmd("sketch.finish", json!({}));

            let feat_name = format!("{hole_uid}_{tag}");
            let points_inward = vec_dot(pf.normal, n) >= 0.0;
            let mut payloads: Vec<Value> = Vec::new();
            if points_inward {
                let mut p1 = json!({
                    "distance": eff_depth,
                    "operation": "cut",
                    "targets": [tb_target]
                });
                if let Some(tp) = taper_deg {
                    p1["taper"] = json!(tp);
                }
                payloads.push(p1);
            } else {
                let mut p_neg_dir = json!({
                    "distance": eff_depth,
                    "direction": "negative",
                    "operation": "cut",
                    "targets": [tb_target]
                });
                let mut p_neg_dist = json!({
                    "distance": -eff_depth,
                    "operation": "cut",
                    "targets": [tb_target]
                });
                if let Some(tp) = taper_deg {
                    p_neg_dir["taper"] = json!(tp);
                    p_neg_dist["taper"] = json!(tp);
                }
                payloads.push(p_neg_dir);
                payloads.push(p_neg_dist);
            }

            let mut last_ext_err: Option<String> = None;
            for pl in payloads {
                match run_named_cmd("solid.extrude", pl, &feat_name) {
                    Ok(_) => return true,
                    Err(e) => last_ext_err = Some(format!("{e:?}")),
                }
            }
            log::log(
                Level::Warn,
                &tr!(
                    format!(
                        "[IFX 경사면 돌출 절삭 실패] tag={tag}, target={tb_target}, err={}",
                        last_ext_err.unwrap_or_else(|| "unknown".to_string())
                    ),
                    format!(
                        "[IFX Inclined Extrude Cut Failed] tag={tag}, target={tb_target}, err={}",
                        last_ext_err.unwrap_or_else(|| "unknown".to_string())
                    )
                ),
            );
            false
        };

    // 카운터보어/접시머리를 먼저 가공해(표면 온전 상태) 커스텀 3D 평면(표면 바깥 2mm)으로 공면 간섭 없이 절삭
    let mut cb_or_csk_ok = true;
    if let Some((cb_d, cb_depth)) = cb_d_opt {
        if cb_depth > 0.1 {
            cb_or_csk_ok = extrude_circle_cut(cb_d, cb_depth, None, 2.0, "CBore3D");
            if cb_or_csk_ok {
                log::log(
                    Level::Info,
                    &tr!(
                        format!("[IFX 경사면 카운터보어 완료] target={tb_target}, Ø{cb_d:.1}×{cb_depth:.1}mm"),
                        format!("[IFX Inclined Counterbore Done] target={tb_target}, Ø{cb_d:.1}x{cb_depth:.1}mm")
                    ),
                );
            }
        }
    } else if let Some((r_bot, r_top, csk_h)) = csk_opt {
        if csk_h > 0.1 {
            let taper = -((r_top - r_bot) / csk_h).atan().to_degrees();
            cb_or_csk_ok = extrude_circle_cut(r_top * 2.0, csk_h, Some(taper), 1.0, "CSK3D");
        }
    }

    let main_cut_depth = if is_blind { hole_depth } else { hole_depth + 2.0 };
    let main_ok = extrude_circle_cut(hole_d, main_cut_depth, None, 2.0, "Main3D");

    // 블라인드 탭 홀 118° 드릴 팁 원뿔 바닥 가공 (경사면 커스텀 평면 at hole_depth - 0.05)
    if main_ok && is_blind && drill_tip_h > 0.1 {
        let tip_start = [
            pos[0] + (hole_depth - 0.05) * n[0],
            pos[1] + (hole_depth - 0.05) * n[1],
            pos[2] + (hole_depth - 0.05) * n[2],
        ];
        let tip_sk_name = format!("{hole_uid}_DrillTip3D_Sk");
        if run_named_cmd(
            "sketch.create",
            json!({
                "plane": {
                    "origin": tip_start,
                    "x_dir": u_tan,
                    "y_dir": v_tan
                }
            }),
            &tip_sk_name,
        )
        .is_ok()
        {
            if run_cmd(
                "sketch.circle.center",
                json!({ "center": [0.0, 0.0], "radius": hole_d * 0.5 }),
            )
            .is_ok()
            {
                let _ = run_cmd("sketch.finish", json!({}));
                let tip_cut_h = ((drill_tip_h + 0.05) * 0.94).max(0.2);
                let _ = run_named_cmd(
                    "solid.extrude",
                    json!({
                        "distance": tip_cut_h,
                        "taper": -59.0,
                        "operation": "cut",
                        "targets": [tb_target]
                    }),
                    &format!("{hole_uid}_DrillTip3D"),
                );
            } else {
                let _ = run_cmd("sketch.finish", json!({}));
            }
        }
    }

    (main_ok, cb_or_csk_ok)
}

/// 임의의 3D 경사면/곡면 법선(`inward_vec`) 방향으로 홀·카운터보어·카운터싱크를 폴백 절삭합니다.
/// `hole_d <= 0.1`로 전달되면 메인 홀을 건너뛰고 카운터보어/카운터싱크만 단독 절삭합니다.
/// 절삭 완료 후 임시 툴 컴포넌트를 `component.delete`로 정리합니다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cut_hole_3d_tool_component(
    pos: [f64; 3],
    inward_vec: [f64; 3],
    hole_d: f64,
    hole_depth: f64,
    is_blind: bool,
    drill_tip_h: f64,
    cb_d_opt: Option<(f64, f64)>,      // (diameter, depth)
    csk_opt: Option<(f64, f64, f64)>, // (r_bottom, r_top, depth)
    targets: &[String],
    prev_active: Option<&Value>,
    hole_uid: &str,
) -> Result<(), PluginError> {
    if targets.is_empty() {
        return Ok(());
    }

    let n = vec_norm(inward_vec).unwrap_or([0.0, 0.0, -1.0]);

    // 반환값 Ok(body_consumed): 마지막 대상에서 keep_tools=false로 바디가 소모되었는지 여부
    let combine_cut_tool = |tb_target: &str,
                            comp_name: &str,
                            comp_id: &str,
                            tool_body: &str,
                            feat_name: &str,
                            is_last: bool|
     -> Result<bool, PluginError> {
        let mut candidates: Vec<String> = vec![format!("{comp_name}/{tool_body}")];
        if !comp_id.is_empty() && comp_id != comp_name {
            candidates.push(format!("{comp_id}/{tool_body}"));
        }
        candidates.push(tool_body.to_string());

        let keep_modes: &[bool] = if is_last { &[false, true] } else { &[true] };
        let mut last_err: Option<PluginError> = None;
        for &keep_flag in keep_modes {
            for cand in &candidates {
                match run_named_cmd(
                    "solid.combine",
                    json!({
                        "target": tb_target,
                        "tools": [cand.as_str()],
                        "operation": "cut",
                        "keep_tools": keep_flag
                    }),
                    feat_name,
                ) {
                    Ok(_) => return Ok(!keep_flag),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err.unwrap_or_else(|| invalid_input("hole_edges", "solid.combine cut failed")))
    };

    // 1) 메인 홀 절삭 (관통홀 / 탭 드릴홀 — hole_d > 0.1일 때만 실행해 중복 절삭 방지)
    if hole_d > 0.1 && hole_depth > 0.1 {
        let main_tool_name = format!("{hole_uid}_MainTool");
        let tcomp = format!("{hole_uid}_MC");
        if let Some((tcid, tocc)) = create_and_activate_component(&tcomp) {
            let cyl_bot_z = if is_blind { -hole_depth } else { -(hole_depth + 4.0) };
            let main_res = (|| -> Result<(Option<String>, Option<u64>), PluginError> {
                let (b_opt, fid) = make_cyl_axis(
                    Axis::Z,
                    [0.0, 0.0, 0.0],
                    12.0,
                    cyl_bot_z,
                    hole_d,
                    "new",
                    Some(&main_tool_name),
                    None,
                    &format!("{hole_uid} MainCyl3D"),
                )?;
                if is_blind && drill_tip_h > 0.1 {
                    let tb = b_opt.clone().unwrap_or_else(|| main_tool_name.clone());
                    let _ = make_cone_axis(
                        Axis::Z,
                        [0.0, 0.0, 0.0],
                        -(hole_depth + drill_tip_h),
                        -(hole_depth - 0.05),
                        0.05,
                        hole_d * 0.5,
                        "join",
                        &[tb],
                        &format!("{hole_uid} MainTip3D"),
                    );
                }
                Ok((b_opt, fid))
            })();
            activate_root_or_path(prev_active);
            let mut body_consumed = false;
            match main_res {
                Ok((b_opt, _)) => {
                    let tb = b_opt.unwrap_or_else(|| main_tool_name.clone());
                    if move_occurrence_to_pose(&tocc, pos, n, false) {
                        let last_i = targets.len().saturating_sub(1);
                        for (ti, tb_target) in targets.iter().enumerate() {
                            match combine_cut_tool(
                                tb_target,
                                &tcomp,
                                &tcid,
                                tb.as_str(),
                                &format!("{hole_uid} CutMain_{tb_target}"),
                                ti == last_i,
                            ) {
                                Ok(consumed) => {
                                    if consumed {
                                        body_consumed = true;
                                    }
                                }
                                Err(e) => {
                                    log::log(
                                        Level::Warn,
                                        &tr!(
                                            format!("[IFX] 3D 메인 홀 절삭 경고(target={tb_target}): {e:?}"),
                                            format!("[IFX] 3D main hole cut warning (target={tb_target}): {e:?}")
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    log::log(
                        Level::Warn,
                        &tr!(
                            format!("[IFX] 3D 메인 홀 툴 생성 경고: {e:?}"),
                            format!("[IFX] 3D main hole tool warning: {e:?}")
                        ),
                    );
                }
            }
            cleanup_tool_component(&tcid, &tcomp, &tocc, body_consumed);
        }
    }

    // 2) 카운터보어(소켓/저두 볼트 머리 좌면 자리 파기) 절삭
    if let Some((cb_d, cb_depth)) = cb_d_opt {
        if cb_depth > 0.1 {
            let cb_tool_name = format!("{hole_uid}_CBTool");
            let cb_comp = format!("{hole_uid}_CBC");
            if let Some((ccid, cocc)) = create_and_activate_component(&cb_comp) {
                let cb_res = make_cyl_axis(
                    Axis::Z,
                    [0.0, 0.0, 0.0],
                    12.0,
                    -cb_depth,
                    cb_d,
                    "new",
                    Some(&cb_tool_name),
                    None,
                    &format!("{hole_uid} CBCyl3D"),
                );
                activate_root_or_path(prev_active);
                let mut body_consumed = false;
                match cb_res {
                    Ok((b_opt, _)) => {
                        let cb_b = b_opt.unwrap_or_else(|| cb_tool_name.clone());
                        if move_occurrence_to_pose(&cocc, pos, n, false) {
                            let last_i = targets.len().saturating_sub(1);
                            for (ti, tb_target) in targets.iter().enumerate() {
                                match combine_cut_tool(
                                    tb_target,
                                    &cb_comp,
                                    &ccid,
                                    cb_b.as_str(),
                                    &format!("{hole_uid} CutCB3D_{tb_target}"),
                                    ti == last_i,
                                ) {
                                    Ok(consumed) => {
                                        if consumed {
                                            body_consumed = true;
                                        }
                                    }
                                    Err(e) => {
                                        log::log(
                                            Level::Warn,
                                            &tr!(
                                                format!("[IFX] 3D 카운터보어 절삭 경고(target={tb_target}): {e:?}"),
                                                format!("[IFX] 3D counterbore cut warning (target={tb_target}): {e:?}")
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::log(
                            Level::Warn,
                            &tr!(
                                format!("[IFX] 3D 카운터보어 툴 생성 경고: {e:?}"),
                                format!("[IFX] 3D counterbore tool warning: {e:?}")
                            ),
                        );
                    }
                }
                cleanup_tool_component(&ccid, &cb_comp, &cocc, body_consumed);
            }
        }
    }

    // 3) 카운터싱크(접시머리 90도 원뿔 자리 파기) 절삭
    if let Some((r_bot, r_top, csk_h)) = csk_opt {
        if csk_h > 0.1 {
            let csk_tool_name = format!("{hole_uid}_CSKTool");
            let csk_comp = format!("{hole_uid}_CSKC");
            if let Some((kcid, kocc)) = create_and_activate_component(&csk_comp) {
                let csk_res = (|| -> Result<String, PluginError> {
                    let (b_opt, _) = make_cyl_axis(
                        Axis::Z,
                        [0.0, 0.0, 0.0],
                        -csk_h,
                        6.0,
                        (r_bot * 2.0).max(0.5),
                        "new",
                        Some(&csk_tool_name),
                        None,
                        &format!("{hole_uid} CSKCore3D"),
                    )?;
                    let csk_b = b_opt.unwrap_or_else(|| csk_tool_name.clone());
                    let t_arr = [csk_b.clone()];
                    make_cone_axis(
                        Axis::Z,
                        [0.0, 0.0, 0.0],
                        -csk_h,
                        0.0,
                        r_bot,
                        r_top,
                        "join",
                        &t_arr,
                        &format!("{hole_uid} CSKCone3D"),
                    )?;
                    let _ = make_cyl_axis(
                        Axis::Z,
                        [0.0, 0.0, 0.0],
                        0.0,
                        6.0,
                        (r_top * 2.0).max(0.5),
                        "join",
                        None,
                        Some(&t_arr),
                        &format!("{hole_uid} CSKTop3D"),
                    )?;
                    Ok(csk_b)
                })();
                activate_root_or_path(prev_active);
                let mut body_consumed = false;
                match csk_res {
                    Ok(csk_b) => {
                        if move_occurrence_to_pose(&kocc, pos, n, false) {
                            let last_i = targets.len().saturating_sub(1);
                            for (ti, tb_target) in targets.iter().enumerate() {
                                match combine_cut_tool(
                                    tb_target,
                                    &csk_comp,
                                    &kcid,
                                    csk_b.as_str(),
                                    &format!("{hole_uid} CutCSK3D_{tb_target}"),
                                    ti == last_i,
                                ) {
                                    Ok(consumed) => {
                                        if consumed {
                                            body_consumed = true;
                                        }
                                    }
                                    Err(e) => {
                                        log::log(
                                            Level::Warn,
                                            &tr!(
                                                format!("[IFX] 3D 카운터싱크 절삭 경고(target={tb_target}): {e:?}"),
                                                format!("[IFX] 3D countersink cut warning (target={tb_target}): {e:?}")
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::log(
                            Level::Warn,
                            &tr!(
                                format!("[IFX] 3D 카운터싱크 툴 생성 경고: {e:?}"),
                                format!("[IFX] 3D countersink tool warning: {e:?}")
                            ),
                        );
                    }
                }
                cleanup_tool_component(&kcid, &csk_comp, &kocc, body_consumed);
            }
        }
    }

    Ok(())
}

/// SolidCraft v0.71.0 네이티브 `solid.hole` 고속 가공 경로:
/// 1회 호출로 홀 + 카운터보어/카운터싱크 + 양면 자리파기(`far`) + 세목/왼나사/공차등급(`thread_class`, `hand`) + 코스메틱 나사선 생성.
/// 실패 시 `false`를 반환해 기존 스케치/3D 툴 폴백 경로로 안전하게 전환한다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_native_solid_hole(
    pos: [f64; 3],
    inward_vec: [f64; 3],
    hole_d: f64,
    thread_designation: Option<&str>,
    thread_class: Option<&str>,
    thread_hand: Option<&str>,
    blind_depth: Option<f64>,
    tap_drill_tip: bool,
    cb_opt: Option<(f64, f64)>,
    csk_opt: Option<(f64, f64, f64)>,
    far_cb_opt: Option<(f64, f64)>,
    measure_from_pos: bool,
    targets: &[String],
    feat_name: &str,
) -> bool {
    if targets.is_empty() || (hole_d <= 0.1 && thread_designation.is_none()) {
        return false;
    }
    let Some(dir) = vec_norm(inward_vec) else {
        return false;
    };
    if let (Some(dep), Some((_, cb_h))) = (blind_depth, cb_opt) {
        if dep <= cb_h + 0.5 {
            return false;
        }
    }
    if let (Some(dep), Some((_, _, csk_h))) = (blind_depth, csk_opt) {
        if dep <= csk_h + 0.5 {
            return false;
        }
    }

    let mut params = serde_json::Map::new();
    params.insert("position".to_string(), json!([pos[0], pos[1], pos[2]]));
    params.insert("direction".to_string(), json!([dir[0], dir[1], dir[2]]));
    params.insert("targets".to_string(), json!(targets));
    if measure_from_pos {
        params.insert("measure_from".to_string(), json!("position"));
    }

    if let Some((cb_d, cb_h)) = cb_opt {
        params.insert("type".to_string(), json!("counterbore"));
        params.insert("cb_diameter".to_string(), json!(cb_d));
        params.insert("cb_depth".to_string(), json!(cb_h));
    } else if let Some((_, r_top, _)) = csk_opt {
        params.insert("type".to_string(), json!("countersink"));
        params.insert("cs_diameter".to_string(), json!(r_top * 2.0));
        params.insert("cs_angle".to_string(), json!("90 deg"));
    } else if blind_depth.is_some() && tap_drill_tip {
        params.insert("type".to_string(), json!("drilled"));
        params.insert("tip_angle".to_string(), json!("118 deg"));
    } else {
        params.insert("type".to_string(), json!("simple"));
    }

    // SolidCraft v0.71.0 양면 카운터보어 (`far`: 관통 홀 반대쪽 너트/볼트 매립 자리파기)
    if let Some((f_d, f_h)) = far_cb_opt {
        if blind_depth.is_none() && f_d > hole_d + 0.2 && f_h > 0.2 {
            params.insert(
                "far".to_string(),
                json!({
                    "type": "counterbore",
                    "cb_diameter": f_d,
                    "cb_depth": f_h
                }),
            );
        }
    }

    if let Some(desig) = thread_designation {
        params.insert("thread".to_string(), json!(desig));
        params.insert("modeled".to_string(), json!(false));
        if let Some(tc) = thread_class.filter(|s| !s.trim().is_empty()) {
            params.insert("thread_class".to_string(), json!(tc));
        }
        if let Some(hand) = thread_hand.filter(|s| s.eq_ignore_ascii_case("left")) {
            params.insert("hand".to_string(), json!(hand));
        }
        if let Some(dep) = blind_depth {
            params.insert("depth".to_string(), json!(dep));
            params.insert(
                "tip_angle".to_string(),
                json!(if tap_drill_tip { "118 deg" } else { "180 deg" }),
            );
        }
    } else {
        params.insert("diameter".to_string(), json!(hole_d));
        if let Some(dep) = blind_depth {
            params.insert("depth".to_string(), json!(dep));
        }
    }

    run_named_cmd("solid.hole", Value::Object(params), feat_name).is_ok()
}
