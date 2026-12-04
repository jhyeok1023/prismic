//! 창 하나에서 장면을 바꾸는 상태 머신.
//!
//! 부팅 → 곡 선택 → (Enter) 결정 화면(그동안 곡을 읽고 플레이 텍스처를 나눠 올린다) → 플레이 → 곡 선택.
//! CLI로 차트를 받으면 곧바로 곡을 읽고, 플레이가 끝나면 종료한다.

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use prismic_config::{AudioConfig, Config, ScreenSkin};
use prismic_gpu::{GpuError, ImageRgba8, TextureSetId, TextureUploader};
use prismic_render::SpriteList;
use prismic_text::{ATLAS_SIZE_PX, TextRenderer};
use sdl3::keyboard::Keycode;

use crate::menu::{self, Boot, Select, State, Ui};
use crate::play::PlaySession;
use crate::select_skin::{self, LoadedScreen, SkinImages, SkinnedScreen};
use crate::song_load::{SongLoad, SongRequest};
use crate::texture_upload::{TEXTURE_UPLOAD_BYTES_PER_FRAME, UploadQueue};
use crate::window::{self, Gpu};

/// 곡 선택·결정 화면 세트의 스트리밍 슬롯 0은 글자 아틀라스다(`select_skin::build`).
const ATLAS_SLOT: usize = 0;
/// 글자 하나가 스프라이트 하나다. 스킨 없는 화면에서 한 화면에 그리는 글자 수보다 넉넉하게 둔다.
const PLAIN_SPRITE_CAPACITY: usize = 8192;
/// 스킨은 이미지·숫자 칸·바 글자가 더해진다. LITONE5 곡 선택 스킨이 한 화면에 수천 개를 쓴다.
pub(crate) const SKINNED_SPRITE_CAPACITY: usize = 32_768;

/// 장면 하나(곡 선택·결정)의 텍스처 세트. 창이 뜬 뒤 세트를 만들고 정적 이미지를 프레임마다 나눠 올린다.
struct ScreenTextures {
    /// 다 올리면 버린다.
    images: Option<StaticImages>,
    streaming_sizes_px: Vec<[u32; 2]>,
    coordinate_size_px: [u32; 2],
    set: Option<TextureSetId>,
    upload: Option<UploadQueue>,
}

enum StaticImages {
    Skin(SkinImages),
    /// 스킨 없는 곡 선택 화면의 흰 1×1(`menu::WHITE_IMAGE`).
    White,
}

impl StaticImages {
    fn len(&self) -> usize {
        match self {
            Self::Skin(images) => images.len(),
            Self::White => 1,
        }
    }

    fn image(&self, index: usize) -> Option<ImageRgba8<'_>> {
        match self {
            Self::Skin(images) => images.image(index),
            Self::White => (index == menu::WHITE_IMAGE).then_some(ImageRgba8 {
                width: 1,
                height: 1,
                rgba: &menu::WHITE_PIXEL,
            }),
        }
    }
}

impl ScreenTextures {
    fn new(
        images: StaticImages,
        streaming_sizes_px: Vec<[u32; 2]>,
        coordinate_size_px: [u32; 2],
    ) -> Self {
        Self {
            images: Some(images),
            streaming_sizes_px,
            coordinate_size_px,
            set: None,
            upload: None,
        }
    }

    /// 세트가 없으면 만들고 이번 프레임 몫을 올린다.
    fn update(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        let Some(images) = &self.images else {
            return Ok(());
        };
        if self.set.is_none() {
            let set = gpu.create_texture_set(
                images.len(),
                &self.streaming_sizes_px,
                self.coordinate_size_px,
            )?;
            self.set = Some(set);
            self.upload = Some(UploadQueue::new(set, images.len()));
        }
        if let Some(upload) = &mut self.upload {
            upload.pump(gpu, TEXTURE_UPLOAD_BYTES_PER_FRAME, |index| {
                images.image(index)
            })?;
            if upload.is_done() {
                self.upload = None;
                self.images = None;
            }
        }
        Ok(())
    }

    fn is_uploaded(&self) -> bool {
        self.set.is_some() && self.images.is_none()
    }
}

/// 결정 화면 스킨. 곡마다 같은 스킨이므로 부팅 때 별도 스레드에서 읽어 둔다.
enum DecideScreen {
    Loading(JoinHandle<Option<LoadedScreen>>),
    Ready {
        screen: Box<SkinnedScreen>,
        textures: ScreenTextures,
    },
    Unavailable,
}

