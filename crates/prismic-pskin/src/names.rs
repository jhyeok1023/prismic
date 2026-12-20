//! 스킨이 읽는 값·타이머의 이름표(docs/skin-format.md 9절). 번호(`PropId`, `TimerId`)는 이 표의 순서이고
//! 앱이 값을 줄 때 쓴다. 컴파일된 스킨에 번호가 들어가므로 표를 바꾸면 캐시 형식 버전을 올린다.

/// 값의 형. 열거형 값은 `u8` 번호로 다룬다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Bool,
    Int,
    Float,
    Enum(EnumKind),
    Str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnumKind {
    Judgment,
    Difficulty,
    JudgeRank,
    DjLevel,
    BarLamp,
    BarKind,
    ClearType,
    LaneOption,
}

impl EnumKind {
    /// 열거형 값 이름. 번호는 이 목록의 인덱스다.
    pub fn variants(self) -> &'static [&'static str] {
        match self {
            Self::Judgment => &["pgreat", "great", "good", "bad", "poor", "empty-poor"],
            Self::Difficulty => &["none", "beginner", "normal", "hyper", "another", "insane"],
            Self::JudgeRank => &["very-hard", "hard", "normal", "easy", "very-easy"],
            Self::DjLevel => &["aaa", "aa", "a", "b", "c", "d", "e", "f"],
            Self::BarLamp => &["no-play", "failed", "clear", "full-combo"],
            Self::BarKind => &["folder", "song"],
            // beatoraja `ClearType` 순서.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ClearType.java
            Self::ClearType => &[
                "no-play",
                "failed",
                "assist-easy",
                "light-assist-easy",
                "easy",
                "normal",
                "hard",
                "ex-hard",
                "full-combo",
                "perfect",
                "max",
            ],
            Self::LaneOption => &["off", "random", "r-random", "s-random", "mirror"],
        }
    }

    pub fn variant(self, name: &str) -> Option<u8> {
        self.variants()
            .iter()
            .position(|variant| *variant == name)
            .and_then(|index| u8::try_from(index).ok())
    }
}

/// 스킨이 읽는 값 하나의 번호(`PROPS` 인덱스).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PropId(pub u16);

/// 타이머 번호. `TIMERS` 인덱스이고, 그 뒤는 스킨의 사용자 타이머(`my.*`)다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u16);

pub struct PropDef {
    pub name: &'static str,
    pub ty: Ty,
}

macro_rules! props {
    ($($konst:ident = $name:literal : $ty:expr,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u16)]
        enum PropIndex { $($konst,)* }

        /// 값 이름의 번호 상수. 앱이 값을 줄 때 `match`에 쓴다.
        pub mod prop {
            use super::{PropId, PropIndex};
            $(pub const $konst: PropId = PropId(PropIndex::$konst as u16);)*
        }

        pub const PROPS: &[PropDef] = &[$(PropDef { name: $name, ty: $ty },)*];
    };
}

use EnumKind as E;
use Ty::{Bool, Float, Int};

