//! 3D 축(Axis), 벡터·거리·투영 연산, 4×4 경사면 배치 행렬 및 JSON/BBox 파싱 유틸리티

use serde_json::Value;

pub(crate) type BBox = ([f64; 3], [f64; 3]);
pub(crate) type BBoxCache = std::collections::HashMap<String, Option<BBox>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    Z,
    X,
    Y,
}

impl Axis {
    pub(crate) fn from_vector(v: [f64; 3]) -> Option<(Self, f64)> {
        let ax = v[0].abs();
        let ay = v[1].abs();
        let az = v[2].abs();
        let max_v = ax.max(ay).max(az);
        if max_v < 1e-4 {
            return None;
        }
        if az >= ax && az >= ay {
            Some((Axis::Z, if v[2] >= 0.0 { 1.0 } else { -1.0 }))
        } else if ax >= ay && ax >= az {
            Some((Axis::X, if v[0] >= 0.0 { 1.0 } else { -1.0 }))
        } else {
            Some((Axis::Y, if v[1] >= 0.0 { 1.0 } else { -1.0 }))
        }
    }

    pub(crate) fn label(self, sign: f64) -> &'static str {
        match (self, sign >= 0.0) {
            (Axis::Z, true) => "+Z",
            (Axis::Z, false) => "-Z",
            (Axis::X, true) => "+X",
            (Axis::X, false) => "-X",
            (Axis::Y, true) => "+Y",
            (Axis::Y, false) => "-Y",
        }
    }

    pub(crate) fn code(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }

    pub(crate) fn from_code(s: &str) -> Self {
        match s {
            "X" | "x" => Axis::X,
            "Y" | "y" => Axis::Y,
            _ => Axis::Z,
        }
    }

    pub(crate) fn idx(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    pub(crate) fn sketch_plane(self) -> &'static str {
        match self {
            Axis::Z => "XY",
            Axis::X => "YZ",
            Axis::Y => "XZ",
        }
    }

    pub(crate) fn uv(self, pos: [f64; 3]) -> [f64; 2] {
        self.uv_with_flip(pos, false, false)
    }

    fn uv_with_flip(self, pos: [f64; 3], flip_u: bool, flip_v: bool) -> [f64; 2] {
        let su = if flip_u { -1.0 } else { 1.0 };
        let sv = if flip_v { -1.0 } else { 1.0 };
        match self {
            Axis::Z => [su * pos[0], sv * pos[1]],
            Axis::X => [su * pos[1], sv * pos[2]],
            Axis::Y => [su * pos[0], sv * (-pos[2])],
        }
    }
}

pub(crate) fn span_1d(a: f64, b: f64) -> (f64, f64) {
    if a <= b {
        (a, (b - a).max(0.05))
    } else {
        (b, (a - b).max(0.05))
    }
}

pub(crate) fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub(crate) fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn vec_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn vec_norm(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-6 || !len.is_finite() {
        None
    } else {
        Some([v[0] / len, v[1] / len, v[2] / len])
    }
}

pub(crate) fn vec_neg(v: [f64; 3]) -> [f64; 3] {
    [-v[0], -v[1], -v[2]]
}

pub(crate) fn axis_sign_to_vec(axis: Axis, sign: f64) -> [f64; 3] {
    let s = if sign >= 0.0 { 1.0 } else { -1.0 };
    match axis {
        Axis::X => [s, 0.0, 0.0],
        Axis::Y => [0.0, s, 0.0],
        Axis::Z => [0.0, 0.0, s],
    }
}

pub(crate) fn orient_vec_toward_body(
    inward_dir: [f64; 3],
    ref_pt: [f64; 3],
    body_bbox: ([f64; 3], [f64; 3]),
) -> ([f64; 3], f64, bool) {
    let (mn, mx) = body_bbox;
    let mid = [
        0.5 * (mn[0] + mx[0]),
        0.5 * (mn[1] + mx[1]),
        0.5 * (mn[2] + mx[2]),
    ];
    let to_mid = [mid[0] - ref_pt[0], mid[1] - ref_pt[1], mid[2] - ref_pt[2]];
    let d = vec_dot(to_mid, inward_dir);
    if d < -0.01 {
        (vec_neg(inward_dir), d, true)
    } else {
        (inward_dir, d, false)
    }
}

