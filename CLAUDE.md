# prismic

- 지원 대상: Linux, Windows
- 언어와 라이브러리: Rust, SDL3(`sdl3` 크레이트)

## 용어

- 차트: BMS 파일 하나. 노트 배치와 키음 정의를 담는다.
- 키음: 노트를 칠 때 재생되는 개별 오디오 파일.
- 7K SP: 7개 건반과 스크래치 1개를 혼자 치는 모드.
- 판정 오프셋: 입력 시각에 더하는 보정값(ms).
- 디스플레이 오프셋: 노트를 그리는 위치에 더하는 보정값(ms).

이 문서와 코드에서는 위 용어만 쓴다. 같은 대상을 다른 이름으로 부르지 않는다.

## 빌드와 확인 명령

- 빌드: `cargo build`
- 실행: `cargo run`
- 테스트: `cargo test --workspace`
- 포맷 검사: `cargo fmt --all --check`
- 린트: `cargo clippy --workspace --all-targets -- -D warnings`
- Windows 교차 린트: `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`(환경 설정은 docs/adr/0022-windows-wasapi-and-raw-input.md)

변경을 마치기 전에 테스트, 포맷 검사, 린트를 모두 통과시킨다.

## 지원 범위

| 항목 | 결정 |
|---|---|
| 파일 형식 | `.bms`, `.bme`, `.bml` |
| 키 모드 | 7K SP |
| `#RANDOM`, `#IF` | 지원 |
| 롱노트(`#LNTYPE 1`, `#LNOBJ`) | 지원 |
| 지뢰 노트 | 지원 |
| BGA(이미지, 동영상) | 지원 |
| 텍스트 인코딩 | Shift_JIS 기본, EUC-KR(CP949)과 UTF-8은 자동 감지 |

- 표에 없는 형식(`.bmson`, `.pms`)과 모드(5K, DP)는 구현하지 않는다.
- 파서가 범위 밖 채널이나 커맨드를 만나면 경고 로그를 남긴다.

## 동작 기준

- 차트 형식은 BMS지만 게임 동작은 beatmania IIDX를 최대한 따른다. 판정, 게이지, 점수, 롱노트, 키음 재생이 모두 여기에 해당한다.
- BMS 플레이어(LR2, beatoraja)의 관례와 IIDX 동작이 다르면 IIDX를 따른다.
- IIDX에 없는 BMS 기능(지뢰 노트 등)만 BMS 플레이어 관례를 따른다.
- IIDX 판정 윈도우 같은 수치는 공식 자료가 없다. 실측 자료를 근거로 쓰고, 그 출처를 주석에 적는다.
- 판정 폭은 IIDX 고정값을 쓰고 `#RANK`·`#DEFEXRANK`는 무시한다. 게이지 회복량은 `#TOTAL`로 정한다.
- 게이지는 IIDX NORMAL만 구현한다. PGREAT·GREAT 회복량은 `#TOTAL ÷ 노트 수`이고, 노트 수는 CN을 시작과 끝 2개로 센다. `#TOTAL`이 없으면 IIDX 식 `7.605×N÷(0.01×N+6.5)`을 쓴다. 하한은 2%다(IIDX 자료가 없어 사용자가 정함).
- `#LNTYPE 1`·`#LNOBJ` 롱노트는 CN으로 처리한다. 스크래치 레인 롱노트도 CN이다(BSS 아님).
- IIDX 자료가 없는 판정 세부 규칙(공POOR 범위, 판정 대상 노트 선택, 빈 곳을 누를 때 키음)은 beatoraja 관례를 따르고 해당 위치를 주석에 링크한다.

## 설계 결정

이 섹션에는 나중에 바꾸기 어렵거나, 틀려도 겉으로 드러나지 않는 결정만 둔다.

