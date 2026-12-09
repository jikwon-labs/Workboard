# GitHub 연동 (Slack 의 GitHub 앱 방식)

채널에서 `/github subscribe owner/repo` 를 치면 그 저장소의 풀 리퀘스트와 이슈가 채널에 올라온다. GitHub App 하나를 서버에 연결해 두고 조직에 설치하면, 저장소마다 workflow 파일이나 secret 을 둘 필요가 없다. 코드는 `server/src/github.rs`(서버), `src/app/github.rs`(앱 창), `src/app/apps.rs`(앱 추가).

## 동작

- **올라오는 것:** 구독은 기능(feature) 단위로 켠다. 기능 이름 없이 구독하면 `pulls` 와 `issues` 가 켜지고, `reviews` 는 이름을 붙여야 켜진다(Slack 의 GitHub 앱과 같은 방식).
  - `pulls`(기본): 풀 리퀘스트 생성, 머지, 머지 없이 닫힘 세 가지. draft 로 열린 PR 은 리뷰 준비가 될 때 "생성" 으로 한 번 올라오고, 리뷰 준비 전에 닫힌 draft 는 올리지 않는다. 다시 열림은 올리지 않는다.
  - `issues`(기본): 이슈 생성, 닫힘.
  - `reviews`(따로 켬): 리뷰 제출 중 승인, 변경 요청, 내용이 있는 댓글 리뷰. 줄 댓글에 단 답글처럼 내용 없는 댓글 리뷰는 올리지 않는다.
- **모양:** 메시지는 GitHub 마크 아이콘 아래 Slack 의 GitHub 앱처럼 카드로 보인다. 왼쪽 색 막대(생성 초록, 머지·끝난 이슈 보라, 머지 없이 닫힌 PR 빨강), "풀 리퀘스트 생성 · 누구", 링크인 `#번호 제목`, 생성일 때 설명 앞부분(300자), 저장소 이름. 서버가 메시지에 `github` 카드(kind, item, repo, number, title, url, by, body)를 붙이고, 카드를 모르는 예전 앱은 함께 저장된 글자를 보여 준다.
- **누가:** 소유자·관리자가 GitHub 를 연결하고 채널을 구독·해지한다. 채널을 볼 수 있는 사람은 누구나 `/github subscribe list` 로 구독 목록을 본다. 알림 메시지는 구독한 사람 이름으로, "GitHub" 라는 이름 아래 올라간다. 문구는 구독한 사람의 앱 언어(한국어·영어)를 따른다.
- **명령:** `/github subscribe owner/repo`(github.com 주소도 된다), `/github subscribe owner/repo reviews`(리뷰 더 켜기, 이미 켠 기능은 그대로), `/github unsubscribe owner/repo`(구독 끊기), `/github unsubscribe owner/repo issues`(그 기능만 끄기, 남은 기능이 없으면 구독도 끊긴다), `/github subscribe list`. 앱 추가 > GitHub 창에서도 구독 목록을 보고 해지할 수 있다.
- **이미 만든 구독:** 이슈가 기본값이 되기 전에 만든 구독(`pulls` 하나)은 서버가 새 버전으로 처음 시작할 때 한 번 `pulls, issues` 로 바뀐다. 머지·닫힘은 `pulls` 에 들어 있어 따로 할 일이 없다. 리뷰는 기본값이 아니므로 받으려면 채널에서 `/github subscribe owner/repo reviews` 를 친다. 새 버전 이후 `pulls` 만 골라 만든 구독은 다시 바뀌지 않는다.
- **어느 워크스페이스에 가는가:** 소유자·관리자가 앱 추가 > GitHub > "GitHub 연결" 을 누르면 브라우저에서 GitHub 로그인이 열린다. 돌아오면 서버가 그 사람의 GitHub 권한으로 "이 사람이 볼 수 있는 App 설치(조직)와 그 안의 저장소" 를 물어 워크스페이스에 적어 둔다(토큰은 바로 버린다). 구독은 이 목록에 있는 저장소만 된다. GitHub 이벤트는 그 설치를 연결한 워크스페이스의, 그 저장소를 구독한 채널에만 올라간다. 그래서 설치하지 않은 저장소, 연결한 사람이 볼 수 없는 저장소, 다른 워크스페이스가 연결한 조직의 저장소는 구독할 수 없고 알림도 오지 않는다.
- **서명:** `POST /github/events` 는 `X-Hub-Signature-256`(본문을 webhook secret 으로 HMAC-SHA256)이 맞을 때만 받는다. 틀리거나 없으면 401.
- **설치 해제:** 조직에서 App 을 지우면(`installation` deleted) 그 설치와 구독이 모든 워크스페이스에서 지워진다. 설치에서 저장소를 빼면(`installation_repositories` removed) 그 저장소 구독도 지워진다. 저장소를 새로 더했으면 "GitHub 연결" 을 다시 눌러 목록을 새로 받는다.
- **알아 둘 한계:** "GitHub 연결" 링크는 10분 동안 한 번만 쓰이고, 그 링크를 만든 워크스페이스에 연결된다. 링크를 다른 사람에게 보내 그 사람이 열면 그 사람의 GitHub 조직이 링크를 만든 워크스페이스에 연결된다(완료 페이지에 워크스페이스 이름이 나온다). 연결 링크는 남에게 보내지 않는다.
- **설정이 없는 서버:** `github.json` 이 없으면 `/github/events` 는 503, `/github/callback` 은 "설정되지 않음" 페이지를 내고, `/github` 명령은 목록에 나오지 않는다. 다른 기능에는 영향이 없다.

