//! 곡 선택·결정·결과 화면을 스킨으로 그린다. 스킨이 없거나 읽지 못하면 `menu`가 글자 화면으로 그린다.
//! 세 화면은 같은 런타임에 화면마다 값(`ScreenValues`)만 바꿔 그린다. LR2·Lua 스킨은 `SelectRenderer`,
//! `.pskin`은 `NativeRenderer`가 그린다(docs/adr/0041-native-skin-groups-shapes-and-events.md).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;

use prismic_bga::{BgaImage, FrameUpdate, VideoFrames};
use prismic_bms::LaneOption;
use prismic_config::{BarScrollStyle, Config, ScreenSkin, SkinPipeline, SkinResolutionChoice};
use prismic_gpu::{ImageRgba8, TextureUploader};
use prismic_library::{ChartEntry, Difficulty, Song};
use prismic_pskin::model::{BarScroll, ImageDef, OffsetDef, Screen};
use prismic_record::{BestRecord, BestRecords, ClearLamp};
use prismic_render::{
    BarInfo, BarKind, BarLabels, BpmGraph, GaugeHistory, GreenNumber, LaneCover,
    LegacyScreenSource, NativeRenderer, NoteColumn, OffsetValue, SelectRenderer, SelectSource,
    SelectState, SpriteList, StreamedImage, SystemFont,
};
use prismic_skin::{
    BAR_LAMP_KIND_COUNT, BAR_LAMP_NO_PLAY, BAR_RANK_KIND_COUNT, NoteChartKind, SceneTimes,
    SelectSkin, SkinImage, SkinImageCache, SkinOffset, SkinResolution, SkinSettings, SystemImage,
    SystemOps,
};

use prismic_skin_loader::{
    NativeSkin, SkinLoadError, load_decide_skin, load_result_skin, load_select_skin,
};
use prismic_text::TextRenderer;

use crate::pacemaker::Target;
use crate::result::{
    BASIS_POINTS_PER_PERCENT, dj_level, points_to_next_dj_level, rate_basis_points, signed,
};
use crate::song_folder::{Folder, FolderEntry};

/// 곡마다 바뀌는 시스템 이미지를 이 크기로 늘여 올린다. BMS에서 흔한 원본 크기다.
const STAGE_FILE_SIZE_PX: [u32; 2] = [640, 480];
const BANNER_SIZE_PX: [u32; 2] = [300, 80];
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const SECONDS_PER_MINUTE: i64 = 60;
const MINUTES_PER_HOUR: i64 = 60;
const NANOS_PER_MINUTE: i64 = SECONDS_PER_MINUTE * NANOS_PER_SECOND;
const HUNDREDTHS: f64 = 100.0;
const HUNDREDTHS_I32: i32 = 100;

/// beatoraja `SkinProperty`의 번호들.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
mod property {
    pub const OPTION_FOLDERBAR: i32 = 1;
    pub const OPTION_SONGBAR: i32 = 2;
    pub const OPTION_PLAYABLEBAR: i32 = 5;
    pub const OPTION_SELECT_BAR_NOT_PLAYED: i32 = 100;
    pub const OPTION_SELECT_BAR_FAILED: i32 = 101;
    pub const OPTION_SELECT_BAR_NORMAL_CLEARED: i32 = 103;
    pub const OPTION_SELECT_BAR_FULL_COMBO_CLEARED: i32 = 105;
    /// 200~207 = 고른 차트 최고 점수의 AAA~F.
    pub const OPTION_1P_AAA: i32 = 200;
    pub const OPTION_1P_F: i32 = 207;
    /// 150 = 난이도 없음(0 또는 범위 밖), 151~155 = BEGINNER~INSANE.
    pub const OPTION_DIFFICULTY0: i32 = 150;
    pub const OPTION_DIFFICULTY5: i32 = 155;
    pub const OPTION_7KEYSONG: i32 = 160;
    pub const OPTION_NO_LN: i32 = 172;
    pub const OPTION_LN: i32 = 173;
    pub const OPTION_NO_BPMCHANGE: i32 = 176;
    pub const OPTION_BPMCHANGE: i32 = 177;
    pub const OPTION_NO_STAGEFILE: i32 = 190;
    pub const OPTION_STAGEFILE: i32 = 191;
    pub const OPTION_NO_BANNER: i32 = 192;
    pub const OPTION_BANNER: i32 = 193;
    pub const OPTION_NO_BACKBMP: i32 = 194;
    pub const OPTION_NO_REPLAYDATA: i32 = 196;
    pub const OPTION_NO_REPLAYDATA2: i32 = 1196;
    pub const OPTION_NO_REPLAYDATA3: i32 = 1199;
    pub const OPTION_NO_REPLAYDATA4: i32 = 1202;

    pub const NUMBER_SCORE: i32 = 71;
    pub const NUMBER_TOTALNOTES: i32 = 74;
    pub const NUMBER_MAXCOMBO: i32 = 75;
    pub const NUMBER_MISSCOUNT: i32 = 76;
    pub const NUMBER_PLAYCOUNT: i32 = 77;
    pub const NUMBER_CLEARCOUNT: i32 = 78;
    pub const NUMBER_MAXBPM: i32 = 90;
    pub const NUMBER_MINBPM: i32 = 91;
    pub const NUMBER_MAINBPM: i32 = 92;
    pub const NUMBER_PLAYLEVEL: i32 = 96;
    pub const NUMBER_SCORE_RATE: i32 = 102;
    pub const NUMBER_SCORE_RATE_AFTERDOT: i32 = 103;
    /// 110~114 = PGREAT, GREAT, GOOD, BAD, POOR.
    pub const NUMBER_PERFECT: i32 = 110;
    /// 고른 바 번호 ÷ 바 수(`#SRC_SLIDER` 종류 1).
    pub const RATE_MUSICSELECT_POSITION: i32 = 1;
    /// 선택한 곡의 최고 EX 점수 ÷ 최대 EX 점수(`#SRC_BARGRAPH` 종류 47).
    pub const RATE_EXSCORE: i32 = 147;
    pub const NUMBER_POOR: i32 = 114;
    /// 350~353 = 건반 일반, 건반 LN, 스크래치 일반, 스크래치 LN 노트 수.
    pub const NUMBER_TOTALNOTE_NORMAL: i32 = 350;
    pub const NUMBER_TOTALNOTE_LN: i32 = 351;
    pub const NUMBER_TOTALNOTE_SCRATCH: i32 = 352;
    pub const NUMBER_TOTALNOTE_SCRATCH_LN: i32 = 353;
    pub const NUMBER_DENSITY_AVERAGE: i32 = 364;
    pub const NUMBER_DENSITY_AVERAGE_AFTERDOT: i32 = 365;
    pub const NUMBER_SONGGAUGE_TOTAL: i32 = 368;
    pub const NUMBER_SONGLENGTH_MINUTE: i32 = 1163;
    pub const NUMBER_SONGLENGTH_SECOND: i32 = 1164;
    pub const NUMBER_TOTALPLAYCOUNT: i32 = 30;
    pub const NUMBER_TOTALCLEARCOUNT: i32 = 31;
    pub const NUMBER_TOTALFAILCOUNT: i32 = 32;
    pub const NUMBER_MAXSCORE: i32 = 72;
    pub const NUMBER_POINT: i32 = 100;
    pub const NUMBER_DIFF_NEXTRANK: i32 = 154;
    pub const NUMBER_FOLDER_TOTALSONGS: i32 = 300;
    pub const NUMBER_MISS: i32 = 420;
    pub const NUMBER_COMBOBREAK: i32 = 425;
    pub const BUTTON_GAUGE_1P: i32 = 40;
    pub const BUTTON_RANDOM_1P: i32 = 42;
    pub const BUTTON_RANDOM_2P: i32 = 43;
    pub const BUTTON_DPOPTION: i32 = 54;
    pub const BUTTON_HSFIX: i32 = 55;
    pub const BUTTON_BGA: i32 = 72;
    /// 숫자 77(플레이 횟수)과 번호가 같지만 버튼은 페이스메이커 타깃이다.
    pub const BUTTON_TARGET: i32 = 77;
    pub const NUMBER_JUDGETIMING: i32 = 12;
    pub const NUMBER_HISPEED: i32 = 310;
    pub const NUMBER_HISPEED_AFTERDOT: i32 = 311;
    pub const NUMBER_DURATION: i32 = 312;
    pub const NUMBER_DURATION_GREEN: i32 = 313;
    pub const STRING_DIRECTORY: i32 = 1000;

