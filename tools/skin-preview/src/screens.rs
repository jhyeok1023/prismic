//! 곡 선택·결정·결과 화면. 세 화면이 같은 가짜 값을 본다.

use prismic_bms::SpeedChange;
use prismic_pskin::model::BarScroll;
use prismic_render::{
    BarInfo, BarKind, BarLabels, BpmGraph, GaugeHistory, LegacyScreenSource, NativeRenderer,
    NoteColumn, OffsetValue, SelectSource, SelectState, SpriteList,
};
use prismic_skin::NoteChartKind;
use prismic_skin_loader::NativeSkin;

use crate::sample::{self, BPM, NS_PER_MS, Xorshift};
use crate::{Args, AtlasFont, STEP_MS, Stage};

const SONG_LENGTH_MS: i64 = 120_000;
const GAUGE_INTERVAL_MS: i64 = 500;
const PANEL_MS: i64 = 1500;
/// 키를 누르고 있을 때 바가 움직이는 간격(`src/menu.rs`의 `SCROLL_DURATION_LOW_MS`, `SCROLL_DURATION_HIGH_MS`).
const FIRST_MOVE_MS: i64 = 300;
const NEXT_MOVE_MS: i64 = 50;

const SONGS: [&str; 9] = [
    "月光リフレクション",
    "Prism Runner",
    "프리즘 산책",
    "深海の時計塔",
    "Halogen Garden",
    "천둥의 계단",
    "Overclocked Sakura",
    "硝子のレイライン",
    "A Very Long Song Title That Does Not Fit In The Bar At All -Extended Mix-",
];
const FOLDERS: [&str; 5] = ["ALL SONGS", "LEVEL 11", "LEVEL 12", "CLEAR", "FULL COMBO"];

struct Values {
    is_top_level: bool,
    is_clear: bool,
    is_full_combo: bool,
    has_stagefile: bool,
    has_best: bool,
    selected: usize,
    scroll: f32,
    gauge_percent: Vec<f32>,
    distribution: Vec<NoteColumn>,
    speed_changes: [SpeedChange; 4],
}

impl Values {
    fn title(&self) -> &'static str {
        if self.is_top_level {
            FOLDERS[self.selected]
        } else {
            SONGS[self.selected]
        }
    }
}

impl SelectSource for Values {
    fn bar_count(&self) -> usize {
        if self.is_top_level {
            FOLDERS.len()
        } else {
            SONGS.len()
        }
    }

