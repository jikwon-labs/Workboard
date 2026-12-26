# 웹 앱

Mac 앱과 같은 코드를 브라우저용(`wasm32-unknown-unknown`)으로 빌드한 것이다. 화면을 그리는 코드(`src/app/*`)가 하나라서 보이는 것과 동작이 Mac 과 같고, 브라우저에 없는 것(파일, 스레드, 소켓, 시스템 창)만 아래 층에서 바꿔 끼운다. 팀 서버가 `/app/` 에서 내보낸다.

## 빌드와 실행

한 번만: `rustup target add wasm32-unknown-unknown`, `cargo install wasm-bindgen-cli --version <Cargo.lock 의 wasm-bindgen 버전> --locked`.

    scripts/web-build              # 빨리 써 볼 빌드, target/web
    scripts/web-build --release    # 서버에 올릴 빌드

로컬에서 써 보기: 서버 폴더 안 `web` 이 `target/web` 을 가리키게 하고 서버를 띄운 뒤 `http://127.0.0.1:<포트>/` 를 연다.

    mkdir -p /tmp/wb-web && ln -sfn "$PWD/target/web" /tmp/wb-web/web
    cargo run -p workboard-server -- --port 8799 --home /tmp/wb-web

서버에 올리기는 `scripts/web-publish`(릴리스 빌드 후 서버 폴더의 `web/` 으로 rsync). 팀이 쓰는 서버에 올리는 것은 배포이므로 요청이 있을 때만 한다. 서버는 파일을 요청 때마다 읽으므로 다시 시작할 필요가 없다.

## 서버

- `GET /` 는 `/app/` 로 보낸다. `GET /app/` 과 `/app/<파일>` 은 서버 폴더의 `web/` 에서 읽는다(`server/src/routes.rs` 의 `web_file`). ETag 로 바뀐 파일만 다시 받는다.
- `web/` 이 없으면 404. 서버 코드만 올라가고 웹 앱을 아직 안 올린 상태가 이렇다.
- 웹 앱은 자기를 내보낸 서버에 로그인한다(`src/web.rs` 의 `server()`). 다른 곳에서 띄운 빌드는 `?server=<주소>` 로 서버를 정할 수 있지만, 그 서버가 다른 출처의 요청을 받아 주지 않으면 파일 올리기·내려받기가 막힌다.

## 웹으로 들어오는 길

- **링크 복사**: 팀 서버 주소가 `https://` 이면 `https://<서버>/open/task/42`(다른 워크스페이스는 `/w/<id>/open/...`)를 준다. 그 밖에는 예전처럼 `workboard://`. 페이지(`server/src/routes.rs` 의 `open_route`)가 앱을 열어 보고 "브라우저에서 계속" 을 같이 보여 준다. 앱이 있는지는 웹 페이지가 알 수 없다. Safari 는 앱이 없으면 오류를 띄우므로 버튼을 눌러야 연다. 항목과 고정 페이지만 받는다(작업 만들기·허들 같은 `workboard://` 동작은 404).
- **어느 워크스페이스인지**: 앱에는 `workboard://web?url=<웹 링크>` 로 넘겨, 내가 속한 워크스페이스면 그쪽으로 바꿔서 연다. 0.1.54 까지의 앱은 이 형식을 모르므로, 서버의 `updates/` 에 그 컴퓨터용(Mac, Windows 따로) 더 새 앱이 올라온 뒤에만 쓰고 그 전에는 `workboard://task/42` 를 준다(`app_knows_web_links`). 휴대폰과 iPad 에는 늘 예전 형식을 준다.
- **앱 안에서**: 이 워크스페이스의 웹 링크는 이름으로 보이고, 누르면 브라우저 대신 앱에서 열린다(`src/app/nav.rs` 의 `from_web_link`, `catch_own_links`).
- **초대**: `/join` 페이지에 "브라우저에서 바로 시작" 이 먼저 나온다. 휴대폰이거나 서버에 웹 앱이 없으면 앱 버튼만 나온다.
- 웹 앱은 `/app/?open=task/42`, `/app/?code=...&email=...`(다른 워크스페이스는 `&at=/w/<id>`)로 받아 주소에서 지운다(`web/media.js` 의 `startLink`). 로그인 전이면 로그인한 뒤에 연다. 내가 속한 다른 워크스페이스의 링크면 그 워크스페이스로 바꿔서 연다. 이미 다른 탭에 앱이 열려 있으면 그 탭으로 넘긴다.
- **앱 받기**: Mac·Windows 의 브라우저에서 로그인 화면과 프로필 메뉴에 나온다. 알림을 허용한 사람에게는 탭을 닫으면 오지 않는다고 한 번 알린다.

## 브라우저에 맞춰 바꿔 끼운 것

