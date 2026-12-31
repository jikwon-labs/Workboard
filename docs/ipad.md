# iPad 에서 맥 앱 그대로 쓰기 (시험판)

iPhone 앱(`ios/`, SwiftUI)과는 별개다. 맥 앱(Rust + egui) 코드를 iOS 용으로 빌드해 iPad 에서 맥과 같은 화면을 띄운다. 2026-11-22 에 시험판을 만들었다.

## 띄우는 법

    scripts/ipad-sim                                # iPad mini (A17 Pro) 시뮬레이터에 빌드·설치·실행
    WB_IPAD="iPad Air 11-inch (M4)" scripts/ipad-sim

- 번들 ID `com.seojigwon.workboard.desk`, 이름 "Workboard Desk". iPhone 앱과 따로 깔린다.
- 데이터는 앱 컨테이너의 `Library/Application Support/Workboard` 에 둔다(`src/os.rs`).
- 이 맥에는 Simulator 창 앱이 없어 화면 없이 돈다. 화면은 `xcrun simctl io <udid> screenshot x.png` 나 아래 UI 테스트로 본다.

## 실제 iPad 에 설치

    scripts/ipad-device               # 연결된 iPad 에 정식(release) 빌드를 서명해 설치하고 실행
    WB_DEBUG=1 scripts/ipad-device    # 디버그 빌드

- iPad 를 케이블로 연결하고 "이 컴퓨터를 신뢰", 설정 > 개인정보 보호 및 보안 > 개발자 모드를 켠다.
- 서명 프로파일은 Xcode 자동 서명으로 만든다. iPhone 앱 프로젝트를 이 앱의 번들 ID 로 한 번 빌드하면 iPad 가 팀에 등록되고 개발용 프로파일이 생긴다(`target/ipad-device/desk.mobileprovision`, iPad 가 바뀌면 다시 만든다).
- 앱은 LiveKit 의 WebRTC 를 거쳐 Swift 라이브러리를 쓰므로, 실기기에서는 `/usr/lib/swift` 를 찾게 해야 한다(`build.rs`). 없으면 "Library not loaded: @rpath/libswiftCoreMedia.dylib" 로 시작하자마자 꺼진다.
- 글꼴: 맥은 `/System/Library/Fonts/SFNS.ttf`·`AppleSDGothicNeo.ttc` 를 읽지만 iPad 에는 그 경로가 없어 글자가 모두 네모로 나왔다. iPad 에서는 iOS 에 글꼴 파일 위치를 물어(`os::ios_font_files`, CoreText) `/System/Library/Fonts/Core/SFUI.ttf` 와 `.../Core/AppleSDGothicNeo.ttc` 를 읽는다. 시뮬레이터는 맥의 파일을 그대로 읽어서 이 차이가 보이지 않는다. 굵은 한글 제목은 묶음 안의 Bold 를 무게로 찾는다(맥 6번, iPad 9번).
- 2026-11-22 iPad mini 6세대(iPad14,1, iPadOS 27.2.1)에 설치해 실행되는 것까지 확인했다.

## TestFlight

    scripts/ipad-testflight                    # 정식 빌드, 묶기, App Store Connect 에 올리기
    WB_EXPORT_ONLY=1 scripts/ipad-testflight   # 올리지 않고 배포용 서명한 .ipa 까지