    fn bar(&self, index: usize) -> BarInfo<'_> {
        let mut lamp_distribution = [0; prismic_skin::BAR_LAMP_KIND_COUNT];
        if self.is_top_level {
            lamp_distribution[0] = 12;
            lamp_distribution[1] = 3 + index as u32;
            lamp_distribution[3] = 20;
            lamp_distribution[6] = 5;
            return BarInfo {
                kind: BarKind::Folder,
                title: FOLDERS[index],
                level: None,
                difficulty: 0,
                lamp: 1,
                labels: BarLabels::default(),
                lamp_distribution,
                rank_distribution: [1; prismic_skin::BAR_RANK_KIND_COUNT],
            };
        }
        BarInfo {
            kind: BarKind::Song,
            title: SONGS[index],
            level: Some(4 + index as i32),
            difficulty: index % 6,
            lamp: [0, 1, 3, 6][index % 4],
            labels: BarLabels {
                charge_note: index.is_multiple_of(2),
                mine: index % 5 == 1,
                random: index % 4 == 3,
            },
            lamp_distribution,
            rank_distribution: [0; prismic_skin::BAR_RANK_KIND_COUNT],
        }
    }

    fn selected_bar(&self) -> usize {
        self.selected
    }

    fn op(&self, id: i32) -> bool {
        match id {
            1 => self.is_top_level,
            2 | 5 | 160 | 173 | 177 => !self.is_top_level,
            90 => self.is_clear,
            91 => !self.is_clear,
            103 | 154 | 302 | 322 | 342 | 330 | 332 | 1331 => true,
            191 | 193 => self.has_stagefile,
            190 | 192 => !self.has_stagefile,
            _ => false,
        }
    }

    fn number(&self, id: i32) -> Option<i32> {
        Some(match id {
            12 => -4,
            71 | 75 | 76 | 77 | 78 | 170 | 173 if !self.has_best => return None,
            71 | 100 => 2204,
            72 => 2800,
            74 | 106 => 1400,
            75 | 105 => 611,
            76 => 24,
            77 => 13,
            78 => 9,
            90 => 312,
            91 => 78,
            92 => BPM as i32,
            96 => 12,
            102 | 115 => 78,
            103 | 116 => 71,
            107 if self.is_clear => 92,
            107 => 34,
            110..=114 => [910, 384, 82, 9, 15][(id - 110) as usize],
            150 | 170 => 2110,
            121 | 151 => 2489,
            152 | 172 => 94,
            153 => -285,
            154 => 285,
            173 => 702,
            175 => -91,
            176 => 31,
            178 => -7,
            300 => 40,
            310 => 3,
            311 => 25,
            313 => 300,
            350..=353 => [1040, 62, 270, 28][(id - 350) as usize],
            // beatoraja `ClearType` 번호: FAILED 1, NORMAL 5, FULL COMBO 8.
            370 if self.is_full_combo => 8,
            370 if self.is_clear => 5,
            370 => 1,
            371 => 5,
            374 => -3,
            375 => -40,
            376 => 14,
            377 => 82,
            410..=419 => 20 + (id - 410) * 7,
            423 => 201,
            424 => 164,
            1163 => 2,
            1164 => 0,
            _ => return None,
        })
    }

    fn button(&self, id: i32) -> Option<i32> {
        match id {
            42 => Some(2),
            72 => Some(0),
            77 => Some(7),
            _ => self.number(id),
        }
    }

    fn text(&self, id: i32) -> &str {
        match id {
            10 | 12 => self.title(),
            1000 if !self.is_top_level => FOLDERS[0],
            _ if self.is_top_level => "",
            1 => "PACEMAKER AAA",
            11 => "[ANOTHER]",
            13 => "FUTURE BASS",
            14 | 16 => "프리즘 feat. prismic",
            _ => "",
        }
    }

    fn rate(&self, id: i32) -> f32 {
        match id {
            1 => self.selected as f32 / self.bar_count() as f32,
            147 => 0.78,
            _ => 0.0,
        }
    }

    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        Some(GaugeHistory {
            samples_percent: &self.gauge_percent,
            sample_interval_ms: GAUGE_INTERVAL_MS,
            duration_ms: SONG_LENGTH_MS,
            border_percent: 80.0,
            max_percent: 100.0,
        })
    }

    fn note_distribution(&self, _: NoteChartKind) -> &[NoteColumn] {
        if self.is_top_level {
            &[]
        } else {
            &self.distribution
        }
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        (!self.is_top_level).then_some(BpmGraph {
            changes: &self.speed_changes,
            main_bpm: BPM,
            min_bpm: 78.0,
            max_bpm: 312.0,
            length_ns: SONG_LENGTH_MS * NS_PER_MS,
        })
    }

    fn bar_scroll(&self) -> f32 {
        self.scroll
    }

    fn bar_list_id(&self) -> u64 {
        u64::from(self.is_top_level)
    }
}

fn gauge_log(is_clear: bool) -> Vec<f32> {
    let samples = SONG_LENGTH_MS / GAUGE_INTERVAL_MS;
    let end_percent = if is_clear { 92.0 } else { 34.0 };
    (0..samples)
        .map(|index| {
            let rate = index as f32 / samples as f32;
            let wave = (rate * 40.0).sin() * 6.0 * (1.0 - rate);
            (22.0 + (end_percent - 22.0) * rate + wave).clamp(2.0, 100.0)
        })
        .collect()
}

