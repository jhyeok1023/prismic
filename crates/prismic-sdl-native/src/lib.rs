#![cfg(target_os = "linux")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sdl3::sys::properties::{SDL_GetNumberProperty, SDL_GetPointerProperty};
use sdl3::sys::video::{
    SDL_GetWindowProperties, SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER,
    SDL_PROP_WINDOW_X11_WINDOW_NUMBER,
};
use sdl3::video::Window;
use wayland_backend::sys::client::Backend;
use wayland_client::Connection;

const RELEASE_POLL_INTERVAL: Duration = Duration::from_millis(5);
const RELEASE_WARN_INTERVAL: Duration = Duration::from_secs(1);

/// 플레이 입력을 받을 창 시스템 연결. 창에 포커스가 있을 때만 키를 받는다.
#[derive(Clone)]
pub enum NativeInputSource {
    Wayland(WaylandDisplay),
    /// SDL 창의 X11 창 번호. X 서버에는 `DISPLAY`로 따로 접속한다.
    X11 {
        window: u32,
    },
}

/// SDL이 연 Wayland 연결. 이 값(클론 포함)이 하나라도 남아 있으면 `NativeInput`을 버릴 때 기다린다.
#[derive(Clone)]
pub struct WaylandDisplay {
    display: DisplayPtr,
    _alive: Arc<()>,
}

#[derive(Clone, Copy)]
struct DisplayPtr(*mut c_void);

// SAFETY: libwayland의 wl_display는 여러 스레드에서 쓸 수 있다. 스레드마다 다른 이벤트 큐를 쓰는 것이
// libwayland가 정한 다중 스레드 사용법이고, `connect`가 만드는 Backend는 자기 큐를 따로 만든다.
unsafe impl Send for DisplayPtr {}
// SAFETY: 위와 같다. 포인터 값만 읽는다.
unsafe impl Sync for DisplayPtr {}

impl WaylandDisplay {
    /// SDL 연결 위에 자기 이벤트 큐를 가진 새 `Connection`을 만든다. SDL의 이벤트 처리와 섞이지 않는다.
    ///
    /// 돌려받은 `Connection`과 거기서 만든 객체(이벤트 큐, 프록시)는 모두 이 `WaylandDisplay`보다 먼저 버려야 한다.
    pub fn connect(&self) -> Connection {
        // SAFETY: display는 SDL 창이 살아 있는 동안 유효하다. `NativeInput`은 창보다 먼저 버려지고,
        // 버려질 때 모든 `WaylandDisplay` 클론이 사라질 때까지 기다린다. 호출자는 문서대로 Connection을
        // 이 값보다 먼저 버리므로 Backend가 display보다 오래 살지 않는다. 남의 연결로 만든 Backend는
        // 버릴 때 연결을 끊지 않는다.
        let backend = unsafe { Backend::from_foreign_display(self.display.0.cast()) };
        Connection::from_backend(backend)
    }
}

/// SDL 창에서 꺼낸 입력 연결의 소유자. SDL 창보다 먼저 버려야 한다.
pub struct NativeInput {
    source: Option<NativeInputSource>,
    alive: Arc<()>,
}

impl NativeInput {
    /// 창의 비디오 드라이버가 Wayland나 X11이 아니면 `source`가 `None`이다.
    pub fn new(window: &Window) -> Self {
        let alive = Arc::new(());
        // SAFETY: window.raw()는 살아 있는 SDL 창이고, 속성 ID와 이름 상수는 SDL이 정한 값이다.
        // 없는 속성이면 기본값(null, 0)이 온다.
        let (display, x11_window) = unsafe {
            let properties = SDL_GetWindowProperties(window.raw());
            (
                SDL_GetPointerProperty(
                    properties,
                    SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER,
                    ptr::null_mut(),
                ),
                SDL_GetNumberProperty(properties, SDL_PROP_WINDOW_X11_WINDOW_NUMBER, 0),
            )
        };
        let source = if !display.is_null() {
            Some(NativeInputSource::Wayland(WaylandDisplay {
                display: DisplayPtr(display),
                _alive: Arc::clone(&alive),
            }))
        } else if let Ok(window) = u32::try_from(x11_window)
            && window != 0
        {
            Some(NativeInputSource::X11 { window })
        } else {
            None
        };
        Self { source, alive }
    }

    pub fn source(&self) -> Option<NativeInputSource> {
        self.source.clone()
    }
}

impl Drop for NativeInput {
    fn drop(&mut self) {
        self.source = None;
        // 남은 클론이 SDL이 끊은 wl_display를 쓰면 해제된 메모리를 건드린다. 클론은 입력 스레드가 들고
        // 플레이가 끝나면 놓으므로 기다리면 사라진다.
        let started = Instant::now();
        let mut warned_at = started;
        while Arc::strong_count(&self.alive) > 1 {
            if warned_at.elapsed() >= RELEASE_WARN_INTERVAL {
                log::warn!(
                    "waiting {:.1} s for the play input to release the Wayland connection",
                    started.elapsed().as_secs_f64()
                );
                warned_at = Instant::now();
            }
            std::thread::sleep(RELEASE_POLL_INTERVAL);
        }
    }
}
