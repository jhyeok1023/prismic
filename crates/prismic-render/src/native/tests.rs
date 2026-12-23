use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use prismic_bms::{Lane, Note, NoteKind};
use prismic_pskin::expr::{Slot, Values};
use prismic_pskin::model::{BarScroll, NoteChartKind, OffsetId};
use prismic_pskin::names::{PropId, TimerId, prop, timer};
use prismic_pskin::{Settings, load};

use super::{
    LegacyScreenSource, NativeBar, NativeBarList, NativePlayFrame, NativeRenderer, NativeSource,
    OffsetValue, RunningTimer,
};
use crate::layout::NoteProgress;
use crate::result_graph::{
    BpmGraph, GaugeHistory, NOTE_CHART_CATEGORY_COUNT, NoteColumn, TimingHistory,
};
use crate::select_draw::{BarInfo, BarKind, BarLabels, SelectSource, SelectState, StreamedImage};
use crate::skin_parts::SystemFont;
use crate::skin_state::{GaugeScale, RecentOffsets};
use crate::sprites::{SpriteBlend, SpriteInstance, SpriteList, SpriteQuad};

const IMAGE_SIZE: [u32; 2] = [100, 100];
const NS_PER_MS: i64 = 1_000_000;

struct TempSkin {
    dir: PathBuf,
}

impl TempSkin {
    fn new(pskin: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "prismic-render-native-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join("img")).unwrap();
        std::fs::write(dir.join("img/frame.png"), "").unwrap();
        std::fs::write(dir.join("play.pskin"), pskin).unwrap();
        Self { dir }
    }
}

impl Drop for TempSkin {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn renderer(pskin: &str) -> NativeRenderer {
    let temp = TempSkin::new(pskin);
    let compiled = load(&temp.dir.join("play.pskin"), &Settings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.skin.validate());
    NativeRenderer::new(compiled.skin, &[Some(IMAGE_SIZE)])
}

/// 한 번 켜진 뒤 다시 켜지지 않는 타이머.
fn running(elapsed_ms: f32) -> RunningTimer {
    RunningTimer {
        elapsed_ms,
        run_id: 0,
    }
}

#[derive(Default)]
struct Source {
    judge_elapsed_ms: Option<f32>,
    judge_run_id: i64,
    combo: i32,
    judge_last: Option<u8>,
    gauge: f32,
}

impl Values for Source {
    fn value(&self, id: PropId) -> Slot {
        match id {
            prop::SCORE_COMBO => Slot::Int(self.combo),
            prop::JUDGE_LAST => self.judge_last.map_or(Slot::None, Slot::Enum),
            prop::GAUGE_VALUE => Slot::Float(self.gauge),
            _ => Slot::None,
        }
    }

    fn timer_on(&self, id: TimerId) -> bool {
        self.timer(id).is_some()
    }
}

impl NativeSource for Source {
    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        match id {
            timer::JUDGE => self.judge_elapsed_ms.map(|elapsed_ms| RunningTimer {
                elapsed_ms,
                run_id: self.judge_run_id,
            }),
            timer::SCENE => Some(running(0.0)),
            _ => None,
        }
    }

    fn gauge_scale(&self) -> Option<GaugeScale> {
        Some(GaugeScale {
            clear_percent: 80.0,
            max_percent: 100.0,
        })
    }
}

/// 글자 폭 10px의 가짜 시스템 폰트. 글자마다 사각형 하나를 낸다.
struct BlockFont;

impl SystemFont for BlockFont {
    fn advance_px(&mut self, _ch: char, _px_size: u16) -> f32 {
        10.0
    }

    fn draw_char(
        &mut self,
        _ch: char,
        top_left_px: [f32; 2],
        px_size: u16,
        x_scale: f32,
        color: [f32; 4],
        out: &mut SpriteList,
    ) {
        let rect = [
            top_left_px[0],
            top_left_px[1],
            10.0 * x_scale,
            f32::from(px_size),
        ];
        out.push(
            0,
            SpriteBlend::Alpha,
            SpriteQuad {
                color,
                ..SpriteQuad::plain(rect, [0.0, 0.0, 1.0, 1.0])
            },
        );
    }
}

fn draw(renderer: &mut NativeRenderer, now_ms: i64, source: &Source) -> Vec<SpriteInstance> {
    let mut out = SpriteList::with_capacity(256);
    renderer.draw(
        now_ms * NS_PER_MS,
        source,
        None,
        &mut BlockFont,
        &mut out,
        1.0,
    );
    out.instances().to_vec()
}

fn assert_close(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != {expected} (±{tolerance})"
    );
}

fn assert_all_close(actual: [f32; 4], expected: [f32; 4]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert_close(actual, expected, 1e-3);
    }
}

const KEYFRAME_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {
    sprite x=0 y=0 w=100 h=50 { src image="frame" }
    sprite timer="judge" after-end="hide" {
        src image="frame"
        key at-ms=0 x=100 y=100 w=100 h=100 alpha=1.0
        key at-ms=200 x=300 alpha=0.0
    }
}
"##;

#[test]
fn keyframes_interpolate_and_hide_after_the_end() {
    let mut renderer = renderer(KEYFRAME_SKIN);
    let mut source = Source::default();

    let sprites = draw(&mut renderer, 0, &source);
    assert_eq!(sprites.len(), 1, "judge timer is off");
    assert_eq!(sprites[0].dst_px(), [0.0, 0.0, 100.0, 50.0]);
    assert_eq!(sprites[0].uv, [0.0, 0.0, 1.0, 1.0]);

    for (judge_ms, expected_x, expected_alpha) in
        [(0.0, 100.0, 1.0), (100.0, 200.0, 0.5), (200.0, 300.0, 0.0)]
    {
        source.judge_elapsed_ms = Some(judge_ms);
        let sprites = draw(&mut renderer, 1000, &source);
        if expected_alpha > 0.0 {
            assert_eq!(sprites.len(), 2, "at {judge_ms}ms");
            assert_close(sprites[1].dst_px()[0], expected_x, 1e-3);
            assert_close(sprites[1].color[3], expected_alpha, 1e-3);
        } else {
            assert_eq!(sprites.len(), 1, "zero alpha is not pushed");
        }
    }

    source.judge_elapsed_ms = Some(201.0);
    assert_eq!(
        draw(&mut renderer, 1000, &source).len(),
        1,
        "hidden after the last key"
    );
}

const NUMBER_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "digits" image="frame" cols=10 rows=1
draw {
    number value="score.combo" digits=3 align="right" pad="blank" x=500 y=10 w=10 h=20 { src atlas="digits" }
    text literal="AB" x=100 y=200 w=1000 h=20
    text literal="ABCD" align="right" x=500 y=300 w=20 h=20
}
"##;

#[test]
fn number_and_text_layout() {
    let mut renderer = renderer(NUMBER_SKIN);
    let source = Source {
        combo: 42,
        ..Source::default()
    };
    let sprites = draw(&mut renderer, 0, &source);
    assert_eq!(sprites.len(), 2 + 2 + 4);
    assert_eq!(sprites[0].dst_px(), [510.0, 10.0, 10.0, 20.0]);
    assert_close(sprites[0].uv[0], 0.4, 1e-6);
    assert_eq!(sprites[1].dst_px(), [520.0, 10.0, 10.0, 20.0]);
    assert_close(sprites[1].uv[0], 0.2, 1e-6);
    assert_eq!(sprites[2].dst_px()[..2], [100.0, 200.0]);
    assert_eq!(sprites[3].dst_px()[0], 110.0);
    // 폭 20px에 40px가 들어가므로 절반으로 줄이고 오른쪽 끝(500)에 맞춘다.
    assert_close(sprites[4].dst_px()[0], 480.0, 1e-3);
    assert_close(sprites[4].dst_px()[2], 5.0, 1e-3);

    let zero = draw(&mut renderer, 0, &Source::default());
    assert_eq!(zero.len(), 1 + 2 + 4, "combo 0 still draws one digit");
}

const SPRING_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {
    sprite x=0 y=0 w=10 h=10 {
        src image="frame"
        spring "move-x" target=100 initial=0 duration-ms=400 bounce=0.3
    }
    sprite x=0 y=20 w=10 h=10 {
        src image="frame"
        follow "move-y" target=100 initial=0 half-life-ms=100
    }
}
"##;

