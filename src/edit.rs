//! IFX 컴포넌트 메타데이터 저장/캐싱, 일괄 체결 수정(IFX Edit v0.3.0) 및 다이얼로그 실시간 요약

use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::PluginError;
use serde_json::{json, Value};
use std::collections::HashMap;
use crate::specs::{
    BaseMaterial, PropertyClass, STD_LENGTHS, calc_fastener_mechanics, find_fastener,
    recommend_fastener_by_diameter, std_thread_length, thread_designation_str,
};
use crate::cutting::format_cb_preview_line;
use crate::fastener::{
    IFX_SUBASM_NAME, MasterCompRef, activate_component_by_id, activate_root_or_path,
    activate_subassembly, bolt_seat_axial_offset, build_fastener_solids, capture_positions_once,
    collect_components_recursive, comp_ref_json, compute_bolt_len, compute_bolt_len_for_record,
    copy_occurrence_in_active, create_and_activate_component, delete_single_occurrence,
    effective_top_washer_mode, extract_numeric_comp_id, extract_occurrence_id_u64,
    find_or_create_ifx_subassembly_with_comps, hide_component_history, is_numeric_comp_id,
    move_bodies_to_pose_3d, move_occurrence_to_pose_ex, query_occurrence_world_pose,
    washer_stack_thickness,
};
use crate::geom::{
    Axis, axis_sign_to_vec, build_entity_tag, dist3, extract_bbox_midpoint, extract_vec3_any, is_ortho_vec,
    parse_u64_path, parse_vec3, point_to_segment_dist_3d, vec_dot, vec_neg,
};
use crate::library::{
    HybridLibraryContext, LocalPartPose, PartSourceMode, build_linked_aux_list,
    normalize_builtin_thread_key, uncalibrate_world_pose, update_part_pose_meta_on_resize,
};
use crate::{
    EditFastenerParams, FastenerInstanceState, FastenerRecord, IfxParams, LinkedAuxOcc,
    active_component_path_from_doc, clear_tracked_features, compute_spec_key,
    fetch_document_snapshot, invalid_input, is_preview_mode, master_component_name,
    next_document_run_id_from_doc, run_cmd,
};
use crate::selection::{
    BodyEdgeInfo, BodyFaceInfo, CachedSketchData, PlacementKind, ResolvedPlacement,
    resolve_face_info, resolve_placement,
};

const IFX_META_NS: &str = "io.solidcraft.ks_jis_ifx";

fn occ_key_from_ref(occ_ref: &Value, occ_path: Option<&[u64]>) -> Option<String> {
    extract_occurrence_id_u64(occ_ref)
        .or_else(|| occ_path.and_then(|p| p.last().copied()))
        .map(|n| n.to_string())
}

/// SolidCraft v0.71.0 도면 Parts List(`assembly.bom`) 및 표제란용 표준 품번·품명·속성 생성
fn fastener_bom_metadata(rec: &FastenerRecord) -> (String, String, &'static str, &'static str, &'static str) {
    let (std_code, std_full, head_name) = match rec.head_type.as_str() {
        "socket" => ("JIS-B1176", "KS B 1003 / JIS B 1176", tr!("육각구멍붙이 볼트", "Socket Head Cap Screw")),
        "hex" => ("JIS-B1180", "KS B 1002 / JIS B 1180", tr!("육각 볼트", "Hex Head Bolt")),
        "flange" => ("JIS-B1189", "KS B 1044 / JIS B 1189", tr!("육각 플랜지 볼트", "Hex Flange Bolt")),
        "button" => ("JIS-B1174", "ISO 7380 / JIS B 1174", tr!("육각구멍붙이 버튼 볼트", "Button Head Cap Screw")),
        "low" => ("DIN-7984", "DIN 7984", tr!("저두 육각구멍붙이 볼트", "Low Head Socket Screw")),
        "ultralow" => ("ULOW-SHCS", "JIS / Ultra-Low SHCS", tr!("극저두 육각구멍붙이 볼트", "Ultra-Low Head Socket Screw")),
        "pan" => ("JIS-B1111", "KS B 1021 / JIS B 1111", tr!("냄비머리 작은나사", "Pan Head Machine Screw")),
        "truss" => ("JIS-B1111T", "KS B 1021 / JIS B 1111", tr!("트러스머리 작은나사", "Truss Head Machine Screw")),
        "csk" => ("JIS-B1111C", "KS B 1021 / JIS B 1111", tr!("접시머리 나사", "Countersunk Flat Head Screw")),
        "set_screw" => ("JIS-B1177", "KS B 1030 / JIS B 1177", tr!("육각구멍붙이 멈춤나사", "Hex Socket Set Screw")),
        "eyebolt" => ("JIS-B1168", "KS B 1033 / JIS B 1168", tr!("아이볼트", "Lifting Eye Bolt")),
        "dowel_pin" => ("JIS-B1354", "KS B 1320 / JIS B 1354", tr!("평행핀 (다웰핀)", "Dowel Pin")),
        "stud" => ("JIS-B1173", "KS B 1013 / JIS B 1173", tr!("스터드 볼트", "Double-End Stud Bolt")),
        _ => ("JIS-BOLT", "KS / JIS", tr!("표준 볼트", "Standard Bolt")),
    };
    let (mat_label, fin_label) = match rec.finish.as_str() {
        "scm435_black" => ("SCM435 (12.9)", tr!("흑색산화피막", "Black Oxide")),
        "steel_zinc" => ("SS400 / S45C", tr!("아연도금", "Zinc Plated")),
        "sus304" => ("SUS304", tr!("스테인리스(A2-70)", "Stainless A2-70")),
        "brass" => ("C3604", tr!("황동", "Brass")),
        "titanium" => ("Ti-6Al-4V", tr!("티타늄", "Titanium")),
        _ => match rec.head_type.as_str() {
            "socket" | "low" | "ultralow" | "set_screw" | "dowel_pin" => ("SCM435 (12.9)", tr!("흑색산화피막", "Black Oxide")),
            _ => ("SUS304", tr!("스테인리스(A2-70)", "Stainless A2-70")),
        },
    };
    let len_str = if (rec.bolt_len - rec.bolt_len.round()).abs() < 0.05 {
        format!("{:.0}", rec.bolt_len.round())
    } else {
        format!("{:.1}", rec.bolt_len)
    };
    let size_desig = find_fastener(&rec.size)
        .map(|sp| {
            if rec.head_type == "dowel_pin" {
                format!("Ø{:.0}", sp.d)
            } else {
                let base = thread_designation_str(sp, &rec.pitch_series);
                if rec.thread_hand == "left" {
                    format!("{base}-LH")
                } else {
                    base
                }
            }
        })
        .unwrap_or_else(|| rec.size.clone());
    let pn = format!("{std_code}-{size_desig}x{len_str}");
    let desc = tr!(
        format!("{head_name} {size_desig}×{len_str} ({mat_label})"),
        format!("{head_name} {size_desig}x{len_str} ({mat_label})")
    );
    (pn, desc, std_full, mat_label, fin_label)
}

/// SolidCraft 규격: component.metadata.set으로 IFX 상태(`values`)와
/// 도면 Parts List / 표제란 표준 속성(`part_number`, `description`, `properties`)을 동시에 기록합니다.
pub(crate) fn save_ifx_metadata(comp_ref: &str, rec: &FastenerRecord) {
    if !is_numeric_comp_id(comp_ref) {
        return;
    }
    if let Ok(state_obj) = serde_json::to_value(rec) {
        let (pn, desc, std_full, mat_label, fin_label) = fastener_bom_metadata(rec);
        let pclass = PropertyClass::resolve(&rec.property_class, &rec.finish, &rec.head_type);
        let torque_str = if rec.head_type != "dowel_pin" {
            find_fastener(&rec.size)
                .map(|sp| {
                    let tw = effective_top_washer_mode(&rec.head_type, &rec.top_washer);
                    let tw_t = washer_stack_thickness(tw, sp);
                    let m = calc_fastener_mechanics(
                        sp,
                        &rec.pitch_series,
                        pclass,
                        BaseMaterial::Steel,
                        &rec.assembly_type,
                        rec.grip_t,
                        rec.bolt_len,
                        tw_t,
                        tw,
                        &rec.head_type,
                    );
                    format!("{:.1} N·m", m.torque_nm)
                })
                .unwrap_or_else(|| "-".to_string())
        } else {
            "-".to_string()
        };
        let payload = json!({
            "component": comp_ref_json(comp_ref),
            "part_number": pn,
            "description": desc,
            "properties": {
                "standard": std_full,
                "material": mat_label,
                "finish": fin_label,
                "property_class": pclass.code(),
                "pitch_series": rec.pitch_series,
                "recommended_torque": torque_str
            },
            "values": {
                IFX_META_NS: {
                    "version": "0.5.0",
                    "state": state_obj
                }
            }
        });
        if let Err(e) = run_cmd("component.metadata.set", payload) {
            log::log(
                Level::Warn,
                &tr!(
                    format!("[IFX] component.metadata.set 경고({comp_ref}): {e:?}"),
                    format!("[IFX] component.metadata.set warning ({comp_ref}): {e:?}")
                ),
            );
        }
    }
}

pub(crate) fn load_ifx_metadata_pub(comp_ref: &str) -> Option<FastenerRecord> {
    load_ifx_metadata(comp_ref)
}

pub(crate) fn remove_instance_from_metadata_pub(
    comp_ref: &str,
    occ_ref: &Value,
    occ_path: Option<&[u64]>,
) {
    remove_instance_from_metadata(comp_ref, occ_ref, occ_path);
}

pub(crate) fn collect_component_occurrences_pub(
    comp_obj: &Value,
    subasm_occ_id: Option<u64>,
) -> Vec<(Value, Option<Vec<u64>>)> {
    collect_component_occurrences(comp_obj, subasm_occ_id)
        .into_iter()
        .map(|o| (o.occ_ref, o.occ_path))
        .collect()
}

fn load_ifx_metadata(comp_ref: &str) -> Option<FastenerRecord> {
    if !is_numeric_comp_id(comp_ref) || comp_ref.trim() == "0" {
        return None;
    }
    let res = run_cmd(
        "component.metadata",
        json!({ "component": comp_ref_json(comp_ref) }),
    )
    .ok()?;
    let meta_obj = res.get("metadata").or_else(|| res.get("values")).unwrap_or(&res);
    let ns_obj = meta_obj.get(IFX_META_NS)?;
    let state_val = ns_obj.get("state").unwrap_or(ns_obj);
    serde_json::from_value::<FastenerRecord>(state_val.clone()).ok()
}

