#!/usr/bin/env python3
"""Update ks-jis-ifx plugin.json & plugin.en.json and external UI layouts to v0.5.0 (SolidCraft 0.71.0+)."""
import json
from pathlib import Path

PROJ_DIR = Path(__file__).resolve().parent.parent
LAYOUTS_DIR = PROJ_DIR / "layouts"
LAYOUTS_DIR.mkdir(parents=True, exist_ok=True)


def build_layout(is_en: bool) -> dict:
    return {
        "root": 0,
        "nodes": [
            {"widget": {"group": [1, 2, 3, 4]}},
            {
                "widget": {
                    "toolbar": [
                        {
                            "label": ("Refresh BOM" if is_en else "BOM 새로고침"),
                            "icon": None,
                            "entry": "refresh-bom",
                        },
                        {
                            "label": ("DFM Check" if is_en else "체결 검증 (DFM)"),
                            "icon": None,
                            "entry": "check-fasteners",
                        },
                        {
                            "label": ("Edit Selected" if is_en else "선택 규격 수정"),
                            "icon": None,
                            "entry": "open-edit-selected",
                        },
                    ]
                }
            },
            {
                "widget": {
                    "text": (
                        "Live IFX Fastener BOM, Torque & DFM Audit (click a row to highlight in 3D)"
                        if is_en
                        else "활성 어셈블리의 IFX 체결 BOM · 권장 토크 · DFM 검증 상태 (행 클릭 시 3D 선택)"
                    )
                }
            },
            {
                "widget": {
                    "form": {
                        "bind": "/summary",
                        "fields": [
                            {
                                "key": "design_name",
                                "label": ("Active Design" if is_en else "활성 도면"),
                                "kind": "text",
                                "choices": [],
                                "on_change": None,
                            },
                            {
                                "key": "total_sets",
                                "label": ("Fastener Sets" if is_en else "체결 세트 수"),
                                "kind": "number",
                                "choices": [],
                                "on_change": None,
                            },
                            {
                                "key": "total_parts",
                                "label": ("Total Fasteners" if is_en else "총 체결 부품 수"),
                                "kind": "number",
                                "choices": [],
                                "on_change": None,
                            },
                            {
                                "key": "total_mass_g",
                                "label": ("Total Mass (g)" if is_en else "총 체결 중량 (g)"),
                                "kind": "number",
                                "choices": [],
                                "on_change": None,
                            },
                            {
                                "key": "audit_status",
                                "label": ("Last DFM Audit" if is_en else "최근 DFM 검증"),
                                "kind": "text",
                                "choices": [],
                                "on_change": None,
                            },
                        ],
                    }
                }
            },
            {
                "widget": {
                    "table": {
                        "bind": "/bom",
                        "row_id": "id",
                        "columns": [
                            {"key": "kind", "label": ("Type" if is_en else "구분"), "unit": None},
                            {"key": "spec", "label": ("Fastener Spec" if is_en else "규격 / 품명"), "unit": None},
                            {"key": "qty", "label": ("Qty" if is_en else "수량"), "unit": None},
                            {"key": "finish", "label": ("Material" if is_en else "재질"), "unit": None},
                            {"key": "torque", "label": ("Torque" if is_en else "권장 토크"), "unit": None},
                            {"key": "mass_g", "label": ("Mass (g)" if is_en else "중량 (g)"), "unit": None},
                        ],
                        "select": "single",
                        "on_select": "select-bom-row",
                        "on_edit": None,
                    }
                }
            },
        ],
    }


def make_finish_prop(is_en: bool, include_keep: bool) -> dict:
    opts = []
    if include_keep:
        opts.append({"const": "keep", "title": ("Keep current" if is_en else "변경 안 함 (유지)")})
    opts.extend([
        {"const": "auto", "title": ("Auto by Head Type (Steel / Stainless)" if is_en else "자동 (소켓: 강철 / 기타: 스테인리스)")},
        {"const": "scm435_black", "title": ("Alloy Steel SCM435 (Black Oxide)" if is_en else "SCM435 합금강 (흑착색)")},
        {"const": "steel_zinc", "title": ("Carbon Steel (Zinc Plated)" if is_en else "탄소강 (아연도금)")},
        {"const": "sus304", "title": ("Stainless Steel (SUS304)" if is_en else "스테인리스 (SUS304)")},
        {"const": "brass", "title": ("Brass (C3604)" if is_en else "황동 (C3604)")},
        {"const": "titanium", "title": ("Titanium (Grade 5)" if is_en else "티타늄 (Grade 5)")},
    ])
    return {
        "type": "string",
        "title": ("Material / PBR Finish" if is_en else "재질 / 표면 처리 (PBR)"),
        "description": (
            "Assigns SI engineering material (physical_card) and Starter PBR appearance."
            if is_en
            else "SI 공학 물성(physical_card) 재질과 PBR 표면 외관을 일괄 부여합니다."
        ),
        "oneOf": opts,
        "default": ("keep" if include_keep else "auto"),
    }


