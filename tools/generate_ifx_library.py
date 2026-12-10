#!/usr/bin/env python3
"""
SolidCraft KS/JIS IFX Family Table Library Auto-Generator (v0.14.15)
===================================================================
Reads `src/specs.rs` directly as the single source of truth and runs
`solidcraft-cli run <script.json> --save <out.sc>` to generate studio-grade,
Creo-style Configuration Family Table `.sc` files:

  ifx-lib/
    washers/plain_jis_b1256.sc      (11 rows: M3..M30, chamfered revolved ring)
    washers/spring_jis_b1251.sc     (11 rows: M3..M30, 3D helical split-lock coil)
    nuts/hex1_jis_b1181.sc          (11 rows: M3..M30, 30-deg double chamfer + thread)
    nuts/hex3_jis_b1181.sc          (11 rows: M3..M30, 30-deg double chamfer + thread)
    nuts/nyloc_din985.sc            (11 rows: M3..M30, crimped crown + blue Nylon insert)
    bolts/<head_type>/<size>.sc     (each file has rows L6..L300, high-detail heads,
                                     Phillips Type-H / countersunk hex sockets,
                                     forged torus eyebolts, ISO 4029 cup-point set screws,
                                     ISO 4753 tip chamfers, ISO 3508 thread runout,
                                     and Steel/Nylon PBR materials)
    library_index.json
"""

import argparse
import concurrent.futures
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ALL_HEADS = [
    "socket", "hex", "flange", "csk", "low", "ultralow",
    "button", "pan", "truss", "set_screw", "eyebolt",
]

PROFILES = {
    "quick": {
        "sizes": ["M3", "M4", "M5", "M6", "M8", "M10", "M12"],
        "heads": ["socket", "hex", "flange", "csk", "low"],
    },
    "core": {
        "sizes": ["M3", "M4", "M5", "M6", "M8", "M10", "M12", "M16"],
        "heads": ALL_HEADS,
    },
    "full": {
        "sizes": ["M3", "M4", "M5", "M6", "M8", "M10", "M12", "M16", "M20", "M24", "M30"],
        "heads": ALL_HEADS,
    },
}

LENGTHS_BY_SIZE = {
    "M3":  [6, 8, 10, 12, 14, 16, 18, 20, 25, 30, 35, 40],
    "M4":  [8, 10, 12, 14, 16, 18, 20, 22, 25, 30, 35, 40, 45, 50],
    "M5":  [10, 12, 14, 16, 18, 20, 22, 25, 30, 35, 40, 45, 50, 55, 60],
    "M6":  [10, 12, 14, 16, 18, 20, 22, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80],
    "M8":  [12, 14, 16, 18, 20, 22, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 90, 100],
    "M10": [16, 18, 20, 22, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 90, 100, 110, 120],
    "M12": [20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 90, 100, 110, 120, 130, 140, 150],
    "M16": [25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 90, 100, 110, 120, 130, 140, 150, 160, 180, 200],
    "M20": [35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 90, 100, 110, 120, 130, 140, 150, 160, 180, 200],
    "M24": [45, 50, 55, 60, 65, 70, 75, 80, 90, 100, 110, 120, 130, 140, 150, 160, 180, 200, 220, 250],
    "M30": [55, 60, 65, 70, 75, 80, 90, 100, 110, 120, 130, 140, 150, 160, 180, 200, 220, 250, 300],
}

TAN30 = math.tan(math.radians(30.0))  # 0.577350269...
APPEARANCE_STAINLESS = "starter.metal.stainless-soft-satin"
APPEARANCE_DARK_STEEL = "starter.metal.carbon-steel-polished"


def find_solidcraft_cli(explicit_path=None):
    if explicit_path and os.path.isfile(explicit_path):
        return explicit_path
    env_cli = os.environ.get("SOLIDCRAFT_CLI")
    if env_cli and os.path.isfile(env_cli):
        return env_cli
    which_cli = shutil.which("solidcraft-cli") or shutil.which("solidcraft-cli.exe")
    if which_cli:
        return which_cli
    candidates = [
        r"C:\Program Files\SolidCraft\solidcraft-cli.exe",
        os.path.expandvars(r"%LOCALAPPDATA%\Programs\SolidCraft\solidcraft-cli.exe"),
        os.path.expandvars(r"%LOCALAPPDATA%\SolidCraft\solidcraft-cli.exe"),
        "/usr/bin/solidcraft-cli",
        "/usr/local/bin/solidcraft-cli",
        "/opt/homebrew/bin/solidcraft-cli",
    ]
    for c in candidates:
        if os.path.isfile(c):
            return c
    return None


def parse_specs_rs(specs_path: Path):
    txt = specs_path.read_text(encoding="utf-8")
    specs = []
    for block in re.findall(r"FastenerSpec\s*\{(.*?)\}", txt, re.S):
        m_name = re.search(r'name:\s*"([^"]+)"', block)
        if not m_name:
            continue
        row = {"name": m_name.group(1)}
        for k, v in re.findall(r"([a-z0-9_]+):\s*([0-9]+\.[0-9]+)", block):
            row[k] = float(v)
        specs.append(row)
    assert len(specs) == 11, f"Expected 11 FastenerSpec entries, found {len(specs)}"
    return specs


def fmt_mm(val: float, decimals: int = 4) -> str:
    s = f"{val:.{decimals}f}".rstrip("0").rstrip(".")
    return f"{s} mm"


def clamp(val: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, val))


def iso724_minor_d1(d: float, pitch: float) -> float:
    """ISO 724 basic internal thread minor diameter D1 = d - 1.08253175 * P."""
    return round(d - 1.08253175 * pitch, 6)


def std_thread_length(d: float, length: float) -> float:
    """Matches `std_thread_length` in `src/specs.rs` (JIS B 1180 / ISO 4014)."""
    if length <= 125.0:
        b = 2.0 * d + 6.0
    elif length <= 200.0:
        b = 2.0 * d + 12.0
    else:
        b = 2.0 * d + 25.0
    return min(b, length)


def pick_appearance(part_kind: str, finish: str) -> str:
    if finish == "stainless":
        return APPEARANCE_STAINLESS
    if finish == "dark":
        return APPEARANCE_DARK_STEEL
    # realistic: SCM435 alloy socket/low/ultralow/button/set_screw/spring_washer in dark gunmetal steel;
    # hex/flange/pan/truss/csk/eyebolt/plain_washer/nuts in bright satin stainless/zinc steel.
    if part_kind in ("socket", "low", "ultralow", "button", "set_screw", "spring"):
        return APPEARANCE_DARK_STEEL
    return APPEARANCE_STAINLESS


