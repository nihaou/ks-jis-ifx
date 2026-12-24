//! SolidCraft KS·JIS 지능형 체결 (IFX v0.5.0) 도킹 패널 & 실시간 체결 BOM 모듈
//!
//! `ui@0.1` + `design@0.1` + `storage@0.1` + `forms@0.1` (`panel-dialog-plugin` 월드)를 구현하며,
//! `design.changed` / `design.links_changed` 리스너 및 체결 생성·수정·검증·삭제 완료 시
//! 활성 어셈블리의 볼트·와셔·너트·평행핀·스터드·PEM 규격별 수량, 권장 토크, 총 중량 및
//! 최근 DFM 검증 상태를 집계해 도킹 패널(`ifx-bom`)을 갱신한다.
//! 또한 행 클릭 시 3D 뷰포트 `select.set` 하이라이트 및 `forms.open("edit-fastener")` 즉시 연동을 지원한다.

use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::craft::plugin::design_state;
use crate::craft::plugin::forms;
use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::{Datum, PluginError, Value as UiValue};
use crate::craft::plugin::ui::{
    self, ButtonSpec, Column, Declarations, DockZone, EventKind, Field, FieldKind, FormSpec,
    Layout, Node, PanelSpec, SelectionMode, TableSpec, Widget,
};
use crate::exports::craft::plugin::ui_provider::UiEvent;
use crate::fastener::{load_ifx_storage, save_ifx_storage_patch};
use crate::run_cmd;
use crate::specs::{BaseMaterial, PropertyClass, calc_fastener_mechanics, find_fastener};

pub const IFX_BOM_PANEL_ID: &str = "ifx-bom";

pub(crate) fn describe_declarations() -> Declarations {
    let nodes = vec![
        Node {
            widget: Widget::Group(vec![1, 2, 3, 4]),
        },
        Node {
            widget: Widget::Toolbar(vec![
                ButtonSpec {
                    label: tr!("BOM 새로고침", "Refresh BOM").to_string(),
                    icon: None,
                    entry: "refresh-bom".to_string(),
                },
                ButtonSpec {
                    label: tr!("체결 검증 (DFM)", "DFM Check").to_string(),
                    icon: None,
                    entry: "check-fasteners".to_string(),
                },
                ButtonSpec {
                    label: tr!("선택 규격 수정", "Edit Selected").to_string(),
                    icon: None,
                    entry: "open-edit-selected".to_string(),
                },
            ]),
        },
        Node {
            widget: Widget::Text(
                tr!(
                    "활성 어셈블리의 IFX 체결 BOM · 권장 토크 · DFM 검증 상태 (행 클릭 시 3D 선택)",
                    "Live IFX Fastener BOM, Torque & DFM Audit (click a row to highlight in 3D)"
                )
                .to_string(),
            ),
        },
        Node {
            widget: Widget::Form(FormSpec {
                bind: "/summary".to_string(),
                fields: vec![
                    Field {
                        key: "design_name".to_string(),
                        label: tr!("활성 도면", "Active Design").to_string(),
                        kind: FieldKind::Text,
                        choices: Vec::new(),
                        on_change: None,
                    },
                    Field {
                        key: "total_sets".to_string(),
                        label: tr!("체결 세트 수", "Fastener Sets").to_string(),
                        kind: FieldKind::Number,
                        choices: Vec::new(),
                        on_change: None,
                    },
                    Field {
                        key: "total_parts".to_string(),
                        label: tr!("총 체결 부품 수", "Total Fasteners").to_string(),
                        kind: FieldKind::Number,
                        choices: Vec::new(),
                        on_change: None,
                    },
                    Field {
                        key: "total_mass_g".to_string(),
                        label: tr!("총 체결 중량 (g)", "Total Mass (g)").to_string(),
                        kind: FieldKind::Number,
                        choices: Vec::new(),
                        on_change: None,
                    },
                    Field {
                        key: "audit_status".to_string(),
                        label: tr!("최근 DFM 검증", "Last DFM Audit").to_string(),
                        kind: FieldKind::Text,
                        choices: Vec::new(),
                        on_change: None,
                    },
                ],
            }),
        },
        Node {
            widget: Widget::Table(TableSpec {
                bind: "/bom".to_string(),
                row_id: "id".to_string(),
                columns: vec![
                    Column {
                        key: "kind".to_string(),
                        label: tr!("구분", "Type").to_string(),
                        unit: None,
                    },
                    Column {
                        key: "spec".to_string(),
                        label: tr!("규격 / 품명", "Fastener Spec").to_string(),
                        unit: None,
                    },
                    Column {
                        key: "qty".to_string(),
                        label: tr!("수량", "Qty").to_string(),
                        unit: None,
                    },
                    Column {
                        key: "finish".to_string(),
                        label: tr!("재질", "Material").to_string(),
                        unit: None,
                    },
                    Column {
                        key: "torque".to_string(),
                        label: tr!("권장 토크", "Torque").to_string(),
                        unit: None,
                    },
                    Column {
                        key: "mass_g".to_string(),
                        label: tr!("중량 (g)", "Mass (g)").to_string(),
                        unit: None,
                    },
                ],
                select: SelectionMode::Single,
                on_select: Some("select-bom-row".to_string()),
                on_edit: None,
            }),
        },
    ];

    Declarations {
        ui_version: 1,
        panels: vec![PanelSpec {
            id: IFX_BOM_PANEL_ID.to_string(),
            title: tr!("KS·JIS 체결 BOM 요약", "KS/JIS Fastener BOM").to_string(),
            zones: vec![DockZone::Right, DockZone::Bottom],
            layout: Layout { root: 0, nodes },
        }],
        workspaces: Vec::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FastenerItemKind {
    Bolt,
    Stud,
    Pin,
    SheetHardware,
    Washer,
    Nut,
    Set,
}

impl FastenerItemKind {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Bolt => tr!("볼트", "Bolt"),
            Self::Stud => tr!("스터드", "Stud"),
            Self::Pin => tr!("평행핀", "Dowel Pin"),
            Self::SheetHardware => tr!("판금PEM", "Sheet PEM"),
            Self::Washer => tr!("와셔", "Washer"),
            Self::Nut => tr!("너트", "Nut"),
            Self::Set => tr!("체결세트", "Fastener Set"),
        }
    }
}