impl DecideScreen {
    fn start(skin: &ScreenSkin, skins_dir: PathBuf) -> Self {
        if skin.path.is_none() {
            return Self::Unavailable;
        }
        let skin = skin.clone();
        let spawned = std::thread::Builder::new()
            .name("decide-skin".into())
            .spawn(move || {
                select_skin::load_decide(&skin, &skins_dir, [ATLAS_SIZE_PX, ATLAS_SIZE_PX])
            });
        match spawned {
            Ok(handle) => Self::Loading(handle),
            Err(error) => {
                log::warn!("failed to start the decide skin thread: {error}");
                Self::Unavailable
            }
        }
    }

    fn update(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        if let Self::Loading(handle) = self
            && handle.is_finished()
        {
            let Self::Loading(handle) = std::mem::replace(self, Self::Unavailable) else {
                unreachable!();
            };
            match handle.join() {
                Ok(Some(loaded)) => {
                    let coordinate_size_px = loaded.screen.coordinate_size_px();
                    *self = Self::Ready {
                        screen: Box::new(loaded.screen),
                        textures: ScreenTextures::new(
                            StaticImages::Skin(loaded.images),
                            loaded.streaming_sizes_px,
                            coordinate_size_px,
                        ),
                    };
                }
                Ok(None) => {}
                Err(_) => log::error!("decide skin thread panicked"),
            }
        }
        if let Self::Ready { textures, .. } = self {
            textures.update(gpu)?;
        }
        Ok(())
    }

    /// 텍스처까지 다 올라가 바로 보여줄 수 있는 결정 화면.
    fn ready(&mut self) -> Option<&mut SkinnedScreen> {
        match self {
            Self::Ready { screen, textures } if textures.is_uploaded() => Some(screen.as_mut()),
            _ => None,
        }
    }
}

/// 곡 선택까지의 화면. CLI 경로에는 없다.
struct Menu {
    text: TextRenderer,
    state: State,
    /// 매 프레임 글을 만들 때 재사용하는 버퍼.
    line: String,
    ui: Ui,
    skinned: Option<Box<SkinnedScreen>>,
    textures: ScreenTextures,
    decide: DecideScreen,
}

impl Menu {
    fn select(&self) -> Option<&Select> {
        match &self.state {
            State::Select(select) => Some(select),
            State::Boot(_) => None,
        }
    }

    /// 플레이에서 돌아올 때 곡 선택 화면을 다시 시작한다.
    fn restart_select(&mut self) {
        self.text.mark_atlas_dirty();
        if let (State::Select(select), Some(skinned)) = (&self.state, &mut self.skinned) {
            skinned.start(select.chart_entry());
        }
    }

    fn upload_atlas(&mut self, uploader: &mut TextureUploader<'_>) {
        if let Some(rgba) = self.text.take_atlas_update() {
            uploader.upload(ATLAS_SLOT, rgba);
        }
    }
}

/// 결정 화면(또는 스킨 없는 로딩 화면). 곡을 읽고, 플레이 텍스처를 올리고, 결정 연출이 끝나면 플레이로 간다.
struct Loading {
    /// 결과를 받으면 `None`.
    song: Option<SongLoad>,
    play: Option<PlaySession>,
    /// 결정 화면 스킨으로 그린다.
    decide: bool,
    /// `#STARTINPUT` 뒤 Enter로 결정 연출을 건너뛰려 한다.
    skip_requested: bool,
    /// ESC로 곡 선택으로 돌아가려 한다.
    cancel_requested: bool,
    title: String,
    started: Instant,
    /// 첫 `update` 전에는 `None`. CLI 경로는 창을 띄우기 전에 로딩을 시작하므로 창 생성 시간을 재지 않으려는 것이다.
    last_update: Option<Instant>,
    longest_frame_gap: Duration,
}

impl Loading {
    fn new(song: SongLoad, decide: bool, title: String) -> Self {
        Self {
            song: Some(song),
            play: None,
            decide,
            skip_requested: false,
            cancel_requested: false,
            title,
            started: Instant::now(),
            last_update: None,
            longest_frame_gap: Duration::ZERO,
        }
    }

    fn measure_frame_gap(&mut self) {
        let now = Instant::now();
        if let Some(last_update) = self.last_update {
            self.longest_frame_gap = self.longest_frame_gap.max(now - last_update);
        }
        self.last_update = Some(now);
    }

    fn is_ready(&self) -> bool {
        self.play.as_ref().is_some_and(PlaySession::is_ready)
    }
}