/// `step_ms`마다 그리면서 100ms 배수 시각의 `move-x`·`move-y` 값을 모은다.
fn spring_trajectory(step_ms: i64) -> Vec<[f32; 2]> {
    let mut renderer = renderer(SPRING_SKIN);
    let source = Source::default();
    let mut samples = Vec::new();
    let mut now_ms = 0;
    while now_ms <= 2000 {
        let sprites = draw(&mut renderer, now_ms, &source);
        if now_ms % 100 == 0 {
            samples.push([sprites[0].dst_px()[0], sprites[1].dst_px()[1] - 20.0]);
        }
        now_ms += step_ms;
    }
    samples
}

#[test]
fn spring_and_follow_do_not_depend_on_frame_rate() {
    let coarse = spring_trajectory(25);
    let medium = spring_trajectory(10);
    let fine = spring_trajectory(1);
    assert_eq!(coarse.len(), 21);
    assert_eq!(coarse[0], [0.0, 0.0]);
    for ((coarse, medium), fine) in coarse.iter().zip(&medium).zip(&fine) {
        for axis in 0..2 {
            assert_close(coarse[axis], fine[axis], 0.02);
            assert_close(medium[axis], fine[axis], 0.02);
        }
    }
    let overshoot = fine.iter().map(|sample| sample[0]).fold(f32::MIN, f32::max);
    assert!(
        overshoot > 100.0,
        "bounce 0.3 overshoots the target: {overshoot}"
    );
    assert_close(fine[20][0], 100.0, 1.0);
    // 반감기 100ms: 200ms 뒤에는 남은 거리가 4분의 1이다.
    assert_close(fine[2][1], 75.0, 0.1);
    assert_close(fine[10][1], 100.0 - 100.0 / 1024.0, 0.1);
}

#[test]
fn physics_step_is_clamped_after_a_stall() {
    let mut renderer = renderer(SPRING_SKIN);
    let source = Source::default();
    draw(&mut renderer, 0, &source);
    let stalled = draw(&mut renderer, 60_000, &source);
    assert!(
        stalled[0].dst_px()[0] < 100.0,
        "one stalled frame advances at most 100ms"
    );
}

const CUSTOM_TIMER_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
timer "my.combo-up" on-change="score.combo"
draw {
    sprite timer="my.combo-up" after-end="hide" {
        src image="frame"
        key at-ms=0 x=0 y=0 w=10 h=10
        key at-ms=100 x=100
    }
    sprite x=0 y=50 w=10 h=10 {
        src image="frame"
        spring "move-x" target=0 duration-ms=400 bounce=0.5 {
            kick on="my.combo-up" velocity=100
        }
    }
}
"##;

#[test]
fn custom_timers_start_on_change_and_reset_with_the_scene() {
    let mut renderer = renderer(CUSTOM_TIMER_SKIN);
    let mut source = Source::default();

    let frame = draw(&mut renderer, 0, &source);
    assert_eq!(frame.len(), 1, "the first frame only records the value");
    source.combo = 1;
    let frame = draw(&mut renderer, 16, &source);
    assert_eq!(frame.len(), 2);
    assert_close(frame[0].dst_px()[0], 0.0, 1e-3);
    let frame = draw(&mut renderer, 66, &source);
    assert_close(frame[0].dst_px()[0], 50.0, 1e-3);
    assert!(frame[1].dst_px()[0] > 0.0, "kick moves the spring");
    let frame = draw(&mut renderer, 200, &source);
    assert_eq!(frame.len(), 1, "after-end hide");

    renderer.reset();
    source.combo = 5;
    let frame = draw(&mut renderer, 300, &source);
    assert_eq!(frame.len(), 1);
    assert_close(frame[0].dst_px()[0], 0.0, 1e-3);
}

const KICK_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {
    sprite x=0 y=0 w=10 h=10 {
        src image="frame"
        spring "move-x" target=0 duration-ms=400 bounce=0.5 {
            kick on="judge" velocity=1000
        }
    }
}
"##;

/// `judge_ms`마다 판정이 난 장면을 `frame_ms`마다 그리고 마지막 프레임의 `move-x`를 돌려준다.
fn kicked_x(judge_ms: &[i64], frame_ms: &[i64]) -> f32 {
    let mut renderer = renderer(KICK_SKIN);
    let mut x = 0.0;
    for &now_ms in frame_ms {
        let last_judge_ms = judge_ms.iter().rev().find(|&&at_ms| at_ms <= now_ms);
        let source = Source {
            judge_elapsed_ms: last_judge_ms.map(|&at_ms| (now_ms - at_ms) as f32),
            judge_run_id: last_judge_ms.copied().unwrap_or_default(),
            ..Source::default()
        };
        x = draw(&mut renderer, now_ms, &source)[0].dst_px()[0];
    }
    x
}

#[test]
fn kick_fires_even_when_the_timer_restarts_with_a_longer_elapsed_time() {
    let frames = [0, 10, 26];
    let once = kicked_x(&[5], &frames);
    // 10ms 프레임에서는 5ms, 26ms 프레임에서는 14ms가 지나 있어 경과 시간이 줄지 않는다.
    let twice = kicked_x(&[5, 12], &frames);
    assert!(twice > once + 5.0, "{once} {twice}");
}

const EVENT_TIMER_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
timer "my.pgreat" on-event="judge" when="judge.last == pgreat"
timer "my.pgreat-only" on-event="judge" when="judge.last == pgreat" off-when-false=#true
timer "my.chained" on-event="my.pgreat"
draw {
    sprite timer="my.pgreat" {
        src image="frame"
        key at-ms=0 x=0 y=0 w=10 h=10
        key at-ms=1000 x=1000
    }
    sprite show-when="timer.on(\"my.pgreat-only\")" x=0 y=1 w=10 h=10 { src image="frame" }
    sprite timer="my.chained" {
        src image="frame"
        key at-ms=0 x=0 y=2 w=10 h=10
        key at-ms=1000 x=1000
    }
}
"##;

#[test]
fn event_timers_restart_on_every_matching_judgment() {
    const PGREAT: Option<u8> = Some(0);
    const GREAT: Option<u8> = Some(1);
    let mut renderer = renderer(EVENT_TIMER_SKIN);
    let mut draw_at = |now_ms: i64, judged_ms: i64, judge_last| {
        let source = Source {
            judge_elapsed_ms: Some((now_ms - judged_ms) as f32),
            judge_run_id: judged_ms,
            judge_last,
            ..Source::default()
        };
        draw(&mut renderer, now_ms, &source)
    };

    assert!(
        draw_at(0, -100, PGREAT).is_empty(),
        "a timer already on at scene start is not an event"
    );
    for judged_ms in [94, 194, 294] {
        // 판정을 6ms 늦게 본 프레임에서도 판정 시각부터 센다.
        let sprites = draw_at(judged_ms + 6, judged_ms, PGREAT);
        assert_eq!(sprites.len(), 3);
        assert_close(sprites[0].dst_px()[0], 6.0, 1e-3);
        assert_close(sprites[2].dst_px()[0], 6.0, 1e-3);
    }
    let sprites = draw_at(400, 394, GREAT);
    assert_eq!(sprites.len(), 2, "off-when-false turns the timer off");
    assert_close(sprites[0].dst_px()[0], 106.0, 1e-3);
}

const TWEEN_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {
    sprite x=0 y=0 w=10 h=10 {
        src image="frame"
        tween "move-x" target="score.combo" duration-ms=100
    }
}
"##;

#[test]
fn tween_moves_from_the_current_value_when_the_target_changes() {
    let mut renderer = renderer(TWEEN_SKIN);
    let mut x_at = |now_ms: i64, combo: i32| {
        let source = Source {
            combo,
            ..Source::default()
        };
        draw(&mut renderer, now_ms, &source)[0].dst_px()[0]
    };
    assert_close(x_at(0, 0), 0.0, 1e-3);
    assert_close(x_at(50, 100), 50.0, 1e-3);
    assert_close(x_at(75, 0), 37.5, 1e-3);
    assert_close(x_at(125, 0), 12.5, 1e-3);
    assert_close(x_at(200, 0), 0.0, 1e-3);
}

