# SolidCraft KS·JIS 지능형 체결 (IFX)

Creo IFX 스타일의 **SolidCraft용 KS·JIS 표준 체결(볼트·와셔·너트·카운터보어/탭 홀 가공) 플러그인**입니다.

- **최신 버전:** `v0.2.0`
- **지원 호스트:** SolidCraft `0.61.0` 이상 (`craft:plugin@0.2.0`)
- **자동 업데이트:** SolidCraft `Preferences > Plugins`에서 새 릴리스 자동 감지 지원 (`updates.github: nihaou/ks-jis-ifx`)

---

## 주요 기능

- **3D 홀/면 자동 인식 및 일괄 체결 (`make-fastener`)**
  - 스케치 원·점, 원형 모서리, 원통 내벽, 카운터보어/평면을 선택해 호칭 지름·축 방향·체결 두께를 자동 계산하고 여러 홀에 일괄 배치합니다.
  - 11종 볼트 머리(육각, 플랜지, 렌치, 버튼, 저두, 극저두, 팬, 트러스, 접시, 멈춤나사, 아이볼트), 평/스프링와셔, 1종/3종/나일록 너트 지원.
  - 네이티브 `solid.hole` 기반 관통 홀·블라인드 탭 홀(118° 드릴 팁)·카운터보어 자동 가공.
- **이중 상태(Dual-State) 스프링와셔**
  - 단품 파일(`washers/spring_jis_b1251.sc`)의 기본 행(`M3`~`M30`)은 자유 상태 3D 헬리컬 코일을 유지하면서, 어셈블리에 조립될 때만 압축 평면 행(`M3_flat`~`M30_flat`, 정확히 `sw_t` 밀착 + 모따기·사선 절개)을 자동 배치합니다.
  - `ifx-lib` 미연결/구버전 환경에서도 평탄 분할 링 파라메트릭으로 자동 폴백합니다.
- **체결 일괄 수정 (`edit-fastener`) & 프리셋 관리 (`manage-presets`)**
  - 이미 배치된 체결 부품을 선택해 규격·길이·와셔·너트·방향을 일괄 수정하고, PC 전역 사용자 프리셋 슬롯(1~5)을 저장/불러오기 할 수 있습니다.
- **SolidCraft v0.61.0 네이티브 연동 (`v0.2.0`)**
  - **도면 Parts List(부품표) & 표제란 자동 연동**: 생성되는 모든 볼트·와셔·너트에 표준 `part_number`(예: `JIS-B1176-M8x30`, `JIS-B1251-SW-M8`), `description`, `properties`(규격·재질·표면처리)를 자동 기록해 도면 Parts List 배치 시 규격·수량이 즉시 집계됩니다.
  - **동적 프리셋 드롭다운 (`x-solidcraft-choices: "hook"`)**: `user-storage`에 저장한 사용자 프리셋의 실제 이름과 규격 요약이 체결/프리셋 관리 드롭다운에 실시간 표시됩니다.
  - **네이티브 길이 수식 입력 (`unit: "mm"`)**: 체결 두께·볼트 길이·카운터보어 여유 입력란에서 설계 단위 변환과 수식 입력(`12+8`, `1/4 in`)을 지원합니다.
  - **통합 리본 드롭다운 (`ribbon_groups`)**: 체결·체결 수정·프리셋 관리 3종을 Model 리본의 단일 `KS·JIS 체결 (IFX)` 드롭다운으로 깔끔하게 정리했습니다.
- **실시간 체결 BOM 도킹 패널 (`ifx-bom`)**
  - 활성 어셈블리의 IFX 체결 부품을 규격·강종별로 실시간 집계하는 도킹 패널(`ui@0.1` + `design@0.1`)을 제공합니다.
- **하이브리드 부품 공급 + `.sc` 패밀리 테이블 생성기 (`tools/generate_ifx_library.py`)**
  - SolidCraft 내장 표준 부품(`parts.insert`), 외부 `.sc` 패밀리 테이블(`ifx-lib`, `reuse: true`), 공유 파라메트릭 5가지 모드를 지원합니다.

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
1. [Releases](https://github.com/nihaou/ks-jis-ifx/releases/latest)에서 `ks-jis-ifx-0.2.0.zip`을 다운로드합니다.
2. SolidCraft에서 **Preferences > Plugins > Install plugin…** 으로 ZIP 파일을 선택해 설치합니다.

---

## 선택 사항: 고디테일 `.sc` 패밀리 라이브러리 생성 (`ifx-lib`)

내장 표준품에 없는 KS·JIS 특수 규격(플랜지·저두·극저두·트러스·아이볼트 등)과 이중 상태 스프링와셔(`M3_flat`~`M30_flat`)까지 모두 `.sc` 링크 부품으로 사용하려면:

1. 이 저장소를 클론하거나 소스 ZIP을 내려받습니다.
2. `generate_library.bat`을 실행해 원하는 규모를 선택합니다:
   - `[1] Quick` (M3–M12, 40파일)
   - `[2] Core` (M3–M16, 93파일)
   - `[3] Full` (M3–M30, 126파일)
   - `[4] Washers Only` (기존 `ifx-lib`의 와셔 2종만 빠르게 갱신)
3. SolidCraft **Preferences > Plugins** 설치/갱신 시 `ifx-lib` 읽기 전용 폴더로 생성된 `ifx-lib` 경로를 지정합니다.

---

## 소스에서 빌드 및 테스트

- **요구 도구:** Rust (`wasm32-unknown-unknown` 타깃), `wasm-tools`, Python 3, `solidcraft-cli`
- **빌드:** `build.bat` 실행 (한글/영문 WASM 컴포넌트 및 설치 ZIP 빌드)
- **검증:**
  ```powershell
  cargo test --lib
  cargo clippy --target wasm32-unknown-unknown -- -D warnings
  solidcraft-cli plugin check ks-jis-ifx-0.2.0.zip --json
  solidcraft-cli plugin test . --json --require-cases
  ```

---

## 라이선스

[MIT License](LICENSE)