#[allow(clippy::too_many_arguments)]
fn apply_instance_to_record(
    merged: &mut FastenerRecord,
    occ_ref: &Value,
    occ_path: Option<&[u64]>,
    rec: &FastenerRecord,
    origin: [f64; 3],
    dir_vec: [f64; 3],
    seat_offset: Option<f64>,
    part_pose: Option<LocalPartPose>,
    linked_aux_occs: Vec<LinkedAuxOcc>,
) {
    let existing_instances = std::mem::take(&mut merged.instances);
    *merged = rec.clone();
    merged.instances = existing_instances;
    merged.origin = origin;
    merged.dir_vec = Some(dir_vec);
    if part_pose.is_some() {
        merged.part_pose = part_pose;
    }
    merged.linked_aux_occs = linked_aux_occs.clone();
    if let Some(okey) = occ_key_from_ref(occ_ref, occ_path) {
        merged.instances.insert(
            okey,
            FastenerInstanceState {
                occ_path: occ_path.map(|p| p.to_vec()),
                origin,
                dir_vec,
                grip_t: rec.grip_t,
                cb_recess: rec.cb_recess,
                seat_offset,
                assembly_type: Some(rec.assembly_type.clone()),
                top_washer: Some(rec.top_washer.clone()),
                bottom_washer: Some(rec.bottom_washer.clone()),
                nut_type: Some(rec.nut_type.clone()),
                tap_depth_factor: Some(rec.tap_depth_factor),
                length_mode: Some(rec.length_mode.clone()),
                manual_length: Some(rec.manual_length),
                part_pose: part_pose.or(merged.part_pose),
                linked_aux_occs,
            },
        );
    }
}

/// 동일 컴포넌트에 여러 인스턴스를 배치할 때 `component.metadata` 읽기/쓰기를
/// 컴포넌트당 1회로 묶어 호스트 호출 수와 JSON 직렬화 비용을 대폭 절감합니다.
pub(crate) struct PendingMetaBatch {
    pending: HashMap<String, FastenerRecord>,
}

impl PendingMetaBatch {
    pub(crate) fn new() -> Self {
        Self {
            pending: HashMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_instance(
        &mut self,
        comp_ref: &str,
        occ_ref: &Value,
        occ_path: Option<&[u64]>,
        rec: &FastenerRecord,
        origin: [f64; 3],
        dir_vec: [f64; 3],
        seat_offset: Option<f64>,
        part_pose: Option<LocalPartPose>,
        linked_aux_occs: Vec<LinkedAuxOcc>,
    ) {
        if !is_numeric_comp_id(comp_ref) {
            return;
        }
        let entry = self.pending.entry(comp_ref.to_string()).or_insert_with(|| {
            load_ifx_metadata(comp_ref).unwrap_or_else(|| rec.clone())
        });
        apply_instance_to_record(
            entry,
            occ_ref,
            occ_path,
            rec,
            origin,
            dir_vec,
            seat_offset,
            part_pose,
            linked_aux_occs,
        );
    }

    pub(crate) fn flush(self) {
        for (cid, rec) in self.pending {
            save_ifx_metadata(&cid, &rec);
        }
    }
}

/// 공유 컴포넌트(내장 표준 볼트 / `.sc` 패밀리 / 공유 파라메트릭)에 새 인스턴스가 배치될 때
/// 기존 다른 홀의 `instances` 정보를 덮어쓰지 않고 병합(Upsert) 저장합니다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn upsert_ifx_instance_metadata(
    comp_ref: &str,
    occ_ref: &Value,
    occ_path: Option<&[u64]>,
    rec: &FastenerRecord,
    origin: [f64; 3],
    dir_vec: [f64; 3],
    seat_offset: Option<f64>,
    part_pose: Option<LocalPartPose>,
    linked_aux_occs: Vec<LinkedAuxOcc>,
) {
    if !is_numeric_comp_id(comp_ref) {
        return;
    }
    let mut merged = load_ifx_metadata(comp_ref).unwrap_or_else(|| rec.clone());
    apply_instance_to_record(
        &mut merged,
        occ_ref,
        occ_path,
        rec,
        origin,
        dir_vec,
        seat_offset,
        part_pose,
        linked_aux_occs,
    );
    save_ifx_metadata(comp_ref, &merged);
}

fn remove_instance_from_metadata(comp_ref: &str, occ_ref: &Value, occ_path: Option<&[u64]>) {
    let Some(okey) = occ_key_from_ref(occ_ref, occ_path) else { return };
    let Some(mut rec) = load_ifx_metadata(comp_ref) else { return };
    if rec.instances.remove(&okey).is_some() {
        save_ifx_metadata(comp_ref, &rec);
    }
}

struct IfxComponentLookupCache {
    comp_list: Option<Vec<Value>>,
    meta_cache: HashMap<String, Option<FastenerRecord>>,
}

impl IfxComponentLookupCache {
    fn new() -> Self {
        Self {
            comp_list: None,
            meta_cache: HashMap::new(),
        }
    }

    fn load_meta(&mut self, comp_ref: &str) -> Option<FastenerRecord> {
        if comp_ref.is_empty() || !is_numeric_comp_id(comp_ref) {
            return None;
        }
        if let Some(cached) = self.meta_cache.get(comp_ref) {
            return cached.clone();
        }
        let rec = load_ifx_metadata(comp_ref);
        self.meta_cache.insert(comp_ref.to_string(), rec.clone());
        rec
    }

    fn components(&mut self) -> Vec<Value> {
        if let Some(ref cached) = self.comp_list {
            return cached.clone();
        }
        let mut comps: Vec<Value> = Vec::new();
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            collect_components_recursive(&list_res, 0, &mut comps);
        }
        self.comp_list = Some(comps.clone());
        comps
    }
}

#[derive(Debug, Clone)]
struct OccurrenceInstanceInfo {
    occ_ref: Value,
    occ_path: Option<Vec<u64>>,
}

#[derive(Debug, Clone)]
struct SelectedFastenerInstance {
    comp_id: String,
    occ_ref: Option<Value>,
    occ_path: Option<Vec<u64>>,
    rec: FastenerRecord,
    live_origin: [f64; 3],
    live_inward: [f64; 3],
    seat_offset: f64,
    linked_aux_occs: Vec<LinkedAuxOcc>,
    total_instances_of_comp: usize,
}

fn push_unique_occ(
    out: &mut Vec<OccurrenceInstanceInfo>,
    occ_ref: Value,
    occ_path: Option<Vec<u64>>,
) {
    let leaf_new = extract_occurrence_id_u64(&occ_ref);
    let dup = out.iter().any(|e| {
        if let (Some(a), Some(b)) = (&e.occ_path, &occ_path) {
            a == b
        } else if let (Some(la), Some(lb)) = (extract_occurrence_id_u64(&e.occ_ref), leaf_new) {
            la == lb
        } else {
            e.occ_ref == occ_ref
        }
    });
    if !dup {
        out.push(OccurrenceInstanceInfo { occ_ref, occ_path });
    }
}

fn collect_component_occurrences(
    comp_obj: &Value,
    subasm_occ_id: Option<u64>,
) -> Vec<OccurrenceInstanceInfo> {
    let mut out: Vec<OccurrenceInstanceInfo> = Vec::new();

    for arr_key in ["occurrences", "placements"] {
        if let Some(arr) = comp_obj.get(arr_key).and_then(|v| v.as_array()) {
            for item in arr {
                let occ_ref = if item.is_object() {
                    item.get("occurrence")
                        .or_else(|| item.get("occurrence_id"))
                        .or_else(|| item.get("id"))
                        .cloned()
                        .unwrap_or_else(|| item.clone())
                } else {
                    item.clone()
                };
                let occ_path = item
                    .get("path")
                    .or_else(|| item.get("occurrence_path"))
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
                push_unique_occ(&mut out, occ_ref, occ_path);
            }
        }
    }

    if out.is_empty() {
        if let Some(occ_v) = comp_obj
            .get("occurrence")
            .or_else(|| comp_obj.get("occurrence_id"))
        {
            let occ_path = comp_obj
                .get("path")
                .or_else(|| comp_obj.get("occurrence_path"))
                .and_then(parse_u64_path)
                .or_else(|| {
                    let leaf = extract_occurrence_id_u64(occ_v)?;
                    if let Some(pid) = subasm_occ_id {
                        if pid != leaf {
                            return Some(vec![pid, leaf]);
                        }
                    }
                    Some(vec![leaf])
                });
            push_unique_occ(&mut out, occ_v.clone(), occ_path);
        }
    }

    out
}

/// 디자인 내에 이미 존재하는 IFX 마스터 볼트 정의들을 `spec_key -> MasterCompRef` 맵으로 수집합니다.
/// (파라메트릭 단일 세트 마스터만 수집 — 하이브리드 개별 볼트는 `HybridLibraryContext`가 관리)
pub(crate) fn collect_existing_ifx_masters_from_comps(
    subasm_occ_id: Option<u64>,
    existing_comps: Option<&[Value]>,
) -> HashMap<String, MasterCompRef> {
    let mut cache = IfxComponentLookupCache::new();
    let mut masters: HashMap<String, MasterCompRef> = HashMap::new();
    let owned_comps: Vec<Value>;
    let comps: &[Value] = if let Some(ec) = existing_comps {
        ec
    } else {
        owned_comps = cache.components();
        &owned_comps
    };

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
        let Some(rec) = cache.load_meta(&cid) else { continue };
        if rec.builtin_family.is_some() || rec.lib_path.is_some() {
            continue;
        }
        let occs = collect_component_occurrences(c, subasm_occ_id);
        let Some(first_occ) = occs.first() else { continue };
        let skey = rec
            .spec_key
            .clone()
            .unwrap_or_else(|| compute_spec_key(&rec));
        masters.entry(skey).or_insert_with(|| MasterCompRef {
            comp_id: cid,
            proto_occ: first_occ.occ_ref.clone(),
            proto_path: first_occ.occ_path.clone(),
        });
    }

    masters
}