#[test]
fn game_timers_keep_sub_millisecond_time_and_change_run_id() {
    use crate::skin_state::{RecentJudge, SkinState};

    const TIMER_JUDGE: i32 = 46;
    let scale = GaugeScale {
        clear_percent: 80.0,
        max_percent: 100.0,
    };
    let mut state = SkinState::new(0, 10_000 * NS_PER_MS, 50.0, scale, vec![]);
    let judge = RecentJudge {
        kind: 0,
        combo: 1,
        offset_ns: 0,
    };
    state.on_judge(1, judge, 1_000_000);
    let first = state.running_timer(TIMER_JUDGE, 5_250_000).unwrap();
    assert_close(first.elapsed_ms, 4.25, 1e-6);
    state.on_judge(1, judge, 2_000_000);
    let second = state.running_timer(TIMER_JUDGE, 9_000_000).unwrap();
    assert_ne!(first.run_id, second.run_id);
}

const TRANSFORM_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {
    sprite x=100 y=100 w=40 h=20 pivot="top-left" scale=2 rotate=90 move-x=5 move-y=-5 {
        src image="frame"
    }
    sprite x=0 y=0 w=10 h=10 {
        src image="frame"
        track "alpha" timer="judge" after-end="hide" {
            key at-ms=0 value=1.0
            key at-ms=100 value=0.0
        }
    }
}
"##;

#[test]
fn transform_scales_around_the_pivot_and_tracks_override_properties() {
    let mut renderer = renderer(TRANSFORM_SKIN);
    let mut source = Source::default();
    let sprites = draw(&mut renderer, 0, &source);
    assert_eq!(sprites.len(), 2);
    // 시계 방향으로 90도 돌면 윗변(80px)은 아래로, 왼변(40px)은 왼쪽으로 향한다.
    assert_all_close(sprites[0].edges_px, [0.0, 80.0, -40.0, 0.0]);
    assert_close(sprites[0].origin_px[0], 105.0, 1e-3);
    assert_close(sprites[0].origin_px[1], 95.0, 1e-3);
    assert_eq!(
        sprites[1].color[3], 1.0,
        "a stopped timer uses the first track key"
    );

    source.judge_elapsed_ms = Some(50.0);
    assert_close(draw(&mut renderer, 0, &source)[1].color[3], 0.5, 1e-3);
    source.judge_elapsed_ms = Some(150.0);
    assert_eq!(
        draw(&mut renderer, 0, &source).len(),
        1,
        "track hides the part"
    );
}

const PLAY_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "digits" image="frame" cols=10 rows=1
draw {
    notes {
        lane "scratch" x=100 w=80 judge-y=800 note-h=10 {
            note { src image="frame" }
        }
        bar-line { src image="frame"; key at-ms=0 x=100 y=799 w=80 h=2 }
    }
    now-judge shift-by-combo=#true {
        judge "pgreat" timer="judge" { src image="frame"; key at-ms=0 x=800 y=500 w=200 h=80 }
        combo "pgreat" digits=4 align="left" { src atlas="digits"; key at-ms=0 x=20 y=0 w=50 h=80 }
    }
    bga x=10 y=20 w=300 h=200
}
"##;

fn normal_note(beat: f64) -> Note {
    Note {
        lane: Lane::Scratch,
        time_ns: 0,
        beat,
        keysound: None,
        kind: NoteKind::Normal,
    }
}

#[test]
fn notes_are_placed_by_beat_and_cut_at_the_judge_line() {
    let mut renderer = renderer(PLAY_SKIN);
    let source = Source::default();
    let notes = [normal_note(0.5), normal_note(1.0), normal_note(5.0)];
    let progress = [NoteProgress::Pending; 3];
    let play = NativePlayFrame {
        notes: &notes,
        progress: &progress,
        current_beat: 0.0,
        visible_beats: 4.0,
        bar_line_beats: &[0.0, 1.0],
        bpm_line_beats: &[],
        stop_line_beats: &[],
        bga: None,
    };
    let mut out = SpriteList::with_capacity(64);
    renderer.draw(0, &source, Some(&play), &mut BlockFont, &mut out, 1.0);
    let sprites = out.instances();
    // 마디선 둘, 노트 둘(beat 5는 레인 위쪽 밖).
    assert_eq!(sprites.len(), 4);
    assert_close(sprites[0].dst_px()[1], 799.0, 1e-3);
    assert_close(sprites[1].dst_px()[1], 799.0 - 200.0, 1e-3);
    // beat 0.5: 바닥 y = 800 - 0.5 / 4 * 800 = 700, 윗변 690.
    assert_close(sprites[2].dst_px()[1], 690.0, 1e-3);
    assert_eq!(sprites[2].dst_px()[2], 80.0);

    let missed = [normal_note(0.0)];
    let missed_play = NativePlayFrame {
        notes: &missed,
        progress: &progress[..1],
        current_beat: 0.02,
        bar_line_beats: &[],
        ..play
    };
    out.clear();
    renderer.draw(
        NS_PER_MS,
        &source,
        Some(&missed_play),
        &mut BlockFont,
        &mut out,
        1.0,
    );
    let cut = out.instances().last().unwrap();
    assert_close(cut.dst_px()[3], 6.0, 1e-3);
    assert_close(cut.uv[3], 0.6, 1e-6);
}

#[test]
fn judge_text_shifts_by_combo_and_draws_digits_first() {
    let mut renderer = renderer(PLAY_SKIN);
    let mut source = Source {
        combo: 12,
        ..Source::default()
    };
    assert!(
        draw(&mut renderer, 0, &source).is_empty(),
        "no judgment yet"
    );

    source.judge_last = Some(0);
    source.judge_elapsed_ms = Some(0.0);
    let sprites = draw(&mut renderer, 0, &source);
    // 콤보 두 자리, 판정 문자.
    assert_eq!(sprites.len(), 3);
    // 콤보 아래 변 = 판정 문자 아래 변(580) + y(0), 왼쪽 = 판정 문자 왼쪽(800) + 20.
    assert_eq!(sprites[0].dst_px(), [820.0, 500.0, 50.0, 80.0]);
    assert_eq!(sprites[1].dst_px()[0], 870.0);
    // 숫자 길이 100px의 절반만큼 판정 문자를 왼쪽으로 민다.
    assert_eq!(sprites[2].dst_px(), [750.0, 500.0, 200.0, 80.0]);
}

const GAUGE_SKIN: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "gauge" image="frame" cols=4 rows=1
draw {
    gauge cells=10 step-x=10 animation="increase" anim-range=0 x=100 y=1000 w=10 h=30 { src atlas="gauge" }
}
"##;

#[test]
fn gauge_lights_cells_by_percent_and_colors_below_the_clear_line() {
    let mut renderer = renderer(GAUGE_SKIN);
    let source = Source {
        gauge: 35.0,
        ..Source::default()
    };
    let sprites = draw(&mut renderer, 0, &source);
    assert_eq!(sprites.len(), 10);
    assert_eq!(sprites[9].dst_px()[0], 190.0);
    // 35%는 10칸 중 3칸(`value * cells / max`의 정수 부분)이 켜지고, 클리어 선(80%) 아래 칸은 파랑(+1)을 쓴다.
    let cell_of = |sprite: &SpriteInstance| (sprite.uv[0] * 4.0).round() as i64;
    assert_eq!(cell_of(&sprites[0]), 1);
    assert_eq!(cell_of(&sprites[2]), 1);
    assert_eq!(cell_of(&sprites[3]), 3);
    assert_eq!(cell_of(&sprites[8]), 2);
}

struct NoLegacyValues;

impl crate::PlaySource for NoLegacyValues {
    fn number(&self, id: i32) -> Option<i32> {
        (id == 100).then_some(1234)
    }

    fn text(&self, _id: i32) -> &str {
        "title"
    }

    fn rate(&self, _id: i32) -> f32 {
        0.5
    }

    fn note_distribution(&self, _kind: prismic_skin::NoteChartKind) -> &[NoteColumn] {
        &[[1; NOTE_CHART_CATEGORY_COUNT]; 10]
    }
}