- Rust 앱에는 Xcode 프로젝트가 없어서 iPhone 앱 프로젝트를 빌린다. 이 앱의 번들 ID 로 묶고(아이콘과 App Store Connect 가 보는 SDK 정보가 따라온다), 묶음 안의 실행 파일을 Rust 앱으로, Info.plist 를 `ios/ipad-egui/Info.plist` 로 바꾼 뒤 Xcode 가 배포용으로 서명해 올린다(`ios/ipad-egui/ExportOptions.plist`). 빌드 번호는 App Store Connect 가 고르고, 버전은 `Cargo.toml` 의 것을 쓴다.
- 처음 한 번 사람이 할 일: App Store Connect 웹에서 앱을 만든다(API 로는 못 만든다). 플랫폼 iOS, 이름 "Workboard Desk"(이미 쓰는 이름이면 다른 이름), 기본 언어 한국어, 번들 ID `com.seojigwon.workboard.desk`, SKU 아무거나. 그 앱의 TestFlight 에서 내부 테스트 그룹을 만들고 "자동 배포"를 켜고 팀원을 넣는다. 스크립트는 `swift ios/scripts/asc.swift app-id --bundle com.seojigwon.workboard.desk` 로 앱이 있는지 먼저 본다.
- API 키는 iPhone 앱과 같은 `~/.appstoreconnect/workboard.env`.
- 2026-11-22 App Store Connect 에 "Workboard Desk"(앱 ID 6837779375)를 만들고 내부 그룹 "Internal"(자동 배포, 테스터: 계정 주인)을 두었다. 첫 빌드 0.1.22 를 올렸다. App Store Connect 는 64비트 앱에 `UIRequiredDeviceCapabilities` = arm64 를 요구해서 Info.plist 에 넣었다.

## 손으로 누르는 시험

`ios/WorkboardUITests/DeskUITests.swift` 가 XCUITest 로 이 앱을 띄워 좌표로 누르고, 걸음마다 스크린샷을 남긴다. 처음에는 egui 가 iOS 에서 접근성 요소를 내놓지 않아 좌표로 눌렀다. 2026-12-05 부터 앱이 VoiceOver 용 요소를 내놓으므로(아래 "접근성") 이름으로 찾을 수도 있다(Xcode 16.4 인 이 Mac 에서는 iPhone 앱이 빌드되지 않아 아직 시험하지 못했다). 평소 iOS 테스트에서는 건너뛴다.

    TEST_RUNNER_WB_DESK=1 TEST_RUNNER_WB_DESK_STEPS="tap:565,520;tap:600,289;type:지권" \
      xcodebuild -project ios/Workboard.xcodeproj -scheme Workboard \
      -destination 'platform=iOS Simulator,name=iPad mini (A17 Pro)' \
      -only-testing:WorkboardUITests/DeskUITests test

시뮬레이터 주의: 화면 키보드의 내리기 키를 누르거나 `type:` 으로 글자를 보내면 그 시뮬레이터는 "외부 키보드 연결" 상태가 되어, 다시 켜도 어느 앱에서도 화면 키보드가 안 뜬다(설정 앱도 같다). 키보드를 시험할 때는 새 시뮬레이터를 만들고(`xcrun simctl create`) 화면 자판을 `tap` 으로 누른다.

걸음: `tap:x,y`, `drag:x1,y1,x2,y2`, `type:글자`, `portrait`, `landscape`, `wait:초`, `banner:글자`(그 글자가 든 알림 배너를 누른다. 배너는 SpringBoard 가 그려서 `tap` 으로는 닿지 않는다). 좌표는 가로 화면 기준 포인트(1133 x 744). 스크린샷은 `xcrun xcresulttool export attachments` 로 꺼낸다.

## 시험에서 확인한 것 (iPad mini 시뮬레이터)

- 로그인, 계정 없이 시작, 메인 화면(사이드바, 목록, 상단 줄)이 맥과 같게 그려진다. 그리기는 wgpu + Metal.
- 한국어 표시(시스템 언어를 따름), 가로·세로 돌리기.
- 글자 칸을 누르면 화면 키보드가 뜨고, 한글 자판을 눌러 조합한 글자("가나")와 붙여 넣은 한글이 들어간다.
- 앱을 다시 열어도 데이터가 남는다.
- 화면 키보드가 뜨면 앱이 키보드 위 영역만 쓴다(2026-11-22). iOS 의 키보드 알림으로 높이를 받아(`src/os.rs` `keyboard_cover`) egui 화면 높이를 줄인다(`src/app/files.rs` `make_room_for_keyboard`). 로그인 화면은 키보드가 뜰 때 시작·계속 버튼까지 스크롤하고, 채널 오른쪽 목록은 짧은 화면에서 스크롤된다. 가로 iPad mini 에서 키보드는 744pt 중 390pt 를 가린다. 맥에서는 `os::fake_keyboard` 로 같은 상황을 만들어 시험한다(`src/app/ui_tests/sign_in.rs` 의 `the_ipad_keyboard_*`).

