use prismic_bms::{Chart, ChartTotal, KeysoundId, Lane, load_chart};

use super::*;
use crate::windows::{
    BAD_WINDOW_NS, EMPTY_POOR_EARLY_NS, EMPTY_POOR_LATE_NS, GOOD_WINDOW_NS, GREAT_WINDOW_NS,
    PGREAT_WINDOW_NS,
};

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const NANOS_PER_MILLI: i64 = 1_000_000;
/// 120 BPM에서 1번 마디 시작.
const MEASURE_ONE_NS: i64 = 2 * NANOS_PER_SECOND;
const KEYSOUND_01: Option<KeysoundId> = Some(KeysoundId(0));
const KEYSOUND_02: Option<KeysoundId> = Some(KeysoundId(1));

fn load(body: &str) -> Chart {
    let source = format!("#PLAYER 1\n#BPM 120\n#WAV01 a.wav\n#WAV02 b.wav\n{body}");
    load_chart(source.as_bytes()).expect("테스트 차트는 로드돼야 한다")
}

struct Recorder {
    judge: Judge,
    events: Vec<JudgeEvent>,
}

impl Recorder {
    fn new(body: &str) -> Self {
        Self {
            judge: Judge::new(&load(body)),
            events: Vec::new(),
        }
    }

    fn press(&mut self, lane: Lane, time_ns: i64) -> Option<KeysoundId> {
        let events = &mut self.events;
        self.judge
            .press(lane, time_ns, &mut |event| events.push(event))
    }

    fn release(&mut self, lane: Lane, time_ns: i64) -> Option<KeysoundId> {
        let events = &mut self.events;
        self.judge
            .release(lane, time_ns, &mut |event| events.push(event))
    }

    fn advance(&mut self, time_ns: i64) {
        let events = &mut self.events;
        self.judge.advance(time_ns, &mut |event| events.push(event));
    }

    fn judgments(&self) -> Vec<(u32, NotePart, Judgment)> {
        self.events
            .iter()
            .map(|event| (event.note_index, event.part, event.judgment))
            .collect()
    }
}

fn single_press(offset_ns: i64) -> Vec<(u32, NotePart, Judgment)> {
    let mut recorder = Recorder::new("#00111:01\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS + offset_ns);
    recorder.judgments()
}

fn head(note_index: u32, judgment: Judgment) -> (u32, NotePart, Judgment) {
    (note_index, NotePart::Head, judgment)
}

fn tail(note_index: u32, judgment: Judgment) -> (u32, NotePart, Judgment) {
    (note_index, NotePart::Tail, judgment)
}

#[test]
fn windows_are_whole_60fps_frames() {
    assert_eq!(PGREAT_WINDOW_NS, 16_666_667);
    assert_eq!(GREAT_WINDOW_NS, 33_333_333);
    assert_eq!(GOOD_WINDOW_NS, 116_666_667);
    assert_eq!(BAD_WINDOW_NS, 250 * NANOS_PER_MILLI);
}

#[test]
fn window_edges_are_inclusive_and_symmetric() {
    for sign in [-1, 1] {
        let cases = [
            (PGREAT_WINDOW_NS, Judgment::PGreat),
            (PGREAT_WINDOW_NS + 1, Judgment::Great),
            (GREAT_WINDOW_NS, Judgment::Great),
            (GREAT_WINDOW_NS + 1, Judgment::Good),
            (GOOD_WINDOW_NS, Judgment::Good),
            (GOOD_WINDOW_NS + 1, Judgment::Bad),
            (BAD_WINDOW_NS, Judgment::Bad),
        ];
        for (distance_ns, expected) in cases {
            assert_eq!(
                single_press(sign * distance_ns),
                vec![head(0, expected)],
                "offset {}",
                sign * distance_ns
            );
        }
    }
}

#[test]
fn press_just_before_bad_window_is_fast_empty_poor_and_keeps_note() {
    let mut recorder = Recorder::new("#00111:01\n");
    let keysound = recorder.press(Lane::Key1, MEASURE_ONE_NS - BAD_WINDOW_NS - 1);
    assert_eq!(keysound, KEYSOUND_01);
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::EmptyPoor), head(0, Judgment::PGreat)]
    );
}

#[test]
fn press_beyond_empty_poor_window_judges_nothing() {
    assert_eq!(single_press(-EMPTY_POOR_EARLY_NS - 1), vec![]);
    assert_eq!(
        single_press(-EMPTY_POOR_EARLY_NS),
        vec![head(0, Judgment::EmptyPoor)]
    );
}

#[test]
fn second_press_on_judged_note_is_empty_poor_within_late_window() {
    let mut recorder = Recorder::new("#00111:01\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    recorder.press(Lane::Key1, MEASURE_ONE_NS + EMPTY_POOR_LATE_NS);
    recorder.press(Lane::Key1, MEASURE_ONE_NS + EMPTY_POOR_LATE_NS + 1);
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::PGreat), head(0, Judgment::EmptyPoor)]
    );
}

