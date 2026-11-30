#!/bin/bash
# 공증된 Workboard.app 으로 처음 설치용 DMG 를 만들고, 서명·공증·확인서 붙이기까지 한다.
#
#   scripts/make-dmg.sh build/Workboard.app build/Workboard-<버전>-arm64.dmg
#
# zip 은 받는 쪽 압축 프로그램(반디집 등)이 앱 안 Sparkle.framework 의 링크 파일을
# 실제 파일로 풀어 서명이 깨지고, Gatekeeper 가 "개발자를 확인할 수 없음" 으로 막는다.
# DMG 는 macOS 가 직접 열어 앱이 그대로 나온다. 자동 업데이트(Sparkle)는 계속 zip 을 쓴다.
# bundle.sh 가 NOTARIZE=1 일 때 부른다.
set -euo pipefail
cd "$(dirname "$0")/.."

APP="${1:?앱 경로를 준다 (build/Workboard.app)}"
DMG="${2:?만들 DMG 경로를 준다}"
ID="${SIGN_IDENTITY:-Developer ID Application: jikwon seo (K6599UJ4KM)}"

xcrun stapler validate "$APP" >/dev/null || { echo "$APP 은 공증되지 않았다. 먼저 NOTARIZE=1 scripts/bundle.sh" >&2; exit 1; }

# 창에는 앱과 Applications 바로가기만 둔다(끌어다 놓아 설치)
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Workboard.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -quiet -volname Workboard -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"

codesign --force --timestamp --sign "$ID" "$DMG"
xcrun notarytool submit "$DMG" --keychain-profile "${NOTARY_PROFILE:-symboard-notary}" --wait
# 공증이 거절됐으면 여기서 실패한다
xcrun stapler staple "$DMG"
spctl -a -t open --context context:primary-signature -vv "$DMG"
echo "notarized $DMG"
