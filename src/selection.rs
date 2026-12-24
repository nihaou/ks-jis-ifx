//! 원·점·면·원통 홀 내벽·직선 모서리선(EdgeAxis) 통합 해석, B-rep 캐시 및 솔리드 점유 보정

use crate::craft::plugin::log::{self, Level};
use serde_json::{json, Value};
use std::collections::HashMap;
use crate::geom::{Axis, BBox, BBoxCache, axis_sign_to_vec, build_entity_tag, dist3, extract_bbox_midpoint, extract_bbox_pair, extract_bool_any, extract_circle_diameter, extract_f64_any, extract_kind_string, extract_line_endpoints, extract_vec3_any, has_round_geometry_hint, infer_flat_axis_from_bbox, infer_line_from_1d_bbox, json_id_matches, parse_vec2, parse_vec3, point_to_bbox_dist, point_to_line_dist_3d, point_to_segment_dist_3d, project_point_to_line_3d, vec_cross, vec_dot, vec_neg, vec_norm};
use crate::run_cmd;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlacementKind {
    Circle,
    Counterbore,
    SketchPoint,
    CylinderFace,
    PlanarCenter,
    PlanarPoint,
    VertexPoint,
    EdgeAxis,
}

impl PlacementKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            PlacementKind::Circle => tr!("원형 홀/스케치", "Circular Hole/Sketch"),
            PlacementKind::Counterbore => tr!("카운터보어", "Counterbore"),
            PlacementKind::SketchPoint => tr!("스케치 점", "Sketch Point"),
            PlacementKind::CylinderFace => tr!("원통 서피스면", "Cylindrical Face"),
            PlacementKind::PlanarCenter => tr!("면 중심", "Face Center"),
            PlacementKind::PlanarPoint => tr!("평면 클릭점", "Planar Pick Point"),
            PlacementKind::VertexPoint => tr!("꼭짓점", "Vertex"),
            PlacementKind::EdgeAxis => tr!("모서리선 축방향", "Edge Axis"),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedPlacement {
    pub(crate) kind: PlacementKind,
    pub(crate) origin: [f64; 3],
    pub(crate) detected_axis: Option<(Axis, f64)>,
    pub(crate) detected_vec: Option<[f64; 3]>,
    pub(crate) flat_axis: Option<Axis>,
    pub(crate) cyl_span: Option<(f64, f64)>,
    pub(crate) detected_depth: Option<f64>,
    pub(crate) click_point: Option<[f64; 3]>,
    pub(crate) detected_diameter: Option<f64>,
    pub(crate) body_name: Option<String>,
    pub(crate) owner_face_ref: Option<Value>,
    pub(crate) entity_tag: String,
    pub(crate) indiv_flip: bool,
    pub(crate) is_existing_cb_seat: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedFaceInfo {
    pub(crate) point: Option<[f64; 3]>,
    pub(crate) bbox_mid: Option<[f64; 3]>,
    pub(crate) inward_axis: Option<(Axis, f64)>,
    pub(crate) inward_vec: Option<[f64; 3]>,
    pub(crate) flat_axis: Option<Axis>,
    pub(crate) body_name: Option<String>,
}

pub(crate) fn collect_body_names_recursive(v: &Value, depth: usize, out: &mut Vec<String>) {
    if depth > 7 {
        return;
    }
    let mut push_unique = |s: &str| {
        let trimmed = s.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("IFX_")
            && !out.iter().any(|x| x == trimmed)
        {
            out.push(trimmed.to_string());
        }
    };

    if let Some(obj) = v.as_object() {
        if let Some(cname) = obj.get("name").and_then(|x| x.as_str()) {
            if cname.starts_with("IFX_") {
                return;
            }
        }
        for key in ["bodies", "solids", "body_names", "created_bodies"] {
            if let Some(val) = obj.get(key) {
                if let Some(arr) = val.as_array() {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            push_unique(s);
                        } else if let Some(s) = item
                            .get("name")
                            .or_else(|| item.get("body"))
                            .and_then(|n| n.as_str())
                        {
                            push_unique(s);
                        }
                    }
                } else if let Some(map) = val.as_object() {
                    for (k, item) in map {
                        if !k.is_empty() && !k.starts_with("IFX_") {
                            push_unique(k);
                        }
                        if let Some(s) = item
                            .get("name")
                            .or_else(|| item.get("body"))
                            .and_then(|n| n.as_str())
                        {
                            push_unique(s);
                        }
                    }
                }
            }
        }
        if let Some(b) = obj.get("body").and_then(|x| x.as_str()) {
            push_unique(b);
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                collect_body_names_recursive(sub, depth + 1, out);
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if elem.is_object() || elem.is_array() {
                collect_body_names_recursive(elem, depth + 1, out);
            }
        }
    }
}

/// document.inspect, component.list 및 필요 시 timeline.inspect에서 비-IFX 바디 이름 목록을 1회만 조회합니다.
pub(crate) fn list_non_ifx_body_names() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if let Ok(doc) = run_cmd("document.inspect", json!({})) {
        collect_body_names_recursive(&doc, 0, &mut names);
    }
    if names.is_empty() {
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            collect_body_names_recursive(&list_res, 0, &mut names);
        }
    }
    names
}

/// 스케치 원·점만 단독 선택해 body 이름이 비어 있을 때, 캐시된 바디 목록에서
/// 현재 중심(pt)에 가장 가까이 닿아 있는 솔리드 바디의 BBox를 자동 탐색합니다. (안전 반경 30mm)
pub(crate) fn find_nearest_body_bbox(
    pt: [f64; 3],
    body_names_cache: &mut Option<Vec<String>>,
    cache: &mut BBoxCache,
) -> Option<(String, BBox)> {
    let names = body_names_cache.get_or_insert_with(list_non_ifx_body_names);
    let mut best: Option<(f64, String, BBox)> = None;
    for bname in names.iter() {
        if let Some(bbox) = resolve_body_bbox_cached(bname, cache) {
            let dist = point_to_bbox_dist(pt, bbox);
            if dist <= 30.0 && best.as_ref().map(|(bd, _, _)| dist < *bd).unwrap_or(true) {
                best = Some((dist, bname.clone(), bbox));
            }
        }
    }
    best.map(|(_, name, bbox)| (name, bbox))
}

pub(crate) fn resolve_body_bbox_cached(
    body_name: &str,
    cache: &mut BBoxCache,
) -> Option<BBox> {
    if let Some(entry) = cache.get(body_name) {
        return *entry;
    }
    // SolidCraft 공식 inspect.measure 규격: "bodies": [name] 배열 전달 (`body` 단수 키는 unknown key 오류)
    let result = run_cmd("inspect.measure", json!({ "bodies": [body_name] }))
        .ok()
        .and_then(|res| extract_bbox_pair(&res, 0));
    cache.insert(body_name.to_string(), result);
    result
}

type CylinderFaceAnalysis = (Axis, [f64; 3], f64, Option<(f64, f64)>);

/// 원통 서피스면(구멍 내벽 / 원통 보스)의 축(X/Y/Z), 중심, 지름, 축 방향 구간(min_a, max_a)을 추출합니다.
fn analyze_cylindrical_face(
    res: &Value,
    click_pt: Option<[f64; 3]>,
) -> Option<CylinderFaceAnalysis> {
    let explicit_dia = extract_f64_any(res, &["diameter", "diameter_mm", "dia", "dia_mm"], 0)
        .or_else(|| extract_f64_any(res, &["radius", "radius_mm", "r"], 0).map(|r| r * 2.0));
    let explicit_axis = extract_vec3_any(res, &["axis", "axis_direction", "direction"], 0)
        .and_then(|v| Axis::from_vector(v).map(|(a, _)| a));
    let explicit_center = extract_vec3_any(
        res,
        &["axis_origin", "center", "center_mm", "centre", "centre_mm", "centroid", "origin"],
        0,
    );
    let bbox = extract_bbox_pair(res, 0);

    // 1) 축 판별: 명시적 axis 우선, 없으면 3D BBox + 클릭점 반경 일치도로 추론
    let axis = if let Some(ax) = explicit_axis {
        ax
    } else if let Some((mn, mx)) = bbox {
        let dims = [
            (mx[0] - mn[0]).abs(),
            (mx[1] - mn[1]).abs(),
            (mx[2] - mn[2]).abs(),
        ];
        let mid = [
            0.5 * (mn[0] + mx[0]),
            0.5 * (mn[1] + mx[1]),
            0.5 * (mn[2] + mx[2]),
        ];

        // 각 후보 축(Z, X, Y)에 대해 단면 두 변이 원형(거의 동일)이고 클릭점이 원통 벽면에 놓이는지 점수화
        let mut best: Option<(Axis, f64)> = None;
        for cand in [Axis::Z, Axis::X, Axis::Y] {
            let ai = cand.idx();
            let (u, v) = match cand {
                Axis::Z => (0usize, 1usize),
                Axis::X => (1usize, 2usize),
                Axis::Y => (0usize, 2usize),
            };
            let du = dims[u];
            let dv = dims[v];
            let da = dims[ai];
            if du < 0.5 || dv < 0.5 || da < 0.2 {
                continue;
            }
            let max_r_dim = du.max(dv);
            if max_r_dim > 200.0 {
                continue;
            }
            let circ_err = (du - dv).abs() / max_r_dim;
            if circ_err > 0.14 {
                continue;
            }

            let d_est = 0.5 * (du + dv);
            let r_est = d_est * 0.5;
            let mut score = circ_err * 10.0;

            // 명시 지름이 있으면 일치도 반영
            if let Some(ed) = explicit_dia {
                score += ((d_est - ed).abs() / ed.max(1.0)) * 8.0;
            }
            // 클릭점이 원통 벽면(반지름 R) 위에 있는지 검증 (H == D 인 정사각 원통도 정확히 판별!)
            if let Some(cp) = click_pt {
                let rad_dist = ((cp[u] - mid[u]).powi(2) + (cp[v] - mid[v]).powi(2)).sqrt();
                let wall_err = (rad_dist - r_est).abs() / r_est.max(0.5);
                score += wall_err * 6.0;
            }
            // 단면 지름과 축 길이가 다르면 약간 가점
            if (da - d_est).abs() > 0.3 {
                score -= 0.15;
            }

            if best.map(|(_, bs)| score < bs).unwrap_or(true) {
                best = Some((cand, score));
            }
        }
        best?.0
    } else {
        return None;
    };

    let ai = axis.idx();
    let (u, v) = match axis {
        Axis::Z => (0usize, 1usize),
        Axis::X => (1usize, 2usize),
        Axis::Y => (0usize, 2usize),
    };

    let dia = explicit_dia.or_else(|| {
        bbox.map(|(mn, mx)| 0.5 * ((mx[u] - mn[u]).abs() + (mx[v] - mn[v]).abs()))
    })?;
    if !dia.is_finite() || dia < 0.5 || dia > 200.0 {
        return None;
    }

    let center = explicit_center
        .or_else(|| bbox.map(|(mn, mx)| [0.5 * (mn[0] + mx[0]), 0.5 * (mn[1] + mx[1]), 0.5 * (mn[2] + mx[2])]))
        .or(click_pt)?;

    let span = bbox.and_then(|(mn, mx)| {
        let lo = mn[ai].min(mx[ai]);
        let hi = mn[ai].max(mx[ai]);
        if (hi - lo) > 0.2 {
            Some((lo, hi))
        } else {
            None
        }
    });

    Some((axis, center, dia, span))
}

#[derive(Debug, Clone)]
pub(crate) struct BodyEdgeInfo {
    pub(crate) explicit_index: Option<u64>,
    pub(crate) midpoint: Option<[f64; 3]>,
    pub(crate) length: Option<f64>,
    pub(crate) ends: Option<([f64; 3], [f64; 3])>,
}

/// SolidCraft 공식 `model.edges` 명령으로 바디의 모든 모서리(`index`, `midpoint`, `length`, `ends`)를
/// 바디당 1회만 조회해 캐시합니다. 직선 모서리 축방향 정렬 및 원통 홀 실제 축 구간(`extent`) 계산에 사용됩니다.
fn get_body_edges_cached<'a>(
    body_name: &str,
    cache: &'a mut HashMap<String, Vec<BodyEdgeInfo>>,
) -> &'a [BodyEdgeInfo] {
    if !cache.contains_key(body_name) {
        let mut parsed: Vec<BodyEdgeInfo> = Vec::new();
        if let Ok(res) = run_cmd("model.edges", json!({ "body": body_name })) {
            let arr_opt = res
                .get("edges")
                .or_else(|| res.get("items"))
                .and_then(|v| v.as_array())
                .or_else(|| res.as_array());
            if let Some(arr) = arr_opt {
                for e in arr {
                    let explicit_index = e.get("index").and_then(|v| v.as_u64());
                    let midpoint = e
                        .get("midpoint")
                        .or_else(|| e.get("mid"))
                        .or_else(|| e.get("point"))
                        .and_then(parse_vec3);
                    let length = e
                        .get("length")
                        .or_else(|| e.get("length_mm"))
                        .and_then(|v| v.as_f64());
                    let ends = e
                        .get("ends")
                        .and_then(|v| v.as_array())
                        .and_then(|a| {
                            if a.len() >= 2 {
                                Some((parse_vec3(&a[0])?, parse_vec3(&a[a.len() - 1])?))
                            } else {
                                None
                            }
                        })
                        .or_else(|| extract_line_endpoints(e, 0));
                    parsed.push(BodyEdgeInfo {
                        explicit_index,
                        midpoint,
                        length,
                        ends,
                    });
                }
            }
        }
        cache.insert(body_name.to_string(), parsed);
    }
    cache.get(body_name).map(|v| v.as_slice()).unwrap_or(&[])
}

struct MatchedBodyEdge {
    ends: Option<([f64; 3], [f64; 3])>,
    midpoint: Option<[f64; 3]>,
    length: Option<f64>,
}

