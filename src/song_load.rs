//! 고른 곡(차트, 플레이 스킨, 키음, BGA)을 메인 스레드 밖에서 읽는다. 메인 스레드는 그동안 결정 화면을 그린다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use prismic_audio::{
    KeysoundBank, KeysoundSliceFrames, TimelineEvent, frame_from_chart_ns, load_keysounds,
};
use prismic_bga::BgaLoadResult;
use prismic_bms::{Chart, LaneOption, NoteKind, load_chart_file};
use prismic_config::{ScreenSkin, SkinPipeline};
use prismic_library::Difficulty;
use prismic_pskin::model::{ImageDef, OffsetDef, Part};
use prismic_render::OffsetValue;
use prismic_skin::{
    PlaySkin, PlaySkinLoad, SkinImage, SkinImageCache, SkinObject, SystemImage, SystemOps,
};
use prismic_skin_loader::NativeSkin;

use crate::bga_assets;
use crate::pacemaker::Target;
use crate::play_values::PlayInfo;
use crate::select_skin::{difficulty_number, system_image_size};
use crate::skin_property::{
    OPTION_7KEYSONG, OPTION_BACKBMP, OPTION_BGAEXTEND, OPTION_BGANORMAL, OPTION_CHART_BPMCHANGE,
    OPTION_CHART_NO_BPMCHANGE, OPTION_DIFFICULTY0, OPTION_DIFFICULTY5, OPTION_JUDGE_NORMAL,
    OPTION_JUDGE_VERYEASY, OPTION_JUDGE_VERYHARD, OPTION_LN, OPTION_NO_BACKBMP, OPTION_NO_LN,
    OPTION_NO_STAGEFILE, OPTION_STAGEFILE,
};

const NANOS_PER_SECOND: i64 = 1_000_000_000;
// 로드 때 참으로 두는 LR2 시스템 op. 번호는 beatoraja `SkinProperty`와 같다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
const OPTION_AUTOPLAY_OFF: i32 = 32;
const OPTION_AUTOPLAY_ON: i32 = 33;
/// 곡은 결정 화면 동안 다 읽으므로 플레이 화면은 항상 로드가 끝난 상태다(NOW LOADING op 80은 쓰지 않는다).
const OPTION_LOADED: i32 = 81;
/// IIDX NORMAL 게이지만 구현했다.
const OPTION_GAUGE_GROOVE: i32 = 42;
/// BGA 표시 설정. 끄는 설정은 아직 없다.
const OPTION_BGA_OFF: i32 = 40;
const OPTION_BGA_ON: i32 = 41;
const OPTION_CHART_WITHOUT_BGA: i32 = 170;
const OPTION_CHART_WITH_BGA: i32 = 171;

pub(crate) struct SongRequest {
    pub chart_path: PathBuf,
    /// 플레이 스킨 파일. `None`이면 스킨 없이 그린다.
    pub skin_path: Option<PathBuf>,
    pub skins_dir: PathBuf,
    /// 플레이 스킨의 커스텀 옵션과 파일.
    pub skin_settings: ScreenSkin,
    pub options: PlayOptions,
    pub key_bindings: Vec<prismic_input::KeyBinding>,
    /// 부팅 때 디코딩한 플레이 스킨 이미지. 여기 있는 이미지는 디코딩하지 않는다.
    pub image_cache: Arc<SkinImageCache>,
    /// `.pskin`은 `Native`에서만 읽는다(docs/adr/0040-native-skin-format.md).
    pub skin_pipeline: SkinPipeline,
}

/// 플레이 스킨. 시험 기간에는 옛 모델과 자체 형식이 함께 있다(docs/adr/0040-native-skin-format.md).
pub(crate) enum PlaySkinModel {
    Legacy(Box<PlaySkin>),
    Native(Box<NativePlaySkin>),
}