def append_finish(cmds: list, body_name: str, part_kind: str, finish: str):
    cmds.append({"command": "material.assign", "params": {"bodies": [body_name], "material": "Steel"}})
    cmds.append({
        "command": "appearance.assign",
        "params": {"bodies": [body_name], "appearance": pick_appearance(part_kind, finish)},
    })


def make_washer_family_script(specs, kind: str, finish: str = "realistic"):
    is_plain = (kind == "plain")
    id_k, od_k, t_k = ("pw_id", "pw_od", "pw_t") if is_plain else ("sw_id", "sw_od", "sw_t")
    bname = "PlainWasher" if is_plain else "SpringWasher"
    d_m8 = next(s for s in specs if s["name"] == "M8")

    def washer_chamfer(sp):
        wall = (sp[od_k] - sp[id_k]) * 0.5
        t_val = sp[t_k]
        return round(clamp(min(t_val * 0.14, wall * 0.12), 0.06, 0.45), 3)

    if is_plain:
        cmds = [
            {"command": "parameters.add", "params": {"name": "od", "expression": fmt_mm(d_m8[od_k])}},
            {"command": "parameters.add", "params": {"name": "id", "expression": fmt_mm(d_m8[id_k])}},
            {"command": "parameters.add", "params": {"name": "t", "expression": fmt_mm(d_m8[t_k])}},
            {"command": "parameters.add", "params": {"name": "ch", "expression": fmt_mm(washer_chamfer(d_m8))}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "WasherSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["id / 2 + ch", "0 mm"],
                        ["od / 2 - ch", "0 mm"],
                        ["od / 2", "ch"],
                        ["od / 2", "t - ch"],
                        ["od / 2 - ch", "t"],
                        ["id / 2 + ch", "t"],
                        ["id / 2", "t - ch"],
                        ["id / 2", "ch"],
                        ["id / 2 + ch", "0 mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.revolve",
                "params": {
                    "axis": "Z",
                    "operation": "new",
                    "body_name": bname,
                    "name": "WasherBody",
                },
            },
        ]
        append_finish(cmds, bname, "plain", finish)
        cmds.append({"command": "config.configure", "params": {"params": ["od", "id", "t", "ch"]}})
        rows = []
        for sp in specs:
            rname = sp["name"]
            rows.append(rname)
            cmds.append({
                "command": "config.row",
                "params": {
                    "name": rname,
                    "values": {
                        "param:od": fmt_mm(sp[od_k]),
                        "param:id": fmt_mm(sp[id_k]),
                        "param:t": fmt_mm(sp[t_k]),
                        "param:ch": fmt_mm(washer_chamfer(sp)),
                    },
                },
            })
        cmds.append({"command": "config.activate", "params": {"row": "M8"}})
        return {"commands": cmds}, rows

    # JIS B 1251 Spring Lock Washer — Dual-State Family Table:
    #   - M3..M30           : Free (uncompressed) 3D helical split coil (wire thickness = sw_t, free lift ~0.65*sw_t)
    #   - M3_flat..M30_flat : Assembled (compressed) flat chamfered ring with diagonal split cut (exact Z = 0..sw_t)
    # IFX assembly placement always selects `{size}_flat` so spring washers seat completely flat under bolt heads/nuts,
    # while opening the standalone .sc part file shows the free helical spring washer (`M8` active by default).
    def spring_dims(sp):
        t_tot = sp[t_k]
        sec_h = t_tot
        rise = round(t_tot * 0.65, 4)
        ch = washer_chamfer(sp)
        gap = round(clamp(t_tot * 0.42, 0.35, 1.8), 3)
        return t_tot, sec_h, rise, ch, gap

    m8_t, m8_sec_h, m8_rise, m8_ch, m8_gap = spring_dims(d_m8)
    cmds = [
        {"command": "parameters.add", "params": {"name": "od", "expression": fmt_mm(d_m8[od_k])}},
        {"command": "parameters.add", "params": {"name": "id", "expression": fmt_mm(d_m8[id_k])}},
        {"command": "parameters.add", "params": {"name": "t", "expression": fmt_mm(m8_t)}},
        {"command": "parameters.add", "params": {"name": "sec_h", "expression": fmt_mm(m8_sec_h)}},
        {"command": "parameters.add", "params": {"name": "rise", "expression": fmt_mm(m8_rise)}},
        {"command": "parameters.add", "params": {"name": "ch", "expression": fmt_mm(m8_ch)}},
        {"command": "parameters.add", "params": {"name": "gap", "expression": fmt_mm(m8_gap)}},
        # 1) Free state: 3D helical split coil
        {"command": "sketch.create", "params": {"plane": "YZ", "name": "SecSk"}},
        {
            "command": "sketch.line",
            "params": {
                "points": [
                    ["id / 2 + ch", "0 mm"],
                    ["od / 2 - ch", "0 mm"],
                    ["od / 2", "ch"],
                    ["od / 2", "sec_h - ch"],
                    ["od / 2 - ch", "sec_h"],
                    ["id / 2 + ch", "sec_h"],
                    ["id / 2", "sec_h - ch"],
                    ["id / 2", "ch"],
                    ["id / 2 + ch", "0 mm"],
                ]
            },
        },
        {"command": "sketch.finish", "params": {}},
        {
            "command": "solid.coil",
            "params": {
                "sketch": "SecSk",
                "axis": "Z",
                "turns": 0.93,
                "height": "rise",
                "operation": "new",
                "body_name": "SpringWasherFree",
                "name": "HelixRing",
            },
        },
        # 2) Assembled (compressed) state: flat chamfered ring + clean diagonal split cut
        {"command": "sketch.create", "params": {"plane": "YZ", "name": "FlatSecSk"}},
        {
            "command": "sketch.line",
            "params": {
                "points": [
                    ["id / 2 + ch", "0 mm"],
                    ["od / 2 - ch", "0 mm"],
                    ["od / 2", "ch"],
                    ["od / 2", "t - ch"],
                    ["od / 2 - ch", "t"],
                    ["id / 2 + ch", "t"],
                    ["id / 2", "t - ch"],
                    ["id / 2", "ch"],
                    ["id / 2 + ch", "0 mm"],
                ]
            },
        },
        {"command": "sketch.finish", "params": {}},
        {
            "command": "solid.revolve",
            "params": {
                "sketch": "FlatSecSk",
                "axis": "Z",
                "operation": "new",
                "body_name": bname,
                "name": "FlatRing",
            },
        },
        {"command": "sketch.create", "params": {"plane": "XY", "name": "SplitSk"}},
        {
            "command": "sketch.line",
            "params": {
                "points": [
                    ["id / 2 - 1 mm", "-gap / 2"],
                    ["od / 2 + 1 mm", "-gap / 2 + (od - id) * 0.12"],
                    ["od / 2 + 1 mm", "gap / 2 + (od - id) * 0.12"],
                    ["id / 2 - 1 mm", "gap / 2"],
                    ["id / 2 - 1 mm", "-gap / 2"],
                ]
            },
        },
        {"command": "sketch.finish", "params": {}},
        {
            "command": "solid.extrude",
            "params": {
                "sketch": "SplitSk",
                "distance": "t + 2 mm",
                "operation": "cut",
                "targets": [bname],
                "name": "FlatSplit",
            },
        },
    ]
    append_finish(cmds, "SpringWasherFree", "spring", finish)
    append_finish(cmds, bname, "spring", finish)
    cmds.append({
        "command": "config.configure",
        "params": {
            "params": ["od", "id", "t", "sec_h", "rise", "ch", "gap"],
            "features": ["HelixRing", "FlatRing", "FlatSplit"],
        },
    })
    rows = []
    for sp in specs:
        rname = sp["name"]
        t_tot, sh, rs, ch, gp = spring_dims(sp)
        base_vals = {
            "param:od": fmt_mm(sp[od_k]),
            "param:id": fmt_mm(sp[id_k]),
            "param:t": fmt_mm(t_tot),
            "param:sec_h": fmt_mm(sh),
            "param:rise": fmt_mm(rs),
            "param:ch": fmt_mm(ch),
            "param:gap": fmt_mm(gp),
        }
        # Free (standalone helical) row
        rows.append(rname)
        free_vals = dict(base_vals)
        free_vals.update({
            "suppress:HelixRing": False,
            "suppress:FlatRing": True,
            "suppress:FlatSplit": True,
        })
        cmds.append({"command": "config.row", "params": {"name": rname, "values": free_vals}})
        # Assembled (compressed flat) row used by IFX
        flat_name = f"{rname}_flat"
        rows.append(flat_name)
        flat_vals = dict(base_vals)
        flat_vals.update({
            "suppress:HelixRing": True,
            "suppress:FlatRing": False,
            "suppress:FlatSplit": False,
        })
        cmds.append({"command": "config.row", "params": {"name": flat_name, "values": flat_vals}})
    cmds.append({"command": "config.activate", "params": {"row": "M8"}})
    return {"commands": cmds}, rows


def make_nut_family_script(specs, kind: str, threads: str = "modeled", finish: str = "realistic"):
    d_m8 = next(s for s in specs if s["name"] == "M8")
    bname = {"type1": "HexNut1", "type3": "HexNut3", "nyloc": "NylocNut"}[kind]
    use_modeled = (threads == "modeled")

    def nut_h(sp):
        return {"type1": sp["nut1_m"], "type3": sp["nut3_m"], "nyloc": sp["nyloc_h"]}[kind]

    def hex_h(sp):
        if kind == "nyloc":
            return round(min(sp["nut1_m"], sp["nyloc_h"] * 0.72), 4)
        return nut_h(sp)

    def bore_d(sp):
        # Exact ISO 724 basic minor diameter D1 allows modeled internal threads across all M3..M30 rows!
        return iso724_minor_d1(sp["d"], sp["pitch"])

    m8_hex_h = hex_h(d_m8)
    m8_bore_d = bore_d(d_m8)

    cmds = [
        {"command": "parameters.add", "params": {"name": "nut_s", "expression": fmt_mm(d_m8["nut_s"])}},
        {"command": "parameters.add", "params": {"name": "hex_h", "expression": fmt_mm(m8_hex_h)}},
        {"command": "parameters.add", "params": {"name": "bore_d", "expression": fmt_mm(m8_bore_d, 6)}},
    ]
    if kind == "nyloc":
        cmds.append({"command": "parameters.add", "params": {"name": "total_h", "expression": fmt_mm(nut_h(d_m8))}})
        cmds.append({"command": "parameters.add", "params": {"name": "nom_d", "expression": fmt_mm(d_m8["d"])}})

    cmds.extend([
        {"command": "sketch.create", "params": {"plane": "XY", "name": "HexSk"}},
        {
            "command": "sketch.draw.dimensioned",
            "params": {
                "command": "sketch.polygon.circumscribed",
                "params": {"center": [0, 0], "radius": d_m8["nut_s"] / 2.0, "sides": 6},
                "dimensions": {"radius": "nut_s / 2"},
            },
        },
        {"command": "sketch.constraint.horizontal_vertical", "params": {"line": "l1", "mode": "horizontal"}},
        {"command": "sketch.finish", "params": {}},
        {
            "command": "solid.extrude",
            "params": {
                "distance": "hex_h",
                "operation": "new",
                "body_name": bname,
                "name": "NutHex",
            },
        },
    ])

    if kind == "nyloc":
        # Bottom 30-deg scalloped hex chamfer + bore in one revolve intersect
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "BotChSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["bore_d / 2", "-0.05 mm"],
                        ["nut_s * 0.49", "-0.05 mm"],
                        ["nut_s * 0.61", "nut_s * 0.06928"],
                        ["nut_s * 0.61", "hex_h + 0.05 mm"],
                        ["bore_d / 2", "hex_h + 0.05 mm"],
                        ["bore_d / 2", "-0.05 mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.revolve",
                "params": {
                    "axis": "Z",
                    "operation": "intersect",
                    "targets": [bname],
                    "name": "BotChamfer",
                },
            },
            # Crimped metal top crown with tapered shoulder
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "CrownSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["nom_d * 0.56", "hex_h - 0.15 mm"],
                        ["nut_s * 0.485", "hex_h - 0.15 mm"],
                        ["nut_s * 0.485", "hex_h + (total_h - hex_h) * 0.44"],
                        ["nut_s * 0.425", "total_h"],
                        ["nom_d * 0.56", "total_h"],
                        ["nom_d * 0.56", "hex_h - 0.15 mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.revolve",
                "params": {
                    "axis": "Z",
                    "operation": "join",
                    "targets": [bname],
                    "name": "MetalCrown",
                },
            },
            # Internal ISO metric thread + bottom countersink entry
            {
                "command": "solid.thread",
                "params": {
                    "face": [m8_bore_d * 0.5, 0.0, m8_hex_h * 0.45],
                    "from": [m8_bore_d * 0.5, 0.0, 0.2],
                    "series": "iso_metric_coarse",
                    "modeled": use_modeled,
                    "extent": "full",
                    "tip": "start",
                    "name": "NutThread",
                },
            },
            # Separate vivid blue Nylon locking insert ring nested inside the crimped crown
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "NylonSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["bore_d * 0.49", "hex_h + 0.08 mm"],
                        ["nom_d * 0.562", "hex_h + 0.08 mm"],
                        ["nom_d * 0.562", "total_h - 0.22 mm"],
                        ["nom_d * 0.52", "total_h - 0.05 mm"],
                        ["bore_d * 0.49", "total_h - 0.05 mm"],
                        ["bore_d * 0.49", "hex_h + 0.08 mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.revolve",
                "params": {
                    "axis": "Z",
                    "operation": "new",
                    "body_name": "NylonInsert",
                    "name": "NylonRing",
                },
            },
            {"command": "material.assign", "params": {"bodies": ["NylonInsert"], "material": "Nylon"}},
            {
                "command": "appearance.assign",
                "params": {
                    "bodies": ["NylonInsert"],
                    "color": "#2563eb",
                    "pbr": {"metallic": 0.0, "roughness": 0.42, "dielectric_ior": 1.53},
                },
            },
        ])
    else:
        # Type 1 / Type 3 Hex Nut: 30-deg double-chamfered scalloped crown + ISO 724 bore
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "ChSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["bore_d / 2", "-0.05 mm"],
                        ["nut_s * 0.49", "-0.05 mm"],
                        ["nut_s * 0.61", "nut_s * 0.06928"],
                        ["nut_s * 0.61", "hex_h - nut_s * 0.06928"],
                        ["nut_s * 0.49", "hex_h + 0.05 mm"],
                        ["bore_d / 2", "hex_h + 0.05 mm"],
                        ["bore_d / 2", "-0.05 mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.revolve",
                "params": {
                    "axis": "Z",
                    "operation": "intersect",
                    "targets": [bname],
                    "name": "DoubleChamfer",
                },
            },
            # Internal ISO metric thread with ISO 4753 double-ended countersink lead-in!
            {
                "command": "solid.thread",
                "params": {
                    "face": [m8_bore_d * 0.5, 0.0, m8_hex_h * 0.5],
                    "series": "iso_metric_coarse",
                    "modeled": use_modeled,
                    "extent": "full",
                    "tip": "both",
                    "name": "NutThread",
                },
            },
        ])

    append_finish(cmds, bname, kind, finish)
    param_cols = ["nut_s", "hex_h", "bore_d", "total_h", "nom_d"] if kind == "nyloc" else ["nut_s", "hex_h", "bore_d"]
    cmds.append({"command": "config.configure", "params": {"params": param_cols}})

    rows = []
    for sp in specs:
        rname = sp["name"]
        rows.append(rname)
        vals = {
            "param:nut_s": fmt_mm(sp["nut_s"]),
            "param:hex_h": fmt_mm(hex_h(sp)),
            "param:bore_d": fmt_mm(bore_d(sp), 6),
        }
        if kind == "nyloc":
            vals["param:total_h"] = fmt_mm(nut_h(sp))
            vals["param:nom_d"] = fmt_mm(sp["d"])
        cmds.append({"command": "config.row", "params": {"name": rname, "values": vals}})
    cmds.append({"command": "config.activate", "params": {"row": "M8"}})
    return {"commands": cmds}, rows