/// 선택한 바디 직선 모서리(`raw_edge`)의 양 끝점 `(p0, p1)`, 중점(`midpoint`), 길이(`length`)를
/// `model.edges` 캐시에서 조회합니다. (`ends`가 없는 구버전 응답에서도 `midpoint`+`length`를 보존합니다.)
fn match_edge_in_model_edges(
    raw_edge: &Value,
    fallback_pt: Option<[f64; 3]>,
    edge_cache: &mut HashMap<String, Vec<BodyEdgeInfo>>,
) -> Option<MatchedBodyEdge> {
    let body_name = raw_edge.get("body").and_then(|v| v.as_str())?;
    if body_name.is_empty() {
        return None;
    }
    let edges = get_body_edges_cached(body_name, edge_cache);
    if edges.is_empty() {
        return None;
    }
    let check_straight = |e: &BodyEdgeInfo| -> Option<([f64; 3], [f64; 3])> {
        let (p0, p1) = e.ends?;
        let chord = dist3(p0, p1);
        if chord <= 0.2 {
            return None;
        }
        let is_straight = e
            .length
            .map(|len| (len - chord).abs() <= len.max(1.0) * 0.08)
            .unwrap_or(true);
        if is_straight { Some((p0, p1)) } else { None }
    };

    // 1) index 정확 매칭
    if let Some(si) = raw_edge.get("index").and_then(|v| v.as_u64()) {
        let cand = edges
            .iter()
            .find(|e| e.explicit_index == Some(si))
            .or_else(|| edges.get(si as usize));
        if let Some(e) = cand {
            if let Some((p0, p1)) = check_straight(e) {
                let ok = fallback_pt
                    .map(|cp| point_to_segment_dist_3d(cp, p0, p1) <= 3.0)
                    .unwrap_or(true);
                if ok {
                    return Some(MatchedBodyEdge {
                        ends: Some((p0, p1)),
                        midpoint: e.midpoint,
                        length: e.length,
                    });
                }
            } else if e.midpoint.is_some() || e.length.is_some() {
                return Some(MatchedBodyEdge {
                    ends: None,
                    midpoint: e.midpoint,
                    length: e.length,
                });
            }
        }
    }

    // 2) 클릭점(`fallback_pt`) 근접 매칭 (ends 보유 직선 우선 -> midpoint 근접 폴백)
    if let Some(cp) = fallback_pt {
        let mut best_ends: Option<(f64, MatchedBodyEdge)> = None;
        let mut best_mid: Option<(f64, MatchedBodyEdge)> = None;
        for e in edges {
            if let Some((p0, p1)) = check_straight(e) {
                let d = point_to_segment_dist_3d(cp, p0, p1);
                if d <= 3.0 && best_ends.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                    best_ends = Some((
                        d,
                        MatchedBodyEdge {
                            ends: Some((p0, p1)),
                            midpoint: e.midpoint,
                            length: e.length,
                        },
                    ));
                }
            } else if let Some(mp) = e.midpoint {
                let dm = dist3(cp, mp);
                let max_r = e.length.map(|l| l * 0.55 + 2.0).unwrap_or(100.0);
                if dm <= max_r && best_mid.as_ref().map(|(bd, _)| dm < *bd).unwrap_or(true) {
                    best_mid = Some((
                        dm,
                        MatchedBodyEdge {
                            ends: None,
                            midpoint: Some(mp),
                            length: e.length,
                        },
                    ));
                }
            }
        }
        if let Some((_, m)) = best_ends {
            return Some(m);
        }
        if let Some((_, m)) = best_mid {
            return Some(m);
        }
    }
    None
}

type LineEndpoints = ([f64; 3], [f64; 3]);
type InferredStraightEdge = ([f64; 3], Option<LineEndpoints>);

/// SolidCraft 버전과 무관하게 100% 동작하는 기하학적 직선 모서리 해석기:
/// `model.faces` 캐시에서 모서리 위 점(`probe_pt`)을 공유하는 비평행 인접 두 평면(법선 n1, n2)을 찾아
/// 교선 단위 방향 벡터 `d_edge = normalize(n1 × n2)`를 산출하고,
/// (1) `midpoint + length` 또는 (2) 양 끝 평면과의 레이-평면 교차로 정확한 3D 양 끝점 `(p0, p1)`을 복원합니다.
/// 반환: `Some((edge_dir, Option<(p0, p1)>))`
fn infer_straight_edge_from_adjacent_faces(
    body_name: &str,
    probe_pt: [f64; 3],
    midpoint_opt: Option<[f64; 3]>,
    known_len_opt: Option<f64>,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<InferredStraightEdge> {
    let faces = get_body_faces_cached(body_name, face_cache);
    if faces.is_empty() {
        return None;
    }

    // 중점이 있으면 모서리 꼭짓점(3면 교차)에서 멀리 떨어져 있어 정확히 2면만 매칭됨
    let sample_pt = midpoint_opt.unwrap_or(probe_pt);

    let mut incident: Vec<(f64, f64, [f64; 3])> = Vec::new();
    for f in faces {
        if f.is_cylindrical {
            continue;
        }
        let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
            continue;
        };
        let dv = [
            sample_pt[0] - fref[0],
            sample_pt[1] - fref[1],
            sample_pt[2] - fref[2],
        ];
        let pdist = vec_dot(dv, fnorm).abs();
        if pdist <= 0.75 {
            let cdist = dist3(sample_pt, f.centroid.unwrap_or(fref));
            incident.push((pdist, cdist, fnorm));
        }
    }
    incident.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });

    if incident.len() < 2 {
        return None;
    }

    // 주어진 방향 벡터 `d`에 대해 양 끝 평면과의 레이-평면 교차로 [p0, p1] 산출
    let intersect_end_caps = |base_pt: [f64; 3], d: [f64; 3]| -> Option<([f64; 3], [f64; 3], f64)> {
        let mut t_pos: Option<f64> = None;
        let mut t_neg: Option<f64> = None;
        for f in faces {
            if f.is_cylindrical {
                continue;
            }
            let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
                continue;
            };
            let denom = vec_dot(fnorm, d);
            if denom.abs() <= 0.15 {
                continue;
            }
            let diff = [
                fref[0] - base_pt[0],
                fref[1] - base_pt[1],
                fref[2] - base_pt[2],
            ];
            let t = vec_dot(diff, fnorm) / denom;
            if denom > 0.15 && t > 0.05 {
                if t_pos.map(|tp| t < tp).unwrap_or(true) {
                    t_pos = Some(t);
                }
            } else if denom < -0.15 && t < -0.05 && t_neg.map(|tn| t > tn).unwrap_or(true) {
                t_neg = Some(t);
            }
        }
        let (tn, tp) = (t_neg?, t_pos?);
        let span = tp - tn;
        if span <= 0.2 {
            return None;
        }
        let p0 = [
            base_pt[0] + tn * d[0],
            base_pt[1] + tn * d[1],
            base_pt[2] + tn * d[2],
        ];
        let p1 = [
            base_pt[0] + tp * d[0],
            base_pt[1] + tp * d[1],
            base_pt[2] + tp * d[2],
        ];
        Some((p0, p1, span))
    };

    // 비평행 인접 두 평면 쌍 중 최적(평면 밀착도 + 알려진 모서리 길이 일치도) 선택
    let mut best_cand: Option<(f64, [f64; 3], Option<LineEndpoints>)> = None;
    let lim = incident.len().min(6);
    for i in 0..lim {
        for j in (i + 1)..lim {
            let n1 = incident[i].2;
            let n2 = incident[j].2;
            if vec_dot(n1, n2).abs() >= 0.985 {
                continue;
            }
            let Some(d) = vec_norm(vec_cross(n1, n2)) else {
                continue;
            };
            let mut score = (incident[i].0 + incident[j].0) * 100.0 + (incident[i].1 + incident[j].1) * 0.001;
            let cap_res = intersect_end_caps(sample_pt, d);
            let ends_opt = if let (Some(mp), Some(len)) = (midpoint_opt, known_len_opt.filter(|l| *l > 0.2)) {
                let half = len * 0.5;
                Some((
                    [mp[0] - half * d[0], mp[1] - half * d[1], mp[2] - half * d[2]],
                    [mp[0] + half * d[0], mp[1] + half * d[1], mp[2] + half * d[2]],
                ))
            } else {
                cap_res.map(|(a, b, _)| (a, b))
            };
            if let (Some(kl), Some((_, _, span))) = (known_len_opt.filter(|l| *l > 0.2), cap_res) {
                score += (span - kl).abs() * 10.0;
            }
            if best_cand.as_ref().map(|(bs, _, _)| score < *bs).unwrap_or(true) {
                best_cand = Some((score, d, ends_opt));
            }
        }
    }

    best_cand.map(|(_, d, ends)| (d, ends))
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct BodyFaceInfo {
    pub(crate) explicit_index: Option<u64>,
    pub(crate) arr_index: usize,
    pub(crate) name: Option<String>,
    pub(crate) centroid: Option<[f64; 3]>,
    pub(crate) point: Option<[f64; 3]>,
    pub(crate) normal: Option<[f64; 3]>,
    pub(crate) is_planar: Option<bool>,
    pub(crate) is_cylindrical: bool,
    pub(crate) cyl_axis: Option<[f64; 3]>,
    pub(crate) cyl_origin: Option<[f64; 3]>,
    pub(crate) cyl_dia: Option<f64>,
    pub(crate) area: Option<f64>,
}

