use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::PWSTR;

use crate::com::ComApartment;
use crate::wasapi::OutputError;

/// WASAPI 출력 장치(활성 렌더 엔드포인트).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OutputDevice {
    /// `StreamOptions::target_device`에 넘기는 값(엔드포인트 ID). 재부팅해도 유지된다.
    pub node_name: String,
    /// 사람이 읽는 이름(`PKEY_Device_FriendlyName`). 없으면 `node_name`과 같다.
    pub description: String,
}

/// 지금 활성인 출력 장치를 `description` 순으로 돌려준다.
/// 호출 스레드의 COM 아파트 설정과 부딪히지 않도록 MTA 임시 스레드에서 열거한다.
///
/// # Errors
///
/// 장치 열거자를 만들거나 엔드포인트 목록을 읽지 못하면 에러를 돌려준다.
pub fn list_output_devices() -> Result<Vec<OutputDevice>, OutputError> {
    std::thread::Builder::new()
        .name("wasapi devices".into())
        .spawn(|| {
            let _com = ComApartment::enter().map_err(windows_error("CoInitializeEx"))?;
            enumerate()
        })
        .map_err(OutputError::Thread)?
        .join()
        .unwrap_or(Err(OutputError::ThreadStopped))
}

fn windows_error(context: &'static str) -> impl FnOnce(windows::core::Error) -> OutputError {
    move |error| OutputError::Windows { context, error }
}

fn enumerate() -> Result<Vec<OutputDevice>, OutputError> {
    // SAFETY: COM이 초기화된 스레드에서 COM 메서드만 부른다.
    let mut devices = unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(windows_error("IMMDeviceEnumerator"))?;
        let collection = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(windows_error("EnumAudioEndpoints"))?;
        let count = collection
            .GetCount()
            .map_err(windows_error("IMMDeviceCollection::GetCount"))?;
        let mut devices = Vec::new();
        for index in 0..count {
            match collection.Item(index).and_then(|device| describe(&device)) {
                Ok(device) => devices.push(device),
                Err(error) => log::warn!("skipping output device {index}: {error}"),
            }
        }
        devices
    };
    devices.sort_by(|a, b| a.description.cmp(&b.description));
    Ok(devices)
}

/// # Safety
///
/// COM이 초기화된 스레드에서 불러야 한다.
unsafe fn describe(device: &IMMDevice) -> windows::core::Result<OutputDevice> {
    // SAFETY: COM 메서드 호출이다. 돌려받은 문자열은 take_co_string이 해제한다.
    unsafe {
        let node_name = take_co_string(device.GetId()?);
        let description = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
            .and_then(|value| PropVariantToStringAlloc(&value))
            .map(|name| take_co_string(name))
            .ok()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| node_name.clone());
        Ok(OutputDevice {
            node_name,
            description,
        })
    }
}

/// # Safety
///
/// `text`는 CoTaskMemAlloc으로 할당된 NUL 종료 문자열이어야 한다. 이 함수가 해제한다.
unsafe fn take_co_string(text: PWSTR) -> String {
    // SAFETY: 호출자가 약속한 대로 유효한 NUL 종료 문자열이고, 읽은 뒤 한 번만 해제한다.
    unsafe {
        let value = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        value
    }
}