- iOS 27 에서 켜진다(2026-11-22). iOS 27 은 UIScene 으로 화면을 띄우지 않는 앱을 시작하자마자 끄는데(`UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption`), winit 0.30 은 장면 없이 창을 만든다. 그래서 Info.plist 에 장면 설정(`UIApplicationSceneManifest`, 담당 클래스 `WBSceneDelegate`)을 넣고, `src/os.rs` 의 `adopt_scenes` 가 그 클래스를 만들어 winit 의 창을 장면에 붙인다. 장면에 붙인 창에서는 키보드가 뜬 채로 iPad 를 돌리면 키보드가 처음 모양 그대로 남아서, 돌릴 때 키보드를 내렸다가 0.5초 뒤 다시 올린다(`follow_rotation`). iOS 26.5 와 27 시뮬레이터에서 둘 다 확인했다.

- 손가락(2026-11-22): egui-winit 은 첫 손가락을 마우스로 바꿔서, 사이드바를 쓸면 줄 끌기가 잡혀 스크롤이 안 됐다. `src/app/touch.rs` 가 egui 보다 먼저 입력을 고친다. 바로 움직이면 스크롤(빠르게 쓸면 관성), 움직이지 않고 떼면 클릭, 0.35초 누르고 있다가 움직이면 예전처럼 끌기. 손가락을 대고 있는 동안에는 그 줄이 hover 처럼 밝아진다.

## 알림 (2026-11-27)

맥 앱과 같은 알림이 온다(`src/notifier.rs` 의 `apple` 모듈을 맥과 같이 쓴다).

- 앱이 켜져 있을 때: 앱 안 토스트. 앱 아이콘 숫자는 받은 편지함과 안 읽은 DM, "모든 메시지" 로 알림을 켠 채널의 안 읽은 메시지(설정 > 알림 "앱 아이콘에 안 읽은 수 표시").
- 앱이 백그라운드이거나 꺼져 있을 때: 팀 서버가 Apple 푸시로 보낸다. 앱은 플랫폼 `ipados` 로 토큰을 보내고, 서버는 iPad 번들 ID(`com.seojigwon.workboard.desk`, apns.json 의 `topic` 에 ".desk")로 보낸다. 백그라운드로 가면 서버 연결을 끊는다(`wb_net::set_away`, `os::follow_background`). 붙어 있으면 서버는 "앱이 직접 알린다"고 보고 푸시를 안 보내는데, 백그라운드의 앱은 화면을 그리지 않아 알림도 계산하지 않기 때문이다. 앞으로 오면 다시 붙는다.
- 마감·회의·목표·리마인더는 맥처럼 미리 iOS 에 예약한다(`plan_clock`).
- 배너를 누르면 그 작업·대화·목표가 열린다.
- 푸시 토큰의 환경: 실기기 개발 빌드(`scripts/ipad-device`)는 프로파일의 `aps-environment` 로 development, 시뮬레이터도 development, TestFlight 는 production(`notifier::push_env`). 서명 스크립트 셋 모두 푸시 권한을 넣는다. 시뮬레이터는 권한을 서명에 넣으면 앱을 띄우지 않아서 실행 파일 안(`__TEXT,__entitlements`)에 넣는다(`build.rs`).
- winit 은 iPad 에서 앱 delegate 를 두지 않아, 푸시 토큰을 받는 delegate(`WBPushDelegate`)를 직접 건다.
- **슬랙식 메시지 푸시(2026-12-09):** iPhone 앱과 같이 DM·채널 메시지 푸시에 보낸 사람 프로필 사진·이름, 채널이면 그 아래 `#채널` 이 뜬다(`docs/ios-design.md` "알림" 의 슬랙식 메시지 알림). 알림 서비스 확장은 iPhone 앱 것(`ios/WorkboardNotifications`)을 그대로 쓴다. TestFlight·케이블 설치판이 iPhone 프로젝트를 `WB_BUNDLE_ID=com.seojigwon.workboard.desk` 로 빌려 만들 때 `PlugIns` 에 `com.seojigwon.workboard.desk.notifications` 로 같이 들어간다. 사진은 Desk 앱이 팀원 사진을 받으면 앱 그룹 폴더(`group.com.seojigwon.workboard.desk/Avatars/<sha256>.png`)에 복사해 둔다(`App::share_profile_photos`, `os::shared_folder`). 두 서명 스크립트가 Rust 앱을 다시 서명할 때 entitlements 에 `com.apple.developer.usernotifications.communication` 을 넣는다(`Desk.entitlements` 는 Xcode 가 확장들에도 씌워서 넣지 않는다. 확장 App ID 에는 그 기능이 없어 빌드가 실패한다), `Info.plist` 에 `NSUserActivityTypes` 의 `INSendMessageIntent` 가 있다. Apple Developer 의 App ID `com.seojigwon.workboard.desk` 에 Communication Notifications 를 켰다(2026-12-09). 앱 안에 떠 있을 때의 토스트는 예전 그대로다. 실기기 확인은 아직.
- 2026-11-27 iPad mini 시뮬레이터에서 확인: 알림 허용, 토큰 등록, 백그라운드에서 실제 APNs(sandbox) 배너(DM·댓글·멘션), 배너를 누르면 작업 열림, 예약한 리마인더 배너. 실기기는 아직.

