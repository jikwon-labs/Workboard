# Workboard iOS 앱: 설계와 구현 기록

이 문서는 `ios/` 폴더의 iPhone 앱이 어떻게 만들어졌는지, 처음 설계(`docs/server-design.md` 와 iOS 착수 프롬프트)와 무엇이 달라졌는지, 서버 세션에 바라는 점을 적는다.
기준 커밋: `5c72877` (2026-11-14). 처음에는 `server/`, `crates/` 가 아직 `main` 에 없어서 가짜 서버로 개발했다. 2026-11-16 에 로그인과 push 를 실제 서버의 메시지(`crates/wb-net/src/lib.rs` 의 `Msg`, 이메일·비밀번호 계정 포함)에 맞췄다. 실제 서버로 붙여 보는 것은 아직 하지 않았다.

## 한 줄 요약

SwiftUI 앱(iOS 17+)이 workboard-server 에 WebSocket 으로 붙어 채팅·작업·문서를 보고 고친다. 정본은 원본 JSON 트리로 들고 다니고, 맥 앱의 `stamp`·`merge` 를 Swift 로 그대로 옮겨서 맥 사본과 같은 규칙으로 합친다. 1단계(보기·고치기) 다음으로 오프라인 편집, 초대 코드 로그인, 음성·영상 통화(LiveKit), 알림까지 iOS 쪽을 만들었다. 서버 쪽 기능은 가짜 서버로 흉내 내서 검증했다.

## 단계별로 한 것

| 단계 | iOS 에서 한 것 | 검증 |
|---|---|---|
| 1. 보기·고치기 | 4개 탭(Home·Chat·Tasks·Docs)과 설정. 메시지·스레드 답글, 작업 상태·완료·이름·설명·추가, 문서 본문 고치기 | swift test, UI 테스트, 실제 Rust 코드 교차 확인 |
| 1+. 빠졌던 편집 | 작업 댓글, 담당자·마감일·우선순위, 새 문서, 메시지 리액션 | swift test, UI 테스트 |
| 오프라인 편집 | 끊긴 동안에도 편집 가능. "N changes waiting" 표시. 다시 붙으면 자동으로 올라감 | swift test(두 기기 오프라인 편집 포함), UI 테스트 |
| 2. 로그인 | 실제 서버 프로토콜: 이메일+비밀번호, 초대 코드+새 비밀번호, 비밀번호 찾기(재설정 코드), 설정에서 비밀번호 만들기·바꾸기, 초대 링크(`workboard://join`). 컴퓨터가 띄운 6글자 코드로 로그인(입력, 앱 안 QR 스캔 화면 `QRScanView`, 카메라 앱으로 찍은 `workboard://link`). 기기 토큰은 Keychain, 서버가 정해 주는 "나", 로그아웃, 취소되면 로그인 화면으로 | swift test, UI 테스트(가짜 서버). 실제 서버로는 미확인 |
| 3·4. 통화 | LiveKit Swift SDK 로 음성 Huddle, 영상 켜기, 참가자·말하는 사람 표시, 음소거, 나가기. 입장 토큰은 실제 서버처럼 WebSocket `call_join` → `call_token` 으로 받는다. 통화가 없는 서버면 맥 앱처럼 Jitsi 링크 메시지 | swift test(토큰 요청·서명), UI 테스트(실패 표시, 링크 대체). 실제 LiveKit 서버로는 미확인 |
| 알림 | 다른 사람 메시지가 오면 로컬 알림(보고 있는 대화는 제외), 알림을 누르면 그 대화 열기, APNs 기기 토큰을 서버에 등록 | UI 테스트(배너, 눌러서 이동). 원격 푸시는 미확인 |

## 폴더 구성

```
ios/
  WorkboardKit/            Swift Package (swift test)
    Sources/WorkboardKit/      JSON 트리, stamp·merge 이식, id, 읽기 모델, 편집 함수,
                               서버 클라이언트, 토큰 보관(Keychain), 통화 토큰 요청
    Sources/WorkboardFakeServer/  테스트용 가짜 서버(합치기 없음)와 예제 작업공간
    Sources/wb-fake-server/    가짜 서버 실행 파일
    Sources/wb-cli/            손 검증용 명령줄 클라이언트(다른 기기 역할)
    Tests/WorkboardKitTests/   단위·통합 테스트 127개
  Workboard/               SwiftUI 앱(화면, 통화, 알림)
  WorkboardBroadcast/      화면 공유 확장(ReplayKit 방송 업로드, 아래 "화면 공유")
  WorkboardWidgets/        위젯 확장(오늘·안 읽음 위젯, 허들 Live Activity, 아래 "위젯")
  WorkboardNotifications/  알림 서비스 확장(메시지 푸시에 보낸 사람 사진, 아래 "알림")
  WorkboardShared/         앱과 확장들이 같이 쓰는 코드(앱 그룹 폴더, 허들 Live Activity 형식, 슬랙식 메시지 알림)
  WorkboardUITests/        시뮬레이터에서 앱을 직접 조작하는 UI 테스트 24개
  Workboard.xcodeproj      손으로 쓴 프로젝트(폴더 동기화 그룹, objectVersion 77)
  Config/Info.plist        ATS 예외, 마이크·카메라 문구, 백그라운드 모드, workboard:// URL 스킴
  Config/Workboard.entitlements  푸시와 앱 그룹(`CODE_SIGN_ENTITLEMENTS` 에 연결됨, 아래 "알림"·"화면 공유" 참고)
  Config/WorkboardBroadcast-Info.plist, WorkboardBroadcast.entitlements  화면 공유 확장의 Info.plist·앱 그룹
  Config/WorkboardWidgets-Info.plist, WorkboardWidgets.entitlements  위젯 확장의 Info.plist·앱 그룹
  Config/WorkboardNotifications-Info.plist, WorkboardNotifications.entitlements  알림 서비스 확장의 Info.plist·앱 그룹
  scripts/make_ios_icon.swift  앱 아이콘 생성
  screenshots/             시뮬레이터 스크린샷(라이트·다크)
```

외부 의존성은 LiveKit Swift SDK 하나다(SPM, `upToNextMajor 2.0.0`, 작성 시점 2.19.0 으로 풀림). 앱 타깃에만 붙어 있고 WorkboardKit 은 의존성이 없다.

## 실행 방법

```sh
cd ios/WorkboardKit

# 가짜 서버 (실제 서버가 생기면 그것을 띄운다)
swift run wb-fake-server --port 8787                 # 로그인 없음(1단계 서버처럼)
swift run wb-fake-server --port 8787 --sign-in --invite 1 --livekit-dev
#   --sign-in       실제 서버처럼 로그인 필수(초대 코드, 이메일+비밀번호, 재설정 코드, 기기 토큰).
#                   --invite N 은 멤버 N 의 1회용 코드(XXXX-XXXX-XXXX)를 출력.
#                   /auth/forgot 의 재설정 코드는 메일 대신 터미널에 출력
#   --no-mail       /auth/forgot 이 mail: false 로 답함
#   --livekit-dev   /call-token 이 livekit-server --dev 기본값(ws://127.0.0.1:7880, devkey/secret)으로 토큰 발급
#   --seed FILE / --save FILE / --write-sample FILE
#   실행 중 터미널에 "invite 2", "revoke 2" 입력 가능

# 앱: Xcode 로 ios/Workboard.xcodeproj 를 열고 iPhone 시뮬레이터에서 Run
#     첫 화면에 ws://127.0.0.1:8787 입력 -> Connect -> (로그인 서버면 "I have an invite code" 에 코드와 비밀번호) -> 시작
#     초대 링크 열기: xcrun simctl openurl booted 'workboard://join?server=127.0.0.1:8787&code=XXXX-XXXX-XXXX'
#     계정은 메모리에만 있어서 가짜 서버를 다시 띄우면 사라진다

# 다른 기기 역할
swift run wb-cli ws://127.0.0.1:8787 say 301 "hello" --as 2
swift run wb-cli ws://127.0.0.1:8787 say 301 "hello" --email sam@example.com --password '...'   # 로그인 서버
swift run wb-cli ws://127.0.0.1:8787 say 301 "hello" --code XXXX-XXXX-XXXX   # 비밀번호 없이 초대 코드만(예전 앱처럼)
swift run wb-cli ws://127.0.0.1:8787 watch
```

테스트:

```sh
cd ios/WorkboardKit && swift test          # 139개 (2026-11-16)

# UI 테스트용 가짜 서버 3개
swift run wb-fake-server --port 18787 &
swift run wb-fake-server --port 18788 --sign-in --admin-http --livekit-dev &
swift run wb-fake-server --port 18789 --admin-http &
xcodebuild -project ios/Workboard.xcodeproj -scheme Workboard \
  -destination 'platform=iOS Simulator,name=iPhone 17' test   # 26개 (2026-11-16)
#   이 맥에는 "iPhone 17" 이 런타임별로 두 개 있어서 id 로 골랐다:
#   -destination 'platform=iOS Simulator,id=A59C0212-4DEC-4488-8E16-2EDEE67EBD7D'
```

`Protocol.swift` 의 메시지는 Rust `wb_net::Msg` 를 손으로 옮긴 것이라, 양쪽이 같은 파일로 검사한다. `crates/wb-net/tests/protocol.rs` 가 iPhone 이 보내고 읽는 메시지마다 JSON 파일을 `crates/wb-net/tests/protocol/to_server`, `to_app` 에 두고(달라지면 실패), `ProtocolGoldenTests.swift` 가 그 파일을 읽어 다시 쓴 JSON 이 같은지, 앱이 직접 만든 메시지가 같은지 본다. 메시지를 일부러 바꿨으면 `WB_GOLDEN_WRITE=1 cargo test -p wb-net --test protocol` 로 파일을 다시 쓰고 Swift 쪽을 맞춘다.

`WB_IOS_UI=1 scripts/wt verify` 는 가짜 서버 3개를 새로 띄우고 끝나면 끈다(18787~18789 에 이미 떠 있으면 그것을 쓴다). 오래 띄워 둔 가짜 서버에는 앞선 실행의 테스트가 만든 메시지·작업이 쌓여서, #general 의 첫 메시지가 앱이 보여 주는 최근 메시지 밖으로 밀려나고 목록에 작업이 수십 개 쌓여 테스트가 실패했다(2026-11-22).

UI 테스트 전에는 모든 시뮬레이터에서 Workboard 앱을 꺼 둔다(`xcrun simctl terminate <기기> com.seojigwon.workboard`, `WB_IOS_UI=1 scripts/wt verify` 는 알아서 끈다). 예전 실행에서 남은 앱은 가짜 서버 주소에 계속 붙어 있다가, 서버를 새로 띄우면 자기가 가진 예전 작업공간을 그대로 다시 올린다. 그러면 예제의 마감일이 그 앱을 띄운 날 기준으로 남고, 테스트가 만든 작업이 수십 개 쌓여 "오늘·내일" 작업, 새로 만든 작업 줄, 대시보드를 찾는 테스트가 실패한다(2026-11-22, 하루 전에 띄운 앱 하나 때문에 6개가 실패했다).

`--admin-http` 는 테스트 전용이다. 시뮬레이터 안의 테스트가 초대 코드 발급(`/admin/invite`), 취소(`/admin/revoke`), "다른 사람이 보낸 메시지"(`/admin/say`, `&imported=KEY` 를 붙이면 맥의 Slack 가져오기가 쓴 것처럼 `imported` 가 붙는다. `&file=NAME` 은 파일을 붙여 보내고(`&kind=Image` 면 1x1 그림, 앱이 받아 갈 수 있게 서버에 둔다), `&reply=ID` 는 그 메시지의 스레드 답글로 보낸다), 마지막 재설정 코드 조회(`/admin/reset-code`), 계정 지우기(`/admin/drop-account`, 비밀번호 없이 로그인된 기기를 흉내 냄), 서버가 잠깐 사라지기(`/admin/offline?secs=N` 은 앱 연결을 끊고 새 연결을 N초 동안 거절, `/admin/online` 은 되돌림. 주소는 그대로), 메시지가 서버에 있는지 보기(`/admin/find?text=T`), 다음 관리 요청에 N초 늦게 답하기(`/admin/late-answer?secs=N`, 그동안 그 연결에는 아무것도 가지 않는다), 다른 사람이 입력 중이라고 알리기(`/admin/typing?channel=C&member=M`), 다른 사람이 프로필을 바꾼 것처럼 하기(`/admin/member?member=M`, `&photo=1` 1x1 그림, `&photo=SHA` 미리 `PUT /files` 로 올린 그림, `&photo=0` 없음, `&status=`·`&display=`·`&title=`. 서버에 있는 그 멤버를 돌려준다)를 HTTP 로 할 수 있게 한다. 실제 서버에는 필요 없다.

예제 작업공간에서는 Sam Lee(멤버 3)에게만 이메일(`sam@example.com`)이 있다. 초대 코드에 이메일을 비워도 되는 경우와 이메일을 꼭 넣어야 하는 경우(멤버 2)를 둘 다 시험하기 위해서다.

앱 실행 인자(스크린샷·UI 테스트용): `-wbReset YES`, `-wbServer URL`, `-wbMe ID`, `-wbOpen inbox|today|upcoming|chats|docs|tools|search | channel:ID | thread:CH:MSG | task:ID | list:SPACE:LIST | doc:ID | app:NAME | goal:ID | meeting:ID | settings`(곳 이름은 첫 화면의 그 줄을 누른 화면을 연다. 예전 `-wbTab` 은 2026-11-21 탭바와 함께 없앴다), `-wbOpenURL workboard://join?...`, `-wbAskTimeout 2`(관리 요청의 답을 기다리는 초, 기본 15), `-wbNoPasswordAutoFill YES`(로그인 칸에 저장된 비밀번호·강한 비밀번호를 내놓지 않는다. iOS 의 "Use Strong Password" 시트가 타이핑 도중 키보드를 가로채서 UI 테스트가 흔들렸다. 모든 UI 테스트가 이것으로 띄운다).

## TestFlight

iPhone 에 설치하는 길은 TestFlight 하나로 둔다. App Store Connect 의 앱 이름은 `Workboard Team` 이다(`Workboard` 는 다른 개발자가 이미 쓰고 있었다). 홈 화면에는 `CFBundleDisplayName` 대로 `Workboard` 로 나온다. 2026-11-17 에 0.1.0 첫 빌드를 올렸다.

```sh
ios/scripts/testflight.sh             # 빌드·업로드 후 Team 그룹 배포까지
ios/scripts/testflight.sh distribute  # 이미 올린 이 버전의 최신 빌드만 Team 에 배포
ios/scripts/testflight.sh check       # API 키가 되는지 확인
```

`testflight.sh` 는 아래 두 명령으로 archive 와 업로드를 하고(산출물은 레포 밖 `/tmp/wb-ios`, `WB_IOS_OUT` 으로 바꿈), 이어서 `ios/scripts/asc.swift` 로 App Store Connect API 를 부른다.

```sh
xcodebuild -project ios/Workboard.xcodeproj -scheme Workboard -configuration Release \
  -destination 'generic/platform=iOS' -archivePath /tmp/wb-ios/Workboard.xcarchive \
  -allowProvisioningUpdates archive
xcodebuild -exportArchive -archivePath /tmp/wb-ios/Workboard.xcarchive \
  -exportOptionsPlist ios/Config/ExportOptions.plist -exportPath /tmp/wb-ios/export \
  -allowProvisioningUpdates
```

업로드 뒤 자동으로 하는 일(외부 그룹은 Internal 과 달리 자동 배포가 없어서 필요하다):

1. 이번에 올린 빌드가 처리 완료(`VALID`)될 때까지 30초마다 확인한다(보통 10~30분, 최대 90분).
2. "What to Test" 를 채운다. 지난 iPhone 버전 올리기 커밋 이후 `ios/` 를 바꾼 커밋 제목으로 만든다. `WHAT_TO_TEST="..."` 로 직접 줄 수 있다.
3. 외부 그룹 `Team` 에 빌드를 넣는다. 공개 링크 https://testflight.apple.com/join/swQZyCTa 로 들어온 사람은 이 그룹의 빌드를 받는다.
4. 베타 심사에 제출한다. 승인되면 Team 테스터에게 간다.

API 키는 레포 밖에 둔다. App Store Connect > 사용자 및 액세스 > 통합 > App Store Connect API 에서 **팀 키**를 "앱 관리" 역할로 만들고, 한 번만 받을 수 있는 `.p8` 을 `~/.appstoreconnect/private_keys/AuthKey_<키 ID>.p8` 에 둔다. 그리고 `~/.appstoreconnect/workboard.env` 에 적는다:

```sh
ASC_KEY_ID=<키 ID>
ASC_ISSUER_ID=<발급자 ID, 같은 화면 위쪽>
```

키 파일이 다른 곳에 있으면 `ASC_KEY_PATH` 를 더한다. `asc.swift` 는 CryptoKit 으로 토큰을 만들어 따로 설치할 것이 없다.

- Xcode > Settings > Accounts 에 팀 `K6599UJ4KM` 계정이 들어 있어야 한다. 배포 인증서와 프로필은 자동 서명이 만든다.
- 빌드 번호는 App Store Connect 가 다음 번호를 정한다(`ExportOptions.plist` 의 `manageAppVersionAndBuildNumber`). 사용자에게 보이는 버전을 올릴 때만 `MARKETING_VERSION` 을 바꾼다.
- `ITSAppUsesNonExemptEncryption = NO` 를 Info.plist 에 넣었다. 앱의 암호화는 HTTPS·WSS 같은 표준 TLS 뿐이라 면제 대상이고, 이게 있으면 빌드마다 수출 규정 질문에 답하지 않아도 된다.
- 내부 그룹 `Internal` 은 자동 배포가 켜져 있어 처리가 끝나면 심사 없이 바로 받는다. 외부 그룹 `Team` 은 위 스크립트가 넣고 베타 심사를 거친다.
- TestFlight 빌드는 푸시가 `production` 으로 간다(위 "알림").

## 데이터 다루는 방식

- **정본은 원본 JSON 트리 그대로** (`JSON.swift`). 정수, u64(`hashes`), 실수를 구분해 보관한다. 화면용 구조체는 읽기 전용이고, 편집(`Edits.swift`)은 해당 필드만 바꾼다. 그래서 iOS 가 모르는 필드는 남는다.
- **새 항목은 맥 앱 구조체의 필수 필드를 전부 넣는다.** 맥 앱은 합친 결과가 `Data` 로 읽히지 않으면 그 사본을 조용히 버린다(`sync_pull`). 새 작업·메시지·답글·문서·통화 메시지 모두 맥 앱이 쓰는 모양 그대로 만든다.
- **활동 기록 문구는 맥 앱과 같다.** "changed status from X to Y", "set priority to Urgent", "changed due date to Tomorrow"(`fmt_date` 규칙, 마감 시각이 있으면 "Tomorrow at 2:30 PM"), "assigned to ...", "removed assignee ...". 댓글은 `comment: true`.
- **마감 시각(`due_time`, "14:30")은 맥 앱에서만 정한다.** iPhone 은 My Tasks 와 작업 화면에 "Today 2:30 PM" 처럼 보여 주고, 그 시각부터 빨갛게 표시한다. 마감일을 지우면 `due_time` 을 `null` 로 쓴다(맥 앱처럼 빼지 않고 null 로 남겨야 합칠 때 예전 시각이 돌아오지 않는다). 날짜가 없던 작업에 날짜를 넣을 때도 남아 있던 시각을 지운다. 날짜만 옮기면 시각은 그대로다. 시작 시각(`start_time`)은 iPhone 이 아직 시작일을 다루지 않아 건드리지 않는다.
- **지문은 키를 정렬한 직렬화로 만든다.** iOS 안에서는 항상 같고, Rust 와 바이트까지 같을 필요는 없다.
- **새 id** 는 `밀리초 * 1024 + tag`, 직전 id 보다 크게. tag 는 `welcome` 에서 받는다.
- **"나는 누구"**: 로그인 없는 서버에서는 직접 고르고 기기에만 저장한다. 로그인 서버에서는 `welcome.member` 가 정하고, 그동안 직접 고르기는 막는다.
- **기기 설정**(`settings.json`): 서버 주소, 기기 id, tag, 마지막 id, 나, 아직 안 올라간 변경, 푸시 토큰, 계정 이메일과 역할(`welcome.email`, `welcome.role`). 예전 빌드의 파일도 읽힌다(모든 필드 선택). **기기 토큰은 여기 두지 않고 Keychain 에 둔다.**

### 실제 Rust 코드로 교차 확인한 것 (1단계)

스크래치 폴더에서 `src/sync.rs`, `src/model.rs` 를 `#[path]` 로 불러오는 작은 Rust 프로그램으로 확인했다(레포 파일은 고치지 않음). iOS 가 보낸 사본이 맥 앱 `Data` 로 읽히고, `sync::merge` 후 메시지·답글·상태·새 작업·문서 수정이 모두 들어오며, 모르는 필드도 남는다.

## 오프라인 편집

- 편집은 연결 여부와 상관없이 된다. 막히는 경우는 로그인 화면이 떠 있는 동안(`needsSignIn`)뿐이다.
- 편집할 때마다 stamp 를 찍고, 새로 찍은 stamp·tombstone 을 "기다리는 변경"으로 기록해 저장한다. 서버에서 온 정본에 그 stamp(또는 더 새것)가 보이면 지운다. 상단 바에 "Offline · 2 changes waiting" 처럼 나온다.
- 다시 연결되면 `welcome` 의 정본을 먼저 merge 한 뒤 사본 전체를 push 한다. 그래서 합치기를 안 하는 가짜 서버에서도 두 기기의 오프라인 편집이 모두 남는다(테스트 `testOfflineEditsFromTwoDevicesBothSurvive`). 실제 서버는 merge 를 하므로 더 안전하다.
- 같은 항목을 둘이 오프라인으로 고쳐도 서로 다른 필드면 둘 다 남고, 같은 필드는 나중 변경이 이긴다(필드별 변경 시각 `SyncMeta.fields`, 맥 앱과 같은 규칙). 메시지, 댓글, 반응, 타이머는 각각 남는다.
- 서버가 `deltas` 를 말하면 welcome 뒤로는 바뀐 부분만 올리고(`Sync.delta`, `SyncSummary`) `delta` 메시지로 받는다. `rev` 를 놓치면 `resync` 로 전체를 다시 받는다.
- 앱이 켜진 채 다시 붙으면(잠깐 백그라운드, 네트워크 변경) hello 에 `have: {epoch, rev}` 를 넣는다. 같은 실행의 서버면 welcome 이 `snapshot` 없이 `since` 와 `part`(그 뒤로 바뀐 부분)로 답하고, 앱은 서버가 보낸 것만으로 만든 요약(`serverSummary`, 자기 push 는 뺀 것)에 `part` 를 합쳐 다음 push 의 기준으로 삼는다. 서버가 모르면 전체 사본이 온다. 다른 작업공간으로 바꾸거나 작업공간이 지워지면 이 요약을 잊는다(`forgetServerCopy`). 읽음 상태는 hello 의 `mine_parts` 로 바뀐 부분만(`mine_part`) 받는다(`takeMinePart`).

