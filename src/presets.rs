//! 내장 실무 프리셋 6종 및 `user-storage@0.1` 기반 사용자 커스텀 프리셋(슬롯 1~5) 관리

use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::PluginError;
use crate::craft::plugin::user_storage;
use crate::{invalid_input, IfxParams};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FastenerPreset {
    pub(crate) name: String,
    pub(crate) assembly_type: String,
    pub(crate) head_type: String,
    #[serde(default = "p_def_drive")]
    pub(crate) drive_type: String,
    #[serde(default = "p_def_eye_rot")]
    pub(crate) eye_ring_rot: String,
    #[serde(default = "p_def_auto")]
    pub(crate) size: String,
    #[serde(default = "p_def_grip")]
    pub(crate) grip_thickness: f64,
    #[serde(default = "p_def_auto")]
    pub(crate) length_mode: String,
    #[serde(default = "p_def_manual_len")]
    pub(crate) manual_length: f64,
    #[serde(default = "p_def_none")]
    pub(crate) top_washer: String,
    #[serde(default = "p_def_bot_washer")]
    pub(crate) bottom_washer: String,
    #[serde(default = "p_def_nut")]
    pub(crate) nut_type: String,
    #[serde(default = "p_def_tap_factor")]
    pub(crate) tap_depth_factor: f64,
    #[serde(default = "p_def_none")]
    pub(crate) thread_mode: String,
    #[serde(default = "p_def_true")]
    pub(crate) include_chamfer: bool,
    #[serde(default = "p_def_true")]
    pub(crate) use_component: bool,
    #[serde(default = "p_def_true")]
    pub(crate) share_instances: bool,
    #[serde(default = "p_def_part_source")]
    pub(crate) part_source: String,
    #[serde(default)]
    pub(crate) merge_set_body: bool,
    #[serde(default)]
    pub(crate) cut_holes: bool,
    #[serde(default = "p_def_blind")]
    pub(crate) tap_hole_depth_mode: String,
    #[serde(default = "p_def_true")]
    pub(crate) tap_drill_tip: bool,
    #[serde(default = "p_def_true")]
    pub(crate) cut_counterbore: bool,
    #[serde(default)]
    pub(crate) cb_dia_extra: f64,
    #[serde(default)]
    pub(crate) cb_depth_extra: f64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ManagePresetsParams {
    #[serde(default = "p_def_slot1")]
    pub(crate) slot: String,
    #[serde(default = "p_def_action_save")]
    pub(crate) action: String,
    #[serde(default)]
    pub(crate) preset_name: String,
    #[serde(default = "p_def_through")]
    pub(crate) assembly_type: String,
    #[serde(default = "p_def_socket")]
    pub(crate) head_type: String,
    #[serde(default = "p_def_drive")]
    pub(crate) drive_type: String,
    #[serde(default = "p_def_eye_rot")]
    pub(crate) eye_ring_rot: String,
    #[serde(default = "p_def_auto")]
    pub(crate) size: String,
    #[serde(default = "p_def_grip")]
    pub(crate) grip_thickness: f64,
    #[serde(default = "p_def_auto")]
    pub(crate) length_mode: String,
    #[serde(default = "p_def_manual_len")]
    pub(crate) manual_length: f64,
    #[serde(default = "p_def_none")]
    pub(crate) top_washer: String,
    #[serde(default = "p_def_bot_washer")]
    pub(crate) bottom_washer: String,
    #[serde(default = "p_def_nut")]
    pub(crate) nut_type: String,
    #[serde(default = "p_def_tap_factor")]
    pub(crate) tap_depth_factor: f64,
    #[serde(default = "p_def_none")]
    pub(crate) thread_mode: String,
    #[serde(default = "p_def_true")]
    pub(crate) include_chamfer: bool,
    #[serde(default = "p_def_true")]
    pub(crate) use_component: bool,
    #[serde(default = "p_def_true")]
    pub(crate) share_instances: bool,
    #[serde(default = "p_def_part_source")]
    pub(crate) part_source: String,
    #[serde(default)]
    pub(crate) merge_set_body: bool,
    #[serde(default)]
    pub(crate) cut_holes: bool,
    #[serde(default = "p_def_blind")]
    pub(crate) tap_hole_depth_mode: String,
    #[serde(default = "p_def_true")]
    pub(crate) tap_drill_tip: bool,
    #[serde(default = "p_def_true")]
    pub(crate) cut_counterbore: bool,
    #[serde(default)]
    pub(crate) cb_dia_extra: f64,
    #[serde(default)]
    pub(crate) cb_depth_extra: f64,
}

fn p_def_slot1() -> String { "user_1".to_string() }
fn p_def_action_save() -> String { "save".to_string() }
fn p_def_through() -> String { "through".to_string() }
fn p_def_socket() -> String { "socket".to_string() }
fn p_def_drive() -> String { "phillips".to_string() }
fn p_def_eye_rot() -> String { "0".to_string() }
fn p_def_auto() -> String { "auto".to_string() }
fn p_def_grip() -> f64 { 20.0 }
fn p_def_manual_len() -> f64 { 35.0 }
fn p_def_none() -> String { "none".to_string() }
fn p_def_bot_washer() -> String { "plain_spring".to_string() }
fn p_def_nut() -> String { "type1".to_string() }
fn p_def_tap_factor() -> f64 { 1.5 }
fn p_def_blind() -> String { "blind".to_string() }
fn p_def_true() -> bool { true }
fn p_def_part_source() -> String { "hybrid_builtin_first".to_string() }

pub(crate) fn slot_to_storage_key(slot: &str) -> Option<&'static str> {
    match slot {
        "user_1" => Some("preset_slot_1"),
        "user_2" => Some("preset_slot_2"),
        "user_3" => Some("preset_slot_3"),
        "user_4" => Some("preset_slot_4"),
        "user_5" => Some("preset_slot_5"),
        _ => None,
    }
}