    pub const STRING_TITLE: i32 = 10;
    pub const STRING_SUBTITLE: i32 = 11;
    pub const STRING_FULLTITLE: i32 = 12;
    pub const STRING_GENRE: i32 = 13;
    pub const STRING_ARTIST: i32 = 14;
    pub const STRING_SUBARTIST: i32 = 15;
    pub const STRING_FULLARTIST: i32 = 16;
}

/// 창을 열기 전에 GPU에 올릴 정지 이미지. 창이 떠 있는 동안 살아 있어야 한다.
pub(crate) struct SkinImages {
    images: Vec<Option<SkinImage>>,
}

impl SkinImages {
    pub(crate) fn len(&self) -> usize {
        self.images.len()
    }

    pub(crate) fn image(&self, index: usize) -> Option<ImageRgba8<'_>> {
        let image = self.images.get(index)?.as_ref()?;
        Some(ImageRgba8 {
            width: image.width,
            height: image.height,
            rgba: &image.rgba,
        })
    }
}

struct LoopingVideo {
    slot: usize,
    frames: VideoFrames,
}

struct SystemSlot {
    slot: usize,
    kind: SystemImage,
    /// 지금 고른 차트의 이미지를 올렸다.
    present: bool,
    /// 이전 곡 이미지가 남지 않도록 투명으로 올렸다.
    cleared: bool,
}

/// `.pskin` 화면 스킨에만 쓰는 설정.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NativeSkinOptions {
    /// `.pskin`은 `Native`에서만 읽는다(docs/adr/0040-native-skin-format.md).
    pub pipeline: SkinPipeline,
    /// `None`이면 스킨이 정한 대로 움직인다.
    pub bar_scroll: Option<BarScrollStyle>,
}

impl NativeSkinOptions {
    pub(crate) fn of(config: &Config) -> Self {
        Self {
            pipeline: config.experimental.skin_pipeline,
            bar_scroll: config.select.bar_scroll,
        }
    }
}

enum ScreenRenderer {
    Legacy(Box<SelectRenderer>),
    Native {
        renderer: Box<NativeRenderer>,
        /// `CompiledSkin::offsets` 순서의 사용자 오프셋.
        custom_offsets: Vec<OffsetValue>,
    },
}

/// 스킨으로 그리는 곡 선택·결정·결과 화면. 스트리밍 슬롯 순서: 글자 아틀라스, 동영상들, 시스템 이미지들.
pub(crate) struct SkinnedScreen {
    renderer: ScreenRenderer,
    coordinate_size_px: [u32; 2],
    scene_times: SceneTimes,
    videos: Vec<LoopingVideo>,
    system_slots: Vec<SystemSlot>,
    loader: SystemImageLoader,
    /// 시스템 슬롯을 지울 때 올리는 0 바이트. 가장 큰 슬롯 크기만큼 미리 잡는다.
    blank_rgba: Vec<u8>,
    epoch: Instant,
    state: Option<SelectState>,
    atlas_image: usize,
}

/// 창을 열기 전에 올릴 것과 화면 런타임. 스트리밍 텍스처 크기는 슬롯 순서다.
pub(crate) struct LoadedScreen {
    pub images: SkinImages,
    pub streaming_sizes_px: Vec<[u32; 2]>,
    pub screen: SkinnedScreen,
}

/// 곡 선택 스킨을 읽고 동영상을 연다. 스킨이 설정되지 않았거나 읽지 못하면 `None`이다(경고를 남긴다).
/// `atlas_size_px`는 글자 아틀라스 크기이고 스트리밍 슬롯 0이 된다.
pub(crate) fn load_select(
    skin: &ScreenSkin,
    skins_dir: &Path,
    atlas_size_px: [u32; 2],
    native: NativeSkinOptions,
) -> Option<LoadedScreen> {
    load(
        skin,
        skins_dir,
        atlas_size_px,
        native,
        Screen::Select,
        load_select_skin,
    )
}

/// 결정 화면 스킨을 읽는다. 나머지는 `load_select`와 같다.
pub(crate) fn load_decide(
    skin: &ScreenSkin,
    skins_dir: &Path,
    atlas_size_px: [u32; 2],
    native: NativeSkinOptions,
) -> Option<LoadedScreen> {
    load(
        skin,
        skins_dir,
        atlas_size_px,
        native,
        Screen::Decide,
        load_decide_skin,
    )
}

/// 결과 화면 스킨을 읽는다. `#IF`는 `system_ops`(클리어 여부)로 평가한다. `.pskin`은 클리어 여부를
/// 식으로 보므로 `system_ops`를 쓰지 않는다. 나머지는 `load_select`와 같다.
pub(crate) fn load_result(
    skin: &ScreenSkin,
    skins_dir: &Path,
    atlas_size_px: [u32; 2],
    native: NativeSkinOptions,
    system_ops: &SystemOps,
) -> Option<LoadedScreen> {
    load(
        skin,
        skins_dir,
        atlas_size_px,
        native,
        Screen::Result,
        |path, root, settings| load_result_skin(path, root, settings, system_ops),
    )
}

/// 설정 파일의 화면 스킨 선택을 스킨 로더 설정으로 옮긴다.
pub(crate) fn skin_settings(screen_skin: &ScreenSkin) -> SkinSettings {
    SkinSettings {
        option_choices: screen_skin.options.clone(),
        file_choices: screen_skin.files.clone(),
        offsets: screen_skin
            .offsets
            .iter()
            .map(|(title, value)| {
                let offset = SkinOffset {
                    x: value.x,
                    y: value.y,
                    w: value.w,
                    h: value.h,
                    r: value.r,
                    a: value.a,
                };
                (title.clone(), offset)
            })
            .collect(),
        resolution_override: screen_skin.resolution.map(|choice| {
            let (width_px, height_px) = match choice {
                SkinResolutionChoice::Sd => (640, 480),
                SkinResolutionChoice::Hd => (1280, 720),
                SkinResolutionChoice::Fullhd => (1920, 1080),
                SkinResolutionChoice::Uhd => (3840, 2160),
            };
            SkinResolution {
                width_px,
                height_px,
            }
        }),
    }
}

fn load(
    screen_skin: &ScreenSkin,
    skins_dir: &Path,
    atlas_size_px: [u32; 2],
    native: NativeSkinOptions,
    screen: Screen,
    load_legacy: impl FnOnce(&Path, &Path, &SkinSettings) -> Result<SelectSkin, SkinLoadError>,
) -> Option<LoadedScreen> {
    let relative = screen_skin.path.as_ref()?;
    let path = skins_dir.join(relative);
    let settings = skin_settings(screen_skin);
    let loaded = if prismic_skin_loader::is_native_skin(&path) {
        load_native(&path, &settings, native.pipeline, screen).map(|skin| {
            log::info!(
                "{screen:?} skin: {} (native), {} parts",
                skin.skin.title,
                skin.skin.walk_parts().count()
            );
            build_native(skin, screen_skin, native.bar_scroll, atlas_size_px)
        })
    } else {
        load_legacy(&path, skins_dir, &settings).map(|skin| {
            log::info!(
                "{screen:?} skin: {} ({} objects)",
                skin.header.title,
                skin.objects.len()
            );
            build_legacy(skin, atlas_size_px)
        })
    };
    loaded
        .inspect_err(|error| {
            log::warn!(
                "{screen:?} skin {}: {error}; using the plain screen",
                path.display()
            );
        })
        .ok()
}

fn load_native(
    path: &Path,
    settings: &SkinSettings,
    pipeline: SkinPipeline,
    screen: Screen,
) -> Result<NativeSkin, SkinLoadError> {
    require_native_pipeline(pipeline)?;
    prismic_skin_loader::load_native_skin(
        path,
        screen,
        &prismic_skin_loader::native_settings(settings),
        &SkinImageCache::default(),
    )
}

/// `.pskin`을 읽기 전에 부른다. 새 경로를 켜지 않았으면 에러다.
pub(crate) fn require_native_pipeline(pipeline: SkinPipeline) -> Result<(), SkinLoadError> {
    match pipeline {
        SkinPipeline::Native => Ok(()),
        SkinPipeline::Legacy => Err(
            "a .pskin skin needs [experimental] skin_pipeline = \"native\" in config.toml".into(),
        ),
    }
}

/// `skin.offsets` 순서의 사용자 오프셋.
pub(crate) fn custom_offsets(offsets: &[OffsetDef], screen_skin: &ScreenSkin) -> Vec<OffsetValue> {
    offsets
        .iter()
        .map(|def| custom_offset(def, screen_skin))
        .collect()
}