- **파일**: `crates/wb-fs`. Mac 에서는 `std::fs` 그대로, 브라우저에서는 메모리 안 파일을 IndexedDB(`workboard` DB)에 적어 둔다. `/tmp` 아래(고른 파일, 붙여넣은 그림, 내려받기 사본)는 적지 않는다. 탭을 숨기거나 닫을 때 바로 적는다.
- **통신**: `crates/wb-net` 의 `web*.rs`. 브라우저 WebSocket 과 XMLHttpRequest. 스레드 대신 타이머와 콜백으로 돈다.
- **백그라운드 일**: `src/bg.rs`. Mac 은 스레드, 브라우저는 한 스레드 위의 작업.
- **허들·카메라**: `crates/wb-voice-web` + `web/media.js`. LiveKit 의 브라우저 클라이언트(`web/livekit-client.umd.js`, Apache-2.0, 첫 허들 때 받는다)를 쓴다. 규칙(목록 순서, 끝난 이유 문구, 화질 단계, 손들기·리액션 신호)은 `crates/wb-voice` 와 같아서 Mac·iPhone 과 한 방에서 만난다. 화면 공유는 브라우저의 고르기 창을 바로 띄운다. 마이크 메뉴의 "잡음 줄이기"는 데스크톱과 같은 필터(`crates/wb-noise`, RNNoise)를 `noise.wasm` 으로 따로 빌드해 `web/noise-worklet.js` 가 브라우저의 소리 스레드에서 돌린다. 브라우저가 못 돌리면 원래 소리를 그대로 보낸다.
- **파일 고르기·붙여넣기·끌어 놓기·저장**: `src/web/files.rs`. 저장은 브라우저의 내려받기로 간다.
- **음성 메시지·동영상**: `src/web/play.rs`. 브라우저의 플레이어와 마이크를 쓴다(`media::Player`, `media::Recorder` 와 같은 모양).
- **알림**: `src/web/notify.rs`. 브라우저 알림, 탭 이름 앞의 안 읽은 수, 짧은 알림음.
- **글꼴·이모지**: 시스템 글꼴을 읽을 수 없어 Pretendard(`web/fonts`, OFL)를 받아 쓰고, 컬러 이모지는 브라우저가 캔버스에 그린 것을 쓴다. Pretendard 에 없는 작은 세모·선 기호는 내장 고정폭 글꼴(Hack)에서 가져온다.
- **탭 하나**: 같은 브라우저에서 두 번째 탭은 첫 탭이 닫힐 때까지 기다린다(Mac 에서 앱이 하나만 뜨는 것과 같다).

## 아직 Mac 과 다른 것

- 동영상 미리보기 그림(재생 전 정지 화면)을 만들지 못한다. 재생은 된다. 브라우저가 못 읽는 형식(일부 `.mov`)은 재생되지 않고 저장해서 연다.
- 음성 메시지는 WAV(16 kHz)로 녹음한다(Mac 은 m4a). 다른 앱에서도 재생된다.
- 링크 미리보기가 없다(브라우저는 다른 사이트를 직접 읽을 수 없다. 서버가 대신 읽어 줘야 한다).
- 탭을 닫으면 알림이 오지 않는다(브라우저 푸시는 아직 없다).
- 브라우저에 없어서 화면에서도 뺀 것: 공유 폴더 동기화("함께 작업하기" 의 폴더 칸), "Finder에서 보기", 프로필 메뉴의 "업데이트 확인"(새로고침이 업데이트다), 도움말의 저장 위치, Spotlight, 메뉴 막대, 전역 단축키, 위젯, 단축어.
- 파일은 통째로 메모리에 올라간다. 아주 큰 파일은 느리거나 실패할 수 있다.
- 확인한 브라우저는 Chrome 뿐이다. Safari·Firefox 와 실제 한글 키보드 입력은 아직 못 했다. 화면별 Mac 과의 비교는 2026-12-21 에 338개 화면을 했다. AI 화면은 가짜 응답을 붙인 로컬 서버로, 허들 장치 목록은 브라우저에 넣은 대역 장치 목록으로 봤다(브라우저의 실제 마이크 권한 창과 장치 전환은 못 봤다).

## AI 가 웹 앱을 읽고 누르기

Mac 앱의 `workboard ctl`(`docs/app-control.md`)과 같은 도구를 브라우저에서는 `window.WbControl(tool, argsJson)` 으로 부른다. 답은 같은 JSON 글이 담긴 Promise 다. 예: `await WbControl("press", JSON.stringify({name: "Create task"}))`. 페이지 안에서만 부를 수 있고 밖으로 여는 통로는 없다.

## 로컬에서 허들 시험하기

`livekit-server` 를 `rtc.enable_loopback_candidate: true` 로 띄우고 서버 폴더에 `livekit.json`(`{"url":"ws://127.0.0.1:<포트>","key":…,"secret":…}`)을 둔다. Chrome 은 자기 주소를 숨긴 채 연결을 시작하므로 livekit 이 127.0.0.1 에서 듣고 있어야 붙는다(macOS 방화벽이 livekit-server 의 수신을 막아 둔 경우 LAN 주소로는 붙지 않는다). 마이크 없이 시험하려면 페이지에서 `navigator.mediaDevices.getUserMedia` 를 가짜 스트림으로 바꾼다.