/// 저장소의 예제 스킨을 옛 경로 상태(`SkinState`)와 번호 대응표를 거쳐 그린다. 시험 기간의 앱 경로와 같다.
#[test]
fn example_skins_draw_through_legacy_values() {
    for name in ["minimal-play", "prismic"] {
        check_example_skin_draws(name);
    }
}

fn check_example_skin_draws(name: &str) {
    use crate::skin_state::{RecentJudge, SkinState};

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/skin-examples")
        .join(name)
        .join("play.pskin");
    let skin = load(&path, &Settings::default())
        .unwrap_or_else(|error| panic!("{error}"))
        .skin;
    let sizes = vec![Some(IMAGE_SIZE); skin.images.len()];
    let mut renderer = NativeRenderer::new(skin, &sizes);
    renderer.reset();
    let scale = GaugeScale {
        clear_percent: 80.0,
        max_percent: 100.0,
    };
    let mut state = SkinState::new(-1000 * NS_PER_MS, 10_000 * NS_PER_MS, 50.0, scale, vec![]);
    state.on_key(1, true, 0);
    state.on_judge(
        1,
        RecentJudge {
            kind: 0,
            combo: 12,
            offset_ns: 0,
        },
        0,
    );
    let system_ops = prismic_skin::SystemOps::default();
    let notes = [Note {
        lane: Lane::Key1,
        time_ns: 500 * NS_PER_MS,
        beat: 1.0,
        kind: NoteKind::Normal,
        keysound: None,
    }];
    let progress = [NoteProgress::Pending];
    let mut out = SpriteList::with_capacity(4096);
    for now_ms in [0, 16, 33, 50, 100, 400] {
        let now_ns = now_ms * NS_PER_MS;
        state.update(now_ns, 0.0);
        let source = super::LegacyPlaySource {
            state: &state,
            values: &NoLegacyValues,
            system_ops: &system_ops,
            custom_offsets: &[],
            timing_windows_ms: [[-16, 16], [-33, 33], [-116, 116], [-250, 250], [-250, 250]],
            now_ns,
        };
        let frame = NativePlayFrame {
            notes: &notes,
            progress: &progress,
            current_beat: 0.0,
            visible_beats: 4.0,
            bar_line_beats: &[],
            bpm_line_beats: &[],
            stop_line_beats: &[],
            bga: None,
        };
        out.clear();
        renderer.draw(now_ns, &source, Some(&frame), &mut BlockFont, &mut out, 1.0);
    }
    let instances = out.instances();
    // 배경·레인 판·판정선·노트·게이지·점수·판정 문자·콤보·제목이 모두 나와야 한다.
    assert!(instances.len() > 60, "{name}: {}", instances.len());
    assert!(
        out.batches().iter().any(|batch| batch.image.is_none()),
        "{name}: charts"
    );
}

#[test]
fn lift_and_lane_cover_offsets_follow_the_native_lane_length() {
    use crate::skin_state::SkinState;

    let renderer = renderer(PLAY_SKIN);
    let scale = GaugeScale {
        clear_percent: 80.0,
        max_percent: 100.0,
    };
    let mut state = SkinState::new(0, NS_PER_MS, 20.0, scale, vec![]);
    state.set_lane_length_px(renderer.skin().lane_length_px().expect("lanes"));
    state.set_lane_cover(false, crate::LaneCover::new(true, 250, 100));
    let source = super::LegacyPlaySource {
        state: &state,
        values: &NoLegacyValues,
        system_ops: &prismic_skin::SystemOps::default(),
        custom_offsets: &[],
        timing_windows_ms: Default::default(),
        now_ns: 0,
    };
    let up_px = |name: &str| {
        let index = prismic_pskin::names::SYSTEM_OFFSETS
            .iter()
            .position(|&offset| offset == name)
            .expect("system offset");
        NativeSource::offset(&source, OffsetId(index as u16)).up_px
    };
    // 레인 길이는 800px이다.
    assert_close(up_px("sys.lift"), 80.0, 1e-3);
    assert_close(up_px("sys.lanecover"), -200.0, 1e-3);
}

/// 차트 그래프 데이터만 주는 값.
#[derive(Default)]
struct ChartSource {
    recent: RecentOffsets,
    columns: Vec<NoteColumn>,
    gauge_percent: Vec<f32>,
    speed_changes: Vec<prismic_bms::SpeedChange>,
    scene_ms: f32,
}

impl Values for ChartSource {
    fn value(&self, _id: PropId) -> Slot {
        Slot::None
    }

    fn timer_on(&self, id: TimerId) -> bool {
        self.timer(id).is_some()
    }
}

impl NativeSource for ChartSource {
    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        (id == timer::SCENE).then_some(running(self.scene_ms))
    }

    fn gauge_scale(&self) -> Option<GaugeScale> {
        Some(GaugeScale {
            clear_percent: 80.0,
            max_percent: 100.0,
        })
    }

    fn timing_history(&self) -> Option<TimingHistory<'_>> {
        Some(TimingHistory {
            recent: &self.recent,
            windows_ms: [[-1, 1], [-2, 2], [-5, 5], [-8, 8], [-9, 10]],
        })
    }

    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        Some(GaugeHistory {
            samples_percent: &self.gauge_percent,
            sample_interval_ms: 500,
            duration_ms: 1000,
            border_percent: 80.0,
            max_percent: 100.0,
        })
    }

    fn note_distribution(&self, _kind: NoteChartKind) -> &[NoteColumn] {
        &self.columns
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        Some(BpmGraph {
            changes: &self.speed_changes,
            main_bpm: 120.0,
            min_bpm: 120.0,
            max_bpm: 240.0,
            length_ns: 1000 * NS_PER_MS,
        })
    }
}

const PLAYING: NativePlayFrame<'_> = NativePlayFrame {
    notes: &[],
    progress: &[],
    current_beat: 0.0,
    visible_beats: 4.0,
    bar_line_beats: &[],
    bpm_line_beats: &[],
    stop_line_beats: &[],
    bga: None,
};

/// 차트 부품 하나를 그린다.
fn draw_chart(
    part: &str,
    now_ms: i64,
    source: &ChartSource,
    play: Option<&NativePlayFrame<'_>>,
) -> Vec<SpriteInstance> {
    let temp = TempSkin::new(&format!(
        r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
draw {{ {part} }}
"##
    ));
    let skin = load(&temp.dir.join("play.pskin"), &Settings::default())
        .unwrap_or_else(|error| panic!("{error}"))
        .skin;
    let mut renderer = NativeRenderer::new(skin, &[]);
    let mut out = SpriteList::with_capacity(256);
    renderer.draw(
        now_ms * NS_PER_MS,
        source,
        play,
        &mut BlockFont,
        &mut out,
        1.0,
    );
    assert!(out.batches().iter().all(|batch| batch.image.is_none()));
    out.instances().to_vec()
}

#[test]
fn timing_chart_uses_center_then_line_color_order() {
    let mut source = ChartSource::default();
    source.recent.push(3);
    let sprites = draw_chart(
        r##"timing-chart judge-width-ms=10 x=100 y=0 w=21 h=10 \
            colors="#00ff00 #ff0000 #00000000 #00000000 #00000000 #00000000 #00000000""##,
        0,
        &source,
        None,
    );
    let with_color = |color: [f32; 4]| {
        sprites
            .iter()
            .filter(|sprite| sprite.color == color)
            .map(|sprite| sprite.dst_px())
            .collect::<Vec<_>>()
    };
    assert_eq!(with_color([0.0, 1.0, 0.0, 1.0]), [[110.0, 0.0, 1.0, 10.0]]);
    // FAST 3ms는 가운데에서 오른쪽으로 3칸이다.
    assert_eq!(with_color([1.0, 0.0, 0.0, 1.0]), [[113.0, 0.0, 1.0, 10.0]]);
}