/// LR2 오프셋 알파(0~255)를 비율로 바꾼다(옛 경로 `DstOffset::from_skin`과 같다).
const OFFSET_ALPHA_MAX: f32 = 255.0;

/// 스킨이 선언하지 않은 축은 0이다(docs/skin-format.md 4.3절).
fn custom_offset(def: &OffsetDef, skin_settings: &ScreenSkin) -> OffsetValue {
    let Some(value) = skin_settings.offsets.get(&def.title) else {
        return OffsetValue::default();
    };
    let axis = |allowed: bool, value: i32| if allowed { value as f32 } else { 0.0 };
    OffsetValue {
        x_px: axis(def.axes.x, value.x),
        up_px: axis(def.axes.y, value.y),
        w_px: axis(def.axes.w, value.w),
        h_px: axis(def.axes.h, value.h),
        alpha: axis(def.axes.alpha, value.a) / OFFSET_ALPHA_MAX,
        angle_deg: axis(def.axes.angle, value.r),
    }
}

/// 사용자가 고른 스크롤 방식. 스킨이 이미 그 방식이면 스킨의 스프링 값을 그대로 쓴다.
fn chosen_bar_scroll(skin: BarScroll, style: Option<BarScrollStyle>) -> BarScroll {
    match (style, skin) {
        (None, _) | (Some(BarScrollStyle::Spring), BarScroll::Spring(_)) => skin,
        (Some(BarScrollStyle::Classic), _) => BarScroll::Classic,
        (Some(BarScrollStyle::Spring), BarScroll::Classic) => BarScroll::default_spring(),
    }
}

/// 정지 이미지 뒤에 두는 스트리밍 텍스처. 슬롯 순서: 글자 아틀라스, 동영상들, 시스템 이미지들.
struct StreamingImages {
    sizes_px: Vec<[u32; 2]>,
    streamed: Vec<StreamedImage>,
    videos: Vec<LoopingVideo>,
    system_slots: Vec<SystemSlot>,
}

impl StreamingImages {
    /// `videos`와 `system_images`는 (스킨 이미지 번호, 내용)이다. `static_count`는 정지 이미지 텍스처 수다.
    fn open<'a>(
        static_count: usize,
        atlas_size_px: [u32; 2],
        videos: impl Iterator<Item = (usize, &'a Path)>,
        system_images: impl Iterator<Item = (usize, SystemImage)>,
    ) -> Self {
        let mut images = Self {
            sizes_px: vec![atlas_size_px],
            streamed: Vec::new(),
            videos: Vec::new(),
            system_slots: Vec::new(),
        };
        for (skin_image, path) in videos {
            match prismic_bga::open_looping_video(path) {
                Ok((info, frames)) => {
                    let slot = images.add(static_count, skin_image, [info.width, info.height]);
                    images.videos.push(LoopingVideo { slot, frames });
                }
                Err(error) => log::warn!("skin video {}: {error}", path.display()),
            }
        }
        for (skin_image, kind) in system_images {
            let slot = images.add(static_count, skin_image, system_image_size(kind));
            images.system_slots.push(SystemSlot {
                slot,
                kind,
                present: false,
                cleared: false,
            });
        }
        images
    }

    fn add(&mut self, static_count: usize, skin_image: usize, size_px: [u32; 2]) -> usize {
        let slot = self.sizes_px.len();
        self.sizes_px.push(size_px);
        self.streamed.push(StreamedImage {
            skin_image,
            gpu_image: static_count + slot,
            size_px,
        });
        slot
    }
}

fn build_legacy(mut skin: SelectSkin, atlas_size_px: [u32; 2]) -> LoadedScreen {
    let streaming = StreamingImages::open(
        skin.images.len(),
        atlas_size_px,
        skin.videos
            .iter()
            .map(|video| (video.image, video.path.as_path())),
        skin.system_images
            .iter()
            .map(|system| (system.image, system.kind)),
    );
    let renderer = SelectRenderer::new(&skin, &streaming.streamed);
    let resolution = skin.header.resolution;
    build(
        std::mem::take(&mut skin.images),
        streaming,
        ScreenRenderer::Legacy(Box::new(renderer)),
        [resolution.width_px, resolution.height_px],
        skin.scene_times,
    )
}

fn build_native(
    native: NativeSkin,
    screen_skin: &ScreenSkin,
    bar_scroll: Option<BarScrollStyle>,
    atlas_size_px: [u32; 2],
) -> LoadedScreen {
    let NativeSkin { skin, images, .. } = native;
    let streaming = StreamingImages::open(
        images.len(),
        atlas_size_px,
        skin.videos
            .iter()
            .enumerate()
            .map(|(index, path)| (skin.images.len() + index, path.as_path())),
        skin.images
            .iter()
            .enumerate()
            .filter_map(|(index, image)| match image {
                ImageDef::System(kind) => Some((index, prismic_skin_loader::system_image(*kind))),
                ImageDef::File(_) => None,
            }),
    );
    let sizes: Vec<_> = images
        .iter()
        .map(|image| image.as_ref().map(|image| [image.width, image.height]))
        .collect();
    let coordinate_size_px = [skin.width, skin.height];
    let scene_times = SceneTimes {
        start_input_ms: skin.scene.input_start_ms,
        load_start_ms: skin.scene.load_start_ms,
        load_end_ms: skin.scene.load_end_ms,
        play_start_ms: skin.scene.play_start_ms,
        fade_out_ms: skin.scene.fade_out_ms,
        close_ms: skin.scene.close_ms,
        finish_margin_ms: skin.scene.finish_margin_ms,
        scene_ms: skin.scene.scene_ms,
    };
    let custom_offsets = custom_offsets(&skin.offsets, screen_skin);
    let mut renderer = NativeRenderer::new(skin, &sizes);
    renderer.set_bar_scroll(chosen_bar_scroll(renderer.bar_scroll(), bar_scroll));
    for streamed in &streaming.streamed {
        renderer.stream_image(*streamed);
    }
    build(
        images,
        streaming,
        ScreenRenderer::Native {
            renderer: Box::new(renderer),
            custom_offsets,
        },
        coordinate_size_px,
        scene_times,
    )
}

fn build(
    images: Vec<Option<SkinImage>>,
    streaming: StreamingImages,
    renderer: ScreenRenderer,
    coordinate_size_px: [u32; 2],
    scene_times: SceneTimes,
) -> LoadedScreen {
    let blank_len = streaming
        .system_slots
        .iter()
        .map(|slot| system_image_len(slot.kind))
        .max()
        .unwrap_or(0);
    let screen = SkinnedScreen {
        renderer,
        coordinate_size_px,
        scene_times,
        videos: streaming.videos,
        system_slots: streaming.system_slots,
        loader: SystemImageLoader::start(),
        blank_rgba: vec![0; blank_len],
        epoch: Instant::now(),
        state: None,
        atlas_image: images.len(),
    };
    LoadedScreen {
        images: SkinImages { images },
        streaming_sizes_px: streaming.sizes_px,
        screen,
    }
}

/// 곡마다 바뀌는 시스템 이미지를 줄여 올릴 크기.
pub(crate) fn system_image_size(kind: SystemImage) -> [u32; 2] {
    match kind {
        SystemImage::StageFile | SystemImage::BackBmp => STAGE_FILE_SIZE_PX,
        SystemImage::Banner => BANNER_SIZE_PX,
    }
}

fn system_image_len(kind: SystemImage) -> usize {
    let [width, height] = system_image_size(kind);
    width as usize * height as usize * 4
}

impl SkinnedScreen {
    pub(crate) fn coordinate_size_px(&self) -> [u32; 2] {
        self.coordinate_size_px
    }

    pub(crate) fn atlas_image(&self) -> usize {
        self.atlas_image
    }

    fn now_ns(&self) -> i64 {
        i64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(i64::MAX)
    }

    pub(crate) fn scene_times(&self) -> SceneTimes {
        self.scene_times
    }

    /// 화면을 (다시) 시작한다. 씬 타이머가 여기서 0이 된다.
    pub(crate) fn start(&mut self, images: SystemImagePaths<'_>) {
        let now_ns = self.now_ns();
        self.state = Some(SelectState::new(now_ns, self.scene_times.start_input_ms));
        if let ScreenRenderer::Native { renderer, .. } = &mut self.renderer {
            renderer.reset();
        }
        self.request_system_images(images);
    }

    /// `start` 뒤 지난 시간(ms). 시작하지 않았으면 0이다.
    pub(crate) fn scene_elapsed_ms(&self) -> i64 {
        let now_ns = self.now_ns();
        self.state
            .as_ref()
            .map_or(0, |state| state.scene_elapsed_ms(now_ns))
    }