## 화면 나눠 보기 (2026-11-29)

- 맥에서 문서·화이트보드·회의·작업·화면 공유를 "새 창에서 열기"로 따로 띄우는 기능(`src/app/popout.rs`)이 iPad 에서는 화면 오른쪽에 붙는다. iPad 에서는 egui 가 창을 하나만 만들기 때문이다(eframe 이 데스크톱이 아니면 새 창을 앱 안에 그린다). 왼쪽에는 채팅 같은 원래 화면이 그대로 남는다.
- 경계선을 끌어 폭을 바꾼다(손가락은 0.35초 누른 뒤 끈다, `src/app/touch.rs`). 처음 폭은 절반이지만 왼쪽이 600pt(가운데 크기 배치) 아래로 줄지 않게 잡는다. 여러 개를 열면 위쪽 탭으로 고르고, X 로 닫고, "메인 창으로 되돌리기"로 원래 화면에 되돌린다. 폭이 680pt 보다 좁으면 나누지 않고 오른쪽 화면이 전체를 쓴다.
- `ios/ipad-egui/Info.plist` 의 `UIRequiresFullScreen` 을 false 로 바꿔, iPad 화면 분할·Stage Manager 에서 다른 앱 옆에 둘 수 있다. TestFlight 판에는 다음 iPad 배포부터 들어간다.
- 2026-11-29 iPad mini 시뮬레이터에서 확인: 문서를 오른쪽에 띄운 채 왼쪽에서 #general 을 열었다. 다른 앱 옆에 두고 창 크기를 바꾸는 것은 시뮬레이터에서 시험하지 못했다.

## 앱 아이콘

TestFlight 판은 iPhone 앱 프로젝트를 빌려 만들어 그 아이콘(`ios/Workboard/Assets.xcassets`)을 그대로 쓴다. 손으로 묶는 시뮬레이터판(`scripts/ipad-sim`)과 케이블 설치판(`scripts/ipad-device`)은 아이콘이 빠져 홈 화면에 빈칸으로 보였다. 2026-12-05 부터 `scripts/ipad-icons` 가 같은 카탈로그를 iPad 용 `Assets.car` 로 컴파일하고 `CFBundleIcons` 를 Info.plist 에 넣는다. 시뮬레이터 홈 화면에서 확인.

## Mac 과 같게 맞추기 (2026-12-05 전수조사)

목표는 iPad 의 Desk 앱이 Mac 앱과 기능이 같은 것이다. 2026-12-05 에 코드 전체를 훑어 빠진 것을 모았다. 끝난 것은 `[x]`, 남은 것은 `[ ]`.

