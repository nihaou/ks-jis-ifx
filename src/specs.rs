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

// ============================================================================
// v0.5.0 상용 실무 규격 확장: 세목 나사(Fine Pitch) · 대형 평와셔 · 플랜지/캡너트 ·
// 다웰핀(JIS B 1354) · 강도등급별 권장 토크(N·m)/초기 축력(kN) · 모재별 유효 나사물림
// ============================================================================

/// KS B 0207 / JIS B 0207 미터 세목(Fine Pitch) 표준 피치 (mm).
pub fn fine_pitch_for_size(size: &str) -> Option<f64> {
    match size.to_ascii_uppercase().as_str() {
        "M6" => Some(0.75),
        "M8" => Some(1.0),
        "M10" => Some(1.25),
        "M12" => Some(1.25),
        "M16" => Some(1.5),
        "M20" => Some(1.5),
        "M24" => Some(2.0),
        "M30" => Some(2.0),
        _ => None,
    }
}

pub fn effective_pitch(spec: &FastenerSpec, pitch_series: &str) -> f64 {
    if pitch_series.eq_ignore_ascii_case("fine") {
        fine_pitch_for_size(spec.name).unwrap_or(spec.pitch)
    } else {
        spec.pitch
    }
}

pub fn thread_designation_str(spec: &FastenerSpec, pitch_series: &str) -> String {
    if pitch_series.eq_ignore_ascii_case("fine") {
        if let Some(fp) = fine_pitch_for_size(spec.name) {
            if (fp - fp.round()).abs() < 1e-4 {
                return format!("{}x{:.1}", spec.name, fp);
            }
            return format!("{}x{}", spec.name, fp);
        }
    }
    spec.name.to_string()
}

pub fn tap_drill_for_pitch(spec: &FastenerSpec, pitch_series: &str) -> f64 {
    if pitch_series.eq_ignore_ascii_case("fine") {
        if let Some(fp) = fine_pitch_for_size(spec.name) {
            return ((spec.d - fp) * 10.0).round() / 10.0;
        }
    }
    spec.tap_drill
}

/// JIS B 1256 대형(Large OD) 평와셔 치수 `(id, od, t)` — 장공(Obround Slot) 및 연질 모재용.
pub fn large_washer_dims(spec: &FastenerSpec) -> (f64, f64, f64) {
    match spec.name {
        "M3" => (3.2, 9.0, 0.8),
        "M4" => (4.3, 12.0, 1.0),
        "M5" => (5.3, 15.0, 1.2),
        "M6" => (6.4, 18.0, 1.6),
        "M8" => (8.4, 24.0, 2.0),
        "M10" => (10.5, 30.0, 2.5),
        "M12" => (13.0, 37.0, 3.0),
        "M16" => (17.0, 50.0, 3.0),
        "M20" => (21.0, 60.0, 4.0),
        "M24" => (25.0, 72.0, 5.0),
        "M30" => (31.0, 92.0, 6.0),
        _ => (spec.pw_id, spec.pw_od * 1.4, (spec.pw_t * 1.25).max(1.0)),
    }
}

/// JIS B 1190 육각 플랜지 너트 치수 `(s, m_total, dc, flange_c)`.
pub fn flange_nut_dims(spec: &FastenerSpec) -> (f64, f64, f64, f64) {
    (
        spec.flg_s,
        (spec.nut1_m * 1.22).max(spec.nut1_m + 0.8),
        spec.flg_dc,
        spec.flg_c.max(0.8),
    )
}

/// JIS B 1183 캡 너트(도토리 너트 / Acorn Cap Nut) 치수 `(s, m_hex, h_total)`.
pub fn cap_nut_dims(spec: &FastenerSpec) -> (f64, f64, f64) {
    let m_hex = spec.nut1_m;
    let h_total = (spec.nut1_m * 1.75).max(spec.d * 1.45);
    (spec.nut_s, m_hex, h_total)
}

