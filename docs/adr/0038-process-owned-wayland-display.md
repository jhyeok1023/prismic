# 0038. wl_display는 prismic이 열어 프로세스가 끝날 때까지 들고, SDL은 그것을 가져다 쓴다

- 상태: 채택
- 날짜: 2026-12-20
- 0036의 "연결" 결정 중 wl_display 수명을 지키는 장치(`Arc` 표지, `NativeInput`의 버릴 때 대기, 필드 순서)를 대체한다. 입력 스레드가 자기 큐로 wl_keyboard를 받는 결정은 그대로다.

## 배경

0036은 SDL이 연 wl_display 위에 `Backend::from_foreign_display`로 입력 스레드의 `Connection`을 만들었다. 이 Backend가 SDL이 연결을 끊은 뒤까지 남으면 해제된 메모리를 쓴다. 0036은 `WaylandDisplay` 클론을 `Arc`로 세고 `NativeInput`을 버릴 때 클론이 다 사라질 때까지 기다리는 것으로 이를 막으려 했다. 이 장치에는 세 가지 문제가 있다.

- safe 코드가 장치를 피해 갈 수 있다(unsound). wayland-client 0.31에서 `Connection`·`EventQueue`·`ReadEventsGuard`는 Backend를 강하게 붙잡는다. 프록시가 든 `WeakBackend`도 `upgrade`할 수 있고, 모든 `Dispatch` 콜백은 클론할 수 있는 `&Connection`을 받는다. 그래서 `forbid(unsafe_code)` 크레이트가 `connect()`로 받은 것을 `WaylandDisplay`보다 오래 들고 있으면 대기 없이 해제된 wl_display를 쓴다. `NativeInput`도 창이나 비디오 서브시스템을 빌리지 않아서 SDL보다 오래 남을 수 있었다.
- Backend 수명을 세는 방법이 없다. 마지막 Backend를 버릴 때 `ConnectionState::drop`이 `wl_event_queue_destroy`(display 뮤텍스를 잡는다)를 부른다. `Weak`의 강한 참조 수는 이 drop보다 먼저 0이 되고, 프록시 `ObjectData`에 표지를 넣어도 큐를 지우기 전에 풀린다. 어느 쪽이든 다른 스레드에서 버릴 때 경합이 남는다.
- 메인 스레드가 패닉하면 되감기 중 `NativeInput`이 앱보다 먼저 버려지고, 앱 안의 입력 스레드가 쥔 클론을 끝없이 기다린다.

확인한 사실(SDL 3.4.22):

- SDL은 창을 지울 때가 아니라 비디오 서브시스템을 끝낼 때(`Wayland_DeleteDevice`) wl_display를 끊는다.
- 비디오를 초기화하기 전에 `SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`를 정하면 SDL은 그 wl_display를 쓰고 `display_externally_owned`로 표시해 끊지 않는다. 초기화 뒤에 정하면 무시한다.

| 선택지 | 건전성 | 비용 |
|---|---|---|
| `unsafe fn connect` | 호출자에게 책임을 넘긴다 | 호출자 `prismic-input`이 `forbid(unsafe_code)`라 부를 수 없다 |
| 클로저 안에서만 `&Connection` 빌려주기 | 클로저가 Backend를 클론해 빼낼 수 있다 | - |
| Wayland 입력 루프 전체를 `prismic-sdl-native`로 옮기기 | 건전하다 | 코드 이동이 크고, 버릴 때 대기(패닉 시 멈춤)가 남는다 |
| **prismic이 wl_display를 열어 프로세스 내내 들고, SDL이 가져다 쓰기** | 건전하다. wl_display가 끊기지 않으므로 Backend가 언제 버려져도 된다 | 연결 하나를 프로세스가 끝날 때까지 놓지 않는다 |

## 결정

- `prismic_sdl_native::share_wayland_display()`가 `Connection::connect_to_env()`로 컴포지터에 접속해 `static OnceLock<Connection>`에 넣고, 그 wl_display를 SDL 전역 속성에 넣는다. static은 버려지지 않으므로 연결은 프로세스가 끝날 때 운영체제가 닫는다.
- `window::run`은 `sdl3::init()` 뒤, `sdl.video()` 전에 이것을 부른다. XWayland 설정(`xwayland`)이면 부르지 않는다.
- 접속이나 속성 설정이 실패하면 경고만 남긴다. SDL은 스스로 접속하고, 그 wl_display는 SDL이 끊으므로 쓰지 않는다.
- `prismic_sdl_native::input_source(&Window)`가 창의 `SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER`를 공유 연결의 wl_display와 비교한다. 같으면 `Wayland`, 다르면 경고하고 `None`, 없으면 X11 창 번호를 본다. `Gpu`는 창을 만들 때 이 값을 한 번 구해 둔다. `NativeInput` 타입과 버릴 때 대기는 없앴다.
- `WaylandDisplay`는 공유 연결을 가리키는 `Copy` 표지다. `connect()`는 같은 wl_display 위에 `from_foreign_display`로 Backend를 새로 만든다. libwayland 큐를 입력 스레드마다 따로 두려는 것이다. 공유 `Connection`을 그대로 클론하면 큐 하나를 여러 스레드가 디스패치해서, 한 스레드가 다른 스레드의 이벤트를 소켓에서 가져가 그 스레드의 poll이 깨지 않을 수 있다.

## 결과

- `connect()`로 받은 것을 얼마나 오래 들든, 어느 스레드에서 버리든 해제된 wl_display를 쓰지 않는다. 입력 쪽 구조체의 필드 순서에 기대지 않는다.
- 아무것도 기다리지 않으므로 메인 스레드가 패닉해도 되감기가 멈추지 않는다. SDL 비디오가 끝난 뒤 남은 입력 스레드는 살아 있는 wl_display에서 leave를 받을 뿐이다.
- `App::close`는 이제 건전성 장치가 아니다. 창을 닫기 전에 플레이 입력 스레드를 끝내는 정리 순서로 남는다.
- 공유에 실패한 Wayland 창에서는 키보드 플레이를 시작하지 않는다. 곡 로드가 "no Wayland or X11 connection" 에러로 끝나고 선곡으로 돌아간다. 오토플레이는 키보드를 쓰지 않으므로 그대로 된다.
- 바꿀 수 있는 조건: SDL이 wl_display 수명을 안전하게 공유하는 API를 내거나, 입력을 SDL 밖에서 받지 않게 되면 다시 검토한다.
