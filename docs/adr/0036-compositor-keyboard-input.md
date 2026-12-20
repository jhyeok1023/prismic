# 0036. Linux 플레이 입력은 evdev 대신 창 시스템(Wayland·X11)에서 받는다

- 상태: 채택(연결의 wl_display 수명 장치는 0038로 일부 대체됨)
- 날짜: 2026-12-14
- 0002의 입력 장치 결정을 대체한다. 입력 스레드에서 판정하고 키음을 예약하는 결정은 그대로다.

## 배경

0002는 `/dev/input/event*`를 직접 읽었다. 여기에는 두 가지 문제가 있다.

- 사용자를 `input` 그룹에 넣거나 udev 규칙을 추가해야 한다. 그러면 그 사용자의 모든 프로세스가 모든 키 입력(비밀번호 포함)을 읽을 수 있다. 사실상 키로거 권한이다.
- 포커스와 상관없이 입력을 받는다. 그래서 다른 창에 친 키도 판정된다.

0002가 얻은 것은 지켜야 한다. 입력 스레드는 vsync 루프와 무관하게 깨어나서 바로 판정하고 키음을 예약해야 하고, 입력 시각은 믹서 시계(CLOCK_MONOTONIC)여야 한다.

| 선택지 | 장점 | 단점 |
|---|---|---|
| evdev 유지 | 커널 시각(µs)을 쓴다 | 위의 보안·포커스 문제 |
| SDL 키 이벤트 | 추가 코드가 없다 | 메인 스레드 루프에 묶여 키음이 프레임 길이만큼 늦는다(0002의 문제 그대로). SDL 시각을 MONOTONIC으로 바꾸려면 K를 추정해야 한다 |
| InputCapture 포털·libei | 샌드박스 친화적이다 | 원격 입력·포인터 장벽용이다. 매번 사용자 승인이 필요하고 KWin 지원이 불완전하다 |
| **SDL의 wl_display를 같이 쓰고 입력 스레드 자기 큐로 wl_keyboard 받기 / X11은 별도 연결로 SDL 창에 XI2 선택** | 권한이 필요 없다. 포커스가 있을 때만 받는다. 입력 스레드가 직접 깨어난다 | unsafe FFI 크레이트가 하나 는다. 시각 정밀도가 컴포지터에 달렸다 |

확인한 사실:

- KWin은 포커스된 클라이언트의 모든 wl_keyboard 리소스에 enter·leave·key를 보낸다(`src/wayland/keyboard.cpp`의 `keyboardsForClient`). 바인딩할 때 이미 포커스가 있으면 enter도 보낸다. 그래서 SDL과 별도로 wl_keyboard를 하나 더 만들어도 같은 키를 받는다.
- `wayland_backend::sys::client::Backend::from_foreign_display`는 자기 `wl_event_queue`를 만들고, 읽기 준비는 `wl_display_prepare_read_queue`로 한다. 그래서 SDL 기본 큐와 디스패치가 섞이지 않는다.
- KWin 6.8.4는 `zwp_input_timestamps_v1`을 광고하지 않는다(`wayland-info`). 그래서 wl_keyboard 시각은 ms 단위다.

## 결정

### 연결(`crates/prismic-sdl-native`, unsafe 허용)

- `NativeInput::new(&Window)`가 SDL 창 속성에서 `SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER`나 `SDL_PROP_WINDOW_X11_WINDOW_NUMBER`를 읽는다. `Gpu`가 이것을 들고 있다.
- `WaylandDisplay::connect`는 SDL의 wl_display 위에 새 `wayland_client::Connection`(자기 큐)을 만든다. SDL이 연결을 끊은 뒤에 Backend가 남아 있으면 해제된 메모리를 쓰게 된다. 이를 막는 장치는 다음과 같다. (0038로 대체됨: 이 장치는 safe 코드가 피해 갈 수 있었다. 지금은 prismic이 wl_display를 열어 프로세스 내내 들고 SDL이 그것을 쓴다.)
  - `WaylandDisplay` 클론마다 `Arc` 표지가 있다. `NativeInput`을 버릴 때 표지가 모두 사라질 때까지 기다린다.
  - `window::run`은 창을 버리기 전에 `App::close`를 부른다. 앱은 여기서 플레이 세션을 버려 입력 스레드를 끝낸다.
  - 입력 쪽 구조체는 `WaylandDisplay`를 마지막 필드로 둔다. 그래서 Connection과 프록시가 먼저 버려진다.
- X11은 창 번호만 넘긴다. 입력 스레드가 x11rb `RustConnection`(순수 Rust)으로 `DISPLAY`에 따로 접속한다.

### 입력(`crates/prismic-input`, `forbid(unsafe_code)` 유지)