- BMS 렉싱과 파싱은 `prismic-bms` 크레이트에서 직접 구현한다. `bms-rs`는 `#LNOBJ`, 03 채널 BPM, 같은 시각 BGA 레이어 처리가 틀려서 쓰지 않는다.
- LR2 스킨(`.lr2skin`·CSV)은 `prismic-skin` 크레이트에서 직접 파싱한다. 이 크레이트는 SDL·GPU에 의존하지 않고 이미지를 RGBA8 바이트로만 넘긴다. 스킨 속 `LR2files\Theme` 경로는 실행 파일 옆 `Skins` 폴더로 바꾼다.
- 차트 시각은 로드할 때 절대 시간으로 변환한다. 변환에 BPM 변경, `#STOP`, 마디 길이 변경을 반영한다.
- 플레이 중에는 차트 시각을 다시 계산하지 않는다.
- 차트 시각은 `i64` 나노초로 저장한다. f64는 로드 중 누적에만 쓰고, 오브젝트마다 한 번만 반올림한다. 구간마다 반올림하면서 누적하지 않는다.
- `#RANDOM`은 자체 구현한 SplitMix64로 뽑는다. 같은 입력과 같은 시드면 모든 플랫폼에서 같은 차트가 나와야 한다(리플레이). 알고리즘, 상수, 난수를 뽑는 순서를 바꾸지 않는다.
- 로드 결과가 `HashMap` 순회 순서에 영향을 받으면 안 된다.
- 차트 변환과 판정 로직은 SDL3와 오디오 출력 코드에 의존하지 않는다. 창 없이 테스트할 수 있어야 한다.
- 창과 렌더링은 SDL3를 사용한다. Linux 입력은 `prismic-input`이 evdev(`input-linux`)로 받고, 장치 클럭을 CLOCK_MONOTONIC으로 바꾼다. Windows 입력은 `prismic-input`이 입력 스레드에서 Raw Input(`RIDEV_INPUTSINK`, 메시지 전용 창)으로 받고 읽은 순간의 QPC를 시각으로 쓴다. 창은 입력 스레드에서 `KeyboardInput::listen`으로 만든다(docs/adr/0022-windows-wasapi-and-raw-input.md).
- 판정(`prismic-judge`)은 입력 스레드에서 한다. 입력을 받는 즉시 판정하고 입력 전용 SPSC 큐(`MixerInput`)로 키음을 예약한다. 판정 결과(`JudgeEvent`)는 SPSC 큐로 메인 스레드에 보낸다. 메인(렌더) 스레드에서 판정하지 않는다.
- Linux 오디오 출력은 `prismic-pipewire` 크레이트에서 PipeWire를 직접 호출한다(SDL3 오디오를 거치지 않는다). 곡마다 스트림을 만들고 파괴하며, `node.latency`로 설정의 버퍼 크기(`quantum_frames`, 기본 128)/48000을 요청하고, 설정에 출력 장치가 있으면 `target.object`로 지정한다. Windows 출력은 `prismic-windows`가 WASAPI 공유 모드로 한다. 장치 믹스 포맷이 48kHz면 IAudioClient3로 `quantum_frames`에 가까운 엔진 주기를 요청하고, 아니면 `AUTOCONVERTPCM`으로 Windows 변환에 맡긴다. 들리는 시각은 `IAudioClock::GetPosition`의 위치·QPC로 계산한다. 믹서와 명령 큐는 백엔드에 의존하지 않는다.
- 키음 믹싱은 직접 구현한다.
- 믹서 샘플레이트는 48kHz 고정(`MIXER_SAMPLE_RATE_HZ`)이다. 장치 레이트가 다르면 출력 쪽(PipeWire, WASAPI) 변환에 맡긴다.
- 키음은 로드 때 디코딩·리샘플링(48kHz)·채널 정리(모노는 모노, 3채널 이상은 스테레오 다운믹스)를 마치고 f32 인터리브로 들고 있는다. 플레이 중에는 디코딩·리샘플링하지 않는다.
- 믹서 출력 콜백에서는 락·할당·해제를 하지 않는다. 게임 스레드와 입력 스레드 → 콜백 명령은 스레드마다 따로 둔 `rtrb` SPSC 큐로 보내고, 명령은 `Copy` 고정 크기 enum이며 키음은 인덱스로만 참조한다(Arc/Box/Vec 금지). 큐가 가득 차면 버리고 드롭 카운터를 올린다.
- 같은 키음 ID가 다시 시작되면 이전 보이스를 새 시작 프레임에서 끊는다. BGM과 건반을 구분하지 않는다. IIDX 자료를 찾지 못해 beatoraja(`AbstractAudioDriver.play0`) 관례를 따른 것이다.
- 보이스 풀은 시작 시 고정 크기로 할당한다(기본 256, 32~1024). 가득 차면 가장 오래된 보이스를 교체하고 카운터를 올린다.
- BGM·오토플레이처럼 미리 정해진 재생은 곡 시작 전에 정렬된 타임라인으로 믹서에 넘긴다. 실제 플레이 타임라인에는 BGM만 넣고, 놓친 노트의 키음은 재생하지 않는다. 타임라인과 믹서 상태는 콜백이 아닌 스레드에서 해제한다.
- 출력 백엔드는 매 사이클 "믹서 프레임 F가 들리는 단조 시계 ns"(Linux CLOCK_MONOTONIC, Windows QPC)를 게시한다. 입력 시각(같은 시계 ns)은 이 스냅샷으로 프레임으로 바꾸고, 입력 키음은 `input_schedule_delay_ns(quantum_frames)` 뒤 프레임에 샘플 단위로 예약한다. 판정도 같은 스냅샷을 쓴다. 믹서와 시계는 입력 출처(SDL, evdev)를 모른다.
- Linux는 기본으로 Wayland를 쓰고, `[video] xwayland`를 켜면 XWayland(SDL `x11` 드라이버)를 쓴다. 고른 드라이버로 고정하고 다른 드라이버로 폴백하지 않는다(실패하면 에러로 종료). XWayland 설정은 KWin이 화면공유 중 Wayland Vulkan FIFO를 20fps로 묶는 문제를 피하려고 둔다(docs/adr/0013-xwayland-option.md).
- (SDL 입력을 쓸 때) SDL 입력 타임스탬프 → MONOTONIC 변환 오프셋 K(`MONOTONIC 지금 − event.timestamp`)는 최근 N개 이벤트의 최솟값 필터로 추정하고, 변화량을 경과 시간 × 500ppm으로 제한한다. 곡 시작 전부터 추정하고 곡 시작 때 초기화하지 않는다. RAW↔MONOTONIC을 매 프레임 다시 재지 않는다. 근거: SDL 3.4.x `Wayland_AdjustEventTimestampBase`는 오프셋을 첫 이벤트에서 한 번 정하고 미래 쪽으로만 깎으므로 이벤트 시각은 대체로 컴포지터 MONOTONIC을 따른다. KWin은 input-timestamps 미지원이라 입력 해상도는 1ms로 본다.
- 판정 기준 시각은 믹서가 출력한 샘플 수에서 계산한다. 프레임 간격(`SDL_GetTicks` 차이 등)을 누적해서 쓰지 않는다.
- 판정 윈도우 같은 조정값은 판정 계산 코드에 숫자로 쓰지 않는다.
- 렌더링은 `prismic-gpu`가 SDL_GPU를 sdl3-sys로 직접 호출해서 한다(Vulkan 고정, 셰이더는 SPIR-V). `sdl3` 크레이트의 GPU 래퍼는 매 프레임 할당하고 `SDL_SetGPUAllowedFramesInFlight`가 없어서 쓰지 않는다(docs/adr/0001-sdl-gpu-ffi-crate.md). 셰이더는 GLSL 원본과 `glslc`로 만든 `.spv`를 같이 커밋한다(`crates/prismic-gpu/shaders/compile.sh`).
- GPU 장치는 창이 살아 있는 동안 하나만 두고, 장면마다 텍스처 세트를 만들고 지운다. 정적 이미지는 한 프레임에 8 MiB(`TEXTURE_UPLOAD_BYTES_PER_FRAME`)까지만 올린다. 장면 전환 중에도 프레임이 끊기지 않게 하려는 것이다(docs/adr/0008-scene-transition-and-texture-sets.md).
- 예외: 플레이 스킨 이미지는 VRAM 상주 텍스처로 올려 곡이 바뀌어도 남기고(원본 경로로 찾는다), `#IMAGE` 픽셀은 부팅 때 디코딩해 RAM 캐시(`SkinImageCache`)에 둔다. 플레이 스킨의 `#LR2FONT`는 그 곡 글자(`PlayInfo::skin_text_chars`)가 든 텍스처만 읽는다(docs/adr/0025-resident-play-skin-textures.md).
- present mode 기본값은 VSYNC이고, 지원하지 않는 모드를 요청하면 VSYNC로 돌아간다. frames in flight는 1이다.
- 프레임 제한은 `[video] max_fps`(0 = 제한 없음, 기본 0)이고 표시 방식과 상관없이 적용한다. swapchain을 받기 전에 마감 1ms 전까지 sleep하고 나머지는 바쁜 대기로 맞춘다. 한 간격 넘게 늦으면 밀린 프레임을 몰아 그리지 않고 지금부터 다시 센다(docs/adr/0011-frame-limit.md).
- 전체화면(`--fullscreen`)은 보더리스 데스크톱 전체화면만 쓴다(독점 모드 없음). Wayland에서 독점 모드는 viewport 확대라 버퍼가 출력 크기와 달라져 direct scanout을 막을 수 있다. 전체화면 전환을 `SDL_SyncWindow`로 기다린 뒤 swapchain을 만든다.
- 화면 시각은 swapchain 텍스처를 받은 직후 MONOTONIC으로 재고 믹서 시계 스냅샷으로 차트 시각으로 바꾼다. swapchain을 받은 뒤 화면에 나오기까지의 지연(컴포지터 포함)은 재지 않고 일정하다고 보고 디스플레이 오프셋으로 보정한다. SDL이 실제 표시 시각(`wp_presentation`)을 알려주지 않기 때문이다.
- 노트 y는 시각이 아니라 beat로 정한다(스크롤 속도가 BPM에 비례하고 STOP 동안 멈춘다). 가리지 않은 구간(SUD+ 아래 ~ LIFT 위) = 녹색 숫자 ÷ 600초 동안 곡 시작 BPM으로 진행하는 beat 수이고, 레인 전체 길이는 그것을 (1 − 흰 숫자/1000)으로 나눈 값이다. LIFT는 판정선·노트·마디선·LIFT/HIDDEN 덮개를 레인 길이 × LIFT만큼 올린다(docs/adr/0018-lane-cover-and-lift.md). 위치 계산(`prismic-render`)은 SDL에 의존하지 않는다.
- 스킨 런타임(LR2 타이머, 플레이 중 op, DST 보간, 판정 문자·콤보·게이지 그리기)은 `prismic-render`의 `skin_state`·`skin_draw` 모듈에 둔다. DST 해석은 beatoraja `SkinObject`를 따른다(docs/adr/0003-skin-runtime-in-prismic-render.md).
- 플레이 스킨의 숫자·글자·막대 그래프는 곡 선택과 같은 부품(`prismic-render`의 `skin_parts`)으로 그리고, 값은 앱이 `PlaySource`(`src/play_values.rs`)로 준다. 번호는 beatoraja `SkinProperty`이고 상수는 `src/skin_property.rs`에 둔다. 시스템 폰트 글리프는 곡 로드 때 미리 만든다(docs/adr/0016-play-skin-values.md).
- 스킨 타이머는 디스플레이 시각과 같은 차트 시각 축에 둔다. READY(40)는 차트 시각 −max(시작 대기, `#PLAYSTART`), PLAY(41)는 차트 시각 0이다.
- DST 그리기 조건 op는 로드 때 평가해 거짓이면 오브젝트를 버리고, 플레이 중에 바뀌는 op(`prismic_skin::ops`)만 남긴다.
- 곡 끝과 ESC 중단은 beatoraja `BMSPlayer` 상태 전이를 따른다(IIDX 자료 없음). 곡 끝은 페이드아웃 타이머(2)를 켜고 스킨 `#FADEOUT` ms 뒤에 결과로 간다. 노트가 남은 ESC는 FAILED 타이머(3)를 켜고 판정·키음을 멈춘 뒤 `#CLOSE` ms 뒤에 FAILED 결과로 간다. 연출 중 ESC를 다시 누르면 건너뛴다(docs/adr/0017-play-end-and-failed.md).
- 입력 스레드는 판정 결과와 레인 누름·뗌을 같은 SPSC 큐(`PlayEvent`)로 메인 스레드에 보낸다. 메인 스레드는 이것으로 점수·게이지·스킨 타이머를 갱신한다.
- 키 배치는 `config.toml`의 `[keys]`(`scratch`, `scratch2`, `key1`~`key7`, `panel_start`, `panel_select`)에 물리 키 이름(W3C `KeyboardEvent.code`: `KeyS`, `ShiftLeft`, `Space`…)으로 둔다. 이름 표는 `prismic-input`의 `Key` 하나이고 evdev·Raw Input 스캔코드·SDL 이름이 같은 표에서 나온다. 런처 키설정 탭이 바꾸고 게임은 시작할 때 읽는다(docs/adr/0026-key-config.md).
- 설정은 `prismic-config`가 실행 파일 옆 `config.toml`(TOML)로 읽고 쓴다. 설정 UI는 별도 바이너리 `prismic-launcher`(Iced)이고, 게임은 시작할 때 설정을 읽기만 한다. CLI 인자가 설정보다 우선한다(docs/adr/0005-launcher-and-config.md).
- 런처 UI 언어(한국어·영어·일본어·중국어 간체)는 `[launcher] language`에 두고 게임은 읽지 않는다. 문구는 `prismic-launcher`의 `i18n.rs`에 자체 enum으로 두고 폰트는 언어별 시스템 폰트를 쓴다(docs/adr/0027-launcher-language.md).
- 예외: 플레이 중이나 곡 선택 옵션 패널에서 바뀐 녹색 숫자(`[play] green_number`), SUD+(`sudden_plus`·`sudden_white`), 판정 오프셋(`judge_offset_ms`), BGA(`bga`)는 곡이 끝날 때와 게임을 끝낼 때 `config.toml`을 다시 읽어 그 값만 바꿔 쓴다. START 두 번(300ms 안)은 SUD+를 켜고 끄고, START+스크래치는 흰 숫자를 50 내리며 레인을 다 가리면 0으로 돌아간다. 커버를 움직여도 녹색 숫자는 그대로다. LIFT(`lift_white`)는 플레이 중에 바꾸지 않는다. 녹색 숫자는 IIDX FHS처럼 START(Enter)+검은 건반은 HS +0.25, 흰 건반은 −0.25로 바꾸고 HS 0.50~10.00으로 자른다. START는 판정과 상관없으므로 입력 스레드가 아니라 SDL 키 이벤트로 받는다(docs/adr/0012-hi-speed-and-config-write.md).
- 곡 선택 옵션 패널은 beatoraja `MusicSelectInputProcessor`를 따라 START(`[keys] panel_start`, 기본 Tab)만 누르고 있으면 1, SELECT(`panel_select`, 기본 KeyQ)만이면 2, 둘 다면 3이 열리고 떼면 닫힌다. 열린 동안 곡 이동·결정을 막는다. 패널 1은 검은/흰 건반으로 HS ±0.25, 패널 3은 1번 건반 BGA 켬/끔·3번/5번 건반 판정 오프셋 ∓1ms다. 건반은 `[keys]` 레인 키를 SDL 키로 받는다(docs/adr/0024-select-option-panel-and-play-settings.md, docs/adr/0026-key-config.md).
- `[play] bga = false`면 곡 로드에서 BGA를 읽지 않고 스킨 op 40(BGA OFF)을 켠다. 판정·디스플레이 오프셋(±99ms)과 오토플레이도 `[play]`에 둔다.
- 스킨 DST 오프셋(21열부터)은 사용자 값(`[skin.<화면>] offsets`, 런처에서 고친다)과 런타임 값(LIFT, SUD+)의 합으로 beatoraja `SkinObject`처럼 적용한다. LIFT는 이 경로로 올린다(docs/adr/0023-play-skin-graphs-timing-and-offsets.md).
- 인자 없이 실행하면 부팅 화면에서 `config.bms.folders`를 전부 스캔하고(`prismic-library`, 캐시 없음, 폴더 하나 = 곡 하나) 곡 선택 화면으로 간다. 스캔은 별도 스레드에서 `prismic_bms::load_library_chart`로 차트를 고정 시드로 전부 읽고 곡 선택 표시용 요약(`prismic_library::ChartDetails`)만 남긴다(docs/adr/0020-select-chart-details-and-bar-scroll.md). 1P 노트 채널이 있고 2P 노트 채널이 없는 차트만 목록에 넣는다(DP를 지원할 때까지의 임시 규칙)(docs/adr/0006-boot-and-song-select.md). 창은 바로 띄우고 화면 스킨(곡 선택·결정·결과)도 모두 별도 스레드에서 읽는다. 스캔과 화면 스킨 읽기·업로드가 모두 끝나야(설정이 없거나 읽지 못한 스킨은 끝난 것으로 본다) 곡 선택으로 간다(docs/adr/0010-boot-waits-for-screen-skins.md).
- 스킨 설정은 테마(`[skin] theme`, `Skins/` 아래 폴더) 하나를 모든 화면에 쓰고, 화면마다 테이블(`[skin.play]`, `[skin.select]`, `[skin.decide]`, `[skin.result]`: `path`·`options`·`files`)을 둔다. 스킨 형식은 경로 확장자로 구분한다(나중에 beatoraja 스킨을 더하기 위해). 옛 `play_skin`·`option_choices`·`file_choices`는 읽을 때 `[skin.play]`로 옮긴다(docs/adr/0007-select-skin-and-theme-config.md).
- 곡 선택 화면은 설정의 곡 선택 스킨(LR2 `#INFORMATION` 종류 5)으로 그리고, 없거나 읽지 못하면 글자 화면으로 그린다. 런타임은 `prismic-render`의 `select_draw`(`SelectRenderer`·`SelectState`)이고 플레이와 같은 DST 해석을 `SkinClock` 트레이트로 같이 쓴다. 해석은 beatoraja `LR2SelectSkinLoader`·`BarRenderer`·`SkinNumber`·`SkinTextImage`를 따른다.
- 곡 선택 최상위는 폴더 바뿐이다: 설정 루트(한 단계), ALL SONGS, LEVEL n, 램프 폴더. 폴더 안은 조건에 맞는 차트만 고를 수 있는 곡 바다. Enter로 열고 Esc·Backspace로 닫는다. 폴더 바 램프 분포는 폴더 안 차트를 차트 단위로 센다(IIDX 30 クリアランプ可視化)(docs/adr/0021-select-folders.md).
- 곡 선택에서 Enter → 결정 화면(LR2 종류 6 스킨, 곡 선택과 같은 런타임) → 플레이 → 결과 → 곡 선택(`src/app.rs`). 곡(차트·플레이 스킨·키음·BGA·evdev 장치)은 결정 화면 동안 별도 스레드에서 읽는다. 결정 화면의 페이드아웃은 로드와 플레이 텍스처 업로드가 끝난 뒤에만 시작한다. 플레이 스킨의 NOW LOADING(op 80)은 쓰지 않고 op 81은 로드 때 참이다. 키음·BGA 디코딩 워커는 렌더 스레드 몫으로 코어 하나를 남긴다(docs/adr/0008-scene-transition-and-texture-sets.md).
- 곡 선택 미리듣기는 `src/preview.rs`의 스레드가 곡마다 키음 하나짜리 믹서와 PipeWire 스트림을 만들고 지운다. 파일은 `#PREVIEW`, 없으면 차트 폴더의 `preview*`·`_preview*` 오디오 파일(beatoraja 관례), 그것도 없으면 무음이다. 지연 없이 한 번만 재생한다(IIDX 근거는 2차 자료뿐)(docs/adr/0015-song-preview.md).
- 결과 화면은 LR2 결과 스킨(종류 7)을 곡 선택과 같은 런타임으로 그린다. 결과 스킨은 로드 때 `#IF,90/91`로 CLEAR/FAILED 연출을 고르므로 부팅 때 두 벌을 읽어 VRAM에 둔다. 기록 비교 op는 플레이 전 최고 기록과 비교한다(docs/adr/0014-play-records-sqlite.md). 결정·결과 화면 텍스처는 플레이 중에 올리지 않는다(docs/adr/0009-result-screen.md).
- 결과 화면 게이지·노트 분포 그래프의 데이터(`PlayLog`: 500ms마다 게이지, 노트별 판정)는 곡 시작 전에 잡은 버퍼에 플레이 중 기록하고, ESC로 중단하면 그 뒤를 기록하지 않는다. 그래프는 흰 1x1을 칠한 사각형으로 그리고 beatoraja `SkinGaugeGraphObject`·`SkinNoteDistributionGraph`를 따른다(docs/adr/0019-result-graphs-and-buttons.md).
- 플레이 기록은 `prismic-record`가 실행 파일 옆 `records.db`(SQLite, `rusqlite` bundled)에 저장한다. 차트 키는 파일 바이트의 SHA-256(`ChartMeta::sha256`)이다. 기록 스레드 하나만 DB를 열고, 메인 스레드는 메모리의 최고 기록만 고친다. 램프·EX·콤보·미스 카운트는 따로 갱신한다. ESC로 끝낸 플레이는 FAILED 램프와 플레이 횟수만 반영한다(docs/adr/0014-play-records-sqlite.md).
- `#LR2FONT` 비트맵 폰트는 `prismic-skin`이 읽고, 폰트에 없는 글자는 시스템 폰트(`prismic-text`)로 그린다. `prismic-render`는 `SystemFont` 트레이트로만 시스템 폰트를 쓴다(`prismic-text`가 `prismic-render`에 의존하므로).
- 스킨 시스템 이미지 중 스테이지파일·배경·배너(100~102)는 고정 크기 스트리밍 텍스처이고, 곡을 고를 때마다 별도 스레드에서 디코딩·리사이즈해 올린다. 스킨 배경 동영상은 `prismic_bga::open_looping_video`로 디코더 EOF에서 다시 열어 반복한다.
- 게임 안 텍스트는 `prismic-text`가 그린다. ab_glyph로 글리프를 래스터화해 아틀라스(RGBA8 스트리밍 텍스처 하나)에 쌓고 글자마다 스프라이트를 낸다. 가변 폰트는 `wght` 400으로 맞춘다(Fedora 기본 CJK 폰트가 가변 폰트이고 기본 인스턴스가 Thin이다). fontdue는 가변 축을 못 바꿔서 쓰지 않는다.
- BGA 파일 찾기와 디코딩은 `prismic-bga`가 맡는다. SDL·GPU에 의존하지 않는다. 동영상은 Linux와 Windows 모두 FFmpeg(`ffmpeg-next`, LGPL 공유 빌드)로 디코딩한다(docs/adr/0004-bga-ffmpeg-streaming.md).
- BGA 이미지는 로드 때 전부 디코딩해 GPU에 올린다. 레이어(07)용 검은색 투명 사본도 로드 때 만든다.
- BGA 동영상은 로드 때 열고 첫 프레임들을 채운다. 플레이 중에는 디코드 스레드 하나가 화면 차트 시각을 따라 앞서 디코딩한다. 메인 스레드는 미리 만든 프레임을 꺼내 업로드만 하고, 디코더를 기다리지 않는다. 동영상 끝은 컨테이너 길이가 아니라 디코더의 EOF로 안다.
- BGA 레이어와 영역 맞춤은 IIDX에 없으므로 beatoraja `BGAProcessor`를 따른다. POOR BGA(채널 06)는 BMS 기능이지만 IIDX는 판정과 상관없이 BGA를 계속 재생하므로 그리지도 읽지도 않는다(사용자 결정).