손가락과 키보드
- [x] 길게 누르기(0.5초) = 오른쪽 클릭. 채널·문서·달력·표 줄의 메뉴가 열린다. 누른 채 움직이면 예전처럼 끌기(`src/app/touch.rs`).
- [x] 탭한 뒤 포인터가 그 자리에 남아, 마우스를 올려야 보이던 버튼(메시지의 반응·답글·더 보기, 목록 줄의 메뉴 버튼)이 다음 탭을 기다린다.
- [x] 작은 버튼 옆을 눌러도 눌린다(`interact_radius` 10).
- [x] 하드웨어 키보드: Cmd 가 명령 키, 방향키·Esc·Return·Tab, Cmd+C/X/V 가 iPad 클립보드(`src/os.rs` `hid_*`, winit 뷰에 `pressesBegan` 을 붙인다). 화면 키보드의 Return·Tab 도 키로 들어온다. 표기는 Mac 기호(⌘).
- [x] 앱이 복사한 글이 iPad 클립보드로 간다.
- [x] 손가락을 대고 가만히 있어도 제때 끌기·메뉴로 바뀐다. 입력 훅에서 다음 프레임을 부탁하면 eframe 이 낡은 요청으로 버려서, 프레임 안에서 부탁한다(`App::wake_in`).
- [ ] 하드웨어 키보드 키는 이 Mac 시뮬레이터에서 자동으로 누르지 못해 Mac 테스트(`os::fake_presses`)로만 확인했다. 실기기에서 Cmd+K, 방향키, Return 을 눌러 볼 것.
- [x] 두 손가락으로 화이트보드·사진을 확대한다. 전에는 첫 손가락이 스크롤로 바뀌어 확대가 아예 되지 않았다. 이제 두 번째 손가락이 닿으면 핀치가 되고, 포인터는 두 손가락 가운데, 함께 움직이면 이동(`touch.rs` `Pinching`). 트랙패드 확대는 winit 이 넘기지 않는다.
- [x] 다른 앱에서 파일 끌어 넣기(2026-12-05). winit 에 UIDropInteraction 이 없어서 winit 의 뷰에 직접 단다(`src/os.rs` `accept_drops`, delegate `WBDropDelegate`). 끄는 동안은 egui 의 hovered files 로, 놓으면 파일을 앱 안으로 복사해(NSItemProvider `loadFileRepresentationForTypeIdentifier`, 피커와 같은 `load_files`) dropped files 로 넘긴다(`os::take_drags`). 그래서 Mac 에서 Finder 파일을 놓을 때와 같은 곳에 간다: 대화(메시지 칸), 스레드(답글 칸), 작업 창(첨부). 끄는 동안 "놓으면 파일을 보냅니다" 상자도 Mac 처럼 뜬다. 링크나 고른 글자는 파일이 아니라서 받지 않는다(Mac 도 파일만 받는다). 파일 앱의 텍스트 파일은 파일 주소가 함께 와서 받는다. 같은 규칙으로 하드웨어 키보드 Cmd+V 가 파일 앱에서 복사한 파일도 붙여 넣는다(`os::pasteboard_files`, 원래 이름). 확인: Mac 테스트 `ipad_touch.rs` 의 `files_dragged_from_another_app_drop_where_they_do_on_the_mac`(같은 입구 `os::drag_over`/`drag_dropped` 로), 시뮬레이터에서 임시 코드로 뷰에 UIDropInteraction 이 붙은 것, PNG 파일 provider 를 놓아 상자가 뜨고 메시지 칸에 들어가는 것, 링크·글자·서식 있는 글 provider 를 거절하는 것, 클립보드의 PDF 를 Cmd+V 로 "Quarterly Report.pdf" 그대로 붙여 넣는 것. 시뮬레이터에는 다른 앱을 옆에 띄우고 끄는 자동화가 없어 실제 끌기는 실기기에서 볼 것(`docs/macbook/README.md`).
- [x] 접근성(VoiceOver)(2026-12-05). AccessKit 은 iOS 판이 없지만(accesskit_winit 이 iOS 에서 아무것도 안 한다) egui 가 만드는 접근성 트리는 iOS 에서도 같다. 그래서 egui 에 작은 패치(`third_party/egui` `Context::set_accesskit_sink`)를 넣어 매 프레임 트리를 받고, 앱이 직접 iOS 에 보여 준다(`src/os.rs` `follow_screen_reader`, `show_tree`). 컨트롤마다 `UIAccessibilityElement`(클래스 `WBA11yElement`)를 하나씩 만들어 winit 뷰의 `accessibilityElements` 로 내놓는다: 이름, 값(글 칸의 글), 종류(버튼·링크·그림·제목·글, 고른 것·흐린 것), 화면 위치. 같은 컨트롤은 프레임이 바뀌어도 같은 요소라 VoiceOver 가 자리를 잃지 않고, 컨트롤이나 이름이 바뀌면 `UIAccessibilityLayoutChangedNotification` 을 보낸다. 두 번 탭(`accessibilityActivate`)은 버튼이면 AccessKit 클릭, 글 칸이면 포커스로 egui 에 들어가고(그 뒤 화면 키보드는 원래 코드대로), 세 손가락 쓸기(`accessibilityScroll:`)는 그 자리 스크롤이다. VoiceOver 같은 읽는 프로그램이 요소를 물어 올 때만 트리를 만든다(VoiceOver 가 켜져 있거나 10초 안에 물었을 때). 읽는 순서는 egui 가 만든 순서(사이드바, 페이지, 그 위의 창)이고 화면 밖 것은 뺀다. 확인: Mac 테스트 `voiceover_reads_the_screen_and_presses_and_types_on_ipad`(같은 트리 변환·요청 입구로 읽기 순서, 스크롤해 채널 열기, 글 칸 포커스·입력·값 읽기·보내기), 시뮬레이터에서 임시 코드로 뷰의 요소를 물어 54개 요소의 이름·종류·위치가 화면과 맞고, 메시지 칸 활성화로 포커스, "Rail Planner" 활성화로 플래너가 열리는 것. 남은 한계: 글 칸은 iOS 에 공개된 "텍스트 필드" 종류가 없어 힌트로 말한다("텍스트 필드. 편집하려면 두 번 탭하세요."). egui 는 제목을 따로 표시하지 않아 제목도 글로 읽힌다. 슬라이더의 위·아래 쓸기 조절은 egui 가 AccessKit 의 늘리기·줄이기를 받지 않아 없다. 시뮬레이터에는 VoiceOver 가 없고 이 Mac 의 Xcode 16.4 로는 XCUITest 를 빌드하지 못해, 실제 VoiceOver 동작은 실기기에서 볼 것(`docs/macbook/README.md`).