pub(crate) struct NativePlaySkin {
    pub skin: NativeSkin,
    /// 로드 때 정해지는 op. 새 렌더러는 옛 경로의 값을 번호 대응표로 읽는다.
    pub system_ops: SystemOps,
    /// `skin.skin.offsets` 순서의 사용자 오프셋.
    pub custom_offsets: Vec<OffsetValue>,
}

impl PlaySkinModel {
    fn has_bga_area(&self) -> bool {
        match self {
            Self::Legacy(skin) => skin
                .objects
                .iter()
                .any(|object| matches!(object, SkinObject::Bga(_))),
            Self::Native(native) => native
                .skin
                .skin
                .parts
                .iter()
                .any(|part| matches!(part, Part::Bga(_))),
        }
    }
}

/// 노트 스크롤 설정. 플레이 중 START로 바뀌면 다음 곡에도 이어 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollSettings {
    pub green_number: prismic_render::GreenNumber,
    pub lane_cover: prismic_render::LaneCover,
}

/// 곡마다 정하는 플레이 설정(`config.toml`의 `[play]`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PlayOptions {
    pub judge_offset_ms: i32,
    pub display_offset_ms: i32,
    pub autoplay: bool,
    pub bga: bool,
    pub lane_option: LaneOption,
    pub target: Target,
}

impl PlayOptions {
    pub(crate) fn of(play: &prismic_config::PlayConfig) -> Self {
        Self {
            judge_offset_ms: play.judge_offset_ms,
            display_offset_ms: play.display_offset_ms,
            autoplay: play.autoplay,
            bga: play.bga,
            lane_option: LaneOption::from_name(&play.lane_option).unwrap_or_else(|| {
                log::warn!("unknown lane option {:?}; using off", play.lane_option);
                LaneOption::Off
            }),
            target: Target::from_name(&play.target).unwrap_or_else(|| {
                log::warn!("unknown pacemaker target {:?}; using next", play.target);
                Target::Next
            }),
        }
    }
}

pub(crate) struct LoadedSong {
    pub chart: Chart,
    pub skin: Option<PlaySkinModel>,
    pub bank: KeysoundBank,
    pub timeline: Vec<TimelineEvent>,
    pub bga: Option<BgaLoadResult>,
    /// 오토플레이면 `None`. 키를 받을 창(Linux)과 연결은 플레이 입력 스레드가 정한다.
    #[cfg(target_os = "linux")]
    pub keyboard: Option<prismic_input::KeyboardInput>,
}

/// 곡 하나를 읽는 스레드. 결과를 받기 전에 버리면 스레드는 끝까지 읽은 뒤 결과를 버린다.
pub(crate) struct SongLoad {
    result: mpsc::Receiver<Result<LoadedSong, String>>,
}

impl SongLoad {
    pub(crate) fn start(request: SongRequest) -> Self {
        let (sender, result) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("song-load".into())
            .spawn(move || {
                // 받는 쪽이 이미 사라졌으면(결정 화면에서 취소) 결과를 버린다.
                let _ = sender.send(load(&request));
            });
        if let Err(error) = spawned {
            log::error!("failed to start the song load thread: {error}");
        }
        Self { result }
    }

    /// 다 읽었으면 결과를 돌려준다. 한 번 돌려준 뒤에는 다시 부르지 않는다.
    pub(crate) fn poll(&self) -> Option<Result<LoadedSong, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(String::from(
                "song load thread stopped without a result",
            ))),
        }
    }
}