/// 특정 볼트 컴포넌트(`cid`, `rec`)와 특정 인스턴스(`occ_ref`, `occ_path`)의 정확한
/// 실시간 `(origin, inward_vec)`, `grip_t`, `cb_recess`, `linked_aux_occs`를 복원합니다.
fn materialize_selected_instance(
    cid: String,
    mut rec: FastenerRecord,
    comp_obj: Option<&Value>,
    occ_ref_hint: Option<Value>,
    path_hint: Option<Vec<u64>>,
    sel_pt: Option<[f64; 3]>,
    subasm_occ_id: Option<u64>,
) -> SelectedFastenerInstance {
    let all_occs = comp_obj
        .map(|co| collect_component_occurrences(co, subasm_occ_id))
        .unwrap_or_default();
    let total_cnt = all_occs.len().max(rec.instances.len()).max(1);

    let mut chosen_occ = occ_ref_hint;
    let mut chosen_path = path_hint;

    let read_calibrated_live =
        |orf: &Value, op: Option<&[u64]>, pose_opt: Option<LocalPartPose>| -> Option<([f64; 3], [f64; 3])> {
            let (raw_o, raw_inv) = query_occurrence_world_pose(orf, op)?;
            if let Some(lp) = pose_opt {
                Some(uncalibrate_world_pose(raw_o, raw_inv, lp))
            } else {
                Some((raw_o, raw_inv))
            }
        };

    // 선택된 occurrence가 아직 없으면 클릭점과 가장 가까운 인스턴스(선분 거리 기준) 선택
    if chosen_occ.is_none() {
        if let Some(cp) = sel_pt {
            let mut best: Option<(f64, Value, Option<Vec<u64>>)> = None;
            for oi in &all_occs {
                let okey = occ_key_from_ref(&oi.occ_ref, oi.occ_path.as_deref());
                let pose_opt = okey
                    .as_deref()
                    .and_then(|k| rec.instances.get(k))
                    .map(|st| (st.origin, st.dir_vec, st.grip_t))
                    .or_else(|| {
                        let lp = okey
                            .as_deref()
                            .and_then(|k| rec.instances.get(k))
                            .and_then(|st| st.part_pose)
                            .or(rec.part_pose);
                        read_calibrated_live(&oi.occ_ref, oi.occ_path.as_deref(), lp)
                            .map(|(o, inv)| (o, inv, rec.grip_t))
                    });
                if let Some((o, inv, gt)) = pose_opt {
                    let end_pt = [
                        o[0] + (gt.max(10.0) + 12.0) * inv[0],
                        o[1] + (gt.max(10.0) + 12.0) * inv[1],
                        o[2] + (gt.max(10.0) + 12.0) * inv[2],
                    ];
                    let d = point_to_segment_dist_3d(cp, o, end_pt);
                    if best.as_ref().map(|(bd, _, _)| d < *bd).unwrap_or(true) {
                        best = Some((d, oi.occ_ref.clone(), oi.occ_path.clone()));
                    }
                }
            }
            if let Some((_, orf, op)) = best {
                chosen_occ = Some(orf);
                chosen_path = op;
            }
        }
        if chosen_occ.is_none() {
            if let Some(first) = all_occs.first() {
                chosen_occ = Some(first.occ_ref.clone());
                chosen_path = first.occ_path.clone();
            }
        }
    }

    // chosen_path 보완
    if chosen_path.is_none() {
        if let Some(ref orf) = chosen_occ {
            if let Some(leaf) = extract_occurrence_id_u64(orf) {
                if let Some(found) = all_occs
                    .iter()
                    .find(|o| extract_occurrence_id_u64(&o.occ_ref) == Some(leaf))
                {
                    chosen_path = found.occ_path.clone();
                } else if let Some(pid) = subasm_occ_id {
                    if pid != leaf {
                        chosen_path = Some(vec![pid, leaf]);
                    }
                }
            }
        }
    }

    let chosen_key = chosen_occ
        .as_ref()
        .and_then(|orf| occ_key_from_ref(orf, chosen_path.as_deref()));

    let inst_state_opt = chosen_key
        .as_deref()
        .and_then(|k| rec.instances.get(k))
        .cloned();

    let infer_seat_offset = |r: &FastenerRecord, explicit_opt: Option<f64>| -> f64 {
        if let Some(off) = explicit_opt {
            return off;
        }
        if r.lib_path.is_some() || r.builtin_family.is_some() {
            if let Some(sp) = find_fastener(&r.size) {
                let tw = effective_top_washer_mode(&r.head_type, &r.top_washer);
                return bolt_seat_axial_offset(&r.head_type, r.cb_recess, tw, sp);
            }
        }
        0.0
    };

    let unshift_seat_to_surface = |seat_pt: [f64; 3], inward: [f64; 3], seat_off: f64| -> [f64; 3] {
        [
            seat_pt[0] - seat_off * inward[0],
            seat_pt[1] - seat_off * inward[1],
            seat_pt[2] - seat_off * inward[2],
        ]
    };

    let (live_origin, live_inward, eff_seat_offset, linked_aux) = if let Some(st) = inst_state_opt {
        rec.grip_t = st.grip_t;
        rec.cb_recess = st.cb_recess;
        rec.origin = st.origin;
        rec.dir_vec = Some(st.dir_vec);
        if let Some(ref at) = st.assembly_type {
            rec.assembly_type = at.clone();
        }
        if let Some(ref tw) = st.top_washer {
            rec.top_washer = tw.clone();
        }
        if let Some(ref bw) = st.bottom_washer {
            rec.bottom_washer = bw.clone();
        }
        if let Some(ref nt) = st.nut_type {
            rec.nut_type = nt.clone();
        }
        if let Some(tf) = st.tap_depth_factor {
            rec.tap_depth_factor = tf;
        }
        if let Some(ref lm) = st.length_mode {
            rec.length_mode = lm.clone();
        }
        if let Some(ml) = st.manual_length {
            rec.manual_length = ml;
        }
        if st.part_pose.is_some() {
            rec.part_pose = st.part_pose;
        }
        let seat_off = infer_seat_offset(&rec, st.seat_offset);
        let (final_o, final_inv) = chosen_occ
            .as_ref()
            .and_then(|orf| read_calibrated_live(orf, chosen_path.as_deref(), rec.part_pose))
            .map(|(lo, linv)| {
                let surf_o = unshift_seat_to_surface(lo, linv, seat_off);
                if dist3(surf_o, st.origin) <= 2.5 && vec_dot(linv, st.dir_vec) >= 0.98 {
                    (st.origin, st.dir_vec)
                } else {
                    (surf_o, linv)
                }
            })
            .unwrap_or((st.origin, st.dir_vec));
        (final_o, final_inv, seat_off, st.linked_aux_occs)
    } else {
        let fallback_inward = rec
            .dir_vec
            .unwrap_or_else(|| axis_sign_to_vec(Axis::from_code(&rec.axis), rec.dir_sign));
        let seat_off = infer_seat_offset(&rec, None);
        let (lo, linv) = chosen_occ
            .as_ref()
            .and_then(|orf| read_calibrated_live(orf, chosen_path.as_deref(), rec.part_pose))
            .map(|(raw_o, raw_inv)| (unshift_seat_to_surface(raw_o, raw_inv, seat_off), raw_inv))
            .unwrap_or((rec.origin, fallback_inward));
        let aux = if total_cnt <= 1 || dist3(lo, rec.origin) <= 2.5 {
            rec.linked_aux_occs.clone()
        } else {
            Vec::new()
        };
        (lo, linv, seat_off, aux)
    };

    SelectedFastenerInstance {
        comp_id: cid,
        occ_ref: chosen_occ,
        occ_path: chosen_path,
        rec,
        live_origin,
        live_inward,
        seat_offset: eff_seat_offset,
        linked_aux_occs: linked_aux,
        total_instances_of_comp: total_cnt,
    }
}

/// 선택한 항목(body / face / edge / occurrence — 볼트, 평와셔, 스프링와셔, 너트 모두 지원!)이 속한
/// IFX 체결 인스턴스 및 실시간 월드 포즈를 4단계로 정밀 조회합니다.
fn resolve_selected_ifx_instance_cached(
    sel_item: &Value,
    cache: &mut IfxComponentLookupCache,
    subasm_occ_id: Option<u64>,
) -> Option<SelectedFastenerInstance> {
    let sel_path = sel_item
        .get("occurrence_path")
        .or_else(|| sel_item.get("path"))
        .and_then(parse_u64_path);
    let sel_occ = sel_item
        .get("occurrence")
        .or_else(|| sel_item.get("occurrence_id"))
        .cloned()
        .or_else(|| sel_path.as_ref().and_then(|p| p.last().map(|&id| json!(id))));
    let sel_body = sel_item
        .get("body")
        .or_else(|| sel_item.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let sel_body_leaf = sel_body.rsplit('/').next().unwrap_or(sel_body);

    // `type: "body"` 선택은 `point`가 없으므로 `inspect.measure`로 3D 중심점을 자동 확보!
    let sel_pt = sel_item.get("point").and_then(parse_vec3).or_else(|| {
        run_cmd("inspect.measure", json!({ "items": [sel_item] }))
            .ok()
            .and_then(|r| {
                extract_vec3_any(&r, &["point", "position", "vertex", "center", "center_mm"], 0)
                    .or_else(|| extract_bbox_midpoint(&r))
            })
    });

    let comps = cache.components();

    // 모든 IFX 메타데이터 보유 컴포넌트 목록 수집 (내장 표준품·.sc 패밀리·파라메트릭 모두 포함!)
    let mut ifx_entries: Vec<(String, FastenerRecord, &Value)> = Vec::new();
    for c in &comps {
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
        if let Some(rec) = cache.load_meta(&cid) {
            ifx_entries.push((cid, rec, c));
        }
    }

    if ifx_entries.is_empty() {
        return None;
    }

    // 1) 선택 객체에 component / component_id / owner가 직접 들어 있는 경우 우선 매칭
    for key in ["component", "component_id", "owner", "definition"] {
        if let Some(raw_c) = sel_item.get(key) {
            let cid_str_opt = raw_c
                .as_u64()
                .map(|n| n.to_string())
                .or_else(|| raw_c.as_str().map(|s| s.to_string()));
            if let Some(cid_str) = cid_str_opt {
                if let Some((cid, rec, cobj)) = ifx_entries.iter().find(|(id, _, co)| {
                    id == &cid_str || co.get("name").and_then(|v| v.as_str()) == Some(cid_str.as_str())
                }) {
                    return Some(materialize_selected_instance(
                        cid.clone(),
                        rec.clone(),
                        Some(cobj),
                        sel_occ,
                        sel_path,
                        sel_pt,
                        subasm_occ_id,
                    ));
                }
            }
        }
    }

    // 2) 선택된 occurrence ID / path 매칭:
    //    (2-A) 볼트 컴포넌트 자체의 occurrence 일치
    //    (2-B) 볼트와 짝지어진 와셔·너트(`instances[*].linked_aux_occs` / `rec.linked_aux_occs`) 일치!
    if let Some(ref occ_v) = sel_occ {
        if let Some(leaf_id) = extract_occurrence_id_u64(occ_v) {
            let aux_matches = |aux_list: &[LinkedAuxOcc]| -> bool {
                aux_list.iter().any(|a| {
                    extract_occurrence_id_u64(&a.occ_ref) == Some(leaf_id)
                        || (sel_path.is_some() && a.occ_path == sel_path)
                })
            };

            // (2-A) 볼트 직접 클릭
            for (cid, rec, cobj) in &ifx_entries {
                let occs = collect_component_occurrences(cobj, subasm_occ_id);
                if occs.iter().any(|o| {
                    extract_occurrence_id_u64(&o.occ_ref) == Some(leaf_id)
                        || (sel_path.is_some() && o.occ_path == sel_path)
                }) {
                    return Some(materialize_selected_instance(
                        cid.clone(),
                        rec.clone(),
                        Some(cobj),
                        sel_occ,
                        sel_path,
                        sel_pt,
                        subasm_occ_id,
                    ));
                }
            }

            // (2-B) 와셔·너트 클릭 -> 해당 와셔·너트를 소유한 정확한 볼트 인스턴스 역추적!
            for (cid, rec, cobj) in &ifx_entries {
                for (bolt_okey, inst_st) in &rec.instances {
                    if aux_matches(&inst_st.linked_aux_occs) {
                        let bolt_occ = bolt_okey
                            .parse::<u64>()
                            .map(|n| json!(n))
                            .unwrap_or_else(|_| json!(bolt_okey));
                        return Some(materialize_selected_instance(
                            cid.clone(),
                            rec.clone(),
                            Some(cobj),
                            Some(bolt_occ),
                            inst_st.occ_path.clone(),
                            sel_pt,
                            subasm_occ_id,
                        ));
                    }
                }
                if aux_matches(&rec.linked_aux_occs) {
                    return Some(materialize_selected_instance(
                        cid.clone(),
                        rec.clone(),
                        Some(cobj),
                        None,
                        None,
                        sel_pt,
                        subasm_occ_id,
                    ));
                }
            }
        }
    }

    // 3) 소유 바디 이름(전체 경로 및 `/` 뒤 바디명) 또는 컴포넌트 이름 매칭
    if !sel_body.is_empty() {
        for (cid, rec, cobj) in &ifx_entries {
            let cname = cobj.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let body_match = cobj
                .get("bodies")
                .and_then(|b| b.as_array())
                .map(|bs| {
                    bs.iter().any(|x| {
                        let s = x.as_str().or_else(|| x.get("name").and_then(|n| n.as_str()));
                        s == Some(sel_body) || s == Some(sel_body_leaf)
                    })
                })
                .unwrap_or(false)
                || (!cname.is_empty()
                    && (sel_body.contains(cname) || sel_body_leaf.starts_with(cname)))
                || (!rec.entity_tag.is_empty() && sel_body.contains(&rec.entity_tag));
            if body_match {
                return Some(materialize_selected_instance(
                    cid.clone(),
                    rec.clone(),
                    Some(cobj),
                    sel_occ,
                    sel_path,
                    sel_pt,
                    subasm_occ_id,
                ));
            }
        }
    }

    // 4) 3D 클릭점/바디 중심 근접 매칭 (볼트 머리~너트 끝 전체 축 선분 거리 비교 —
    //    와셔·너트나 이전 버전(v0.14.1~v0.14.6) 내장 표준품 클릭 시에도 정확히 매칭!)
    if let Some(cp) = sel_pt {
        let mut best_inst: Option<(f64, SelectedFastenerInstance)> = None;
        for (cid, rec, cobj) in &ifx_entries {
            let occs = collect_component_occurrences(cobj, subasm_occ_id);
            if occs.is_empty() {
                let inst = materialize_selected_instance(
                    cid.clone(),
                    rec.clone(),
                    Some(cobj),
                    None,
                    None,
                    Some(cp),
                    subasm_occ_id,
                );
                let end_pt = [
                    inst.live_origin[0] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[0],
                    inst.live_origin[1] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[1],
                    inst.live_origin[2] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[2],
                ];
                let head_pt = [
                    inst.live_origin[0] - 12.0 * inst.live_inward[0],
                    inst.live_origin[1] - 12.0 * inst.live_inward[1],
                    inst.live_origin[2] - 12.0 * inst.live_inward[2],
                ];
                let d = point_to_segment_dist_3d(cp, head_pt, end_pt);
                if d < 35.0 && best_inst.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                    best_inst = Some((d, inst));
                }
            } else {
                for oi in &occs {
                    let inst = materialize_selected_instance(
                        cid.clone(),
                        rec.clone(),
                        Some(cobj),
                        Some(oi.occ_ref.clone()),
                        oi.occ_path.clone(),
                        Some(cp),
                        subasm_occ_id,
                    );
                    let end_pt = [
                        inst.live_origin[0] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[0],
                        inst.live_origin[1] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[1],
                        inst.live_origin[2] + (inst.rec.grip_t.max(10.0) + 15.0) * inst.live_inward[2],
                    ];
                    let head_pt = [
                        inst.live_origin[0] - 12.0 * inst.live_inward[0],
                        inst.live_origin[1] - 12.0 * inst.live_inward[1],
                        inst.live_origin[2] - 12.0 * inst.live_inward[2],
                    ];
                    let d = point_to_segment_dist_3d(cp, head_pt, end_pt);
                    if d < 35.0 && best_inst.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                        best_inst = Some((d, inst));
                    }
                }
            }
        }
        if let Some((_, inst)) = best_inst {
            return Some(inst);
        }
    }

    None
}