#[test]
fn unpressed_note_becomes_poor_after_late_bad_edge() {
    let mut recorder = Recorder::new("#00111:01\n");
    recorder.advance(MEASURE_ONE_NS + BAD_WINDOW_NS);
    assert!(recorder.events.is_empty());
    assert_eq!(
        recorder.judge.next_deadline_ns(),
        Some(MEASURE_ONE_NS + BAD_WINDOW_NS + 1)
    );
    recorder.advance(MEASURE_ONE_NS + BAD_WINDOW_NS + 1);
    assert_eq!(recorder.judgments(), vec![head(0, Judgment::Poor)]);
    assert!(recorder.judge.is_complete());
    assert_eq!(recorder.judge.next_deadline_ns(), None);
}

#[test]
fn earlier_note_is_target_while_it_can_still_be_good() {
    // 16분 간격(125ms) 두 노트. 두 번째 노트 시각에 누르면 첫 노트는 아직 BAD 창 안이지만 GOOD은 아니다.
    let mut recorder = Recorder::new("#00111:01010000000000000000000000000000\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS + GOOD_WINDOW_NS);
    assert_eq!(recorder.judgments(), vec![head(0, Judgment::Good)]);
}

#[test]
fn later_note_is_target_once_earlier_cannot_be_good() {
    let mut recorder = Recorder::new("#00111:01020000000000000000000000000000\n");
    let second_ns = MEASURE_ONE_NS + 125 * NANOS_PER_MILLI;
    let keysound = recorder.press(Lane::Key1, second_ns);
    assert_eq!(keysound, KEYSOUND_02);
    assert_eq!(recorder.judgments(), vec![head(1, Judgment::PGreat)]);
    recorder.advance(MEASURE_ONE_NS + BAD_WINDOW_NS + 1);
    assert_eq!(
        recorder.judgments(),
        vec![head(1, Judgment::PGreat), head(0, Judgment::Poor)]
    );
}

#[test]
fn judged_note_does_not_block_next_note() {
    let mut recorder = Recorder::new("#00111:01010000000000000000000000000000\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    recorder.press(Lane::Key1, MEASURE_ONE_NS + 125 * NANOS_PER_MILLI);
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::PGreat), head(1, Judgment::PGreat)]
    );
}

#[test]
fn empty_press_plays_last_passed_sound_including_invisible() {
    // 1번 건반: 보이는 노트(01) 2초, 보이지 않는 노트(02) 3초.
    let mut recorder = Recorder::new("#00111:01\n#00131:0002\n");
    assert_eq!(recorder.press(Lane::Key1, 0), KEYSOUND_01);
    recorder.advance(MEASURE_ONE_NS + BAD_WINDOW_NS + 1);
    assert_eq!(
        recorder.press(Lane::Key1, MEASURE_ONE_NS + 900 * NANOS_PER_MILLI),
        KEYSOUND_01
    );
    assert_eq!(
        recorder.press(Lane::Key1, 3 * NANOS_PER_SECOND),
        KEYSOUND_02
    );
    assert_eq!(recorder.press(Lane::Key2, 3 * NANOS_PER_SECOND), None);
}

#[test]
fn charge_note_release_upgrades_good_to_pgreat_and_plays_end_sound() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    let end_ns = 3 * NANOS_PER_SECOND;
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    let keysound = recorder.release(Lane::Key1, end_ns - GOOD_WINDOW_NS);
    assert_eq!(keysound, KEYSOUND_02);
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::PGreat), tail(0, Judgment::PGreat)]
    );
    assert!(recorder.judge.is_complete());
}

#[test]
fn charge_note_released_too_early_is_poor_without_sound() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    let keysound = recorder.release(Lane::Key1, MEASURE_ONE_NS + 100 * NANOS_PER_MILLI);
    assert_eq!(keysound, None);
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::PGreat), tail(0, Judgment::Poor)]
    );
}

#[test]
fn charge_note_held_past_end_is_poor_after_late_bad_edge() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    let end_ns = 3 * NANOS_PER_SECOND;
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    assert_eq!(
        recorder.judge.next_deadline_ns(),
        Some(end_ns + BAD_WINDOW_NS + 1)
    );
    recorder.advance(end_ns + BAD_WINDOW_NS + 1);
    assert_eq!(
        recorder.release(Lane::Key1, end_ns + BAD_WINDOW_NS + 2),
        None
    );
    assert_eq!(
        recorder.judgments(),
        vec![head(0, Judgment::PGreat), tail(0, Judgment::Poor)]
    );
}

#[test]
fn charge_note_started_with_bad_has_no_tail_judgment() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS + BAD_WINDOW_NS);
    assert_eq!(recorder.release(Lane::Key1, 3 * NANOS_PER_SECOND), None);
    recorder.advance(4 * NANOS_PER_SECOND);
    assert_eq!(recorder.judgments(), vec![head(0, Judgment::Bad)]);
    assert!(recorder.judge.is_complete());
}