def make_pitch_series_def(is_en: bool, include_keep: bool) -> dict:
    opts = []
    if include_keep:
        opts.append({"const": "keep", "title": ("Keep current" if is_en else "유지 (변경 안 함)")})
    opts.extend([
        {"const": "coarse", "title": ("Coarse Pitch (KS/JIS B 0205 Standard)" if is_en else "보통나사 (KS/JIS B 0205 표준)")},
        {"const": "fine", "title": ("Fine Pitch (KS/JIS B 0207, e.g. M8x1.0)" if is_en else "가는나사 / 세목 (KS/JIS B 0207, 예: M8×1.0)")},
    ])
    return {
        "type": "string",
        "title": ("Thread Pitch Series" if is_en else "나사 피치 계열 (보통 / 가는나사)"),
        "oneOf": opts,
        "default": ("keep" if include_keep else "coarse"),
    }


def make_property_class_def(is_en: bool, include_keep: bool) -> dict:
    opts = []
    if include_keep:
        opts.append({"const": "keep", "title": ("Keep current" if is_en else "유지 (변경 안 함)")})
    opts.extend([
        {"const": "auto", "title": ("Auto by Material / Head" if is_en else "자동 (재질·볼트 종류 기준)")},
        {"const": "4.8", "title": "4.8 (Rp0.2 340 MPa)"},
        {"const": "8.8", "title": "8.8 (Rp0.2 640 MPa)"},
        {"const": "10.9", "title": "10.9 (Rp0.2 940 MPa)"},
        {"const": "12.9", "title": "12.9 (SCM435, Rp0.2 1100 MPa)"},
        {"const": "a2-70", "title": "A2-70 (SUS304, 450 MPa)"},
        {"const": "a4-80", "title": "A4-80 (SUS316, 600 MPa)"},
        {"const": "brass", "title": ("Brass C3604" if is_en else "황동 C3604")},
        {"const": "titanium", "title": ("Titanium Gr5" if is_en else "티타늄 Grade 5")},
    ])
    return {
        "type": "string",
        "title": ("Property Class (Torque & Preload)" if is_en else "강도 등급 (권장 토크·축력·와셔 경도)"),
        "oneOf": opts,
        "default": ("keep" if include_keep else "auto"),
    }


def make_base_material_def(is_en: bool) -> dict:
    return {
        "type": "string",
        "title": ("Base Material (Min Thread Engagement)" if is_en else "모재 재질 (최소 유효 나사물림 기준)"),
        "oneOf": [
            {"const": "steel", "title": ("Steel (min 1.0D)" if is_en else "강재 / 스틸 (최소 1.0D)")},
            {"const": "cast_iron", "title": ("Cast Iron (min 1.25D)" if is_en else "주철 (최소 1.25D)")},
            {"const": "aluminum", "title": ("Aluminum (min 1.6D)" if is_en else "알루미늄 (최소 1.6D)")},
            {"const": "plastic", "title": ("Plastic / Resin (min 2.0D)" if is_en else "수지 / 플라스틱 (최소 2.0D)")},
        ],
        "default": "steel",
    }


