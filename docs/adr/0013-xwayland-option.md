# 0013. Linux에서 XWayland로 띄우는 설정을 둔다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

- Discord 화면공유(화면 전체) 중 VSYNC면 prismic이 20fps가 된다(0011). KWin 6.8.4·Mesa 26.2.8·RADV, 144Hz 모니터에서 화면공유를 켠 채 쟀다.

| 테스트 | 결과 |
|---|---|
| vkcube, Wayland, FIFO | 200프레임 10.0초(20fps) |
| 위 + `MESA_VK_WSI_DEBUG=nowlts` | 20fps, 변화 없음 |
| vkcube, XWayland(xcb), FIFO | 600프레임 4.2초(약 143fps) |
| es2gears_wayland(EGL, frame callback) | 약 140fps |
| vkcube, Wayland, MAILBOX·IMMEDIATE | 제한 없음 |

- `WAYLAND_DEBUG`로 보면 Mesa는 Wayland Vulkan FIFO를 `wp_fifo_v1`의 `set_barrier`·`wait_barrier`로만 맞추고 frame callback은 쓰지 않는다. KWin은 화면공유 중에도 frame callback은 주사율대로 보내지만 fifo barrier는 약 20Hz로만 풀어 준다. 그래서 화면 자체는 144Hz로 그려지고 Wayland Vulkan FIFO 클라이언트만 느려진다.
- Mesa(`MESA_VK_WSI_DEBUG`는 noshm·linear·dxgi·nowlts뿐)와 KWin 모두 `wp_fifo_v1`을 끄는 설정이 없다.
- 다른 게임이 VSYNC로 잘 나오는 것은 XWayland(Proton 포함)나 OpenGL로 그려서 이 경로를 타지 않기 때문이다.

요구 사항(사용자): 설정에 XWayland 옵션을 넣는다.

## 결정

- 설정은 `[video] xwayland`(bool, 기본 false). Linux에서만 쓰고, 켜면 SDL 비디오 드라이버를 `x11`로 고정한다. 끄면 지금처럼 `wayland`로 고정한다. 어느 쪽이든 다른 드라이버로 폴백하지 않고 실패하면 에러로 끝낸다.
- 런처 비디오 탭에 체크박스를 둔다(Linux에서만 보인다). CLI 인자는 두지 않는다.
- 플레이 입력은 evdev(0002)라 드라이버와 상관없다. SDL 키 이벤트(START, 메뉴)만 X11 경로로 온다.
  - 0036으로 바뀌었다: 플레이 입력도 드라이버를 따라 Wayland면 wl_keyboard, X11이면 XI2로 받는다.

버린 대안:

- VSYNC에서 프레임 간격이 길어지면 MAILBOX + 주사율 제한으로 자동 전환: vblank에 맞추지 않아 간격이 고르지 않고, 전환할 때 swapchain을 다시 만들어 한 번 끊긴다.
- VSYNC를 항상 MAILBOX + 주사율 제한으로 대체: 화면공유를 하지 않을 때도 같은 단점이 생긴다.

## 결과

화면공유를 켠 채, 창 모드 곡 선택 화면에서 600프레임씩 잰 swapchain 사이 간격과 10초 동안의 CPU 사용률(코어 하나 = 100%):

| 설정 | 평균 간격 | p99 | 최대 | prismic CPU | Xwayland CPU |
|---|---|---|---|---|---|
| Wayland VSYNC | 50.3 ms | 51.2 ms | 51.9 ms | - | - |
| XWayland VSYNC | 6.95 ms | 7.4 ms | 9.6 ms | 1% | 1% 미만 |
| Wayland MAILBOX + 144fps 제한(0011의 우회) | 6.94 ms | 7.1 ms | 7.2 ms | 15% | - |

- XWayland VSYNC는 주사율을 그대로 내고, CPU는 0011의 우회(바쁜 대기)보다 적다.
- 화면에 나오기까지의 지연은 SDL이 실제 표시 시각을 주지 않아 재지 못했다. XWayland는 X Present → Xwayland → KWin을 한 번 더 거치므로 Wayland와 지연이 다를 수 있다. 일정한 차이라면 디스플레이 오프셋으로 맞춰지므로, 설정을 바꾸면 디스플레이 오프셋을 다시 맞춘다.
- 화면공유를 끈 상태에서 Wayland와 XWayland의 비교는 아직 하지 않았다.