pub(crate) fn slot_display_label(slot: &str) -> &'static str {
    match slot {
        "user_1" => tr!("슬롯 1", "Slot 1"),
        "user_2" => tr!("슬롯 2", "Slot 2"),
        "user_3" => tr!("슬롯 3", "Slot 3"),
        "user_4" => tr!("슬롯 4", "Slot 4"),
        "user_5" => tr!("슬롯 5", "Slot 5"),
        _ => tr!("슬롯", "Slot"),
    }
}

pub(crate) fn builtin_preset_hint(preset_id: &str) -> Option<&'static str> {
    match preset_id {
        "machinery_shcs" => Some(tr!(
            "내장 프리셋: 관통 체결 · 렌치볼트 · 하단 평+스프링 · 1종 너트 · 홀+카운터보어 ON",
            "Built-in: Through · Socket · Bottom Plain+Spring · Nut Type 1 · Hole+CBore ON"
        )),
        "machinery_tap" => Some(tr!(
            "내장 프리셋: 탭 체결 · 렌치볼트 · 블라인드 홀(118° 팁) + 카운터보어 ON",
            "Built-in: Tapped · Socket · Blind Hole (118 deg tip) + CBore ON"
        )),
        "plate_flange" => Some(tr!(
            "내장 프리셋: 관통 체결 · 플랜지 볼트 · 나일론 로크너트 · 와셔 없음",
            "Built-in: Through · Flange Bolt · Nylon Lock Nut · No Washers"
        )),
        "cover_csk" => Some(tr!(
            "내장 프리셋: 탭 체결 · 접시머리(+) · 블라인드 탭 + 90° 카운터싱크 자동 가공",
            "Built-in: Tapped · Countersunk (+) · Blind Tap + 90 deg CSK Cut"
        )),
        "light_pan" => Some(tr!(
            "내장 프리셋: 탭 체결 · 둥근머리(+) · 기존 탭 홀에 나사만 빠르게 배치",
            "Built-in: Tapped · Pan Head (+) · Fast placement into existing tapped holes"
        )),
        "heavy_hex" => Some(tr!(
            "내장 프리셋: 관통 체결 · 육각 볼트 · 상단 평와셔 + 하단 평/스프링 + 1종 너트",
            "Built-in: Through · Hex Bolt · Top Plain + Bottom Plain/Spring + Nut Type 1"
        )),
        _ => None,
    }
}