def make_bolt_family_script(sp: dict, head: str, threads: str = "modeled", finish: str = "realistic"):
    d = sp["d"]
    r_d = d * 0.5
    pitch = sp["pitch"]
    sz = sp["name"]
    bname = f"Bolt_{head}_{sz}"
    use_modeled = (threads == "modeled")

    if head == "eyebolt":
        lengths = [sp["eye_l"]]
    else:
        lengths = [l for l in LENGTHS_BY_SIZE[sz] if (head != "csk" or l > sp["csk_k"] + 1.5)]
    default_l = lengths[len(lengths) // 2]

    # Under-head stress-relief neck bevel for bearing-head bolts
    r_neck = round(clamp(d * 0.05, 0.15, 0.75), 3)

    # Compute effective threaded length `b` per length row (guaranteed clear of head shoulder/fillet/CSK cone)
    uses_b_param = head not in ("set_screw", "eyebolt")
    shank_top_z = sp["csk_k"] if head == "csk" else (r_neck if head in ("hex", "flange", "socket", "low", "ultralow", "button") else 0.0)

    def eff_thread_b(lv: float) -> float:
        avail = max(pitch * 1.5, lv - shank_top_z)
        # Keep clearance for ISO 3508 short ease-out (1.25 P) below shoulder
        max_b = max(pitch * 1.5, avail - (pitch * 1.5 if use_modeled else pitch * 0.5))
        std_b = std_thread_length(d, lv)
        if lv <= std_b + pitch * 2.0:
            return round(max_b, 3)
        return round(min(std_b, max_b), 3)

    cmds = [
        {"command": "parameters.add", "params": {"name": "L", "expression": fmt_mm(default_l)}},
    ]
    if uses_b_param:
        cmds.append({"command": "parameters.add", "params": {"name": "b", "expression": fmt_mm(eff_thread_b(default_l))}})

    def add_hex_cut_with_detail(z_bot: float, depth: float, s_af: float, z_mouth: float, add_csk: bool = True):
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "XY", "offset": z_bot, "name": "HexDriveSk"}},
            {
                "command": "sketch.draw.dimensioned",
                "params": {
                    "command": "sketch.polygon.circumscribed",
                    "params": {"center": [0, 0], "radius": s_af / 2.0, "sides": 6},
                    "dimensions": {"radius": f"{s_af / 2.0:.4f}"},
                },
            },
            {"command": "sketch.constraint.horizontal_vertical", "params": {"line": "l1", "mode": "horizontal"}},
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.extrude",
                "params": {"distance": depth + 0.6, "operation": "cut", "targets": [bname], "name": "HexSocket"},
            },
        ])
        if add_csk:
            # 120-deg countersunk entry lead-in at socket mouth
            r_in = s_af * 0.48
            r_out = s_af * 0.64
            csk_h = max(0.25, (r_out - r_in) * 0.85)
            cmds.append({
                "command": "solid.cone",
                "params": {
                    "radius": round(r_in, 4),
                    "top_radius": round(r_out, 4),
                    "height": round(csk_h + 0.15, 4),
                    "base": [0, 0, round(z_mouth - csk_h, 4)],
                    "operation": "cut",
                    "targets": [bname],
                    "name": "SocketCsk",
                },
            })
        # 118-deg conical drill bottom at socket floor
        bot_h = max(0.18, s_af * 0.16)
        cmds.append({
            "command": "solid.cone",
            "params": {
                "radius": 0.04,
                "top_radius": round(s_af * 0.50, 4),
                "height": round(bot_h + 0.04, 4),
                "base": [0, 0, round(z_bot - bot_h, 4)],
                "operation": "cut",
                "targets": [bname],
                "name": "SocketBot",
            },
        })

    def add_phillips_type_h(z_top: float, dk: float, depth: float):
        """Authentic Phillips Type-H recess: tapered cross wings + conical central core."""
        cross_len = max(sp["slot_w"] * 2.3, min(sp["cross_m"], dk * 0.72))
        cross_w = max(0.45, sp["slot_w"] * 0.90)
        dep = max(0.45, depth)
        hw = round(cross_w * 0.5, 4)
        hl = round(cross_len * 0.5, 4)
        pts = [
            [hw, hl], [hw, hw], [hl, hw], [hl, -hw],
            [hw, -hw], [hw, -hl], [-hw, -hl], [-hw, -hw],
            [-hl, -hw], [-hl, hw], [-hw, hw], [-hw, hl],
            [hw, hl],
        ]
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "XY", "offset": round(z_top + 0.25, 4), "name": "PhillipsSk"}},
            {"command": "sketch.line", "params": {"points": pts}},
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.extrude",
                "params": {
                    "distance": round(dep + 0.25, 4),
                    "direction": "negative",
                    "taper": -7.5,
                    "operation": "cut",
                    "targets": [bname],
                    "name": "PhillipsCross",
                },
            },
            {
                "command": "solid.cone",
                "params": {
                    "radius": 0.04,
                    "top_radius": round(min(hl * 0.56, cross_w * 1.12), 4),
                    "height": round(dep * 1.12 + 0.25, 4),
                    "base": [0, 0, round(z_top - dep * 1.12, 4)],
                    "operation": "cut",
                    "targets": [bname],
                    "name": "PhillipsCore",
                },
            },
        ])

    # =========================================================================
    # Build geometry per head type (standard IFX frame: bearing seat Z=0, shank -Z)
    # =========================================================================
    if head == "hex":
        hex_s, hex_k = sp["hex_s"], sp["hex_k"]
        wf_h = round(clamp(hex_k * 0.06, 0.15, 0.6), 3)
        wf_r = round(hex_s * 0.475, 4)
        ch_drop = round((hex_s * 0.13) * TAN30, 4)
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "XY", "offset": wf_h, "name": "HexSk"}},
            {
                "command": "sketch.draw.dimensioned",
                "params": {
                    "command": "sketch.polygon.circumscribed",
                    "params": {"center": [0, 0], "radius": hex_s / 2.0, "sides": 6},
                    "dimensions": {"radius": f"{hex_s / 2.0:.4f}"},
                },
            },
            {"command": "sketch.constraint.horizontal_vertical", "params": {"line": "l1", "mode": "horizontal"}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.extrude", "params": {"distance": round(hex_k - wf_h, 4), "operation": "new", "body_name": bname, "name": "HexHead"}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "CrownSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        [0.0, round(wf_h - 0.05, 4)],
                        [round(hex_s * 0.62, 4), round(wf_h - 0.05, 4)],
                        [round(hex_s * 0.62, 4), round(hex_k - ch_drop, 4)],
                        [round(hex_s * 0.49, 4), round(hex_k + 0.05, 4)],
                        [0.0, round(hex_k + 0.05, 4)],
                        [0.0, round(wf_h - 0.05, 4)],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "intersect", "targets": [bname], "name": "HeadCrown"}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "ShankProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), fmt_mm(-r_neck)],
                        [fmt_mm(r_d + r_neck), "0 mm"],
                        [fmt_mm(wf_r), "0 mm"],
                        [fmt_mm(wf_r), fmt_mm(wf_h + 0.15)],
                        ["0 mm", fmt_mm(wf_h + 0.15)],
                        ["0 mm", "-L"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "join", "targets": [bname], "name": "WasherFaceAndShank"}},
        ])

    elif head == "flange":
        flg_s, flg_k, flg_dc, flg_c = sp["flg_s"], sp["flg_k"], sp["flg_dc"], sp["flg_c"]
        flg_r = flg_dc * 0.5
        rim_bevel = round(clamp(flg_c * 0.22, 0.12, 0.45), 3)
        cone_top_z = round(min(flg_k * 0.72, flg_c + flg_k * 0.34), 4)
        hex_z0 = round(flg_c * 0.75, 4)
        ch_drop = round((flg_s * 0.13) * TAN30, 4)
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "XY", "offset": hex_z0, "name": "HexSk"}},
            {
                "command": "sketch.draw.dimensioned",
                "params": {
                    "command": "sketch.polygon.circumscribed",
                    "params": {"center": [0, 0], "radius": flg_s / 2.0, "sides": 6},
                    "dimensions": {"radius": f"{flg_s / 2.0:.4f}"},
                },
            },
            {"command": "sketch.constraint.horizontal_vertical", "params": {"line": "l1", "mode": "horizontal"}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.extrude", "params": {"distance": round(flg_k - hex_z0, 4), "operation": "new", "body_name": bname, "name": "HexHead"}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "CrownSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        [0.0, round(hex_z0 - 0.05, 4)],
                        [round(flg_s * 0.62, 4), round(hex_z0 - 0.05, 4)],
                        [round(flg_s * 0.62, 4), round(flg_k - ch_drop, 4)],
                        [round(flg_s * 0.49, 4), round(flg_k + 0.05, 4)],
                        [0.0, round(flg_k + 0.05, 4)],
                        [0.0, round(hex_z0 - 0.05, 4)],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "intersect", "targets": [bname], "name": "HeadCrown"}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "FlangeShankSk"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), fmt_mm(-r_neck)],
                        [fmt_mm(r_d + r_neck), "0 mm"],
                        [fmt_mm(flg_r - rim_bevel), "0 mm"],
                        [fmt_mm(flg_r), fmt_mm(rim_bevel)],
                        [fmt_mm(flg_r), fmt_mm(flg_c)],
                        [fmt_mm(flg_s * 0.50), fmt_mm(cone_top_z)],
                        ["0 mm", fmt_mm(cone_top_z)],
                        ["0 mm", "-L"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "join", "targets": [bname], "name": "FlangeAndShank"}},
        ])

    elif head in ("socket", "low", "ultralow"):
        if head == "low":
            dk, k, sh, th = sp["low_dk"], sp["low_k"], sp["low_s"], sp["low_t"]
        elif head == "ultralow":
            dk, k, sh, th = sp["ulow_dk"], sp["ulow_k"], sp["ulow_s"], sp["ulow_t"]
        else:
            dk, k, sh, th = sp["shcs_dk"], sp["shcs_k"], sp["shcs_s"], sp["shcs_t"]
        r_head = dk * 0.5
        radial_margin = max(0.0, (dk - sh * 1.155) * 0.42)
        top_ch = round(clamp(min(k * 0.13, radial_margin), 0.12, 1.5), 3)
        bot_ch = round(clamp(min(k * 0.05, (r_head - r_d - r_neck) * 0.3), 0.05, 0.35), 3)
        # Ensure clean non-overlapping head profile even on ultra-low heads
        if k <= top_ch + bot_ch + 0.15:
            top_ch = round(max(0.08, k * 0.18), 3)
            bot_ch = 0.0
        pts = [
            ["0 mm", "-L"],
            [fmt_mm(r_d), "-L"],
            [fmt_mm(r_d), fmt_mm(-r_neck)],
            [fmt_mm(min(r_head - bot_ch - 0.1, r_d + r_neck)), "0 mm"],
        ]
        if bot_ch >= 0.05:
            pts.append([fmt_mm(r_head - bot_ch), "0 mm"])
            pts.append([fmt_mm(r_head), fmt_mm(bot_ch)])
        else:
            pts.append([fmt_mm(r_head), "0 mm"])
        pts.extend([
            [fmt_mm(r_head), fmt_mm(k - top_ch)],
            [fmt_mm(max(sh * 0.62, r_head - top_ch)), fmt_mm(k)],
            ["0 mm", fmt_mm(k)],
            ["0 mm", "-L"],
        ])
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "BodyProf"}},
            {"command": "sketch.line", "params": {"points": pts}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "BoltBody"}},
        ])
        add_hex_cut_with_detail(k - th, th, sh, k, add_csk=(head != "ultralow" or k >= 1.5))

    elif head == "button":
        dk, k, sh, th = sp["btn_dk"], sp["btn_k"], sp["btn_s"], sp["btn_t"]
        r_dk = dk * 0.5
        rim_h = round(clamp(k * 0.14, 0.15, 0.9), 3)
        h_dome = max(0.3, k - rim_h)
        r_sph = (r_dk * r_dk + h_dome * h_dome) / (2.0 * h_dome)
        cz_sph = k - r_sph
        mid_x = r_dk * 0.55
        mid_z = cz_sph + math.sqrt(max(0.01, r_sph * r_sph - mid_x * mid_x))
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "BodyProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), fmt_mm(-r_neck)],
                        [fmt_mm(min(r_dk - 0.15, r_d + r_neck)), "0 mm"],
                        [fmt_mm(r_dk), "0 mm"],
                        [fmt_mm(r_dk), fmt_mm(rim_h)],
                    ]
                },
            },
            {
                "command": "sketch.arc.three_point",
                "params": {
                    "start": [round(r_dk, 4), rim_h],
                    "through": [round(mid_x, 4), round(mid_z, 4)],
                    "end": [0.0, k],
                },
            },
            {"command": "sketch.line", "params": {"points": [[0.0, k], ["0 mm", "-L"]]}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "DomeBody"}},
        ])
        # On domed button heads, the mouth rim is curved; skip outer cone csk so dome arc stays clean
        add_hex_cut_with_detail(k - th, th, sh, k, add_csk=False)

    elif head == "pan":
        dk, k = sp["pan_dk"], sp["pan_k"]
        r_p = dk * 0.5
        rc = round(min(k * 0.52, r_p * 0.42), 4)
        arc_start = [round(r_p, 4), round(k - rc, 4)]
        arc_end = [round(r_p - rc, 4), k]
        arc_mid = [round(r_p - rc + rc * 0.707107, 4), round(k - rc + rc * 0.707107, 4)]
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "PanProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), "0 mm"],
                        [fmt_mm(r_p), "0 mm"],
                        [fmt_mm(r_p), fmt_mm(k - rc)],
                    ]
                },
            },
            {"command": "sketch.arc.three_point", "params": {"start": arc_start, "through": arc_mid, "end": arc_end}},
            {"command": "sketch.line", "params": {"points": [arc_end, [0.0, k], ["0 mm", "-L"]]}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "PanBody"}},
        ])
        add_phillips_type_h(k, dk, k * 0.56)

    elif head == "truss":
        dk, k = sp["truss_dk"], sp["truss_k"]
        r_t = dk * 0.5
        rim_t = round(clamp(k * 0.16, 0.15, 0.8), 3)
        h_td = max(0.3, k - rim_t)
        r_ts = (r_t * r_t + h_td * h_td) / (2.0 * h_td)
        cz_t = k - r_ts
        mx_t = r_t * 0.55
        mz_t = cz_t + math.sqrt(max(0.01, r_ts * r_ts - mx_t * mx_t))
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "TrussProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), "0 mm"],
                        [fmt_mm(r_t), "0 mm"],
                        [fmt_mm(r_t), fmt_mm(rim_t)],
                    ]
                },
            },
            {
                "command": "sketch.arc.three_point",
                "params": {
                    "start": [round(r_t, 4), rim_t],
                    "through": [round(mx_t, 4), round(mz_t, 4)],
                    "end": [0.0, k],
                },
            },
            {"command": "sketch.line", "params": {"points": [[0.0, k], ["0 mm", "-L"]]}},
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "TrussBody"}},
        ])
        add_phillips_type_h(k, dk, k * 0.58)

    elif head == "csk":
        dk, k = sp["csk_dk"], sp["csk_k"]
        rim_land = round(clamp(k * 0.06, 0.10, 0.35), 3)
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "CskProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), fmt_mm(-k)],
                        [fmt_mm(dk * 0.5), fmt_mm(-rim_land)],
                        [fmt_mm(dk * 0.5), "0 mm"],
                        ["0 mm", "0 mm"],
                        ["0 mm", "-L"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "CskBody"}},
        ])
        add_phillips_type_h(0.0, dk, k * 0.60)

    elif head == "set_screw":
        # ISO 4029 / JIS B 1177 Hex Socket Set Screw with 45-deg top chamfer + concave cup point!
        top_ch = round(clamp(pitch * 0.55, 0.25, 1.5), 3)
        cup_r_out = round(d * 0.28, 3)
        cup_r_in = round(max(0.25, cup_r_out - clamp(d * 0.03, 0.08, 0.35)), 3)
        cup_bevel_h = round(max(0.25, r_d - cup_r_out), 3)
        cup_depth = round(clamp(cup_r_in * 0.55, 0.25, 2.2), 3)
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "SetProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", f"-L + {cup_depth:.3f} mm"],
                        [fmt_mm(cup_r_in), "-L"],
                        [fmt_mm(cup_r_out), "-L"],
                        [fmt_mm(r_d), f"-L + {cup_bevel_h:.3f} mm"],
                        [fmt_mm(r_d), fmt_mm(-top_ch)],
                        [fmt_mm(max(sp["set_s"] * 0.55, r_d - top_ch)), "0 mm"],
                        ["0 mm", "0 mm"],
                        ["0 mm", f"-L + {cup_depth:.3f} mm"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "SetBody"}},
        ])
        add_hex_cut_with_detail(-sp["set_t"], sp["set_t"], sp["set_s"], 0.0, add_csk=True)

    elif head == "eyebolt":
        # KS B 1033 / JIS B 1168 Forged Eyebolt: undercut + beveled collar + smooth boss + circular torus ring!
        k_seat = sp["eye_k_seat"]
        h_cyl = round(max(1.2, k_seat * 0.48), 3)
        h_bevel = round(max(1.0, k_seat * 0.52), 3)
        d_bevel_top = round(sp["eye_d3"] * 0.78, 3)
        ring_d = round(max(2.5, (sp["eye_d1"] - sp["eye_d2"]) * 0.5), 3)
        r_mean = round((sp["eye_d1"] + sp["eye_d2"]) * 0.25, 3)
        ring_cz = round((h_cyl + h_bevel) + r_mean + ring_d * 0.12, 3)
        # Boss top stops inside the bottom torus tube wall so it NEVER protrudes into the eye hole!
        boss_top_z = round(ring_cz - r_mean + ring_d * 0.04, 3)
        undercut_h = round(clamp(pitch * 1.4, 0.7, default_l * 0.22), 3)
        d_undercut = round(max(d * 0.78, d - pitch * 1.15), 3)
        collar_ch = round(clamp(h_cyl * 0.15, 0.15, 0.6), 3)
        cmds.extend([
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "BodyProf"}},
            {
                "command": "sketch.line",
                "params": {
                    "points": [
                        ["0 mm", "-L"],
                        [fmt_mm(r_d), "-L"],
                        [fmt_mm(r_d), fmt_mm(-undercut_h)],
                        [fmt_mm(d_undercut * 0.5), fmt_mm(-undercut_h + min(0.35, undercut_h * 0.35))],
                        [fmt_mm(d_undercut * 0.5), "0 mm"],
                        [fmt_mm(sp["eye_d3"] * 0.5 - collar_ch), "0 mm"],
                        [fmt_mm(sp["eye_d3"] * 0.5), fmt_mm(collar_ch)],
                        [fmt_mm(sp["eye_d3"] * 0.5), fmt_mm(h_cyl)],
                        [fmt_mm(d_bevel_top * 0.5), fmt_mm(h_cyl + h_bevel)],
                        [fmt_mm(ring_d * 0.48), fmt_mm(boss_top_z)],
                        ["0 mm", fmt_mm(boss_top_z)],
                        ["0 mm", "-L"],
                    ]
                },
            },
            {"command": "sketch.finish", "params": {}},
            {"command": "solid.revolve", "params": {"axis": "Z", "operation": "new", "body_name": bname, "name": "Body"}},
            {"command": "sketch.create", "params": {"plane": "YZ", "name": "RingPath"}},
            {"command": "sketch.circle.center", "params": {"center": [0.0, ring_cz], "radius": r_mean}},
            {"command": "sketch.finish", "params": {}},
            {
                "command": "solid.pipe",
                "params": {
                    "path_sketch": "RingPath",
                    "path": ["c1"],
                    "diameter": ring_d,
                    "operation": "join",
                    "targets": [bname],
                    "name": "ForgedRing",
                },
            },
        ])

    # =========================================================================
    # ISO Metric Thread + ISO 4753 Tip Chamfer + ISO 3508 Runout Ease-Out
    # =========================================================================
    if head == "set_screw":
        z_pick = round(-default_l * 0.5, 4)
        cmds.append({
            "command": "solid.thread",
            "params": {
                "face": [r_d, 0.0, z_pick],
                "series": "iso_metric_coarse",
                "designation": sz,
                "modeled": use_modeled,
                "extent": "full",
                "name": "Thread",
            },
        })
    elif head == "eyebolt":
        z_pick = round(-default_l * 0.62, 4)
        cmds.append({
            "command": "solid.thread",
            "params": {
                "face": [r_d, 0.0, z_pick],
                "series": "iso_metric_coarse",
                "designation": sz,
                "modeled": use_modeled,
                "extent": "full",
                "tip": "start",
                "name": "Thread",
            },
        })
    else:
        z_pick = round(-(shank_top_z + (default_l - shank_top_z) * 0.58), 4)
        th_params = {
            "face": [r_d, 0.0, z_pick],
            "series": "iso_metric_coarse",
            "designation": sz,
            "modeled": use_modeled,
            "extent": "length",
            "length": "b",
            "tip": "start",
            "name": "Thread",
        }
        if use_modeled:
            th_params["ease_out"] = "short"
        cmds.append({"command": "solid.thread", "params": th_params})

    append_finish(cmds, bname, head, finish)

    cfg_params = ["L", "b"] if uses_b_param else ["L"]
    cmds.append({"command": "config.configure", "params": {"params": cfg_params}})
    rows = []
    for lv in lengths:
        rname = f"L{int(round(lv))}" if abs(lv - round(lv)) < 0.05 else f"L{lv:.1f}"
        rows.append(rname)
        vals = {"param:L": fmt_mm(float(lv))}
        if uses_b_param:
            vals["param:b"] = fmt_mm(eff_thread_b(float(lv)))
        cmds.append({
            "command": "config.row",
            "params": {"name": rname, "values": vals},
        })
    default_rname = f"L{int(round(default_l))}" if abs(default_l - round(default_l)) < 0.05 else f"L{default_l:.1f}"
    cmds.append({"command": "config.activate", "params": {"row": default_rname}})
    return {"commands": cmds}, rows