/// 결정 화면이 페이드아웃을 시작할 때인지. 곡을 다 읽기 전에는 시작하지 않는다.
/// 로드가 `#SCENETIME`보다 길어도 검은 화면 대신 결정 화면을 보여주려는 것이다.
fn should_start_fadeout(
    scene_elapsed_ms: i64,
    scene_ms: i32,
    skip_requested: bool,
    song_ready: bool,
) -> bool {
    song_ready && (skip_requested || scene_elapsed_ms >= i64::from(scene_ms))
}

/// 페이드아웃이 끝나 플레이로 갈 때인지.
fn fadeout_finished(fadeout_elapsed_ms: Option<i64>, fade_out_ms: i32) -> bool {
    fadeout_elapsed_ms.is_some_and(|elapsed_ms| elapsed_ms >= i64::from(fade_out_ms))
}

enum Phase {
    Menu,
    Loading(Box<Loading>),
    Playing(Box<PlaySession>),
    Quit,
}

pub(crate) struct App {
    audio: AudioConfig,
    skins_dir: PathBuf,
    play_skin: ScreenSkin,
    menu: Option<Menu>,
    phase: Phase,
    failed: bool,
}

impl App {
    /// 부팅(곡 스캔)부터 시작한다. 폰트를 찾지 못하면 에러다. 곡 선택 스킨은 창을 열기 전에 읽는다.
    pub(crate) fn menu(config: &Config, skins_dir: PathBuf) -> Result<(Self, usize), String> {
        let font = prismic_text::find_cjk_font()
            .ok_or("no system font with Japanese and Korean glyphs was found")?;
        let text = TextRenderer::load(&font)
            .map_err(|error| format!("{}: {error}", font.path.display()))?;
        log::info!("font: {} #{}", font.path.display(), font.collection_index);

        let atlas_size = [ATLAS_SIZE_PX, ATLAS_SIZE_PX];
        let (ui, skinned, textures, sprite_capacity) =
            match select_skin::load_select(&config.skin.select, &skins_dir, atlas_size) {
                Some(loaded) => {
                    let coordinate_size_px = loaded.screen.coordinate_size_px();
                    let ui = Ui {
                        scale: coordinate_size_px[0] as f32 / menu::SCREEN_SIZE_PX[0] as f32,
                        atlas_image: loaded.screen.atlas_image(),
                        white_image: None,
                    };
                    let textures = ScreenTextures::new(
                        StaticImages::Skin(loaded.images),
                        loaded.streaming_sizes_px,
                        coordinate_size_px,
                    );
                    (
                        ui,
                        Some(Box::new(loaded.screen)),
                        textures,
                        SKINNED_SPRITE_CAPACITY,
                    )
                }
                None => {
                    let ui = Ui {
                        scale: 1.0,
                        atlas_image: menu::ATLAS_IMAGE,
                        white_image: Some(menu::WHITE_IMAGE),
                    };
                    let textures = ScreenTextures::new(
                        StaticImages::White,
                        vec![atlas_size],
                        menu::SCREEN_SIZE_PX,
                    );
                    (ui, None, textures, PLAIN_SPRITE_CAPACITY)
                }
            };
        let menu = Menu {
            text,
            state: State::Boot(Boot::start(config.bms.folders.clone())),
            line: String::new(),
            ui,
            skinned,
            textures,
            decide: DecideScreen::start(&config.skin.decide, skins_dir.clone()),
        };
        let app = Self {
            audio: config.audio.clone(),
            skins_dir,
            play_skin: config.skin.play.clone(),
            menu: Some(menu),
            phase: Phase::Menu,
            failed: false,
        };
        Ok((app, sprite_capacity))
    }

    /// 차트 하나를 바로 읽어 플레이하고, 끝나면 종료한다.
    pub(crate) fn single_chart(
        config: &Config,
        skins_dir: PathBuf,
        chart_path: PathBuf,
        skin_path: Option<PathBuf>,
    ) -> Self {
        let song = SongLoad::start(SongRequest {
            chart_path,
            skin_path,
            skins_dir: skins_dir.clone(),
            skin_settings: config.skin.play.clone(),
        });
        Self {
            audio: config.audio.clone(),
            skins_dir,
            play_skin: config.skin.play.clone(),
            menu: None,
            phase: Phase::Loading(Box::new(Loading::new(song, false, String::new()))),
            failed: false,
        }
    }

    /// 창을 띄운 뒤 실패했다(CLI 경로의 곡 로드·플레이 실패 포함).
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// 곡 선택이 있으면 다른 곡을 고를 수 있으므로 종료 코드에 남기지 않는다.
    fn song_failed(&mut self) {
        if self.menu.is_none() {
            self.failed = true;
        }
    }