    /// 페이드아웃 타이머를 켠다. 이미 켜져 있으면 그대로 둔다.
    pub(crate) fn start_fadeout(&mut self) {
        let now_ns = self.now_ns();
        if let Some(state) = &mut self.state {
            state.start_fadeout(now_ns);
        }
    }

    /// 페이드아웃을 시작한 뒤 지난 시간(ms). 시작하지 않았으면 `None`.
    pub(crate) fn fadeout_elapsed_ms(&self) -> Option<i64> {
        let now_ns = self.now_ns();
        self.state.as_ref()?.fadeout_elapsed_ms(now_ns)
    }

    /// `#STARTINPUT` 전에는 곡을 옮기지 않는다.
    pub(crate) fn accepts_input(&self) -> bool {
        self.state.as_ref().is_some_and(SelectState::accepts_input)
    }

    /// 열린 옵션 패널(0 = 닫힘, 1~3).
    pub(crate) fn set_panel(&mut self, panel: usize) {
        let now_ns = self.now_ns();
        if let Some(state) = &mut self.state {
            state.set_panel(panel, now_ns);
        }
    }

    pub(crate) fn on_selection_changed(&mut self, images: SystemImagePaths<'_>) {
        let now_ns = self.now_ns();
        if let Some(state) = &mut self.state {
            state.on_selection_changed(now_ns);
        }
        self.request_system_images(images);
    }

    fn request_system_images(&mut self, images: SystemImagePaths<'_>) {
        for slot in &mut self.system_slots {
            slot.present = false;
            slot.cleared = false;
        }
        let jobs = self
            .system_slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let path = match slot.kind {
                    SystemImage::StageFile => images.stage_file?,
                    SystemImage::Banner => images.banner?,
                    SystemImage::BackBmp => return None,
                };
                Some((index, path.to_path_buf(), system_image_size(slot.kind)))
            })
            .collect();
        self.loader.request(jobs);
    }

    /// `screen_scale`은 스킨 1px이 차지하는 화면 px 수다.
    pub(crate) fn draw(
        &mut self,
        values: &dyn ScreenValues,
        text: &mut TextRenderer,
        sprites: &mut SpriteList,
        uploader: &mut TextureUploader<'_>,
        screen_scale: f32,
    ) {
        let now_ns = self.now_ns();
        let Some(state) = &mut self.state else {
            return;
        };
        state.update(now_ns);
        // 동영상은 스킨을 읽을 때 연 시각(`epoch`)부터 재생한다.
        for video in &mut self.videos {
            video.frames.advance(now_ns);
            if let Some(FrameUpdate::Frame { rgba, .. }) = video.frames.take_update(0) {
                uploader.upload(video.slot, rgba);
            }
        }
        // 새 곡에 이미지가 없거나 디코딩 중일 때 이전 곡 이미지가 보이지 않게 한다.
        // 같은 프레임에 온 결과는 아래에서 나중에 올리므로 이것을 덮어쓴다.
        for slot in &mut self.system_slots {
            if slot.present || slot.cleared {
                continue;
            }
            let blank_len = system_image_len(slot.kind);
            if let Some(blank) = self.blank_rgba.get(..blank_len) {
                uploader.upload(slot.slot, blank);
            }
            slot.cleared = true;
        }
        while let Some(loaded) = self.loader.poll() {
            let Some(slot) = self.system_slots.get_mut(loaded.index) else {
                continue;
            };
            slot.present = true;
            uploader.upload(slot.slot, &loaded.image.rgba);
        }
        let presence = SystemPresence::of(&self.system_slots);
        let source = SourceWithPresence { values, presence };
        let mut font = AtlasFont {
            text,
            image: self.atlas_image,
        };
        match &mut self.renderer {
            ScreenRenderer::Legacy(renderer) => {
                renderer.draw(state, &source, &mut font, now_ns, sprites);
            }
            ScreenRenderer::Native {
                renderer,
                custom_offsets,
            } => {
                let source = LegacyScreenSource {
                    state,
                    values: &source,
                    custom_offsets,
                    now_ns,
                };
                renderer.draw(now_ns, &source, None, &mut font, sprites, screen_scale);
            }
        }
    }
}

/// 화면에 보여줄 곡의 시스템 이미지 파일.
#[derive(Clone, Copy, Default)]
pub(crate) struct SystemImagePaths<'a> {
    pub stage_file: Option<&'a Path>,
    pub banner: Option<&'a Path>,
}

impl<'a> SystemImagePaths<'a> {
    pub(crate) fn of_chart(chart: Option<&'a ChartEntry>) -> Self {
        Self {
            stage_file: chart.and_then(|chart| chart.stage_file.as_deref()),
            banner: chart.and_then(|chart| chart.banner.as_deref()),
        }
    }
}

/// 곡별 시스템 이미지를 실제로 올렸는지. 스킨 op(190~193)가 본다.
#[derive(Clone, Copy, Default)]
pub(crate) struct SystemPresence {
    pub stage_file: bool,
    pub banner: bool,
}

impl SystemPresence {
    fn of(slots: &[SystemSlot]) -> Self {
        let mut presence = Self::default();
        for slot in slots.iter().filter(|slot| slot.present) {
            match slot.kind {
                SystemImage::StageFile => presence.stage_file = true,
                SystemImage::Banner => presence.banner = true,
                SystemImage::BackBmp => {}
            }
        }
        presence
    }
}

/// 바 목록과 지금 고른 바. `menu`의 선곡 상태를 빌려 스킨에 보여준다.
pub(crate) struct SelectView<'a> {
    pub songs: &'a [Song],
    pub folders: &'a [Folder],
    /// 열린 폴더의 곡 바. `None`이면 최상위라 바는 `folders`다.
    pub entries: Option<&'a [FolderEntry]>,
    /// 지금 바 목록의 인덱스.
    pub cursor: usize,
    /// 곡 바를 골랐을 때 그 곡의 `Song::charts` 인덱스.
    pub chart: usize,
    pub preferred: Difficulty,
    /// 제목과 부제를 이은 것(폴더 바면 폴더 제목). 매 프레임 만들지 않도록 바를 고를 때 만든다.
    pub full_title: &'a str,
    pub full_artist: &'a str,
    pub best_records: &'a BestRecords,
    /// 고른 차트의 노트 종류 분포. 고른 차트가 바뀔 때만 다시 채운다.
    pub note_columns: &'a [NoteColumn],
    /// `SelectSource::bar_scroll`.
    pub bar_scroll: f32,
    /// `SelectSource::bar_list_id`.
    pub list_id: u64,
    /// 열린 폴더 제목. 최상위면 빈 문자열이다.
    pub directory: &'a str,
    pub play_totals: PlayTotals,
    pub settings: SelectSettings,
}

/// 곡 선택 화면이 보여 주는 플레이 설정. 옵션 패널로 바뀐다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SelectSettings {
    pub green_number: GreenNumber,
    pub lane_cover: LaneCover,
    pub judge_offset_ms: i32,
    pub bga: bool,
    pub lane_option: LaneOption,
    pub target: Target,
}

/// `BestRecord::ex_score_counts` 인덱스(`prismic_record::JUDGMENT_KIND_COUNT` 순서).
const BAD_INDEX: usize = 3;
const POOR_INDEX: usize = 4;
const EMPTY_POOR_INDEX: usize = 5;
/// beatoraja `PlayConfig`의 HS 고정 번호 1(FIX_HISPEED_STARTBPM). IIDX FHS는 곡 시작 BPM으로 녹색 숫자를 맞춘다(ADR 0012).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/PlayConfig.java
const HSFIX_START_BPM: i32 = 1;
/// beatoraja `GrooveGauge.NORMAL`(ASSIST EASY 0, EASY 1, NORMAL 2…). 게이지는 IIDX NORMAL만 구현한다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/GrooveGauge.java
const GAUGE_NORMAL: i32 = 2;
const BGA_ON: i32 = 0;
const BGA_OFF: i32 = 2;
/// 녹색 숫자 1 = 1/600초이므로 ms는 녹색 × 5 / 3이다(플레이 화면 `NUMBER_DURATION`과 같다).
const DURATION_MS_PER_GREEN_NUMERATOR: u32 = 5;
const DURATION_MS_PER_GREEN_DENOMINATOR: u32 = 3;
const HI_SPEED_HUNDREDTHS: f64 = 100.0;

/// 모든 차트 기록의 플레이·클리어 횟수 합. 기록이 바뀔 때만 다시 센다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PlayTotals {
    pub plays: u32,
    pub clears: u32,
}

