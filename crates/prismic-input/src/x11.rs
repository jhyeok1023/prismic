use std::io;
use std::os::fd::AsFd;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, KeyEventFlags, XIEventMask};
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use crate::key::Key;
use crate::mapper::{KeyBinding, LaneEvent, LaneMapper};
use crate::timestamp::{EventClock, monotonic_now_ns};

/// X 키코드는 evdev 코드 + 8이다(xf86-input-evdev·libinput 드라이버와 Xwayland 모두).
const X_KEYCODE_OFFSET: u32 = 8;
const XI_MAJOR_VERSION: u16 = 2;
const XI_MINOR_VERSION: u16 = 0;
/// 모든 키보드를 한 장치로 센다. XI2 마스터 키보드가 이미 장치를 합쳐서 준다.
const KEYBOARD_SLOT: usize = 0;
const BITS_PER_BYTE: usize = 8;

/// SDL 창에 XI2 키 이벤트를 따로 선택해 받는다. X는 여러 클라이언트가 같은 창의 키 이벤트를 선택할 수 있어
/// SDL의 키 처리와 겹치지 않는다. 창에 포커스가 있을 때만 키가 온다.
pub(crate) struct X11Keyboard {
    connection: RustConnection,
    window: Window,
    mapper: LaneMapper,
    clock: EventClock,
}

impl X11Keyboard {
    pub(crate) fn listen(window: u32, bindings: &[KeyBinding]) -> io::Result<Self> {
        let (connection, _) = x11rb::connect(None).map_err(io::Error::other)?;
        if connection
            .extension_information(xinput::X11_EXTENSION_NAME)
            .map_err(io::Error::other)?
            .is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the X server has no XInputExtension",
            ));
        }
        let version = connection
            .xinput_xi_query_version(XI_MAJOR_VERSION, XI_MINOR_VERSION)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        if version.major_version < XI_MAJOR_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the X server has no XInput 2",
            ));
        }
        connection
            .xinput_xi_select_events(
                window,
                &[xinput::EventMask {
                    deviceid: xinput::Device::ALL_MASTER.into(),
                    mask: vec![
                        XIEventMask::KEY_PRESS
                            | XIEventMask::KEY_RELEASE
                            | XIEventMask::FOCUS_IN
                            | XIEventMask::FOCUS_OUT,
                    ],
                }],
            )
            .map_err(io::Error::other)?
            .check()
            .map_err(io::Error::other)?;
        let mut keyboard = Self {
            connection,
            window,
            mapper: LaneMapper::new(bindings, 1),
            clock: EventClock::default(),
        };
        // 이미 포커스가 있으면 FocusIn이 오지 않으므로 지금 상태로 맞춘다. 이미 누른 키는 누름으로 내지 않는다.
        let focus = keyboard
            .connection
            .get_input_focus()
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        if focus.focus == window {
            keyboard.sync_pressed(0, &mut |_| {})?;
        }
        log::info!("x11 keyboard: window {window:#x}");
        Ok(keyboard)
    }

    pub(crate) fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(LaneEvent),
    ) -> io::Result<()> {
        // 연결이 이미 읽어 둔 이벤트가 있으면 fd는 비어 있을 수 있다.
        if self.drain(emit)? {
            return Ok(());
        }
        let timeout = timeout.map(|timeout| Timespec {
            tv_sec: timeout.as_secs() as _,
            tv_nsec: timeout.subsec_nanos() as _,
        });
        let mut fds = [PollFd::from_borrowed_fd(
            self.connection.stream().as_fd(),
            PollFlags::IN,
        )];
        match rustix::event::poll(&mut fds, timeout.as_ref()) {
            Ok(0) | Err(rustix::io::Errno::INTR) => return Ok(()),
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        self.drain(emit)?;
        Ok(())
    }

    /// 받은 이벤트를 모두 처리하고, 하나라도 있었는지 돌려준다.
    fn drain(&mut self, emit: &mut impl FnMut(LaneEvent)) -> io::Result<bool> {
        let mut any = false;
        loop {
            let event = self.connection.poll_for_event().map_err(io::Error::other)?;
            let Some(event) = event else {
                return Ok(any);
            };
            any = true;
            let read_ns = monotonic_now_ns();
            match event {
                Event::XinputKeyPress(event) if event.event == self.window => {
                    if !event.flags.contains(KeyEventFlags::KEY_REPEAT) {
                        self.key(event.detail, true, read_ns, event.time, emit);
                    }
                }
                Event::XinputKeyRelease(event) if event.event == self.window => {
                    self.key(event.detail, false, read_ns, event.time, emit);
                }
                Event::XinputFocusIn(event) if event.event == self.window => {
                    self.sync_pressed(read_ns, emit)?;
                }
                // 포커스를 잃으면 키를 뗀 것으로 본다. 뗀 이벤트는 다른 창으로 가므로 오지 않는다.
                Event::XinputFocusOut(event) if event.event == self.window => {
                    for binding in 0..self.mapper.bindings().len() {
                        if let Some(lane_event) =
                            self.mapper.set(KEYBOARD_SLOT, binding, false, read_ns)
                        {
                            emit(lane_event);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn key(
        &mut self,
        keycode: u32,
        pressed: bool,
        read_ns: i64,
        event_ms: u32,
        emit: &mut impl FnMut(LaneEvent),
    ) {
        let Some(key) = keycode
            .checked_sub(X_KEYCODE_OFFSET)
            .and_then(Key::from_evdev_code)
        else {
            return;
        };
        let time_ns = self.clock.time_ns(read_ns, event_ms);
        if let Some(lane_event) = self.mapper.key(KEYBOARD_SLOT, key, pressed, time_ns) {
            emit(lane_event);
        }
    }

    fn sync_pressed(&mut self, time_ns: i64, emit: &mut impl FnMut(LaneEvent)) -> io::Result<()> {
        let keymap = self
            .connection
            .query_keymap()
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        for binding in 0..self.mapper.bindings().len() {
            let keycode = (u32::from(self.mapper.bindings()[binding].key.evdev_code())
                + X_KEYCODE_OFFSET) as usize;
            let pressed =
                keymap.keys[keycode / BITS_PER_BYTE] & (1 << (keycode % BITS_PER_BYTE)) != 0;
            if let Some(lane_event) = self.mapper.set(KEYBOARD_SLOT, binding, pressed, time_ns) {
                emit(lane_event);
            }
        }
        Ok(())
    }
}