## 로그인 (실제 서버 프로토콜)

처음에는 서버가 없어서 `redeem`/`token` 메시지와 `auth_required` 같은 오류 코드를 제안해 두고 그대로 만들었다. 실제 서버(`server/src/lib.rs`, `crates/wb-net/src/protocol.rs` 의 `Msg`)는 그것을 구현하지 않았다. 지금 iOS 는 실제 서버의 방식만 쓴다. 해당 코드는 `Protocol.swift`, `Account.swift`, `Client.swift` 에 있다.

### 연결과 hello

- 주소는 `ws://host:port/ws`. 사람이 친 주소는 맥 앱(`wb_net::server_url`)처럼 바꾼다: `macmini` -> `ws://macmini:8787/ws`, `host:9000` -> `ws://host:9000/ws`, 경로가 없으면 `/ws` 를 붙인다. `wss://` 는 포트를 붙이지 않는다.
- 첫 메시지는 항상 `hello`. 없는 필드는 아예 보내지 않는다(빈 문자열이나 null 도 안 보냄). 서버는 필드가 있으면 쓰겠다는 뜻으로 읽는다.

```
hello {device, tag?, token?, invite?, claim?, email?, password?, new_password?, reset_code?}
```

서버는 위에서부터 처음 맞는 것을 쓴다.

1. `reset_code` + `email` + `new_password`: 비밀번호 재설정. 비밀번호를 바꾸고 이 기기를 로그인시킨다.
2. `invite`: 1회용 초대 코드. `new_password` 가 있으면 계정을 만든다(이미 있으면 바꾼다). 계정 이메일은 `email` 이 있으면 그것, 없으면 작업공간의 멤버 기록에 있는 이메일. 둘 다 없으면 이메일을 입력하라는 메시지로 거절한다. `new_password` 없이 오면 기기만 로그인시킨다(예전 앱).
3. `email` + `password`: 어느 기기에서나 계정 로그인.
4. `token`: 이 기기에 저장된 토큰.
5. `claim`: 빈 서버, 또는 `POST /workspaces` 로 막 만든 워크스페이스를 처음 차릴 때. 맥은 자기 워크스페이스를, iPhone 은 새로 만든 빈 워크스페이스(`NewWorkspace.swift`)를 올린다. iPhone 은 로그인 화면의 "서버 설정"(빈 서버, 새 비밀번호와 함께)과 설정 > 워크스페이스 > "워크스페이스 만들기"(소유자·관리자, 비밀번호 없이 내 계정 이메일로)에서 보낸다.

비밀번호는 8자 이상. 서버도 거절하고, 앱도 보내기 전에 막는다.

로그인 시도 하나가 연결 하나다. 앱은 시도할 때마다 새로 연결하고 그 hello 에 시도 내용을 담는다(시도 중에는 토큰을 같이 보내지 않는다). 저장된 토큰으로 붙을 때는 hello 에 토큰만 담는다.

### 서버 답

```
welcome {tag, snapshot: {...} | null, rev, member, role: "member" | "admin" | "owner", token?, email?, deltas?, epoch?, since?, part?}
error   {message, code?}
```

- `welcome.token` 이 있으면 새 기기 토큰이다. Keychain 에 서버 주소별로 저장한다(전과 같음).
- `welcome.email` 은 이 멤버의 계정 이메일이다. 없으면 아직 비밀번호가 없는 것(설정에 "No password yet").
- `welcome.member` 가 "나"가 된다. 실제 서버는 항상 보낸다. 가짜 서버의 로그인 없는 모드는 보내지 않고, 그때만 멤버를 직접 고르는 화면(ChooseMemberView)이 나온다.
- `error` 코드:
  - `"auth"`: 로그인 거절(틀린 코드·비밀번호, 취소됨, 모르는 토큰, 너무 많은 시도 모두). 서버가 연결을 닫는다. 앱은 다시 연결하지 않고 로그인 화면을 띄우며 `message` 를 그대로 보여 준다. 저장된 토큰으로 붙다가 거절되면(또는 연결 중에 접근이 취소되면) 토큰과 "나"를 지우고 "Signed out" 으로 보여 준다.
  - `"denied"`: 요청 하나만 거절. 연결은 유지. 화면 위에 잠깐 알림으로 보여 준다(설정의 비밀번호 저장이면 그 화면에 표시).
  - 코드 없음: 연결이 끊긴 것으로 보고 다시 연결한다.

### 로그인 화면 (SignInView)

처음 실행하면 서버 주소부터 묻는다(SetupView). 실제 서버는 새 기기를 항상 `auth` 로 거절하므로, 그 다음 로그인 화면이 나온다. 세 가지 모드가 있다.

- **Sign in** (기본): 이메일 + 비밀번호 -> `hello {email, password}`.
- **I have an invite code**: 초대 코드, 이메일(선택, "초대받은 이메일"), 비밀번호와 확인 -> `hello {invite, email?, new_password}`. 멤버 기록의 이메일은 앱이 알 수 없어서 이메일 칸은 비워 둘 수 있다.
- **Forgot password?**: 이메일 -> `POST /auth/forgot` -> 메일로 온 코드와 새 비밀번호 -> `hello {reset_code, email, new_password}`.

서버 메시지는 보낸 폼 아래에 빨간 글씨로 그대로 나온다. 연결 중에는 버튼이 진행 표시로 바뀐다. 로그인 화면에서는 저장된 사본이 있어도 보여 주지 않는다(취소된 기기가 계속 쓰는 것을 막기 위해).

### 비밀번호 찾기 (HTTP)

```
POST http(s)://host:port/auth/forgot   {"email": "..."}
-> 200 {"ok": true, "mail": true | false}
```

- 계정이 있든 없든 같은 답이다.
- `mail: false`: 이 서버는 메일을 못 보낸다. "owner 나 admin 에게 새 초대 코드를 받으라"고 안내한다.
- `mail: true`: `XXXX-XXXX-XXXX` 모양의 코드가 메일로 간다(30분 유효).
- 주소가 `wss://` 면 `https://`, 아니면 `http://`.

### 설정 화면의 계정

- "Signed in as <이름>" 과 계정 이메일(없으면 "No password yet").
- 이메일이 없으면 "Set a password"(이메일 + 비밀번호), 있으면 "Change password"(현재 비밀번호 + 새 비밀번호).
- 둘 다 `set_password {email, password, old_password?}` 를 보낸다. 성공하면 서버가 `account {email}` 을 보내고, 실패하면 `error {code: "denied"}`.
- Sign out 은 토큰과 "나"를 지우고 로그인 화면으로 간다.
- 그 아래 "Edit profile" 과 "Set status"(아래 "프로필과 상태").

### 초대 링크

```
workboard://join?server=<host[:port]>&code=<XXXX-XXXX-XXXX>&email=<선택>
```

- 값은 퍼센트 인코딩. `workboard` URL 스킴은 `Config/Info.plist` 의 `CFBundleURLTypes` 에 등록했다(빌드 설정 `INFOPLIST_FILE` 로 생성되는 Info.plist 에 합쳐진다).
- 링크를 열면(`.onOpenURL`) 서버 주소를 그 서버로 바꾸고, 초대 코드와 이메일을 채운 "I have an invite code" 폼을 보여 준다.
- 다른 서버에 로그인된 상태면 먼저 묻는다("Switch servers?"). 바꾸면 지금 워크스페이스는 사본·로그인·아직 안 올라간 변경째로 이 iPhone 에 보관되고(아래 "워크스페이스 전환"), 새 서버는 자기 사본으로 시작한다. 다른 작업공간끼리 합쳐지면 안 되기 때문이다. 같은 서버에 이미 로그인돼 있으면 "로그아웃하고 이 초대를 쓸지" 묻는다.
- 초대 코드 칸에 링크 전체나 링크가 든 메일 본문을 붙여 넣어도 서버·코드·이메일을 뽑아 채운다. 서버의 웹 페이지 링크(`http://host:port/join?code=...&email=...`)도 읽는다.
- 앱 실행 인자 `-wbOpenURL <링크>` 로도 열 수 있다(테스트용).

## 통화 (3·4단계)

- 대화 화면 위쪽 헤드폰 버튼: 누르면 음성 Huddle, 길게 누르면 "Start with video".
- 앱이 `POST http(s)://<서버 주소와 같은 host:port>/call-token` 에 `{"channel": id}` 와 `Authorization: Bearer <기기 토큰>` 을 보낸다(서버 설계 3단계). 답 `{"url", "token", "room"}` 으로 LiveKit 방에 들어간다.
  - 404/405/501: 통화가 없는 서버로 보고, 맥 앱 `start_call` 처럼 "Started a call" 메시지(Jitsi 링크)를 올리고 Safari 로 연다.
  - 401/403: "Sign in again to join huddles."
  - 그 밖의 실패(LiveKit 서버에 못 붙음 등): 통화 화면에 이유와 Close 버튼.
- 통화 화면: 참가자 격자(영상이 켜져 있으면 영상, 아니면 아바타), 말하는 사람은 연보라 테두리, 음소거 아이콘, 버튼은 Mute / Video / Leave. 아래로 내리면 탭 위에 "Huddle in progress" 바가 남고, 누르면 돌아온다.
- 방 이름은 채널마다 하나(`workboard-<채널 id>`)라 같은 채널에서 누른 사람끼리 같은 방에 들어간다. LiveKit 참가자 identity 는 `member-<id>` 로 가정하고 이름·아바타를 찾는다.
- Info.plist 에 마이크·카메라 문구와 백그라운드 오디오를 넣었다.
- **확인한 것:** 토큰 요청, JWT 서명(가짜 서버, dev 키), 통화 없는 서버에서의 링크 대체, 통화 서버에 못 붙을 때의 실패 표시.
- **확인 못 한 것:** 실제 LiveKit 서버로 음성·영상 주고받기. 이 맥에 livekit-server 를 설치하지 않았고(사용자 결정), 시뮬레이터는 카메라가 없다. 실기기 두 대와 livekit-server 가 있어야 확인할 수 있다.

### CallKit (2026-11-16)

- 허들을 시작하거나 참여하면 CallKit 에 나가는 통화로 알린다(`ios/Workboard/CallKit.swift`). 잠금 화면, 상태 막대, 제어 센터에 통화로 보이고, 음소거와 끊기는 앱과 시스템 화면 어느 쪽에서 눌러도 같이 바뀐다.
- CallKit 이 오디오 세션을 맡는다. LiveKit 의 자동 세션 설정을 끄고, CallKit 이 세션을 켤 때(`didActivate`) LiveKit 오디오 엔진을 허용한다. 통화가 끝나면 LiveKit 자동 설정으로 돌아간다.
- 방이 스스로 끊기면(서버·네트워크) CallKit 에도 끝났다고 알린다. 걸려 오는 통화 벨은 없다(VoIP 푸시 필요).
- 시뮬레이터에는 CallKit 이 없어서 그때는 CallKit 없이 예전처럼 돈다. **실기기에서는 아직 확인하지 못했다.**

### 화면 공유 (2026-12-05)

**보기.** 누가 화면을 공유하면(LiveKit 소스 `screen_share`) 허들 화면 가운데를 그 화면이 채운다. 맥 규칙(`src/app/huddle.rs`, `src/app/huddle/panel.rs`)을 `HuddleScreens`(WorkboardKit)로 옮겼다.

- 화면 아래에 "Alex Kim's screen"(한국어 "Alex Kim님의 화면"), 그 아래에 모두의 타일이 정사각형 띠(옆으로 넘김)로 붙는다. 이름은 워크스페이스 멤버 이름을 먼저 쓴다.
- 여럿이 공유하면 맥처럼 identity 순으로 위아래로 쌓고 높이를 똑같이 나눈다(너비는 `min(폭, 높이/비율)`). 공유가 끝난 화면은 빠지고, 남은 게 없으면 원래 참가자 격자로 돌아간다.
- iPhone 은 자기 화면을 무대에 그리지 않는다(기기 전체를 공유하면 그 화면 안에 다시 들어간다). 대신 맥처럼 "Sharing your screen"(내 화면 공유 중) 표시가 제목 아래에 뜬다.
- 화면을 누르거나 오른쪽 위 확대 버튼을 누르면 전체 화면(`ScreenViewer`)으로 열린다. 손가락 두 개로 확대(최대 6배), 두 번 탭하면 2.5배/원래대로, 확대된 상태에서만 끌어서 이동, 확대 안 된 상태에서 옆으로 넘기면 다음 공유 화면, 한 번 탭하면 위 막대가 숨는다. 위에 "1 of 2" 처럼 몇 번째인지 나온다.
- 앱은 원래 세로 고정인데, 전체 화면 보기에서만 기기를 돌리면 같이 돈다(`ScreenOrientation`, `AppDelegate.supportedInterfaceOrientationsFor`). 회전 잠금을 켠 사람을 위해 왼쪽 위 Rotate 버튼이 가로·세로를 바꾼다. 닫으면 세로로 돌아온다. 보고 있던 화면이 끝나면 다음 화면으로 넘어가고, 하나도 없으면 닫힌다.
- 허들을 아래로 내리면 탭 위 막대가 "Alex Kim's screen · tap to view" 로 바뀐다.
- 화질: 방을 `adaptiveStream`·`dynacast` 로 연다. 영상이 그려지는 크기에 맞는 층을 서버가 보내고(맥 `quality::layer_for` 와 같은 역할), 안 보이는 영상은 받지 않는다.
- 함께 고친 버그: 참가자 타일 목록이 LiveKit `Participant` 자체를 키로 썼는데, 이 객체의 hash 는 말하기·트랙 상태까지 포함해서 바뀐다. 두 번째 사람이 들어오거나 말하면 SwiftUI 가 앱을 멈췄다. `ObjectIdentifier` 로 바꿨다.

**보내기.** 기기 전체 화면을 ReplayKit 방송 업로드 확장(`ios/WorkboardBroadcast`, `WorkboardBroadcast.appex`)으로 공유한다. 다른 앱으로 넘어가도 계속 보인다.

- 허들 화면 작은 버튼 줄의 Share screen(겹친 사각형 아이콘)을 누르면 LiveKit `BroadcastManager.requestActivation()` 이 iOS 방송 시트를 Workboard 를 골라 둔 채 연다. 방송이 시작되면 LiveKit 이 그 프레임을 이 허들의 화면 공유 트랙으로 올린다. 같은 버튼(켜진 상태), iOS 상태 막대의 빨간 표시, 허들 나가기 중 어느 것으로든 끝난다.
- 확장은 `LKSampleHandler` 를 물려받기만 한다. LiveKit 은 이름으로 짝을 찾는다: 확장 번들 ID 는 앱 번들 ID + `.broadcast`(`com.seojigwon.workboard.broadcast`), 앱 그룹은 `group.` + 앱 번들 ID(`group.com.seojigwon.workboard`, 두 entitlements 모두 `group.$(WB_BUNDLE_ID)`). 프레임은 앱 그룹 폴더의 소켓으로 앱에 넘어간다. 허들 밖에서(제어 센터) 방송을 시작하면 받을 소켓이 없어 바로 끝난다.
- 보내는 설정은 맥 화면 공유(`crates/wb-voice/src/quality.rs`)와 같다: 긴 변 최대 1920, 초당 10프레임, 2.5 Mbps, 작은 보기용 960 너비·초당 5프레임 층 하나. 화면은 해상도를 지키고 프레임을 버린다(LiveKit 기본이 화면 공유에 그렇게 한다).
- iOS 27 의 LiveKit 은 확장 없이 앱 안에서 ScreenCaptureKit 으로 잡는 쪽을 기본으로 하지만, 그건 앱이 백그라운드로 가면 그 용도의 백그라운드 모드가 없으면 멈춘다. 배포 대상이 iOS 17 이라 확장은 어차피 필요해서, 모든 버전에서 확장을 쓴다(`useScreenCaptureKit: false`).
- 프로젝트: 번들 ID 를 프로젝트 설정 `WB_BUNDLE_ID` 에서 앱(`$(WB_BUNDLE_ID)`)과 확장(`$(WB_BUNDLE_ID).broadcast`)이 같이 가져간다. `scripts/ipad-device`·`scripts/ipad-testflight` 는 이 프로젝트를 빌려 Desk 앱을 만들기 때문에 `PRODUCT_BUNDLE_IDENTIFIER` 대신 `WB_BUNDLE_ID` 를 바꾸고, 앱 그룹이 없는 `ios/ipad-egui/Desk.entitlements` 로 서명한다(확장은 `…desk.broadcast` 로 같이 빌드되고 Desk 앱에서는 빠진다). 확장은 LiveKit 을 링크하지만 프레임워크는 앱의 `Frameworks` 것을 쓴다(`@executable_path/../../Frameworks`). appex 안에 `Frameworks` 폴더가 생기면 App Store 가 거절하므로 빌드 결과에 없는 것을 확인했다. 확장의 `MARKETING_VERSION` 은 앱과 같아야 해서 버전 올리기는 지금처럼 모든 `MARKETING_VERSION = x;` 를 바꾸면 된다.
- TestFlight: 자동 서명(`-allowProvisioningUpdates`)이 새 App ID 와 앱 그룹을 등록해 줄 것으로 본다. 안 되면 사람이 Apple Developer 에서 등록한다(`docs/macbook/README.md`).

**확인한 것.**

- `swift test`: `HuddleScreensTests` 8개(순서·크기·보던 화면 고르기), `BroadcastSetupTests` 4개(확장 이름, 버전 일치, 앱 그룹, 확장 Info.plist).
- 실제 livekit-server(17880 포트) + 가짜 서버 + `screen_sharer` 로 iPhone 16 Pro 시뮬레이터에서 화면 보기, 카메라 타일과 함께인 배치, 둘이 공유할 때, 공유가 끝날 때, 전체 화면, 가로 회전, 375pt 폭·한국어를 스크린샷으로 확인했다.
- 확장: 빌드된 앱의 `PlugIns/WorkboardBroadcast.appex`(Info.plist, 번들 ID, 버전, 앱 그룹 entitlements), iOS 가 확장을 등록함(PlugInKit "plugin INSTALLED … contained in com.seojigwon.workboard"), Share screen 이 ReplayKit 피커를 누름(`RPSystemBroadcastPickerView buttonPressed` → `setBroadcastPickerPreferredExt`).
- `ScreenShareUITests`(LiveKit 과 공유자가 있어야 해서 `TEST_RUNNER_WB_SCREEN_SHARE=1` 일 때만)는 `build-for-testing` 으로 컴파일만 했다. 이 맥의 Xcode 16.4 로는 UI 테스트를 돌릴 수 없다.

**확인 못 한 것.** 시뮬레이터에는 방송 시트가 없어서 iPhone 에서 실제로 화면을 보내는 것, 그 화면이 맥·다른 iPhone 에 보이는 것은 실기기에서만 확인할 수 있다. 손가락 확대·끌기는 시뮬레이터에서 직접 해 보지 못했다(코드만). TestFlight 서명, Desk 스크립트의 서명도 아직 돌려 보지 않았다.

**다시 해 보기.** 시뮬레이터는 127.0.0.1 로는 LiveKit 미디어(ICE)에 못 붙는다. livekit-server 에 맥의 LAN 주소를 준다.

```sh
ip=$(ipconfig getifaddr en0)
livekit-server --dev --bind 127.0.0.1 --bind "$ip" --node-ip "$ip"   # 또는 config 의 rtc.node_ip
(cd ios/WorkboardKit && swift run wb-fake-server --port 18790 --livekit-dev)
cargo run -p wb-voice --example screen_sharer -- --url ws://127.0.0.1:7880 --secret secret \
    --room wb-301 --identity 2-mac --name "Alex Kim" --camera 200,120,60
#   --identity 3-pc --color 30,150,90 --size 1280x1024 : 두 번째 공유자
#   --secs 60 : 60초 뒤 공유를 멈추고 나간다(끝날 때 확인)
#   --picture FILE --size WxH : 날 RGB 파일을 화면으로
```

앱을 `-wbServer ws://127.0.0.1:18790 -wbOpen channel:301` 로 띄우고 헤드폰 버튼으로 허들에 들어간다. 부하가 큰 맥에서는 첫 입장이 ICE 시간 초과로 실패할 때가 있다. 다시 들어가면 된다.

## 알림

- **로컬 알림:** 서버에서 온 정본에 다른 사람이 쓴 새 메시지·답글이 있으면, 지금 보고 있는 대화가 아닐 때 알림을 띄운다. 앱이 백그라운드로 막 들어갔을 때도 연결이 살아 있는 동안은 뜬다.
- **권한 요청:** 앱 시작 때 바로 묻지 않고, 채팅 목록의 "Turn on" 카드나 설정의 "Turn on notifications" 를 누를 때 묻는다.
- **알림 누르기:** 그 대화(답글이면 스레드까지)를 연다.
- **원격 푸시(APNs):** 권한을 받으면 원격 알림을 등록하고, 받은 기기 토큰을 `push_token {token, platform: "ios", env}` 로 서버에 보낸다(연결할 때마다 다시 보냄). 앱이 이해하는 페이로드는 아래와 같다.

```json
{"aps": {"alert": {"title": "Alex Kim in #general", "body": "..."}, "sound": "default", "thread-id": "ch-301"},
 "channel": 301, "parent": 311, "id": 990, "ts": 1795448200}
```

  `id`·`ts` 는 2026-11-24 부터 붙는다. 그 메시지를 읽으면(이 iPhone 이든 맥이든) 알림 센터에서 지운다. 맥에서 읽은 것은 서버가 조용한 푸시(`content-available`)로 알려 준다. 자세한 것은 `docs/server-design.md` "다른 기기에서 읽은 것을 iPhone 알림에 반영".

