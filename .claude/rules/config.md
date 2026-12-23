---
paths:
  - "crates/prismic-config/**"
  - "crates/prismic-launcher/**"
---

# 설정과 런처

- 키 배치는 `config.toml`의 `[keys]`(`scratch`, `scratch2`, `key1`~`key7`, `panel_start`, `panel_select`)에 물리 키 이름(W3C `KeyboardEvent.code`: `KeyS`, `ShiftLeft`, `Space`…)으로 둔다. 이름 표는 `prismic-input`의 `Key` 하나이고 Linux 키 코드(evdev 코드)·SDL 이름이 같은 표에서 나온다. 런처 키설정 탭이 바꾸고 게임은 시작할 때 읽는다(docs/adr/0026-key-config.md).
- 설정은 `prismic-config`가 실행 파일 옆 `config.toml`(TOML)로 읽고 쓴다. 설정 UI는 별도 바이너리 `prismic-launcher`(Iced)이고, 게임은 시작할 때 설정을 읽기만 한다. CLI 인자가 설정보다 우선한다(docs/adr/0005-launcher-and-config.md).
- 런처 UI 언어(한국어·영어·일본어·중국어 간체)는 `[launcher] language`에 두고 게임은 읽지 않는다. 문구는 `prismic-launcher`의 `i18n.rs`에 자체 enum으로 두고 폰트는 언어별 시스템 폰트를 쓴다(docs/adr/0027-launcher-language.md).
- 예외: 플레이 중이나 곡 선택 옵션 패널에서 바뀐 녹색 숫자(`[play] green_number`), SUD+(`sudden_plus`·`sudden_white`), 판정 오프셋(`judge_offset_ms`), BGA(`bga`)는 곡이 끝날 때와 게임을 끝낼 때 `config.toml`을 다시 읽어 그 값만 바꿔 쓴다. START 두 번(300ms 안)은 SUD+를 켜고 끄고, START+스크래치는 흰 숫자를 50 내리며 레인을 다 가리면 0으로 돌아간다. 커버를 움직여도 녹색 숫자는 그대로다. LIFT(`lift_white`)는 플레이 중에 바꾸지 않는다. 녹색 숫자는 IIDX FHS처럼 START(Enter)+검은 건반은 HS +0.25, 흰 건반은 −0.25로 바꾸고 HS 0.50~10.00으로 자른다. START는 판정과 상관없으므로 입력 스레드가 아니라 SDL 키 이벤트로 받는다(docs/adr/0012-hi-speed-and-config-write.md).
- 곡 선택 옵션 패널은 beatoraja `MusicSelectInputProcessor`를 따라 START(`[keys] panel_start`, 기본 Tab)만 누르고 있으면 1, SELECT(`panel_select`, 기본 KeyQ)만이면 2, 둘 다면 3이 열리고 떼면 닫힌다. 열린 동안 곡 이동·결정을 막는다. 패널 1은 IIDX처럼 1번(흰) 건반이 배치 옵션을 다음으로, 2번(검은) 건반이 이전으로 순환하고(docs/adr/0033-lane-options.md), 패널 3은 1번 건반 BGA 켬/끔·3번/5번 건반 판정 오프셋 ∓1ms다. 건반은 `[keys]` 레인 키를 SDL 키로 받는다(docs/adr/0024-select-option-panel-and-play-settings.md, docs/adr/0026-key-config.md).
- 페이스메이커 타깃(`[play] target`: `a-`~`aaa+`·`max`·`next`, 기본 `next`, 스킨 목록 순서)은 곡 선택 패널 1에서 스크래치로 다음 타깃으로 돌리고(스킨 버튼 77이 목록 칸), 배치 옵션처럼 곡이 끝날 때와 게임을 끝낼 때 다시 쓴다(docs/adr/0034-pacemaker.md).
- 배치 옵션(`[play] lane_option`: `off`·`random`·`r-random`·`s-random`·`mirror`)은 곡 로드 직후 `prismic_bms::apply_lane_option`으로 차트에 적용하고, 옵션 패널에서 바뀌면 녹색 숫자처럼 곡이 끝날 때와 게임을 끝낼 때 다시 쓴다. 기록은 옵션을 구분하지 않는다(docs/adr/0033-lane-options.md).
- `[play] bga = false`면 곡 로드에서 BGA를 읽지 않고 스킨 op 40(BGA OFF)을 켠다. 판정·디스플레이 오프셋(±99ms)과 오토플레이도 `[play]`에 둔다.
- 스킨 설정은 화면마다 테이블(`[skin.play]`, `[skin.select]`, `[skin.decide]`, `[skin.result]`: `path`·`options`·`files`)을 두고, 화면마다 `Skins/` 아래 아무 폴더의 스킨을 고른다. 테마(`[skin] theme`, `Skins/` 아래 폴더)는 런처에서 네 화면을 한 번에 그 폴더의 첫 스킨으로 바꾸는 수단이고, 그 폴더에 없는 화면은 그대로 둔다. 게임은 `theme`을 읽지 않는다(docs/adr/0031-per-screen-skin-folders.md). 스킨 형식은 경로 확장자로 구분한다(`.lr2skin`은 LR2, `.luaskin`은 beatoraja Lua, docs/adr/0039-beatoraja-lua-skin.md). 옛 `play_skin`·`option_choices`·`file_choices`는 읽을 때 `[skin.play]`로 옮긴다(docs/adr/0007-select-skin-and-theme-config.md).
- Discord Rich Presence(`[discord] rich_presence`, 기본 켬)는 런처 "기타" 탭에서 바꾸고 게임은 시작할 때 읽는다. `prismic-discord`의 워커 스레드가 로컬 IPC로 보내고, 게임은 화면이 바뀔 때만 상태를 넘긴다(docs/adr/0032-discord-rich-presence.md).
- 로그는 `prismic-log`가 실행 파일 옆 `Logs/`에 남긴다(게임 `prismic_rCURRENT.log`, 런처 `prismic-launcher_rCURRENT.log`). 기본 레벨은 `info`이고 `RUST_LOG`로 바꾼다. 진단 출력에 `println!`을 쓰지 않고 `log`로 남긴다(docs/adr/0029-logging.md).
- 시험 기능은 `[experimental]`에 둔다. `skin_pipeline`(`legacy`·`native`, 기본 `legacy`)은 런처 "기타" 탭에서 바꾸고, `native`에서만 `.pskin` 스킨을 읽는다(docs/adr/0040-native-skin-format.md).
- 곡 목록 스크롤 방식은 `[select] bar_scroll`(`classic`·`spring`)이고 런처 "기타" 탭에서 바꾼다. 없으면 스킨 값을 따른다. `.pskin` 곡 선택 스킨에만 적용한다(docs/adr/0041-native-skin-groups-shapes-and-events.md).
