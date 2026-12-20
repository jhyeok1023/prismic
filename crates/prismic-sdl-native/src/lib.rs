#![cfg(target_os = "linux")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::OnceLock;

use sdl3::sys::properties::{
    SDL_GetGlobalProperties, SDL_GetNumberProperty, SDL_GetPointerProperty, SDL_SetPointerProperty,
};
use sdl3::sys::video::{
    SDL_GetWindowProperties, SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
    SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER, SDL_PROP_WINDOW_X11_WINDOW_NUMBER,
};
use sdl3::video::Window;
use wayland_backend::sys::client::Backend;
use wayland_client::Connection;

// SDL과 같이 쓰는 wl_display의 주인. static은 버려지지 않으므로 프로세스가 끝날 때까지 연결을 끊지 않는다.
// 그래서 이 연결 위에 만든 Backend는 언제 버려지든 살아 있는 wl_display를 쓴다(docs/adr/0038-process-owned-wayland-display.md).
static SHARED_WAYLAND: OnceLock<Connection> = OnceLock::new();

/// 플레이 입력을 받을 창 시스템 연결. 창에 포커스가 있을 때만 키를 받는다.
#[derive(Clone)]
pub enum NativeInputSource {
    Wayland(WaylandDisplay),
    /// SDL 창의 X11 창 번호. X 서버에는 `DISPLAY`로 따로 접속한다.
    X11 {
        window: u32,
    },
}

/// SDL 창이 쓰는 Wayland 연결. 프로세스가 끝날 때까지 끊기지 않으므로 언제 버려도 된다.
#[derive(Clone, Copy)]
pub struct WaylandDisplay {
    shared: &'static Connection,
}

impl WaylandDisplay {
    /// 같은 wl_display 위에 자기 이벤트 큐를 가진 새 `Connection`을 만든다. SDL의 이벤트 처리와 섞이지 않는다.
    pub fn connect(&self) -> Connection {
        // 공유 Connection을 복제하지 않고 Backend를 새로 만드는 것은 libwayland 큐를 입력 스레드마다 따로 두려는 것이다.
        // 큐를 같이 쓰면 한 스레드의 디스패치가 다른 스레드 이벤트를 소켓에서 가져가 그 스레드의 poll이 깨지 않는다.
        let display = self.shared.backend().display_ptr();
        // SAFETY: display는 `SHARED_WAYLAND`(또는 테스트에서 누수시킨 'static Connection)가 연 연결이다.
        // 그 Connection은 버려지지 않으므로 wl_display는 이 Backend와 모든 클론보다 오래 산다.
        let backend = unsafe { Backend::from_foreign_display(display) };
        Connection::from_backend(backend)
    }
}

/// Wayland 컴포지터에 접속하고, SDL 비디오가 그 wl_display를 쓰도록 SDL 전역 속성에 넣는다.
/// SDL 비디오 서브시스템을 초기화하기 전에 불러야 한다. 그 뒤에 부르면 SDL은 자기 연결을 쓰고,
/// `input_source`는 그 창에 `None`을 준다.
///
/// # Errors
///
/// 컴포지터에 접속하지 못했거나 SDL 전역 속성을 정하지 못하면 돌려준다. 그러면 SDL이 스스로 접속한다.
pub fn share_wayland_display() -> io::Result<()> {
    let shared = match SHARED_WAYLAND.get() {
        Some(shared) => shared,
        None => {
            let connection = Connection::connect_to_env().map_err(io::Error::other)?;
            SHARED_WAYLAND.get_or_init(|| connection)
        }
    };
    set_sdl_wayland_display(shared)
}

fn set_sdl_wayland_display(shared: &'static Connection) -> io::Result<()> {
    let display = shared.backend().display_ptr();
    // SAFETY: 속성 이름은 SDL이 정한 상수다. display는 'static Connection의 연결이라 SDL이 비디오를 끝낸 뒤에도
    // 유효하다. SDL은 밖에서 받은 wl_display를 끊지 않는다(SDL 3.4 `Wayland_DeleteDevice`의 `display_externally_owned`).
    let stored = unsafe {
        SDL_SetPointerProperty(
            SDL_GetGlobalProperties(),
            SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
            display.cast(),
        )
    };
    if stored {
        Ok(())
    } else {
        Err(io::Error::other(sdl3::get_error().to_string()))
    }
}

