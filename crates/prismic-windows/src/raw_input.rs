use std::io;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_FAILED};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateWaitableTimerExW, INFINITE,
    SetWaitableTimer, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, HWND_MESSAGE, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_RAWINPUT, RI_KEY_BREAK, RI_KEY_E0,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT,
};
use windows::core::{PCWSTR, w};

use crate::clock::monotonic_now_ns;

const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
const HID_USAGE_GENERIC_KEYBOARD: u16 = 0x06;
/// 확장 키(RI_KEY_E0)는 스캔코드 앞에 0xE0을 붙여 구분한다. `MapVirtualKeyW`의 `MAPVK_VSC_TO_VK_EX`와 같은 표기다.
const EXTENDED_SCANCODE_PREFIX: u16 = 0xE000;
const NANOS_PER_HNS: u128 = 100;

/// 키보드 Raw Input 한 건.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKeyEvent {
    /// 세트 1 스캔코드. 확장 키는 `0xE0xx`다.
    pub scancode: u16,
    pub pressed: bool,
    /// 메시지를 읽은 QPC 시각(ns, `monotonic_now_ns`).
    pub time_ns: i64,
}

/// 키보드 Raw Input을 받는 메시지 전용 창. 포커스와 상관없이 입력을 받는다(`RIDEV_INPUTSINK`).
///
/// WM_INPUT은 창을 만든 스레드의 메시지 큐로 오므로 `open`과 `wait`를 같은 스레드에서 불러야 한다.
/// 그래서 `Send`가 아니다. Raw Input 등록은 프로세스에 하나뿐이라 동시에 둘을 열면 나중 것만 받는다.
pub struct RawKeyboard {
    window: HWND,
    timer: HANDLE,
}

impl RawKeyboard {
    /// # Errors
    ///
    /// 창이나 타이머를 만들지 못하거나 Raw Input 등록이 실패하면 OS 에러를 돌려준다.
    pub fn open() -> io::Result<Self> {
        // SAFETY: 미리 등록된 STATIC 클래스로 부모가 HWND_MESSAGE인 창을 만든다. 실패하면 아무것도 남지 않는다.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("prismic raw input"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }?;
        // SAFETY: 이름 없는 고해상도 타이머를 만든다. 핸들은 Drop에서 닫는다.
        let timer = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        };
        let timer = match timer {
            Ok(timer) => timer,
            Err(error) => {
                // SAFETY: 위에서 만든 창이고 여기서 한 번만 파괴한다.
                let _ = unsafe { DestroyWindow(window) };
                return Err(error.into());
            }
        };
        let keyboard = Self { window, timer };
        // RIDEV_NOLEGACY는 프로세스 전체에 적용돼 SDL 창이 WM_KEYDOWN을 못 받게 되므로 쓰지 않는다.
        register(RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_KEYBOARD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: window,
        })?;
        Ok(keyboard)
    }

    /// 입력이 오거나 `timeout`이 지날 때까지 기다리고, 받은 키 입력을 순서대로 `emit`에 넘긴다.
    /// `None`이면 입력이 올 때까지 기다린다. 할당하지 않는다.
    ///
    /// # Errors
    ///
    /// 대기나 타이머 설정이 실패하면 OS 에러를 돌려준다.
    pub fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(RawKeyEvent),
    ) -> io::Result<()> {
        if self.drain(emit) || timeout == Some(Duration::ZERO) {
            return Ok(());
        }
        let wait_result = match timeout {
            None => {
                // SAFETY: 핸들 없이 메시지 큐만 기다린다.
                unsafe {
                    MsgWaitForMultipleObjectsEx(None, INFINITE, QS_RAWINPUT, MWMO_INPUTAVAILABLE)
                }
            }
            Some(timeout) => {
                // 기본 타이머 해상도(15.6ms)로는 판정 마감을 못 맞추므로 고해상도 타이머를 같이 기다린다.
                let due_hns =
                    -i64::try_from(timeout.as_nanos() / NANOS_PER_HNS).unwrap_or(i64::MAX);
                // SAFETY: open이 만든 타이머 핸들이고, 콜백 없이 상대 시각(음수)으로 한 번만 울린다.
                unsafe { SetWaitableTimer(self.timer, &due_hns, 0, None, None, false) }?;
                // SAFETY: 타이머 핸들은 self가 살아 있는 동안 유효하다.
                let result = unsafe {
                    MsgWaitForMultipleObjectsEx(
                        Some(&[self.timer]),
                        INFINITE,
                        QS_RAWINPUT,
                        MWMO_INPUTAVAILABLE,
                    )
                };
                // SAFETY: 같은 타이머 핸들이다. 입력으로 깨어났으면 남은 타이머를 끈다.
                unsafe { CancelWaitableTimer(self.timer) }?;
                result
            }
        };
        if wait_result == WAIT_FAILED {
            return Err(io::Error::last_os_error());
        }
        self.drain(emit);
        Ok(())
    }

    /// 큐에 쌓인 메시지를 모두 처리한다. 키 입력을 하나라도 넘겼으면 `true`.
    fn drain(&mut self, emit: &mut impl FnMut(RawKeyEvent)) -> bool {
        let mut emitted = false;
        let mut message = MSG::default();
        // SAFETY: 이 스레드의 큐에서 꺼낸 메시지를 같은 스레드에서 처리한다.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_INPUT
                && let Some(event) = read_key(HRAWINPUT(message.lParam.0 as _))
            {
                emit(event);
                emitted = true;
            }
            // WM_INPUT도 DefWindowProc까지 가야 시스템이 Raw Input 버퍼를 정리한다.
            // SAFETY: PeekMessageW가 채운 메시지다.
            unsafe { DispatchMessageW(&message) };
        }
        emitted
    }
}

