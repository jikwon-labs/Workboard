# MCP 연결: Claude Code·Codex 에서 Workboard 쓰기

팀 서버의 `/mcp` 주소로 Claude Code 같은 AI 도구가 내 대신 워크스페이스를 읽고 쓴다(2026-11-29). 코드는 `server/src/mcp.rs`(맨 위에 규칙), 앱 화면은 Mac `src/app/mcp_keys.rs`, iPhone `ios/Workboard/McpKeysView.swift`(키 요청·모델은 `ios/WorkboardKit/Sources/WorkboardKit/McpKeys.swift`).

이 Mac 에서 열려 있는 앱의 창을 읽고 누르는 것은 다른 길이다: [`docs/app-control.md`](app-control.md).

## 연결하기

1. Mac 앱에서 설정 > 개인 > **MCP 연결**, iPhone 에서는 설정 > 나 > **MCP 연결** 을 연다(팀 서버에 로그인돼 있어야 한다).
2. 키 이름(예: "내 맥북의 Claude Code")을 적고 **읽기만** 또는 **읽기와 쓰기** 를 골라 **키 만들기** 를 누른다.
3. 키(`wbm_...`)는 이때 한 번만 보인다. 같이 보이는 명령을 복사해 터미널에서 실행한다.

       claude mcp add --transport http workboard https://wb.wlrnjs.xyz/mcp --header "Authorization: Bearer wbm_..."

   다른 워크스페이스는 주소가 `https://wb.wlrnjs.xyz/w/<id>/mcp` 다. 화면의 명령에 맞는 주소가 들어 있다.
4. Claude Code 에서 `/mcp` 로 `workboard` 가 연결됐는지 본다. "이번 주 마감인데 안 끝난 내 작업 알려줘" 처럼 물으면 된다.

Codex 는 같은 화면에 함께 보이는 설정을 **설정 복사** 로 복사해 `~/.codex/config.toml` 끝에 붙인다(2026-12-11). `codex mcp add` 는 키를 환경 변수로만 받아서, 헤더를 설정 파일에 바로 적는다. 이미 `[mcp_servers.workboard]` 가 있으면 그 줄들을 바꾼다(같은 이름이 두 번 있으면 Codex 가 설정을 읽지 못한다). `codex mcp get workboard` 로 확인한다.

    [mcp_servers.workboard]
    url = "https://wb.wlrnjs.xyz/mcp"
    http_headers = { Authorization = "Bearer wbm_..." }

키를 그만 쓰려면 같은 화면에서 **끄기**(iPhone 은 키를 왼쪽으로 밀어서). 바로 막힌다. 그 사람의 접근을 없애면(People 에서 제거) 그 사람의 키도 모두 없어진다.

## 할 수 있는 것

