//! 창 하나에서 장면을 바꾸는 상태 머신.
//!
//! 부팅 → 곡 선택 → (Enter) 결정 화면(그동안 곡을 읽고 플레이 텍스처를 나눠 올린다) → 플레이 → 결과 → 곡 선택.
//! CLI로 차트를 받으면 곧바로 곡을 읽고, 결과 화면이 끝나면 종료한다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use prismic_config::{AudioConfig, Config, ScreenSkin};
use prismic_discord::{Activity, DiscordPresence};
use prismic_gpu::{GpuError, ImageRgba8, TextureSetId, TextureUploader};
use prismic_library::Difficulty;
use prismic_record::{BestRecord, BestRecords, RecordStore};
use prismic_render::{GreenNumber, LaneCover, SpriteList};
use prismic_text::{ATLAS_SIZE_PX, TextRenderer};
use sdl3::keyboard::Keycode;

use crate::menu::{
    self, Boot, OptionPanel, PanelAction, PanelKey, Select, SelectPosition, State, Ui,
};
use crate::play::{PlaySession, PlayStatus};
use crate::play_skin_textures::{PlaySkinSource, PlaySkinTextures};
use crate::presence::{self, SongInfo};
use crate::preview::SongPreview;
use crate::result::{self, PlayResult};
use crate::select_skin::{
    self, LoadedScreen, NativeSkinOptions, SelectSettings, SkinImages, SkinnedScreen,
    SystemImagePaths,
};
use crate::song_load::{PlayOptions, ScrollSettings, SongLoad, SongRequest};
use crate::texture_upload::{TEXTURE_UPLOAD_BYTES_PER_FRAME, UploadQueue};
use crate::window::{self, Gpu};

/// 스킨 화면(곡 선택·결정·결과) 세트의 스트리밍 슬롯 0은 글자 아틀라스다(`select_skin::build`).
const ATLAS_SLOT: usize = 0;
/// 글자 하나가 스프라이트 하나다. 스킨 없는 화면에서 한 화면에 그리는 글자 수보다 넉넉하게 둔다.
const PLAIN_SPRITE_CAPACITY: usize = 8192;
/// 스킨은 이미지·숫자 칸·바 글자가 더해진다. LITONE5 곡 선택 스킨이 한 화면에 수천 개를 쓴다.
pub(crate) const SKINNED_SPRITE_CAPACITY: usize = 32_768;

/// 장면 하나(곡 선택·결정·결과)의 텍스처 세트. 창이 뜬 뒤 세트를 만들고 정적 이미지를 프레임마다 나눠 올린다.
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

/// 곡마다 같은 스킨을 쓰는 화면(결정·결과). 부팅 때 별도 스레드에서 읽고 창이 뜬 뒤 텍스처를 올려 둔다.
enum BackgroundScreen {
    Loading {
        name: &'static str,
        handle: JoinHandle<Option<LoadedScreen>>,
    },
    Ready {
        screen: Box<SkinnedScreen>,
        textures: ScreenTextures,
    },
    Unavailable,
}

impl BackgroundScreen {
    /// `name`은 스레드 이름과 로그에 쓴다.
    fn start(
        skin: &ScreenSkin,
        skins_dir: PathBuf,
        name: &'static str,
        load: impl FnOnce(&ScreenSkin, &Path, [u32; 2]) -> Option<LoadedScreen> + Send + 'static,
    ) -> Self {
        if skin.path.is_none() {
            return Self::Unavailable;
        }
        let skin = skin.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("{name}-skin"))
            .spawn(move || load(&skin, &skins_dir, [ATLAS_SIZE_PX, ATLAS_SIZE_PX]));
        match spawned {
            Ok(handle) => Self::Loading { name, handle },
            Err(error) => {
                log::warn!("failed to start the {name} skin thread: {error}");
                Self::Unavailable
            }
        }
    }

    fn update(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        if let Self::Loading { handle, .. } = self
            && handle.is_finished()
        {
            let Self::Loading { name, handle } = std::mem::replace(self, Self::Unavailable) else {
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
                Err(_) => log::error!("{name} skin thread panicked"),
            }
        }
        if let Self::Ready { textures, .. } = self {
            textures.update(gpu)?;
        }
        Ok(())
    }

    /// 다 올라갔거나 쓸 수 없어서 더 기다릴 것이 없다.
    fn is_settled(&self) -> bool {
        match self {
            Self::Loading { .. } => false,
            Self::Ready { textures, .. } => textures.is_uploaded(),
            Self::Unavailable => true,
        }
    }

    fn uploaded_set(&self) -> Option<TextureSetId> {
        match self {
            Self::Ready { textures, .. } if textures.is_uploaded() => textures.set,
            _ => None,
        }
    }

    /// 텍스처까지 다 올라가 바로 보여줄 수 있는 화면.
    fn ready(&mut self) -> Option<&mut SkinnedScreen> {
        match self {
            Self::Ready { screen, textures } if textures.is_uploaded() => Some(screen.as_mut()),
            _ => None,
        }
    }
}

