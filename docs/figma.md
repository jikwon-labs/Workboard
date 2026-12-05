# Figma 댓글 연동

채널에서 `/figma subscribe <파일 주소>` 를 치면 그 Figma 파일의 새 댓글(답글 포함)이 멘션된 사람과 함께 채널에 올라온다. 파일 수정, 버전 저장, 라이브러리 게시, Dev Mode 알림은 올리지 않는다. 코드는 `server/src/figma.rs`(서버), `src/app/figma.rs`(앱 창), `src/app/apps.rs`(앱 추가). GitHub 연동(`docs/github.md`)과 같은 모양이다.

## 동작

- **올라오는 것:** 구독한 파일의 새 댓글과 답글. 메시지에 쓴 사람, 내용(멘션은 `@이름`), 멘션된 사람 목록, "Figma에서 열기" 링크가 들어간다. `/figma subscribe <파일 주소> mentions` 로 구독하면 멘션이 있는 댓글만 온다.
- **누가:** 소유자·관리자가 자기 Figma 계정을 연결하고(앱 추가 > Figma > Figma 연결) 채널을 구독·해지한다. 채널을 볼 수 있는 사람은 누구나 `/figma subscribe list` 로 구독 목록을 본다. 알림은 구독한 사람 이름으로 "Figma" 라는 이름 아래, 구독한 사람의 앱 언어로 올라간다.
- **명령:** `/figma subscribe <파일 주소>`(figma.com/design/..., /file/..., /board/... 주소나 파일 키), `/figma subscribe <파일 주소> mentions`, `/figma unsubscribe <파일 주소>`, `/figma subscribe list`. 앱 추가 > Figma 창에서도 목록을 보고 해지할 수 있다.
- **권한:** 구독할 때 서버가 구독하는 사람의 Figma 계정으로 파일을 열어 보고(열 수 없으면 거절), 그 계정으로 파일에 댓글 웹훅을 만든다. Figma 는 파일에 **Can edit** 권한이 있는 사람만 웹훅을 만들게 하므로, 보기 권한만 있는 파일은 구독할 수 없다. 같은 워크스페이스에서 이미 다른 채널이 구독한 파일은 그 웹훅을 같이 쓴다(이때도 파일을 열 수 있는지는 확인한다).
- **요청 확인:** Figma 는 서명을 붙이지 않는다. 서버는 웹훅마다 다른 무작위 passcode 를 만들어 두고, `POST /figma/events` 본문의 `webhook_id` 와 `passcode` 가 그 워크스페이스에 저장된 것과 맞을 때만 받는다. 맞지 않거나 모르는 웹훅이면 400 으로 답한다(Figma 문서상 400 을 받으면 그 웹훅을 멈춘다). 그래서 다른 워크스페이스의 웹훅이나 지어낸 요청은 아무 채널에도 올라가지 않는다.
- **토큰:** 연결한 Figma 계정의 access/refresh 토큰은 그 워크스페이스의 `server.json` 에만 있고 앱에는 보내지 않는다. access 토큰이 만료되면 구독·해지할 때 refresh 로 새로 받는다. "연결 해제" 를 누르면 토큰을 지운다(이미 만든 웹훅은 채널이 해지할 때까지 계속 온다).
- **해지:** 마지막 채널이 해지하면 서버가 Figma 의 웹훅도 지운다. 지우지 못해도(계정 연결이 끊긴 경우 등) 다음 이벤트에 400 으로 답해 Figma 가 멈춘다.
- **설정이 없는 서버:** `figma.json` 이 없으면 `/figma/events` 는 503, `/figma/callback` 은 "설정되지 않음" 페이지를 내고, `/figma` 명령은 목록에 나오지 않는다. 다른 기능에는 영향이 없다.

## 요금제와 권한 조건 (Figma 공식 문서, 2026-12-05 확인)

- 웹훅 API: developers.figma.com/docs/rest-api/webhooks-endpoints. 파일 단위 웹훅 한도는 Professional 150, Organization 300, Enterprise 600개로 적혀 있고 **Starter(무료)는 언급이 없다.** 무료 플랜에서는 파일 웹훅을 만들지 못할 수 있다. 구독할 때 "Figma가 그 파일에 댓글 알림을 만들게 해 주지 않았습니다" 가 나오면 플랜이나 편집 권한을 확인한다.
- 파일마다 웹훅은 최대 3개. 이 서버는 워크스페이스마다 파일 하나에 웹훅 하나를 쓴다.
- 웹훅 API 호출은 View/Collab 좌석이면 분당 5번까지다. 구독·해지 때만 부르므로 보통 문제없다.
- OAuth 앱은 **private** 으로 게시하면 Figma 심사 없이 그 앱을 연결한 팀·조직 사람들이 쓸 수 있다. Draft 상태로는 만든 사람 말고는 못 쓴다. access 토큰은 기본 90일이고 refresh 토큰으로 새로 받는다.
- 필요한 scope: `current_user:read`(누가 연결했는지), `file_metadata:read`(파일을 열 수 있는지와 이름), `webhooks:write`(웹훅 만들기·지우기).

## 주인이 할 설정

secret 값은 레포·채팅·로그에 두지 않는다.

### 1. Figma OAuth 앱 만들기

1. Figma 에 로그인한 브라우저에서 https://www.figma.com/developers/apps 를 열고 **Create a new app**. 앱을 연결할 팀(댓글을 받을 파일이 있는 팀)을 고른다.
2. 앱 설정의 **OAuth credentials** 에서 Redirect URL 에 `https://wb.wlrnjs.xyz/figma/callback` 을 더한다.
3. **OAuth scopes** 에 `current_user:read`, `file_metadata:read`, `webhooks:write` 를 고른다.
4. **Client ID** 와 **Client secret** 을 적어 둔다(secret 은 한 번만 보일 수 있다).
5. **Publish** 에서 **Private** 으로 게시한다(심사 없음). Draft 로 두면 본인만 연결할 수 있다.

### 2. Mac mini 에 설정 파일 두기

데이터 폴더 `~/Library/Application Support/WorkboardServer/` 에 `figma.json` 을 만들고 권한을 600 으로 한다.

```json
{
  "client_id": "<Client ID>",
  "client_secret": "<Client secret>",
  "server_url": "https://wb.wlrnjs.xyz"
}
```

```sh
chmod 600 ~/Library/Application\ Support/WorkboardServer/figma.json
launchctl kickstart -k gui/$(id -u)/com.jikwon-labs.workboard-server
```

서버 로그 `~/Library/Logs/workboard-server.log` 시작 부분에 `Figma on (events at https://wb.wlrnjs.xyz/figma/events)` 가 나오면 된다. `Figma off: ...` 면 이유가 같이 찍힌다. `server.json` 에 연결한 계정의 토큰이 들어가므로 데이터 폴더의 권한(본인만 읽기)을 유지한다.

### 3. 연결하고 구독

1. 앱(이 기능이 들어간 버전)에서 소유자나 관리자가 앱 추가 > **Figma** > **Figma 연결**. 브라우저에서 Figma 로그인과 허용을 하면 "Connected your Figma account ..." 페이지가 나온다.
2. 알림을 받을 채널에서 `/figma subscribe https://www.figma.com/design/<파일키>/...`. "구독했습니다" 메시지가 채널에 올라온다. 편집 권한이 있는 파일이어야 한다.
3. 그 파일에 댓글을 달아 채널에 "새 댓글" 이 올라오는지 본다.