pub(crate) fn load_user_preset(slot: &str) -> Option<FastenerPreset> {
    let key = slot_to_storage_key(slot)?;
    let raw_opt = user_storage::get(key).ok().flatten()?;
    serde_json::from_str::<FastenerPreset>(&raw_opt).ok()
}

pub(crate) fn save_user_preset(slot: &str, preset: &FastenerPreset) -> Result<(), PluginError> {
    let key = slot_to_storage_key(slot).ok_or_else(|| {
        invalid_input(
            "slot",
            tr!(
                format!("지원하지 않는 프리셋 슬롯: {slot}"),
                format!("Unsupported preset slot: {slot}")
            ),
        )
    })?;
    let payload = serde_json::to_string(preset).map_err(|e| {
        PluginError::Trap(tr!(
            format!("프리셋 직렬화 실패: {e}"),
            format!("Failed to serialize preset: {e}")
        ))
    })?;
    user_storage::set(key, &payload)
}

pub(crate) fn delete_user_preset(slot: &str) -> Result<bool, PluginError> {
    let key = slot_to_storage_key(slot).ok_or_else(|| {
        invalid_input(
            "slot",
            tr!(
                format!("지원하지 않는 프리셋 슬롯: {slot}"),
                format!("Unsupported preset slot: {slot}")
            ),
        )
    })?;
    user_storage::remove(key)
}

pub(crate) fn format_preset_short_spec(pr: &FastenerPreset) -> String {
    let asm = if pr.assembly_type == "tapped" {
        tr!("탭", "Tap")
    } else {
        tr!("관통", "Thru")
    };
    let hole_s = if pr.cut_holes {
        if pr.assembly_type == "tapped" && pr.tap_hole_depth_mode == "blind" {
            if pr.cut_counterbore && matches!(pr.head_type.as_str(), "socket" | "low") {
                tr!("블라인드+CB", "Blind+CB")
            } else {
                tr!("블라인드홀", "BlindHole")
            }
        } else if pr.cut_counterbore && matches!(pr.head_type.as_str(), "socket" | "low") {
            tr!("홀+CB", "Hole+CB")
        } else {
            tr!("홀가공", "CutHole")
        }
    } else {
        tr!("홀생략", "NoCut")
    };
    let size_s = if pr.size.eq_ignore_ascii_case("auto") {
        tr!("자동규격", "Auto")
    } else {
        pr.size.as_str()
    };
    format!(
        "{} · {} · {} · {}",
        asm,
        pr.head_type.to_uppercase(),
        size_s,
        hole_s
    )
}

pub(crate) fn preset_from_ifx_params(p: &IfxParams, slot: &str) -> FastenerPreset {
    let clean_name = p.save_preset_name.trim();
    let name = if clean_name.is_empty() {
        format!(
            "{} ({})",
            slot_display_label(slot),
            p.head_type.to_uppercase()
        )
    } else {
        clean_name.chars().take(48).collect()
    };
    FastenerPreset {
        name,
        assembly_type: p.assembly_type.clone(),
        head_type: p.head_type.clone(),
        drive_type: p.drive_type.clone(),
        eye_ring_rot: p.eye_ring_rot.clone(),
        size: p.size.clone(),
        grip_thickness: p.grip_thickness,
        length_mode: p.length_mode.clone(),
        manual_length: p.manual_length,
        top_washer: p.top_washer.clone(),
        bottom_washer: p.bottom_washer.clone(),
        nut_type: p.nut_type.clone(),
        tap_depth_factor: p.tap_depth_factor,
        thread_mode: p.thread_mode.clone(),
        include_chamfer: p.include_chamfer,
        use_component: p.use_component,
        share_instances: p.share_instances,
        part_source: p.part_source.clone(),
        merge_set_body: p.merge_set_body,
        cut_holes: p.cut_holes,
        tap_hole_depth_mode: p.tap_hole_depth_mode.clone(),
        tap_drill_tip: p.tap_drill_tip,
        cut_counterbore: p.cut_counterbore,
        cb_dia_extra: p.cb_dia_extra,
        cb_depth_extra: p.cb_depth_extra,
    }
}