- `KeyboardInput::open`은 바인딩만 든다. `PlaySession::prepare`가 `set_source`로 창을 정하고, 입력 스레드가 `listen`으로 연결을 만든다.
- Wayland:
  - 모든 `wl_seat`를 v9 이하로 바인딩한다. v10부터 오는 `repeated` 키는 새 입력이 아니어서 받지 않으려는 것이다.
  - keyboard 능력이 있는 seat마다 `get_keyboard`를 부른다. 장치 슬롯은 seat 인덱스다.
  - 키맵은 쓰지 않는다. `key`는 evdev 코드(물리 위치)라 바인딩 표와 바로 맞는다.
  - `enter`의 눌린 키 배열로 상태를 맞추고, `leave`에서 모든 키를 뗀다.
  - 대기 순서: 큐에 있는 것을 먼저 디스패치한다. 없으면 `prepare_read` → `poll(fd, timeout)` → `read` → 디스패치.
- X11:
  - XInput 2.0으로 SDL 창에 `KeyPress|KeyRelease|FocusIn|FocusOut`을 선택한다. X는 같은 창의 키 이벤트를 여러 클라이언트가 선택할 수 있다.
  - X 키코드 − 8이 evdev 코드다. `XIKeyRepeat`는 무시한다.
  - FocusIn과 listen 때 이미 포커스가 있으면 `QueryKeymap`으로 상태를 맞춘다. FocusOut에서는 모든 키를 뗀다.
- 키 표(`Key`)의 Linux 코드는 `input-linux` 대신 `linux/input-event-codes.h` 숫자로 둔다. `input-linux`·`libc` 의존성은 뺐다.

### 입력 시각(`timestamp.rs`)

- 이벤트를 읽은 직후의 CLOCK_MONOTONIC(`read_ns`)을 이벤트의 32비트 ms 시각 구간 `[ms, ms+1ms)`로 자른다. 랩어라운드는 `read_ns`의 상위 비트로 복원한다.
- 효과: 컴포지터가 늦게 전달해도 오차가 1ms 안에 묶인다. 빨리 전달하면 ms보다 촘촘한 읽은 시각을 그대로 쓴다.
- 근거: KWin은 libinput 이벤트 시각(커널 CLOCK_MONOTONIC)을 ms로 보낸다. Xwayland 서버 시각은 `GetTimeInMillis`(CLOCK_MONOTONIC)다.
- 프로토콜은 시각의 기준을 정하지 않는다. 그래서 `read_ns − event_ns`가 [−1ms, 1s] 밖이면 도메인이 다르다고 보고 `read_ns`를 쓰며, 경고를 한 번 남긴다.

## 결과

- `input` 그룹과 udev 규칙이 필요 없다. 게임은 `/dev/input`을 열지 않는다.
- 다른 창에 포커스가 있으면 플레이 입력이 들어오지 않는다. 포커스를 잃으면 누르고 있던 레인을 뗀 것으로 본다(CN이 끊긴다).
- 실행 확인(KWin 6.8.4):
  - Wayland와 XWayland 모두 입력 스레드가 연결되고 키음이 났다(`wayland keyboard: 1 of 1 seats`, `x11 keyboard: window …`).
  - 시각 도메인 경고는 없었다.
  - 종료할 때 연결을 기다리지 않았다.
- 입력 경로 통계(`input path`)는 이제 "자른 시각 → 큐에 넣은 순간"이다. 그래서 컴포지터가 전달하는 지연은 보이지 않는다. 0002의 커널 시각과 비교한 실측은 아직 하지 않았다.
- 입력 스레드가 읽기를 준비한 채 poll하는 동안에는 SDL 메인 스레드의 `wl_display_read_events`가 우리가 읽거나 취소할 때까지 막힌다. SDL 3.4 `Wayland_PumpEvents`는 fd를 읽을 수 있을 때만(타임아웃 0) 읽는다. 그때는 같은 데이터로 우리 poll도 깨어나므로, 막히는 시간은 스레드가 깨어나는 시간뿐이다. prismic 메인 루프는 `poll_iter`만 쓴다. `wait_event`처럼 오래 기다리는 SDL 호출을 넣으면 다시 검토한다.
- 할당:
  - 레인 이벤트 버퍼는 미리 잡는다.
  - wayland-client의 메시지 디스패치와 x11rb의 이벤트 파싱은 입력 이벤트마다 내부에서 할당한다. 매 프레임이 아니라 입력마다 생긴다.
  - "플레이 중 힙 할당 0" 목표에 대한 예외로 남긴다.
- 바꿀 수 있는 조건:
  - 컴포지터가 `zwp_input_timestamps_v1`을 지원하면 ns 시각을 쓸 수 있다. 시계 도메인(presentation clock)은 확인해야 한다.
  - 컨트롤러(HID) 지원을 붙일 때 입력 출처를 다시 검토한다.
