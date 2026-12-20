---
paths:
  - "crates/prismic-input/**"
  - "crates/prismic-judge/**"
  - "src/play.rs"
---

# 입력과 판정

- 창과 렌더링은 SDL3를 사용한다. Linux 입력은 `prismic-input`이 창 시스템에서 받는다. Wayland는 SDL과 wl_display를 같이 쓰되 입력 스레드 자기 이벤트 큐로 wl_keyboard를 받고, X11은 따로 연 X 연결로 SDL 창에 XI2 키 이벤트를 선택한다. 포커스가 있을 때만 키를 받고, 포커스를 잃으면 모든 키를 뗀 것으로 본다. `/dev/input`(evdev)은 열지 않는다. 입력 시각은 읽은 순간의 CLOCK_MONOTONIC을 이벤트 ms 시각 `[ms, ms+1ms)`로 자른 값이다. wl_display는 `prismic-sdl-native`가 열어 프로세스가 끝날 때까지 들고, SDL 비디오를 초기화하기 전에 SDL 전역 속성으로 넘긴다(`share_wayland_display`). 그래서 입력 쪽 연결은 언제 버려도 되고 아무것도 버릴 때 기다리지 않는다. SDL이 스스로 연 wl_display는 쓰지 않는다(docs/adr/0036-compositor-keyboard-input.md, docs/adr/0038-process-owned-wayland-display.md). 창 시스템 연결은 입력 스레드에서 `KeyboardInput::listen`으로 만든다(`open`은 바인딩만 든다)(docs/adr/0037-remove-windows-support.md).
- 판정(`prismic-judge`)은 입력 스레드에서 한다. 입력을 받는 즉시 판정하고 입력 전용 SPSC 큐(`MixerInput`)로 키음을 예약한다. 판정 결과(`JudgeEvent`)는 SPSC 큐로 메인 스레드에 보낸다. 메인(렌더) 스레드에서 판정하지 않는다.
- (SDL 입력을 쓸 때) SDL 입력 타임스탬프 → MONOTONIC 변환 오프셋 K(`MONOTONIC 지금 − event.timestamp`)는 최근 N개 이벤트의 최솟값 필터로 추정하고, 변화량을 경과 시간 × 500ppm으로 제한한다. 곡 시작 전부터 추정하고 곡 시작 때 초기화하지 않는다. RAW↔MONOTONIC을 매 프레임 다시 재지 않는다. 근거: SDL 3.4.x `Wayland_AdjustEventTimestampBase`는 오프셋을 첫 이벤트에서 한 번 정하고 미래 쪽으로만 깎으므로 이벤트 시각은 대체로 컴포지터 MONOTONIC을 따른다. KWin은 input-timestamps 미지원이라 입력 해상도는 1ms로 본다.
- 판정 기준 시각은 믹서가 출력한 샘플 수에서 계산한다. 프레임 간격(`SDL_GetTicks` 차이 등)을 누적해서 쓰지 않는다.
- 판정 윈도우 같은 조정값은 판정 계산 코드에 숫자로 쓰지 않는다.
- 입력 스레드는 판정 결과와 레인 누름·뗌을 같은 SPSC 큐(`PlayEvent`)로 메인 스레드에 보낸다. 메인 스레드는 이것으로 점수·게이지·스킨 타이머를 갱신한다.
- 입력 스레드가 곡 시작 신호를 받기 전(READY 연출 중)에 쌓인 입력은 판정하지 않고 키음도 내지 않는다. 레인 상태만 메인 스레드에 넘긴다. 옛 시각으로 판정하면 키음이 시작 직후 수백 ms 늦게 몰아서 나기 때문이다.