/// 곡 선택까지의 화면. CLI 경로에는 없다.
struct Menu {
    state: State,
    /// 매 프레임 글을 만들 때 재사용하는 버퍼.
    line: String,
    /// 부팅 때는 `PLAIN_UI`이고, 곡 선택에 들어갈 때 곡 선택 스킨에 맞춘다.
    ui: Ui,
    /// 부팅 화면과 스킨 없는 곡 선택 화면의 세트.
    plain_textures: ScreenTextures,
    /// 곡 선택에 들어갈 때는 다 올라갔거나 `Unavailable`이다.
    select_screen: BackgroundScreen,
    decide: BackgroundScreen,
    preview: SongPreview,
}

const PLAIN_UI: Ui = Ui {
    scale: 1.0,
    atlas_image: menu::ATLAS_IMAGE,
    white_image: Some(menu::WHITE_IMAGE),
};

fn skinned_ui(screen: &SkinnedScreen) -> Ui {
    Ui {
        scale: screen.coordinate_size_px()[0] as f32 / menu::SCREEN_SIZE_PX[0] as f32,
        atlas_image: screen.atlas_image(),
        white_image: None,
    }
}

/// 곡 스캔과 화면 스킨(곡 선택·결정·결과)이 모두 끝나야 곡 선택으로 간다.
/// 곡 선택 뒤에 결정·결과 스킨이 아직 올라가는 중이면 첫 곡에서 결정 화면 대신 로딩 글자가 나온다.
fn ready_for_select(scanned: bool, skins_settled: &[bool]) -> bool {
    scanned && skins_settled.iter().all(|&settled| settled)
}

impl Menu {
    fn select(&self) -> Option<&Select> {
        match &self.state {
            State::Select(select) => Some(select),
            State::Boot(_) => None,
        }
    }

    fn select_mut(&mut self) -> Option<&mut Select> {
        match &mut self.state {
            State::Select(select) => Some(select),
            State::Boot(_) => None,
        }
    }

    fn texture_set(&self) -> Option<TextureSetId> {
        match self.state {
            State::Boot(_) => self.plain_textures.set,
            State::Select(_) => self
                .select_screen
                .uploaded_set()
                .or(self.plain_textures.set),
        }
    }

    /// 결정 스킨이 다 올라갔으면 고른 곡으로 결정 화면을 시작한다.
    fn start_decide(&mut self) -> bool {
        let Self { state, decide, .. } = self;
        let Some(screen) = decide.ready() else {
            return false;
        };
        let chart = match state {
            State::Select(select) => select.chart_entry(),
            State::Boot(_) => None,
        };
        screen.start(SystemImagePaths::of_chart(chart));
        true
    }

    /// 고른 차트의 미리듣기를 튼다.
    /// 폴더 바를 고르면 미리듣기를 멈춘다.
    fn play_preview(&self) {
        let State::Select(select) = &self.state else {
            return;
        };
        match select.chart_entry() {
            Some(chart) => self.preview.play(chart, select.neighbor_charts()),
            None => self.preview.stop(),
        }
    }

    fn draw_select(
        &mut self,
        best_records: &BestRecords,
        settings: SelectSettings,
        text: &mut TextRenderer,
        sprites: &mut SpriteList,
        uploader: &mut TextureUploader<'_>,
        screen_scale: f32,
    ) {
        let Self {
            state,
            line,
            ui,
            select_screen,
            ..
        } = self;
        match (&*state, select_screen.ready()) {
            (State::Boot(boot), _) => menu::draw_boot(text, line, *ui, boot, sprites),
            (State::Select(select), Some(skinned)) if !select.songs.is_empty() => {
                skinned.draw(
                    &select.view(best_records, settings),
                    text,
                    sprites,
                    uploader,
                    screen_scale,
                );
            }
            (State::Select(select), _) => {
                menu::draw_select(text, line, *ui, select, sprites);
            }
        }
    }

    /// 고른 곡·차트가 `before`에서 바뀌었으면 스킨 타이머·곡별 이미지·미리듣기를 바꾼다.
    fn on_selection_moved(&mut self, before: SelectPosition) {
        let State::Select(select) = &self.state else {
            return;
        };
        if select.position() == before {
            return;
        }
        if let Some(skinned) = self.select_screen.ready() {
            skinned.on_selection_changed(SystemImagePaths::of_chart(select.chart_entry()));
        }
        self.play_preview();
    }

    /// 플레이·결과에서 돌아올 때 곡 선택 화면을 다시 시작한다.
    fn restart_select(&mut self) {
        if let State::Select(select) = &mut self.state {
            select.release_song_keys();
        }
        if let (State::Select(select), Some(skinned)) = (&self.state, self.select_screen.ready()) {
            skinned.start(SystemImagePaths::of_chart(select.chart_entry()));
        }
        self.play_preview();
    }
}

/// 이 장면 세트의 글자 아틀라스가 바뀌었으면 올린다.
fn upload_atlas(text: &mut TextRenderer, uploader: &mut TextureUploader<'_>) {
    if let Some(update) = text.take_atlas_update() {
        uploader.upload_rows(ATLAS_SLOT, update.first_row_px, update.rgba);
    }
}

/// 결과 화면 스킨. LR2 결과 스킨은 로드 때 `#IF`로 CLEAR/FAILED 연출을 고르므로 두 벌을 읽어 둔다.
/// 플레이 뒤에 읽으면 결과 화면이 뜨기 전에 기다려야 해서(debug 약 3초) VRAM을 더 쓰는 쪽을 골랐다(사용자 결정).
struct ResultScreens {
    clear: BackgroundScreen,
    /// `None`이면 `clear`를 함께 쓴다. `.pskin`은 `result.clear`를 그릴 때 식으로 보므로 한 벌이면 된다.
    failed: Option<BackgroundScreen>,
}

