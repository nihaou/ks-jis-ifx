//! SolidCraft KS·JIS 지능형 체결 (IFX v0.3.0, craft:plugin@0.2.0)
//! - 모듈 분리 구조: geom(3D 수학/파싱) · selection(B-rep/스케치/모서리선 해석) ·
//!   cutting(네이티브 solid.hole/카운터보어/3D 폴백 가공) · fastener(11종 볼트/와셔/너트/PBR 마감) ·
//!   edit(IFX Edit) · library(내장 표준품+패밀리 테이블) · presets(user-storage@0.1) ·
//!   panel(ui@0.1+design@0.1 실시간 BOM 도킹 패널) · specs(규격 DB)

#[cfg(not(feature = "en"))]
macro_rules! tr {
    ($ko:expr, $_en:expr) => {
        $ko
    };
}

#[cfg(feature = "en")]
macro_rules! tr {
    ($_ko:expr, $en:expr) => {
        $en
    };
}

wit_bindgen::generate!({
    world: "panel-dialog-plugin",
    path: "wit/plugin.wit",
});

mod cutting;
mod dfm;
mod edit;
mod fastener;
mod geom;
mod library;
mod panel;
mod presets;
mod selection;
mod specs;

use craft::plugin::commands;
use craft::plugin::log::{self, Level};
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::entry::Guest;
use exports::craft::plugin::ui_provider::{
    Declarations as UiDeclarations, Guest as UiGuest, UiEvent,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use specs::{
    BaseMaterial, FastenerSpec, PropertyClass, calc_fastener_mechanics, find_fastener,
    recommend_fastener_by_diameter, tap_drill_for_pitch, thread_designation_str,
};
use cutting::{calc_counterbore_spec, cut_hole_3d_tool_component, cut_hole_on_inclined_face_native, try_native_solid_hole};
use dfm::{
    HoleStackIndex, expand_auto_fill_same_holes, expand_sketchless_pattern, run_check_fasteners,
    run_delete_fastener, run_place_sheet_hardware,
};
use edit::{PendingMetaBatch, collect_existing_ifx_masters_from_comps, compute_edit_summary, compute_make_dialog_fields, run_edit_fastener, upsert_ifx_instance_metadata};
use presets::{append_make_preset_patches, compute_manage_presets_patches, preset_from_ifx_params, run_manage_presets, save_user_preset, slot_display_label, slot_to_storage_key};
use fastener::{
    MasterCompRef, activate_component_by_id, activate_root_or_path, activate_subassembly,
    apply_flip_uv, bind_fastener_set_joints, build_fastener_solids, capture_positions_once,
    collect_components_recursive, compute_bolt_len, copy_occurrence_in_active,
    create_and_activate_component, effective_top_washer_mode, extract_occurrence_id_u64,
    find_occurrence_for_body, find_or_create_ifx_subassembly_with_comps, hide_component_history,
    make_cone_axis, make_cyl_axis, move_bodies_to_pose_3d, move_occurrence_to_pose_ex, nut_height,
    save_ifx_storage_patch, washer_stack_thickness,
};
use library::{HybridLibraryContext, PartSourceMode, build_linked_aux_list};
use geom::{Axis, BBox, BBoxCache, axis_sign_to_vec, coord_tag, extract_bbox_pair, infer_face_inward_from_bbox, is_ortho_vec, orient_sign_toward_body, orient_vec_toward_body, vec_dot, vec_neg};
use selection::{BodyEdgeInfo, BodyFaceInfo, CachedSketchData, PlacementKind, ResolvedPlacement, collect_body_names_recursive, collect_placements_with_flips, find_nearest_body_bbox, get_body_faces_cached, infer_inclined_inward_normal_at_point, list_non_ifx_body_names, orient_inward_by_solid_occupancy, orient_inward_from_entry_face, resolve_body_bbox_cached, resolve_face_info};

struct IfxPlugin;

export!(IfxPlugin);

static RUN_SEQ: AtomicU32 = AtomicU32::new(1);

thread_local! {
    static CREATED_FEATURES: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    static IN_DIALOG_HOOK: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn in_dialog_hook() -> bool {
    IN_DIALOG_HOOK.with(|flag| flag.get())
}

struct DialogHookGuard;
impl Drop for DialogHookGuard {
    fn drop(&mut self) {
        IN_DIALOG_HOOK.with(|flag| flag.set(false));
    }
}

pub(crate) fn clear_tracked_features() {
    CREATED_FEATURES.with(|f| f.borrow_mut().clear());
}

fn track_feature_from_res(v: &Value) {
    for key in ["feature", "sketch"] {
        if let Some(fid) = v.get(key).and_then(|x| x.as_u64()) {
            CREATED_FEATURES.with(|f| {
                let mut vec = f.borrow_mut();
                if !vec.contains(&fid) {
                    vec.push(fid);
                }
            });
        }
    }
}

fn take_tracked_features() -> Vec<u64> {
    CREATED_FEATURES.with(|f| f.borrow_mut().drain(..).collect())
}

/// SolidCraft는 플러그인 실행마다 새 WASM 인스턴스를 생성하므로 정적 `RUN_SEQ`만으로는 매번 `R1`로 초기화됩니다.
/// `document.inspect`의 현재 타임라인 피처 ID 및 기존 `IFX_R{n}_` 접두사를 스캔해
/// 같은 디자인에서 IFX를 여러 번 반복 실행해도 피처/스케치 이름 충돌(`another feature is called ...`)이
/// 절대 발생하지 않는 고유 실행 번호를 반환합니다.
fn scan_max_ifx_run_id(v: &Value, depth: usize, max_seen: &mut u32) {
    if depth > 8 {
        return;
    }
    match v {
        Value::String(s) => {
            if let Some(pos) = s.find("IFX_R") {
                let rest = &s[pos + 5..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(num) = digits.parse::<u32>() {
                    if num > *max_seen {
                        *max_seen = num;
                    }
                }
            }
            if let Some(pos) = s.rfind("_R") {
                let rest = &s[pos + 2..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() && digits.len() == rest.len() {
                    if let Ok(num) = digits.parse::<u32>() {
                        if num > *max_seen {
                            *max_seen = num;
                        }
                    }
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                scan_max_ifx_run_id(item, depth + 1, max_seen);
            }
        }
        Value::Object(map) => {
            for (k, val) in map {
                if k == "id" || k == "feature" {
                    if let Some(fid) = val.as_u64() {
                        let fid32 = fid.min(u32::MAX as u64 - 10) as u32;
                        if fid32 > *max_seen {
                            *max_seen = fid32;
                        }
                    }
                }
                scan_max_ifx_run_id(val, depth + 1, max_seen);
            }
        }
        _ => {}
    }
}

/// 실행당 `document.inspect {}`를 단 1회만 호출해 재사용하기 위한 스냅샷 조회 헬퍼입니다.
/// SolidCraft 공식 `plugin.preview` 명령으로 현재 실행이 실시간 미리보기(`preview: true`)인지 확인합니다.
/// 미리보기 실행에서는 SolidCraft가 보안상 `file` 명령 그룹과 폴더 권한을 자동 차단하며,
/// 거부된 명령 1회만으로 트랜잭션 전체가 오염(poison)되므로 미리보기 중에는 `file` 그룹 명령을 절대 호출하지 않습니다.
pub(crate) fn is_preview_mode() -> bool {
    run_cmd("plugin.preview", json!({}))
        .ok()
        .and_then(|v| v.get("preview").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

pub(crate) fn fetch_document_snapshot() -> Option<Value> {
    run_cmd("document.inspect", json!({})).ok()
}

/// 단일 `document.inspect` 스냅샷에서 현재 활성 컴포넌트 경로(`active_path`/`active`)를 추출합니다.
pub(crate) fn active_component_path_from_doc(doc_opt: Option<&Value>) -> Option<Value> {
    let doc = doc_opt?;
    doc.get("active_component")
        .or_else(|| doc.get("active"))
        .or_else(|| doc.get("active_path"))
        .cloned()
}

/// 단일 `document.inspect` 스냅샷에서 비-IFX 바디 이름 목록과 BBox 캐시를 한 번에 추출합니다.
/// (중복 `document.inspect` / `inspect.measure` / `timeline.inspect` 호출을 원천 제거)
fn populate_body_caches_from_doc(
    doc_opt: Option<&Value>,
    body_names_cache: &mut Option<Vec<String>>,
    bbox_cache: &mut BBoxCache,
) {
    let Some(doc) = doc_opt else { return };
    let mut names: Vec<String> = Vec::new();
    collect_body_names_recursive(doc, 0, &mut names);
    if !names.is_empty() {
        *body_names_cache = Some(names);
    }
    if let Some(bodies) = doc.get("bodies").and_then(|v| v.as_array()) {
        for b in bodies {
            if let Some(bname) = b.get("name").and_then(|v| v.as_str()) {
                if !bname.is_empty() && !bbox_cache.contains_key(bname) {
                    if let Some(pair) = extract_bbox_pair(b, 0) {
                        bbox_cache.insert(bname.to_string(), Some(pair));
                    }
                }
            }
        }
    }
}

/// 이미 조회한 단일 `document.inspect {}` 스냅샷을 재사용해 현재 타임라인 최대 ID와
/// 기존 `IFX_R{n}_` 접두사를 모두 확인하고, 절대 충돌하지 않는 고유 실행 번호를 발급합니다.
pub(crate) fn next_document_run_id_from_doc(doc_opt: Option<&Value>) -> u32 {
    let local_seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut max_seen: u32 = local_seq.saturating_sub(1);

    if let Some(doc) = doc_opt {
        if let Some(tl) = doc.get("timeline").and_then(|v| v.as_array()) {
            let tl_len = tl.len() as u32;
            if tl_len > max_seen {
                max_seen = tl_len;
            }
        }
        scan_max_ifx_run_id(doc, 0, &mut max_seen);
    }

    max_seen.saturating_add(1).max(local_seq)
}

#[derive(Debug, Deserialize)]
pub(crate) struct IfxParams {
    #[serde(default = "default_preset")]
    pub(crate) preset: String,
    #[serde(default)]
    pub(crate) hole_edges: Vec<Value>,
    #[serde(default)]
    pub(crate) flip_hole_edges: Vec<Value>,
    #[serde(default)]
    pub(crate) top_face: Vec<Value>,
    #[serde(default)]
    pub(crate) bottom_face: Vec<Value>,
    #[serde(default)]
    pub(crate) flip_direction: bool,
    #[serde(default = "default_face_pick_mode")]
    pub(crate) face_pick_mode: String,
    #[serde(default)]
    pub(crate) flip_u: bool,
    #[serde(default)]
    pub(crate) flip_v: bool,
    pub(crate) assembly_type: String,
    pub(crate) head_type: String,
    #[serde(default = "default_drive")]
    pub(crate) drive_type: String,
    #[serde(default = "default_eye_rot")]
    pub(crate) eye_ring_rot: String,
    pub(crate) size: String,
    #[serde(default = "default_grip")]
    pub(crate) grip_thickness: f64,
    #[serde(default = "default_len_mode")]
    pub(crate) length_mode: String,
    #[serde(default = "default_manual_len")]
    pub(crate) manual_length: f64,
    #[serde(default = "default_top_washer")]
    pub(crate) top_washer: String,
    #[serde(default = "default_bot_washer")]
    pub(crate) bottom_washer: String,
    #[serde(default = "default_nut_type")]
    pub(crate) nut_type: String,
    #[serde(default = "default_tap_factor")]
    pub(crate) tap_depth_factor: f64,
    #[serde(default = "default_thread_mode")]
    pub(crate) thread_mode: String,
    #[serde(default = "default_pitch_series")]
    pub(crate) pitch_series: String,
    #[serde(default = "default_thread_hand")]
    pub(crate) thread_hand: String,
    #[serde(default = "default_thread_class")]
    pub(crate) thread_class: String,
    #[serde(default = "default_property_class")]
    pub(crate) property_class: String,
    #[serde(default = "default_base_material")]
    pub(crate) base_material: String,
    #[serde(default = "default_finish")]
    pub(crate) finish: String,
    #[serde(default = "default_true")]
    pub(crate) include_chamfer: bool,
    #[serde(default = "default_true")]
    pub(crate) use_component: bool,
    #[serde(default = "default_true")]
    pub(crate) share_instances: bool,
    #[serde(default = "default_joint_mode")]
    pub(crate) joint_mode: String,
    #[serde(default = "default_part_source")]
    pub(crate) part_source: String,
    #[serde(default)]
    pub(crate) merge_set_body: bool,
    #[serde(default)]
    pub(crate) auto_fill_same_holes: bool,
    #[serde(default = "default_true")]
    pub(crate) auto_slot_large_washer: bool,
    #[serde(default)]
    pub(crate) cut_holes: bool,
    #[serde(default = "default_tap_depth_mode")]
    pub(crate) tap_hole_depth_mode: String,
    #[serde(default = "default_true")]
    pub(crate) tap_drill_tip: bool,
    #[serde(default = "default_true")]
    pub(crate) cut_counterbore: bool,
    #[serde(default)]
    pub(crate) cut_far_counterbore: bool,
    #[serde(default)]
    pub(crate) cb_dia_extra: f64,
    #[serde(default)]
    pub(crate) cb_depth_extra: f64,
    #[serde(default = "default_pattern_mode")]
    pub(crate) pattern_mode: String,
    #[serde(default = "default_pattern_count")]
    pub(crate) pattern_count: u32,
    #[serde(default = "default_pattern_pcd")]
    pub(crate) pattern_pcd_mm: f64,
    #[serde(default)]
    pub(crate) pattern_start_angle_deg: f64,
    #[serde(default = "default_pattern_cols")]
    pub(crate) pattern_cols: u32,
    #[serde(default = "default_pattern_rows")]
    pub(crate) pattern_rows: u32,
    #[serde(default = "default_pattern_pitch")]
    pub(crate) pattern_pitch_x_mm: f64,
    #[serde(default = "default_pattern_pitch")]
    pub(crate) pattern_pitch_y_mm: f64,
    #[serde(default = "default_true")]
    pub(crate) group_timeline: bool,
    #[serde(default = "default_none_slot")]
    pub(crate) save_to_slot: String,
    #[serde(default)]
    pub(crate) save_preset_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FastenerRecord {
    pub(crate) origin: [f64; 3],
    pub(crate) axis: String,
    pub(crate) dir_sign: f64,
    pub(crate) grip_t: f64,
    pub(crate) cb_recess: f64,
    pub(crate) assembly_type: String,
    pub(crate) head_type: String,
    pub(crate) drive_type: String,
    pub(crate) eye_ring_rot: String,
    pub(crate) size: String,
    pub(crate) length_mode: String,
    pub(crate) manual_length: f64,
    pub(crate) bolt_len: f64,
    pub(crate) top_washer: String,
    pub(crate) bottom_washer: String,
    pub(crate) nut_type: String,
    pub(crate) tap_depth_factor: f64,
    pub(crate) thread_mode: String,
    #[serde(default = "default_pitch_series")]
    pub(crate) pitch_series: String,
    #[serde(default = "default_thread_hand")]
    pub(crate) thread_hand: String,
    #[serde(default = "default_property_class")]
    pub(crate) property_class: String,
    #[serde(default = "default_finish")]
    pub(crate) finish: String,
    pub(crate) include_chamfer: bool,
    pub(crate) merge_set_body: bool,
    pub(crate) group_timeline: bool,
    pub(crate) entity_tag: String,
    #[serde(default)]
    pub(crate) flip_u: bool,
    #[serde(default)]
    pub(crate) flip_v: bool,
    #[serde(default)]
    pub(crate) dir_vec: Option<[f64; 3]>,
    #[serde(default)]
    pub(crate) spec_key: Option<String>,
    #[serde(default)]
    pub(crate) lib_path: Option<String>,
    #[serde(default)]
    pub(crate) lib_config: Option<String>,
    #[serde(default)]
    pub(crate) builtin_family: Option<String>,
    #[serde(default)]
    pub(crate) linked_aux_occs: Vec<LinkedAuxOcc>,
    #[serde(default)]
    pub(crate) part_pose: Option<library::LocalPartPose>,
    #[serde(default)]
    pub(crate) part_source: Option<String>,
    #[serde(default)]
    pub(crate) instances: HashMap<String, FastenerInstanceState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FastenerInstanceState {
    #[serde(default)]
    pub(crate) occ_path: Option<Vec<u64>>,
    pub(crate) origin: [f64; 3],
    pub(crate) dir_vec: [f64; 3],
    pub(crate) grip_t: f64,
    #[serde(default)]
    pub(crate) cb_recess: f64,
    #[serde(default)]
    pub(crate) seat_offset: Option<f64>,
    #[serde(default)]
    pub(crate) assembly_type: Option<String>,
    #[serde(default)]
    pub(crate) top_washer: Option<String>,
    #[serde(default)]
    pub(crate) bottom_washer: Option<String>,
    #[serde(default)]
    pub(crate) nut_type: Option<String>,
    #[serde(default)]
    pub(crate) tap_depth_factor: Option<f64>,
    #[serde(default)]
    pub(crate) length_mode: Option<String>,
    #[serde(default)]
    pub(crate) manual_length: Option<f64>,
    #[serde(default)]
    pub(crate) part_pose: Option<library::LocalPartPose>,
    #[serde(default)]
    pub(crate) linked_aux_occs: Vec<LinkedAuxOcc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LinkedAuxOcc {
    #[serde(default)]
    pub(crate) comp_id: Option<String>,
    pub(crate) occ_ref: Value,
    #[serde(default)]
    pub(crate) occ_path: Option<Vec<u64>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EditFastenerParams {
    #[serde(default)]
    pub(crate) selection: Vec<Value>,
    #[serde(default = "default_edit_scope")]
    pub(crate) edit_scope: String,
    #[serde(default = "default_keep")]
    pub(crate) assembly_type: String,
    #[serde(default = "default_keep")]
    pub(crate) head_type: String,
    #[serde(default = "default_keep")]
    pub(crate) drive_type: String,
    #[serde(default = "default_keep")]
    pub(crate) eye_ring_rot: String,
    #[serde(default = "default_keep")]
    pub(crate) size: String,
    #[serde(default)]
    pub(crate) grip_thickness_override: f64,
    #[serde(default = "default_keep")]
    pub(crate) length_mode: String,
    #[serde(default = "default_manual_len")]
    pub(crate) manual_length: f64,
    #[serde(default = "default_keep")]
    pub(crate) top_washer: String,
    #[serde(default = "default_keep")]
    pub(crate) bottom_washer: String,
    #[serde(default = "default_keep")]
    pub(crate) nut_type: String,
    #[serde(default)]
    pub(crate) tap_depth_factor_override: f64,
    #[serde(default = "default_keep")]
    pub(crate) thread_mode: String,
    #[serde(default = "default_keep")]
    pub(crate) pitch_series: String,
    #[serde(default = "default_keep")]
    pub(crate) property_class: String,
    #[serde(default = "default_keep")]
    pub(crate) finish: String,
    #[serde(default = "default_keep")]
    pub(crate) flip_direction: String,
    #[serde(default = "default_keep")]
    pub(crate) include_chamfer: String,
    #[serde(default = "default_keep")]
    pub(crate) merge_set_body: String,
}

fn default_keep() -> String { "keep".to_string() }
fn default_preset() -> String { "custom".to_string() }
fn default_none_slot() -> String { "none".to_string() }
fn default_edit_scope() -> String { "selected".to_string() }
fn default_part_source() -> String { "hybrid_builtin_first".to_string() }

fn default_drive() -> String { "phillips".to_string() }

fn default_eye_rot() -> String { "0".to_string() }

fn default_grip() -> f64 { 20.0 }

fn default_len_mode() -> String { "auto".to_string() }

fn default_manual_len() -> f64 { 35.0 }

fn default_top_washer() -> String { "none".to_string() }

fn default_bot_washer() -> String { "plain_spring".to_string() }

fn default_nut_type() -> String { "type1".to_string() }

fn default_tap_factor() -> f64 { 1.5 }

fn default_tap_depth_mode() -> String { "blind".to_string() }

fn default_thread_mode() -> String { "none".to_string() }
fn default_pitch_series() -> String { "coarse".to_string() }
fn default_thread_hand() -> String { "right".to_string() }
fn default_thread_class() -> String { "6H".to_string() }
fn default_property_class() -> String { "auto".to_string() }
fn default_base_material() -> String { "steel".to_string() }
fn default_joint_mode() -> String { "auto".to_string() }
fn default_pattern_mode() -> String { "none".to_string() }
fn default_pattern_count() -> u32 { 4 }
fn default_pattern_pcd() -> f64 { 60.0 }
fn default_pattern_cols() -> u32 { 2 }
fn default_pattern_rows() -> u32 { 2 }
fn default_pattern_pitch() -> f64 { 30.0 }

fn default_finish() -> String { "auto".to_string() }

fn default_face_pick_mode() -> String { "center".to_string() }

fn default_true() -> bool { true }

pub(crate) fn invalid_input(field: &str, reason: impl Into<String>) -> PluginError {
    PluginError::InvalidInput(FieldFailure {
        field: field.to_string(),
        reason: reason.into(),
    })
}

pub(crate) fn run_cmd(command: &str, args: Value) -> Result<Value, PluginError> {
    let payload = args.to_string();
    let res_str = commands::run(command, &payload)?;
    let parsed = serde_json::from_str::<Value>(&res_str)
        .map_err(|e| PluginError::Trap(tr!(format!("명령 응답 JSON 파싱 실패 ({command}): {e}"), format!("Failed to parse command JSON response ({command}): {e}"))))?;
    if command.starts_with("solid.") || command == "sketch.create" {
        track_feature_from_res(&parsed);
    }
    Ok(parsed)
}

pub(crate) fn run_named_cmd(command: &str, mut args: Value, name: &str) -> Result<Value, PluginError> {
    args["name"] = json!(name);
    run_cmd(command, args)
}

pub(crate) fn run_new_body_direct(
    command: &str,
    mut args: Value,
    body_name: &str,
    feat_name: &str,
) -> Result<(String, Option<u64>, Value), PluginError> {
    args["body_name"] = json!(body_name);
    args["name"] = json!(feat_name);
    let v = run_cmd(command, args)?;
    let actual = v
        .get("created_bodies")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|x| x.as_str())
        .or_else(|| v.get("body").and_then(|x| x.as_str()))
        .or_else(|| v.get("body_name").and_then(|x| x.as_str()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| body_name.to_string());
    let feat_id = v.get("feature").and_then(|x| x.as_u64());
    Ok((actual, feat_id, v))
}

/// 볼트·와셔·너트의 기하 형상을 유일하게 결정하는 정규화 규격 키를 생성합니다.
/// 위치·경사각·반전 여부는 인스턴스 4×4 변환 행렬로 표현되므로 키에서 제외됩니다.
pub(crate) fn compute_spec_key(rec: &FastenerRecord) -> String {
    let q = |v: f64| -> i64 { (v * 10.0).round() as i64 };
    format!(
        "{}|{}|{}|{}|{}|L{}|G{}|CB{}|TW:{}|BW:{}|N:{}|TH:{}|PS:{}|HD:{}|PC:{}|FN:{}|CH:{}|MG:{}",
        rec.assembly_type,
        rec.head_type,
        rec.drive_type,
        rec.eye_ring_rot,
        rec.size,
        q(rec.bolt_len),
        q(rec.grip_t),
        q(rec.cb_recess),
        rec.top_washer,
        rec.bottom_washer,
        rec.nut_type,
        rec.thread_mode,
        rec.pitch_series,
        rec.thread_hand,
        rec.property_class,
        rec.finish,
        if rec.include_chamfer { 1 } else { 0 },
        if rec.merge_set_body { 1 } else { 0 }
    )
}

/// 공유 마스터 컴포넌트의 브라우저 표시 이름을 생성합니다 (예: `IFX_M8x35_SOCKET_T20`).
pub(crate) fn master_component_name(rec: &FastenerRecord) -> String {
    let mut parts: Vec<String> = vec![
        format!("IFX_{}x{:.0}", rec.size, rec.bolt_len),
        rec.head_type.to_uppercase(),
    ];
    if matches!(rec.head_type.as_str(), "pan" | "truss" | "csk") && rec.drive_type != "phillips" {
        let drv = match rec.drive_type.as_str() {
            "slotted" => "SLOT",
            "hex_socket" => "HEXDRV",
            other => other,
        };
        parts.push(drv.to_uppercase());
    } else if rec.head_type == "set_screw" && rec.drive_type == "slotted" {
        parts.push("SLOT".to_string());
    }
    if rec.head_type == "eyebolt" && rec.eye_ring_rot == "90" {
        parts.push("R90".to_string());
    }
    if rec.assembly_type == "tapped" {
        parts.push("TAP".to_string());
    } else {
        parts.push(format!("T{:.0}", rec.grip_t.round()));
    }
    if rec.top_washer != "none" {
        let tw = match rec.top_washer.as_str() {
            "plain" => "TP",
            "large_plain" => "TLP",
            "spring" => "TS",
            "plain_spring" => "TPS",
            "large_plain_spring" => "TLPS",
            _ => "TW",
        };
        parts.push(tw.to_string());
    }
    if rec.assembly_type == "through" && rec.bottom_washer != "plain_spring" {
        let bw = match rec.bottom_washer.as_str() {
            "none" => "BN",
            "plain" => "BP",
            "large_plain" => "BLP",
            "spring" => "BS",
            "large_plain_spring" => "BLPS",
            _ => "BW",
        };
        parts.push(bw.to_string());
    }
    if rec.assembly_type == "through" && rec.nut_type != "type1" {
        parts.push(rec.nut_type.to_uppercase());
    }
    if rec.cb_recess > 0.1 {
        parts.push(format!("CB{:.0}", rec.cb_recess.round()));
    }
    if rec.thread_mode != "none" {
        parts.push(if rec.thread_mode == "full" { "THFULL".to_string() } else { "TH".to_string() });
    }
    if rec.pitch_series == "fine" {
        parts.push("FINE".to_string());
    }
    if rec.thread_hand == "left" {
        parts.push("LH".to_string());
    }
    if rec.property_class != "auto" {
        parts.push(format!("PC{}", rec.property_class.replace('.', "_")));
    }
    if rec.merge_set_body {
        parts.push("MERGED".to_string());
    }
    parts.join("_")
}

fn run_ifx(params_json: &str) -> Result<String, PluginError> {
    clear_tracked_features();
    // 실행당 `document.inspect {}`를 단 1회만 호출해 run_id · 활성 컨텍스트 · 바디 목록 · BBox 캐시를 통합 초기화
    let doc_snap = fetch_document_snapshot();
    let run_id = next_document_run_id_from_doc(doc_snap.as_ref());
    let p: IfxParams = serde_json::from_str(params_json)
        .map_err(|e| invalid_input("params", tr!(format!("입력 파라미터 오류: {e}"), format!("Invalid input parameters: {e}"))))?;

    let manual_spec: Option<&'static FastenerSpec> = if p.size.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(find_fastener(&p.size).ok_or_else(|| invalid_input("size", tr!(format!("지원하지 않는 규격: {}", p.size), format!("Unsupported nominal size: {}", p.size))))?)
    };

    let mut bbox_cache: BBoxCache = HashMap::new();
    let mut face_cache: HashMap<String, Vec<BodyFaceInfo>> = HashMap::new();
    let mut edge_cache: HashMap<String, Vec<BodyEdgeInfo>> = HashMap::new();
    let mut sketch_cache: HashMap<String, CachedSketchData> = HashMap::new();
    let mut body_names_cache: Option<Vec<String>> = None;
    populate_body_caches_from_doc(doc_snap.as_ref(), &mut body_names_cache, &mut bbox_cache);

    // 1. 대상 바디 및 상/하판 면 정보 수집 (model.faces 연동으로 경사면 법선·면 중심 정밀 확보)
    let top_info = p.top_face.first().map(|f| resolve_face_info(f, &mut face_cache));
    let bot_info = p.bottom_face.first().map(|f| resolve_face_info(f, &mut face_cache));
    let top_face_body = top_info.as_ref().and_then(|f| f.body_name.clone());

    let mut target_bodies: Vec<String> = Vec::new();
    for item in p
        .hole_edges
        .iter()
        .chain(p.flip_hole_edges.iter())
        .chain(p.top_face.iter())
        .chain(p.bottom_face.iter())
    {
        if let Some(b) = item.get("body").and_then(|v| v.as_str()) {
            let s = b.to_string();
            if !s.is_empty() && !target_bodies.contains(&s) {
                target_bodies.push(s);
            }
        }
    }

    // 2. 1번 칸 + 4번 개별 방향 전환 칸에서 체결 위치 통합 수집 (중복 시 반전 플래그만 토글)
    let mut placements = collect_placements_with_flips(
        &p.hole_edges,
        &p.flip_hole_edges,
        &p.face_pick_mode,
        &mut face_cache,
        &mut edge_cache,
        &mut sketch_cache,
    );

    let top_pt = top_info.as_ref().and_then(|f| f.point);
    let bot_pt = bot_info.as_ref().and_then(|f| f.point);

    let face_plane_axis: Option<Axis> = top_info
        .as_ref()
        .and_then(|f| f.flat_axis)
        .or_else(|| bot_info.as_ref().and_then(|f| f.flat_axis));

    let top_face_inward_axis: Option<(Axis, f64)> = top_info.as_ref().and_then(|f| f.inward_axis);

    // 시작 직후 또는 유효하지 않은 직선만 선택한 경우 오류 없이 안전하게 대기
    if placements.is_empty() && top_pt.is_none() {
        log::log(
            Level::Info,
            tr!(
                "[IFX] 체결할 원 스케치, 원통 서피스면, 원형 홀 모서리, 평면 클릭점 또는 꼭짓점을 선택해 주세요.",
                "[IFX] Please select a sketch circle, cylindrical face, circular hole edge, planar point, or vertex."
            ),
        );
        return Ok(json!({
            "status": "waiting_for_selection",
            "message": tr!(
                "원 스케치, 원통 서피스면, 원형 홀 모서리, 평면 클릭점 또는 꼭짓점을 선택하면 미리보기와 생성이 시작됩니다.",
                "Select a sketch circle, cylindrical face, circular hole edge, planar point, or vertex to start preview and placement."
            )
        })
        .to_string());
    }

    if placements.is_empty() {
        let top_centroid = top_info.as_ref().and_then(|f| f.bbox_mid);
        let (face_origin, face_kind) = if p.face_pick_mode == "click" {
            (top_pt.or(top_centroid).unwrap_or([0.0, 0.0, 0.0]), PlacementKind::PlanarPoint)
        } else {
            (top_centroid.or(top_pt).unwrap_or([0.0, 0.0, 0.0]), PlacementKind::PlanarCenter)
        };
        placements.push(ResolvedPlacement {
            kind: face_kind,
            origin: face_origin,
            detected_axis: top_face_inward_axis,
            detected_vec: top_info.as_ref().and_then(|f| f.inward_vec),
            flat_axis: face_plane_axis,
            cyl_span: None,
                detected_depth: None,
            click_point: top_pt,
            detected_diameter: None,
            body_name: top_face_body.clone(),
            owner_face_ref: p.top_face.first().cloned(),
            entity_tag: "FACE1".to_string(),
            indiv_flip: false,
            is_existing_cb_seat: false,
        });
    }

    let auto_filled_holes = expand_auto_fill_same_holes(&mut placements, &p);
    let pattern_expanded = expand_sketchless_pattern(&mut placements, &p);
    let stack_idx = HoleStackIndex::query();
    let mut multi_plate_stacks: usize = 0;
    let mut slots_detected: usize = 0;

    let is_set_screw = p.head_type == "set_screw";
    let is_eyebolt = p.head_type == "eyebolt";
    let is_dowel_pin = p.head_type == "dowel_pin";

    struct PlannedFastener {
        n: usize,
        pl_idx: usize,
        spec: &'static FastenerSpec,
        is_auto_rec: bool,
        top_w_t: f64,
        pos: [f64; 3],
        inward_vec: [f64; 3],
        axis: Axis,
        dir_sign: f64,
        axis_source: &'static str,
        grip_t: f64,
        cb_recess: f64,
        eff_cb_d: f64,
        far_cb_opt: Option<(f64, f64)>,
        bolt_len: f64,
        body_prefix: String,
        effective_targets: Vec<String>,
        rec: FastenerRecord,
        spec_key: String,
    }

    let mut planned: Vec<PlannedFastener> = Vec::with_capacity(placements.len());
    let mut created_sets: Vec<Value> = Vec::new();
    let prev_active = if p.use_component || p.cut_holes {
        active_component_path_from_doc(doc_snap.as_ref())
    } else {
        None
    };

    for (idx, pl) in placements.iter().enumerate() {
        let n = idx + 1;
        let (spec, is_auto_rec): (&'static FastenerSpec, bool) = if let Some(ms) = manual_spec {
            (ms, false)
        } else if let Some(dia) = pl.detected_diameter {
            let rec = recommend_fastener_by_diameter(dia, &p.assembly_type);
            (rec, true)
        } else {
            (find_fastener("M8").unwrap(), true)
        };

        let mut eff_top_washer = p.top_washer.clone();
        let mut eff_bot_washer = p.bottom_washer.clone();
        let mut top_w_mode_s = effective_top_washer_mode(&p.head_type, &eff_top_washer).to_string();
        let mut top_w_t = washer_stack_thickness(&top_w_mode_s, spec);

        // 1단계) 축(X/Y/Z) 확정
        //   - 원통 서피스면: 원통 자체 축 최우선
        //   - 평면 클릭점: 선택한 평면 자체 법선 축(또는 상판 평면) 최우선
        //   - 원 스케치 / 원형 모서리 / 꼭짓점: 상·하판 평면 법선 > 원 평면 축 > 기본 Z
        let axis: Axis = match pl.kind {
            PlacementKind::CylinderFace
            | PlacementKind::Counterbore
            | PlacementKind::PlanarCenter
            | PlacementKind::PlanarPoint
            | PlacementKind::EdgeAxis => pl
                .flat_axis
                .or_else(|| pl.detected_axis.map(|(a, _)| a))
                .or(face_plane_axis)
                .unwrap_or(Axis::Z),
            PlacementKind::Circle
            | PlacementKind::SketchPoint
            | PlacementKind::VertexPoint => face_plane_axis
                .or(pl.flat_axis)
                .or_else(|| pl.detected_axis.map(|(a, _)| a))
                .unwrap_or(Axis::Z),
        };
        let ax_i = axis.idx();

        let top_face_matches_axis = top_info
            .as_ref()
            .and_then(|f| f.flat_axis)
            .map(|fa| fa == axis)
            .unwrap_or(true);
        let eff_top_pt = if top_face_matches_axis { top_pt } else { None };
        let bot_face_matches_axis = bot_info
            .as_ref()
            .and_then(|f| f.flat_axis)
            .map(|fa| fa == axis)
            .unwrap_or(true);
        let eff_bot_pt = if bot_face_matches_axis { bot_pt } else { None };

        // 2단계) 시작점, 삽입 방향(base_sign), 체결 두께(grip_t) 확정
        let mut pos = pl.origin;
        let mut base_sign: f64 = -1.0;
        let mut grip_t: f64 = p.grip_thickness;
        let mut axis_source = tr!("기본 -Z", "Default -Z");

        if pl.kind == PlacementKind::CylinderFace {
            if let Some(d3) = pl.detected_depth {
                if d3 > 0.5 {
                    grip_t = d3;
                    axis_source = tr!("3D 원통 홀 내벽(깊이 자동)", "3D Cylinder Wall (Auto Depth)");
                }
            }
            if let Some((lo, hi)) = pl.cyl_span {
                if pl.detected_depth.is_none() {
                    grip_t = (hi - lo).abs().max(1.0);
                }
                // 상판만 선택된 경우 상판에 가까운 끝면을 시작점으로, 반대 끝면을 향해 삽입
                if let Some(tp) = eff_top_pt {
                    if (tp[ax_i] - hi).abs() <= (tp[ax_i] - lo).abs() {
                        pos[ax_i] = hi;
                        base_sign = -1.0;
                    } else {
                        pos[ax_i] = lo;
                        base_sign = 1.0;
                    }
                    axis_source = tr!("원통 서피스면 + 상판 기준", "Cylindrical Face + Top Face");
                } else if let Some((_, sgn)) = pl.detected_axis {
                    base_sign = sgn;
                    axis_source = tr!("원통 서피스면(축·깊이 자동)", "Cylindrical Face (Auto Axis/Depth)");
                }
            } else if let Some((_, sgn)) = pl.detected_axis {
                base_sign = sgn;
                axis_source = tr!("원통 서피스면 축", "Cylindrical Face Axis");
            }
            if let (Some(p_top), Some(p_bot)) = (eff_top_pt, eff_bot_pt) {
                let delta_a = p_bot[ax_i] - p_top[ax_i];
                if delta_a.abs() > 0.2 {
                    base_sign = if delta_a >= 0.0 { 1.0 } else { -1.0 };
                    grip_t = delta_a.abs();
                    axis_source = tr!("원통면 + 상판→하판 투영", "Cylinder + Top-to-Bottom Projection");
                }
            }
        } else if let (Some(p_top), Some(p_bot)) = (eff_top_pt, eff_bot_pt) {
            let delta_a = p_bot[ax_i] - p_top[ax_i];
            if delta_a.abs() > 0.2 {
                base_sign = if delta_a >= 0.0 { 1.0 } else { -1.0 };
                grip_t = delta_a.abs();
                axis_source = tr!("상판→하판 투영", "Top-to-Bottom Projection");
            }
        } else if let Some((_, t_sgn)) = top_face_inward_axis.filter(|(a, _)| *a == axis) {
            base_sign = t_sgn;
            axis_source = tr!("상판 법선", "Top Face Normal");
        } else if let Some((_, p_sgn)) = pl.detected_axis.filter(|(a, _)| *a == axis) {
            base_sign = p_sgn;
            axis_source = pl.kind.label();
        }

        // 상·하판이 모두 선택되지 않았고 원통면(자체 깊이 보유)이 아닌 경우, 바디 중심 방향으로 부호 자동 보정
        if !matches!(pl.kind, PlacementKind::CylinderFace | PlacementKind::EdgeAxis) && !(eff_top_pt.is_some() && eff_bot_pt.is_some()) {
            let owner_body = pl.body_name.as_deref().or(top_face_body.as_deref());
            if let Some(bname) = owner_body {
                if let Some(bbox) = resolve_body_bbox_cached(bname, &mut bbox_cache) {
                    let ref_pt = eff_top_pt.unwrap_or(pos);
                    if let Some(inward_sgn) = orient_sign_toward_body(axis, ref_pt, bbox) {
                        base_sign = inward_sgn;
                        axis_source = tr!("바디 중심 보정", "Body Center Orientation");
                    }
                }
            }
        }

        // =========================================================================
        // 3단계) 임의 경사면(3D) 포함 정확한 삽입 방향 단위 벡터(inward_vec) 계산
        //   - 1순위: 명시 선택한 상판(2번) 법선 (model.faces + inspect.measure)
        //   - 2순위: 원형 홀 / 면 선택 자체의 3D 법선
        //   - 3순위: 스케치 점 / 꼭짓점인 경우 `inspect.classify_points` + `model.faces` 평면 매칭으로 경사면 3D 각도 정밀 추출
        //   - 4순위: 하판(3번) 법선 또는 바디 BBox 면 법선 추론
        // =========================================================================
        let top_inward_vec = top_info.as_ref().and_then(|f| f.inward_vec);
        let bot_inward_vec = bot_info.as_ref().and_then(|f| f.inward_vec);
        let mut detected_owner_body: Option<String> = top_face_body.clone().or_else(|| pl.body_name.clone());

        let mut explicit_vec: Option<[f64; 3]> = if pl.kind == PlacementKind::EdgeAxis && pl.detected_vec.is_some() {
            pl.detected_vec
        } else {
            top_inward_vec.or(pl.detected_vec)
        };
        if pl.kind == PlacementKind::EdgeAxis && pl.detected_vec.is_some() {
            axis_source = tr!("모서리선 3D 축방향", "Edge 3D Axial Direction");
        } else if top_inward_vec.is_some() {
            axis_source = tr!("상판 3D 법선", "Top Face 3D Normal");
        } else if pl.detected_vec.is_some() && pl.kind == PlacementKind::SketchPoint {
            axis_source = tr!("스케치 평면 3D 법선", "Sketch Plane 3D Normal");
        } else if pl.detected_vec.is_some() && pl.kind == PlacementKind::VertexPoint {
            axis_source = tr!("꼭짓점 인접면 3D 법선", "Vertex Incident Face 3D Normal");
        } else if pl.detected_vec.is_some() && pl.kind == PlacementKind::Counterbore {
            axis_source = tr!("카운터보어 3D 축", "Counterbore 3D Axis");
        } else if pl.detected_vec.is_some() && pl.kind == PlacementKind::CylinderFace {
            axis_source = tr!("3D 원통 홀 개구부 판정", "3D Cylinder Open-Mouth");
        } else if pl.detected_vec.is_some()
            && matches!(pl.kind, PlacementKind::PlanarCenter | PlacementKind::PlanarPoint)
        {
            axis_source = tr!("선택 평면 3D 법선", "Selected Face 3D Normal");
        }

        // 평면·스케치 점·꼭짓점 등에서 아직 3D 경사 법선이 확보되지 않은 경우,
        // 홀 공백이 될 수 있는 centroid(`pos`) 대신 실제 클릭점(`pl.click_point`)을 우선 사용해 B-rep 법선 조회!
        if explicit_vec.is_none() {
            let probe_pt = top_pt.or(pl.click_point).unwrap_or(pos);
            if let Some((bname, inferred_n, src_lbl)) = infer_inclined_inward_normal_at_point(
                probe_pt,
                detected_owner_body.as_deref(),
                &mut body_names_cache,
                &mut bbox_cache,
                &mut face_cache,
            ) {
                if detected_owner_body.is_none() {
                    detected_owner_body = Some(bname);
                }
                explicit_vec = Some(inferred_n);
                axis_source = src_lbl;
            } else if let Some(bn) = bot_inward_vec {
                explicit_vec = Some(vec_neg(bn));
                axis_source = tr!("하판 3D 법선", "Bottom Face 3D Normal");
            }
        }

        let has_explicit_vec = explicit_vec.is_some();
        let mut inward_vec: [f64; 3] =
            explicit_vec.unwrap_or_else(|| axis_sign_to_vec(axis, base_sign));

        if let (Some(p_top), Some(p_bot)) = (top_pt, bot_pt) {
            let dv = [p_bot[0] - p_top[0], p_bot[1] - p_top[1], p_bot[2] - p_top[2]];
            let proj = vec_dot(dv, inward_vec);
            if proj.abs() > 0.2 {
                grip_t = proj.abs();
                if proj < 0.0 {
                    inward_vec = vec_neg(inward_vec);
                }
                axis_source = tr!("3D 상판→하판 투영", "3D Top-to-Bottom Projection");
            }
        } else {
            // 상판만 선택했거나 원·점·면·홀만 선택한 경우:
            // 1) 소속/인접 바디 확보 (BBox 조회 성공 여부와 무관하게 바디 이름을 확보)
            let ref_pt = top_info
                .as_ref()
                .and_then(|f| f.bbox_mid.or(f.point))
                .unwrap_or(pos);
            let owner_bbox_opt: Option<(String, BBox)> =
                if let Some(bname) = detected_owner_body.as_deref() {
                    resolve_body_bbox_cached(bname, &mut bbox_cache).map(|b| (bname.to_string(), b))
                } else {
                    find_nearest_body_bbox(ref_pt, &mut body_names_cache, &mut bbox_cache)
                };

            if detected_owner_body.is_none() {
                if let Some((ref bname, _)) = owner_bbox_opt {
                    detected_owner_body = Some(bname.clone());
                } else {
                    // BBox 미획득 시에도 문서 내 솔리드 바디에서 진입면/점유 일치 바디 탐색
                    let all_names = body_names_cache.get_or_insert_with(list_non_ifx_body_names).clone();
                    for cand_b in &all_names {
                        if orient_inward_from_entry_face(cand_b, pos, inward_vec, &mut face_cache).is_some()
                            || orient_inward_by_solid_occupancy(cand_b, pos, inward_vec, pl.detected_diameter).is_some()
                        {
                            detected_owner_body = Some(cand_b.clone());
                            break;
                        }
                    }
                }
            }

            if let Some(bname) = detected_owner_body.clone() {
                let mut oriented_by_solid = false;

                // 모서리선 축방향(EdgeAxis)과 개구부 판정이 완료된 원통 내벽(CylinderFace)만
                // 사전 정렬 유지 대상으로 보호합니다. (Counterbore와 평면은 반드시 솔리드 점유 검증으로 반전 방지!)
                let keep_pre_oriented = pl.detected_vec.is_some()
                    && matches!(
                        pl.kind,
                        PlacementKind::EdgeAxis | PlacementKind::CylinderFace
                    );

                if keep_pre_oriented {
                    oriented_by_solid = true;
                }

                // 평면 선택(PlanarCenter/PlanarPoint)은 홀 공백일 수 있는 면 중심(pos) 대신
                // 실제 클릭한 면 위 좌표(pl.click_point)에서 솔리드 점유·진입면을 검사합니다.
                let occ_probe_pt = if matches!(pl.kind, PlacementKind::PlanarCenter | PlacementKind::PlanarPoint) {
                    pl.click_point.unwrap_or(pos)
                } else {
                    pos
                };

                // (1순위) B-rep 실제 솔리드 내부 점유 검증 (`inspect.classify_points`):
                //        평면, 스케치 원, 원형 홀 모서리, 스케치 점, 꼭짓점 모두 실제 재료가 있는 쪽으로 100% 정렬!
                if !oriented_by_solid && top_inward_vec.is_none() {
                    let occ_dia = if matches!(pl.kind, PlacementKind::PlanarCenter | PlacementKind::PlanarPoint) {
                        None
                    } else {
                        pl.detected_diameter
                    };
                    if let Some((fixed_n, flipped)) =
                        orient_inward_by_solid_occupancy(&bname, occ_probe_pt, inward_vec, occ_dia)
                    {
                        inward_vec = fixed_n;
                        oriented_by_solid = true;
                        if flipped {
                            log::log(
                                Level::Info,
                                &tr!(
                                    format!("[IFX 솔리드 점유 보정] 바디={bname}, 내향 자동 반전 적용"),
                                    format!("[IFX Solid Occupancy] body={bname}, auto-flipped inward")
                                ),
                            );
                        }
                    }
                }

                // (2순위) 솔리드 점유 판정이 비결정적인 경우 진입 평면 외향 법선(-outward_normal) 사용
                if !oriented_by_solid && top_inward_vec.is_none() {
                    if let Some((entry_in_n, _)) =
                        orient_inward_from_entry_face(&bname, occ_probe_pt, inward_vec, &mut face_cache)
                    {
                        inward_vec = entry_in_n;
                        oriented_by_solid = true;
                        if matches!(pl.kind, PlacementKind::Circle | PlacementKind::PlanarCenter | PlacementKind::PlanarPoint) {
                            axis_source = tr!("진입면 3D 법선", "Entry Face 3D Normal");
                        }
                    }
                }

                // (3순위) 평면 매칭도 없는 경우(곡면 홀 모서리, 떠 있는 스케치, 미매칭 평면 등): 바디 BBox 중심 방향 보정
                if !oriented_by_solid
                    && (!has_explicit_vec
                        || matches!(
                            pl.kind,
                            PlacementKind::Circle | PlacementKind::PlanarCenter | PlacementKind::PlanarPoint
                        ))
                {
                    if let Some((_, bbox)) = owner_bbox_opt {
                        let bbox_probe = if matches!(pl.kind, PlacementKind::PlanarCenter | PlacementKind::PlanarPoint) {
                            occ_probe_pt
                        } else {
                            ref_pt
                        };
                        if !has_explicit_vec {
                            if let Some(face_n) = infer_face_inward_from_bbox(bbox_probe, bbox) {
                                inward_vec = face_n;
                                axis_source = tr!("바디 면 법선 추론", "Inferred Body Face Normal");
                            }
                        }
                        let (fixed_vec, dot_val, flipped) = orient_vec_toward_body(inward_vec, bbox_probe, bbox);
                        inward_vec = fixed_vec;
                        log::log(
                            Level::Info,
                            &tr!(
                                format!("[IFX 방향 보정] 바디={}, 내적={:.2}, 자동반전={}", bname, dot_val, flipped),
                                format!("[IFX Orientation] body={}, dot={:.2}, auto_flip={}", bname, dot_val, flipped)
                            ),
                        );
                    }
                }
            }
        }

        // 모든 배치 유형(스케치 점/원, 순정 홀·돌출 홀 모서리, 원통 내벽, 카운터보어, 평면 중심/클릭, 꼭짓점)이
        // 이미 B-rep 진입면의 내향 법선(-outward_normal = 판재 안쪽)으로 통일 정렬되므로
        // 추가 기본 반전(default_flip) 없이 사용자 반전 옵션(Flip / 4번 개별 반전)만 반영합니다.
        let effective_flip = p.flip_direction ^ pl.indiv_flip;
        if effective_flip {
            inward_vec = vec_neg(inward_vec);
        }

        // 상판이 선택되어 있으면 원 중심(pos)을 상판 평면 위로 법선 투영
        // (단, 기존 카운터보어 바닥 좌면에 안착된 경우는 좌면 위치를 유지하고 하판까지 남은 두께만 체결 두께로 계산!)
        if pl.is_existing_cb_seat {
            if let Some(bp) = bot_pt {
                let dv = [bp[0] - pos[0], bp[1] - pos[1], bp[2] - pos[2]];
                let rem = vec_dot(dv, inward_vec).abs();
                if rem > 0.5 {
                    grip_t = rem;
                }
            }
        } else if let Some(tp) = top_pt {
            let to_plane = [tp[0] - pos[0], tp[1] - pos[1], tp[2] - pos[2]];
            let shift = vec_dot(to_plane, inward_vec);
            pos = [
                pos[0] + shift * inward_vec[0],
                pos[1] + shift * inward_vec[1],
                pos[2] + shift * inward_vec[2],
            ];
        } else if pl.kind == PlacementKind::SketchPoint {
            // 오프셋 스케치 평면 위의 점이 경사면/평면 바깥쪽에 떠 있는 경우만 실제 B-rep 진입 표면으로 자동 스냅
            // (3D 바디 꼭짓점 `VertexPoint`는 선택한 꼭짓점 좌표 그대로 유지)
            if let Some(ref bname) = detected_owner_body {
                let faces = get_body_faces_cached(bname, &mut face_cache);
                let mut best_snap: Option<(f64, f64)> = None;
                for f in faces {
                    if f.is_cylindrical {
                        continue;
                    }
                    let (Some(fnorm), Some(fref)) = (f.normal, f.point.or(f.centroid)) else {
                        continue;
                    };
                    let denom = vec_dot(inward_vec, fnorm);
                    if denom.abs() < 0.985 {
                        continue;
                    }
                    let shift = vec_dot([fref[0] - pos[0], fref[1] - pos[1], fref[2] - pos[2]], fnorm) / denom;
                    let abs_s = shift.abs();
                    if abs_s <= 25.0 {
                        let out_bonus = if vec_dot(fnorm, vec_neg(inward_vec)) > 0.985 { 0.0 } else { 5.0 };
                        let score = abs_s + out_bonus;
                        if best_snap.as_ref().map(|(bs, _)| score < *bs).unwrap_or(true) {
                            best_snap = Some((score, shift));
                        }
                    }
                }
                if let Some((_, shift)) = best_snap {
                    if shift > 0.05 && shift <= 25.0 {
                        pos = [
                            pos[0] + shift * inward_vec[0],
                            pos[1] + shift * inward_vec[1],
                            pos[2] + shift * inward_vec[2],
                        ];
                    }
                }
            }
        }

        let (axis, dir_sign) = Axis::from_vector(inward_vec)
            .unwrap_or((axis, if effective_flip { -base_sign } else { base_sign }));
        let _surface_a = pos[axis.idx()];

        // 원·스케치 점만 단독 선택해 target_bodies가 비어 있을 때도 가장 가까운 대상 바디를 자동 탐색해 홀·카운터보어 가공 지원
        let mut effective_targets: Vec<String> = target_bodies.clone();
        if let Some(ref b) = pl.body_name {
            if !b.is_empty() && !effective_targets.contains(b) {
                effective_targets.push(b.clone());
            }
        }

        // SolidCraft v0.71.0 `inspect.hole_stacks` 연동: 다판(2/3/4겹) 자동 그립 합산 + 장공(Slot) 큰와셔 자동 승격
        if let Some(st) = stack_idx.match_placement(pos, inward_vec) {
            if let Some(st_grip) = st.grip_mm.filter(|g| *g > 0.5) {
                if st.layer_count >= 2 && !(top_pt.is_some() && bot_pt.is_some()) {
                    grip_t = st_grip;
                    axis_source = tr!("다판 홀 스택 자동 합산", "Multi-Plate Hole Stack Auto-Grip");
                    for lb in &st.layer_bodies {
                        if !lb.is_empty() && !effective_targets.contains(lb) {
                            effective_targets.push(lb.clone());
                        }
                    }
                    multi_plate_stacks += 1;
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 다판 스택] 세트 #{n}: {}겹 판재 자동 인식 -> 총 그립 두께 {:.2}mm ({:?})",
                                st.layer_count, grip_t, st.layer_bodies
                            ),
                            format!(
                                "[IFX Multi-Plate Stack] Set #{n}: {} layers detected -> total grip {:.2}mm ({:?})",
                                st.layer_count, grip_t, st.layer_bodies
                            )
                        ),
                    );
                }
            }
            if st.is_slot {
                slots_detected += 1;
                if p.auto_slot_large_washer && !is_set_screw && !is_dowel_pin && p.head_type != "csk" {
                    eff_top_washer = match eff_top_washer.as_str() {
                        "none" | "plain" => "large_plain".to_string(),
                        "spring" | "plain_spring" => "large_plain_spring".to_string(),
                        other => other.to_string(),
                    };
                    if p.assembly_type == "through" {
                        eff_bot_washer = match eff_bot_washer.as_str() {
                            "none" | "plain" => "large_plain".to_string(),
                            "spring" | "plain_spring" => "large_plain_spring".to_string(),
                            other => other.to_string(),
                        };
                    }
                    top_w_mode_s = effective_top_washer_mode(&p.head_type, &eff_top_washer).to_string();
                    top_w_t = washer_stack_thickness(&top_w_mode_s, spec);
                    log::log(
                        Level::Info,
                        &tr!(
                            format!("[IFX 장공 감지] 세트 #{n}: 장공(Obround Slot) 감지 -> JIS B 1256 큰평와셔 자동 승격"),
                            format!("[IFX Slot Detected] Set #{n}: Obround slot detected -> auto-upgraded to JIS B 1256 Large Plain Washer")
                        ),
                    );
                }
            }
        }
        if p.cut_holes && effective_targets.is_empty() {
            if let Some(ref bname) = detected_owner_body {
                effective_targets.push(bname.clone());
                log::log(
                    Level::Info,
                    &tr!(format!("[IFX 자동 대상 탐색] 세트 #{n}: 스케치 인접 바디 `{bname}`를 절삭 대상으로 자동 지정"), format!("[IFX Auto Target] Set #{n}: auto-selected nearest body `{bname}` for hole cutting")),
                );
            } else if let Some((bname, _)) =
                find_nearest_body_bbox(pos, &mut body_names_cache, &mut bbox_cache)
            {
                effective_targets.push(bname.clone());
                log::log(
                    Level::Info,
                    &tr!(format!("[IFX 자동 대상 탐색] 세트 #{n}: 인접 바디 `{bname}`를 절삭 대상으로 자동 지정"), format!("[IFX Auto Target] Set #{n}: auto-selected adjacent body `{bname}` for hole cutting")),
                );
            } else {
                let all_bodies = body_names_cache.get_or_insert_with(list_non_ifx_body_names);
                if let Some(first_b) = all_bodies.first() {
                    effective_targets.push(first_b.clone());
                    log::log(
                        Level::Info,
                        &tr!(format!("[IFX 자동 대상 탐색] 세트 #{n}: 문서 솔리드 바디 `{first_b}`를 절삭 대상으로 자동 지정"), format!("[IFX Auto Target] Set #{n}: auto-selected document body `{first_b}` for hole cutting")),
                    );
                }
            }
        }

        let (cb_recess, eff_cb_d) = if (p.head_type == "socket" || p.head_type == "low")
            && p.cut_holes
            && p.cut_counterbore
            && !pl.is_existing_cb_seat
            && !effective_targets.is_empty()
        {
            let c = calc_counterbore_spec(
                spec,
                &p.head_type,
                &top_w_mode_s,
                p.cb_dia_extra,
                p.cb_depth_extra,
                bot_pt.is_some(),
                grip_t,
            );
            log::log(
                Level::Info,
                &tr!(
                    format!(
                        "[IFX 카운터보어] 세트 #{}: {} ({}) -> 지름 Ø{:.1}mm(표준 {:.1}+여유 {:.1}) × 깊이 {:.1}mm(표준 {:.1}+와셔 {:.1}+여유 {:.1}{})",
                        n, spec.name, c.washer_label, c.final_d, c.base_d, c.dia_extra,
                        c.final_h, c.base_h, c.top_w_t, c.depth_extra,
                        if c.clamped { ", 하판두께제한" } else { "" }
                    ),
                    format!(
                        "[IFX Counterbore] Set #{}: {} ({}) -> Dia Ø{:.1}mm (std {:.1}+{:.1}) x Depth {:.1}mm (std {:.1}+W{:.1}+{:.1}{})",
                        n, spec.name, c.washer_label, c.final_d, c.base_d, c.dia_extra,
                        c.final_h, c.base_h, c.top_w_t, c.depth_extra,
                        if c.clamped { ", clamped" } else { "" }
                    )
                ),
            );
            (c.final_h, c.final_d)
        } else {
            if (p.head_type == "socket" || p.head_type == "low") && p.cut_counterbore && effective_targets.is_empty() {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 카운터보어 생략] 세트 #{n}: cut_holes={}, 절삭 대상 바디를 찾지 못했습니다.", p.cut_holes),
                        format!("[IFX Counterbore Skipped] Set #{n}: cut_holes={}, no target body found.", p.cut_holes)
                    ),
                );
            }
            (0.0, spec.cb_d)
        };

        // SolidCraft v0.71.0 양면 카운터보어(`far`): 관통 체결 시 반대쪽 너트/와셔 매립용 자리파기 계산
        let far_cb_opt: Option<(f64, f64)> = if p.cut_far_counterbore
            && p.cut_holes
            && p.assembly_type == "through"
            && !is_set_screw
            && !is_dowel_pin
            && !effective_targets.is_empty()
        {
            let bot_w_t = washer_stack_thickness(&eff_bot_washer, spec);
            let nut_h_v = nut_height(&p.nut_type, spec);
            let far_d = (spec.nut_s * 1.155 + 3.0).max(spec.pw_od + 2.0).max(spec.cb_d_pw);
            let max_far_h = (grip_t - cb_recess - 2.5).max(0.0);
            let req_far_h = (nut_h_v + bot_w_t + 1.5).min(max_far_h);
            if req_far_h > 0.5 {
                log::log(
                    Level::Info,
                    &tr!(
                        format!("[IFX 양면 카운터보어] 세트 #{n}: 반대면 너트 매립 Ø{far_d:.1} × 깊이 {req_far_h:.1}mm"),
                        format!("[IFX Far Counterbore] Set #{n}: Far-side nut pocket Ø{far_d:.1} x depth {req_far_h:.1}mm")
                    ),
                );
                Some((far_d, req_far_h))
            } else {
                None
            }
        } else {
            None
        };
        let eff_grip_t = if let Some((_, fh)) = far_cb_opt {
            (grip_t - fh).max(2.0)
        } else {
            grip_t
        };

        let bolt_len = compute_bolt_len(
            spec,
            &p.assembly_type,
            &p.head_type,
            &p.length_mode,
            p.manual_length,
            eff_grip_t,
            cb_recess,
            &eff_top_washer,
            &eff_bot_washer,
            &p.nut_type,
            p.tap_depth_factor,
        );

        // 고유 식별자 생성
        let body_prefix = if is_auto_rec {
            format!("IFX_{}x{:.0}_AUTO_{}", spec.name, bolt_len, pl.entity_tag)
        } else {
            format!("IFX_{}x{:.0}_{}", spec.name, bolt_len, pl.entity_tag)
        };

        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX 3D 축 판별] 세트 #{}: 유형={}, 벡터=({:.3},{:.3},{:.3}), 근거={}, 두께={:.2}mm",
                    n, pl.kind.label(), inward_vec[0], inward_vec[1], inward_vec[2], axis_source, eff_grip_t
                ),
                format!(
                    "[IFX 3D Axis] Set #{}: kind={}, vec=({:.3},{:.3},{:.3}), source={}, grip={:.2}mm",
                    n, pl.kind.label(), inward_vec[0], inward_vec[1], inward_vec[2], axis_source, eff_grip_t
                )
            ),
        );

        let rec = FastenerRecord {
            origin: pos,
            axis: axis.code().to_string(),
            dir_sign,
            grip_t: eff_grip_t,
            cb_recess,
            assembly_type: p.assembly_type.clone(),
            head_type: p.head_type.clone(),
            drive_type: p.drive_type.clone(),
            eye_ring_rot: p.eye_ring_rot.clone(),
            size: spec.name.to_string(),
            length_mode: p.length_mode.clone(),
            manual_length: p.manual_length,
            bolt_len,
            top_washer: eff_top_washer,
            bottom_washer: eff_bot_washer,
            nut_type: p.nut_type.clone(),
            tap_depth_factor: p.tap_depth_factor,
            thread_mode: p.thread_mode.clone(),
            pitch_series: p.pitch_series.clone(),
            thread_hand: p.thread_hand.clone(),
            property_class: p.property_class.clone(),
            finish: p.finish.clone(),
            include_chamfer: p.include_chamfer,
            merge_set_body: p.merge_set_body,
            group_timeline: p.group_timeline,
            entity_tag: pl.entity_tag.clone(),
            flip_u: p.flip_u,
            flip_v: p.flip_v,
            dir_vec: Some(inward_vec),
            spec_key: None,
            lib_path: None,
            lib_config: None,
            builtin_family: None,
            linked_aux_occs: Vec::new(),
            part_pose: None,
            part_source: Some(p.part_source.clone()),
            instances: HashMap::new(),
        };
        let mut rec = rec;
        let spec_key = compute_spec_key(&rec);
        rec.spec_key = Some(spec_key.clone());

        planned.push(PlannedFastener {
            n,
            pl_idx: idx,
            spec,
            is_auto_rec,
            top_w_t,
            pos,
            inward_vec,
            axis,
            dir_sign,
            axis_source,
            grip_t: eff_grip_t,
            cb_recess,
            eff_cb_d,
            far_cb_opt,
            bolt_len,
            body_prefix,
            effective_targets,
            rec,
            spec_key,
        });
    }

    // =========================================================================
    // [1단계] 대상 바디 홀·카운터보어·블라인드 탭 일괄 가공 (원래 활성 컨텍스트에서 선행 실행)
    //         -> IFX_Fasteners 서브어셈블리와 작성 컨텍스트를 완전히 분리하고 홀만 단일 폴더로 묶음
    // =========================================================================
    let mut hole_folder_id: Option<u64> = None;
    if p.cut_holes {
        clear_tracked_features();
        for pf in &planned {
            let n = pf.n;
            let pl = &placements[pf.pl_idx];
            let spec = pf.spec;
            let top_w_t = pf.top_w_t;
            let pos = pf.pos;
            let inward_vec = pf.inward_vec;
            let grip_t = pf.grip_t;
            let cb_recess = pf.cb_recess;
            let eff_cb_d = pf.eff_cb_d;
            let bolt_len = pf.bolt_len;
            let effective_targets = &pf.effective_targets;
            // (A) 대상 바디 홀·카운터보어 절삭 (직교 ±X/±Y/±Z면은 직접 절삭, 경사면은 4×4 행렬 3D 툴 절삭)
            if p.cut_holes && !effective_targets.is_empty() {
                let ortho_axis_opt: Option<(Axis, f64)> = if inward_vec[2].abs() > 0.999 {
                    Some((Axis::Z, if inward_vec[2] >= 0.0 { 1.0 } else { -1.0 }))
                } else if inward_vec[0].abs() > 0.999 {
                    Some((Axis::X, if inward_vec[0] >= 0.0 { 1.0 } else { -1.0 }))
                } else if inward_vec[1].abs() > 0.999 {
                    Some((Axis::Y, if inward_vec[1] >= 0.0 { 1.0 } else { -1.0 }))
                } else {
                    None
                };
                // 루트 바디 모드(`use_component == false`)의 `flip_u`/`flip_v` 보정을 홀 절삭 좌표에도 동일 적용
                let cut_pos = if !p.use_component {
                    if let Some((cut_ax, _)) = ortho_axis_opt {
                        apply_flip_uv(pos, cut_ax, p.flip_u, p.flip_v)
                    } else {
                        pos
                    }
                } else {
                    pos
                };
                let hole_uid = format!("IFX_R{}_S{}_{}_{}_H", run_id, n, pl.entity_tag, coord_tag(cut_pos));
                let cb_param = if (p.head_type == "socket" || p.head_type == "low") && p.cut_counterbore && cb_recess > 0.1 {
                    Some((eff_cb_d, cb_recess))
                } else {
                    None
                };
                let is_multi_body_tapped = p.assembly_type == "tapped"
                    && effective_targets.len() >= 2
                    && top_face_body.is_some();
                let csk_param = if p.head_type == "csk" {
                    // 단일 바디 탭 체결은 탭 드릴 지름 기준, 관통/상판 클리어런스는 관통홀 지름 기준으로 90° 카운터싱크 단차 제거
                    let base_d = if p.assembly_type == "tapped" && !is_multi_body_tapped {
                        spec.tap_drill
                    } else {
                        spec.hole_clear
                    };
                    let csk_h = (spec.csk_hole_d - base_d) / 2.0;
                    if csk_h > 0.1 {
                        Some((base_d / 2.0, spec.csk_hole_d / 2.0, csk_h))
                    } else {
                        None
                    }
                } else {
                    None
                };

                // 탭 체결 블라인드 홀 깊이 및 118° 드릴 선단 높이 계산
                let bolt_reach = if p.head_type == "csk" || is_set_screw || is_eyebolt {
                    bolt_len
                } else {
                    (cb_recess - top_w_t + bolt_len).max(cb_recess + spec.d * p.tap_depth_factor)
                };
                let is_blind_tap = p.assembly_type == "tapped" && p.tap_hole_depth_mode == "blind";
                let blind_tap_depth = bolt_reach + (2.5 * spec.pitch).max(1.5);
                let tap_tip_h = if is_blind_tap && p.tap_drill_tip {
                    (spec.tap_drill * 0.5) / 59.0_f64.to_radians().tan()
                } else {
                    0.0
                };
                if is_blind_tap {
                    log::log(
                        Level::Info,
                        &tr!(
                            format!(
                                "[IFX 블라인드 탭 홀] 세트 #{n}: Ø{:.2}mm × 깊이 {:.1}mm (+118° 팁 {:.2}mm)",
                                spec.tap_drill, blind_tap_depth, tap_tip_h
                            ),
                            format!(
                                "[IFX Blind Tap Hole] Set #{n}: Ø{:.2}mm x depth {:.1}mm (+118 deg tip {:.2}mm)",
                                spec.tap_drill, blind_tap_depth, tap_tip_h
                            )
                        ),
                    );
                }

                if let Some((cut_ax, cut_sign)) = ortho_axis_opt {
                    let c_idx = cut_ax.idx();
                    let a_at_cut = |s: f64| -> f64 { cut_pos[c_idx] + cut_sign * s };
                    let cut_drill_tip_ortho = |targets_slice: &[String], depth_end: f64, tip_label: &str| -> Result<(), PluginError> {
                        if tap_tip_h > 0.1 {
                            let (r_min, r_max) = if cut_sign < 0.0 {
                                (0.05, spec.tap_drill * 0.5)
                            } else {
                                (spec.tap_drill * 0.5, 0.05)
                            };
                            make_cone_axis(
                                cut_ax,
                                cut_pos,
                                a_at_cut(depth_end - 0.05),
                                a_at_cut(depth_end + tap_tip_h),
                                r_min,
                                r_max,
                                "cut",
                                targets_slice,
                                tip_label,
                            )?;
                        }
                        Ok(())
                    };

                    // 1차 고속 경로: SolidCraft v0.71.0 네이티브 `solid.hole` (1회 호출 + 양면 카운터보어 + 세목/왼나사/공차등급 + 코스메틱 나사선)
                    let eff_tap_d = tap_drill_for_pitch(spec, &p.pitch_series);
                    let eff_clear_d = if is_dowel_pin { spec.d } else { spec.hole_clear };
                    let thread_desig = thread_designation_str(spec, &p.pitch_series);
                    let t_class_opt = Some(p.thread_class.as_str());
                    let t_hand_opt = Some(p.thread_hand.as_str());

                    let mut native_hole_done = false;
                    if is_dowel_pin {
                        native_hole_done = try_native_solid_hole(
                            cut_pos,
                            inward_vec,
                            eff_clear_d,
                            None,
                            None,
                            None,
                            if p.assembly_type == "tapped" { Some(bolt_len) } else { None },
                            false,
                            None,
                            None,
                            None,
                            false,
                            effective_targets,
                            &format!("{hole_uid} DowelH7Hole"),
                        );
                    } else if p.assembly_type == "tapped" && effective_targets.len() >= 2 {
                        if let Some(ref tb) = top_face_body {
                            let upper = [tb.clone()];
                            let lower: Vec<String> = effective_targets.iter().filter(|b| *b != tb).cloned().collect();
                            let up_ok = try_native_solid_hole(
                                cut_pos,
                                inward_vec,
                                eff_clear_d,
                                None,
                                None,
                                None,
                                None,
                                false,
                                cb_param,
                                csk_param,
                                None,
                                false,
                                &upper,
                                &format!("{hole_uid} ClearHole"),
                            );
                            let low_ok = if lower.is_empty() {
                                true
                            } else {
                                try_native_solid_hole(
                                    cut_pos,
                                    inward_vec,
                                    eff_tap_d,
                                    Some(thread_desig.as_str()),
                                    t_class_opt,
                                    t_hand_opt,
                                    if is_blind_tap { Some(blind_tap_depth) } else { None },
                                    p.tap_drill_tip,
                                    None,
                                    None,
                                    None,
                                    is_blind_tap,
                                    &lower,
                                    &format!("{hole_uid} TapHole"),
                                )
                            };
                            native_hole_done = up_ok && low_ok;
                        }
                    } else if p.assembly_type == "tapped" {
                        native_hole_done = try_native_solid_hole(
                            cut_pos,
                            inward_vec,
                            eff_tap_d,
                            Some(thread_desig.as_str()),
                            t_class_opt,
                            t_hand_opt,
                            if is_blind_tap { Some(blind_tap_depth) } else { None },
                            p.tap_drill_tip,
                            cb_param,
                            csk_param,
                            None,
                            false,
                            effective_targets,
                            &format!("{hole_uid} TapHole"),
                        );
                    } else {
                        native_hole_done = try_native_solid_hole(
                            cut_pos,
                            inward_vec,
                            eff_clear_d,
                            None,
                            None,
                            None,
                            None,
                            false,
                            cb_param,
                            csk_param,
                            pf.far_cb_opt,
                            false,
                            effective_targets,
                            &format!("{hole_uid} Hole"),
                        );
                    }

                    // 2차 폴백 경로: 기존 실린더/원뿔 절삭 (다중 비공면·특수 형상)
                    if !native_hole_done {
                        let mut cb_csk_targets: Vec<String> = effective_targets.clone();
                        if p.assembly_type == "tapped" && effective_targets.len() >= 2 {
                            if let Some(ref tb) = top_face_body {
                                let upper = [tb.clone()];
                                cb_csk_targets = upper.to_vec();
                                let lower: Vec<String> = effective_targets.iter().filter(|b| *b != tb).cloned().collect();
                                let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(grip_t + 2.0), spec.hole_clear, "cut", None, Some(&upper), &format!("{hole_uid} ClearHole"))?;
                                if !lower.is_empty() {
                                    let tap_end = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) + 2.0 };
                                    let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(tap_end), spec.tap_drill, "cut", None, Some(&lower), &format!("{hole_uid} TapHole"))?;
                                    if is_blind_tap {
                                        cut_drill_tip_ortho(&lower, tap_end, &format!("{hole_uid} TapTip"))?;
                                    }
                                }
                            } else {
                                let tap_end = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) + 2.0 };
                                let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(tap_end), spec.tap_drill, "cut", None, Some(effective_targets), &format!("{hole_uid} Hole"))?;
                                if is_blind_tap {
                                    cut_drill_tip_ortho(effective_targets, tap_end, &format!("{hole_uid} TapTip"))?;
                                }
                            }
                        } else if p.assembly_type == "tapped" {
                            let tap_end = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) + 2.0 };
                            let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(tap_end), spec.tap_drill, "cut", None, Some(effective_targets), &format!("{hole_uid} Hole"))?;
                            if is_blind_tap {
                                cut_drill_tip_ortho(effective_targets, tap_end, &format!("{hole_uid} TapTip"))?;
                            }
                        } else {
                            let cut_depth = grip_t.max(bolt_len);
                            let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(cut_depth + 2.0), spec.hole_clear, "cut", None, Some(effective_targets), &format!("{hole_uid} Hole"))?;
                        }

                        if let Some((cb_d, cb_depth)) = cb_param {
                            let _ = make_cyl_axis(cut_ax, cut_pos, a_at_cut(-2.0), a_at_cut(cb_depth), cb_d, "cut", None, Some(&cb_csk_targets), &format!("{hole_uid} CBore"))?;
                        } else if let Some((r_bot, r_top, csk_h)) = csk_param {
                            // 표면 바깥 0.5mm 오프셋으로 공면(Coplanar) Boolean 슬리버 방지 (90° 원뿔이므로 반경 +0.5mm 확장)
                            let lead = 0.5;
                            let r_top_ext = r_top + lead;
                            let (r_min, r_max) = if cut_sign < 0.0 { (r_bot, r_top_ext) } else { (r_top_ext, r_bot) };
                            make_cone_axis(cut_ax, cut_pos, a_at_cut(-lead), a_at_cut(csk_h), r_min, r_max, "cut", &cb_csk_targets, &format!("{hole_uid} CSK"))?;
                        }
                    }
                } else {
                    // 비직교 경사면: 경사면 직접 스케치 돌출 절삭 우선 실행, 실패한 단계(메인 홀 / CB·CSK)만 선택적으로 3D 툴 폴백
                    let top_raw_ref = p.top_face.first().or(pl.owner_face_ref.as_ref());
                    let mut cut_targets_3d =
                        |sub_targets: &[String], h_d: f64, h_dep: f64, blind_flag: bool, tip_h_val: f64, cb_p: Option<(f64, f64)>, csk_p: Option<(f64, f64, f64)>, sub_uid: &str| {
                            let mut fb_both: Vec<String> = Vec::new();
                            let mut fb_main_only: Vec<String> = Vec::new();
                            let mut fb_cb_only: Vec<String> = Vec::new();
                            for (ti, tb_t) in sub_targets.iter().enumerate() {
                                let t_uid = format!("{sub_uid}_{}", ti + 1);
                                let (main_ok, cb_ok) = cut_hole_on_inclined_face_native(
                                    cut_pos,
                                    inward_vec,
                                    h_d,
                                    h_dep,
                                    blind_flag,
                                    tip_h_val,
                                    cb_p,
                                    csk_p,
                                    tb_t,
                                    top_raw_ref,
                                    &mut face_cache,
                                    &t_uid,
                                );
                                match (main_ok, cb_ok) {
                                    (true, true) => {}
                                    (false, false) => fb_both.push(tb_t.clone()),
                                    (false, true) => fb_main_only.push(tb_t.clone()),
                                    (true, false) => fb_cb_only.push(tb_t.clone()),
                                }
                            }
                            if !fb_both.is_empty() {
                                let _ = cut_hole_3d_tool_component(
                                    cut_pos,
                                    inward_vec,
                                    h_d,
                                    h_dep,
                                    blind_flag,
                                    tip_h_val,
                                    cb_p,
                                    csk_p,
                                    &fb_both,
                                    prev_active.as_ref(),
                                    sub_uid,
                                );
                            }
                            if !fb_main_only.is_empty() {
                                let _ = cut_hole_3d_tool_component(
                                    cut_pos,
                                    inward_vec,
                                    h_d,
                                    h_dep,
                                    blind_flag,
                                    tip_h_val,
                                    None,
                                    None,
                                    &fb_main_only,
                                    prev_active.as_ref(),
                                    &format!("{sub_uid}_M"),
                                );
                            }
                            if !fb_cb_only.is_empty() {
                                let _ = cut_hole_3d_tool_component(
                                    cut_pos,
                                    inward_vec,
                                    0.0,
                                    0.0,
                                    false,
                                    0.0,
                                    cb_p,
                                    csk_p,
                                    &fb_cb_only,
                                    prev_active.as_ref(),
                                    &format!("{sub_uid}_C"),
                                );
                            }
                        };

                    if p.assembly_type == "tapped" && effective_targets.len() >= 2 {
                        if let Some(ref tb) = top_face_body {
                            let upper = [tb.clone()];
                            let lower: Vec<String> = effective_targets.iter().filter(|b| *b != tb).cloned().collect();
                            cut_targets_3d(&upper, spec.hole_clear, grip_t, false, 0.0, cb_param, csk_param, &format!("{hole_uid}_U"));
                            if !lower.is_empty() {
                                let tap_dep = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) };
                                cut_targets_3d(&lower, spec.tap_drill, tap_dep, is_blind_tap, tap_tip_h, None, None, &format!("{hole_uid}_L"));
                            }
                        } else {
                            let tap_dep = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) };
                            cut_targets_3d(effective_targets, spec.tap_drill, tap_dep, is_blind_tap, tap_tip_h, cb_param, csk_param, &hole_uid);
                        }
                    } else if p.assembly_type == "tapped" {
                        let tap_dep = if is_blind_tap { blind_tap_depth } else { grip_t.max(bolt_reach) };
                        cut_targets_3d(effective_targets, spec.tap_drill, tap_dep, is_blind_tap, tap_tip_h, cb_param, csk_param, &hole_uid);
                    } else {
                        let cut_depth = grip_t.max(bolt_len);
                        cut_targets_3d(effective_targets, spec.hole_clear, cut_depth, false, 0.0, cb_param, csk_param, &hole_uid);
                    }
                }
            }

        }
        let hole_tracked = take_tracked_features();
        if p.group_timeline && hole_tracked.len() >= 2 {
            let is_contiguous = hole_tracked.windows(2).all(|w| w[1] == w[0] + 1);
            if is_contiguous {
                let first_sz = planned.first().map(|pf| pf.spec.name).unwrap_or("M8");
                let h_folder_name = tr!(
                    format!("IFX Holes {} ({}개)", first_sz, planned.len()),
                    format!("IFX Holes {} (x{})", first_sz, planned.len())
                );
                if let Ok(res) = run_cmd(
                    "timeline.group",
                    json!({ "features": hole_tracked, "name": h_folder_name }),
                ) {
                    hole_folder_id = res.get("folder").and_then(|v| v.as_u64());
                    log::log(
                        Level::Info,
                        &tr!(
                            format!("[IFX] 홀 피처 타임라인 폴더 묶기 완료: {}", h_folder_name),
                            format!("[IFX] Hole features grouped into timeline folder: {}", h_folder_name)
                        ),
                    );
                }
            }
        }
    }

    // =========================================================================
    // [2단계] IFX_Fasteners 서브어셈블리 + 동일 규격 공유 인스턴스(occurrence.copy) 일괄 배치
    //         -> component.list 1회 공유, 파라메트릭 마스터 캐시 지연 초기화, 메타데이터 배치 일괄 저장!
    // =========================================================================
    clear_tracked_features();
    let in_preview = is_preview_mode();
    let existing_comps: Vec<Value> = if p.use_component && !in_preview {
        let mut v: Vec<Value> = Vec::new();
        if let Ok(list_res) = run_cmd("component.list", json!({})) {
            collect_components_recursive(&list_res, 0, &mut v);
        }
        v
    } else {
        Vec::new()
    };
    let subasm = if p.use_component && !in_preview {
        find_or_create_ifx_subassembly_with_comps(prev_active.as_ref(), Some(&existing_comps))
    } else {
        None
    };
    let subasm_occ_id = subasm.as_ref().and_then(|s| s.occ_id);
    // 하이브리드 표준품 배치 시 불필요한 전체 component.metadata 스캔을 피하기 위해 파라메트릭 마스터 캐시는 지연 초기화
    let mut master_cache_opt: Option<HashMap<String, MasterCompRef>> = None;

    let requested_part_source = PartSourceMode::from_str(&p.part_source);
    // 미리보기(Preview)에서는 SolidCraft가 file 권한·폴더 권한을 차단하므로
    // file 그룹 명령(parts.insert / component.insert_design)과 기존 메타데이터 스캔을 건너뛰고 즉시 3D 미리보기 렌더링!
    let part_source_mode = if in_preview && requested_part_source != PartSourceMode::Parametric {
        PartSourceMode::Parametric
    } else {
        requested_part_source
    };
    let mut hybrid_ctx = HybridLibraryContext::new(part_source_mode);
    if !in_preview {
        hybrid_ctx.preload_existing_parts_from_comps(subasm_occ_id, Some(&existing_comps));
    }
    let mut meta_batch = PendingMetaBatch::new();
    let mut moved_any_occurrence = false;
    let mut shared_reuse_count: usize = 0;
    let mut builtin_placed_total: usize = 0;
    let mut family_placed_total: usize = 0;
    struct PendingJoint {
        host_occ: u64,
        bolt_occ: u64,
        aux_occs: Vec<u64>,
        seat_pt: [f64; 3],
        inward: [f64; 3],
        name: String,
    }
    let mut pending_joints: Vec<PendingJoint> = Vec::new();
    let mut mechanics_warnings_all: Vec<String> = Vec::new();
    let mut last_mech_summary: Option<Value> = None;

    for pf in &planned {
        let n = pf.n;
        let pl = &placements[pf.pl_idx];
        let spec = pf.spec;
        let is_auto_rec = pf.is_auto_rec;
        let pos = pf.pos;
        let inward_vec = pf.inward_vec;
        let axis = pf.axis;
        let dir_sign = pf.dir_sign;
        let axis_source = pf.axis_source;
        let grip_t = pf.grip_t;
        let mut bolt_len = pf.bolt_len;
        let body_prefix = &pf.body_prefix;
        let rec = &pf.rec;

        let mut reused_master = false;
        let mut bolt_body_out = String::new();
        let mut aux_bodies_out: Vec<String> = Vec::new();
        let mut uid_out = String::new();
        let mut placed_bolt_occ_id: Option<u64> = None;
        let mut placed_aux_occ_ids: Vec<u64> = Vec::new();

        // (B-0) 하이브리드 표준 부품 모드 (SolidCraft 내장 표준품 + `.sc` 패밀리 테이블 라이브러리)
        //       -> 스케치·돌출 피처 0개로 볼트·와셔·너트를 개별 어셈블리 표준품으로 조립 배치!
        if p.use_component && !p.merge_set_body && part_source_mode != PartSourceMode::Parametric {
            if let Some(hyb) = hybrid_ctx.try_place_fastener_set(
                rec,
                spec,
                pos,
                inward_vec,
                run_id,
                subasm.as_ref(),
                prev_active.as_ref(),
            ) {
                reused_master = true;
                if hyb.moved_any {
                    moved_any_occurrence = true;
                }
                shared_reuse_count += hyb.reused_count;
                builtin_placed_total += hyb.builtin_count;
                family_placed_total += hyb.family_count;

                let aux_list = build_linked_aux_list(&hyb.aux_parts);
                let mut rec_with_src = rec.clone();
                if let Some(al) = hyb.bolt_part.actual_len {
                    if (al - rec_with_src.bolt_len).abs() > 0.05 {
                        rec_with_src.bolt_len = al;
                        rec_with_src.spec_key = Some(compute_spec_key(&rec_with_src));
                        bolt_len = al;
                    }
                }
                rec_with_src.lib_path = hyb.bolt_part.lib_path.clone();
                rec_with_src.lib_config = hyb.bolt_part.lib_config.clone();
                rec_with_src.builtin_family = hyb.bolt_part.builtin_family.clone();
                rec_with_src.part_pose = Some(hyb.bolt_part.pose);
                rec_with_src.linked_aux_occs = aux_list.clone();
                meta_batch.record_instance(
                    &hyb.bolt_part.comp_id,
                    &hyb.bolt_part.occ_ref,
                    hyb.bolt_part.occ_path.as_deref(),
                    &rec_with_src,
                    pos,
                    inward_vec,
                    Some(hyb.bolt_seat_offset),
                    Some(hyb.bolt_part.pose),
                    aux_list,
                );

                bolt_body_out = hyb.bolt_part.comp_id.clone();
                aux_bodies_out = hyb.aux_parts.iter().map(|ap| ap.comp_id.clone()).collect();
                uid_out = format!("{}_{}", hyb.bolt_part.source.to_uppercase(), hyb.bolt_part.comp_id);
                placed_bolt_occ_id = extract_occurrence_id_u64(&hyb.bolt_part.occ_ref);
                placed_aux_occ_ids = hyb
                    .aux_parts
                    .iter()
                    .filter_map(|ap| extract_occurrence_id_u64(&ap.occ_ref))
                    .collect();
            }
        }

        // (B-1) 공유 인스턴스 재사용 모드: 동일 spec_key 마스터가 이미 있으면 occurrence.copy로 즉시 복제!
        if !reused_master && p.use_component && p.share_instances {
            if let Some(ref sa) = subasm {
                let _ = activate_subassembly(sa);
            } else {
                activate_root_or_path(prev_active.as_ref());
            }

            let master_cache = master_cache_opt.get_or_insert_with(|| {
                if !in_preview {
                    collect_existing_ifx_masters_from_comps(subasm_occ_id, Some(&existing_comps))
                } else {
                    HashMap::new()
                }
            });

            if let Some(existing_master) = master_cache.get(&pf.spec_key).cloned() {
                if let Some((new_occ, new_path)) = copy_occurrence_in_active(
                    &existing_master.proto_occ,
                    existing_master.proto_path.as_deref(),
                    subasm_occ_id,
                ) {
                    if move_occurrence_to_pose_ex(
                        &new_occ,
                        new_path.as_deref(),
                        pos,
                        inward_vec,
                        false,
                    ) {
                        reused_master = true;
                        moved_any_occurrence = true;
                        shared_reuse_count += 1;
                        meta_batch.record_instance(
                            &existing_master.comp_id,
                            &new_occ,
                            new_path.as_deref(),
                            rec,
                            pos,
                            inward_vec,
                            Some(0.0),
                            None,
                            Vec::new(),
                        );
                        bolt_body_out = existing_master.comp_id.clone();
                        uid_out = format!("COPY_{}", existing_master.comp_id);
                        placed_bolt_occ_id = extract_occurrence_id_u64(&new_occ);
                    }
                }
            }
        }

        // (B-2) 신규 마스터(또는 단독 컴포넌트 / 루트 바디) 1회 모델링
        if !reused_master {
            if p.use_component {
                if let Some(ref sa) = subasm {
                    let _ = activate_subassembly(sa);
                } else {
                    activate_root_or_path(prev_active.as_ref());
                }
            }

            let comp_name = if p.use_component && p.share_instances {
                format!("{}_R{}", master_component_name(rec), run_id)
            } else {
                format!("IFX_{}x{:.0}_{}_{}_R{}", spec.name, bolt_len, p.head_type.to_uppercase(), pl.entity_tag, run_id)
            };

            let created_comp = if p.use_component {
                create_and_activate_component(&comp_name).or_else(|| {
                    create_and_activate_component(&format!("{comp_name}_{n}"))
                })
            } else {
                None
            };

            let use_local_3d_pose = created_comp.is_some() || !is_ortho_vec(inward_vec);
            let build_res = if use_local_3d_pose {
                let mut local_rec = rec.clone();
                local_rec.origin = [0.0, 0.0, 0.0];
                local_rec.axis = "Z".to_string();
                local_rec.dir_sign = -1.0;
                local_rec.flip_u = false;
                local_rec.flip_v = false;
                build_fastener_solids(&local_rec, run_id, is_auto_rec)
            } else {
                build_fastener_solids(rec, run_id, is_auto_rec)
            };

            let mut comp_moved_ok = false;
            if let Some((ref cid, ref occ_ref)) = created_comp {
                let init_child_path = extract_occurrence_id_u64(occ_ref).map(|leaf| {
                    if let Some(pid) = subasm_occ_id {
                        vec![pid, leaf]
                    } else {
                        vec![leaf]
                    }
                });
                if build_res.is_ok() {
                    upsert_ifx_instance_metadata(
                        cid,
                        occ_ref,
                        init_child_path.as_deref(),
                        rec,
                        pos,
                        inward_vec,
                        Some(0.0),
                        None,
                        Vec::new(),
                    );
                    hide_component_history(cid);
                }
                if let Some(ref sa) = subasm {
                    let _ = activate_subassembly(sa);
                } else {
                    activate_root_or_path(prev_active.as_ref());
                }
                if build_res.is_ok() {
                    let child_path = extract_occurrence_id_u64(occ_ref).map(|leaf| {
                        if let Some(pid) = subasm_occ_id {
                            vec![pid, leaf]
                        } else {
                            vec![leaf]
                        }
                    });
                    comp_moved_ok = move_occurrence_to_pose_ex(
                        occ_ref,
                        child_path.as_deref(),
                        pos,
                        inward_vec,
                        false,
                    );
                    if comp_moved_ok {
                        moved_any_occurrence = true;
                        placed_bolt_occ_id = extract_occurrence_id_u64(occ_ref);
                        if p.share_instances {
                            master_cache_opt.get_or_insert_with(HashMap::new).insert(
                                pf.spec_key.clone(),
                                MasterCompRef {
                                    comp_id: cid.clone(),
                                    proto_occ: occ_ref.clone(),
                                    proto_path: child_path,
                                },
                            );
                        }
                    }
                }
            }

            let (bolt_body, ordered_merge, uid) = build_res?;

            if use_local_3d_pose && !comp_moved_ok {
                let mut move_list: Vec<String> = vec![bolt_body.clone()];
                move_list.extend(ordered_merge.iter().cloned());
                if let Some((ref cid, _)) = created_comp {
                    let _ = activate_component_by_id(cid);
                    let _ = move_bodies_to_pose_3d(&move_list, pos, inward_vec, &format!("{uid} SolidMove3D"));
                    if let Some(ref sa) = subasm {
                        let _ = activate_subassembly(sa);
                    } else {
                        activate_root_or_path(prev_active.as_ref());
                    }
                } else {
                    let _ = move_bodies_to_pose_3d(&move_list, pos, inward_vec, &format!("{uid} SolidMove3D"));
                }
            }

            bolt_body_out = bolt_body;
            aux_bodies_out = ordered_merge;
            uid_out = uid;
        }

        if p.use_component && !in_preview && p.joint_mode != "none" {
            if let Some(b_occ) = placed_bolt_occ_id {
                let host_occ = pf
                    .effective_targets
                    .first()
                    .map(|b| find_occurrence_for_body(b, &existing_comps))
                    .unwrap_or(0);
                pending_joints.push(PendingJoint {
                    host_occ,
                    bolt_occ: b_occ,
                    aux_occs: placed_aux_occ_ids,
                    seat_pt: pos,
                    inward: inward_vec,
                    name: format!("IFX_Joint_R{run_id}_S{n}"),
                });
            }
        }

        // 토크·축력·유효 나사물림 공학 계산 및 경고 로깅
        let pclass = PropertyClass::resolve(&p.property_class, &p.finish, &p.head_type);
        let bmat = BaseMaterial::from_str(&p.base_material);
        let top_w_eff = effective_top_washer_mode(&rec.head_type, &rec.top_washer);
        let mech = if !is_dowel_pin {
            let m = calc_fastener_mechanics(
                spec,
                &p.pitch_series,
                pclass,
                bmat,
                &rec.assembly_type,
                grip_t,
                bolt_len,
                pf.top_w_t,
                top_w_eff,
                &rec.head_type,
            );
            let warns = m.warning_messages();
            for w in &warns {
                if !mechanics_warnings_all.contains(w) {
                    mechanics_warnings_all.push(w.clone());
                }
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 공학 경고] 세트 #{n} ({}): {w}", spec.name),
                        format!("[IFX Engineering Warning] Set #{n} ({}): {w}", spec.name)
                    ),
                );
            }
            let mv = json!({
                "property_class": pclass.code(),
                "pitch_mm": m.pitch_mm,
                "stress_area_mm2": m.stress_area_mm2,
                "recommended_torque_nm": m.torque_nm,
                "preload_kn": m.preload_kn,
                "min_engagement_mm": m.min_engagement_mm,
                "actual_engagement_mm": m.actual_engagement_mm,
                "engagement_ok": m.engagement_ok,
                "warnings": warns
            });
            last_mech_summary = Some(mv.clone());
            Some(mv)
        } else {
            None
        };

        let rec_label = if let Some(dia) = pl.detected_diameter {
            format!("Ø{:.2}mm -> {}x{:.0}", dia, spec.name, bolt_len)
        } else {
            format!("{}x{:.0}", spec.name, bolt_len)
        };
        let rec_tag = if is_auto_rec {
            tr!("★ [IFX 자동 추천]", "* [IFX Auto]")
        } else {
            tr!("[IFX 확정]", "[IFX Fixed]")
        };
        log::log(
            Level::Info,
            &tr!(
                format!(
                    "{} 세트 #{}: {} ({}, 축={}, 두께={:.1}mm, 공유복제={})",
                    rec_tag, n, rec_label, p.head_type.to_uppercase(), axis.label(dir_sign), grip_t, reused_master
                ),
                format!(
                    "{} Set #{}: {} ({}, axis={}, grip={:.1}mm, instanced={})",
                    rec_tag, n, rec_label, p.head_type.to_uppercase(), axis.label(dir_sign), grip_t, reused_master
                )
            ),
        );
        created_sets.push(json!({
            "set": body_prefix,
            "uid": uid_out,
            "reused_master": reused_master,
            "recommended_size": spec.name,
            "summary": rec_label,
            "detected_diameter_mm": pl.detected_diameter,
            "placement_kind": pl.kind.label(),
            "axis": axis.label(dir_sign),
            "axis_source": axis_source,
            "bolt_length_mm": bolt_len,
            "grip_thickness_mm": grip_t,
            "bolt_body": bolt_body_out,
            "aux_bodies": aux_bodies_out,
            "mechanics": mech
        }));
    }

    // 누적된 컴포넌트 메타데이터를 comp_id당 1회만 일괄 기록 (호스트 호출 대폭 절감)
    meta_batch.flush();

    // 모든 인스턴스 배치 후 단 1회만 Capture Position 실행 및 원래 컨텍스트 복귀!
    if moved_any_occurrence {
        capture_positions_once();
        log::log(
            Level::Info,
            &tr!(
                format!(
                    "[IFX 일괄 배치 완료] 총 {}개 체결 (공유 인스턴스 복제 {}개, 위치 캡처 1회)",
                    created_sets.len(), shared_reuse_count
                ),
                format!(
                    "[IFX Batch Placement Done] {} fasteners ({} shared instances copied, 1 position capture)",
                    created_sets.len(), shared_reuse_count
                )
            ),
        );
    }
    if p.use_component {
        activate_root_or_path(prev_active.as_ref());
    }

    // SolidCraft v0.71.0 어셈블리 강체 조인트 일괄 구속 (Capture Position 이후 루트 컨텍스트에서 수행)
    let mut joints_created: usize = 0;
    if !pending_joints.is_empty() && !in_preview {
        for pj in &pending_joints {
            if bind_fastener_set_joints(
                pj.host_occ,
                pj.bolt_occ,
                &pj.aux_occs,
                pj.seat_pt,
                pj.inward,
                &pj.name,
            ) {
                joints_created += 1;
            }
        }
        if joints_created > 0 {
            log::log(
                Level::Info,
                &tr!(
                    format!("[IFX 조인트 구속] 강체 조인트 {joints_created}세트 자동 연결 완료"),
                    format!("[IFX Assembly Joints] Bound {joints_created} rigid fastener sets")
                ),
            );
        }
    }

    // 타임라인 폴더로 묶기 (루트 바디 모드일 때 볼트 피처 폴더화; 컴포넌트 모드에서는 1단계 홀 폴더 ID 보고)
    let mut folder_id: Option<u64> = hole_folder_id;
    let tracked = take_tracked_features();
    if p.group_timeline && !p.use_component && !created_sets.is_empty() {
        let is_contiguous = tracked.len() >= 2
            && tracked.windows(2).all(|w| w[1] == w[0] + 1);
        let group_ids: Vec<u64> = if is_contiguous { tracked } else { Vec::new() };

        if !group_ids.is_empty() {
            let first_summary = created_sets
                .first()
                .and_then(|s| s.get("recommended_size"))
                .and_then(|v| v.as_str())
                .unwrap_or("M8");
            let first_len = created_sets
                .first()
                .and_then(|s| s.get("bolt_length_mm"))
                .and_then(|v| v.as_f64())
                .unwrap_or(35.0);
            let folder_name = if created_sets.len() > 1 {
                tr!(format!("IFX {}x{:.0} ({}개)", first_summary, first_len, created_sets.len()), format!("IFX {}x{:.0} (x{})", first_summary, first_len, created_sets.len()))
            } else {
                format!("IFX {}x{:.0} ({})", first_summary, first_len, p.head_type.to_uppercase())
            };
            match run_cmd(
                "timeline.group",
                json!({
                    "features": group_ids,
                    "name": folder_name
                }),
            ) {
                Ok(res) => {
                    folder_id = res.get("folder").and_then(|v| v.as_u64());
                    log::log(
                        Level::Info,
                        &tr!(format!("[IFX] 타임라인 폴더 묶기 완료: {} ({}개 피처)", folder_name, group_ids.len()), format!("[IFX] Timeline folder grouped: {} ({} features)", folder_name, group_ids.len())),
                    );
                }
                Err(e) => {
                    log::log(Level::Warn, &tr!(format!("[IFX] timeline.group 건너뜀: {e:?}"), format!("[IFX] timeline.group skipped: {e:?}")));
                }
            }
        }
    }

    // 선택 사항: 사용자가 '현재 설정을 슬롯에 저장'을 지정한 경우 user-storage@0.1에 영구 저장
    let mut saved_preset_slot: Option<String> = None;
    if !in_preview && slot_to_storage_key(&p.save_to_slot).is_some() {
        let pr = preset_from_ifx_params(&p, &p.save_to_slot);
        match save_user_preset(&p.save_to_slot, &pr) {
            Ok(()) => {
                saved_preset_slot = Some(p.save_to_slot.clone());
                log::log(
                    Level::Info,
                    &tr!(
                        format!("[IFX 프리셋 저장] {}: [{}]", slot_display_label(&p.save_to_slot), pr.name),
                        format!("[IFX Preset Saved] {}: [{}]", slot_display_label(&p.save_to_slot), pr.name)
                    ),
                );
            }
            Err(e) => {
                log::log(
                    Level::Warn,
                    &tr!(
                        format!("[IFX 프리셋 저장 경고] {e:?}"),
                        format!("[IFX Preset Save Warning] {e:?}")
                    ),
                );
            }
        }
    }

    if !in_preview {
        save_ifx_storage_patch(
            json!({
                "last_placement": {
                    "count": created_sets.len(),
                    "head_type": p.head_type,
                    "pitch_series": p.pitch_series,
                    "property_class": p.property_class,
                    "base_material": p.base_material,
                    "joints_created": joints_created,
                    "multi_plate_stacks": multi_plate_stacks,
                    "slots_detected": slots_detected,
                    "warnings": mechanics_warnings_all
                }
            }),
            false,
        );
    }

    Ok(json!({
        "status": "ok",
        "preset": p.preset,
        "saved_preset_slot": saved_preset_slot,
        "size_mode": p.size,
        "head_type": p.head_type,
        "drive_type": p.drive_type,
        "nut_type": p.nut_type,
        "pitch_series": p.pitch_series,
        "thread_hand": p.thread_hand,
        "property_class": p.property_class,
        "count": created_sets.len(),
        "auto_filled_holes": auto_filled_holes,
        "pattern_count": pattern_expanded,
        "multi_plate_stacks": multi_plate_stacks,
        "slots_detected": slots_detected,
        "joints_created": joints_created,
        "mechanics": last_mech_summary,
        "mechanics_warnings": mechanics_warnings_all,
        "timeline_folder": folder_id,
        "preview": in_preview,
        "part_source": p.part_source,
        "builtin_parts_placed": builtin_placed_total,
        "family_sc_placed": family_placed_total,
        "shared_instances_reused": shared_reuse_count,
        "sets": created_sets
    })
    .to_string())
}

