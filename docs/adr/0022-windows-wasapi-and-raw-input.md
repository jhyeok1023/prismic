# 0022. Windows 출력은 WASAPI 공유 모드, 입력은 Raw Input으로 받는다

- 상태: 대체됨(0037. Linux 코드에 남는 계약인 단조 시계 게시, 콜백 무할당, `KeyboardInput::open`/`listen` 분리는 0037이 이어받는다)
- 날짜: 2026-12-05

## 배경

CLAUDE.md의 지원 대상은 Linux와 Windows다. 그런데 오디오 출력(`prismic-pipewire`)과 플레이 입력(`prismic-input`, evdev, 0002)이 Linux 전용이라 Windows에서는 플레이 화면과 미리듣기가 동작하지 않았다.

Linux 쪽 계약은 그대로 지켜야 한다.

- 출력 백엔드는 매 사이클 "믹서 프레임 F가 들리는 단조 시계 ns"를 게시하고, 입력 시각도 같은 시계 ns로 준다. 판정과 입력 키음 예약은 이 스냅샷만 쓴다.
- 출력 콜백(스레드)에서는 락·할당·해제를 하지 않는다.
- 판정은 입력 스레드에서 한다(0002).

## 결정

### 시계

- Windows의 단조 시계는 QPC(`QueryPerformanceCounter`)다. `prismic_windows::monotonic_now_ns`가 ns로 바꿔 준다. Linux의 CLOCK_MONOTONIC 자리에 그대로 들어간다.

### 오디오 출력(`prismic-windows`, `wasapi.rs`)

| 선택지 | 장점 | 단점 |
|---|---|---|
| SDL3 오디오 | 이미 의존한다 | 들리는 시각(장치 위치 + 시각)을 주지 않는다. Linux도 같은 이유로 쓰지 않는다 |
| cpal | 플랫폼 추상화 | 타임스탬프가 콜백 단위 추정이고, 공유 모드 엔진 주기를 고를 수 없다. 외부 의존성이 는다 |
| WASAPI 독점 모드·ASIO | 지연이 가장 짧다 | 다른 소리를 막는다. ASIO는 드라이버가 따로 필요하고 SDK 라이선스가 있다 |
| **WASAPI 공유 모드 직접 호출** | `IAudioClock::GetPosition`이 위치와 QPC를 같이 준다. IAudioClient3로 엔진 주기를 줄일 수 있다 | unsafe FFI 크레이트가 하나 는다 |

- 곡마다 스트림을 만들고 지운다(PipeWire와 같다). 출력 스레드 하나가 COM MTA로 들어가 이벤트(`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`)를 기다리고, 깨어나면 `버퍼 − 패딩`만큼 믹서로 채운다. 스레드는 MMCSS "Pro Audio"로 올린다.
- 포맷은 믹서 그대로 48kHz f32 스테레오(`WAVEFORMATEXTENSIBLE`)다.
- 장치 믹스 포맷이 48kHz면 IAudioClient3 `InitializeSharedAudioStream`으로 `quantum_frames`에 가까운 엔진 주기(fundamental의 배수, min~max 안)를 요청한다. 아니면 IAudioClient `Initialize`에 `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`를 줘서 레이트 변환을 Windows에 맡긴다(이때 주기는 엔진 기본값, 보통 10ms).
- 들리는 시각: 쓴 직후 `GetPosition(position, qpc)`을 읽고 "position이 qpc 시각에 들린 프레임"으로 보고, 이번 사이클 첫 프레임과의 차이만큼 더한다(`timing::heard_ns_from_position`).
- 출력 장치는 엔드포인트 ID(`IMMDevice::GetId`)로 지정한다. 설정의 `output_device`가 없어진 장치면 기본 장치로 연다. 런처 목록은 `list_output_devices`가 활성 렌더 엔드포인트의 FriendlyName으로 보여준다.
- 출력 스레드가 끝나면 믹서(`MixerRender`)를 돌려받아 호출 스레드에서 해제한다.

### 플레이 입력(`prismic-input`의 `raw_input.rs`, `prismic-windows`의 `raw_input.rs`)

| 선택지 | 장점 | 단점 |
|---|---|---|
| SDL 키 이벤트 | 추가 코드가 없다 | 메인(렌더) 스레드 루프에 묶여 판정·키음이 프레임 길이만큼 늦는다(0002의 문제 그대로). 포커스가 필요하다 |
| `GetAsyncKeyState` 폴링 | 단순하다 | 폴링 주기만큼 시각이 흐려지고 CPU를 쓴다 |
| 저수준 키보드 훅(`WH_KEYBOARD_LL`) | 포커스와 상관없다 | 훅이 느리면 시스템 전체 입력이 늦어지고, 시간 제한을 넘기면 Windows가 훅을 뗀다 |
| **Raw Input(`RIDEV_INPUTSINK`)** | 메시지가 오는 즉시 깨어날 수 있다. 포커스와 상관없다 | 등록이 프로세스에 하나뿐이다 |

