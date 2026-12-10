#!/bin/bash
# release 빌드 후 build/Workboard.app 번들을 만든다.
# NOTARIZE=1 이면 Apple 공증까지 하고 배포용 build/Workboard-<버전>-arm64.zip(자동 업데이트용)과
# build/Workboard-<버전>-arm64.dmg(처음 설치용, scripts/make-dmg.sh)를 만든다.
# ZIP=1 이면 공증 없이 zip 만 만든다(업데이트 시험용).
# 자동 업데이트(Sparkle) 프레임워크를 Contents/Frameworks 에 넣는다. 업데이트를 올리는 건 scripts/publish-update.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

# 버전은 Cargo.toml 한 곳에만 둔다. 빌드 번호는 커밋 수(늘기만 한다).
# Sparkle 은 빌드 번호(CFBundleVersion)로 새 버전인지 판단한다.
# 시험할 때만 WB_VERSION / WB_BUILD 로 덮어쓴다.
VERSION="${WB_VERSION:-$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)".*/\1/p' Cargo.toml | head -1)}"
if [ -z "$VERSION" ]; then echo "Cargo.toml 에서 버전을 읽지 못했다" >&2; exit 1; fi
BUILD="${WB_BUILD:-$(git rev-list --count HEAD 2>/dev/null || echo 1)}"
# 앱과 알림 확장이 같이 쓰는 폴더(팀원 사진). Resources/*.entitlements 의 그룹과 같아야 한다.
GROUP=K6599UJ4KM.local.workboard.app

scripts/fetch-sparkle.sh
cargo build --release

APP=build/Workboard.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/workboard "$APP/Contents/MacOS/Workboard"
# 배포본은 심볼을 뺀다(51MB -> 39MB, 업데이트 zip 도 2MB 쯤 작아진다). 앱은 심볼을 쓰지 않는다
# (패닉 기록은 메시지만 남긴다). 충돌 보고서를 읽을 때 쓰도록 심볼 있는 원본을
# build/symbols/ 에 버전·빌드 번호로 남긴다. UUID 가 같아 atos -o <그 파일> 로 주소를 읽는다.
mkdir -p build/symbols
cp target/release/workboard "build/symbols/Workboard-$VERSION-$BUILD"
strip "$APP/Contents/MacOS/Workboard"
if [ -f Resources/AppIcon.icns ]; then cp Resources/AppIcon.icns "$APP/Contents/Resources/"; fi

