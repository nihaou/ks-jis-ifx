//! KS/JIS/ISO M3~M30 확장 볼트·작은나사·무두볼트·아이볼트·와셔·너트 규격 데이터베이스 (v0.14.15)

#[derive(Debug, Clone, Copy)]
pub struct FastenerSpec {
    pub name: &'static str,
    pub d: f64,
    pub pitch: f64,
    // 1) 육각 볼트 (JIS B 1180)
    pub hex_s: f64,
    pub hex_k: f64,
    // 2) 플랜지 육각 볼트 (JIS B 1189)
    pub flg_s: f64,
    pub flg_k: f64,
    pub flg_dc: f64,
    pub flg_c: f64,
    // 3) 렌치볼트 (JIS B 1176)
    pub shcs_dk: f64,
    pub shcs_k: f64,
    pub shcs_s: f64,
    pub shcs_t: f64,
    // 4) 버튼머리 (ISO 7380)
    pub btn_dk: f64,
    pub btn_k: f64,
    pub btn_s: f64,
    pub btn_t: f64,
    // 5) 저두 볼트 (Low Head)
    pub low_dk: f64,
    pub low_k: f64,
    pub low_s: f64,
    pub low_t: f64,
    // 6) 극저두 볼트 (Ultra-Low Head)
    pub ulow_dk: f64,
    pub ulow_k: f64,
    pub ulow_s: f64,
    pub ulow_t: f64,
    // 7) 둥근머리 / 냄비머리 작은나사 (JIS B 1111)
    pub pan_dk: f64,
    pub pan_k: f64,
    // 8) 트러스머리 작은나사 (JIS B 1111 부속서)
    pub truss_dk: f64,
    pub truss_k: f64,
    // 9) 접시머리 (JIS B 1111, 90도)
    pub csk_dk: f64,
    pub csk_k: f64,
    // 드라이버 홈 공통 치수 (일자 폭 n, 십자 직경 m, 무두볼트 육각 s)
    pub slot_w: f64,
    pub cross_m: f64,
    pub set_s: f64,
    pub set_t: f64,
    // 10) 아이볼트 (KS B 1033 / JIS B 1168; M3~M5는 비례 소형)
    pub eye_d1: f64,     // 고리 외경
    pub eye_d2: f64,     // 고리 내경
    pub eye_d3: f64,     // 좌면 칼라 외경
    pub eye_k_seat: f64, // 좌면 칼라 높이
    pub eye_l: f64,      // 표준 나사부 길이
    // 평와셔 (JIS B 1256)
    pub pw_id: f64,
    pub pw_od: f64,
    pub pw_t: f64,
    // 스프링와셔 (JIS B 1251)
    pub sw_id: f64,
    pub sw_od: f64,
    pub sw_t: f64,
    // 너트 (JIS B 1181 1종 / 3종 / DIN 985 나일론 로크너트)
    pub nut_s: f64,
    pub nut1_m: f64,
    pub nut3_m: f64,
    pub nyloc_h: f64,
    // 가공 홀 규격
    pub hole_clear: f64,
    pub cb_d: f64,
    pub cb_d_sw: f64,
    pub cb_d_pw: f64,
    pub cb_h: f64,
    pub low_cb_h: f64,
    pub csk_hole_d: f64,
    pub tap_drill: f64,
}