pub(crate) fn normalize_ifx_body_name(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(idx) = s.rfind(" (IFX") {
        s = s[..idx].trim_end();
    } else if let Some(idx) = s.rfind(" (") {
        let tail = &s[idx + 2..];
        if tail.contains(':') {
            s = s[..idx].trim_end();
        }
    }
    // 반복 실행 시 붙는 접두사 `IFX1_S2_` 등을 정규화해 동일 규격 합산
    if let Some(rest) = s.strip_prefix("IFX") {
        if let Some(u1) = rest.find('_') {
            if rest[..u1].chars().all(|c| c.is_ascii_digit()) {
                let after_run = &rest[u1 + 1..];
                if let Some(rest2) = after_run.strip_prefix('S') {
                    if let Some(u2) = rest2.find('_') {
                        if rest2[..u2].chars().all(|c| c.is_ascii_digit()) {
                            return rest2[u2 + 1..].to_string();
                        }
                    }
                }
                return after_run.to_string();
            }
        }
    }
    s.to_string()
}

pub(crate) fn classify_ifx_body(raw_name: &str) -> Option<FastenerItemKind> {
    let low = raw_name.to_ascii_lowercase();
    let is_ifx = low.contains("ifx")
        || low.contains("bolt")
        || low.contains("screw")
        || low.contains("shcs")
        || low.contains("bhcs")
        || low.contains("csk")
        || low.contains("dowel_pin")
        || low.contains("dowel")
        || low.contains("pem_")
        || low.contains("standoff")
        || low.contains("flush_nut")
        || low.contains("washer")
        || low.contains("_pw_")
        || low.contains("_lpw_")
        || low.contains("_sw_")
        || low.contains("_nut")
        || low.contains("hex1_")
        || low.contains("hex3_")
        || low.contains("nyloc")
        || low.contains("cap_nut")
        || low.contains("flange_nut")
        || low.contains("double_nut");

    if !is_ifx {
        return None;
    }

    if low.contains("pem_") || low.contains("standoff") || low.contains("flush_nut") || low.contains("ifx_pem") {
        Some(FastenerItemKind::SheetHardware)
    } else if low.contains("dowel_pin") || low.contains("_dowel") {
        Some(FastenerItemKind::Pin)
    } else if low.contains("washer")
        || low.contains("_pw_")
        || low.contains("_lpw_")
        || low.contains("_sw_")
        || low.ends_with("_pw")
        || low.ends_with("_sw")
    {
        Some(FastenerItemKind::Washer)
    } else if low.contains("_nut")
        || low.contains("hex_nut")
        || low.contains("hex1_")
        || low.contains("hex3_")
        || low.contains("nyloc")
        || low.contains("cap_nut")
        || low.contains("flange_nut")
        || low.contains("double_nut")
    {
        Some(FastenerItemKind::Nut)
    } else if low.contains("_stud") || low.contains("stud_") || low.ends_with("stud") {
        Some(FastenerItemKind::Stud)
    } else if low.contains("bolt")
        || low.contains("screw")
        || low.contains("shcs")
        || low.contains("bhcs")
        || low.contains("csk")
        || low.contains("eyebolt")
        || low.ends_with("_socket")
        || low.ends_with("_hex")
        || low.ends_with("_button")
        || low.ends_with("_low")
        || low.ends_with("_ultralow")
        || low.ends_with("_pan")
        || low.ends_with("_truss")
        || low.ends_with("_flange")
    {
        Some(FastenerItemKind::Bolt)
    } else {
        Some(FastenerItemKind::Set)
    }
}