fn apply_edit_params_to_record(base: &FastenerRecord, ep: &EditFastenerParams) -> FastenerRecord {
    let mut r = base.clone();
    r.instances.clear();
    r.linked_aux_occs.clear();
    r.lib_path = None;
    r.lib_config = None;
    r.builtin_family = None;
    r.part_pose = None;

    if ep.assembly_type != "keep" { r.assembly_type = ep.assembly_type.clone(); }
    if ep.head_type != "keep" { r.head_type = ep.head_type.clone(); }
    if ep.drive_type != "keep" { r.drive_type = ep.drive_type.clone(); }
    if ep.eye_ring_rot != "keep" { r.eye_ring_rot = ep.eye_ring_rot.clone(); }
    if ep.size != "keep" { r.size = ep.size.clone(); }
    if ep.grip_thickness_override > 0.2 { r.grip_t = ep.grip_thickness_override; }
    if ep.length_mode != "keep" { r.length_mode = ep.length_mode.clone(); }
    if r.length_mode == "manual" && ep.length_mode == "manual" {
        r.manual_length = ep.manual_length;
    }
    if ep.top_washer != "keep" { r.top_washer = ep.top_washer.clone(); }
    if ep.bottom_washer != "keep" { r.bottom_washer = ep.bottom_washer.clone(); }
    if ep.nut_type != "keep" { r.nut_type = ep.nut_type.clone(); }
    if ep.tap_depth_factor_override >= 0.5 {
        r.tap_depth_factor = ep.tap_depth_factor_override.clamp(1.0, 3.0);
    }
    if ep.thread_mode != "keep" { r.thread_mode = ep.thread_mode.clone(); }
    if ep.pitch_series != "keep" { r.pitch_series = ep.pitch_series.clone(); }
    if ep.property_class != "keep" { r.property_class = ep.property_class.clone(); }
    if ep.finish != "keep" { r.finish = ep.finish.clone(); }
    if ep.flip_direction == "flip" {
        let cur_inward = r
            .dir_vec
            .unwrap_or_else(|| axis_sign_to_vec(Axis::from_code(&r.axis), r.dir_sign));
        let shift_t = if base.grip_t > 0.5 { base.grip_t } else { r.grip_t };
        if base.assembly_type == "through" && shift_t > 0.5 {
            r.origin = [
                r.origin[0] + shift_t * cur_inward[0],
                r.origin[1] + shift_t * cur_inward[1],
                r.origin[2] + shift_t * cur_inward[2],
            ];
        }
        r.cb_recess = 0.0;
        r.dir_sign = -r.dir_sign;
        r.dir_vec = Some(vec_neg(cur_inward));
    }
    if ep.include_chamfer == "yes" { r.include_chamfer = true; }
    else if ep.include_chamfer == "no" { r.include_chamfer = false; }
    if ep.merge_set_body == "yes" { r.merge_set_body = true; }
    else if ep.merge_set_body == "no" { r.merge_set_body = false; }

    r.bolt_len = compute_bolt_len_for_record(&r);
    r
}

/// 다이얼로그 실시간 미리보기 전용 경량 요약기:
/// 다중 홀(10~50개 이상) 선택 시 모든 항목에 `inspect.measure`를 반복 호출하지 않고,
/// 첫 번째 유효 대표 항목 1개만 상세 해석한 뒤 전체 개수·개별반전 수는 원본 JSON 키/좌표로 즉시 집계합니다.
fn summarize_preview_placements(
    hole_edges: &[Value],
    flip_hole_edges: &[Value],
    face_pick_mode: &str,
    face_cache: &mut HashMap<String, Vec<BodyFaceInfo>>,
    edge_cache: &mut HashMap<String, Vec<BodyEdgeInfo>>,
    sketch_cache: &mut HashMap<String, CachedSketchData>,
) -> (Option<ResolvedPlacement>, usize, usize) {
    struct RawSlot {
        tag: Option<String>,
        pt: Option<[f64; 3]>,
        flipped: bool,
    }

    let mut entries: Vec<RawSlot> = Vec::with_capacity(hole_edges.len() + flip_hole_edges.len());
    for (idx, raw) in hole_edges.iter().enumerate() {
        let tag_s = build_entity_tag(raw, idx);
        let tag = if tag_s.starts_with('P') { None } else { Some(tag_s) };
        let pt = raw
            .get("point")
            .or_else(|| raw.get("position"))
            .and_then(parse_vec3);
        entries.push(RawSlot {
            tag,
            pt,
            flipped: false,
        });
    }

    for (f_idx, raw_flip) in flip_hole_edges.iter().enumerate() {
        let tag_s = build_entity_tag(raw_flip, hole_edges.len() + f_idx);
        let tag = if tag_s.starts_with('P') { None } else { Some(tag_s) };
        let pt = raw_flip
            .get("point")
            .or_else(|| raw_flip.get("position"))
            .and_then(parse_vec3);
        let mut matched = false;
        for existing in entries.iter_mut() {
            let same_tag = tag.is_some() && existing.tag == tag;
            let same_pt = match (existing.pt, pt) {
                (Some(a), Some(b)) => dist3(a, b) < 0.5,
                _ => false,
            };
            if same_tag || same_pt {
                existing.flipped = true;
                matched = true;
                break;
            }
        }
        if !matched {
            entries.push(RawSlot {
                tag,
                pt,
                flipped: true,
            });
        }
    }

    // 대표 항목 1개만 상세 해석 (호스트 호출 최소화)
    let mut first_pl: Option<ResolvedPlacement> = None;
    for (idx, raw) in hole_edges.iter().enumerate() {
        if let Some(rp) = resolve_placement(raw, idx, face_pick_mode, face_cache, edge_cache, sketch_cache) {
            first_pl = Some(rp);
            break;
        }
    }
    if first_pl.is_none() {
        for (f_idx, raw_flip) in flip_hole_edges.iter().enumerate() {
            if let Some(mut frp) = resolve_placement(
                raw_flip,
                hole_edges.len() + f_idx,
                face_pick_mode,
                face_cache,
                edge_cache,
                sketch_cache,
            ) {
                frp.indiv_flip = true;
                first_pl = Some(frp);
                break;
            }
        }
    }

    if first_pl.is_none() {
        return (None, 0, 0);
    }

    let total_cnt = entries.len().max(1);
    let flipped_cnt = entries.iter().filter(|e| e.flipped).count();
    (first_pl, total_cnt, flipped_cnt)
}