## 정하지 않은 구조

- 이 문서에 없는 구조 결정(크레이트 구성, 트레이트 계층, 모듈 분리, 외부 의존성 추가, 설정 파일 형식 등)은 직접 정하지 않는다.
- 그런 결정이 필요해지면 구현하기 전에 선택지와 트레이드오프를 제시하고 사용자 확인을 받는다.

## 코드 규칙

- 포맷은 `rustfmt`, 린트는 `clippy`를 따른다. 경고를 남기지 않는다.
- 네이밍은 Rust 표준 관례를 따른다(타입은 `UpperCamelCase`, 함수·변수는 `snake_case`, 상수는 `SCREAMING_SNAKE_CASE`).
- 상수는 `const`로 선언한다. 런타임 초기화가 필요하면 `static`을 쓴다.
- 매 프레임 도는 코드에서는 힙 할당을 하지 않는다. `Vec`·`String` 생성, `format!`, `Box::new`, `collect()`를 쓰지 않고, 버퍼는 미리 할당해서 재사용한다. 플레이 중 힙 할당 0이 목표다.
- `unsafe`는 FFI 경계 모듈에만 쓴다. `prismic-pipewire`·`prismic-gpu`·`prismic-windows`를 뺀 모든 크레이트와 바이너리는 `#![forbid(unsafe_code)]`다.

