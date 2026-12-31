# Mac mini 에서 할 일

팀 서버 Mac mini(`seojigwon@macmini`, 공개 주소 `https://wb.wlrnjs.xyz`)에서 사람이 해야 하는 일. 운영 전반은 `deploy/README.md`.

**규칙:** 위에서부터 한다. 하나 끝나면 바로 `[ ]` 를 `[x]` 로 바꾸고 날짜를 붙인 뒤 다음으로 넘어간다. Mac mini 에서 할 일이 새로 생기면 `[ ]` 로 아래에 더한다.

## 할 일

- [ ] **Cloudflare Tunnel 로 옮기기** (순서와 자세한 설명: `docs/cloudflare-tunnel.md` "옮기는 순서"). MacBook 에서 새 버전(0.1.8) 배포가 끝난 뒤에 한다.
  - [ ] **앱 실사용 확인**: 앱 서버 주소를 `https://wb.wlrnjs.xyz`로 바꿔 로그인·동기화되고, 앱 두 대의 허들에서 양쪽 소리가 들리는지 사용자 확인이 필요하다. LiveKit Cloud 서버 설정과 API 인증은 완료했지만 이것만으로 실제 통화 성공을 뜻하지 않는다.
- [ ] **노출된 터널 토큰 교체 확인** (보안 후속): 앞서 채팅에 노출된 토큰을 Cloudflare에서 교체하고 새 토큰으로 설치했는지 사용자에게 확인한다. 토큰 값은 기록하지 않는다.
- [ ] **기존 사람 비밀번호 정하기**: MacBook 에서 로그인 기능이 들어간 새 버전을 배포한 뒤(`docs/macbook/README.md`), 각자 함께 작업하기 > 내 계정 (`accounts-and-mail.md` 3)
- [ ] **팀원 초대**: Workboard 초대에 이메일 → 메일을 설정했다면 코드·HTTPS 링크 발송, 미설정이면 초대 코드와 `https://wb.wlrnjs.xyz`를 직접 전달 (`accounts-and-mail.md` 4).
- [ ] **외장 디스크에 Time Machine 백업 켜기** (다른 일과 상관없이 먼저 해도 된다)
  - 왜: 서버 백업(`backups/`)이 정본과 같은 디스크에 있어서 Mac mini 디스크가 고장 나면 같이 사라진다. 채팅 사진·영상(`files/`)은 서버 백업에 아예 안 들어간다. 2026-11-16 확인 때 `tmutil destinationinfo` 가 "No destinations configured" 였다.
  - 디스크: 데이터 폴더가 지금 약 100MB(대부분 `updates/`)라 작은 외장 SSD·HDD 면 충분하다. Mac mini 에 계속 꽂아 둔다.
  - 시스템 설정 > 일반 > Time Machine > 백업 디스크 추가 → 그 디스크 선택 → **백업 암호화** 켜기(이 Mac mini 는 FileVault 를 켜 두므로 백업도 암호화한다). 디스크를 지워도 된다고 물으면 그 디스크가 비어 있는지 먼저 확인한다.
  - 옵션에서 `~/Library` 가 제외 목록에 없는지 본다(기본값은 포함). 서버 데이터 `~/Library/Application Support/WorkboardServer/` 가 여기 있다.
  - 확인: `tmutil destinationinfo` 에 디스크가 보이고, `tmutil startbackup --block` 뒤 `tmutil latestbackup` 이 오늘 날짜 경로를 찍으면 끝. 그 뒤로는 매시간 저절로 돈다.