impl ResultScreens {
    fn start(skin: &ScreenSkin, skins_dir: &Path, native: NativeSkinOptions) -> Self {
        let start = |clear: bool, name| {
            let ops = result::result_skin_ops(clear);
            BackgroundScreen::start(
                skin,
                skins_dir.to_path_buf(),
                name,
                move |skin, dir, atlas| select_skin::load_result(skin, dir, atlas, native, &ops),
            )
        };
        let one_for_both = skin
            .path
            .as_deref()
            .is_some_and(prismic_skin_loader::is_native_skin);
        Self {
            clear: start(true, "result-clear"),
            failed: (!one_for_both).then(|| start(false, "result-failed")),
        }
    }

    fn unavailable() -> Self {
        Self {
            clear: BackgroundScreen::Unavailable,
            failed: None,
        }
    }

    fn update(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        self.clear.update(gpu)?;
        match &mut self.failed {
            Some(failed) => failed.update(gpu),
            None => Ok(()),
        }
    }

    fn is_settled(&self) -> bool {
        self.clear.is_settled()
            && self
                .failed
                .as_ref()
                .is_none_or(BackgroundScreen::is_settled)
    }

    fn of(&mut self, result: &PlayResult) -> &mut BackgroundScreen {
        match &mut self.failed {
            Some(failed) if !result.is_clear() => failed,
            _ => &mut self.clear,
        }
    }

    fn of_ref(&self, result: &PlayResult) -> &BackgroundScreen {
        match &self.failed {
            Some(failed) if !result.is_clear() => failed,
            _ => &self.clear,
        }
    }
}

/// 결과 화면. 결과 스킨 텍스처가 다 올라가면 시작한다.
struct ResultScene {
    result: PlayResult,
    started: bool,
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
    /// 곡 선택에서 왔으면 `start_song`이, CLI면 차트를 다 읽은 뒤 채운다. 플레이를 시작할 때 시작 시각을 넣어 보낸다.
    song_presence: Option<Activity>,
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
            song_presence: None,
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
    Result(Box<ResultScene>),
    Quit,
}

pub(crate) struct App {
    audio: AudioConfig,
    /// 플레이 중 START+건반으로 바뀌면 다음 곡에도 이어 쓴다.
    green_number: GreenNumber,
    lane_cover: LaneCover,
    /// 곡 선택 옵션 패널로 바꾸면 다음 곡부터 쓴다.
    play_options: PlayOptions,
    skin_pipeline: prismic_config::SkinPipeline,
    /// START, SELECT 순서의 옵션 패널 키.
    panel_keys: [Keycode; 2],
    key_bindings: Vec<prismic_input::KeyBinding>,
    option_panel: OptionPanel,
    /// 옵션 패널로 바꾼 값을 아직 `config.toml`에 쓰지 않았다.
    panel_changes_unsaved: bool,
    skins_dir: PathBuf,
    play_skin: ScreenSkin,
    /// 플레이 스킨 이미지의 RAM 캐시와 VRAM 상주 텍스처. 곡이 바뀌어도 유지한다.
    play_skin_textures: PlaySkinTextures,
    /// 스킨 화면의 시스템 폰트 글자. CLI 경로에서 폰트를 찾지 못하면 `None`이고 결과 화면을 건너뛴다.
    text: Option<TextRenderer>,
    menu: Option<Menu>,
    result_screens: ResultScreens,
    /// 기록 DB 경로를 알 수 없으면 `None`이고 기록을 저장하지 않는다.
    records: Option<RecordStore>,
    /// 차트별 최고 기록. 기록 스레드가 다 읽기 전에는 비어 있고, 플레이가 끝날 때마다 바로 갱신한다.
    best_records: BestRecords,
    phase: Phase,
    failed: bool,
    /// 설정에서 껐으면 `None`.
    discord: Option<DiscordPresence>,
}