impl PlayTotals {
    pub(crate) fn of(best_records: &BestRecords) -> Self {
        best_records
            .values()
            .fold(Self::default(), |totals, best| Self {
                plays: totals.plays.saturating_add(best.play_count),
                clears: totals.clears.saturating_add(best.clear_count),
            })
    }
}

impl SelectView<'_> {
    fn chart(&self) -> Option<&ChartEntry> {
        let entry = self.entries?.get(self.cursor)?;
        self.songs.get(entry.song)?.charts.get(self.chart)
    }

    fn selected_folder(&self) -> Option<&Folder> {
        match self.entries {
            Some(_) => None,
            None => self.folders.get(self.cursor),
        }
    }

    fn folder_bar(folder: &Folder) -> BarInfo<'_> {
        BarInfo {
            kind: BarKind::Folder,
            title: &folder.title,
            level: None,
            difficulty: 0,
            lamp: folder.lamp(),
            labels: BarLabels::default(),
            lamp_distribution: folder.lamp_counts,
            rank_distribution: folder.rank_counts,
        }
    }

    fn best_of(&self, chart: &ChartEntry) -> Option<&BestRecord> {
        self.best_records.get(&chart.sha256)
    }

    fn selected_best(&self) -> Option<&BestRecord> {
        self.best_of(self.chart()?)
    }

    fn selected_lamp(&self) -> ClearLamp {
        self.selected_best()
            .map_or(ClearLamp::NoPlay, |best| best.lamp)
    }
}

/// `#SRC_BAR_LAMP` 번호. beatoraja `LR2SelectSkinLoader.lampg`가 LR2 번호 3을 NORMAL, 6을 FULL COMBO에 쓴다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SelectSkinLoader.java
pub(crate) fn bar_lamp(lamp: ClearLamp) -> usize {
    match lamp {
        ClearLamp::NoPlay => BAR_LAMP_NO_PLAY,
        ClearLamp::Failed => 1,
        ClearLamp::Clear => 3,
        ClearLamp::FullCombo => 6,
    }
}

/// 화면마다 스킨에 보여줄 값. 번호는 beatoraja `SkinProperty`의 OPTION_*, NUMBER_*, STRING_*다.
/// 곡 바가 없는 화면은 `bar_count`를 0으로 두면 `bar`·`selected_bar`가 불리지 않는다.
pub(crate) trait ScreenValues {
    fn bar_count(&self) -> usize {
        0
    }
    fn bar(&self, _index: usize) -> BarInfo<'_> {
        BarInfo {
            kind: BarKind::Song,
            title: "",
            level: None,
            difficulty: 0,
            lamp: BAR_LAMP_NO_PLAY,
            labels: BarLabels::default(),
            lamp_distribution: [0; BAR_LAMP_KIND_COUNT],
            rank_distribution: [0; BAR_RANK_KIND_COUNT],
        }
    }
    fn selected_bar(&self) -> usize {
        0
    }
    /// `id`는 양수. 모르는 op는 거짓이다.
    fn op(&self, id: i32, presence: SystemPresence) -> bool;
    fn number(&self, id: i32) -> Option<i32>;
    /// `SelectSource::button`.
    fn button(&self, id: i32) -> Option<i32> {
        self.number(id)
    }
    fn text(&self, id: i32) -> &str;
    /// 0~1. beatoraja는 곡 선택 밖에서 선택한 곡의 점수 막대를 0으로 둔다.
    fn rate(&self, _id: i32) -> f32 {
        0.0
    }
    /// 결과 화면 게이지 그래프. 다른 화면은 없다.
    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        None
    }
    /// 노트 분포 그래프(곡 선택은 노트 종류만, 결과는 세 종류 모두). 다른 화면은 비어 있다.
    fn note_distribution(&self, _kind: NoteChartKind) -> &[NoteColumn] {
        &[]
    }
    /// 곡 선택 BPM 그래프. 다른 화면은 없다.
    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        None
    }
    /// 곡 선택 바 움직임(`SelectSource::bar_scroll`). 다른 화면은 0이다.
    fn bar_scroll(&self) -> f32 {
        0.0
    }
    /// `SelectSource::bar_list_id`.
    fn bar_list_id(&self) -> u64 {
        0
    }
}

struct SourceWithPresence<'a> {
    values: &'a dyn ScreenValues,
    presence: SystemPresence,
}

impl SelectSource for SourceWithPresence<'_> {
    fn bar_count(&self) -> usize {
        self.values.bar_count()
    }

    fn bar(&self, index: usize) -> BarInfo<'_> {
        self.values.bar(index)
    }

    fn selected_bar(&self) -> usize {
        self.values.selected_bar()
    }

    fn op(&self, id: i32) -> bool {
        self.values.op(id, self.presence)
    }

    fn number(&self, id: i32) -> Option<i32> {
        self.values.number(id)
    }

    fn button(&self, id: i32) -> Option<i32> {
        self.values.button(id)
    }

    fn text(&self, id: i32) -> &str {
        self.values.text(id)
    }

    fn rate(&self, id: i32) -> f32 {
        self.values.rate(id)
    }

    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        self.values.gauge_history()
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        self.values.note_distribution(kind)
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        self.values.bpm_graph()
    }

    fn bar_scroll(&self) -> f32 {
        self.values.bar_scroll()
    }

    fn bar_list_id(&self) -> u64 {
        self.values.bar_list_id()
    }
}

/// 곡 바에 보여줄 차트: `candidates`(`Song::charts` 인덱스, 오름차순) 중 기억한 난이도와 가장 가까운 차트.
/// 같으면 낮은 쪽이다. `candidates`가 비어 있으면 0이다.
pub(crate) fn preferred_chart(song: &Song, candidates: &[usize], preferred: Difficulty) -> usize {
    let preferred = preferred as i32;
    candidates
        .iter()
        .copied()
        .min_by_key(|&chart| (song.charts[chart].difficulty as i32 - preferred).abs())
        .unwrap_or(0)
}

/// LR2 난이도 번호(1 = BEGINNER … 5 = INSANE, 0 = 없음).
pub(crate) fn difficulty_number(difficulty: Difficulty) -> usize {
    match difficulty {
        Difficulty::Beginner => 1,
        Difficulty::Normal => 2,
        Difficulty::Hyper => 3,
        Difficulty::Another => 4,
        Difficulty::Leggendaria => 5,
        Difficulty::Unknown => 0,
    }
}

