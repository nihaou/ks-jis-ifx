//! SolidCraft KS·JIS 지능형 체결 (IFX v0.15.1) 도킹 패널 & 실시간 체결 BOM 모듈
//!
//! `ui@0.1` + `design@0.1` (`panel-dialog-plugin` 월드)를 구현하며,
//! `design.changed` 리스너 및 체결 생성·수정 완료 시 활성 어셈블리의
//! 볼트·와셔·너트 규격별 수량과 총 중량을 집계해 도킹 패널(`ifx-bom`)을 갱신한다.

use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::craft::plugin::design_state;
use crate::craft::plugin::log::{self, Level};
use crate::craft::plugin::types::{Datum, PluginError, Value as UiValue};
use crate::craft::plugin::ui::{
    self, ButtonSpec, Column, Declarations, DockZone, EventKind, Field, FieldKind, FormSpec,
    Layout, Node, PanelSpec, SelectionMode, TableSpec, Widget,
};
use crate::exports::craft::plugin::ui_provider::UiEvent;
use crate::run_cmd;

pub const IFX_BOM_PANEL_ID: &str = "ifx-bom";

pub(crate) fn describe_declarations() -> Declarations {
    let nodes = vec![
        Node {
            widget: Widget::Group(vec![1, 2, 3, 4]),
        },
        Node {
            widget: Widget::Toolbar(vec![ButtonSpec {
                label: tr!("BOM 새로고침", "Refresh BOM").to_string(),
                icon: None,
                entry: "refresh-bom".to_string(),
            }]),
        },
        Node {
            widget: Widget::Text(
                tr!(
                    "활성 어셈블리의 IFX 체결 세트 · 볼트 · 와셔 · 너트 실시간 집계",
                    "Live IFX fastener sets, bolts, washers & nuts BOM"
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
                        key: "mass_g".to_string(),
                        label: tr!("중량 (g)", "Mass (g)").to_string(),
                        unit: None,
                    },
                ],
                select: SelectionMode::Single,
                on_select: None,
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
    Washer,
    Nut,
    Set,
}

impl FastenerItemKind {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Bolt => tr!("볼트", "Bolt"),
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
        || low.contains("washer")
        || low.contains("_pw_")
        || low.contains("_sw_")
        || low.contains("_nut")
        || low.contains("hex1_")
        || low.contains("hex3_")
        || low.contains("nyloc")
        || low.contains("cap_nut")
        || low.contains("flange_nut");

    if !is_ifx {
        return None;
    }

    if low.contains("washer") || low.contains("_pw_") || low.contains("_sw_") || low.ends_with("_pw") || low.ends_with("_sw") {
        Some(FastenerItemKind::Washer)
    } else if low.contains("_nut") || low.contains("hex_nut") || low.contains("hex1_") || low.contains("hex3_") || low.contains("nyloc") || low.contains("cap_nut") || low.contains("flange_nut") {
        Some(FastenerItemKind::Nut)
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
    pub(crate) mass_g: f64,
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
        let entry = grouped.entry(key).or_insert_with(|| IfxBomRow {
            kind,
            spec: norm,
            qty: 0,
            finish: mat,
            mass_g: 0.0,
        });
        entry.qty += 1;
        entry.mass_g += item.mass_g.max(0.0);
    }
    grouped.into_values().collect()
}

pub(crate) fn collect_and_update_ifx_bom(is_preview: bool) -> Result<Value, PluginError> {
    let token_json = design_state::get_token().ok();
    let doc_info = run_cmd("document.inspect", json!({}))?;
    let measure_info = run_cmd("inspect.measure", json!({}))?;

    let doc_name = doc_info
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled")
        .to_string();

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

    let rows = aggregate_ifx_bom(&items);
    let total_parts: usize = rows.iter().map(|r| r.qty).sum();
    let total_sets: usize = rows
        .iter()
        .filter(|r| matches!(r.kind, FastenerItemKind::Bolt | FastenerItemKind::Set))
        .map(|r| r.qty)
        .sum();
    let total_mass_g: f64 = rows.iter().map(|r| r.mass_g).sum();
    let total_mass_g_rounded = (total_mass_g * 100.0).round() / 100.0;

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
        "total_mass_g": total_mass_g_rounded
    }))
}

pub(crate) fn handle_ui_event(event: UiEvent) -> Result<(), PluginError> {
    if event.panel == IFX_BOM_PANEL_ID
        && event.event == EventKind::Press
        && event.path == "refresh-bom"
    {
        let _ = collect_and_update_ifx_bom(false)?;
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
        assert!((rows[0].mass_g - 25.0).abs() < 1e-6);
        assert_eq!(rows[1].kind, FastenerItemKind::Nut);
        assert_eq!(rows[1].qty, 1);
    }
}