- **슬랙식 메시지 알림(2026-12-09):** DM·채널 메시지 알림은 슬랙처럼 보낸 사람 프로필 사진을 아이콘으로 쓰고(오른쪽 아래에 작은 앱 아이콘), 맨 위에 보낸 사람 이름, 채널이면 그 아래 `#general`, 그 아래 메시지를 보인다(iOS 커뮤니케이션 알림, `INSendMessageIntent`). 멘션·키워드·스레드 답글도 같은 모양이다. 허들·반응·작업 알림은 예전 그대로다.
  - 서버 푸시: 메시지 푸시에 `"mutable-content": 1`, `"from": {"id", "name", "photo"}`(사진 파일의 sha256, 봇은 `id` 없이), 채널이면 `"place": "#general"` 이 붙는다(`server/src/push.rs` `sender_card`). iOS 가 푸시를 알림 서비스 확장(`ios/WorkboardNotifications`, 번들 ID `<앱>.notifications`)에 넘기고, 확장이 `MessageSender`(WorkboardKit)로 읽어 `MessageNotification`(WorkboardShared)으로 모양을 바꾼다. 원래 제목("Bo in #general")은 확장이 실패하거나 시간이 지나면 그대로 보이는 대비용이고, 예전 앱도 이것을 본다.
  - 앱이 띄우는 로컬 알림도 같은 `MessageNotification` 을 거친다(`Notifier.post`, `Note.author`·`Note.place`).
  - 봇의 그림(2027-01-01): 채팅에 보이는 것과 같은 그림을 쓴다. GitHub 메시지는 `"icon": "github"`(GitHub 마크), 워크스페이스 봇은 `"icon": "workboard"`(앱 아이콘)와 오너가 고른 아이콘이 있으면 그 `"photo"` 가 `from` 에 붙는다(`server/src/push.rs` `bot_card`). 앱이 두 그림을 `Avatars/github.png`·`Avatars/workboard.png` 로 넣어 두고(iPhone `AvatarBridge`, Mac·iPad Desk `src/app/bot_photo.rs`), 확장이 `MessageSender.pictures` 로 찾는다. 웹훅·명령·워크플로는 그림이 없어 이름 머리글자로 뜬다.
  - 사진: 확장은 서버에 붙지 않는다(로그인 토큰은 앱의 Keychain 에만 있다). 앱이 작업공간을 볼 때마다(`Notifier.scan`) `AvatarBridge` 가 팀원 사진을 받아 180px PNG 로 앱 그룹 폴더 `Avatars/<sha256>.png` 에 둔다. 아직 복사되지 않은 사진(새 팀원, 열지 않은 다른 작업공간)이면 사진 없이 앱 아이콘으로 뜬다.
  - 켜는 조건: 앱 entitlement `com.apple.developer.usernotifications.communication`, Info.plist `NSUserActivityTypes` 의 `INSendMessageIntent`. Apple Developer 의 App ID `com.seojigwon.workboard` 에 Communication Notifications 를 켰다(2026-12-09, iPad Desk 의 `com.seojigwon.workboard.desk` 도). 새 확장의 App ID 는 자동 서명이 만든다. iPad Desk 앱도 같은 확장으로 같은 모양이 된다(`docs/ipad.md` "알림").
  - Mac 앱(2026-12-09): 같은 모양. 앱이 켜져 있을 때 띄우는 배너는 Rust 가 직접 만든다(`src/notifier.rs` `Sender`, 보낸 사람은 `src/app/notify.rs` `note_sender`). 앱이 꺼져 있을 때 오는 푸시는 같은 Swift 코드(`NotificationService`·`MessageNotification`·`AppGroup`·`MessageSender`)를 `scripts/bundle.sh` 가 WorkboardKit 없이 `swiftc` 로 컴파일한 `Contents/PlugIns/WorkboardNotifications.appex` 가 바꾼다. macOS 는 그룹 대화에 사진을 줄 수 없어(`setImage(_:forParameterNamed:)` 이 macOS 에 없다) 채널도 보낸 사람 사진에, 이름 아래 부제목 줄로 `#general` 을 넣는다. 사진은 앱이 앱 그룹 `K6599UJ4KM.local.workboard.app`(팀 ID 로 시작해 Developer ID 프로필이 필요 없다) 폴더 `Avatars/` 에 복사한다(`src/os.rs` `shared_folder`). App ID `local.workboard.app` 에 Communication Notifications 를 켜고 `Resources/Workboard.provisionprofile` 을 다시 받았다. 확인한 것: 서명한 번들이 새 권한으로 실행되고 푸시 토큰을 받는 것, `pluginkit` 에 확장이 잡히는 것, 시험 배너가 제목 "Bo Lee"·부제목 `#general`(DM 은 없음)로 바뀌어 전달되는 것. 확인 못 한 것: 실제 화면의 사진 모양과 앱을 끈 뒤의 서버 푸시(다음 배포본으로).
  - 확인한 것: 시뮬레이터에서 앱의 로컬 알림이 사진·이름·`#general`·본문으로 뜨는 것(DM 은 `#` 줄 없음), `AvatarBridge` 가 테스트 서버의 사진을 앱 그룹 폴더로 복사하는 것(`wb-cli URL photo FILE --as 2` 로 사진을 넣었다). 확인 못 한 것: `xcrun simctl push` 는 알림 서비스 확장을 부르지 않아(로그에 `mutableContent: YES` 인데 확장 실행 없음) 서버 푸시 쪽은 실기기에서 봐야 한다.
- **서버 쪽(2026-11-16):** workboard-server 가 `push_token` 을 기기별로 저장하고, 새 메시지·멘션·DM 이 오면 위 모양으로 APNs 에 보낸다(답글이면 `parent` 와 `"subtitle": "Thread reply"` 도). 보낸 사람 자신의 기기와 **지금 서버에 연결된 기기**에는 보내지 않는다. 연결된 앱은 로컬 알림을 띄우므로 "그 대화를 보고 있는 기기" 를 이것으로 대신했다. 규칙 전체는 `server/src/push.rs` 맨 위와 `docs/server-design.md` 7단계.
- **푸시 설정(2026-11-16):**
  1. 번들 ID 는 `com.seojigwon.workboard`(UI 테스트는 `com.seojigwon.workboard.uitests`), 팀은 `K6599UJ4KM` 이다. Apple Developer 의 App ID 에 Push Notifications capability 를 켰고, `Config/Workboard.entitlements`(`aps-environment`)를 `CODE_SIGN_ENTITLEMENTS` 에 연결했다.
  2. APNs 키는 "Workboard APNs"(Key ID `7NH56246WD`, Team Scoped, Sandbox & Production). `.p8` 파일은 비밀이라 레포에 넣지 않는다. Mac mini 서버 폴더에 두고 `apns.json` 을 쓴다(`docs/macmini/README.md`). `topic` 은 위 번들 ID.
  3. Mac mini 에 키와 `apns.json` 을 두었고, 서버가 APNs 를 켠 로그를 확인했다(2026-11-16). 남은 일: 실기기에서 앱을 끄거나 백그라운드로 보낸 뒤 다른 사람이 DM 을 보내 배너가 뜨는지 본다. Xcode 로 설치한 개발 빌드는 `env: "development"` 라 sandbox 로, 그 밖의 빌드는 `"production"` 으로 간다.
- **확인한 것:** 권한 허용 -> 다른 탭에서 메시지 도착 -> 배너 -> 눌러서 #general 열기(UI 테스트).
- **확인 못 한 것:** `xcrun simctl push` 로 원격 페이로드를 보냈을 때 배너가 뜨는 것은 이 시뮬레이터에서 확인하지 못했다. 추측: 테스트가 끝난 뒤 권한 상태가 바뀌었거나, 이 iOS 27 시뮬레이터의 동작 차이일 수 있다. 실기기에서 다시 확인해야 한다.

- **로그아웃·서버 바꾸기(2026-11-16):** 빈 토큰으로 `push_token` 을 보내 그 서버가 이 기기에 알림(메시지 미리보기)을 그만 보내게 한다. 연결돼 있으면 그 연결로, 아니면 예전 기기 토큰으로 잠깐 따로 붙어서 보낸다. 서버에 닿지 못하면 기억해 두었다가 연결할 때마다 다시 시도한다(`SyncClient.stopPushes`).

## 3차 고침 (2026-11-16)

- **관리:** 설정 > Team(소유자·관리자만). People 에서 사람별 역할·기기 수를 보고, 초대 코드 만들기(서버가 메일로 보냈으면 그 주소를 보여 주고, 복사·공유 링크), 역할 바꾸기, 접근 빼기. Backups(소유자만)에서 백업 목록과 되돌리기. 서버 규칙(`Hub::request`)을 `AccessRules` 로 옮겨 할 수 없는 버튼은 숨긴다. 메시지: `create_invite`/`invite`, `set_role`, `revoke`, `access_list`/`access`, `backup_list`/`backups`, `restore`/`restored`.
- **휴지통:** 작업·문서를 지우면 다른 사람에게는 지워지고(tombstone), 이 iPhone 의 휴지통(`trash.json`, 맥의 `TrashItem` 모양, 서버로 안 감)에 사본이 남는다. 설정 > Workspace > Trash 에서 되살리면 모두에게 돌아온다(revive).
- **자동화:** 상태 자동화의 "move"(하위 작업과 상태 맞추기), Multiple Assignees 꺼짐이면 담당자 바꾸기, "assigned to" 줄에 `target`.
- **멘션:** 메시지·답글·댓글을 쓸 때와 메시지를 고칠 때 `mentioned_ids` 와 같은 규칙으로 `mentions` 를 채운다(`Mentions.swift`).
- 허들·통화 카드는 고칠 수 없다. 새 채널에 `creator`. 영상은 파일에서 바로 올리고(sha256 도 조금씩 읽어서 계산) 통째로 메모리에 읽지 않는다.

## 4차 고침 (2026-11-16)

- **휴지통은 지운 사람 것:** 로그아웃할 때, 서버가 로그아웃시킬 때(`auth`), 다른 사람이 로그인하거나 골라질 때 비운다. 누가 지웠는지는 `settings.trashOwner` 에 둔다(예전 빌드의 휴지통은 지금의 "나" 것으로 본다).
- **사본도 그 사람 것(2026-12-10):** 사본에는 그 사람만의 것(혼자 보는 AI 대화, 읽은 위치, 별표, Inbox, 알림 설정, `extra.mine_sync`)이 들어 있다. 누구의 사본인지는 `settings.copyOwner` 에 둔다(예전 빌드는 지금의 "나"). 로그아웃 뒤 서버가 다른 사람을 들이면(welcome 의 member 가 다르면) 사본과 그 사람의 아직 안 올라간 변경을 지우고 서버 사본을 통째로 받는다(맥은 로그아웃 때 사본을 지운다). 같은 사람이 다시 들어오면 사본이 그대로다. 로그인 없는 서버에서 손으로 다른 사람을 고르면 팀 몫은 두고(고를 사람 목록이 거기 있다) 개인 몫만 지운다(`Sync.forgetPersonal`). AI 화면은 남이 혼자 보는 대화를 보여 주지 않는다.
- **되살리면 파일도 다시 올린다:** 휴지통에서 되살린 항목의 사진·영상·스틸을 이 iPhone 캐시에서 찾아, 서버에 `HEAD` 로 있는지(크기까지) 묻고 없으면 `PUT` 한다(맥의 `reupload_files`). 서버에 닿지 못하면 `settings.reuploads` 에 남겨 다음 연결 때 다시 한다. 이를 위해 여기서 보낸 파일도 캐시(`WorkboardFiles`, 다운로드와 같은 이름)에 남긴다.
- **로컬 알림 규칙:** 방금(10분 안에) 쓴 메시지만 알리고, 휴지통에서 돌아온 것(`extra.sync.revived` 에 id 가 있거나, 돌아온 대화보다 5분 넘게 먼저 쓴 것)은 뺀다. 서버 푸시 규칙(`push::notes`)과 같고 나이 제한만 짧다. 되살아난 대화나 새로 공유된 대화의 옛 메시지로 알림이 쏟아지지 않는다.
- **관리 요청 답 맞추기:** 보낸 요청을 순서대로 기억하고(`asks`), 서버가 한 연결의 요청에 차례로 답하는 것을 이용해 답과 거절을 그 요청에 붙인다. 아무도 묻지 않은 `access`(누군가 바꾼 뒤 모두에게 감)는 그 요청의 답처럼 보일 때만(역할 바꾸기면 그 역할이 보일 때 등) 답으로 친다. `put_back` 거절과 "too old" 거절은 요청의 답이 아니라 화면 위 알림이다.
- **영상 스틸은 덤:** 스틸 올리기가 실패해도 영상은 `thumb` 없이 간다(맥과 같음).
- **멘션 고르기:** 메시지 칸에서 단어 첫머리에 `@` 를 치면 사람 목록(나와 초대 중인 사람은 빼고, 친 글자로 시작하는 이름, 동명이인은 이메일로 구별)이 뜬다. 고른 사람의 id 를 `picked` 로 넘겨 `mentions` 에 남기므로, 같은 이름이 여럿이어도 고른 사람만 멘션된다. 메시지·답글·작업 댓글 모두.
- **UI 테스트:** 오프라인 테스트는 주소를 바꾸지 않고 18789 서버를 `/admin/offline` 으로 잠깐 없앴다가 되돌린다(주소를 바꾸면 앱이 사본을 버리는 게 맞다). 비밀번호 칸은 `-wbNoPasswordAutoFill` 로 강한 비밀번호 시트를 끄고, 칸에 글자 수가 다 찰 때까지 기다린다.

## 5차 고침 (2026-11-16)

- **가져온 Slack 메시지는 알리지 않는다:** 맥이 Slack 내보내기에서 가져온 메시지에는 `imported`("slack:<채널>:<ts>")가 붙는다. 옛 기록이므로 로컬 알림과 안 읽은 수(탭 배지)에서 뺀다(맥의 `notify.rs`, `unread_here` 와 같음). 필드는 JSON 에 온 그대로 남아 이 iPhone 이 고친 사본에도 그대로 실려 간다.
- **관리 요청 답은 순서로만 맞춘다:** 서버는 `set_role`·`revoke` 의 답(`access_for`)을 잠금을 푼 뒤에 만든다. 그래서 다른 관리자가 같은 사람을 동시에 바꾸면 답에 요청한 역할이 안 보일 수 있고, 4차의 "답처럼 보일 때만" 규칙으로는 요청이 계속 남아 나중의 상관없는 거절을 가로챘다. 이제 답의 내용은 보지 않는다. 가장 오래된 요청이 목록을 바라는 것(`access_list`·`set_role`·`revoke`)이면 그다음 오는 `access` 가 그 답이다. 그 앞에 다른 종류의 요청이 기다리고 있으면 `access` 는 누군가 바꾼 뒤 모두에게 간 것으로 보고 목록만 받는다. 거절은 여전히 가장 오래된 요청의 것이다.
- **답이 안 오면 놓아 준다:** 요청마다 보낸 시각을 두고(`asked`), 15초(초대 코드는 메일을 보내고 되돌리기는 작업공간 전체를 바꾸므로 60초) 안에 답이 없으면 목록에서 뺀다. 관리 요청이면 People·Backups 화면에 "The server didn't confirm that in time..." 이라는 회색 안내(`adminUnconfirmed`)를 띄우고, 비밀번호 바꾸기면 실패로 보여 다시 하게 한다. 바뀌었을 수도 있으므로 오류로 보이지 않는다. 새 요청을 보내면 안내는 사라진다.
- **남는 한계:** 다른 관리자의 변경으로 생긴 `access` 가 내 요청이 서버에 닿기 전에 출발하면, 그것을 내 요청의 답으로 받는다. 진짜 답은 기다리는 요청이 없으면 목록으로만 쓰이므로 화면은 맞다. 이때 내 요청이 거절되면 그 거절은 관리 화면 오류 대신 화면 위 알림으로 보인다.
- **가짜 서버:** 실제 서버처럼 `access` 변경 알림을 요청한 연결에도 (답 다음에) 보낸다. 테스트용으로 `meddleBeforeNextAnswer(member:role:)`(답을 만들기 직전에 다른 관리자가 같은 사람을 바꿈)와 `dropNextAnswer()`(다음 관리 요청에 답하지 않음)가 있다.

## 6차 고침 (2026-11-16)

- **요청 하나에 답 하나:** 서버가 변경 뒤에 모든 연결에 보내던 `access` 가 요청한 연결에도 (답 바로 뒤에) 가서, 관리 요청 둘을 잇달아 보내면 그 `access` 가 둘째 요청의 답으로 잡히고 둘째 요청의 거절은 화면 위 알림으로 갔다. 이제 실제 서버는 변경을 요청한 연결에는 이 알림을 보내지 않고, `access` 에 `answer`(true: 이 연결의 요청에 대한 답, false: 묻지 않았는데 보낸 것)를 붙인다. iPhone 은 `answer: true` 인 목록만 답으로 친다. 그래서 다른 관리자의 변경으로 생긴 `access` 가 내 답보다 먼저 와도(5차의 "남는 한계") 내 요청을 가로채지 않는다. `answer` 가 없는(예전) 서버에는 5차의 순서 규칙을 그대로 쓴다.
- **늦은 답은 그 요청의 것:** 기다리다 놓아 준 요청도 목록(`asked`)에 표시(`givenUp`)만 하고 남겨 둔다. 서버는 요청마다 순서대로 꼭 답하므로, 나중에 온 답은 놓아 준 그 요청이 가져가고 그 뒤 요청의 답·거절은 제자리에 간다. 늦은 답이 다 오면 "didn't confirm" 안내가 사라지고, 늦은 거절은 더 새 요청이 기다리지 않을 때 그 안내 대신 관리 화면 오류로, 기다리면 화면 위 알림으로 보인다. 놓아 준 뒤 그 열 배를 기다려도 안 오는 답은 잊는다. 연결이 끊기면 모두 비운다.
- **가짜 서버:** 실제 서버처럼 요청한 연결에는 변경 알림을 보내지 않고 `answer` 를 붙인다. `dropNextAnswer()` 대신 `lateNextAnswer(after:)`(다음 관리 요청의 답을 N초 늦게, 그동안 그 연결로 가는 것도 붙잡음)가 있다. `meddleBeforeNextAnswer` 는 다른 관리자의 목록을 내 답보다 먼저 보낸다. 비밀번호를 정하면 실제 서버처럼 모든 연결에 `access` 를 보낸다.
- **실제 서버를 바꿨다:** Mac mini 에서 서버를 다시 설치해야 한다. 그 전까지 예전 서버에서는 잇달아 보낸 관리 요청의 거절이 화면 위 알림으로 갈 수 있다(앱은 그대로 동작한다).

## 새 대화·하위 작업·체크리스트 (2026-11-16)

메시지 고치기·지우기·고정, 채널 만들기는 2차 고침 때 들어갔다(`MessageActionsUITests`). 이번에 남은 일상 편집을 더했다.

- **새 DM:** Chat 위 "New message" 버튼 → 사람 고르기 → 그 사람과의 대화가 열린다(`Edits.openDM`, 맥의 `ChatAction::Dm`). 이미 있으면 그 대화를 연다. 두 기기가 따로 만든 사본이 여럿이면 맥이 보여 주는 것(메시지가 있는 것, 그다음 오래된 것)을 고른다. 정확히 두 사람인 대화만 같은 것으로 본다(맥은 두 사람이 다 들어 있으면 같다고 본다). 새 DM 에는 맥처럼 `creator` 를 쓰지 않는다.
- **하위 작업:** 작업 화면 Subtasks 의 "Add subtask" 칸. 부모의 목록에, 담당자 없이 만든다(맥의 "Add subtask"). `Edits.addTask(parent:)`.
- **체크리스트:** 작업 화면에 "완료/전체" 개수와 항목. 추가, 눌러서 체크, 밀어서 지우기. 맥에서 정한 항목 담당자는 그대로 두고 아바타로 보여 준다. 바꾸면 작업의 `updated` 만 바꾸고 기록 줄은 남기지 않는다(맥 작업 창과 같다).
- **검증:** `EditTests` 4개(DM 재사용·사본 고르기·하위 작업·체크리스트), UI 테스트 `NewItemsUITests` 2개(DM 시작 후 같은 대화 다시 열기, 하위 작업 추가·체크리스트 추가·체크·지우기·하위 작업 열기).

## 맥과 같은 작업 화면 (2026-11-17)

맥에서는 되고 iPhone 에서는 안 되던 작업 기능을 채웠다. 기록 줄은 팀원이 맥에서 같은 줄을 읽으므로 맥의 영어 문구를 그대로 쓴다.

- **작업 필드** (`TaskFields.swift`, 화면은 `TaskFieldViews.swift`): 작업 종류(Task/Milestone), 시작일과 시작·마감 시각, 반복(맥처럼 마감일이 없으면 오늘), 시간 추정("2h 30m" 등 맥의 `parse_estimate` 그대로, 5분 안의 내 기록 줄은 고쳐 씀), 지켜보는 사람, 태그(소문자, 써 본 태그 제안), 시간 기록(사람마다 타이머, 기록 추가·삭제, 예전 주인 없는 타이머 규칙), 관계(Waiting on·Blocking·Linked, Blocking 은 상대 작업에 Waiting on 으로 저장), 커스텀 필드(텍스트·숫자·드롭다운·체크박스·날짜, 빈 값은 지움). 작업 이름·설명 변경도 맥처럼 기록한다.
- **체크리스트:** 길게 눌러 이름 바꾸기, 담당자, 하위 작업으로 바꾸기.
- **작업 메뉴:** 복제(하위 작업까지, 시간 기록 없이), 다른 목록으로 옮기기, 다른 작업의 하위 작업으로/최상위로, 보관.
- **목록 보기:** List·Board·Calendar(목록 화면 오른쪽 위, 목록마다 이 폰에 기억). Board 는 상태별 열, 카드를 다른 열로 끌거나 카드의 "..." 메뉴로 상태를 바꾸고, 열의 + 로 그 상태에 작업을 만든다. Calendar 는 월 달력에 시작일~마감일 구간, 고른 날의 작업과 그날 작업 추가, 날짜 없는 작업(밀어서 고른 날로).
- **스페이스·폴더·목록** (`SpaceEdits.swift`, `SpaceViews.swift`): 새 스페이스(기본 상태와 "List"), 새 폴더·목록, 이름 바꾸기, 색, 보관. 상태 편집(이름·종류·색, 추가는 완료 상태 앞에, 지우면 그 작업은 같은 종류 상태로 옮기고 기록, 이름을 바꾸면 작업과 자동화가 따라감). 보관된 폴더를 숨기지 않던 것도 고쳤다.
- **Workspace > ClickApps** 에서 끈 기능(우선순위, 태그, 시간 기록, 시간 추정, 커스텀 필드)은 iPhone 에서도 숨긴다.
- **고친 것:** 이미 내가 돌리는 타이머를 다시 시작하면 타이머가 하나 더 생기던 일을 막았다. 시간 표시는 누군가의 타이머가 돌 때만 1초마다 다시 그린다(아니면 UI 테스트가 앱이 한가해지기를 몇 분씩 기다렸다).
- **목록 보기 (추가):** Gantt(작업마다 한 줄)·Timeline(담당자별 줄)·Table(필드별 열). 막대를 옆으로 끌면 시작일·마감일이 하루 단위로 옮겨진다(`Edits.shiftDates`, 맥처럼 기록).
- **검증:** `TaskFieldTests` 19개, `SpaceEditTests` 8개, UI 테스트 `TaskFieldsUITests` 4개, `ListModesUITests` 3개, `SpacesUITests` 1개.