impl ScreenValues for SelectView<'_> {
    fn bar_count(&self) -> usize {
        self.entries
            .map_or(self.folders.len(), <[FolderEntry]>::len)
    }

    fn bar(&self, index: usize) -> BarInfo<'_> {
        let Some(entries) = self.entries else {
            return Self::folder_bar(&self.folders[index]);
        };
        let entry = &entries[index];
        let song = &self.songs[entry.song];
        let chart = if index == self.cursor {
            self.chart
        } else {
            preferred_chart(song, &entry.charts, self.preferred)
        };
        let chart = song.charts.get(chart);
        BarInfo {
            kind: BarKind::Song,
            title: chart.map_or(&song.title, |chart| &chart.title),
            level: chart.and_then(|chart| chart.play_level).map(i32::from),
            difficulty: chart.map_or(0, |chart| difficulty_number(chart.difficulty)),
            lamp: bar_lamp(
                chart
                    .and_then(|chart| self.best_of(chart))
                    .map_or(ClearLamp::NoPlay, |best| best.lamp),
            ),
            labels: chart.map_or(BarLabels::default(), |chart| BarLabels {
                charge_note: chart.details.has_long_notes,
                mine: chart.details.has_mines,
                random: chart.details.has_random,
            }),
            lamp_distribution: [0; BAR_LAMP_KIND_COUNT],
            rank_distribution: [0; BAR_RANK_KIND_COUNT],
        }
    }

    fn selected_bar(&self) -> usize {
        self.cursor
    }

    fn op(&self, id: i32, presence: SystemPresence) -> bool {
        use property::*;
        let chart = self.chart();
        let difficulty = chart.map_or(0, |chart| difficulty_number(chart.difficulty)) as i32;
        match id {
            OPTION_SONGBAR | OPTION_PLAYABLEBAR => chart.is_some(),
            OPTION_SELECT_BAR_NOT_PLAYED => {
                chart.is_some() && self.selected_lamp() == ClearLamp::NoPlay
            }
            OPTION_SELECT_BAR_FAILED => self.selected_lamp() == ClearLamp::Failed,
            OPTION_SELECT_BAR_NORMAL_CLEARED => self.selected_lamp() == ClearLamp::Clear,
            OPTION_SELECT_BAR_FULL_COMBO_CLEARED => self.selected_lamp() == ClearLamp::FullCombo,
            // beatoraja는 기록이 없으면 노트 수를 0으로 보고 어느 랭크 op도 켜지 않는다(`ScoreDataProperty.update`).
            OPTION_1P_AAA..=OPTION_1P_F => self
                .selected_best()
                .filter(|best| best.note_count > 0)
                .is_some_and(|best| {
                    id - OPTION_1P_AAA == dj_level(best.ex_score, best.note_count * 2)
                }),
            OPTION_FOLDERBAR => self.selected_folder().is_some(),
            OPTION_DIFFICULTY0..=OPTION_DIFFICULTY5 => {
                chart.is_some() && id - OPTION_DIFFICULTY0 == difficulty
            }
            OPTION_7KEYSONG => chart.is_some(),
            OPTION_NO_LN => chart.is_some_and(|chart| !chart.details.has_long_notes),
            OPTION_LN => chart.is_some_and(|chart| chart.details.has_long_notes),
            OPTION_NO_BPMCHANGE => chart.is_some_and(|chart| !chart.details.has_bpm_change),
            OPTION_BPMCHANGE => chart.is_some_and(|chart| chart.details.has_bpm_change),
            OPTION_NO_STAGEFILE => !presence.stage_file,
            OPTION_STAGEFILE => presence.stage_file,
            OPTION_NO_BANNER => !presence.banner,
            OPTION_BANNER => presence.banner,
            OPTION_NO_BACKBMP
            | OPTION_NO_REPLAYDATA
            | OPTION_NO_REPLAYDATA2
            | OPTION_NO_REPLAYDATA3
            | OPTION_NO_REPLAYDATA4 => true,
            _ => false,
        }
    }

    fn button(&self, id: i32) -> Option<i32> {
        match id {
            property::BUTTON_HSFIX => Some(HSFIX_START_BPM),
            // beatoraja `Config.BGA_ON`(0), `BGA_OFF`(2). 오토플레이에서만 켜는 1(BGA_AUTO)은 없다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/Config.java
            property::BUTTON_BGA => Some(if self.settings.bga { BGA_ON } else { BGA_OFF }),
            property::BUTTON_RANDOM_1P => Some(self.settings.lane_option.skin_index()),
            // 7K SP라 2P 배치·DP 옵션은 늘 OFF(0번 칸)다.
            property::BUTTON_RANDOM_2P | property::BUTTON_DPOPTION => Some(0),
            property::BUTTON_GAUGE_1P => Some(GAUGE_NORMAL),
            property::BUTTON_TARGET => i32::try_from(self.settings.target.skin_index()).ok(),
            _ => self.number(id),
        }
    }

    fn number(&self, id: i32) -> Option<i32> {
        use property::*;
        let to_i32 = |value: u32| i32::try_from(value).ok();
        // beatoraja `PlayerData`의 누적 횟수. 기록 DB에는 플레이마다 남기지 않으므로 차트 기록의 합으로 센다.
        let settings = self.settings;
        match id {
            NUMBER_JUDGETIMING => return Some(settings.judge_offset_ms),
            NUMBER_DURATION => {
                return to_i32(
                    settings.green_number.0 * DURATION_MS_PER_GREEN_NUMERATOR
                        / DURATION_MS_PER_GREEN_DENOMINATOR,
                );
            }
            NUMBER_DURATION_GREEN => return to_i32(settings.green_number.0),
            NUMBER_TOTALPLAYCOUNT => return to_i32(self.play_totals.plays),
            NUMBER_TOTALCLEARCOUNT => return to_i32(self.play_totals.clears),
            NUMBER_TOTALFAILCOUNT => {
                return to_i32(
                    self.play_totals
                        .plays
                        .saturating_sub(self.play_totals.clears),
                );
            }
            // beatoraja `FolderTotalClearCountProperty`(모든 램프의 합) = 폴더 안 차트 수.
            NUMBER_FOLDER_TOTALSONGS => {
                return self
                    .selected_folder()
                    .and_then(|folder| to_i32(folder.lamp_counts.iter().sum()));
            }
            _ => {}
        }
        let chart = self.chart()?;
        let details = &chart.details;
        let best = self.best_of(chart);
        let best_value = |value: fn(&BestRecord) -> Option<u32>| {
            best.and_then(value)
                .and_then(|value| i32::try_from(value).ok())
        };
        let rate_basis_points =
            |best: &BestRecord| rate_basis_points(best.ex_score, best.note_count * 2);
        match id {
            // IIDX에는 EX 점수만 있으므로 점수(100)도 EX 점수다(플레이 화면과 같다).
            NUMBER_SCORE | NUMBER_POINT => best_value(|best| Some(best.ex_score)),
            NUMBER_MAXSCORE => to_i32(details.note_count * 2),
            // 플레이 화면과 같이 곡 시작 BPM 기준 HS다.
            NUMBER_HISPEED | NUMBER_HISPEED_AFTERDOT if chart.initial_bpm > 0.0 => {
                let hundredths = (settings
                    .green_number
                    .hi_speed(chart.initial_bpm, settings.lane_cover)
                    * HI_SPEED_HUNDREDTHS) as i32;
                Some(if id == NUMBER_HISPEED {
                    hundredths / HI_SPEED_HUNDREDTHS as i32
                } else {
                    hundredths % HI_SPEED_HUNDREDTHS as i32
                })
            }
            NUMBER_DIFF_NEXTRANK => best.and_then(|best| {
                signed(points_to_next_dj_level(best.ex_score, best.note_count * 2))
            }),
            // beatoraja 판정 번호 5(MISS)는 空POOR이고, 콤보 끊김은 BAD+POOR다(`IntegerPropertyFactory`).
            NUMBER_MISS => best_value(|best| Some(best.ex_score_counts[EMPTY_POOR_INDEX])),
            NUMBER_COMBOBREAK => best_value(|best| {
                Some(best.ex_score_counts[BAD_INDEX] + best.ex_score_counts[POOR_INDEX])
            }),
            NUMBER_MAXCOMBO => best_value(|best| Some(best.max_combo)),
            NUMBER_MISSCOUNT => best_value(|best| best.miss_count),
            NUMBER_PLAYCOUNT => best_value(|best| Some(best.play_count)),
            NUMBER_CLEARCOUNT => best_value(|best| Some(best.clear_count)),
            NUMBER_SCORE_RATE => {
                best.map(|best| (rate_basis_points(best) / BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_SCORE_RATE_AFTERDOT => {
                best.map(|best| (rate_basis_points(best) % BASIS_POINTS_PER_PERCENT) as i32)
            }
            // beatoraja는 기록이 없어도 판정 수를 0으로 그린다(`MainState.getJudgeCount`).
            NUMBER_PERFECT..=NUMBER_POOR => {
                let count = best.map_or(0, |best| {
                    best.ex_score_counts[(id - NUMBER_PERFECT) as usize]
                });
                i32::try_from(count).ok()
            }
            NUMBER_PLAYLEVEL => chart.play_level.map(i32::from),
            NUMBER_MAXBPM => Some(details.max_bpm.round() as i32),
            NUMBER_MINBPM => Some(details.min_bpm.round() as i32),
            NUMBER_MAINBPM => Some(details.main_bpm.round() as i32),
            NUMBER_TOTALNOTES => i32::try_from(details.note_count).ok(),
            NUMBER_TOTALNOTE_NORMAL => i32::try_from(details.note_counts.key).ok(),
            NUMBER_TOTALNOTE_LN => i32::try_from(details.note_counts.key_long).ok(),
            NUMBER_TOTALNOTE_SCRATCH => i32::try_from(details.note_counts.scratch).ok(),
            NUMBER_TOTALNOTE_SCRATCH_LN => i32::try_from(details.note_counts.scratch_long).ok(),
            // beatoraja `IntegerPropertyFactory`: 정수부와 소수 둘째 자리까지를 버림으로 나눈다.
            NUMBER_DENSITY_AVERAGE => Some(details.density_average as i32),
            NUMBER_DENSITY_AVERAGE_AFTERDOT => {
                Some((details.density_average * HUNDREDTHS) as i32 % HUNDREDTHS_I32)
            }
            NUMBER_SONGGAUGE_TOTAL => Some(details.total as i32),
            NUMBER_SONGLENGTH_MINUTE => {
                Some((details.length_ns / NANOS_PER_MINUTE % MINUTES_PER_HOUR) as i32)
            }
            NUMBER_SONGLENGTH_SECOND => {
                Some((details.length_ns / NANOS_PER_SECOND % SECONDS_PER_MINUTE) as i32)
            }
            _ => None,
        }
    }

    /// beatoraja `FloatPropertyFactory.createSelectedScoreRate`: 기록이 없으면 0이다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/FloatPropertyFactory.java
    fn rate(&self, id: i32) -> f32 {
        use property::*;
        // beatoraja `BarManager.getSelectedPosition`.
        if id == RATE_MUSICSELECT_POSITION {
            let count = self.bar_count();
            return if count == 0 {
                0.0
            } else {
                self.cursor as f32 / count as f32
            };
        }
        let Some(best) = self.chart().and_then(|chart| self.best_of(chart)) else {
            return 0.0;
        };
        let max_ex_score = best.note_count * 2;
        match id {
            RATE_EXSCORE if max_ex_score > 0 => best.ex_score as f32 / max_ex_score as f32,
            _ => 0.0,
        }
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        match kind {
            NoteChartKind::Notes => self.note_columns,
            NoteChartKind::Judge | NoteChartKind::EarlyLate => &[],
        }
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        let details = &self.chart()?.details;
        Some(BpmGraph {
            changes: &details.speed_changes,
            main_bpm: details.main_bpm,
            min_bpm: details.min_bpm,
            max_bpm: details.max_bpm,
            length_ns: details.length_ns,
        })
    }

    fn bar_scroll(&self) -> f32 {
        self.bar_scroll
    }

    fn bar_list_id(&self) -> u64 {
        self.list_id
    }

    fn text(&self, id: i32) -> &str {
        use property::*;
        if id == STRING_DIRECTORY {
            return self.directory;
        }
        // beatoraja `StringPropertyFactory`: 폴더 바를 고르면 제목·전체 제목만 폴더 제목이다.
        if self.selected_folder().is_some() {
            return match id {
                STRING_TITLE | STRING_FULLTITLE => self.full_title,
                _ => "",
            };
        }
        let Some(chart) = self.chart() else {
            return "";
        };
        match id {
            STRING_TITLE => &chart.title,
            STRING_SUBTITLE => chart.subtitle.as_deref().unwrap_or(""),
            STRING_FULLTITLE => self.full_title,
            STRING_GENRE => chart.genre.as_deref().unwrap_or(""),
            STRING_ARTIST => chart.artist.as_deref().unwrap_or(""),
            STRING_SUBARTIST => chart.sub_artist.as_deref().unwrap_or(""),
            STRING_FULLARTIST => self.full_artist,
            _ => "",
        }
    }
}

/// 제목과 부제, 아티스트와 서브 아티스트를 이은 문자열을 `out`에 다시 쓴다.
pub(crate) fn write_full_names(
    chart: Option<&ChartEntry>,
    title: &mut String,
    artist: &mut String,
) {
    title.clear();
    artist.clear();
    let Some(chart) = chart else {
        return;
    };
    title.push_str(&chart.title);
    if let Some(subtitle) = chart.subtitle.as_deref().filter(|s| !s.is_empty()) {
        title.push(' ');
        title.push_str(subtitle);
    }
    if let Some(name) = chart.artist.as_deref() {
        artist.push_str(name);
    }
    if let Some(sub) = chart.sub_artist.as_deref().filter(|s| !s.is_empty()) {
        if !artist.is_empty() {
            artist.push(' ');
        }
        artist.push_str(sub);
    }
}

/// 시스템 폰트 글자를 장면 세트의 글자 아틀라스 이미지(`image`)로 그린다.
pub(crate) struct AtlasFont<'a> {
    pub(crate) text: &'a mut TextRenderer,
    pub(crate) image: usize,
}

impl SystemFont for AtlasFont<'_> {
    fn advance_px(&mut self, ch: char, px_size: u16) -> f32 {
        let mut buffer = [0; 4];
        self.text.measure(ch.encode_utf8(&mut buffer), px_size)
    }

    fn draw_char(
        &mut self,
        ch: char,
        top_left_px: [f32; 2],
        px_size: u16,
        x_scale: f32,
        color: [f32; 4],
        out: &mut SpriteList,
    ) {
        let mut buffer = [0; 4];
        self.text.draw_scaled(
            ch.encode_utf8(&mut buffer),
            top_left_px,
            px_size,
            x_scale,
            f32::MAX,
            color,
            self.image,
            out,
        );
    }
}