- [ ] **AI 켜기** (2026-11-21 추가, 2026-11-29 워크스페이스 키로 바뀜, 서버 코드는 자동 업데이트로 들어간다): 앱의 AI 도구(대화·스레드 요약, 문서·설명 글쓰기, 하위 작업 제안, AI 페이지 질문)는 서버가 Claude 에게 물어서 답한다. 이제 서버 파일(`ai.json`)이 아니라 워크스페이스 오너가 앱의 설정 > AI 에서 키를 넣는다. Mac mini 에서 할 일은 없고, 아래는 확인용이다.
  - [x] (2026-11-29 확인) 데이터 폴더 `~/Library/Application Support/WorkboardServer/` 에 예전 `ai.json` 이 있으면 지운다(더는 읽지 않는다). 없었다.
  - [ ] 앱(새 버전)에서 오너로 설정 > AI 에 console.anthropic.com 키를 넣고(요청마다 그 계정에 요금이 나간다), `~/Library/Logs/workboard-server.log` 에 `AI tools on by member ...` 가 찍히는지 본다. 키는 출력하거나 레포에 두지 않는다.
  - [ ] 왼쪽 AI 를 눌러 "무엇을 도와드릴까요?" 화면과 질문 답이 나오는지, 채널 위 "요약" 이 되는지 확인한다. 서버 로그의 `AI: ...` 줄에서 쓴 토큰을 볼 수 있다.
- [ ] **허들 녹음 회의록 켜기** (2026-11-29 추가, 서버 코드는 자동 업데이트로 들어간다): 허들에서 "녹음"을 누르면 서버가 녹음하고 Mac mini 의 whisper.cpp 로 받아 적은 뒤 AI 가 회의록 문서를 만든다. 위의 AI 켜기가 먼저다.
  - [x] (2026-11-29, MacBook 에서 SSH 로) `~/.local/src/Workboard`(또는 아무 체크아웃)에서 `deploy/install-whisper.sh` 를 돌린다. Homebrew `whisper.cpp` 설치, 모델 약 1.6GB 내려받기, 실행 확인 뒤 데이터 폴더에 `whisper.json` 을 쓴다. 마지막 줄 `meeting notes on: ...` 이 나오면 된다. 서버 재시작은 필요 없다. whisper.cpp 1.9.6, large-v3-turbo, VAD 까지 설치됐다. macOS 음성(Yuna)으로 만든 10초 한국어 문장을 서버와 같은 옵션으로 돌려 글자 그대로 받아 적었다(모델 읽기 포함 약 2초). 녹음 버튼은 아래 AI 키가 들어가야 보인다(2026-11-29 서버 로그는 아직 `AI tools off`).
  - [ ] 앱 두 대로 허들을 열고 녹음 버튼(빨간 점)이 보이는지, 누르면 양쪽 제목 줄에 "녹음 중" 이 뜨는지, 몇 분 이야기한 뒤 "녹음 중지" 를 누르면 몇 분 안에 그 대화에 "회의록: ..." 메시지와 문서(문서 > 회의)가 생기는지 확인한다. 서버 로그 `~/Library/Logs/workboard-server.log` 의 `meeting notes: wrote down ...` 줄에서 받아 적는 데 걸린 시간을 본다.
  - [ ] 한국어 받아쓰기 품질이 쓸 만한지 사용자가 판단한다. 부족하면 알려 주면 모델·설정을 바꾼다.
- [ ] **APNs 키 두고 푸시 켜기 — iPhone 실기기 확인 남음** (번들 ID `com.seojigwon.workboard`, `docs/ios-design.md` "알림")
  - [x] (2026-11-16) Apple Developer의 App ID·Push Notifications capability·APNs 키 준비. Key ID `7NH56246WD`, Team ID `K6599UJ4KM`.
  - [x] (2026-11-16) 전달받은 `.p8`을 서버 데이터 폴더에 설치하고 권한 `600` 적용. 키 내용은 출력하거나 레포에 보관하지 않았다.
  - [x] (2026-11-16) 같은 데이터 폴더의 `apns.json` 설정 및 권한 `600` 적용. 설정 내용은 레포에 보관하지 않는다. 형식은 `server/src/push.rs` 맨 위 참고.
  - [x] (2026-11-16) 서버 재시작 후 `iPhone notifications on (APNs, topic com.seojigwon.workboard)`와 `/health`·`/join` HTTP 200 확인.
  - [ ] iPhone에 새 빌드를 설치하고 알림을 허용한다. 앱을 백그라운드로 보낸 뒤 1~2분 기다리고, 다른 사람이 DM을 보내 배너가 뜨는지 확인한다. 안 뜨면 서버 로그의 `couldn't send a notification ...` 줄을 확인한다. **이 확인 전까지 상위 항목은 미완료로 둔다.**


