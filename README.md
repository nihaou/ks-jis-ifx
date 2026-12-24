# SolidCraft KS·JIS 지능형 체결 (IFX)

Creo IFX · SolidWorks Smart Fasteners 스타일의 **SolidCraft용 KS·JIS 표준 체결·DFM 검증·판금 PEM 플러그인**입니다.

- **최신 버전:** `v0.5.0`
- **지원 호스트:** SolidCraft `0.71.0` 이상 (`craft:plugin@0.2.0`)
- **자동 업데이트:** SolidCraft `Preferences > Plugins`에서 새 릴리스 자동 감지 지원 (`updates.github: nihaou/ks-jis-ifx`)

---

## 주요 기능 (`v0.5.0` 신규 + 핵심 기능)

### 1. SolidCraft `v0.71.0` 네이티브 어셈블리·가공·물성 연동
- **어셈블리 강체 조인트 자동 구속 (`joint_mode`: `auto` / `rigid` / `none`)**
  - 배치된 볼트·와셔·너트 세트를 모재에 `joint.as_built(rigid)` + `joint.rigid_group`으로 자동 구속해(DOF 0), 모재 이동 시 체결부가 함께 추종합니다.
- **동일 규격 홀 원클릭 자동 채우기 (`auto_fill_same_holes` · `inspect.holes`)**
  - 판재의 홀 1개만 선택해도 같은 지름·방향의 나머지 모든 홀을 자동 탐지해 일괄 체결합니다.
- **다판(2~4겹) 스택 자동 그립 합산 & 장공(Slot) 큰와셔 자동 승격 (`inspect.hole_stacks`)**
  - 겹쳐진 여러 판재의 총 그립 두께(`grip_mm`)를 자동 합산하고, 장공(Obround Slot) 감지 시 JIS B 1256 큰평와셔로 자동 승격합니다.
- **`solid.hole` 확장 가공**
  - 관통 체결 반대면 너트 매립용 **양면 카운터보어(`cut_far_counterbore` / `far`)**, ISO 나사 공차 등급(`6H`/`6G`), 왼나사(`LH`), 가는나사(세목, 예: `M8×1.0`), 평행핀 H7 리머홀을 지원합니다.
- **SI 공학 물성 카드(`material.create` `physical_card`) & `parts.insert` 강도/경도 속성**
  - `SCM435 (12.9)`, `Carbon Steel (8.8)`, `SUS304 (A2-70)`, `Brass (C3604)`, `Ti-6Al-4V (Gr5)`의 밀도·탄성계수·포아송비를 자동 등록·배정하고, 고장력 볼트(`10.9`/`12.9`) 아래 와셔에는 `300 HV` 경도를 자동 전달합니다.

### 2. 상용 CAD 실무 체결 엔지니어링 확장
- **13종 KS·JIS·ISO 표준 체결부품 확장**
  - 기존 11종 + **평행핀/다웰핀 (`dowel_pin`, JIS B 1354)** + **스터드 볼트 (`stud`, JIS B 1173)**
  - **큰평와셔 (`large_plain`, JIS B 1256)**, **육각 플랜지 너트 (`flange_nut`, JIS B 1190)**, **캡 너트 (`cap_nut`, JIS B 1183)**, **더블 로크너트 (`double_nut`, JIS B 1181)**
  - **가는나사/세목 (`pitch_series: fine`, KS/JIS B 0207)** & **왼나사 (`thread_hand: left`)** 지원
- **실시간 권장 토크(`N·m`) · 초기 축력(`kN`) · 유효 나사물림 경고**
  - 강도등급(`4.8`~`12.9`, `A2-70`, `A4-80`, `C3604`, `Ti-Gr5`)과 모재 재질(`강재 1.0D` · `주철 1.25D` · `알루미늄 1.6D` · `수지 2.0D`)에 따른 권장 체결 토크·축력을 다이얼로그 실시간 요약, 부품 메타데이터, BOM 패널 및 DFM 검증에서 자동 산출합니다.
- **무스케치 PCD 원형 & X×Y 직사각 격자 볼트 패턴 (`pattern_mode`: `pcd` / `grid`)**
  - 별도 패턴 스케치 없이 평면·점·꼭짓점 1개 선택만으로 플랜지 원형 PCD 또는 직사각 격자 볼트·홀을 한 번에 생성합니다.