struct LoadRequest {
    generation: u64,
    /// (시스템 슬롯 번호, 파일, 크기).
    jobs: Vec<(usize, PathBuf, [u32; 2])>,
}

struct LoadedImage {
    generation: u64,
    index: usize,
    image: BgaImage,
}

/// 스테이지파일·배너를 메인 스레드 밖에서 디코딩한다. 곡을 빨리 넘기면 지난 요청은 건너뛴다.
struct SystemImageLoader {
    requests: Option<mpsc::Sender<LoadRequest>>,
    results: mpsc::Receiver<LoadedImage>,
    generation: u64,
    worker: Option<JoinHandle<()>>,
}

impl SystemImageLoader {
    fn start() -> Self {
        let (requests, request_receiver) = mpsc::channel::<LoadRequest>();
        let (result_sender, results) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("select-images".into())
            .spawn(move || {
                while let Ok(mut request) = request_receiver.recv() {
                    while let Ok(newer) = request_receiver.try_recv() {
                        request = newer;
                    }
                    for (index, path, size_px) in request.jobs {
                        match prismic_bga::load_image_resized(&path, size_px) {
                            Ok(image) => {
                                let loaded = LoadedImage {
                                    generation: request.generation,
                                    index,
                                    image,
                                };
                                if result_sender.send(loaded).is_err() {
                                    return;
                                }
                            }
                            Err(error) => log::info!("{}: {error}", path.display()),
                        }
                    }
                }
            });
        let worker = match worker {
            Ok(worker) => Some(worker),
            Err(error) => {
                log::warn!("failed to start the select image thread: {error}");
                None
            }
        };
        Self {
            requests: worker.as_ref().map(|_| requests),
            results,
            generation: 0,
            worker,
        }
    }

    fn request(&mut self, jobs: Vec<(usize, PathBuf, [u32; 2])>) {
        self.generation += 1;
        if let Some(requests) = &self.requests {
            let _ = requests.send(LoadRequest {
                generation: self.generation,
                jobs,
            });
        }
    }

    /// 지금 요청의 결과만 돌려준다.
    fn poll(&mut self) -> Option<LoadedImage> {
        while let Ok(loaded) = self.results.try_recv() {
            if loaded.generation == self.generation {
                return Some(loaded);
            }
        }
        None
    }
}

impl Drop for SystemImageLoader {
    fn drop(&mut self) {
        self.requests = None;
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            log::error!("select image thread panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use prismic_library::ChartDetails;

    use super::*;

    const PLAYED: [u8; 32] = [1; 32];
    const UNPLAYED: [u8; 32] = [2; 32];

    fn song(sha256: [u8; 32]) -> Song {
        Song {
            folder: PathBuf::new(),
            title: String::new(),
            artist: None,
            charts: vec![ChartEntry {
                path: PathBuf::new(),
                title: String::new(),
                subtitle: None,
                artist: None,
                sub_artist: None,
                genre: None,
                play_level: None,
                difficulty: Difficulty::Hyper,
                initial_bpm: 120.0,
                stage_file: None,
                banner: None,
                preview: None,
                sha256,
                details: ChartDetails::default(),
            }],
        }
    }

    fn entries(songs: &[Song]) -> Vec<FolderEntry> {
        (0..songs.len())
            .map(|song| FolderEntry {
                song,
                charts: vec![0],
            })
            .collect()
    }

    fn view<'a>(
        songs: &'a [Song],
        entries: &'a [FolderEntry],
        cursor: usize,
        best_records: &'a BestRecords,
    ) -> SelectView<'a> {
        SelectView {
            songs,
            folders: &[],
            entries: Some(entries),
            cursor,
            chart: 0,
            preferred: Difficulty::Hyper,
            full_title: "",
            full_artist: "",
            best_records,
            note_columns: &[],
            bar_scroll: 0.0,
            list_id: 0,
            directory: "",
            play_totals: PlayTotals::of(best_records),
            settings: SelectSettings {
                green_number: GreenNumber(300),
                lane_cover: LaneCover::default(),
                judge_offset_ms: -7,
                bga: false,
                lane_option: LaneOption::RRandom,
                target: Target::AaMinus,
            },
        }
    }

