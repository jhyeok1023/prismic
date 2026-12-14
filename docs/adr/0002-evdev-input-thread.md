# 0002. Linux 입력은 evdev로 받고, 입력 스레드에서 판정한다

- 상태: 대체됨(입력 장치 부분은 0036. 입력 스레드에서 판정하는 결정은 유지)
- 날짜: 2026-12-04

## 배경

판정과 입력 키음에는 정확한 입력 시각과 짧은 키음 지연이 필요하다.

- SDL 입력 이벤트에는 두 가지 한계가 있다.
  - 타임스탬프를 MONOTONIC으로 바꾸려면 오프셋 K를 추정해야 한다.
  - KWin이 input-timestamps를 지원하지 않아 해상도가 1ms다.
- evdev는 이벤트마다 커널이 찍은 시각을 준다. 그 시각의 클럭은 `EVIOCSCLOCKID`로 CLOCK_MONOTONIC으로 바꿀 수 있다. 바꾸면 믹서 시계와 바로 맞출 수 있다.
- 게임 루프는 vsync에 묶여 있다. 그래서 게임 스레드에서 판정하고 키음을 예약하면 키음 지연이 최대 한 프레임 늘어난다. 60Hz면 16.7ms다.

evdev 라이브러리로 검토한 선택지는 다음과 같다.

| 선택지 | 장점 | 단점 |
|---|---|---|
| `evdev` 0.13 | 장치 열거와 capability 조회가 편하다 | `EVIOCSCLOCKID`가 없어 unsafe ioctl을 직접 호출해야 한다. `timestamp()`는 REALTIME을 가정한다. nix와 bitvec에 의존한다 |
| 직접 FFI 구현 | 외부 의존성이 없다 | unsafe 크레이트가 하나 더 늘어난다 |
| `input-linux` 0.7 | `set_clock_id`, raw `input_event` 읽기, `EVIOCGKEY`를 safe API로 제공한다 | 마지막 릴리스가 2024-08이다. nix 0.29에 의존한다 |

## 결정

- 입력 장치:
  - Linux 입력은 `input-linux`로 evdev 장치를 직접 읽는다. 코드는 `crates/prismic-input`에 두고, 이 크레이트는 `#![forbid(unsafe_code)]`다.
  - 바인딩한 키를 가진 `/dev/input/event*` 장치를 모두 연다. 장치마다 클럭을 CLOCK_MONOTONIC으로 바꾼다.
  - grab은 하지 않는다. 창 포커스와 상관없이 입력을 받는다.
  - 커널 버퍼가 넘쳐 SYN_DROPPED가 오면 다음 SYN_REPORT까지 이벤트를 버린다. 그 뒤 `EVIOCGKEY`로 키 상태를 다시 맞춘다.
- 판정 위치:
  - 판정은 `crates/prismic-judge`에서 한다. SDL, 오디오, 입력 장치에 의존하지 않는다.
  - 판정은 입력 스레드에서 한다. 입력 스레드는 epoll로 기다리다가 이벤트를 받으면 바로 판정하고 키음을 예약한다.
  - 판정 마감(놓침)까지 남은 시간을 epoll 타임아웃으로 쓴다.
- 입력 스레드의 출력:
  - 믹서에 입력 전용 SPSC 큐(`MixerInput`)를 둔다. SPSC는 생산자가 하나여야 해서 게임 스레드의 `MixerControl`과 큐를 나눈다.
  - 판정 결과(`JudgeEvent`, `Copy`)는 다른 SPSC 큐로 메인 스레드에 보낸다. 메인 스레드는 이것으로 점수 집계와 노트 표시를 한다.
- 지연 값: `INPUT_SCHEDULE_DELAY_NS`는 "출력 한 사이클 + 스레드 깨어남 여유(1ms)"로 줄인다.

## 결과

- 입력 시각을 커널 시각 그대로 MONOTONIC으로 쓴다. 그래서 SDL 타임스탬프 K 추정은 evdev 경로에서는 필요 없다.
- 키음 지연이 렌더 프레임 길이와 무관해진다. 약 3.7ms에 출력 지연이 더해진다.
- `/dev/input/event*`를 읽을 권한이 필요하다. 사용자를 `input` 그룹에 넣거나 udev 규칙을 추가해야 한다.
- 다른 창에 포커스가 있어도 키 입력이 판정된다. 포커스 처리는 아직 정하지 않았다.
- Windows 입력은 Raw Input으로 붙였다(0022). 바인딩 키는 플랫폼 독립 `Key`로 옮겼고, 입력 스레드에서 `listen`으로 장치를 묶는다.
- 바꿀 수 있는 조건: 컨트롤러 지원을 붙일 때 입력 출처 추상화를 다시 검토한다.
