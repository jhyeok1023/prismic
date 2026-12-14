use std::io;
use std::time::Duration;

use prismic_sdl_native::NativeInputSource;

use crate::mapper::{KeyBinding, LaneEvent};
use crate::wayland::WaylandKeyboard;
use crate::x11::X11Keyboard;

/// 창 시스템(Wayland, X11)이 SDL 창에 보내는 키보드 입력의 바인딩. 창에 포커스가 있을 때만 키를 받는다.
/// 연결은 `listen`을 부른 입력 스레드에서 만든다.
#[derive(Clone)]
pub struct LinuxInput {
    bindings: Vec<KeyBinding>,
    source: Option<NativeInputSource>,
}

impl LinuxInput {
    /// # Errors
    ///
    /// 바인딩이 비었으면 `InvalidInput`.
    pub fn open(bindings: &[KeyBinding]) -> io::Result<Self> {
        if bindings.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no keyboard bindings",
            ));
        }
        Ok(Self {
            bindings: bindings.to_vec(),
            source: None,
        })
    }

    /// 키를 받을 창. `listen` 전에 정해야 한다.
    pub fn set_source(&mut self, source: NativeInputSource) {
        self.source = Some(source);
    }

    /// 이 스레드에서 키 입력을 받기 시작한다.
    ///
    /// # Errors
    ///
    /// `set_source`를 부르지 않았거나, 창 시스템 연결·키보드 등록이 실패하면 돌려준다.
    pub fn listen(self) -> io::Result<LinuxInputListener> {
        match self.source {
            Some(NativeInputSource::Wayland(display)) => Ok(LinuxInputListener(Backend::Wayland(
                WaylandKeyboard::listen(display, &self.bindings)?,
            ))),
            Some(NativeInputSource::X11 { window }) => Ok(LinuxInputListener(Backend::X11(
                Box::new(X11Keyboard::listen(window, &self.bindings)?),
            ))),
            None => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "no Wayland or X11 window to take keyboard input from",
            )),
        }
    }
}

/// 입력 스레드에 묶인 키보드.
pub struct LinuxInputListener(Backend);

enum Backend {
    Wayland(WaylandKeyboard),
    X11(Box<X11Keyboard>),
}

impl LinuxInputListener {
    /// 입력이 오거나 `timeout`이 지날 때까지 기다리고, 받은 레인 입력을 순서대로 `emit`에 넘긴다.
    /// `None`이면 입력이 올 때까지 기다린다. 이벤트 버퍼는 미리 잡아 두지만, 창 시스템 라이브러리가 메시지를
    /// 읽을 때 내부에서 할당한다.
    ///
    /// # Errors
    ///
    /// 연결이 끊기거나 대기가 실패하면 돌려준다. 시그널로 깨어난 경우는 에러가 아니다.
    pub fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(LaneEvent),
    ) -> io::Result<()> {
        match &mut self.0 {
            Backend::Wayland(keyboard) => keyboard.wait(timeout, emit),
            Backend::X11(keyboard) => keyboard.wait(timeout, emit),
        }
    }
}