## 끝난 일

- [x] **GitHub 연동 켜기** (2027-01-01 확인, 2026-12-05 추가, 서버 코드는 자동 업데이트로 들어간다): 채널의 `/github subscribe owner/repo` 로 PR·이슈 알림을 받는다(리뷰는 끝에 `reviews`). 순서와 값은 `docs/github.md` "주인이 할 설정".
  - [x] (2026-12-10) chagok-teams 소유 App `chagok-noti`(Chagok Noti)를 manifest 로 만들어 조직 전체 저장소(All repositories)에 설치했다. 권한은 Pull requests·Issues·Metadata 읽기, 이벤트는 Pull request·Pull request review·Issues. 원래 할 일: GitHub 에서 chagok-teams 소유 GitHub App 을 만들고(Callback `https://wb.wlrnjs.xyz/github/callback`, Webhook `https://wb.wlrnjs.xyz/github/events`, Pull requests·Issues 읽기, Pull request·Pull request review·Issues 이벤트) 조직에 설치한다. 이미 Pull requests 만으로 만들었으면 `docs/github.md` "이미 App 을 만들었다면 더 켤 것" 대로 Issues 권한과 이벤트 두 개를 더하고 조직에서 승인한다.
  - [x] (2026-12-10) `github.json` 을 권한 600 으로 두고 kickstart, 로그에 `GitHub on (app chagok-noti)` 확인. ping 은 설정 전에 와서 실패로 남았지만 그 뒤 `installation.created` 전달이 성공했다. 원래 할 일: 데이터 폴더에 `github.json`(app_slug, client_id, client_secret, webhook_secret)을 권한 600 으로 두고 서버를 kickstart 한다. 로그에 `GitHub on (app ...)` 이 나오는지, App 의 Recent Deliveries 에서 ping 재전송이 200 인지 본다.
  - [x] (2026-12-10 앱 0.1.49 에서 GitHub 연결, 계정 chagok-teams 표시. 2027-01-01 확인) 마디 워크스페이스의 `#99-pr` 에 `chagok-app` 의 PR 생성·머지·닫힘이 올라온다. 같은 날 `#99-pr` 에 `chagok-api` 의 PR 을, `#99-issue` 에 두 저장소의 이슈를 구독했다(이 셋은 구독만 확인, 아직 올라온 글은 없다). 원래 할 일: 새 앱에서 앱 추가 > GitHub > GitHub 연결, 채널에서 `/github subscribe chagok-teams/<저장소>`, PR 을 열어 채널에 올라오는지 본다(앱 새 버전 배포가 먼저다).
- [x] **메일 설정** (2026-11-17): 서버 폴더에 `mail.json`(Gmail SMTP 587, 보내는 주소 `wlrnjs5824@gmail.com`, `public_address` `https://wb.wlrnjs.xyz`, 권한 `-rw-------`)을 만들었다. 앱 비밀번호는 사용자가 직접 넣었다. `workboard-server mail-test` → `Sent to …`, 받는 쪽에서 도착 확인.

- [x] **서버 자동 업데이트 켜기** (2026-11-17 확인, 첫 설치 기준 `7f51328`): `deploy/install-autoupdate.sh` 로 `~/.local/src/Workboard` 업데이트 전용 체크아웃과 LaunchAgent `com.jikwon-labs.workboard-autoupdate`(300초 주기, 마지막 종료 코드 0)가 켜져 있다. 첫 실행 로그 `7f51328 …: installed, /health answers`, 마지막 줄 `330eb84 Bump the app to 0.1.12: server unchanged`(= `origin/main`), 로그에 실패 줄 없음, `curl https://wb.wlrnjs.xyz/health` → `{"ok":true}`. 결과는 `~/Library/Logs/workboard-autoupdate.log`.

