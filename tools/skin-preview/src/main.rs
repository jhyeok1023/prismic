//! `.pskin` 스킨을 가짜 값으로 돌려 정한 시각의 화면을 PNG로 저장한다. 사용법은 README.md에 있다.
#![forbid(unsafe_code)]

mod sample;
mod screens;

use std::collections::BTreeMap;
use std::process::Command;
use std::time::{Duration, Instant};

use prismic_bms::{BgaEvent, BgaImageId, BgaLayer, NoteKind};
use prismic_gpu::{ImageRgba8, PresentMode, SpriteRenderer, TextureSetId};
use prismic_pskin::model::Screen;
use prismic_render::{
    BgaSource, BgaState, BgaTexture, GaugeScale, LaneCover, LegacyPlaySource, NativePlayFrame,
    NativeRenderer, NoteProgress, OffsetValue, RecentJudge, SkinState, SpriteList, SystemFont,
};
use prismic_skin::{SkinImageCache, SystemOps};
use prismic_skin_loader::NativeSkin;
use prismic_text::{ATLAS_SIZE_PX, TextRenderer, find_cjk_font};

use sample::{BPM, NS_PER_MS, SampleValues, Score, Xorshift};

const READY_MS: i64 = -2500;
const STEP_MS: f64 = 1000.0 / 120.0;
const MAX_SPRITES: usize = 16384;

struct AtlasFont<'a> {
    text: &'a mut TextRenderer,
    image: usize,
}

impl SystemFont for AtlasFont<'_> {
    fn advance_px(&mut self, ch: char, px: u16) -> f32 {
        self.text.measure(ch.encode_utf8(&mut [0; 4]), px)
    }

    fn draw_char(
        &mut self,
        ch: char,
        at: [f32; 2],
        px: u16,
        x_scale: f32,
        color: [f32; 4],
        out: &mut SpriteList,
    ) {
        let text = ch.encode_utf8(&mut [0; 4]).to_owned();
        self.text
            .draw_scaled(&text, at, px, x_scale, f32::MAX, color, self.image, out);
    }
}

struct Args {
    skin_path: String,
    out_prefix: String,
    size_px: [u32; 2],
    shots_ms: Vec<i64>,
    values: BTreeMap<String, i64>,
    settings: prismic_pskin::Settings,
}

impl Args {
    fn parse() -> Option<Self> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [skin_path, out_prefix, width, height, shots, rest @ ..] = args.as_slice() else {
            return None;
        };
        let mut values = BTreeMap::new();
        let mut settings = prismic_pskin::Settings::default();
        for pair in rest {
            let (key, value) = pair.split_once('=')?;
            match key.strip_prefix("opt:") {
                Some(title) => {
                    settings.options.insert(title.into(), value.parse().ok()?);
                }
                None => {
                    values.insert(key.into(), value.parse().ok()?);
                }
            }
        }
        let mut shots_ms: Vec<i64> = shots
            .split(',')
            .map(|ms| ms.parse().ok())
            .collect::<Option<_>>()?;
        shots_ms.sort_unstable();
        shots_ms.dedup();
        Some(Self {
            skin_path: skin_path.clone(),
            out_prefix: out_prefix.clone(),
            size_px: [width.parse().ok()?, height.parse().ok()?],
            shots_ms,
            values,
            settings,
        })
    }

    fn get(&self, key: &str) -> Option<i64> {
        self.values.get(key).copied()
    }

    fn is_on(&self, key: &str) -> bool {
        self.get(key) != Some(0)
    }
}

/// 창과 GPU, 스킨 텍스처. 텍스처 순서: 스킨 이미지, BGA, 흰 칸, 글자 아틀라스.
struct Stage<'window> {
    gpu: SpriteRenderer<'window>,
    textures: TextureSetId,
    text: TextRenderer,
    /// 스킨 이미지 수. BGA 그림의 텍스처 번호이기도 하다.
    image_count: usize,
    image_sizes: Vec<Option<[u32; 2]>>,
    out_prefix: String,
    size_px: [u32; 2],
    scale: f32,
    screen_sprites: SpriteList,
    skipped_sprites: SpriteList,
    max_sprite_count: usize,
    slowest_draw: Duration,
}

