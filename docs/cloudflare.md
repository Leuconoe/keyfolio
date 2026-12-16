# GitHub 계정 없이 이슈 접수하기

공식 빌드에는 `https://keyfolio-reports.n-leuconoe.workers.dev`가 설정되어 있습니다. 사용자는 **설정 → 이슈 리포트 → 비회원 신고 미리보기**에서 내용을 확인한 뒤 공개에 동의하면 바로 접수할 수 있습니다. 다음 설정은 운영자용입니다.

운영자가 Cloudflare Worker를 한 번 배포하면 사용자는 Keyfolio에서 GitHub 로그인 없이 문제를 신고할 수 있습니다. 신고는 운영자 토큰의 소유자 이름으로 [Leuconoe/keyfolio의 공개 이슈](https://github.com/Leuconoe/keyfolio/issues)에 올라갑니다. **제목과 본문은 누구나 읽을 수 있습니다.** Worker는 요청 횟수를 제한하기 위해 접속 IP를 사용합니다.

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

## 3. 이슈를 만들지 않고 확인하기

아래 주소를 실제 배포 주소로 바꾸세요. 마지막에 `/`나 `/report`를 붙이지 않습니다.

```powershell
$worker = "https://keyfolio-reports.example.workers.dev"
Invoke-RestMethod -Uri "$worker/health" -Method Get
```

`configured = True`는 Secret이 fine-grained 토큰 형태라는 뜻입니다. 토큰의 유효성이나 GitHub 쓰기 권한까지 검사하지는 않습니다. 실제 신고를 제출하면 공개 이슈가 생성됩니다.

## 4. 앱 연결과 배포

개인 PC에서는 **설정 → 이슈 리포트 → Worker 주소**에 기본 주소만 입력한 다음 **연결 확인**을 누르고 설정을 저장하세요. 앱이 접수할 때 `/report`를 붙입니다. 다른 사용자에게도 앱과 기본 주소만 전달하면 됩니다.

배포 파일에 주소를 미리 넣으려면 위 PowerShell 창에서 프로젝트 루트로 돌아가 다시 빌드하세요. 이 변수에는 공개 URL만 넣습니다.

```powershell
Set-Location ..
$env:KEYFOLIO_REPORT_URL = $worker
cargo build --locked --release
```

**사용자 안내 문구** — 설정에서 이슈 리포트를 열고 제목, 재현 순서, 예상한 결과와 실제 결과를 적어 주세요. **비회원 신고 미리보기**에서 개인 정보, 인증 정보, 개인 파일 경로가 없는지 확인하세요. 공개에 동의한 뒤 **공개 이슈 등록**을 누르세요.

## 오류와 운영 주의사항

| 응답 | 확인할 내용 |
| --- | --- |
| `400` / `413` | 제목은 한 줄 100자, 본문은 3,000자 이내로 작성하세요. 전체 요청은 16 KiB 이내여야 합니다. 일부 인증 정보 형식은 차단됩니다. |
| `429` | 잠시 기다린 후 다시 시도하세요. 기본값은 60초당 IP별 2건, 처리 지점별 전체 10건입니다. |
| `422` | 중복 신고 여부와 내용을 확인하세요. |
| `502` | GitHub 연결이나 응답을 확인하지 못했습니다. 중복 신고를 피하려면 먼저 공개 이슈 목록을 확인하세요. |
| `503` | 운영자는 `GITHUB_TOKEN`의 등록 여부와 형식, 만료일, 저장소 선택, Issues 권한 및 활성화 여부를 점검하세요. |

[요청 제한](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)은 Cloudflare 처리 지점마다 별도로 적용되며 일시적으로 초과할 수 있습니다. [설정 파일](../worker/wrangler.jsonc)의 두 `namespace_id`가 같은 계정의 다른 제한과 겹치면 배포 전 고유 번호로 바꾸세요. 공개 주소에는 앱 외부에서도 요청할 수 있습니다. 스팸이 지속되면 접수용 토큰을 폐기해 중단하고 추가 검증을 적용하세요.