/// 저장된 사용자 프리셋을 다이얼로그 패치(`{"field": {"default": ...}}`)로 변환합니다.
/// SolidCraft 규격상 현재 선언적 조건(`x-solidcraft-visible-when`)으로 표시 중인 필드에만
/// `default` 패치를 적용하여 스키마 충돌 경고를 방지합니다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_preset_default_patches(
    patches: &mut Map<String, Value>,
    pr: &FastenerPreset,
    cur_assembly_type: &str,
    cur_head_type: &str,
    cur_length_mode: &str,
    cur_cut_holes: bool,
    cur_tap_depth_mode: &str,
    cur_cut_cb: bool,
    cur_use_component: bool,
) {
    // 항상 표시되는 제어/공통 필드
    patches.insert("assembly_type".to_string(), json!({ "default": pr.assembly_type }));
    patches.insert("head_type".to_string(), json!({ "default": pr.head_type }));
    patches.insert("size".to_string(), json!({ "default": pr.size }));
    patches.insert("grip_thickness".to_string(), json!({ "default": pr.grip_thickness }));
    patches.insert("length_mode".to_string(), json!({ "default": pr.length_mode }));
    patches.insert("thread_mode".to_string(), json!({ "default": pr.thread_mode }));
    patches.insert("cut_holes".to_string(), json!({ "default": pr.cut_holes }));
    patches.insert("include_chamfer".to_string(), json!({ "default": pr.include_chamfer }));
    patches.insert("use_component".to_string(), json!({ "default": pr.use_component }));
    if cur_use_component {
        patches.insert("share_instances".to_string(), json!({ "default": pr.share_instances }));
        patches.insert("part_source".to_string(), json!({ "default": pr.part_source }));
    }
    patches.insert("merge_set_body".to_string(), json!({ "default": pr.merge_set_body }));

    // 조건부 표시 필드: 현재 표시 조건을 만족할 때만 default 패치 적용
    if matches!(cur_head_type, "pan" | "truss" | "csk" | "set_screw") {
        patches.insert("drive_type".to_string(), json!({ "default": pr.drive_type }));
    }
    if cur_head_type == "eyebolt" {
        patches.insert("eye_ring_rot".to_string(), json!({ "default": pr.eye_ring_rot }));
    }
    if cur_length_mode == "manual" {
        patches.insert("manual_length".to_string(), json!({ "default": pr.manual_length }));
    }
    if matches!(
        cur_head_type,
        "hex" | "socket" | "button" | "low" | "ultralow" | "pan" | "truss"
    ) {
        patches.insert("top_washer".to_string(), json!({ "default": pr.top_washer }));
    }
    if cur_assembly_type == "through"
        && matches!(
            cur_head_type,
            "hex"
                | "flange"
                | "socket"
                | "button"
                | "low"
                | "ultralow"
                | "pan"
                | "truss"
                | "csk"
                | "eyebolt"
        )
    {
        patches.insert("bottom_washer".to_string(), json!({ "default": pr.bottom_washer }));
        patches.insert("nut_type".to_string(), json!({ "default": pr.nut_type }));
    }
    if cur_assembly_type == "tapped" {
        patches.insert("tap_depth_factor".to_string(), json!({ "default": pr.tap_depth_factor }));
    }
    if cur_assembly_type == "tapped" && cur_cut_holes {
        patches.insert(
            "tap_hole_depth_mode".to_string(),
            json!({ "default": pr.tap_hole_depth_mode }),
        );
        if cur_tap_depth_mode == "blind" {
            patches.insert("tap_drill_tip".to_string(), json!({ "default": pr.tap_drill_tip }));
        }
    }
    if matches!(cur_head_type, "socket" | "low") && cur_cut_holes {
        patches.insert(
            "cut_counterbore".to_string(),
            json!({ "default": pr.cut_counterbore }),
        );
        if cur_cut_cb {
            patches.insert("cb_dia_extra".to_string(), json!({ "default": pr.cb_dia_extra }));
            patches.insert("cb_depth_extra".to_string(), json!({ "default": pr.cb_depth_extra }));
        }
    }
}