fn load(request: &SongRequest) -> Result<LoadedSong, String> {
    let path = &request.chart_path;
    let mut chart =
        load_chart_file(path).map_err(|error| format!("{}: {error}", path.display()))?;
    prismic_bms::apply_lane_option(
        &mut chart,
        request.options.lane_option,
        prismic_bms::fresh_seed(),
    );
    print_chart_summary(&chart);
    // 스킨의 BGA 영역은 차트에 BGA가 있는지(op 170/171)에 따라 로드 때 남거나 버려지므로 차트를 먼저 읽는다.
    let skin = match &request.skin_path {
        Some(skin_path) => Some(
            load_and_report_skin(
                skin_path,
                &request.skins_dir,
                &request.skin_settings,
                &chart,
                request.options,
                &request.image_cache,
                request.skin_pipeline,
            )
            .map_err(|error| format!("{}: {error}", skin_path.display()))?,
        ),
        None => None,
    };

    let load_started = Instant::now();
    let mut keysounds = load_keysounds(&chart.keysound_paths);
    keysounds.bank = keysounds.bank.with_slices(&keysound_slice_frames(&chart));
    let sample_bytes: usize = keysounds
        .bank
        .sounds()
        .iter()
        .map(|sound| std::mem::size_of_val(&*sound.samples))
        .sum();
    log::info!(
        "song load: keysounds {} (failed {}), {:.1} MiB, {:.2} s",
        keysounds.bank.sounds().len(),
        keysounds.failures.len(),
        sample_bytes as f64 / crate::BYTES_PER_MIB,
        load_started.elapsed().as_secs_f64()
    );

    let autoplay = request.options.autoplay;
    // BGA를 끄면 디코딩도 하지 않는다.
    let bga = if request.options.bga {
        bga_assets::load_for_skin(
            &chart,
            skin.as_ref().is_some_and(PlaySkinModel::has_bga_area),
        )
    } else {
        None
    };
    let timeline = if autoplay {
        autoplay_timeline(&chart)
    } else {
        bgm_timeline(&chart)
    };
    #[cfg(target_os = "linux")]
    let keyboard = if autoplay {
        None
    } else {
        Some(
            prismic_input::KeyboardInput::open(&request.key_bindings)
                .map_err(|error| error.to_string())?,
        )
    };
    Ok(LoadedSong {
        chart,
        skin,
        bank: keysounds.bank,
        timeline,
        bga,
        #[cfg(target_os = "linux")]
        keyboard,
    })
}

fn print_chart_summary(chart: &Chart) {
    let count = |matches: fn(&NoteKind) -> bool| {
        chart
            .notes
            .iter()
            .filter(|note| matches(&note.kind))
            .count()
    };
    let long_count = count(|kind| matches!(kind, NoteKind::Long { .. }));
    let mine_count = count(|kind| matches!(kind, NoteKind::Mine { .. }));
    let last_note_ns = chart.notes.last().map_or(0, |note| note.time_ns);
    log::info!(
        "chart: title {}",
        chart.meta.title.as_deref().unwrap_or("(none)")
    );
    log::info!("chart: bpm {}", chart.meta.initial_bpm);
    log::info!(
        "chart: notes {} (long {long_count}, mine {mine_count})",
        chart.notes.len()
    );
    log::info!(
        "chart: last note {}.{:09} s",
        last_note_ns / NANOS_PER_SECOND,
        last_note_ns % NANOS_PER_SECOND
    );
}

