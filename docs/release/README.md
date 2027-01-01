# Workboard 배포 절차

새 버전을 만들어 팀원들의 앱에 자동 업데이트로 내보내는 방법이다.

## 구조

- 앱 업데이트는 Sparkle(macOS 자동 업데이트 프레임워크)이 맡는다. 앱 번들 안 `Contents/Frameworks/Sparkle.framework` 에 들어 있다.
- 업데이트 파일은 팀 서버(Mac mini 의 `workboard-server`)가 내준다. 서버 폴더의 `updates/` 에 있는 파일이 `http://<서버>:8787/updates/<파일>` 로 나간다.
  - `appcast.xml`: 버전 목록. 앱이 이걸 읽고 새 버전이 있는지 판단한다.
  - `Workboard-<버전>-arm64.zip`: 공증된 앱. 자동 업데이트가 받는다.
  - `Workboard-<버전>-arm64.dmg`: 같은 앱을 담은 공증된 디스크 이미지. 처음 설치 링크 `/download/mac` 이 이걸 준다(없으면 zip). zip 은 받는 사람이 반디집 같은 다른 압축 프로그램으로 풀면 앱 안 Sparkle.framework 의 링크 파일이 복사본으로 바뀌어 서명이 깨지고 "개발자를 확인할 수 없기 때문에 열 수 없습니다" 가 뜬다. 사람에게 앱을 직접 보낼 때도 DMG 를 보낸다.
- 앱은 로그인한 서버 주소로 업데이트를 확인한다. 하루 한 번 스스로 확인하고, 설치 전에 사용자에게 묻는다. 프로필 메뉴 > Check for updates 로 바로 확인할 수도 있다. 서버에 한 번도 붙지 않은 앱은 업데이트를 확인하지 않는다.
- Sparkle 은 `CFBundleVersion`(빌드 번호 = 커밋 수)으로 새 버전인지 판단한다. 커밋 없이 다시 빌드한 것은 새 버전으로 보이지 않는다.

## 필요한 것 (배포하는 맥)

- Developer ID 인증서: `Developer ID Application: jikwon seo (K6599UJ4KM)`
- 공증 계정 정보: 키체인 프로필 `symboard-notary` (`xcrun notarytool store-credentials` 로 저장)
- Sparkle 서명 키: 키체인 계정 `workboard`. 공개키는 `scripts/bundle.sh` 의 Info.plist `SUPublicEDKey` 에 들어 있다.

Sparkle 은 `scripts/fetch-sparkle.sh` 가 `vendor/Sparkle` 에 받는다(버전·체크섬 고정, git 에는 넣지 않음). `bundle.sh` 와 `publish-update.sh` 가 알아서 부른다.

### 다른 맥에서 배포하기

배포하던 맥의 키를 새 맥으로 옮긴다. `scripts/release-setup check` 가 무엇이 있고 없는지 보여 준다.

1. 배포하던 맥의 터미널에서 최신 main 을 받고 `scripts/release-setup export ~/Desktop/workboard-release.dmg`. 암호를 정하고, 키체인이 키마다 물으면 허용한다. 서명 인증서와 키(로그인 키체인의 서명 키 모두), Sparkle 키, TestFlight 키가 암호 건 파일 하나에 들어간다.
2. AirDrop 으로 새 맥에 옮긴다. 메일, 채팅, 클라우드에는 올리지 않는다.
3. 새 맥의 터미널에서 `scripts/release-setup import ~/Downloads/workboard-release.dmg`. Apple 중간 인증서(G3, Apple 에서 받는다), 공증 프로필(TestFlight 키로 만든다), `~/.ssh/config` 의 `Host macmini` 도 여기서 생긴다. 이미 있는 것은 바꾸지 않고, Sparkle 키가 앱에 든 공개키와 다르면 멈춘다.
4. `scripts/release-setup history` 로 지난 업데이트 파일을 팀 서버에서 받아 `build/updates/` 를 되살린다(파일마다 Sparkle 서명을 확인한다). 서버의 appcast 에 있는 최근 세 버전이다.
5. Xcode > Settings > Accounts 에서 Apple 계정(팀 K6599UJ4KM)에 로그인한다. `ssh macmini true` 로 Cloudflare Access 로그인을 한 번 하고, `Permission denied` 가 나오면 `ssh-copy-id -i ~/.ssh/id_ed25519.pub macmini` 로 이 맥의 공개키를 Mac mini 에 올린다(Mac mini 로그인 암호를 묻는다. 키가 없으면 먼저 `ssh-keygen -t ed25519`).
6. `scripts/release-setup check` 가 "배포할 수 있다" 고 하면 양쪽 맥에서 그 파일을 지운다. 충돌 보고서를 읽으려면 배포하던 맥의 `build/symbols/` 도 옮긴다.

