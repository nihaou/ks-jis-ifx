#!/usr/bin/env python3
"""Update ks-jis-ifx plugin.json & plugin.en.json and external UI layouts to v0.2.0 (SolidCraft 0.61.0+)."""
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
                        }
                    ]
                }
            },
            {
                "widget": {
                    "text": (
                        "Live IFX fastener sets, bolts, washers & nuts BOM"
                        if is_en
                        else "활성 어셈블리의 IFX 체결 세트 · 볼트 · 와셔 · 너트 실시간 집계"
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
                            {"key": "mass_g", "label": ("Mass (g)" if is_en else "중량 (g)"), "unit": None},
                        ],
                        "select": "single",
                        "on_select": None,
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
            "Assigns physical material density and Starter PBR appearance to created fasteners."
            if is_en
            else "체결 부품에 물리 재질(밀도/질량)과 PBR 표면 외관을 일괄 부여합니다."
        ),
        "oneOf": opts,
        "default": ("keep" if include_keep else "auto"),
    }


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


def update_manifest(path: Path, is_en: bool) -> dict:
    pj = json.loads(path.read_text(encoding="utf-8"))
    pj["version"] = "0.2.0"
    pj["min_host_version"] = "0.61.0"
    pj["updates"] = {"github": "nihaou/ks-jis-ifx"}
    pj["capabilities"] = [
        "commands@0.2",
        "dialog@0.1",
        "user-storage@0.1",
        "design@0.1",
        "ui@0.1",
    ]

    # SolidCraft v0.60+ native length fields ("unit": "mm" enables unit conversion & arithmetic expressions)
    defs = pj.get("$defs", {})
    for dk in ("grip_thickness_make", "manual_length", "cb_dia_extra_make", "cb_depth_extra_make"):
        if dk in defs and isinstance(defs[dk], dict):
            defs[dk]["unit"] = "mm"

    rt = pj["runtime"]
    # Remove host_calls > 256 so default host policy passes `plugin check` out of the box
    limits = rt.get("limits", {})
    limits.pop("host_calls", None)
    rt["limits"] = limits

    rt["ribbon_groups"] = [
        {
            "label": ("KS/JIS Fasteners (IFX)" if is_en else "KS·JIS 체결 (IFX)"),
            "icon": "icons/ifx.svg",
            "entries": ["make-fastener", "edit-fastener", "manage-presets"],
        }
    ]

    cmds = list(rt.get("commands", []))
    for extra in ("solid.hole", "material.assign", "appearance.assign", "component.properties"):
        if extra not in cmds:
            cmds.append(extra)
    rt["commands"] = cmds

    slot_labels = {
        "make-fastener": ("KS/JIS Fasteners (IFX)" if is_en else "KS·JIS 체결 (IFX)"),
        "edit-fastener": ("Edit Fasteners (IFX)" if is_en else "KS·JIS 체결 수정 (IFX)"),
        "manage-presets": ("Fastener Presets (IFX)" if is_en else "KS·JIS 프리셋 관리 (IFX)"),
    }

    entries = [e for e in rt["entries"] if e.get("name") != "refresh-bom"]
    for e in entries:
        ename = e.get("name")
        if ename in slot_labels:
            lbl = slot_labels[ename]
            e["slots"] = [
                {"kind": "menu", "name": "Plugins", "label": lbl},
                {"kind": "ribbon", "name": "Model", "label": lbl, "model_group": False},
            ]
        props = e.get("input_schema", {}).get("properties", {})
        if ename == "make-fastener":
            props = insert_after(props, "thread_mode", "finish", make_finish_prop(is_en, False))
            # v0.61.0 dynamic hook choices for saved preset names in dropdown
            if "preset" in props and isinstance(props["preset"], dict):
                pr = props["preset"]
                pr.pop("oneOf", None)
                pr.pop("enum", None)
                pr["type"] = "string"
                pr["x-solidcraft-choices"] = "hook"
                pr["default"] = "custom"
            e["input_schema"]["properties"] = props
        elif ename == "edit-fastener":
            props = insert_after(props, "thread_mode", "finish", make_finish_prop(is_en, True))
            if "grip_thickness_override" in props and isinstance(props["grip_thickness_override"], dict):
                props["grip_thickness_override"]["unit"] = "mm"
            e["input_schema"]["properties"] = props
        elif ename == "manage-presets":
            if "slot" in props and isinstance(props["slot"], dict):
                props["slot"] = {
                    "type": "string",
                    "title": (
                        "Preset Slot (Saved Globally on PC)"
                        if is_en
                        else "프리셋 슬롯 (PC 전역 영구 저장)"
                    ),
                    "x-solidcraft-choices": "hook",
                    "default": "user_1",
                }
            e["input_schema"]["properties"] = props

    entries.append({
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
    })
    rt["entries"] = entries

    rt["listeners"] = [{"entry": "refresh-bom", "on": ["design.changed"]}]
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
            if k not in ("title", "description", "name", "label", "text", "x-solidcraft-section")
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
    print(f"Updated ks-jis-ifx manifests & layouts (v0.2.0): KO={ko_len:,} B, EN={en_len:,} B (limit 131,072 B), parity OK!")


if __name__ == "__main__":
    main()