def run_job(cli_path, rel_out, script_obj, out_root: Path, dry_run: bool):
    target_sc = out_root / rel_out
    if dry_run:
        payload = json.dumps(script_obj, ensure_ascii=False)
        assert len(script_obj["commands"]) >= 5 and len(payload) > 50
        return (rel_out, True, "dry-run ok")

    target_sc.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8") as tf:
        json.dump(script_obj, tf, ensure_ascii=False)
        tmp_json = tf.name
    try:
        proc = subprocess.run(
            [cli_path, "run", tmp_json, "--save", str(target_sc)],
            capture_output=True,
            text=True,
            timeout=180,
        )
        if proc.returncode == 0 and target_sc.is_file():
            return (rel_out, True, f"{target_sc.stat().st_size} B")
        err = (proc.stderr or proc.stdout or "unknown error").strip().splitlines()
        return (rel_out, False, err[-1] if err else f"exit {proc.returncode}")
    except Exception as ex:
        return (rel_out, False, str(ex))
    finally:
        try:
            os.remove(tmp_json)
        except OSError:
            pass


def main():
    ap = argparse.ArgumentParser(description="Generate SolidCraft KS/JIS IFX .sc Family Table Library")
    ap.add_argument("--profile", choices=["quick", "core", "full"], default="core")
    ap.add_argument(
        "--threads",
        choices=["modeled", "cosmetic"],
        default="modeled",
        help="Thread detail: modeled (3D helical threads + ISO 3508 ease-out) or cosmetic (lightweight + ISO 4753 tip chamfer)",
    )
    ap.add_argument(
        "--finish",
        choices=["realistic", "stainless", "dark"],
        default="realistic",
        help="Surface PBR finish preset: realistic (dark alloy SHCS/set_screw + satin stainless standard), stainless, or dark",
    )
    ap.add_argument("--out", default="ifx-lib", help="Output library directory (default: ifx-lib)")
    ap.add_argument(
        "--only",
        choices=["all", "washers", "nuts", "bolts"],
        default="all",
        help="Generate only a subset of family tables (default: all)",
    )
    ap.add_argument("--cli", default=None, help="Path to solidcraft-cli(.exe)")
    ap.add_argument("--workers", type=int, default=4, help="Parallel CLI workers (default: 4)")
    ap.add_argument("--dry-run", action="store_true", help="Validate all generated scripts without running solidcraft-cli")
    args = ap.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    specs_path = repo_root / "src" / "specs.rs"
    if not specs_path.is_file():
        print(f"[ERROR] Could not find {specs_path}", file=sys.stderr)
        return 1

    cli_path = None if args.dry_run else find_solidcraft_cli(args.cli)
    if not args.dry_run and not cli_path:
        print("[ERROR] solidcraft-cli not found on PATH or default SolidCraft folder.", file=sys.stderr)
        print("        Pass --cli \"C:\\Program Files\\SolidCraft\\solidcraft-cli.exe\" or install SolidCraft.", file=sys.stderr)
        return 1

    specs = parse_specs_rs(specs_path)
    spec_by_name = {s["name"]: s for s in specs}
    prof = PROFILES[args.profile]
    out_root = (repo_root / args.out) if not os.path.isabs(args.out) else Path(args.out)

    jobs = []
    index_entries = {}

    if args.only in ("all", "washers"):
        for wkind, fname in [("plain", "washers/plain_jis_b1256.sc"), ("spring", "washers/spring_jis_b1251.sc")]:
            scr, rows = make_washer_family_script(specs, wkind, finish=args.finish)
            jobs.append((fname, scr))
            index_entries[fname] = rows

    if args.only in ("all", "nuts"):
        for nkind, fname in [
            ("type1", "nuts/hex1_jis_b1181.sc"),
            ("type3", "nuts/hex3_jis_b1181.sc"),
            ("nyloc", "nuts/nyloc_din985.sc"),
        ]:
            scr, rows = make_nut_family_script(specs, nkind, threads=args.threads, finish=args.finish)
            jobs.append((fname, scr))
            index_entries[fname] = rows

    if args.only in ("all", "bolts"):
        for head in prof["heads"]:
            for sz in prof["sizes"]:
                fname = f"bolts/{head}/{sz}.sc"
                scr, rows = make_bolt_family_script(
                    spec_by_name[sz], head, threads=args.threads, finish=args.finish
                )
                jobs.append((fname, scr))
                index_entries[fname] = rows

    total_rows = sum(len(r) for r in index_entries.values())
    print("==============================================================")
    print(f" KS/JIS IFX Family Table Generator v0.15.1")
    print(f" Profile: {args.profile} | Only: {args.only} | Threads: {args.threads} | Finish: {args.finish}")
    print(f" Files: {len(jobs)} .sc family tables | Configurations: {total_rows} rows")
    if not args.dry_run:
        print(f" CLI  : {cli_path}")
        print(f" Out  : {out_root}")
    print("==============================================================")

    t0 = time.time()
    ok_cnt = 0
    fail_list = []

    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.workers)) as pool:
        futs = [
            pool.submit(run_job, cli_path, rel_out, scr, out_root, args.dry_run)
            for rel_out, scr in jobs
        ]
        for idx, fut in enumerate(concurrent.futures.as_completed(futs), 1):
            rel_out, ok, info = fut.result()
            if ok:
                ok_cnt += 1
                if idx % 10 == 0 or idx == len(jobs):
                    print(f"  [{idx:3d}/{len(jobs)}] OK  {rel_out} ({info})")
            else:
                fail_list.append((rel_out, info))
                print(f"  [{idx:3d}/{len(jobs)}] ERR {rel_out}: {info}")

    if not args.dry_run:
        out_root.mkdir(parents=True, exist_ok=True)
        idx_file = out_root / "library_index.json"
        merged_files = {}
        if args.only != "all" and idx_file.is_file():
            try:
                prev = json.loads(idx_file.read_text(encoding="utf-8"))
                if isinstance(prev.get("files"), dict):
                    merged_files.update(prev["files"])
            except Exception:
                pass
        merged_files.update(index_entries)
        merged_total = sum(len(r) for r in merged_files.values())
        idx_file.write_text(
            json.dumps(
                {
                    "generator_version": "0.15.1",
                    "profile": args.profile,
                    "threads": args.threads,
                    "finish": args.finish,
                    "files": merged_files,
                    "total_configurations": merged_total,
                },
                indent=2,
                ensure_ascii=False,
            ) + "\n",
            encoding="utf-8",
        )

    dt = time.time() - t0
    print(f"\nDone in {dt:.1f}s: {ok_cnt}/{len(jobs)} succeeded, {len(fail_list)} failed.")
    return 0 if not fail_list else 2


if __name__ == "__main__":
    sys.exit(main())
