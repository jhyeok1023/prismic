use std::marker::PhantomData;

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// 이 스레드를 MTA로 초기화하고, drop하면 해제한다. COM 객체를 모두 놓은 뒤에 drop해야 한다.
pub(crate) struct ComApartment {
    not_send: PhantomData<*const ()>,
}

impl ComApartment {
    pub(crate) fn enter() -> windows::core::Result<Self> {
        // SAFETY: 예약 인자는 None이다. 짝이 되는 CoUninitialize는 Drop에서 같은 스레드가 부른다.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self {
            not_send: PhantomData,
        })
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: enter가 성공한 같은 스레드에서만 만들어지고 `not_send`로 Send가 아니므로 같은 스레드에서 짝을 맞춘다.
        unsafe { CoUninitialize() };
    }
}