props! {
    JUDGE_LAST = "judge.last": Ty::Enum(E::Judgment),
    JUDGE_LAST_FAST = "judge.last-fast": Bool,
    JUDGE_LAST_SLOW = "judge.last-slow": Bool,
    JUDGE_HAS_GOOD = "judge.has-good": Bool,
    JUDGE_HAS_BAD = "judge.has-bad": Bool,
    JUDGE_HAS_POOR = "judge.has-poor": Bool,
    GAUGE_FULL = "gauge.full": Bool,
    LANECOVER_CHANGING = "lanecover.changing": Bool,
    LANECOVER_ON = "lanecover.on": Bool,
    LIFT_ON = "lift.on": Bool,
    BGA_ON = "bga.on": Bool,
    BGA_EXTEND = "bga.extend": Bool,
    CHART_HAS_LN = "chart.has-ln": Bool,
    CHART_HAS_BPM_CHANGE = "chart.has-bpm-change": Bool,
    CHART_HAS_STAGEFILE = "chart.has-stagefile": Bool,
    CHART_HAS_BANNER = "chart.has-banner": Bool,
    CHART_HAS_BACKBMP = "chart.has-backbmp": Bool,
    CHART_SEVEN_KEY = "chart.seven-key": Bool,
    CHART_DIFFICULTY = "chart.difficulty": Ty::Enum(E::Difficulty),
    CHART_JUDGE_RANK = "chart.judge-rank": Ty::Enum(E::JudgeRank),
    REPLAY_HAS = "replay.has": Bool,
    BAR_KIND = "bar.kind": Ty::Enum(E::BarKind),
    BAR_PLAYABLE = "bar.playable": Bool,
    BAR_LAMP = "bar.lamp": Ty::Enum(E::BarLamp),
    RESULT_CLEAR = "result.clear": Bool,
    RESULT_FAIL = "result.fail": Bool,
    RESULT_UPDATED_SCORE = "result.updated.score": Bool,
    RESULT_UPDATED_MAX_COMBO = "result.updated.max-combo": Bool,
    RESULT_UPDATED_MISS = "result.updated.miss": Bool,
    RESULT_UPDATED_RANK = "result.updated.rank": Bool,
    RESULT_UPDATED_TARGET = "result.updated.target": Bool,
    RESULT_DRAW_SCORE = "result.draw.score": Bool,
    RESULT_DRAW_MAX_COMBO = "result.draw.max-combo": Bool,
    RESULT_DRAW_MISS = "result.draw.miss": Bool,
    RESULT_DRAW_RANK = "result.draw.rank": Bool,
    RESULT_DRAW_TARGET = "result.draw.target": Bool,
    SCORE_RANK = "score.rank": Ty::Enum(E::DjLevel),
    RESULT_RANK = "result.rank": Ty::Enum(E::DjLevel),
    BEST_RANK = "best.rank": Ty::Enum(E::DjLevel),

    SCORE_EX = "score.ex": Int,
    SCORE_MAX_EX = "score.max-ex": Int,
    SCORE_RATE = "score.rate": Float,
    SCORE_TOTAL_RATE = "score.total-rate": Float,
    SCORE_COMBO = "score.combo": Int,
    SCORE_MAX_COMBO = "score.max-combo": Int,
    SCORE_COUNT_PGREAT = "score.count.pgreat": Int,
    SCORE_COUNT_GREAT = "score.count.great": Int,
    SCORE_COUNT_GOOD = "score.count.good": Int,
    SCORE_COUNT_BAD = "score.count.bad": Int,
    SCORE_COUNT_POOR = "score.count.poor": Int,
    SCORE_COUNT_EMPTY_POOR = "score.count.empty-poor": Int,
    SCORE_FAST_PGREAT = "score.fast.pgreat": Int,
    SCORE_FAST_GREAT = "score.fast.great": Int,
    SCORE_FAST_GOOD = "score.fast.good": Int,
    SCORE_FAST_BAD = "score.fast.bad": Int,
    SCORE_FAST_POOR = "score.fast.poor": Int,
    SCORE_FAST_EMPTY_POOR = "score.fast.empty-poor": Int,
    SCORE_SLOW_PGREAT = "score.slow.pgreat": Int,
    SCORE_SLOW_GREAT = "score.slow.great": Int,
    SCORE_SLOW_GOOD = "score.slow.good": Int,
    SCORE_SLOW_BAD = "score.slow.bad": Int,
    SCORE_SLOW_POOR = "score.slow.poor": Int,
    SCORE_SLOW_EMPTY_POOR = "score.slow.empty-poor": Int,
    SCORE_FAST_TOTAL = "score.fast-total": Int,
    SCORE_SLOW_TOTAL = "score.slow-total": Int,
    SCORE_COMBO_BREAK = "score.combo-break": Int,
    SCORE_MISS = "score.miss": Int,
    SCORE_TO_NEXT_RANK = "score.to-next-rank": Int,
    BEST_EX = "best.ex": Int,
    BEST_RATE = "best.rate": Float,
    BEST_MAX_COMBO = "best.max-combo": Int,
    BEST_MISS = "best.miss": Int,
    BEST_DIFF_EX = "best.diff-ex": Int,
    BEST_DIFF_MAX_COMBO = "best.diff-max-combo": Int,
    BEST_DIFF_MISS = "best.diff-miss": Int,
    TARGET_EX = "target.ex": Int,
    TARGET_RATE = "target.rate": Float,
    TARGET_DIFF_EX = "target.diff-ex": Int,
    TARGET_MAX_COMBO = "target.max-combo": Int,
    TARGET_MISS = "target.miss": Int,
    GAUGE_VALUE = "gauge.value": Float,
    CHART_NOTES = "chart.notes": Int,
    CHART_NOTES_NORMAL = "chart.notes.normal": Int,
    CHART_NOTES_LN = "chart.notes.ln": Int,
    CHART_NOTES_SCRATCH = "chart.notes.scratch": Int,
    CHART_NOTES_SCRATCH_LN = "chart.notes.scratch-ln": Int,
    CHART_LEVEL = "chart.level": Int,
    CHART_BPM_NOW = "chart.bpm.now": Float,
    CHART_BPM_MIN = "chart.bpm.min": Float,
    CHART_BPM_MAX = "chart.bpm.max": Float,
    CHART_BPM_MAIN = "chart.bpm.main": Float,
    CHART_DENSITY = "chart.density": Float,
    CHART_TOTAL = "chart.total": Float,
    CHART_LENGTH_SEC = "chart.length-sec": Int,
    PLAY_TIME_SEC = "play.time-sec": Int,
    PLAY_LEFT_SEC = "play.left-sec": Int,
    HISPEED = "hispeed": Float,
    GREEN = "green": Int,
    DURATION_MS = "duration-ms": Int,
    LANECOVER_WHITE = "lanecover.white": Int,
    LIFT_WHITE = "lift.white": Int,
    GREEN_ON_NOW = "green.on.now": Int,
    GREEN_ON_MAIN = "green.on.main": Int,
    GREEN_ON_MIN = "green.on.min": Int,
    GREEN_ON_MAX = "green.on.max": Int,
    GREEN_OFF_NOW = "green.off.now": Int,
    GREEN_OFF_MAIN = "green.off.main": Int,
    GREEN_OFF_MIN = "green.off.min": Int,
    GREEN_OFF_MAX = "green.off.max": Int,
    DURATION_MS_ON_NOW = "duration-ms.on.now": Int,
    DURATION_MS_ON_MAIN = "duration-ms.on.main": Int,
    DURATION_MS_ON_MIN = "duration-ms.on.min": Int,
    DURATION_MS_ON_MAX = "duration-ms.on.max": Int,
    DURATION_MS_OFF_NOW = "duration-ms.off.now": Int,
    DURATION_MS_OFF_MAIN = "duration-ms.off.main": Int,
    DURATION_MS_OFF_MIN = "duration-ms.off.min": Int,
    DURATION_MS_OFF_MAX = "duration-ms.off.max": Int,
    JUDGE_TIMING_MS = "judge-timing-ms": Int,
    TIMING_AVG_ABS_MS = "timing.avg-abs-ms": Float,
    TIMING_AVG_MS = "timing.avg-ms": Float,
    TIMING_STDDEV_MS = "timing.stddev-ms": Float,
    RECORD_PLAY_COUNT = "record.play-count": Int,
    RECORD_CLEAR_COUNT = "record.clear-count": Int,
    PLAYER_PLAY_COUNT = "player.play-count": Int,
    PLAYER_CLEAR_COUNT = "player.clear-count": Int,
    PLAYER_FAIL_COUNT = "player.fail-count": Int,
    FOLDER_SONG_COUNT = "folder.song-count": Int,
    CLOCK_YEAR = "clock.year": Int,
    CLOCK_MONTH = "clock.month": Int,
    CLOCK_DAY = "clock.day": Int,
    CLOCK_HOUR = "clock.hour": Int,
    CLOCK_MINUTE = "clock.minute": Int,
    CLOCK_SECOND = "clock.second": Int,
    RESULT_CLEAR_TYPE = "result.clear-type": Ty::Enum(E::ClearType),
    TARGET_CLEAR_TYPE = "target.clear-type": Ty::Enum(E::ClearType),
    SETTING_LANE_OPTION = "setting.lane-option": Ty::Enum(E::LaneOption),
    SETTING_TARGET = "setting.target": Int,
    SETTING_HS_FIX = "setting.hs-fix": Int,
    SETTING_BGA = "setting.bga": Int,
    SETTING_DP_OPTION = "setting.dp-option": Int,

    RATE_LANECOVER = "rate.lanecover": Float,
    RATE_PROGRESS = "rate.progress": Float,
    RATE_SELECT_POSITION = "rate.select-position": Float,
    RATE_SCORE = "rate.score": Float,
    RATE_SCORE_FINAL = "rate.score-final": Float,
    RATE_BEST_NOW = "rate.best-now": Float,
    RATE_BEST = "rate.best": Float,
    RATE_TARGET_NOW = "rate.target-now": Float,
    RATE_TARGET = "rate.target": Float,
    RATE_PGREAT = "rate.pgreat": Float,
    RATE_GREAT = "rate.great": Float,
    RATE_GOOD = "rate.good": Float,
    RATE_BAD = "rate.bad": Float,
    RATE_POOR = "rate.poor": Float,
    RATE_MAX_COMBO = "rate.max-combo": Float,

    CHART_TITLE = "chart.title": Ty::Str,
    CHART_SUBTITLE = "chart.subtitle": Ty::Str,
    CHART_FULL_TITLE = "chart.full-title": Ty::Str,
    CHART_GENRE = "chart.genre": Ty::Str,
    CHART_ARTIST = "chart.artist": Ty::Str,
    CHART_SUBARTIST = "chart.subartist": Ty::Str,
    CHART_FULL_ARTIST = "chart.full-artist": Ty::Str,
    TARGET_NAME = "target.name": Ty::Str,
    FOLDER_PATH = "folder.path": Ty::Str,
}

