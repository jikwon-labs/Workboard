# 앱 조작: AI 가 이 Mac 의 Workboard 창을 읽고 누르기

AI 도구(Claude Code, Codex)와 스크립트가 **이 Mac 에서 열려 있는 Workboard 앱**을 사람처럼 쓴다(2026-12-21). 화면에 무엇이 있는지 읽고, 페이지를 열고, 버튼을 이름으로 누르고, 입력 칸에 글을 넣는다. 마우스·키보드를 가져가지 않고, 창이 뒤에 있어도 되고, macOS 의 손쉬운 사용 권한도 필요 없다. 화면은 바뀌지 않는다(설정 항목도 없다).

팀 서버의 `/mcp`([`docs/mcp.md`](mcp.md))와는 다른 길이다. 서버 MCP 는 작업·메시지·문서를 **데이터로** 읽고 쓰고, 이쪽은 **앱 창**을 다룬다. 많은 양을 읽거나 찾을 때는 서버 MCP 가 빠르고, 서버 MCP 에 없는 일(설정 바꾸기, 허들, 보기 바꾸기, 화면 확인)은 이쪽으로 한다. 둘을 같이 연결해 쓰면 서버 MCP 가 준 id 로 여기서 그 작업·문서를 바로 연다.

코드는 `src/control.rs`(소켓, `mcp`·`ctl` 명령, 도구 목록)와 `src/app/control.rs`(앱이 답하는 부분), 테스트는 `src/app/ui_tests/control.rs`.

## 연결하기

앱을 연 채로:

    claude mcp add workboard-app -- /Applications/Workboard.app/Contents/MacOS/Workboard mcp

Codex 는 `~/.codex/config.toml` 에:

    [mcp_servers.workboard-app]
    command = "/Applications/Workboard.app/Contents/MacOS/Workboard"
    args = ["mcp"]

터미널에서 한 번씩 부를 때는 `ctl`:

    W=/Applications/Workboard.app/Contents/MacOS/Workboard
    $W ctl                               # 도구 목록
    $W ctl get_screen
    $W ctl open link=task/42
    $W ctl press name=Inbox
    $W ctl type_text "name=Message composer" "text=안녕하세요" submit=true
    $W ctl press_key key=k modifiers=cmd
    $W ctl screenshot path=/tmp/wb.png

인자는 `key=value`(또는 JSON 하나)이고 답은 JSON 이다. 앱이 꺼져 있으면 "Workboard is not running" 으로 끝난다(코드 1). 개발 빌드는 `target/debug/workboard`, 시험용 사본은 `WORKBOARD_HOME=<폴더>` 를 앱과 명령 양쪽에 같게 준다.

## 도구

- `get_screen`: 지금 페이지(`page`, 그 페이지의 `workboard://` 링크), 열린 작업(`task`), 대화상자가 떠 있는지(`dialog`), 알림 줄(`notice`), 언어, 창 크기, 그리고 화면에 있는 것들(`controls`)을 위에서 아래로. 하나마다 `id`, `role`(button, field, checkbox, radio, text, link...), `name`, 있으면 `value`(입력 칸의 글)·`on`(켜짐)·`disabled`·`focused`. `find` 로 이름에 그 글자가 든 것만. 스크롤 밖에 있거나 대화상자·메뉴에 가려 누를 수 없는 것은 빼고 주며, `offscreen` 을 주면 그것들도 `hidden: true` 를 달아 준다. 앱이 직접 그린 글자(위젯이 아닌 것)는 `id` 없는 `text` 로 나오고, 이름 붙은 칸 위에 그려진 글자는 그 칸의 `value` 가 된다("Priority of 작업 이름" 의 `value` 가 "Low"). `id` 없는 글자를 `press` 하면 그 자리를 클릭한다.
- `open`: `workboard://` 링크로 페이지 열기(앞의 `workboard://` 는 빼도 된다). 아래 "링크".
- `press`: `id` 나 `name` 으로 고른 것을 누른다. 이름은 똑같은 것, 대소문자만 다른 것, 그 글자가 든 하나뿐인 것 순서로 찾는다. 같은 이름이 여럿이면 어떤 것들이 있는지 알려 주고, `nth`(위에서부터 0)나 `role` 로 고른다. `right`(오른쪽 클릭, 메뉴 열기)·`double`·`pointer`(접근성 동작 대신 실제 클릭)도 된다.
- `type_text`: 입력 칸(`id`/`name`, 없으면 지금 커서가 있는 칸)에 글을 넣는다. 한글도 입력기 없이 그대로 들어간다. `replace` 로 있던 글을 지우고, `submit` 으로 Enter.
- `press_key`: Enter, Escape, Tab, 화살표, 글자 키 등과 `modifiers`(cmd, shift, alt, ctrl). 앱 단축키를 누를 때.
- `scroll`: 고른 것 위(없으면 창 가운데)에서 휠을 돌린다. `down`(기본 400), `right`.
- `screenshot`: 창을 PNG 로 저장하고 경로를 알려 준다. 모양을 볼 때만 쓰고, 읽는 것은 `get_screen`.