fn infer_size_token(spec_name: &str) -> Option<&'static str> {
    let up = spec_name.to_ascii_uppercase();
    for sz in ["M24", "M20", "M16", "M14", "M12", "M10", "M8", "M6", "M5", "M4", "M3"] {
        if let Some(pos) = up.find(sz) {
            let after = &up[pos + sz.len()..];
            let next_is_digit = after.chars().next().is_some_and(|c| c.is_ascii_digit());
            if !next_is_digit {
                return Some(sz);
            }
        }
    }
    None
}

fn estimate_row_torque(kind: &FastenerItemKind, spec_name: &str, material: &str) -> String {
    if !matches!(kind, FastenerItemKind::Bolt | FastenerItemKind::Stud | FastenerItemKind::Set) {
        return "-".to_string();
    }
    let Some(sz) = infer_size_token(spec_name) else {
        return "-".to_string();
    };
    let Some(sp) = find_fastener(sz) else {
        return "-".to_string();
    };
    let pitch_series = if spec_name.to_ascii_uppercase().contains("FINE") {
        "fine"
    } else {
        "coarse"
    };
    let low_mat = material.to_ascii_lowercase();
    let pclass = if low_mat.contains("12.9") || low_mat.contains("scm435") {
        PropertyClass::Class12_9
    } else if low_mat.contains("10.9") {
        PropertyClass::Class10_9
    } else if low_mat.contains("sus") || low_mat.contains("stainless") || low_mat.contains("a2") {
        PropertyClass::SusA2_70
    } else if low_mat.contains("brass") || low_mat.contains("c3604") {
        PropertyClass::Brass
    } else if low_mat.contains("titanium") || low_mat.contains("ti-") {
        PropertyClass::Titanium
    } else {
        PropertyClass::Class8_8
    };
    let m = calc_fastener_mechanics(
        sp,
        pitch_series,
        pclass,
        BaseMaterial::Steel,
        "through",
        20.0,
        35.0,
        0.0,
        "none",
        "socket",
    );
    format!("{:.1} N·m", m.torque_nm)
}