pub(crate) fn compute_make_dialog_fields(values_json: &str) -> (String, String) {
    let default_cb_msg = tr!("홀을 선택하면 표준 카운터보어 지름·깊이가 표시됩니다", "Select a hole to preview standard counterbore diameter & depth").to_string();
    let p: IfxParams = match serde_json::from_str(values_json) {
        Ok(v) => v,
        Err(_) => {
            return (
                tr!("원·스케치 점, 면 중심 또는 모서리를 선택해 주세요", "Select a sketch circle/point, face center, or edge").to_string(),
                default_cb_msg,
            )
        }
    };

    let mut face_cache: HashMap<String, Vec<BodyFaceInfo>> = HashMap::new();
    let mut edge_cache: HashMap<String, Vec<BodyEdgeInfo>> = HashMap::new();
    let mut sketch_cache: HashMap<String, CachedSketchData> = HashMap::new();
    let top_info = p.top_face.first().map(|f| resolve_face_info(f, &mut face_cache));
    let bot_info = p.bottom_face.first().map(|f| resolve_face_info(f, &mut face_cache));
    let top_pt = top_info.as_ref().and_then(|f| f.point);
    let bot_pt = bot_info.as_ref().and_then(|f| f.point);
    let face_plane_axis = top_info
        .as_ref()
        .and_then(|f| f.flat_axis)
        .or_else(|| bot_info.as_ref().and_then(|f| f.flat_axis));

    let (first_pl_opt, total_cnt, flipped_cnt) = summarize_preview_placements(
        &p.hole_edges,
        &p.flip_hole_edges,
        &p.face_pick_mode,
        &mut face_cache,
        &mut edge_cache,
        &mut sketch_cache,
    );

    let top_w_mode = effective_top_washer_mode(&p.head_type, &p.top_washer);

    // 홀 미선택 상태에서도 호칭 지름을 수동 지정한 경우 카운터보어 지름·깊이를 즉시 안내
    if total_cnt == 0 && top_pt.is_none() {
        let cb_msg = if !p.size.eq_ignore_ascii_case("auto") {
            if let Some(ms) = find_fastener(&p.size) {
                let (_, _, txt) = format_cb_preview_line(
                    ms,
                    &p.head_type,
                    top_w_mode,
                    p.cb_dia_extra,
                    p.cb_depth_extra,
                    false,
                    p.grip_thickness,
                );
                txt
            } else {
                default_cb_msg
            }
        } else {
            default_cb_msg
        };
        return (tr!("원·스케치 점, 면 중심 또는 모서리를 선택해 주세요", "Select a sketch circle/point, face center, or edge").to_string(), cb_msg);
    }

    let first_pl = first_pl_opt.as_ref();
    let (spec, is_auto) = if p.size.eq_ignore_ascii_case("auto") {
        if let Some(dia) = first_pl.and_then(|pl| pl.detected_diameter) {
            (recommend_fastener_by_diameter(dia, &p.assembly_type), true)
        } else {
            (find_fastener("M8").unwrap(), true)
        }
    } else {
        (find_fastener(&p.size).unwrap_or_else(|| find_fastener("M8").unwrap()), false)
    };

    // 체결 두께 및 축 계산
    let axis = first_pl
        .and_then(|pl| match pl.kind {
            PlacementKind::CylinderFace
            | PlacementKind::Counterbore
            | PlacementKind::PlanarCenter
            | PlacementKind::PlanarPoint
            | PlacementKind::EdgeAxis => pl.flat_axis.or(face_plane_axis),
            PlacementKind::Circle | PlacementKind::SketchPoint | PlacementKind::VertexPoint => {
                face_plane_axis.or(pl.flat_axis)
            }
        })
        .unwrap_or(Axis::Z);
    let ax_i = axis.idx();

    let mut grip_t = p.grip_thickness;
    if let (Some(pt), Some(pb)) = (top_pt, bot_pt) {
        let ref_n = top_info
            .as_ref()
            .and_then(|f| f.inward_vec)
            .or_else(|| first_pl.and_then(|pl| pl.detected_vec))
            .or_else(|| bot_info.as_ref().and_then(|f| f.inward_vec));
        let d = if let Some(n) = ref_n {
            let dv = [pb[0] - pt[0], pb[1] - pt[1], pb[2] - pt[2]];
            vec_dot(dv, n).abs()
        } else {
            (pb[ax_i] - pt[ax_i]).abs()
        };
        if d > 0.2 {
            grip_t = d;
        }
    } else if let Some(d3) = first_pl.and_then(|pl| pl.detected_depth).filter(|d| *d > 0.5) {
        grip_t = d3;
    } else if let Some((lo, hi)) = first_pl.and_then(|pl| pl.cyl_span) {
        grip_t = (hi - lo).abs().max(1.0);
    }

    let is_eyebolt = p.head_type == "eyebolt";

    let (cb_d, cb_h, cb_preview_text) = format_cb_preview_line(
        spec,
        &p.head_type,
        top_w_mode,
        p.cb_dia_extra,
        p.cb_depth_extra,
        bot_pt.is_some(),
        grip_t,
    );
    let cb_active = (p.head_type == "socket" || p.head_type == "low")
        && p.cut_holes
        && p.cut_counterbore;
    let cb_recess_preview = if cb_active { cb_h } else { 0.0 };

    let bolt_len = compute_bolt_len(
        spec,
        &p.assembly_type,
        &p.head_type,
        &p.length_mode,
        p.manual_length,
        grip_t,
        cb_recess_preview,
        &p.top_washer,
        &p.bottom_washer,
        &p.nut_type,
        p.tap_depth_factor,
    );

    let prefix = if is_auto {
        tr!("추천", "Auto")
    } else {
        tr!("지정", "Fixed")
    };
    let dia_part = if let Some(pl) = first_pl {
        if let Some(d) = pl.detected_diameter {
            if pl.kind == PlacementKind::Counterbore {
                format!("{} Ø{d:.2}mm · ", pl.kind.label())
            } else {
                format!("Ø{d:.2}mm · ")
            }
        } else if matches!(
            pl.kind,
            PlacementKind::PlanarCenter
                | PlacementKind::PlanarPoint
                | PlacementKind::VertexPoint
                | PlacementKind::SketchPoint
        ) {
            format!(
                "{}({:.1},{:.1},{:.1}) · ",
                pl.kind.label(),
                pl.origin[0],
                pl.origin[1],
                pl.origin[2]
            )
        } else {
            format!("{} · ", pl.kind.label())
        }
    } else if top_pt.is_some() {
        let lbl = if p.face_pick_mode == "click" {
            PlacementKind::PlanarPoint.label()
        } else {
            PlacementKind::PlanarCenter.label()
        };
        let fp = top_info.as_ref().and_then(|f| f.bbox_mid).or(top_pt).unwrap_or([0.0, 0.0, 0.0]);
        format!("{lbl}({:.1},{:.1},{:.1}) · ", fp[0], fp[1], fp[2])
    } else {
        String::new()
    };
    let cnt_part = if total_cnt > 1 {
        if flipped_cnt > 0 {
            tr!(
                format!(" · 총 {}개/개별반전 {}개", total_cnt, flipped_cnt),
                format!(" · {} pcs ({} flipped)", total_cnt, flipped_cnt)
            )
        } else {
            tr!(
                format!(" · 총 {}개", total_cnt),
                format!(" · {} pcs", total_cnt)
            )
        }
    } else if flipped_cnt > 0 {
        tr!(" · 개별반전", " · Flipped").to_string()
    } else {
        String::new()
    };

    let len_str = if (bolt_len - bolt_len.round()).abs() > 0.05 {
        format!("{bolt_len:.1}")
    } else {
        format!("{bolt_len:.0}")
    };
    let std_tag = if is_eyebolt && p.length_mode != "manual" {
        tr!(" · KS B 1033 표준길이", " · KS B 1033 Std Len")
    } else {
        ""
    };
    let cb_tag = if cb_active {
        format!(" · CB Ø{cb_d:.1}×{cb_h:.1}")
    } else {
        String::new()
    };
    let pat_tag = match p.pattern_mode.as_str() {
        "pcd" => format!(
            " · PCD Ø{:.0}×{}",
            p.pattern_pcd_mm,
            p.pattern_count.clamp(2, 64)
        ),
        "grid" => format!(
            " · {}×{}",
            p.pattern_cols.clamp(1, 20),
            p.pattern_rows.clamp(1, 20)
        ),
        _ => String::new(),
    };
    let size_label = if p.head_type == "dowel_pin" {
        format!("Ø{:.0}", spec.d)
    } else {
        let base = thread_designation_str(spec, &p.pitch_series);
        if p.thread_hand == "left" {
            format!("{base}-LH")
        } else {
            base
        }
    };
    let mech_tag = if p.head_type != "dowel_pin" {
        let pclass = PropertyClass::resolve(&p.property_class, &p.finish, &p.head_type);
        let bmat = BaseMaterial::from_str(&p.base_material);
        let tw_t = washer_stack_thickness(top_w_mode, spec);
        let m = calc_fastener_mechanics(
            spec,
            &p.pitch_series,
            pclass,
            bmat,
            &p.assembly_type,
            grip_t,
            bolt_len,
            tw_t,
            top_w_mode,
            &p.head_type,
        );
        let warns = m.warning_messages();
        let warn_s = if let Some(first_w) = warns.first() {
            format!(" · ⚠ {first_w}")
        } else {
            String::new()
        };
        format!(
            " · {} T={:.1}N·m / F={:.1}kN{}",
            pclass.code(),
            m.torque_nm,
            m.preload_kn,
            warn_s
        )
    } else {
        tr!(" · H7 리머핀(JIS B 1354)", " · H7 Dowel Pin (JIS B 1354)").to_string()
    };
    let summary = tr!(
        format!(
            "{prefix}: {size_label}x{len_str} ({dia_part}두께 {:.1}mm{std_tag}{cb_tag}{pat_tag}{cnt_part}){mech_tag}",
            grip_t
        ),
        format!(
            "{prefix}: {size_label}x{len_str} ({dia_part}t={:.1}mm{std_tag}{cb_tag}{pat_tag}{cnt_part}){mech_tag}",
            grip_t
        )
    );
    (summary, cb_preview_text)
}

fn has_any_edit(ep: &EditFastenerParams) -> bool {
    ep.flip_direction == "flip"
        || ep.assembly_type != "keep"
        || ep.head_type != "keep"
        || ep.drive_type != "keep"
        || ep.eye_ring_rot != "keep"
        || ep.size != "keep"
        || ep.grip_thickness_override > 0.2
        || ep.length_mode != "keep"
        || ep.top_washer != "keep"
        || ep.bottom_washer != "keep"
        || ep.nut_type != "keep"
        || ep.tap_depth_factor_override >= 0.5
        || ep.thread_mode != "keep"
        || ep.pitch_series != "keep"
        || ep.property_class != "keep"
        || ep.finish != "keep"
        || ep.include_chamfer != "keep"
        || ep.merge_set_body != "keep"
}

fn is_flip_only_edit(ep: &EditFastenerParams) -> bool {
    ep.flip_direction == "flip"
        && ep.assembly_type == "keep"
        && ep.head_type == "keep"
        && ep.drive_type == "keep"
        && ep.eye_ring_rot == "keep"
        && ep.size == "keep"
        && ep.grip_thickness_override <= 0.2
        && ep.length_mode == "keep"
        && ep.top_washer == "keep"
        && ep.bottom_washer == "keep"
        && ep.nut_type == "keep"
        && ep.tap_depth_factor_override < 0.5
        && ep.thread_mode == "keep"
        && ep.pitch_series == "keep"
        && ep.property_class == "keep"
        && ep.finish == "keep"
        && ep.include_chamfer == "keep"
        && ep.merge_set_body == "keep"
}

fn is_bolt_only_len_or_thread_edit(ep: &EditFastenerParams) -> bool {
    ep.assembly_type == "keep"
        && ep.head_type == "keep"
        && ep.drive_type == "keep"
        && ep.eye_ring_rot == "keep"
        && ep.size == "keep"
        && ep.grip_thickness_override <= 0.2
        && ep.top_washer == "keep"
        && ep.bottom_washer == "keep"
        && ep.nut_type == "keep"
        && ep.flip_direction != "flip"
        && ep.pitch_series == "keep"
        && ep.property_class == "keep"
        && ep.finish == "keep"
        && ep.include_chamfer == "keep"
        && ep.merge_set_body == "keep"
}