## 맥의 나머지 화면 (2026-11-17)

- **Home:** 받은 알림함(맥의 `inbox_items` 규칙 그대로: 내 작업의 댓글, 나를 부른 멘션, 나에게 맡긴 작업, 내가 쓴 스레드의 답글. Primary·Other·Later·Cleared, 밀어서 확인/나중에. Later·Cleared 는 맥처럼 이 기기만의 것), 그 아래 내 작업, 위에 전체 검색(작업·문서·대화·메시지·사람). 화면 제목은 "My Tasks" 에서 "Home" 으로 바뀌었다.
- **채팅:** 채널 설정(이름·주제·사람 넣고 빼기. 비공개 채널에 사람을 고르면 여럿이 하는 대화. 바꿀 수 있는 사람은 맥의 `may_manage_channel` 과 같다), 글(공지: 제목 있는 메시지), 메시지 길게 눌러 나중에 보기로 저장(이 기기만), 작업 만들기(메시지에서 작업으로 연결), 리마인더.
- **More 탭 (새 탭):** Goals(숫자·예/아니요·작업 목표치, 진행률은 맥의 `goal_progress`), Meetings(참석자, 안건, 메모의 `[ ]` 줄을 작업으로. 2026-12-26 부터 반복, 지난 회의에서 남은 할 일, 허들 채널, 회의록·문서 연결, `[ ] 이름:` 담당자), Forms(작성하면 작업이 생김, 질문 편집), Whiteboards(펜·지우개·메모지·도형·선·옮기기), Dashboards(Workspace overview 와 템플릿별 카드), Timesheets(일요일부터 한 주, 내 시간·모두의 시간, 여기서 시간 추가), Templates(맥의 기본 템플릿과 팀 템플릿으로 목록·작업·문서 만들기, 목록·문서를 템플릿으로 저장), Posts, Saved, Reminders(이 기기만, iPhone 알림으로 울림, 작업의 "Remind me"), Notepad(이 기기만).
- **설정 > Automations:** 상태가 바뀔 때 담당자·우선순위·댓글·목록 이동 규칙 추가, 켜고 끄기, 지우기.
- **문서:** 최상위 문서만 목록에 보이고 하위 페이지는 문서 안에. 하위 페이지 추가(맥의 `add_page`: "Page N", 부모의 스페이스·공개 범위), 비공개/공유, 보관, 템플릿으로 저장. 본문은 Markdown 으로 보여 준다(제목, 목록, 체크박스, 인용, 코드).
- **개인 데이터:** 리마인더·메모장·받은 알림함 상태·저장한 메시지는 서버로 보내지 않고(`Sync.outgoing`), 서버 변경을 합쳐도 남는다(`PersonalDataMergeTests`).
- **검증:** 엔진 테스트(`InboxTests`, `ChannelAndRuleTests`, `GoalsMeetingsTests` 등), UI 테스트 `InboxUITests` 2개, `ChannelSettingsUITests` 3개, `DocPagesUITests` 1개, `MoreAppsUITests` 8개.

## 알림 세부 설정과 테마 (2026-11-17)

- **무엇을 알릴지** (`Notify.swift`, 화면은 `PreferenceViews.swift` 의 설정 > What to notify about): 맥의 `notify_candidates` 규칙 그대로. DM, @멘션, 내 스레드 답글, 허들, 내 메시지 반응(기본 꺼짐), 채널 메시지(기본은 멘션만, 전체/멘션만/받지 않음, 채널마다 따로. 채널 설정 화면에서도 바꿈), 나에게 맡긴 작업, 내 작업의 댓글·변경, 내 양식의 답, 사람이 들어옴(소유자·관리자). 하루가 지난 일(허들은 5분)은 알리지 않고, 한 번에 3개가 넘으면 한 알림으로 묶는다. 앱을 켠 뒤 처음 본 것은 기억만 한다.
- **전에는** 다른 사람의 메시지면 채널 메시지까지 모두 알렸다. 이제 맥처럼 채널은 기본으로 멘션만 알린다.
- **알림 끄기** 1시간·4시간·내일까지, 소리, 앱 아이콘 숫자(받은 알림함 Primary + 읽지 않은 DM + "모든 메시지" 로 켠 채널의 읽지 않은 메시지. 받은 알림함에 있는 멘션은 한 번만 센다. 맥의 Dock 숫자와 같은 규칙: `loud_unread`, `Notify.badge`).
- **시계 알림:** 정한 시각에 오늘 마감·기한 지난 내 작업 개수, 참석하는 회의 N분 전, 내 목표가 마감인 날. iPhone 이 미리 예약해 두어 앱을 닫아도 온다.
- **한계:** 이 설정은 이 iPhone 에만 있다(맥과 같음). 앱을 닫아 둔 동안 팀 서버가 보내는 푸시(DM, 멘션, 내 스레드 답글)는 서버가 정한 대로 온다.
- **테마** (설정 > Look > Theme): 시스템에 맞춤/밝게/어둡게, 강조 색(Workboard 보라와 맥의 10가지).
- **검증:** `NotifyTests` 6개, UI 테스트 `PreferencesUITests` 2개, `NotificationUITests` 2개(멘션 배너, 채널을 "모든 메시지"로 바꾸면 멘션 없이도 배너).

## 워크스페이스 전환 (2026-11-19)

- **설정 > Workspaces**: 지금 열린 워크스페이스와 이 iPhone 에 보관된 워크스페이스 목록. 누르면 바로 그 워크스페이스로 바뀌고, 밀어서 Remove 하면 이 iPhone 에서 뺀다(사본·토큰을 지우고 서버는 그대로). 맥의 "워크스페이스 전환" 메뉴와 같은 일이다.
- **보관 방식** (`Workspaces.swift`): 열린 워크스페이스는 지금처럼 저장 폴더의 `settings.json`·`snapshot.json`·`trash.json` 에 있다. 다른 서버로 옮기면(설정의 서버 주소, 로그인 화면의 주소, 초대 링크 모두) 이 세 파일을 `workspaces/<주소 해시>/` 로 옮기고 `workspaces.json` 목록에 이름·주소·누구·대기 중인 변경 수를 적는다. 돌아오면 파일을 제자리로 옮겨 다시 받거나 로그인하지 않고 바로 열고, 대기 중이던 변경은 연결되면 올라간다. 같은 서버를 다르게 적은 주소는 한 워크스페이스로 본다.
- **기기 몫과 워크스페이스 몫:** 기기 id, push 토큰, push 해제 대기 목록은 기기 것이라 옮겨 다니지 않는다. 나머지(서버, id tag, 나, 대기 중인 변경, 이메일, 역할, 휴지통)는 워크스페이스마다 따로다. 기기 토큰은 원래 서버 주소마다 Keychain 에 따로 있다.
- **전에는** 다른 서버로 옮기면 사본과 대기 중인 변경을 지워서, 변경이 남아 있으면 "Switch servers?" 로 먼저 물었다. 이제 지우지 않으니 그 질문은 없앴다.
- **push (2026-11-19):** 보관한 워크스페이스도 push 등록을 유지한다. 떠날 때는 끊지 않고, 이 iPhone 에서 지우거나(`forget`) 로그아웃할 때만 끊는다. `push_token` 에 `pushKey`(주소 해시)를 같이 보내 서버가 알림에 `"ws"` 로 붙이고, 열린 워크스페이스가 아닌 알림을 누르면 그 워크스페이스로 바꾼 뒤 대화를 연다(`savedWorkspace(pushKey:)`). 자세한 것은 `docs/server-design.md` "열려 있지 않은 워크스페이스의 알림".
- **검증:** `WorkspaceSwitchTests` 6개, UI 테스트 `WorkspacesUITests` 1개(18787 과 18789 가짜 서버 사이를 오가고 하나를 뺀다).

## 대화 거르기와 검색 연산자 (2026-11-22)

맥의 대화 옆 패널 필터를 iPhone 대화 화면에 옮겼다.

- **대화 화면 위 거르기 버튼**(`filterMessagesButton`): 모든 메시지, 답장, 고정된 메시지, 저장됨, 파일, 링크, 작업으로 만든 메시지. 켜져 있으면 목록 위에 이름과 x 가 있는 띠가 나온다. 규칙은 WorkboardKit `ChatFilters.swift` 의 `MessageFilter` 다. 맥과 같고, 파일·링크는 스레드 답글에 있어도 부모 메시지를 보여 준다. 링크는 링크 미리보기가 쓰는 `ChatFormat.firstURL`(코드 안 주소는 빼고) 또는 `preview` 가 있는 것.
- **파일:** 메시지 목록 대신 대화의 파일 모음(`ConversationFilesView`). 스레드 답글의 파일까지 새것부터. "사진과 동영상" 은 격자, "다른 파일" 은 이름·크기·보낸 사람·시각 목록이다. 누르면 메시지 안에서 누를 때와 같다. 길게 눌러 "대화에서 보기": 대화의 메시지면 거르기를 풀고 그 메시지로, 답글이면 그 스레드로 간다.
- **빠른 찾기의 연산자**(`SearchQuery`): `has:file(s)`, `has:link(s)`, `from:이름`(`me`, 이름이나 표시 이름의 공백 뺀 앞부분, 이름의 아무 단어 앞부분, 봇 메시지는 봇 이름). 연산자가 있으면 메시지 결과만 보여 주고 글자가 없어도 된다.
- **검증:** `ChatFilterTests` 5개, UI 테스트 `ChatFiltersUITests` 3개. 가짜 서버 `/admin/say` 에 `&file=`·`&kind=Image`·`&reply=` 를 더했다.

## 한글 기울임과 조합 중 서식 (2026-11-23)

- **한글 기울임:** Apple 에는 기울임 한글(일본어·중국어도) 글꼴이 없어서 SwiftUI `.italic()`·UIKit `traitItalic` 이 한글을 세운 채로 그렸다. 문서 보기·문서 편집기·채팅에서 `*기울임*` 의 한글이 보통 글자로 보였다(영어만 기울었다). 이제 글꼴 행렬에 약 12도 기울기를 넣은 글꼴로 그린다(WorkboardKit `Slant.swift`). Core Text 가 한글을 그리는 대체 글꼴에도 같은 행렬을 넘겨서 모든 글자가 기운다. 영어도 SF 이탤릭 대신 같은 기울인 SF 라서 섞여도 기울기가 같다. SwiftUI 에서는 기울임 구간에 글꼴을 직접 넣으므로, 그 줄의 글자 스타일(본문 `.body`, 문서 제목은 `.title2`·`.title3` 굵게, `.headline`)과 Dynamic Type 크기를 넘긴다(`Italics.swift`). 바깥에서 `.font(...)` 로 다른 크기를 씌운 곳에 `ChatText`·`MarkdownBody` 를 쓰면 기울임 구간만 넘긴 스타일 크기로 남으니 스타일도 같이 넘긴다.
- **편집기에서 조합 중인 한글:** 편집기는 한글 조합 중에는 서식을 다시 그리지 않는다(음절이 끊긴다). 그런데 새 글자의 서식(`typingAttributes`)을 늘 보통으로 두어서, B 버튼을 누르고 한글을 치면 조합 중인 글자가 보통으로 보였다. 이제 커서 자리에 글자 하나를 넣어 본 서식(`typingLook`)을 쓰고, 조합이 커서 이동으로 끝나면(글자가 바뀌지 않아 `textViewDidChange` 가 오지 않는다) `textViewDidChangeSelection` 에서 다시 그린다.
- **검증:** `SlantTests` 2개(대체 글꼴까지 행렬이 가는지, 기울임 구간에만 글꼴이 들어가는지). 시뮬레이터 스크린샷으로 문서 보기·편집기·채팅의 한글 기울임, 굵게+기울임, `setMarkedText` 로 흉내 낸 조합 중 굵게·기울임을 봤다. 실제 한글 키보드로 친 것은 UI 테스트 러너가 이 Mac(Xcode 16.4, iOS 18.6 시뮬레이터)에서 시작하지 못해 못 봤다(`docs/macbook/README.md`).

## 프로필과 상태 (2026-11-23)

맥의 Edit profile·Set status(`src/app/profile.rs`, 프로필 메뉴)를 옮겼다. 전에는 iPhone 에서 이름·사진·상태를 바꿀 수 없었고, 맥에서 올린 사진도 이니셜로만 보였다.

- **설정 > 내 프로필 편집** (`ProfileViews.swift`): 사진, 성명, 표시 이름, 직함. 고른 사진은 가운데 정사각형으로 잘라 512px 이하 PNG 로 만들고(`PictureConvert.profilePhoto`, 맥의 `square_png` 와 같다) 바로 `PUT /files` 로 올린다. 저장은 `Edits.setProfile` 로 바뀐 필드만 쓴다(멤버는 필드마다 합쳐지므로 다른 기기가 그새 바꾼 나머지가 살아남는다). 사진 없음은 serde 처럼 `"photo": null`.
- **설정 > 상태 설정**: 맥의 제안 다섯 개(이모지까지 상태 글자에 들어간다, 고른 줄에 체크), 상태 지우기. `Edits.setStatusText`.
- **아바타** (`Theme.swift` `Avatar`): `MemberView.photo` 가 있으면 사진을 한 번 받아(`AvatarPhotos`, 같은 사진은 한 번만 받고 실패하면 1분 동안 다시 묻지 않는다) 보이는 크기로 디코드해 이니셜 위에 그린다.
- **보이는 곳**: 1:1 DM 맨 위 이름 아래 상대의 상태, Teams 의 All People 에 직함 · 상태.
- 로그인 없는 서버에서는 "이 iPhone 에만 저장" 안내와 섞이지 않게 두 줄을 따로 묶는다.
- **검증:** `ProfileTests` 6개, `PictureConvertTests` 2개 추가. UI 테스트 `ProfileUITests` 4개(18789 가짜 서버)는 썼지만 이 MacBook 의 Xcode 16.4 에서는 XCUITest 실행기가 시작하지 않아 돌리지 못했다. 대신 시뮬레이터에 앱을 깔고 `orca computer` 로 눌러 사진 올리기(임시 코드로 파일을 고른 사진처럼 넣음)·저장·상태 저장/지우기가 서버에 닿는 것, 다른 사람 사진·상태가 DM·Teams 에 나오는 것, 한국어 화면을 확인했다.

## 채팅 음성 메시지와 투표 (2026-11-24)

맥과 같은 기능이다. 데이터 모양과 합치기는 `docs/server-design.md` "채팅 음성 메시지와 투표".

- **음성 메시지** (`VoiceViews.swift`, 규칙은 WorkboardKit `Voice.swift`): 채널·스레드 입력창의 마이크 버튼으로 녹음한다(AAC m4a, 모노 44.1kHz 64kbps, 최대 5분, 0.5초 미만은 버림). 녹음 바에서 멈추면 입력창에 칩으로 들어가 보내기 전에 들어 보거나 뺀다. 첨부는 `kind: "Audio"`(`FileAPI.audioAttachment`, Content-Type `audio/mp4`). 메시지 안에서는 재생/일시정지, 진행 막대(눌러서 이동), 길이를 보이는 카드이고, 누를 때 내려받는다. 한 번에 하나만 재생한다. 허들 중에는 녹음을 막는다. 녹음 중 화면을 떠나면 그 녹음은 버린다. Files 에서 고른 m4a·mp3·wav·aac·caf 도 소리로 보낸다. 마이크 권한 문구에 음성 메시지를 더했다.
- **투표** (`PollViews.swift`, 규칙과 편집은 WorkboardKit `Polls.swift`): `/poll [질문]` 이 새 투표 창을 연다(질문, 선택지 2~10개, 여러 개 고르기, 익명). 메시지에 `poll` 이 있으면 글 대신 카드를 그린다. 선택지를 누르면 표를 넣고, 다시 누르면 거둔다. 하나만 고르는 투표는 다른 것을 누르면 옮긴다. `Edits.vote` 는 내 키만 바꾸고 마지막 표를 거두면 `votes` 를 뺀다. 익명이 아니면 "Show votes" 시트에 선택지별 이름이 나온다. 만든 사람만 마감·다시 열기(`Edits.closePoll`). 투표 메시지는 Edit 이 없다(`editMessage` 도 거부).
- **합치기**: `Sync+Stamps.swift` 가 `votes` 를 `votes/<사람>` 부분으로 나누고, `Sync+Merge.swift` 가 사람마다 합친다(wb_sync `put_votes` 와 같다). `votes` 가 없는 사본(투표를 모르는 앱)은 남의 표를 지운 것으로 치지 않는다.
- **가짜 서버**: `/admin/say` 에 `&kind=Audio`(4초 무음 WAV), `&poll=질문|A|B&multi=1&anonymous=1&votes=3:0;4:0,1` 를 붙여 UI 테스트용 메시지를 올린다.
- **검증:** `swift test` 349개(그중 `VoiceTests`, `PollTests` 8개, 합치기 `testTwoPeopleVotingAtOnceBothKeepTheirVotes`·`testAnAppFromBeforePollsCannotTakeVotesAway`, 골든 지문에 투표 메시지 3004). UI 테스트 `VoiceMessagesUITests` 3개, `PollsUITests` 2개(iPhone 17 시뮬레이터). 녹음 UI 테스트는 시뮬레이터에 마이크 권한이 미리 있어야 한다: `xcrun simctl privacy <기기> grant microphone com.seojigwon.workboard`. 실기기 녹음, 블루투스 이어폰, 홈의 빠른 "새 메시지" 시트에서 `/poll` 은 확인하지 못했다.

## 채팅의 마크다운과 더보기 (2026-12-05)

맥(`src/app/chatfmt.rs`, `chat.rs`)과 같은 규칙이다. 마크다운으로 올린 기획서가 `#`, `|`, `|---|` 를 그대로 보였다.