#[derive(Debug, Clone)]
pub(crate) struct FastenerMeasureItem {
    pub(crate) raw_name: String,
    pub(crate) material: String,
    pub(crate) mass_g: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct IfxBomRow {
    pub(crate) kind: FastenerItemKind,
    pub(crate) spec: String,
    pub(crate) qty: usize,
    pub(crate) finish: String,
    pub(crate) torque: String,
    pub(crate) mass_g: f64,
    pub(crate) raw_names: Vec<String>,
}

pub(crate) fn aggregate_ifx_bom(items: &[FastenerMeasureItem]) -> Vec<IfxBomRow> {
    let mut grouped: BTreeMap<(FastenerItemKind, String, String), IfxBomRow> = BTreeMap::new();
    for item in items {
        let Some(kind) = classify_ifx_body(&item.raw_name) else {
            continue;
        };
        let norm = normalize_ifx_body_name(&item.raw_name);
        let mat = if item.material.trim().is_empty() {
            "Steel".to_string()
        } else {
            item.material.trim().to_string()
        };
        let key = (kind.clone(), norm.clone(), mat.clone());
        let entry = grouped.entry(key).or_insert_with(|| {
            let torque = estimate_row_torque(&kind, &norm, &mat);
            IfxBomRow {
                kind,
                spec: norm,
                qty: 0,
                finish: mat,
                torque,
                mass_g: 0.0,
                raw_names: Vec::new(),
            }
        });
        entry.qty += 1;
        entry.mass_g += item.mass_g.max(0.0);
        entry.raw_names.push(item.raw_name.clone());
    }
    grouped.into_values().collect()
}

fn collect_measure_items() -> Result<Vec<FastenerMeasureItem>, PluginError> {
    let measure_info = run_cmd("inspect.measure", json!({}))?;
    let mut items = Vec::new();
    if let Some(bodies) = measure_info.get("bodies").and_then(|v| v.as_array()) {
        for b in bodies {
            let raw_name = b
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let material = b
                .get("material")
                .and_then(|v| v.as_str())
                .unwrap_or("Steel")
                .to_string();
            let mass_g = b.get("mass_g").and_then(|v| v.as_f64()).unwrap_or(0.0);
            items.push(FastenerMeasureItem {
                raw_name,
                material,
                mass_g,
            });
        }
    }
    Ok(items)
}

pub(crate) fn collect_and_update_ifx_bom(is_preview: bool) -> Result<Value, PluginError> {
    let token_json = design_state::get_token().ok();
    let doc_info = run_cmd("document.inspect", json!({}))?;
    let items = collect_measure_items()?;

    let doc_name = doc_info
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled")
        .to_string();

    let rows = aggregate_ifx_bom(&items);
    let total_parts: usize = rows.iter().map(|r| r.qty).sum();
    let total_sets: usize = rows
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                FastenerItemKind::Bolt
                    | FastenerItemKind::Stud
                    | FastenerItemKind::Pin
                    | FastenerItemKind::SheetHardware
                    | FastenerItemKind::Set
            )
        })
        .map(|r| r.qty)
        .sum();
    let total_mass_g: f64 = rows.iter().map(|r| r.mass_g).sum();
    let total_mass_g_rounded = (total_mass_g * 100.0).round() / 100.0;

    let audit_status = load_ifx_storage()
        .and_then(|doc| {
            doc.get("last_audit")
                .and_then(|a| a.get("summary"))
                .and_then(|s| s.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| tr!("미실행 (체결 검증 버튼 클릭)", "Not run yet").to_string());

    let mut datums = vec![
        Datum {
            path: "/summary/design_name".to_string(),
            value: UiValue::Text(doc_name.clone()),
        },
        Datum {
            path: "/summary/total_sets".to_string(),
            value: UiValue::Integer(total_sets as i64),
        },
        Datum {
            path: "/summary/total_parts".to_string(),
            value: UiValue::Integer(total_parts as i64),
        },
        Datum {
            path: "/summary/total_mass_g".to_string(),
            value: UiValue::Number(total_mass_g_rounded),
        },
        Datum {
            path: "/summary/audit_status".to_string(),
            value: UiValue::Text(audit_status.clone()),
        },
    ];

    for (idx, row) in rows.iter().enumerate() {
        datums.push(Datum {
            path: format!("/bom/{idx}/id"),
            value: UiValue::Text(format!("ifx-row-{idx}")),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/kind"),
            value: UiValue::Text(row.kind.label().to_string()),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/spec"),
            value: UiValue::Text(row.spec.clone()),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/qty"),
            value: UiValue::Integer(row.qty as i64),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/finish"),
            value: UiValue::Text(row.finish.clone()),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/torque"),
            value: UiValue::Text(row.torque.clone()),
        });
        datums.push(Datum {
            path: format!("/bom/{idx}/mass_g"),
            value: UiValue::Text(format!("{:.2}", row.mass_g)),
        });
    }

    if !is_preview {
        if let Err(e) = ui::set_data(IFX_BOM_PANEL_ID, &datums) {
            log::log(Level::Debug, &format!("[IFX BOM] panel update skipped: {e:?}"));
        }
    }

    Ok(json!({
        "status": "ok",
        "panel": IFX_BOM_PANEL_ID,
        "design_name": doc_name,
        "design_token": token_json,
        "total_sets": total_sets,
        "total_parts": total_parts,
        "bom_row_count": rows.len(),
        "total_mass_g": total_mass_g_rounded,
        "audit_status": audit_status
    }))
}

/// BOM 테이블 행 클릭 시 해당 규격 바디들을 3D 뷰포트에서 하이라이트(`select.set`)하고
/// `storage@0.1`에 선택된 규격을 기록해 `[선택 규격 수정]` 버튼과 연동합니다.
pub(crate) fn select_ifx_bom_row(params_json: &str) -> Result<String, PluginError> {
    let val: Value = serde_json::from_str(params_json).unwrap_or_else(|_| json!({}));
    let row_key = val
        .get("row")
        .or_else(|| val.get("row_id"))
        .or_else(|| val.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("ifx-row-0");

    let items = collect_measure_items()?;
    let rows = aggregate_ifx_bom(&items);
    if rows.is_empty() {
        return Ok(json!({ "status": "ok", "selected": 0 }).to_string());
    }

    let idx = row_key
        .strip_prefix("ifx-row-")
        .and_then(|s| s.parse::<usize>().ok())
        .or_else(|| {
            rows.iter()
                .position(|r| r.spec.eq_ignore_ascii_case(row_key))
        })
        .unwrap_or(0)
        .min(rows.len() - 1);

    let chosen = &rows[idx];
    let sel_items: Vec<Value> = chosen
        .raw_names
        .iter()
        .map(|b| json!({ "type": "body", "body": b }))
        .collect();
    if !sel_items.is_empty() {
        let _ = run_cmd("select.set", json!({ "items": sel_items }));
    }

    save_ifx_storage_patch(
        json!({
            "selected_bom_row": {
                "row_id": format!("ifx-row-{idx}"),
                "spec": chosen.spec,
                "bodies": chosen.raw_names
            }
        }),
        false,
    );

    Ok(json!({
        "status": "ok",
        "row_id": format!("ifx-row-{idx}"),
        "spec": chosen.spec,
        "selected": chosen.raw_names.len(),
        "bodies": chosen.raw_names
    })
    .to_string())
}

/// BOM 패널 `[선택 규격 수정]` 툴바 버튼: `forms@0.1` `forms.open("edit-fastener", ...)`으로
/// 현재 선택된 BOM 행의 규격 바디가 자동 채워진 체결 수정 다이얼로그를 즉시 엽니다.
pub(crate) fn open_edit_for_selected_bom_row(params_json: &str) -> Result<String, PluginError> {
    let val: Value = serde_json::from_str(params_json).unwrap_or_else(|_| json!({}));
    let mut bodies: Vec<String> = Vec::new();
    let mut spec_label = String::new();

    if let Some(arr) = val.get("bodies").and_then(|v| v.as_array()) {
        for b in arr {
            if let Some(s) = b.as_str() {
                bodies.push(s.to_string());
            }
        }
    }
    if bodies.is_empty() {
        if let Some(doc) = load_ifx_storage() {
            if let Some(sel) = doc.get("selected_bom_row") {
                spec_label = sel
                    .get("spec")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(arr) = sel.get("bodies").and_then(|v| v.as_array()) {
                    for b in arr {
                        if let Some(s) = b.as_str() {
                            bodies.push(s.to_string());
                        }
                    }
                }
            }
        }
    }
    if bodies.is_empty() {
        if let Ok(items) = collect_measure_items() {
            let rows = aggregate_ifx_bom(&items);
            if let Some(first_bolt) = rows
                .iter()
                .find(|r| matches!(r.kind, FastenerItemKind::Bolt | FastenerItemKind::Stud | FastenerItemKind::Set))
                .or_else(|| rows.first())
            {
                spec_label = first_bolt.spec.clone();
                bodies = first_bolt.raw_names.clone();
            }
        }
    }

    let sel_items: Vec<Value> = bodies
        .iter()
        .take(1)
        .map(|b| json!({ "type": "body", "body": b }))
        .collect();
    let form_params = json!({
        "selection": sel_items,
        "edit_scope": "same_spec"
    })
    .to_string();

    match forms::open("edit-fastener", &form_params) {
        Ok(()) => Ok(json!({
            "status": "ok",
            "opened": true,
            "entry": "edit-fastener",
            "spec": spec_label,
            "selected_count": sel_items.len()
        })
        .to_string()),
        Err(e) => {
            log::log(
                Level::Info,
                &format!("[IFX BOM] forms.open(edit-fastener) non-interactive or skipped: {e:?}"),
            );
            Ok(json!({
                "status": "interactive_required",
                "opened": false,
                "entry": "edit-fastener",
                "spec": spec_label,
                "selected_count": sel_items.len()
            })
            .to_string())
        }
    }
}

pub(crate) fn handle_ui_event(event: UiEvent) -> Result<(), PluginError> {
    if event.panel != IFX_BOM_PANEL_ID {
        return Ok(());
    }
    match event.event {
        EventKind::Press => match event.path.as_str() {
            "refresh-bom" => {
                let _ = collect_and_update_ifx_bom(false)?;
            }
            "check-fasteners" => {
                let _ = crate::dfm::run_check_fasteners("{}")?;
                let _ = collect_and_update_ifx_bom(false)?;
            }
            "open-edit-selected" => {
                let _ = open_edit_for_selected_bom_row("{}")?;
            }
            _ => {}
        },
        EventKind::Select => {
            if let Some(row_id) = event.row {
                let _ = select_ifx_bom_row(&json!({ "row": row_id }).to_string())?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ifx_bom_classification_and_grouping() {
        assert_eq!(classify_ifx_body("BasePlate"), None);
        assert_eq!(classify_ifx_body("IFX1_S1_SHCS_M8x25_Bolt"), Some(FastenerItemKind::Bolt));
        assert_eq!(classify_ifx_body("IFX1_S1_SHCS_M8x25_PW_Bot"), Some(FastenerItemKind::Washer));
        assert_eq!(classify_ifx_body("IFX1_S1_SHCS_M8x25_Nut_type1"), Some(FastenerItemKind::Nut));
        assert_eq!(classify_ifx_body("IFX_M6x20_DOWEL_PIN"), Some(FastenerItemKind::Pin));
        assert_eq!(classify_ifx_body("IFX_M8x40_STUD"), Some(FastenerItemKind::Stud));
        assert_eq!(classify_ifx_body("IFX_PEM_nut_M4"), Some(FastenerItemKind::SheetHardware));

        let items = vec![
            FastenerMeasureItem {
                raw_name: "BasePlate".into(),
                material: "Aluminum".into(),
                mass_g: 250.0,
            },
            FastenerMeasureItem {
                raw_name: "IFX1_S1_SHCS_M8x25_Bolt".into(),
                material: "Steel".into(),
                mass_g: 12.5,
            },
            FastenerMeasureItem {
                raw_name: "IFX2_S2_SHCS_M8x25_Bolt (IFX_Fasteners:1/IFX_SHCS_M8x25:2)".into(),
                material: "Steel".into(),
                mass_g: 12.5,
            },
            FastenerMeasureItem {
                raw_name: "IFX1_S1_SHCS_M8x25_Nut_type1".into(),
                material: "Steel".into(),
                mass_g: 5.2,
            },
        ];
        let rows = aggregate_ifx_bom(&items);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, FastenerItemKind::Bolt);
        assert_eq!(rows[0].qty, 2);
        assert!(rows[0].torque.contains("N·m"));
        assert!((rows[0].mass_g - 25.0).abs() < 1e-6);
        assert_eq!(rows[1].kind, FastenerItemKind::Nut);
        assert_eq!(rows[1].qty, 1);
        assert_eq!(rows[1].torque, "-");
    }
}