시스템 연결
- [x] 서버 보안 연결: 실기기에는 rustls-native-certs 가 읽을 인증서 파일이 없어 https 서버에 붙지 못했다. 공개 루트(webpki-roots)를 앱에 넣었다(wb-net, LiveKit). 시뮬레이터도 시스템 파일을 안 읽게 해서 실기기와 같게 시험한다. 2026-12-05 시뮬레이터에서 example.com 연결 성공, 자체 서명 인증서는 거절 확인.
- [x] workboard:// 초대 링크가 앱을 열고 서버·코드를 채운다(Info.plist `CFBundleURLTypes`, 장면 delegate). iPhone 앱도 같은 scheme 이라 둘 다 깔려 있으면 iOS 가 하나를 고른다.
- [x] 파일·링크 열기: 링크는 iOS 가(Safari, 메일), 파일은 시스템 미리 보기(QuickLook)로. "Finder 에서 보기" 자리는 "공유"(파일에 저장, AirDrop, 다른 앱).
- [x] 컬러 이모지(Mac 과 같은 CoreText 코드).
- [x] "이 Mac" 문구를 "이 iPad" 로(로그인, 동영상 안내). 업데이트 확인은 TestFlight 안내. 동작 줄이기 설정을 따른다.
- [x] 서버 토큰은 키체인 대신 앱 파일에 둔다(일부러). iOS 는 그 파일을 다른 앱에서 못 읽고, 옮기면 iPad 사용자가 모두 로그아웃된다.
- [x] 고르기 창: 메시지·작업의 첨부는 "사진 / 파일" 을 물어 사진 보관함(PHPicker, HEIC 대신 JPEG 로 받는다)이나 파일 앱(문서 선택기)을, 프로필 사진·봇 아이콘은 사진 보관함을, Slack 가져오기는 zip 을 고르는 파일 앱을 연다. iOS 의 창은 나중에 답하므로 무엇을 위해 열었는지 `App::picking` 에 두었다가 답이 오면 처리한다(`src/app/picking.rs`). 2026-12-05 시뮬레이터에서 세 창이 뜨는 것, 고른 파일이 메시지 칸에 들어가는 것을 확인. 사진 보관함에서 실제로 눌러 고르는 것은 실기기에서 확인할 것.
- [x] 하드웨어 키보드 Cmd+V 로 클립보드의 사진(스크린샷, 사진 앱·Safari 에서 복사한 그림)을 붙여 넣는다(UIPasteboard). iOS 가 처음 한 번 "붙여 넣기 허용" 을 물을 수 있다. 파일 앱에서 복사한 파일도 2026-12-05 부터 붙여 넣는다(위 "끌어 넣기" 항목).
- [x] HEIC 사진 변환, 동영상 크기·길이·첫 장면, 앱 안 동영상·음성 재생, 음성 메시지 녹음: `src/media.rs` 의 Mac 코드(AVFoundation, ImageIO)를 iPad 에서도 쓴다. 녹음 전에 AVAudioSession 을 녹음+재생(스피커)으로 바꾼다. 2026-12-05 시뮬레이터에서 HEIC→PNG, 동영상 320x240 2초·첫 장면, 재생, 2.6초 녹음, 클립보드 사진 확인.
- [x] 카메라(허들 영상, 메시지용 사진 찍기): nokhwa 의 AVFoundation 은 macOS 에서만 동작해서 iPad 는 AVCaptureSession 을 직접 읽는다(`crates/wb-voice/src/video/ios_camera.rs`, 전면 카메라 먼저, iPad 를 돌리면 영상도 돈다). 시뮬레이터에는 카메라가 없어 "이 iPad에서 카메라를 찾지 못했습니다" 까지만 확인했다. 화면 분할 중에는 iOS 가 카메라를 멈춘다.
- [x] 화면 공유: iPhone 앱의 방송 확장(`ios/WorkboardBroadcast`, LiveKit `LKSampleHandler`)을 Desk 앱에도 `com.seojigwon.workboard.desk.broadcast` 로 넣는다. 허들에서 "iPad screen" 을 고르면 Desk 가 앱 그룹 `group.com.seojigwon.workboard.desk` 폴더에 소켓(`rtc_SSFD`)을 열고 iOS 방송 시트를 띄운다. "방송 시작" 뒤 확장이 보내는 JPEG 를 받아(plist 머리말, iPad 방향대로 돌림) 화면 공유로 올린다(`crates/wb-voice/src/screen/ios.rs`, `broadcast.rs`). 다른 앱으로 가도 이어진다(허들 중 백그라운드 오디오). `scripts/ipad-device`·`scripts/ipad-testflight` 는 확장과 그것이 쓰는 LiveKit 프레임워크를 남기고 앱 그룹으로 서명한다. 2026-12-05 시뮬레이터에서 가짜 확장으로 받는 쪽 확인(시뮬레이터에는 방송 시트가 없고, 앱 그룹 경로가 길어 소켓을 못 만든다. 실기기 경로는 짧다). 서명과 실제 방송은 실기기에서 확인할 것.
- [x] 허들 중 다른 앱으로 가도 통화와 서버 연결이 이어진다(`UIBackgroundModes` audio, 허들 중에는 `wb_net::set_away` 를 하지 않는다). 실기기 확인 전.
- [x] "다운로드 폴더에 저장"·CSV 내보내기는 앱의 Documents 에 저장하고, 파일 앱의 "나의 iPad > Workboard Desk" 에 보인다(`os::downloads_dir`, `UIFileSharingEnabled`). 버튼과 알림도 "파일 앱에 저장".
- [x] 링크 미리 보기: iPad 에는 curl 이 없어 iOS 의 URLSession 으로 페이지를 읽는다(`os::http_get`). 2026-12-05 시뮬레이터에서 rust-lang.org 의 제목·설명 확인.
- [x] 앱이 앞에 있을 때 새 소식 소리: 시스템 메시지 소리(AudioServices 1007).

iPhone 앱(SwiftUI)을 iPad 에서 쓸 때와 Mac 과의 차이는 `docs/ios-design.md` "아직 안 된 것".