impl<'window> Stage<'window> {
    fn open(window: &'window sdl3::video::Window, native: &NativeSkin, args: &Args) -> Self {
        let mut gpu = SpriteRenderer::new(window, PresentMode::Immediate, MAX_SPRITES).unwrap();
        let skin_size = [native.skin.width, native.skin.height];
        let image_count = native.images.len();
        let textures = gpu
            .create_texture_set(
                image_count + 2,
                &[[ATLAS_SIZE_PX, ATLAS_SIZE_PX]],
                skin_size,
            )
            .unwrap();
        let picture = sample::picture();
        let picture = || ImageRgba8 {
            width: sample::PICTURE_SIDE_PX,
            height: sample::PICTURE_SIDE_PX,
            rgba: &picture,
        };
        let mut image_sizes = Vec::new();
        for (index, image) in native.images.iter().enumerate() {
            // 디코딩된 그림이 없는 칸은 스테이지파일 같은 차트 그림이다.
            let image = image.as_ref().map_or_else(picture, |image| ImageRgba8 {
                width: image.width,
                height: image.height,
                rgba: &image.rgba,
            });
            gpu.upload_image(textures, index, &image).unwrap();
            image_sizes.push(Some([image.width, image.height]));
        }
        gpu.upload_image(textures, image_count, &picture()).unwrap();
        let white = ImageRgba8 {
            width: 1,
            height: 1,
            rgba: &[255; 4],
        };
        gpu.upload_image(textures, image_count + 1, &white).unwrap();
        Self {
            textures,
            text: TextRenderer::load(&find_cjk_font().expect("CJK font")).unwrap(),
            image_count,
            image_sizes,
            out_prefix: args.out_prefix.clone(),
            size_px: args.size_px,
            scale: args.size_px[1] as f32 / skin_size[1] as f32,
            screen_sprites: gpu.new_sprite_list(),
            skipped_sprites: SpriteList::with_capacity(MAX_SPRITES),
            max_sprite_count: 0,
            slowest_draw: Duration::ZERO,
            gpu,
        }
    }

