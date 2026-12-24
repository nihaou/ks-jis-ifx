//! 하이브리드 표준 부품 공급기 (v0.2.0):
//! - SolidCraft 내장 표준 부품(`parts.library` / `parts.insert`) + 로컬 Z 방향·안착면·실측 두께 자동 캘리브레이션
//! - Creo 패밀리 테이블 방식 외부 `.sc` 라이브러리(`component.insert_design` + `configuration` + `reuse: true`)
//! - 조립용 스프링와셔(JIS B 1251)는 단품 자유 상태(`M8` 헬리컬)와 구분해 압축 평면 구성(`M8_flat`) 또는 평탄 분할 링으로 자동 배치
//! - 실행 간(Cross-Run) 표준 부품 자동 재사용(`component.metadata` part_key 캐시)
//! - 누락된 개별 부품(스프링와셔·비표준 길이·특수 규격)은 공유 파라메트릭으로 100% 자동 보완

use crate::craft::plugin::log::{self, Level};
use crate::fastener::{
    IFX_SUBASM_NAME, MasterCompRef, SubAsmRef, activate_root_or_path, activate_subassembly,
    apply_fastener_finish, collect_components_recursive, comp_ref_json, copy_occurrence_in_active,
    create_and_activate_component, effective_bottom_washer_mode, effective_top_washer_mode,
    extract_numeric_comp_id, extract_occurrence_id_u64, hide_component_history, is_numeric_comp_id,
    make_nut_body, make_spring_washer_body, make_washer_body, move_occurrence_to_pose_ex, nut_height,
};
use crate::geom::{extract_bbox_pair, parse_u64_path, vec_neg};
use crate::selection::get_body_faces_cached;
use crate::specs::{FastenerSpec, PropertyClass, large_washer_dims, std_thread_length};
use crate::{FastenerRecord, LinkedAuxOcc, run_cmd};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const IFX_PART_META_NS: &str = "io.solidcraft.ks_jis_ifx_part";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartSourceMode {
    HybridBuiltinFirst,
    HybridFamilyFirst,
    BuiltinOnly,
    FamilyOnly,
    Parametric,
}

impl PartSourceMode {
    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "hybrid_builtin_first" => Self::HybridBuiltinFirst,
            "hybrid_family_first" => Self::HybridFamilyFirst,
            "builtin_only" => Self::BuiltinOnly,
            "family_only" => Self::FamilyOnly,
            _ => Self::Parametric,
        }
    }

    pub(crate) fn uses_builtin(self) -> bool {
        matches!(
            self,
            Self::HybridBuiltinFirst | Self::HybridFamilyFirst | Self::BuiltinOnly
        )
    }

    pub(crate) fn uses_family_table(self) -> bool {
        matches!(
            self,
            Self::HybridBuiltinFirst | Self::HybridFamilyFirst | Self::FamilyOnly
        )
    }
}

/// 개별 표준 부품(내장 `parts.insert` / `.sc` 패밀리 / 파라메트릭)의 로컬 Z 좌표계 보정 정보
/// - `flip_local_z`: 내장 볼트 축이 +Z 방향(IFX 기준 -Z와 반대)일 때 true -> 배치 시 180도 자동 반전
/// - `local_seat_z`: 부품의 안착면(볼트 머리 좌면 또는 와셔·너트 바닥면)의 로컬 Z 좌표
/// - `actual_height`: 실측된 와셔/너트 축방향 두께(mm). 내장 DIN/ISO 와셔와 JIS 두께 차이를 보정합니다.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct LocalPartPose {
    pub(crate) flip_local_z: bool,
    pub(crate) local_seat_z: f64,
    #[serde(default)]
    pub(crate) actual_height: Option<f64>,
}