#[test]
fn note_chart_reveals_from_the_left_and_shows_the_cursor_only_while_playing() {
    let mut column = [0; NOTE_CHART_CATEGORY_COUNT];
    column[0] = 2;
    let source = ChartSource {
        columns: vec![column; 4],
        scene_ms: 500.0,
        ..ChartSource::default()
    };
    let part =
        "note-chart delay-ms=1000 background=#false no-gap=#true no-gap-x=#true x=0 y=0 w=40 h=100";

    let cells = draw_chart(part, 2000, &source, None);
    // 절반만 드러났으므로 4열 중 2열이고, 세로는 20칸 중 2칸이다.
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[1].dst_px(), [10.0, 90.0, 10.0, 10.0]);

    let playing = draw_chart(part, 2000, &source, Some(&PLAYING));
    assert_eq!(playing.len(), 3);
    assert_eq!(playing[2].dst_px()[0], 20.0, "cursor at 2 s");

    let lead_in = draw_chart(part, -100, &source, Some(&PLAYING));
    assert_eq!(lead_in.len(), 2, "no cursor before the song starts");
}

#[test]
fn chart_multiplies_the_part_color_and_follows_its_transform() {
    let source = ChartSource {
        gauge_percent: vec![50.0, 50.0],
        ..ChartSource::default()
    };
    let sprites = draw_chart(
        r#"gauge-chart x=100 y=100 w=100 h=100 alpha=0.5 scale=2.0 pivot="top-left""#,
        0,
        &source,
        None,
    );
    assert_eq!(sprites[0].dst_px(), [100.0, 100.0, 200.0, 200.0]);
    // 클리어 기준(80%) 위쪽 20%.
    assert_close(sprites[1].dst_px()[3], 40.0, 1e-3);
    assert!(sprites.iter().all(|sprite| sprite.color[3] == 0.5));
}

#[test]
fn gauge_chart_without_background_draws_only_the_line() {
    let source = ChartSource {
        gauge_percent: vec![50.0, 50.0],
        ..ChartSource::default()
    };
    let part = "gauge-chart x=0 y=0 w=100 h=100";
    let filled = draw_chart(part, 0, &source, None);
    let bare = draw_chart(&format!("{part} background=#false"), 0, &source, None);
    assert_eq!(bare.len(), filled.len() - 2);
    assert!(bare.iter().all(|sprite| sprite.dst_px()[3] < 100.0));
}

#[test]
fn bpm_chart_draws_segments_in_part_colors() {
    let change = |time_ms: i64, bpm: f64| prismic_bms::SpeedChange {
        time_ns: time_ms * NS_PER_MS,
        bpm,
    };
    let source = ChartSource {
        speed_changes: vec![change(0, 120.0), change(1000, 240.0)],
        ..ChartSource::default()
    };
    let part = r##"bpm-chart x=0 y=0 w=100 h=60 line-width=2 \
        colors="#ff0000 #00ff00 #0000ff #ffff00 #ff00ff #00ffff""##;
    let sprites = draw_chart(part, 0, &source, None);
    let colors: Vec<[f32; 4]> = sprites.iter().map(|sprite| sprite.color).collect();
    assert_eq!(
        colors,
        [
            [0.0, 1.0, 1.0, 1.0],
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0]
        ],
        "transition, main, max"
    );
}

/// 칸 간격 100px, 가운데 칸은 2번. `on` 칸은 왼쪽으로 50px 나와 있고 높이가 더 크다.
fn bar_list_skin(scroll: &str) -> String {
    format!(
        r##"
pskin version=1 screen="select" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "cells" image="frame" cols=10 rows=1
draw {{
    bar-list center=2 {scroll} {{
        body "song" {{ src image="frame" }}
        body "folder" {{ src image="frame" }}
        slot 0 {{ off {{ key at-ms=0 x=100 y=0 w=500 h=40 }} }}
        slot 1 {{ off {{ key at-ms=0 x=100 y=100 w=500 h=40 }} }}
        slot 2 {{ on {{ key at-ms=0 x=50 y=200 w=500 h=80 }} }}
        slot 3 {{ off {{ key at-ms=0 x=100 y=300 w=500 h=40 }} }}
        slot 4 {{ off {{ key at-ms=0 x=100 y=400 w=500 h=40 }} }}
        level "hyper" digits=1 {{ src atlas="cells"; key at-ms=0 x=20 y=10 w=7 h=9 }}
        {PARTS}
    }}
}}
"##,
        PARTS = r##"
        title "normal" { key at-ms=0 x=60 y=5 w=400 h=30 }
        lamp "clear" { src image="frame"; key at-ms=0 x=0 y=0 w=3 h=40 }
        player-lamp "failed" { src image="frame"; key at-ms=0 x=0 y=0 w=4 h=40 }
        label "ln" { src image="frame"; key at-ms=0 x=480 y=0 w=5 h=5 }
        label "mine" { src image="frame"; key at-ms=0 x=490 y=0 w=6 h=6 }
"##
    )
}

struct BarSource {
    list_id: u64,
    count: usize,
    selected: usize,
    classic_scroll: f32,
    template: NativeBar<'static>,
}

impl BarSource {
    /// 바 `i`의 레벨은 `i`다. 레벨 숫자의 텍스처 좌표로 어느 바인지 알 수 있다.
    fn new(count: usize, selected: usize) -> Self {
        Self {
            list_id: 0,
            count,
            selected,
            classic_scroll: 0.0,
            template: NativeBar {
                kind: BarKind::Song,
                title: "",
                level: None,
                difficulty: 3,
                lamp: 0,
                labels: BarLabels::default(),
                lamp_distribution: [0; 4],
                rank_distribution: [0; 28],
            },
        }
    }
}

impl Values for BarSource {
    fn value(&self, _id: PropId) -> Slot {
        Slot::None
    }

    fn timer_on(&self, id: TimerId) -> bool {
        id == timer::SCENE
    }
}

impl NativeSource for BarSource {
    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        (id == timer::SCENE).then_some(running(0.0))
    }

    fn gauge_scale(&self) -> Option<GaugeScale> {
        Some(GaugeScale {
            clear_percent: 80.0,
            max_percent: 100.0,
        })
    }

    fn bar_list(&self) -> Option<&dyn NativeBarList> {
        Some(self)
    }
}

impl NativeBarList for BarSource {
    fn list_id(&self) -> u64 {
        self.list_id
    }

    fn bar_count(&self) -> usize {
        self.count
    }

    fn bar(&self, index: usize) -> NativeBar<'_> {
        assert!(index < self.count);
        NativeBar {
            level: Some(index as i32),
            ..self.template
        }
    }

    fn selected_bar(&self) -> usize {
        self.selected
    }

    fn classic_scroll(&self) -> f32 {
        self.classic_scroll
    }
}

fn draw_bars(
    renderer: &mut NativeRenderer,
    now_ms: i64,
    source: &BarSource,
) -> Vec<SpriteInstance> {
    let mut out = SpriteList::with_capacity(256);
    renderer.draw(
        now_ms * NS_PER_MS,
        source,
        None,
        &mut BlockFont,
        &mut out,
        1.0,
    );
    out.instances().to_vec()
}

const BODY_WIDTH_PX: f32 = 500.0;
const LEVEL_WIDTH_PX: f32 = 7.0;
/// 본문 왼쪽 위에서 레벨 숫자까지의 세로 거리.
const LEVEL_Y_PX: f32 = 10.0;

/// 그려진 바마다 (바 번호, 본문의 y). 위 칸부터다.
fn drawn_bars(sprites: &[SpriteInstance]) -> Vec<(usize, f32)> {
    sprites
        .iter()
        .filter(|sprite| sprite.dst_px()[2] == LEVEL_WIDTH_PX)
        .map(|sprite| {
            let bar = (sprite.uv[0] * 10.0).round() as usize;
            (bar, sprite.dst_px()[1] - LEVEL_Y_PX)
        })
        .collect()
}

fn bar_y(sprites: &[SpriteInstance], bar: usize) -> f32 {
    drawn_bars(sprites)
        .into_iter()
        .find(|(index, _)| *index == bar)
        .unwrap_or_else(|| panic!("bar {bar} is not drawn"))
        .1
}

#[test]
fn bar_list_puts_the_selected_bar_in_the_center_and_wraps_around() {
    let mut renderer = renderer(&bar_list_skin(""));
    let sprites = draw_bars(&mut renderer, 0, &BarSource::new(9, 0));
    assert_eq!(
        drawn_bars(&sprites),
        [(7, 0.0), (8, 100.0), (0, 200.0), (1, 300.0), (2, 400.0)]
    );
    assert_eq!(sprites[2].dst_px(), [50.0, 200.0, 500.0, 80.0]);

    assert!(draw_bars(&mut renderer, 0, &BarSource::new(0, 0)).is_empty());
}