- **DFM 체결 검증 & 규격 통일 (`check-fasteners`)**
  - `inspect.interference(ignore_thread_engagement: true)` 간섭 검사 + `inspect.socket_reach` 렌치·소켓 공구 접근 공간 검증 + `inspect.fastener_rationalize` 소량 SKU 규격 통일 제안(선택 원클릭 자동 적용) + 역학 물림 경고 + 3D 문제 부품 하이라이트(`select.set`) 및 도면 내 결과 영구 저장(`storage@0.1`).
- **체결 세트 일괄 삭제 (`delete-fastener`)**
  - 볼트·와셔·너트 중 아무 부품이나 선택해 세트 전체(`selected` / `same_spec` / `all`)와 연관 IFX 가공 홀(`delete_associated_holes`)을 한 번에 정리합니다.
- **판금 압입 하드웨어 PEM 배치 (`place-sheet-hardware`)**
  - 네이티브 `sheet.hardware`로 클린치 너트(`nut`), 플러시 너트(`flush_nut`), 스터드(`stud`), 스탠드오프(`standoff`)를 배치하며, 일반 솔리드 판재도 `sheet.recognize`로 자동 판금 인식 및 PCD/격자 패턴 배치를 지원합니다.
- **양방향 실시간 체결 BOM 도킹 패널 (`ifx-bom`)**
  - `design.changed` + `design.links_changed` 자동 갱신, 권장 토크 컬럼, 최근 DFM 검증 상태 표시, 행 클릭 시 3D 뷰포트 `select.set` 하이라이트 및 `[선택 규격 수정]` (`forms@0.1` `forms.open`) 즉시 연동을 제공합니다.

### 3. 검증된 핵심 기반 기능
- **이중 상태(Dual-State) 스프링와셔**: 단품 파일은 자유 상태 헬리컬 코일을 유지하고, 어셈블리 조립 시에는 압축 평면 행(`M3_flat`~`M30_flat`)으로 자동 밀착 배치합니다.
- **네이티브 3D 꼭짓점 선택 & 경사면 3D 자동 정렬**: 스케치 원·점, 3D 꼭짓점, 원통 홀 내벽, 카운터보어, 평면, 직선 모서리를 모두 지원합니다.
- **체결 일괄 수정 (`edit-fastener`) & 전역 사용자 프리셋 (`manage-presets`, `user-storage@0.1`)**.

---

## SolidCraft 설치 방법

### 방법 1: URL로 바로 설치 (권장 · 자동 업데이트 연동)
1. SolidCraft에서 **Preferences > Plugins > Install from URL…** 을 클릭합니다.
2. 아래 저장소 주소를 입력하고 **Review package**를 누릅니다:
   ```text
   nihaou/ks-jis-ifx
   ```
3. 권한 확인 창에서 **`file` 명령 그룹**을 승인하고(외부 `.sc` 패밀리 라이브러리를 사용할 경우 `ifx-lib` 폴더 경로 선택), **Install**을 클릭합니다.

### 방법 2: Releases에서 ZIP 다운로드 후 설치
1. [Releases](https://github.com/nihaou/ks-jis-ifx/releases/latest)에서 `ks-jis-ifx-0.5.0.zip`을 다운로드합니다.
2. SolidCraft에서 **Preferences > Plugins > Install plugin…** 으로 ZIP 파일을 선택해 설치합니다.

---

## 선택 사항: 고디테일 `.sc` 패밀리 라이브러리 생성 (`ifx-lib`)

내장 표준품에 없는 KS·JIS 특수 규격과 이중 상태 스프링와셔(`M3_flat`~`M30_flat`)까지 모두 `.sc` 링크 부품으로 사용하려면:

1. 이 저장소를 클론하거나 소스 ZIP을 내려받습니다.
2. `generate_library.bat`을 실행해 원하는 규모를 선택합니다 (`Quick` / `Core` / `Full` / `Washers Only`).
3. SolidCraft **Preferences > Plugins** 설치/갱신 시 `ifx-lib` 읽기 전용 폴더로 생성된 `ifx-lib` 경로를 지정합니다.

---

## 소스에서 빌드 및 테스트

- **요구 도구:** Rust (`wasm32-unknown-unknown` 타깃), `wasm-tools`, Python 3, `solidcraft-cli` (`0.71.0+`)
- **빌드:** `build.bat` 실행 (한글/영문 WASM 컴포넌트 및 설치 ZIP 빌드)
- **검증:**
  ```powershell
  cargo test --lib
  cargo clippy --target wasm32-unknown-unknown -- -D warnings
  cargo clippy --target wasm32-unknown-unknown --features en -- -D warnings
  solidcraft-cli plugin check ks-jis-ifx-0.5.0.zip --json
  ```

---

## 라이선스

[MIT License](LICENSE)