impl Guest for IfxPlugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        if entry == "refresh-bom" {
            return panel::collect_and_update_ifx_bom(false).map(|v| v.to_string());
        }
        if entry == "select-bom-row" {
            return panel::select_ifx_bom_row(&params);
        }
        if entry == "open-edit-selected" {
            return panel::open_edit_for_selected_bom_row(&params);
        }
        let res = match entry.as_str() {
            "make-fastener" => run_ifx(&params),
            "edit-fastener" => run_edit_fastener(&params),
            "delete-fastener" => run_delete_fastener(&params),
            "check-fasteners" => run_check_fasteners(&params),
            "place-sheet-hardware" => run_place_sheet_hardware(&params),
            "manage-presets" => run_manage_presets(&params),
            other => Err(invalid_input("entry", tr!(format!("알 수 없는 엔트리: {other}"), format!("Unknown plugin entry: {other}")))),
        }?;
        if matches!(
            entry.as_str(),
            "make-fastener" | "edit-fastener" | "delete-fastener" | "check-fasteners" | "place-sheet-hardware"
        ) && !is_preview_mode()
        {
            let _ = panel::collect_and_update_ifx_bom(false);
        }
        Ok(res)
    }
}

impl UiGuest for IfxPlugin {
    fn describe() -> UiDeclarations {
        panel::describe_declarations()
    }