pub fn prop_by_name(name: &str) -> Option<(PropId, Ty)> {
    PROPS
        .iter()
        .position(|def| def.name == name)
        .and_then(|index| u16::try_from(index).ok())
        .map(|index| (PropId(index), PROPS[usize::from(index)].ty))
}

pub fn prop_def(id: PropId) -> Option<&'static PropDef> {
    PROPS.get(usize::from(id.0))
}

/// 레인 이름. 번호는 beatoraja 1P 순서(스크래치 0, 건반 1~7)다.
pub const LANES: [&str; 8] = ["scratch", "1", "2", "3", "4", "5", "6", "7"];

pub fn lane_index(name: &str) -> Option<usize> {
    LANES.iter().position(|lane| *lane == name)
}

macro_rules! timers {
    ($($konst:ident = $name:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u16)]
        enum TimerIndex { $($konst,)* }

        /// 타이머 이름의 번호 상수. 레인별 타이머는 `timer::BOMB_SCRATCH` + 레인 번호다.
        pub mod timer {
            use super::{TimerId, TimerIndex};
            $(pub const $konst: TimerId = TimerId(TimerIndex::$konst as u16);)*
        }

        pub const TIMERS: &[&str] = &[$($name,)*];
    };
}

timers! {
    SCENE = "scene",
    INPUT_START = "input-start",
    FADE_OUT = "fade-out",
    FAILED = "failed",
    SONGBAR_CHANGE = "songbar-change",
    PANEL_ON_1 = "panel.on.1",
    PANEL_ON_2 = "panel.on.2",
    PANEL_ON_3 = "panel.on.3",
    PANEL_OFF_1 = "panel.off.1",
    PANEL_OFF_2 = "panel.off.2",
    PANEL_OFF_3 = "panel.off.3",
    READY = "ready",
    PLAY = "play",
    JUDGE = "judge",
    FULL_COMBO = "full-combo",
    RHYTHM = "rhythm",
    END_OF_NOTE = "end-of-note",
    COMBO = "combo",
    BOMB_SCRATCH = "bomb.scratch",
    BOMB_1 = "bomb.1",
    BOMB_2 = "bomb.2",
    BOMB_3 = "bomb.3",
    BOMB_4 = "bomb.4",
    BOMB_5 = "bomb.5",
    BOMB_6 = "bomb.6",
    BOMB_7 = "bomb.7",
    HOLD_SCRATCH = "hold.scratch",
    HOLD_1 = "hold.1",
    HOLD_2 = "hold.2",
    HOLD_3 = "hold.3",
    HOLD_4 = "hold.4",
    HOLD_5 = "hold.5",
    HOLD_6 = "hold.6",
    HOLD_7 = "hold.7",
    KEY_ON_SCRATCH = "key.on.scratch",
    KEY_ON_1 = "key.on.1",
    KEY_ON_2 = "key.on.2",
    KEY_ON_3 = "key.on.3",
    KEY_ON_4 = "key.on.4",
    KEY_ON_5 = "key.on.5",
    KEY_ON_6 = "key.on.6",
    KEY_ON_7 = "key.on.7",
    KEY_OFF_SCRATCH = "key.off.scratch",
    KEY_OFF_1 = "key.off.1",
    KEY_OFF_2 = "key.off.2",
    KEY_OFF_3 = "key.off.3",
    KEY_OFF_4 = "key.off.4",
    KEY_OFF_5 = "key.off.5",
    KEY_OFF_6 = "key.off.6",
    KEY_OFF_7 = "key.off.7",
}