/// `model.faces` 명령으로 바디의 모든 면(centroid, normal, point, planar, cylinder)을 1회만 조회해 캐시합니다.
pub(crate) fn get_body_faces_cached<'a>(
    body_name: &str,
    cache: &'a mut HashMap<String, Vec<BodyFaceInfo>>,
) -> &'a [BodyFaceInfo] {
    if !cache.contains_key(body_name) {
        let mut parsed: Vec<BodyFaceInfo> = Vec::new();
        if let Ok(res) = run_cmd("model.faces", json!({ "body": body_name })) {
            let arr_opt = res
                .get("faces")
                .or_else(|| res.get("items"))
                .and_then(|v| v.as_array())
                .or_else(|| res.as_array());
            if let Some(arr) = arr_opt {
                for (arr_index, f) in arr.iter().enumerate() {
                    let explicit_index = f.get("index").and_then(|v| v.as_u64());
                    let name = f
                        .get("name")
                        .or_else(|| f.get("id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let centroid = f
                        .get("centroid")
                        .or_else(|| f.get("center"))
                        .or_else(|| f.get("center_mm"))
                        .or_else(|| f.get("centre"))
                        .and_then(parse_vec3);
                    let point = f
                        .get("point")
                        .or_else(|| f.get("origin"))
                        .and_then(parse_vec3);
                    let surf_obj = f.get("surface").and_then(|v| v.as_object());
                    let plane_obj = f.get("plane").and_then(|v| v.as_object());
                    let normal = f
                        .get("normal")
                        .or_else(|| f.get("face_normal"))
                        .or_else(|| plane_obj.and_then(|p| p.get("normal")))
                        .or_else(|| surf_obj.and_then(|s| s.get("normal")))
                        .and_then(parse_vec3)
                        .and_then(vec_norm);
                    let cyl_obj = f
                        .get("cylinder")
                        .or_else(|| surf_obj.and_then(|s| s.get("cylinder")));
                    let kind_lc = f
                        .get("surface_type")
                        .or_else(|| f.get("kind"))
                        .or_else(|| f.get("surface").filter(|v| v.is_string()))
                        .or_else(|| surf_obj.and_then(|s| s.get("type").or_else(|| s.get("kind"))))
                        .or_else(|| f.get("type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let flat_dia = f
                        .get("diameter")
                        .or_else(|| f.get("diameter_mm"))
                        .and_then(|v| v.as_f64())
                        .or_else(|| {
                            f.get("radius")
                                .or_else(|| f.get("radius_mm"))
                                .and_then(|v| v.as_f64())
                                .map(|r| r * 2.0)
                        });
                    let is_cylindrical = cyl_obj.is_some()
                        || kind_lc.contains("cyl")
                        || kind_lc.contains("cone")
                        || flat_dia.is_some();
                    let cyl_axis = cyl_obj
                        .and_then(|c| {
                            c.get("axis")
                                .or_else(|| c.get("axis_direction"))
                                .or_else(|| c.get("direction"))
                                .and_then(parse_vec3)
                        })
                        .or_else(|| {
                            if is_cylindrical {
                                f.get("axis")
                                    .or_else(|| f.get("axis_direction"))
                                    .or_else(|| f.get("direction"))
                                    .and_then(parse_vec3)
                            } else {
                                None
                            }
                        })
                        .and_then(vec_norm);
                    let cyl_origin = cyl_obj
                        .and_then(|c| {
                            c.get("origin")
                                .or_else(|| c.get("axis_origin"))
                                .or_else(|| c.get("center"))
                                .and_then(parse_vec3)
                        })
                        .or_else(|| {
                            if is_cylindrical {
                                f.get("axis_origin")
                                    .or_else(|| f.get("center"))
                                    .or_else(|| f.get("origin"))
                                    .or_else(|| f.get("centroid"))
                                    .and_then(parse_vec3)
                            } else {
                                None
                            }
                        });
                    let cyl_dia = cyl_obj
                        .and_then(|c| {
                            c.get("diameter")
                                .and_then(|v| v.as_f64())
                                .or_else(|| c.get("radius").and_then(|v| v.as_f64()).map(|r| r * 2.0))
                        })
                        .or(flat_dia);
                    let is_planar = f
                        .get("planar")
                        .or_else(|| f.get("is_planar"))
                        .and_then(|v| v.as_bool())
                        .or_else(|| {
                            if plane_obj.is_some() || kind_lc.contains("plan") {
                                Some(true)
                            } else if is_cylindrical {
                                Some(false)
                            } else {
                                None
                            }
                        });
                    let area = f
                        .get("area_mm2")
                        .or_else(|| f.get("area"))
                        .and_then(|v| v.as_f64())
                        .filter(|a| a.is_finite() && *a > 0.0);
                    parsed.push(BodyFaceInfo {
                        explicit_index,
                        arr_index,
                        name,
                        centroid,
                        point,
                        normal,
                        is_planar,
                        is_cylindrical,
                        cyl_axis,
                        cyl_origin,
                        cyl_dia,
                        area,
                    });
                }
            }
        }
        cache.insert(body_name.to_string(), parsed);
    }
    cache.get(body_name).map(|v| v.as_slice()).unwrap_or(&[])
}

/// 선택한 face(`raw_face` + 선택적 `inspect.measure` 응답)를 `model.faces` 목록에서 정확히 매칭합니다.
fn match_face_in_model_faces(
    raw_face: &Value,
    measure_res: Option<&Value>,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<BodyFaceInfo> {
    let body_name = raw_face
        .get("body")
        .and_then(|v| v.as_str())
        .or_else(|| {
            measure_res.and_then(|r| {
                r.get("body")
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        r.get("items")
                            .and_then(|a| a.as_array())
                            .and_then(|a| a.first())
                            .and_then(|it| it.get("body"))
                            .and_then(|v| v.as_str())
                    })
            })
        })?;
    if body_name.is_empty() {
        return None;
    }

    let sel_index = raw_face.get("index").and_then(|v| v.as_u64()).or_else(|| {
        measure_res.and_then(|r| {
            r.get("index")
                .and_then(|v| v.as_u64())
                .or_else(|| {
                    r.get("items")
                        .and_then(|a| a.as_array())
                        .and_then(|a| a.first())
                        .and_then(|it| it.get("index"))
                        .and_then(|v| v.as_u64())
                })
        })
    });
    let sel_name = raw_face.get("name").and_then(|v| v.as_str());
    let ref_pt = raw_face
        .get("point")
        .and_then(parse_vec3)
        .or_else(|| measure_res.and_then(|r| extract_vec3_any(r, &["origin", "point", "centroid", "center"], 0)));
    let meas_normal = measure_res
        .and_then(|r| extract_vec3_any(r, &["normal", "face_normal", "plane_normal"], 0))
        .and_then(vec_norm);

    let faces = get_body_faces_cached(body_name, face_cache);
    if faces.is_empty() {
        return None;
    }

    // 1) 이름 일치 우선
    if let Some(sn) = sel_name {
        if let Some(f) = faces.iter().find(|f| f.name.as_deref() == Some(sn)) {
            return Some(f.clone());
        }
    }

    // 2) index 일치 (점/법선이 있으면 평면 거리까지 교차 검증)
    if let Some(si) = sel_index {
        let idx_cand = faces
            .iter()
            .find(|f| f.explicit_index == Some(si))
            .or_else(|| faces.get(si as usize));
        if let Some(f) = idx_cand {
            let consistent = match (ref_pt, f.normal, f.point.or(f.centroid)) {
                (Some(rp), Some(fnorm), Some(fref)) if !f.is_cylindrical => {
                    let dv = [rp[0] - fref[0], rp[1] - fref[1], rp[2] - fref[2]];
                    vec_dot(dv, fnorm).abs() <= 0.65
                }
                _ => true,
            };
            if consistent {
                return Some(f.clone());
            }
        }
    }

    // 3) 기하 근접도(평면 거리 + 법선 일치도 + 중심 거리) 기반 매칭
    if let Some(rp) = ref_pt {
        let mut best: Option<(f64, &BodyFaceInfo)> = None;
        for f in faces {
            let f_ref = f.point.or(f.centroid).or(f.cyl_origin);
            let Some(fr) = f_ref else { continue };
            let mut score = dist3(rp, fr) * 0.01;
            if let Some(fnorm) = f.normal {
                let dv = [rp[0] - fr[0], rp[1] - fr[1], rp[2] - fr[2]];
                let pdist = vec_dot(dv, fnorm).abs();
                if pdist > 2.5 {
                    continue;
                }
                score += pdist * 1000.0;
                if let Some(mn) = meas_normal {
                    let align = vec_dot(mn, fnorm).abs();
                    if align < 0.95 {
                        score += (1.0 - align) * 500.0;
                    }
                }
            }
            if best.map(|(bs, _)| score < bs).unwrap_or(true) {
                best = Some((score, f));
            }
        }
        if let Some((_, f)) = best {
            return Some(f.clone());
        }
    }

    None
}

/// `inspect.classify_points`를 호출해 바디 표면 위의 3D 점 `pt`에서 정확한 바깥쪽 법선을 읽습니다.
fn classify_point_outward_normal_with_face(
    body_name: &str,
    pt: [f64; 3],
    face_hint: Option<&str>,
) -> Option<[f64; 3]> {
    if let Some(fname) = face_hint.filter(|s| !s.is_empty()) {
        if let Ok(res) = run_cmd(
            "inspect.classify_points",
            json!({
                "body": body_name,
                "points": [pt],
                "face": fname
            }),
        ) {
            if let Some(n) = extract_vec3_any(&res, &["normal", "surface_normal", "face_normal"], 0).and_then(vec_norm) {
                return Some(n);
            }
        }
    }
    let res = run_cmd(
        "inspect.classify_points",
        json!({
            "body": body_name,
            "points": [pt]
        }),
    )
    .ok()?;
    extract_vec3_any(&res, &["normal", "surface_normal", "face_normal"], 0).and_then(vec_norm)
}

fn classify_point_outward_normal(body_name: &str, pt: [f64; 3]) -> Option<[f64; 3]> {
    classify_point_outward_normal_with_face(body_name, pt, None)
}

/// `inspect.classify_points`로 실제 B-rep 솔리드 내부 점유를 직접 판정해
/// 스케치 원·스케치 돌출 홀·순정 홀·점 선택 모두 100% 판재 안쪽(solid inside)을 향하도록 보정합니다.
/// - 홀 반지름(`hole_dia`)이 있으면 홀 외곽 테두리(`r + 1.0mm`) 4방향을, 없으면 중심+주변 5점을
///   `+0.6mm * dir` vs `-0.6mm * dir` 양측으로 1회 일괄 질의(호스트 호출 1회)합니다.
/// - 반환: `Some((fixed_inward_dir, was_flipped))`
pub(crate) fn orient_inward_by_solid_occupancy(
    body_name: &str,
    pos: [f64; 3],
    dir_vec: [f64; 3],
    hole_dia_opt: Option<f64>,
) -> Option<([f64; 3], bool)> {
    let n = vec_norm(dir_vec)?;
    let ref_v = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = vec_norm(vec_cross(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = vec_norm(vec_cross(n, u)).unwrap_or([0.0, 1.0, 0.0]);

    let eps = 0.35_f64;
    let mut radial_offsets: Vec<[f64; 3]> = Vec::new();
    let r_ring = hole_dia_opt
        .filter(|d| d.is_finite() && *d > 0.4 && *d < 150.0)
        .map(|d| d * 0.5 + 1.0)
        .unwrap_or(0.0);

    if r_ring > 0.2 {
        radial_offsets.push([0.0, 0.0, 0.0]);
        for (cu, cv) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            radial_offsets.push([
                (cu * u[0] + cv * v[0]) * r_ring,
                (cu * u[1] + cv * v[1]) * r_ring,
                (cu * u[2] + cv * v[2]) * r_ring,
            ]);
        }
    } else {
        radial_offsets.push([0.0, 0.0, 0.0]);
        let diag = std::f64::consts::FRAC_1_SQRT_2;
        for (cu, cv) in [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (diag, diag),
            (diag, -diag),
            (-diag, diag),
            (-diag, -diag),
        ] {
            radial_offsets.push([
                (cu * u[0] + cv * v[0]) * 1.0,
                (cu * u[1] + cv * v[1]) * 1.0,
                (cu * u[2] + cv * v[2]) * 1.0,
            ]);
        }
    }

    let half = radial_offsets.len();
    let mut pts: Vec<[f64; 3]> = Vec::with_capacity(half * 2);
    // 앞쪽 절반: +eps * n 방향(현재 가정된 안쪽)
    for off in &radial_offsets {
        pts.push([
            pos[0] + off[0] + eps * n[0],
            pos[1] + off[1] + eps * n[1],
            pos[2] + off[2] + eps * n[2],
        ]);
    }
    // 뒤쪽 절반: -eps * n 방향(반대쪽)
    for off in &radial_offsets {
        pts.push([
            pos[0] + off[0] - eps * n[0],
            pos[1] + off[1] - eps * n[1],
            pos[2] + off[2] - eps * n[2],
        ]);
    }

    let res = run_cmd(
        "inspect.classify_points",
        json!({
            "body": body_name,
            "points": pts
        }),
    )
    .ok()?;

    let results = res.get("results").and_then(|x| x.as_array())?;
    if results.len() < half * 2 {
        return None;
    }

    let is_inside = |val: &Value| -> bool {
        val.get("class")
            .and_then(|c| c.as_str())
            .map(|s| s.eq_ignore_ascii_case("inside"))
            .unwrap_or(false)
    };

    let inside_plus = results[..half].iter().filter(|r| is_inside(r)).count();
    let inside_minus = results[half..half * 2].iter().filter(|r| is_inside(r)).count();

    if inside_plus > inside_minus {
        Some((n, false))
    } else if inside_minus > inside_plus {
        Some((vec_neg(n), true))
    } else {
        None
    }
}

/// 임의의 3D 경사면/평면 위 점(`pt`)에서 소속 바디와 정확한 안쪽 수직 법선(`inward_vec`)을 찾습니다.
/// 1순위: `inspect.classify_points` (B-rep 정밀 트리밍 면 법선)
/// 2순위: `model.faces` 평면 방정식 `|(pt - face_ref) · normal| <= 0.6 mm` 매칭
pub(crate) fn infer_inclined_inward_normal_at_point(
    pt: [f64; 3],
    preferred_body: Option<&str>,
    body_names_cache: &mut Option<Vec<String>>,
    bbox_cache: &mut BBoxCache,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<(String, [f64; 3], &'static str)> {
    let mut candidates: Vec<(f64, String)> = Vec::new();
    if let Some(pb) = preferred_body {
        if !pb.is_empty() {
            candidates.push((-1.0, pb.to_string()));
        }
    }
    let names = body_names_cache.get_or_insert_with(list_non_ifx_body_names).clone();
    for bname in names {
        if candidates.iter().any(|(_, existing)| existing == &bname) {
            continue;
        }
        if let Some(bbox) = resolve_body_bbox_cached(&bname, bbox_cache) {
            let d = point_to_bbox_dist(pt, bbox);
            if d <= 5.0 {
                candidates.push((d, bname));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // 1순위: inspect.classify_points (경사면·곡면 모두 B-rep 정밀 법선 반환)
    for (_, bname) in &candidates {
        if let Some(out_n) = classify_point_outward_normal(bname, pt) {
            return Some((
                bname.clone(),
                vec_neg(out_n),
                tr!("B-rep 점 법선(classify_points)", "B-rep Point Normal (classify_points)"),
            ));
        }
    }

    // 2순위: model.faces 평면 방정식 매칭 (모든 경사 평면 지원)
    let mut best_face: Option<(f64, String, [f64; 3])> = None;
    for (_, bname) in &candidates {
        let faces = get_body_faces_cached(bname, face_cache);
        for f in faces {
            if f.is_cylindrical {
                continue;
            }
            let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
                continue;
            };
            let dv = [pt[0] - fref[0], pt[1] - fref[1], pt[2] - fref[2]];
            let plane_dist = vec_dot(dv, fnorm).abs();
            if plane_dist <= 0.8 {
                let center_dist = dist3(pt, f.centroid.unwrap_or(fref));
                let score = plane_dist * 100.0 + center_dist * 0.01;
                if best_face.as_ref().map(|(bs, _, _)| score < *bs).unwrap_or(true) {
                    best_face = Some((score, bname.clone(), vec_neg(fnorm)));
                }
            }
        }
    }
    if let Some((_, bname, in_n)) = best_face {
        return Some((
            bname,
            in_n,
            tr!("경사면 평면 매칭(model.faces)", "Inclined Face Match (model.faces)"),
        ));
    }

    None
}

#[derive(Debug, Clone)]
struct DetectedCounterbore3D {
    hole_dia: f64,
    cb_dia: f64,
    seat_origin: Option<[f64; 3]>,
    seat_inward_vec: Option<[f64; 3]>,
    axis_3d: [f64; 3],
    axis_origin: [f64; 3],
}

/// `model.faces`에서 점 `pt`가 놓여 있고 법선이 `axis_dir`과 평행한 B-rep 진입 평면을 찾아
/// 정확한 판재 안쪽 단위 법선(`-outward_normal`)과 면 참조(`{"body", "index", "point"}`)를 반환합니다.
/// - 순정 홀(`solid.hole`)·돌출 컷·카운터보어·스케치 원 등 원형 커브의 임의 축 부호와 무관하게
///   항상 실제 솔리드 안쪽 방향으로 일관되게 정렬합니다.
pub(crate) fn orient_inward_from_entry_face(
    body_name: &str,
    pt: [f64; 3],
    axis_dir: [f64; 3],
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<([f64; 3], Value)> {
    let a = vec_norm(axis_dir)?;
    let faces = get_body_faces_cached(body_name, face_cache);
    if faces.is_empty() {
        return None;
    }

    let mut best: Option<(f64, [f64; 3], Value)> = None;
    for f in faces {
        if f.is_cylindrical {
            continue;
        }
        let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
            continue;
        };
        if vec_dot(fnorm, a).abs() < 0.985 {
            continue;
        }
        let dv = [pt[0] - fref[0], pt[1] - fref[1], pt[2] - fref[2]];
        let plane_dist = vec_dot(dv, fnorm).abs();
        if plane_dist <= 0.45 {
            let center_dist = dist3(pt, f.centroid.unwrap_or(fref));
            let score = plane_dist * 1000.0 + center_dist * 0.001;
            let fidx = f.explicit_index.unwrap_or(f.arr_index as u64);
            let fpt = f.point.or(f.centroid).unwrap_or(pt);
            let fref_json = json!({
                "type": "face",
                "body": body_name,
                "index": fidx,
                "point": [fpt[0], fpt[1], fpt[2]]
            });
            if best.as_ref().map(|(bs, _, _)| score < *bs).unwrap_or(true) {
                best = Some((score, vec_neg(fnorm), fref_json));
            }
        }
    }

    best.map(|(_, in_n, fref)| (in_n, fref))
}

/// `model.faces` 캐시에서 주어진 3D 축(`ref_origin`, `ref_axis`)과 동축인 카운터보어
/// (큰 외경 원통 + 작은 관통/탭 홀 원통 + 두 원통 사이의 링형 좌면 평면)를 임의 경사각에서 자동 탐지합니다.
fn detect_coaxial_counterbore_in_faces(
    body_name: &str,
    ref_origin: [f64; 3],
    ref_axis: [f64; 3],
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<DetectedCounterbore3D> {
    let a = vec_norm(ref_axis)?;
    let faces = get_body_faces_cached(body_name, face_cache);
    if faces.is_empty() {
        return None;
    }

    // 1) 동축 원통 면 수집 (경사면 포함 3D 벡터 내적 >= 0.985, 축간 거리 <= 0.8mm)
    let mut coaxial_cyls: Vec<(f64, [f64; 3], [f64; 3])> = Vec::new();
    for f in faces {
        if !f.is_cylindrical {
            continue;
        }
        let (Some(ca), Some(co), Some(cd)) = (f.cyl_axis, f.cyl_origin.or(f.centroid).or(f.point), f.cyl_dia) else {
            continue;
        };
        if !cd.is_finite() || cd < 1.5 || cd > 120.0 {
            continue;
        }
        if vec_dot(ca, a).abs() < 0.985 {
            continue;
        }
        if point_to_line_dist_3d(co, ref_origin, a) <= 0.8 {
            coaxial_cyls.push((cd, co, ca));
        }
    }

    if coaxial_cyls.len() < 2 {
        return None;
    }

    coaxial_cyls.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let hole_dia = coaxial_cyls[0].0;
    let cb_dia = coaxial_cyls[coaxial_cyls.len() - 1].0;
    if cb_dia <= hole_dia + 0.6 {
        return None;
    }
    let axis_origin = coaxial_cyls[0].1;
    let axis_3d = coaxial_cyls[0].2;

    // 2) 동축 카운터보어 바닥 좌면(안착 링 평면) 탐색:
    //    법선이 축과 평행하고, centroid가 축 중심에서 반경 안쪽에 위치하는 가장 가까운 평면
    let mut best_seat: Option<(f64, [f64; 3], [f64; 3])> = None;
    for f in faces {
        if f.is_cylindrical {
            continue;
        }
        let (Some(fnorm), Some(fc)) = (f.normal, f.centroid.or(f.point)) else {
            continue;
        };
        if vec_dot(fnorm, axis_3d).abs() < 0.985 {
            continue;
        }
        let radial_d = point_to_line_dist_3d(fc, axis_origin, axis_3d);
        if radial_d <= (cb_dia * 0.45).max(1.5) {
            let (proj, _) = project_point_to_line_3d(fc, axis_origin, axis_3d);
            // 링형 좌면 centroid는 축 중심에 매우 가깝고(radial_d ~ 0), 선택 기준점과도 인접함
            let score = radial_d * 50.0 + dist3(proj, ref_origin) * 0.1;
            if best_seat.as_ref().map(|(bs, _, _)| score < *bs).unwrap_or(true) {
                best_seat = Some((score, proj, vec_neg(fnorm)));
            }
        }
    }

    Some(DetectedCounterbore3D {
        hole_dia,
        cb_dia,
        seat_origin: best_seat.map(|(_, p, _)| p),
        seat_inward_vec: best_seat.map(|(_, _, n)| n),
        axis_3d,
        axis_origin,
    })
}

/// 평면(예: 카운터보어 바닥 링 좌면) 클릭 시 동축 원통 홀(단일 홀 또는 카운터보어 쌍)이 있는지 확인합니다.
fn find_coaxial_hole_for_planar_face(
    body_name: &str,
    face_center: [f64; 3],
    face_normal: [f64; 3],
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<(f64, bool)> {
    // 1순위: 카운터보어(2단 동축 원통) 감지
    if let Some(cb) = detect_coaxial_counterbore_in_faces(body_name, face_center, face_normal, face_cache) {
        return Some((cb.hole_dia, true));
    }
    // 2순위: 단일 동축 원통 홀(예: 링 좌면 바로 아래 관통홀 1개만 잡힌 경우)
    let a = vec_norm(face_normal)?;
    let faces = get_body_faces_cached(body_name, face_cache);
    let mut smallest: Option<f64> = None;
    for f in faces {
        if !f.is_cylindrical {
            continue;
        }
        let (Some(ca), Some(co), Some(cd)) = (f.cyl_axis, f.cyl_origin.or(f.centroid).or(f.point), f.cyl_dia) else {
            continue;
        };
        if !cd.is_finite() || cd < 1.5 || cd > 60.0 {
            continue;
        }
        if vec_dot(ca, a).abs() >= 0.985
            && point_to_line_dist_3d(co, face_center, a) <= 0.6
            && smallest.map(|s| cd < s).unwrap_or(true)
        {
            smallest = Some(cd);
        }
    }
    smallest.map(|d| (d, false))
}

#[derive(Debug, Clone)]
pub(crate) struct SketchPlaneFrame {
    pub(crate) origin: [f64; 3],
    pub(crate) x_dir: [f64; 3],
    pub(crate) y_dir: [f64; 3],
    pub(crate) normal: [f64; 3], // outward (+Z of sketch plane: normalize(x_dir x y_dir))
}

impl SketchPlaneFrame {
    fn to_world_3d(&self, uv: [f64; 2]) -> [f64; 3] {
        [
            self.origin[0] + uv[0] * self.x_dir[0] + uv[1] * self.y_dir[0],
            self.origin[1] + uv[0] * self.x_dir[1] + uv[1] * self.y_dir[1],
            self.origin[2] + uv[0] * self.x_dir[2] + uv[1] * self.y_dir[2],
        ]
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CachedSketchData {
    pub(crate) plane: Option<SketchPlaneFrame>,
    pub(crate) raw_inspect: Option<Value>,
    pub(crate) owner_body: Option<String>,
    pub(crate) owner_face_ref: Option<Value>,
}

/// JSON 트리에서 `"body": "<비-IFX 바디명>"`을 가진 참조 객체(예: 스케치가 생성된 대상 면)를 재귀 탐색합니다.
fn extract_face_ref_with_body(v: &Value, depth: usize) -> Option<(String, Value)> {
    if depth > 7 {
        return None;
    }
    if let Some(obj) = v.as_object() {
        if let Some(bname) = obj.get("body").and_then(|x| x.as_str()) {
            if !bname.is_empty() && !bname.starts_with("IFX_") {
                return Some((bname.to_string(), v.clone()));
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(found) = extract_face_ref_with_body(sub, depth + 1) {
                    return Some(found);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if elem.is_object() || elem.is_array() {
                if let Some(found) = extract_face_ref_with_body(elem, depth + 1) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn plane_frame_from_name(name: &str) -> Option<SketchPlaneFrame> {
    match name.trim().to_ascii_uppercase().as_str() {
        "XY" | "TOP" | "BOTTOM" => Some(SketchPlaneFrame {
            origin: [0.0, 0.0, 0.0],
            x_dir: [1.0, 0.0, 0.0],
            y_dir: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        }),
        "XZ" | "FRONT" | "BACK" => Some(SketchPlaneFrame {
            origin: [0.0, 0.0, 0.0],
            x_dir: [1.0, 0.0, 0.0],
            y_dir: [0.0, 0.0, -1.0],
            normal: [0.0, 1.0, 0.0],
        }),
        "YZ" | "RIGHT" | "LEFT" => Some(SketchPlaneFrame {
            origin: [0.0, 0.0, 0.0],
            x_dir: [0.0, 1.0, 0.0],
            y_dir: [0.0, 0.0, 1.0],
            normal: [1.0, 0.0, 0.0],
        }),
        _ => None,
    }
}

pub(crate) fn frame_from_origin_normal(origin: [f64; 3], normal: [f64; 3]) -> Option<SketchPlaneFrame> {
    let n = vec_norm(normal)?;
    let ref_v = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let x_dir = vec_norm(vec_cross(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
    let y_dir = vec_norm(vec_cross(n, x_dir)).unwrap_or([0.0, 1.0, 0.0]);
    Some(SketchPlaneFrame {
        origin,
        x_dir,
        y_dir,
        normal: n,
    })
}

/// JSON의 `plane` 객체(또는 최상위 객체)에서 스케치 평면 좌표계(`origin`, `x_dir`, `y_dir`, `normal`)를 정밀 추출합니다.
/// SolidCraft `sketch.inspect`는 `{ "plane": { "origin": [...], "x_dir": [...], "y_dir": [...] } }` 형태를 반환합니다.
pub(crate) fn parse_plane_frame_from_value(v: &Value) -> Option<SketchPlaneFrame> {
    if let Some(s) = v.as_str() {
        return plane_frame_from_name(s);
    }
    let obj = v.as_object()?;
    if let Some(sub_plane) = obj.get("plane") {
        if let Some(fr) = parse_plane_frame_from_value(sub_plane) {
            return Some(fr);
        }
    }
    if let Some(def) = obj.get("definition") {
        if let Some(fr) = parse_plane_frame_from_value(def) {
            return Some(fr);
        }
    }

    let origin = obj
        .get("origin")
        .or_else(|| obj.get("plane_origin"))
        .or_else(|| obj.get("center"))
        .and_then(parse_vec3)
        .unwrap_or([0.0, 0.0, 0.0]);

    let x_dir = obj
        .get("x_dir")
        .or_else(|| obj.get("x_axis"))
        .or_else(|| obj.get("u_dir"))
        .or_else(|| obj.get("u_axis"))
        .and_then(parse_vec3)
        .and_then(vec_norm);
    let y_dir = obj
        .get("y_dir")
        .or_else(|| obj.get("y_axis"))
        .or_else(|| obj.get("v_dir"))
        .or_else(|| obj.get("v_axis"))
        .and_then(parse_vec3)
        .and_then(vec_norm);
    let explicit_n = obj
        .get("normal")
        .or_else(|| obj.get("plane_normal"))
        .or_else(|| obj.get("sketch_normal"))
        .or_else(|| obj.get("face_normal"))
        .or_else(|| obj.get("z_dir"))
        .or_else(|| obj.get("z_axis"))
        .and_then(parse_vec3)
        .and_then(vec_norm);

    if let (Some(xd), Some(yd)) = (x_dir, y_dir) {
        let normal = explicit_n.or_else(|| vec_norm(vec_cross(xd, yd)))?;
        return Some(SketchPlaneFrame {
            origin,
            x_dir: xd,
            y_dir: yd,
            normal,
        });
    }
    if let Some(n) = explicit_n {
        return frame_from_origin_normal(origin, n);
    }
    None
}

/// JSON 응답에서 평면 법선 벡터(+normal)를 추출합니다. `plane` 하위 객체를 최우선 확인합니다.
fn extract_plane_normal_any(v: &Value) -> Option<[f64; 3]> {
    if let Some(fr) = parse_plane_frame_from_value(v) {
        return Some(fr.normal);
    }
    if let Some(nv) = extract_vec3_any(
        v,
        &["normal", "plane_normal", "sketch_normal", "face_normal", "axis", "axis_direction", "direction"],
        0,
    ) {
        if let Some(u) = vec_norm(nv) {
            return Some(u);
        }
    }
    let xd = extract_vec3_any(v, &["x_dir", "x_axis", "u_axis", "u_dir"], 0);
    let yd = extract_vec3_any(v, &["y_dir", "y_axis", "v_axis", "v_dir"], 0);
    if let (Some(x), Some(y)) = (xd, yd) {
        if let Some(u) = vec_norm(vec_cross(x, y)) {
            return Some(u);
        }
    }
    None
}

fn sketch_ref_key(sketch_ref: &Value) -> Option<String> {
    sketch_ref
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| sketch_ref.as_u64().map(|n| n.to_string()))
}

/// 순정 홀(`solid.hole`)과 동일한 원리로 선택한 `sketch_point`/`sketch_curve`가 속한 스케치의
/// 3D 평면 좌표계(`origin`, `x_dir`, `y_dir`, `normal`)를 3단계로 정밀 조회·캐시합니다.
/// - 1순위: `sketch.inspect { "sketch": <id|name> }` (SolidCraft 공식 스케치 상태·평면 조회)
/// - 2순위: `document.inspect { "sketch_counts": true }` (각 스케치의 `plane` 포함 반환)
/// - 3순위: `timeline.inspect { "feature": <id|name> }` (스케치 피처 정의의 `plane` / 대상 `face` 조회)
fn get_sketch_data_cached(
    sketch_ref: &Value,
    sketch_cache: &mut HashMap<String, CachedSketchData>,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<CachedSketchData> {
    let key = sketch_ref_key(sketch_ref)?;
    if let Some(cached) = sketch_cache.get(&key) {
        return Some(cached.clone());
    }

    let mut plane: Option<SketchPlaneFrame> = None;
    let mut raw_inspect: Option<Value> = None;
    let mut owner_body: Option<String> = None;
    let mut owner_face_ref: Option<Value> = None;

    // 1순위: sketch.inspect (id/name 모두 수용; 숫자 id는 그대로, 실패 시 "Sketch {id}"도 시도)
    if let Ok(res) = run_cmd("sketch.inspect", json!({ "sketch": sketch_ref })) {
        plane = parse_plane_frame_from_value(&res);
        if let Some((b, fref)) = extract_face_ref_with_body(&res, 0) {
            owner_body = Some(b);
            owner_face_ref = Some(fref);
        }
        raw_inspect = Some(res);
    } else if let Some(n) = sketch_ref.as_u64() {
        let alt_name = format!("Sketch {n}");
        if let Ok(res) = run_cmd("sketch.inspect", json!({ "sketch": alt_name })) {
            plane = parse_plane_frame_from_value(&res);
            if let Some((b, fref)) = extract_face_ref_with_body(&res, 0) {
                owner_body = Some(b);
                owner_face_ref = Some(fref);
            }
            raw_inspect = Some(res);
        }
    }

    // 2순위: document.inspect { "sketch_counts": true } -> 각 스케치의 plane 및 이름 조회
    if plane.is_none() || raw_inspect.is_none() {
        if let Ok(doc) = run_cmd("document.inspect", json!({ "sketch_counts": true })) {
            if let Some(sketches) = doc
                .get("sketches")
                .or_else(|| doc.get("features"))
                .and_then(|v| v.as_array())
            {
                for sk in sketches {
                    let id_match = sk
                        .get("id")
                        .or_else(|| sk.get("feature"))
                        .or_else(|| sk.get("sketch"))
                        .and_then(|v| {
                            v.as_str()
                                .map(|s| s == key)
                                .or_else(|| v.as_u64().map(|n| n.to_string() == key))
                        })
                        .unwrap_or(false);
                    let name_match = sk.get("name").and_then(|v| v.as_str()) == Some(key.as_str());
                    if id_match || name_match {
                        if raw_inspect.is_none() {
                            if let Some(sname) = sk.get("name").and_then(|v| v.as_str()) {
                                if let Ok(res) = run_cmd("sketch.inspect", json!({ "sketch": sname })) {
                                    plane = parse_plane_frame_from_value(&res);
                                    if owner_body.is_none() {
                                        if let Some((b, fref)) = extract_face_ref_with_body(&res, 0) {
                                            owner_body = Some(b);
                                            owner_face_ref = Some(fref);
                                        }
                                    }
                                    raw_inspect = Some(res);
                                }
                            }
                        }
                        if plane.is_none() {
                            plane = parse_plane_frame_from_value(sk);
                        }
                        if owner_body.is_none() {
                            if let Some((b, fref)) = extract_face_ref_with_body(sk, 0) {
                                owner_body = Some(b);
                                owner_face_ref = Some(fref);
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    // 3순위: timeline.inspect { "feature": sketch_ref } -> 스케치가 생성된 솔리드 면(body/face) 및 평면 좌표계 조회
    if plane.is_none() || owner_body.is_none() {
        if let Ok(tl) = run_cmd("timeline.inspect", json!({ "feature": sketch_ref })) {
            if plane.is_none() {
                plane = parse_plane_frame_from_value(&tl);
            }
            if owner_body.is_none() {
                if let Some((b, fref)) = extract_face_ref_with_body(&tl, 0) {
                    owner_body = Some(b);
                    owner_face_ref = Some(fref);
                }
            }
            if plane.is_none() {
                if let Some(ref fref) = owner_face_ref {
                    if let Some(mf) = match_face_in_model_faces(fref, None, face_cache) {
                        if let Some(n) = mf.normal {
                            let org = mf.point.or(mf.centroid).unwrap_or([0.0, 0.0, 0.0]);
                            plane = frame_from_origin_normal(org, n);
                        }
                    }
                }
            }
        }
    }

    if let Some(ref pf) = plane {
        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX 스케치 평면 인식] #{key}: 원점=({:.2},{:.2},{:.2}), 법선=({:.3},{:.3},{:.3}), 바디={:?}",
                    pf.origin[0], pf.origin[1], pf.origin[2], pf.normal[0], pf.normal[1], pf.normal[2], owner_body
                ),
                format!(
                    "[IFX Sketch Plane] #{key}: origin=({:.2},{:.2},{:.2}), normal=({:.3},{:.3},{:.3}), body={:?}",
                    pf.origin[0], pf.origin[1], pf.origin[2], pf.normal[0], pf.normal[1], pf.normal[2], owner_body
                )
            ),
        );
    }

    let data = CachedSketchData {
        plane,
        raw_inspect,
        owner_body,
        owner_face_ref,
    };
    sketch_cache.insert(key, data.clone());
    Some(data)
}

/// JSON 값에서 3D 좌표 `[x,y,z]` 또는 2D 스케치 좌표 `[u,v]`를 읽어 3D 월드 좌표로 변환합니다.
fn resolve_2d_or_3d_point(v: &Value, plane: Option<&SketchPlaneFrame>) -> Option<[f64; 3]> {
    if let Some(p3) = parse_vec3(v) {
        return Some(p3);
    }
    if let (Some(uv), Some(pf)) = (parse_vec2(v), plane) {
        return Some(pf.to_world_3d(uv));
    }
    None
}

fn lookup_sketch_point_world_3d(
    raw_inspect: &Value,
    point_id: &str,
    plane: Option<&SketchPlaneFrame>,
) -> Option<[f64; 3]> {
    let extract_from_point_item = |item: &Value| -> Option<[f64; 3]> {
        for k in ["world", "world_point", "position_3d", "point", "pos", "position", "coords", "uv", "location", "xy"] {
            if let Some(val) = item.get(k) {
                if let Some(p3) = resolve_2d_or_3d_point(val, plane) {
                    return Some(p3);
                }
            }
        }
        resolve_2d_or_3d_point(item, plane)
    };

    // 1) 독립 스케치 점 목록 (`points` 배열 또는 맵) 검색
    if let Some(pts_val) = raw_inspect.get("points") {
        if let Some(pts) = pts_val.as_array() {
            for item in pts {
                if json_id_matches(item.get("id").or_else(|| item.get("name")), point_id) {
                    if let Some(p3) = extract_from_point_item(item) {
                        return Some(p3);
                    }
                }
            }
        } else if let Some(pts_map) = pts_val.as_object() {
            if let Some(item) = pts_map.get(point_id) {
                if let Some(p3) = extract_from_point_item(item) {
                    return Some(p3);
                }
            }
        }
    }

    // 2) 커브의 끝점/중심점 (`l13.start`, `l13.end`, `a1.center`, `c1.center`, `l13.mid`) 검색
    let (curve_id, sub_part) = point_id
        .split_once('.')
        .map(|(a, b)| (a, b.to_ascii_lowercase()))
        .unwrap_or((point_id, String::new()));

    let curves_container = raw_inspect
        .get("curves")
        .or_else(|| raw_inspect.get("entities"))
        .or_else(|| raw_inspect.get("geometry"));

    let mut matched_curves: Vec<&Value> = Vec::new();
    if let Some(cc) = curves_container {
        if let Some(arr) = cc.as_array() {
            for c in arr {
                if json_id_matches(c.get("id").or_else(|| c.get("name")), curve_id) {
                    matched_curves.push(c);
                }
            }
        } else if let Some(obj) = cc.as_object() {
            if let Some(c) = obj.get(curve_id) {
                matched_curves.push(c);
            }
        }
    }

    if !matched_curves.is_empty() {
        for c in matched_curves {
            match sub_part.as_str() {
                "start" | "p0" | "from" => {
                    for k in ["start", "p0", "from", "start_point"] {
                        if let Some(val) = c.get(k) {
                            if let Some(p3) = resolve_2d_or_3d_point(val, plane) {
                                return Some(p3);
                            }
                        }
                    }
                    if let Some(first) = c.get("points").and_then(|a| a.as_array()).and_then(|a| a.first()) {
                        if let Some(p3) = resolve_2d_or_3d_point(first, plane) {
                            return Some(p3);
                        }
                    }
                }
                "end" | "p1" | "to" => {
                    for k in ["end", "p1", "to", "end_point"] {
                        if let Some(val) = c.get(k) {
                            if let Some(p3) = resolve_2d_or_3d_point(val, plane) {
                                return Some(p3);
                            }
                        }
                    }
                    if let Some(last) = c.get("points").and_then(|a| a.as_array()).and_then(|a| a.last()) {
                        if let Some(p3) = resolve_2d_or_3d_point(last, plane) {
                            return Some(p3);
                        }
                    }
                }
                "center" | "centre" => {
                    for k in ["center", "centre", "center_point"] {
                        if let Some(val) = c.get(k) {
                            if let Some(p3) = resolve_2d_or_3d_point(val, plane) {
                                return Some(p3);
                            }
                        }
                    }
                }
                "mid" | "midpoint" => {
                    let s_opt = c
                        .get("start")
                        .or_else(|| c.get("p0"))
                        .and_then(|v| resolve_2d_or_3d_point(v, plane));
                    let e_opt = c
                        .get("end")
                        .or_else(|| c.get("p1"))
                        .and_then(|v| resolve_2d_or_3d_point(v, plane));
                    if let (Some(a), Some(b)) = (s_opt, e_opt) {
                        return Some([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])]);
                    }
                }
                _ => {
                    for k in ["point", "center", "position", "start"] {
                        if let Some(val) = c.get(k) {
                            if let Some(p3) = resolve_2d_or_3d_point(val, plane) {
                                return Some(p3);
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

/// 선택한 원 스케치 / 스케치 점 / 원통 서피스면 / 평면(중심·클릭점) / 원형 홀 모서리 / 직선 모서리(가까운 꼭짓점 스냅)을 해석합니다.
/// `sketch.inspect` 응답에서 선택한 스케치 선분(`curve_id`)의 3D 양 끝점 `(p0, p1)`을 추출합니다.
fn lookup_sketch_line_endpoints_3d(
    raw_inspect: &Value,
    curve_id: &str,
    plane: Option<&SketchPlaneFrame>,
) -> Option<([f64; 3], [f64; 3])> {
    let curves_container = raw_inspect
        .get("curves")
        .or_else(|| raw_inspect.get("entities"))
        .or_else(|| raw_inspect.get("geometry"))?;

    let mut matched: Option<&Value> = None;
    if let Some(arr) = curves_container.as_array() {
        for c in arr {
            if json_id_matches(c.get("id").or_else(|| c.get("name")), curve_id) {
                matched = Some(c);
                break;
            }
        }
    } else if let Some(obj) = curves_container.as_object() {
        matched = obj.get(curve_id);
    }

    let c = matched?;
    let geom = c.get("geometry").unwrap_or(c);
    if geom.get("radius").is_some() || geom.get("diameter").is_some() || c.get("radius").is_some() {
        return None;
    }
    let p0 = geom
        .get("start")
        .or_else(|| geom.get("p0"))
        .or_else(|| geom.get("a"))
        .or_else(|| geom.get("from"))
        .or_else(|| geom.get("points").and_then(|x| x.as_array()).and_then(|a| a.first()))
        .and_then(|v| resolve_2d_or_3d_point(v, plane))?;
    let p1 = geom
        .get("end")
        .or_else(|| geom.get("p1"))
        .or_else(|| geom.get("b"))
        .or_else(|| geom.get("to"))
        .or_else(|| geom.get("points").and_then(|x| x.as_array()).and_then(|a| a.last()))
        .and_then(|v| resolve_2d_or_3d_point(v, plane))?;
    if dist3(p0, p1) > 0.2 {
        Some((p0, p1))
    } else {
        None
    }
}

type CylinderEntry3D = ([f64; 3], [f64; 3], Option<f64>, Option<(f64, f64)>, Option<Value>);

/// 원통 홀 내벽(`body_name`, `cyl_orig`, `cyl_axis_raw`, `dia`)의 실제 3D 축 구간 `[E0, E1]`을
/// `model.edges`의 동축 테두리 모서리 + `measure_res` BBox + `model.faces` 평행 캡으로 정확히 산출한 뒤,
/// `inspect.classify_points` 1회 호출로 양쪽 끝의 개구부(열린 입구 vs 막힌 블라인드 바닥)를 판정해
/// 스케치 돌출 블라인드/관통 홀 모두 180° 뒤집힘 없이 정확한 진입면(`origin`), 내향 벡터(`inward_vec`),
/// 깊이(`depth`)와 진입면 참조(`owner_face_ref`)를 반환합니다.
#[allow(clippy::too_many_arguments)]
fn resolve_cylinder_entry_3d(
    body_name: &str,
    cyl_orig: [f64; 3],
    cyl_axis_raw: [f64; 3],
    dia: f64,
    fallback_pt: Option<[f64; 3]>,
    measure_res: Option<&Value>,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
    edge_cache: &mut HashMap<String, Vec<BodyEdgeInfo>>,
) -> CylinderEntry3D {
    let a = vec_norm(cyl_axis_raw).unwrap_or([0.0, 0.0, 1.0]);
    let radius = dia * 0.5;
    let r_tol = (radius * 0.12).clamp(0.30, 1.2);
    let click_on_axis = fallback_pt
        .map(|cp| project_point_to_line_3d(cp, cyl_orig, a).0)
        .unwrap_or(cyl_orig);
    let t_click = fallback_pt
        .map(|cp| project_point_to_line_3d(cp, cyl_orig, a).1)
        .unwrap_or(0.0);

    // 1) `model.edges`에서 이 원통 홀 표면(반지름 R) 위에 놓인 실제 모서리 점들을 수집해 정확한 [t_min, t_max] 계산
    let mut t_min = f64::INFINITY;
    let mut t_max = f64::NEG_INFINITY;
    let mut found_edge_span = false;

    let edges = get_body_edges_cached(body_name, edge_cache);
    for e in edges {
        let mut pts_on_edge: Vec<[f64; 3]> = Vec::new();
        if let Some((p0, p1)) = e.ends {
            pts_on_edge.push(p0);
            pts_on_edge.push(p1);
        }
        if let Some(mp) = e.midpoint {
            pts_on_edge.push(mp);
        }
        if pts_on_edge.is_empty() {
            continue;
        }
        let all_on_cyl = pts_on_edge
            .iter()
            .all(|pt| (point_to_line_dist_3d(*pt, cyl_orig, a) - radius).abs() <= r_tol);
        if all_on_cyl {
            for pt in pts_on_edge {
                let (_, t) = project_point_to_line_3d(pt, cyl_orig, a);
                if t < t_min { t_min = t; }
                if t > t_max { t_max = t; }
                found_edge_span = true;
            }
        }
    }

    // 2) 모서리 매칭이 부족하면 measure_res BBox 8개 꼭짓점 투영으로 보완
    if !found_edge_span || (t_max - t_min) < 0.2 {
        if let Some((mn, mx)) = measure_res.and_then(|r| extract_bbox_pair(r, 0)) {
            let mut bt_min = f64::INFINITY;
            let mut bt_max = f64::NEG_INFINITY;
            for &x in &[mn[0], mx[0]] {
                for &y in &[mn[1], mx[1]] {
                    for &z in &[mn[2], mx[2]] {
                        let (_, t) = project_point_to_line_3d([x, y, z], cyl_orig, a);
                        if t < bt_min { bt_min = t; }
                        if t > bt_max { bt_max = t; }
                    }
                }
            }
            if bt_max - bt_min > 0.2 {
                t_min = bt_min;
                t_max = bt_max;
                found_edge_span = true;
            }
        }
    }

    // 3) 그래도 구간이 없으면 model.faces 평행 캡 중 클릭점 양쪽의 가장 가까운 평면 2개로 추론
    if !found_edge_span || (t_max - t_min) < 0.2 {
        let faces = get_body_faces_cached(body_name, face_cache);
        let mut best_pos: Option<f64> = None;
        let mut best_neg: Option<f64> = None;
        for f in faces {
            if f.is_cylindrical { continue; }
            let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else { continue };
            let align = vec_dot(fnorm, a);
            if align.abs() < 0.985 { continue; }
            let (_, t_f) = project_point_to_line_3d(fref, cyl_orig, a);
            let outward_d = (t_f - t_click) * align.signum();
            if outward_d < -0.25 { continue; }
            if align > 0.0 {
                if best_pos.map(|bp| t_f < bp).unwrap_or(true) { best_pos = Some(t_f); }
            } else if best_neg.map(|bn| t_f > bn).unwrap_or(true) {
                best_neg = Some(t_f);
            }
        }
        if let (Some(bn), Some(bp)) = (best_neg, best_pos) {
            if bp - bn > 0.2 {
                t_min = bn;
                t_max = bp;
                found_edge_span = true;
            }
        }
    }

    if !found_edge_span || (t_max - t_min) < 0.2 {
        return (click_on_axis, a, None, None, None);
    }

    let e0 = [
        cyl_orig[0] + t_min * a[0],
        cyl_orig[1] + t_min * a[1],
        cyl_orig[2] + t_min * a[2],
    ];
    let e1 = [
        cyl_orig[0] + t_max * a[0],
        cyl_orig[1] + t_max * a[1],
        cyl_orig[2] + t_max * a[2],
    ];
    let depth_h = (t_max - t_min).abs();

    // 4) `inspect.classify_points` 단 1회 호출로 E0 / E1 양쪽 끝의 개구부(열린 입구 vs 막힌 바닥) 판정!
    let probe_eps = 0.5_f64;
    let q0 = [e0[0] - probe_eps * a[0], e0[1] - probe_eps * a[1], e0[2] - probe_eps * a[2]];
    let q1 = [e1[0] + probe_eps * a[0], e1[1] + probe_eps * a[1], e1[2] + probe_eps * a[2]];
    let mut open_0: Option<bool> = None;
    let mut open_1: Option<bool> = None;
    if let Ok(res) = run_cmd(
        "inspect.classify_points",
        json!({ "body": body_name, "points": [q0, q1] }),
    ) {
        if let Some(arr) = res.get("results").and_then(|v| v.as_array()) {
            if arr.len() >= 2 {
                let is_out = |v: &Value| {
                    v.get("class")
                        .and_then(|c| c.as_str())
                        .map(|s| s.eq_ignore_ascii_case("outside"))
                };
                open_0 = is_out(&arr[0]);
                open_1 = is_out(&arr[1]);
            }
        }
    }

    let face_0 = orient_inward_from_entry_face(body_name, e0, a, face_cache);
    let face_1 = orient_inward_from_entry_face(body_name, e1, a, face_cache);

    // 5) 최종 진입 끝점(pick_e1 == true -> E1에서 E0 방향, false -> E0에서 E1 방향) 결정
    let pick_e1: bool = match (open_0, open_1) {
        // 블라인드 홀: 한쪽만 열려 있으면 클릭 위치와 무관하게 무조건 열린 입구 선택!
        (Some(true), Some(false)) => false,
        (Some(false), Some(true)) => true,
        // 관통 홀(양쪽 열림) 또는 판정 보류:
        _ => match (face_0.is_some(), face_1.is_some()) {
            // 경사면 관통 홀 등 한쪽만 축에 수직인 평면 입구면인 경우 무조건 그 면 선택!
            (true, false) => false,
            (false, true) => true,
            _ => {
                // 양쪽 모두 열린 평면 입구인 관통 홀:
                // - 사용자가 한쪽 테두리에 18% 이내로 명확히 가까이 클릭한 경우 그쪽 선택
                // - 3D 뷰에서 자연스럽게 보이는 홀 내벽 중간을 클릭한 경우, 수직 성분이 있으면 위쪽(Z가 큰 끝) 선택!
                let d0 = (t_click - t_min).max(0.0);
                let d1 = (t_max - t_click).max(0.0);
                if fallback_pt.is_some() && d0 < depth_h * 0.18 && d0 < d1 {
                    false
                } else if fallback_pt.is_some() && d1 < depth_h * 0.18 && d1 < d0 {
                    true
                } else if a[2].abs() >= 0.15 {
                    e1[2] >= e0[2]
                } else if fallback_pt.is_some() && (d0 - d1).abs() > depth_h * 0.10 {
                    d1 < d0
                } else {
                    let s0 = e0[2] * 10.0 + e0[1] + e0[0];
                    let s1 = e1[2] * 10.0 + e1[1] + e1[0];
                    s1 >= s0
                }
            }
        },
    };

    let (origin_3d, inward_vec, owner_face_ref) = if pick_e1 {
        let fref = face_1.map(|(_, r)| r);
        (e1, vec_neg(a), fref)
    } else {
        let fref = face_0.map(|(_, r)| r);
        (e0, a, fref)
    };

    let inferred_span = Axis::from_vector(inward_vec).and_then(|(ax_c, _)| {
        let ai = ax_c.idx();
        let lo = e0[ai].min(e1[ai]);
        let hi = e0[ai].max(e1[ai]);
        if hi - lo > 0.2 { Some((lo, hi)) } else { None }
    });

    (origin_3d, inward_vec, Some(depth_h), inferred_span, owner_face_ref)
}

/// SolidCraft 0.70.0 3D 바디 꼭짓점(`vertex`) 전용 안착면 추론기:
/// 꼭짓점 `pt`에 만나는 인접 평면들 중 가장 자연스러운 체결 안착면과 내향 법선(`-normal`)을 선정합니다.
/// 우선순위: (1) 상향(+Z) 판재 윗면 우선 -> (2) 가장 넓은 면적(`area_mm2`) -> (3) 꼭짓점과 가까운 평면
fn infer_vertex_seating_face(
    body_name: &str,
    pt: [f64; 3],
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> Option<([f64; 3], Value)> {
    let faces = get_body_faces_cached(body_name, face_cache);
    if faces.is_empty() {
        return None;
    }

    let mut best: Option<(f64, [f64; 3], Value)> = None;
    for f in faces {
        if f.is_cylindrical {
            continue;
        }
        let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
            continue;
        };
        let dv = [pt[0] - fref[0], pt[1] - fref[1], pt[2] - fref[2]];
        let plane_dist = vec_dot(dv, fnorm).abs();
        if plane_dist > 0.55 {
            continue;
        }
        let up_bonus = if fnorm[2] > 0.5 {
            2000.0
        } else if fnorm[2] > -0.5 {
            500.0
        } else {
            0.0
        };
        let area_score = f.area.unwrap_or(0.0).min(1_000_000.0) * 0.05;
        let center_pen = dist3(pt, f.centroid.unwrap_or(fref)) * 0.01;
        let score = up_bonus + area_score - plane_dist * 500.0 - center_pen;

        let fidx = f.explicit_index.unwrap_or(f.arr_index as u64);
        let fpt = f.point.or(f.centroid).unwrap_or(pt);
        let fref_json = json!({
            "type": "face",
            "body": body_name,
            "index": fidx,
            "point": [fpt[0], fpt[1], fpt[2]]
        });
        if best.as_ref().map(|(bs, _, _)| score > *bs).unwrap_or(true) {
            best = Some((score, vec_neg(fnorm), fref_json));
        }
    }

    best.map(|(_, in_n, fref)| (in_n, fref))
}

pub(crate) fn resolve_placement(
    raw_item: &Value,
    idx: usize,
    face_pick_mode: &str,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
    edge_cache: &mut HashMap<String, Vec<BodyEdgeInfo>>,
    sketch_cache: &mut HashMap<String, CachedSketchData>,
) -> Option<ResolvedPlacement> {
    let fallback_pt = raw_item
        .get("point")
        .or_else(|| raw_item.get("position"))
        .and_then(parse_vec3);
    let item_body = raw_item.get("body").and_then(|v| v.as_str()).map(|s| s.to_string());
    let entity_tag = build_entity_tag(raw_item, idx);
    let sel_type = raw_item
        .get("type")
        .or_else(|| raw_item.get("kind"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // SolidCraft의 inspect.measure는 vertices, edges, faces, bodies, sketch_curve, profile만 측정 가능하며
    // sketch_point를 전달하면 미리보기/실행 단계에서 오류가 발생하므로 measurable 타입만 호출합니다.
    let can_measure = matches!(
        sel_type.as_str(),
        "vertex" | "edge" | "face" | "body" | "sketch_curve" | "external_sketch_curve" | "profile"
    );
    let measure_res = if can_measure {
        run_cmd("inspect.measure", json!({ "items": [raw_item] })).ok()
    } else {
        None
    };

    // -------------------------------------------------------------------------
    // (1) 스케치 점(sketch_point) 및 꼭짓점(vertex/point) 선택
    //     — 순정 홀과 동일하게 소속 스케치의 평면(`sketch.inspect` / `document.inspect(sketch_counts)`)에서
    //       정확한 3D 경사 법선(`x_dir × y_dir`)과 3D 좌표를 직접 확보!
    // -------------------------------------------------------------------------
    if sel_type.contains("point") || sel_type.contains("vertex") {
        let is_sketch_pt = sel_type.contains("sketch") || raw_item.get("sketch").is_some();

        // 소속 스케치 평면 좌표계 및 부모 면/바디 선조회
        let sketch_ref_opt = raw_item
            .get("sketch")
            .or_else(|| raw_item.get("sketch_id"))
            .or_else(|| raw_item.get("feature"))
            .or_else(|| raw_item.get("owner"));
        let sk_data = if is_sketch_pt {
            sketch_ref_opt.and_then(|sr| get_sketch_data_cached(sr, sketch_cache, face_cache))
        } else {
            None
        };
        let sk_plane = sk_data.as_ref().and_then(|d| d.plane.as_ref());
        let sk_owner_body = sk_data.as_ref().and_then(|d| d.owner_body.clone());
        let sk_owner_face = sk_data.as_ref().and_then(|d| d.owner_face_ref.clone());

        // 점의 ID 추출 (SolidCraft는 {"type":"sketch_point","sketch":6,"point":"p1"|"l13.start"|1} 형식 사용)
        let point_id_owned: Option<String> = raw_item
            .get("point")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .or_else(|| {
                raw_item.get("id").and_then(|v| {
                    v.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
            })
            .or_else(|| {
                raw_item.get("point_id").and_then(|v| {
                    v.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
            });

        let pt = measure_res
            .as_ref()
            .and_then(|res| {
                extract_vec3_any(
                    res,
                    &["point", "position", "pos", "center", "center_mm", "origin", "vertex", "coords"],
                    0,
                )
                .or_else(|| extract_bbox_midpoint(res))
            })
            .or_else(|| {
                let (pid, raw_sk) = (point_id_owned.as_deref()?, sk_data.as_ref()?.raw_inspect.as_ref()?);
                lookup_sketch_point_world_3d(raw_sk, pid, sk_plane)
            })
            .or(fallback_pt)?;

        // SolidCraft 0.70.0 3D 바디 꼭짓점: 인접 평면 중 상향(+Z)·최대 면적 안착면과 내향 법선 자동 선정
        let vertex_seat = if !is_sketch_pt {
            item_body
                .as_deref()
                .and_then(|bname| infer_vertex_seating_face(bname, pt, face_cache))
        } else {
            None
        };
        let resolved_owner_face = sk_owner_face
            .clone()
            .or_else(|| vertex_seat.as_ref().map(|(_, fr)| fr.clone()));

        // 1순위: 스케치 평면의 정확한 3D 법선 (`-normal` = 스케치 평면 안쪽 수직 방향)
        // 2순위: 스케치 부모 면(`owner_face_ref`)의 `model.faces` 법선
        // 3순위: 3D 바디 꼭짓점의 상향·최대 면적 인접 평면 내향 법선
        // 4순위: inspect.measure / raw_item 자체에 포함된 평면 법선
        let normal_vec = sk_plane
            .map(|pf| vec_neg(pf.normal))
            .or_else(|| {
                sk_owner_face
                    .as_ref()
                    .and_then(|fref| match_face_in_model_faces(fref, None, face_cache))
                    .and_then(|mf| mf.normal)
                    .map(vec_neg)
            })
            .or_else(|| vertex_seat.as_ref().map(|(n, _)| *n))
            .or_else(|| {
                measure_res
                    .as_ref()
                    .and_then(extract_plane_normal_any)
                    .and_then(|nv| {
                        if is_sketch_pt {
                            vec_norm([-nv[0], -nv[1], -nv[2]])
                        } else {
                            vec_norm(nv)
                        }
                    })
            })
            .or_else(|| {
                extract_plane_normal_any(raw_item).and_then(|nv| {
                    if is_sketch_pt {
                        vec_norm([-nv[0], -nv[1], -nv[2]])
                    } else {
                        vec_norm(nv)
                    }
                })
            });

        let normal_axis = normal_vec.and_then(Axis::from_vector);
        let flat_axis = normal_axis.map(|(a, _)| a);
        let kind = if is_sketch_pt {
            PlacementKind::SketchPoint
        } else {
            PlacementKind::VertexPoint
        };
        let resolved_body = item_body.or(sk_owner_body);
        let v_str = normal_vec
            .map(|v| format!("({:.3},{:.3},{:.3})", v[0], v[1], v[2]))
            .unwrap_or_else(|| tr!("자동", "auto").to_string());

        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX {}] #{entity_tag}: ({:.2}, {:.2}, {:.2}), 벡터={v_str}, 바디={:?}",
                    kind.label(),
                    pt[0],
                    pt[1],
                    pt[2],
                    resolved_body
                ),
                format!(
                    "[IFX {}] #{entity_tag}: ({:.2}, {:.2}, {:.2}), vec={v_str}, body={:?}",
                    kind.label(),
                    pt[0],
                    pt[1],
                    pt[2],
                    resolved_body
                )
            ),
        );
        return Some(ResolvedPlacement {
            kind,
            origin: pt,
            detected_axis: normal_axis,
            detected_vec: normal_vec,
            flat_axis,
            cyl_span: None,
                detected_depth: None,
            click_point: Some(pt),
            detected_diameter: None,
            body_name: resolved_body,
            owner_face_ref: resolved_owner_face,
            entity_tag,
            indiv_flip: false,
            is_existing_cb_seat: false,
        });
    }

    // -------------------------------------------------------------------------
    // (2) 면(face) 선택: 평면(면 중심 / 클릭점, 경사면 포함) vs 원통 서피스면 자동 구분
    //     — `inspect.measure`의 `"planar": true` 불리언 + `model.faces`의 `centroid`/`normal` 통합 활용
    // -------------------------------------------------------------------------
    if sel_type == "face" {
        let mf = match_face_in_model_faces(raw_item, measure_res.as_ref(), face_cache);
        let kind_str = measure_res
            .as_ref()
            .and_then(|r| extract_kind_string(r, 0))
            .unwrap_or_default();
        let flat_ax = measure_res.as_ref().and_then(infer_flat_axis_from_bbox);
        let meas_planar_bool = measure_res
            .as_ref()
            .and_then(|r| extract_bool_any(r, &["planar", "is_planar"], 0));
        let meas_normal = measure_res
            .as_ref()
            .and_then(|r| extract_vec3_any(r, &["normal", "face_normal", "plane_normal"], 0))
            .and_then(vec_norm);
        let has_cyl_hint = mf.as_ref().map(|f| f.is_cylindrical).unwrap_or(false)
            || kind_str.contains("cyl")
            || kind_str.contains("cone")
            || kind_str.contains("revolve")
            || measure_res
                .as_ref()
                .and_then(|r| extract_f64_any(r, &["diameter", "diameter_mm", "dia", "radius", "radius_mm"], 0))
                .is_some();

        // 경사 평면에서 inspect.measure·model.faces 모두 법선을 못 준 경우,
        // 클릭한 면 위의 실제 점(fallback_pt / mf.point)에서 `inspect.classify_points`로 정밀 B-rep 외향 법선 직접 조회!
        let point_on_face = fallback_pt.or_else(|| mf.as_ref().and_then(|f| f.point));
        let mf_normal = mf.as_ref().and_then(|f| f.normal);
        let classified_normal = if !has_cyl_hint && mf_normal.is_none() && meas_normal.is_none() {
            match (&item_body, point_on_face) {
                (Some(bname), Some(pof)) => classify_point_outward_normal_with_face(
                    bname,
                    pof,
                    mf.as_ref().and_then(|f| f.name.as_deref()),
                ),
                _ => None,
            }
        } else {
            None
        };

        let is_planar = !has_cyl_hint
            && (meas_planar_bool == Some(true)
                || mf.as_ref().and_then(|f| f.is_planar) == Some(true)
                || kind_str.contains("plane")
                || kind_str.contains("planar")
                || flat_ax.is_some()
                || mf_normal.is_some()
                || meas_normal.is_some()
                || classified_normal.is_some());

        if is_planar {
            // 면 중심(centroid) 우선: model.faces centroid -> inspect.measure centroid/center/bbox_mid -> origin -> point
            let face_center = mf
                .as_ref()
                .and_then(|f| f.centroid)
                .or_else(|| {
                    measure_res.as_ref().and_then(|r| {
                        extract_vec3_any(
                            r,
                            &["centroid", "center", "center_mm", "centre", "centre_mm", "midpoint"],
                            0,
                        )
                        .or_else(|| extract_bbox_midpoint(r))
                        .or_else(|| extract_vec3_any(r, &["origin"], 0))
                    })
                })
                .or_else(|| mf.as_ref().and_then(|f| f.point));

            let (pt, kind) = if face_pick_mode == "click" {
                (fallback_pt.or(face_center)?, PlacementKind::PlanarPoint)
            } else {
                (face_center.or(fallback_pt)?, PlacementKind::PlanarCenter)
            };

            // B-rep 외향 법선 우선순위: model.faces -> inspect.classify_points(클릭점) -> inspect.measure
            let mut outward_n = mf_normal.or(classified_normal).or(meas_normal);
            if outward_n.is_none() {
                if let (Some(ref bname), Some(pof)) = (&item_body, point_on_face.or(Some(pt))) {
                    outward_n = classify_point_outward_normal_with_face(
                        bname,
                        pof,
                        mf.as_ref().and_then(|f| f.name.as_deref()),
                    );
                }
            }
            let mut inward_vec = outward_n.and_then(|nv| vec_norm([-nv[0], -nv[1], -nv[2]]));
            // 클릭한 면 위의 실제 재료 점(point_on_face — 홀 공백이 아닌 면 위 점!)에서
            // `inspect.classify_points` 솔리드 점유 검증으로 내향 부호(+/-)를 100% 확정!
            if let (Some(ref bname), Some(iv)) = (&item_body, inward_vec) {
                let verify_pt = point_on_face.unwrap_or(pt);
                if let Some((fixed_iv, flipped)) = orient_inward_by_solid_occupancy(bname, verify_pt, iv, None) {
                    inward_vec = Some(fixed_iv);
                    if flipped {
                        log::log(
                            Level::Info,
                            &tr!(
                                format!("[IFX 평면 점유 보정] #{entity_tag}: 바디={bname}, 내향 자동 반전 적용"),
                                format!("[IFX Face Occupancy] #{entity_tag}: body={bname}, auto-flipped inward")
                            ),
                        );
                    }
                }
            }
            let inward_axis = inward_vec.and_then(Axis::from_vector);
            let ax = inward_axis.map(|(a, _)| a).or(flat_ax);
            let v_str = inward_vec
                .map(|v| format!("({:.3},{:.3},{:.3})", v[0], v[1], v[2]))
                .unwrap_or_else(|| tr!("자동", "auto").to_string());
            log::log(
                Level::Info,
                &tr!(
                    format!(
                        "[IFX {}] #{entity_tag}: ({:.2}, {:.2}, {:.2}), 벡터={v_str}",
                        kind.label(),
                        pt[0],
                        pt[1],
                        pt[2]
                    ),
                    format!(
                        "[IFX {}] #{entity_tag}: ({:.2}, {:.2}, {:.2}), vec={v_str}",
                        kind.label(),
                        pt[0],
                        pt[1],
                        pt[2]
                    )
                ),
            );
            // 카운터보어 바닥 안착 링 평면인지 동축 원통 검사(경사면 포함!)
            let mut final_kind = kind;
            let mut detected_dia: Option<f64> = None;
            let mut is_cb_seat = false;
            if let (Some(ref bname), Some(fc), Some(in_v)) = (&item_body, face_center, inward_vec) {
                if let Some((hole_d, is_cb)) = find_coaxial_hole_for_planar_face(bname, fc, in_v, face_cache) {
                    detected_dia = Some(hole_d);
                    if is_cb {
                        final_kind = PlacementKind::Counterbore;
                        is_cb_seat = true;
                        log::log(
                            Level::Info,
                            &tr!(
                                format!(
                                    "[IFX 경사면/평면 카운터보어 좌면 인식] #{entity_tag}: 중심=({:.2},{:.2},{:.2}), 내경=Ø{:.2}mm, 벡터=({:.3},{:.3},{:.3})",
                                    fc[0], fc[1], fc[2], hole_d, in_v[0], in_v[1], in_v[2]
                                ),
                                format!(
                                    "[IFX Counterbore Seat] #{entity_tag}: center=({:.2},{:.2},{:.2}), hole_dia=Ø{:.2}mm, vec=({:.3},{:.3},{:.3})",
                                    fc[0], fc[1], fc[2], hole_d, in_v[0], in_v[1], in_v[2]
                                )
                            ),
                        );
                    }
                }
            }
            let final_pt = if is_cb_seat { face_center.unwrap_or(pt) } else { pt };

            return Some(ResolvedPlacement {
                kind: final_kind,
                origin: final_pt,
                detected_axis: inward_axis,
                detected_vec: inward_vec,
                flat_axis: ax,
                cyl_span: None,
                detected_depth: None,
                click_point: point_on_face.or(Some(final_pt)),
                detected_diameter: detected_dia,
                body_name: item_body,
                owner_face_ref: Some(raw_item.clone()),
                entity_tag,
                indiv_flip: false,
                is_existing_cb_seat: is_cb_seat,
            });
        }

        // 2-B) 원통 서피스면(Cylindrical Face — 경사면 3D 원통 & 카운터보어 동축 쌍 정밀 인식!)
        let raw_cyl_axis_3d: Option<[f64; 3]> = mf
            .as_ref()
            .and_then(|f| f.cyl_axis)
            .or_else(|| {
                measure_res
                    .as_ref()
                    .and_then(|r| extract_vec3_any(r, &["axis", "axis_direction", "direction"], 0))
                    .and_then(vec_norm)
            });
        let raw_cyl_dia: Option<f64> = mf
            .as_ref()
            .and_then(|f| f.cyl_dia)
            .or_else(|| {
                measure_res.as_ref().and_then(|r| {
                    extract_f64_any(r, &["diameter", "diameter_mm", "dia", "dia_mm"], 0)
                        .or_else(|| extract_f64_any(r, &["radius", "radius_mm", "r"], 0).map(|rad| rad * 2.0))
                })
            });
        // 반원통 분할 면(스케치 돌출 컷 등)의 f.centroid는 축 중심에서 벗어나므로
        // 반드시 cylinder.origin -> inspect.measure center/axis_origin 순으로 정확한 축 중심을 우선 확보!
        let raw_cyl_origin: Option<[f64; 3]> = mf
            .as_ref()
            .and_then(|f| f.cyl_origin)
            .or_else(|| {
                measure_res.as_ref().and_then(|r| {
                    extract_vec3_any(
                        r,
                        &["axis_origin", "center", "center_mm", "centre", "centre_mm", "origin", "centroid"],
                        0,
                    )
                    .or_else(|| extract_bbox_midpoint(r))
                })
            })
            .or_else(|| mf.as_ref().and_then(|f| f.centroid.or(f.point)));

        // 2-B-1) 3D 경사·직교 원통(순정 홀·스케치 돌출 홀·카운터보어 내벽) 통합 정밀 인식!
        //        — 클릭점(`fallback_pt`)을 원통 중심선에 투영하고, `model.faces`의 입구/출구 평면 중
        //          클릭 지점에서 바깥쪽 법선 방향으로 가장 가까운 진입면에 정확히 스냅합니다.
        if let (Some(cyl_vec_raw), Some(dia), Some(cyl_orig)) = (raw_cyl_axis_3d, raw_cyl_dia, raw_cyl_origin) {
            // 동축 카운터보어 쌍(큰 외경 + 작은 내경 + 바닥 링 좌면) 우선 확인
            if let Some(ref bname) = item_body {
                if let Some(cb) = detect_coaxial_counterbore_in_faces(bname, cyl_orig, cyl_vec_raw, face_cache) {
                    let final_vec = cb.seat_inward_vec.unwrap_or(cb.axis_3d);
                    let final_origin = cb.seat_origin.unwrap_or_else(|| {
                        if let Some(cp) = fallback_pt {
                            project_point_to_line_3d(cp, cb.axis_origin, cb.axis_3d).0
                        } else {
                            cb.axis_origin
                        }
                    });
                    let final_axis = Axis::from_vector(final_vec);
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 3D 카운터보어 인식] #{entity_tag}: 좌면중심=({:.2},{:.2},{:.2}), 내경=Ø{:.2}mm(CB Ø{:.1}mm), 벡터=({:.3},{:.3},{:.3})",
                                final_origin[0], final_origin[1], final_origin[2], cb.hole_dia, cb.cb_dia, final_vec[0], final_vec[1], final_vec[2]
                            ),
                            format!(
                                "[IFX 3D Counterbore] #{entity_tag}: seat=({:.2},{:.2},{:.2}), hole=Ø{:.2}mm (CB Ø{:.1}mm), vec=({:.3},{:.3},{:.3})",
                                final_origin[0], final_origin[1], final_origin[2], cb.hole_dia, cb.cb_dia, final_vec[0], final_vec[1], final_vec[2]
                            )
                        ),
                    );
                    return Some(ResolvedPlacement {
                        kind: PlacementKind::Counterbore,
                        origin: final_origin,
                        detected_axis: final_axis,
                        detected_vec: Some(final_vec),
                        flat_axis: final_axis.map(|(a, _)| a),
                        cyl_span: None,
                detected_depth: None,
                        click_point: fallback_pt,
                        detected_diameter: Some(cb.hole_dia),
                        body_name: item_body,
                        owner_face_ref: None,
                        entity_tag,
                        indiv_flip: false,
                        is_existing_cb_seat: cb.seat_origin.is_some(),
                    });
                }
            }

            // 직교·경사 모든 원통 홀 내벽(순정 홀 + 스케치 돌출 블라인드/관통 홀) 통합 정밀 해결:
            // model.edges로 이 홀 자체의 실제 [E0, E1] 축 구간을 구하고 inspect.classify_points 1회로 개구부 확정!
            let (origin_3d, vec_3d, depth_3d, inferred_span, resolved_owner_face) =
                if let Some(ref bname) = item_body {
                    resolve_cylinder_entry_3d(
                        bname,
                        cyl_orig,
                        cyl_vec_raw,
                        dia,
                        fallback_pt,
                        measure_res.as_ref(),
                        face_cache,
                        edge_cache,
                    )
                } else {
                    let pt_ax = fallback_pt
                        .map(|cp| project_point_to_line_3d(cp, cyl_orig, cyl_vec_raw).0)
                        .unwrap_or(cyl_orig);
                    (pt_ax, cyl_vec_raw, None, None, None)
                };

            let ax_info = Axis::from_vector(vec_3d);
            log::log(
                Level::Info,
                &tr!(
                    format!(
                        "[IFX 3D 원통 홀 내벽] #{entity_tag}: 진입중심=({:.2},{:.2},{:.2}), 지름=Ø{:.2}mm, 깊이={:.1}mm, 벡터=({:.3},{:.3},{:.3})",
                        origin_3d[0], origin_3d[1], origin_3d[2], dia, depth_3d.unwrap_or(0.0), vec_3d[0], vec_3d[1], vec_3d[2]
                    ),
                    format!(
                        "[IFX 3D Cylinder Wall] #{entity_tag}: entry=({:.2},{:.2},{:.2}), dia=Ø{:.2}mm, depth={:.1}mm, vec=({:.3},{:.3},{:.3})",
                        origin_3d[0], origin_3d[1], origin_3d[2], dia, depth_3d.unwrap_or(0.0), vec_3d[0], vec_3d[1], vec_3d[2]
                    )
                ),
            );
            return Some(ResolvedPlacement {
                kind: PlacementKind::CylinderFace,
                origin: origin_3d,
                detected_axis: ax_info,
                detected_vec: Some(vec_3d),
                flat_axis: ax_info.map(|(a, _)| a),
                cyl_span: inferred_span,
                detected_depth: depth_3d,
                click_point: fallback_pt,
                detected_diameter: Some(dia),
                body_name: item_body,
                owner_face_ref: resolved_owner_face,
                entity_tag,
                indiv_flip: false,
                is_existing_cb_seat: false,
            });
        }

        // 2-B-2) 직교(X/Y/Z) 원통 서피스면 폴백 (축·깊이 자동 추출)
        if let Some(ref res) = measure_res {
            if let Some((cyl_ax, center, dia, span)) = analyze_cylindrical_face(res, fallback_pt) {
                let ai = cyl_ax.idx();
                let mut origin = center;
                let mut sgn = -1.0;

                if let Some((lo, hi)) = span {
                    let depth = (hi - lo).abs();
                    if let Some(cp) = fallback_pt {
                        let d_lo = (cp[ai] - lo).abs();
                        let d_hi = (cp[ai] - hi).abs();
                        if (d_lo - d_hi).abs() > depth * 0.12 {
                            if d_hi <= d_lo {
                                origin[ai] = hi;
                                sgn = -1.0;
                            } else {
                                origin[ai] = lo;
                                sgn = 1.0;
                            }
                        } else {
                            origin[ai] = hi;
                            sgn = -1.0;
                        }
                    } else {
                        origin[ai] = hi;
                        sgn = -1.0;
                    }
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 원통 서피스면] #{entity_tag}: 중심=({:.2},{:.2},{:.2}), 지름=Ø{:.2}mm, 축={}, 깊이={:.2}mm",
                                origin[0], origin[1], origin[2], dia, cyl_ax.label(sgn), depth
                            ),
                            format!(
                                "[IFX Cylindrical Face] #{entity_tag}: center=({:.2},{:.2},{:.2}), dia=Ø{:.2}mm, axis={}, depth={:.2}mm",
                                origin[0], origin[1], origin[2], dia, cyl_ax.label(sgn), depth
                            )
                        ),
                    );
                } else {
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 원통 서피스면] #{entity_tag}: 중심=({:.2},{:.2},{:.2}), 지름=Ø{:.2}mm, 축={}",
                                origin[0], origin[1], origin[2], dia, cyl_ax.label(sgn)
                            ),
                            format!(
                                "[IFX Cylindrical Face] #{entity_tag}: center=({:.2},{:.2},{:.2}), dia=Ø{:.2}mm, axis={}",
                                origin[0], origin[1], origin[2], dia, cyl_ax.label(sgn)
                            )
                        ),
                    );
                }

                return Some(ResolvedPlacement {
                    kind: PlacementKind::CylinderFace,
                    origin,
                    detected_axis: Some((cyl_ax, sgn)),
                    detected_vec: Some(axis_sign_to_vec(cyl_ax, sgn)),
                    flat_axis: Some(cyl_ax),
                    cyl_span: span,
                    detected_depth: None,
                    click_point: fallback_pt,
                    detected_diameter: Some(dia),
                    body_name: item_body,
                    owner_face_ref: None,
            entity_tag,
                    indiv_flip: false,
                    is_existing_cb_seat: false,
                });
            }
        }

        // 면 측정이 안 된 경우에도 클릭점에서 B-rep 법선·솔리드 점유 조회로 3D 방향 확보
        return fallback_pt.map(|pt| {
            let mut fb_inward = item_body
                .as_deref()
                .and_then(|bname| {
                    classify_point_outward_normal_with_face(
                        bname,
                        pt,
                        mf.as_ref().and_then(|f| f.name.as_deref()),
                    )
                })
                .map(vec_neg);
            if let (Some(ref bname), Some(iv)) = (&item_body, fb_inward) {
                if let Some((fixed_iv, _)) = orient_inward_by_solid_occupancy(bname, pt, iv, None) {
                    fb_inward = Some(fixed_iv);
                }
            }
            let fb_axis = fb_inward.and_then(Axis::from_vector);
            ResolvedPlacement {
                kind: PlacementKind::PlanarPoint,
                origin: pt,
                detected_axis: fb_axis,
                detected_vec: fb_inward,
                flat_axis: fb_axis.map(|(a, _)| a),
                cyl_span: None,
                detected_depth: None,
                click_point: Some(pt),
                detected_diameter: None,
                body_name: item_body,
                owner_face_ref: Some(raw_item.clone()),
                entity_tag,
                indiv_flip: false,
                is_existing_cb_seat: false,
            }
        });
    }

    // -------------------------------------------------------------------------
    // (3) 원 스케치(sketch_curve) · 원형 홀 모서리(edge) · 직선 모서리(축방향 EdgeAxis)
    // -------------------------------------------------------------------------
    let is_sketch_curve_raw = sel_type.contains("sketch_curve") || raw_item.get("sketch").is_some();
    let detected_dia_pre = measure_res.as_ref().and_then(extract_circle_diameter);
    let has_round_pre = measure_res
        .as_ref()
        .map(|r| has_round_geometry_hint(r, 0))
        .unwrap_or(false);

    // 3-A) 직선 모서리(`edge`) / 스케치 선분(`sketch_curve`) 전용 축방향(`EdgeAxis`) 해석:
    //      `measure_res` 유무와 무관하게 3단계(measure -> model.edges -> 인접 두 평면 교선 n1×n2)로
    //      항상 정확한 모서리 축방향 벡터와 양 끝점을 복원합니다!
    if detected_dia_pre.is_none() && !has_round_pre && (sel_type == "edge" || is_sketch_curve_raw) {
        let measured_len = measure_res
            .as_ref()
            .and_then(|r| extract_f64_any(r, &["length_mm", "length"], 0));
        let mut edge_source: &str = "inspect.measure";
        let mut line_endpoints = measure_res
            .as_ref()
            .and_then(|r| extract_line_endpoints(r, 0).or_else(|| infer_line_from_1d_bbox(r)));
        let mut edge_dir_only: Option<[f64; 3]> = None;

        if line_endpoints.is_none() {
            if !is_sketch_curve_raw && sel_type == "edge" {
                let matched_e = match_edge_in_model_edges(raw_item, fallback_pt, edge_cache);
                if let Some(ref me) = matched_e {
                    if let Some(pair) = me.ends {
                        line_endpoints = Some(pair);
                        edge_source = "model.edges";
                    }
                }
                if line_endpoints.is_none() {
                    if let (Some(ref bname), Some(probe_pt)) = (
                        &item_body,
                        matched_e.as_ref().and_then(|m| m.midpoint).or(fallback_pt),
                    ) {
                        let known_len = matched_e.as_ref().and_then(|m| m.length).or(measured_len);
                        let mid_opt = matched_e.as_ref().and_then(|m| m.midpoint);
                        if let Some((d_vec, ends_opt)) = infer_straight_edge_from_adjacent_faces(
                            bname,
                            probe_pt,
                            mid_opt,
                            known_len,
                            face_cache,
                        ) {
                            edge_source = "model.faces(n1xn2)";
                            if let Some(pair) = ends_opt {
                                line_endpoints = Some(pair);
                            } else {
                                edge_dir_only = Some(d_vec);
                            }
                        }
                    }
                }
            } else if is_sketch_curve_raw {
                let cid_opt = raw_item
                    .get("id")
                    .or_else(|| raw_item.get("curve"))
                    .or_else(|| raw_item.get("entity"))
                    .and_then(|v| v.as_str());
                if let (Some(sr), Some(cid)) = (
                    raw_item.get("sketch").or_else(|| raw_item.get("sketch_id")),
                    cid_opt,
                ) {
                    if let Some(sk_d) = get_sketch_data_cached(sr, sketch_cache, face_cache) {
                        if let Some(ref raw_sk) = sk_d.raw_inspect {
                            if let Some(pair) =
                                lookup_sketch_line_endpoints_3d(raw_sk, cid, sk_d.plane.as_ref())
                            {
                                line_endpoints = Some(pair);
                                edge_source = "sketch.inspect";
                            }
                        }
                    }
                }
            }
        }

        if let Some((p0, p1)) = line_endpoints {
            let edge_len = dist3(p0, p1);
            let (snapped, other_end, end_idx) = if let Some(cp) = fallback_pt {
                let d0 = dist3(cp, p0);
                let d1 = dist3(cp, p1);
                if (d0 - d1).abs() > edge_len * 0.08 {
                    if d0 <= d1 { (p0, p1, 0) } else { (p1, p0, 1) }
                } else {
                    // 모서리 정중앙 클릭 시 위쪽(Z 우선) 끝점에서 아래쪽 끝점 방향으로 일관 정렬
                    let s0 = p0[2] * 10.0 + p0[1] + p0[0];
                    let s1 = p1[2] * 10.0 + p1[1] + p1[0];
                    if s0 >= s1 { (p0, p1, 0) } else { (p1, p0, 1) }
                }
            } else {
                let s0 = p0[2] * 10.0 + p0[1] + p0[0];
                let s1 = p1[2] * 10.0 + p1[1] + p1[0];
                if s0 >= s1 { (p0, p1, 0) } else { (p1, p0, 1) }
            };
            let edge_dir = vec_norm([
                other_end[0] - snapped[0],
                other_end[1] - snapped[1],
                other_end[2] - snapped[2],
            ]);
            let edge_axis = edge_dir.and_then(Axis::from_vector);
            let flat_axis = edge_axis.map(|(a, _)| a);
            let v_tag = format!("{entity_tag}_V{end_idx}");
            if let Some(ev) = edge_dir {
                log::log(
                    Level::Info,
                    &tr!(
                        format!(
                            "[IFX 모서리선 축방향] #{v_tag} ({edge_source}): 시작=({:.2},{:.2},{:.2}), 축벡터=({:.3},{:.3},{:.3}), 길이={:.1}mm",
                            snapped[0], snapped[1], snapped[2], ev[0], ev[1], ev[2], edge_len
                        ),
                        format!(
                            "[IFX Edge Axis] #{v_tag} ({edge_source}): start=({:.2},{:.2},{:.2}), axis_vec=({:.3},{:.3},{:.3}), len={:.1}mm",
                            snapped[0], snapped[1], snapped[2], ev[0], ev[1], ev[2], edge_len
                        )
                    ),
                );
            }
            return Some(ResolvedPlacement {
                kind: PlacementKind::EdgeAxis,
                origin: snapped,
                detected_axis: edge_axis,
                detected_vec: edge_dir,
                flat_axis,
                cyl_span: None,
                detected_depth: None,
                click_point: fallback_pt,
                detected_diameter: None,
                body_name: item_body,
                owner_face_ref: None,
                entity_tag: v_tag,
                indiv_flip: false,
                is_existing_cb_seat: false,
            });
        }

        if let (Some(ev), Some(cp)) = (edge_dir_only, fallback_pt) {
            let edge_axis = Axis::from_vector(ev);
            let flat_axis = edge_axis.map(|(a, _)| a);
            log::log(
                Level::Info,
                &tr!(
                    format!(
                        "[IFX 모서리선 축방향] #{entity_tag} ({edge_source}): 위치=({:.2},{:.2},{:.2}), 축벡터=({:.3},{:.3},{:.3})",
                        cp[0], cp[1], cp[2], ev[0], ev[1], ev[2]
                    ),
                    format!(
                        "[IFX Edge Axis] #{entity_tag} ({edge_source}): pos=({:.2},{:.2},{:.2}), axis_vec=({:.3},{:.3},{:.3})",
                        cp[0], cp[1], cp[2], ev[0], ev[1], ev[2]
                    )
                ),
            );
            return Some(ResolvedPlacement {
                kind: PlacementKind::EdgeAxis,
                origin: cp,
                detected_axis: edge_axis,
                detected_vec: Some(ev),
                flat_axis,
                cyl_span: None,
                detected_depth: None,
                click_point: Some(cp),
                detected_diameter: None,
                body_name: item_body,
                owner_face_ref: None,
                entity_tag,
                indiv_flip: false,
                is_existing_cb_seat: false,
            });
        }
    }

    if let Some(ref res) = measure_res {
        let detected_dia = detected_dia_pre;

        // 3-B) 원 스케치 또는 원형 홀 모서리
        let center = extract_vec3_any(
            res,
            &["center", "center_mm", "centre", "centre_mm", "circle_center", "arc_center", "axis_origin", "centroid"],
            0,
        )
        .or_else(|| extract_bbox_midpoint(res))
        .or(fallback_pt)?;

        let is_sketch_curve = sel_type.contains("sketch_curve") || raw_item.get("sketch").is_some();

        let sk_curve_data = if is_sketch_curve {
            raw_item
                .get("sketch")
                .or_else(|| raw_item.get("sketch_id"))
                .and_then(|sr| get_sketch_data_cached(sr, sketch_cache, face_cache))
        } else {
            None
        };
        let sk_curve_owner_body = sk_curve_data.as_ref().and_then(|d| d.owner_body.clone());
        let sk_curve_owner_face = sk_curve_data.as_ref().and_then(|d| d.owner_face_ref.clone());

        let normal_vec = extract_vec3_any(
            res,
            &["axis", "axis_direction", "normal", "plane_normal", "direction"],
            0,
        )
        .and_then(|nv| {
            if is_sketch_curve {
                vec_norm([-nv[0], -nv[1], -nv[2]])
            } else {
                vec_norm(nv)
            }
        })
        .or_else(|| {
            sk_curve_data
                .as_ref()
                .and_then(|d| d.plane.as_ref().map(|pf| vec_neg(pf.normal)))
        });

        let normal_axis = normal_vec.and_then(Axis::from_vector);

        let flat_axis = normal_axis
            .map(|(a, _)| a)
            .or_else(|| infer_flat_axis_from_bbox(res));

        if let Some(d) = detected_dia {
            log::log(
                Level::Info,
                &tr!(
                    format!(
                        "[IFX 원형 홀/스케치] #{entity_tag}: 중심=({:.2},{:.2},{:.2}), 지름=Ø{:.2}mm",
                        center[0], center[1], center[2], d
                    ),
                    format!(
                        "[IFX Circle/Hole] #{entity_tag}: center=({:.2},{:.2},{:.2}), dia=Ø{:.2}mm",
                        center[0], center[1], center[2], d
                    )
                ),
            );
        }

        // 바디 원형 모서리(edge)가 기존 카운터보어의 외곽 원 또는 바닥 홀 원인지 동축 검사(경사면 포함)
        if !is_sketch_curve {
            if let (Some(ref bname), Some(nv), Some(ed)) = (&item_body, normal_vec, detected_dia) {
                if let Some(cb) = detect_coaxial_counterbore_in_faces(bname, center, nv, face_cache) {
                    // 카운터보어 외곽 원(cb_dia)을 클릭한 경우: 내경(hole_dia) 기준 규격 추천 + 바닥 좌면 안착
                    if (ed - cb.cb_dia).abs() <= 0.8 {
                        let seat_pt = cb.seat_origin.unwrap_or(center);
                        let seat_vec = cb.seat_inward_vec.unwrap_or(nv);
                        let seat_ax = Axis::from_vector(seat_vec);
                        log::log(
                            Level::Info,
                            &tr!(
                                format!(
                                    "[IFX 카운터보어 외곽 모서리 인식] #{entity_tag}: CB Ø{:.1}mm -> 내경 Ø{:.2}mm, 좌면=({:.2},{:.2},{:.2})",
                                    cb.cb_dia, cb.hole_dia, seat_pt[0], seat_pt[1], seat_pt[2]
                                ),
                                format!(
                                    "[IFX Counterbore Edge] #{entity_tag}: CB Ø{:.1}mm -> hole Ø{:.2}mm, seat=({:.2},{:.2},{:.2})",
                                    cb.cb_dia, cb.hole_dia, seat_pt[0], seat_pt[1], seat_pt[2]
                                )
                            ),
                        );
                        return Some(ResolvedPlacement {
                            kind: PlacementKind::Counterbore,
                            origin: seat_pt,
                            detected_axis: seat_ax,
                            detected_vec: Some(seat_vec),
                            flat_axis: seat_ax.map(|(a, _)| a),
                            cyl_span: None,
                detected_depth: None,
                            click_point: fallback_pt,
                            detected_diameter: Some(cb.hole_dia),
                            body_name: item_body,
                            owner_face_ref: None,
            entity_tag,
                            indiv_flip: false,
                            is_existing_cb_seat: cb.seat_origin.is_some(),
                        });
                    }
                    // 카운터보어 바닥의 작은 홀 모서리(hole_dia)를 클릭한 경우: 이미 좌면에 있으므로 중복 카운터보어 방지
                    if (ed - cb.hole_dia).abs() <= 0.8 {
                        let on_seat = cb
                            .seat_origin
                            .map(|sp| dist3(center, sp) <= 0.8)
                            .unwrap_or(false);
                        if on_seat {
                            let seat_vec = cb.seat_inward_vec.unwrap_or(nv);
                            let seat_ax = Axis::from_vector(seat_vec);
                            return Some(ResolvedPlacement {
                                kind: PlacementKind::Counterbore,
                                origin: center,
                                detected_axis: seat_ax,
                                detected_vec: Some(seat_vec),
                                flat_axis: seat_ax.map(|(a, _)| a),
                                cyl_span: None,
                detected_depth: None,
                                click_point: fallback_pt,
                                detected_diameter: Some(cb.hole_dia),
                                body_name: item_body,
                                owner_face_ref: None,
            entity_tag,
                                indiv_flip: false,
                                is_existing_cb_seat: true,
                            });
                        }
                    }
                }
            }
        }

        // 바디 원형 홀 모서리(edge)인 경우 커브 축 부호(+/-)가 피처 종류(순정 홀 vs 돌출 컷)에 따라 다를 수 있으므로
        // 모서리가 놓인 실제 B-rep 진입면의 외향 법선을 조회해 항상 판재 안쪽(-outward_normal)으로 통일 정렬합니다.
        let mut final_vec = normal_vec;
        let mut final_owner_face = sk_curve_owner_face;
        let resolved_body = item_body.or(sk_curve_owner_body);
        if let (Some(ref bname), Some(nv)) = (&resolved_body, normal_vec) {
            if let Some((in_n, fref_json)) = orient_inward_from_entry_face(bname, center, nv, face_cache) {
                final_vec = Some(in_n);
                if final_owner_face.is_none() {
                    final_owner_face = Some(fref_json);
                }
            }
        }
        let final_axis = final_vec.and_then(Axis::from_vector).or(normal_axis);
        let final_flat = final_axis.map(|(a, _)| a).or(flat_axis);

        return Some(ResolvedPlacement {
            kind: PlacementKind::Circle,
            origin: center,
            detected_axis: final_axis,
            detected_vec: final_vec,
            flat_axis: final_flat,
            cyl_span: None,
                detected_depth: None,
            click_point: fallback_pt,
            detected_diameter: detected_dia,
            body_name: resolved_body,
            owner_face_ref: final_owner_face,
            entity_tag,
            indiv_flip: false,
            is_existing_cb_seat: false,
        });
    }

    fallback_pt.map(|pt| ResolvedPlacement {
        kind: PlacementKind::Circle,
        origin: pt,
        detected_axis: None,
        detected_vec: None,
        flat_axis: None,
        cyl_span: None,
                detected_depth: None,
        click_point: fallback_pt,
        detected_diameter: None,
        body_name: item_body,
        owner_face_ref: None,
            entity_tag,
        indiv_flip: false,
            is_existing_cb_seat: false,
    })
}

pub(crate) fn resolve_face_info(
    raw_face: &Value,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
) -> ResolvedFaceInfo {
    let raw_point = raw_face.get("point").and_then(parse_vec3);
    let body_name = raw_face.get("body").and_then(|v| v.as_str()).map(|s| s.to_string());
    let can_measure_face = raw_face
        .get("type")
        .or_else(|| raw_face.get("kind"))
        .and_then(|t| t.as_str())
        .map(|t| t.eq_ignore_ascii_case("face"))
        .unwrap_or(false);
    let measure_res = if can_measure_face {
        run_cmd("inspect.measure", json!({ "items": [raw_face] })).ok()
    } else {
        None
    };
    let mf = match_face_in_model_faces(raw_face, measure_res.as_ref(), face_cache);

    let point_on_face = raw_point.or_else(|| mf.as_ref().and_then(|f| f.point));
    let mut outward_n = mf
        .as_ref()
        .and_then(|f| f.normal)
        .or_else(|| {
            measure_res.as_ref().and_then(|res| {
                extract_vec3_any(
                    res,
                    &["normal", "face_normal", "plane_normal", "axis", "direction"],
                    0,
                )
            })
            .and_then(vec_norm)
        });
    if outward_n.is_none() {
        if let (Some(ref bname), Some(pof)) = (&body_name, point_on_face) {
            outward_n = classify_point_outward_normal_with_face(
                bname,
                pof,
                mf.as_ref().and_then(|f| f.name.as_deref()),
            );
        }
    }

    let mut inward_vec = outward_n.and_then(|nv| vec_norm([-nv[0], -nv[1], -nv[2]]));
    if let (Some(ref bname), Some(pof), Some(iv)) = (&body_name, point_on_face, inward_vec) {
        if let Some((fixed_iv, _)) = orient_inward_by_solid_occupancy(bname, pof, iv, None) {
            inward_vec = Some(fixed_iv);
        }
    }
    let inward_axis = inward_vec.and_then(Axis::from_vector);
    let flat_axis = inward_axis
        .map(|(a, _)| a)
        .or_else(|| measure_res.as_ref().and_then(infer_flat_axis_from_bbox));

    let bbox_mid = mf
        .as_ref()
        .and_then(|f| f.centroid)
        .or_else(|| {
            measure_res.as_ref().and_then(|res| {
                extract_vec3_any(
                    res,
                    &["centroid", "center", "center_mm", "centre", "centre_mm", "midpoint"],
                    0,
                )
                .or_else(|| extract_bbox_midpoint(res))
                .or_else(|| extract_vec3_any(res, &["origin"], 0))
            })
        })
        .or_else(|| mf.as_ref().and_then(|f| f.point));

    let point = raw_point
        .or_else(|| measure_res.as_ref().and_then(|res| extract_vec3_any(res, &["origin", "point"], 0)))
        .or_else(|| mf.as_ref().and_then(|f| f.point.or(f.centroid)));

    ResolvedFaceInfo {
        point,
        bbox_mid,
        inward_axis,
        inward_vec,
        flat_axis,
        body_name,
    }
}

/// 1번 칸(`hole_edges`)과 4번 칸(`flip_hole_edges`)을 통합합니다.
/// - 1번과 1-B에 중복 선택된 홀(동일 엔티티 또는 3D 중심 거리 < 0.5mm)은 중복 생성하지 않고 `indiv_flip = true`만 활성화합니다.
/// - 1-B에만 선택된 홀은 `indiv_flip = true`인 새 배치 항목으로 추가합니다.
pub(crate) fn collect_placements_with_flips(
    hole_edges: &[Value],
    flip_hole_edges: &[Value],
    face_pick_mode: &str,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
    edge_cache: &mut HashMap<String, Vec<BodyEdgeInfo>>,
    sketch_cache: &mut HashMap<String, CachedSketchData>,
) -> Vec<ResolvedPlacement> {
    let mut placements: Vec<ResolvedPlacement> = Vec::new();
    for (idx, raw_item) in hole_edges.iter().enumerate() {
        if let Some(rp) = resolve_placement(raw_item, idx, face_pick_mode, face_cache, edge_cache, sketch_cache) {
            placements.push(rp);
        }
    }

    for (f_idx, raw_flip) in flip_hole_edges.iter().enumerate() {
        if let Some(mut frp) = resolve_placement(raw_flip, hole_edges.len() + f_idx, face_pick_mode, face_cache, edge_cache, sketch_cache) {
            let mut matched = false;
            for existing in placements.iter_mut() {
                let same_body = existing.body_name.is_none()
                    || frp.body_name.is_none()
                    || existing.body_name == frp.body_name;
                let same_entity = same_body
                    && existing.entity_tag == frp.entity_tag
                    && !existing.entity_tag.starts_with('P');
                let same_center = dist3(existing.origin, frp.origin) < 0.5;
                if same_entity || same_center {
                    existing.indiv_flip = true;
                    matched = true;
                    break;
                }
            }
            if !matched {
                frp.indiv_flip = true;
                frp.entity_tag = format!("F{}", f_idx + 1);
                placements.push(frp);
            }
        }
    }

    placements
}