def make_pattern_props(is_en: bool) -> list[tuple[str, dict]]:
    return [
        (
            "pattern_mode",
            {
                "type": "string",
                "title": ("Sketchless Bolt Pattern (PCD / Grid)" if is_en else "무스케치 패턴 전개 (PCD 원형 / 직사각 격자)"),
                "oneOf": [
                    {"const": "none", "title": ("Single / Selected Locations" if is_en else "단일 / 선택한 위치 그대로")},
                    {"const": "pcd", "title": ("Circular Bolt Circle (PCD)" if is_en else "원형 볼트 배열 (PCD)")},
                    {"const": "grid", "title": ("Rectangular X×Y Grid" if is_en else "직사각 X×Y 격자 배열")},
                ],
                "default": "none",
            },
        ),
        (
            "pattern_count",
            {
                "type": "integer",
                "title": ("PCD Bolt Count" if is_en else "PCD 볼트 개수"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "pcd"},
                "minimum": 2,
                "maximum": 64,
                "default": 4,
            },
        ),
        (
            "pattern_pcd_mm",
            {
                "type": "number",
                "title": ("Pitch Circle Diameter (PCD, mm)" if is_en else "피치원 지름 (PCD, mm)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "pcd"},
                "minimum": 4,
                "maximum": 2000,
                "default": 60,
                "unit": "mm",
            },
        ),
        (
            "pattern_start_angle_deg",
            {
                "type": "number",
                "title": ("PCD Start Angle (deg)" if is_en else "PCD 시작 각도 (°)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "pcd"},
                "minimum": -360,
                "maximum": 360,
                "default": 0,
                "unit": "deg",
            },
        ),
        (
            "pattern_cols",
            {
                "type": "integer",
                "title": ("Grid Columns (X)" if is_en else "격자 열 수 (X)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "grid"},
                "minimum": 1,
                "maximum": 16,
                "default": 2,
            },
        ),
        (
            "pattern_rows",
            {
                "type": "integer",
                "title": ("Grid Rows (Y)" if is_en else "격자 행 수 (Y)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "grid"},
                "minimum": 1,
                "maximum": 16,
                "default": 2,
            },
        ),
        (
            "pattern_pitch_x_mm",
            {
                "type": "number",
                "title": ("Grid Pitch X (mm)" if is_en else "격자 X 간격 (mm)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "grid"},
                "minimum": 2,
                "maximum": 1000,
                "default": 30,
                "unit": "mm",
            },
        ),
        (
            "pattern_pitch_y_mm",
            {
                "type": "number",
                "title": ("Grid Pitch Y (mm)" if is_en else "격자 Y 간격 (mm)"),
                "x-solidcraft-visible-when": {"field": "pattern_mode", "eq": "grid"},
                "minimum": 2,
                "maximum": 1000,
                "default": 30,
                "unit": "mm",
            },
        ),
    ]


def upsert_oneof(opts: list[dict], new_item: dict) -> list[dict]:
    c = new_item["const"]
    out = [x for x in opts if x.get("const") != c]
    out.append(new_item)
    return out


def insert_after(d: dict, after_key: str, new_key: str, new_val: dict) -> dict:
    out = {}
    inserted = False
    for k, v in d.items():
        if k == new_key:
            continue
        out[k] = v
        if k == after_key:
            out[new_key] = new_val
            inserted = True
    if not inserted:
        out[new_key] = new_val
    return out


def insert_many_after(d: dict, after_key: str, pairs: list[tuple[str, dict]]) -> dict:
    cur = d
    anchor = after_key
    for k, v in pairs:
        cur = insert_after(cur, anchor, k, v)
        anchor = k
    return cur


def make_delete_entry(is_en: bool) -> dict:
    lbl = "Delete Fasteners (IFX)" if is_en else "KS·JIS 체결 삭제 (IFX)"
    return {
        "name": "delete-fastener",
        "effect": "edit",
        "input_schema": {
            "type": "object",
            "title": lbl,
            "x-solidcraft-icon": "icons/delete_ifx.svg",
            "x-solidcraft-submit-label": ("Delete Fasteners" if is_en else "체결 일괄 삭제"),
            "x-solidcraft-field-order": "declared",
            "properties": {
                "selection": {
                    "type": "array",
                    "title": ("Select IFX Fasteners to Delete" if is_en else "삭제할 IFX 볼트·와셔·너트 선택"),
                    "description": (
                        "Click any bolt, washer, or nut in a fastener set. Leave empty when Delete Scope is All."
                        if is_en
                        else "삭제할 체결 세트의 볼트·와셔·너트 중 아무 부품이나 클릭하세요. (전체 삭제 시 생략 가능)"
                    ),
                    "x-solidcraft-selection": {
                        "version": 1,
                        "accept": ["body", "face", "edge", "vertex"],
                    },
                },
                "delete_scope": {
                    "type": "string",
                    "title": ("Delete Scope" if is_en else "삭제 범위"),
                    "oneOf": [
                        {"const": "selected", "title": ("Selected Fastener Set(s)" if is_en else "선택한 체결 세트만 삭제")},
                        {"const": "same_spec", "title": ("All Instances of Same Spec" if is_en else "동일 규격 전체 일괄 삭제")},
                        {"const": "all", "title": ("All IFX Fasteners in Design" if is_en else "도면 내 IFX 체결 전체 삭제")},
                    ],
                    "default": "selected",
                },
                "delete_associated_holes": {
                    "type": "boolean",
                    "title": ("Also delete associated IFX cut holes" if is_en else "연관된 IFX 가공 홀 피처도 함께 삭제"),
                    "default": False,
                },
            },
        },
        "slots": [
            {"kind": "menu", "name": "Plugins", "label": lbl},
            {"kind": "ribbon", "name": "Model", "label": lbl, "model_group": False},
        ],
    }


def make_check_entry(is_en: bool) -> dict:
    lbl = "Fastener DFM Audit (IFX)" if is_en else "KS·JIS 체결 검증·통일 (IFX)"
    return {
        "name": "check-fasteners",
        "effect": "edit",
        "input_schema": {
            "type": "object",
            "title": lbl,
            "x-solidcraft-icon": "icons/check_ifx.svg",
            "x-solidcraft-submit-label": ("Run DFM Audit" if is_en else "DFM 검증 실행"),
            "x-solidcraft-field-order": "declared",
            "properties": {
                "base_material": {"$ref": "#/$defs/base_material"},
                "check_socket_reach": {
                    "type": "boolean",
                    "title": ("Check Wrench / Socket Tool Clearance" if is_en else "렌치·소켓 공구 접근 공간 검증 (inspect.socket_reach)"),
                    "default": True,
                },
                "socket_reach_length_mm": {
                    "type": "number",
                    "title": ("Socket Wrench Clearance Length (mm)" if is_en else "공구 접근 검증 길이 (mm)"),
                    "x-solidcraft-visible-when": {"field": "check_socket_reach", "eq": True},
                    "minimum": 10,
                    "maximum": 300,
                    "default": 40,
                    "unit": "mm",
                },
                "max_orphan_count": {
                    "type": "integer",
                    "title": ("SKU Rationalization Max Orphan Count" if is_en else "규격 통일 대상 최대 수량 (소량 규격 통합)"),
                    "minimum": 1,
                    "maximum": 20,
                    "default": 2,
                },
                "max_extension_mm": {
                    "type": "number",
                    "title": ("Max Length Extension for SKU Consolidation (mm)" if is_en else "규격 통일 허용 최대 길이 연장 (mm)"),
                    "minimum": 1,
                    "maximum": 25,
                    "default": 5,
                    "unit": "mm",
                },
                "apply_rationalization": {
                    "type": "boolean",
                    "title": ("Auto-apply safe SKU consolidations" if is_en else "안전 검증된 규격 통일 후보 자동 일괄 적용"),
                    "default": False,
                },
                "highlight_issues": {
                    "type": "boolean",
                    "title": ("Highlight clashes & blocked fasteners in 3D" if is_en else "간섭·공구 간섭 부품 3D 뷰포트 자동 선택"),
                    "default": True,
                },
            },
        },
        "slots": [
            {"kind": "menu", "name": "Plugins", "label": lbl},
            {"kind": "ribbon", "name": "Model", "label": lbl, "model_group": False},
        ],
    }


def make_sheet_hw_entry(is_en: bool) -> dict:
    lbl = "Sheet Metal PEM Hardware (IFX)" if is_en else "KS·JIS 판금 압입 하드웨어 (PEM)"
    props = {
        "selection": {
            "$ref": "#/$defs/pick_geom",
            "title": ("1. Sheet Face / Point / Hole / Vertex" if is_en else "1. 판금 면 / 점 / 홀 / 꼭짓점 선택"),
        },
        "hardware_kind": {
            "type": "string",
            "title": ("PEM Hardware Kind" if is_en else "압입 하드웨어 종류"),
            "oneOf": [
                {"const": "nut", "title": ("Clinch Nut (PEM S/CLS)" if is_en else "클린치 너트 (PEM S/CLS)")},
                {"const": "flush_nut", "title": ("Flush Nut (PEM F)" if is_en else "플러시 너트 (PEM F)")},
                {"const": "stud", "title": ("Clinch Stud (PEM FH)" if is_en else "클린치 스터드 (PEM FH)")},
                {"const": "standoff", "title": ("Clinch Standoff (PEM SO)" if is_en else "클린치 스탠드오프 (PEM SO)")},
            ],
            "default": "nut",
        },
        "thread": {
            "type": "string",
            "title": ("Thread Size" if is_en else "나사 규격"),
            "oneOf": [{"const": s, "title": s} for s in ["M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10"]],
            "default": "M4",
        },
        "length": {
            "type": "number",
            "title": ("Stud / Standoff Length (mm)" if is_en else "스터드 / 스탠드오프 길이 (mm)"),
            "x-solidcraft-visible-when": {"field": "hardware_kind", "in": ["stud", "standoff"]},
            "minimum": 3,
            "maximum": 60,
            "default": 12,
            "unit": "mm",
        },
        "flip": {
            "type": "boolean",
            "title": ("Flip Press-In Side" if is_en else "압입 방향 반전"),
            "default": False,
        },
        "auto_recognize_sheet": {
            "type": "boolean",
            "title": ("Auto-convert solid plate to Sheet Metal" if is_en else "일반 솔리드 판재 자동 판금 변환 (sheet.recognize)"),
            "default": True,
        },
    }
    for k, v in make_pattern_props(is_en):
        props[k] = v
    return {
        "name": "place-sheet-hardware",
        "effect": "edit",
        "input_schema": {
            "type": "object",
            "title": lbl,
            "x-solidcraft-icon": "icons/pem.svg",
            "x-solidcraft-submit-label": ("Place PEM Hardware" if is_en else "PEM 하드웨어 배치"),
            "x-solidcraft-field-order": "declared",
            "properties": props,
            "required": ["hardware_kind", "thread"],
        },
        "slots": [
            {"kind": "menu", "name": "Plugins", "label": lbl},
            {"kind": "ribbon", "name": "Model", "label": lbl, "model_group": False},
        ],
    }


def update_manifest(path: Path, is_en: bool) -> dict:
    pj = json.loads(path.read_text(encoding="utf-8"))
    pj["version"] = "0.5.0"
    pj["min_host_version"] = "0.71.0"
    pj["description"] = (
        "Creo IFX-style KS/JIS fastener suite for SolidCraft v0.71+: 13 fastener types, auto-joints, multi-plate stacks, PCD/grid patterns, torque/DFM audit, PEM hardware & interactive BOM."
        if is_en
        else "SolidCraft v0.71+ KS·JIS 지능형 체결(IFX): 13종 체결·자동 조인트·다판 스택·PCD/격자 패턴·토크/DFM 검증·판금 PEM·실시간 BOM."
    )
    assert len(pj["description"]) <= 240, f"description too long: {len(pj['description'])}"
    pj["updates"] = {"github": "nihaou/ks-jis-ifx"}
    pj["capabilities"] = [
        "commands@0.2",
        "dialog@0.1",
        "user-storage@0.1",
        "design@0.1",
        "ui@0.1",
        "storage@0.1",
        "forms@0.1",
    ]

    defs = pj.get("$defs", {})
    if "pick_geom" in defs and isinstance(defs["pick_geom"], dict):
        sel_meta = defs["pick_geom"].get("x-solidcraft-selection")
        if isinstance(sel_meta, dict):
            sel_meta["accept"] = ["sketch_curve", "sketch_point", "vertex", "edge", "face"]
    for dk in ("grip_thickness_make", "manual_length", "cb_dia_extra_make", "cb_depth_extra_make"):
        if dk in defs and isinstance(defs[dk], dict):
            defs[dk]["unit"] = "mm"

    # 13종 헤드/핀/스터드 확장
    if "head_type_make" in defs:
        defs["head_type_make"]["title"] = (
            "Fastener Type (KS/JIS/ISO 13 Types)"
            if is_en
            else "볼트 / 나사 / 핀 종류 (KS·JIS·ISO 13종)"
        )
        opts = list(defs["head_type_make"].get("oneOf", []))
        opts = upsert_oneof(
            opts,
            {
                "const": "dowel_pin",
                "title": ("Dowel Pin (JIS B 1354, H7 Fit)" if is_en else "평행핀 / 다웰핀 (JIS B 1354, H7 리머홀)"),
                "x-solidcraft-icon": "icons/dowel.svg",
            },
        )
        opts = upsert_oneof(
            opts,
            {
                "const": "stud",
                "title": ("Double-End Stud Bolt (JIS B 1173)" if is_en else "스터드 볼트 / 양단나사 (JIS B 1173)"),
                "x-solidcraft-icon": "icons/stud.svg",
            },
        )
        defs["head_type_make"]["oneOf"] = opts

    # 큰평와셔(JIS B 1256 Large) 확장
    for wk in ("washer_make", "washer_edit"):
        if wk in defs:
            wopts = list(defs[wk].get("oneOf", []))
            wopts = upsert_oneof(
                wopts,
                {
                    "const": "large_plain",
                    "title": ("Large Plain Washer (JIS B 1256 / Slot)" if is_en else "큰평와셔 (JIS B 1256 / 장공용)"),
                },
            )
            wopts = upsert_oneof(
                wopts,
                {
                    "const": "large_plain_spring",
                    "title": ("Large Plain + Spring Washer" if is_en else "큰평와셔 + 스프링와셔"),
                },
            )
            defs[wk]["oneOf"] = wopts

    # 플랜지·캡·더블 너트 확장
    if "nut_type_make" in defs:
        nopts = list(defs["nut_type_make"].get("oneOf", []))
        for nitem in [
            {"const": "flange_nut", "title": ("Hex Flange Nut (JIS B 1190)" if is_en else "육각 플랜지 너트 (JIS B 1190)")},
            {"const": "cap_nut", "title": ("Acorn Cap Nut (JIS B 1183)" if is_en else "캡 너트 / 돔너트 (JIS B 1183)")},
            {"const": "double_nut", "title": ("Double Lock Nut (JIS B 1181 Type1+3)" if is_en else "더블 로크너트 (1종+3종 풀림방지)")},
        ]:
            nopts = upsert_oneof(nopts, nitem)
        # Keep "none" at the end
        none_opt = [x for x in nopts if x.get("const") == "none"]
        nopts = [x for x in nopts if x.get("const") != "none"] + none_opt
        defs["nut_type_make"]["oneOf"] = nopts
        vw = defs["nut_type_make"].get("x-solidcraft-visible-when", {})
        for cond in vw.get("all", []):
            if cond.get("field") == "head_type" and isinstance(cond.get("in"), list):
                if "stud" not in cond["in"]:
                    cond["in"].append("stud")

    defs["pitch_series_make"] = make_pitch_series_def(is_en, False)
    defs["pitch_series_edit"] = make_pitch_series_def(is_en, True)
    defs["property_class_make"] = make_property_class_def(is_en, False)
    defs["property_class_edit"] = make_property_class_def(is_en, True)
    defs["base_material"] = make_base_material_def(is_en)
    pj["$defs"] = defs

    rt = pj["runtime"]
    rt["data_format"] = 1
    limits = rt.get("limits", {})
    limits.pop("host_calls", None)
    rt["limits"] = limits

    rt["ribbon_groups"] = [
        {
            "label": ("KS/JIS Fasteners (IFX)" if is_en else "KS·JIS 체결 (IFX)"),
            "icon": "icons/ifx.svg",
            "entries": [
                "make-fastener",
                "edit-fastener",
                "delete-fastener",
                "check-fasteners",
                "place-sheet-hardware",
                "manage-presets",
            ],
        }
    ]

    cmds = list(rt.get("commands", []))
    for extra in (
        "solid.hole",
        "material.assign",
        "material.create",
        "appearance.assign",
        "component.properties",
        "inspect.holes",
        "inspect.hole_stacks",
        "inspect.socket_reach",
        "inspect.interference",
        "inspect.fastener_rationalize",
        "sheet.hardware",
        "sheet.recognize",
        "joint.as_built",
        "joint.rigid_group",
        "storage.get",
        "storage.set",
        "storage.patch",
        "timeline.delete",
    ):
        if extra not in cmds:
            cmds.append(extra)
    rt["commands"] = cmds

    slot_labels = {
        "make-fastener": ("KS/JIS Fasteners (IFX)" if is_en else "KS·JIS 체결 (IFX)"),
        "edit-fastener": ("Edit Fasteners (IFX)" if is_en else "KS·JIS 체결 수정 (IFX)"),
        "manage-presets": ("Fastener Presets (IFX)" if is_en else "KS·JIS 프리셋 관리 (IFX)"),
    }

    drop_names = {
        "refresh-bom",
        "select-bom-row",
        "open-edit-selected",
        "delete-fastener",
        "check-fasteners",
        "place-sheet-hardware",
    }
    entries = [e for e in rt["entries"] if e.get("name") not in drop_names]
    for e in entries:
        ename = e.get("name")
        if ename in slot_labels:
            lbl = slot_labels[ename]
            e["slots"] = [
                {"kind": "menu", "name": "Plugins", "label": lbl},
                {"kind": "ribbon", "name": "Model", "label": lbl, "model_group": False},
            ]
        schema = e.get("input_schema", {})
        props = schema.get("properties", {})
        if ename == "make-fastener":
            schema["x-solidcraft-submit-label"] = "Place Fasteners" if is_en else "체결 생성"
            if "summary" in props:
                props["summary"]["maxLength"] = 260
            props = insert_many_after(
                props,
                "face_pick_mode",
                [
                    (
                        "auto_fill_same_holes",
                        {
                            "type": "boolean",
                            "title": (
                                "Auto-fill all matching holes on body (inspect.holes)"
                                if is_en
                                else "동일 규격 홀 원클릭 자동 채우기 (inspect.holes)"
                            ),
                            "default": False,
                        },
                    ),
                ]
                + make_pattern_props(is_en),
            )
            props = insert_many_after(
                props,
                "thread_mode",
                [
                    ("pitch_series", {"$ref": "#/$defs/pitch_series_make"}),
                    (
                        "thread_hand",
                        {
                            "type": "string",
                            "title": ("Thread Hand" if is_en else "나사 방향 (오른나사 / 왼나사)"),
                            "oneOf": [
                                {"const": "right", "title": ("Right-Hand (Standard)" if is_en else "오른나사 (표준)")},
                                {"const": "left", "title": ("Left-Hand (LH)" if is_en else "왼나사 (LH)")},
                            ],
                            "default": "right",
                        },
                    ),
                    (
                        "thread_class",
                        {
                            "type": "string",
                            "title": ("ISO Thread Tolerance Class" if is_en else "나사 공차 등급 (ISO 965)"),
                            "oneOf": [
                                {"const": "6H", "title": "6H (Standard Internal)"},
                                {"const": "6G", "title": "6G (Coated / Clearance)"},
                            ],
                            "default": "6H",
                        },
                    ),
                    ("property_class", {"$ref": "#/$defs/property_class_make"}),
                    ("base_material", {"$ref": "#/$defs/base_material"}),
                    ("finish", make_finish_prop(is_en, False)),
                ],
            )
            if "top_washer" in props:
                vw = props["top_washer"].get("x-solidcraft-visible-when", {})
                if isinstance(vw.get("in"), list) and "stud" not in vw["in"]:
                    vw["in"].append("stud")
            if "bottom_washer" in props:
                vw = props["bottom_washer"].get("x-solidcraft-visible-when", {})
                for cond in vw.get("all", []):
                    if cond.get("field") == "head_type" and isinstance(cond.get("in"), list):
                        if "stud" not in cond["in"]:
                            cond["in"].append("stud")
            props = insert_after(
                props,
                "bottom_washer",
                "auto_slot_large_washer",
                {
                    "type": "boolean",
                    "title": (
                        "Auto-upgrade to Large Plain Washer on Obround Slots"
                        if is_en
                        else "장공(Slot) 감지 시 JIS B 1256 큰평와셔 자동 승격"
                    ),
                    "default": True,
                },
            )
            props = insert_after(
                props,
                "cut_counterbore",
                "cut_far_counterbore",
                {
                    "type": "boolean",
                    "title": (
                        "Cut Far-Side Counterbore (Recessed Nut Pocket)"
                        if is_en
                        else "반대면 카운터보어 가공 (너트 매립 자리파기)"
                    ),
                    "x-solidcraft-visible-when": {
                        "all": [
                            {"field": "assembly_type", "eq": "through"},
                            {"field": "cut_holes", "eq": True},
                        ]
                    },
                    "default": False,
                },
            )
            props = insert_after(
                props,
                "share_instances",
                "joint_mode",
                {
                    "type": "string",
                    "title": ("Assembly Joint Auto-Bind" if is_en else "어셈블리 조인트 자동 구속 (joint.as_built)"),
                    "x-solidcraft-visible-when": {"field": "use_component", "eq": True},
                    "oneOf": [
                        {"const": "auto", "title": ("Auto Rigid Joint + Rigid Group" if is_en else "자동 강체 조인트 + 세트 리지드 그룹 (권장)")},
                        {"const": "rigid", "title": ("Force Rigid Joint" if is_en else "강체 조인트 강제 적용")},
                        {"const": "none", "title": ("No Joints (Position Only)" if is_en else "조인트 생략 (좌표 배치만)")},
                    ],
                    "default": "auto",
                },
            )
            schema["properties"] = props
        elif ename == "edit-fastener":
            schema["x-solidcraft-submit-label"] = "Apply Fastener Edit" if is_en else "체결 수정 적용"
            if "head_type" in props:
                hopts = list(props["head_type"].get("oneOf", []))
                hopts = upsert_oneof(
                    hopts,
                    {
                        "const": "dowel_pin",
                        "title": ("Dowel Pin (JIS B 1354)" if is_en else "평행핀 / 다웰핀 (JIS B 1354)"),
                        "x-solidcraft-icon": "icons/dowel.svg",
                    },
                )
                hopts = upsert_oneof(
                    hopts,
                    {
                        "const": "stud",
                        "title": ("Double-End Stud Bolt (JIS B 1173)" if is_en else "스터드 볼트 (JIS B 1173)"),
                        "x-solidcraft-icon": "icons/stud.svg",
                    },
                )
                props["head_type"]["oneOf"] = hopts
            if "nut_type" in props:
                nopts = list(props["nut_type"].get("oneOf", []))
                for nitem in [
                    {"const": "flange_nut", "title": ("Hex Flange Nut (JIS B 1190)" if is_en else "육각 플랜지 너트 (JIS B 1190)")},
                    {"const": "cap_nut", "title": ("Acorn Cap Nut (JIS B 1183)" if is_en else "캡 너트 (JIS B 1183)")},
                    {"const": "double_nut", "title": ("Double Lock Nut (JIS B 1181)" if is_en else "더블 로크너트 (1종+3종)")},
                ]:
                    nopts = upsert_oneof(nopts, nitem)
                none_opt = [x for x in nopts if x.get("const") == "none"]
                props["nut_type"]["oneOf"] = [x for x in nopts if x.get("const") != "none"] + none_opt
            props = insert_many_after(
                props,
                "thread_mode",
                [
                    ("pitch_series", {"$ref": "#/$defs/pitch_series_edit"}),
                    ("property_class", {"$ref": "#/$defs/property_class_edit"}),
                    ("finish", make_finish_prop(is_en, True)),
                ],
            )
            schema["properties"] = props
        elif ename == "manage-presets":
            schema["x-solidcraft-submit-label"] = "Run Preset Action" if is_en else "프리셋 실행"

    # Insert new commercial CAD commands right after edit-fastener
    ordered_entries = []
    for e in entries:
        ordered_entries.append(e)
        if e.get("name") == "edit-fastener":
            ordered_entries.append(make_delete_entry(is_en))
            ordered_entries.append(make_check_entry(is_en))
            ordered_entries.append(make_sheet_hw_entry(is_en))

    ordered_entries.extend([
        {
            "name": "refresh-bom",
            "kind": "command",
            "effect": "read",
            "slots": [],
            "input_schema": {
                "type": "object",
                "title": ("Refresh Fastener BOM" if is_en else "체결 BOM 새로고침"),
                "description": (
                    "Reads active assembly fasteners and updates the KS/JIS Fastener BOM panel."
                    if is_en
                    else "활성 어셈블리의 IFX 체결 부품을 집계해 도킹 BOM 패널을 갱신합니다."
                ),
                "properties": {},
            },
        },
        {
            "name": "select-bom-row",
            "kind": "command",
            "effect": "edit",
            "slots": [],
            "input_schema": {
                "type": "object",
                "title": ("Select BOM Row in 3D" if is_en else "BOM 행 3D 선택"),
                "properties": {
                    "row": {
                        "type": "string",
                        "title": ("Row ID" if is_en else "행 ID"),
                        "default": "ifx-row-0",
                    }
                },
            },
        },
        {
            "name": "open-edit-selected",
            "kind": "command",
            "effect": "read",
            "slots": [],
            "input_schema": {
                "type": "object",
                "title": ("Open Edit Dialog for Selected BOM Row" if is_en else "선택 BOM 규격 수정 열기"),
                "properties": {},
            },
        },
    ])
    rt["entries"] = ordered_entries

    rt["listeners"] = [
        {"entry": "refresh-bom", "on": ["design.changed", "design.links_changed"]}
    ]
    rt["ui"] = {
        "ui_version": 1,
        "panels": [
            {
                "id": "ifx-bom",
                "title": ("KS/JIS Fastener BOM" if is_en else "KS·JIS 체결 BOM 요약"),
                "zones": ["right", "bottom"],
                "layout": {"file": "layouts/ifx-bom.json"},
            }
        ],
        "workspaces": [],
    }
    return pj


def strip_text(obj, parent_key=""):
    if isinstance(obj, dict):
        return {
            k: strip_text(v, k)
            for k, v in obj.items()
            if k
            not in (
                "title",
                "description",
                "name",
                "label",
                "text",
                "x-solidcraft-section",
                "x-solidcraft-submit-label",
            )
            and not (k == "default" and parent_key in ("summary", "cb_spec_preview"))
        }
    if isinstance(obj, list):
        return [strip_text(x, parent_key) for x in obj]
    return obj


def main():
    ko_layout = build_layout(False)
    en_layout = build_layout(True)
    assert strip_text(ko_layout) == strip_text(en_layout), "Layout KO/EN parity mismatch!"
    (LAYOUTS_DIR / "ifx-bom.json").write_text(
        json.dumps(ko_layout, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    (LAYOUTS_DIR / "ifx-bom-en.json").write_text(
        json.dumps(en_layout, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )

    ko_pj = update_manifest(PROJ_DIR / "plugin.json", False)
    en_pj = update_manifest(PROJ_DIR / "plugin.en.json", True)
    assert strip_text(ko_pj) == strip_text(en_pj), "Manifest KO/EN parity mismatch!"

    (PROJ_DIR / "plugin.json").write_text(
        json.dumps(ko_pj, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    (PROJ_DIR / "plugin.en.json").write_text(
        json.dumps(en_pj, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )

    ko_len = len(json.dumps(ko_pj, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
    en_len = len(json.dumps(en_pj, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
    print(
        f"Updated ks-jis-ifx manifests & layouts (v0.5.0): KO={ko_len:,} B, EN={en_len:,} B (limit 65,536 B), parity OK!"
    )
    assert ko_len < 65536 and en_len < 65536, f"Manifest exceeds 65,536 B: KO={ko_len}, EN={en_len}"


if __name__ == "__main__":
    main()
