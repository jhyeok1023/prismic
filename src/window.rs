#![forbid(unsafe_code)]

use std::time::Duration;

use prismic_gpu::{FrameStatus, ImageRgba8, PresentMode, SpriteRenderer, TextureUploader};
use prismic_render::SpriteList;
use sdl3::event::Event;

const WINDOW_TITLE: &str = "prismic";
const WINDOW_WIDTH_PX: u32 = 1280;
const WINDOW_HEIGHT_PX: u32 = 720;
/// 창이 최소화돼 swapchain 텍스처가 없을 때 바쁜 대기를 피하려고 쉬는 시간.
const SKIPPED_FRAME_SLEEP: Duration = Duration::from_millis(10);

#[cfg(target_os = "linux")]
const HINT_VIDEO_DRIVER: &str = "SDL_VIDEO_DRIVER";

/// 창에 그리는 장면.
pub(crate) trait Scene {
    /// 매 프레임 처음에 부른다. `false`면 창을 닫는다.
    fn is_running(&mut self) -> bool;

    /// swapchain 텍스처를 받은 직후에 부른다. vsync 대기가 끝난 뒤이므로 화면에 쓸 시각은 여기서 잰다.
    /// 스트리밍 텍스처(`SceneAssets::streaming_sizes_px`)는 `uploader`로 갱신한다.
    fn draw(&mut self, sprites: &mut SpriteList, uploader: &mut TextureUploader<'_>);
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
            coordinate_size_px: [WINDOW_WIDTH_PX, WINDOW_HEIGHT_PX],
        }
    }
}

/// 창을 띄우고 `scene`이 끝나거나 창이 닫힐 때까지 그린다.
pub(crate) fn run(
    assets: &SceneAssets<'_>,
    present_mode: PresentMode,
    sprite_capacity: usize,
    scene: &mut impl Scene,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    set_hint(HINT_VIDEO_DRIVER, "wayland")?;

    let sdl = sdl3::init().map_err(|error| error.to_string())?;
    let video = sdl.video().map_err(|error| error.to_string())?;
    // high pixel density가 없으면 Wayland 컴포지터가 논리 크기 화면을 확대해서 흐려진다.
    let window = video
        .window(WINDOW_TITLE, WINDOW_WIDTH_PX, WINDOW_HEIGHT_PX)
        .high_pixel_density()
        .vulkan()
        .build()
        .map_err(|error| error.to_string())?;
    let mut renderer = SpriteRenderer::new(
        &window,
        present_mode,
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
            if matches!(event, Event::Quit { .. }) {
                break 'frames;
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