impl Default for LocalPartPose {
    fn default() -> Self {
        Self {
            flip_local_z: false,
            local_seat_z: 0.0,
            actual_height: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredPartMeta {
    part_key: String,
    source: String,
    pose: LocalPartPose,
    builtin_family: Option<String>,
    lib_path: Option<String>,
    lib_config: Option<String>,
}

#[derive(Debug, Clone)]
struct BuiltinFamilyEntry {
    id: String,
    search_text: String,
    sizes: Vec<String>,
    lengths: Vec<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct HybridPlacedPart {
    pub(crate) source: &'static str,
    pub(crate) comp_id: String,
    pub(crate) occ_ref: Value,
    pub(crate) occ_path: Option<Vec<u64>>,
    pub(crate) lib_path: Option<String>,
    pub(crate) lib_config: Option<String>,
    pub(crate) builtin_family: Option<String>,
    pub(crate) actual_len: Option<f64>,
    pub(crate) pose: LocalPartPose,
}

#[derive(Debug, Clone)]
pub(crate) struct HybridSetOutcome {
    pub(crate) bolt_part: HybridPlacedPart,
    pub(crate) aux_parts: Vec<HybridPlacedPart>,
    pub(crate) bolt_seat_offset: f64,
    pub(crate) moved_any: bool,
    pub(crate) builtin_count: usize,
    pub(crate) family_count: usize,
    pub(crate) reused_count: usize,
}

fn tally_source(src: &str, builtin_c: &mut usize, family_c: &mut usize, reused_c: &mut usize) {
    match src {
        "builtin" => *builtin_c += 1,
        "builtin_copy" => {
            *builtin_c += 1;
            *reused_c += 1;
        }
        "family_sc" => *family_c += 1,
        "family_sc_copy" => {
            *family_c += 1;
            *reused_c += 1;
        }
        "parametric_copy" => *reused_c += 1,
        _ => {}
    }
}

/// `compute_calibrated_world_pose`의 역변환:
/// `occurrence.properties`의 월드 행렬에서 복원된 `(raw_origin, raw_inward)`에
/// 부품의 `LocalPartPose` 보정값(`flip_local_z`, `local_seat_z`)을 되돌려
/// 실제 볼트 좌면 기준 `(seat_pt, true_inward_vec)`를 산출합니다.
pub(crate) fn uncalibrate_world_pose(
    raw_origin: [f64; 3],
    raw_inward: [f64; 3],
    pose: LocalPartPose,
) -> ([f64; 3], [f64; 3]) {
    let w = vec_neg(raw_inward);
    let seat_pt = [
        raw_origin[0] + pose.local_seat_z * w[0],
        raw_origin[1] + pose.local_seat_z * w[1],
        raw_origin[2] + pose.local_seat_z * w[2],
    ];
    let true_inward = if pose.flip_local_z {
        vec_neg(raw_inward)
    } else {
        raw_inward
    };
    (seat_pt, true_inward)
}

pub(crate) fn compute_calibrated_world_pose(
    seat_pt: [f64; 3],
    inward_vec: [f64; 3],
    is_bottom_side: bool,
    pose: LocalPartPose,
) -> ([f64; 3], [f64; 3]) {
    let nominal_dir = if is_bottom_side {
        vec_neg(inward_vec)
    } else {
        inward_vec
    };
    let pose_dir = if pose.flip_local_z {
        vec_neg(nominal_dir)
    } else {
        nominal_dir
    };
    let w = vec_neg(pose_dir);
    let origin = [
        seat_pt[0] - pose.local_seat_z * w[0],
        seat_pt[1] - pose.local_seat_z * w[1],
        seat_pt[2] - pose.local_seat_z * w[2],
    ];
    (origin, pose_dir)
}

/// 하이브리드 와셔·너트의 `part_key`에서 SolidCraft v0.61.0 도면 Parts List용
/// 표준 품번(`part_number`), 품명(`description`), 규격(`standard`)을 추출합니다.
fn hardware_bom_from_part_key(part_key: &str) -> Option<(String, String, &'static str)> {
    let extract_m = |s: &str| -> Option<String> {
        for tok in s.split(['|', '_', '/', '.']) {
            if tok.starts_with('M') && tok.len() >= 2 && tok[1..].chars().all(|c| c.is_ascii_digit()) {
                return Some(tok.to_string());
            }
        }
        None
    };
    let sz = extract_m(part_key)?;
    if part_key.contains("washer:large_plain")
        || part_key.starts_with("PARA_LPW_")
    {
        return Some((
            format!("JIS-B1256-LPW-{sz}"),
            tr!(format!("대형 평와셔 {sz} (JIS B 1256)"), format!("Large Plain Washer {sz} (JIS B 1256)")),
            "KS B 1326 / JIS B 1256 (Large)",
        ));
    }
    if part_key.contains("washer:plain")
        || part_key.contains("plain_jis_b1256")
        || part_key.starts_with("PARA_PW_")
    {
        return Some((
            format!("JIS-B1256-PW-{sz}"),
            tr!(format!("평와셔 {sz} (JIS B 1256)"), format!("Plain Washer {sz} (JIS B 1256)")),
            "KS B 1326 / JIS B 1256",
        ));
    }
    if part_key.contains("washer:spring")
        || part_key.contains("spring_jis_b1251")
        || part_key.starts_with("PARA_SW_")
    {
        return Some((
            format!("JIS-B1251-SW-{sz}"),
            tr!(format!("스프링와셔 {sz} (JIS B 1251)"), format!("Spring Lock Washer {sz} (JIS B 1251)")),
            "KS B 1324 / JIS B 1251",
        ));
    }
    if part_key.contains("nut:flange_nut") || part_key.starts_with("PARA_NUT_flange_nut_") {
        return Some((
            format!("JIS-B1190-FNUT-{sz}"),
            tr!(format!("육각 플랜지 너트 {sz} (JIS B 1190)"), format!("Hex Flange Nut {sz} (JIS B 1190)")),
            "KS B 1012 / JIS B 1190",
        ));
    }
    if part_key.contains("nut:cap_nut") || part_key.starts_with("PARA_NUT_cap_nut_") {
        return Some((
            format!("JIS-B1183-CNUT-{sz}"),
            tr!(format!("캡 너트 {sz} (JIS B 1183)"), format!("Acorn Cap Nut {sz} (JIS B 1183)")),
            "KS B 1012 / JIS B 1183",
        ));
    }
    if part_key.contains("nut:double_nut") || part_key.starts_with("PARA_NUT_double_nut_") {
        return Some((
            format!("JIS-B1181-DNUT-{sz}"),
            tr!(format!("더블 락너트 {sz} (JIS B 1181)"), format!("Double Lock Nut {sz} (JIS B 1181)")),
            "KS B 1012 / JIS B 1181",
        ));
    }
    if part_key.contains("nut:nyloc")
        || part_key.contains("nyloc_din985")
        || part_key.starts_with("PARA_NUT_nyloc_")
    {
        return Some((
            format!("DIN-985-NYLOC-{sz}"),
            tr!(format!("나일론 로크너트 {sz} (DIN 985)"), format!("Nylon Lock Nut {sz} (DIN 985)")),
            "DIN 985 / ISO 10511",
        ));
    }
    if part_key.contains("nut:type3")
        || part_key.contains("hex3_jis_b1181")
        || part_key.starts_with("PARA_NUT_type3_")
    {
        return Some((
            format!("JIS-B1181-NUT3-{sz}"),
            tr!(format!("육각너트 3종 {sz} (JIS B 1181)"), format!("Hex Jam Nut Type 3 {sz} (JIS B 1181)")),
            "KS B 1012 / JIS B 1181",
        ));
    }
    if part_key.contains("nut:type1")
        || part_key.contains("hex1_jis_b1181")
        || part_key.starts_with("PARA_NUT_type1_")
    {
        return Some((
            format!("JIS-B1181-NUT1-{sz}"),
            tr!(format!("육각너트 1종 {sz} (JIS B 1181)"), format!("Hex Nut Type 1 {sz} (JIS B 1181)")),
            "KS B 1012 / JIS B 1181",
        ));
    }
    None
}

fn save_part_pose_meta(comp_id: &str, meta: &StoredPartMeta) {
    if !is_numeric_comp_id(comp_id) {
        return;
    }
    if let Ok(obj) = serde_json::to_value(meta) {
        let mut payload = json!({
            "component": comp_ref_json(comp_id),
            "values": {
                IFX_PART_META_NS: obj
            }
        });
        if let Some((pn, desc, std_full)) = hardware_bom_from_part_key(&meta.part_key) {
            if let Some(map) = payload.as_object_mut() {
                map.insert("part_number".to_string(), json!(pn));
                map.insert("description".to_string(), json!(desc));
                map.insert("properties".to_string(), json!({ "standard": std_full }));
            }
        }
        let _ = run_cmd("component.metadata.set", payload);
    }
}

fn load_part_pose_meta(comp_id: &str) -> Option<StoredPartMeta> {
    if !is_numeric_comp_id(comp_id) || comp_id.trim() == "0" {
        return None;
    }
    let res = run_cmd(
        "component.metadata",
        json!({ "component": comp_ref_json(comp_id) }),
    )
    .ok()?;
    let meta_obj = res.get("metadata").or_else(|| res.get("values")).unwrap_or(&res);
    let ns_obj = meta_obj.get(IFX_PART_META_NS)?;
    serde_json::from_value::<StoredPartMeta>(ns_obj.clone()).ok()
}

pub(crate) fn normalize_builtin_thread_key(thread_mode: &str) -> &'static str {
    if thread_mode == "none" {
        "cosmetic"
    } else {
        "modeled"
    }
}

/// `IFX Edit`에서 `parts.resize` 또는 `component.relink`로 기존 표준 부품의 길이·나사산·구성 행이
/// 제자리 변경되었을 때, 실행 간 재사용 캐시(`io.solidcraft.ks_jis_ifx_part`)의 `part_key`와 `pose`를
/// 새 규격으로 동기화하고 새 `part_key`를 반환합니다.
pub(crate) fn update_part_pose_meta_on_resize(
    comp_id: &str,
    size_name: &str,
    new_len: f64,
    thread_mode: &str,
    new_lib_config: Option<&str>,
) -> Option<String> {
    let mut meta = load_part_pose_meta(comp_id)?;
    meta.part_key = if let Some(cfg) = new_lib_config {
        let pk = if let Some(ref lp) = meta.lib_path {
            let rel = lp.strip_prefix("grant:ifx-lib/").unwrap_or(lp.as_str());
            format!("FAMILY|{rel}|{cfg}")
        } else {
            meta.part_key.clone()
        };
        meta.lib_config = Some(cfg.to_string());
        pk
    } else {
        let bf = meta.builtin_family.as_ref()?;
        let th_key = normalize_builtin_thread_key(thread_mode);
        format!("BUILTIN|{bf}|{size_name}|L{:.1}|{th_key}", new_len)
    };
    save_part_pose_meta(comp_id, &meta);
    Some(meta.part_key)
}

fn extract_inserted_occ_ref(res: &Value, comp_id: &str) -> Option<Value> {
    if let Some(v) = res
        .get("occurrence")
        .or_else(|| res.get("occurrence_id"))
        .or_else(|| res.get("placement"))
    {
        if !v.is_null() {
            return Some(v.clone());
        }
    }
    // 응답에 occurrence 키가 누락된 경우 component.list에서 해당 컴포넌트의 최신 인스턴스를 조회
    if let Ok(list_res) = run_cmd("component.list", json!({})) {
        let mut comps: Vec<Value> = Vec::new();
        collect_components_recursive(&list_res, 0, &mut comps);
        if !comps.is_empty() {
            for c in &comps {
                let cid_match = c
                    .get("id")
                    .or_else(|| c.get("component"))
                    .or_else(|| c.get("name"))
                    .and_then(|v| {
                        v.as_str()
                            .map(|s| s == comp_id)
                            .or_else(|| v.as_u64().map(|n| n.to_string() == comp_id))
                    })
                    .unwrap_or(false);
                if cid_match {
                    if let Some(last_occ) = c
                        .get("occurrences")
                        .or_else(|| c.get("placements"))
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.last())
                    {
                        let occ_v = if last_occ.is_object() {
                            last_occ
                                .get("occurrence")
                                .or_else(|| last_occ.get("id"))
                                .cloned()
                                .unwrap_or_else(|| last_occ.clone())
                        } else {
                            last_occ.clone()
                        };
                        return Some(occ_v);
                    }
                    if let Some(occ_v) = c.get("occurrence").or_else(|| c.get("occurrence_id")) {
                        return Some(occ_v.clone());
                    }
                }
            }
        }
    }
    None
}

/// 방금 삽입된 내장 표준 부품(`parts.insert`)의 실제 로컬 BBox 및 면 형상을 측정해
/// 축 방향(`flip_local_z`)과 안착면(`local_seat_z`)을 자동 보정합니다.
/// `occurrence.properties`로 삽입된 어셈블리 인스턴스의 실제 바디 개수와 총 체적(mm³)을 확인합니다.
/// (`assembly-properties.md` 규격: `{ bodies: [...], total: { volume_mm3, ... }, placement: {...} }`)
/// 반환: `Some((body_count, volume_mm3))` — 조회 실패 시 `None`
fn inspect_occurrence_solid_stats(
    occ_ref: &Value,
    occ_path: Option<&[u64]>,
) -> Option<(usize, f64)> {
    let payload = if let Some(p) = occ_path.filter(|p| !p.is_empty()) {
        json!({ "occurrence": occ_ref, "path": p, "descendants": true })
    } else {
        json!({ "occurrence": occ_ref, "descendants": true })
    };
    let props = run_cmd("occurrence.properties", payload)
        .or_else(|_| run_cmd("occurrence.properties", json!({ "occurrence": occ_ref })))
        .ok()?;
    let body_cnt = props
        .get("bodies")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let vol = props
        .get("total")
        .and_then(|t| t.get("volume_mm3").or_else(|| t.get("volume")))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    Some((body_cnt, vol))
}

#[allow(clippy::too_many_arguments)]
fn calibrate_inserted_part_pose(
    insert_res: &Value,
    comp_id: &str,
    occ_ref: &Value,
    occ_path: Option<&[u64]>,
    is_washer_or_nut: bool,
    head_type: &str,
    spec: &FastenerSpec,
    bolt_len_opt: Option<f64>,
    source_tag: &str,
) -> Option<LocalPartPose> {
    // 1) 바디 이름 및 BBox 수집: occurrence.properties 우선 -> insert_res -> inspect.measure
    let mut bbox_opt: Option<([f64; 3], [f64; 3])> = extract_bbox_pair(insert_res, 0);
    let mut body_names: Vec<String> = Vec::new();

    if let Some(arr) = insert_res
        .get("created_bodies")
        .or_else(|| insert_res.get("bodies"))
        .and_then(|v| v.as_array())
    {
        for it in arr {
            if let Some(s) = it.as_str() {
                if !s.is_empty() && !body_names.contains(&s.to_string()) {
                    body_names.push(s.to_string());
                }
            } else if let Some(s) = it.get("name").or_else(|| it.get("body")).and_then(|v| v.as_str()) {
                if !s.is_empty() && !body_names.contains(&s.to_string()) {
                    body_names.push(s.to_string());
                }
            }
        }
    }
    if let Some(s) = insert_res.get("body").and_then(|v| v.as_str()) {
        if !s.is_empty() && !body_names.contains(&s.to_string()) {
            body_names.push(s.to_string());
        }
    }

    let props_payload = if let Some(p) = occ_path.filter(|p| !p.is_empty()) {
        json!({ "occurrence": occ_ref, "path": p, "descendants": false })
    } else {
        json!({ "occurrence": occ_ref, "descendants": false })
    };
    if let Ok(props) = run_cmd("occurrence.properties", props_payload)
        .or_else(|_| run_cmd("occurrence.properties", json!({ "occurrence": occ_ref })))
    {
        if bbox_opt.is_none() {
            bbox_opt = extract_bbox_pair(&props, 0);
        }
        if let Some(arr) = props.get("bodies").and_then(|v| v.as_array()) {
            for b in arr {
                if let Some(s) = b.get("name").or_else(|| b.get("body")).and_then(|v| v.as_str()) {
                    if !s.is_empty() && !body_names.contains(&s.to_string()) {
                        body_names.push(s.to_string());
                    }
                }
            }
        }
    }

    let mut measured_body: Option<String> = None;
    if bbox_opt.is_none() {
        for bn in &body_names {
            let mut cands = vec![bn.clone()];
            if !comp_id.is_empty() && !bn.contains('/') {
                cands.push(format!("{comp_id}/{bn}"));
            }
            for cand in cands {
                if let Ok(meas) = run_cmd("inspect.measure", json!({ "bodies": [cand] })) {
                    if let Some(bb) = extract_bbox_pair(&meas, 0) {
                        bbox_opt = Some(bb);
                        measured_body = Some(cand);
                        break;
                    }
                }
            }
            if bbox_opt.is_some() {
                break;
            }
        }
    } else {
        measured_body = body_names.first().cloned();
    }

    let (mn, mx) = bbox_opt?;
    let z_min = mn[2];
    let z_max = mx[2];
    let total_h = (z_max - z_min).abs();
    if total_h < 0.2 {
        return None;
    }

    // (A) 와셔 / 너트 캘리브레이션: 바닥면 z_min 및 실측 두께(total_h)를 저장해 DIN/ISO 두께 차이까지 0.00mm 보정
    if is_washer_or_nut {
        let pose = if z_max <= 0.05 && z_min < -0.1 {
            // 로컬 [-t, 0] 범위 -> 180도 뒤집으면 [0, +t]
            LocalPartPose {
                flip_local_z: true,
                local_seat_z: 0.0,
                actual_height: Some(total_h),
            }
        } else {
            // 로컬 [0, +t] 또는 중앙 [-t/2, +t/2] -> 바닥면은 z_min
            LocalPartPose {
                flip_local_z: false,
                local_seat_z: z_min,
                actual_height: Some(total_h),
            }
        };
        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX {source_tag} 보정] 와셔/너트(comp={comp_id}): Z=[{z_min:.2}..{z_max:.2}] -> flip={}, seat_z={:.2}",
                    pose.flip_local_z, pose.local_seat_z
                ),
                format!(
                    "[IFX {source_tag} Calib] Washer/Nut (comp={comp_id}): Z=[{z_min:.2}..{z_max:.2}] -> flip={}, seat_z={:.2}",
                    pose.flip_local_z, pose.local_seat_z
                )
            ),
        );
        return Some(pose);
    }

    // (B) 볼트 / 나사 캘리브레이션: 머리와 축 방향을 정확히 판별!
    let bolt_l = bolt_len_opt.unwrap_or(total_h * 0.75);
    let nominal_head_k = match head_type {
        "hex" => spec.hex_k,
        "flange" => spec.flg_k,
        "socket" => spec.shcs_k,
        "button" => spec.btn_k,
        "low" => spec.low_k,
        "ultralow" => spec.ulow_k,
        "pan" => spec.pan_k,
        "truss" => spec.truss_k,
        "csk" => spec.csk_k,
        "set_screw" | "dowel_pin" | "stud" => 0.0,
        _ => spec.shcs_k,
    };

    // 헬퍼: model.faces로 반지름이 가장 큰 면(볼트 머리 외경)의 평균 Z가 z_min쪽인지 z_max쪽인지 판별
    let detect_head_at_min_z = || -> Option<bool> {
        let bname = measured_body.as_deref().or_else(|| body_names.first().map(|s| s.as_str()))?;
        let mut fcache = HashMap::new();
        let faces = get_body_faces_cached(bname, &mut fcache);
        if faces.is_empty() {
            return None;
        }
        let z_mid = 0.5 * (z_min + z_max);
        let mut max_r_low = 0.0_f64;
        let mut max_r_high = 0.0_f64;
        for f in faces {
            let fz = f.centroid.or(f.point).or(f.cyl_origin).map(|p| p[2]);
            let fr = f.cyl_dia.map(|d| d * 0.5).or_else(|| {
                f.centroid.or(f.point).map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt())
            });
            if let (Some(z), Some(r)) = (fz, fr) {
                if z < z_mid {
                    if r > max_r_low { max_r_low = r; }
                } else if r > max_r_high {
                    max_r_high = r;
                }
            }
        }
        if (max_r_low - max_r_high).abs() > 0.3 {
            Some(max_r_low > max_r_high)
        } else {
            None
        }
    };

    let pose = if head_type == "csk" {
        // 접시머리(CSK): 전체 길이 ≈ L, 머리 상면이 판재 표면과 일치해야 함
        let head_at_min = detect_head_at_min_z().unwrap_or(z_min >= -0.05 && z_max > 0.5);
        if head_at_min {
            LocalPartPose {
                flip_local_z: true,
                local_seat_z: z_min,
                actual_height: None,
            }
        } else {
            LocalPartPose {
                flip_local_z: false,
                local_seat_z: z_max,
                actual_height: None,
            }
        }
    } else if head_type == "set_screw" || head_type == "dowel_pin" {
        if z_min >= -0.05 && z_max > 0.5 {
            LocalPartPose {
                flip_local_z: true,
                local_seat_z: z_min,
                actual_height: None,
            }
        } else {
            LocalPartPose {
                flip_local_z: false,
                local_seat_z: z_max,
                actual_height: None,
            }
        }
    } else if z_min < -0.2 && z_max > 0.2 {
        // 원점 Z=0을 가로지르는 경우 (예: [-35, +8] 또는 [-8, +35]) -> 안착면은 Z=0!
        let head_at_min = if (z_max - (-z_min)).abs() > 1.0 {
            // 길이가 긴 쪽이 축(shank), 짧은 쪽이 머리(head)
            z_max > -z_min
        } else {
            detect_head_at_min_z().unwrap_or(z_max > -z_min)
        };
        LocalPartPose {
            flip_local_z: head_at_min,
            local_seat_z: 0.0,
            actual_height: None,
        }
    } else if z_min >= -0.05 {
        // 전체가 [0, total_h] 양수 구간에 놓인 경우
        let est_k = (total_h - bolt_l).clamp(0.4, (nominal_head_k * 1.4).max(2.0));
        let head_at_min = detect_head_at_min_z().unwrap_or(true);
        if head_at_min {
            // 머리 [z_min .. z_min+k], 축 [z_min+k .. z_max] (+Z 방향)
            LocalPartPose {
                flip_local_z: true,
                local_seat_z: z_min + est_k,
                actual_height: None,
            }
        } else {
            // 축 [z_min .. z_max-k] (-Z 방향), 머리 [z_max-k .. z_max]
            LocalPartPose {
                flip_local_z: false,
                local_seat_z: z_max - est_k,
                actual_height: None,
            }
        }
    } else {
        // 전체가 [-total_h, 0] 음수 구간에 놓인 경우
        let est_k = (total_h - bolt_l).clamp(0.4, (nominal_head_k * 1.4).max(2.0));
        let head_at_min = detect_head_at_min_z().unwrap_or(false);
        if head_at_min {
            LocalPartPose {
                flip_local_z: true,
                local_seat_z: z_min + est_k,
                actual_height: None,
            }
        } else {
            LocalPartPose {
                flip_local_z: false,
                local_seat_z: z_max - est_k,
                actual_height: None,
            }
        }
    };

    log::log(
        Level::Info,
        &tr!(
            format!(
                "[IFX {source_tag} 보정] {head_type} {}(L={bolt_l:.0}): Z=[{z_min:.2}..{z_max:.2}] -> flip={}, seat_z={:.2}",
                spec.name, pose.flip_local_z, pose.local_seat_z
            ),
            format!(
                "[IFX {source_tag} Calib] {head_type} {} (L={bolt_l:.0}): Z=[{z_min:.2}..{z_max:.2}] -> flip={}, seat_z={:.2}",
                spec.name, pose.flip_local_z, pose.local_seat_z
            )
        ),
    );
    Some(pose)
}