# Sparkle: 앱이 실행 중에 불러 쓴다(src/updater.rs). 샌드박스 앱이 아니라 XPC 서비스는 필요 없어 뺀다.
FW="$APP/Contents/Frameworks/Sparkle.framework"
mkdir -p "$APP/Contents/Frameworks"
ditto vendor/Sparkle/Sparkle.framework "$FW"
rm -rf "$FW/Versions/B/XPCServices" "$FW/XPCServices"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Workboard</string>
  <key>CFBundleDisplayName</key><string>Workboard</string>
  <key>CFBundleIdentifier</key><string>local.workboard.app</string>
  <key>CFBundleExecutable</key><string>Workboard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <!-- 앱 안의 언어는 설정 > 언어에서 고른다. 여기 목록은 macOS 권한 창과 Sparkle 업데이트 창의 언어를 정한다. -->
  <key>CFBundleLocalizations</key><array><string>en</string><string>ko</string></array>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- OpenGL 창(glow)이 내장 그래픽으로 그린다. 그래픽 카드가 둘인 Intel Mac 에서 외장 그래픽을 깨우지 않는다. -->
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <!-- 초대 링크(workboard://join?server=...&code=...)를 이 앱이 연다. src/links.rs 가 받는다. -->
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>local.workboard.app.join</string>
      <key>CFBundleURLSchemes</key><array><string>workboard</string></array>
    </dict>
  </array>
  <key>NSMicrophoneUsageDescription</key><string>Workboard uses the microphone for huddles and Talk to Text.</string>
  <key>NSCameraUsageDescription</key><string>Workboard uses the camera for huddles and clips.</string>
  <!-- Sparkle: 업데이트는 팀 서버(GET /updates/appcast.xml)에서 받는다. 하루 한 번 스스로 확인한다. -->
  <key>SUPublicEDKey</key><string>DL5Ve/iIbEju0K4LeI9lffHyXPGWwExhA7/X0GZ8Y28=</string>
  <key>SUEnableAutomaticChecks</key><true/>
  <key>SUVerifyUpdateBeforeExtraction</key><true/>
  <!-- 팀 서버는 Cloudflare Tunnel 의 https 라 예외가 필요 없다. 다만 https 없이 붙는 서버(로컬 시험, IP 주소)에서도
       업데이트 확인이 되도록 http 를 전부 허용해 둔다. ATS 예외 도메인은 IP 주소를 받지 않는다(-1022). 업데이트 파일은 EdDSA 서명으로 확인한다.
       NSAllowsLocalNetworking 을 같이 두면 NSAllowsArbitraryLoads 가 무시되므로 넣지 않는다. -->
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsArbitraryLoads</key><true/>
  </dict>
  <!-- 메시지 알림을 보낸 사람의 사진과 "#채널" 로 띄운다(슬랙처럼, src/notifier.rs Sender).
       팀원 사진은 알림 확장과 같이 쓰는 앱 그룹 폴더에 복사해 둔다(src/os.rs shared_folder). -->
  <key>NSUserActivityTypes</key><array><string>INSendMessageIntent</string></array>
  <key>WBAppGroup</key><string>$GROUP</string>
</dict>
</plist>
PLIST

# 알림 확장: 앱이 꺼져 있을 때 서버 푸시(server/src/push.rs)를 보낸 사람 사진과 "#채널" 로 바꾼다.
# iPhone 앱의 확장(ios/WorkboardNotifications)과 같은 Swift 코드를 WorkboardKit 없이 컴파일한다.
# macOS 12 부터 쓰는 API 라 그 아래 macOS 에서는 확장이 없는 것처럼 예전 모양으로 뜬다.
NSE="$APP/Contents/PlugIns/WorkboardNotifications.appex"
mkdir -p "$NSE/Contents/MacOS"
xcrun swiftc -O -parse-as-library -module-name WorkboardNotifications \
  -target "$(uname -m)-apple-macos12" \
  -Xlinker -e -Xlinker _NSExtensionMain -framework UserNotifications -framework Intents \
  ios/WorkboardNotifications/NotificationService.swift \
  ios/WorkboardShared/MessageNotification.swift \
  ios/WorkboardShared/AppGroup.swift \
  ios/WorkboardKit/Sources/WorkboardKit/MessageSender.swift \
  -o "$NSE/Contents/MacOS/WorkboardNotifications"
cat > "$NSE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>WorkboardNotifications</string>
  <key>CFBundleDisplayName</key><string>Workboard</string>
  <key>CFBundleIdentifier</key><string>local.workboard.app.notifications</string>
  <key>CFBundleExecutable</key><string>WorkboardNotifications</string>
  <key>CFBundlePackageType</key><string>XPC!</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionPointIdentifier</key><string>com.apple.usernotifications.service</string>
    <key>NSExtensionPrincipalClass</key><string>WorkboardNotifications.NotificationService</string>
  </dict>
  <key>NSUserActivityTypes</key><array><string>INSendMessageIntent</string></array>
  <key>WBAppGroup</key><string>$GROUP</string>
</dict>
</plist>
PLIST

# 공유 확장: Safari·Finder 등의 "공유 > Workboard". 공유한 링크·글·파일 복사본을 앱 그룹 폴더의
# ShareInbox 에 두고 workboard://share?id=... 로 앱을 연다. 보낼 곳은 앱이 묻는다(src/app/share_in.rs).
SHX="$APP/Contents/PlugIns/WorkboardShare.appex"
mkdir -p "$SHX/Contents/MacOS" "$SHX/Contents/Resources"
xcrun swiftc -O -parse-as-library -module-name WorkboardShare \
  -target "$(uname -m)-apple-macos12" \
  -Xlinker -e -Xlinker _NSExtensionMain -framework AppKit -framework UniformTypeIdentifiers \
  mac/WorkboardShare/ShareViewController.swift \
  ios/WorkboardShared/AppGroup.swift \
  -o "$SHX/Contents/MacOS/WorkboardShare"
if [ -f Resources/AppIcon.icns ]; then cp Resources/AppIcon.icns "$SHX/Contents/Resources/"; fi
cat > "$SHX/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>WorkboardShare</string>
  <key>CFBundleDisplayName</key><string>Workboard</string>
  <key>CFBundleIdentifier</key><string>local.workboard.app.share</string>
  <key>CFBundleExecutable</key><string>WorkboardShare</string>
  <key>CFBundlePackageType</key><string>XPC!</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionPointIdentifier</key><string>com.apple.share-services</string>
    <key>NSExtensionPrincipalClass</key><string>WorkboardShare.ShareViewController</string>
    <key>NSExtensionAttributes</key>
    <dict>
      <key>NSExtensionActivationRule</key>
      <dict>
        <key>NSExtensionActivationSupportsWebURLWithMaxCount</key><integer>1</integer>
        <key>NSExtensionActivationSupportsFileWithMaxCount</key><integer>10</integer>
        <key>NSExtensionActivationSupportsImageWithMaxCount</key><integer>10</integer>
        <key>NSExtensionActivationSupportsMovieWithMaxCount</key><integer>10</integer>
        <key>NSExtensionActivationSupportsText</key><true/>
      </dict>
    </dict>
  </dict>
  <key>WBAppGroup</key><string>$GROUP</string>
</dict>
</plist>
PLIST

# 위젯 확장: 데스크톱·알림 센터의 오늘·이번 주·안 읽음 위젯과 단축어 동작(작업 추가·오늘 보기·허들 들어가기).
# iPhone 위젯(ios/WorkboardWidgets)과 같은 Swift 코드를 WorkboardKit 없이 컴파일한다(요약 파일
# WidgetSnapshot.swift 와 날짜 DayFormat.swift 만). 앱이 요약(widget.json)을 앱 그룹 폴더에 쓰고
# (src/app/widget_feed.rs) 아래 라이브러리로 다시 그리게 한다. 단축어 동작(MacShortcuts.swift)은
# Rust 앱에 둘 수 없어 이 확장에 두고, workboard:// 링크로 앱에 일을 넘긴다.
# 데스크톱 위젯은 macOS 14 부터라 그 아래 macOS 에서는 확장이 없는 것처럼 지나간다.
WX="$APP/Contents/PlugIns/WorkboardWidgets.appex"
WX_SRC=(
  ios/WorkboardWidgets/WorkboardWidgets.swift
  ios/WorkboardWidgets/TodayWidget.swift
  ios/WorkboardWidgets/WeekWidget.swift
  ios/WorkboardWidgets/UnreadWidget.swift
  ios/WorkboardWidgets/MacShortcuts.swift
  ios/WorkboardShared/AppGroup.swift
  ios/WorkboardKit/Sources/WorkboardKit/WidgetSnapshot.swift
  ios/WorkboardKit/Sources/WorkboardKit/DayFormat.swift
)
WX_TMP="build/widgets-tmp"
rm -rf "$WX_TMP"
mkdir -p "$WX/Contents/MacOS" "$WX/Contents/Resources/en.lproj" "$WX_TMP"
# 단축어가 읽는 Metadata.appintents 는 Xcode 처럼 만든다: 컴파일러가 App Intents 형식들의 값을 적어 내고
# (swiftconstvalues) appintentsmetadataprocessor 가 그걸 읽어 확장의 Resources 에 쓴다.
# 찾을 프로토콜 목록은 Xcode 가 넘기는 것과 같다.
echo '["AnyResolverProviding","AppEntity","AppEnum","AppExtension","AppIntent","AppIntentsPackage","AppShortcutProviding","AppShortcutsProvider","AppUnionValue","AppUnionValueCasesProviding","DynamicMigration_v1","DynamicOptionsProvider","EntityQuery","ExtensionPointDefining","IntentValueQuery","Resolver","StaticMigration_v1","TransientEntity","_AssistantIntentsProvider","_GenerativeFunctionExtractable","_IntentValueRepresentable"]' > "$WX_TMP/protocols.json"
xcrun swiftc -O -wmo -parse-as-library -swift-version 5 -module-name WorkboardWidgets \
  -target "$(uname -m)-apple-macos14" -application-extension \
  -emit-const-values-path "$WX_TMP/WorkboardWidgets.swiftconstvalues" \
  -Xfrontend -const-gather-protocols-file -Xfrontend "$WX_TMP/protocols.json" \
  "${WX_SRC[@]}" \
  -o "$WX/Contents/MacOS/WorkboardWidgets"
printf '%s\n' "${WX_SRC[@]}" > "$WX_TMP/sources.txt"
echo "$WX_TMP/WorkboardWidgets.swiftconstvalues" > "$WX_TMP/constvalues.txt"
xcrun appintentsmetadataprocessor --output "$WX/Contents/Resources" \
  --toolchain-dir "$(dirname "$(dirname "$(dirname "$(xcrun --find swiftc)")")")" \
  --module-name WorkboardWidgets --sdk-root "$(xcrun --sdk macosx --show-sdk-path)" \
  --xcode-version "$(xcodebuild -version | awk '/Build version/ {print $3}')" \
  --platform-family macOS --deployment-target 14.0 --target-triple "$(uname -m)-apple-macos14.0" \
  --source-file-list "$WX_TMP/sources.txt" --swift-const-vals-list "$WX_TMP/constvalues.txt" 2>&1 \
  | grep -v "Starting App Intents\|Writing Metadata\|Metadata root" || true
if [ ! -f "$WX/Contents/Resources/Metadata.appintents/extract.actionsdata" ]; then
  echo "단축어 메타데이터(Metadata.appintents)를 만들지 못했다" >&2; exit 1
fi
rm -rf "$WX_TMP"
# 단축어 문구(Siri 가 알아듣는 말)는 iPhone 앱 것을 같이 쓴다
xcrun xcstringstool compile ios/Workboard/AppShortcuts.xcstrings --output-directory "$WX/Contents/Resources"
# 위젯·단축어 문구의 한국어(영어는 코드에 있는 그대로)
xcrun xcstringstool compile ios/WorkboardWidgets/Localizable.xcstrings --output-directory "$WX/Contents/Resources"
cat > "$WX/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>WorkboardWidgets</string>
  <key>CFBundleDisplayName</key><string>Workboard</string>
  <key>CFBundleIdentifier</key><string>local.workboard.app.widgets</string>
  <key>CFBundleExecutable</key><string>WorkboardWidgets</string>
  <key>CFBundlePackageType</key><string>XPC!</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>ko</string></array>
  <key>CFBundleSupportedPlatforms</key><array><string>MacOSX</string></array>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string>
  </dict>
  <key>WBAppGroup</key><string>$GROUP</string>
</dict>
</plist>
PLIST
# 앱이 새 요약을 쓴 뒤 WidgetKit 에 다시 그리라고 하는 함수(WidgetCenter 는 Swift 에서만 부를 수 있다).
# 앱이 처음 필요할 때 이 라이브러리를 열어 부른다(src/app/widget_feed.rs reload_widgets).
WLIB="$APP/Contents/Frameworks/libWorkboardWidgetCenter.dylib"
xcrun swiftc -O -parse-as-library -emit-library -module-name WorkboardWidgetCenter \
  -target "$(uname -m)-apple-macos11" \
  -Xlinker -install_name -Xlinker @rpath/libWorkboardWidgetCenter.dylib \
  mac/WidgetReload.swift -o "$WLIB"

# 권한 창(마이크·카메라)의 한국어 문구. 영어는 위 Info.plist 의 기본값을 쓴다.
mkdir -p "$APP/Contents/Resources/en.lproj" "$APP/Contents/Resources/ko.lproj"
cat > "$APP/Contents/Resources/ko.lproj/InfoPlist.strings" <<'STRINGS'
"NSMicrophoneUsageDescription" = "Workboard는 허들과 음성 입력에 마이크를 사용합니다.";
"NSCameraUsageDescription" = "Workboard는 허들과 클립 녹화에 카메라를 사용합니다.";
STRINGS

# 서명: Developer ID 인증서가 키체인에 있으면 그걸로, 없으면 임시(ad-hoc) 서명.
ID="${SIGN_IDENTITY:-Developer ID Application: jikwon seo (K6599UJ4KM)}"
# 안쪽부터 서명한다: Sparkle 의 실행 파일들 -> 프레임워크 -> 앱.
SPARKLE_PARTS=("$FW/Versions/B/Autoupdate" "$FW/Versions/B/Updater.app" "$FW")
if security find-identity -v -p codesigning | grep -qF "$ID"; then
  for part in "${SPARKLE_PARTS[@]}"; do
    codesign --force --options runtime --timestamp --sign "$ID" "$part"
  done
  # 알림 확장: 샌드박스(앱 확장은 필수)와 앱 그룹만. 팀 ID 로 시작하는 그룹이라 프로필이 필요 없다.
  codesign --force --options runtime --timestamp --entitlements Resources/WorkboardNotifications.entitlements --sign "$ID" "$NSE"
  # 공유 확장: 샌드박스, 공유받은 파일 읽기, 앱 그룹만. 알림 확장처럼 프로필이 필요 없다.
  codesign --force --options runtime --timestamp --entitlements Resources/WorkboardShare.entitlements --sign "$ID" "$SHX"
  # 위젯 확장: 샌드박스(위젯은 필수)와 앱 그룹만. 다시 그리기 라이브러리는 앱과 같은 인증서로.
  codesign --force --options runtime --timestamp --entitlements Resources/WorkboardWidgets.entitlements --sign "$ID" "$WX"
  codesign --force --options runtime --timestamp --sign "$ID" "$WLIB"
  # 푸시 권한을 허락하는 Developer ID 프로필(Apple 개발자 계정의 "Workboard Mac Developer ID", 2031-08 만료).
  # 이 인증서(K6599UJ4KM)로 서명할 때만 맞는다. 다른 SIGN_IDENTITY 로는 앱이 실행되지 않는다.
  cp Resources/Workboard.provisionprofile "$APP/Contents/embedded.provisionprofile"
  # 마이크·카메라·푸시 권한(entitlements)을 붙여 서명한다
  codesign --force --options runtime --timestamp --entitlements Resources/Workboard.entitlements --sign "$ID" "$APP"
  codesign --verify --strict --deep "$APP"
  SIGNED_WITH_ID=1
else
  for part in "${SPARKLE_PARTS[@]}"; do
    codesign --force --sign - "$part" >/dev/null 2>&1 || true
  done
  codesign --force --sign - --entitlements Resources/WorkboardNotifications.entitlements "$NSE" >/dev/null 2>&1 || true
  codesign --force --sign - --entitlements Resources/WorkboardShare.entitlements "$SHX" >/dev/null 2>&1 || true
  codesign --force --sign - --entitlements Resources/WorkboardWidgets.entitlements "$WX" >/dev/null 2>&1 || true
  codesign --force --sign - "$WLIB" >/dev/null 2>&1 || true
  codesign --force --sign - "$APP" >/dev/null 2>&1 || true
  SIGNED_WITH_ID=0
fi
echo "built $APP ($VERSION, build $BUILD)"

# 공증: NOTARIZE=1 일 때만 (몇 분 걸림). 다른 맥에서 경고 없이 열리게 하려면 필요하다.
# 계정 정보는 키체인 프로필로 저장해 둔 것을 쓴다(`xcrun notarytool store-credentials`).
if [ "${NOTARIZE:-0}" = 1 ]; then
  if [ "$SIGNED_WITH_ID" != 1 ]; then echo "Developer ID 서명이 없어 공증할 수 없다" >&2; exit 1; fi
  ZIP="build/Workboard-$VERSION-$(uname -m).zip"
  rm -f "$ZIP"
  ditto -c -k --keepParent "$APP" "$ZIP"
  xcrun notarytool submit "$ZIP" --keychain-profile "${NOTARY_PROFILE:-symboard-notary}" --wait
  xcrun stapler staple "$APP"
  # 배포용 zip 은 공증 결과를 붙인 뒤 다시 만든다.
  rm -f "$ZIP"
  ditto -c -k --keepParent "$APP" "$ZIP"
  spctl -a -vv "$APP"
  echo "notarized $ZIP"
  # 처음 설치용 DMG. 공증을 한 번 더 받는다(몇 분).
  scripts/make-dmg.sh "$APP" "build/Workboard-$VERSION-$(uname -m).dmg"
fi
if [ "${ZIP:-0}" = 1 ] && [ "${NOTARIZE:-0}" != 1 ]; then
  ZIPFILE="build/Workboard-$VERSION-$(uname -m).zip"
  rm -f "$ZIPFILE"
  ditto -c -k --keepParent "$APP" "$ZIPFILE"
  echo "zipped $ZIPFILE (not notarized)"
fi