    #[test]
    fn song_bar_title_is_the_shown_chart_title() {
        let mut songs = [song(PLAYED), song(UNPLAYED)];
        for song in &mut songs {
            song.title = "Song [5KEYS]".to_owned();
            let mut another = song.charts[0].clone();
            song.charts[0].title = "Song [HYPER]".to_owned();
            another.title = "Song [ANOTHER]".to_owned();
            another.difficulty = Difficulty::Another;
            song.charts.push(another);
        }
        let entries: Vec<FolderEntry> = (0..songs.len())
            .map(|song| FolderEntry {
                song,
                charts: vec![0, 1],
            })
            .collect();
        let best_records = BestRecords::new();
        let mut view = view(&songs, &entries, 0, &best_records);
        view.chart = 1;
        view.preferred = Difficulty::Hyper;
        assert_eq!(view.bar(0).title, "Song [ANOTHER]");
        assert_eq!(view.bar(1).title, "Song [HYPER]");
    }

    #[test]
    fn selected_chart_shows_its_best_record() {
        use property::*;
        let songs = [song(PLAYED), song(UNPLAYED)];
        let best_records = BestRecords::from([(
            PLAYED,
            BestRecord {
                lamp: ClearLamp::FullCombo,
                ex_score: 15,
                ex_score_counts: [7, 1, 2, 0, 0, 3],
                max_combo: 10,
                note_count: 10,
                miss_count: Some(3),
                play_count: 4,
                clear_count: 2,
            },
        )]);
        let presence = SystemPresence::default();

        let entries = entries(&songs);
        let played = view(&songs, &entries, 0, &best_records);
        assert_eq!(played.bar(0).lamp, 6);
        assert_eq!(played.bar(1).lamp, BAR_LAMP_NO_PLAY);
        assert!(played.op(OPTION_SELECT_BAR_FULL_COMBO_CLEARED, presence));
        assert!(!played.op(OPTION_SELECT_BAR_NOT_PLAYED, presence));
        assert!(played.op(OPTION_1P_AAA + 2, presence));
        assert_eq!(played.number(NUMBER_SCORE), Some(15));
        assert_eq!(played.number(NUMBER_SCORE_RATE), Some(75));
        assert_eq!(played.number(NUMBER_MISSCOUNT), Some(3));
        assert_eq!(played.number(NUMBER_PLAYCOUNT), Some(4));
        assert_eq!(played.number(NUMBER_PERFECT + 2), Some(2));
        assert_eq!(played.rate(RATE_EXSCORE), 0.75);
        assert_eq!(played.number(NUMBER_POINT), Some(15));
        assert_eq!(
            played.number(NUMBER_DIFF_NEXTRANK),
            signed(points_to_next_dj_level(15, 20))
        );
        assert_eq!(played.number(NUMBER_MISS), Some(3));
        assert_eq!(played.number(NUMBER_COMBOBREAK), Some(0));
        assert_eq!(played.number(NUMBER_TOTALPLAYCOUNT), Some(4));
        assert_eq!(played.number(NUMBER_TOTALFAILCOUNT), Some(2));
        assert_eq!(played.button(BUTTON_HSFIX), Some(HSFIX_START_BPM));
        // 버튼 72는 BGA, 숫자 72는 최대 점수다.
        assert_eq!(played.button(BUTTON_BGA), Some(BGA_OFF));
        assert_eq!(
            played.button(BUTTON_RANDOM_1P),
            Some(3),
            "beatoraja R-RANDOM 칸"
        );
        assert_eq!(played.button(BUTTON_GAUGE_1P), Some(GAUGE_NORMAL));
        // 버튼 77은 타깃 목록 칸, 숫자 77은 플레이 횟수다.
        assert_eq!(played.button(BUTTON_TARGET), Some(3));
        assert_eq!(played.number(NUMBER_JUDGETIMING), Some(-7));
        assert_eq!(played.number(NUMBER_DURATION_GREEN), Some(300));
        assert_eq!(played.number(NUMBER_DURATION), Some(500));

        let unplayed = view(&songs, &entries, 1, &best_records);
        assert!(unplayed.op(OPTION_SELECT_BAR_NOT_PLAYED, presence));
        assert!(!(OPTION_1P_AAA..=OPTION_1P_F).any(|id| unplayed.op(id, presence)));
        assert_eq!(unplayed.number(NUMBER_SCORE), None);
        assert_eq!(unplayed.number(NUMBER_PERFECT), Some(0));
        assert_eq!(unplayed.rate(RATE_EXSCORE), 0.0);
        assert_eq!(unplayed.rate(RATE_MUSICSELECT_POSITION), 0.5);
    }

    #[test]
    fn selected_chart_shows_its_details() {
        use property::*;
        let mut songs = [song(UNPLAYED)];
        songs[0].charts[0].details = ChartDetails {
            note_count: 1234,
            note_counts: prismic_library::NoteCounts {
                key: 1000,
                key_long: 200,
                scratch: 30,
                scratch_long: 4,
                mine: 9,
            },
            min_bpm: 99.6,
            max_bpm: 200.0,
            main_bpm: 150.0,
            length_ns: 125_900_000_000,
            has_long_notes: true,
            has_mines: true,
            has_random: false,
            has_bpm_change: true,
            total: 300.7,
            density_average: 9.876,
            ..ChartDetails::default()
        };
        let best_records = BestRecords::new();
        let entries = entries(&songs);
        let view = view(&songs, &entries, 0, &best_records);
        let presence = SystemPresence::default();
        assert_eq!(view.number(NUMBER_TOTALNOTES), Some(1234));
        assert_eq!(view.number(NUMBER_TOTALNOTE_SCRATCH_LN), Some(4));
        assert_eq!(view.number(NUMBER_MINBPM), Some(100));
        assert_eq!(view.number(NUMBER_MAXBPM), Some(200));
        assert_eq!(view.number(NUMBER_MAINBPM), Some(150));
        assert_eq!(view.number(NUMBER_SONGLENGTH_MINUTE), Some(2));
        assert_eq!(view.number(NUMBER_SONGLENGTH_SECOND), Some(5));
        assert_eq!(view.number(NUMBER_DENSITY_AVERAGE), Some(9));
        assert_eq!(view.number(NUMBER_DENSITY_AVERAGE_AFTERDOT), Some(87));
        assert_eq!(view.number(NUMBER_SONGGAUGE_TOTAL), Some(300));
        assert!(view.op(OPTION_LN, presence) && !view.op(OPTION_NO_LN, presence));
        assert!(view.op(OPTION_BPMCHANGE, presence) && !view.op(OPTION_NO_BPMCHANGE, presence));
        let labels = view.bar(0).labels;
        assert!(labels.charge_note && labels.mine && !labels.random);
    }

    #[test]
    fn the_bar_scroll_setting_keeps_the_skin_spring() {
        use prismic_pskin::spring::Spring;

        let skin_spring = BarScroll::Spring(Spring::new(0.5, 0.3));
        let classic = Some(BarScrollStyle::Classic);
        let spring = Some(BarScrollStyle::Spring);
        assert_eq!(chosen_bar_scroll(skin_spring, None), skin_spring);
        assert_eq!(chosen_bar_scroll(skin_spring, spring), skin_spring);
        assert_eq!(chosen_bar_scroll(skin_spring, classic), BarScroll::Classic);
        assert_eq!(
            chosen_bar_scroll(BarScroll::Classic, spring),
            BarScroll::default_spring()
        );
    }

    #[test]
    fn native_screens_load_only_in_the_native_pipeline() {
        let skins_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/skin-examples");
        let load = |file: &str, pipeline| {
            let skin = ScreenSkin {
                path: Some(PathBuf::from("minimal-screens").join(file)),
                ..ScreenSkin::default()
            };
            let native = NativeSkinOptions {
                pipeline,
                bar_scroll: None,
            };
            load_select(&skin, &skins_dir, [64, 64], native)
        };
        assert!(load("select.pskin", SkinPipeline::Legacy).is_none());
        assert!(load("decide.pskin", SkinPipeline::Native).is_none());

        let loaded = load("select.pskin", SkinPipeline::Native).unwrap();
        // 그림 둘과 시스템 이미지 둘. 시스템 이미지는 글자 아틀라스 뒤 스트리밍 텍스처로 간다.
        assert_eq!(loaded.images.len(), 4);
        assert_eq!(
            loaded.streaming_sizes_px,
            [[64, 64], STAGE_FILE_SIZE_PX, BANNER_SIZE_PX]
        );
        assert_eq!(loaded.screen.atlas_image(), 4);
        assert_eq!(loaded.screen.scene_times().start_input_ms, 300);
    }
}
