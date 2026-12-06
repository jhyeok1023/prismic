use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use input_linux::{EvdevHandle, EventKind};
use rustix::event::{Timespec, epoll};
use rustix::fs::{Mode, OFlags};

use crate::key::Key;
use crate::mapper::{KeyBinding, LaneEvent, LaneMapper};

const INPUT_DIR: &str = "/dev/input";
const EVENT_DEVICE_PREFIX: &str = "event";
const KEY_BITMASK_BYTES: usize = input_linux::sys::KEY_CNT as usize / 8;
/// 한 번의 read로 받을 최대 이벤트 수. 커널 버퍼에 더 있으면 다음 read로 받는다.
const READ_BATCH_EVENTS: usize = 64;
const MAX_READY_DEVICES: usize = 16;
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const NANOS_PER_MICRO: i64 = 1_000;

#[derive(Debug)]
pub enum OpenError {
    Io(io::Error),
    /// 바인딩한 키를 가진 장치를 하나도 열지 못했다. `permission_denied`는 권한이 없어 열지 못한 장치 수다.
    NoKeyboard {
        permission_denied: usize,
    },
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "failed to set up evdev input: {error}"),
            Self::NoKeyboard { permission_denied } => write!(
                f,
                "no readable keyboard under {INPUT_DIR} ({permission_denied} devices denied; add the user to the `input` group or install a udev rule)"
            ),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

struct Device {
    handle: EvdevHandle<OwnedFd>,
    path: PathBuf,
    /// SYN_DROPPED 뒤 다음 SYN_REPORT까지는 이벤트를 버리고 키 상태를 다시 읽어야 한다.
    dropping: bool,
    closed: bool,
}

/// evdev 키보드 입력. 이벤트 시각은 CLOCK_MONOTONIC이다.
/// 창 포커스와 상관없이 입력을 받고, 장치를 grab하지 않는다.
pub struct EvdevInput {
    epoll: OwnedFd,
    devices: Vec<Device>,
    mapper: LaneMapper,
    raw_events: Vec<libc::input_event>,
    key_state: [u8; KEY_BITMASK_BYTES],
}