## 주석

주석은 코드로 표현할 수 없는 것만 쓴다. 기본값은 주석 없음이다.

- 주석을 쓰기 전에 이름부터 고친다. 설명용 변수를 만들거나 함수를 뽑아서 주석이 필요 없게 한다.
- 단위는 이름에 넣는다. `offset` 대신 `offset_ms`, `time` 대신 `time_sec`처럼 쓴다.
- 코드가 무엇을 하는지는 적지 않는다. 왜 그렇게 하는지만 적는다.
- 언뜻 잘못돼 보이거나 관례와 다른 코드에는 이유를 적는다. 예: 일부러 할당을 피하려고 이터레이터 체인 대신 미리 잡은 버퍼에 쓰는 곳.
- BMS의 비표준 동작을 따르는 코드에는 근거 링크(hitkey 문서 항목 또는 참고 구현의 해당 위치)를 적는다.
- IIDX 동작을 따르는 코드에는 근거 링크(실측 자료나 위키 항목)를 적는다.
- 버그를 고친 코드가 다시 고쳐지면 안 되는 이유가 있다면 그 이유를 적는다.
- 모든 `unsafe` 블록 바로 위에 `// SAFETY:` 주석으로 지켜지는 불변식을 적는다.
- `///` 문서 주석은 다른 모듈이 쓰는 `pub` API에만 쓴다. 호출자가 지켜야 할 약속(단위, 전제 조건, 에러와 패닉 조건)만 적고 내부 구현은 적지 않는다.
- 다음 주석은 쓰지 않는다: 코드를 그대로 읽어주는 주석, 작성자·날짜·변경 이력, 주석 처리해서 남겨둔 코드, 섹션 구분선.