#[test]
fn bar_parts_are_drawn_over_the_bodies_from_the_body_corner() {
    let mut renderer = renderer(&bar_list_skin(""));
    let mut source = BarSource::new(9, 0);
    source.template.title = "A";
    source.template.lamp = 1;
    source.template.labels = BarLabels {
        charge_note: true,
        mine: true,
        random: true,
    };
    let sprites = draw_bars(&mut renderer, 0, &source);
    let center: Vec<[f32; 4]> = sprites
        .iter()
        .skip(2)
        .step_by(5)
        .map(|sprite| sprite.dst_px())
        .collect();
    assert_eq!(
        center[..4],
        [
            [50.0, 200.0, 500.0, 80.0],
            [50.0, 200.0, 4.0, 40.0],
            [110.0, 205.0, 10.0, 30.0],
            [70.0, 210.0, 7.0, 9.0],
        ],
        "body, player-lamp fallback, normal title fallback, level"
    );
    let labels: Vec<f32> = sprites[20..]
        .iter()
        .map(|sprite| sprite.dst_px()[2])
        .collect();
    assert_eq!(labels, [5.0, 6.0].repeat(5), "ln stands in for cn");

    source.template.kind = BarKind::Folder;
    let sprites = draw_bars(&mut renderer, 0, &source);
    assert!(drawn_bars(&sprites).is_empty(), "folders have no level");
}

#[test]
fn bar_graph_splits_its_width_by_lamp_count() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="select" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "lamps" image="frame" cols=4 rows=1
draw {
    bar-list center=0 {
        body "folder" { src image="frame" }
        slot 0 { on { key at-ms=0 x=100 y=50 w=500 h=40 } }
        graph kind="lamp" { src atlas="lamps"; key at-ms=0 x=10 y=30 w=200 h=8 }
    }
}
"##,
    );
    let mut source = BarSource::new(1, 0);
    source.template.kind = BarKind::Folder;
    assert_eq!(draw_bars(&mut renderer, 0, &source).len(), 1);
    source.template.lamp_distribution = [1, 0, 0, 3];
    let sprites = draw_bars(&mut renderer, 0, &source);
    assert_eq!(sprites.len(), 3);
    assert_eq!(sprites[1].dst_px(), [110.0, 80.0, 150.0, 8.0]);
    assert_close(sprites[1].uv[0], 0.75, 1e-6);
    assert_eq!(sprites[2].dst_px(), [260.0, 80.0, 50.0, 8.0]);
    assert_close(sprites[2].uv[0], 0.0, 1e-6);
}

#[test]
fn classic_scroll_moves_position_only_toward_the_neighbor() {
    let mut renderer = renderer(&bar_list_skin(""));
    let mut source = BarSource::new(9, 4);
    source.classic_scroll = 0.25;
    let sprites = draw_bars(&mut renderer, 0, &source);
    assert_eq!(
        sprites[2].dst_px(),
        [62.5, 225.0, 500.0, 80.0],
        "the size stays"
    );
    assert_eq!(bar_y(&sprites, 6), 400.0, "no neighbor past the last slot");
    source.classic_scroll = -0.25;
    assert_eq!(bar_y(&draw_bars(&mut renderer, 0, &source), 4), 175.0);
}

const SPRING_SCROLL: &str = r#"scroll="spring" scroll-duration-ms=300 scroll-bounce=0.3"#;

#[test]
fn spring_scroll_moves_every_bar_continuously() {
    let mut renderer = renderer(&bar_list_skin(SPRING_SCROLL));
    let mut source = BarSource::new(9, 4);
    let resting = draw_bars(&mut renderer, 0, &source);
    assert_eq!(
        bar_y(&resting, 4),
        200.0,
        "the first frame does not animate"
    );

    source.selected = 5;
    let mut previous = [bar_y(&resting, 4), bar_y(&resting, 5)];
    let mut previous_height = resting[2].dst_px()[3];
    let mut lowest = f32::MAX;
    for now_ms in 1..=2000 {
        let sprites = draw_bars(&mut renderer, now_ms, &source);
        let current = [bar_y(&sprites, 4), bar_y(&sprites, 5)];
        for (now, before) in current.iter().zip(previous) {
            assert_close(*now, before, 2.0);
        }
        let tallest = sprites
            .iter()
            .filter(|sprite| sprite.dst_px()[2] == BODY_WIDTH_PX)
            .map(|sprite| sprite.dst_px()[3])
            .fold(0.0, f32::max);
        assert_close(tallest, previous_height, 1.0);
        lowest = lowest.min(current[1]);
        previous = current;
        previous_height = tallest;
    }
    assert!(lowest < 200.0, "bounce 0.3 passes the center: {lowest}");
    assert_eq!(previous, [100.0, 200.0], "comes to an exact rest");
}

#[test]
fn spring_scroll_takes_the_short_way_around() {
    let mut renderer = renderer(&bar_list_skin(SPRING_SCROLL));
    let mut source = BarSource::new(9, 8);
    draw_bars(&mut renderer, 0, &source);
    source.selected = 0;
    let y = bar_y(&draw_bars(&mut renderer, 1, &source), 0);
    assert!((290.0..300.0).contains(&y), "one bar forward: {y}");
}

#[test]
fn spring_scroll_follows_the_input_direction_with_two_bars() {
    for (classic_scroll, came_from_below) in [(1.0, true), (-1.0, false)] {
        let mut renderer = renderer(&bar_list_skin(SPRING_SCROLL));
        let mut source = BarSource::new(2, 0);
        draw_bars(&mut renderer, 0, &source);
        source.selected = 1;
        source.classic_scroll = classic_scroll;
        let sprites = draw_bars(&mut renderer, 1, &source);
        let center_bar_y = drawn_bars(&sprites)[2].1;
        assert_eq!(
            center_bar_y < 200.0,
            came_from_below,
            "scroll {classic_scroll}: {center_bar_y}"
        );
    }
}

#[test]
fn spring_scroll_jumps_when_the_list_changes_or_the_scene_restarts() {
    let mut renderer = renderer(&bar_list_skin(SPRING_SCROLL));
    let mut source = BarSource::new(9, 4);
    draw_bars(&mut renderer, 0, &source);
    source.selected = 5;
    draw_bars(&mut renderer, 50, &source);

    source.list_id = 1;
    source.selected = 2;
    let opened = draw_bars(&mut renderer, 60, &source);
    assert_eq!(bar_y(&opened, 2), 200.0);
    let settled = draw_bars(&mut renderer, 70, &source);
    assert_eq!(bar_y(&settled, 2), 200.0, "no leftover velocity");

    source.selected = 3;
    draw_bars(&mut renderer, 80, &source);
    renderer.reset();
    assert_eq!(bar_y(&draw_bars(&mut renderer, 90, &source), 3), 200.0);
}

fn draw_at(renderer: &mut NativeRenderer, source: &Source, now_ms: i64) -> SpriteList {
    let mut out = SpriteList::with_capacity(64);
    renderer.draw(
        now_ms * NS_PER_MS,
        source,
        None,
        &mut BlockFont,
        &mut out,
        1.0,
    );
    out
}

#[test]
fn group_moves_scales_and_tints_everything_inside() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="play" width=1920 height=1080
image "frame" path="img/frame.png"
atlas "digits" image="frame" cols=10 rows=1
draw {
    group x=100 y=50 w=200 h=100 scale=2.0 pivot="top-left" alpha=0.5 {
        sprite x=10 y=20 w=30 h=40 color="#ff000080" { src image="frame" }
        number value=7 digits=1 x=0 y=0 w=10 h=10 { src atlas="digits" }
        group x=5 y=5 w=10 h=10 alpha=0.5 {
            rect x=0 y=0 w=10 h=10
        }
    }
    sprite x=1 y=2 w=3 h=4 { src image="frame" }
}
"##,
    );
    let out = draw_at(&mut renderer, &Source::default(), 0);
    let sprites = out.instances();
    assert_eq!(sprites.len(), 4);
    assert_all_close(sprites[0].dst_px(), [120.0, 90.0, 60.0, 80.0]);
    let alpha = 0.5 * 128.0 / 255.0;
    assert_all_close(sprites[0].color, [alpha, 0.0, 0.0, alpha]);
    assert_all_close(sprites[1].dst_px(), [100.0, 50.0, 20.0, 20.0]);
    assert_all_close(sprites[2].dst_px(), [110.0, 60.0, 20.0, 20.0]);
    assert_all_close(sprites[2].color, [0.25; 4]);
    assert_eq!(sprites[3].dst_px(), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(sprites[3].color, [1.0; 4]);
}