impl App {
    /// 부팅(곡 스캔)부터 시작한다. 폰트를 찾지 못하면 에러다. 화면 스킨은 모두 별도 스레드에서 읽는다.
    pub(crate) fn menu(config: &Config, skins_dir: PathBuf) -> Result<(Self, usize), String> {
        let boot = Boot::start(config.bms.folders.clone());
        let text = load_text()?;
        let native = NativeSkinOptions::of(config);
        let menu = Menu {
            state: State::Boot(boot),
            line: String::new(),
            ui: PLAIN_UI,
            plain_textures: ScreenTextures::new(
                StaticImages::White,
                vec![[ATLAS_SIZE_PX, ATLAS_SIZE_PX]],
                menu::SCREEN_SIZE_PX,
            ),
            select_screen: BackgroundScreen::start(
                &config.skin.select,
                skins_dir.clone(),
                "select",
                move |skin, dir, atlas| select_skin::load_select(skin, dir, atlas, native),
            ),
            decide: BackgroundScreen::start(
                &config.skin.decide,
                skins_dir.clone(),
                "decide",
                move |skin, dir, atlas| select_skin::load_decide(skin, dir, atlas, native),
            ),
            preview: SongPreview::start(&config.audio),
        };
        let play_skin_textures =
            PlaySkinTextures::start(config.skin.play.path.as_ref().map(|path| PlaySkinSource {
                skin_path: skins_dir.join(path),
                skins_dir: skins_dir.clone(),
                skin_settings: config.skin.play.clone(),
                options: PlayOptions::of(&config.play),
            }));
        let app = Self {
            audio: config.audio.clone(),
            green_number: GreenNumber::new(config.play.green_number),
            lane_cover: lane_cover_of(&config.play),
            play_options: PlayOptions::of(&config.play),
            skin_pipeline: config.experimental.skin_pipeline,
            panel_keys: panel_keys(&config.keys),
            key_bindings: prismic_input::bindings_from_names(config.keys.lane_names()),
            option_panel: OptionPanel::default(),
            panel_changes_unsaved: false,
            result_screens: ResultScreens::start(&config.skin.result, &skins_dir, native),
            play_skin_textures,
            skins_dir,
            play_skin: config.skin.play.clone(),
            text: Some(text),
            menu: Some(menu),
            records: start_records(),
            best_records: BestRecords::new(),
            phase: Phase::Menu,
            failed: false,
            discord: start_discord(config),
        };
        app.set_presence(presence::app_only());
        Ok((app, PLAIN_SPRITE_CAPACITY))
    }