pub const FASTENERS: &[FastenerSpec] = &[
    FastenerSpec {
        name: "M3", d: 3.0, pitch: 0.5,
        hex_s: 5.5, hex_k: 2.0,
        flg_s: 5.5, flg_k: 3.0, flg_dc: 7.5, flg_c: 0.8,
        shcs_dk: 5.5, shcs_k: 3.0, shcs_s: 2.5, shcs_t: 1.5,
        btn_dk: 5.7, btn_k: 1.65, btn_s: 2.0, btn_t: 1.0,
        low_dk: 5.5, low_k: 2.0, low_s: 2.0, low_t: 1.1,
        ulow_dk: 6.5, ulow_k: 1.0, ulow_s: 1.5, ulow_t: 0.7,
        pan_dk: 5.5, pan_k: 2.0,
        truss_dk: 6.9, truss_k: 1.9,
        csk_dk: 6.0, csk_k: 1.75,
        slot_w: 0.8, cross_m: 3.2, set_s: 1.5, set_t: 1.5,
        eye_d1: 16.0, eye_d2: 9.0, eye_d3: 9.0, eye_k_seat: 3.0, eye_l: 6.0,
        pw_id: 3.2, pw_od: 7.0, pw_t: 0.5,
        sw_id: 3.1, sw_od: 6.2, sw_t: 0.8,
        nut_s: 5.5, nut1_m: 2.4, nut3_m: 1.8, nyloc_h: 4.0,
        hole_clear: 3.4, cb_d: 6.5, cb_d_sw: 7.0, cb_d_pw: 8.0, cb_h: 3.3, low_cb_h: 2.3, csk_hole_d: 6.5, tap_drill: 2.5,
    },
    FastenerSpec {
        name: "M4", d: 4.0, pitch: 0.7,
        hex_s: 7.0, hex_k: 2.8,
        flg_s: 7.0, flg_k: 3.8, flg_dc: 9.5, flg_c: 1.0,
        shcs_dk: 7.0, shcs_k: 4.0, shcs_s: 3.0, shcs_t: 2.0,
        btn_dk: 7.6, btn_k: 2.2, btn_s: 2.5, btn_t: 1.3,
        low_dk: 7.0, low_k: 2.8, low_s: 3.0, low_t: 1.5,
        ulow_dk: 8.0, ulow_k: 1.3, ulow_s: 2.0, ulow_t: 0.9,
        pan_dk: 7.0, pan_k: 2.6,
        truss_dk: 9.4, truss_k: 2.5,
        csk_dk: 8.0, csk_k: 2.3,
        slot_w: 1.0, cross_m: 4.2, set_s: 2.0, set_t: 2.0,
        eye_d1: 20.0, eye_d2: 11.0, eye_d3: 11.0, eye_k_seat: 3.5, eye_l: 8.0,
        pw_id: 4.3, pw_od: 9.0, pw_t: 0.8,
        sw_id: 4.1, sw_od: 7.6, sw_t: 1.0,
        nut_s: 7.0, nut1_m: 3.2, nut3_m: 2.2, nyloc_h: 5.0,
        hole_clear: 4.5, cb_d: 8.0, cb_d_sw: 8.5, cb_d_pw: 10.0, cb_h: 4.4, low_cb_h: 3.2, csk_hole_d: 8.6, tap_drill: 3.3,
    },
    FastenerSpec {
        name: "M5", d: 5.0, pitch: 0.8,
        hex_s: 8.0, hex_k: 3.5,
        flg_s: 8.0, flg_k: 5.4, flg_dc: 11.8, flg_c: 1.0,
        shcs_dk: 8.5, shcs_k: 5.0, shcs_s: 4.0, shcs_t: 2.5,
        btn_dk: 9.5, btn_k: 2.75, btn_s: 3.0, btn_t: 1.6,
        low_dk: 8.5, low_k: 3.5, low_s: 4.0, low_t: 1.9,
        ulow_dk: 9.5, ulow_k: 1.5, ulow_s: 2.5, ulow_t: 1.0,
        pan_dk: 9.0, pan_k: 3.3,
        truss_dk: 11.8, truss_k: 3.1,
        csk_dk: 10.0, csk_k: 2.8,
        slot_w: 1.2, cross_m: 4.9, set_s: 2.5, set_t: 2.5,
        eye_d1: 23.0, eye_d2: 13.5, eye_d3: 12.0, eye_k_seat: 4.2, eye_l: 10.0,
        pw_id: 5.3, pw_od: 10.0, pw_t: 1.0,
        sw_id: 5.1, sw_od: 9.2, sw_t: 1.3,
        nut_s: 8.0, nut1_m: 4.0, nut3_m: 2.7, nyloc_h: 5.0,
        hole_clear: 5.5, cb_d: 9.5, cb_d_sw: 10.5, cb_d_pw: 11.0, cb_h: 5.4, low_cb_h: 3.9, csk_hole_d: 10.6, tap_drill: 4.2,
    },
    FastenerSpec {
        name: "M6", d: 6.0, pitch: 1.0,
        hex_s: 10.0, hex_k: 4.0,
        flg_s: 10.0, flg_k: 6.6, flg_dc: 14.2, flg_c: 1.1,
        shcs_dk: 10.0, shcs_k: 6.0, shcs_s: 5.0, shcs_t: 3.0,
        btn_dk: 10.5, btn_k: 3.3, btn_s: 4.0, btn_t: 2.0,
        low_dk: 10.0, low_k: 4.0, low_s: 5.0, low_t: 2.3,
        ulow_dk: 11.5, ulow_k: 1.8, ulow_s: 3.0, ulow_t: 1.2,
        pan_dk: 10.5, pan_k: 3.9,
        truss_dk: 14.0, truss_k: 3.7,
        csk_dk: 12.0, csk_k: 3.4,
        slot_w: 1.6, cross_m: 6.2, set_s: 3.0, set_t: 3.0,
        eye_d1: 26.0, eye_d2: 16.0, eye_d3: 13.0, eye_k_seat: 4.9, eye_l: 12.5,
        pw_id: 6.4, pw_od: 12.5, pw_t: 1.6,
        sw_id: 6.1, sw_od: 12.2, sw_t: 1.5,
        nut_s: 10.0, nut1_m: 5.0, nut3_m: 3.2, nyloc_h: 6.0,
        hole_clear: 6.6, cb_d: 11.0, cb_d_sw: 13.5, cb_d_pw: 14.0, cb_h: 6.5, low_cb_h: 4.5, csk_hole_d: 12.6, tap_drill: 5.0,
    },
    FastenerSpec {
        name: "M8", d: 8.0, pitch: 1.25,
        hex_s: 13.0, hex_k: 5.5,
        flg_s: 12.0, flg_k: 8.1, flg_dc: 18.0, flg_c: 1.2,
        shcs_dk: 13.0, shcs_k: 8.0, shcs_s: 6.0, shcs_t: 4.0,
        btn_dk: 14.0, btn_k: 4.4, btn_s: 5.0, btn_t: 2.6,
        low_dk: 13.0, low_k: 5.0, low_s: 6.0, low_t: 3.0,
        ulow_dk: 14.5, ulow_k: 2.2, ulow_s: 4.0, ulow_t: 1.5,
        pan_dk: 14.0, pan_k: 5.2,
        truss_dk: 17.8, truss_k: 4.8,
        csk_dk: 16.0, csk_k: 4.4,
        slot_w: 2.0, cross_m: 8.2, set_s: 4.0, set_t: 4.0,
        eye_d1: 32.6, eye_d2: 20.0, eye_d3: 16.0, eye_k_seat: 5.0, eye_l: 15.0,
        pw_id: 8.4, pw_od: 17.0, pw_t: 1.6,
        sw_id: 8.2, sw_od: 15.4, sw_t: 2.0,
        nut_s: 13.0, nut1_m: 6.5, nut3_m: 4.0, nyloc_h: 8.0,
        hole_clear: 9.0, cb_d: 14.0, cb_d_sw: 16.5, cb_d_pw: 18.0, cb_h: 8.6, low_cb_h: 5.6, csk_hole_d: 16.8, tap_drill: 6.8,
    },
    FastenerSpec {
        name: "M10", d: 10.0, pitch: 1.5,
        hex_s: 17.0, hex_k: 7.0,
        flg_s: 14.0, flg_k: 9.2, flg_dc: 22.3, flg_c: 1.5,
        shcs_dk: 16.0, shcs_k: 10.0, shcs_s: 8.0, shcs_t: 5.0,
        btn_dk: 17.5, btn_k: 5.5, btn_s: 6.0, btn_t: 3.3,
        low_dk: 16.0, low_k: 6.5, low_s: 8.0, low_t: 3.8,
        ulow_dk: 17.5, ulow_k: 2.5, ulow_s: 5.0, ulow_t: 1.8,
        pan_dk: 17.5, pan_k: 6.5,
        truss_dk: 22.0, truss_k: 6.0,
        csk_dk: 20.0, csk_k: 5.5,
        slot_w: 2.5, cross_m: 9.8, set_s: 5.0, set_t: 5.0,
        eye_d1: 41.0, eye_d2: 25.0, eye_d3: 20.0, eye_k_seat: 7.0, eye_l: 18.0,
        pw_id: 10.5, pw_od: 21.0, pw_t: 2.0,
        sw_id: 10.2, sw_od: 18.4, sw_t: 2.5,
        nut_s: 17.0, nut1_m: 8.0, nut3_m: 5.0, nyloc_h: 10.0,
        hole_clear: 11.0, cb_d: 17.5, cb_d_sw: 20.0, cb_d_pw: 22.0, cb_h: 10.8, low_cb_h: 7.2, csk_hole_d: 21.0, tap_drill: 8.5,
    },
    FastenerSpec {
        name: "M12", d: 12.0, pitch: 1.75,
        hex_s: 19.0, hex_k: 8.0,
        flg_s: 17.0, flg_k: 11.5, flg_dc: 26.6, flg_c: 1.8,
        shcs_dk: 18.0, shcs_k: 12.0, shcs_s: 10.0, shcs_t: 6.0,
        btn_dk: 21.0, btn_k: 6.6, btn_s: 8.0, btn_t: 4.0,
        low_dk: 18.0, low_k: 7.5, low_s: 10.0, low_t: 4.5,
        ulow_dk: 20.0, ulow_k: 3.0, ulow_s: 6.0, ulow_t: 2.0,
        pan_dk: 21.0, pan_k: 7.5,
        truss_dk: 26.0, truss_k: 7.0,
        csk_dk: 24.0, csk_k: 6.5,
        slot_w: 3.0, cross_m: 11.5, set_s: 6.0, set_t: 6.0,
        eye_d1: 50.0, eye_d2: 30.0, eye_d3: 25.0, eye_k_seat: 9.0, eye_l: 22.0,
        pw_id: 13.0, pw_od: 24.0, pw_t: 2.5,
        sw_id: 12.2, sw_od: 21.5, sw_t: 3.0,
        nut_s: 19.0, nut1_m: 10.0, nut3_m: 6.0, nyloc_h: 12.0,
        hole_clear: 14.0, cb_d: 20.0, cb_d_sw: 23.0, cb_d_pw: 26.0, cb_h: 13.0, low_cb_h: 8.2, csk_hole_d: 25.0, tap_drill: 10.2,
    },
    FastenerSpec {
        name: "M16", d: 16.0, pitch: 2.0,
        hex_s: 24.0, hex_k: 10.0,
        flg_s: 22.0, flg_k: 14.4, flg_dc: 35.0, flg_c: 2.4,
        shcs_dk: 24.0, shcs_k: 16.0, shcs_s: 14.0, shcs_t: 8.0,
        btn_dk: 28.0, btn_k: 8.8, btn_s: 10.0, btn_t: 5.5,
        low_dk: 24.0, low_k: 10.0, low_s: 12.0, low_t: 6.0,
        ulow_dk: 26.0, ulow_k: 4.0, ulow_s: 8.0, ulow_t: 2.5,
        pan_dk: 28.0, pan_k: 9.5,
        truss_dk: 34.0, truss_k: 9.0,
        csk_dk: 30.0, csk_k: 7.5,
        slot_w: 3.5, cross_m: 14.5, set_s: 8.0, set_t: 8.0,
        eye_d1: 60.0, eye_d2: 35.0, eye_d3: 30.0, eye_k_seat: 11.0, eye_l: 27.0,
        pw_id: 17.0, pw_od: 30.0, pw_t: 3.0,
        sw_id: 16.2, sw_od: 28.0, sw_t: 4.0,
        nut_s: 24.0, nut1_m: 13.0, nut3_m: 8.0, nyloc_h: 16.0,
        hole_clear: 18.0, cb_d: 26.0, cb_d_sw: 30.0, cb_d_pw: 32.0, cb_h: 17.5, low_cb_h: 11.0, csk_hole_d: 31.5, tap_drill: 14.0,
    },
    FastenerSpec {
        name: "M20", d: 20.0, pitch: 2.5,
        hex_s: 30.0, hex_k: 13.0,
        flg_s: 27.0, flg_k: 18.0, flg_dc: 43.0, flg_c: 3.0,
        shcs_dk: 30.0, shcs_k: 20.0, shcs_s: 17.0, shcs_t: 10.0,
        btn_dk: 34.0, btn_k: 11.0, btn_s: 12.0, btn_t: 6.5,
        low_dk: 30.0, low_k: 12.0, low_s: 14.0, low_t: 7.5,
        ulow_dk: 32.0, ulow_k: 5.0, ulow_s: 10.0, ulow_t: 3.0,
        pan_dk: 34.0, pan_k: 11.5,
        truss_dk: 40.0, truss_k: 11.0,
        csk_dk: 36.0, csk_k: 8.5,
        slot_w: 4.0, cross_m: 17.5, set_s: 10.0, set_t: 10.0,
        eye_d1: 72.0, eye_d2: 40.0, eye_d3: 35.0, eye_k_seat: 13.0, eye_l: 30.0,
        pw_id: 21.0, pw_od: 37.0, pw_t: 3.0,
        sw_id: 20.2, sw_od: 34.4, sw_t: 5.0,
        nut_s: 30.0, nut1_m: 16.0, nut3_m: 10.0, nyloc_h: 20.0,
        hole_clear: 22.0, cb_d: 33.0, cb_d_sw: 36.0, cb_d_pw: 39.0, cb_h: 21.5, low_cb_h: 13.0, csk_hole_d: 37.5, tap_drill: 17.5,
    },
    FastenerSpec {
        name: "M24", d: 24.0, pitch: 3.0,
        hex_s: 36.0, hex_k: 15.0,
        flg_s: 32.0, flg_k: 21.0, flg_dc: 51.0, flg_c: 3.5,
        shcs_dk: 36.0, shcs_k: 24.0, shcs_s: 19.0, shcs_t: 12.0,
        btn_dk: 40.0, btn_k: 13.0, btn_s: 14.0, btn_t: 7.5,
        low_dk: 36.0, low_k: 14.0, low_s: 17.0, low_t: 9.0,
        ulow_dk: 38.0, ulow_k: 6.0, ulow_s: 12.0, ulow_t: 3.5,
        pan_dk: 40.0, pan_k: 14.0,
        truss_dk: 48.0, truss_k: 13.0,
        csk_dk: 44.0, csk_k: 10.5,
        slot_w: 4.5, cross_m: 20.0, set_s: 12.0, set_t: 12.0,
        eye_d1: 86.0, eye_d2: 50.0, eye_d3: 45.0, eye_k_seat: 16.0, eye_l: 38.0,
        pw_id: 25.0, pw_od: 44.0, pw_t: 4.0,
        sw_id: 24.2, sw_od: 41.2, sw_t: 6.0,
        nut_s: 36.0, nut1_m: 19.0, nut3_m: 12.0, nyloc_h: 24.0,
        hole_clear: 26.0, cb_d: 39.0, cb_d_sw: 43.0, cb_d_pw: 46.0, cb_h: 25.5, low_cb_h: 15.0, csk_hole_d: 45.5, tap_drill: 21.0,
    },
    FastenerSpec {
        name: "M30", d: 30.0, pitch: 3.5,
        hex_s: 46.0, hex_k: 19.0,
        flg_s: 41.0, flg_k: 26.0, flg_dc: 64.0, flg_c: 4.2,
        shcs_dk: 45.0, shcs_k: 30.0, shcs_s: 22.0, shcs_t: 15.5,
        btn_dk: 50.0, btn_k: 16.0, btn_s: 17.0, btn_t: 9.5,
        low_dk: 45.0, low_k: 18.0, low_s: 19.0, low_t: 11.0,
        ulow_dk: 48.0, ulow_k: 7.5, ulow_s: 14.0, ulow_t: 4.5,
        pan_dk: 50.0, pan_k: 17.5,
        truss_dk: 60.0, truss_k: 16.0,
        csk_dk: 55.0, csk_k: 13.0,
        slot_w: 5.5, cross_m: 24.0, set_s: 14.0, set_t: 15.0,
        eye_d1: 108.0, eye_d2: 60.0, eye_d3: 55.0, eye_k_seat: 20.0, eye_l: 45.0,
        pw_id: 31.0, pw_od: 56.0, pw_t: 4.0,
        sw_id: 30.5, sw_od: 52.0, sw_t: 7.5,
        nut_s: 46.0, nut1_m: 24.0, nut3_m: 15.0, nyloc_h: 30.0,
        hole_clear: 33.0, cb_d: 48.0, cb_d_sw: 54.0, cb_d_pw: 58.0, cb_h: 32.0, low_cb_h: 19.5, csk_hole_d: 57.0, tap_drill: 26.5,
    },
];