    /// 물리와 이벤트 타이머는 매 프레임 돌아야 하므로, 찍지 않는 프레임도 목록까지는 만든다.
    fn skip(&mut self, mut draw: impl FnMut(&mut AtlasFont<'_>, &mut SpriteList, f32)) {
        self.skipped_sprites.clear();
        let mut font = AtlasFont {
            text: &mut self.text,
            image: self.image_count + 2,
        };
        let began = Instant::now();
        draw(&mut font, &mut self.skipped_sprites, self.scale);
        self.slowest_draw = self.slowest_draw.max(began.elapsed());
        self.max_sprite_count = self
            .max_sprite_count
            .max(self.skipped_sprites.instances().len());
    }

    fn shoot(
        &mut self,
        shot_ms: i64,
        mut draw: impl FnMut(&mut AtlasFont<'_>, &mut SpriteList, f32),
    ) {
        // 새로 올린 글자와 swapchain 버퍼가 모두 이 프레임이 되도록 몇 번 그린다.
        for _ in 0..3 {
            let text = &mut self.text;
            let image = self.image_count + 2;
            self.gpu
                .render_frame(
                    self.textures,
                    &mut self.screen_sprites,
                    |out, upload, scale| {
                        draw(&mut AtlasFont { text, image }, out, scale);
                        if let Some(update) = text.take_atlas_update() {
                            upload.upload_rows(0, update.first_row_px, update.rgba);
                        }
                    },
                )
                .unwrap();
        }
        std::thread::sleep(Duration::from_millis(120));
        let [width, height] = self.size_px;
        save_screen(
            &format!("{}{shot_ms:05}.png", self.out_prefix),
            width,
            height,
        );
    }

    fn report(&self) {
        println!(
            "max sprites {}, dropped {}, slowest draw {:?}",
            self.max_sprite_count,
            self.screen_sprites.dropped_count(),
            self.slowest_draw
        );
    }
}

fn main() {
    let Some(args) = Args::parse() else {
        eprintln!(
            "usage: skin-preview <skin.pskin> <out-prefix> <width> <height> <ms,ms,…> [key=value …]"
        );
        std::process::exit(2);
    };
    let skin_path = args.skin_path.as_ref();
    let native = prismic_skin_loader::compile_native_skin(skin_path, &args.settings)
        .and_then(|skin| {
            prismic_skin_loader::load_native_skin(
                skin_path,
                skin.screen,
                &args.settings,
                &SkinImageCache::default(),
            )
        })
        .unwrap_or_else(|error| panic!("{error}"));

    sdl3::hint::set("SDL_VIDEO_DRIVER", "x11");
    let sdl = sdl3::init().unwrap();
    let video = sdl.video().unwrap();
    let window = video
        .window("skin-preview", args.size_px[0], args.size_px[1])
        .vulkan()
        .position(0, 0)
        .borderless()
        .build()
        .unwrap();
    let mut stage = Stage::open(&window, &native, &args);
    match native.skin.screen {
        Screen::Play => run_play(&args, native, &mut stage),
        Screen::Select | Screen::Decide | Screen::Result => {
            screens::run(&args, native, &mut stage);
        }
    }
    stage.report();
}

fn run_play(args: &Args, native: NativeSkin, stage: &mut Stage<'_>) {
    let end_ms = args.get("end").unwrap_or(60_000);
    let bga_image = stage.image_count;
    let white_image = bga_image + 1;
    let mut random = Xorshift(0x1234_5678);
    let notes = sample::notes(&mut random, end_ms);
    let distribution = sample::distribution(&notes, end_ms);
    let speed_changes = sample::speed_changes(end_ms);
    let bar_beats: Vec<f64> = (0..400).map(|bar| f64::from(bar) * 4.0).collect();
    let mut progress = vec![NoteProgress::Pending; notes.len()];

    let white_number = |key: &str| args.get(key).unwrap_or(0) as u32;
    let cover = LaneCover::new(
        args.get("sud").is_some(),
        white_number("sud"),
        white_number("lift"),
    );
    let gauge_scale = GaugeScale {
        clear_percent: 80.0,
        max_percent: 100.0,
    };
    let mut gauge_percent = args.get("gauge").unwrap_or(22) as f64;
    let mut state = SkinState::new(
        READY_MS * NS_PER_MS,
        end_ms * NS_PER_MS,
        gauge_percent,
        gauge_scale,
        bar_beats.clone(),
    );
    if let Some(length_px) = native.skin.lane_length_px() {
        state.set_lane_length_px(length_px);
    }
    let texture = |image, side_px| BgaTexture {
        image,
        width_px: side_px,
        height_px: side_px,
    };
    let mut bga = args.is_on("bga").then(|| {
        BgaState::new(
            vec![BgaEvent {
                time_ns: 0,
                layer: BgaLayer::Base,
                image: BgaImageId(0),
            }],
            vec![BgaSource::Image {
                opaque: Some(texture(bga_image, sample::PICTURE_SIDE_PX)),
                black_transparent: None,
            }],
            texture(white_image, 1),
            0,
        )
    });
    let ops = SystemOps {
        enabled: sample::system_ops(args.is_on("stagefile")).collect(),
        disabled: Default::default(),
    };
    let offsets = vec![OffsetValue::default(); native.skin.offsets.len()];

    let mut renderer = NativeRenderer::new(native.skin, &stage.image_sizes);
    renderer.reset();

    let mut score = Score::default();
    let mut key_up_ms = [None::<i64>; 8];
    let fail_ms = args.get("fail");
    let judge_from_ms = args.get("judge-from").unwrap_or(0);
    let mut step = 0_u32;
    let mut shots = args.shots_ms.iter().peekable();

    while let Some(&&shot_ms) = shots.peek() {
        let now = READY_MS as f64 + f64::from(step) * STEP_MS;
        step += 1;
        let now_ms = now as i64;
        let now_ns = (now * NS_PER_MS as f64) as i64;
        let beat = now / 60_000.0 * BPM;

        for (note, progress) in notes.iter().zip(&mut progress) {
            let lane = note.lane.index();
            let is_alive = fail_ms.is_none_or(|fail_ms| now_ms < fail_ms);
            if *progress == NoteProgress::Pending && note.time_ns <= now_ns && is_alive {
                let forced = args.get("judge").filter(|_| now_ms >= judge_from_ms);
                let judge = score.judge(&mut random, forced);
                gauge_percent = (gauge_percent + judge.gauge_change).clamp(2.0, 100.0);
                state.set_gauge_percent(gauge_percent);
                state.on_key(lane, true, note.time_ns);
                let recent = RecentJudge {
                    kind: judge.kind,
                    combo: score.combo as u32,
                    offset_ns: judge.offset_ms * NS_PER_MS,
                };
                state.on_judge(lane, recent, note.time_ns);
                state.set_now_dj_level(1);
                if let NoteKind::Long { end_time_ns, .. } = note.kind {
                    *progress = NoteProgress::Holding;
                    state.on_hold(lane, true, note.time_ns);
                    key_up_ms[lane] = Some(end_time_ns / NS_PER_MS);
                } else {
                    *progress = NoteProgress::Done;
                    key_up_ms[lane] = Some(now_ms + 70);
                }
            }
            if *progress == NoteProgress::Holding
                && let NoteKind::Long { end_time_ns, .. } = note.kind
                && end_time_ns <= now_ns
            {
                *progress = NoteProgress::Done;
                state.on_hold(lane, false, end_time_ns);
            }
        }
        for (lane, up_ms) in key_up_ms.iter_mut().enumerate() {
            if up_ms.is_some_and(|up_ms| up_ms <= now_ms) {
                state.on_key(lane, false, now_ns);
                *up_ms = None;
            }
        }
        if let Some(fail_ms) = fail_ms.filter(|&fail_ms| now_ms >= fail_ms) {
            state.start_failed(fail_ms * NS_PER_MS);
        }
        if now_ms >= end_ms && score.combo == score.judged {
            state.on_full_combo(end_ms * NS_PER_MS);
        }
        if now_ms >= end_ms + 1500 {
            state.start_fadeout((end_ms + 1500) * NS_PER_MS);
        }
        let is_start_held = args
            .get("start")
            .is_some_and(|start_ms| (start_ms..start_ms + 600).contains(&now_ms));
        state.set_lane_cover(is_start_held, cover);
        state.update(now_ns, beat);
        if let Some(bga) = &mut bga {
            bga.update(now_ns);
        }

        let values = SampleValues {
            score: &score,
            note_count: notes.len() as i32,
            now_ms,
            end_ms,
            distribution: &distribution,
            speed_changes: &speed_changes,
            cover,
            has_best: args.is_on("best"),
        };
        let source = LegacyPlaySource {
            state: &state,
            values: &values,
            system_ops: &ops,
            custom_offsets: &offsets,
            timing_windows_ms: sample::TIMING_WINDOWS_MS,
            now_ns,
        };
        let frame = NativePlayFrame {
            notes: &notes,
            progress: &progress,
            current_beat: beat,
            visible_beats: 5.2 / (1.0 - cover.sudden_fraction() - cover.lift_fraction()),
            bar_line_beats: &bar_beats,
            bpm_line_beats: &[],
            stop_line_beats: &[],
            bga: bga.as_ref(),
        };

        let draw = |font: &mut AtlasFont<'_>, out: &mut SpriteList, scale: f32| {
            renderer.draw(now_ns, &source, Some(&frame), font, out, scale);
        };
        if now < shot_ms as f64 {
            stage.skip(draw);
        } else {
            stage.shoot(shot_ms, draw);
            shots.next();
        }
    }
}

fn save_screen(path: &str, width: u32, height: u32) {
    let crop = format!("{width}x{height}+0+0");
    let status = Command::new("import")
        .args(["-window", "root", "-crop", &crop, "+repage", path])
        .status()
        .expect("ImageMagick `import`");
    assert!(status.success(), "import failed: {path}");
}