- **블록** (WorkboardKit `ChatFormat.blocks`): `# `~`### ` 제목(`####` 이상은 3단계, `#태그` 는 글), `| --- |` 줄이 있는 표, `---`·`***`·`___` 구분선, `- [ ] `·`- [x] ` 체크리스트, 들여쓴 목록(두 칸·탭마다 한 단계). ``` 안에서는 어느 것도 블록이 아니다. 화면은 `ChatViews.swift` `ChatText`: 제목은 `.title2`·`.title3`·`.headline` 굵게, 체크는 SF Symbol 상자, 구분선은 `Divider`.
- **표** (`ChatTable`, `TableLayout`): 열은 가장 넓은 칸만큼, 화면이 좁으면 `ChatFormat.fitColumns`(맥의 `docs::fit_columns`)로 넓은 열부터 줄이고 그 칸의 글이 줄바꿈된다. 머리 줄은 굵고 회색 바탕.
- **더보기**: 채널·스레드의 메시지가 본문 15줄 높이보다 길면 10줄만 보이고 아래가 흐려지며 "더보기"(`showMore`)가 나온다. 누르면 펼쳐지고 "접기"가 된다. 줄 높이는 Dynamic Type 을 따른다(`@ScaledMetric`). 전달된 메시지 카드는 접지 않는다.
- **글만 쓰는 곳**: 게시물 목록, 알림, 명령 응답은 `ChatFormat.plain`(표 칸은 " · " 로, 체크는 ☐/☑)을 쓴다.
- **검증:** `ChatFormatTests` 에 2개(블록 읽기, 열 나누기). UI 테스트 `ChatFormatUITests.testMarkdownPostShowsAndALongMessageFolds` 는 썼지만 이 MacBook 의 Xcode 16.4 에서는 XCUITest 실행기가 시작하지 않아 돌리지 못했다. 대신 iPhone 16e 시뮬레이터(iOS 18.6, 한국어)에 깔고 가짜 서버 `/admin/say` 로 기획서를 올려 제목·표·인용·체크리스트·구분선, 더보기/접기를 스크린샷으로 봤다.

## 함께 보기 (2026-12-05)

맥(`src/app/live.rs`)과 같은 `here` 메시지다. 화이트보드, 문서(읽기 화면), 목록의 보드, 대시보드에서 같은 페이지를 보는 사람이 보이고, 포인터·말풍선·따라가기를 쓴다.

- **메시지와 규칙** (WorkboardKit `Here.swift`, `Protocol.swift`): `{"type":"here","member"?,"page"?:{"kind","id"},"at"?:[x,y],"say"?}`. 보내는 간격 50ms, 바뀐 게 없어도 3초마다 다시 알리기, 내 페이지에 누가 오면 곧바로 다시 알리기, 10초 동안 소식이 없거나 접속 목록(presence)에서 빠진 사람 지우기, 말풍선은 앞뒤 공백을 빼고 30자(문자 단위), 보낸 뒤 5초 동안 남기. 모두 맥과 같은 값이다. 페이지를 떠나거나 앱이 백그라운드로 가면 `page` 없이 보낸다. 연결이 끊기면 다른 사람 목록을 비우고, 다시 붙으면 처음부터 알린다.
- **좌표** (`HereMap`): 맥의 페이지 좌표로 보내고 받는다. 화이트보드는 보드 좌표 그대로다(iPhone 화이트보드도 이동·확대한 화면 위치를 보드 좌표로 바꿔 보내고 받는다). 문서는 iPhone 본문(왼쪽·위 20pt, 폭 W-40)을 맥 본문(왼쪽 60, 위 24, 폭 800)에 맞춰 가로는 비율, 세로는 1:1. 보드는 몇 번째 열의 어디쯤인지로 맞춘다(iPhone 열 280pt·간격 12, 맥 252·12). 대시보드는 폭 1100 기준 가로 비율. 글자 크기와 줄바꿈이 맥과 달라 세로 위치는 대략만 맞는다.
- **화면** (`HereViews.swift`): 다른 사람이 있으면 오른쪽 아래에 작은 바가 뜬다. 말풍선 버튼과 얼굴(4명까지, 그 뒤는 +N)이 들어 있다. 포인터는 그 사람 색 화살표와 이름표이고, 말하는 중이면 이름표 대신 말풍선이 붙는다. 화면 오른쪽 40% 안에서는 이름표가 화살표 왼쪽에 붙는다. 내 손가락이 페이지에 닿아 있는 동안에는 그 자리가 내 포인터로 간다. 창에 붙인 제스처(`HereTouchSpy`)가 터치를 빼앗지 않고 지켜보고, 화이트보드는 자기 드래그 제스처에서 알린다. 스크롤 화면은 본문 밑에 둔 `HereProbe` 로 위치를 잰다(SwiftUI 가 본문을 UIScrollView 의 (0, 0) 이 아닌 곳에 두기 때문).
- **내 말풍선**: 말풍선 버튼을 누르면 키보드 위에 한 줄 입력이 열린다. 치는 대로 맥에 보이고, 보내기(키보드의 보내기, 다른 곳 누르기도 같음)를 누르면 5초 동안 남는다. 말풍선은 마지막으로 만진 곳, 없으면 화면 가운데에 뜬다.
- **따라가기**: 얼굴을 누르면 따라간다. 그 사람이 다른 페이지로 가면 지금 페이지 자리에 그 페이지가 열린다(보드면 그 목록을 보드 보기로). 포인터가 화면 가운데 절반을 벗어나면 스크롤하거나 보드를 옮겨 가운데로 가져온다(내 손가락이 닿아 있을 때는 하지 않는다). 그 사람 색 테두리와 위쪽 "Following 이름 ✕" 탭이 보이고, 탭이나 얼굴을 다시 누르면 끝난다. 그 사람이 나가거나 이 iPhone 이 열 수 없는 페이지(스페이스·폴더의 보드, 볼 수 없는 문서)로 가면 끝나고 이유를 잠깐 보인다. 화이트보드·대시보드 목록의 링크는 이제 앱의 화면 경로(`Nav.Route`)를 거친다. `-wbOpen dashboard:ID` 도 된다.
- **가짜 서버**: `here` 를 다른 멤버의 연결에 전한다(멤버를 아는 연결만, 페이지 권한은 보지 않는다). 연결이 끊기면 "떠남"을 보낸다. `--admin-http` 의 `/admin/here?member=M&kind=doc&id=401&x=&y=&say=` 는 다른 사람을 만들어 3초마다 다시 알리고(`id=last` 는 사본의 마지막 화이트보드·대시보드), `&leave=1` 은 내보낸다. `/admin/here-seen` 은 앱이 마지막으로 보낸 `here` 를 돌려준다.
- **검증:** `swift test` 376개 통과(`HereTests` 9개, 골든 `here`·`here_left` 양방향). Rust 쪽은 `crates/wb-net/tests/protocol.rs` 에 골든 4개를 더했다. UI 테스트 `HereUITests` 4개는 `build-for-testing` 으로 컴파일만 했다(Xcode 16.4 에서는 실행기가 시작하지 않는다). 대신 iPhone 16 Plus 시뮬레이터에 깔고 가짜 서버로 봤다: 문서·화이트보드·보드·대시보드의 얼굴·포인터·말풍선, 입력 바(서버가 받은 `say` 확인), 따라가기(문서에서 화이트보드가 열림, 테두리와 탭, 나가면 안내). 영어·한국어와 큰 글자 크기(XXXL)로 찍었다.
- **못 한 것:** 실제 workboard-server 와 맥 앱을 붙여 같은 페이지에서 서로 보는 확인. 두 앱 모두 로그인부터 손으로 해야 해서 이번에는 하지 않았다. 메시지 모양은 Rust serde 골든으로, 서버가 전하는 규칙은 `server/tests/together.rs` 로 확인돼 있다. 문서를 편집하는 동안에는 와 있다는 것만 알리고 포인터·얼굴은 그리지 않는다. 맥의 "/" 단축키는 없다(말풍선 버튼이 대신한다).

## Slack 가져오기와 워크스페이스 만들기 (2026-12-05)

### Slack 가져오기

맥 `src/app/slack.rs` 를 WorkboardKit `SlackImport.swift` 로 그대로 옮겼다. 화면은 `SlackImportView.swift`.

- **자리와 권한:** 설정 > 워크스페이스 > "Slack에서 가져오기". 소유자·관리자에게만 보인다(`SyncClient.mayImportFromSlack`, 맥과 같은 판단). `importSlack` 도 한 번 더 막는다. 맥은 빈 채널의 환영 화면과 가져오기/내보내기 창에도 있지만 iPhone 은 설정에만 둔다.
- **흐름:** Files 에서 zip 을 고르면(`.fileImporter`) 백그라운드에서 읽고, 맞추기 화면을 띄운다. 채널·메시지 수와 이미 멤버인 사람 수가 위에 나온다. 그 아래에 Slack 사람마다 한 줄이 있고, 누르면 "새 멤버 / 내 이름으로 가져오기 / 멤버들" 목록이 나온다(맥의 콤보 상자). 두 사람 이상이 한 멤버로 가면 맥과 같은 경고를 띄운다. "가져오기"를 누르면 결과("메시지 N개를 채널 M개로 가져왔습니다.")와, 아무도 멤버가 아니어서 나만 들어간 비공개 채널 목록을 보인다.
- **규칙(맥과 같다):** 이메일, 그다음 이름으로 멤버를 찾는다. 다시 가져와도 메시지가 겹치지 않는다(`slack_ts`). 파일은 Slack 링크로 들어오고, 스레드 답글은 스레드에 들어간다. 시각은 Slack 의 것을 쓰고, 멘션·답글은 받은함에 새로 뜨지 않는다. 사람마다 고른 것은 `extra.slack_map` 에 부분별 stamp 로 남아 팀원에게도 간다. "내 이름으로 가져오기"는 `extra.slack_under_me` 등 개인 목록에 남고 올라가지 않는다. 새 id 는 `IdMaker`(ms*1024+tag)로 한 번에 만들고 `lastId` 를 한 번 저장한다.
- **맥과 다른 점 하나:** 맥은 합친 뒤에 "물려받은" 매핑(내가 정하지 않고 받아 온 것)을 표시하는데, iPhone 은 가져올 때 표시한다(`noteCarried`). stamp 가 없는 매핑은 물려받은 것으로 친다. 내가 정한 것은 모두 stamp 를 찍기 때문이다. 물려받은 매핑은 `Sync.carryMapEntry` 로 stamp 없이 값만 맞춘다(`SyncClient.editCarrying`).
- **zip 읽기** (`Zip.swift`, 외부 의존 없음): 끝의 중앙 디렉터리를 읽고, ZIP64(locator·record·extra 0x0001)도 맥이 읽는 만큼 읽는다. stored 와 deflate 만 받는다. deflate 는 Apple Compression `COMPRESSION_ZLIB`(raw deflate)로 1MB씩 읽어 64KB씩 푼다. 항목 하나는 최대 1GB이고, 내보내기 전체를 메모리에 올리지 않는다. CRC 를 확인한다. `..`, 절대 경로, 드라이브 문자, NUL 이 든 이름은 건너뛴다. Finder 로 압축해 생긴 `__MACOSX` 도 건너뛴다.
- **맥과 같은 결과인지:** 골든 `src/app/tests/slack_golden/` 을 Rust 와 Swift 가 함께 쓴다. 내보내기 폴더(`export/`), 가져오기 전 워크스페이스(`workspace.json`), 맞추기 두 가지(`scenarios.json`), 결과(`expected.json`)가 들어 있다. Rust `slack_import_matches_the_golden` 이 `expected.json` 을 만들고 비교한다(`WB_GOLDEN_WRITE=1` 이면 다시 쓴다). Swift `SlackGoldenTests` 는 같은 폴더를 zip 으로 묶어 같은 결과가 나오는지 본다. 사용자 목록, 제안된 매칭, 멤버 선택지 이름, 가져온 채널·메시지·멤버·새 id, 다시 가져온 결과까지 비교한다. zip 은 `zip`, Finder 식(`ditto`), ZIP64(`zip -fz`), stored(`zip -0`) 네 가지로 묶는다. 맥의 버릇도 그대로 옮겼다: 예전 방식 중복은 작성자로만 찾는다. 그래서 "as matched" 를 다시 가져오면 메시지 1개가 더 들어온다. 첨부 앞의 "이름: " 줄과, 닫히지 않은 `<` 가 다음 `>` 까지 먹는 것도 같다.
- **UI 테스트용 실행 인자:** `-wbSlackZip PATH` 를 주면 Files 대신 그 zip 을 읽는다(파일 고르기는 다른 앱이라 UI 테스트가 닿지 않는다).
- **검증:** `swift test` 383개(그중 `SlackImportTests` 12개, `SlackClientTests` 2개(가짜 서버로 소유자가 가져오기, 멤버는 못 함), `SlackGoldenTests` 2개). Rust `slack_import_matches_the_golden` 통과. UI 테스트 `SlackImportUITests.testAnOwnerImportsASlackExportFromSettings` 는 썼고 `build-for-testing` 으로 컴파일했지만, Xcode 16.4 에서는 실행기가 시작하지 않아 돌리지 못했다. 대신 iPhone 16e 시뮬레이터(iOS 18.6)에서 가짜 서버(19601·19602)로 영어·한국어 화면을 찍었다. 소유자가 가져온 메시지·스레드·파일 링크가 서버에 닿는 것, 내가 정한 매핑만 stamp 가 찍히는 것, 개인 목록이 올라가지 않는 것을 확인했다.

## 스페이스 공유와 권한 (2026-12-05)

맥(`src/app/sharing.rs`)·팀 서버(`server/src/spaces.rs`)와 같은 규칙이다. iPhone 은 스페이스의 `sharing` 을 몰라서 공유 대상을 정할 수 없었고, 보기·댓글로 공유받은 사람도 무엇이든 고쳤다(서버가 말없이 되돌렸다).

- **수준** (WorkboardKit `Sharing.swift`): `SpaceLevel` View < Comment < Edit < Full, 모르는 단어는 View. 내 수준은 `wb_sync::space_level` 과 같다: Personal 스페이스는 주인만, owner·admin(`myRole.manages`)과 모두에게 열린 스페이스는 Full, 아니면 사람 목록의 수준(없으면 볼 수 없다). 로그인하는 팀 서버(`meFromServer`)에서만 지키고 그 밖에서는 모두 Full 이다(맥과 같다). 목록·작업·문서는 그 스페이스의 수준을 따른다(하위 페이지는 맨 위 문서의 스페이스).
- **막기** (`SpaceGuard.swift`): `SyncClient.edit` 이 바꾸기 전과 뒤의 사본을 서버 `spaces::guard` 와 같은 규칙으로 견주어, 서버가 되돌릴 변경이면 적용하지 않고 한 줄로 알린다(맥 `refused_here` 와 같은 "You can only view this space." 등, 폰 언어로). View·Comment: 스페이스 아래 전부 그대로(Comment 는 자기 댓글만, 문서 열람 기록은 된다). 자기가 만든 작업·문서는 휴지통으로 지울 수 있다. Edit: 스페이스 자신의 필드와 삭제만 막는다. 휴지통에서 되살리기는 되살리는 항목만 허용한다. 서버가 그래도 되돌리면(`put_back`) 맥과 같은 "Some changes were put back..." 을 폰 언어로 띄운다.
- **공유 화면** (`SharingViews.swift`): 스페이스 ⋯ 메뉴와 홈의 스페이스 행 메뉴에 Share & permissions(Personal 은 없다). 모두 / 아래에서 고른 사람만, 사람 추가(Edit 로 들어간다)·제거, 사람마다 수준 메뉴(Full·Edit·Comment·View 와 한 줄 설명). Full·owner·admin 만 저장하고 나머지는 보기만 한다. 로그인 없는 서버에서는 권한이 지켜지지 않는다고 적는다. 쓰는 모양은 맥과 같다(공유한 적 없는 스페이스를 모두로 두면 필드를 쓰지 않고, 모두로 되돌려도 사람 목록은 남는다).
- **보기·댓글일 때:** 목록·작업·문서 머리에 "View only"/"Can comment"(누르면 설명, 맥 `level_note`). + 버튼·밀어서 완료·보드 끌기·캘린더 추가·간트 끌기·체크박스·작업 필드·체크리스트·하위 작업·문서 편집이 꺼진다. Comment 는 댓글 칸이 있다. 작업·문서 ⋯ 메뉴는 알림, 버전 기록, 내가 만든 것 삭제처럼 할 수 있는 것만. 스페이스 메뉴는 View·Comment 면 공유 보기만, Edit 면 새 목록·새 폴더도 있고 목록 아래에 "스페이스 자체는 Full 만 바꾼다" 안내가 붙는다. 새로 만드는 곳(새 문서·양식·템플릿, 채팅에서 작업 만들기, 목록 고르기)은 편집할 수 있는 스페이스만 고르게 한다.
- **검증:** `swift test` 436개 통과(같은 날 들어온 다른 기능 포함, 그중 `SpaceSharingTests` 5개, `SpaceSharingClientTests` 3개). 서버와 같은지: 53가지 변경(`SpaceSharingTests.cases`)을 실제 `spaces::guard` 에 넣는 임시 Rust 하네스로 받아들임·되돌림이 모두 같은 것을 확인했다(하네스는 커밋하지 않음). UI 테스트 `SpaceSharingUITests` 1개는 썼지만 Xcode 16.4 에서 XCUITest 가 돌지 않아 `build-for-testing` 으로 컴파일만 확인했다. 대신 iPhone 16 Pro Max 시뮬레이터(iOS 18.6)에서 로그인 가짜 서버로 owner·Edit·Comment·View 화면을 영어·한국어로 봤다. 또 이 맥에서 띄운 실제 `workboard-server` 에 붙여 View 인 사람의 화면, 앱의 막기를 임시로 끄고 보낸 이름 바꾸기를 서버가 되돌리고 한국어 안내가 뜨며 이름이 돌아오는 것, iPhone 의 owner 가 바꾼 공유를 서버가 받아 상대 화면이 Can comment 로 바뀌는 것을 확인했다.
- **남은 것:** 가짜 서버는 공유 권한을 흉내 내지 않는다(사람마다 거르기·되돌리기 없음). 대시보드·양식 화면은 미리 막지 않고 편집할 때 안내만 한다. 목록·문서의 Save as template 은 일반 멤버에게도 보이지만 서버는 템플릿을 owner·admin 만 바꾸게 한다(`guard_people`, 이번 범위 밖).

## 문서 폴더와 관리 설정 (2026-12-05)

맥에만 있던 문서 기능과 워크스페이스 관리 설정을 옮겼다. 데이터 모양과 규칙은 맥과 같다(맥 코드 위치는 각 파일 머리 주석에 적었다).

- **문서 폴더** (`DocFolders.swift`, `DocFolderViews.swift`, 맥 `src/app/hubs/doc_folders.rs`): 문서 화면에 "폴더" 절이 생겼다. 이름순 폴더, 새 폴더, 폴더를 누르면 그 폴더 문서 페이지(+ 로 그 폴더에 새 문서, ⋯ 로 이름 바꾸기·삭제). 문서 ⋯ 메뉴의 Move to folder 로 넣고 뺀다. `extra.doc_folders`(`{id, name, by, created}`)와 맨 위 문서의 `folder` 를 쓴다. 빼면 0 을 쓴다. 지운 폴더는 휴지통("Doc folder")에 가고, 그 문서는 제자리에 있다가 되살리면 다시 폴더에 들어간다. `-wbOpen docfolder:ID` 로 바로 연다.
- **문서 ⋯ 메뉴** (`DocActions.swift`): Copy link(`workboard://doc/ID`, 누르면 그 문서가 열린다), Export as Markdown(맥과 같은 본문과 파일 이름 "제목 (id 끝 5자리).md", 공유 시트로 보낸다), Duplicate(하위 페이지까지, 보관된 것 포함, 맨 위에 "(copy)", 원본 바로 뒤에 넣고 연다). 맥처럼 문서는 읽기로 열리고, 비어 있고 하위 페이지가 없는 문서만 바로 쓰기로 열린다.
- **설정 > Custom fields** (`CustomFields.swift`, `CustomFieldsView.swift`): owner·admin 에게만 보인다(`SyncClient.mayManage`, 서버의 `extra.fields` 도 owner·admin 것이다). 필드 목록(종류·선택지), 추가(Text·Number·Dropdown·Checkbox·Date, Dropdown 은 쉼표로 선택지), 삭제(묻고 나서, 모든 작업에서 그 값도 지운다).
- **설정 > Tag manager** (`Tags.swift`, `TagManagerView.swift`): owner·admin. 모든 작업(보관된 것 포함)의 태그를 이름순으로, 작업 수와 함께 보인다. 누르거나 밀면 Rename·Delete. 이름 바꾸기는 소문자·앞뒤 공백 없이 모든 작업에 쓰고, 한 작업에 두 번 생기면 앞의 하나만 남겨서 다른 태그 이름으로 바꾸면 합쳐진다. 삭제는 묻고 나서 모든 작업에서 뺀다. 태그 색은 맥 `tag_color` 와 같은 해시로 고른다(작업 화면의 태그도 같은 색, 어두운 테마에서는 맥처럼 글자를 밝게).
- **설정 > Workspace bot** (`Bot.swift`, `BotSettingsView.swift`, 맥 `bot_icon_row`): owner 만(`hasOwnerRights`, 서버도 `extra.bot_name`·`extra.bot_icon` 을 owner 것으로 지킨다). 메시지 옆에 보일 모습(아이콘과 이름) 아래 Upload icon(사진을 가운데 정사각형으로 잘라 프로필 사진처럼 올리고 "Bot icon.png"), 아이콘이 있으면 Use app icon. 이름은 40자까지, "Workboard"나 빈 칸이면 기본값("")을 쓴다. 앱 아이콘으로 되돌리면 null 을 쓴다. 저장은 바뀐 것만 쓴다. `workboard_bot` 메시지는 이제 봇 이름·APP 표시·봇 아이콘(없으면 앱 아이콘)으로 보이고, 맥 `run_key` 처럼 그 사람의 메시지와 따로 묶인다. `from:` 검색은 봇 이름으로 찾고, 알림도 봇(웹훅 포함) 이름으로 온다. 봇이 올린 메시지는 맥처럼 Edit 를 주지 않는다.
- **스페이스 Color & Icon** (`SpaceLook.swift`, `SpaceLookViews.swift`, 맥 `SPACE_ICONS`·`space_glyph`): 스페이스 ⋯ 메뉴와 홈의 스페이스 길게 누르기 메뉴의 Color & Icon 이 시트를 연다. 회색을 뺀 팔레트 색과 맥의 기호 11개(맨 앞은 첫 글자). 누르면 바로 바뀐다. 기호는 비슷한 SF Symbol 로 그리고 모르는 기호는 글자 그대로 그린다. 홈의 스페이스 머리, 문서 화면의 스페이스 줄, 스페이스별 문서 페이지 제목에 색 사각형과 기호(없으면 첫 글자)가 보인다. 예전의 Color 메뉴(회색 포함)는 없앴다.
- **검증:** `swift test` 431개 통과(건너뜀 2, 이번 것 `DocFolderTests` 4, `DocActionsTests` 5, `CustomFieldTests`·`WorkspaceRightsTests` 5, `TagTests` 4, `BotTests` 6, `SpaceLookTests` 3). UI 테스트 `DocFoldersUITests` 2, `DocMenuUITests` 4, `WorkspaceAdminUITests` 4, `SpaceLookUITests` 1 은 썼지만 Xcode 16.4 에서 XCUITest 가 돌지 않아 `build-for-testing` 으로 컴파일만 확인했다. 대신 iPhone 16e 시뮬레이터(iOS 18.6)와 가짜 서버(19500)로 영어·한국어 화면을 찍었다: 폴더 목록·폴더 페이지·폴더 메뉴·삭제 확인, 문서 ⋯ 메뉴, 내보낸 파일과 공유 시트, 복제 후 화면, 링크로 연 문서, Custom fields 목록·새 필드, Tag manager 목록·행 메뉴, 봇 설정(앱 아이콘·올린 아이콘), 채팅의 봇 메시지(앱 아이콘·올린 아이콘), Color & Icon 시트, 홈의 스페이스 사각형. 시트·메뉴는 임시 실행 훅으로 열어 찍었다(커밋하지 않음).
- **남은 것:** 메뉴를 실제로 눌러 가는 흐름(이름 바꾸기 알림창에 입력, 새 폴더 알림창, Dropdown 선택지 입력, 사진 보관함에서 고르기)은 손으로 확인하지 않았고 UI 테스트만 썼다. 멤버에게 관리 링크가 안 보이는 것은 코드와 UI 테스트(컴파일만)로만 확인했다. 맥의 봇 아이콘은 JPG·PNG·WebP 파일만 받지만 iPhone 은 사진 보관함의 사진을 PNG 로 바꿔 올린다. 새 작업·새 문서 시트의 스페이스 칩은 아직 상자 아이콘이다.

## AI (2026-12-05)

맥의 AI 기능(`src/app/ai*.rs`, 서버 `server/src/ai*.rs`)을 iPhone 에 그대로 옮겼다. 프로토콜은 맥과 같다: `ai{id, ask, lang}`·`ai_stop`·`ai_key_get`·`set_ai_key` 를 보내고 `ai_ready{model}`·`ai_off`·`ai_text`·`ai_done{error}`·`ai_key{hint}` 를 받는다. 키는 서버에만 있고 앱에는 끝 네 글자만 온다.