    fn start_song(&mut self) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let Some(chart) = menu.select().and_then(Select::chart_entry) else {
            return;
        };
        let song = SongLoad::start(SongRequest {
            chart_path: chart.path.clone(),
            skin_path: self
                .play_skin
                .path
                .as_ref()
                .map(|path| self.skins_dir.join(path)),
            skins_dir: self.skins_dir.clone(),
            skin_settings: self.play_skin.clone(),
        });
        let title = chart.title.clone();
        let chart = chart.clone();
        let decide = match menu.decide.ready() {
            Some(screen) => {
                screen.start(Some(&chart));
                true
            }
            None => false,
        };
        menu.text.mark_atlas_dirty();
        self.phase = Phase::Loading(Box::new(Loading::new(song, decide, title)));
    }

    /// 플레이를 못 하고(로드 실패·취소) 곡 선택으로 돌아가거나, CLI면 끝낸다.
    fn leave_loading(&mut self, loading: Box<Loading>, gpu: &mut Gpu<'_>) {
        if let Some(play) = loading.play {
            play.discard(gpu);
        }
        self.return_to_menu();
    }

    fn return_to_menu(&mut self) {
        match &mut self.menu {
            Some(menu) => {
                menu.restart_select();
                self.phase = Phase::Menu;
            }
            None => self.phase = Phase::Quit,
        }
    }

    fn update_menu(&mut self) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        if let State::Boot(boot) = &mut menu.state
            && let Some(result) = boot.poll()
        {
            let chart_count = result.charts.len();
            let songs = prismic_library::group_into_songs(result.charts);
            println!(
                "library: {} songs, {chart_count} charts, {} skipped",
                songs.len(),
                result.skipped
            );
            let select = Select::new(songs);
            if let Some(skinned) = &mut menu.skinned {
                skinned.start(select.chart_entry());
            }
            menu.state = State::Select(select);
        }
    }

    /// 로딩 장면 한 프레임. 플레이로 넘어갈 때면 `Ok(true)`.
    fn update_loading(&mut self, loading: &mut Loading, gpu: &mut Gpu<'_>) -> Result<bool, String> {
        loading.measure_frame_gap();
        if let Some(song) = &loading.song
            && let Some(result) = song.poll()
        {
            loading.song = None;
            loading.play = Some(PlaySession::prepare(result?, gpu, &self.audio)?);
        }
        if let Some(play) = &mut loading.play {
            play.pump_uploads(gpu)?;
        }
        let ready = loading.is_ready();
        if !loading.decide {
            return Ok(ready);
        }
        let Some(screen) = self.menu.as_mut().and_then(|menu| menu.decide.ready()) else {
            return Ok(ready);
        };
        let times = screen.scene_times();
        if should_start_fadeout(
            screen.scene_elapsed_ms(),
            times.scene_ms,
            loading.skip_requested,
            ready,
        ) {
            screen.start_fadeout();
        }
        Ok(fadeout_finished(
            screen.fadeout_elapsed_ms(),
            times.fade_out_ms,
        ))
    }
}

impl window::App for App {
    fn update(&mut self, gpu: &mut Gpu<'_>) -> bool {
        if let Some(menu) = &mut self.menu {
            let uploaded = menu
                .textures
                .update(gpu)
                .and_then(|()| menu.decide.update(gpu));
            if let Err(error) = uploaded {
                log::error!("texture upload: {error}");
                self.failed = true;
                return false;
            }
        }
        match std::mem::replace(&mut self.phase, Phase::Quit) {
            Phase::Menu => {
                self.phase = Phase::Menu;
                self.update_menu();
            }
            Phase::Loading(loading) if loading.cancel_requested => self.leave_loading(loading, gpu),
            Phase::Loading(mut loading) => match self.update_loading(&mut loading, gpu) {
                Ok(false) => self.phase = Phase::Loading(loading),
                Ok(true) => {
                    let Some(mut play) = loading.play.take() else {
                        self.leave_loading(loading, gpu);
                        return true;
                    };
                    log::info!(
                        "loading {}: {:.2} s, longest frame gap {:.1} ms",
                        loading.title,
                        loading.started.elapsed().as_secs_f64(),
                        loading.longest_frame_gap.as_secs_f64() * 1000.0
                    );
                    match play.start() {
                        Ok(()) => self.phase = Phase::Playing(Box::new(play)),
                        Err(error) => {
                            log::error!("{error}");
                            self.song_failed();
                            play.discard(gpu);
                            self.return_to_menu();
                        }
                    }
                }
                Err(error) => {
                    log::error!("{error}");
                    self.song_failed();
                    self.leave_loading(loading, gpu);
                }
            },
            Phase::Playing(mut play) => match play.update() {
                Ok(true) => self.phase = Phase::Playing(play),
                Ok(false) => {
                    play.finish(gpu);
                    self.return_to_menu();
                }
                Err(error) => {
                    log::error!("{error}");
                    self.song_failed();
                    play.finish(gpu);
                    self.return_to_menu();
                }
            },
            Phase::Quit => return false,
        }
        true
    }

