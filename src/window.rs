#![forbid(unsafe_code)]

use sdl3::event::Event;
use sdl3::pixels::Color;

const WINDOW_TITLE: &str = "prismic";
const WINDOW_WIDTH_PX: u32 = 1280;
const WINDOW_HEIGHT_PX: u32 = 720;
const CLEAR_COLOR: Color = Color::RGB(0, 0, 0);

const HINT_VIDEO_DRIVER: &str = "SDL_VIDEO_DRIVER";
const HINT_RENDER_VSYNC: &str = "SDL_RENDER_VSYNC";

/// 창을 띄우고 닫힐 때까지 프레임마다 `on_frame`을 호출한다. `on_frame`이 `false`를 반환하면 종료한다.
///
/// 렌더러 vsync가 켜져 있어 `present`가 모니터 주사율에 맞춰 블록한다.
pub(crate) fn run(mut on_frame: impl FnMut() -> bool) -> Result<(), String> {
    // 렌더러 vsync는 sdl3 0.23의 안전한 API로 켤 수 없다. 렌더러 생성 시 읽는 힌트로 대신한다.
    set_hint(HINT_VIDEO_DRIVER, "wayland")?;
    set_hint(HINT_RENDER_VSYNC, "1")?;

    let sdl = sdl3::init().map_err(|error| error.to_string())?;
    let video = sdl.video().map_err(|error| error.to_string())?;
    let window = video
        .window(WINDOW_TITLE, WINDOW_WIDTH_PX, WINDOW_HEIGHT_PX)
        .position_centered()
        .build()
        .map_err(|error| error.to_string())?;
    let mut canvas = window.into_canvas();
    let mut event_pump = sdl.event_pump().map_err(|error| error.to_string())?;

    'frames: loop {
        for event in event_pump.poll_iter() {
            if matches!(event, Event::Quit { .. }) {
                break 'frames;
            }
        }
        if !on_frame() {
            break;
        }
        canvas.set_draw_color(CLEAR_COLOR);
        canvas.clear();
        if !canvas.present() {
            return Err(format!("present failed: {}", sdl3::get_error()));
        }
    }
    Ok(())
}

fn set_hint(name: &str, value: &str) -> Result<(), String> {
    if sdl3::hint::set(name, value) {
        Ok(())
    } else {
        Err(format!("failed to set hint {name}={value}"))
    }
}