- **읽기(모든 키):** `get_workspace`(사람·스페이스·목록·상태·대화·화이트보드의 id, 대화마다 안 읽은 메시지 수 `unread`), `search`(작업·문서·메시지·화이트보드 단어 검색, 한국어 조사 떼고. 제목·이름에서 맞은 것이 본문에서 맞은 것보다 먼저, 제목이 검색어와 같거나 검색어로 시작하면 맨 앞, 같은 점수끼리만 최신순. `kinds`·`channel_id`·`space_id` 로 범위를 좁힘), `list_tasks`(목록·스페이스·담당자 "me"·상태·마감일·`updated_after` 로 거르기), `get_task`(설명·체크리스트·하위 작업·댓글·기록), `list_docs`, `get_doc`(제목 앞 `#` 은 떼고, 본문의 작업 링크는 보이는 작업이면 `[task:<id> 작업 이름]`. 본문 글에 단 댓글은 `comments` 에 단 글 `on_text`·답글과 함께, 이모지 반응은 `reactions`), `read_messages`(대화 최신순 페이지, 스레드, `since` 로 그때 이후만, 첨부마다 이름·종류·크기), `get_inbox`(앱 Inbox 와 같은 줄: 나를 멘션한 것·담당 지정·내가 따르는 작업의 댓글·내 스레드 답글, 최신순, 탭별), `get_whiteboard`(메모·도형·선과 위치. 좌표·크기는 정수, 선마다 양 끝 글자 앞부분 `from_text`/`to_text`).
- **쓰기(쓰기 키만):** `create_task`, `update_task`(이름·설명·상태·우선순위·담당자·날짜·태그·목록 옮기기·체크리스트 더하기/체크), `add_comment`, `send_message`(채널·DM·스레드 답글), `create_doc`, `update_doc`(바꾸기 또는 끝에 더하기, 전 글은 버전 기록에 남음. 제목 앞 `#` 은 떼고 저장하고, `[task:<id> 이름]` 은 앱이 읽는 `[task:<id>]` 로 되돌려 저장), `create_whiteboard`, `add_to_whiteboard`(메모·도형·표·선, 위치를 안 주면 아래로 줄 맞춰 놓음), `update_whiteboard_item`.
- **안 읽은 수와 Inbox:** 서버가 기기끼리 맞추려고 사람마다 갖고 있는 읽은 위치·Inbox 상태(`mine.json`)를 읽는다. 앱은 본 메시지 id 로도 세지만 서버에는 읽은 시각만 있어 수가 조금 다를 수 있다. 그 사람 기기가 아직 이 상태를 보낸 적이 없으면 `unread` 는 빠지고 `get_inbox` 는 그렇다고 알려 준다. MCP 로 읽어도 읽음 처리하지 않는다.
- **없는 것:** 지우기. 작업·메시지·문서·화이트보드·댓글을 지우는 도구는 없다. 보관(archive)도 없다. 권한·멤버·스페이스 설정, 허들, 읽음 처리·Inbox 정리도 없다. 첨부 파일 내려받기 주소도 주지 않는다.

## 지키는 것

- **보이는 것만.** 키는 그 사람의 앱이 받는 사본과 같은 것만 본다(`wb_sync::hidden_from`). 남의 DM·비공개 채널·Personal 스페이스·비공개 문서, 나를 뺀 공유 스페이스는 "없다"고 답한다.
- **할 수 있는 것만.** 쓰기는 앱의 push 와 같은 합치기(`Hub::push`)를 거친다. 보기만 허락된 스페이스에는 못 쓰고, 댓글 권한이면 댓글만 단다. 서버가 되돌리면 도구가 오류로 알린다.
- **내 이름으로.** 만든 작업·댓글·메시지·문서는 키 주인의 것이고, 작업 기록에 앱에서 바꾼 것과 같은 줄("changed status from TO DO to DONE")이 남는다. 담당자 지정·멘션은 앱처럼 알림이 간다.
- **필드 단위.** 서버는 정본을 복사해 바꾼 뒤 앱처럼 필드별 시각을 찍어(`wb_sync::stamp`) 바뀐 부분만 합친다. 그래서 같은 작업을 동료가 동시에 다른 필드를 고쳐도 둘 다 남는다.
- **키 보관.** 서버는 키의 sha256 만 `server.json` 의 `mcp` 에 둔다. 한 사람 20개까지, 키 하나에 1분 120번까지. 서버 로그에는 호출마다 사람·키 id·도구 이름·성공 여부 한 줄.

## 프로토콜

MCP streamable HTTP 의 필수 부분만 한다. `POST /mcp` 에 JSON-RPC 메시지 하나, `Authorization: Bearer <키>`. 요청에는 JSON 하나로 답하고 알림(notification)에는 202. 이벤트 스트림(GET)과 세션은 없다(GET·DELETE 는 405). 지원 버전 `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`(요청한 버전이 목록에 있으면 그대로, 없으면 `2025-06-18`). 키가 없거나 틀리면 401, 너무 많으면 429. 도구 응답의 글자(`content`)는 들여쓰기 없는 JSON 이다. AI 컨텍스트에 그대로 들어가서 공백이 자리만 차지하기 때문이다(들여쓴 것보다 3분의 1쯤 작다). 같은 내용이 `structuredContent` 에도 있다.

claude.ai 웹의 "커스텀 커넥터"는 OAuth 로그인을 요구해서 아직 쓸 수 없다. Claude Code, Codex, 헤더를 넣을 수 있는 MCP 클라이언트(Claude 데스크톱의 `mcp-remote` 등)는 된다.