/// 볼트 머리 / 너트 체결 시 복스 소켓 또는 렌치 외경 (mm) — `inspect.socket_reach` 공구 접근성 검증용.
pub fn socket_od_for_fastener(spec: &FastenerSpec, head_type: &str) -> f64 {
    match head_type {
        "hex" | "flange" => (spec.hex_s * 1.42 + 2.0).max(spec.hex_s + 4.0),
        "socket" | "low" | "ultralow" | "button" | "set_screw" => (spec.shcs_s * 1.35 + 2.0).max(spec.shcs_dk * 0.85),
        "pan" | "truss" | "csk" => (spec.pan_dk * 1.15).max(8.0),
        "eyebolt" => spec.eye_d1 + 4.0,
        "dowel_pin" => spec.d + 2.0,
        _ => (spec.hex_s * 1.4).max(10.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyClass {
    Class4_8,
    Class8_8,
    Class10_9,
    Class12_9,
    SusA2_70,
    SusA4_80,
    Brass,
    Titanium,
}

impl PropertyClass {
    pub fn resolve(grade_opt: &str, finish: &str, head_type: &str) -> Self {
        match grade_opt.trim().to_ascii_lowercase().as_str() {
            "4.8" => return Self::Class4_8,
            "8.8" => return Self::Class8_8,
            "10.9" => return Self::Class10_9,
            "12.9" => return Self::Class12_9,
            "a2-70" | "a2_70" | "sus304" => return Self::SusA2_70,
            "a4-80" | "a4_80" | "sus316" => return Self::SusA4_80,
            "brass" => return Self::Brass,
            "titanium" => return Self::Titanium,
            _ => {}
        }
        match finish {
            "scm435_black" => Self::Class12_9,
            "steel_zinc" => Self::Class8_8,
            "sus304" => Self::SusA2_70,
            "brass" => Self::Brass,
            "titanium" => Self::Titanium,
            _ => match head_type {
                "socket" | "low" | "ultralow" | "set_screw" => Self::Class12_9,
                "hex" | "flange" | "stud" => Self::Class8_8,
                _ => Self::SusA2_70,
            },
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Class4_8 => "4.8",
            Self::Class8_8 => "8.8",
            Self::Class10_9 => "10.9",
            Self::Class12_9 => "12.9",
            Self::SusA2_70 => "A2-70",
            Self::SusA4_80 => "A4-80",
            Self::Brass => "C3604",
            Self::Titanium => "Ti-Gr5",
        }
    }

    /// SolidCraft `parts.insert` 공식 `property_class` enum 매핑.
    pub fn parts_property_class(self) -> Option<&'static str> {
        match self {
            Self::Class4_8 => Some("4.8"),
            Self::Class8_8 => Some("8.8"),
            Self::Class10_9 => Some("10.9"),
            Self::Class12_9 => Some("12.9"),
            _ => None,
        }
    }

    /// SolidCraft `parts.insert` 와셔 권장 경도 (`10.9`/`12.9` 고장력 볼트 아래 300 HV).
    pub fn recommended_washer_hv(self) -> &'static str {
        match self {
            Self::Class10_9 | Self::Class12_9 => "300 HV",
            _ => "200 HV",
        }
    }

    pub fn is_high_strength(self) -> bool {
        matches!(self, Self::Class10_9 | Self::Class12_9)
    }

    /// 항복강도 Rp0.2 (MPa, KS B 0233 / ISO 898-1 / ISO 3506-1).
    pub fn yield_mpa(self) -> f64 {
        match self {
            Self::Class4_8 => 340.0,
            Self::Class8_8 => 640.0,
            Self::Class10_9 => 940.0,
            Self::Class12_9 => 1100.0,
            Self::SusA2_70 => 450.0,
            Self::SusA4_80 => 600.0,
            Self::Brass => 210.0,
            Self::Titanium => 830.0,
        }
    }

    /// 표준 마찰계수 기반 너트 계수 K (일반 건조/경유 도포 기준).
    pub fn nut_factor_k(self) -> f64 {
        match self {
            Self::SusA2_70 | Self::SusA4_80 => 0.22,
            Self::Titanium => 0.22,
            Self::Brass => 0.18,
            _ => 0.20,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseMaterial {
    Steel,
    CastIron,
    Aluminum,
    Plastic,
}

impl BaseMaterial {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cast_iron" | "castiron" | "fc" => Self::CastIron,
            "aluminum" | "al" | "al6061" => Self::Aluminum,
            "plastic" | "resin" | "pom" | "mc" => Self::Plastic,
            _ => Self::Steel,
        }
    }

    /// 모재별 최소 유효 나사물림 계수 (× d, VDI 2230 / 실무 설계 기준).
    pub fn min_engagement_factor(self) -> f64 {
        match self {
            Self::Steel => 1.0,
            Self::CastIron => 1.25,
            Self::Aluminum => 1.6,
            Self::Plastic => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Steel => tr!("강재(1.0D)", "Steel (1.0D)"),
            Self::CastIron => tr!("주철(1.25D)", "Cast Iron (1.25D)"),
            Self::Aluminum => tr!("알루미늄(1.6D)", "Aluminum (1.6D)"),
            Self::Plastic => tr!("수지/플라스틱(2.0D)", "Plastic (2.0D)"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FastenerMechanics {
    pub property_class: &'static str,
    pub pitch_mm: f64,
    pub stress_area_mm2: f64,
    pub preload_kn: f64,
    pub torque_nm: f64,
    pub min_engagement_mm: f64,
    pub actual_engagement_mm: f64,
    pub engagement_ok: bool,
    pub high_strength_washer_warn: bool,
}

impl FastenerMechanics {
    pub fn warning_messages(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.engagement_ok {
            out.push(tr!(
                format!(
                    "유효 나사물림 부족 ({:.1}mm < 최소 {:.1}mm)",
                    self.actual_engagement_mm, self.min_engagement_mm
                ),
                format!(
                    "Insufficient thread engagement ({:.1}mm < min {:.1}mm)",
                    self.actual_engagement_mm, self.min_engagement_mm
                )
            ));
        }
        if self.high_strength_washer_warn {
            out.push(tr!(
                format!("고장력 볼트({}) 연질 모재 체결: 상단 평와셔 권장", self.property_class),
                format!("High-strength bolt ({}) on soft base: top plain washer recommended", self.property_class)
            ));
        }
        out
    }
}

/// KS B 0233 / ISO 898-1 / VDI 2230 간이 체결 역학 계산:
/// - 유효 인장응력 단면적 As = (π/4) × (d - 0.9382·P)²
/// - 목표 초기 축력 Fv = 0.70 × Rp0.2 × As (비영구 체결 표준 70% 항복)
/// - 권장 체결 토크 T = K × Fv × d / 1000 (N·m)
/// - 탭 체결 유효 나사물림 길이 검증 (`actual_engagement >= min_engagement_factor * d`)
#[allow(clippy::too_many_arguments)]
pub fn calc_fastener_mechanics(
    spec: &FastenerSpec,
    pitch_series: &str,
    prop_class: PropertyClass,
    base_mat: BaseMaterial,
    assembly_type: &str,
    grip_t: f64,
    bolt_len: f64,
    top_w_t: f64,
    top_washer_mode: &str,
    head_type: &str,
) -> FastenerMechanics {
    let p = effective_pitch(spec, pitch_series);
    let d_eff = (spec.d - 0.9382 * p).max(0.5);
    let area_mm2 = std::f64::consts::FRAC_PI_4 * d_eff * d_eff;
    let preload_n = 0.70 * prop_class.yield_mpa() * area_mm2;
    let preload_kn = preload_n / 1000.0;
    let torque_nm = prop_class.nut_factor_k() * preload_n * (spec.d / 1000.0);

    let is_non_threaded = head_type == "dowel_pin";
    let min_eng = if is_non_threaded {
        spec.d * 1.0
    } else {
        spec.d * base_mat.min_engagement_factor()
    };
    let actual_eng = if assembly_type == "tapped" {
        (bolt_len - top_w_t).max(0.0)
    } else {
        // 관통 볼트는 너트 높이 + 잉여 나사산 확보 여부 점검
        (bolt_len - grip_t - top_w_t).max(0.0)
    };
    let engagement_ok = if is_non_threaded {
        bolt_len >= spec.d * 1.5
    } else if assembly_type == "tapped" {
        actual_eng + 0.05 >= min_eng
    } else {
        actual_eng + 0.05 >= spec.nut1_m * 0.85
    };
    let high_strength_washer_warn = prop_class.is_high_strength()
        && matches!(base_mat, BaseMaterial::Aluminum | BaseMaterial::Plastic)
        && top_washer_mode == "none"
        && !matches!(head_type, "csk" | "set_screw" | "dowel_pin" | "flange");

    FastenerMechanics {
        property_class: prop_class.code(),
        pitch_mm: p,
        stress_area_mm2: (area_mm2 * 100.0).round() / 100.0,
        preload_kn: (preload_kn * 100.0).round() / 100.0,
        torque_nm: (torque_nm * 100.0).round() / 100.0,
        min_engagement_mm: (min_eng * 10.0).round() / 10.0,
        actual_engagement_mm: (actual_eng * 10.0).round() / 10.0,
        engagement_ok,
        high_strength_washer_warn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fine_pitch_and_mechanics_calculations() {
        let m8 = find_fastener("M8").unwrap();
        assert_eq!(thread_designation_str(m8, "coarse"), "M8");
        assert_eq!(thread_designation_str(m8, "fine"), "M8x1.0");
        assert!((tap_drill_for_pitch(m8, "fine") - 7.0).abs() < 1e-6);

        // M8 12.9 coarse: As ~ 36.6 mm2, Fv ~ 28.2 kN, T ~ 45.1 N·m
        let mech = calc_fastener_mechanics(
            m8,
            "coarse",
            PropertyClass::Class12_9,
            BaseMaterial::Aluminum,
            "tapped",
            12.0,
            10.0,
            0.0,
            "none",
            "socket",
        );
        assert!(mech.torque_nm > 35.0 && mech.torque_nm < 52.0, "M8 12.9 torque={}", mech.torque_nm);
        assert!(mech.preload_kn > 24.0 && mech.preload_kn < 32.0);
        // 10mm < 1.6 * 8 = 12.8mm -> engagement warning in Aluminum!
        assert!(!mech.engagement_ok);
        assert!(mech.high_strength_washer_warn);

        // M8 12.9 in Steel with 16mm tapped bolt -> OK!
        let mech_ok = calc_fastener_mechanics(
            m8,
            "coarse",
            PropertyClass::Class12_9,
            BaseMaterial::Steel,
            "tapped",
            12.0,
            16.0,
            1.6,
            "plain",
            "socket",
        );
        assert!(mech_ok.engagement_ok);
        assert!(!mech_ok.high_strength_washer_warn);
    }
}