처음 서명할 때 키체인이 물으면 "항상 허용"을 누른다.

## 배포 순서

1. `Cargo.toml` 의 `version` 을 올리고 커밋한다.
2. 앱을 빌드·서명·공증한다.

       NOTARIZE=1 scripts/bundle.sh

   `build/Workboard-<버전>-arm64.zip` 과 `build/Workboard-<버전>-arm64.dmg`(`scripts/make-dmg.sh`)가 생긴다. 공증을 두 번(zip 안 앱, DMG) 받아 몇 분 걸린다.
   앱 안의 실행 파일은 심볼을 뺀 것이다(51MB -> 39MB). 심볼 있는 원본은 `build/symbols/Workboard-<버전>-<빌드>` 에 남는다. 충돌 보고서의 주소는 `atos -o build/symbols/Workboard-<버전>-<빌드> -l <load address> <주소>` 로 읽는다. 지우지 않는다.
3. 업데이트로 올린다.

       UPDATES_DEST='seojigwon@macmini:Library/Application Support/WorkboardServer/updates' scripts/publish-update.sh

   - Mac mini 접속은 SSH 호스트 `macmini`, 계정 `seojigwon` 이다(`ssh seojigwon@macmini` 가 되어야 한다). `macmini` 는 `~/.ssh/config` 에서 Cloudflare Tunnel 로 간다(`deploy/README.md` "SSH"). 경로는 그 계정의 홈 기준이다.

   - zip 을 `build/updates/` 에 모으고, Sparkle 키로 서명해 `appcast.xml` 을 다시 만든 뒤, 그 폴더를 서버의 `updates/` 로 복사한다(rsync over ssh).
   - 같은 버전 DMG 가 zip 옆에 있으면 서버 `updates/` 로 따로 복사한다. `build/updates/` 에는 넣지 않는다(`generate_appcast` 가 DMG 도 업데이트로 올린다).
   - Mac mini 에서 직접 돌릴 때는 `UPDATES_DEST="$HOME/Library/Application Support/WorkboardServer/updates"`.
   - 릴리즈 노트를 보이고 싶으면 돌리기 전에 `build/updates/Workboard-<버전>-arm64.html` 을 둔다. 업데이트 창에 나온다.
   - 공증 안 된 zip 은 거절한다. 시험할 때만 `ALLOW_UNNOTARIZED=1`.
4. 확인한다.

       curl https://wb.wlrnjs.xyz/updates/appcast.xml

   서버는 다시 띄울 필요 없다. `curl -sI https://wb.wlrnjs.xyz/download/mac` 의 `location` 이 새 `.dmg` 여야 한다. GitHub Releases 에도 올리려면 같은 zip 과 DMG 를 올린다.

## Windows 판

Windows 판은 이 맥에서 빌드하지 못한다. GitHub Actions "Windows" 실행(`.github/workflows/windows.yml`)이 직접 돌리거나(`gh workflow run windows.yml --ref main`) `windows-*` 브랜치에 push 할 때 빌드해 `Workboard-<버전>-windows-x64.zip`(안에 `workboard.exe`)을 artifact `Workboard-windows-zip` 으로 남긴다. 버전은 `Cargo.toml` 에서 읽는다.