/// SolidCraft v0.61.0 `x-solidcraft-choices: "hook"`용 동적 프리셋 드롭다운 목록 생성:
/// 내장 6종 + `user-storage@0.1`에 저장된 사용자 커스텀 프리셋 5슬롯의 실제 이름과 규격 요약을 실시간 표시합니다.
pub(crate) fn build_make_preset_choices() -> Value {
    let mut items: Vec<Value> = vec![
        json!({ "const": "custom", "title": tr!("사용자 지정 (직접 설정)", "Custom (Manual Setup)") }),
        json!({ "const": "machinery_shcs", "title": tr!("기계 프레임 관통 — 렌치볼트(SHCS) + 카운터보어 + 너트", "Machinery Frame Through — SHCS + Counterbore + Nut") }),
        json!({ "const": "machinery_tap", "title": tr!("기계 지그 탭 — 렌치볼트(SHCS) + 블라인드 탭 + 카운터보어", "Machinery Jig Tapped — SHCS + Blind Tap + Counterbore") }),
        json!({ "const": "plate_flange", "title": tr!("판금·브래킷 관통 — 플랜지 볼트 + 나일론 로크너트", "Plate/Bracket Through — Flange Bolt + Nyloc Nut") }),
        json!({ "const": "cover_csk", "title": tr!("커버 평면 매립 — 접시머리 나사(CSK +) + 90° 카운터싱크", "Flush Cover — Countersunk (+) + 90 deg Countersink") }),
        json!({ "const": "light_pan", "title": tr!("전장·경량 커버 — 둥근머리 나사(Pan +) 탭 체결", "Electronics/Light Cover — Pan Head (+) Tapped") }),
        json!({ "const": "heavy_hex", "title": tr!("중하중 구조물 관통 — 육각 볼트 + 양면 와셔 + 1종 너트", "Heavy Structure Through — Hex Bolt + Washers + Nut") }),
    ];
    for s in ["user_1", "user_2", "user_3", "user_4", "user_5"] {
        let lbl = slot_display_label(s);
        let title = if let Some(pr) = load_user_preset(s) {
            format!("★ [{}] {} ({})", lbl, pr.name, format_preset_short_spec(&pr))
        } else {
            tr!(
                format!("☆ [{}] 비어 있음 (사용자 저장)", lbl),
                format!("☆ [{}] Empty (User Slot)", lbl)
            )
        };
        items.push(json!({ "const": s, "title": title }));
    }
    Value::Array(items)
}

/// SolidCraft v0.61.0 `manage-presets` 슬롯 드롭다운용 동적 목록 생성
pub(crate) fn build_manage_slot_choices() -> Value {
    let mut items: Vec<Value> = Vec::with_capacity(5);
    for s in ["user_1", "user_2", "user_3", "user_4", "user_5"] {
        let lbl = slot_display_label(s);
        let title = if let Some(pr) = load_user_preset(s) {
            format!("★ {} — {} ({})", lbl, pr.name, format_preset_short_spec(&pr))
        } else {
            tr!(
                format!("☆ {} — (비어 있음)", lbl),
                format!("☆ {} — (Empty)", lbl)
            )
        };
        items.push(json!({ "const": s, "title": title }));
    }
    Value::Array(items)
}

