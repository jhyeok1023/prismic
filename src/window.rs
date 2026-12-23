#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use prismic_gpu::{
    FrameStatus, GpuError, ImageRgba8, PresentMode, ResidentTextureId, SpriteRenderer,
    TextureSetId, TextureUploader,
};
use prismic_render::SpriteList;
use sdl3::event::Event;
use sdl3::keyboard::Keycode;

const WINDOW_TITLE: &str = "prismic";
/// 스킨 없이 그릴 때 쓰는 좌표계 크기.
pub(crate) const UNSKINNED_COORDINATE_SIZE_PX: [u32; 2] = [1280, 720];
/// 창이 최소화돼 swapchain 텍스처가 없을 때 바쁜 대기를 피하려고 쉬는 시간.
const SKIPPED_FRAME_SLEEP: Duration = Duration::from_millis(10);
/// 프레임 제한 대기에서 이만큼 남으면 sleep을 멈추고 바쁜 대기로 맞춘다. sleep이 늦게 깨는 오차보다 크게 둔다.
const PACING_SPIN_MARGIN: Duration = Duration::from_millis(1);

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
    /// 프레임 사이 최소 간격. `None`이면 제한하지 않는다.
    pub min_frame_interval: Option<Duration>,
    /// Wayland 대신 x11 드라이버(XWayland)로 창을 띄운다.
    #[cfg(target_os = "linux")]
    pub xwayland: bool,
}

/// 창에 그리는 앱. 장면 전환과 텍스처 세트 관리는 앱이 맡는다.
pub(crate) trait App {
    /// 매 프레임 처음에 부른다. 텍스처 세트를 만들고 지우고 이미지를 올리는 곳이다. `false`면 창을 닫는다.
    fn update(&mut self, gpu: &mut Gpu<'_>) -> bool;

    /// 이번 프레임을 그릴 텍스처 세트. `None`이면 검은 화면이다.
    fn texture_set(&self) -> Option<TextureSetId>;

    /// swapchain 텍스처를 받은 직후에 부른다. vsync 대기가 끝난 뒤이므로 화면에 쓸 시각은 여기서 잰다.
    /// `texture_set()` 세트의 스트리밍 텍스처는 `uploader`로 갱신한다.
    /// `screen_scale`은 그 세트의 좌표 1px이 차지하는 화면 px 수다.
    fn draw(
        &mut self,
        sprites: &mut SpriteList,
        uploader: &mut TextureUploader<'_>,
        screen_scale: f32,
    );

    /// 창이 받은 키 누름. 키 반복도 들어온다. 플레이 입력은 이 경로가 아니라 입력 스레드로 받는다.
    fn on_key_down(&mut self, key: Keycode);

    /// 창이 받은 키 뗌.
    fn on_key_up(&mut self, key: Keycode);

    /// 창을 닫기 전에 부른다. 플레이 입력 스레드를 여기서 끝낸다.
    fn close(&mut self);
}

/// 창이 살아 있는 동안 유지하는 GPU 장치와 스프라이트 목록.
pub(crate) struct Gpu<'w> {
    renderer: SpriteRenderer<'w>,
    sprites: SpriteList,
    /// 앱이 세트를 고르지 않은 프레임에 쓰는 빈 세트.
    empty_set: TextureSetId,
    #[cfg(target_os = "linux")]
    input_source: Option<prismic_input::NativeInputSource>,
}