type PlacedPartCacheEntry = (
    MasterCompRef,
    LocalPartPose,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(crate) struct HybridLibraryContext {
    mode: PartSourceMode,
    builtin_catalog: Option<Vec<BuiltinFamilyEntry>>,
    builtin_disabled: bool,
    family_disabled: bool,
    builtin_perm_denied: bool,
    family_perm_denied: bool,
    family_index_loaded: bool,
    family_index: Option<HashMap<String, HashSet<String>>>,
    failed_family_keys: HashSet<String>,
    /// `part_key -> (MasterCompRef, LocalPartPose, builtin_family, lib_path, lib_config)`
    placed_part_cache: HashMap<String, PlacedPartCacheEntry>,
}

impl HybridLibraryContext {
    pub(crate) fn new(mode: PartSourceMode) -> Self {
        Self {
            mode,
            builtin_catalog: None,
            builtin_disabled: !mode.uses_builtin(),
            family_disabled: !mode.uses_family_table(),
            builtin_perm_denied: false,
            family_perm_denied: false,
            family_index_loaded: false,
            family_index: None,
            failed_family_keys: HashSet::new(),
            placed_part_cache: HashMap::new(),
        }
    }

    pub(crate) fn set_mode(&mut self, mode: PartSourceMode) {
        self.mode = mode;
        self.builtin_disabled = self.builtin_perm_denied || !mode.uses_builtin();
        self.family_disabled = self.family_perm_denied || !mode.uses_family_table();
    }

    /// `IFX Edit`에서 `component.relink` / `parts.resize`로 기존 컴포넌트를 제자리 변경한 경우
    /// 메모리 내 `placed_part_cache`의 이전 키를 즉시 새 키로 이동시켜 같은 배치 내 캐시 오염을 방지합니다.
    pub(crate) fn update_cached_comp_key(
        &mut self,
        comp_id: &str,
        new_part_key: &str,
        new_lib_config: Option<&str>,
        new_pose: Option<LocalPartPose>,
    ) {
        let old_key = self
            .placed_part_cache
            .iter()
            .find(|(_, v)| v.0.comp_id == comp_id)
            .map(|(k, _)| k.clone());
        if let Some(ok) = old_key {
            if let Some(mut entry) = self.placed_part_cache.remove(&ok) {
                if let Some(cfg) = new_lib_config {
                    entry.4 = Some(cfg.to_string());
                }
                if let Some(p) = new_pose {
                    entry.1 = p;
                }
                self.placed_part_cache.insert(new_part_key.to_string(), entry);
            }
        }
    }

    /// 이전 IFX 실행에서 `IFX_Fasteners` 안에 이미 생성해 둔 표준 부품(볼트·평와셔·스프링와셔·너트)을
    /// 사전 스캔해 두 번째 실행 이후에도 동일 규격 부품을 `occurrence.copy`로 즉시 재사용합니다.
    pub(crate) fn preload_existing_parts_from_comps(
        &mut self,
        subasm_occ_id: Option<u64>,
        existing_comps: Option<&[Value]>,
    ) {
        if self.mode == PartSourceMode::Parametric {
            return;
        }
        let owned_comps: Vec<Value>;
        let comps: &[Value] = if let Some(ec) = existing_comps {
            ec
        } else {
            let Ok(list_res) = run_cmd("component.list", json!({})) else {
                return;
            };
            let mut tmp: Vec<Value> = Vec::new();
            collect_components_recursive(&list_res, 0, &mut tmp);
            owned_comps = tmp;
            &owned_comps
        };
        if comps.is_empty() {
            return;
        }

        let mut loaded = 0usize;
        for c in comps {
            let cname = c.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if cname == IFX_SUBASM_NAME
                || cname.eq_ignore_ascii_case("root")
                || c.get("is_root").and_then(|v| v.as_bool()) == Some(true)
            {
                continue;
            }
            let Some(cid) = extract_numeric_comp_id(c) else { continue };
            if cid == "0" {
                continue;
            }

            let Some(meta) = load_part_pose_meta(&cid) else {
                continue;
            };
            let occ_ref_opt = c
                .get("occurrences")
                .or_else(|| c.get("placements"))
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .map(|it| {
                    if it.is_object() {
                        it.get("occurrence")
                            .or_else(|| it.get("id"))
                            .cloned()
                            .unwrap_or_else(|| it.clone())
                    } else {
                        it.clone()
                    }
                })
                .or_else(|| c.get("occurrence").or_else(|| c.get("occurrence_id")).cloned());
            let Some(occ_ref) = occ_ref_opt else {
                continue;
            };
            let occ_path = extract_occurrence_id_u64(&occ_ref).map(|leaf| {
                if let Some(pid) = subasm_occ_id {
                    if pid != leaf {
                        return vec![pid, leaf];
                    }
                }
                vec![leaf]
            });

            self.placed_part_cache.entry(meta.part_key).or_insert_with(|| {
                loaded += 1;
                (
                    MasterCompRef {
                        comp_id: cid,
                        proto_occ: occ_ref,
                        proto_path: occ_path,
                    },
                    meta.pose,
                    meta.builtin_family,
                    meta.lib_path,
                    meta.lib_config,
                )
            });
        }
        if loaded > 0 {
            log::log(
                Level::Info,
                &tr!(
                    format!("[IFX 표준 부품 캐시] 기존 배치된 표준 부품 {loaded}종을 재사용 목록에 등록했습니다."),
                    format!("[IFX Part Cache] Preloaded {loaded} existing standard part definitions for cross-run reuse.")
                ),
            );
        }
    }

    fn ensure_builtin_catalog(&mut self) -> &[BuiltinFamilyEntry] {
        if self.builtin_disabled {
            return &[];
        }
        if self.builtin_catalog.is_none() {
            let mut entries: Vec<BuiltinFamilyEntry> = Vec::new();
            match run_cmd("parts.library", json!({})) {
                Ok(res) => {
                    collect_builtin_families_recursive(&res, 0, &mut entries);
                    let sample_ids: Vec<&str> = entries.iter().take(6).map(|e| e.id.as_str()).collect();
                    log::log(
                        Level::Info,
                        &tr!(
                            format!("[IFX 내장 카탈로그] 표준 부품 패밀리 {}종 인식됨 (예: {})", entries.len(), sample_ids.join(", ")),
                            format!("[IFX Built-in Catalog] Discovered {} standard part families (e.g. {})", entries.len(), sample_ids.join(", "))
                        ),
                    );
                }
                Err(e) => {
                    log::log(
                        Level::Warn,
                        &tr!(
                            format!("[IFX 내장 카탈로그] parts.library 조회 건너뜀({e:?})"),
                            format!("[IFX Built-in Catalog] parts.library skipped ({e:?})")
                        ),
                    );
                    self.builtin_perm_denied = true;
                    self.builtin_disabled = true;
                }
            }
            self.builtin_catalog = Some(entries);
        }
        self.builtin_catalog.as_deref().unwrap_or(&[])
    }

    fn match_builtin_family(
        &mut self,
        role_key: &str,
        drive_type: &str,
        size_name: &str,
        len_opt: Option<f64>,
        allow_len_snap: bool,
    ) -> Option<(String, Option<f64>)> {
        let catalog = self.ensure_builtin_catalog();
        if catalog.is_empty() {
            return None;
        }

        let (inc_groups, excludes): (&[&[&str]], &[&str]) = match (role_key, drive_type) {
            ("bolt:socket", _) => (
                &[&["4762"], &["912"], &["socket", "cap"], &["shcs"]],
                &["low", "button", "countersunk", "csk", "set", "grub", "flange"],
            ),
            ("bolt:hex", _) => (
                &[&["4017"], &["4014"], &["933"], &["931"], &["hex", "bolt"], &["hex", "screw"]],
                &["flange", "socket", "nut", "set", "grub", "washer"],
            ),
            ("bolt:flange", _) => (
                &[&["4162"], &["6921"], &["flange", "bolt"], &["flange", "screw"]],
                &["nut", "washer"],
            ),
            ("bolt:button", _) => (
                &[&["7380"], &["button", "head"]],
                &["flange", "nut", "washer"],
            ),
            ("bolt:csk", "hex_socket") => (
                &[&["10642"], &["7991"], &["countersunk", "socket"], &["flat", "head", "socket"]],
                &["phillips", "cross", "slotted", "pozi", "torx", "nut", "washer", "rivet"],
            ),
            ("bolt:csk", "phillips") => (
                &[&["7046"], &["965"], &["countersunk", "phillips"], &["countersunk", "cross"]],
                &["10642", "7991", "socket", "hex", "slotted", "torx", "nut", "washer", "rivet"],
            ),
            ("bolt:csk", "slotted") => (
                &[&["2009"], &["963"], &["countersunk", "slotted"]],
                &["10642", "7991", "socket", "hex", "phillips", "cross", "torx", "nut", "washer", "rivet"],
            ),
            ("bolt:pan", "phillips") => (
                &[&["7045"], &["7985"], &["pan", "phillips"], &["pan", "cross"]],
                &["14583", "torx", "slotted", "socket", "hex", "nut", "washer"],
            ),
            ("bolt:pan", "slotted") => (
                &[&["1580"], &["pan", "slotted"]],
                &["7045", "7985", "14583", "phillips", "cross", "torx", "socket", "hex", "nut", "washer"],
            ),
            ("bolt:set_screw", "slotted") => (
                &[&["4766"], &["551"], &["553"], &["slotted", "set"], &["slotted", "grub"]],
                &["4026", "4027", "4028", "4029", "913", "916", "socket", "hex", "nut", "washer"],
            ),
            ("bolt:set_screw", _) => (
                &[&["4026"], &["4027"], &["4028"], &["4029"], &["913"], &["916"], &["set", "screw"], &["grub"]],
                &["slotted", "nut", "washer"],
            ),
            ("bolt:dowel_pin", _) => (
                &[&["dowel_pin"], &["dowel", "pin"], &["parallel", "pin"]],
                &["gost", "bolt", "screw", "nut", "washer"],
            ),
            ("washer:plain", _) => (
                &[&["7089"], &["7090"], &["125"], &["plain", "washer"], &["flat", "washer"]],
                &["spring", "lock", "fender", "large", "heavy"],
            ),
            ("washer:spring", _) => (
                &[&["127"], &["7980"], &["spring", "washer"], &["split", "lock"], &["helical", "lock"], &["lock", "washer"]],
                &["nut", "bolt", "screw", "tooth", "star", "nord", "belleville"],
            ),
            ("nut:type1", _) => (
                &[&["4032"], &["934"], &["hex", "nut"]],
                &["jam", "thin", "lock", "nyloc", "flange", "cap", "dome", "wing", "4035", "439", "985"],
            ),
            ("nut:type3", _) => (
                &[&["4035"], &["439"], &["jam", "nut"], &["thin", "nut"]],
                &["lock", "nyloc", "flange", "cap"],
            ),
            ("nut:nyloc", _) => (
                &[&["985"], &["10511"], &["nyloc"], &["nylon", "lock", "nut"], &["prevailing"]],
                &["bolt", "screw", "washer"],
            ),
            _ => return None,
        };

        let size_uc = if role_key == "bolt:dowel_pin" {
            size_name.trim_start_matches(['M', 'm']).to_string()
        } else {
            size_name.to_ascii_uppercase()
        };
        let mut best: Option<(usize, String, Option<f64>)> = None;

        for entry in catalog {
            if excludes.iter().any(|ex| entry.search_text.contains(ex)) {
                continue;
            }
            let mut match_rank: Option<usize> = None;
            for (rank, tokens) in inc_groups.iter().enumerate() {
                if tokens.iter().all(|tok| entry.search_text.contains(tok)) {
                    match_rank = Some(rank);
                    break;
                }
            }
            let Some(rank) = match_rank else { continue };

            if !entry.sizes.is_empty() && !entry.sizes.iter().any(|s| s.eq_ignore_ascii_case(&size_uc)) {
                continue;
            }
            let eff_len_opt = if let Some(req_l) = len_opt {
                if entry.lengths.is_empty() {
                    Some(req_l)
                } else if let Some(&exact) = entry.lengths.iter().find(|&&cl| (cl - req_l).abs() <= 0.25) {
                    Some(exact)
                } else if allow_len_snap {
                    // 자동 길이 모드: 내장 카탈로그에 M8x22가 없을 때 가장 가까운 상위 표준 길이(예: M8x25)로 자동 스냅!
                    entry
                        .lengths
                        .iter()
                        .copied()
                        .filter(|&cl| cl >= req_l - 0.1 && cl <= req_l + 6.0)
                        .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                } else {
                    None
                }
            } else {
                None
            };
            if len_opt.is_some() && eff_len_opt.is_none() {
                continue;
            }
            if best.as_ref().map(|(br, _, _)| rank < *br).unwrap_or(true) {
                best = Some((rank, entry.id.clone(), eff_len_opt));
            }
        }

        best.map(|(_, id, l)| (id, l))
    }

    #[allow(clippy::too_many_arguments)]
    fn try_insert_builtin_part(
        &mut self,
        role_key: &str,
        head_type: &str,
        drive_type: &str,
        spec: &FastenerSpec,
        len_opt: Option<f64>,
        allow_len_snap: bool,
        thread_mode: &str,
        is_washer_or_nut: bool,
        prop_class: PropertyClass,
        subasm_occ_id: Option<u64>,
    ) -> Option<HybridPlacedPart> {
        if self.builtin_disabled {
            return None;
        }
        let is_dowel = role_key == "bolt:dowel_pin";
        let size_name: String = if is_dowel {
            spec.name.trim_start_matches(['M', 'm']).to_string()
        } else {
            spec.name.to_string()
        };
        let (family_id, eff_len_opt) =
            self.match_builtin_family(role_key, drive_type, &size_name, len_opt, allow_len_snap)?;
        let thread_api = normalize_builtin_thread_key(thread_mode);
        let cache_key = if let Some(l) = eff_len_opt {
            format!("BUILTIN|{family_id}|{size_name}|L{:.1}|{thread_api}|{}", l, prop_class.code())
        } else if role_key.starts_with("washer:") {
            format!("BUILTIN|{family_id}|{size_name}|{}", prop_class.recommended_washer_hv())
        } else {
            format!("BUILTIN|{family_id}|{size_name}")
        };

        // 1) 이미 동일 내장 표준 부품이 이번 실행 또는 이전 실행에 존재하면 occurrence.copy로 즉시 복제!
        if let Some((master, pose, bf, lp, lc)) = self.placed_part_cache.get(&cache_key).cloned() {
            if let Some((new_occ, new_path)) = copy_occurrence_in_active(
                &master.proto_occ,
                master.proto_path.as_deref(),
                subasm_occ_id,
            ) {
                return Some(HybridPlacedPart {
                    source: "builtin_copy",
                    comp_id: master.comp_id,
                    occ_ref: new_occ,
                    occ_path: new_path,
                    lib_path: lp,
                    lib_config: lc,
                    builtin_family: bf.or(Some(family_id)),
                    actual_len: eff_len_opt,
                    pose,
                });
            }
        }

        // 2) 최초 1회 parts.insert 호출 (+ SolidCraft v0.71.0 property_class / hardness_class 속성 전달!)
        let mut params = json!({
            "family": family_id,
            "size": size_name
        });
        if let Some(l) = eff_len_opt {
            params["length"] = json!(l);
            if !is_dowel {
                params["thread"] = json!(thread_api);
            }
        }
        if !is_washer_or_nut && !is_dowel {
            if let Some(pc) = prop_class.parts_property_class() {
                params["property_class"] = json!(pc);
            }
        } else if role_key.starts_with("washer:") {
            params["hardness_class"] = json!(prop_class.recommended_washer_hv());
        }

        let insert_res = match run_cmd("parts.insert", params.clone()) {
            Ok(res) => Ok(res),
            Err(e) => {
                let err_s = format!("{e:?}").to_ascii_lowercase();
                if !err_s.contains("permission") && !err_s.contains("denied") {
                    let mut retry_params = json!({
                        "family": family_id,
                        "size": size_name
                    });
                    if let Some(l) = eff_len_opt {
                        retry_params["length"] = json!(l);
                        if !is_dowel {
                            retry_params["thread"] = json!("cosmetic");
                        }
                    }
                    run_cmd("parts.insert", retry_params).map_err(|_| e)
                } else {
                    Err(e)
                }
            }
        };

        match insert_res {
            Ok(res) => {
                let comp_id = extract_numeric_comp_id(&res)
                    .unwrap_or_else(|| format!("{family_id}_{size_name}"));
                let occ_ref = extract_inserted_occ_ref(&res, &comp_id)?;
                let occ_path = res
                    .get("path")
                    .and_then(parse_u64_path)
                    .or_else(|| {
                        let leaf = extract_occurrence_id_u64(&occ_ref)?;
                        if let Some(pid) = subasm_occ_id {
                            if pid != leaf {
                                return Some(vec![pid, leaf]);
                            }
                        }
                        Some(vec![leaf])
                    });

                let pose = calibrate_inserted_part_pose(
                    &res,
                    &comp_id,
                    &occ_ref,
                    occ_path.as_deref(),
                    is_washer_or_nut,
                    head_type,
                    spec,
                    eff_len_opt,
                    tr!("내장 부품", "Built-in"),
                )
                .unwrap_or_default();

                save_part_pose_meta(
                    &comp_id,
                    &StoredPartMeta {
                        part_key: cache_key.clone(),
                        source: "builtin".to_string(),
                        pose,
                        builtin_family: Some(family_id.clone()),
                        lib_path: None,
                        lib_config: None,
                    },
                );

                self.placed_part_cache.insert(
                    cache_key,
                    (
                        MasterCompRef {
                            comp_id: comp_id.clone(),
                            proto_occ: occ_ref.clone(),
                            proto_path: occ_path.clone(),
                        },
                        pose,
                        Some(family_id.clone()),
                        None,
                        None,
                    ),
                );

                Some(HybridPlacedPart {
                    source: "builtin",
                    comp_id,
                    occ_ref,
                    occ_path,
                    lib_path: None,
                    lib_config: None,
                    builtin_family: Some(family_id),
                    actual_len: eff_len_opt,
                    pose,
                })
            }
            Err(e) => {
                let err_s = format!("{e:?}").to_ascii_lowercase();
                if err_s.contains("permission") || err_s.contains("denied") {
                    self.builtin_perm_denied = true;
                    self.builtin_disabled = true;
                }
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 내장 부품 폴백] parts.insert({family_id}, {size_name}) 건너뜀: {e:?}"),
                        format!("[IFX Built-in Fallback] parts.insert({family_id}, {size_name}) skipped: {e:?}")
                    ),
                );
                None
            }
        }
    }

    /// `ifx-lib/library_index.json`을 `files.read_file`로 사전 확인해 존재하지 않는 `.sc` 파일이나
    /// 구버전 라이브러리에 없는 구성 행(예: `M8_flat`)에 대해 `component.insert_design` 호출 자체를 차단합니다.
    /// (SolidCraft 호스트는 `commands.run` 실패 시 트랜잭션 전체를 롤백하지만,
    /// `files.read_file`의 파일 부재(`InvalidInput`)는 트랜잭션을 오염시키지 않습니다!)
    fn ensure_family_index(&mut self) {
        if self.family_index_loaded || self.family_disabled {
            return;
        }
        self.family_index_loaded = true;
        match crate::craft::plugin::files::read_file("ifx-lib", "library_index.json") {
            Ok(bytes) => {
                if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                    let mut map: HashMap<String, HashSet<String>> = HashMap::new();
                    if let Some(files_obj) = val.get("files").and_then(|v| v.as_object()) {
                        for (rel, rows_v) in files_obj {
                            let mut row_set: HashSet<String> = HashSet::new();
                            if let Some(arr) = rows_v.as_array() {
                                for item in arr {
                                    if let Some(s) = item.as_str() {
                                        row_set.insert(s.to_string());
                                    }
                                }
                            }
                            map.insert(rel.clone(), row_set);
                        }
                    }
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 패밀리 인덱스] ifx-lib/library_index.json 로드 완료 ({}개 패밀리 파일)",
                                map.len()
                            ),
                            format!(
                                "[IFX Family Index] Loaded ifx-lib/library_index.json ({} family files)",
                                map.len()
                            )
                        ),
                    );
                    self.family_index = Some(map);
                } else {
                    self.family_disabled = true;
                }
            }
            Err(crate::craft::plugin::types::PluginError::InvalidInput(_)) => {
                log::log(
                    Level::Info,
                    tr!(
                        "[IFX 패밀리 라이브러리] ifx-lib 폴더에 library_index.json이 없어 내장/파라메트릭 모드로 안전 폴백합니다.",
                        "[IFX Family Library] No library_index.json in ifx-lib; safely falling back to built-in/parametric."
                    ),
                );
                self.family_disabled = true;
            }
            Err(e) => {
                let err_s = format!("{e:?}").to_ascii_lowercase();
                if err_s.contains("permission") || err_s.contains("denied") {
                    self.family_perm_denied = true;
                }
                self.family_disabled = true;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_insert_family_sc(
        &mut self,
        rel_path: &str,
        config_row: &str,
        display_name: &str,
        head_type: &str,
        spec: &FastenerSpec,
        len_opt: Option<f64>,
        is_washer_or_nut: bool,
        subasm_occ_id: Option<u64>,
    ) -> Option<HybridPlacedPart> {
        if self.family_disabled {
            return None;
        }
        let grant_path = format!("grant:ifx-lib/{rel_path}");
        let fail_key = format!("{grant_path}#{config_row}");
        if self.failed_family_keys.contains(&fail_key) {
            return None;
        }

        // 1) 실행 내/실행 간 캐시에 이미 동일 패밀리 부품이 있으면 occurrence.copy로 즉시 재사용 (중복 정의 원천 방지!)
        let cache_key = format!("FAMILY|{rel_path}|{config_row}");
        if let Some((master, pose, _, lp, lc)) = self.placed_part_cache.get(&cache_key).cloned() {
            if let Some((new_occ, new_path)) = copy_occurrence_in_active(
                &master.proto_occ,
                master.proto_path.as_deref(),
                subasm_occ_id,
            ) {
                return Some(HybridPlacedPart {
                    source: "family_sc_copy",
                    comp_id: master.comp_id,
                    occ_ref: new_occ,
                    occ_path: new_path,
                    lib_path: lp.or(Some(grant_path)),
                    lib_config: lc.or(Some(config_row.to_string())),
                    builtin_family: None,
                    actual_len: len_opt,
                    pose,
                });
            }
        }

        // 1.5) `library_index.json`으로 파일 및 구성 행 존재 여부를 사전 검증(트랜잭션 오염 원천 차단!)
        self.ensure_family_index();
        if self.family_disabled {
            return None;
        }
        if let Some(ref idx) = self.family_index {
            let has_row = idx.get(rel_path).is_some_and(|rows| rows.contains(config_row));
            if !has_row {
                self.failed_family_keys.insert(fail_key);
                return None;
            }
        }

        let params = json!({
            "path": grant_path,
            "configuration": config_row,
            "name": display_name,
            "reuse": true
        });

        match run_cmd("component.insert_design", params) {
            Ok(res) => {
                let comp_id = extract_numeric_comp_id(&res).unwrap_or_else(|| display_name.to_string());
                let occ_ref = extract_inserted_occ_ref(&res, &comp_id)?;
                let occ_path = res
                    .get("path")
                    .and_then(parse_u64_path)
                    .or_else(|| {
                        let leaf = extract_occurrence_id_u64(&occ_ref)?;
                        if let Some(pid) = subasm_occ_id {
                            if pid != leaf {
                                return Some(vec![pid, leaf]);
                            }
                        }
                        Some(vec![leaf])
                    });

                // 2) `occurrence.properties`로 삽입된 `.sc` 링크 부품의 실제 바디 개수·체적(mm³) 확인!
                //    (링크 부품은 `occurrence.properties`에 bbox 키가 없으므로 BBox 미반환만으로 실패 처리하지 않음;
                //     또한 트랜잭션 오염 위험이 있는 선택 삭제 명령은 여기서 절대 호출하지 않음!)
                let was_reused = res.get("reused").and_then(|v| v.as_bool()).unwrap_or(false);
                let solid_stats = inspect_occurrence_solid_stats(&occ_ref, occ_path.as_deref());
                if let Some((bcnt, vol)) = solid_stats {
                    if bcnt == 0 && vol <= 0.01 {
                        log::log(
                            Level::Warn,
                            &tr!(
                                format!(
                                    "[IFX 패밀리 빈 바디 폴백] {grant_path}[{config_row}] (comp={comp_id}) 바디=0개/체적=0 -> 파라메트릭으로 자동 보완합니다."
                                ),
                                format!(
                                    "[IFX Family Empty Body Fallback] {grant_path}[{config_row}] (comp={comp_id}) has 0 bodies; falling back to parametric."
                                )
                            ),
                        );
                        if !was_reused && is_numeric_comp_id(&comp_id) {
                            let _ = run_cmd("component.delete", json!({ "component": comp_ref_json(&comp_id) }));
                        }
                        self.failed_family_keys.insert(fail_key);
                        return None;
                    }
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 패밀리 .sc 확인] {rel_path}[{config_row}] (comp={comp_id}, occ={occ_ref}, 바디={bcnt}개, 체적={vol:.1}mm³)"
                            ),
                            format!(
                                "[IFX Family .sc OK] {rel_path}[{config_row}] (comp={comp_id}, occ={occ_ref}, bodies={bcnt}, vol={vol:.1}mm3)"
                            )
                        ),
                    );
                }

                // 우리 생성기(`generate_ifx_library.py`)의 `.sc` 파일은 표준 IFX 좌표(좌면 Z=0, 축 -Z, 와셔/너트 [0..+t])로
                // 제작되므로 중복 `occurrence.properties`/`inspect.measure` 없이 즉시 표준 포즈를 적용합니다.
                let _ = (head_type, spec, is_washer_or_nut);
                let pose = LocalPartPose::default();

                save_part_pose_meta(
                    &comp_id,
                    &StoredPartMeta {
                        part_key: cache_key.clone(),
                        source: "family_sc".to_string(),
                        pose,
                        builtin_family: None,
                        lib_path: Some(grant_path.clone()),
                        lib_config: Some(config_row.to_string()),
                    },
                );

                self.placed_part_cache.insert(
                    cache_key,
                    (
                        MasterCompRef {
                            comp_id: comp_id.clone(),
                            proto_occ: occ_ref.clone(),
                            proto_path: occ_path.clone(),
                        },
                        pose,
                        None,
                        Some(grant_path.clone()),
                        Some(config_row.to_string()),
                    ),
                );

                Some(HybridPlacedPart {
                    source: if was_reused { "family_sc_copy" } else { "family_sc" },
                    comp_id,
                    occ_ref,
                    occ_path,
                    lib_path: Some(grant_path),
                    lib_config: Some(config_row.to_string()),
                    builtin_family: None,
                    actual_len: len_opt,
                    pose,
                })
            }
            Err(e) => {
                let err_s = format!("{e:?}").to_ascii_lowercase();
                if err_s.contains("permission") || err_s.contains("denied") {
                    self.family_perm_denied = true;
                    self.family_disabled = true;
                }
                self.failed_family_keys.insert(fail_key);
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 패밀리 라이브러리 폴백] {grant_path}[{config_row}] 미발견/건너뜀: {e:?}"),
                        format!("[IFX Family Lib Fallback] {grant_path}[{config_row}] unavailable: {e:?}")
                    ),
                );
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_or_copy_parametric_hardware(
        &mut self,
        hw_key: &str,
        comp_name: &str,
        spec: &FastenerSpec,
        nut_or_washer_kind: &str,
        include_chamfer: bool,
        finish: &str,
        run_id: u32,
        subasm: Option<&SubAsmRef>,
        prev_active: Option<&Value>,
    ) -> Option<HybridPlacedPart> {
        let subasm_occ_id = subasm.and_then(|s| s.occ_id);
        if let Some((master, pose, _, _, _)) = self.placed_part_cache.get(hw_key).cloned() {
            if let Some((new_occ, new_path)) = copy_occurrence_in_active(
                &master.proto_occ,
                master.proto_path.as_deref(),
                subasm_occ_id,
            ) {
                return Some(HybridPlacedPart {
                    source: "parametric_copy",
                    comp_id: master.comp_id,
                    occ_ref: new_occ,
                    occ_path: new_path,
                    lib_path: None,
                    lib_config: None,
                    builtin_family: None,
                    actual_len: None,
                    pose,
                });
            }
        }

        if let Some(sa) = subasm {
            let _ = activate_subassembly(sa);
        }

        let (cid, occ_ref) = create_and_activate_component(comp_name)?;
        let created_body: Option<String> = match nut_or_washer_kind {
            "plain_washer" => make_washer_body(
                crate::geom::Axis::Z,
                [0.0, 0.0, 0.0],
                0.0,
                spec.pw_t,
                spec.pw_id,
                spec.pw_od,
                &format!("PW_{}", spec.name),
                &format!("IFX_R{run_id}_PW_{}", spec.name),
            )
            .ok(),
            "large_plain_washer" => {
                let (wid, wod, wt) = large_washer_dims(spec);
                make_washer_body(
                    crate::geom::Axis::Z,
                    [0.0, 0.0, 0.0],
                    0.0,
                    wt,
                    wid,
                    wod,
                    &format!("LPW_{}", spec.name),
                    &format!("IFX_R{run_id}_LPW_{}", spec.name),
                )
                .ok()
            }
            "spring_washer" => make_spring_washer_body(
                crate::geom::Axis::Z,
                [0.0, 0.0, 0.0],
                0.0,
                spec.sw_t,
                spec.sw_id,
                spec.sw_od,
                &format!("SW_{}", spec.name),
                &format!("IFX_R{run_id}_SW_{}", spec.name),
            )
            .ok(),
            nut_t_kind => {
                let h = nut_height(nut_t_kind, spec);
                if h > 0.1 {
                    make_nut_body(
                        crate::geom::Axis::Z,
                        [0.0, 0.0, 0.0],
                        0.0,
                        h,
                        spec,
                        nut_t_kind,
                        include_chamfer,
                        &format!("Nut_{}_{}", nut_t_kind, spec.name),
                        &format!("IFX_R{run_id}_NUT_{}", spec.name),
                    )
                    .ok()
                } else {
                    None
                }
            }
        };

        let build_ok = if let Some(bname) = created_body {
            let role_hint = match nut_or_washer_kind {
                "spring_washer" => "spring",
                "plain_washer" => "washer",
                _ => "nut",
            };
            apply_fastener_finish(&[bname], role_hint, finish);
            true
        } else {
            false
        };

        if build_ok {
            hide_component_history(&cid);
            save_part_pose_meta(
                &cid,
                &StoredPartMeta {
                    part_key: hw_key.to_string(),
                    source: "parametric_hw".to_string(),
                    pose: LocalPartPose::default(),
                    builtin_family: None,
                    lib_path: None,
                    lib_config: None,
                },
            );
        }
        if let Some(sa) = subasm {
            let _ = activate_subassembly(sa);
        } else {
            activate_root_or_path(prev_active);
        }
        if !build_ok {
            let _ = run_cmd("component.delete", json!({ "component": comp_ref_json(&cid) }));
            return None;
        }

        let occ_path = extract_occurrence_id_u64(&occ_ref).map(|leaf| {
            if let Some(pid) = subasm_occ_id {
                if pid != leaf {
                    return vec![pid, leaf];
                }
            }
            vec![leaf]
        });
        let pose = LocalPartPose::default();
        self.placed_part_cache.insert(
            hw_key.to_string(),
            (
                MasterCompRef {
                    comp_id: cid.clone(),
                    proto_occ: occ_ref.clone(),
                    proto_path: occ_path.clone(),
                },
                pose,
                None,
                None,
                None,
            ),
        );

        Some(HybridPlacedPart {
            source: "parametric_hw",
            comp_id: cid,
            occ_ref,
            occ_path,
            lib_path: None,
            lib_config: None,
            builtin_family: None,
            actual_len: None,
            pose,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_single_part(
        &mut self,
        role_key: &str,
        head_type: &str,
        drive_type: &str,
        family_rel_path: &str,
        family_cfg: &str,
        display_name: &str,
        spec: &FastenerSpec,
        len_opt: Option<f64>,
        allow_len_snap: bool,
        thread_mode: &str,
        is_washer_or_nut: bool,
        allow_family_sc: bool,
        prop_class: PropertyClass,
        subasm_occ_id: Option<u64>,
    ) -> Option<HybridPlacedPart> {
        match self.mode {
            PartSourceMode::HybridBuiltinFirst => {
                if let Some(p) = self.try_insert_builtin_part(
                    role_key,
                    head_type,
                    drive_type,
                    spec,
                    len_opt,
                    allow_len_snap,
                    thread_mode,
                    is_washer_or_nut,
                    prop_class,
                    subasm_occ_id,
                ) {
                    return Some(p);
                }
                if allow_family_sc {
                    self.try_insert_family_sc(
                        family_rel_path,
                        family_cfg,
                        display_name,
                        head_type,
                        spec,
                        len_opt,
                        is_washer_or_nut,
                        subasm_occ_id,
                    )
                } else {
                    None
                }
            }
            PartSourceMode::HybridFamilyFirst => {
                if allow_family_sc {
                    if let Some(p) = self.try_insert_family_sc(
                        family_rel_path,
                        family_cfg,
                        display_name,
                        head_type,
                        spec,
                        len_opt,
                        is_washer_or_nut,
                        subasm_occ_id,
                    ) {
                        return Some(p);
                    }
                }
                self.try_insert_builtin_part(
                    role_key,
                    head_type,
                    drive_type,
                    spec,
                    len_opt,
                    allow_len_snap,
                    thread_mode,
                    is_washer_or_nut,
                    prop_class,
                    subasm_occ_id,
                )
            }
            PartSourceMode::BuiltinOnly => self.try_insert_builtin_part(
                role_key,
                head_type,
                drive_type,
                spec,
                len_opt,
                allow_len_snap,
                thread_mode,
                is_washer_or_nut,
                prop_class,
                subasm_occ_id,
            ),
            PartSourceMode::FamilyOnly => {
                if allow_family_sc {
                    self.try_insert_family_sc(
                        family_rel_path,
                        family_cfg,
                        display_name,
                        head_type,
                        spec,
                        len_opt,
                        is_washer_or_nut,
                        subasm_occ_id,
                    )
                } else {
                    None
                }
            }
            PartSourceMode::Parametric => None,
        }
    }

    /// 조립용 압축(평면) 스프링와셔(JIS B 1251) 전용 리졸버:
    /// - SolidCraft 내장 `spring_washer`는 자유 상태(4mm 돌출 헬리컬)이므로 조립에 사용하지 않습니다.
    /// - 패밀리 테이블(`washers/spring_jis_b1251.sc`)의 압축 평면 행(`{size}_flat`, 예: `M8_flat`)을 우선 배치합니다.
    ///   (단품 파일의 기본 활성 행 `M8`은 헬리컬 자유 상태를 유지하므로, 조립될 때만 평탄하게 표현됩니다.)
    /// - 패밀리 미연결·구버전(`_flat` 행 부재)·내장 전용 모드에서는 평탄 분할 링 파라메트릭으로 즉시 보완합니다.
    #[allow(clippy::too_many_arguments)]
    fn resolve_assembled_spring_washer(
        &mut self,
        spec: &FastenerSpec,
        rec: &FastenerRecord,
        run_id: u32,
        subasm: Option<&SubAsmRef>,
        prev_active: Option<&Value>,
    ) -> Option<HybridPlacedPart> {
        let subasm_occ_id = subasm.and_then(|s| s.occ_id);
        let allow_family = matches!(
            self.mode,
            PartSourceMode::HybridBuiltinFirst
                | PartSourceMode::HybridFamilyFirst
                | PartSourceMode::FamilyOnly
        );
        if allow_family {
            let flat_cfg = format!("{}_flat", spec.name);
            let disp = format!("IFX_SW_{}_FLAT", spec.name);
            if let Some(p) = self.try_insert_family_sc(
                "washers/spring_jis_b1251.sc",
                &flat_cfg,
                &disp,
                "washer",
                spec,
                None,
                true,
                subasm_occ_id,
            ) {
                return Some(p);
            }
        }
        let hw_key = format!("PARA_SW_FLAT_{}_{}", spec.name, rec.finish);
        self.insert_or_copy_parametric_hardware(
            &hw_key,
            &format!("IFX_SW_{}_R{run_id}", spec.name),
            spec,
            "spring_washer",
            rec.include_chamfer,
            &rec.finish,
            run_id,
            subasm,
            prev_active,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_place_fastener_set(
        &mut self,
        rec: &FastenerRecord,
        spec: &FastenerSpec,
        pos: [f64; 3],
        inward_vec: [f64; 3],
        run_id: u32,
        subasm: Option<&SubAsmRef>,
        prev_active: Option<&Value>,
    ) -> Option<HybridSetOutcome> {
        if self.mode == PartSourceMode::Parametric || rec.head_type == "stud" {
            return None;
        }
        // 세목/왼나사 모델링 요청 시에는 파라메트릭으로 정확한 나사산 규격 적용
        if (rec.pitch_series.eq_ignore_ascii_case("fine") || rec.thread_hand.eq_ignore_ascii_case("left"))
            && rec.thread_mode != "none"
        {
            return None;
        }
        let prop_class = PropertyClass::resolve(&rec.property_class, &rec.finish, &rec.head_type);
        let subasm_occ_id = subasm.and_then(|s| s.occ_id);
        let is_whole_len = (rec.bolt_len - rec.bolt_len.round()).abs() <= 0.05;
        let len_cfg = if is_whole_len {
            format!("L{:.0}", rec.bolt_len.round())
        } else {
            format!("L{:.1}", rec.bolt_len)
        };
        let bolt_rel_path = format!("bolts/{}/{}.sc", rec.head_type, spec.name);
        let bolt_role_key = format!("bolt:{}", rec.head_type);
        let bolt_disp = format!("IFX_{}_{}x{:.0}", rec.head_type.to_uppercase(), spec.name, rec.bolt_len);

        // .sc 패밀리 파일이 지원하지 않는 특수 옵션(비십자 드라이버 홈, 아이볼트 90°, 장볼트 강제 전나사)은 자동 우회
        let sc_drive_ok = !matches!(rec.head_type.as_str(), "pan" | "truss" | "csk")
            || rec.drive_type == "phillips";
        let sc_set_ok = rec.head_type != "set_screw" || rec.drive_type != "slotted";
        let sc_eye_ok = rec.head_type != "eyebolt" || rec.eye_ring_rot != "90";
        let is_short_full_thread = rec.bolt_len <= std_thread_length(spec.d, rec.bolt_len) + 0.1;
        let sc_thread_ok = rec.thread_mode == "none"
            || rec.thread_mode == "auto"
            || (rec.thread_mode == "full" && is_short_full_thread);
        let allow_bolt_sc =
            (is_whole_len || rec.head_type == "eyebolt") && sc_drive_ok && sc_set_ok && sc_eye_ok && sc_thread_ok;

        if let Some(sa) = subasm {
            let _ = activate_subassembly(sa);
        }

        // 1) 볼트/나사/다웰핀 본체 먼저 확보 및 정확한 위치 배치 검증 (원자적 게이트)
        let bolt_part = self.resolve_single_part(
            &bolt_role_key,
            &rec.head_type,
            &rec.drive_type,
            &bolt_rel_path,
            &len_cfg,
            &bolt_disp,
            spec,
            Some(rec.bolt_len),
            rec.length_mode != "manual",
            &rec.thread_mode,
            false,
            allow_bolt_sc,
            prop_class,
            subasm_occ_id,
        )?;

        let pt_at = |s: f64| -> [f64; 3] {
            [
                pos[0] + s * inward_vec[0],
                pos[1] + s * inward_vec[1],
                pos[2] + s * inward_vec[2],
            ]
        };

        let is_set_screw = rec.head_type == "set_screw";
        let is_dowel_pin = rec.head_type == "dowel_pin";
        let top_w_mode = effective_top_washer_mode(&rec.head_type, &rec.top_washer);
        let bot_w_mode = effective_bottom_washer_mode(&rec.assembly_type, &rec.head_type, &rec.bottom_washer);
        let (_, _, lpw_t) = large_washer_dims(spec);
        let top_plain_t = if matches!(top_w_mode, "large_plain" | "large_plain_spring") { lpw_t } else { spec.pw_t };

        let s_pw_top = rec.cb_recess;
        let nom_s_sw_top = if matches!(top_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
            s_pw_top - top_plain_t
        } else {
            s_pw_top
        };
        let nom_s_head_seat = if matches!(top_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
            nom_s_sw_top - spec.sw_t
        } else {
            nom_s_sw_top
        };
        let mut s_bolt_origin = if matches!(rec.head_type.as_str(), "csk" | "set_screw" | "eyebolt" | "dowel_pin") {
            0.0
        } else {
            nom_s_head_seat
        };

        let (bolt_world_origin, bolt_world_dir) =
            compute_calibrated_world_pose(pt_at(s_bolt_origin), inward_vec, false, bolt_part.pose);
        let bolt_moved_ok = move_occurrence_to_pose_ex(
            &bolt_part.occ_ref,
            bolt_part.occ_path.as_deref(),
            bolt_world_origin,
            bolt_world_dir,
            false,
        );

        if !bolt_moved_ok {
            log::log(
                Level::Warn,
                &tr!(
                    format!(
                        "[IFX 볼트 배치 실패] 표준 볼트(comp={}, occ={}) 이동 실패 -> 파라메트릭 세트로 안전 폴백합니다.",
                        bolt_part.comp_id, bolt_part.occ_ref
                    ),
                    format!(
                        "[IFX Bolt Move Failed] Standard bolt (comp={}, occ={}) move failed; falling back to full parametric set.",
                        bolt_part.comp_id, bolt_part.occ_ref
                    )
                ),
            );
            if bolt_part.source != "builtin_copy"
                && bolt_part.source != "family_sc_copy"
                && is_numeric_comp_id(&bolt_part.comp_id)
            {
                let _ = run_cmd("component.delete", json!({ "component": comp_ref_json(&bolt_part.comp_id) }));
                self.placed_part_cache.retain(|_, v| v.0.comp_id != bolt_part.comp_id);
            }
            return None;
        }

        let mut moved_any = true;
        let mut builtin_count = 0usize;
        let mut family_count = 0usize;
        let mut reused_count = 0usize;
        tally_source(bolt_part.source, &mut builtin_count, &mut family_count, &mut reused_count);

        let mut aux_parts: Vec<HybridPlacedPart> = Vec::new();

        // 2) 상단 와셔 (볼트 머리측 — 일반/대형 평와셔 + 스프링와셔 실측 두께 반영)
        let mut s_top_cursor = s_pw_top;
        if matches!(top_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
            let is_lg = matches!(top_w_mode, "large_plain" | "large_plain_spring");
            let nom_t = if is_lg { lpw_t } else { spec.pw_t };
            let part_opt = if is_lg {
                self.insert_or_copy_parametric_hardware(
                    &format!("PARA_LPW_{}_{}", spec.name, rec.finish),
                    &format!("IFX_LPW_{}_R{run_id}", spec.name),
                    spec,
                    "large_plain_washer",
                    rec.include_chamfer,
                    &rec.finish,
                    run_id,
                    subasm,
                    prev_active,
                )
            } else {
                self.resolve_single_part(
                    "washer:plain",
                    "washer",
                    "",
                    "washers/plain_jis_b1256.sc",
                    spec.name,
                    &format!("IFX_PW_{}", spec.name),
                    spec,
                    None,
                    false,
                    "none",
                    true,
                    true,
                    prop_class,
                    subasm_occ_id,
                )
                .or_else(|| {
                    self.insert_or_copy_parametric_hardware(
                        &format!("PARA_PW_{}_{}", spec.name, rec.finish),
                        &format!("IFX_PW_{}_R{run_id}", spec.name),
                        spec,
                        "plain_washer",
                        rec.include_chamfer,
                        &rec.finish,
                        run_id,
                        subasm,
                        prev_active,
                    )
                })
            };
            if let Some(p) = part_opt {
                let (wo, wd) = compute_calibrated_world_pose(pt_at(s_top_cursor), inward_vec, false, p.pose);
                if move_occurrence_to_pose_ex(&p.occ_ref, p.occ_path.as_deref(), wo, wd, false) {
                    moved_any = true;
                }
                let actual_t = p.pose.actual_height.unwrap_or(nom_t);
                s_top_cursor -= actual_t;
                tally_source(p.source, &mut builtin_count, &mut family_count, &mut reused_count);
                aux_parts.push(p);
            } else {
                s_top_cursor -= nom_t;
            }
        }
        if matches!(top_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
            if let Some(p) = self.resolve_assembled_spring_washer(spec, rec, run_id, subasm, prev_active) {
                let (wo, wd) = compute_calibrated_world_pose(pt_at(s_top_cursor), inward_vec, false, p.pose);
                if move_occurrence_to_pose_ex(&p.occ_ref, p.occ_path.as_deref(), wo, wd, false) {
                    moved_any = true;
                }
                let actual_t = p.pose.actual_height.unwrap_or(spec.sw_t);
                s_top_cursor -= actual_t;
                tally_source(p.source, &mut builtin_count, &mut family_count, &mut reused_count);
                aux_parts.push(p);
            } else {
                s_top_cursor -= spec.sw_t;
            }
        }
        // 상단 내장 와셔 실측 두께가 JIS 규격과 0.05mm 이상 다르면 볼트 머리 안착 위치를 즉시 재보정
        if !matches!(rec.head_type.as_str(), "csk" | "set_screw" | "eyebolt" | "dowel_pin")
            && (s_top_cursor - s_bolt_origin).abs() > 0.05
        {
            s_bolt_origin = s_top_cursor;
            let (adj_origin, adj_dir) =
                compute_calibrated_world_pose(pt_at(s_bolt_origin), inward_vec, false, bolt_part.pose);
            let _ = move_occurrence_to_pose_ex(
                &bolt_part.occ_ref,
                bolt_part.occ_path.as_deref(),
                adj_origin,
                adj_dir,
                false,
            );
        }

        // 3) 하단 와셔 및 너트 (너트측: is_bottom_side = true, 실측 두께 반영)
        if rec.assembly_type == "through" && !is_set_screw && !is_dowel_pin {
            let mut s_bot = rec.grip_t;
            if matches!(bot_w_mode, "plain" | "plain_spring" | "large_plain" | "large_plain_spring") {
                let is_lg = matches!(bot_w_mode, "large_plain" | "large_plain_spring");
                let nom_t = if is_lg { lpw_t } else { spec.pw_t };
                let part_opt = if is_lg {
                    self.insert_or_copy_parametric_hardware(
                        &format!("PARA_LPW_{}_{}", spec.name, rec.finish),
                        &format!("IFX_LPW_{}_R{run_id}", spec.name),
                        spec,
                        "large_plain_washer",
                        rec.include_chamfer,
                        &rec.finish,
                        run_id,
                        subasm,
                        prev_active,
                    )
                } else {
                    self.resolve_single_part(
                        "washer:plain",
                        "washer",
                        "",
                        "washers/plain_jis_b1256.sc",
                        spec.name,
                        &format!("IFX_PW_{}", spec.name),
                        spec,
                        None,
                        false,
                        "none",
                        true,
                        true,
                        prop_class,
                        subasm_occ_id,
                    )
                    .or_else(|| {
                        self.insert_or_copy_parametric_hardware(
                            &format!("PARA_PW_{}_{}", spec.name, rec.finish),
                            &format!("IFX_PW_{}_R{run_id}", spec.name),
                            spec,
                            "plain_washer",
                            rec.include_chamfer,
                            &rec.finish,
                            run_id,
                            subasm,
                            prev_active,
                        )
                    })
                };
                if let Some(p) = part_opt {
                    let (wo, wd) = compute_calibrated_world_pose(pt_at(s_bot), inward_vec, true, p.pose);
                    if move_occurrence_to_pose_ex(&p.occ_ref, p.occ_path.as_deref(), wo, wd, false) {
                        moved_any = true;
                    }
                    s_bot += p.pose.actual_height.unwrap_or(nom_t);
                    tally_source(p.source, &mut builtin_count, &mut family_count, &mut reused_count);
                    aux_parts.push(p);
                } else {
                    s_bot += nom_t;
                }
            }
            if matches!(bot_w_mode, "spring" | "plain_spring" | "large_plain_spring") {
                if let Some(p) = self.resolve_assembled_spring_washer(spec, rec, run_id, subasm, prev_active) {
                    let (wo, wd) = compute_calibrated_world_pose(pt_at(s_bot), inward_vec, true, p.pose);
                    if move_occurrence_to_pose_ex(&p.occ_ref, p.occ_path.as_deref(), wo, wd, false) {
                        moved_any = true;
                    }
                    s_bot += p.pose.actual_height.unwrap_or(spec.sw_t);
                    tally_source(p.source, &mut builtin_count, &mut family_count, &mut reused_count);
                    aux_parts.push(p);
                } else {
                    s_bot += spec.sw_t;
                }
            }

            if rec.nut_type != "none" && nut_height(&rec.nut_type, spec) > 0.1 {
                let nut_disp = format!("IFX_NUT_{}_{}", rec.nut_type.to_uppercase(), spec.name);
                let nut_part = if matches!(rec.nut_type.as_str(), "flange_nut" | "cap_nut" | "double_nut") {
                    self.insert_or_copy_parametric_hardware(
                        &format!("PARA_NUT_{}_{}_{}", rec.nut_type, spec.name, rec.finish),
                        &format!("{nut_disp}_R{run_id}"),
                        spec,
                        &rec.nut_type,
                        rec.include_chamfer,
                        &rec.finish,
                        run_id,
                        subasm,
                        prev_active,
                    )
                } else {
                    let (nut_file, nut_role_key) = match rec.nut_type.as_str() {
                        "type3" => ("nuts/hex3_jis_b1181.sc", "nut:type3"),
                        "nyloc" => ("nuts/nyloc_din985.sc", "nut:nyloc"),
                        _ => ("nuts/hex1_jis_b1181.sc", "nut:type1"),
                    };
                    self.resolve_single_part(
                        nut_role_key,
                        "nut",
                        "",
                        nut_file,
                        spec.name,
                        &nut_disp,
                        spec,
                        None,
                        false,
                        "none",
                        true,
                        true,
                        prop_class,
                        subasm_occ_id,
                    )
                    .or_else(|| {
                        self.insert_or_copy_parametric_hardware(
                            &format!("PARA_NUT_{}_{}_{}", rec.nut_type, spec.name, rec.finish),
                            &format!("{nut_disp}_R{run_id}"),
                            spec,
                            &rec.nut_type,
                            rec.include_chamfer,
                            &rec.finish,
                            run_id,
                            subasm,
                            prev_active,
                        )
                    })
                };
                if let Some(p) = nut_part {
                    let (wo, wd) = compute_calibrated_world_pose(pt_at(s_bot), inward_vec, true, p.pose);
                    if move_occurrence_to_pose_ex(&p.occ_ref, p.occ_path.as_deref(), wo, wd, false) {
                        moved_any = true;
                    }
                    tally_source(p.source, &mut builtin_count, &mut family_count, &mut reused_count);
                    aux_parts.push(p);
                }
            }
        }

        Some(HybridSetOutcome {
            bolt_part,
            aux_parts,
            bolt_seat_offset: s_bolt_origin,
            moved_any,
            builtin_count,
            family_count,
            reused_count,
        })
    }
}

pub(crate) fn build_linked_aux_list(aux_parts: &[HybridPlacedPart]) -> Vec<LinkedAuxOcc> {
    aux_parts
        .iter()
        .map(|ap| LinkedAuxOcc {
            comp_id: Some(ap.comp_id.clone()),
            occ_ref: ap.occ_ref.clone(),
            occ_path: ap.occ_path.clone(),
        })
        .collect()
}

fn collect_builtin_families_recursive(v: &Value, depth: usize, out: &mut Vec<BuiltinFamilyEntry>) {
    if depth > 6 {
        return;
    }
    if let Some(obj) = v.as_object() {
        let id_opt = obj
            .get("family")
            .or_else(|| obj.get("id"))
            .or_else(|| obj.get("key"))
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty());
        let has_sizes = obj.get("sizes").and_then(|x| x.as_array()).is_some();
        let has_std_meta = obj.get("standard").is_some()
            || obj.get("category").is_some()
            || obj.get("title").is_some()
            || obj.get("label").is_some()
            || obj.get("name").is_some();

        if let Some(fid) = id_opt {
            if has_sizes || (has_std_meta && !obj.contains_key("families") && !obj.contains_key("parts")) {
                let mut text_parts: Vec<String> = vec![fid.to_ascii_lowercase()];
                for k in ["name", "title", "label", "standard", "category", "description", "kind"] {
                    if let Some(s) = obj.get(k).and_then(|x| x.as_str()) {
                        text_parts.push(s.to_ascii_lowercase());
                    }
                }
                let sizes: Vec<String> = obj
                    .get("sizes")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|it| {
                                it.as_str()
                                    .map(|s| s.to_string())
                                    .or_else(|| it.get("size").or_else(|| it.get("name")).and_then(|x| x.as_str()).map(|s| s.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let lengths: Vec<f64> = obj
                    .get("lengths")
                    .and_then(|x| x.as_array())
                    .map(|arr| arr.iter().filter_map(|it| it.as_f64()).collect())
                    .unwrap_or_default();

                if !out.iter().any(|e| e.id == fid) {
                    out.push(BuiltinFamilyEntry {
                        id: fid.to_string(),
                        search_text: text_parts.join(" "),
                        sizes,
                        lengths,
                    });
                }
            }
        }
        for (k, sub) in obj {
            if let Some(sub_obj) = sub.as_object() {
                if sub_obj.get("id").is_none()
                    && sub_obj.get("family").is_none()
                    && sub_obj.get("sizes").and_then(|x| x.as_array()).is_some()
                    && !out.iter().any(|e| e.id == *k)
                {
                    let mut text_parts: Vec<String> = vec![k.to_ascii_lowercase()];
                    for mk in ["name", "title", "label", "standard", "category", "description", "kind"] {
                        if let Some(s) = sub_obj.get(mk).and_then(|x| x.as_str()) {
                            text_parts.push(s.to_ascii_lowercase());
                        }
                    }
                    let sizes: Vec<String> = sub_obj
                        .get("sizes")
                        .and_then(|x| x.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|it| {
                                    it.as_str()
                                        .map(|s| s.to_string())
                                        .or_else(|| it.get("size").or_else(|| it.get("name")).and_then(|x| x.as_str()).map(|s| s.to_string()))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let lengths: Vec<f64> = sub_obj
                        .get("lengths")
                        .and_then(|x| x.as_array())
                        .map(|arr| arr.iter().filter_map(|it| it.as_f64()).collect())
                        .unwrap_or_default();
                    out.push(BuiltinFamilyEntry {
                        id: k.clone(),
                        search_text: text_parts.join(" "),
                        sizes,
                        lengths,
                    });
                }
                collect_builtin_families_recursive(sub, depth + 1, out);
            } else if sub.is_array() {
                collect_builtin_families_recursive(sub, depth + 1, out);
            }
        }
    } else if let Some(arr) = v.as_array() {
        for elem in arr {
            if elem.is_object() || elem.is_array() {
                collect_builtin_families_recursive(elem, depth + 1, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_mode_toggles_and_preserves_permission_denied() {
        let mut ctx = HybridLibraryContext::new(PartSourceMode::Parametric);
        assert!(ctx.builtin_disabled);
        assert!(ctx.family_disabled);

        ctx.set_mode(PartSourceMode::HybridBuiltinFirst);
        assert!(!ctx.builtin_disabled);
        assert!(!ctx.family_disabled);

        ctx.set_mode(PartSourceMode::BuiltinOnly);
        assert!(!ctx.builtin_disabled);
        assert!(ctx.family_disabled);

        // Simulate PermissionDenied on family and builtin groups
        ctx.family_perm_denied = true;
        ctx.set_mode(PartSourceMode::HybridFamilyFirst);
        assert!(!ctx.builtin_disabled);
        assert!(ctx.family_disabled, "family_perm_denied must stick across mode switches");

        ctx.builtin_perm_denied = true;
        ctx.set_mode(PartSourceMode::HybridBuiltinFirst);
        assert!(ctx.builtin_disabled, "builtin_perm_denied must stick across mode switches");
        assert!(ctx.family_disabled);
    }
}
