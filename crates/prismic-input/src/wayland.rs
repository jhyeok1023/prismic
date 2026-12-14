use std::io;
use std::time::Duration;

use prismic_sdl_native::WaylandDisplay;
use rustix::event::{PollFd, PollFlags, Timespec};
use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::{self, KeyState, WlKeyboard};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::{Connection, Dispatch, DispatchError, EventQueue, Proxy, QueueHandle, WEnum};

use crate::key::Key;
use crate::mapper::{KeyBinding, LaneEvent, LaneMapper};
use crate::timestamp::{EventClock, monotonic_now_ns};

const WL_SEAT_INTERFACE: &str = "wl_seat";
/// wl_keyboard v10부터 키 반복을 `repeated` 상태로 보낸다. 반복은 새 입력이 아니므로 그 전 버전으로 묶는다.
const MAX_SEAT_VERSION: u32 = 9;
const SEAT_RELEASE_SINCE: u32 = 5;
const KEYBOARD_RELEASE_SINCE: u32 = 3;
/// 한 번 디스패치에서 나오는 레인 입력을 담을 칸. 넘치면 Vec이 늘어난다(할당).
const EVENT_BUFFER_CAPACITY: usize = 64;
const KEY_CODE_BYTES: usize = 4;

struct Seat {
    seat: WlSeat,
    keyboard: Option<WlKeyboard>,
}

struct State {
    seats: Vec<Seat>,
    mapper: LaneMapper,
    clock: EventClock,
    /// 이번 디스패치의 이벤트를 읽은 시각.
    read_ns: i64,
    events: Vec<LaneEvent>,
}

impl State {
    fn release_all(&mut self, seat: usize, time_ns: i64) {
        for binding in 0..self.mapper.bindings().len() {
            if let Some(event) = self.mapper.set(seat, binding, false, time_ns) {
                self.events.push(event);
            }
        }
    }

    /// `keys`는 wl_keyboard.enter의 눌린 키 배열(네이티브 엔디언 u32 evdev 코드)이다.
    fn sync_pressed(&mut self, seat: usize, keys: &[u8], time_ns: i64) {
        for binding in 0..self.mapper.bindings().len() {
            let code = u32::from(self.mapper.bindings()[binding].key.evdev_code());
            let pressed = keys
                .as_chunks::<KEY_CODE_BYTES>()
                .0
                .iter()
                .any(|bytes| u32::from_ne_bytes(*bytes) == code);
            if let Some(event) = self.mapper.set(seat, binding, pressed, time_ns) {
                self.events.push(event);
            }
        }
    }
}

/// SDL 창의 Wayland 연결을 같이 쓰되 자기 이벤트 큐로 키보드를 받는다. 창에 포커스가 있을 때만 키가 온다.
pub(crate) struct WaylandKeyboard {
    state: State,
    queue: EventQueue<State>,
    connection: Connection,
    // Connection과 거기서 만든 객체가 모두 사라진 뒤에 놓아야 하므로 마지막 필드다(필드는 선언 순서로 버려진다).
    _display: WaylandDisplay,
}