impl Gpu<'_> {
    /// 플레이 입력이 키를 받을 창. Wayland·X11이 아니거나 Wayland 연결을 공유하지 못했으면 `None`이다.
    #[cfg(target_os = "linux")]
    pub(crate) fn input_source(&self) -> Option<prismic_input::NativeInputSource> {
        self.input_source.clone()
    }

    /// 정적 이미지 칸 `image_count`개(비어 있음)와 스트리밍 텍스처를 가진 세트를 만든다.
    /// `slot`번 스트리밍 텍스처의 이미지 인덱스는 `image_count + slot`이다.
    pub(crate) fn create_texture_set(
        &mut self,
        image_count: usize,
        streaming_sizes_px: &[[u32; 2]],
        coordinate_size_px: [u32; 2],
    ) -> Result<TextureSetId, GpuError> {
        self.renderer
            .create_texture_set(image_count, streaming_sizes_px, coordinate_size_px)
    }

    pub(crate) fn upload_image(
        &mut self,
        set: TextureSetId,
        index: usize,
        image: &ImageRgba8<'_>,
    ) -> Result<(), GpuError> {
        self.renderer.upload_image(set, index, image)
    }

    pub(crate) fn upload_resident_texture(
        &mut self,
        image: &ImageRgba8<'_>,
    ) -> Result<ResidentTextureId, GpuError> {
        self.renderer.upload_resident_texture(image)
    }

    pub(crate) fn bind_resident_texture(
        &mut self,
        set: TextureSetId,
        index: usize,
        texture: ResidentTextureId,
    ) -> Result<(), GpuError> {
        self.renderer.bind_resident_texture(set, index, texture)
    }

    pub(crate) fn destroy_texture_set(&mut self, set: TextureSetId) {
        self.renderer.destroy_texture_set(set);
    }

    /// 좌표계 크기가 `coordinate_size_px`인 장면의 화면 배율. 아직 한 프레임도 그리지 않았으면 `None`이다.
    pub(crate) fn screen_scale(&self, coordinate_size_px: [u32; 2]) -> Option<f32> {
        self.renderer.screen_scale(coordinate_size_px)
    }

    /// 한 프레임에 그릴 수 있는 스프라이트 수를 `capacity` 이상으로 늘린다. 장면을 바꿀 때만 부른다.
    pub(crate) fn ensure_sprite_capacity(&mut self, capacity: usize) -> Result<(), GpuError> {
        if self.renderer.ensure_instance_capacity(capacity)? {
            self.warn_dropped_sprites();
            self.sprites = self.renderer.new_sprite_list();
        }
        Ok(())
    }

    fn warn_dropped_sprites(&self) {
        if self.sprites.dropped_count() > 0 {
            log::warn!(
                "dropped {} sprites because a frame exceeded {} sprites",
                self.sprites.dropped_count(),
                self.sprites.capacity()
            );
        }
    }
}

/// 창을 띄우고 `app`이 끝나거나 창이 닫힐 때까지 그린다. `sprite_capacity`는 처음 스프라이트 수 상한이다.
pub(crate) fn run(
    settings: WindowSettings,
    sprite_capacity: usize,
    app: &mut impl App,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    set_hint(HINT_VIDEO_DRIVER, linux_video_driver(settings.xwayland))?;

    let sdl = sdl3::init().map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    if !settings.xwayland
        && let Err(error) = prismic_sdl_native::share_wayland_display()
    {
        log::warn!("wayland: {error}; SDL connects on its own and play has no keyboard input");
    }
    let video = sdl.video().map_err(|error| error.to_string())?;
    log::info!(
        "window: SDL {}, video driver {}",
        sdl3::version::version(),
        video.current_video_driver()
    );
    // high pixel density가 없으면 Wayland 컴포지터가 논리 크기 화면을 확대해서 흐려진다.
    let [width_px, height_px] = settings.size_px;
    let mut builder = video.window(WINDOW_TITLE, width_px, height_px);
    builder.high_pixel_density().vulkan();
    if settings.mode == WindowMode::Fullscreen {
        builder.fullscreen();
    }
    let window = builder.build().map_err(|error| error.to_string())?;
    // 전체화면 전환은 비동기다(Wayland, X11 모두). 기다리지 않으면 창 크기로 swapchain을 만든 뒤
    // 곡 시작 대기 중에 다시 만든다. 시간이 넘어도 SDL GPU가 크기 변화에 맞춰 다시 만들므로 경고만 한다.
    if settings.mode == WindowMode::Fullscreen && !window.sync() {
        log::warn!("fullscreen was not applied before creating the swapchain");
    }
    let mut renderer = SpriteRenderer::new(&window, settings.present_mode, sprite_capacity)
        .map_err(|error| error.to_string())?;
    let empty_set = renderer
        .create_texture_set(0, &[], UNSKINNED_COORDINATE_SIZE_PX)
        .map_err(|error| error.to_string())?;
    let sprites = renderer.new_sprite_list();
    let mut gpu = Gpu {
        renderer,
        sprites,
        empty_set,
        #[cfg(target_os = "linux")]
        input_source: prismic_sdl_native::input_source(&window),
    };
    let mut event_pump = sdl.event_pump().map_err(|error| error.to_string())?;
    let mut pacer = settings.min_frame_interval.map(FramePacer::new);

    let result = 'frames: loop {
        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'frames Ok(()),
                Event::KeyDown {
                    keycode: Some(key), ..
                } => app.on_key_down(key),
                Event::KeyUp {
                    keycode: Some(key), ..
                } => app.on_key_up(key),
                _ => {}
            }
        }
        if !app.update(&mut gpu) {
            break Ok(());
        }
        // swapchain을 받기 전에 기다린다. 화면 시각은 `draw`에서 재므로 기다린 만큼 늦은 시각이 그대로 반영된다.
        if let Some(pacer) = &mut pacer {
            pacer.wait();
        }
        let set = app.texture_set().unwrap_or(gpu.empty_set);
        let Gpu {
            renderer, sprites, ..
        } = &mut gpu;
        match renderer.render_frame(set, sprites, |sprites, uploader, screen_scale| {
            app.draw(sprites, uploader, screen_scale)
        }) {
            Ok(FrameStatus::Presented) => {}
            Ok(FrameStatus::Skipped) => std::thread::sleep(SKIPPED_FRAME_SLEEP),
            Err(error) => break Err(error.to_string()),
        }
    };
    app.close();
    gpu.warn_dropped_sprites();
    result
}