- **WorkboardKit** (`AI.swift`, `Protocol.swift`, `Client.swift`, `Mine.swift`, `Sync+Merge.swift`): 묻는 종류(`AiAsk`: 채널·스레드 요약, 글쓰기, 하위 작업, 질문과 이전 대화 최대 `AI.maxHistory`), 답 받기·멈추기(`AiRuntime`, 멈추면 `"stopped"`), 답 속 `[task:N]`·`[doc:N]`·`[msg:C:M]` 를 `workboard://` 링크로(`aiLinked`), 하위 작업 JSON 읽기, 문서 글 고치기(유니코드 스칼라 위치 = Rust `chars()`, 그사이 글이 바뀌면 `findAgain` 으로 다시 찾고 못 찾으면 넣지 않음), 내 AI 대화(mine 의 `ai_chats` 부분, 사람마다 합치기), 팀에 공유·공유 끊기, 문서로 저장, 아티팩트 목록, 스킬(워크스페이스 데이터 `ai_skills`). 맥과 같은 규칙으로 "AI 를 내놓는가"(`aiOffered`: 서버가 `ai_ready` 를 보냈을 때)를 정한다.
- **AI 페이지** (`AIViews.swift`): 홈의 "AI" 행(설정 > 홈에 보이기에서 끌 수 있음). 처음엔 제안 질문 4개, 묻으면 답이 조각으로 들어오고 인용 링크를 누르면 그 작업·문서·메시지로 간다. 답하는 동안 보내기 버튼이 멈춤이 되고, 멈추면 "답을 멈췄습니다." 와 다시 시도. 툴바는 AI 대화 목록, 새 대화, ⋯(아티팩트, 스킬, 문서로 저장, 팀에 공유/공유 끊기, 대화 삭제). 남이 공유한 대화는 읽기만 하고, 거기서 물으면 내 새 대화로 이어진다(맥과 같음).
- **요약**: 채널은 툴바 ⋯ 메뉴의 "요약"(AI 가 켜져 있으면 사람 버튼이 이 메뉴로 들어간다. 버튼 다섯 개는 iOS 가 저절로 ⋯ 로 접어 버려서), 스레드는 반짝이 버튼. 결과는 시트(`AIResultSheet`)에 뜨고 아래의 넓은 버튼이 할 일(복사)이다.
- **글쓰기 도움**: 문서 읽기 화면의 반짝이 메뉴(페이지 전체), 편집기 도구 막대 첫 버튼(선택한 글 또는 페이지 전체, `DocEditor` 의 `UIDeferredMenuElement`), 작업 설명 아래 "AI로 쓰기". 결과 시트의 큰 버튼은 바꾸기 / 아래에 넣기 / 이대로 쓰기, 나머지(복사, 다시 시도)는 ⋯.
- **하위 작업 제안**: 작업의 하위 작업 칸 아래. 제안을 체크로 고르고 "하위 작업 N개 추가".
- **아티팩트·스킬** (`AILibraryViews.swift`): 도구 화면에 두 칸. 아티팩트는 문서로 저장한 AI 대화와 허들 회의록(내가 열 수 있는 것만). 스킬은 비었을 때 예시 3개, 만들기·고치기·지우기(밀기, 길게 누르기), 실행하면 AI 페이지에서 새 대화로 묻는다.
- **설정 > AI**: 워크스페이스 주인에게만 보인다. 키 넣기(형식이 틀리면 서버의 안내), 끝 네 글자 보기, 다른 키로 바꾸기, 키 지우기(확인 후).
- **AI 가 꺼져 있으면**: 요약·글쓰기·하위 작업·스킬 실행이 숨거나 꺼지고, AI 페이지는 켜는 방법을 알린다(주인에게는 "AI 설정하기").
- **가짜 서버** (`FakeServer+AI.swift`): `--ai` 로 켠 채 시작, `--ai-gap 초` 로 조각 사이 간격, `/admin/ai?key=K&gap=초`(빈 key 는 끔). 답은 지어낸 것(질문엔 첫 문서·열린 작업·메시지 인용, 요약엔 마지막 메시지 3개, 하위 작업엔 JSON 3개, 글쓰기엔 "Better: …" 등)이고 앱 언어가 한국어면 한국어로 답한다. 로그인 없는 모드에서는 누구나 주인으로 쳐서 키를 바꿀 수 있다(실제 서버는 주인만).
- **검증:** `swift test` 456개 통과(같은 날 들어온 다른 기능 포함, 2개 건너뜀), 그중 `AITests` 20개(링크, 하위 작업 읽기, 글 고치기 위치, 대화 저장·공유·합치기, 두 사람의 대화가 섞이지 않음, 키 권한, 멈추기). UI 테스트 `AIUITests` 7개는 컴파일만 했다(`build-for-testing`, 이 MacBook 의 Xcode 16.4 는 XCUITest 실행기가 시작하지 않는다). 대신 iPhone 16e 시뮬레이터(iOS 18.6)에 가짜 서버(`--ai`)를 붙여 영어·한국어로 질문·스트리밍·멈추기·인용 링크·이어 묻기·대화 목록·공유(다른 사람에게 "Jamie Park 님이 공유" 로 보임)·문서로 저장·아티팩트, 채널 요약, 설명 다듬기→바꾸기, 하위 작업 3개 추가, 문서 읽기 화면과 편집기의 선택 글 늘리기→바꾸기, 스킬 만들기·실행, 설정 > AI 키 저장(끄기 상태 → 켜기 상태), AI 끄기 때 도구가 숨는 것을 스크린샷으로 봤다.
- **확인 못 한 것**: 실제 workboard-server 와 실제 Anthropic 키로 답 받기, 실기기, 회의록 아티팩트(녹음 허들이 필요), iOS 17.

## 설계와 달라진 점

1. **merge 도 Swift 로 옮겼다(1단계 설계 6번 변경).** 프로토콜에 "push 가 반영됐다"는 확인이 없어서, 다시 얹을 변경을 언제 지울지 알 수 없었다. 이제 iOS 는 맥 앱처럼 `merge(내 것, [정본])` 을 한다. Rust 정적 라이브러리 방식은 크로스 컴파일과 FFI 부담에 비해 이득이 적어 쓰지 않았다.
2. **고친 항목의 stamp 를 "이전 stamp + 1" 이상으로 찍는다.** iPhone 시계가 늦어도 방금 고친 것이 지지 않게 하려는 것이다. 새 항목·삭제·되살리기는 Rust 와 같다.
3. **상태 변경 때 Automations, 반복 작업(recur)도 맥 앱과 같이 처리한다**(처음에는 빼 두었다가 2·3차에 넣었다).
4. **오프라인 편집은 처음엔 범위 밖이었지만 이번에 넣었다.** 위 "오프라인 편집" 참고.
5. **가짜 서버를 TCP 위에서 직접 WebSocket·HTTP 로 다시 만들었다.** `/call-token` 과 `/health` 를 WebSocket 과 같은 포트에서 받기 위해서다. 계획된 axum 서버와 같은 모양이다.
6. **활동 기록 문구를 맞추는 데 쓰는 날짜 규칙(`fmt_date`)도 옮겼다** (`Edits.macDate`).

## 프로토콜 정리 (실제 서버 기준)

```json
{"type":"hello",        "device":"<uuid>", "tag":5, "token":"..."}         // 없는 필드는 생략. 위 "로그인" 참고
{"type":"welcome",      "tag":5, "snapshot":{...} | null, "rev":12, "member":3, "role":"member", "token":"...", "email":"a@b.c"}
{"type":"push",         "data":{...}}                                       // extra.sync.hashes 는 {}
{"type":"update",       "data":{...}, "rev":13}
{"type":"set_password", "email":"a@b.c", "password":"...", "old_password":"..."}
{"type":"account",      "email":"a@b.c"}
{"type":"push_token",   "token":"<hex>", "platform":"ios", "env":"development" | "production"}   // 서버가 기기별로 저장, APNs 로 알림(apns.json 이 있을 때)
{"type":"error",        "message":"...", "code":"auth" | "denied"}          // code 없을 수 있음
{"type":"ping"} / {"type":"pong"}
```

- `push` 는 예전에 `snapshot` 필드로 보냈는데 실제 서버는 `data` 를 읽는다. 지금은 `data` 로 보낸다.
- owner·admin 용 메시지도 쓴다(설정 > Team, `Admin.swift`). 보내는 것: `access_list`, `create_invite {member, role}`, `set_role {member, role}`, `revoke {member}`, `backup_list`, `restore {name}`. 받는 것: `access {people, role, answer}`(`answer: true` 면 이 연결의 요청에 대한 답, `false` 면 다른 곳의 변경 뒤에 온 것. 내 역할도 여기서 갱신), `invite {member, code, emailed?, mail_error?}`, `backups {backups}`, `restored {name}`, 거절은 `error {code: "denied"}`. 답은 요청 순서로 맞추고 15초(초대·되돌리기 60초) 안에 안 오면 놓아 주되, 늦게 온 답은 그 요청의 것으로 받는다("5차 고침", "6차 고침" 참고). 일반 멤버에게는 Team 화면이 없다.
- HTTP(같은 host:port): `GET /health`, `POST /auth/forgot`, 사진·영상 `PUT`/`GET /files/<sha256>`(`Authorization: Bearer <device>:<token>`). 통화 토큰은 HTTP 가 아니라 WebSocket `call_join` → `call_token` 으로 받는다.
- 30초마다 ping, 75초 동안 아무것도 없으면 다시 연결한다. 간격은 1, 2, 4, 8, 16, 30... 초.
- WebSocket 메시지 최대 크기를 64MB 로 늘렸다(URLSession 기본은 1MB).

## 실제 서버와 아직 다른 점

로그인·push 에 이어 통화(`call_join` → `call_token`, `Calls.swift`)와 사진·영상(`/files/<sha256>` 에 `Authorization: Bearer <device>:<token>`, `Files.swift`)도 실제 서버 방식으로 바꿨고, 가짜 서버도 같은 방식으로 답한다. 남은 차이는 아래뿐이다. iPhone 을 실제 서버에 붙여 본 기록은 아직 없다.
- **주소:** 실제 서버는 `/ws` 에서만 WebSocket 을 받는다. iOS 는 경로가 없으면 `/ws` 를 붙이므로 맞다. 가짜 서버는 경로를 보지 않는다.
- **가짜 서버의 계정 규칙**(이메일 소문자 비교, 재설정 코드는 같은 이메일의 이전 코드를 지움, 짧은 비밀번호면 초대 코드를 쓰지 않고 거절)은 실제 서버 구현을 보지 않고 정했다. 실제 서버의 메시지 문구도 다를 수 있다. 앱은 서버 메시지를 그대로 보여 주므로 문구가 달라도 동작은 같다.

## 서버 세션에 바라는 점

1. ~~**`push_token` 받기.**~~ 2026-11-16 완료: 기기별로 `server.json` 에 저장한다(재시작 뒤에도 유지, APNs 가 410·BadDeviceToken 이면 지움).
2. **합친 결과가 같으면 `update` 를 보내지 않기.** iOS 는 연결할 때마다 사본 전체를 push 한다.
3. **push 확인(ack) 또는 번호.** 지금은 stamp 비교로 "기다리는 변경"을 지우지만, `update {acked: seq}` 가 있으면 더 정확하다.
4. **변경분 전송.** 셀룰러에서 전체 사본은 부담이 된다.
5. **받은 push 를 합친 뒤 모양 검사.** 맥 앱은 읽히지 않는 사본을 조용히 버린다.
6. **같은 기기에는 같은 tag.**
7. **통화:** ~~입장 토큰~~ 실제 서버의 `call_join` → `call_token` 으로 맞췄다. 남은 바람: 채널에 진행 중인 통화가 있다는 표시(예: `update` 와 별도로 `call_state {channel, participants}`)가 있으면 iOS 에서 "참여" 버튼을 보여 줄 수 있다.
8. ~~**푸시:**~~ 2026-11-16 완료(서버 쪽): DM 은 매번, 채널은 `@이름` 멘션과 내가 시작했거나 쓴 스레드의 답글. 보낸 사람 기기와 지금 연결된 기기에는 보내지 않는다. 실제 발송은 위 "알림" 의 남은 일(번들 ID, capability, entitlements, .p8 키)이 끝나야 확인할 수 있다.

## 통신과 보안

