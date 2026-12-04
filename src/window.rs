#![forbid(unsafe_code)]

use std::time::Duration;

use prismic_gpu::{FrameStatus, ImageRgba8, PresentMode, SpriteRenderer, TextureUploader};
use prismic_render::SpriteList;
use sdl3::event::Event;
use sdl3::keyboard::Keycode;

const WINDOW_TITLE: &str = "prismic";
/// 스킨 없이 그릴 때 쓰는 좌표계 크기.
const UNSKINNED_COORDINATE_SIZE_PX: [u32; 2] = [1280, 720];
/// 창이 최소화돼 swapchain 텍스처가 없을 때 바쁜 대기를 피하려고 쉬는 시간.
const SKIPPED_FRAME_SLEEP: Duration = Duration::from_millis(10);

#[cfg(target_os = "linux")]
const HINT_VIDEO_DRIVER: &str = "SDL_VIDEO_DRIVER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowMode {
    Windowed,
    /// 보더리스 데스크톱 전체화면. 독점 모드는 Wayland에서 viewport 확대로 흉내 내므로
    /// 버퍼가 출력 크기와 달라져 컴포지터의 direct scanout을 막을 수 있어 쓰지 않는다.
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WindowSettings {
    pub mode: WindowMode,
    /// 창 모드일 때의 크기(논리 픽셀). 전체화면이면 쓰지 않는다.
    pub size_px: [u32; 2],
    pub present_mode: PresentMode,
}

/// 창에 그리는 장면.
pub(crate) trait Scene {
    /// 매 프레임 처음에 부른다. `false`면 창을 닫는다.
    fn is_running(&mut self) -> bool;

    /// swapchain 텍스처를 받은 직후에 부른다. vsync 대기가 끝난 뒤이므로 화면에 쓸 시각은 여기서 잰다.
    /// 스트리밍 텍스처(`SceneAssets::streaming_sizes_px`)는 `uploader`로 갱신한다.
    fn draw(&mut self, sprites: &mut SpriteList, uploader: &mut TextureUploader<'_>);

    /// 창이 받은 키 누름. 키 반복도 들어온다. 플레이 입력은 이 경로가 아니라 입력 스레드로 받는다.
    fn on_key_down(&mut self, _key: Keycode) {}
}

/// GPU에 올릴 이미지와 그 이미지를 쓰는 좌표계 크기.
/// 스트리밍 텍스처 `slot`의 이미지 인덱스는 `images.len() + slot`이다.
pub(crate) struct SceneAssets<'a> {
    pub images: Vec<Option<ImageRgba8<'a>>>,
    pub streaming_sizes_px: Vec<[u32; 2]>,
    pub coordinate_size_px: [u32; 2],
}

impl SceneAssets<'_> {
    pub(crate) fn empty() -> Self {
        Self {
            images: Vec::new(),
            streaming_sizes_px: Vec::new(),
            coordinate_size_px: UNSKINNED_COORDINATE_SIZE_PX,
        }
    }
}

/// 창을 띄우고 `scene`이 끝나거나 창이 닫힐 때까지 그린다.
pub(crate) fn run(
    assets: &SceneAssets<'_>,
    settings: WindowSettings,
    sprite_capacity: usize,
    scene: &mut impl Scene,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    set_hint(HINT_VIDEO_DRIVER, "wayland")?;

    let sdl = sdl3::init().map_err(|error| error.to_string())?;
    let video = sdl.video().map_err(|error| error.to_string())?;
    // high pixel density가 없으면 Wayland 컴포지터가 논리 크기 화면을 확대해서 흐려진다.
    let [width_px, height_px] = settings.size_px;
    let mut builder = video.window(WINDOW_TITLE, width_px, height_px);
    builder.high_pixel_density().vulkan();
    if settings.mode == WindowMode::Fullscreen {
        builder.fullscreen();
    }
    let window = builder.build().map_err(|error| error.to_string())?;
    // Wayland는 전체화면 전환이 비동기다. 기다리지 않으면 창 크기로 swapchain을 만든 뒤
    // 곡 시작 대기 중에 다시 만든다. 시간이 넘어도 SDL GPU가 크기 변화에 맞춰 다시 만들므로 경고만 한다.
    if settings.mode == WindowMode::Fullscreen && !window.sync() {
        log::warn!("fullscreen was not applied before creating the swapchain");
    }
    let mut renderer = SpriteRenderer::new(
        &window,
        settings.present_mode,
        &assets.images,
        &assets.streaming_sizes_px,
        assets.coordinate_size_px,
        sprite_capacity,
    )
    .map_err(|error| error.to_string())?;
    let mut sprites = renderer.new_sprite_list();
    let mut event_pump = sdl.event_pump().map_err(|error| error.to_string())?;

    'frames: loop {
        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'frames,
                Event::KeyDown {
                    keycode: Some(key), ..
                } => scene.on_key_down(key),
                _ => {}
            }
        }
        if !scene.is_running() {
            break;
        }
        match renderer.render_frame(&mut sprites, |sprites, uploader| {
            scene.draw(sprites, uploader)
        }) {
            Ok(FrameStatus::Presented) => {}
            Ok(FrameStatus::Skipped) => std::thread::sleep(SKIPPED_FRAME_SLEEP),
            Err(error) => return Err(error.to_string()),
        }
    }
    if sprites.dropped_count() > 0 {
        log::warn!(
            "dropped {} sprites because a frame exceeded {} sprites",
            sprites.dropped_count(),
            sprites.capacity()
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn set_hint(name: &str, value: &str) -> Result<(), String> {
    if sdl3::hint::set(name, value) {
        Ok(())
    } else {
        Err(format!("failed to set hint {name}={value}"))
    }
}
