//! SolidCraft v0.71.0 네이티브 DFM 검증(`check-fasteners`), 체결 세트 일괄 삭제(`delete-fastener`),
//! 판금 압입 하드웨어(`place-sheet-hardware`), 동일 홀 자동 채우기(`inspect.holes`),
//! 다판 스택·장공 인식(`inspect.hole_stacks`), 무스케치 PCD·격자 패턴 모듈 (v0.5.0)

use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::PluginError;
use crate::edit::{collect_component_occurrences_pub, load_ifx_metadata_pub, remove_instance_from_metadata_pub};
use crate::fastener::{
    IFX_SUBASM_NAME, activate_root_or_path, collect_components_recursive, comp_ref_json,
    delete_single_occurrence, effective_top_washer_mode, extract_numeric_comp_id,
    extract_occurrence_id_u64, is_numeric_comp_id, save_ifx_storage_patch, washer_stack_thickness,
};
use crate::geom::{Axis, coord_tag, dist3, parse_vec3, vec_cross, vec_dot, vec_norm};
use crate::selection::{
    BodyEdgeInfo, BodyFaceInfo, CachedSketchData, PlacementKind, ResolvedPlacement,
    collect_placements_with_flips,
};
use crate::specs::{
    BaseMaterial, PropertyClass, calc_fastener_mechanics, find_fastener, socket_od_for_fastener,
};
use crate::{
    FastenerRecord, IfxParams, active_component_path_from_doc, fetch_document_snapshot,
    invalid_input, is_preview_mode, run_cmd,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn tangent_basis(n_raw: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let n = vec_norm(n_raw).unwrap_or([0.0, 0.0, -1.0]);
    let ref_v = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = vec_norm(vec_cross(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = vec_norm(vec_cross(n, u)).unwrap_or([0.0, 1.0, 0.0]);
    (u, v, n)
}

// ============================================================================
// 1. 동일 규격 홀 원클릭 자동 채우기 (`inspect.holes`)
// ============================================================================
pub(crate) fn expand_auto_fill_same_holes(
    placements: &mut Vec<ResolvedPlacement>,
    p: &IfxParams,
) -> usize {
    if !p.auto_fill_same_holes || placements.is_empty() {
        return 0;
    }
    let anchor = placements[0].clone();
    let req = if let Some(ref b) = anchor.body_name {
        json!({ "body": b })
    } else {
        json!({})
    };
    let Ok(res) = run_cmd("inspect.holes", req) else {
        return 0;
    };
    let Some(holes) = res.get("holes").and_then(|v| v.as_array()) else {
        return 0;
    };

    let anchor_dia = anchor.detected_diameter;
    let anchor_n = anchor
        .detected_vec
        .or_else(|| anchor.detected_axis.map(|(a, s)| crate::geom::axis_sign_to_vec(a, s)));

    let mut added = 0usize;
    for (hi, h) in holes.iter().enumerate() {
        let Some(center) = h.get("center").and_then(parse_vec3) else {
            continue;
        };
        let Some(h_axis) = h.get("axis").and_then(parse_vec3).and_then(vec_norm) else {
            continue;
        };
        let h_dia = h.get("diameter").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let h_depth = h.get("depth").and_then(|v| v.as_f64());
        let h_body = h
            .get("body")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| anchor.body_name.clone());

        if let Some(d0) = anchor_dia {
            if (h_dia - d0).abs() > 0.35 {
                continue;
            }
        }
        if let Some(n0) = anchor_n {
            if vec_dot(h_axis, n0).abs() < 0.94 {
                continue;
            }
        }
        if placements.iter().any(|ex| dist3(ex.origin, center) <= 1.5) {
            continue;
        }
        let detected_axis = Axis::from_vector(h_axis);
        placements.push(ResolvedPlacement {
            kind: PlacementKind::CylinderFace,
            origin: center,
            detected_axis,
            detected_vec: Some(h_axis),
            flat_axis: detected_axis.map(|(a, _)| a),
            cyl_span: None,
            detected_depth: h_depth,
            click_point: Some(center),
            detected_diameter: if h_dia > 0.2 { Some(h_dia) } else { anchor_dia },
            body_name: h_body,
            owner_face_ref: None,
            entity_tag: format!("AUTOH{}", hi + 1),
            indiv_flip: false,
            is_existing_cb_seat: false,
        });
        added += 1;
    }

    if added > 0 {
        log::log(
            Level::Info,
            &tr!(
                format!("[IFX 동일 홀 자동 채우기] inspect.holes로 동일 규격 홀 {added}개를 자동 추가했습니다 (총 {}개).", placements.len()),
                format!("[IFX Auto-Fill Holes] Added {added} matching hole(s) via inspect.holes (total {}).", placements.len())
            ),
        );
    }
    added
}

// ============================================================================
// 2. 다판 동축 홀 스택 & 장공(Obround Slot) 자동 인식 (`inspect.hole_stacks`)
// ============================================================================
#[derive(Debug, Clone)]
pub(crate) struct HoleStackMatch {
    pub(crate) grip_mm: Option<f64>,
    pub(crate) layer_bodies: Vec<String>,
    pub(crate) is_slot: bool,
    pub(crate) layer_count: usize,
}

#[derive(Debug, Clone)]
struct RawHoleStack {
    start: [f64; 3],
    end: [f64; 3],
    axis: [f64; 3],
    grip_mm: f64,
    bodies: Vec<String>,
    is_slot: bool,
    layer_count: usize,
}

#[derive(Debug, Clone)]
struct RawLoneHole {
    at: [f64; 3],
    axis: [f64; 3],
    body: String,
    depth_mm: f64,
    is_slot: bool,
}

pub(crate) struct HoleStackIndex {
    stacks: Vec<RawHoleStack>,
    lone: Vec<RawLoneHole>,
}

impl HoleStackIndex {
    pub(crate) fn query() -> Self {
        let mut stacks = Vec::new();
        let mut lone = Vec::new();
        let Ok(res) = run_cmd("inspect.hole_stacks", json!({ "slots": true })) else {
            return Self { stacks, lone };
        };
        if let Some(arr) = res.get("stacks").and_then(|v| v.as_array()) {
            for s in arr {
                let Some(start) = s.get("start").and_then(parse_vec3) else { continue };
                let Some(end) = s.get("end").and_then(parse_vec3) else { continue };
                let Some(axis) = s.get("axis").and_then(parse_vec3).and_then(vec_norm) else { continue };
                let grip_mm = s.get("grip_mm").and_then(|v| v.as_f64()).unwrap_or_else(|| dist3(start, end));
                let mut bodies = Vec::new();
                let mut is_slot = false;
                let mut layer_count = 0usize;
                if let Some(layers) = s.get("layers").and_then(|v| v.as_array()) {
                    layer_count = layers.len();
                    for l in layers {
                        if let Some(bn) = l.get("body").and_then(|v| v.as_str()) {
                            if !bn.is_empty() && !bodies.contains(&bn.to_string()) {
                                bodies.push(bn.to_string());
                            }
                        }
                        if l.get("slot").is_some_and(|v| !v.is_null()) {
                            is_slot = true;
                        }
                    }
                }
                stacks.push(RawHoleStack {
                    start,
                    end,
                    axis,
                    grip_mm,
                    bodies,
                    is_slot,
                    layer_count,
                });
            }
        }
        if let Some(arr) = res.get("lone").and_then(|v| v.as_array()) {
            for l in arr {
                let Some(at) = l.get("at").and_then(parse_vec3) else { continue };
                let Some(axis) = l.get("axis").and_then(parse_vec3).and_then(vec_norm) else { continue };
                let body = l.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let depth_mm = l.get("depth_mm").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let is_slot = l.get("slot").is_some_and(|v| !v.is_null());
                lone.push(RawLoneHole {
                    at,
                    axis,
                    body,
                    depth_mm,
                    is_slot,
                });
            }
        }
        Self { stacks, lone }
    }

    pub(crate) fn match_placement(&self, pos: [f64; 3], inward: [f64; 3]) -> Option<HoleStackMatch> {
        let n = vec_norm(inward)?;
        for s in &self.stacks {
            if vec_dot(s.axis, n).abs() < 0.94 {
                continue;
            }
            let radial_dist = |p0: [f64; 3]| -> f64 {
                let dv = [pos[0] - p0[0], pos[1] - p0[1], pos[2] - p0[2]];
                let par = vec_dot(dv, s.axis);
                let perp = [
                    dv[0] - par * s.axis[0],
                    dv[1] - par * s.axis[1],
                    dv[2] - par * s.axis[2],
                ];
                (perp[0] * perp[0] + perp[1] * perp[1] + perp[2] * perp[2]).sqrt()
            };
            if radial_dist(s.start) <= 1.5 && (dist3(pos, s.start) <= s.grip_mm + 2.5 || dist3(pos, s.end) <= s.grip_mm + 2.5) {
                return Some(HoleStackMatch {
                    grip_mm: if s.grip_mm > 0.5 { Some(s.grip_mm) } else { None },
                    layer_bodies: s.bodies.clone(),
                    is_slot: s.is_slot,
                    layer_count: s.layer_count,
                });
            }
        }
        for l in &self.lone {
            if vec_dot(l.axis, n).abs() < 0.94 {
                continue;
            }
            if dist3(pos, l.at) <= 2.0 {
                return Some(HoleStackMatch {
                    grip_mm: if l.depth_mm > 0.5 { Some(l.depth_mm) } else { None },
                    layer_bodies: if l.body.is_empty() { vec![] } else { vec![l.body.clone()] },
                    is_slot: l.is_slot,
                    layer_count: 1,
                });
            }
        }
        None
    }
}

// ============================================================================
// 3. 무스케치 PCD 원형 / X×Y 직사각 볼트 패턴 전개
// ============================================================================
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_pattern_points(
    anchor: [f64; 3],
    inward_normal: [f64; 3],
    pattern_mode: &str,
    count: usize,
    pcd_mm: f64,
    start_angle_deg: f64,
    cols: usize,
    rows: usize,
    pitch_x_mm: f64,
    pitch_y_mm: f64,
) -> Vec<([f64; 3], String)> {
    let (u, v, _) = tangent_basis(inward_normal);
    let mut out = Vec::new();
    match pattern_mode {
        "pcd" => {
            let n = count.clamp(2, 64);
            let r = (pcd_mm * 0.5).max(1.0);
            for i in 0..n {
                let ang = (start_angle_deg + (i as f64) * (360.0 / (n as f64))).to_radians();
                let (s, c) = ang.sin_cos();
                let pt = [
                    anchor[0] + r * (c * u[0] + s * v[0]),
                    anchor[1] + r * (c * u[1] + s * v[1]),
                    anchor[2] + r * (c * u[2] + s * v[2]),
                ];
                out.push((pt, format!("PCD{}", i + 1)));
            }
        }
        "grid" => {
            let nx = cols.clamp(1, 16);
            let ny = rows.clamp(1, 16);
            let dx = pitch_x_mm.max(1.0);
            let dy = pitch_y_mm.max(1.0);
            let ox = -0.5 * ((nx - 1) as f64) * dx;
            let oy = -0.5 * ((ny - 1) as f64) * dy;
            for r_i in 0..ny {
                for c_i in 0..nx {
                    let du = ox + (c_i as f64) * dx;
                    let dv = oy + (r_i as f64) * dy;
                    let pt = [
                        anchor[0] + du * u[0] + dv * v[0],
                        anchor[1] + du * u[1] + dv * v[1],
                        anchor[2] + du * u[2] + dv * v[2],
                    ];
                    out.push((pt, format!("G{}x{}", r_i + 1, c_i + 1)));
                }
            }
        }
        _ => {}
    }
    out
}

pub(crate) fn expand_sketchless_pattern(
    placements: &mut Vec<ResolvedPlacement>,
    p: &IfxParams,
) -> usize {
    if !matches!(p.pattern_mode.as_str(), "pcd" | "grid") || placements.is_empty() {
        return 0;
    }
    let anchors = std::mem::take(placements);
    for (ai, anchor) in anchors.into_iter().enumerate() {
        let n_dir = anchor
            .detected_vec
            .or_else(|| anchor.detected_axis.map(|(a, s)| crate::geom::axis_sign_to_vec(a, s)))
            .unwrap_or([0.0, 0.0, -1.0]);
        let pts = compute_pattern_points(
            anchor.origin,
            n_dir,
            &p.pattern_mode,
            p.pattern_count as usize,
            p.pattern_pcd_mm,
            p.pattern_start_angle_deg,
            p.pattern_cols as usize,
            p.pattern_rows as usize,
            p.pattern_pitch_x_mm,
            p.pattern_pitch_y_mm,
        );
        if pts.is_empty() {
            placements.push(anchor);
            continue;
        }
        for (pt, tag) in pts {
            let mut pl = anchor.clone();
            pl.origin = pt;
            pl.click_point = Some(pt);
            pl.entity_tag = if ai == 0 {
                tag
            } else {
                format!("P{}_{tag}", ai + 1)
            };
            placements.push(pl);
        }
    }
    placements.len()
}

// ============================================================================
// 4. 상용 DFM 체결 검증 & SKU 규격 통일 (`check-fasteners`)
// ============================================================================
#[derive(Debug, Deserialize)]
pub(crate) struct CheckFastenersParams {
    #[serde(default = "default_steel")]
    pub(crate) base_material: String,
    #[serde(default = "default_true")]
    pub(crate) check_socket_reach: bool,
    #[serde(default = "default_reach_len")]
    pub(crate) socket_reach_length_mm: f64,
    #[serde(default = "default_orphan")]
    pub(crate) max_orphan_count: u64,
    #[serde(default = "default_max_ext")]
    pub(crate) max_extension_mm: f64,
    #[serde(default)]
    pub(crate) apply_rationalization: bool,
    #[serde(default = "default_true")]
    pub(crate) highlight_issues: bool,
}

fn default_steel() -> String { "steel".to_string() }
fn default_true() -> bool { true }
fn default_reach_len() -> f64 { 40.0 }
fn default_orphan() -> u64 { 2 }
fn default_max_ext() -> f64 { 5.0 }

pub(crate) fn run_check_fasteners(params_json: &str) -> Result<String, PluginError> {
    let p: CheckFastenersParams = serde_json::from_str(params_json).unwrap_or(CheckFastenersParams {
        base_material: default_steel(),
        check_socket_reach: true,
        socket_reach_length_mm: 40.0,
        max_orphan_count: 2,
        max_extension_mm: 5.0,
        apply_rationalization: false,
        highlight_issues: true,
    });
    let in_preview = is_preview_mode();
    let base_mat = BaseMaterial::from_str(&p.base_material);

    // 1) 컴포넌트 및 IFX 메타데이터 수집
    let mut comps: Vec<Value> = Vec::new();
    if let Ok(list_res) = run_cmd("component.list", json!({})) {
        collect_components_recursive(&list_res, 0, &mut comps);
    }
    let meas = run_cmd("inspect.measure", json!({})).unwrap_or_else(|_| json!({}));
    let all_ifx_bodies: Vec<String> = meas
        .get("bodies")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|b| b.get("name").and_then(|s| s.as_str()))
                .filter(|n| crate::panel::classify_ifx_body(n).is_some())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();

    let mut ifx_records: Vec<(String, FastenerRecord)> = Vec::new();
    for c in &comps {
        let Some(cid) = extract_numeric_comp_id(c) else { continue };
        if cid == "0" { continue; }
        if let Some(rec) = load_ifx_metadata_pub(&cid) {
            ifx_records.push((cid, rec));
        }
    }

    // 2) SolidCraft v0.71.0 `inspect.interference` (ignore_thread_engagement: true)
    let mut clash_pairs: Vec<Value> = Vec::new();
    let mut thread_engagements: Vec<Value> = Vec::new();
    let mut thread_hand_mismatches: Vec<Value> = Vec::new();
    let mut issue_bodies: Vec<String> = Vec::new();

    if let Ok(int_res) = run_cmd(
        "inspect.interference",
        json!({
            "skip_within": "component",
            "ignore_thread_engagement": true,
            "limit": 60
        }),
    ) {
        if let Some(arr) = int_res.get("interferences").and_then(|v| v.as_array()) {
            for item in arr {
                let vol = item.get("volume_mm3").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let intent = item.get("intent").and_then(|v| v.as_str()).unwrap_or("unintended");
                if intent.starts_with("intended") || vol < 0.5 {
                    continue;
                }
                let a = item.get("a").and_then(|v| v.as_str()).unwrap_or("");
                let b = item.get("b").and_then(|v| v.as_str()).unwrap_or("");
                for nm in [a, b] {
                    if !nm.is_empty() && !issue_bodies.contains(&nm.to_string()) {
                        issue_bodies.push(nm.to_string());
                    }
                }
                clash_pairs.push(json!({
                    "a": a,
                    "b": b,
                    "volume_mm3": (vol * 10.0).round() / 10.0
                }));
            }
        }
        if let Some(arr) = int_res.get("thread_engagements").and_then(|v| v.as_array()) {
            thread_engagements = arr.clone();
        }
        if let Some(arr) = int_res.get("thread_hand_mismatches").and_then(|v| v.as_array()) {
            thread_hand_mismatches = arr.clone();
        }
    }

    // 3) SolidCraft v0.71.0 `inspect.socket_reach` (공구 렌치 접근성 검사)
    let mut socket_checked = 0usize;
    let mut socket_blocked: Vec<Value> = Vec::new();
    if p.check_socket_reach && p.socket_reach_length_mm > 2.0 {
        let reach_len = p.socket_reach_length_mm.clamp(10.0, 250.0);
        // `inspect.holes`의 모재 홀 림 모서리에서 소켓/육각렌치 진입 방향 검사 (IFX 부품 자체의 와셔/너트 내경 제외)
        if let Ok(hres) = run_cmd("inspect.holes", json!({})) {
            if let Some(holes) = hres.get("holes").and_then(|v| v.as_array()) {
                for h in holes.iter().take(24) {
                    let h_body = h.get("body").and_then(|v| v.as_str()).unwrap_or("");
                    if !h_body.is_empty()
                        && (all_ifx_bodies.iter().any(|b| b == h_body)
                            || crate::panel::classify_ifx_body(h_body).is_some())
                    {
                        continue;
                    }
                    let (Some(center), Some(h_axis)) = (
                        h.get("center").and_then(parse_vec3),
                        h.get("axis").and_then(parse_vec3).and_then(vec_norm),
                    ) else {
                        continue;
                    };
                    let h_dia = h.get("diameter").and_then(|v| v.as_f64()).unwrap_or(8.0);
                    let cb_dia_opt = h
                        .get("counterbore")
                        .and_then(|cb| cb.get("diameter"))
                        .and_then(|v| v.as_f64());
                    let rim_dia = cb_dia_opt.unwrap_or(h_dia);
                    // 매칭 IFX 레코드에서 실제 볼트 헤드 유형 조회 (카운터보어면 기본 "socket")
                    let matched_rec = ifx_records
                        .iter()
                        .find(|(_, r)| dist3(r.origin, center) <= 3.0)
                        .map(|(_, r)| r);
                    let head_kind = matched_rec
                        .map(|r| r.head_type.as_str())
                        .unwrap_or(if cb_dia_opt.is_some() { "socket" } else { "hex" });
                    let spec = matched_rec
                        .and_then(|r| find_fastener(&r.size))
                        .unwrap_or_else(|| crate::specs::recommend_fastener_by_diameter(h_dia, "through"));
                    let sock_od = socket_od_for_fastener(spec, head_kind);
                    let (u, _, _) = tangent_basis(h_axis);
                    let edge_pt = [
                        center[0] + (rim_dia * 0.5) * u[0],
                        center[1] + (rim_dia * 0.5) * u[1],
                        center[2] + (rim_dia * 0.5) * u[2],
                    ];
                    let mut sr_args = json!({
                        "edge": edge_pt,
                        "diameter": sock_od,
                        "length": reach_len
                    });
                    if !all_ifx_bodies.is_empty() {
                        sr_args["ignore"] = json!(all_ifx_bodies);
                    }
                    if let Ok(sr) = run_cmd("inspect.socket_reach", sr_args) {
                        socket_checked += 1;
                        let clear = sr.get("clear").and_then(|v| v.as_bool()).unwrap_or(true);
                        if !clear {
                            let blockers = sr
                                .get("blocked")
                                .and_then(|v| v.as_array())
                                .cloned()
                                .unwrap_or_default();
                            for bl in &blockers {
                                if let Some(bn) = bl.get("body").and_then(|v| v.as_str()) {
                                    if !issue_bodies.contains(&bn.to_string()) {
                                        issue_bodies.push(bn.to_string());
                                    }
                                }
                            }
                            socket_blocked.push(json!({
                                "center": center,
                                "socket_od_mm": (sock_od * 10.0).round() / 10.0,
                                "reach_mm": reach_len,
                                "blocked_by": blockers
                            }));
                        }
                    }
                }
            }
        }
    }

    // 4) SolidCraft v0.71.0 `inspect.fastener_rationalize` (희소 SKU 규격 통일 후보 분석 + 선택 자동 적용)
    let rat_res = run_cmd(
        "inspect.fastener_rationalize",
        json!({
            "max_orphan_count": p.max_orphan_count,
            "max_extension_mm": p.max_extension_mm
        }),
    )
    .unwrap_or_else(|_| json!({}));
    let unique_skus = rat_res.get("unique_skus").and_then(|v| v.as_u64()).unwrap_or(0);
    let potential_reduction = rat_res
        .get("potential_sku_reduction")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let candidates = rat_res
        .get("consolidation_candidates")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut rationalized_count = 0usize;
    if p.apply_rationalization && !in_preview && !candidates.is_empty() {
        for cand in &candidates {
            let safe = cand.get("safe_verified").and_then(|v| v.as_bool()).unwrap_or(false);
            if !safe {
                continue;
            }
            let Some(to_sku) = cand.get("to_sku") else { continue };
            let target_len = to_sku.get("length").and_then(|v| v.as_f64());
            let target_size = to_sku.get("size").and_then(|v| v.as_str());
            let Some(aff) = cand.get("affected_occurrences").and_then(|v| v.as_array()) else {
                continue;
            };
            // affected_occurrences -> 해당 component ID 역매핑 후 parts.resize 적용
            let aff_ids: HashSet<u64> = aff.iter().filter_map(|v| v.as_u64()).collect();
            for c in &comps {
                let Some(cid) = extract_numeric_comp_id(c) else { continue };
                let occs = collect_component_occurrences_pub(c, None);
                let hits = occs
                    .iter()
                    .any(|(o, _)| extract_occurrence_id_u64(o).is_some_and(|id| aff_ids.contains(&id)));
                if hits {
                    if let (Some(sz), Some(ln)) = (target_size, target_len) {
                        if run_cmd(
                            "parts.resize",
                            json!({
                                "component": comp_ref_json(&cid),
                                "size": sz,
                                "length": ln
                            }),
                        )
                        .is_ok()
                        {
                            rationalized_count += 1;
                        }
                    }
                }
            }
        }
    }

    // 5) 기계 역학 검증: 강도등급별 권장 토크(N·m)·초기 축력(kN)·모재별 유효 나사물림 경고
    let mut mechanics_report: Vec<Value> = Vec::new();
    let mut engagement_warnings = 0usize;
    let mut washer_hardness_warnings = 0usize;
    for (cid, rec) in &ifx_records {
        let Some(spec) = find_fastener(&rec.size) else { continue };
        let pc = PropertyClass::resolve(&rec.property_class, &rec.finish, &rec.head_type);
        let tw = effective_top_washer_mode(&rec.head_type, &rec.top_washer);
        let top_w_t = washer_stack_thickness(tw, spec);
        let mech = calc_fastener_mechanics(
            spec,
            &rec.pitch_series,
            pc,
            base_mat,
            &rec.assembly_type,
            rec.grip_t,
            rec.bolt_len,
            top_w_t,
            tw,
            &rec.head_type,
        );
        if !mech.engagement_ok {
            engagement_warnings += 1;
        }
        if mech.high_strength_washer_warn {
            washer_hardness_warnings += 1;
        }
        mechanics_report.push(json!({
            "component": cid,
            "spec": format!("{}x{:.0}", rec.size, rec.bolt_len),
            "head_type": rec.head_type,
            "property_class": mech.property_class,
            "torque_nm": mech.torque_nm,
            "preload_kn": mech.preload_kn,
            "actual_engagement_mm": mech.actual_engagement_mm,
            "min_engagement_mm": mech.min_engagement_mm,
            "engagement_ok": mech.engagement_ok,
            "high_strength_washer_warn": mech.high_strength_washer_warn
        }));
    }

    // 6) 문제 바디 뷰포트 즉시 강조 선택
    if p.highlight_issues && !in_preview && !issue_bodies.is_empty() {
        let items: Vec<Value> = issue_bodies
            .iter()
            .map(|n| json!({ "type": "body", "body": n }))
            .collect();
        let _ = run_cmd("select.set", json!({ "items": items }));
    }

    let total_issues = clash_pairs.len()
        + socket_blocked.len()
        + thread_hand_mismatches.len()
        + engagement_warnings
        + washer_hardness_warnings;
    let summary_text = if total_issues > 0 {
        tr!(
            format!(
                "⚠ 간섭 {} · 공구차단 {} · 물림경고 {} · SKU절감후보 {}",
                clash_pairs.len(),
                socket_blocked.len(),
                engagement_warnings,
                potential_reduction
            ),
            format!(
                "⚠ Clashes {} · Blocked {} · EngWarn {} · SKU-Opt {}",
                clash_pairs.len(),
                socket_blocked.len(),
                engagement_warnings,
                potential_reduction
            )
        )
    } else {
        tr!(
            format!(
                "✓ DFM 정상 (간섭 0 · 공구확인 {}홀 · SKU절감후보 {})",
                socket_checked, potential_reduction
            ),
            format!(
                "✓ DFM OK (0 clashes · {} holes checked · SKU-Opt {})",
                socket_checked, potential_reduction
            )
        )
    };

    save_ifx_storage_patch(
        json!({
            "last_audit": {
                "summary": summary_text,
                "clash_count": clash_pairs.len(),
                "socket_blocked_count": socket_blocked.len(),
                "engagement_warnings": engagement_warnings,
                "potential_sku_reduction": potential_reduction,
                "base_material": p.base_material
            }
        }),
        in_preview,
    );

    log::log(
        Level::Info,
        &tr!(
            format!("[IFX DFM 검증 완료] {summary_text}"),
            format!("[IFX DFM Audit Done] {summary_text}")
        ),
    );

    Ok(json!({
        "status": "ok",
        "entry": "check-fasteners",
        "summary": summary_text,
        "base_material": base_mat.label(),
        "clash_count": clash_pairs.len(),
        "clashes": clash_pairs,
        "thread_engagements_count": thread_engagements.len(),
        "thread_hand_mismatches": thread_hand_mismatches,
        "socket_reach_checked": socket_checked,
        "socket_blocked_count": socket_blocked.len(),
        "socket_blocked": socket_blocked,
        "unique_skus": unique_skus,
        "potential_sku_reduction": potential_reduction,
        "rationalization_candidates": candidates,
        "rationalized_applied": rationalized_count,
        "engagement_warnings": engagement_warnings,
        "washer_hardness_warnings": washer_hardness_warnings,
        "mechanics": mechanics_report
    })
    .to_string())
}

// ============================================================================
// 5. 체결 세트 일괄 삭제 (`delete-fastener`)
// ============================================================================
#[derive(Debug, Deserialize)]
pub(crate) struct DeleteFastenerParams {
    #[serde(default)]
    pub(crate) selection: Vec<Value>,
    #[serde(default = "default_sel_scope")]
    pub(crate) delete_scope: String,
    #[serde(default)]
    pub(crate) delete_associated_holes: bool,
}

fn default_sel_scope() -> String { "selected".to_string() }

pub(crate) fn run_delete_fastener(params_json: &str) -> Result<String, PluginError> {
    let p: DeleteFastenerParams = serde_json::from_str(params_json)
        .map_err(|e| invalid_input("params", format!("Invalid parameters: {e}")))?;

    let doc_snap = fetch_document_snapshot();
    let prev_active = active_component_path_from_doc(doc_snap.as_ref());

    let mut comps: Vec<Value> = Vec::new();
    if let Ok(list_res) = run_cmd("component.list", json!({})) {
        collect_components_recursive(&list_res, 0, &mut comps);
    }

    let subasm_occ_id: Option<u64> = comps.iter().find_map(|c| {
        if c.get("name").and_then(|v| v.as_str()) == Some(IFX_SUBASM_NAME) {
            c.get("occurrence")
                .or_else(|| c.get("occurrence_id"))
                .and_then(extract_occurrence_id_u64)
                .or_else(|| {
                    c.get("occurrences")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(extract_occurrence_id_u64)
                })
        } else {
            None
        }
    });

    // IFX 메타데이터가 기록된 모든 볼트 컴포넌트 스캔
    type CompOccList = Vec<(Value, Option<Vec<u64>>)>;
    let mut ifx_comps: Vec<(String, FastenerRecord, CompOccList, Vec<String>)> = Vec::new();
    for c in &comps {
        let Some(cid) = extract_numeric_comp_id(c) else { continue };
        if cid == "0" { continue; }
        let Some(rec) = load_ifx_metadata_pub(&cid) else { continue };
        let occs = collect_component_occurrences_pub(c, subasm_occ_id);
        let body_names: Vec<String> = c
            .get("bodies")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| {
                        b.as_str()
                            .or_else(|| b.get("name").and_then(|n| n.as_str()))
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        ifx_comps.push((cid, rec, occs, body_names));
    }

    if ifx_comps.is_empty() {
        return Err(invalid_input(
            "selection",
            tr!(
                "도면에서 삭제할 IFX 체결 세트를 찾지 못했습니다.",
                "No IFX fastener sets found in the active design."
            ),
        ));
    }

    // 선택된 바디/오커런스 필터링
    let mut picked_cids: HashSet<String> = HashSet::new();
    let mut picked_occs: HashSet<u64> = HashSet::new();
    let mut picked_specs: HashSet<String> = HashSet::new();

    if p.delete_scope == "all" {
        for (cid, rec, occs, _) in &ifx_comps {
            picked_cids.insert(cid.clone());
            if let Some(ref sk) = rec.spec_key {
                picked_specs.insert(sk.clone());
            }
            for (o, _) in occs {
                if let Some(oid) = extract_occurrence_id_u64(o) {
                    picked_occs.insert(oid);
                }
            }
        }
    } else {
        if p.selection.is_empty() {
            return Err(invalid_input(
                "selection",
                tr!(
                    "삭제할 체결 부품(볼트·와셔·너트)을 선택하거나 삭제 범위를 '전체 IFX 체결 삭제'로 지정해 주세요.",
                    "Please select fastener(s) to delete, or set Delete Scope to 'All IFX Fasteners'."
                ),
            ));
        }
        for sel in &p.selection {
            let sel_body = sel.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let sel_occ = sel
                .get("occurrence")
                .or_else(|| sel.get("occurrence_id"))
                .and_then(extract_occurrence_id_u64);
            let sel_pt = sel.get("point").and_then(parse_vec3);

            for (cid, rec, occs, bnames) in &ifx_comps {
                let body_hit = !sel_body.is_empty()
                    && (bnames.iter().any(|b| b == sel_body)
                        || sel_body.contains(&format!("_{}_", rec.size))
                        || sel_body.starts_with("IFX_"));
                let occ_hit = sel_occ.is_some_and(|so| {
                    occs.iter()
                        .any(|(o, _)| extract_occurrence_id_u64(o) == Some(so))
                        || rec
                            .linked_aux_occs
                            .iter()
                            .any(|a| extract_occurrence_id_u64(&a.occ_ref) == Some(so))
                });
                let pt_hit = sel_pt.is_some_and(|pt| {
                    dist3(pt, rec.origin) <= 35.0
                        || rec.instances.values().any(|st| dist3(pt, st.origin) <= 35.0)
                });
                if occ_hit || (body_hit && (sel_pt.is_none() || pt_hit)) || pt_hit {
                    picked_cids.insert(cid.clone());
                    if let Some(ref sk) = rec.spec_key {
                        picked_specs.insert(sk.clone());
                    }
                    if let Some(so) = sel_occ {
                        picked_occs.insert(so);
                    } else if let Some(pt) = sel_pt {
                        // 가장 가까운 인스턴스 1개 특정
                        let best_occ = rec
                            .instances
                            .iter()
                            .min_by(|a, b| {
                                dist3(pt, a.1.origin)
                                    .partial_cmp(&dist3(pt, b.1.origin))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .and_then(|(k, _)| k.parse::<u64>().ok());
                        if let Some(oid) = best_occ {
                            picked_occs.insert(oid);
                        } else {
                            for (o, _) in occs {
                                if let Some(oid) = extract_occurrence_id_u64(o) {
                                    picked_occs.insert(oid);
                                }
                            }
                        }
                    } else {
                        for (o, _) in occs {
                            if let Some(oid) = extract_occurrence_id_u64(o) {
                                picked_occs.insert(oid);
                            }
                        }
                    }
                }
            }
        }
        if p.delete_scope == "same_spec" {
            for (cid, rec, occs, _) in &ifx_comps {
                if rec
                    .spec_key
                    .as_ref()
                    .is_some_and(|sk| picked_specs.contains(sk))
                    || picked_cids.contains(cid)
                {
                    picked_cids.insert(cid.clone());
                    for (o, _) in occs {
                        if let Some(oid) = extract_occurrence_id_u64(o) {
                            picked_occs.insert(oid);
                        }
                    }
                }
            }
        }
    }

    if picked_cids.is_empty() {
        return Err(invalid_input(
            "selection",
            tr!(
                "선택한 항목에서 IFX 체결 세트를 식별할 수 없습니다. 볼트·와셔·너트를 선택해 주세요.",
                "Could not match an IFX fastener set from selection. Please pick a bolt, washer, or nut."
            ),
        ));
    }

    activate_root_or_path(None);

    let mut deleted_sets = 0usize;
    let mut deleted_comps = 0usize;
    let mut deleted_occs = 0usize;
    let mut deleted_origins: Vec<[f64; 3]> = Vec::new();
    let mut deleted_comp_set: HashSet<String> = HashSet::new();

    for (cid, rec, occs, _) in &ifx_comps {
        if !picked_cids.contains(cid) {
            continue;
        }
        let matching_occs: Vec<&(Value, Option<Vec<u64>>)> = occs
            .iter()
            .filter(|(o, _)| {
                p.delete_scope != "selected"
                    || extract_occurrence_id_u64(o).is_some_and(|id| picked_occs.contains(&id))
            })
            .collect();
        let delete_all_of_comp =
            p.delete_scope != "selected" || matching_occs.len() >= occs.len().max(1);

        // 1) 연관 와셔·너트(linked_aux_occs) 정리
        for (o, opath) in &matching_occs {
            let okey = extract_occurrence_id_u64(o).map(|n| n.to_string());
            let inst_opt = okey.as_ref().and_then(|k| rec.instances.get(k));
            let orig = inst_opt.map(|st| st.origin).unwrap_or(rec.origin);
            deleted_origins.push(orig);

            let aux_list = inst_opt
                .map(|st| &st.linked_aux_occs)
                .unwrap_or(&rec.linked_aux_occs);
            for aux in aux_list {
                if delete_single_occurrence(&aux.occ_ref, aux.occ_path.as_deref()) {
                    deleted_occs += 1;
                } else if let Some(ref acid) = aux.comp_id {
                    if p.delete_scope == "all"
                        && is_numeric_comp_id(acid)
                        && !deleted_comp_set.contains(acid)
                        && run_cmd("component.delete", json!({ "component": comp_ref_json(acid) })).is_ok()
                    {
                        deleted_comp_set.insert(acid.clone());
                        deleted_comps += 1;
                    }
                }
            }
            if !delete_all_of_comp && delete_single_occurrence(o, opath.as_deref()) {
                remove_instance_from_metadata_pub(cid, o, opath.as_deref());
                deleted_occs += 1;
                deleted_sets += 1;
            }
        }

        // 2) 컴포넌트 전체가 삭제 대상이면 `component.delete`로 깔끔하게 제거
        if delete_all_of_comp && !deleted_comp_set.contains(cid) {
            if run_cmd("component.delete", json!({ "component": comp_ref_json(cid) })).is_ok() {
                deleted_comp_set.insert(cid.clone());
                deleted_comps += 1;
                deleted_sets += matching_occs.len().max(1);
            } else {
                for (o, opath) in &matching_occs {
                    if delete_single_occurrence(o, opath.as_deref()) {
                        deleted_occs += 1;
                        deleted_sets += 1;
                    }
                }
            }
        }
    }

    // 3) 선택 시 연관 가공 홀 피처(`IFX_R..._H`)도 타임라인에서 함께 삭제
    let mut deleted_holes = 0usize;
    if p.delete_associated_holes && !deleted_origins.is_empty() {
        let tags: Vec<String> = deleted_origins.iter().map(|pt| coord_tag(*pt)).collect();
        if let Some(tl) = doc_snap
            .as_ref()
            .and_then(|d| d.get("timeline"))
            .and_then(|v| v.as_array())
        {
            let mut hole_ids: Vec<u64> = Vec::new();
            for feat in tl {
                let fname = feat.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let Some(fid) = feat.get("id").and_then(|v| v.as_u64()) else { continue };
                if fname.starts_with("IFX_R")
                    && (fname.contains("_H ") || fname.ends_with("_H"))
                    && (p.delete_scope == "all" || tags.iter().any(|t| fname.contains(t)))
                {
                    hole_ids.push(fid);
                }
            }
            for fid in hole_ids.into_iter().rev() {
                if run_cmd("timeline.delete", json!({ "feature": fid })).is_ok() {
                    deleted_holes += 1;
                }
            }
        }
    }

    activate_root_or_path(prev_active.as_ref());

    log::log(
        Level::Info,
        &tr!(
            format!("[IFX 체결 삭제 완료] 세트 {deleted_sets}개 삭제 (컴포넌트 {deleted_comps}, 인스턴스 {deleted_occs}, 연관홀 {deleted_holes})"),
            format!("[IFX Fastener Delete Done] Removed {deleted_sets} set(s) (comps={deleted_comps}, occs={deleted_occs}, holes={deleted_holes})")
        ),
    );

    Ok(json!({
        "status": "ok",
        "entry": "delete-fastener",
        "delete_scope": p.delete_scope,
        "deleted_sets": deleted_sets,
        "deleted_components": deleted_comps,
        "deleted_occurrences": deleted_occs,
        "deleted_holes": deleted_holes
    })
    .to_string())
}

// ============================================================================
// 6. 판금 압입 하드웨어 PEM 너트·스터드·스탠드오프 (`place-sheet-hardware`)
// ============================================================================
#[derive(Debug, Deserialize)]
pub(crate) struct SheetHardwareParams {
    #[serde(default)]
    pub(crate) selection: Vec<Value>,
    #[serde(default = "default_hw_kind")]
    pub(crate) hardware_kind: String,
    #[serde(default = "default_hw_thread")]
    pub(crate) thread: String,
    #[serde(default = "default_hw_len")]
    pub(crate) length: f64,
    #[serde(default)]
    pub(crate) flip: bool,
    #[serde(default = "default_true")]
    pub(crate) auto_recognize_sheet: bool,
    #[serde(default = "default_none")]
    pub(crate) pattern_mode: String,
    #[serde(default = "default_pat_cnt")]
    pub(crate) pattern_count: usize,
    #[serde(default = "default_pat_pcd")]
    pub(crate) pattern_pcd_mm: f64,
    #[serde(default)]
    pub(crate) pattern_start_angle_deg: f64,
    #[serde(default = "default_pat_grid")]
    pub(crate) pattern_cols: usize,
    #[serde(default = "default_pat_grid")]
    pub(crate) pattern_rows: usize,
    #[serde(default = "default_pat_pitch")]
    pub(crate) pattern_pitch_x_mm: f64,
    #[serde(default = "default_pat_pitch")]
    pub(crate) pattern_pitch_y_mm: f64,
}

fn default_hw_kind() -> String { "nut".to_string() }
fn default_hw_thread() -> String { "M4".to_string() }
fn default_hw_len() -> f64 { 12.0 }
fn default_none() -> String { "none".to_string() }
fn default_pat_cnt() -> usize { 4 }
fn default_pat_pcd() -> f64 { 60.0 }
fn default_pat_grid() -> usize { 2 }
fn default_pat_pitch() -> f64 { 40.0 }

pub(crate) fn run_place_sheet_hardware(params_json: &str) -> Result<String, PluginError> {
    let p: SheetHardwareParams = serde_json::from_str(params_json)
        .map_err(|e| invalid_input("params", format!("Invalid parameters: {e}")))?;

    if p.selection.is_empty() {
        return Err(invalid_input(
            "selection",
            tr!(
                "판금 압입 하드웨어(PEM)를 배치할 판금 면, 꼭짓점, 스케치 점 또는 홀 모서리를 선택해 주세요.",
                "Please select a sheet-metal face, vertex, sketch point, or hole edge for PEM press-in hardware."
            ),
        ));
    }

    let mut face_cache: HashMap<String, Vec<BodyFaceInfo>> = HashMap::new();
    let mut edge_cache: HashMap<String, Vec<BodyEdgeInfo>> = HashMap::new();
    let mut sketch_cache: HashMap<String, CachedSketchData> = HashMap::new();
    let mut placements = collect_placements_with_flips(
        &p.selection,
        &[],
        "click",
        &mut face_cache,
        &mut edge_cache,
        &mut sketch_cache,
    );
    if placements.is_empty() {
        return Err(invalid_input(
            "selection",
            tr!(
                "선택한 항목에서 유효한 배치 좌표를 추출할 수 없습니다.",
                "Could not extract a valid placement point from selection."
            ),
        ));
    }

    // 무스케치 PCD / 격자 패턴 전개 지원
    if matches!(p.pattern_mode.as_str(), "pcd" | "grid") {
        let anchors = std::mem::take(&mut placements);
        for anchor in anchors {
            let n_dir = anchor
                .detected_vec
                .or_else(|| anchor.detected_axis.map(|(a, s)| crate::geom::axis_sign_to_vec(a, s)))
                .unwrap_or([0.0, 0.0, -1.0]);
            let pts = compute_pattern_points(
                anchor.origin,
                n_dir,
                &p.pattern_mode,
                p.pattern_count,
                p.pattern_pcd_mm,
                p.pattern_start_angle_deg,
                p.pattern_cols,
                p.pattern_rows,
                p.pattern_pitch_x_mm,
                p.pattern_pitch_y_mm,
            );
            for (pt, tag) in pts {
                let mut pl = anchor.clone();
                pl.origin = pt;
                pl.entity_tag = tag;
                placements.push(pl);
            }
        }
    }

    // 대상 바디 확인 + 필요 시 `sheet.recognize`로 판금 자동 인식
    let meas = run_cmd("inspect.measure", json!({})).unwrap_or_else(|_| json!({}));
    let mut sheet_flags: HashMap<String, (bool, f64)> = HashMap::new();
    if let Some(arr) = meas.get("bodies").and_then(|v| v.as_array()) {
        for b in arr {
            if let Some(bn) = b.get("name").and_then(|v| v.as_str()) {
                let is_sm = b.get("sheet_metal").and_then(|v| v.as_bool()).unwrap_or(false);
                let mut thick = 2.0_f64;
                if let Some(bb) = b.get("bbox") {
                    if let (Some(mn), Some(mx)) = (
                        bb.get("min").and_then(parse_vec3),
                        bb.get("max").and_then(parse_vec3),
                    ) {
                        let d0 = (mx[0] - mn[0]).abs();
                        let d1 = (mx[1] - mn[1]).abs();
                        let d2 = (mx[2] - mn[2]).abs();
                        thick = d0.min(d1).min(d2).max(0.5);
                    }
                }
                sheet_flags.insert(bn.to_string(), (is_sm, thick));
            }
        }
    }

    let mut recognized_bodies: Vec<String> = Vec::new();
    let mut placed_hw: Vec<Value> = Vec::new();
    let needs_length = matches!(p.hardware_kind.as_str(), "stud" | "standoff");

    for (idx, pl) in placements.iter().enumerate() {
        let target_body = pl
            .body_name
            .clone()
            .or_else(|| sheet_flags.keys().next().cloned())
            .ok_or_else(|| {
                invalid_input(
                    "selection",
                    tr!("대상 판금 바디를 찾지 못했습니다.", "Target sheet-metal body not found."),
                )
            })?;

        if p.auto_recognize_sheet {
            if let Some(&(is_sm, thick)) = sheet_flags.get(&target_body) {
                if !is_sm && !recognized_bodies.contains(&target_body) {
                    let rule_name = format!("IFX_Sheet_{thick:.1}mm");
                    if run_cmd(
                        "sheet.recognize",
                        json!({
                            "body": target_body,
                            "new_rule": rule_name
                        }),
                    )
                    .is_ok()
                    {
                        recognized_bodies.push(target_body.clone());
                        sheet_flags.insert(target_body.clone(), (true, thick));
                    }
                }
            }
        }

        let dir = pl
            .detected_vec
            .or_else(|| pl.detected_axis.map(|(a, s)| crate::geom::axis_sign_to_vec(a, s)))
            .unwrap_or([0.0, 0.0, -1.0]);

        let mut args = json!({
            "kind": p.hardware_kind,
            "thread": p.thread,
            "position": pl.origin,
            "direction": dir,
            "flip": p.flip,
            "targets": [target_body],
            "name": format!("IFX_PEM_{}_{}_{}", p.hardware_kind.to_uppercase(), p.thread, idx + 1)
        });
        if needs_length {
            args["length"] = json!(p.length.max(3.0));
        }

        let res = run_cmd("sheet.hardware", args)?;
        placed_hw.push(json!({
            "index": idx + 1,
            "body": target_body,
            "position": pl.origin,
            "hardware": res.get("hardware").cloned().unwrap_or(json!(null)),
            "feature": res.get("feature").cloned().unwrap_or(json!(null))
        }));
    }

    let in_preview = is_preview_mode();
    save_ifx_storage_patch(
        json!({
            "last_pem": {
                "kind": p.hardware_kind,
                "thread": p.thread,
                "count": placed_hw.len()
            }
        }),
        in_preview,
    );

    log::log(
        Level::Info,
        &tr!(
            format!(
                "[IFX 판금 PEM 완료] {} {} × {}개 배치 (자동 판금인식: {}개)",
                p.hardware_kind.to_uppercase(),
                p.thread,
                placed_hw.len(),
                recognized_bodies.len()
            ),
            format!(
                "[IFX Sheet PEM Done] Placed {}x {} {} (auto-recognized {} sheet(s))",
                placed_hw.len(),
                p.hardware_kind.to_uppercase(),
                p.thread,
                recognized_bodies.len()
            )
        ),
    );

    Ok(json!({
        "status": "ok",
        "entry": "place-sheet-hardware",
        "hardware_kind": p.hardware_kind,
        "thread": p.thread,
        "count": placed_hw.len(),
        "auto_recognized_sheets": recognized_bodies,
        "items": placed_hw
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sketchless_pcd_and_grid_patterns() {
        let pcd = compute_pattern_points(
            [100.0, 50.0, 20.0],
            [0.0, 0.0, -1.0],
            "pcd",
            6,
            80.0,
            0.0,
            2,
            2,
            40.0,
            40.0,
        );
        assert_eq!(pcd.len(), 6);
        for (pt, _) in &pcd {
            let r = ((pt[0] - 100.0).powi(2) + (pt[1] - 50.0).powi(2)).sqrt();
            assert!((r - 40.0).abs() < 1e-6, "expected radius 40, got {r}");
            assert!((pt[2] - 20.0).abs() < 1e-6);
        }

        let grid = compute_pattern_points(
            [50.0, 50.0, 10.0],
            [0.0, 0.0, -1.0],
            "grid",
            4,
            60.0,
            0.0,
            3,
            2,
            30.0,
            20.0,
        );
        assert_eq!(grid.len(), 6);
        let xs: Vec<f64> = grid.iter().map(|(pt, _)| pt[0]).collect();
        let ys: Vec<f64> = grid.iter().map(|(pt, _)| pt[1]).collect();
        let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        assert!(((max_x - min_x) - 60.0).abs() < 1e-6 || ((max_y - min_y) - 60.0).abs() < 1e-6);
        assert!(((max_x - min_x) - 20.0).abs() < 1e-6 || ((max_y - min_y) - 20.0).abs() < 1e-6);
    }
}