/// `make-fastener` 다이얼로그 훅에서 `preset` 동적 드롭다운 목록, 힌트 및 커스텀 슬롯 기본값 패치를 추가합니다.
pub(crate) fn append_make_preset_patches(values_json: &str, patches: &mut Map<String, Value>) {
    let choices = build_make_preset_choices();
    let Ok(p) = serde_json::from_str::<IfxParams>(values_json) else {
        patches.insert("preset".to_string(), json!({ "choices": choices }));
        return;
    };

    if let Some(hint) = builtin_preset_hint(&p.preset) {
        patches.insert("preset".to_string(), json!({ "choices": choices, "hint": hint }));
        return;
    }

    if slot_to_storage_key(&p.preset).is_some() {
        if let Some(pr) = load_user_preset(&p.preset) {
            let hint = tr!(
                format!("저장된 프리셋: [{}] ({})", pr.name, format_preset_short_spec(&pr)),
                format!("Saved preset: [{}] ({})", pr.name, format_preset_short_spec(&pr))
            );
            patches.insert("preset".to_string(), json!({ "choices": choices, "hint": hint }));
            apply_preset_default_patches(
                patches,
                &pr,
                &p.assembly_type,
                &p.head_type,
                &p.length_mode,
                p.cut_holes,
                &p.tap_hole_depth_mode,
                p.cut_counterbore,
                p.use_component,
            );
        } else {
            let hint = tr!(
                format!(
                    "{}이 비어 있습니다. 아래 '5. 어셈블리 · 프리셋 저장' 또는 'IFX 프리셋 관리'에서 먼저 저장하세요.",
                    slot_display_label(&p.preset)
                ),
                format!(
                    "{} is empty. Save your settings under '5. Assembly & Save Preset' or 'IFX Presets'.",
                    slot_display_label(&p.preset)
                )
            );
            patches.insert("preset".to_string(), json!({ "choices": choices, "hint": hint }));
        }
    } else {
        // 사용자 지정(custom)일 때 현재 저장된 커스텀 슬롯 개수를 간결하게 안내
        let saved_count = user_storage::list()
            .ok()
            .map(|keys| keys.iter().filter(|k| k.starts_with("preset_slot_")).count())
            .unwrap_or(0);
        if saved_count > 0 {
            let hint = tr!(
                format!("저장된 내 프리셋 {saved_count}/5개 — 드롭다운에서 바로 불러올 수 있습니다."),
                format!("{saved_count}/5 custom presets saved — pick one above to load.")
            );
            patches.insert("preset".to_string(), json!({ "choices": choices, "hint": hint }));
        } else {
            patches.insert("preset".to_string(), json!({ "choices": choices }));
        }
    }
}

/// `manage-presets` 다이얼로그 훅: 선택한 슬롯과 전체 5개 슬롯 저장 상태를 실시간 요약하고,
/// 저장 모드(`action == "save"`)일 때 기존 저장값을 기본값으로 채워 줍니다.
pub(crate) fn compute_manage_presets_patches(values_json: &str) -> Map<String, Value> {
    let mut patches = Map::new();
    let slot_choices = build_manage_slot_choices();
    let mp: ManagePresetsParams = match serde_json::from_str(values_json) {
        Ok(v) => v,
        Err(_) => {
            patches.insert(
                "summary".to_string(),
                json!({ "value": tr!("관리할 프리셋 슬롯(1~5)을 선택해 주세요", "Select a preset slot (1-5) to manage") }),
            );
            patches.insert("slot".to_string(), json!({ "choices": slot_choices }));
            return patches;
        }
    };

    let mut slot_badges: Vec<String> = Vec::with_capacity(5);
    for (idx, s) in ["user_1", "user_2", "user_3", "user_4", "user_5"].iter().enumerate() {
        let num = idx + 1;
        if let Some(pr) = load_user_preset(s) {
            slot_badges.push(format!("{num}:{}", pr.name));
        } else {
            slot_badges.push(tr!(format!("{num}:비어있음"), format!("{num}:Empty")));
        }
    }

    let cur_existing = load_user_preset(&mp.slot);
    let summary_text = match (&cur_existing, mp.action.as_str()) {
        (Some(pr), "delete") => tr!(
            format!(
                "삭제 예정 — {}: [{}] ({})",
                slot_display_label(&mp.slot),
                pr.name,
                format_preset_short_spec(pr)
            ),
            format!(
                "Will delete — {}: [{}] ({})",
                slot_display_label(&mp.slot),
                pr.name,
                format_preset_short_spec(pr)
            )
        ),
        (Some(pr), _) => tr!(
            format!(
                "저장됨 — {}: [{}] ({})",
                slot_display_label(&mp.slot),
                pr.name,
                format_preset_short_spec(pr)
            ),
            format!(
                "Saved — {}: [{}] ({})",
                slot_display_label(&mp.slot),
                pr.name,
                format_preset_short_spec(pr)
            )
        ),
        (None, "delete") => tr!(
            format!("{}은 이미 비어 있습니다", slot_display_label(&mp.slot)),
            format!("{} is already empty", slot_display_label(&mp.slot))
        ),
        (None, _) => tr!(
            format!("{} 비어 있음 — 실행 시 새 프리셋이 저장됩니다", slot_display_label(&mp.slot)),
            format!("{} is empty — Run to save a new preset", slot_display_label(&mp.slot))
        ),
    };

    patches.insert("summary".to_string(), json!({ "value": summary_text }));
    patches.insert(
        "slot".to_string(),
        json!({ "choices": slot_choices, "hint": slot_badges.join(" | ") }),
    );

    if mp.action == "save" {
        if let Some(pr) = cur_existing {
            patches.insert("preset_name".to_string(), json!({ "default": pr.name }));
            apply_preset_default_patches(
                &mut patches,
                &pr,
                &mp.assembly_type,
                &mp.head_type,
                &mp.length_mode,
                mp.cut_holes,
                &mp.tap_hole_depth_mode,
                mp.cut_counterbore,
                mp.use_component,
            );
        }
    }

    patches
}