impl EvdevInput {
    /// `bindings`의 키를 하나라도 가진 `/dev/input/event*` 장치를 모두 연다.
    ///
    /// # Errors
    ///
    /// epoll을 만들지 못하면 `OpenError::Io`, 열 수 있는 장치가 없으면 `OpenError::NoKeyboard`.
    pub fn open(bindings: &[KeyBinding]) -> Result<Self, OpenError> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(INPUT_DIR)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(EVENT_DEVICE_PREFIX))
            })
            .collect();
        paths.sort();

        let epoll = epoll::create(epoll::CreateFlags::CLOEXEC).map_err(io::Error::from)?;
        let mut devices = Vec::new();
        let mut permission_denied = 0;
        for path in paths {
            match open_device(&path, bindings) {
                Ok(Some(handle)) => {
                    epoll::add(
                        &epoll,
                        &handle,
                        epoll::EventData::new_u64(devices.len() as u64),
                        epoll::EventFlags::IN,
                    )
                    .map_err(io::Error::from)?;
                    // 입력이 안 먹는다는 신고에서 어느 장치가 열렸는지 가리려면 이름이 필요하다.
                    let name = handle
                        .device_name()
                        .map(|raw| {
                            String::from_utf8_lossy(&raw)
                                .trim_end_matches('\0')
                                .to_owned()
                        })
                        .unwrap_or_else(|error| format!("(name unavailable: {error})"));
                    log::info!("evdev keyboard: {} ({name})", path.display());
                    devices.push(Device {
                        handle,
                        path,
                        dropping: false,
                        closed: false,
                    });
                }
                Ok(None) => {}
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    permission_denied += 1;
                }
                Err(error) => log::warn!("{}: {error}", path.display()),
            }
        }
        if devices.is_empty() {
            return Err(OpenError::NoKeyboard { permission_denied });
        }
        let mapper = LaneMapper::new(bindings, devices.len());
        let mut input = Self {
            epoll,
            devices,
            mapper,
            raw_events: vec![zeroed_input_event(); READ_BATCH_EVENTS],
            key_state: [0; KEY_BITMASK_BYTES],
        };
        // 이미 누르고 있는 키를 누름으로 보지 않도록 열 때의 상태를 기준으로 삼는다.
        for device in 0..input.devices.len() {
            input.resync(device, 0, &mut |_| {});
        }
        Ok(input)
    }

    /// 입력 스레드에서 받을 준비를 한다. evdev는 스레드에 묶이지 않으므로 그대로 돌려준다.
    ///
    /// # Errors
    ///
    /// 실패하지 않는다. Windows 구현과 시그니처를 맞춘 것이다.
    pub fn listen(self) -> io::Result<Self> {
        Ok(self)
    }

    /// 입력이 오거나 `timeout`이 지날 때까지 기다리고, 받은 레인 입력을 시각순으로 `emit`에 넘긴다.
    /// `None`이면 입력이 올 때까지 기다린다. 할당하지 않는다.
    ///
    /// # Errors
    ///
    /// epoll 대기가 실패하면 돌려준다. 시그널로 깨어난 경우는 에러가 아니다.
    pub fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(LaneEvent),
    ) -> io::Result<()> {
        let timeout = timeout.map(|timeout| Timespec {
            tv_sec: timeout.as_secs() as _,
            tv_nsec: timeout.subsec_nanos() as _,
        });
        // epoll::Event는 포인터 union을 담아 Send가 아니므로 구조체에 두지 않고 스택에 잡는다.
        let mut ready = [epoll::Event {
            flags: epoll::EventFlags::empty(),
            data: epoll::EventData::new_u64(0),
        }; MAX_READY_DEVICES];
        let ready_count = match epoll::wait(&self.epoll, &mut ready, timeout.as_ref()) {
            Ok(count) => count,
            Err(rustix::io::Errno::INTR) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for event in &ready[..ready_count] {
            self.drain(event.data.u64() as usize, emit);
        }
        Ok(())
    }

    fn drain(&mut self, device: usize, emit: &mut impl FnMut(LaneEvent)) {
        loop {
            let read = self.devices[device].handle.read(&mut self.raw_events);
            let count = match read {
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    self.close(device, &error);
                    return;
                }
            };
            if count == 0 {
                return;
            }
            for index in 0..count {
                let event = self.raw_events[index];
                self.process(device, &event, emit);
            }
        }
    }

    fn process(
        &mut self,
        device: usize,
        event: &libc::input_event,
        emit: &mut impl FnMut(LaneEvent),
    ) {
        let time_ns = event.time.tv_sec * NANOS_PER_SECOND + event.time.tv_usec * NANOS_PER_MICRO;
        let kind = i32::from(event.type_);
        let code = i32::from(event.code);
        if kind == input_linux::sys::EV_SYN {
            if code == input_linux::sys::SYN_DROPPED {
                log::warn!(
                    "{}: evdev buffer overrun, resyncing key state",
                    self.devices[device].path.display()
                );
                self.devices[device].dropping = true;
            } else if code == input_linux::sys::SYN_REPORT && self.devices[device].dropping {
                self.devices[device].dropping = false;
                self.resync(device, time_ns, emit);
            }
            return;
        }
        if kind != input_linux::sys::EV_KEY || self.devices[device].dropping {
            return;
        }
        let pressed = match event.value {
            0 => false,
            1 => true,
            // 키 반복은 새 입력이 아니다.
            _ => return,
        };
        let Some(key) = Key::ALL
            .iter()
            .copied()
            .find(|key| key.evdev_key() as u16 == event.code)
        else {
            return;
        };
        if let Some(lane_event) = self.mapper.key(device, key, pressed, time_ns) {
            emit(lane_event);
        }
    }

    fn resync(&mut self, device: usize, time_ns: i64, emit: &mut impl FnMut(LaneEvent)) {
        if let Err(error) = self.devices[device].handle.key_state(&mut self.key_state) {
            log::warn!(
                "{}: failed to read key state: {error}",
                self.devices[device].path.display()
            );
            return;
        }
        for binding in 0..self.mapper.bindings().len() {
            let code = self.mapper.bindings()[binding].key.evdev_key() as usize;
            let pressed = self.key_state[code / 8] & (1 << (code % 8)) != 0;
            if let Some(lane_event) = self.mapper.set(device, binding, pressed, time_ns) {
                emit(lane_event);
            }
        }
    }

    fn close(&mut self, device: usize, error: &io::Error) {
        let device_state = &mut self.devices[device];
        if device_state.closed {
            return;
        }
        log::warn!(
            "{}: closing input device: {error}",
            device_state.path.display()
        );
        device_state.closed = true;
        if let Err(error) = epoll::delete(&self.epoll, &device_state.handle) {
            log::warn!("{}: {error}", device_state.path.display());
        }
    }
}

fn open_device(path: &Path, bindings: &[KeyBinding]) -> io::Result<Option<EvdevHandle<OwnedFd>>> {
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let handle = EvdevHandle::new(fd);
    let mut key_bits = [0u8; KEY_BITMASK_BYTES];
    if handle
        .event_bits_raw(EventKind::Key, &mut key_bits)
        .is_err()
    {
        return Ok(None);
    }
    let has_bound_key = bindings.iter().any(|binding| {
        let code = binding.key.evdev_key() as usize;
        key_bits[code / 8] & (1 << (code % 8)) != 0
    });
    if !has_bound_key {
        return Ok(None);
    }
    // 판정과 믹서 시계가 모두 MONOTONIC이라 커널이 이벤트에 찍는 시각도 맞춘다(기본값은 REALTIME).
    handle.set_clock_id(libc::CLOCK_MONOTONIC)?;
    Ok(Some(handle))
}

fn zeroed_input_event() -> libc::input_event {
    libc::input_event {
        time: libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        },
        type_: 0,
        code: 0,
        value: 0,
    }
}