/// `now_ms`까지 바가 움직인 횟수와 마지막 움직임의 남은 비율.
fn moves_at(now_ms: i64, first_ms: i64, count: i64) -> (i64, f32) {
    if count <= 0 || now_ms < first_ms {
        return (0, 0.0);
    }
    let since_ms = now_ms - first_ms;
    let (moves, started_ms, duration_ms) = if since_ms < FIRST_MOVE_MS || count == 1 {
        (1, 0, FIRST_MOVE_MS)
    } else {
        let moves = ((since_ms - FIRST_MOVE_MS) / NEXT_MOVE_MS + 2).min(count);
        let started_ms = FIRST_MOVE_MS + (moves - 2) * NEXT_MOVE_MS;
        (moves, started_ms, NEXT_MOVE_MS)
    };
    let left = 1.0 - (since_ms - started_ms) as f32 / duration_ms as f32;
    (moves, left.max(0.0))
}

pub fn run(args: &Args, native: NativeSkin, stage: &mut Stage<'_>) {
    let is_clear = args.get("fail").is_none();
    let notes = sample::notes(&mut Xorshift(0x1234_5678), SONG_LENGTH_MS);
    let mut values = Values {
        is_top_level: args.get("folders") == Some(1),
        is_clear,
        is_full_combo: args.get("fc").is_some(),
        has_stagefile: args.is_on("stagefile"),
        has_best: args.is_on("best"),
        selected: 0,
        scroll: 0.0,
        gauge_percent: gauge_log(is_clear),
        distribution: sample::distribution(&notes, SONG_LENGTH_MS),
        speed_changes: sample::speed_changes(SONG_LENGTH_MS),
    };
    let first_move_ms = args.get("move").unwrap_or(1000);
    let move_count = args.get("moves").unwrap_or(0);
    let custom_offsets = vec![OffsetValue::default(); native.skin.offsets.len()];
    let mut state = SelectState::new(0, native.skin.scene.input_start_ms);
    let mut renderer = NativeRenderer::new(native.skin, &stage.image_sizes);
    match args.get("spring") {
        Some(0) => renderer.set_bar_scroll(BarScroll::Classic),
        Some(_) => renderer.set_bar_scroll(BarScroll::default_spring()),
        None => {}
    }

    let mut step = 0_u32;
    let mut shots = args.shots_ms.iter().peekable();
    while let Some(&&shot_ms) = shots.peek() {
        let now = f64::from(step) * STEP_MS;
        step += 1;
        let now_ms = now as i64;
        let now_ns = (now * NS_PER_MS as f64) as i64;

        let (moves, scroll) = moves_at(now_ms, first_move_ms, move_count);
        let selected = moves as usize % values.bar_count();
        if selected != values.selected {
            state.on_selection_changed(now_ns);
        }
        values.selected = selected;
        values.scroll = scroll;
        let is_held = |key| {
            args.get(key)
                .is_some_and(|start_ms| (start_ms..start_ms + PANEL_MS).contains(&now_ms))
        };
        let panel = if is_held("setting") {
            3
        } else {
            usize::from(is_held("start"))
        };
        state.set_panel(panel, now_ns);
        if args.get("end").is_some_and(|end_ms| now_ms >= end_ms) {
            state.start_fadeout(now_ns);
        }
        state.update(now_ns);

        let source = LegacyScreenSource {
            state: &state,
            values: &values,
            custom_offsets: &custom_offsets,
            now_ns,
        };
        let draw = |font: &mut AtlasFont<'_>, out: &mut SpriteList, scale: f32| {
            renderer.draw(now_ns, &source, None, font, out, scale);
        };
        if now < shot_ms as f64 {
            stage.skip(draw);
        } else {
            stage.shoot(shot_ms, draw);
            shots.next();
        }
    }
}