/// `manage-presets` 엔트리 실행: 디자인/Undo 이력을 변경하지 않고 `user-storage@0.1`에 프리셋을 저장 또는 삭제합니다.
pub(crate) fn run_manage_presets(params_json: &str) -> Result<String, PluginError> {
    let mp: ManagePresetsParams = serde_json::from_str(params_json).map_err(|e| {
        invalid_input(
            "params",
            tr!(
                format!("프리셋 파라미터 오류: {e}"),
                format!("Invalid preset parameters: {e}")
            ),
        )
    })?;

    if crate::is_preview_mode() {
        return Ok(json!({
            "status": "ok",
            "preview": true,
            "action": mp.action,
            "slot": mp.slot
        })
        .to_string());
    }

    if mp.action == "delete" {
        let existed = delete_user_preset(&mp.slot)?;
        let msg = if existed {
            tr!(
                format!("[IFX 프리셋] {} 삭제 완료", slot_display_label(&mp.slot)),
                format!("[IFX Presets] Deleted {}", slot_display_label(&mp.slot))
            )
        } else {
            tr!(
                format!("[IFX 프리셋] {}은 이미 비어 있습니다", slot_display_label(&mp.slot)),
                format!("[IFX Presets] {} was already empty", slot_display_label(&mp.slot))
            )
        };
        log::log(Level::Info, &msg);
        return Ok(json!({
            "status": "ok",
            "action": "delete",
            "slot": mp.slot,
            "removed": existed
        })
        .to_string());
    }

    let clean_name = mp.preset_name.trim();
    let final_name: String = if clean_name.is_empty() {
        format!(
            "{} ({})",
            slot_display_label(&mp.slot),
            mp.head_type.to_uppercase()
        )
    } else {
        clean_name.chars().take(48).collect()
    };

    let preset = FastenerPreset {
        name: final_name.clone(),
        assembly_type: mp.assembly_type,
        head_type: mp.head_type,
        drive_type: mp.drive_type,
        eye_ring_rot: mp.eye_ring_rot,
        size: mp.size,
        grip_thickness: mp.grip_thickness,
        length_mode: mp.length_mode,
        manual_length: mp.manual_length,
        top_washer: mp.top_washer,
        bottom_washer: mp.bottom_washer,
        nut_type: mp.nut_type,
        tap_depth_factor: mp.tap_depth_factor,
        thread_mode: mp.thread_mode,
        include_chamfer: mp.include_chamfer,
        use_component: mp.use_component,
        share_instances: mp.share_instances,
        part_source: mp.part_source,
        merge_set_body: mp.merge_set_body,
        cut_holes: mp.cut_holes,
        tap_hole_depth_mode: mp.tap_hole_depth_mode,
        tap_drill_tip: mp.tap_drill_tip,
        cut_counterbore: mp.cut_counterbore,
        cb_dia_extra: mp.cb_dia_extra,
        cb_depth_extra: mp.cb_depth_extra,
    };

    save_user_preset(&mp.slot, &preset)?;
    log::log(
        Level::Info,
        &tr!(
            format!(
                "[IFX 프리셋 저장] {}: [{}] ({})",
                slot_display_label(&mp.slot),
                final_name,
                format_preset_short_spec(&preset)
            ),
            format!(
                "[IFX Preset Saved] {}: [{}] ({})",
                slot_display_label(&mp.slot),
                final_name,
                format_preset_short_spec(&preset)
            )
        ),
    );

    Ok(json!({
        "status": "ok",
        "action": "save",
        "slot": mp.slot,
        "name": final_name,
        "spec": format_preset_short_spec(&preset)
    })
    .to_string())
}