/// 프레임 시작 간격을 `interval` 이상으로 벌린다.
struct FramePacer {
    interval: Duration,
    next_frame_at: Option<Instant>,
}

impl FramePacer {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            next_frame_at: None,
        }
    }

    fn wait(&mut self) {
        if let Some(deadline) = self.next_frame_at {
            wait_until(deadline);
        }
        let now = Instant::now();
        self.next_frame_at = Some(next_frame_at(self.next_frame_at, now, self.interval));
    }
}

/// 마감에 맞춰 시작했으면 마감 + 간격으로 이어 가서 평균 간격을 지킨다. 한 간격 넘게 늦었으면
/// 지금부터 다시 센다. 밀린 프레임을 몰아서 그리지 않으려는 것이다.
fn next_frame_at(previous: Option<Instant>, now: Instant, interval: Duration) -> Instant {
    match previous {
        Some(previous) if now < previous + interval => previous + interval,
        _ => now + interval,
    }
}

fn wait_until(deadline: Instant) {
    let now = Instant::now();
    if let Some(sleep) = deadline
        .checked_duration_since(now)
        .and_then(|remaining| remaining.checked_sub(PACING_SPIN_MARGIN))
    {
        std::thread::sleep(sleep);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

/// KWin 6.8은 화면공유 중 `wp_fifo_v1` barrier를 약 20Hz로만 풀어 주어 Wayland Vulkan FIFO(VSYNC)가 20fps가 된다.
/// XWayland의 FIFO는 이 경로를 타지 않아 영향이 없다(docs/adr/0013-xwayland-option.md).
#[cfg(target_os = "linux")]
fn linux_video_driver(xwayland: bool) -> &'static str {
    if xwayland { "x11" } else { "wayland" }
}

#[cfg(target_os = "linux")]
fn set_hint(name: &str, value: &str) -> Result<(), String> {
    if sdl3::hint::set(name, value) {
        Ok(())
    } else {
        Err(format!("failed to set hint {name}={value}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_millis(4);

    #[test]
    fn first_frame_starts_the_schedule() {
        let now = Instant::now();
        assert_eq!(next_frame_at(None, now, INTERVAL), now + INTERVAL);
    }

    #[test]
    fn on_time_frames_keep_the_average_interval() {
        let deadline = Instant::now();
        let woke_late = deadline + Duration::from_micros(50);
        assert_eq!(
            next_frame_at(Some(deadline), woke_late, INTERVAL),
            deadline + INTERVAL
        );
    }

    #[test]
    fn late_frames_restart_instead_of_catching_up() {
        let deadline = Instant::now();
        let late = deadline + INTERVAL * 3;
        assert_eq!(
            next_frame_at(Some(deadline), late, INTERVAL),
            late + INTERVAL
        );
    }
}