## 주인이 할 설정

순서대로 한다. secret 값은 레포·채팅·로그에 두지 않는다.

### 1. GitHub App 만들기

chagok-teams 조직 페이지 > Settings > Developer settings > GitHub Apps > **New GitHub App** (조직 소유로 만들면 그 조직에 바로 설치할 수 있다).

| 항목 | 값 |
|---|---|
| GitHub App name | 아무 이름(예: `Workboard Chagok`). 만든 뒤 공개 주소 `https://github.com/apps/<slug>` 의 `<slug>` 를 적어 둔다 |
| Homepage URL | `https://wb.wlrnjs.xyz` |
| Callback URL | `https://wb.wlrnjs.xyz/github/callback` |
| Expire user authorization tokens | 켜 둔다(서버는 토큰을 한 번 쓰고 버린다) |
| Request user authorization (OAuth) during installation | **켠다.** 설치를 마치면 GitHub 가 Callback URL 로 돌려보내 바로 연결된다 |
| Enable Device Flow | 끈다 |
| Setup URL | 비워 둔다(위를 켜면 쓰지 않는다) |
| Webhook > Active | 켠다 |
| Webhook URL | `https://wb.wlrnjs.xyz/github/events` |
| Webhook secret | 새로 만든 긴 무작위 값. 예: 터미널에서 `openssl rand -hex 32` |
| Repository permissions | **Pull requests: Read-only**, **Issues: Read-only**, Metadata: Read-only(기본, 필수). 나머지는 No access |
| Organization / Account permissions | 모두 No access |
| Subscribe to events | **Pull request**, **Pull request review**, **Issues** 세 개. 설치·저장소 변경 이벤트는 GitHub App 에 저절로 온다. 리뷰는 채널에서 `reviews` 를 켠 곳에만 올라가지만, 이벤트는 켜 두어야 켤 수 있다 |
| Where can this GitHub App be installed? | Only on this account. 다른 조직(예: jikwon-labs)에도 쓸 거면 Any account. 누가 설치해도 그 사람이 Workboard 에서 연결하기 전에는 아무 워크스페이스에도 알림이 가지 않는다 |

