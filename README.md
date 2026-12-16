# Keyfolio

[소개 페이지](https://leuconoe.github.io/keyfolio/) · [최신 Windows 버전](https://github.com/Leuconoe/keyfolio/releases/latest) · [Windows 자동 빌드](https://github.com/Leuconoe/keyfolio/actions/workflows/windows.yml) · [이슈 목록](https://github.com/Leuconoe/keyfolio/issues)

어떤 키보드에 어떤 스위치를 몇 개 꽂았는지, 서랍에 몇 개가 남았는지 한눈에 확인하는 개인용 키보드 컬렉션 앱입니다. 키보드와 스위치, 키캡 세트, 아티산, 액세서리를 사진과 함께 내 PC에 보관합니다.

![Keyfolio 홈 화면. 소장품 등록과 컬렉션 보기 버튼 아래 다섯 가지 카테고리가 있습니다.](docs/home.png)

## 시작하기

[최신 릴리스](https://github.com/Leuconoe/keyfolio/releases/latest)의 **Assets**에서 `Keyfolio-v…-windows-x64.zip`을 내려받습니다. 압축을 풀고 `keyfolio.exe`를 실행하세요. 공식 빌드는 이슈 접수용 Worker 주소가 설정되어 있습니다.

### 소스에서 실행하기

Windows에서 Rust와 Cargo를 설치한 뒤 `Cargo.toml`이 있는 폴더에서 실행합니다. MSVC 도구 체인을 사용하는 경우 Visual Studio Build Tools의 C++ 데스크톱 개발 구성 요소가 필요합니다.

```powershell
cargo run --locked
```

실행 파일을 만들려면 다음 명령을 사용합니다. 이미지와 글꼴은 실행 파일에 포함됩니다.

```powershell
cargo build --release --locked
.\target\release\keyfolio.exe
```

첫 빌드에는 의존성을 내려받을 인터넷 연결이 필요합니다. 설치 후에는 로그인이나 별도 서버 없이 등록, 검색, 수정과 조회가 가능합니다.

## 첫 소장품 등록하기

**설정 → 기본 설정 → 언어**에서 한국어, English, 简体中文, 繁體中文, Português를 선택할 수 있습니다. 언어는 기기별로 저장되며 기존 소장품과 빌드 기록은 그대로 유지됩니다. 중국어 표시에 Windows의 Microsoft YaHei 또는 Microsoft JhengHei 글꼴을 사용합니다.

1. **소장품 등록**에서 스위치를 고르고 품목명과 보유 수량을 입력합니다. 예를 들어 90개를 한 묶음으로 구매했다면 수량은 90, 총 구매가는 묶음 전체의 결제액입니다.
2. 키보드를 한 대 등록합니다. **스위치 연결 → 기존 재고 연결**을 고르고 앞서 등록한 스위치 67개를 지정합니다.
3. **내 컬렉션 → 스위치**에서 장착한 키보드 이름과 잔여 23개를 확인합니다. 키보드 이름을 클릭하면 읽기 전용 상세 화면이 열립니다. 수정하려면 **수정**을 선택하세요. 다른 키보드로 옮길 때는 기존 장착 수량을 먼저 줄이고 저장합니다.

홈의 카드에는 등록한 **품목 수**가 표시됩니다. 스위치 90개를 한 묶음으로 등록하면 한 품목으로 셉니다. `Ctrl + K`로 품목명, 제조사, 하위 카테고리, 보관 위치와 연결된 품목을 검색할 수 있습니다.

| 분류 | 기록할 수 있는 정보 |
| --- | --- |
| 키보드 | 배열, 하우징, 결합 방식, 보강판, 튜닝, 연결 모드, 장착 키캡과 스위치 |
| 스위치 | 타입, 윤활, 작동압과 바닥압, 키보드별 장착 수량, 잔여 수량 |
| 키캡 세트 | 프로파일, 재질 |
| 아티산 | 작가, 조형, 컬러웨이, 보관함 또는 장착 위치 |
| 액세서리 | 종류, 규격, 색상 |

- **상세 사양 및 튜닝**에서 트라이모드를 선택하면 유선, 2.4G 동글, 블루투스가 함께 선택됩니다.
- **하위 카테고리**에 새 이름을 입력하고 저장하면 같은 분류에서 다시 선택할 수 있습니다. **사용자 항목 추가**로 개별 품목에 필요한 사양을 더할 수 있습니다.
- **구매 내역**에서는 구매가를 입력한 품목만 집계합니다. KRW, USD, CNY 등 세 글자 통화 코드별로 합산하며 환산하지 않습니다. 소수점 아래 네 자리까지 입력할 수 있습니다.

## 빌드와 사진

- **완제 키보드**는 새 키보드 등록 중 **스위치 연결 → 완제 포함 스위치 신규 등록**을 선택합니다. 차례로 스위치 이름과 제조사, 수량을 입력하면 해당 묶음이 새로 등록되고 전량 장착됩니다. 이미 등록한 스위치를 사용하는 경우 **기존 재고 연결**을 사용하세요.
- **키캡 연결**에서 등록한 세트를 고릅니다. **액세서리·비품 연결**은 스테빌라이저, 폼, 보강판 등 실제 장착된 부품과 수량을 관리합니다. 조립 구성이 달라지면 키보드 상세의 **빌드 변경 이력**에 기록됩니다.
- 키보드는 여러 사진을 추가하고 대표 사진을 선택할 수 있습니다. 브라우저에서 이미지를 복사한 다음 등록 화면에서 `Ctrl+V`를 눌러도 됩니다.
- 키보드 상세에서 **공유용 스냅샷**을 누르면 현재 사진과 표시할 사양을 고를 수 있습니다. 마지막 선택을 기기에 저장합니다. 구매가·구매처·보관 위치·메모는 포함되지 않습니다. 품목명과 사진에 개인 정보가 보이지 않는지 미리보기에서 확인하세요.

## KeyLab DB에서 스위치 사양 가져오기

1. **소장품 등록 → 스위치 → KeyLab DB 열기**로 [스위치 목록](https://www.keylabdb.com/en/switches)을 연 뒤 영문 제품 상세 페이지를 선택합니다.
2. 페이지 본문을 클릭한 뒤 `Ctrl+A`, `Ctrl+C`로 전체를 복사합니다.
3. Keyfolio의 **소장품 등록 → 스위치**에서 **복사한 사양 붙여넣기**를 누르거나 `Ctrl+V`를 누릅니다.
4. 이름과 제조사, 타입, 압력 등 빈칸에 채워진 사양을 확인합니다. 수량과 실제 구매가는 직접 입력해 저장합니다.

**제품 사진 포함**을 켜면 Windows 클립보드에 복사된 HTML에서 지원 판매자의 이미지 주소를 찾아 대표 사진을 내려받습니다. 사이트 응답이나 브라우저의 복사 형식에 따라 사진이 누락되면 사진을 우클릭해 **이미지 복사** 후 앱에서 **사진 붙여넣기**를 누르세요. 본문만 오프라인으로 처리하려면 제품 사진 포함을 끄세요.

## 설정과 연결

오른쪽 위 조절 버튼으로 설정을 엽니다. 시작 화면과 새 소장품의 기본 통화를 바꿀 수 있습니다.

| 메뉴 | 사용 방법 |
| --- | --- |
| XLSX · Notion | [Excel 파일 저장과 Notion 연결](docs/notion.md). Notion에는 미리보기 후 수동으로 보냅니다. |
| Google Drive | 데스크톱용 Drive의 개인 폴더를 선택합니다. [수동 백업·복원](docs/drive.md)과 [시작·종료 시 동기화](docs/autosync.md)를 지원합니다. |
| 이슈 리포트 | GitHub 계정 없이 [Cloudflare Worker](docs/cloudflare.md)를 통해 공개 이슈를 만들 수 있습니다. [GitHub에서 작성](https://github.com/Leuconoe/keyfolio/issues/new), 신고서 복사와 파일 저장도 지원합니다. |

로고 옆 **커피 한잔 사주기** 버튼으로 [마플샵 후원 페이지](https://marpple.shop/kr/gamza_chicken/membership/support)를 열 수 있습니다. 창 너비가 좁으면 커피잔 아이콘만 표시됩니다.

## 데이터와 백업

Windows에서는 `%LOCALAPPDATA%\KeyboardsManager\collection.sqlite3`에 품목, 장착 관계와 사진을 저장합니다. 사진은 긴 변이 최대 1,280픽셀인 복사본으로 보관합니다. 원본 사진은 따로 보관하세요.

백업할 때는 앱을 모두 종료한 뒤 저장 폴더를 다른 위치에 복사합니다. 복원할 때도 먼저 앱을 종료하고 현재 폴더를 별도로 보관한 다음 백업한 폴더를 원래 위치에 놓습니다. Git에는 개인 데이터베이스, 참조용 엑셀과 `ref/` 폴더를 포함하지 않습니다.

## 개발

Rust 2024 에디션과 egui/eframe, SQLite를 사용합니다. [요구사항과 이후 검토할 기능](docs/requirements.md)에 기능별 확인 기준을 정리했습니다.

| 파일 | 역할 |
| --- | --- |
| [main.rs](src/main.rs) | 화면 전환, 검색, 목록 및 구매 합계 |
| [home.rs](src/home.rs) | 히어로, 카테고리 카드와 글꼴 |
| [editor.rs](src/editor.rs) | 등록과 수정, 사진, 장착 수량 |
| [model.rs](src/model.rs) · [options.rs](src/options.rs) | 품목, 금액 처리와 사양 선택 목록 |
| [store.rs](src/store.rs) | SQLite 저장과 재고 검증 |
| [switch_import.rs](src/switch_import.rs) | KeyLab DB 복사 본문에서 사양 추출 |
| [i18n.rs](src/i18n.rs) · [locales](locales) | 앱 언어와 번역 문구. 각 행은 한국어, 영어, 중국어 간체, 중국어 번체, 포르투갈어 순으로 `|`로 구분합니다. |

새 언어를 추가할 때는 `Language`의 저장 코드, `ALL`의 표시명, `column()`의 열 번호를 등록하고 각 번역 파일에 열을 추가합니다. 원문의 `{변수}`를 유지하세요. `cargo test i18n`으로 열 개수, 변수 일치, 중복 키를 검사합니다. 사용자 입력, 과거 빌드 기록과 내보내기 열 이름은 번역하지 않습니다.

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

[GitHub Pages 소개 페이지](docs/index.html)는 정적 웹사이트입니다. 앱은 Windows x64에서 테스트했습니다. 웹 앱으로 옮길 때는 egui의 WebRunner와 함께 저장소, 파일 처리, 클립보드 및 외부 요청을 브라우저용으로 분리해야 합니다.

개발은 `develop`에서 진행합니다. `main`에 병합하면 Windows에서 검사와 테스트를 거쳐 GitHub Releases에 ZIP과 SHA-256 체크섬을 게시합니다. `main`에 직접 푸시해도 같은 작업이 실행됩니다. 첫 릴리스 태그는 `Cargo.toml`의 버전으로 정하고, 같은 버전의 후속 빌드에는 `-build.실행번호`를 붙입니다. 소개 페이지 파일이 바뀌면 Pages도 자동 배포합니다. Worker는 별도 배포하며 토큰은 Cloudflare Secret으로만 관리합니다.

테스트는 로컬에서 실행하며 실제 외부 서비스에 데이터를 보내지 않습니다.

화면에 사용된 [Pretendard](https://github.com/orioncactus/pretendard) 글꼴은 [SIL Open Font License 1.1](assets/Pretendard-LICENSE.txt)을 따릅니다. 홈과 카테고리의 제품 이미지는 이 프로젝트용으로 생성한 예시입니다.