    fn texture_set(&self) -> Option<TextureSetId> {
        match &self.phase {
            Phase::Menu => self.menu.as_ref()?.textures.set,
            Phase::Loading(loading) => {
                let menu = self.menu.as_ref()?;
                match (&menu.decide, loading.decide) {
                    (DecideScreen::Ready { textures, .. }, true) => textures.set,
                    _ => menu.textures.set,
                }
            }
            Phase::Playing(play) => Some(play.texture_set()),
            Phase::Quit => None,
        }
    }

    fn draw(&mut self, sprites: &mut SpriteList, uploader: &mut TextureUploader<'_>) {
        match &mut self.phase {
            Phase::Playing(play) => play.draw(sprites, uploader),
            Phase::Quit => {}
            Phase::Menu => {
                let Some(menu) = &mut self.menu else {
                    return;
                };
                let Menu {
                    text,
                    state,
                    line,
                    ui,
                    skinned,
                    ..
                } = menu;
                match (&*state, skinned) {
                    (State::Boot(boot), _) => menu::draw_boot(text, line, *ui, boot, sprites),
                    (State::Select(select), Some(skinned)) if !select.songs.is_empty() => {
                        skinned.draw(&select.view(), text, sprites, uploader);
                    }
                    (State::Select(select), _) => {
                        menu::draw_select(text, line, *ui, select, sprites);
                    }
                }
                menu.upload_atlas(uploader);
            }
            Phase::Loading(loading) => {
                let Some(menu) = &mut self.menu else {
                    return;
                };
                let Menu {
                    text,
                    state,
                    line,
                    ui,
                    decide,
                    ..
                } = menu;
                match (decide.ready(), &*state, loading.decide) {
                    (Some(screen), State::Select(select), true) => {
                        screen.draw(&select.view(), text, sprites, uploader);
                    }
                    _ => menu::draw_loading(text, line, *ui, &loading.title, sprites),
                }
                menu.upload_atlas(uploader);
            }
        }
    }

    fn on_key_down(&mut self, key: Keycode) {
        match &mut self.phase {
            Phase::Playing(play) => play.on_key_down(key),
            Phase::Quit => {}
            Phase::Loading(loading) => match key {
                Keycode::Escape => loading.cancel_requested = true,
                Keycode::Return => {
                    let accepts = self
                        .menu
                        .as_mut()
                        .and_then(|menu| menu.decide.ready())
                        .is_some_and(|screen| screen.accepts_input());
                    loading.skip_requested |= accepts;
                }
                _ => {}
            },
            Phase::Menu => self.on_menu_key(key),
        }
    }
}

impl App {
    fn on_menu_key(&mut self, key: Keycode) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        if key == Keycode::Escape {
            self.phase = Phase::Quit;
            return;
        }
        let State::Select(select) = &mut menu.state else {
            return;
        };
        if menu
            .skinned
            .as_ref()
            .is_some_and(|skinned| !skinned.accepts_input())
        {
            return;
        }
        let before = select.position();
        match key {
            Keycode::Up => select.move_song(false),
            Keycode::Down => select.move_song(true),
            Keycode::Left => select.move_chart(false),
            Keycode::Right => select.move_chart(true),
            Keycode::Return => {
                self.start_song();
                return;
            }
            _ => {}
        }
        if select.position() != before
            && let Some(skinned) = &mut menu.skinned
        {
            skinned.on_selection_changed(select.chart_entry());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fadeout_waits_for_the_song() {
        assert!(!should_start_fadeout(3000, 2500, false, false));
        assert!(!should_start_fadeout(3000, 2500, true, false));
        assert!(should_start_fadeout(3000, 2500, false, true));
    }

    #[test]
    fn fadeout_starts_at_scene_time_or_on_skip() {
        assert!(!should_start_fadeout(2499, 2500, false, true));
        assert!(should_start_fadeout(2500, 2500, false, true));
        assert!(should_start_fadeout(100, 2500, true, true));
    }

    #[test]
    fn play_starts_after_the_fadeout() {
        assert!(!fadeout_finished(None, 500));
        assert!(!fadeout_finished(Some(499), 500));
        assert!(fadeout_finished(Some(500), 500));
        assert!(fadeout_finished(Some(0), 0));
    }
}