- [x] **Tailscale 빼기** (2026-11-17): 서버는 127.0.0.1 전용(아래), 관리자 SSH 는 Cloudflare Access 로 옮겼다. Tailscale 앱 자체는 지우지 않기로 했다(사용자 결정, 2026-11-17). 서버·배포·SSH 는 더 이상 Tailscale 에 기대지 않는다.

- [x] **Tailscale 빼기: 서버를 127.0.0.1 전용으로 다시 설치** (2026-11-17, 설치 기준 `ebf1718`): MacBook 에서 Cloudflare SSH(`ssh macmini`)로 들어가 `~/Documents/workboard` 에서 `git pull` 후 `deploy/install-launchd.sh`(BIND 없이). 설치 전 8787 에 연결된 앱은 0개였다. plist 인자 `--bind 127.0.0.1`, 새 PID, 로그 시작 줄 `listening on ws://127.0.0.1:8787/ws` 와 APNs on, LISTEN 은 127.0.0.1:8787 하나, Tailscale 주소 8787 은 연결 거부. loopback `/health` ok, MacBook 에서 공개 `/health`·`/join`·`/updates/appcast.xml` 200. `deploy/check-after-boot.sh` 의 각 LaunchAgent running, 터널 응답 정상. Tailscale 앱은 아직 지우지 않았다(위 남은 하위 항목).

- [x] **요청한 서버 업데이트 재설치** (2026-11-17, 설치 기준 `b0f121d`): `git pull` 뒤 `deploy/install-launchd.sh`를 실행했다. 최신 스크립트 기본값은 loopback 전용이나, 앱 실사용·Cloudflare SSH 확인 전에는 기존 Tailscale 연결을 유지하도록 `BIND=100.121.190.50,127.0.0.1`을 명시했다. 설치 종료 코드 0, 새 PID, 설치 바이너리와 release 빌드 해시 일치, 새 로그의 두 주소 수신 및 APNs on을 확인했다. 서버 단위 34개·통합 53개 테스트 통과. 공개·loopback·Tailscale health 및 공개 `/join` 모두 200, 종합 점검의 터널 응답 정상이다. 기존 비밀 설정 파일의 수정 시각·크기·권한도 유지됐다. 이는 위 **Tailscale 빼기**의 loopback 전용 전환 완료가 아니며 해당 항목은 열어 둔다. Mac 재부팅·클라이언트 앱 배포·메일 설정은 하지 않았다.

- [x] **Mac mini DNS 경로 재확인·도메인 한정 조치** (2026-11-17): 시스템 해석 경로의 간헐적 실패는 과거 기록에서 확인되지만 정확한 원인은 미확정이다. 추측: 초기 NXDOMAIN 캐시 또는 리졸버 경로의 캐시 상태. 앞서 사용자 승인으로 `/etc/resolver/wlrnjs.xyz`에 Cloudflare DNS 조회만 추가했고 전역 DNS·Tailscale·네임서버는 유지했다. 후속 읽기 전용 A·AAAA 비교 50회 정상, 기본 curl은 00:31:20·00:33:20·00:35:20 KST에 연속 HTTP 200이었다. 점검의 터널 줄도 정상이다. [진단 근거·가설 한계·원복 방법](dns-verification-2026-11-17.md).

- [x] **LiveKit Cloud 서버 설정** (2026-11-17): 사용자 숨김 입력 후 읽기 전용 Cloud API 인증 HTTP 200을 확인하고 제공 스크립트로 적용했다. `livekit.json` 권한 600, 요청한 Cloud 주소 일치, 로컬 LiveKit LaunchAgent·plist 제거를 확인했다. 키와 시크릿은 출력·커밋하지 않았다. 실제 두 사람의 양방향 음성 확인은 위 미완료 항목으로 남긴다.
- [x] **Cloudflare 이전 후 점검 스크립트 실행** (2026-11-17): DNS 조치 후 다시 실행해 종료 코드 0, cloudflared·Workboard running, 터널 URL의 최소 health 및 loopback·Tailscale health 정상을 확인했다. Cloud 전환으로 로컬 LiveKit NOT LOADED/로컬 7880 응답 없음은 예상된 상태다. Cloud API 인증도 별도로 HTTP 200 확인했다. Mac 재부팅은 하지 않았다.