/// 게임 타이머 수. 사용자 타이머 번호는 여기서 시작한다.
pub const GAME_TIMER_COUNT: u16 = TIMERS.len() as u16;

/// 사용자 타이머 이름의 접두사.
pub const CUSTOM_TIMER_PREFIX: &str = "my.";

pub fn game_timer_by_name(name: &str) -> Option<TimerId> {
    TIMERS
        .iter()
        .position(|timer| *timer == name)
        .and_then(|index| u16::try_from(index).ok())
        .map(TimerId)
}

/// 내장 오프셋 이름(docs/skin-format.md 4.3절). 번호는 이 목록의 인덱스다.
pub const SYSTEM_OFFSETS: [&str; 6] = [
    "sys.scratch-angle",
    "sys.lift",
    "sys.lanecover",
    "sys.hidden-cover",
    "sys.notes",
    "sys.judge",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        for (index, def) in PROPS.iter().enumerate() {
            assert!(
                PROPS[index + 1..]
                    .iter()
                    .all(|other| other.name != def.name),
                "{}",
                def.name
            );
        }
        for (index, name) in TIMERS.iter().enumerate() {
            assert!(!TIMERS[index + 1..].contains(name), "{name}");
        }
    }

    #[test]
    fn lane_timers_follow_lane_order() {
        for (lane, name) in LANES.iter().enumerate() {
            let id = game_timer_by_name(&format!("bomb.{name}")).unwrap();
            assert_eq!(id.0, timer::BOMB_SCRATCH.0 + lane as u16);
            let id = game_timer_by_name(&format!("key.off.{name}")).unwrap();
            assert_eq!(id.0, timer::KEY_OFF_SCRATCH.0 + lane as u16);
        }
    }

    #[test]
    fn prop_constants_match_table() {
        assert_eq!(prop_by_name("score.ex"), Some((prop::SCORE_EX, Ty::Int)));
        assert_eq!(prop_def(prop::FOLDER_PATH).unwrap().name, "folder.path");
    }
}