pub const STD_LENGTHS: &[f64] = &[
    4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 30.0, 35.0, 40.0, 45.0,
    50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 85.0, 90.0, 95.0, 100.0, 110.0, 120.0, 130.0,
    140.0, 150.0, 160.0, 180.0, 200.0, 220.0, 250.0, 300.0, 350.0, 400.0,
];

pub fn find_fastener(size: &str) -> Option<&'static FastenerSpec> {
    FASTENERS.iter().find(|f| f.name.eq_ignore_ascii_case(size))
}

pub fn snap_std_length(req: f64) -> f64 {
    for &l in STD_LENGTHS {
        if l >= req - 0.01 {
            return l;
        }
    }
    req.ceil()
}

pub fn std_thread_length(d: f64, length: f64) -> f64 {
    let b = if length <= 125.0 {
        2.0 * d + 6.0
    } else if length <= 200.0 {
        2.0 * d + 12.0
    } else {
        2.0 * d + 25.0
    };
    b.min(length)
}

pub fn recommend_fastener_by_diameter(dia: f64, assembly_type: &str) -> &'static FastenerSpec {
    if assembly_type == "tapped" {
        let mut best = &FASTENERS[0];
        let mut best_diff = (dia - best.tap_drill).abs();
        for f in FASTENERS.iter().skip(1) {
            let diff = (dia - f.tap_drill).abs();
            if diff < best_diff {
                best_diff = diff;
                best = f;
            }
        }
        return best;
    }

    let mut matched = &FASTENERS[0];
    for f in FASTENERS.iter() {
        if f.d <= dia + 0.15 {
            matched = f;
        }
    }
    matched
}