pub(crate) fn point_to_bbox_dist(pt: [f64; 3], bbox: ([f64; 3], [f64; 3])) -> f64 {
    let (mn, mx) = bbox;
    let dx = if pt[0] < mn[0] { mn[0] - pt[0] } else if pt[0] > mx[0] { pt[0] - mx[0] } else { 0.0 };
    let dy = if pt[1] < mn[1] { mn[1] - pt[1] } else if pt[1] > mx[1] { pt[1] - mx[1] } else { 0.0 };
    let dz = if pt[2] < mn[2] { mn[2] - pt[2] } else if pt[2] > mx[2] { pt[2] - mx[2] } else { 0.0 };
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// 로컬 원점 (0,0,0) · 로컬 -Z(삽입 방향) 기준으로 생성된 볼트 컴포넌트를
/// 세계 좌표 `origin` 및 임의의 3D 삽입 방향 단위 벡터 `inward_dir`로 배치하는
/// SolidCraft 행 우선(row-major, 이동 성분 = 4·8·12번째 항목) 4×4 변환 행렬을 생성합니다.
pub(crate) fn is_ortho_vec(v: [f64; 3]) -> bool {
    v[0].abs() > 0.999 || v[1].abs() > 0.999 || v[2].abs() > 0.999
}

fn build_pose_basis(inward_dir: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let w = vec_norm(vec_neg(inward_dir)).unwrap_or([0.0, 0.0, 1.0]);
    let ref_v = if w[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = vec_norm(vec_cross(ref_v, w)).unwrap_or([1.0, 0.0, 0.0]);
    let v = vec_norm(vec_cross(w, u)).unwrap_or([0.0, 1.0, 0.0]);
    (u, v, w)
}

pub(crate) fn build_pose_matrix_row_major(origin: [f64; 3], inward_dir: [f64; 3]) -> [f64; 16] {
    let (u, v, w) = build_pose_basis(inward_dir);
    [
        u[0], v[0], w[0], origin[0],
        u[1], v[1], w[1], origin[1],
        u[2], v[2], w[2], origin[2],
        0.0,  0.0,  0.0,  1.0,
    ]
}

pub(crate) fn build_pose_matrix_3x4_rows(origin: [f64; 3], inward_dir: [f64; 3]) -> [[f64; 4]; 3] {
    let (u, v, w) = build_pose_basis(inward_dir);
    [
        [u[0], v[0], w[0], origin[0]],
        [u[1], v[1], w[1], origin[1]],
        [u[2], v[2], w[2], origin[2]],
    ]
}

pub(crate) fn build_pose_matrix_3x4_flat(origin: [f64; 3], inward_dir: [f64; 3]) -> [f64; 12] {
    let (u, v, w) = build_pose_basis(inward_dir);
    [
        u[0], v[0], w[0], origin[0],
        u[1], v[1], w[1], origin[1],
        u[2], v[2], w[2], origin[2],
    ]
}

/// SolidCraft `occurrence.properties`의 `placement.world.matrix` (3×4 행 배열 또는 12/16 평탄 배열)에서
/// 로컬 (0,0,0)/-Z 볼트의 현재 월드 `(origin, inward_vec)`를 역산합니다.
pub(crate) fn extract_pose_from_matrix_value(v: &Value) -> Option<([f64; 3], [f64; 3])> {
    let arr = v.as_array()?;
    if arr.len() >= 3 && arr[0].is_array() {
        let r0 = arr[0].as_array()?;
        let r1 = arr[1].as_array()?;
        let r2 = arr[2].as_array()?;
        if r0.len() >= 4 && r1.len() >= 4 && r2.len() >= 4 {
            let origin = [r0[3].as_f64()?, r1[3].as_f64()?, r2[3].as_f64()?];
            let w = [r0[2].as_f64()?, r1[2].as_f64()?, r2[2].as_f64()?];
            if origin.iter().all(|x| x.is_finite()) && w.iter().all(|x| x.is_finite()) {
                let inward = vec_norm(vec_neg(w))?;
                return Some((origin, inward));
            }
        }
    } else if arr.len() >= 12 {
        let nums: Option<Vec<f64>> = arr.iter().take(12).map(|x| x.as_f64()).collect();
        let m = nums?;
        if m.iter().all(|x| x.is_finite()) {
            let origin = [m[3], m[7], m[11]];
            let w = [m[2], m[6], m[10]];
            let inward = vec_norm(vec_neg(w))?;
            return Some((origin, inward));
        }
    }
    None
}

pub(crate) fn parse_u64_path(v: &Value) -> Option<Vec<u64>> {
    let arr = v.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(n) = item.as_u64() {
            out.push(n);
        } else {
            let n = item.as_str().and_then(|s| s.parse::<u64>().ok())?;
            out.push(n);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

pub(crate) fn coord_tag(pos: [f64; 3]) -> String {
    let fmt = |v: f64| {
        let i = (v * 10.0).round() as i64;
        if i < 0 { format!("m{}", -i) } else { format!("{i}") }
    };
    format!("X{}_Y{}_Z{}", fmt(pos[0]), fmt(pos[1]), fmt(pos[2]))
}

fn sanitize_tag_part(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if cleaned.is_empty() {
        "0".to_string()
    } else {
        cleaned
    }
}

pub(crate) fn build_entity_tag(raw_item: &Value, idx: usize) -> String {
    let sel_type = raw_item
        .get("type")
        .or_else(|| raw_item.get("kind"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(sk) = raw_item.get("sketch") {
        let sk_s = sk
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| sk.as_str().map(sanitize_tag_part))
            .unwrap_or_else(|| "0".to_string());
        let id_s = raw_item
            .get("id")
            .or_else(|| raw_item.get("point_id"))
            .or_else(|| raw_item.get("point").filter(|v| v.is_string()))
            .or_else(|| raw_item.get("curve").filter(|v| v.is_string()))
            .or_else(|| raw_item.get("entity"))
            .or_else(|| raw_item.get("index"))
            .and_then(|v| {
                v.as_str()
                    .map(sanitize_tag_part)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| format!("I{}", idx + 1));
        let kind_pfx = if sel_type.contains("point") { "SP" } else { "SK" };
        return format!("{kind_pfx}{sk_s}_{id_s}");
    }
    if let Some(ei) = raw_item.get("index").and_then(|v| v.as_u64()) {
        let pfx = if sel_type == "face" {
            "FA"
        } else if sel_type.contains("vertex") || sel_type.contains("point") {
            "VX"
        } else {
            "E"
        };
        return format!("{pfx}{ei}");
    }
    format!("P{}", idx + 1)
}

pub(crate) fn parse_vec3(v: &Value) -> Option<[f64; 3]> {
    if let Some(arr) = v.as_array() {
        if arr.len() >= 3 {
            let x = arr[0].as_f64()?;
            let y = arr[1].as_f64()?;
            let z = arr[2].as_f64()?;
            if x.is_finite() && y.is_finite() && z.is_finite() {
                return Some([x, y, z]);
            }
        }
    } else if let Some(obj) = v.as_object() {
        let x = obj.get("x").and_then(|n| n.as_f64())?;
        let y = obj.get("y").and_then(|n| n.as_f64())?;
        let z = obj.get("z").and_then(|n| n.as_f64())?;
        if x.is_finite() && y.is_finite() && z.is_finite() {
            return Some([x, y, z]);
        }
    }
    None
}

/// 모든 하위 JSON 객체/배열을 재귀 탐색하여 키에 해당하는 3D 벡터 추출
pub(crate) fn extract_vec3_any(v: &Value, keys: &[&str], depth: usize) -> Option<[f64; 3]> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        for key in keys {
            if let Some(val) = obj.get(*key) {
                if let Some(pt) = parse_vec3(val) {
                    return Some(pt);
                }
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(pt) = extract_vec3_any(sub, keys, depth + 1) {
                    return Some(pt);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(pt) = extract_vec3_any(elem, keys, depth + 1) {
                return Some(pt);
            }
        }
    }
    None
}

/// 모든 하위 JSON 객체/배열을 재귀 탐색하여 키에 해당하는 양수 f64 추출
pub(crate) fn extract_f64_any(v: &Value, keys: &[&str], depth: usize) -> Option<f64> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        for key in keys {
            if let Some(val) = obj.get(*key).and_then(|n| n.as_f64()) {
                if val.is_finite() && val > 0.05 {
                    return Some(val);
                }
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(val) = extract_f64_any(sub, keys, depth + 1) {
                    return Some(val);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(val) = extract_f64_any(elem, keys, depth + 1) {
                return Some(val);
            }
        }
    }
    None
}

/// 모든 하위 JSON 객체/배열을 재귀 탐색하여 키에 해당하는 불리언(예: "planar": true) 추출
pub(crate) fn extract_bool_any(v: &Value, keys: &[&str], depth: usize) -> Option<bool> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        for key in keys {
            if let Some(b) = obj.get(*key).and_then(|x| x.as_bool()) {
                return Some(b);
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(b) = extract_bool_any(sub, keys, depth + 1) {
                    return Some(b);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(b) = extract_bool_any(elem, keys, depth + 1) {
                return Some(b);
            }
        }
    }
    None
}

/// 모든 하위 JSON 객체/배열에서 문자열 지오메트리 타입(line/circle/arc 등) 추출
pub(crate) fn extract_kind_string(v: &Value, depth: usize) -> Option<String> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        for key in ["kind", "curve_type", "geometry_type", "edge_type", "shape"] {
            if let Some(s) = obj.get(key).and_then(|x| x.as_str()) {
                if !s.is_empty() {
                    return Some(s.to_ascii_lowercase());
                }
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(s) = extract_kind_string(sub, depth + 1) {
                    return Some(s);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(s) = extract_kind_string(elem, depth + 1) {
                return Some(s);
            }
        }
    }
    None
}

/// 직선의 양 끝점 추출 (start/end, p0/p1, p1/p2, from/to, a/b, v0/v1, first/second, endpoints/vertices/points 등)
pub(crate) fn extract_line_endpoints(v: &Value, depth: usize) -> Option<([f64; 3], [f64; 3])> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        let pairs = [
            ("start", "end"),
            ("start_point", "end_point"),
            ("start_mm", "end_mm"),
            ("p_start", "p_end"),
            ("p0", "p1"),
            ("p1", "p2"),
            ("pt0", "pt1"),
            ("point0", "point1"),
            ("point1", "point2"),
            ("from", "to"),
            ("from_mm", "to_mm"),
            ("a", "b"),
            ("v0", "v1"),
            ("first", "second"),
            ("first_point", "second_point"),
        ];
        for (k0, k1) in pairs {
            if let (Some(p0), Some(p1)) = (
                obj.get(k0).and_then(parse_vec3),
                obj.get(k1).and_then(parse_vec3),
            ) {
                if dist3(p0, p1) > 0.2 {
                    return Some((p0, p1));
                }
            }
        }
        for arr_key in ["endpoints", "end_points", "vertices", "points", "segment", "line"] {
            if let Some(arr) = obj.get(arr_key).and_then(|x| x.as_array()) {
                if arr.len() >= 2 {
                    if let (Some(p0), Some(p1)) = (parse_vec3(&arr[0]), parse_vec3(&arr[arr.len() - 1])) {
                        if dist3(p0, p1) > 0.2 {
                            return Some((p0, p1));
                        }
                    }
                }
            }
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(pair) = extract_line_endpoints(sub, depth + 1) {
                    return Some(pair);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(pair) = extract_line_endpoints(elem, depth + 1) {
                return Some(pair);
            }
        }
    }
    None
}

/// 다양한 JSON BBox 표현 지원:
/// 1) {"min": [x,y,z], "max": [x,y,z]} / {"min_mm": ..., "max_mm": ...} / {"lo": ..., "hi": ...}
/// 2) [[x0,y0,z0], [x1,y1,z1]] (Rust serde 튜플 배열)
/// 3) {"min_x": ..., "max_x": ..., ...} / {"x_min": ..., "x_max": ..., ...}
/// 4) {"center": [cx,cy,cz], "size": [dx,dy,dz]} / {"centroid": ..., "extents": ...}
fn parse_bbox_obj_or_arr(b: &Value) -> Option<([f64; 3], [f64; 3])> {
    if let Some(arr) = b.as_array() {
        if arr.len() == 2 {
            if let (Some(p0), Some(p1)) = (parse_vec3(&arr[0]), parse_vec3(&arr[1])) {
                return Some((
                    [p0[0].min(p1[0]), p0[1].min(p1[1]), p0[2].min(p1[2])],
                    [p0[0].max(p1[0]), p0[1].max(p1[1]), p0[2].max(p1[2])],
                ));
            }
        }
    } else if let Some(obj) = b.as_object() {
        for (k_mn, k_mx) in [
            ("min", "max"),
            ("min_mm", "max_mm"),
            ("min_point", "max_point"),
            ("lo", "hi"),
            ("lower", "upper"),
        ] {
            if let (Some(mn), Some(mx)) = (
                obj.get(k_mn).and_then(parse_vec3),
                obj.get(k_mx).and_then(parse_vec3),
            ) {
                return Some((mn, mx));
            }
        }
        // 평탄한 스칼라 키: min_x/max_x 또는 x_min/x_max
        let flat_x = (
            obj.get("min_x").or_else(|| obj.get("x_min")).and_then(|v| v.as_f64()),
            obj.get("max_x").or_else(|| obj.get("x_max")).and_then(|v| v.as_f64()),
        );
        let flat_y = (
            obj.get("min_y").or_else(|| obj.get("y_min")).and_then(|v| v.as_f64()),
            obj.get("max_y").or_else(|| obj.get("y_max")).and_then(|v| v.as_f64()),
        );
        let flat_z = (
            obj.get("min_z").or_else(|| obj.get("z_min")).and_then(|v| v.as_f64()),
            obj.get("max_z").or_else(|| obj.get("z_max")).and_then(|v| v.as_f64()),
        );
        if let ((Some(x0), Some(x1)), (Some(y0), Some(y1)), (Some(z0), Some(z1))) = (flat_x, flat_y, flat_z) {
            return Some(([x0.min(x1), y0.min(y1), z0.min(z1)], [x0.max(x1), y0.max(y1), z0.max(z1)]));
        }
        // center + size / extents / dimensions
        let c = obj.get("center")
            .or_else(|| obj.get("center_mm"))
            .or_else(|| obj.get("centroid"))
            .or_else(|| obj.get("midpoint"))
            .and_then(parse_vec3);
        let sz = obj.get("size")
            .or_else(|| obj.get("size_mm"))
            .or_else(|| obj.get("extents"))
            .or_else(|| obj.get("dimensions"))
            .and_then(parse_vec3);
        if let (Some(cp), Some(s)) = (c, sz) {
            return Some((
                [cp[0] - s[0].abs() * 0.5, cp[1] - s[1].abs() * 0.5, cp[2] - s[2].abs() * 0.5],
                [cp[0] + s[0].abs() * 0.5, cp[1] + s[1].abs() * 0.5, cp[2] + s[2].abs() * 0.5],
            ));
        }
    }
    None
}

pub(crate) fn extract_bbox_pair(v: &Value, depth: usize) -> Option<([f64; 3], [f64; 3])> {
    if depth > 6 { return None; }
    if let Some(obj) = v.as_object() {
        for key in ["bbox", "bounding_box", "bounds", "box", "aabb", "extents"] {
            if let Some(b) = obj.get(key) {
                if let Some(pair) = parse_bbox_obj_or_arr(b) {
                    return Some(pair);
                }
            }
        }
        if let Some(pair) = parse_bbox_obj_or_arr(v) {
            return Some(pair);
        }
        for (_, sub) in obj {
            if sub.is_object() || sub.is_array() {
                if let Some(pair) = extract_bbox_pair(sub, depth + 1) {
                    return Some(pair);
                }
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if let Some(pair) = extract_bbox_pair(elem, depth + 1) {
                return Some(pair);
            }
        }
    }
    None
}

/// 1차원 직선 모서리의 바운딩박스(1개 축만 길이 > 0.4mm, 나머지 2개 축 < 0.08mm)에서 양 끝점 추론
pub(crate) fn infer_line_from_1d_bbox(v: &Value) -> Option<([f64; 3], [f64; 3])> {
    let (mn, mx) = extract_bbox_pair(v, 0)?;
    let dx = (mx[0] - mn[0]).abs();
    let dy = (mx[1] - mn[1]).abs();
    let dz = (mx[2] - mn[2]).abs();
    let eps = 0.08;
    let mid_x = 0.5 * (mn[0] + mx[0]);
    let mid_y = 0.5 * (mn[1] + mx[1]);
    let mid_z = 0.5 * (mn[2] + mx[2]);
    if dx > 0.4 && dy < eps && dz < eps {
        Some(([mn[0], mid_y, mid_z], [mx[0], mid_y, mid_z]))
    } else if dy > 0.4 && dx < eps && dz < eps {
        Some(([mid_x, mn[1], mid_z], [mid_x, mx[1], mid_z]))
    } else if dz > 0.4 && dx < eps && dy < eps {
        Some(([mid_x, mid_y, mn[2]], [mid_x, mid_y, mx[2]]))
    } else {
        None
    }
}

/// 평면(face) 또는 2D 원형 모서리의 바운딩박스에서 법선 축(X/Y/Z) 추론
pub(crate) fn infer_flat_axis_from_bbox(v: &Value) -> Option<Axis> {
    let (mn, mx) = extract_bbox_pair(v, 0)?;
    let dx = (mx[0] - mn[0]).abs();
    let dy = (mx[1] - mn[1]).abs();
    let dz = (mx[2] - mn[2]).abs();
    let eps = 0.08;
    if dz < eps && dx > 0.4 && dy > 0.4 {
        Some(Axis::Z)
    } else if dx < eps && dy > 0.4 && dz > 0.4 {
        Some(Axis::X)
    } else if dy < eps && dx > 0.4 && dz > 0.4 {
        Some(Axis::Y)
    } else {
        None
    }
}

pub(crate) fn extract_bbox_midpoint(v: &Value) -> Option<[f64; 3]> {
    extract_bbox_pair(v, 0).map(|(mn, mx)| [0.5 * (mn[0] + mx[0]), 0.5 * (mn[1] + mx[1]), 0.5 * (mn[2] + mx[2])])
}

pub(crate) fn has_round_geometry_hint(res: &Value, depth: usize) -> bool {
    if depth > 6 {
        return false;
    }
    if let Some(obj) = res.as_object() {
        for k in ["round", "curve", "kind", "curve_type", "geometry_type", "edge_type", "shape"] {
            if let Some(s) = obj.get(k).and_then(|v| v.as_str()) {
                let lc = s.to_ascii_lowercase();
                if lc.contains("circle") || lc.contains("arc") || lc.contains("cyl") {
                    return true;
                }
            }
        }
        if obj.get("circumference").and_then(|v| v.as_f64()).is_some()
            || obj.get("arc_length").and_then(|v| v.as_f64()).is_some()
        {
            return true;
        }
        for (_, sub) in obj {
            if (sub.is_object() || sub.is_array()) && has_round_geometry_hint(sub, depth + 1) {
                return true;
            }
        }
    } else if let Some(arr) = res.as_array() {
        for el in arr {
            if has_round_geometry_hint(el, depth + 1) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn extract_circle_diameter(res: &Value) -> Option<f64> {
    if let Some(d) = extract_f64_any(res, &["diameter", "diameter_mm", "dia", "dia_mm"], 0) {
        return Some(d);
    }
    if let Some(r) = extract_f64_any(res, &["radius", "radius_mm", "r"], 0) {
        return Some(r * 2.0);
    }
    // 45° 경사 직선 모서리의 2D BBox(dx≈0, dy≈dz)를 원으로 오인식하지 않도록
    // 명시적 원형 힌트(round/circumference/arc_length)가 있을 때만 BBox 지름 폴백을 허용합니다.
    if !has_round_geometry_hint(res, 0) {
        return None;
    }
    extract_bbox_pair(res, 0).and_then(|(mn, mx)| {
        let mut dims = [(mx[0] - mn[0]).abs(), (mx[1] - mn[1]).abs(), (mx[2] - mn[2]).abs()];
        dims.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if dims[0] < 0.08 && dims[1] > 0.5 && dims[2] < 200.0 && (dims[2] - dims[1]).abs() <= dims[2] * 0.15 {
            Some(0.5 * (dims[1] + dims[2]))
        } else {
            None
        }
    })
}

pub(crate) fn orient_sign_toward_body(axis: Axis, origin: [f64; 3], body_bbox: ([f64; 3], [f64; 3])) -> Option<f64> {
    let i = axis.idx();
    let (mn, mx) = body_bbox;
    let span = (mx[i] - mn[i]).abs();
    if span < 0.5 { return None; }
    let mid = 0.5 * (mn[i] + mx[i]);
    let delta = mid - origin[i];
    if delta.abs() > span * 0.08 {
        Some(if delta >= 0.0 { 1.0 } else { -1.0 })
    } else {
        None
    }
}

pub(crate) fn point_to_segment_dist_3d(pt: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if len2 < 1e-12 {
        return dist3(pt, a);
    }
    let ap = [pt[0] - a[0], pt[1] - a[1], pt[2] - a[2]];
    let t = (vec_dot(ap, ab) / len2).clamp(0.0, 1.0);
    let proj = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
    dist3(pt, proj)
}

pub(crate) fn project_point_to_line_3d(pt: [f64; 3], line_origin: [f64; 3], line_dir: [f64; 3]) -> ([f64; 3], f64) {
    let dv = [
        pt[0] - line_origin[0],
        pt[1] - line_origin[1],
        pt[2] - line_origin[2],
    ];
    let t = vec_dot(dv, line_dir);
    let proj = [
        line_origin[0] + t * line_dir[0],
        line_origin[1] + t * line_dir[1],
        line_origin[2] + t * line_dir[2],
    ];
    (proj, t)
}

pub(crate) fn point_to_line_dist_3d(pt: [f64; 3], line_origin: [f64; 3], line_dir: [f64; 3]) -> f64 {
    let (proj, _) = project_point_to_line_3d(pt, line_origin, line_dir);
    dist3(pt, proj)
}

pub(crate) fn parse_vec2(v: &Value) -> Option<[f64; 2]> {
    if let Some(arr) = v.as_array() {
        if arr.len() == 2 {
            let x = arr[0].as_f64()?;
            let y = arr[1].as_f64()?;
            if x.is_finite() && y.is_finite() {
                return Some([x, y]);
            }
        }
    } else if let Some(obj) = v.as_object() {
        if obj.get("z").is_none() {
            let x = obj.get("x").or_else(|| obj.get("u")).and_then(|n| n.as_f64())?;
            let y = obj.get("y").or_else(|| obj.get("v")).and_then(|n| n.as_f64())?;
            if x.is_finite() && y.is_finite() {
                return Some([x, y]);
            }
        }
    }
    None
}

/// `sketch.inspect` 응답에서 점 ID(`"p1"`, `"l13.start"`, `"l13.end"`, `"c1.center"`, `"a1.center"`, `"l13.mid"`)의
/// 정확한 3D 월드 좌표를 추출합니다. (`inspect.measure`가 스케치 점 3D 좌표를 주지 못할 때의 정밀 폴백)
pub(crate) fn json_id_matches(val: Option<&Value>, target: &str) -> bool {
    match val {
        Some(v) => {
            v.as_str().map(|s| s == target).unwrap_or(false)
                || v.as_u64().map(|n| n.to_string() == target).unwrap_or(false)
        }
        None => false,
    }
}

/// 점(pt)이 대상 바디 BBox의 6개 외곽 면 중 단 하나의 면 위에 명확히 놓여 있을 때
/// 해당 면의 안쪽 법선 벡터를 추론합니다. (모서리/코너처럼 2개 이상 면이 만나는 경우는 None 반환)
pub(crate) fn infer_face_inward_from_bbox(pt: [f64; 3], bbox: ([f64; 3], [f64; 3])) -> Option<[f64; 3]> {
    let (mn, mx) = bbox;
    let tol = 0.35;
    let mut hits: Vec<[f64; 3]> = Vec::new();
    if (pt[0] - mn[0]).abs() <= tol && (mx[0] - mn[0]).abs() > 1.0 {
        hits.push([1.0, 0.0, 0.0]);
    } else if (pt[0] - mx[0]).abs() <= tol && (mx[0] - mn[0]).abs() > 1.0 {
        hits.push([-1.0, 0.0, 0.0]);
    }
    if (pt[1] - mn[1]).abs() <= tol && (mx[1] - mn[1]).abs() > 1.0 {
        hits.push([0.0, 1.0, 0.0]);
    } else if (pt[1] - mx[1]).abs() <= tol && (mx[1] - mn[1]).abs() > 1.0 {
        hits.push([0.0, -1.0, 0.0]);
    }
    if (pt[2] - mn[2]).abs() <= tol && (mx[2] - mn[2]).abs() > 1.0 {
        hits.push([0.0, 0.0, 1.0]);
    } else if (pt[2] - mx[2]).abs() <= tol && (mx[2] - mn[2]).abs() > 1.0 {
        hits.push([0.0, 0.0, -1.0]);
    }
    if hits.len() == 1 {
        Some(hits[0])
    } else {
        None
    }
}