/// 스킨 속 `LR2files\\Theme` 경로는 `skins_dir`을 가리킨다.
fn load_and_report_skin(
    skin_path: &Path,
    skins_dir: &Path,
    skin_settings: &ScreenSkin,
    chart: &Chart,
    options: PlayOptions,
    image_cache: &SkinImageCache,
    pipeline: SkinPipeline,
) -> Result<PlaySkinModel, prismic_skin_loader::SkinLoadError> {
    let started = Instant::now();
    let system_ops = play_system_ops(&ChartTraits::of(chart), options);
    let settings = crate::select_skin::skin_settings(skin_settings);
    if prismic_skin_loader::is_native_skin(skin_path) {
        if pipeline != SkinPipeline::Native {
            return Err(
                "a .pskin skin needs [experimental] skin_pipeline = \"native\" in config.toml"
                    .into(),
            );
        }
        let mut skin = prismic_skin_loader::load_native_skin(
            skin_path,
            &prismic_skin_loader::native_settings(&settings),
            image_cache,
        )?;
        fill_native_system_images(&mut skin, chart);
        log::info!(
            "skin: {} ({}x{}, native), {} parts, {} images, {:.2} s",
            skin.skin.title,
            skin.skin.width,
            skin.skin.height,
            skin.skin.parts.len(),
            skin.images.len(),
            started.elapsed().as_secs_f64()
        );
        let custom_offsets = skin
            .skin
            .offsets
            .iter()
            .map(|def| custom_offset(def, skin_settings))
            .collect();
        return Ok(PlaySkinModel::Native(Box::new(NativePlaySkin {
            skin,
            system_ops,
            custom_offsets,
        })));
    }
    let font_chars = PlayInfo::new(chart, None).skin_text_chars();
    let load = PlaySkinLoad {
        image_cache: Some(image_cache),
        font_chars: Some(&font_chars),
    };
    let mut skin =
        prismic_skin_loader::load_play_skin(skin_path, skins_dir, &settings, &system_ops, load)?;
    fill_system_images(&mut skin, chart);
    print_skin_summary(&skin, started.elapsed().as_secs_f64());
    Ok(PlaySkinModel::Legacy(Box::new(skin)))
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

/// 로드 때 정해지는 op를 고르는 차트의 성질.
#[derive(Debug, Clone, Copy, Default)]
struct ChartTraits {
    /// `#DIFFICULTY` 값.
    difficulty: Option<u8>,
    long_notes: bool,
    stage_file: bool,
    bpm_changes: bool,
    bga: bool,
}

impl ChartTraits {
    fn of(chart: &Chart) -> Self {
        let bpms = chart
            .timing
            .iter()
            .map(|segment| segment.bpm)
            .filter(|bpm| *bpm > 0.0);
        Self {
            difficulty: chart.meta.difficulty,
            long_notes: chart
                .notes
                .iter()
                .any(|note| matches!(note.kind, NoteKind::Long { .. })),
            stage_file: chart.meta.stage_file.as_deref().is_some_and(Path::is_file),
            bpm_changes: bpms.clone().fold(f64::INFINITY, f64::min) < bpms.fold(0.0, f64::max),
            bga: !chart.bga_events.is_empty(),
        }
    }
}

/// 차트를 읽기 전(부팅)에 플레이 스킨 이미지를 미리 읽을 때 쓰는 op. 차트 성질은 모두 없는 것으로 본다.
/// 차트에 따라 `#IF`로 바뀌는 이미지는 곡을 읽을 때 캐시에 없으면 그때 디코딩한다.
pub(crate) fn boot_system_ops(options: PlayOptions) -> SystemOps {
    play_system_ops(&ChartTraits::default(), options)
}

/// 로드 때 정해지는 op. 참인 op의 반대쪽은 `disabled`에 넣어 모르는 op 경고를 남기지 않는다.
fn play_system_ops(chart: &ChartTraits, options: PlayOptions) -> SystemOps {
    let difficulty =
        OPTION_DIFFICULTY0 + difficulty_number(Difficulty::from_bms(chart.difficulty)) as i32;
    let pick = |on: bool, yes: i32, no: i32| if on { (yes, no) } else { (no, yes) };
    let choices = [
        pick(chart.long_notes, OPTION_LN, OPTION_NO_LN),
        pick(chart.stage_file, OPTION_STAGEFILE, OPTION_NO_STAGEFILE),
        // `#BACKBMP`는 읽지 않는다.
        (OPTION_NO_BACKBMP, OPTION_BACKBMP),
        pick(
            chart.bpm_changes,
            OPTION_CHART_BPMCHANGE,
            OPTION_CHART_NO_BPMCHANGE,
        ),
        // BGA 확대 설정은 없다.
        (OPTION_BGANORMAL, OPTION_BGAEXTEND),
        pick(options.bga, OPTION_BGA_ON, OPTION_BGA_OFF),
        pick(options.autoplay, OPTION_AUTOPLAY_ON, OPTION_AUTOPLAY_OFF),
        pick(chart.bga, OPTION_CHART_WITH_BGA, OPTION_CHART_WITHOUT_BGA),
    ];
    let mut enabled: std::collections::BTreeSet<i32> = [
        OPTION_LOADED,
        OPTION_GAUGE_GROOVE,
        OPTION_7KEYSONG,
        difficulty,
        // 판정 폭은 IIDX 고정이므로 `#RANK`와 상관없이 NORMAL로 보여준다.
        OPTION_JUDGE_NORMAL,
    ]
    .into_iter()
    .collect();
    let mut disabled: std::collections::BTreeSet<i32> = (OPTION_DIFFICULTY0..=OPTION_DIFFICULTY5)
        .chain(OPTION_JUDGE_VERYHARD..=OPTION_JUDGE_VERYEASY)
        .filter(|op| !enabled.contains(op))
        .collect();
    for (on, off) in choices {
        enabled.insert(on);
        disabled.insert(off);
    }
    SystemOps { enabled, disabled }
}

/// 스킨의 스테이지파일·배너 자리에 이 차트의 이미지를 넣는다. 없거나 읽지 못하면 비워 두고 그 오브젝트는 그리지 않는다.
fn fill_system_images(skin: &mut PlaySkin, chart: &Chart) {
    for slot in skin.system_images.clone() {
        if let Some(image) = chart_system_image(slot.kind, chart)
            && let Some(target) = skin.images.get_mut(slot.image)
        {
            *target = Some(image);
        }
    }
}

fn fill_native_system_images(skin: &mut NativeSkin, chart: &Chart) {
    for (index, def) in skin.skin.images.iter().enumerate() {
        let kind = match def {
            ImageDef::System(prismic_pskin::model::SystemImage::StageFile) => {
                SystemImage::StageFile
            }
            ImageDef::System(prismic_pskin::model::SystemImage::Banner) => SystemImage::Banner,
            ImageDef::System(prismic_pskin::model::SystemImage::BackBmp) => SystemImage::BackBmp,
            ImageDef::File(_) => continue,
        };
        if let Some(image) = chart_system_image(kind, chart)
            && let Some(target) = skin.images.get_mut(index)
        {
            *target = Some(image);
        }
    }
}

fn chart_system_image(kind: SystemImage, chart: &Chart) -> Option<SkinImage> {
    let path = match kind {
        SystemImage::StageFile => chart.meta.stage_file.as_deref(),
        SystemImage::Banner => chart.meta.banner.as_deref(),
        // `#BACKBMP`는 읽지 않는다.
        SystemImage::BackBmp => None,
    }?;
    match prismic_bga::load_image_resized(path, system_image_size(kind)) {
        Ok(image) => Some(SkinImage {
            width: image.width,
            height: image.height,
            rgba: image.rgba.into(),
        }),
        Err(error) => {
            log::info!("{}: {error}", path.display());
            None
        }
    }
}

fn print_skin_summary(skin: &PlaySkin, load_sec: f64) {
    let decoded: Vec<_> = skin.images.iter().flatten().collect();
    let decoded_bytes: usize = decoded.iter().map(|image| image.rgba.len()).sum();
    log::info!(
        "skin: {} ({}x{}), {} objects, {}/{} images decoded ({:.1} MiB), {load_sec:.2} s",
        skin.header.title,
        skin.header.resolution.width_px,
        skin.header.resolution.height_px,
        skin.objects.len(),
        decoded.len(),
        skin.images.len(),
        decoded_bytes as f64 / crate::BYTES_PER_MIB,
    );
    for (lane, sprites) in skin.lanes.iter().enumerate() {
        let defined =
            |source: Option<prismic_skin::Source>| if source.is_some() { "o" } else { "-" };
        log::info!(
            "  lane {lane}: note {} mine {} ln {}{}{}{} hcn {}{}{}{}{} area {:?}",
            defined(sprites.note),
            defined(sprites.mine),
            defined(sprites.ln_start),
            defined(sprites.ln_end),
            defined(sprites.ln_body_active),
            defined(sprites.ln_body_inactive),
            defined(sprites.hcn_start),
            defined(sprites.hcn_end),
            defined(sprites.hcn_body),
            defined(sprites.hcn_damage),
            defined(sprites.hcn_reactive),
            sprites
                .note_area
                .map(|area| (area.x, area.y, area.w, area.h)),
        );
    }
    let count = |matches: fn(&SkinObject) -> bool| {
        skin.objects.iter().filter(|object| matches(object)).count()
    };
    log::info!(
        "  bar line {}, judge line {}, groove gauge {}, now judge {}, images {}",
        if skin.bar_line.is_some() { 1 } else { 0 },
        count(|object| matches!(object, SkinObject::JudgeLine(_))),
        count(|object| matches!(object, SkinObject::GrooveGauge(_))),
        count(|object| matches!(object, SkinObject::NowJudge(_))),
        count(|object| matches!(object, SkinObject::Image(_))),
    );
}

fn keysound_slice_frames(chart: &Chart) -> Vec<KeysoundSliceFrames> {
    chart
        .keysounds
        .iter()
        .map(|slice| {
            let start_frame = frame_from_chart_ns(slice.start_ns);
            // 길이를 따로 반올림하면 이어지는 구간 사이에 1프레임 틈이나 겹침이 생긴다.
            let frame_count = slice.length_ns.map(|length_ns| {
                frame_from_chart_ns(slice.start_ns.saturating_add(length_ns)) - start_frame
            });
            KeysoundSliceFrames {
                file: slice.file,
                start_frame,
                frame_count,
            }
        })
        .collect()
}

/// 실제 플레이: BGM만 미리 재생한다. 노트 키음은 입력으로만 재생하고, 놓친 노트의 키음은 내지 않는다.
fn bgm_timeline(chart: &Chart) -> Vec<TimelineEvent> {
    chart
        .bgm_events
        .iter()
        .map(|event| TimelineEvent {
            frame: frame_from_chart_ns(event.time_ns),
            keysound: event.keysound.0,
        })
        .collect()
}

/// 오토플레이: BGM과 칠 수 있는 노트의 키음을 차트 시각에 재생한다. 지뢰는 밟지 않으므로 넣지 않는다.
fn autoplay_timeline(chart: &Chart) -> Vec<TimelineEvent> {
    let bgm = chart
        .bgm_events
        .iter()
        .map(|event| (event.time_ns, event.keysound));
    let notes = chart.notes.iter().flat_map(|note| {
        let (start, end) = match note.kind {
            NoteKind::Normal => (note.keysound, None),
            NoteKind::Long {
                end_time_ns,
                end_keysound,
                ..
            } => (note.keysound, end_keysound.map(|id| (end_time_ns, id))),
            NoteKind::Mine { .. } => (None, None),
        };
        start.map(|id| (note.time_ns, id)).into_iter().chain(end)
    });
    let mut timeline: Vec<TimelineEvent> = bgm
        .chain(notes)
        .map(|(time_ns, keysound)| TimelineEvent {
            frame: frame_from_chart_ns(time_ns),
            keysound: keysound.0,
        })
        .collect();
    timeline.sort_by_key(|event| event.frame);
    timeline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_options_read_lane_option_and_fall_back_to_off() {
        let mut play = prismic_config::PlayConfig {
            lane_option: String::from("s-random"),
            ..Default::default()
        };
        assert_eq!(PlayOptions::of(&play).lane_option, LaneOption::SRandom);
        play.lane_option = String::from("hran");
        assert_eq!(PlayOptions::of(&play).lane_option, LaneOption::Off);
    }

    #[test]
    fn play_options_read_target_and_fall_back_to_next() {
        let mut play = prismic_config::PlayConfig {
            target: String::from("aa+"),
            ..Default::default()
        };
        assert_eq!(PlayOptions::of(&play).target, Target::AaPlus);
        play.target = String::from("my-best");
        assert_eq!(PlayOptions::of(&play).target, Target::Next);
    }
}