/// 창이 받는 키를 플레이 입력으로 받을 연결. 창의 비디오 드라이버가 Wayland나 X11이 아니거나,
/// Wayland 창이 `share_wayland_display`의 연결을 쓰지 않으면 `None`이다.
pub fn input_source(window: &Window) -> Option<NativeInputSource> {
    // SAFETY: window.raw()는 살아 있는 SDL 창이고, 속성 이름은 SDL이 정한 상수다.
    // 없는 속성이면 기본값(null, 0)이 온다.
    let (window_display, x11_window) = unsafe {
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
    let source = classify(window_display, SHARED_WAYLAND.get(), x11_window);
    if source.is_none() && !window_display.is_null() {
        log::warn!("the SDL window uses its own Wayland connection; no keyboard input for play");
    }
    source
}

// SDL이 연 wl_display는 SDL이 비디오를 끝낼 때 끊으므로 쓰지 않는다.
fn classify(
    window_display: *mut c_void,
    shared: Option<&'static Connection>,
    x11_window: i64,
) -> Option<NativeInputSource> {
    if !window_display.is_null() {
        return shared
            .filter(|shared| shared.backend().display_ptr().cast::<c_void>() == window_display)
            .map(|shared| NativeInputSource::Wayland(WaylandDisplay { shared }));
    }
    match u32::try_from(x11_window) {
        Ok(window) if window != 0 => Some(NativeInputSource::X11 { window }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::UnixStream;

    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Dispatch, QueueHandle};

    use super::*;

    const WL_DISPLAY_OBJECT_ID: u32 = 1;
    const WL_DISPLAY_GET_REGISTRY_OPCODE: u32 = 1;

    struct Ignore;

    impl Dispatch<WlRegistry, ()> for Ignore {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    // 컴포지터 없이 소켓 쌍 위에 연 연결. 반대쪽 소켓으로 보낸 요청을 읽는다.
    fn leaked_connection() -> (&'static Connection, UnixStream) {
        let (client, server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        (Box::leak(Box::new(connection)), server)
    }

    fn display_ptr(connection: &Connection) -> *mut c_void {
        connection.backend().display_ptr().cast()
    }

    #[test]
    fn connect_works_after_earlier_connections_are_dropped() {
        let (shared, mut server) = leaked_connection();
        let display = WaylandDisplay { shared };
        drop(display.connect());

        let connection = display.connect();
        let queue = connection.new_event_queue::<Ignore>();
        let _registry = connection.display().get_registry(&queue.handle(), ());
        connection.flush().unwrap();
        drop(queue);
        drop(connection);

        let mut header = [0; 8];
        server.read_exact(&mut header).unwrap();
        let object_id = u32::from_ne_bytes(header[..4].try_into().unwrap());
        let size_and_opcode = u32::from_ne_bytes(header[4..].try_into().unwrap());
        assert_eq!(object_id, WL_DISPLAY_OBJECT_ID);
        assert_eq!(size_and_opcode & 0xffff, WL_DISPLAY_GET_REGISTRY_OPCODE);
    }

    #[test]
    fn classify_uses_the_shared_wayland_display() {
        let (shared, _server) = leaked_connection();
        let source = classify(display_ptr(shared), Some(shared), 0);
        assert!(matches!(source, Some(NativeInputSource::Wayland(_))));
    }

    #[test]
    fn classify_rejects_a_wayland_display_sdl_opened() {
        let (shared, _server) = leaked_connection();
        let (other, _other_server) = leaked_connection();
        assert!(classify(display_ptr(other), Some(shared), 0).is_none());
        assert!(classify(display_ptr(other), None, 0).is_none());
    }

    #[test]
    fn classify_falls_back_to_the_x11_window() {
        assert!(matches!(
            classify(ptr::null_mut(), None, 7),
            Some(NativeInputSource::X11 { window: 7 })
        ));
        assert!(classify(ptr::null_mut(), None, 0).is_none());
        assert!(classify(ptr::null_mut(), None, -1).is_none());
    }

    #[test]
    fn sdl_global_property_holds_the_shared_display() {
        let (shared, _server) = leaked_connection();
        set_sdl_wayland_display(shared).unwrap();
        // SAFETY: 속성 이름은 SDL이 정한 상수다. 없는 속성이면 null이 온다.
        let stored = unsafe {
            SDL_GetPointerProperty(
                SDL_GetGlobalProperties(),
                SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
                ptr::null_mut(),
            )
        };
        assert_eq!(stored, display_ptr(shared));
    }
}