impl Drop for RawKeyboard {
    fn drop(&mut self) {
        if let Err(error) = register(RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_KEYBOARD,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: HWND::default(),
        }) {
            log::warn!("failed to unregister raw keyboard input: {error}");
        }
        // SAFETY: open이 만든 핸들과 창이고 여기서 한 번만 닫는다. Send가 아니므로 만든 스레드에서 불린다.
        unsafe {
            if let Err(error) = CloseHandle(self.timer) {
                log::warn!("failed to close raw input timer: {error}");
            }
            if let Err(error) = DestroyWindow(self.window) {
                log::warn!("failed to destroy raw input window: {error}");
            }
        }
    }
}

fn register(device: RAWINPUTDEVICE) -> io::Result<()> {
    // SAFETY: 크기를 맞춘 구조체 하나를 넘긴다.
    unsafe { RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32) }?;
    Ok(())
}

/// 키보드가 아닌 입력이나 읽지 못한 입력은 `None`.
fn read_key(handle: HRAWINPUT) -> Option<RawKeyEvent> {
    let time_ns = monotonic_now_ns();
    let mut input = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: WM_INPUT의 lParam 핸들이고, 출력 버퍼는 size 바이트짜리 RAWINPUT이다.
    // 키보드 입력은 RAWINPUT 안에 들어가므로 넘치지 않는다.
    let read = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            Some(std::ptr::from_mut(&mut input).cast()),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || input.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    // SAFETY: dwType이 키보드이므로 keyboard 쪽 union이 채워져 있다.
    let keyboard = unsafe { input.data.keyboard };
    let flags = u32::from(keyboard.Flags);
    let mut scancode = keyboard.MakeCode;
    if flags & RI_KEY_E0 != 0 {
        scancode |= EXTENDED_SCANCODE_PREFIX;
    }
    Some(RawKeyEvent {
        scancode,
        pressed: flags & RI_KEY_BREAK == 0,
        time_ns,
    })
}

/// 스캔코드 `scancode`(확장 키는 `0xE0xx`) 키가 지금 눌려 있는지. 어느 스레드에서 불러도 된다.
pub fn is_scancode_down(scancode: u16) -> bool {
    // SAFETY: 포인터 인자가 없는 조회 함수다.
    let virtual_key = unsafe { MapVirtualKeyW(u32::from(scancode), MAPVK_VSC_TO_VK_EX) };
    if virtual_key == 0 {
        return false;
    }
    // SAFETY: 포인터 인자가 없는 조회 함수다. 최상위 비트가 지금 눌린 상태다.
    let state = unsafe { GetAsyncKeyState(virtual_key as i32) };
    state < 0
}