- [x] **Cloudflare 이전: 메일 링크 변경 조건 확인** (2026-11-17): 서버 데이터 폴더에 `mail.json`이 없어 지침대로 주소 변경과 시험 메일을 생략했다. 새 메일 설정은 하지 않았다.

- [x] **Cloudflare 터널 서비스 설치·공개 응답 확인** (2026-11-16): 설치 종료 코드 0, `com.jikwon-labs.cloudflared` running 확인. 토큰과 LaunchAgent 설정은 사용자 승인에 따라 권한 600으로 보관했다. 공개 `/health`는 외부 웹 조회에서 최소 응답을 반환하고 IPv4 지정 요청은 HTTP 200이었다. loopback·Tailscale health도 각각 200이다. Mac mini 기본 DNS 경로는 후속 조치로 해결했다. 앱 실사용 확인은 아직 남아 있으므로 전체 이전은 미완료로 둔다.

- [x] **Cloudflare 이전 준비: 서버 다시 설치** (2026-11-16, 설치 기준 `3f6df35`, `90e289b` 포함): 전원 앱 0.1.8 업데이트 완료와 Cloudflare Active를 사용자에게 확인한 뒤 진행했다. 서버 시작 로그의 Tailscale 주소·127.0.0.1 동시 수신, 양쪽 `/health` HTTP 200, Cloudflare 전달 헤더를 넣은 로컬 `/health`의 최소 응답을 확인했다. Tailscale은 유지하고 APNs 설정은 변경하지 않았다. 원래 Documents 체크아웃의 파일 읽기가 멈춰 별도 공식 체크아웃에서 빌드했고, 별도 Terminal.app 작업으로 설치했다.

- [x] **서버 코드 받고 다시 설치** (2026-11-16, 설치 기준 `ee1e990`): owner 외 등록 기기는 테스트 계정임을 사용자에게 확인한 뒤 진행했다. release 빌드·설치·LaunchAgent 재등록(`ProcessType Standard`) 및 `/health`·`/join` HTTP 200을 확인했다. 감독된 에이전트 안의 서비스 갱신 제한을 지키기 위해 빌드 결과물만 문서 폴더 밖에 준비하고 실제 Terminal.app에서 설치했다. APNs 설정 전 `iPhone notifications off: not set up ...` 시작 로그도 확인했다.
- [x] **서버 다시 설치(스페이스 공유와 권한)** (2026-11-16, `ee1e990`): 위 재설치 한 번에 함께 반영했다.

- [x] **APNs 서버 쪽 설정** (2026-11-16, `ee1e990`): 키·설정 권한 `600`, 재시작과 알림 활성 로그까지 확인했다. 실제 iPhone 배너 수신은 위 미완료 항목으로 남겼다.
- [x] **재부팅 후 점검 스크립트 수동 실행** (2026-11-16): `deploy/check-after-boot.sh` 종료 코드 0. Workboard·LiveKit·ngrok·Branchport·Hermes 서비스 running, Workboard/LiveKit HTTP 200, Docker 컨테이너와 터널 정상. 연결된 카메라는 없었다. 실제 Mac 재부팅은 하지 않았다.

**앱 호환성 주의:** 설치한 서버는 동기화 형식 4보다 오래된 앱의 수정을 받지 않는다. 실제 팀원을 추가하거나 사용을 재개하기 전에는 새 앱 배포와 일정을 맞춘다. 이번 작업에서는 앱 배포를 하지 않았다.

## 문서

- `accounts-and-mail.md`: 계정 로그인·초대 메일 적용 순서, 확인 명령, 문제가 생겼을 때
- `../cloudflare-tunnel.md`: 팀이 https 주소로 붙게 하는 설정(Cloudflare·가비아·LiveKit Cloud 포함)