fn find_subasm_occ_id_in_cache(cache: &mut IfxComponentLookupCache) -> Option<u64> {
    let comps = cache.components();
    for c in &comps {
        if c.get("name").and_then(|v| v.as_str()) == Some(IFX_SUBASM_NAME) {
            return c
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
        }
    }
    None
}

fn resolve_unique_selected_ifx_instances(
    selection: &[Value],
    expand_same_spec: bool,
) -> Vec<SelectedFastenerInstance> {
    let mut cache = IfxComponentLookupCache::new();
    let subasm_occ_id = find_subasm_occ_id_in_cache(&mut cache);
    let mut results: Vec<SelectedFastenerInstance> = Vec::new();

    let same_instance = |a: &SelectedFastenerInstance, b: &SelectedFastenerInstance| -> bool {
        if a.comp_id != b.comp_id {
            return false;
        }
        match (&a.occ_path, &b.occ_path) {
            (Some(pa), Some(pb)) => pa == pb,
            _ => match (
                a.occ_ref.as_ref().and_then(extract_occurrence_id_u64),
                b.occ_ref.as_ref().and_then(extract_occurrence_id_u64),
            ) {
                (Some(oa), Some(ob)) => oa == ob,
                _ => dist3(a.live_origin, b.live_origin) < 0.5,
            },
        }
    };

    for sel_item in selection {
        if let Some(inst) = resolve_selected_ifx_instance_cached(sel_item, &mut cache, subasm_occ_id) {
            if !results.iter().any(|e| same_instance(e, &inst)) {
                results.push(inst);
            }
        }
    }

    if expand_same_spec && !results.is_empty() {
        let target_cids: Vec<(String, FastenerRecord)> = {
            let mut v: Vec<(String, FastenerRecord)> = Vec::new();
            for r in &results {
                if !v.iter().any(|(c, _)| c == &r.comp_id) {
                    v.push((r.comp_id.clone(), r.rec.clone()));
                }
            }
            v
        };
        let comps = cache.components();
        for (cid, rec) in target_cids {
            let comp_obj = comps
                .iter()
                .find(|c| extract_numeric_comp_id(c).as_deref() == Some(cid.as_str()));
            if let Some(co) = comp_obj {
                let all_occs = collect_component_occurrences(co, subasm_occ_id);
                for oi in all_occs {
                    let cand = materialize_selected_instance(
                        cid.clone(),
                        rec.clone(),
                        Some(co),
                        Some(oi.occ_ref),
                        oi.occ_path,
                        None,
                        subasm_occ_id,
                    );
                    if !results.iter().any(|e| same_instance(e, &cand)) {
                        results.push(cand);
                    }
                }
            }
        }
    }

    results
}

pub(crate) fn compute_edit_summary(values_json: &str) -> String {
    let ep: EditFastenerParams = match serde_json::from_str(values_json) {
        Ok(v) => v,
        Err(_) => {
            return tr!(
                "수정할 IFX 볼트·와셔·너트를 클릭해 주세요",
                "Click IFX bolt, washer, or nut components to edit"
            )
            .to_string()
        }
    };
    if ep.selection.is_empty() {
        return tr!(
            "수정할 IFX 볼트·와셔·너트를 1개 이상 클릭해 주세요",
            "Select at least one IFX bolt, washer, or nut to edit"
        )
        .to_string();
    }
    let expand_all = ep.edit_scope == "same_spec";
    let targets = resolve_unique_selected_ifx_instances(&ep.selection, expand_all);
    if targets.is_empty() {
        return tr!(
            "⚠ IFX로 생성된 볼트·와셔·너트를 선택해 주세요",
            "Warning: Select bolts, washers, or nuts created by IFX"
        )
        .to_string();
    }

    let scope_tag = if expand_all {
        tr!(" [동일규격 전체]", " [All Same Spec]")
    } else {
        ""
    };
    let fast_flip_tag = if !has_any_edit(&ep) {
        tr!(" · 변경할 항목을 선택하세요", " · Pick a field to edit")
    } else if is_flip_only_edit(&ep) {
        tr!(" · 180° 방향 반전", " · 180 deg Flip")
    } else if ep.flip_direction == "flip" {
        tr!(" [방향 반전]", " [Flipped]")
    } else {
        ""
    };

    if targets.len() == 1 {
        let cur = &targets[0].rec;
        let next = apply_edit_params_to_record(cur, &ep);
        tr!(
            format!(
                "현재: {} {}x{:.0} (t={:.1}mm) → 변경: {} {}x{:.0} (t={:.1}mm){}{}",
                cur.head_type.to_uppercase(), cur.size, cur.bolt_len, cur.grip_t,
                next.head_type.to_uppercase(), next.size, next.bolt_len, next.grip_t,
                scope_tag, fast_flip_tag
            ),
            format!(
                "Current: {} {}x{:.0} (t={:.1}mm) -> New: {} {}x{:.0} (t={:.1}mm){}{}",
                cur.head_type.to_uppercase(), cur.size, cur.bolt_len, cur.grip_t,
                next.head_type.to_uppercase(), next.size, next.bolt_len, next.grip_t,
                scope_tag, fast_flip_tag
            )
        )
    } else {
        let first_cur = &targets[0].rec;
        let first_next = apply_edit_params_to_record(first_cur, &ep);
        tr!(
            format!(
                "총 {}개 인스턴스 수정{}{} (예: {} {}x{:.0} → {} {}x{:.0})",
                targets.len(), scope_tag, fast_flip_tag,
                first_cur.head_type.to_uppercase(), first_cur.size, first_cur.bolt_len,
                first_next.head_type.to_uppercase(), first_next.size, first_next.bolt_len
            ),
            format!(
                "Edit {} fastener instances{}{} (e.g., {} {}x{:.0} -> {} {}x{:.0})",
                targets.len(), scope_tag, fast_flip_tag,
                first_cur.head_type.to_uppercase(), first_cur.size, first_cur.bolt_len,
                first_next.head_type.to_uppercase(), first_next.size, first_next.bolt_len
            )
        )
    }
}