만든 뒤 App 의 General 페이지에서:
- **Client ID** 를 적어 둔다.
- **Client secrets > Generate a new client secret** 을 눌러 나온 값을 적어 둔다(한 번만 보인다).
- Private key 는 만들지 않아도 된다(서버가 쓰지 않는다).

### 2. 조직에 설치

App 페이지 > **Install App** > chagok-teams > 알림을 받을 저장소를 고른다(All 또는 Only select). 설치를 마치면 `https://wb.wlrnjs.xyz/github/callback` 으로 돌아오는데, 아직 Workboard 에서 시작한 연결이 아니므로 "이미 쓰였거나 오래된 링크" 페이지가 나와도 정상이다. 4단계에서 연결한다.

### 3. Mac mini 에 설정 파일 두기

데이터 폴더 `~/Library/Application Support/WorkboardServer/` 에 `github.json` 을 만들고 권한을 600 으로 한다.

```json
{
  "app_slug": "<1단계의 slug>",
  "client_id": "<Client ID>",
  "client_secret": "<Client secret>",
  "webhook_secret": "<Webhook secret>"
}
```

```sh
chmod 600 ~/Library/Application\ Support/WorkboardServer/github.json
launchctl kickstart -k gui/$(id -u)/com.jikwon-labs.workboard-server
```

서버 로그 `~/Library/Logs/workboard-server.log` 시작 부분에 `GitHub on (app <slug>)` 가 나오면 된다. `GitHub off: ...` 면 이유가 같이 찍힌다. 서버는 이 파일을 시작할 때 한 번 읽으므로 고친 뒤에는 위 kickstart 로 다시 시작한다.

확인: GitHub App 설정 > Advanced > Recent Deliveries 에서 ping 을 **Redeliver** 하면 응답 코드가 200 이어야 한다. 401 이면 webhook secret 이 서로 다르다.

### 4. 워크스페이스에 연결하고 구독

1. 앱(이 기능이 들어간 버전)에서 소유자나 관리자가 왼쪽 앱 옆 "+" > 앱 추가 > **GitHub** > **GitHub 연결**.
2. 브라우저에서 GitHub 로그인과 권한 허용을 하면 "Connected to <워크스페이스>: chagok-teams (저장소 수)" 페이지가 나온다. 앱의 GitHub 창에 연결된 계정이 보인다.
3. 알림을 받을 채널에서 `/github subscribe chagok-teams/<저장소>`. "구독했습니다" 메시지가 채널에 올라온다.
4. 그 저장소에 PR 을 열어 채널에 "풀 리퀘스트 열림" 이 올라오는지 본다. 이슈를 열면 "이슈 열림" 이 올라온다.
5. 리뷰도 받을 채널에서는 `/github subscribe chagok-teams/<저장소> reviews`.

### 이미 App 을 만들었다면 더 켤 것

이슈와 리뷰가 들어가기 전 문서대로(Pull requests 권한, Pull request 이벤트만) App 을 만들었다면:

1. App 설정 > **Permissions & events** > Repository permissions 에서 **Issues: Read-only** 로 바꾼다.
2. 같은 화면 Subscribe to events 에서 **Issues** 와 **Pull request review** 를 켜고 Save changes.
3. 권한이 늘면 GitHub 가 설치한 조직 관리자에게 승인을 묻는다. 조직 Settings > GitHub Apps > 그 App > **Review request** 에서 새 권한을 승인한다. 승인 전에는 이슈 이벤트가 오지 않는다.
4. 서버 설정(`github.json`)과 워크스페이스 연결은 그대로 둔다. 다시 연결할 필요가 없다.

## 다음에 더할 것

- **배포 상태(Vercel 등의 deployment_status):** `FEATURES` 에 `deployments` 를 더하고 `note_of` 에 `"deployment_status"` 갈래를 더하면 된다. GitHub App 에 Deployments: Read-only 권한과 Deployment status 이벤트를 켜야 한다.