- 앱 업데이트는 Sparkle 대신 앱이 직접 한다(`src/updater.rs` 의 `own`). 서버의 `updates/appcast-windows.xml` 을 몇 시간마다 읽어 새 버전이 있으면 프로필의 빨간 점을 켜고, Check for updates 에서 "설치하고 다시 시작"을 누르면 zip 을 받아 크기·sha256 과 서명을 확인한 뒤 실행 중인 `workboard.exe` 를 `workboard.old.exe` 로 비켜 두고 새 것을 넣고 다시 연다. 버전 비교는 `Cargo.toml` 의 버전 번호로 하므로, 버전을 올려야 새 버전으로 보인다.
- Mac 의 `appcast.xml`, `build/updates/` 와는 따로 둔다. Sparkle 은 Windows 항목을 읽지 않는다.
- 올리는 순서(Mac 판 배포 뒤, 같은 버전 커밋에서):
  1. 버전 올린 커밋을 main 에 push 한 뒤 Windows 실행을 직접 시작하고(`gh workflow run windows.yml --ref main`), 성공할 때까지 기다린다(약 20분, `gh run list --workflow windows.yml`). main push 로는 저절로 돌지 않는다. 그 사이 main 에 다른 커밋이 올라가면 실행이 다른 커밋에서 돌 수 있으니, 끝난 뒤 실행 번호를 인자로 준다.
  2. 올린다.

         UPDATES_DEST='seojigwon@macmini:Library/Application Support/WorkboardServer/updates' scripts/publish-windows.sh

     artifact 를 받아 `build/updates-windows/` 에 zip 과 `appcast-windows.xml` 을 두고, zip 먼저 그다음 xml 을 서버로 복사한다. 실행 번호를 인자로 주면 그 실행에서 받는다.
     zip 에는 Mac 판과 같은 Sparkle 키(키체인, 계정 `workboard`)로 EdDSA 서명을 붙여 `appcast-windows.xml` 의 `edSignature` 에 넣는다. 앱은 서명이 그 키와 맞지 않거나 없는 zip 을 설치하지 않는다(서버에 접근한 누군가가 zip 과 sha256 을 바꿔도 막힌다). 그래서 Sparkle 키가 있는 맥에서 올린다.
     서명은 zip 만 덮고 appcast 의 버전 줄은 덮지 않는다. 그래서 각 빌드의 `workboard.exe` 안에 `workboard-version:<버전>` 줄이 들어 있고(`src/updater.rs` 의 `VERSION_MARK`), 앱은 그 줄이 appcast 의 버전과 다르거나 zip 이름이 `Workboard-<버전>-windows-x64.zip` 이 아니면 설치하지 않는다(옛 서명 zip 을 새 버전이라고 속이는 것을 막는다). 스크립트도 올리기 전에 그 줄을 확인하고, 없으면 멈춘다. 받는 중 appcast 의 크기를 넘으면 앱이 거기서 멈춘다.
  3. 확인: `curl https://wb.wlrnjs.xyz/updates/appcast-windows.xml`
- 코드 서명이 없어 처음 받아 실행할 때 SmartScreen 경고("Windows의 PC 보호")가 뜬다. "추가 정보 > 실행"으로 연다. 앱 안 업데이트로 바뀐 exe 에는 뜨지 않는다.

## 지켜야 할 것

- **Sparkle 키를 백업한다.** 이 키를 잃으면 이미 설치된 앱들이 앞으로의 업데이트를 전부 거절한다. 내보내기:

      vendor/Sparkle/bin/generate_keys --account workboard -x <파일>

  다른 맥에서 배포하려면 그 맥에서 `generate_keys --account workboard -f <파일>` 로 가져온다.
- **`build/updates/` 를 지우지 않는다.** 예전 zip 이 있어야 `generate_appcast` 가 차분(delta) 업데이트를 만들고 appcast 에 이전 버전 기록이 남는다.
- **서버 코드를 바꿨으면 Mac mini 에서 `deploy/install-launchd.sh` 를 다시 돌린다.** `/updates` 경로가 없는 옛 서버는 업데이트를 못 내준다.

## 처음 한 번

0.1.1 까지의 앱에는 업데이트 기능이 없다. 업데이트 기능이 들어간 첫 버전(0.1.2)은 팀원이 직접 받아 설치해야 하고, 그 다음부터는 자동이다.

## 로컬에서 시험하기

실제 서버와 팀 데이터를 건드리지 않고 업데이트 흐름을 확인하는 방법:

1. 옛 버전으로 빌드해 시험용 폴더에 푼다: `WB_VERSION=9.0.1 WB_BUILD=9001 ZIP=1 scripts/bundle.sh`
2. 시험 서버를 띄운다: `target/release/workboard-server --bind 127.0.0.1 --port 18999 --home <임시 폴더>` (18787 은 iOS 시뮬레이터 시험에서 쓴다)
3. 새 버전을 만들어 올린다: `WB_VERSION=9.0.2 WB_BUILD=9002 ZIP=1 scripts/bundle.sh` 후 `WB_VERSION=9.0.2 ALLOW_UNNOTARIZED=1 UPDATES_DIR=<임시 폴더>/updates scripts/publish-update.sh`
4. 옛 앱을 `WORKBOARD_HOME=<임시 앱 폴더>` 로 띄워 시험 서버에 연결하고 Check for updates 를 누른다.
5. 끝나면 `defaults delete local.workboard.app` 과 `~/Library/Caches/local.workboard.app*` 를 지우고, `scripts/bundle.sh` 로 원래 버전을 다시 빌드한다.