- `URLSessionWebSocketTask` 를 쓴다. 팀 서버는 Cloudflare Tunnel 의 `https://wb.wlrnjs.xyz`(`wss://`)다. `Info.plist` 는 `NSAllowsArbitraryLoads` 로 `ws://`/`http://` 도 허용한다(시뮬레이터 테스트의 로컬 가짜 서버, IP 주소용).
- 기기 토큰은 Keychain(`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), 서버 주소별로 하나. 레포와 작업공간 사본에는 비밀 값이 없다.
- 비밀번호는 기기에 저장하지 않는다. hello 나 `set_password` 에 실어 보내고 끝이다. 그래서 `ws://` 로 붙으면 비밀번호가 평문으로 간다. `wss://`(또는 시험용 로컬 서버)에서만 쓰는 것을 전제로 한다.

## 검증 결과 (2026-11-16, Xcode 27.2, iPhone 17 / iOS 27.0 시뮬레이터)

- `swift test` 43개 통과.
  - Rust 테스트를 옮긴 4개, stamp 4개, JSON 3개, id 2개.
  - 편집 9개: 필수 필드, 활동 문구, 리액션, 새 문서, 모르는 필드.
  - 프로토콜 4개: 메시지 왕복, 실제 서버가 읽는 모양(없는 필드 생략, `push.data`), 실제 서버가 쓰는 welcome·update·error 읽기, 주소 바꾸기(`/ws`, 기본 포트 8787).
  - 계정 4개: 초대 링크 읽기, 메일 본문에서 링크 찾기, 링크 왕복(`+` 가 든 이메일), 보내기 전 검사(비밀번호 8자).
  - HTTP 2개: 통화 토큰과 서명, 통화 없음·권한 없음, health.
  - 클라이언트 통합 11개: 두 기기 실시간, 오프라인 편집 후 재연결, 두 기기 오프라인 편집, 반영 안 된 변경 유지, 새 메시지 알림 신호, 푸시 토큰 등록, 그리고 로그인 5개(초대 코드+새 비밀번호 -> 두 번째 기기에서 이메일+비밀번호, 틀린 비밀번호, 같은 코드 두 번, 취소 후 다시 연결 안 함 / 멤버 기록에 이메일이 없으면 이메일 필요 / 모르는 저장 토큰은 지움 / 비밀번호 찾기와 재설정 코드, mail: false / 설정에서 비밀번호 만들기·바꾸기, 틀린 현재 비밀번호는 denied 이고 연결 유지).
- UI 테스트 15개 통과(가짜 서버 18787, 18788 `--sign-in --admin-http --livekit-dev`, 18789 `--admin-http`).
  - 1단계 4개: 처음 실행, 메시지·답글, 상태·완료·작업 추가, 문서.
  - 로그인 5개(AccountUITests): 틀린 초대 코드 표시 -> 맞는 코드와 비밀번호로 Sam 으로 들어감 -> 로그아웃 후 틀린 비밀번호 표시 -> 이메일+비밀번호로 다시 들어감 / 비밀번호 찾기 -> 코드 -> 새 비밀번호로 들어감, 새 비밀번호로 다시 로그인 / 설정에서 "Set a password" 와 "Change password"(틀린 현재 비밀번호 표시) / 초대 링크를 `XCUIApplication.open` 으로 열어 서버·코드·이메일이 채워지고 가입 / 메일 본문을 붙여 넣으면 코드·이메일이 채워짐.
  - 오프라인 편집 후 재연결, 관리자가 취소하면 "Signed out" 과 서버 메시지.
  - 통화 서버가 있지만 LiveKit 이 없을 때 실패 표시, 통화 서버가 없을 때 Jitsi 링크 메시지.
  - 리액션·우선순위·댓글·새 문서. 알림 배너와 눌러서 이동.
- UI 테스트 주의: 새 비밀번호 칸에 입력을 시작하면 iOS 가 키보드 자리에 "강력한 암호를 사용하겠습니까?" 시트를 띄워 나머지 입력을 삼킨다. 테스트 도우미(`UITestSupport.swift` 의 `type`)가 시트를 닫고 칸의 글자 수가 맞을 때까지 다시 입력한다. 처음 몇 번은 이것 때문에 실패했고, 도우미를 고친 뒤 계정 테스트 5개를 두 번 연속(단독 실행 1번, 전체 실행 1번) 통과했다.
- Rust 쪽(`cargo test`)은 다른 세션이 고치는 중이라 이번에 돌리지 않았다.
- 스크린샷(`ios/screenshots/`)은 예전 초대 코드 화면 그대로다. 새 로그인 화면은 아직 찍지 않았다.
## 아직 안 된 것

- **실제 workboard-server 로 손 검증:** 계정까지 들어간 서버가 Mac mini 에 설치돼 있지만(2026-11-16, `ee1e990`) iPhone 으로 붙여 보지는 않았다. 위 "실제 서버와 아직 다른 점" 참고. 이 맥에서 띄운 실제 서버에는 2026-12-05 에 시뮬레이터로 붙여 공유 권한을 확인했다(위 "스페이스 공유와 권한").
- **실제 LiveKit 음성·영상, 원격 푸시:** 실기기가 필요하다. 푸시는 번들 ID·Push capability·entitlements·.p8 키·서버 설정까지 끝났고 실기기에서 배너를 확인하는 일만 남았다(위 "알림").
- **iOS 17·18 런타임 실행 확인:** 이 맥에 런타임이 없다. 배포 대상은 17.0.
- **맥에만 남은 것 (2026-12-05 다시 조사):** 아래가 남았다. 이전에 "없다" 고 적었던 것은 틀렸다. 그동안 들어간 것: 화면 공유 보기·보내기, Slack 가져오기, 작업 필드·보기·스페이스 관리·앱 화면·자동화·그룹 대화·문서 하위 페이지, 함께 보기, 스페이스 공유와 권한, 문서 폴더와 관리 설정, AI(위 각 절).
  - [x] 화이트보드 도형·선 (2026-12-05): Mac 의 사각형·둥근 사각형·마름모·원·글자·DB 테이블과 선(꺾은 선, 점선, 화살표·까마귀발 끝, 선 위 글자)을 Mac 과 같은 규칙으로 그린다(`WhiteboardShapes.swift` 의 `linePath` 는 `src/app/more/wb_shapes.rs` `line_path` 를 그대로 옮김, 그리기는 `ios/Workboard/WhiteboardShapeViews.swift`). 도형 도구로 종류를 골라 놓으면 글자 창이 열리고(테이블은 첫 줄 이름, 줄마다 컬럼, 높이가 따라 바뀜), 선 도구로 도형에서 도형으로 끌면 잇고(테이블 행끼리는 "다 대 1"), 옮기기 도구로 도형을 끌면 선이 따라온다. 도형을 누르면 글자·채우기·삭제(이어진 선도 삭제), 선을 누르면 선 위 글자·삭제. 색은 툴바의 색 버튼 메뉴로 고른다. 시뮬레이터에서 Mac 형식으로 넣은 순서도·DB 보드를 확인하고, 도형 놓기·글자·채우기·선 잇기·옮기기를 눌러 봤다(색 메뉴는 Orca 가 백그라운드에서 팝업 메뉴를 열지 않아 못 눌렀다). UI 테스트 `testShapesAndLinesOnAWhiteboard` 는 컴파일만 했다.
  - [x] 화이트보드 나머지 (2026-12-05): 규칙은 WorkboardKit 에 두고(`WhiteboardEditing.swift`·`WhiteboardTemplates.swift`·`WhiteboardUndo.swift`, Rust 테스트를 옮긴 `WhiteboardEditingTests` 21개) Mac 형식 JSON 그대로 쓴다. 선택 도구로 도형·선·메모를 누르면 그 위에 작은 바가 뜬다(색, 채우기, 글자 정렬, 선 꺾기·점선·시작/끝 모양 그림 메뉴, 복사·잘라내기·복제, 테이블 SQL 복사, 삭제). 모서리를 끌면 크기가 바뀌고(테이블은 높이 규칙 유지, 메모도), 정렬선에 붙는다. + 손잡이는 누르면 이어진 도형을, 끌면 선이나 도형을 만든다(테이블 아래 + 는 컬럼 추가). 빈 곳을 길게 누른 채 끌면 여러 개를 골라 함께 옮기기·줄 맞추기·삭제. 내비 바의 실행 취소·다시 실행은 이 기기의 변경만 되돌린다(Mac 처럼 보드마다 200개). 두 손가락으로 확대(0.2~4배)·이동하고 `here` 포인터는 보드 좌표로 맞춘다. 화이트보드 목록 위에 Mac 의 템플릿 6개 카드가 있고, 보드 ⋯ 메뉴에서 템플릿 추가·모두 선택·붙여넣기(Mac 의 `workboard/whiteboard-items` 클립보드)·테이블 전체 SQL 복사·보기 초기화·링크 복사·보드 지우기. 확인: `swift test` 통과, 시뮬레이터(iPhone 16e)에 Mac 형식 순서도·DB 보드를 넣고 영어·한국어로 선택 바·선 바·여러 개 선택·메모·템플릿 시트·목록 카드·+ 로 이어 붙이기·실행 취소를 찍어 봤다(Mac 이 잠겨 Orca 로 누르지 못해 상태는 임시 실행 인자로 열었다). UI 테스트(`testShapesAndLinesOnAWhiteboard`·`testResizingAShapeThenUndoAndRedo`·`testATemplateBoardPickedAndDeletedTogether`·`testABoardsCopiedLinkOpensIt`)는 컴파일만 했다.
  - [x] 화이트보드 목록 검색·즐겨찾기 (2026-12-05): 화이트보드 목록에 이름 검색(대소문자 무시)과 필터 메뉴(모든 화이트보드·내 화이트보드·즐겨찾기)가 있다. Mac 의 `wb_in_filter` 처럼 "내 것" 은 주인이 없는 보드도 넣는다(`WhiteboardList.swift`, `WhiteboardListTests` 3개). 행을 오른쪽으로 밀거나 길게 눌러 즐겨찾기에 넣고 빼며 이름 옆에 노란 별이 붙는다. 사이드바의 `Favorites` 저장소로 `extra.starred` 에 Mac 과 같은 `wb:<id>` 로 쓴다(별은 다른 사람에게 가지 않고, 2026-12-05 부터 `mine` 으로 내 기기 사이에 오간다). 확인: `swift test` 통과, 시뮬레이터(iPhone 16e)에서 별 표시·즐겨찾기 필터·검색·검색 결과 없음·한국어 "내 화이트보드" 를 찍어 봤다. UI 테스트 `testWhiteboardsStarredShowInFavoritesAndSearchByName` 은 컴파일만 했다.
  - [x] 목록 보기 묶기·정렬·필터·필드·여러 작업 바꾸기 (2026-12-05, `3c7394b`·`687cb09`·`4c67e04`): 규칙은 WorkboardKit `TaskListPrefs.swift`(Mac `ViewPrefs` JSON 그대로: `group_by`·`sort_by`·`sort_desc`·`show_closed`·`subtasks_open`·`hidden_cols`·`filter_rows`·`filter_join`·`filter_groups`·`archived`, 모르는 키는 남김)와 `TaskListQuery.swift`(Mac `groups_by` 키와 순서, 정렬, 조건·날짜 선택, `move_to_group`·`reorder_task`·여러 작업 상태·담당자·태그). 화면은 `ios/Workboard/TaskListViews.swift`·`TaskListSheets.swift`. 오른쪽 위 메뉴에서 묶기(상태·우선순위·담당자·마감일·태그·없음), 정렬(Mac 의 정렬 전부, 오름·내림), 필터 시트(내 작업만·담당자·보관된 작업, 조건 줄과 그룹, 그리고/또는, 이름 붙여 저장한 필터 고르기·이름 바꾸기·삭제), 필드(행 아래 줄에 보일 열·속성·사용자 필드), 닫힌 작업·모든 하위 작업 보기. 설정은 목록마다 이 폰에 Mac 과 같은 모양으로 기억한다(`-wbReset` 이면 지움). "작업 선택" 으로 여러 개를 고르고 아래 "동작" 메뉴로 상태·담당자(모두 할당 해제)·태그·마감일·시작일·반복·우선순위·옮기기·복제·보관/보관 해제·삭제(확인 후 실행 취소). 끌어 옮기기는 아래 줄. 묶음 머리 ⋯ 메뉴로 접기·모두 접기/펼치기·묶음 전체 선택·그 묶음에 작업 추가(묶음의 우선순위·태그가 붙음). 저장한 필터는 Mac 처럼 `extra.saved_filters` 에 두고 서버로 보내지 않는다. 확인: XCTest `TaskListTests` 11개(전체 547개 통과), 시뮬레이터(iPhone 16 Pro, 영어·한국어)에서 상태·태그·마감일 묶음, 하위 작업 펼침, 선택 모드와 아래 막대, 필터 시트·조건 편집, 필드 시트, 태그 시트, 삭제 확인을 임시 환경 변수로 열어 찍었다. 메뉴·끌기는 Mac 화면이 잠겨 Orca 로 못 눌렀고 UI 테스트 `ListViewUITests` 5개는 컴파일만 했다.
  - [x] 목록 보기 끌어 옮기기·넓은 화면의 열·Mac 목록 점검 (2026-12-05, `86410a8`·`4f5971e`와 필드 시트 커밋): 행을 길게 눌러 다른 행이나 묶음 머리에 끌어 놓는다(`.draggable`·`.dropDestination`, 규칙은 Mac `drop_row` 를 옮긴 `Edits.dropTask`). 같은 부모끼리만, 정렬이 수동이면 놓은 자리로(`reorder_task` 의 `order`), 다른 묶음에 놓으면 그 묶음의 상태·우선순위·담당자·마감일·태그를 받고, 묶음 머리에 놓으면 그 묶음 맨 위로. 하위 작업은 같은 부모의 하위 작업 사이에서 순서를 바꾼다. 자기 묶음 안인데 정렬이 수동이 아니면 Mac 처럼 "정렬을 수동으로 바꾸면 작업을 끌어서 순서를 정할 수 있습니다" 를 띄운다. 예전 편집 모드의 같은 묶음 안 끌기(`.onMove`)는 뺐다. 목록 폭이 700pt 이상이면(iPad) 고른 필드를 Mac `col_layout_with` 를 옮긴 `ListColumns.layout` 으로 열 제목 아래 열로 세우고(`ios/Workboard/TaskListColumns.swift`), 상태·우선순위·담당자·마감일·체크박스·드롭다운 칸은 그 자리에서 바꾼다. 들어가지 못한 필드는 이름 아래 줄에 남고, 좁은 폰은 지금처럼 한 줄이다. Mac 목록을 다시 보고 더한 것: 이름 옆 태그 칩(들어가는 만큼, 나머지는 +N)과 체크리스트 수(1/3), 묶음마다 끝의 "작업 추가" 줄, 작업 메뉴의 새 창에서 열기·링크 복사·ID 복사·이름 바꾸기·하위 작업 추가(하위 작업 아래 칸)·최상위 작업으로·타이머 시작/멈춤, 넓은 행 끝의 ⋯ 메뉴, 키보드 Cmd+A(전체 선택)·Delete(물어본 뒤 삭제), 필드 시트의 "열 추가 (사용자 지정 필드)"(Mac 의 열 제목 끝 +). Labs 의 촘촘한 행도 그대로 따른다. 저장한 필터는 Mac 처럼 기기마다 따로 둔다. 확인: XCTest `testDroppingARowAsTheMacDoes`·`testColumnsFitTheRowAsOnTheMac`(전체 578개 통과), 시뮬레이터(iPhone 16 Pro)에서 세로 화면, 임시로 가로로 돌린 화면(넓은 열, 영어·한국어), 묶음 머리에 놓기와 하위 작업 순서 바꾸기를 놓기 처리 함수로 불러 본 결과, 하위 작업 추가 칸, 이름 바꾸기 창, 정렬 안내를 찍었다. 손으로 끄는 것은 Mac 화면이 잠겨 못 했고, UI 테스트 `ListViewUITests` 의 새 3개(묶음 머리로 끌기, 메뉴로 이름 바꾸기·하위 작업, iPad 열)는 컴파일만 했다.
  - [x] 목록 보기 키보드와 남은 작업 메뉴 (2026-12-05): 하드웨어 키보드에서 글 칸이 키보드를 쓰지 않을 때(`KeyFocus`) 위·아래 화살표가 보이는 행 위로 테두리를 옮기고 Return 이 그 작업을 연다(Mac `list_keys`, 규칙은 `Edits.stepRow`). 행 메뉴에 "하위 작업으로 만들기..."(작업 화면의 `TaskPickerSheet`), "알림 받기"(`NewReminderView`), 관리 권한이 있으면 "템플릿으로 저장"(Mac 과 같은 모양으로 `extra.templates` 에, `Edits.saveTaskAsTemplate`)을 더했다. 확인: XCTest 2개(전체 582개 통과), 시뮬레이터(iPhone 16 Pro, 한국어)에서 화살표 테두리와 하위 작업 고르기 시트를 임시 코드로 열어 찍었다. 실제 키 입력은 못 했고 UI 테스트 2개(`testArrowKeysPickARowAndReturnOpensIt`·`testATasksMenuMakesItASubtaskAndSavesATemplate`)는 컴파일만 했다. 여러 행을 한꺼번에 끌기는 Mac 도 한 줄씩이라 하지 않는다.
  - [x] 목록 보기 끌어 놓기와 Return, iOS 27 에서 다시 확인 (2026-12-06): 행을 끌면 들리기는 했지만 어디에 놓아도 되돌아갔다. 손가락으로 끌어도 같다. List 는 자기 collection view 로 행을 들고, SwiftUI 의 그 놓기 처리기가 목록 위의 모든 놓기를 받아 한 ForEach(한 묶음) 안의 이동만 받고 나머지는 거절한다. 행·묶음 머리의 `.dropDestination` 은 불리지도 않고, `onInsert`·ForEach `dropDestination` 도 똑같이 거절됐다. 그래서 `ListRowDrops.swift` 의 `ListDropTaker` 가 그 처리기 앞에서 목록 자신의 행 끌기만 맡는다: 행과 묶음 머리 뒤의 표시 뷰(`DropMarker`)로 손가락 아래 자리를 찾고, `Edits.dropTask` 가 받아 주는 자리만 테두리를 보이고 놓으면 그대로 옮긴다. 다른 앱에서 끌어온 것은 SwiftUI 처리기로 넘긴다. Return 은 앱이 처음부터 제대로 열고 있었다(앱 안에서 키 이벤트를 찍어 보니 키 코드 40 이 오면 열린다). iOS 27 의 XCTest 가 `XCUIKeyboardKey.return` 을 아예 보내지 않아 테스트가 실패했던 것이라 테스트가 "\n"(실제 Return 키와 같은 키 코드 40)을 보낸다(`UITestSupport.swift` 의 `returnKey`). 확인: iPhone Air(iOS 27.2)에서 새 서버로 `ListViewUITests` 전체를 두 번(매번 11개 통과, iPad 전용 열 테스트 1개 건너뜀; 묶음 머리·다른 묶음 행에 놓기, 하위 작업 순서 바꾸기는 새로 더한 테스트), `KoreanUITests` 3개 통과, `ListModesUITests` 는 13개 중 간트 막대 끝 테스트 1개가 한 번 실패했지만 따로 세 번 돌리면 통과했다(간트는 이번에 건드리지 않았다). 남은 것: iOS 27 에서 행의 길게 누르기 메뉴가 떠 있는 동안 XCTest 가 앱이 멈추기를 60초씩 기다린다(바꾸기 전 앱도 같다). 메뉴를 쓰는 테스트가 느리다.
  - [x] 표·간트·타임라인 (2026-12-05): 규칙은 `WorkboardKit` 의 `TimeBars.swift`(Mac `bar_range`·`pack_rows`·`DayScale`·`reach`·막대 끌기, 타임라인 `LANES`)와 `TaskTable.swift`(Mac `TableCol`·`hidden_cols` 키 `table:...`·`sort_table`)로 옮겼다. 표(`ios/Workboard/TableViews.swift`)는 칸에서 바로 상태·담당자·우선순위·마감일(시간 선택)·이름·사용자 필드(체크박스·드롭다운·날짜·글자·숫자)를 바꾸고, 머리를 누르면 오름차순→내림차순→끔, + 로 열을 고르고, "작업 추가" 줄이 있다. 간트(`TimeBarViews.swift`)는 막대를 끌어 옮기고 양 끝을 끌어 시작일·마감일만 바꾸며, 날짜 없는 줄은 날짜를 눌러 정하고, 일·주·월 확대(핀치), 오늘로 가기, 하위 작업 펼치기, 화면 밖 날짜 표시가 있다. 타임라인은 담당자·상태·우선순위·목록별 레인과 날짜 없는 작업 칸. Mac 간트는 의존 관계를 그리지 않아 iPhone 도 그리지 않는다. 확인: 규칙 XCTest 18개, 시뮬레이터(iPhone 16 Pro Max, 한국어·영어)에서 표·열 고르기·마감일 시트·사용자 필드 열·간트·타임라인 화면을 찍어 봤다. 끌기·누르기는 Mac 화면이 잠겨 Orca 로 못 눌렀고, UI 테스트(`ListModesUITests` 의 표·간트·타임라인 4개)는 컴파일만 했다.
  - [x] 플래너 (2026-12-05): 도구 > 플래너(`PlannerViews.swift`, 규칙은 `Planner.swift` 로 Mac `src/app/pages.rs` 의 플래너와 같게: 내 열린 작업·하위 작업 포함, 지난 마감은 오늘 칸, 주 시작은 일요일 또는 Labs `week_monday`). 이번 주 날짜 칸과 "일정 잡기"(마감일 없는 내 작업) 칸, 작업을 날짜 칸으로 끌거나 메뉴의 Move to 로 마감일을 정하고 "일정 잡기" 로 옮기면 지운다. 날짜 칸마다 "작업 추가". 좁은 폰은 세로로 쌓고 iPad 는 옆으로 놓는다. 확인: XCTest 3개, 시뮬레이터 한국어·영어 화면. 끌어 놓기는 못 눌렀고 UI 테스트 `testPlannerMovesMyTaskToADayAndBack` 은 컴파일만 했다.
  - [x] 간트 나머지·작업 메뉴·닫힌 작업 (2026-12-05): 간트의 확대 버튼 옆 내보내기 버튼이 Mac `csv_text` 와 같은 열(`name,status,priority,due,assignee,list`, 모두 큰따옴표)로 보기의 최상위 작업을 `tasks-YYYY-MM-DD.csv` 로 저장한다(WorkboardKit `Csv.text` 재사용). 날짜 없는 줄을 길게 누른 뒤 끌면 지나간 날을 테두리로 보이고 놓으면 시작일·마감일이 정해진다(`TimeBars.ghost`, Mac 처럼 하루면 마감일만). 타임라인 레인 이름은 Mac `groups_by` 처럼 대문자(담당자 없음·기본 상태·우선순위는 번역, `WorkspaceView.laneLabel`), 점 색은 사람·상태·우선순위·목록 색(`laneColor`, 목록 모델에 Mac 의 `color` 를 읽게 했다). 표 행(이름·번호), 간트 이름과 막대, 타임라인 막대와 날짜 없는 칸을 길게 누르면 Mac `task_menu_items` 와 같은 메뉴(`TaskContextMenu.swift`, 규칙은 `TaskMenu.swift`: 담당자는 여러 담당자 앱이 꺼져 있으면 바꾸기이고 기록은 "assigned to" 다음 "removed assignee", 마감일은 오늘·내일·다음 주(돌아오는 월요일)·2주 후·지우기, 템플릿으로 저장은 Mac `TaskTemplate` 모양). 표·간트·타임라인은 Mac `filtered()` 처럼 목록 보기 설정(필터·정렬·`show_closed`)을 따르고, 닫힌 작업은 목록 ⋯ 메뉴의 "닫힌 작업 보기" 를 켤 때만 보인다. 표의 우선순위 메뉴는 긴급~낮음 다음 지우기, 기본 상태 이름은 번역해 보인다. 확인: XCTest(`TimeBarsTests` 4개 추가, `TaskMenuTests` 4개), 시뮬레이터(iPhone 16 Pro Max, 한국어·영어)에서 간트·끌기 테두리(임시 훅)·타임라인 담당자/상태/우선순위 레인·닫힌 작업 보기를 켠 표·메뉴 항목 목록(임시 시트)을 찍어 봤다. 실제 길게 누르기와 끌기, 파일 저장 시트는 손으로 못 해 봤고, UI 테스트 4개(`testGanttHoldAndDragAcrossAnEmptyRowSetsADateRange`·`testGanttExportsItsTasksAsCsv`·`testTheTableHidesClosedTasksUntilShowClosed`·`testATableRowsTaskMenuSetsPriorityAndDueDate`)는 컴파일만 했다.
  - [ ] 표·간트·플래너 끌기를 실제 손으로 확인(시뮬레이터나 실기기에서 막대 끝 끌기, 빈 줄 길게 눌러 끌기, 길게 눌러 작업 메뉴, 플래너 끌어 놓기).
  - [x] 표 행 여러 개 고르기 (2026-12-05): Mac 처럼 행 번호를 누르면 고르고, 고른 행이 있으면 아래 막대(모두 선택·개수·목록 보기와 같은 일괄 동작·완료)가 뜬다. iPhone 16e 한국어 화면으로 확인, UI 테스트 `testTableRowsArePickedAndChangedTogether` 는 컴파일만(Xcode 16.4).
  - [x] 문서 표, "/" 명령 메뉴, `[[` 문서 링크(메시지·댓글·작업) (2026-12-05):
    - **표:** Mac 과 같은 Markdown 표 줄(`| a | b |`, 머리 줄 아래 `| --- |`)을 읽고 쓴다(WorkboardKit `DocTable.swift`: Mac `line_kinds`·`draw_table`·`TABLE_TEMPLATE` 와 같은 규칙, ``` 안은 표가 아님, 빈 칸은 `|  |`, 칸에 친 `|` 는 `｜`). 문서 읽기 화면은 메시지 표(`ChatTable`)처럼 그리고, 고칠 수 있으면 표를 누르거나 길게 눌러 "표 편집" 시트(`DocTableViews.swift`)를 연다: 칸을 바로 고치고, 행·열마다 ⋯ 메뉴로 위·아래/왼쪽·오른쪽에 넣기와 삭제, 아래 막대에 "+ 행 추가"·"+ 열 추가"·표 삭제. 완료하면 그 표 줄만 바꿔 저장하고, 그사이 문서가 바뀌었으면 같은 표를 다시 찾아 넣는다(`DocTable.find`). 편집기에서는 표 줄이 고정폭 글꼴로 보이고, 도구 막대의 표 버튼은 커서가 있는 표를 열거나 새 표(Mac 의 3열 빈 표)를 넣고 연다.
    - **"/" 메뉴:** 줄 맨 앞에 "/" 를 치면 커서 아래에 Mac 과 같은 순서의 "기본 블록" 카드가 뜬다(제목 1~3, 글머리 기호·번호 목록, 체크리스트, 인용, 코드 블록, 구분선, 표, 하위 페이지; `DocFormat.SlashCommand`). "/" 뒤 글자로 거르며 영어 이름과 한국어 이름 둘 다 맞춘다. 첫 줄이 밝게 보이고 Return 이 그것을 고른다. 맞는 것이 없거나 커서가 그 줄을 떠나면 사라진다. 하위 페이지는 쓰던 글을 저장한 뒤 새 페이지를 연다.
    - **`[[` 링크:** 메시지·답글·작업 댓글(같은 `Composer`)과 작업 설명에서 `[[` 를 치면 아래에 제목이 맞는 문서 칩(최근 바뀐 순 8개, `DocLinks.choices`)이 뜨고, 고르면 `[[...` 가 Mac 과 같은 `workboard://doc/ID ` 로 바뀐다. 메시지의 서식 줄(가가 버튼)에도 문서 버튼이 있다(Mac 의 "문서 연결"). 메시지·댓글·작업 설명·문서의 `workboard://doc|task|whiteboard/ID` 는 그 이름으로 보이고(못 보는 것은 주소 그대로, Mac `link_title`), 누르면 지금 화면 위로 연다(`DocLinkViews.swift` 의 `itemLinks`). 링크가 있는 작업 설명은 이름으로 읽히고, 링크 밖을 누르면 고치기로 바뀐다.
    - **같이 들어간 것(Mac 문서 화면 점검):** 문서의 `[task:ID]` 를 "☑ 작업 이름" 링크로 보이고, 읽기 화면에서 체크박스를 누르면 체크된다(Mac 의 View 모드, 예전 회의록의 `[ ] ` 줄 포함).
    - **확인:** `DocLinksTests` 6개, `DocTableTests` 11개(Mac 의 `doc_word`·`find_links`·이름 바꾸기 테스트를 옮김, 표 읽고 쓰기·행열·"/" 거르기와 고르기). iPhone 16 Plus 시뮬레이터(한국어)에서 가짜 서버로 표·링크·작업 표시가 있는 문서, 표 편집 시트, "/" 메뉴(전체와 "/표" 거른 것), 대화의 문서 링크 이름과 `[[` 칩, 작업 설명 링크를 스크린샷으로 봤다. 표 편집(행 넣기·열 넣기·행 삭제)과 체크를 저장한 뒤 앱을 초기화해 다시 받아 서버에 Mac 형식으로 남은 것을 봤다. Mac 이 잠겨 있어 실제 탭(칩 고르기, 링크 누르기, 메뉴 고르기, 설명 눌러 고치기)은 해 보지 못했다. UI 테스트 `DocTablesUITests` 3개는 컴파일만 했다.
  - [x] 문서 나머지 (2026-12-05, `2fcec57`·`2f2e4a0`): 규칙은 WorkboardKit `DocPage.swift` 로 Mac 과 같은 필드에 쓴다. 화면은 `DocPageViews.swift`.
    - **문서 화면:** 제목 아래에 "작성자 · N단어"(Mac 처럼 공백으로 나눈 낱말 수)와 수정 시각, 그 아래 태그 칩(`tags`, 없으면 빼고 씀). 태그를 누르면 "태그 제거", "+ 태그" 는 워크스페이스 문서 태그나 "새 태그". ⋯ 메뉴에 "이 페이지의 내용"(제목 줄 목차, 고르면 그 제목으로 스크롤), 맨 위 페이지면 "스페이스로 이동"(워크스페이스 또는 편집 권한 스페이스, 하위 페이지까지 같이)·회의록/위키 표시와 해제(위키 해제는 Mac 처럼 `false`), 하위 페이지면 위로·아래로 이동·이동(같은 문서의 다른 페이지 밑으로, 자기와 그 아래는 빼고). 하위 페이지 목록은 Mac 과 같은 `docs` 배열 순서이고 길게 누르면 같은 이동 메뉴.
    - **편집기:** 제목 아래 단어 수, 도구 막대 끝에 "작업 연결"(맨 위·보관 안 된 작업을 이름으로 찾아 커서 자리에 `[task:ID]`). 빈 페이지에 Mac 의 "입력을 시작하거나 '/'를 눌러 명령을 사용하세요", "/" 뒤 글자에 맞는 블록이 없으면 메뉴를 닫지 않고 "일치하는 블록이 없습니다".
    - **문서 목록:** 최근 아래에 Mac 사이드바의 필터(내 문서·즐겨찾기·나와 공유됨·비공개·회의록·위키·보관됨, 개수와 함께). 필터 화면 오른쪽 위 태그 메뉴로 거르고, 보관됨의 ⋯ 에 "보관 해제". 맨 아래 "인기 위키"(최근 30일 열람 수 순 5개). 문서를 열 때마다 Mac 처럼 `views` 에 내 열람을 센다(30일 지난 것은 지움). `-wbOpen docs:wikis` 처럼 필터 화면을 바로 연다.
    - **확인:** Kit 테스트 `DocPageEditTests` 8개 통과(전체 573개). iPhone 16 Plus 시뮬레이터(한국어)·가짜 서버 8803 에서 문서 화면(단어 수·태그·Mac 배열 순서의 하위 페이지), 문서 목록 필터와 개수, 즐겨찾기 1, 인기 위키(열람 수가 실행마다 늘어남), 위키·태그로 거른 내 문서·보관됨 화면, 작업 연결 시트, 편집기 단어 수·빈 페이지 안내·"일치하는 블록이 없습니다" 를 스크린샷으로 봤다. 태그 추가·하위 페이지 위로·다른 페이지 밑으로·스페이스 이동·회의록 표시는 메뉴와 같은 코드를 임시 훅으로 부르고, 앱을 초기화해 서버에서 다시 받아 남은 것을 봤다(순서 바꾸기도 서버를 거쳐 유지됨). Mac 이 잠겨 있어 메뉴를 손으로 열고 고르는 것은 해 보지 못했고, 목차 스크롤은 페이지가 짧아 눈으로 확인하지 못했다. UI 테스트 `DocPageUITests` 3개는 컴파일만 했다.
  - [x] 빈 페이지의 "새로 추가: 표·하위 페이지" (2026-12-05): 편집기의 빈 페이지 안내 아래에 Mac 의 `doc_start_offer` 처럼 "새로 추가" 와 표·하위 페이지 버튼이 있다(`DocEditor.swift`). 표는 도구 막대의 표 버튼처럼 Mac 의 3열 빈 표를 넣고 표 편집을 열고, 하위 페이지는 쓰던 글을 저장한 뒤 새 페이지를 연다. 글을 쓰면 사라진다. 확인: iPhone 16 Plus 시뮬레이터(한국어)에서 빈 페이지와 글이 있는 페이지를 스크린샷으로 봤다. UI 테스트 `DocPageUITests` 의 `testAnEmptyPageOffersATable`·`testAnEmptyPageOffersASubpage` 는 컴파일만 했다.
  - [ ] 보기·댓글 권한만 있는 문서의 열람은 인기 위키에 세지 않는다(iPhone 은 서버가 되돌리는 편집을 막으므로, Mac 은 센다). 표의 머리 줄 켜고 끄기, 행·열 끌어서 옮기기는 Mac 에도 없다.
  - [x] 허들 녹음 → AI 회의록 (2026-12-05): 서버가 녹음을 할 수 있으면(`call_token` 의 `record`) 허들 아래 줄에 녹음 버튼이 생긴다. 누르면 Mac 과 같은 `call_record` 를 보내고, 서버의 녹음기(`wb-recorder`)가 들어오면 이름 밑에 빨간 "Recording" 이 뜬다(녹음기는 사람 칸·인원에서 뺀다). 멈추면 "Writing meeting notes…" 가 보이다가 서버가 대화에 "Meeting notes: [문서](workboard://doc/ID)" 와 요약을 올린다. 15초 안에 녹음기가 오가지 않으면 버튼은 원래 상태로 돌아간다(Mac 과 같음). 로직은 `HuddleRecord.swift`(`RecordState`), 가짜 서버는 `--record` 로 녹음을 흉내 낸다(녹음기는 방에 들어오지 않고, 멈추면 회의록 문서와 메시지를 만든다). Kit 테스트 `HuddleRecordTests`(멈추면 회의록 문서가 오는지, 녹음 못 하는 서버는 알림) 통과, 시뮬레이터에서 가짜 서버 + livekit-server 로 버튼 눌림·"회의록 만드는 중…"·대화에 올라온 회의록을 화면으로 확인했다.
  - [x] 즐겨찾기, 채널 북마크, 스페이스 개요 카드, 채널 순서·내 분류 (2026-12-05): Mac 과 같은 형식·같은 자리에 저장한다. 즐겨찾기는 맨 위 `favorites`(`{"List":ID}` 같은 Location, 내 기기 사이에 `mine` 으로 오간다)와 `extra.starred`("task:ID", "doc:ID")이고 홈의 "Favorites" 절에 보인다(목록·폴더·스페이스는 길게 눌러서, 작업·문서는 ... 메뉴에서). 북마크는 `extra.bookmarks`(`channel` 이 있으면 그 대화 위 칩, 없으면 스페이스 개요). 스페이스 화면 위에 Mac 개요의 Recent(`extra.recent`)·Docs·Bookmarks 카드가 있고 ... > Customize 로 숨긴다(`extra.hidden_cards`). 채널 순서는 `channels[].pos` 로 owner 만 바꾸고(길게 눌러 Move up/down, 또는 끌어서), 내 분류는 `extra.channel_groups` 로 채팅 목록에서 만들고 접고 이름 바꾸고 지운다. 내 분류는 `mine` 으로 내 Mac 과 오간다. Kit 테스트 `SidebarTests` 통과, 시뮬레이터에서 홈 즐겨찾기·채팅 분류·대화 위 북마크 칩·스페이스 개요를 한국어로 확인했다.
  - [x] 대화 안 찾기 막대, CSV 가져오기·내보내기, Labs (2026-12-05): 대화의 필터 메뉴 > "Find in conversation" 이 위에 찾기 막대를 연다. Mac 처럼 메시지마다 나온 횟수를 세어 "2/5" 로 보이고, 가장 새 결과에서 시작해 위·아래 화살표로 돌며, 지금 결과의 메시지에 노란 배경이 깔린다(`ConversationFind.swift`, from:·has: 도 같다). 목록의 ... 메뉴에 "Export to CSV"·"Import from CSV" 가 있고 Mac 과 같은 열(name,status,priority,due,assignee,list)로 파일 앱에 저장하고 읽는다(`Csv.swift`). 설정 > 모양 > Labs 에 Mac 의 세 가지(`extra.labs` 의 compact·week_monday·confetti)가 있다(월요일부터는 플래너가 읽는다). 좁은 행은 목록의 작업 행을 한 줄로 줄이고, 축하는 작업을 끝내면 위에 "🎉 Nice!" 와 색종이를 띄운다. Kit 테스트 `CsvFindTests`·`SidebarTests` 통과, 시뮬레이터에서 찾기 막대(spec 2/2)·좁은 행·Labs 화면을 확인했다. UI 테스트 `SidebarUITests` 는 컴파일만 했다.
  - [x] 즐겨찾기(`favorites`)와 별(`extra.starred`)이 내 기기(Mac·iPhone·iPad) 사이에 오간다 (2026-12-05): `mine` 의 `favorites`·`starred` 파트로, 항목마다 최신 변경이 이긴다. Mac 에서 A, iPhone 에서 B 를 별표하면 둘 다 남고, 별을 빼면 그것도 따라간다. 새 것은 별표한 순서대로 끝에 붙고, 있던 것은 그 기기의 순서를 지킨다. 업데이트한 기기가 처음 맞출 때는 가진 것을 0 으로 찍고 없는 것을 뺀 것으로 치지 않으므로(`collected`, 기기에만 두고 보내지 않음) 다른 기기의 즐겨찾기를 지우지 않는다. 팀 사본(`wb_sync::shareable`, `Sync.outgoing`)에서는 `favorites` 를 비우고, iPhone 이 처음 받는 사본에 든 남의 즐겨찾기는 가져오지 않는다. 확인: wb-sync 단위 테스트, 실제 서버 통합 테스트(`my_favorites_reach_my_other_devices_only`, 앱 `my_favorites_go_between_my_devices`), Kit `MineTests`(가짜 서버로 iPhone 과 iPad 사이) 통과, `scripts/wt verify` 통과.
  - 원래 Mac 전용이라 세지 않는 것: 서버 없는 로컬 작업공간, 작은 창, 언어 고르기, 업데이트 확인, 다른 작업공간 알림 연결(푸시로 대신).
- **iPad (2026-12-05):** 넓은 창은 Mac 처럼 3단, 좁은 창(Split View·Slide Over)은 iPhone 과 같은 한 줄 스택이다. 앱은 원래 iPad 용으로 빌드돼 있었다(`TARGETED_DEVICE_FAMILY = "1,2"`, 여러 창 `UIApplicationSupportsMultipleScenes = YES` 는 빌드된 Info.plist 로 확인). 화면은 `ios/Workboard/WideViews.swift`, 규칙은 `WorkboardKit/WideLayout.swift`(테스트 `WideLayoutTests` 7개).
  - [x] 넓은 화면에서 사이드바 + 목록 + 상세 3단 분할(2026-12-05): 가로 폭이 `regular` 이면 `NavigationSplitView`. 왼쪽은 Home(장소·스페이스), 가운데는 목록 화면(채팅·받은함·오늘·스페이스·목록·문서·도구 등, `Route.isList`), 오른쪽은 거기서 연 것(대화·작업·문서·화이트보드...)과 그 위로 연 것. iPhone 과 같은 `Nav.path` 하나를 `SplitPath` 가 세 칸으로 나눠 보여 주므로 창이 좁아져도 보던 곳이 그대로다. 가운데 줄을 누르면 오른쪽이 바뀌고(쌓이지 않음), 사이드바를 누르면 처음부터, 작업만 열린 경로(알림·링크)는 그 목록을 가운데에 놓는다. 고른 줄은 사이드바·가운데에서 색으로 표시. 폭 1100pt 이상(가로)은 세 칸, 그보다 좁으면(세로) 가운데+오른쪽이고 사이드바는 버튼으로 연다. 오른쪽이 비면 "열린 항목 없음". 시뮬레이터(iPad Pro 11·13, 세로)에서 채팅 목록 → 대화, 다른 대화로 바꾸기, 작업 경로, 한국어 화면을 스크린샷으로 확인했다(줄 누르기는 임시 코드로 셀 선택을 불러서 확인, 커밋하지 않음). 가로는 시뮬레이터를 돌릴 수 없어(화면 잠김) 13" 세로에 기준을 낮춘 임시 빌드로 세 칸을 봤다.
  - [x] 허들 옆 패널·별도 창, 타일 열 수(2026-12-05): 넓은 창에서는 `.fullScreenCover` 대신 오른쪽 `inspector` 패널(가로에서는 칸, 세로에서는 위에 겹침). 패널의 창 버튼으로 허들만 따로 창(`WindowGroup(id: "huddle")`)으로 옮기고, 창의 버튼이나 창 닫기로 다시 패널로. 허들이 끝나면 그 창은 닫힌다. 타일은 `HuddleTiles.layout` 으로 폭에 맞는 만큼 한 줄에(최소 150pt, iPhone 은 전처럼 2개), 넓은 창에서 한두 명이면 화면보다 크지 않게. iPhone 은 그대로 전체 화면. 시뮬레이터에서 패널 모양만 봤고(LiveKit 없이), 타일 수는 단위 테스트로 확인했다.
  - [x] 하드웨어 키보드 단축키(2026-12-05): `KeyCommands`(Mac `shortcuts_body` 의 표에서 iPad 에 같은 동작이 있는 것)를 `.commands` 메뉴로 넣어 Cmd 를 누르고 있으면 iPad 목록에 보인다. Cmd+K·Cmd+J 빠른 찾기, Cmd+N 새 작업, Cmd+G 새 메시지, Cmd+Option+N 새 창, Cmd+\ 사이드바, Cmd+[ / Cmd+] 뒤로·앞으로(`RouteHistory`), Ctrl+1~9 사이드바 장소, Cmd+1~4·Cmd+0 열린 작업 우선순위, Cmd+, 설정. 메시지 칸은 Return 보내기·Shift+Return 줄바꿈, "+" 빠른 추가는 Return·Cmd+Return 저장, Esc 취소. 키를 눌러 볼 수 없어 표·충돌은 단위 테스트로, 나머지는 빌드로만 확인했다.
  - [x] 여러 창(2026-12-05): 창마다 `WindowRoot` 가 자기 `Nav` 를 가진다(첫 창은 실행 인자의 것). 알림·지금 보는 대화 판단은 마지막으로 쓴 창(`Windows.key`). 작업·문서·화이트보드·대화·목표·회의·대시보드 줄의 메뉴에 "새 창에서 열기"(`WindowGroup(id: "item", for: String.self)`, 그 하나만 오른쪽 칸에 보이고 사이드바는 버튼으로), 문서·작업·화이트보드 줄은 화면 끝으로 끌면 새 창(`NSUserActivity` `com.seojigwon.workboard.open`, Info.plist `NSUserActivityTypes`). 빌드로만 확인했다.
  - [x] 포인터·메뉴·끌어 놓기·popover(2026-12-05): 사이드바 줄·"+"·설정 버튼에 hover 효과. 줄 메뉴(`RowMenus.swift`): 작업은 Mac 의 작업 메뉴처럼 새 창·링크 복사·ID 복사·완료·상태·우선순위·마감일(오늘·내일·다음 주·없음)·보관, 대화는 새 창·읽음으로 표시, 문서·화이트보드·목표·회의·대시보드는 새 창·링크 복사(메시지는 원래 있던 메뉴). 다른 앱에서 끌어온 파일을 메시지 칸에 놓으면 첨부, 작업 화면에 놓으면 작업 첨부. 작업 줄을 예정의 날짜 머리에 놓으면 그날로 마감. Home 의 "+" 는 iPad 에서 버튼 옆 popover(스크린샷 확인). 끌어 놓기는 시뮬레이터에서 해 볼 수 없어 빌드로만 확인했다. UI 테스트 `IPadUITests` 7개는 컴파일만 했다(Xcode 16.4).
  - [x] 작은 고르기 창을 popover 로(2026-12-05): 작업의 이동·하위 작업으로·리마인더(⋯ 버튼 옆), 마감일·시작일·시간, 예상 시간, 태그 더하기, 시간 더하기, 관계 작업 고르기, 목표의 대상 더하기, 메시지 예약 시간, 오늘·예정의 "+" 가 iPad 에서는 그 버튼 옆 popover, iPhone 은 그대로 시트(`quickSheet`, 목록이 든 것은 내용에 맞는 높이). 담당자·상태·우선순위·지켜보는 사람은 원래 메뉴라 iPad 에서 이미 버튼 옆에 뜬다. iPad Pro 11·13, iPad Air 11 세로에서 이동·마감일·리마인더·오늘 "+" 를 한국어·영어 스크린샷으로 확인했다(여는 것은 임시 코드, 커밋하지 않음). UI 테스트 `testTaskPickersArePopoversByTheirButtons` 는 컴파일만 했다.
  - [x] Mac 의 한 글자 단축키와 Cmd+F(2026-12-05): T·Option+T 새 작업, R 새 리마인더, N·P 메모장 열기/닫기(열린 것 위에 열고, 메모장이 맨 위면 닫는다). 글자 칸·메시지 칸·문서가 키보드를 가진 동안에는 메뉴에서 빠져서 글자가 그대로 입력된다(`KeyFocus`: UITextField·UITextView 의 편집 시작·끝 알림 뒤 first responder 가 `UIKeyInput` 인지 본다). 고르는 규칙은 `KeyCommands.letters`·`active(typing:)`·`togglingNotepad` 로 단위 테스트했다. Cmd+F 는 대화가 보이는 동안 그 대화의 찾기 막대를 연다(`Nav.find`, 대화 화면이 넣고 뺀다). 키를 눌러 볼 수 없어 실제 동작은 빌드로만 확인했다.
  - [ ] 목록 순서 끌기, 플래너 날짜 칸으로 끌기는 각 화면 쪽 일(위 목록·플래너 항목). 목록의 필터·필드·여러 개 고친 뒤의 시트, 표의 날짜 칸, 회의·폼의 목록 고르기, 목표의 작업 고르기는 메뉴에서 열려 가리킬 버튼이 없어 iPad 에서 가운데 카드(폼 시트)로 둔다.
  - [x] iPadOS 27 에서 UI 테스트로 확인 (2026-12-06): iPad Air 11-inch (M4, iOS 27.2) 가로에서 세 칸은 설계대로 나왔다. 처음에 다 실패한 것은 (1) 문서를 새 창으로 여는 테스트가 남긴 창을 iPadOS 가 다음 실행 때 앞에 되살려서였다. `-wbReset` 으로 띄우면 첫 창이 실행 인자의 화면을 보이고 나머지 창을 닫는다(`WideViews.swift` 의 `OnlyWindow`). (2) 채팅 목록의 채널 줄(카테고리 안팎)에 "새 창에서 열기"·"읽음으로 표시" 와 고른 줄 표시가 빠져 있었다(DM 줄에만 있었다). (3) 목록 보기의 열(700pt 이상)은 iPad 의 가운데 칸(최대 520pt)에서 한 번도 나오지 않았다. 이제 아무것도 열지 않은 작업 목록은 Mac 처럼 오른쪽 칸 자리까지 차지하고(사이드바 + 목록 두 칸), 작업을 열면 세 칸으로 돌아간다. 세로에서는 사이드바 옆 목록이라 열은 가로에서만 나온다. (4) iOS 27 이 넓은 목록 행·허들 실패 화면의 식별자를 안의 버튼에 덮어써서 `.accessibilityElement(children: .contain)` 으로 막았다. (5) 테스트 쪽: 메뉴 안에서 하위 메뉴(우선순위)를 누르면 60초 대기가 다시 걸리던 것, iOS 27 이 테스트가 앱의 복사 내용을 읽지 못하게 해서 앱의 검색 칸에 붙여 넣어 확인. 허들 패널을 열면 가로에서도 폭이 1100pt 아래라 사이드바는 숨는다(설계대로). `IPadUITests` 9개와 `testAWideListShowsTheFieldsAsColumns` 가 새 서버로 두 번 통과.
  - [ ] 가로 화면의 세 칸과 허들 칸, 좁은 Split View 에서 iPhone 화면과 같은지, 실제 키보드(한국어 입력 중 Return 포함)·포인터·Stage Manager 창·다른 앱에서 끌어오기는 실기기 확인이 필요하다(`docs/macbook/README.md`).
- **한 서버의 여러 워크스페이스(2026-11-18):** 서버 하나가 워크스페이스를 여러 개 두게 됐다(`docs/server-design.md` "한 서버에 여러 워크스페이스"). iPhone 은 `/w/<id>` 주소로 로그인하고 초대 링크로 들어오는 것까지 된다(`ServerAddress`, `InviteLink`, `CallAPI.room`). 여러 워크스페이스를 보관하고 오가는 것은 2026-11-19 에 들어갔다(위 "워크스페이스 전환"). 로그인 때 `POST /auth/workspaces` 로 목록을 받아 고르게 하는 일이 남았다. 열려 있지 않은 워크스페이스의 push 는 2026-11-19 에 들어갔다.

## 사용자가 정할 것

- **번들 ID와 서명 팀:** 2026-11-16 에 정했다. `com.seojigwon.workboard`, 팀 `K6599UJ4KM`("푸시 설정" 참고).
- **스크린샷을 레포에 넣을지:** `ios/screenshots/`. 맥 앱의 `/shots` 는 `.gitignore` 에 있다.
- **livekit-server 를 어디서 시험할지:** 서버 세션의 Mac mini 에서 할지, 이 맥에 설치해서 할지.

## 위젯, 허들 Live Activity, 단축어 (2026-12-08)

**위젯** (`ios/WorkboardWidgets`, 번들 ID `<앱>.widgets`). 오늘 할 일(작은·중간·큰, 잠금 화면 세 가지)과 안 읽음(작은, 잠금 화면 세 가지) 두 종류다. 오늘 할 일 위젯은 안 읽은 알림이 있으면 그 수도 같이 보여 준다(홈 화면은 오른쪽 위 "안 읽음 N개", 누르면 받은 편지함; 잠금 화면은 트레이 아이콘과 숫자). 위젯은 서버에 붙지 않는다. 앱이 작업공간을 볼 때마다(`Notifier.scan`, 조용한 푸시의 `settle`) `WidgetBridge` 가 요약(`WidgetSnapshot`, WorkboardKit)을 앱 그룹 폴더의 `widget.json` 에 쓰고, 달라졌을 때만 `WidgetCenter.reloadAllTimelines()` 를 부른다.

- 요약에는 일주일 안에 마감인 내 열린 작업(지난 것 포함, 최대 30개), 앱 아이콘 숫자(`Notify.badge`), 대화 목록이 들어 있다. 위젯이 그릴 때 그날 기준으로 "오늘"과 "지남"을 다시 센다. 그래서 앱을 열지 않은 채 날이 바뀌어도 맞다. 자정과 오늘 마감 시각마다 다시 그린다.
- 앱 그룹 이름은 두 Info.plist 의 `WBAppGroup`(`group.$(WB_BUNDLE_ID)`)에서 읽는다(`WorkboardShared/AppGroup.swift`).
- 누르면 `workboard://open/today`, `workboard://open/inbox`, `workboard://task/ID` 로 앱이 그곳을 연다(`Nav.openURL`). `WidgetLinksUITests` 가 확인한다.

**허들 Live Activity.** 허들 통화에 들어가면 `CallManager` 가 잠금 화면과 Dynamic Island 에 대화 이름, 사람 수, 경과 시간, 마이크·나가기 버튼을 띄운다(`HuddleLiveActivity.swift`). 버튼은 `LiveActivityIntent` 라서 앱 안에서 돌고 `HuddleControls` 로 허들에 전해진다. 허들이 오디오로 앱을 깨워 두므로 갱신은 앱이 직접 하고 푸시는 쓰지 않는다. 앱이 허들 중에 꺼졌다 다시 켜지면 남은 것을 지운다. 처음 한 번 iOS 가 "실시간 현황을 허용하겠습니까?" 를 묻는다.

**단축어·Siri** (`AppIntents.swift`). "작업 추가"(이름, 마감일 선택; 마지막에 고른 목록 또는 첫 목록에 나에게 맡김), "오늘 할 일 보기", "허들 들어가기"(대화 고르기) 세 가지다. 모두 앱을 열고(`openAppWhenRun`) 앱이 준비되면(`AppBridge.ready`) 실행한다. 저장된 워크스페이스는 첫 창이 뜬 뒤에 읽으므로, 작업 추가와 허들은 워크스페이스가 열릴 때까지(허들은 서버 연결까지) 15초 동안 기다린다. 그래도 안 되거나 로그아웃 상태, 넣을 목록이 없음, 허들 실패면 이유를 담은 오류로 끝나서 Siri·단축어가 그 이유를 말한다(`ShortcutProblem`). 로그아웃하면 위젯 요약(`widget.json`)을 빈 상태로 쓰고, 앱 아이콘 숫자를 0으로, 예약한 시각 알림(`clock-`)을 지우고, 허들 중이면 나간다(`Notifier.signedOut`). 한국어 문구는 `AppShortcuts.xcstrings`.

**허들 알림.** 아이폰이 `call_in` 으로 자기가 들어간 허들을 서버에 알리고, `calls` 로 누가 어느 허들에 있는지 받는다(`LiveCalls.swift`, 맥과 같은 메시지). 그래서:

- 내가 이미 들어가 있는 허들(이 폰이든 맥이든)은 울리지 않는다. 서버는 그 폰에 푸시를 보내지 않고(`server/src/notify.rs`), 앱 알림도 거른다(`Notify.withoutJoinedCalls`, 맥은 `notify_scan`).
- 알림 문구는 "OO님이 허들을 시작했습니다", 본문은 "# general에서 참여하세요"(1:1 대화는 "대화에서 참여하세요"). 서버 푸시, 아이폰, 맥이 같은 문구다.
- 이미 진행 중인 허들에 아이폰으로 들어가면 "허들을 시작했습니다" 카드를 다시 올리지 않는다. 예전에는 다시 올려서 대화방 사람들이 또 울렸다.

시뮬레이터에서 확인한 것: 요약 파일 내용(작업 3개, 안 읽음 1, 대화 3개), 위젯 갤러리의 한국어 오늘 위젯, 실제 LiveKit 허들(`livekit-server --dev` + `wb-fake-server --port 18790 --livekit-dev`)에서 잠금 화면의 Live Activity.