## 작업 방식

- 변경을 설명할 때 변경 사유와 트레이드오프를 같이 적는다.
- SDL3 함수의 동작은 SDL3 위키로, `sdl3` 크레이트 API는 `Cargo.lock`에 고정된 버전의 docs.rs 문서로 WebFetch해서 확인한다.
- BMS 커맨드 동작은 hitkey의 BMS command memo로 확인한다.
- IIDX 동작은 기억으로 구현하지 않는다. 자료를 찾아 확인하고, 찾지 못하면 사용자에게 묻는다.
- 요청받은 범위만 구현한다.

## 함정

- SDL2 자료(`wiki.libsdl.org/SDL2/`, `sdl2` 크레이트 예제)를 참고하지 않는다. SDL3에서 함수 이름과 동작이 많이 바뀌었다.
- `sdl3` 크레이트는 0.x 버전이라 마이너 버전이 바뀌어도 API가 깨질 수 있다. docs.rs는 `latest`가 아니라 `Cargo.lock`과 같은 버전이 들어간 URL만 쓰고, 옛 버전의 예제 코드를 참고하지 않는다.
- 참고 구현의 코드는 복사하지 않는다. 동작을 비교하는 용도로만 본다.

## 레퍼런스

BMS:

- BMS command memo: https://hitkey.bms.ms/cmds.htm
- 키맵 표(7K 채널 매핑): https://hitkey.bms.ms/cmds.htm#KEYMAP-TABLE

SDL3:

- SDL3 위키: https://wiki.libsdl.org/SDL3/
- SDL2→SDL3 마이그레이션 가이드: https://github.com/libsdl-org/SDL/blob/main/docs/README-migration.md