impl WaylandKeyboard {
    pub(crate) fn listen(display: WaylandDisplay, bindings: &[KeyBinding]) -> io::Result<Self> {
        let connection = display.connect();
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(io::Error::other)?;
        let handle = queue.handle();
        let mut seats = Vec::new();
        globals.contents().with_list(|list| {
            for global in list
                .iter()
                .filter(|global| global.interface == WL_SEAT_INTERFACE)
            {
                let seat = globals.registry().bind::<WlSeat, _, _>(
                    global.name,
                    global.version.min(MAX_SEAT_VERSION),
                    &handle,
                    seats.len(),
                );
                seats.push(Seat {
                    seat,
                    keyboard: None,
                });
            }
        });
        if seats.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the Wayland compositor has no seat",
            ));
        }
        let mut state = State {
            mapper: LaneMapper::new(bindings, seats.len()),
            seats,
            clock: EventClock::default(),
            read_ns: monotonic_now_ns(),
            events: Vec::with_capacity(EVENT_BUFFER_CAPACITY),
        };
        // 첫 왕복은 seat 능력을, 둘째는 키보드의 enter(이미 포커스면 눌린 키)를 받는다.
        // 열 때 이미 누르고 있는 키는 enter로 상태만 맞추고 누름으로 내지 않는다.
        for _ in 0..2 {
            queue.roundtrip(&mut state).map_err(dispatch_error)?;
        }
        state.events.clear();
        let keyboards = state
            .seats
            .iter()
            .filter(|seat| seat.keyboard.is_some())
            .count();
        log::info!(
            "wayland keyboard: {keyboards} of {} seats",
            state.seats.len()
        );
        Ok(Self {
            state,
            queue,
            connection,
            _display: display,
        })
    }

    pub(crate) fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(LaneEvent),
    ) -> io::Result<()> {
        // SDL 메인 스레드가 소켓을 먼저 읽으면 우리 이벤트가 큐에만 쌓여 있고 fd는 비어 있다.
        self.dispatch(monotonic_now_ns())?;
        if self.state.events.is_empty() {
            self.read(timeout)?;
        }
        for event in self.state.events.drain(..) {
            emit(event);
        }
        Ok(())
    }

    fn read(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        let Some(guard) = self.queue.prepare_read() else {
            return self.dispatch(monotonic_now_ns());
        };
        // 읽기를 준비한 채 기다리는 동안 SDL 메인 스레드의 wl_display_read_events는 우리가 읽거나 취소할 때까지
        // 막힌다. SDL 3.4 Wayland_PumpEvents는 fd를 읽을 수 있을 때만(타임아웃 0) 읽으므로, 그때는 같은 데이터로
        // 이 poll도 바로 깨어나 막히는 시간은 스레드가 깨어나는 시간뿐이다.
        let timeout = timeout.map(|timeout| Timespec {
            tv_sec: timeout.as_secs() as _,
            tv_nsec: timeout.subsec_nanos() as _,
        });
        let mut fds = [PollFd::from_borrowed_fd(
            guard.connection_fd(),
            PollFlags::IN,
        )];
        match rustix::event::poll(&mut fds, timeout.as_ref()) {
            Ok(0) | Err(rustix::io::Errno::INTR) => return Ok(()),
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        let read_ns = monotonic_now_ns();
        match guard.read() {
            Ok(_) => {}
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(wayland_error(error)),
        }
        self.dispatch(read_ns)
    }

    fn dispatch(&mut self, read_ns: i64) -> io::Result<()> {
        self.state.read_ns = read_ns;
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(dispatch_error)?;
        // 디스패치 중에 보낸 요청(get_keyboard, release)을 내보낸다.
        match self.connection.flush() {
            Ok(()) => Ok(()),
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(wayland_error(error)),
        }
    }
}

impl Drop for WaylandKeyboard {
    fn drop(&mut self) {
        // 프록시를 지우기 전에 컴포지터가 이벤트를 그만 보내게 한다.
        for seat in &mut self.state.seats {
            if let Some(keyboard) = seat.keyboard.take()
                && keyboard.version() >= KEYBOARD_RELEASE_SINCE
            {
                keyboard.release();
            }
            if seat.seat.version() >= SEAT_RELEASE_SINCE {
                seat.seat.release();
            }
        }
        if let Err(error) = self.connection.flush() {
            log::warn!("wayland keyboard: {error}");
        }
    }
}

fn wayland_error(error: WaylandError) -> io::Error {
    match error {
        WaylandError::Io(error) => error,
        WaylandError::Protocol(error) => io::Error::other(error.to_string()),
    }
}

fn dispatch_error(error: DispatchError) -> io::Error {
    match error {
        DispatchError::Backend(error) => wayland_error(error),
        DispatchError::BadMessage { .. } => io::Error::other(error.to_string()),
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    // 플레이 중에 새로 생긴 seat는 받지 않는다.
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, usize> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        index: &usize,
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let index = *index;
        let has_keyboard = capabilities.contains(Capability::Keyboard);
        let slot = &mut state.seats[index];
        if has_keyboard && slot.keyboard.is_none() {
            slot.keyboard = Some(seat.get_keyboard(handle, index));
        } else if !has_keyboard && let Some(keyboard) = slot.keyboard.take() {
            if keyboard.version() >= KEYBOARD_RELEASE_SINCE {
                keyboard.release();
            }
            state.release_all(index, state.read_ns);
        }
    }
}

impl Dispatch<WlKeyboard, usize> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        seat: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let seat = *seat;
        match event {
            // 물리 키 위치(evdev 코드)로 바인딩하므로 키맵은 쓰지 않는다. fd는 여기서 버려져 닫힌다.
            wl_keyboard::Event::Keymap { .. } => {}
            wl_keyboard::Event::Enter { keys, .. } => {
                state.sync_pressed(seat, &keys, state.read_ns);
            }
            // 포커스를 잃으면 키를 뗀 것으로 본다. 뗀 이벤트는 다른 창으로 가므로 오지 않는다.
            wl_keyboard::Event::Leave { .. } => state.release_all(seat, state.read_ns),
            wl_keyboard::Event::Key {
                time,
                key,
                state: WEnum::Value(key_state),
                ..
            } => {
                let pressed = match key_state {
                    KeyState::Pressed => true,
                    KeyState::Released => false,
                    _ => return,
                };
                let Some(key) = Key::from_evdev_code(key) else {
                    return;
                };
                let time_ns = state.clock.time_ns(state.read_ns, time);
                if let Some(event) = state.mapper.key(seat, key, pressed, time_ns) {
                    state.events.push(event);
                }
            }
            _ => {}
        }
    }
}