- 입력 스레드에서 메시지 전용 창(`HWND_MESSAGE`)을 만들고 키보드 Raw Input을 `RIDEV_INPUTSINK`로 등록한다. WM_INPUT은 창을 만든 스레드로만 오므로, 곡 로드 스레드는 바인딩만 들고(`KeyboardInput::open`) 입력 스레드가 `listen`으로 창을 만든다. Linux(evdev)의 `listen`은 그대로 돌려준다. (0036 이후 Linux도 `listen`에서 창 시스템 연결을 만든다.)
- 기다릴 때는 `MsgWaitForMultipleObjectsEx(QS_RAWINPUT)`과 고해상도 대기 타이머(`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`)를 같이 쓴다. 기본 타이머 해상도(15.6ms)로는 판정 마감을 맞추지 못한다.
- 입력 시각은 WM_INPUT을 읽은 순간의 QPC다. Raw Input은 장치 시각을 주지 않는다. 메시지 시각(`GetMessageTime`)은 ms 단위라 쓰지 않는다.
- 키는 세트 1 스캔코드로 바인딩한다(배열과 상관없는 물리 위치). 바인딩 키는 플랫폼 독립 `prismic_input::Key`로 옮기고, evdev 키코드와 스캔코드로 각각 바꾼다.
- 모든 키보드를 장치 하나로 센다. 열 때 키 상태(`GetAsyncKeyState`)를 장치별로 알 수 없어서다.
- `RIDEV_NOLEGACY`는 쓰지 않는다. 프로세스 전체에 걸려 SDL 창이 WM_KEYDOWN(START, 메뉴 키)을 못 받는다.
- SDL 힌트 `SDL_WINDOWS_RAW_KEYBOARD`를 `0`으로 둔다. SDL이 키보드 Raw Input을 등록하면 등록이 하나뿐이라 입력 스레드가 키를 못 받는다.

### 교차 빌드 환경(Linux → `x86_64-pc-windows-gnu`)

Windows 전용 코드가 깨지지 않게 Linux에서 교차 린트를 돌린다(CLAUDE.md 빌드 명령).

- 툴체인: `rustup target add x86_64-pc-windows-gnu`, mingw-w64 gcc·pkg-config·SDL3(Fedora `mingw64-gcc`, `mingw64-filesystem`, `mingw64-SDL3`).
- FFmpeg: BtbN FFmpeg-Builds의 `ffmpeg-n9.1-latest-win64-lgpl-shared-9.1.zip`(0004의 LGPL 공유 빌드)을 풀고 `lib/pkgconfig`를 가리킨다. .pc의 prefix는 `${pcfiledir}` 기준이라 고칠 것이 없다.

  ```sh
  export PKG_CONFIG_PATH_x86_64_pc_windows_gnu=$HOME/.local/share/prismic-cross/ffmpeg/lib/pkgconfig
  ```

  FFmpeg 위치는 사람마다 달라서 `.cargo/config.toml`에 넣지 않는다.
- `.cargo/config.toml`이 나머지를 맡는다.
  - 링커 `x86_64-w64-mingw32-gcc`, pkg-config `x86_64-w64-mingw32-pkg-config`.
  - `PKG_CONFIG_SYSROOT_DIR_x86_64_pc_windows_gnu = "/"`: mingw pkg-config는 PKG_CONFIG_PATH로 찾은 .pc 경로에도 mingw sysroot를 붙인다.
  - `BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu = "-D__X86INTRIN_H"`: mingw `winnt.h`가 clang `x86intrin.h`를 끌어오고, bindgen이 AMX 타입(`__tile1024i_str`)을 Rust로 옮기지 못해 `ffmpeg-sys-next`가 컴파일되지 않는다. FFmpeg API는 intrinsic을 쓰지 않는다.
- 이 변수들을 바꾸면 빌드 스크립트가 다시 돌지 않을 수 있다. `cargo clean -p ffmpeg-sys-next --target x86_64-pc-windows-gnu`로 지운다.

## 결과

- `cargo clippy --target x86_64-pc-windows-gnu`와 `cargo build --target x86_64-pc-windows-gnu`가 통과한다. 실행 파일은 `SDL3.dll`, `avcodec-63.dll`, `avformat-63.dll`, `avutil-61.dll`, `swscale-10.dll`을 필요로 하고 mingw 런타임 DLL은 필요 없다. DLL을 어떻게 배포할지는 정하지 않았다.
- 실제 Windows에서 소리·입력·지연은 아직 확인하지 않았다.
- 출력은 깨어날 때마다 `버퍼 − 패딩`을 다 채우므로 실제 사이클(`last_cycle_frames`)이 `quantum_frames`보다 길 수 있다. 특히 장치가 48kHz가 아니면 엔진 주기가 10ms다. 그러면 `input_schedule_delay_ns(quantum_frames)`가 짧아 입력 키음이 늦게 시작한다. 플레이 화면이 경고 로그를 남긴다. 실기에서 재고 필요하면 쓰는 양이나 예약 지연을 다시 정한다.
- 입력 시각은 메시지를 읽은 시각이라 키보드 폴링(보통 1ms)과 스레드가 깨어나는 시간만큼 늦다. 일정한 차이는 판정 오프셋으로 맞춘다.
- 다른 창에 포커스가 있어도 키 입력이 판정된다(evdev와 같다).