    /// 차트 하나를 바로 읽어 플레이하고, 결과 화면이 끝나면 종료한다.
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
            options: PlayOptions::of(&config.play),
            key_bindings: prismic_input::bindings_from_names(config.keys.lane_names()),
            // 곡 하나만 바로 읽으므로 미리 읽어 둘 것이 없다.
            image_cache: Arc::default(),
            skin_pipeline: config.experimental.skin_pipeline,
        });
        let (text, result_screens) = match load_text() {
            Ok(text) => (
                Some(text),
                ResultScreens::start(
                    &config.skin.result,
                    &skins_dir,
                    NativeSkinOptions::of(config),
                ),
            ),
            Err(error) => {
                log::warn!("{error}; skipping the result screen");
                (None, ResultScreens::unavailable())
            }
        };
        Self {
            audio: config.audio.clone(),
            green_number: GreenNumber::new(config.play.green_number),
            lane_cover: lane_cover_of(&config.play),
            play_options: PlayOptions::of(&config.play),
            skin_pipeline: config.experimental.skin_pipeline,
            panel_keys: panel_keys(&config.keys),
            key_bindings: prismic_input::bindings_from_names(config.keys.lane_names()),
            option_panel: OptionPanel::default(),
            panel_changes_unsaved: false,
            skins_dir,
            play_skin: config.skin.play.clone(),
            play_skin_textures: PlaySkinTextures::start(None),
            text,
            menu: None,
            result_screens,
            records: start_records(),
            best_records: BestRecords::new(),
            phase: Phase::Loading(Box::new(Loading::new(song, false, String::new()))),
            failed: false,
            discord: start_discord(config),
        }
    }

    /// 창을 띄운 뒤 실패했다(CLI 경로의 곡 로드·플레이 실패 포함).
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// 곡 선택이 있으면 다른 곡을 고를 수 있으므로 종료 코드에 남기지 않는다.
    /// 플레이 중 바뀐 녹색 숫자·SUD+를 다음 곡에 쓰고 `config.toml`에도 남긴다.
    /// 파일을 다시 읽어 그 값만 바꾼다. 게임이 뜬 뒤 런처가 저장한 다른 값을 덮지 않게 하려는 것이다.
    fn remember_play_speed(&mut self, play: &PlaySession) {
        let green_number = play.green_number();
        let lane_cover = play.lane_cover();
        if green_number == self.green_number
            && lane_cover == self.lane_cover
            && !self.panel_changes_unsaved
        {
            return;
        }
        self.green_number = green_number;
        self.lane_cover = lane_cover;
        self.save_play_settings();
    }

    /// 옵션 패널로 바꾼 값이 남아 있으면 쓴다. 게임을 끝낼 때 부른다.
    fn save_panel_changes(&mut self) {
        if self.panel_changes_unsaved {
            self.save_play_settings();
        }
    }

    fn save_play_settings(&mut self) {
        self.panel_changes_unsaved = false;
        if let Err(error) =
            save_play_settings(self.green_number, self.lane_cover, self.play_options)
        {
            log::warn!("failed to save the play settings: {error}");
        }
    }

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
            options: self.play_options,
            key_bindings: self.key_bindings.clone(),
            image_cache: self.play_skin_textures.cache(),
            skin_pipeline: self.skin_pipeline,
        });
        let title = chart.title.clone();
        let song_presence = presence::song(&SongInfo {
            title: &chart.title,
            subtitle: chart.subtitle.as_deref(),
            artist: chart.artist.as_deref(),
            difficulty: chart.difficulty,
            play_level: chart.play_level,
        });
        menu.preview.stop();
        let decide = menu.start_decide();
        if let Some(text) = &mut self.text {
            text.mark_atlas_dirty();
        }
        self.set_presence(song_presence.clone());
        let mut loading = Loading::new(song, decide, title);
        loading.song_presence = Some(song_presence);
        self.phase = Phase::Loading(Box::new(loading));
    }

    /// 플레이를 못 하고(로드 실패·취소) 곡 선택으로 돌아가거나, CLI면 끝낸다.
    fn leave_loading(&mut self, loading: Box<Loading>, gpu: &mut Gpu<'_>) {
        if let Some(play) = loading.play {
            play.discard(gpu);
        }
        self.return_to_menu();
    }

    fn return_to_menu(&mut self) {
        if let Some(text) = &mut self.text {
            text.mark_atlas_dirty();
        }
        match &mut self.menu {
            Some(menu) => {
                menu.restart_select();
                self.phase = Phase::Menu;
                self.set_presence(presence::app_only());
            }
            None => self.phase = Phase::Quit,
        }
    }

    fn set_presence(&self, activity: Activity) {
        if let Some(discord) = &self.discord {
            discord.set(activity);
        }
    }

    fn update_menu(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        let Some(menu) = &mut self.menu else {
            return Ok(());
        };
        let State::Boot(boot) = &mut menu.state else {
            return Ok(());
        };
        boot.poll();
        let skins_settled = [
            menu.select_screen.is_settled(),
            menu.decide.is_settled(),
            self.result_screens.is_settled(),
            self.play_skin_textures.is_settled(),
        ];
        let records_loading = self.records.as_ref().is_some_and(RecordStore::is_loading);
        if !ready_for_select(boot.is_scanned() && !records_loading, &skins_settled) {
            return Ok(());
        }
        let Some(result) = boot.take_result() else {
            return Ok(());
        };
        let chart_count = result.charts.len();
        let songs = prismic_library::group_into_songs(result.charts);
        log::info!(
            "library: {} songs, {chart_count} charts, {} skipped",
            songs.len(),
            result.skipped
        );
        let select = Select::new(songs, boot.roots(), &self.best_records);
        menu.ui = match menu.select_screen.ready() {
            Some(skinned) => {
                gpu.ensure_sprite_capacity(SKINNED_SPRITE_CAPACITY)?;
                skinned.start(SystemImagePaths::of_chart(select.chart_entry()));
                skinned_ui(skinned)
            }
            None => PLAIN_UI,
        };
        menu.state = State::Select(select);
        menu.play_preview();
        if let Some(text) = &mut self.text {
            text.mark_atlas_dirty();
        }
        Ok(())
    }

    /// 로딩 장면 한 프레임. 플레이로 넘어갈 때면 `Ok(true)`.
    fn update_loading(&mut self, loading: &mut Loading, gpu: &mut Gpu<'_>) -> Result<bool, String> {
        loading.measure_frame_gap();
        if let Some(song) = &loading.song
            && let Some(result) = song.poll()
        {
            loading.song = None;
            let loaded = result?;
            if loading.song_presence.is_none() {
                let meta = &loaded.chart.meta;
                let song_presence = presence::song(&SongInfo {
                    title: meta.title.as_deref().unwrap_or_default(),
                    subtitle: meta.subtitle.as_deref(),
                    artist: meta.artist.as_deref(),
                    difficulty: Difficulty::from_bms(meta.difficulty),
                    play_level: meta.play_level,
                });
                self.set_presence(song_presence.clone());
                loading.song_presence = Some(song_presence);
            }
            let best = self.best_records.get(&loaded.chart.meta.sha256).copied();
            let mut play = PlaySession::prepare(
                loaded,
                gpu,
                &self.audio,
                ScrollSettings {
                    green_number: self.green_number,
                    lane_cover: self.lane_cover,
                },
                best,
                self.play_options,
                self.text.as_mut(),
            )?;
            play.bind_resident_textures(gpu, &self.play_skin_textures)?;
            loading.play = Some(play);
        }
        if let Some(play) = &mut loading.play {
            play.pump_uploads(gpu, &mut self.play_skin_textures)?;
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

    /// 플레이가 끝났다. 결과가 있고 결과 화면을 쓸 수 있으면 결과 화면으로, 아니면 곡 선택(CLI는 종료)으로 간다.
    /// 오토플레이 결과는 저장하지 않고 이전 최고 기록과 비교만 한다.
    fn show_result(&mut self, mut result: Option<PlayResult>) {
        if let Some(result) = &mut result {
            if result.is_autoplay() {
                let previous = self.best_records.get(result.chart_sha256()).copied();
                result.set_previous_best(previous);
            } else {
                self.save_record(result);
            }
        }
        match result {
            Some(result)
                if !matches!(
                    self.result_screens.of_ref(&result),
                    BackgroundScreen::Unavailable
                ) =>
            {
                self.phase = Phase::Result(Box::new(ResultScene {
                    result,
                    started: false,
                }));
                self.set_presence(presence::app_only());
            }
            _ => self.return_to_menu(),
        }
    }

    /// 이전 최고 기록을 결과에 넘기고, 이 플레이를 저장하고 메모리의 최고 기록을 갱신한다.
    /// 기록을 다 읽기 전에 끝난 플레이(CLI 경로)는 이전 기록이 없는 것으로 본다.
    fn save_record(&mut self, result: &mut PlayResult) {
        let sha256 = *result.chart_sha256();
        let previous = self.best_records.get(&sha256).copied();
        result.set_previous_best(previous);
        let record = result.record();
        self.best_records
            .insert(sha256, BestRecord::merged(previous.as_ref(), &record));
        if let Some(select) = self.menu.as_mut().and_then(Menu::select_mut) {
            select.refresh_records(&self.best_records);
        }
        if let Some(records) = &self.records {
            records.save(record);
        }
    }

    /// 결과 장면 한 프레임. 결과 화면을 떠날 때면 `true`.
    fn update_result(&mut self, scene: &mut ResultScene, gpu: &mut Gpu<'_>) -> bool {
        let result_screen = self.result_screens.of(&scene.result);
        if matches!(result_screen, BackgroundScreen::Unavailable) {
            return true;
        }
        let Some(screen) = result_screen.ready() else {
            return false;
        };
        if !scene.started {
            if let Err(error) = gpu.ensure_sprite_capacity(SKINNED_SPRITE_CAPACITY) {
                log::error!("result screen: {error}");
                return true;
            }
            screen.start(scene.result.system_images());
            if let Some(text) = &mut self.text {
                text.mark_atlas_dirty();
            }
            scene.started = true;
        }
        fadeout_finished(
            screen.fadeout_elapsed_ms(),
            screen.scene_times().fade_out_ms,
        )
    }
}

/// 설정의 키 이름(`prismic_input::Key`)을 SDL 키로 바꾼다. 모르는 이름이면 기본 키를 쓴다.
fn panel_keys(keys: &prismic_config::KeysConfig) -> [Keycode; 2] {
    let key = |name: &str, default: &str| {
        let sdl_key = |name: &str| {
            prismic_input::Key::from_name(name).and_then(|key| Keycode::from_name(key.sdl_name()))
        };
        sdl_key(name).unwrap_or_else(|| {
            log::warn!("unknown option panel key {name:?}; using {default}");
            sdl_key(default).unwrap_or(Keycode::Unknown)
        })
    };
    let defaults = prismic_config::DEFAULT_KEY_NAMES;
    [
        key(
            &keys.panel_start,
            defaults[prismic_config::KeysConfig::PANEL_START_SLOT],
        ),
        key(
            &keys.panel_select,
            defaults[prismic_config::KeysConfig::PANEL_SELECT_SLOT],
        ),
    ]
}

fn lane_cover_of(play: &prismic_config::PlayConfig) -> LaneCover {
    LaneCover::new(play.sudden_plus, play.sudden_white, play.lift_white)
}

/// 플레이 중이나 옵션 패널에서 바뀌는 값만 쓴다. LIFT와 디스플레이 오프셋, 오토플레이는 게임 안에서 바뀌지 않는다.
fn save_play_settings(
    green_number: GreenNumber,
    lane_cover: LaneCover,
    options: PlayOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = prismic_config::config_path()?;
    let mut config = prismic_config::load(&path)?;
    config.play.green_number = green_number.0;
    config.play.sudden_plus = lane_cover.sudden_plus;
    config.play.sudden_white = lane_cover.sudden_white;
    config.play.judge_offset_ms = options.judge_offset_ms;
    config.play.bga = options.bga;
    options
        .lane_option
        .name()
        .clone_into(&mut config.play.lane_option);
    options.target.name().clone_into(&mut config.play.target);
    prismic_config::save(&path, &config)?;
    Ok(())
}

fn start_discord(config: &Config) -> Option<DiscordPresence> {
    config
        .discord
        .rich_presence
        .then(|| DiscordPresence::start(presence::DISCORD_APPLICATION_ID))
}

fn start_records() -> Option<RecordStore> {
    match prismic_config::records_path() {
        Ok(path) => Some(RecordStore::spawn(path)),
        Err(error) => {
            log::error!("record database path: {error}; play records are not saved");
            None
        }
    }
}

fn load_text() -> Result<TextRenderer, String> {
    let font = prismic_text::find_cjk_font()
        .ok_or("no system font with Japanese and Korean glyphs was found")?;
    let text =
        TextRenderer::load(&font).map_err(|error| format!("{}: {error}", font.path.display()))?;
    log::info!("font: {} #{}", font.path.display(), font.collection_index);
    Ok(text)
}

impl window::App for App {
    fn update(&mut self, gpu: &mut Gpu<'_>) -> bool {
        if let Some(loaded) = self.records.as_mut().and_then(RecordStore::poll_loaded) {
            log::info!("records: {} charts", loaded.len());
            self.best_records = loaded;
            if let Some(select) = self.menu.as_mut().and_then(Menu::select_mut) {
                select.refresh_records(&self.best_records);
            }
        }
        // 플레이 중에는 다른 장면 텍스처를 올리지 않는다. 업로드가 플레이 프레임을 끊지 않게 하려는 것이다.
        if !matches!(self.phase, Phase::Playing(_)) {
            let mut uploaded = Ok(());
            if let Some(menu) = &mut self.menu {
                uploaded = menu
                    .plain_textures
                    .update(gpu)
                    .and_then(|()| menu.select_screen.update(gpu))
                    .and_then(|()| menu.decide.update(gpu));
            }
            uploaded = uploaded
                .and_then(|()| self.result_screens.update(gpu))
                .and_then(|()| self.play_skin_textures.update(gpu));
            if let Err(error) = uploaded {
                log::error!("texture upload: {error}");
                self.failed = true;
                return false;
            }
        }
        match std::mem::replace(&mut self.phase, Phase::Quit) {
            Phase::Menu => {
                self.phase = Phase::Menu;
                if let Err(error) = self.update_menu(gpu) {
                    log::error!("song select: {error}");
                    self.failed = true;
                    return false;
                }
                self.tick_select();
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
                        "song load: {}: {:.2} s, longest frame gap {:.1} ms",
                        loading.title,
                        loading.started.elapsed().as_secs_f64(),
                        loading.longest_frame_gap.as_secs_f64() * 1000.0
                    );
                    match play.start() {
                        Ok(()) => {
                            // 플레이 세트의 아틀라스 슬롯은 비어 있으므로 다음 프레임에 통째로 올린다.
                            if let Some(text) = &mut self.text {
                                text.mark_atlas_dirty();
                            }
                            if let Some(mut song_presence) = loading.song_presence.take() {
                                song_presence.start_unix_sec = Some(presence::now_unix_sec());
                                self.set_presence(song_presence);
                            }
                            self.phase = Phase::Playing(Box::new(play));
                        }
                        Err(error) => {
                            log::error!("play start: {error}");
                            self.song_failed();
                            play.discard(gpu);
                            self.return_to_menu();
                        }
                    }
                }
                Err(error) => {
                    log::error!("song load: {error}");
                    self.song_failed();
                    self.leave_loading(loading, gpu);
                }
            },
            Phase::Playing(mut play) => match play.update() {
                Ok(PlayStatus::Playing) => self.phase = Phase::Playing(play),
                Ok(PlayStatus::Finished) => {
                    self.remember_play_speed(&play);
                    let result = play.finish(gpu);
                    self.show_result(result);
                }
                Err(error) => {
                    log::error!("play update: {error}");
                    self.song_failed();
                    self.remember_play_speed(&play);
                    play.finish(gpu);
                    self.return_to_menu();
                }
            },
            Phase::Result(mut scene) => {
                if self.update_result(&mut scene, gpu) {
                    self.return_to_menu();
                } else {
                    self.phase = Phase::Result(scene);
                }
            }
            Phase::Quit => {
                self.save_panel_changes();
                return false;
            }
        }
        true
    }

    fn texture_set(&self) -> Option<TextureSetId> {
        match &self.phase {
            Phase::Menu => self.menu.as_ref()?.texture_set(),
            Phase::Loading(loading) => {
                let menu = self.menu.as_ref()?;
                match (&menu.decide, loading.decide) {
                    (BackgroundScreen::Ready { textures, .. }, true) => textures.set,
                    _ => menu.texture_set(),
                }
            }
            Phase::Playing(play) => Some(play.texture_set()),
            Phase::Result(scene) => match self.result_screens.of_ref(&scene.result) {
                BackgroundScreen::Ready { textures, .. } if scene.started => textures.set,
                _ => None,
            },
            Phase::Quit => None,
        }
    }

    fn draw(
        &mut self,
        sprites: &mut SpriteList,
        uploader: &mut TextureUploader<'_>,
        screen_scale: f32,
    ) {
        let settings = self.select_settings();
        match &mut self.phase {
            Phase::Playing(play) => {
                play.draw(sprites, uploader, self.text.as_mut(), screen_scale);
                if let Some(text) = &mut self.text {
                    upload_atlas(text, uploader);
                }
            }
            Phase::Quit => {}
            Phase::Result(scene) => {
                let (Some(text), Some(screen)) = (
                    &mut self.text,
                    self.result_screens.of(&scene.result).ready(),
                ) else {
                    return;
                };
                if scene.started {
                    screen.draw(&scene.result, text, sprites, uploader, screen_scale);
                    upload_atlas(text, uploader);
                }
            }
            Phase::Menu => {
                let (Some(menu), Some(text)) = (&mut self.menu, &mut self.text) else {
                    return;
                };
                menu.draw_select(
                    &self.best_records,
                    settings,
                    text,
                    sprites,
                    uploader,
                    screen_scale,
                );
                upload_atlas(text, uploader);
            }
            Phase::Loading(loading) => {
                let (Some(menu), Some(text)) = (&mut self.menu, &mut self.text) else {
                    return;
                };
                let Menu {
                    state,
                    line,
                    ui,
                    decide,
                    ..
                } = menu;
                match (decide.ready(), &*state, loading.decide) {
                    (Some(screen), State::Select(select), true) => {
                        screen.draw(
                            &select.view(&self.best_records, settings),
                            text,
                            sprites,
                            uploader,
                            screen_scale,
                        );
                    }
                    _ => menu::draw_loading(text, line, *ui, &loading.title, sprites),
                }
                upload_atlas(text, uploader);
            }
        }
    }

    fn on_key_up(&mut self, key: Keycode) {
        match &mut self.phase {
            Phase::Playing(play) => play.on_key_up(key),
            Phase::Menu => {
                if self.on_panel_key(key, false) {
                    return;
                }
                if let Some(Menu {
                    state: State::Select(select),
                    ..
                }) = &mut self.menu
                    && let Some(forward) = song_key_direction(key)
                {
                    select.release_song_key(forward);
                }
            }
            _ => {}
        }
    }

    fn close(&mut self) {
        self.phase = Phase::Quit;
    }

    fn on_key_down(&mut self, key: Keycode) {
        match &mut self.phase {
            Phase::Playing(play) => play.on_key_down(key),
            Phase::Quit => {}
            Phase::Result(scene) => {
                if matches!(key, Keycode::Return | Keycode::Escape)
                    && let Some(screen) = self.result_screens.of(&scene.result).ready()
                    && screen.accepts_input()
                {
                    screen.start_fadeout();
                }
            }
            Phase::Loading(loading) => match key {
                Keycode::Escape => loading.cancel_requested = true,
                Keycode::Return if loading.decide => {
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
        if self.on_panel_key(key, true) {
            return;
        }
        let Some(menu) = &mut self.menu else {
            return;
        };
        let accepts_input = menu
            .select_screen
            .ready()
            .is_none_or(|skinned| skinned.accepts_input());
        let State::Select(select) = &mut menu.state else {
            if key == Keycode::Escape {
                self.phase = Phase::Quit;
            }
            return;
        };
        // 최상위의 Esc는 입력을 받기 전에도 지금처럼 종료한다.
        if key == Keycode::Escape && !select.is_folder_open() {
            self.phase = Phase::Quit;
            return;
        }
        if !accepts_input {
            return;
        }
        let before = select.position();
        match key {
            Keycode::Up | Keycode::Down => {
                select.press_song_key(key == Keycode::Down);
                select.tick();
            }
            Keycode::Left => select.move_chart(false),
            Keycode::Right => select.move_chart(true),
            Keycode::Escape | Keycode::Backspace => {
                select.release_song_keys();
                select.close_folder();
            }
            Keycode::Return => {
                select.release_song_keys();
                if select.chart_entry().is_none() {
                    select.open_folder(&self.best_records);
                } else {
                    self.start_song();
                    return;
                }
            }
            _ => {}
        }
        menu.on_selection_moved(before);
    }

    /// 옵션 패널 키와, 패널이 열린 동안의 키. 처리했으면 참이다. 패널이 열려 있으면 곡 이동과 결정을 막는다
    /// (beatoraja `MusicSelectInputProcessor`는 패널이 열린 동안 바 입력을 받지 않는다).
    fn on_panel_key(&mut self, key: Keycode, pressed: bool) -> bool {
        let Some(menu) = &mut self.menu else {
            return false;
        };
        let State::Select(select) = &mut menu.state else {
            return false;
        };
        let panel_key = match self
            .panel_keys
            .iter()
            .position(|&panel_key| panel_key == key)
        {
            Some(0) => Some(PanelKey::Start),
            Some(_) => Some(PanelKey::Select),
            None => None,
        };
        if let Some(panel_key) = panel_key {
            self.option_panel.set_held(panel_key, pressed);
            select.release_song_keys();
            if let Some(screen) = menu.select_screen.ready() {
                screen.set_panel(self.option_panel.panel());
            }
            return true;
        }
        if self.option_panel.panel() == 0 {
            return false;
        }
        let action = menu::lane_of_key(&self.key_bindings, key)
            .and_then(|lane| self.option_panel.action(lane));
        let Some(action) = action.filter(|_| pressed) else {
            return true;
        };
        match action {
            PanelAction::LaneOption { forward } => {
                let option = &mut self.play_options.lane_option;
                *option = if forward {
                    option.next()
                } else {
                    option.previous()
                };
                self.panel_changes_unsaved = true;
            }
            PanelAction::NextTarget => {
                self.play_options.target = self.play_options.target.next();
                // 곡 선택 스킨에 타깃을 보여 줄 자리가 없어 로그로만 확인할 수 있다.
                log::info!("pacemaker target: {}", self.play_options.target.name());
                self.panel_changes_unsaved = true;
            }
            PanelAction::ToggleBga => {
                self.play_options.bga = !self.play_options.bga;
                self.panel_changes_unsaved = true;
            }
            PanelAction::JudgeOffset { step_ms } => {
                let offset_ms = (self.play_options.judge_offset_ms + step_ms).clamp(
                    *prismic_config::OFFSET_MS_RANGE.start(),
                    *prismic_config::OFFSET_MS_RANGE.end(),
                );
                self.panel_changes_unsaved |= offset_ms != self.play_options.judge_offset_ms;
                self.play_options.judge_offset_ms = offset_ms;
            }
        }
        true
    }

    /// 곡 선택 화면이 보여 주는 플레이 설정.
    fn select_settings(&self) -> SelectSettings {
        SelectSettings {
            green_number: self.green_number,
            lane_cover: self.lane_cover,
            judge_offset_ms: self.play_options.judge_offset_ms,
            bga: self.play_options.bga,
            lane_option: self.play_options.lane_option,
            target: self.play_options.target,
        }
    }

    /// 곡 이동 키를 누르고 있으면 곡을 계속 옮긴다.
    fn tick_select(&mut self) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let State::Select(select) = &mut menu.state else {
            return;
        };
        let before = select.position();
        select.tick();
        menu.on_selection_moved(before);
    }
}

/// 곡 이동 키면 방향(참 = 다음 곡).
fn song_key_direction(key: Keycode) -> Option<bool> {
    match key {
        Keycode::Up => Some(false),
        Keycode::Down => Some(true),
        _ => None,
    }
}