#[test]
fn missed_charge_note_has_no_tail_judgment() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    recorder.advance(4 * NANOS_PER_SECOND);
    assert_eq!(recorder.judgments(), vec![head(0, Judgment::Poor)]);
}

#[test]
fn press_while_holding_same_lane_is_ignored() {
    let mut recorder = Recorder::new("#LNTYPE 1\n#00151:0102\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    assert_eq!(
        recorder.press(Lane::Key1, MEASURE_ONE_NS + NANOS_PER_MILLI),
        None
    );
    assert_eq!(recorder.judgments(), vec![head(0, Judgment::PGreat)]);
}

#[test]
fn mines_are_not_judged() {
    let mut recorder = Recorder::new("#001D1:01\n#00212:01\n");
    recorder.press(Lane::Key1, MEASURE_ONE_NS);
    recorder.advance(3 * NANOS_PER_SECOND);
    assert!(recorder.events.is_empty());
}

#[test]
fn scoreboard_counts_combo_and_ex_score() {
    let mut board = ScoreBoard::default();
    let event = |judgment| JudgeEvent {
        note_index: 0,
        part: NotePart::Head,
        judgment,
        offset_ns: 0,
    };
    for judgment in [
        Judgment::PGreat,
        Judgment::Great,
        Judgment::EmptyPoor,
        Judgment::Good,
        Judgment::Bad,
        Judgment::PGreat,
    ] {
        board.apply(&event(judgment));
    }
    assert_eq!(board.ex_score(), 5);
    assert_eq!(board.max_combo(), 3);
    assert_eq!(board.combo(), 1);
    assert_eq!(board.count(Judgment::EmptyPoor), 1);
    board.apply(&event(Judgment::Poor));
    assert_eq!(board.combo(), 0);
}

fn event(judgment: Judgment) -> JudgeEvent {
    JudgeEvent {
        note_index: 0,
        part: NotePart::Head,
        judgment,
        offset_ns: 0,
    }
}

#[test]
fn gauge_gain_is_total_over_notes_counting_charge_notes_twice() {
    // 일반 노트 2개 + CN 1개(노트 2개) + 지뢰 1개 → 노트 수 4.
    let chart = load("#TOTAL 200\n#LNTYPE 1\n#00111:0101\n#00152:01000100\n#001D3:01\n");
    let gauge = GrooveGauge::new(&chart);
    assert_eq!(gauge.value_percent(), 22.0);
    assert_eq!(gauge.gain_percent(), 50.0);
}

#[test]
fn gauge_without_total_uses_iidx_formula() {
    let chart = load("#00111:01010101\n");
    let expected_total = 7.605 * 4.0 / (0.01 * 4.0 + 6.5);
    assert!((GrooveGauge::new(&chart).gain_percent() - expected_total / 4.0).abs() < 1e-12);
}

#[test]
fn bmson_total_is_a_percent_of_the_iidx_formula() {
    let mut chart = load("#00111:01010101\n");
    let default_total = 7.605 * 4.0 / (0.01 * 4.0 + 6.5);
    chart.meta.total = Some(ChartTotal::PercentOfDefault(100.0));
    assert!((chart_total(&chart) - default_total).abs() < 1e-12);
    chart.meta.total = Some(ChartTotal::PercentOfDefault(120.0));
    assert!((chart_total(&chart) - default_total * 1.2).abs() < 1e-12);
}

#[test]
fn gauge_follows_iidx_normal_amounts_and_clamps() {
    let mut gauge = GrooveGauge::new(&load("#TOTAL 300\n#00111:01010101\n"));
    gauge.apply(&event(Judgment::Good));
    assert_eq!(gauge.value_percent(), 22.0 + 37.5);
    gauge.apply(&event(Judgment::PGreat));
    assert_eq!(gauge.value_percent(), 100.0);
    assert!(gauge.is_clear());
    gauge.apply(&event(Judgment::Poor));
    gauge.apply(&event(Judgment::Bad));
    gauge.apply(&event(Judgment::EmptyPoor));
    assert_eq!(gauge.value_percent(), 90.0);
    for _ in 0..20 {
        gauge.apply(&event(Judgment::Poor));
    }
    assert_eq!(gauge.value_percent(), 2.0);
    assert!(!gauge.is_clear());
}

#[test]
fn scoreboard_splits_fast_and_slow() {
    let mut board = ScoreBoard::default();
    for (judgment, offset_ns) in [
        (Judgment::Great, -5_000_000),
        (Judgment::Great, 0),
        (Judgment::Great, 5_000_000),
        (Judgment::Poor, 200_000_000),
    ] {
        board.apply(&JudgeEvent {
            note_index: 0,
            part: NotePart::Head,
            judgment,
            offset_ns,
        });
    }
    assert_eq!(board.early_count(Judgment::Great), 2);
    assert_eq!(board.late_count(Judgment::Great), 1);
    assert_eq!(board.early_count(Judgment::Poor), 0);
    assert_eq!(board.late_count(Judgment::Poor), 1);
}