#[test]
fn hidden_group_draws_nothing() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="play" width=1920 height=1080
draw {
    group x=0 y=0 w=10 h=10 timer="judge" { rect x=0 y=0 w=10 h=10 }
    group x=0 y=0 w=10 h=10 show-when="score.combo > 0" { rect x=0 y=0 w=10 h=10 }
}
"##,
    );
    assert!(
        draw_at(&mut renderer, &Source::default(), 0)
            .instances()
            .is_empty()
    );
    let shown = Source {
        judge_elapsed_ms: Some(0.0),
        combo: 1,
        ..Source::default()
    };
    assert_eq!(draw_at(&mut renderer, &shown, 16).instances().len(), 2);
}

#[test]
fn group_clip_reaches_every_child() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="play" width=1920 height=1080
draw {
    group x=0 y=0 w=100 h=100 {
        clip radius=8
        rect x=0 y=0 w=10 h=10
        group x=0 y=0 w=50 h=50 { clip; rect x=0 y=0 w=10 h=10 }
    }
    rect x=0 y=0 w=10 h=10
}
"##,
    );
    let out = draw_at(&mut renderer, &Source::default(), 0);
    assert_eq!(out.instances().len(), 3);
    assert_eq!(out.clips().len(), 2);
    assert_eq!(out.batches().len(), 1, "clips do not split batches");
}

#[test]
fn shear_leans_the_top_edge_to_the_right() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="play" width=1920 height=1080
draw { rect x=100 y=100 w=40 h=20 shear-x=0.5 pivot="bottom-left" }
"##,
    );
    let out = draw_at(&mut renderer, &Source::default(), 0);
    let sprite = out.instances()[0];
    // 아랫변은 제자리이고 20px 위의 윗변은 10px 오른쪽이다.
    assert_all_close(sprite.edges_px, [40.0, 0.0, -10.0, 20.0]);
    assert_eq!(sprite.origin_px, [110.0, 100.0]);
}

#[test]
fn physics_inside_a_hidden_group_keeps_running() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="play" width=1920 height=1080
draw {
    group x=0 y=0 w=10 h=10 show-when="gauge.value > 50" {
        rect x=0 y=0 w=10 h=10 { follow "x" target="score.combo" half-life-ms=10 }
    }
}
"##,
    );
    draw_at(&mut renderer, &Source::default(), 0);
    let mut source = Source {
        combo: 100,
        ..Source::default()
    };
    for now_ms in [50, 100, 150, 200] {
        assert!(
            draw_at(&mut renderer, &source, now_ms)
                .instances()
                .is_empty()
        );
    }
    source.gauge = 60.0;
    let out = draw_at(&mut renderer, &source, 200);
    assert_close(out.instances()[0].dst_px()[0], 100.0, 0.01);
}

/// 폭이 크기의 절반인 글자를 내고, 요청받은 글리프 크기를 기록하는 시스템 폰트.
#[derive(Default)]
struct RecordingFont {
    px_sizes: Vec<u16>,
}

impl SystemFont for RecordingFont {
    fn advance_px(&mut self, _ch: char, px_size: u16) -> f32 {
        f32::from(px_size) / 2.0
    }

    fn draw_char(
        &mut self,
        _ch: char,
        [x, y]: [f32; 2],
        px_size: u16,
        x_scale: f32,
        _color: [f32; 4],
        out: &mut SpriteList,
    ) {
        if !self.px_sizes.contains(&px_size) {
            self.px_sizes.push(px_size);
        }
        let height_px = f32::from(px_size);
        let rect = [x, y, height_px / 2.0 * x_scale, height_px];
        out.push(
            0,
            SpriteBlend::Alpha,
            SpriteQuad::plain(rect, [0.0, 0.0, 1.0, 1.0]),
        );
    }
}

fn draw_text_skin(
    renderer: &mut NativeRenderer,
    source: &Source,
    font: &mut RecordingFont,
    screen_scale: f32,
) -> Vec<SpriteInstance> {
    let mut out = SpriteList::with_capacity(16);
    renderer.draw(0, source, None, font, &mut out, screen_scale);
    out.instances().to_vec()
}

fn text_skin(parts: &str) -> NativeRenderer {
    renderer(&format!(
        "pskin version=1 screen=\"play\" width=1920 height=1080\ndraw {{\n{parts}\n}}\n"
    ))
}

#[test]
fn glyphs_are_made_at_screen_size_and_placed_in_skin_px() {
    let mut renderer = text_skin(r#"text literal="AB" align="right" x=500 y=40 w=1000 h=20"#);
    let mut font = RecordingFont::default();
    let sprites = draw_text_skin(&mut renderer, &Source::default(), &mut font, 2.0);
    assert_eq!(font.px_sizes, [40]);
    assert_all_close(sprites[0].dst_px(), [480.0, 40.0, 10.0, 20.0]);
    assert_all_close(sprites[1].dst_px(), [490.0, 40.0, 10.0, 20.0]);
}

#[test]
fn wide_text_is_squeezed_in_skin_px() {
    let mut renderer = text_skin(r#"text literal="ABCD" x=100 y=40 w=20 h=20"#);
    let mut font = RecordingFont::default();
    let sprites = draw_text_skin(&mut renderer, &Source::default(), &mut font, 2.0);
    assert_all_close(sprites[3].dst_px(), [115.0, 40.0, 5.0, 20.0]);
}

#[test]
fn text_inside_a_group_lands_on_whole_screen_px() {
    const SCREEN_SCALE: f32 = 4.0 / 3.0;
    let mut renderer =
        text_skin(r#"group x=32 y=781 w=500 h=100 { text literal="A" x=10 y=7 w=400 h=28 }"#);
    let mut font = RecordingFont::default();
    let sprites = draw_text_skin(&mut renderer, &Source::default(), &mut font, SCREEN_SCALE);
    assert_eq!(font.px_sizes, [37]);
    let [x, y, w, h] = sprites[0].dst_px().map(|px| px * SCREEN_SCALE);
    assert_all_close([x, y, w, h], [56.0, 1051.0, 18.5, 37.0]);
}

#[test]
fn animated_height_makes_glyphs_only_at_the_tallest_key() {
    let mut renderer = text_skin(
        r#"
        text literal="A" timer="judge" {
            key at-ms=0 x=0 y=0 w=1000 h=20
            key at-ms=100 h=80
        }
        text literal="A" x=0 y=0 w=1000 h=200 {
            track "h" timer="judge" { key at-ms=0 value=30; key at-ms=100 value=60 }
        }
        "#,
    );
    let mut font = RecordingFont::default();
    for (judge_ms, key_height, track_height) in
        [(0.0, 20.0, 30.0), (50.0, 50.0, 45.0), (100.0, 80.0, 60.0)]
    {
        let source = Source {
            judge_elapsed_ms: Some(judge_ms),
            ..Source::default()
        };
        let sprites = draw_text_skin(&mut renderer, &source, &mut font, 1.0);
        assert_close(sprites[0].dst_px()[3], key_height, 1e-3);
        assert_close(sprites[1].dst_px()[3], track_height, 1e-3);
    }
    assert_eq!(font.px_sizes, [80, 60]);
}

#[test]
fn prewarm_covers_hidden_text_and_follows_the_screen_scale() {
    let mut renderer = text_skin(
        r#"group x=0 y=0 w=10 h=10 { text literal="A" timer="judge" x=0 y=0 w=100 h=20 }"#,
    );
    let mut font = RecordingFont::default();
    renderer.prewarm_text(&Source::default(), &mut font, 1.5);
    assert_eq!(font.px_sizes, [30]);

    font.px_sizes.clear();
    assert!(draw_text_skin(&mut renderer, &Source::default(), &mut font, 1.5).is_empty());
    assert!(
        font.px_sizes.is_empty(),
        "same scale is not prewarmed again"
    );

    draw_text_skin(&mut renderer, &Source::default(), &mut font, 2.0);
    assert_eq!(font.px_sizes, [40]);
}

/// 옛 번호로 값을 주는 곡 선택 화면. 바는 LR2 램프 번호 0·1·3·6 순서로 넷이고 모두 곡이다.
#[derive(Default)]
struct LegacyBars {
    selected: usize,
    list_id: u64,
}

const LR2_LAMPS: [usize; 4] = [0, 1, 3, 6];

impl SelectSource for LegacyBars {
    fn bar_count(&self) -> usize {
        LR2_LAMPS.len()
    }

    fn bar(&self, index: usize) -> BarInfo<'_> {
        let mut lamp_distribution = [0; prismic_skin::BAR_LAMP_KIND_COUNT];
        for (count, lamp) in (10..).zip(LR2_LAMPS) {
            lamp_distribution[lamp] = count;
        }
        BarInfo {
            kind: BarKind::Song,
            title: "Song",
            level: Some(index as i32),
            difficulty: 3,
            lamp: LR2_LAMPS[index],
            labels: BarLabels::default(),
            lamp_distribution,
            rank_distribution: [0; 28],
        }
    }

    fn selected_bar(&self) -> usize {
        self.selected
    }

    /// 2 = 곡 바, 90 = 클리어.
    fn op(&self, id: i32) -> bool {
        [2, 90].contains(&id)
    }

    fn number(&self, id: i32) -> Option<i32> {
        (id == 71).then_some(1234)
    }

    fn text(&self, _id: i32) -> &str {
        "text"
    }

    fn rate(&self, _id: i32) -> f32 {
        0.5
    }

    fn bar_list_id(&self) -> u64 {
        self.list_id
    }
}

fn screen_source<'a>(
    state: &'a SelectState,
    values: &'a LegacyBars,
    custom_offsets: &'a [OffsetValue],
    now_ms: i64,
) -> LegacyScreenSource<'a> {
    LegacyScreenSource {
        state,
        values,
        custom_offsets,
        now_ns: now_ms * NS_PER_MS,
    }
}