pub(crate) fn run_edit_fastener(params_json: &str) -> Result<String, PluginError> {
    clear_tracked_features();
    let doc_snap = fetch_document_snapshot();
    let run_id = next_document_run_id_from_doc(doc_snap.as_ref());

    let ep: EditFastenerParams = serde_json::from_str(params_json).map_err(|e| {
        invalid_input(
            "params",
            tr!(
                format!("수정 파라미터 파싱 오류: {e}"),
                format!("Failed to parse edit parameters: {e}")
            ),
        )
    })?;

    if ep.selection.is_empty() {
        return Ok(json!({
            "status": "waiting_for_selection",
            "message": tr!(
                "수정할 IFX 체결 부품(볼트·와셔·너트)을 1개 이상 선택해 주세요.",
                "Select at least one IFX fastener part (bolt, washer, or nut) to edit."
            )
        })
        .to_string());
    }

    let expand_all = ep.edit_scope == "same_spec";
    let targets = resolve_unique_selected_ifx_instances(&ep.selection, expand_all);
    if targets.is_empty() {
        return Err(invalid_input(
            "selection",
            tr!(
                "선택한 부품에서 IFX 메타데이터를 찾을 수 없습니다. IFX로 생성된 볼트·와셔·너트를 선택해 주세요.",
                "No IFX metadata found on the selected part. Please select bolts, washers, or nuts created by IFX."
            ),
        ));
    }

    // 아무 변경 옵션도 지정하지 않은 초기 상태(미리보기 포함)에서는 기존 체결을 건드리지 않고 안전 반환!
    if !has_any_edit(&ep) {
        return Ok(json!({
            "status": "no_changes",
            "count": targets.len(),
            "message": tr!(
                "변경할 규격·길이·와셔·너트·방향 옵션을 선택해 주세요.",
                "Choose a spec, length, washer, nut, or flip option to apply."
            )
        })
        .to_string());
    }

    let prev_active = active_component_path_from_doc(doc_snap.as_ref());
    let mut edited_items: Vec<Value> = Vec::new();

    // =========================================================================
    // 고속 경로 (1): 단일 컴포넌트 파라메트릭 볼트(분리 와셔/너트 없음)의 방향 반전(Flip)만 요청된 경우
    // -> 모델 재생성 없이 occurrence.move 180° 즉시 회전!
    // =========================================================================
    let all_single_comp_flippable = is_flip_only_edit(&ep)
        && targets.iter().all(|t| {
            t.occ_ref.is_some()
                && t.rec.cb_recess <= 0.1
                && t.linked_aux_occs.is_empty()
                && t.rec.builtin_family.is_none()
                && t.rec.lib_path.is_none()
        });

    if all_single_comp_flippable {
        let mut flipped_any = false;
        for (idx, inst) in targets.iter().enumerate() {
            let flipped_inward = vec_neg(inst.live_inward);
            let flipped_origin = if inst.rec.assembly_type == "through" && inst.rec.grip_t > 0.5 {
                [
                    inst.live_origin[0] + inst.rec.grip_t * inst.live_inward[0],
                    inst.live_origin[1] + inst.rec.grip_t * inst.live_inward[1],
                    inst.live_origin[2] + inst.rec.grip_t * inst.live_inward[2],
                ]
            } else {
                inst.live_origin
            };
            if let Some(ref occ_ref) = inst.occ_ref {
                if move_occurrence_to_pose_ex(
                    occ_ref,
                    inst.occ_path.as_deref(),
                    flipped_origin,
                    flipped_inward,
                    false,
                ) {
                    flipped_any = true;
                    let mut updated = inst.rec.clone();
                    updated.dir_sign = -updated.dir_sign;
                    upsert_ifx_instance_metadata(
                        &inst.comp_id,
                        occ_ref,
                        inst.occ_path.as_deref(),
                        &updated,
                        flipped_origin,
                        flipped_inward,
                        Some(0.0),
                        None,
                        Vec::new(),
                    );
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX Edit 고속 반전 #{}/{}] {} {}x{:.0} (재생성 없이 180° 회전)",
                                idx + 1, targets.len(), inst.rec.head_type.to_uppercase(), inst.rec.size, inst.rec.bolt_len
                            ),
                            format!(
                                "[IFX Edit Instant Flip #{}/{}] {} {}x{:.0} (180 deg pose flip without rebuild)",
                                idx + 1, targets.len(), inst.rec.head_type.to_uppercase(), inst.rec.size, inst.rec.bolt_len
                            )
                        ),
                    );
                    edited_items.push(json!({
                        "component": inst.comp_id,
                        "occurrence": occ_ref,
                        "size": inst.rec.size,
                        "head_type": inst.rec.head_type,
                        "bolt_length_mm": inst.rec.bolt_len,
                        "fast_flip": true
                    }));
                }
            }
        }
        if flipped_any {
            capture_positions_once();
            activate_root_or_path(prev_active.as_ref());
            return Ok(json!({
                "status": "ok",
                "edited": true,
                "fast_flip": true,
                "count": edited_items.len(),
                "items": edited_items
            })
            .to_string());
        }
    }

    // =========================================================================
    // 규격·길이·와셔·너트·방향 변경 경로 (2):
    //   - 하이브리드 표준품(내장 + .sc 패밀리) 우선 교체 -> 스케치·돌출 0개 유지!
    //   - 미리보기(in_preview) 또는 특수 규격은 공유 파라메트릭으로 자동 폴백
    // =========================================================================
    let in_preview = is_preview_mode();
    let existing_comps: Vec<Value> = if !in_preview {
        let mut v: Vec<Value> = Vec::new();
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            collect_components_recursive(&list_res, 0, &mut v);
        }
        v
    } else {
        Vec::new()
    };
    let subasm = if !in_preview {
        find_or_create_ifx_subassembly_with_comps(prev_active.as_ref(), Some(&existing_comps))
    } else {
        None
    };
    let subasm_occ_id = subasm.as_ref().and_then(|s| s.occ_id);
    let mut master_cache_opt: Option<HashMap<String, MasterCompRef>> = None;

    let any_non_parametric = targets.iter().any(|t| {
        PartSourceMode::from_str(
            t.rec
                .part_source
                .as_deref()
                .unwrap_or("hybrid_builtin_first"),
        ) != PartSourceMode::Parametric
    });
    let init_part_source_mode = if in_preview || !any_non_parametric {
        PartSourceMode::Parametric
    } else {
        PartSourceMode::HybridBuiltinFirst
    };
    let mut hybrid_ctx = HybridLibraryContext::new(init_part_source_mode);
    if !in_preview && any_non_parametric {
        hybrid_ctx.preload_existing_parts_from_comps(subasm_occ_id, Some(&existing_comps));
    }
    let mut meta_batch = PendingMetaBatch::new();

    let mut replaced_count_by_comp: HashMap<String, usize> = HashMap::new();
    let mut total_count_by_comp: HashMap<String, usize> = HashMap::new();
    for inst in &targets {
        *replaced_count_by_comp.entry(inst.comp_id.clone()).or_insert(0) += 1;
        total_count_by_comp.insert(inst.comp_id.clone(), inst.total_instances_of_comp);
    }

    let mut placed_any_occurrence = false;
    let mut old_instances_to_delete: Vec<&SelectedFastenerInstance> = Vec::new();
    let mut protected_comp_ids: Vec<String> = Vec::new();
    let mut relinked_in_place_cids: Vec<String> = Vec::new();
    let mut resized_in_place_cids: Vec<String> = Vec::new();

    for (idx, inst) in targets.iter().enumerate() {
        let item_run_id = run_id.saturating_add(idx as u32);
        let item_part_source_mode = if in_preview {
            PartSourceMode::Parametric
        } else {
            PartSourceMode::from_str(
                inst.rec
                    .part_source
                    .as_deref()
                    .unwrap_or("hybrid_builtin_first"),
            )
        };
        hybrid_ctx.set_mode(item_part_source_mode);

        let mut cur_with_live = inst.rec.clone();
        cur_with_live.origin = inst.live_origin;
        cur_with_live.dir_vec = Some(inst.live_inward);
        let mut next_rec = apply_edit_params_to_record(&cur_with_live, &ep);
        let next_skey = compute_spec_key(&next_rec);
        next_rec.spec_key = Some(next_skey.clone());

        let target_inward = next_rec
            .dir_vec
            .unwrap_or_else(|| axis_sign_to_vec(Axis::from_code(&next_rec.axis), next_rec.dir_sign));

        if let Some(ref sa) = subasm {
            let _ = activate_subassembly(sa);
        }

        let mut reused_ok = false;

        // (A-0) 동일 헤드·규격·와셔·너트이고 볼트 길이/나사산만 바뀐 경우:
        //       - `.sc` 패밀리 볼트 -> `component.relink`로 행 전환 (+ 메모리 캐시 동기화)
        //       - 내장 표준 볼트 -> 전량 수정(`expand_all` 또는 단독 인스턴스) 시 `parts.resize` (+ 메모리 캐시 동기화)
        if !in_preview && is_bolt_only_len_or_thread_edit(&ep) {
            let len_changed = (next_rec.bolt_len - inst.rec.bolt_len).abs() > 0.05;
            let thread_changed = next_rec.thread_mode != inst.rec.thread_mode;
            let is_std_catalog_len = STD_LENGTHS
                .iter()
                .any(|&sl| (sl - next_rec.bolt_len).abs() <= 0.05);
            let is_short_full_thread = find_fastener(&next_rec.size)
                .map(|sp| next_rec.bolt_len <= std_thread_length(sp.d, next_rec.bolt_len) + 0.1)
                .unwrap_or(false);
            let sc_thread_compat = next_rec.thread_mode == "none"
                || next_rec.thread_mode == "auto"
                || (next_rec.thread_mode == "full" && is_short_full_thread);

            let rep_cnt = replaced_count_by_comp.get(&inst.comp_id).copied().unwrap_or(1);
            let all_instances_targeted =
                expand_all || inst.total_instances_of_comp <= 1 || rep_cnt >= inst.total_instances_of_comp;

            if let (Some(ref lp), Some(ref occ_ref)) = (&inst.rec.lib_path, &inst.occ_ref) {
                if len_changed && sc_thread_compat && is_std_catalog_len && all_instances_targeted {
                    let is_whole = (next_rec.bolt_len - next_rec.bolt_len.round()).abs() <= 0.05;
                    let new_cfg = if is_whole {
                        format!("L{:.0}", next_rec.bolt_len.round())
                    } else {
                        format!("L{:.1}", next_rec.bolt_len)
                    };
                    if !relinked_in_place_cids.contains(&inst.comp_id) {
                        // 전 인스턴스 교체(all_instances_targeted) 시 `occurrence`를 생략해야 컴포넌트 전체 인스턴스가 한 번에 전환됩니다.
                        if run_cmd(
                            "component.relink",
                            json!({
                                "component": comp_ref_json(&inst.comp_id),
                                "path": lp,
                                "configuration": new_cfg
                            }),
                        )
                        .is_ok()
                        {
                            if let Some(new_key) = update_part_pose_meta_on_resize(
                                &inst.comp_id,
                                &next_rec.size,
                                next_rec.bolt_len,
                                &next_rec.thread_mode,
                                Some(&new_cfg),
                            ) {
                                hybrid_ctx.update_cached_comp_key(
                                    &inst.comp_id,
                                    &new_key,
                                    Some(&new_cfg),
                                    None,
                                );
                            }
                            relinked_in_place_cids.push(inst.comp_id.clone());
                            protected_comp_ids.push(inst.comp_id.clone());
                        }
                    }
                    if relinked_in_place_cids.contains(&inst.comp_id) {
                        next_rec.lib_path = Some(lp.clone());
                        next_rec.lib_config = Some(new_cfg.clone());
                        meta_batch.record_instance(
                            &inst.comp_id,
                            occ_ref,
                            inst.occ_path.as_deref(),
                            &next_rec,
                            next_rec.origin,
                            target_inward,
                            Some(inst.seat_offset),
                            inst.rec.part_pose,
                            inst.linked_aux_occs.clone(),
                        );
                        reused_ok = true;
                        edited_items.push(json!({
                            "component": inst.comp_id,
                            "occurrence": occ_ref,
                            "relinked_config": new_cfg,
                            "size": next_rec.size,
                            "head_type": next_rec.head_type,
                            "bolt_length_mm": next_rec.bolt_len
                        }));
                    }
                }
            } else if (len_changed || thread_changed)
                && all_instances_targeted
                && inst.rec.builtin_family.is_some()
            {
                if !resized_in_place_cids.contains(&inst.comp_id)
                    && run_cmd(
                        "parts.resize",
                        json!({
                            "component": comp_ref_json(&inst.comp_id),
                            "size": next_rec.size,
                            "length": next_rec.bolt_len,
                            "thread": normalize_builtin_thread_key(&next_rec.thread_mode)
                        }),
                    )
                    .is_ok()
                {
                    if let Some(new_key) = update_part_pose_meta_on_resize(
                        &inst.comp_id,
                        &next_rec.size,
                        next_rec.bolt_len,
                        &next_rec.thread_mode,
                        None,
                    ) {
                        hybrid_ctx.update_cached_comp_key(&inst.comp_id, &new_key, None, None);
                    }
                    resized_in_place_cids.push(inst.comp_id.clone());
                    protected_comp_ids.push(inst.comp_id.clone());
                }
                if resized_in_place_cids.contains(&inst.comp_id) {
                    next_rec.builtin_family = inst.rec.builtin_family.clone();
                    next_rec.part_pose = inst.rec.part_pose;
                    if let Some(ref occ_ref) = inst.occ_ref {
                        meta_batch.record_instance(
                            &inst.comp_id,
                            occ_ref,
                            inst.occ_path.as_deref(),
                            &next_rec,
                            next_rec.origin,
                            target_inward,
                            Some(inst.seat_offset),
                            inst.rec.part_pose,
                            inst.linked_aux_occs.clone(),
                        );
                    } else {
                        save_ifx_metadata(&inst.comp_id, &next_rec);
                    }
                    reused_ok = true;
                    edited_items.push(json!({
                        "component": inst.comp_id,
                        "builtin_resized": true,
                        "size": next_rec.size,
                        "head_type": next_rec.head_type,
                        "bolt_length_mm": next_rec.bolt_len
                    }));
                }
            }
        }

        // (A-1) 하이브리드 표준 부품 교체 (내장 표준품 + `.sc` 패밀리 테이블 -> 스케치 0개 유지!)
        if !reused_ok && !next_rec.merge_set_body && item_part_source_mode != PartSourceMode::Parametric {
            if let Some(spec) = find_fastener(&next_rec.size) {
                if let Some(hyb) = hybrid_ctx.try_place_fastener_set(
                    &next_rec,
                    spec,
                    next_rec.origin,
                    target_inward,
                    item_run_id,
                    subasm.as_ref(),
                    prev_active.as_ref(),
                ) {
                    if hyb.moved_any {
                        placed_any_occurrence = true;
                    }
                    let aux_list = build_linked_aux_list(&hyb.aux_parts);
                    if let Some(al) = hyb.bolt_part.actual_len {
                        if (al - next_rec.bolt_len).abs() > 0.05 {
                            next_rec.bolt_len = al;
                            next_rec.spec_key = Some(compute_spec_key(&next_rec));
                        }
                    }
                    let mut saved_rec = next_rec.clone();
                    saved_rec.lib_path = hyb.bolt_part.lib_path.clone();
                    saved_rec.lib_config = hyb.bolt_part.lib_config.clone();
                    saved_rec.builtin_family = hyb.bolt_part.builtin_family.clone();
                    saved_rec.part_pose = Some(hyb.bolt_part.pose);
                    saved_rec.linked_aux_occs = aux_list.clone();
                    meta_batch.record_instance(
                        &hyb.bolt_part.comp_id,
                        &hyb.bolt_part.occ_ref,
                        hyb.bolt_part.occ_path.as_deref(),
                        &saved_rec,
                        next_rec.origin,
                        target_inward,
                        Some(hyb.bolt_seat_offset),
                        Some(hyb.bolt_part.pose),
                        aux_list,
                    );
                    protected_comp_ids.push(hyb.bolt_part.comp_id.clone());
                    for ap in &hyb.aux_parts {
                        protected_comp_ids.push(ap.comp_id.clone());
                    }
                    reused_ok = true;
                    old_instances_to_delete.push(inst);
                    edited_items.push(json!({
                        "component": hyb.bolt_part.comp_id,
                        "occurrence": hyb.bolt_part.occ_ref,
                        "source": hyb.bolt_part.source,
                        "size": next_rec.size,
                        "head_type": next_rec.head_type,
                        "bolt_length_mm": next_rec.bolt_len
                    }));
                }
            }
        }

        // (A-2) 동일 규격 공유 파라메트릭 마스터 정의가 이미 있으면 occurrence.copy로 즉시 복제!
        if !reused_ok {
            let master_cache = master_cache_opt.get_or_insert_with(|| {
                if !in_preview {
                    collect_existing_ifx_masters_from_comps(subasm_occ_id, Some(&existing_comps))
                } else {
                    HashMap::new()
                }
            });
            if let Some(existing_master) = master_cache.get(&next_skey).cloned() {
                if let Some((new_occ, new_path)) = copy_occurrence_in_active(
                    &existing_master.proto_occ,
                    existing_master.proto_path.as_deref(),
                    subasm_occ_id,
                ) {
                    if move_occurrence_to_pose_ex(
                        &new_occ,
                        new_path.as_deref(),
                        next_rec.origin,
                        target_inward,
                        false,
                    ) {
                        placed_any_occurrence = true;
                        reused_ok = true;
                        protected_comp_ids.push(existing_master.comp_id.clone());
                        meta_batch.record_instance(
                            &existing_master.comp_id,
                            &new_occ,
                            new_path.as_deref(),
                            &next_rec,
                            next_rec.origin,
                            target_inward,
                            Some(0.0),
                            None,
                            Vec::new(),
                        );
                        old_instances_to_delete.push(inst);
                        edited_items.push(json!({
                            "component": existing_master.comp_id,
                            "occurrence": new_occ,
                            "reused_master": true,
                            "size": next_rec.size,
                            "head_type": next_rec.head_type,
                            "bolt_length_mm": next_rec.bolt_len
                        }));
                    }
                }
            }
        }

        // (B) 아직 없는 규격(또는 미리보기)이면 IFX_Fasteners 안에 마스터 정의 1회 생성 + hide_history
        if !reused_ok {
            let base_name = master_component_name(&next_rec);
            let comp_name = format!("{base_name}_R{run_id}");
            let new_comp = create_and_activate_component(&comp_name)
                .or_else(|| create_and_activate_component(&format!("{base_name}_R{run_id}_E{}", idx + 1)));

            let edit_use_local_3d = new_comp.is_some() || !is_ortho_vec(target_inward);
            let build_res = if edit_use_local_3d {
                let mut local_rec = next_rec.clone();
                local_rec.origin = [0.0, 0.0, 0.0];
                local_rec.axis = "Z".to_string();
                local_rec.dir_sign = -1.0;
                local_rec.flip_u = false;
                local_rec.flip_v = false;
                build_fastener_solids(&local_rec, item_run_id, false)
            } else {
                build_fastener_solids(&next_rec, item_run_id, false)
            };

            match build_res {
                Ok((bolt_body, aux_bodies, uid)) => {
                    let mut edit_moved_ok = false;
                    let mut new_cid_out: Option<String> = None;
                    if let Some((ref cid, ref occ_ref)) = new_comp {
                        let new_path = extract_occurrence_id_u64(occ_ref).map(|leaf| {
                            if let Some(pid) = subasm_occ_id {
                                vec![pid, leaf]
                            } else {
                                vec![leaf]
                            }
                        });
                        upsert_ifx_instance_metadata(
                            cid,
                            occ_ref,
                            new_path.as_deref(),
                            &next_rec,
                            next_rec.origin,
                            target_inward,
                            Some(0.0),
                            None,
                            Vec::new(),
                        );
                        hide_component_history(cid);
                        if let Some(ref sa) = subasm {
                            let _ = activate_subassembly(sa);
                        } else {
                            activate_root_or_path(prev_active.as_ref());
                        }
                        edit_moved_ok = move_occurrence_to_pose_ex(
                            occ_ref,
                            new_path.as_deref(),
                            next_rec.origin,
                            target_inward,
                            false,
                        );
                        if edit_moved_ok {
                            placed_any_occurrence = true;
                            master_cache_opt.get_or_insert_with(HashMap::new).insert(
                                next_skey.clone(),
                                MasterCompRef {
                                    comp_id: cid.clone(),
                                    proto_occ: occ_ref.clone(),
                                    proto_path: new_path,
                                },
                            );
                        }
                        protected_comp_ids.push(cid.clone());
                        new_cid_out = Some(cid.clone());
                    }
                    if edit_use_local_3d && !edit_moved_ok {
                        let mut move_list: Vec<String> = vec![bolt_body.clone()];
                        move_list.extend(aux_bodies.iter().cloned());
                        if let Some((ref cid, _)) = new_comp {
                            let _ = activate_component_by_id(cid);
                            let _ = move_bodies_to_pose_3d(
                                &move_list,
                                next_rec.origin,
                                target_inward,
                                &format!("{uid} SolidMove3D"),
                            );
                        } else {
                            let _ = move_bodies_to_pose_3d(
                                &move_list,
                                next_rec.origin,
                                target_inward,
                                &format!("{uid} SolidMove3D"),
                            );
                        }
                    }
                    old_instances_to_delete.push(inst);
                    edited_items.push(json!({
                        "uid": uid,
                        "component": new_cid_out,
                        "reused_master": false,
                        "bolt_body": bolt_body,
                        "aux_bodies": aux_bodies,
                        "size": next_rec.size,
                        "head_type": next_rec.head_type,
                        "bolt_length_mm": next_rec.bolt_len
                    }));
                }
                Err(e) => {
                    activate_root_or_path(prev_active.as_ref());
                    if let Some((ref cid, _)) = new_comp {
                        let _ = run_cmd("component.delete", json!({ "component": comp_ref_json(cid) }));
                    }
                    return Err(e);
                }
            }
        }

        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX Edit #{}/{} 완료] {} {}x{:.0} → {} {}x{:.0} (반전={}, 재사용/표준품={})",
                    idx + 1, targets.len(),
                    inst.rec.head_type.to_uppercase(), inst.rec.size, inst.rec.bolt_len,
                    next_rec.head_type.to_uppercase(), next_rec.size, next_rec.bolt_len,
                    ep.flip_direction == "flip", reused_ok
                ),
                format!(
                    "[IFX Edit #{}/{} Done] {} {}x{:.0} -> {} {}x{:.0} (flipped={}, standard/reused={})",
                    idx + 1, targets.len(),
                    inst.rec.head_type.to_uppercase(), inst.rec.size, inst.rec.bolt_len,
                    next_rec.head_type.to_uppercase(), next_rec.size, next_rec.bolt_len,
                    ep.flip_direction == "flip", reused_ok
                )
            ),
        );
    }

    // 삭제 단계 전에 누적된 새/수정 인스턴스 메타데이터를 일괄 기록
    meta_batch.flush();

    if placed_any_occurrence {
        capture_positions_once();
    }

    // 3) 루트 어셈블리 컨텍스트로 복귀한 뒤 기존 볼트·와셔·너트 인스턴스를 안전하게 정리!
    activate_root_or_path(None);

    // 보조 부품(와셔·너트)은 다른 형제 볼트와 정의를 공유할 수 있으므로,
    // 컴포넌트 정의 삭제(`component.delete`)는 해당 정의의 모든 인스턴스가 교체 대상에 포함된 경우에만 허용합니다.
    let mut aux_replace_cnt: HashMap<String, usize> = HashMap::new();
    for inst in &old_instances_to_delete {
        for aux in &inst.linked_aux_occs {
            if let Some(ref acid) = aux.comp_id {
                *aux_replace_cnt.entry(acid.clone()).or_insert(0) += 1;
            }
        }
    }
    let mut aux_total_cnt: HashMap<String, usize> = HashMap::new();
    if !aux_replace_cnt.is_empty() {
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            let mut comps_now: Vec<Value> = Vec::new();
            collect_components_recursive(&list_res, 0, &mut comps_now);
            for c in &comps_now {
                if let Some(cid) = extract_numeric_comp_id(c) {
                    if aux_replace_cnt.contains_key(&cid) {
                        let cnt = collect_component_occurrences(c, subasm_occ_id).len().max(1);
                        aux_total_cnt.insert(cid, cnt);
                    }
                }
            }
        }
    }

    let mut deleted_comp_ids: Vec<String> = Vec::new();
    for inst in old_instances_to_delete {
        for aux in &inst.linked_aux_occs {
            let mut deleted_whole_aux = false;
            if let Some(ref acid) = aux.comp_id {
                if deleted_comp_ids.contains(acid) {
                    deleted_whole_aux = true;
                } else {
                    let rep_a = aux_replace_cnt.get(acid).copied().unwrap_or(0);
                    let tot_a = aux_total_cnt.get(acid).copied().unwrap_or(usize::MAX);
                    if rep_a >= tot_a
                        && !protected_comp_ids.contains(acid)
                        && is_numeric_comp_id(acid)
                        && run_cmd("component.delete", json!({ "component": comp_ref_json(acid) })).is_ok()
                    {
                        deleted_comp_ids.push(acid.clone());
                        deleted_whole_aux = true;
                    }
                }
            }
            if !deleted_whole_aux {
                let _ = delete_single_occurrence(&aux.occ_ref, aux.occ_path.as_deref());
            }
        }

        let old_cid = &inst.comp_id;
        if deleted_comp_ids.contains(old_cid) {
            continue;
        }
        let rep_cnt = replaced_count_by_comp.get(old_cid).copied().unwrap_or(1);
        let tot_cnt = total_count_by_comp.get(old_cid).copied().unwrap_or(1);
        // `protected_comp_ids`에 이번 수정에서 생성/재사용된 정의만 정확히 기록되므로,
        // 기존 볼트의 모든 인스턴스가 교체되었고 보호 대상이 아니면 `component.delete`로 즉시 정리합니다.
        let delete_whole_comp = (expand_all || rep_cnt >= tot_cnt)
            && !protected_comp_ids.contains(old_cid);

        if delete_whole_comp {
            if let Err(e) = run_cmd("component.delete", json!({ "component": comp_ref_json(old_cid) })) {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX Edit] 기존 컴포넌트 삭제 경고({old_cid}): {e:?}"),
                        format!("[IFX Edit] Previous component delete warning ({old_cid}): {e:?}")
                    ),
                );
            } else {
                deleted_comp_ids.push(old_cid.clone());
            }
        } else if let Some(ref occ_ref) = inst.occ_ref {
            if delete_single_occurrence(occ_ref, inst.occ_path.as_deref()) {
                remove_instance_from_metadata(old_cid, occ_ref, inst.occ_path.as_deref());
            } else {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX Edit] 공유 인스턴스 개별 삭제 건너뜀(occ={occ_ref}) — 나머지 인스턴스 보호를 위해 구 컴포넌트는 유지됩니다."),
                        format!("[IFX Edit] Individual shared instance delete skipped (occ={occ_ref}); keeping shared definition to protect sibling instances.")
                    ),
                );
            }
        }
    }

    activate_root_or_path(prev_active.as_ref());

    Ok(json!({
        "status": "ok",
        "edited": true,
        "edit_scope": ep.edit_scope,
        "count": edited_items.len(),
        "items": edited_items
    })
    .to_string())
}
