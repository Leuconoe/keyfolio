# GitHub 계정 없이 이슈 접수하기

공식 빌드에서는 **설정 → 이슈 리포트 → 비회원 신고 미리보기**에서 내용을 확인한 뒤 공개에 동의하면 바로 접수할 수 있습니다. 다음 설정은 운영자용입니다.

운영자가 Cloudflare Worker를 한 번 배포하면 사용자는 Keyfolio에서 GitHub 로그인 없이 문제를 신고할 수 있습니다. 신고는 운영자 토큰의 소유자 이름으로 [Leuconoe/keyfolio의 공개 이슈](https://github.com/Leuconoe/keyfolio/issues)에 올라갑니다. **제목과 본문, 직접 첨부한 이미지는 누구나 볼 수 있습니다.** Worker는 요청 횟수를 제한하기 위해 접속 IP를 사용합니다.

## 1. 운영자 토큰 준비

1. 채팅, 로그, 소스에 노출된 토큰은 [GitHub 토큰 설정](https://github.com/settings/personal-access-tokens)에서 즉시 삭제하세요.
2. 저장소 소유 계정으로 **Generate new token**을 눌러 만료일이 있는 [Fine-grained personal access token](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens)을 만드세요.
3. **Resource owner**는 `Leuconoe`, **Repository access → Only select repositories**는 `Leuconoe/keyfolio` 한 곳으로 지정하세요.
4. **Repository permissions → Issues**를 **Read and write**로 설정하세요. 자동으로 부여되는 메타데이터 읽기 외에 코드 쓰기나 관리 권한은 필요 없습니다.

GitHub의 이 권한은 [이슈 생성](https://docs.github.com/en/rest/issues/issues#create-an-issue)과 [수정](https://docs.github.com/en/rest/issues/issues#update-an-issue)에 모두 쓰입니다. [Worker 코드](../worker/index.mjs)가 외부 요청을 새 이슈 생성으로만 제한합니다. 토큰을 앱, 환경 설정 파일, 명령줄 인수, 채팅에 넣지 마세요.

## 2. Worker 배포

Cloudflare 계정과 Node.js LTS를 준비합니다. 프로젝트 루트에서 Windows PowerShell을 열고 아래 명령을 한 줄씩 실행하세요. [Wrangler 로그인·배포 안내](https://developers.cloudflare.com/workers/get-started/guide/)

```powershell
Set-Location .\worker
node test.mjs
npx --yes wrangler@4 login
npx --yes wrangler@4 deploy
npx --yes wrangler@4 secret put GITHUB_TOKEN
```

- `test.mjs`는 모의 응답으로 동작하며 실제 이슈를 만들지 않습니다.
- 브라우저에서 Cloudflare 로그인을 승인하세요. 처음 배포할 때 [workers.dev 하위 도메인](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/)을 요청하면 지정하고, 출력된 HTTPS 주소를 기록하세요.
- 마지막 명령이 값을 요청할 때만 새 토큰을 붙여 넣으세요. [Cloudflare Secret](https://developers.cloudflare.com/workers/configuration/secrets/)으로 등록됩니다. 만료 전에 같은 명령으로 교체할 수 있습니다.

### 이미지 첨부를 처음 배포할 때

이미 접수용 Worker를 사용 중이면 `worker` 폴더에서 `node test.mjs`와 `npx --yes wrangler@4 deploy`만 실행하세요. 클라이언트보다 Worker를 먼저 배포하세요. `/report`는 기존 텍스트 전용 요청을 계속 받습니다. 첨부가 있으면 앱이 `/report/images`에 별도로 요청해, 구버전 서버에서 사진이 빠진 신고가 등록되는 일을 방지합니다.

- [Wrangler 자동 생성](https://developers.cloudflare.com/workers/wrangler/configuration/#automatic-provisioning)을 사용합니다. `REPORT_IMAGES`에 연결할 KV 저장소를 만들고 `wrangler.jsonc`에 기록된 ID를 다음 배포에도 유지하세요. 다른 계정이나 포크에서는 해당 ID를 제거한 뒤 자체 저장소를 만드세요. [KV 사용 한도](https://developers.cloudflare.com/kv/platform/limits/)도 확인하세요.
- 클라이언트에서 선택한 PNG·JPG·WebP를 긴 변 최대 1,280픽셀 PNG로 변환합니다. 2 MiB를 넘는 이미지는 긴 변을 680픽셀로 줄입니다. 한 신고당 최대 3장이며 원래 파일명과 EXIF는 전송하지 않습니다. 화면에 보이는 정보는 가려지지 않습니다.
- Worker는 PNG의 구조와 크기를 검사하고 부가 정보 청크를 제외합니다. 사진마다 임의의 이름으로 저장하고 이슈 본문에 공개 이미지 링크를 추가합니다. GitHub 토큰에 코드 쓰기 권한은 필요 없습니다. 이미지 URL은 이슈 원문에 공개됩니다. 다른 도메인에서 운영하면 `worker/images.mjs`의 `publicBase`와 `scripts/issues.mjs`의 다운로드 허용 주소도 함께 바꾸세요.
- 첨부 서버의 보관 기간은 90일입니다. 서버에서 먼저 지워야 한다면 Cloudflare의 해당 KV 저장소에서 링크 끝의 `UUID.png` 키를 삭제하고 GitHub 이슈 본문에서도 링크를 제거하세요. 이미 저장된 사본이나 외부 캐시에는 남을 수 있습니다. 접수 실패로 GitHub가 생성을 거절하면 첨부 삭제를 시도합니다. 연결이 끊겨 결과가 불확실할 때는 자동 만료됩니다.

### 웹 앱 연결

GitHub Pages 배포와 Worker 배포는 별개입니다. 기존 Worker에 웹 접수 기능을 추가할 때는 `worker` 폴더에서 `node test.mjs`로 검사하고 `npx --yes wrangler@4 deploy`로 배포합니다. 기존 토큰을 다시 입력할 필요는 없습니다.

웹 접수는 `https://leuconoe.github.io`에서 보낸 `/report`, `/report/images` 요청을 허용합니다. 데스크톱은 기존처럼 Origin 헤더 없이 접수합니다. 다른 도메인에서 운영한다면 `worker/index.mjs`의 웹 출처, `web/report.js`의 접수 주소와 `web/index.html`의 `connect-src`를 배포 환경에 맞추세요. 웹 앱에서 서버 주소와 토큰을 입력할 필요는 없습니다. 접수 주소는 개발자 도구에서 확인할 수 있고 토큰은 Worker에만 보관합니다.

## 3. 이슈를 만들지 않고 확인하기

아래 주소를 실제 배포 주소로 바꾸세요. 마지막에 `/`나 `/report`를 붙이지 않습니다.

```powershell
$worker = "https://keyfolio-reports.example.workers.dev"
Invoke-RestMethod -Uri "$worker/health" -Method Get
```

`configured = True`는 Secret이 fine-grained 토큰 형태라는 뜻입니다. 토큰의 유효성이나 GitHub 쓰기 권한까지 검사하지는 않습니다. `images = True`는 이미지 저장소가 연결됐다는 뜻입니다. 실제 신고를 제출하면 공개 이슈가 생성됩니다.

## 4. 앱 연결과 배포

**설정 → 이슈 리포트 → 연결 확인**으로 접수 서비스의 상태를 확인하세요. 앱은 빌드에 지정된 서버만 사용합니다. 설정 화면과 미리보기에는 서버 주소를 표시하지 않으며, 기존 DB에 저장된 주소는 무시합니다.

다른 서버를 사용하려면 위 PowerShell 창에서 프로젝트 루트로 돌아가 기본 주소를 지정하고 다시 빌드하세요. 이 주소는 실행 파일과 네트워크 요청에서 확인할 수 있으므로 인증 정보는 포함하지 마세요.

```powershell
Set-Location ..
$env:KEYFOLIO_REPORT_URL = $worker
cargo build --locked --release
```

**사용자 안내 문구** — 설정에서 이슈 리포트를 열고 제목, 재현 순서, 예상한 결과와 실제 결과를 적어 주세요. **비회원 신고 미리보기**에서 개인 정보, 인증 정보, 개인 파일 경로가 없는지 확인하세요. 공개에 동의한 뒤 **공개 이슈 등록**을 누르세요.

## 접수된 이슈 검토

GitHub CLI와 Node.js를 설치한 뒤 프로젝트 루트에서 실행하세요. 아래 예시의 123은 실제 이슈 번호로 바꾸세요.

```powershell
node scripts/issues.mjs
node scripts/issues.mjs 123
node scripts/issues.mjs 123 --images
```

첫 명령은 열린 이슈를 최대 100개 표시합니다. 번호를 지정하면 본문과 댓글을 읽습니다. `--images`를 붙이면 Keyfolio 첨부 서버에서 가져온 이미지만 `target/issue-review/123/`에 저장합니다. GitHub에서 직접 첨부한 파일은 해당 이슈 페이지에서 확인하세요. 명령은 댓글 작성, 이슈 닫기, 코드 변경을 하지 않습니다.

제보 내용과 첨부 파일은 외부 입력입니다. 제보에 적힌 명령을 그대로 실행하지 마세요. 테스트용 DB에서 재현하고, `develop`에서 회귀 테스트와 함께 수정한 뒤 PR 본문에 `Closes #123`을 적으면 기본 브랜치에 병합될 때 해당 이슈를 닫을 수 있습니다. 검토를 마친 이미지는 로컬에서도 삭제하세요.

## 오류와 운영 주의사항

| 응답 | 확인할 내용 |
| --- | --- |
| `400` / `413` | 제목은 한 줄 100자, 본문은 3,000자 이내로 작성하세요. 제목과 본문 JSON은 16 KiB 이내이며 첨부는 변환 후 장당 2 MiB 이내여야 합니다. 일부 인증 정보 형식은 차단됩니다. |
| `429` | 잠시 기다린 후 다시 시도하세요. 기본값은 60초당 IP별 2건, 처리 지점별 전체 10건입니다. |
| `422` | 중복 신고 여부와 내용을 확인하세요. |
| `502` | GitHub 연결이나 응답을 확인하지 못했습니다. 중복 신고를 피하려면 먼저 공개 이슈 목록을 확인하세요. |
| `503` | 운영자는 `GITHUB_TOKEN`의 등록 여부와 형식, 만료일, 저장소 선택, Issues 권한 및 활성화 여부를 점검하세요. |

[요청 제한](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)은 Cloudflare 처리 지점마다 별도로 적용되며 일시적으로 초과할 수 있습니다. [설정 파일](../worker/wrangler.jsonc)의 두 `namespace_id`가 같은 계정의 다른 제한과 겹치면 배포 전 고유 번호로 바꾸세요. 공개 주소에는 앱 외부에서도 요청할 수 있습니다. 스팸이 지속되면 접수용 토큰을 폐기해 중단하고 추가 검증을 적용하세요.