    fn on_event(event: UiEvent) -> Result<(), PluginError> {
        panel::handle_ui_event(event)
    }

    fn on_enter(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }

    fn on_exit(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
}

impl exports::craft::plugin::dialog_provider::Guest for IfxPlugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        IN_DIALOG_HOOK.with(|flag| flag.set(true));
        let _guard = DialogHookGuard;
        match entry.as_str() {
            "make-fastener" => {
                let (summary_text, cb_preview_text) = compute_make_dialog_fields(&values);
                let mut patches = serde_json::Map::new();
                patches.insert("summary".to_string(), json!({ "value": summary_text }));
                patches.insert("cb_spec_preview".to_string(), json!({ "value": cb_preview_text }));
                append_make_preset_patches(&values, &mut patches);
                Ok(Value::Object(patches).to_string())
            }
            "edit-fastener" => {
                let summary_text = compute_edit_summary(&values);
                Ok(json!({
                    "summary": {
                        "value": summary_text
                    }
                })
                .to_string())
            }
            "manage-presets" => {
                let patches = compute_manage_presets_patches(&values);
                Ok(Value::Object(patches).to_string())
            }
            _ => Ok("{}".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutting::calc_counterbore_spec;
    use crate::fastener::{bolt_seat_axial_offset, compute_bolt_len};
    use crate::geom::{build_pose_matrix_row_major, dist3, extract_pose_from_matrix_value, vec_norm};
    use crate::library::{
        LocalPartPose, compute_calibrated_world_pose, normalize_builtin_thread_key,
        uncalibrate_world_pose,
    };

    #[test]
    fn test_specs_recommend_and_m6_eyebolt_len() {
        let m8_thru = recommend_fastener_by_diameter(9.0, "through");
        assert_eq!(m8_thru.name, "M8");
        let m6_tap = recommend_fastener_by_diameter(5.0, "tapped");
        assert_eq!(m6_tap.name, "M6");
        let m6 = find_fastener("M6").expect("M6 spec");
        assert!((m6.eye_l - 12.5).abs() < 1e-6);
    }

    #[test]
    fn test_pose_matrix_and_cb_seat_offset_roundtrip() {
        let spec = find_fastener("M12").unwrap();
        let surf_pos = [12.5, -34.0, 56.25];
        let inward = vec_norm([0.3, -0.4, -0.8660254]).unwrap();
        let cb_recess = 13.0;
        let top_w = "plain_spring";
        let seat_off = bolt_seat_axial_offset("socket", cb_recess, top_w, spec);
        // M12: cb_recess=13.0, pw_t=2.5, sw_t=3.0 -> seat_off=7.5mm (> 2.5mm)
        assert!((seat_off - 7.5).abs() < 1e-6);

        let seat_pt = [
            surf_pos[0] + seat_off * inward[0],
            surf_pos[1] + seat_off * inward[1],
            surf_pos[2] + seat_off * inward[2],
        ];

        for flip_z in [false, true] {
            let pose = LocalPartPose {
                flip_local_z: flip_z,
                local_seat_z: 4.2,
                actual_height: None,
            };
            let (wo, wd) = compute_calibrated_world_pose(seat_pt, inward, false, pose);
            let mat = build_pose_matrix_row_major(wo, wd);
            let (raw_o, raw_in) = extract_pose_from_matrix_value(&json!(mat.to_vec())).unwrap();
            let (rec_seat, rec_inward) = uncalibrate_world_pose(raw_o, raw_in, pose);
            let rec_surf = [
                rec_seat[0] - seat_off * rec_inward[0],
                rec_seat[1] - seat_off * rec_inward[1],
                rec_seat[2] - seat_off * rec_inward[2],
            ];
            assert!(dist3(rec_surf, surf_pos) < 1e-6, "surface origin drift: {rec_surf:?}");
            assert!(vec_dot(rec_inward, inward) > 0.999999);
        }
    }

    #[test]
    fn test_counterbore_spec_and_clamping() {
        let m8 = find_fastener("M8").unwrap();
        let c = calc_counterbore_spec(m8, "socket", "plain", 1.0, 0.5, true, 10.0);
        assert!((c.final_d - (m8.cb_d_pw + 1.0)).abs() < 1e-6);
        // req = 8.6 + 1.6 + 0.5 = 10.7, clamped to grip_t - 1.5 = 8.5
        assert!(c.clamped);
        assert!((c.final_h - 8.5).abs() < 1e-6);
    }

    #[test]
    fn test_compute_bolt_len_and_master_name_uniqueness() {
        let m6 = find_fastener("M6").unwrap();
        let l_eye = compute_bolt_len(m6, "tapped", "eyebolt", "auto", 35.0, 20.0, 0.0, "none", "none", "none", 1.5);
        assert!((l_eye - 12.5).abs() < 1e-6);

        let base_rec = FastenerRecord {
            origin: [0.0, 0.0, 0.0],
            axis: "Z".to_string(),
            dir_sign: -1.0,
            grip_t: 20.0,
            cb_recess: 0.0,
            assembly_type: "tapped".to_string(),
            head_type: "pan".to_string(),
            drive_type: "phillips".to_string(),
            eye_ring_rot: "0".to_string(),
            size: "M6".to_string(),
            length_mode: "auto".to_string(),
            manual_length: 35.0,
            bolt_len: 30.0,
            top_washer: "none".to_string(),
            bottom_washer: "none".to_string(),
            nut_type: "none".to_string(),
            tap_depth_factor: 1.5,
            thread_mode: "none".to_string(),
            pitch_series: "coarse".to_string(),
            thread_hand: "right".to_string(),
            property_class: "auto".to_string(),
            finish: "auto".to_string(),
            include_chamfer: true,
            merge_set_body: false,
            group_timeline: true,
            entity_tag: "E1".to_string(),
            flip_u: false,
            flip_v: false,
            dir_vec: None,
            spec_key: None,
            lib_path: None,
            lib_config: None,
            builtin_family: None,
            linked_aux_occs: Vec::new(),
            part_pose: None,
            part_source: None,
            instances: HashMap::new(),
        };
        let mut slotted_rec = base_rec.clone();
        slotted_rec.drive_type = "slotted".to_string();
        assert_ne!(master_component_name(&base_rec), master_component_name(&slotted_rec));

        let mut eye0 = base_rec.clone();
        eye0.head_type = "eyebolt".to_string();
        let mut eye90 = eye0.clone();
        eye90.eye_ring_rot = "90".to_string();
        assert_ne!(master_component_name(&eye0), master_component_name(&eye90));
    }

    #[test]
    fn test_apply_flip_uv_and_thread_key_and_legacy_deser() {
        assert_eq!(apply_flip_uv([1.0, 2.0, 3.0], Axis::Z, true, false), [-1.0, 2.0, 3.0]);
        assert_eq!(apply_flip_uv([1.0, 2.0, 3.0], Axis::X, true, true), [1.0, -2.0, -3.0]);
        assert_eq!(apply_flip_uv([1.0, 2.0, 3.0], Axis::Y, false, true), [1.0, 2.0, -3.0]);

        assert_eq!(normalize_builtin_thread_key("none"), "cosmetic");
        assert_eq!(normalize_builtin_thread_key("auto"), "modeled");
        assert_eq!(normalize_builtin_thread_key("full"), "modeled");

        // Legacy v0.14.11 FastenerInstanceState JSON without new optional fields must deserialize cleanly
        let legacy_json = json!({
            "occ_path": [1, 2],
            "origin": [10.0, 20.0, 30.0],
            "dir_vec": [0.0, 0.0, -1.0],
            "grip_t": 20.0,
            "cb_recess": 6.5,
            "part_pose": { "flip_local_z": false, "local_seat_z": 0.0 },
            "linked_aux_occs": []
        });
        let st: FastenerInstanceState = serde_json::from_value(legacy_json).expect("legacy deser");
        assert!(st.seat_offset.is_none());
        assert!(st.assembly_type.is_none());
        assert!(st.part_pose.unwrap().actual_height.is_none());
    }

    #[test]
    fn test_scan_max_ifx_run_id() {
        let doc = json!({
            "timeline": [
                { "id": 12, "name": "IFX_R42_S1_E1_H" },
                { "id": 15, "name": "IFX_M8x35_SOCKET_R55" }
            ]
        });
        let mut max_seen = 0u32;
        scan_max_ifx_run_id(&doc, 0, &mut max_seen);
        assert_eq!(max_seen, 55);
    }
}