#[test]
fn legacy_screen_values_reach_the_native_names() {
    let mut state = SelectState::new(100 * NS_PER_MS, 50);
    state.set_panel(2, 120 * NS_PER_MS);
    state.update(130 * NS_PER_MS);
    let values = LegacyBars {
        list_id: 7,
        ..LegacyBars::default()
    };
    let offsets = [OffsetValue {
        x_px: 5.0,
        ..OffsetValue::default()
    }];
    let source = screen_source(&state, &values, &offsets, 130);

    let elapsed_ms = |name: &str| {
        let id = prismic_pskin::names::game_timer_by_name(name).unwrap();
        NativeSource::timer(&source, id).map(|timer| timer.elapsed_ms)
    };
    assert_eq!(elapsed_ms("scene"), Some(30.0));
    assert_eq!(elapsed_ms("songbar-change"), Some(30.0));
    assert_eq!(elapsed_ms("panel.on.2"), Some(10.0));
    assert_eq!(elapsed_ms("panel.on.1"), None);
    assert_eq!(elapsed_ms("input-start"), None);
    assert_eq!(elapsed_ms("judge"), None);

    // 최고 EX 점수(71)는 플레이의 지금 점수(100)와 같은 이름이다.
    assert_eq!(source.value(prop::SCORE_EX), Slot::Int(1234));
    let first_custom = prismic_pskin::names::SYSTEM_OFFSETS.len() as u16;
    assert_eq!(source.offset(OffsetId(first_custom)).x_px, 5.0);
    assert_eq!(source.offset(OffsetId(first_custom + 1)).x_px, 0.0);
    assert_eq!(source.offset(OffsetId(0)).x_px, 0.0);

    let list = source.bar_list().unwrap();
    assert_eq!(list.list_id(), 7);
    let lamps: Vec<usize> = (0..4).map(|index| list.bar(index).lamp).collect();
    assert_eq!(lamps, [0, 1, 2, 3], "bar.lamp order");
    assert_eq!(list.bar(0).lamp_distribution, [10, 11, 12, 13]);
}

#[test]
fn the_app_can_override_the_skin_bar_scroll() {
    let state = SelectState::new(0, 0);
    let first = LegacyBars::default();
    let next = LegacyBars {
        selected: 1,
        ..LegacyBars::default()
    };
    let center_y_after_move = |scroll: Option<BarScroll>| {
        let mut renderer = renderer(&bar_list_skin(""));
        if let Some(scroll) = scroll {
            renderer.set_bar_scroll(scroll);
        }
        let mut sprites = SpriteList::with_capacity(256);
        for (now_ms, values) in [(0, &first), (10, &next)] {
            sprites.clear();
            renderer.draw(
                now_ms * NS_PER_MS,
                &screen_source(&state, values, &[], now_ms),
                None,
                &mut BlockFont,
                &mut sprites,
                1.0,
            );
        }
        bar_y(sprites.instances(), 1)
    };
    assert_eq!(center_y_after_move(None), 200.0, "classic without progress");
    assert_eq!(center_y_after_move(Some(BarScroll::Classic)), 200.0);
    let y = center_y_after_move(Some(BarScroll::default_spring()));
    assert!((200.0..300.0).contains(&y) && y > 200.0, "{y}");
}

#[test]
fn streamed_images_use_their_own_texture_and_size() {
    let mut renderer = renderer(
        r##"
pskin version=1 screen="decide" width=1920 height=1080
image "frame" path="img/frame.png"
image "stagefile" system="stagefile"
draw {
    sprite x=0 y=0 w=10 h=10 { src image="stagefile" x=0 y=0 w=320 h=240 }
    sprite x=20 y=0 w=10 h=10 { src image="frame" }
}
"##,
    );
    let state = SelectState::new(0, 0);
    let values = LegacyBars::default();
    let draw = |renderer: &mut NativeRenderer| {
        let mut sprites = SpriteList::with_capacity(8);
        renderer.draw(
            0,
            &screen_source(&state, &values, &[], 0),
            None,
            &mut BlockFont,
            &mut sprites,
            1.0,
        );
        sprites
    };
    assert_eq!(draw(&mut renderer).instances().len(), 1, "size unknown");
    renderer.stream_image(StreamedImage {
        skin_image: 1,
        gpu_image: 9,
        size_px: [640, 480],
    });
    let sprites = draw(&mut renderer);
    let textures: Vec<usize> = sprites
        .batches()
        .iter()
        .filter_map(|batch| batch.image)
        .collect();
    assert_eq!(textures, [9, 0]);
    assert_eq!(sprites.instances()[0].uv, [0.0, 0.0, 0.5, 0.5]);
}

#[test]
fn example_screens_draw_through_legacy_values() {
    for name in [
        "minimal-screens/select",
        "minimal-screens/decide",
        "minimal-screens/result",
        "prismic/select",
        "prismic/decide",
        "prismic/result",
    ] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/skin-examples")
            .join(format!("{name}.pskin"));
        let skin = load(&path, &Settings::default())
            .unwrap_or_else(|error| panic!("{error}"))
            .skin;
        let sizes = vec![Some(IMAGE_SIZE); skin.images.len()];
        let mut renderer = NativeRenderer::new(skin, &sizes);
        let mut state = SelectState::new(0, 0);
        let values = LegacyBars::default();
        let mut sprites = SpriteList::with_capacity(4096);
        let mut most_sprites = 0;
        for now_ms in (0..2000).step_by(100) {
            state.update(now_ms * NS_PER_MS);
            sprites.clear();
            renderer.draw(
                now_ms * NS_PER_MS,
                &screen_source(&state, &values, &[], now_ms),
                None,
                &mut BlockFont,
                &mut sprites,
                1.0,
            );
            assert_eq!(sprites.dropped_count(), 0, "{name}");
            most_sprites = most_sprites.max(sprites.instances().len());
        }
        assert!(most_sprites > 10, "{name}: {most_sprites}");
    }
}