`get_screen` 과 `screenshot` 말고는 모두 끝난 뒤의 화면을 `get_screen` 처럼 함께 답한다. 그래서 누른 뒤 뜬 메뉴나 대화상자를 다시 묻지 않고 읽는다.

이름은 화면에 보이는 글자이거나, 글자 없는 버튼(아이콘)에 붙인 접근성 이름이다. 접근성 이름은 번역하지 않으므로 한국어 화면에서도 `Search`, `View Board`, `Message composer` 처럼 영어다. 화면에 그린 글자와 이름이 다를 수 있으니 `get_screen` 이 준 이름을 그대로 쓴다.

## 링크

`open` 과 macOS 의 `open workboard://...` 가 여는 것(`src/app/nav.rs` `parse_link`):

- 항목: `task/ID`, `doc/ID`, `whiteboard/ID`, `channel/ID`, `channel/ID/메시지ID`, `list/ID`, `folder/ID`, `space/ID`
- 고정 페이지: `home`, `inbox`, `replies`, `assigned`, `my-tasks`, `today`, `everything`
- 섹션(2026-12-21): `chat`, `planner`, `teams`, `docs`, `dashboards`, `timesheets`, `people`, `posts`, `meetings`, `goals`, `forms`, `whiteboards`, `ai`, `artifacts`, `skills`
- 설정(2026-12-21): `settings`, `settings/general`, `people`, `spaces`, `trash`, `ai`, `crashes`, `apps`, `custom-fields`, `tag-manager`, `templates`, `automations`, `work-together`, `my-settings`, `notifications`, `mcp-connections`, `themes`, `language`, `keyboard-shortcuts`. 내가 열 수 없는 관리자 페이지는 "내 설정" 이 열린다.

id 는 서버 MCP 의 도구들이 주는 것과 같다. `get_screen` 의 `page` 는 지금 페이지의 링크라서 그대로 `open` 에 주면 그 페이지로 돌아온다.

## 어떻게 동작하나

- 앱은 데이터 폴더에 Unix 소켓 `control.sock` 을 둔다(권한 600, 그 사람만 연다. 폴더 경로가 소켓 한도 104바이트를 넘으면 `/tmp/workboard-<해시>.sock`). 요청 한 줄(JSON)에 답 한 줄. 포트를 열지 않으므로 다른 컴퓨터나 웹 페이지는 닿지 못한다. `workboard mcp`(stdin/stdout 의 MCP)와 `workboard ctl` 은 창을 띄우지 않고 이 소켓에 묻기만 하는 같은 프로그램이다.
- 화면은 egui 가 만드는 접근성 트리(VoiceOver 가 읽는 것과 같은 것)에서 읽는다. 첫 요청이 오면 트리를 켜고(스크린 리더가 켜졌을 때와 같다) 그 뒤로 켜 둔다. 누르기는 접근성의 "click" 동작, 글 넣기는 다음 프레임의 입력에 글자를 더하는 것이다. 접근성 동작을 받지 않는 것은 그 자리의 실제 클릭으로 바꿔 누른다.
- 요청은 프레임 사이에 한 번에 하나씩 처리한다: 새 트리를 기다리고, 동작하고, 3프레임 뒤의 화면으로 답한다. 10초 안에 못 끝내면 오류. 창이 최소화돼 그려지지 않으면 30초 뒤 "did not answer in time".
- 같은 Mac 의 같은 사용자로 도는 프로그램은 누구나 이 소켓을 열 수 있다(그 프로그램들은 이미 `data.json` 도 읽고 쓸 수 있다). 키나 켜고 끄는 설정은 없다.

## 없는 것

- Windows, iPad, iPhone.
- 그림만 있고 글자가 없는 것(아이콘, 사진, 차트)은 이름이 붙은 것만 나온다. 이름이 빠진 버튼·입력 칸을 화면마다 찾는 점검은 `docs/testing.md` 의 "AI 가 읽는 화면 점검".
- 끌어서 옮기기(드래그), 파일 고르기 창 같은 macOS 의 창.
