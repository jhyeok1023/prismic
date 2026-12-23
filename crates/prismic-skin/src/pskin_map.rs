//! `.pskin` 값·타이머 이름과 옛 경로(LR2·beatoraja 번호)의 대응표(docs/skin-format.md 9절).
//! 새 렌더러가 옛 앱의 값을 읽는 과도기 어댑터이고, LR2 가져오기가 같은 표를 거꾸로 읽는다.
//! 번호는 beatoraja `SkinProperty`다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java

use prismic_pskin::expr::Slot;
use prismic_pskin::names::{PROPS, PropId, TIMERS, TimerId, Ty};

/// 옛 경로가 값을 주는 방식(beatoraja 번호). 앱이 구현한다.
pub trait LegacyValues {
    /// 숫자 번호의 값. 이 화면이 모르는 번호는 `None`.
    fn number(&self, id: i32) -> Option<i32>;
    /// 막대 그래프 비율(0~1). 모르는 번호는 0이다.
    fn rate(&self, id: i32) -> f32;
    fn text(&self, id: i32) -> &str;
    /// 양수 op. 로드 때 정해지는 op와 플레이 중에 바뀌는 op 모두 묻는다. 모르는 op는 거짓이다.
    fn op(&self, id: i32) -> bool;
    /// `#SRC_BUTTON` 그림 칸 번호. 숫자와 번호가 겹쳐서(77은 곡 플레이 횟수이자 타깃 칸) 따로 묻는다.
    fn button(&self, id: i32) -> Option<i32> {
        self.number(id)
    }
}

/// 값 하나를 옛 경로에서 얻는 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 옛 경로에 대응이 없다. 값은 `Slot::None`이다.
    Unmapped,
    /// 옛 경로에서 항상 이 값이다.
    ConstBool(bool),
    Op(i32),
    /// 열거형 값 `i`는 `ops[i]`가 처음 참인 칸이다. 모두 거짓이면 `Slot::None`이다.
    EnumOps(&'static [i32]),
    /// 형이 `Float`이면 정수를 실수로 바꾼다.
    Number(i32),
    Button(i32),
    /// 번호의 값이 열거형 번호 그대로다.
    EnumNumber(i32),
    /// 열거형 값 `i`는 버튼 값이 `values[i]`인 칸이다.
    EnumButton {
        id: i32,
        values: &'static [i32],
    },
    /// LR2가 정수부와 소수부를 두 번호로 나눈 실수. 값은 `whole + frac / frac_scale`이다.
    /// 소수부가 음수면 값도 음수 쪽으로 간다.
    Split {
        whole: i32,
        frac: i32,
        frac_scale: i32,
    },
    /// 분·초 두 번호를 초로 합친다.
    Seconds {
        minutes: i32,
        seconds: i32,
    },
    Rate(i32),
    Text(i32),
}

/// 값 이름 하나의 대응. `primary`가 `Slot::None`이면 `fallback`을 본다.
/// 같은 값을 화면마다 다른 번호로 주는 경우를 잇는 용도라서, 항상 값을 주는 `Op`·`Rate`·`ConstBool`
/// 뒤의 `fallback`은 거꾸로 읽을 때만 쓰인다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub primary: Source,
    pub fallback: Source,
}

/// 표의 한 줄. `name`은 `names::PROPS`의 같은 자리 이름과 같아야 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub name: &'static str,
    pub entry: Entry,
}

use Source::{
    ConstBool, EnumButton, EnumNumber, EnumOps, Number, Op, Rate, Seconds, Split, Text, Unmapped,
};

const fn row(name: &'static str, primary: Source) -> Row {
    Row {
        name,
        entry: Entry {
            primary,
            fallback: Unmapped,
        },
    }
}

const fn row_or(name: &'static str, primary: Source, fallback: Source) -> Row {
    Row {
        name,
        entry: Entry { primary, fallback },
    }
}

const fn button(id: i32) -> Source {
    Source::Button(id)
}

const fn percent(whole: i32, frac: i32) -> Source {
    Split {
        whole,
        frac,
        frac_scale: 100,
    }
}

const JUDGE_OPS: &[i32] = &[241, 242, 243, 244, 245, 246];
const DIFFICULTY_OPS: &[i32] = &[150, 151, 152, 153, 154, 155];
const JUDGE_RANK_OPS: &[i32] = &[180, 181, 182, 183, 184];
const BAR_KIND_OPS: &[i32] = &[1, 2];
/// LR2 곡 바 램프 op: 100 = NO PLAY, 101 = FAILED, 103 = NORMAL 클리어, 105 = FULL COMBO(`src/select_skin.rs`의 `bar_lamp`).
const BAR_LAMP_OPS: &[i32] = &[100, 101, 103, 105];
const NOW_RANK_OPS: &[i32] = &[200, 201, 202, 203, 204, 205, 206, 207];
const RESULT_RANK_OPS: &[i32] = &[300, 301, 302, 303, 304, 305, 306, 307];
const BEST_RANK_OPS: &[i32] = &[320, 321, 322, 323, 324, 325, 326, 327];
const RESULT_NOW_RANK_OPS: &[i32] = &[340, 341, 342, 343, 344, 345, 346, 347];
/// 버튼 42 값은 beatoraja `Random` 열거 순서(OFF, MIRROR, RANDOM, R-RANDOM, S-RANDOM)이고
/// `.pskin` 열거형은 off, random, r-random, s-random, mirror 순서다.
const LANE_OPTION_BUTTON_VALUES: &[i32] = &[0, 2, 3, 4, 1];

/// 1312~1327: `1312 + 4 × BPM(지금, main, 최소, 최대) + 종류`. 종류 0 = ms, 1 = 녹색 숫자(둘 다 SUD+ 반영),
/// 2 = ms, 3 = 녹색 숫자(둘 다 SUD+ 제외)(`src/play_values.rs`의 `duration_by_bpm`).
const DURATION_BASE: i32 = 1312;

const fn duration(bpm_index: i32, kind: i32) -> Source {
    Number(DURATION_BASE + 4 * bpm_index + kind)
}

const PROP_COUNT: usize = PROPS.len();

/// `names::PROPS`와 같은 순서다. 순서가 어긋나면 테스트가 잡는다.
static TABLE: [Row; PROP_COUNT] = [
    row("judge.last", EnumOps(JUDGE_OPS)),
    row("judge.last-fast", Op(1242)),
    row("judge.last-slow", Op(1243)),
    row("judge.has-good", Op(2243)),
    row("judge.has-bad", Op(2244)),
    row("judge.has-poor", Op(2245)),
    row("gauge.full", Op(240)),
    row("lanecover.changing", Op(270)),
    row("lanecover.on", Op(271)),
    row("lift.on", Op(272)),
    row("bga.on", Op(30)),
    row("bga.extend", Op(31)),
    row("chart.has-ln", Op(173)),
    row("chart.has-bpm-change", Op(177)),
    row("chart.has-stagefile", Op(191)),
    row("chart.has-banner", Op(193)),
    row("chart.has-backbmp", Op(195)),
    row("chart.seven-key", Op(160)),
    row("chart.difficulty", EnumOps(DIFFICULTY_OPS)),
    row("chart.judge-rank", EnumOps(JUDGE_RANK_OPS)),
    // 옛 경로는 "리플레이 없음" op(196, 1196, 1199, 1202)을 항상 참으로 준다.
    row("replay.has", ConstBool(false)),
    row("bar.kind", EnumOps(BAR_KIND_OPS)),
    row("bar.playable", Op(5)),
    row("bar.lamp", EnumOps(BAR_LAMP_OPS)),
    row("result.clear", Op(90)),
    row("result.fail", Op(91)),
    row("result.updated.score", Op(330)),
    row("result.updated.max-combo", Op(331)),
    row("result.updated.miss", Op(332)),
    row("result.updated.rank", Op(335)),
    row("result.updated.target", Op(336)),
    row("result.draw.score", Op(1330)),
    row("result.draw.max-combo", Op(1331)),
    row("result.draw.miss", Op(1332)),
    row("result.draw.rank", Op(1335)),
    row("result.draw.target", Op(1336)),
    row_or(
        "score.rank",
        EnumOps(NOW_RANK_OPS),
        EnumOps(RESULT_NOW_RANK_OPS),
    ),
    row("result.rank", EnumOps(RESULT_RANK_OPS)),
    row("best.rank", EnumOps(BEST_RANK_OPS)),
    row_or("score.ex", Number(100), Number(71)),
    row("score.max-ex", Number(72)),
    row("score.rate", percent(102, 103)),
    row("score.total-rate", percent(115, 116)),
    row("score.combo", Number(104)),
    row_or("score.max-combo", Number(105), Number(75)),
    row("score.count.pgreat", Number(110)),
    row("score.count.great", Number(111)),
    row("score.count.good", Number(112)),
    row("score.count.bad", Number(113)),
    row("score.count.poor", Number(114)),
    row("score.count.empty-poor", Number(420)),
    row("score.fast.pgreat", Number(410)),
    row("score.fast.great", Number(412)),
    row("score.fast.good", Number(414)),
    row("score.fast.bad", Number(416)),
    row("score.fast.poor", Number(418)),
    row("score.fast.empty-poor", Number(421)),
    row("score.slow.pgreat", Number(411)),
    row("score.slow.great", Number(413)),
    row("score.slow.good", Number(415)),
    row("score.slow.bad", Number(417)),
    row("score.slow.poor", Number(419)),
    row("score.slow.empty-poor", Number(422)),
    row("score.fast-total", Number(423)),
    row("score.slow-total", Number(424)),
    row("score.combo-break", Number(425)),
    row("score.miss", Number(76)),
    row("score.to-next-rank", Number(154)),
    row_or("best.ex", Number(150), Number(170)),
    row("best.rate", percent(183, 184)),
    // 명세 9.3절은 173·176을 target.max-combo·target.miss에도 적지만, 앱은 이 번호에 이전 최고 기록을 준다.
    row("best.max-combo", Number(173)),
    row("best.miss", Number(176)),
    row_or("best.diff-ex", Number(152), Number(172)),
    row("best.diff-max-combo", Number(175)),
    row("best.diff-miss", Number(178)),
    row_or("target.ex", Number(121), Number(151)),
    row_or("target.rate", percent(122, 123), percent(157, 158)),
    row("target.diff-ex", Number(153)),
    row("target.max-combo", Unmapped),
    row("target.miss", Unmapped),
    row(
        "gauge.value",
        Split {
            whole: 107,
            frac: 407,
            frac_scale: 10,
        },
    ),
    row_or("chart.notes", Number(106), Number(74)),
    row("chart.notes.normal", Number(350)),
    row("chart.notes.ln", Number(351)),
    row("chart.notes.scratch", Number(352)),
    row("chart.notes.scratch-ln", Number(353)),
    row("chart.level", Number(96)),
    row("chart.bpm.now", Number(160)),
    row("chart.bpm.min", Number(91)),
    row("chart.bpm.max", Number(90)),
    row("chart.bpm.main", Number(92)),
    row("chart.density", percent(364, 365)),
    row("chart.total", Number(368)),
    row(
        "chart.length-sec",
        Seconds {
            minutes: 1163,
            seconds: 1164,
        },
    ),
    row(
        "play.time-sec",
        Seconds {
            minutes: 161,
            seconds: 162,
        },
    ),
    row(
        "play.left-sec",
        Seconds {
            minutes: 163,
            seconds: 164,
        },
    ),
    row("hispeed", percent(310, 311)),
    row("green", Number(313)),
    row("duration-ms", Number(312)),
    row("lanecover.white", Number(14)),
    row("lift.white", Number(314)),
    row("green.on.now", duration(0, 1)),
    row("green.on.main", duration(1, 1)),
    row("green.on.min", duration(2, 1)),
    row("green.on.max", duration(3, 1)),
    row("green.off.now", duration(0, 3)),
    row("green.off.main", duration(1, 3)),
    row("green.off.min", duration(2, 3)),
    row("green.off.max", duration(3, 3)),
    row("duration-ms.on.now", duration(0, 0)),
    row("duration-ms.on.main", duration(1, 0)),
    row("duration-ms.on.min", duration(2, 0)),
    row("duration-ms.on.max", duration(3, 0)),
    row("duration-ms.off.now", duration(0, 2)),
    row("duration-ms.off.main", duration(1, 2)),
    row("duration-ms.off.min", duration(2, 2)),
    row("duration-ms.off.max", duration(3, 2)),
    row("judge-timing-ms", Number(12)),
    row("timing.avg-abs-ms", percent(372, 373)),
    row("timing.avg-ms", percent(374, 375)),
    row("timing.stddev-ms", percent(376, 377)),
    row("record.play-count", Number(77)),
    row("record.clear-count", Number(78)),
    row("player.play-count", Number(30)),
    row("player.clear-count", Number(31)),
    row("player.fail-count", Number(32)),
    row("folder.song-count", Number(300)),
    row("clock.year", Number(21)),
    row("clock.month", Number(22)),
    row("clock.day", Number(23)),
    row("clock.hour", Number(24)),
    row("clock.minute", Number(25)),
    row("clock.second", Number(26)),
    row("result.clear-type", EnumNumber(370)),
    row("target.clear-type", EnumNumber(371)),
    row(
        "setting.lane-option",
        EnumButton {
            id: 42,
            values: LANE_OPTION_BUTTON_VALUES,
        },
    ),
    row("setting.target", button(77)),
    row("setting.hs-fix", button(55)),
    row("setting.bga", button(72)),
    row("setting.dp-option", button(54)),
    row("rate.lanecover", Rate(4)),
    row("rate.progress", Rate(6)),
    row("rate.select-position", Rate(1)),
    // 플레이 화면은 두 번호에 같은 값을 주고, 곡 선택은 147에만 준다. `Rate`는 늘 값을 주므로 147이 앞이어야 한다.
    row_or("rate.score", Rate(147), Rate(110)),
    row("rate.score-final", Rate(111)),
    row("rate.best-now", Rate(112)),
    row("rate.best", Rate(113)),
    row("rate.target-now", Rate(114)),
    row("rate.target", Rate(115)),
    row("rate.pgreat", Rate(140)),
    row("rate.great", Rate(141)),
    row("rate.good", Rate(142)),
    row("rate.bad", Rate(143)),
    row("rate.poor", Rate(144)),
    row("rate.max-combo", Rate(145)),
    row("chart.title", Text(10)),
    row("chart.subtitle", Text(11)),
    row("chart.full-title", Text(12)),
    row("chart.genre", Text(13)),
    row("chart.artist", Text(14)),
    row("chart.subartist", Text(15)),
    row("chart.full-artist", Text(16)),
    row("target.name", Text(1)),
    row("folder.path", Text(1000)),
];

/// 값 이름 `id`의 대응. 모르는 번호면 `None`이다.
pub fn entry(id: PropId) -> Option<&'static Entry> {
    TABLE.get(usize::from(id.0)).map(|row| &row.entry)
}

/// 표 전체. 순서는 `names::PROPS`와 같다(거꾸로 찾을 때 쓴다).
pub fn rows() -> &'static [Row] {
    &TABLE
}

/// `id`의 지금 값. 형은 `names::PROPS[id].ty`와 같고, 옛 경로에 없거나 이 화면이 모르면 `Slot::None`이다.
/// 문자열 값은 `text`로 읽으므로 여기서는 `Slot::None`이다.
pub fn value(id: PropId, legacy: &dyn LegacyValues) -> Slot {
    let (Some(entry), Some(def)) = (entry(id), PROPS.get(usize::from(id.0))) else {
        return Slot::None;
    };
    match read(entry.primary, def.ty, legacy) {
        Slot::None => read(entry.fallback, def.ty, legacy),
        slot => slot,
    }
}

/// 문자열 값 `id`. 문자열이 아닌 값이나 옛 경로에 없는 값은 빈 문자열이다.
pub fn text(id: PropId, legacy: &dyn LegacyValues) -> &str {
    let Some(entry) = entry(id) else {
        return "";
    };
    match entry.primary {
        Text(number) => legacy.text(number),
        _ => "",
    }
}

fn read(source: Source, ty: Ty, legacy: &dyn LegacyValues) -> Slot {
    match source {
        Unmapped | Text(_) => Slot::None,
        ConstBool(value) => Slot::Bool(value),
        Op(id) => Slot::Bool(legacy.op(id)),
        EnumOps(ops) => ops
            .iter()
            .position(|&id| legacy.op(id))
            .and_then(|index| u8::try_from(index).ok())
            .map_or(Slot::None, Slot::Enum),
        Number(id) => legacy
            .number(id)
            .map_or(Slot::None, |value| from_int(value, ty)),
        Source::Button(id) => legacy
            .button(id)
            .map_or(Slot::None, |value| from_int(value, ty)),
        EnumNumber(id) => match (legacy.number(id), ty) {
            (Some(value), Ty::Enum(kind)) => usize::try_from(value)
                .ok()
                .filter(|&index| index < kind.variants().len())
                .and_then(|index| u8::try_from(index).ok())
                .map_or(Slot::None, Slot::Enum),
            _ => Slot::None,
        },
        EnumButton { id, values } => legacy
            .button(id)
            .and_then(|button| values.iter().position(|&value| value == button))
            .and_then(|index| u8::try_from(index).ok())
            .map_or(Slot::None, Slot::Enum),
        Split {
            whole,
            frac,
            frac_scale,
        } => legacy.number(whole).map_or(Slot::None, |whole| {
            let frac = legacy.number(frac).unwrap_or(0);
            Slot::Float(whole as f32 + frac as f32 / frac_scale as f32)
        }),
        Seconds { minutes, seconds } => match (legacy.number(minutes), legacy.number(seconds)) {
            (Some(minutes), Some(seconds)) => Slot::Int(
                minutes
                    .saturating_mul(SECONDS_PER_MINUTE)
                    .saturating_add(seconds),
            ),
            _ => Slot::None,
        },
        Rate(id) => Slot::Float(legacy.rate(id)),
    }
}

const SECONDS_PER_MINUTE: i32 = 60;

fn from_int(value: i32, ty: Ty) -> Slot {
    match ty {
        Ty::Int => Slot::Int(value),
        Ty::Float => Slot::Float(value as f32),
        Ty::Bool | Ty::Enum(_) | Ty::Str => Slot::None,
    }
}

/// `names::TIMERS`와 같은 순서의 LR2·beatoraja 타이머 번호(docs/skin-format.md 9.1절).
/// 레인별 타이머는 스크래치 +0, 건반 1~7이 +1~+7이다.
static TIMER_NUMBERS: [(&str, i32); TIMERS.len()] = [
    ("scene", 0),
    ("input-start", 1),
    ("fade-out", 2),
    ("failed", 3),
    ("songbar-change", 11),
    ("panel.on.1", 21),
    ("panel.on.2", 22),
    ("panel.on.3", 23),
    ("panel.off.1", 31),
    ("panel.off.2", 32),
    ("panel.off.3", 33),
    ("ready", 40),
    ("play", 41),
    ("judge", 46),
    ("full-combo", 48),
    ("rhythm", 140),
    ("end-of-note", 143),
    ("combo", 446),
    ("bomb.scratch", 50),
    ("bomb.1", 51),
    ("bomb.2", 52),
    ("bomb.3", 53),
    ("bomb.4", 54),
    ("bomb.5", 55),
    ("bomb.6", 56),
    ("bomb.7", 57),
    ("hold.scratch", 70),
    ("hold.1", 71),
    ("hold.2", 72),
    ("hold.3", 73),
    ("hold.4", 74),
    ("hold.5", 75),
    ("hold.6", 76),
    ("hold.7", 77),
    ("key.on.scratch", 100),
    ("key.on.1", 101),
    ("key.on.2", 102),
    ("key.on.3", 103),
    ("key.on.4", 104),
    ("key.on.5", 105),
    ("key.on.6", 106),
    ("key.on.7", 107),
    ("key.off.scratch", 120),
    ("key.off.1", 121),
    ("key.off.2", 122),
    ("key.off.3", 123),
    ("key.off.4", 124),
    ("key.off.5", 125),
    ("key.off.6", 126),
    ("key.off.7", 127),
];

/// 게임 타이머 `id`의 LR2 타이머 번호. 사용자 타이머(`my.*`)처럼 게임 타이머가 아니면 `None`이다.
pub fn timer_number(id: TimerId) -> Option<i32> {
    TIMER_NUMBERS
        .get(usize::from(id.0))
        .map(|&(_, number)| number)
}

/// 타이머 번호 `number`의 게임 타이머. `timer_number`의 반대다.
pub fn timer_by_number(number: i32) -> Option<TimerId> {
    TIMER_NUMBERS
        .iter()
        .position(|&(_, candidate)| candidate == number)
        .and_then(|index| u16::try_from(index).ok())
        .map(TimerId)
}

#[cfg(test)]
mod tests {
    use prismic_pskin::names::{prop, timer};

    use super::*;

    struct AnswersAll;

    impl LegacyValues for AnswersAll {
        fn number(&self, _id: i32) -> Option<i32> {
            Some(1)
        }
        fn rate(&self, _id: i32) -> f32 {
            0.5
        }
        fn text(&self, _id: i32) -> &str {
            "text"
        }
        fn op(&self, _id: i32) -> bool {
            true
        }
    }

    struct AnswersNothing;

    impl LegacyValues for AnswersNothing {
        fn number(&self, _id: i32) -> Option<i32> {
            None
        }
        fn rate(&self, _id: i32) -> f32 {
            0.0
        }
        fn text(&self, _id: i32) -> &str {
            ""
        }
        fn op(&self, _id: i32) -> bool {
            false
        }
    }

    /// 켜진 op 목록과 숫자·버튼 값을 고정해서 답한다.
    struct Fixed<'a> {
        ops: &'a [i32],
        numbers: &'a [(i32, i32)],
        buttons: &'a [(i32, i32)],
    }

    impl LegacyValues for Fixed<'_> {
        fn number(&self, id: i32) -> Option<i32> {
            self.numbers
                .iter()
                .find(|&&(key, _)| key == id)
                .map(|&(_, value)| value)
        }
        fn rate(&self, _id: i32) -> f32 {
            0.0
        }
        fn text(&self, _id: i32) -> &str {
            ""
        }
        fn op(&self, id: i32) -> bool {
            self.ops.contains(&id)
        }
        fn button(&self, id: i32) -> Option<i32> {
            self.buttons
                .iter()
                .find(|&&(key, _)| key == id)
                .map(|&(_, value)| value)
        }
    }

    fn only_ops(ops: &[i32]) -> Fixed<'_> {
        Fixed {
            ops,
            numbers: &[],
            buttons: &[],
        }
    }

    fn matches_ty(slot: Slot, ty: Ty) -> bool {
        matches!(
            (slot, ty),
            (Slot::Bool(_), Ty::Bool)
                | (Slot::Int(_), Ty::Int)
                | (Slot::Float(_), Ty::Float)
                | (Slot::Enum(_), Ty::Enum(_))
        )
    }

    #[test]
    fn table_follows_props_order() {
        assert_eq!(TABLE.len(), PROPS.len());
        for (row, def) in TABLE.iter().zip(PROPS) {
            assert_eq!(row.name, def.name);
        }
    }

    #[test]
    fn slot_type_matches_prop_type() {
        for (index, def) in PROPS.iter().enumerate() {
            let id = PropId(index as u16);
            let slot = value(id, &AnswersAll);
            let mapped = entry(id).unwrap().primary != Unmapped;
            if def.ty == Ty::Str {
                assert_eq!(slot, Slot::None, "{}", def.name);
                assert_eq!(text(id, &AnswersAll), "text", "{}", def.name);
            } else if mapped {
                assert!(matches_ty(slot, def.ty), "{}: {slot:?}", def.name);
                assert_eq!(text(id, &AnswersAll), "", "{}", def.name);
            } else {
                assert_eq!(slot, Slot::None, "{}", def.name);
            }
        }
    }

    #[test]
    fn unanswered_values_are_none_or_false() {
        for (index, def) in PROPS.iter().enumerate() {
            let slot = value(PropId(index as u16), &AnswersNothing);
            assert!(
                matches!(slot, Slot::None | Slot::Bool(false) | Slot::Float(_)),
                "{}: {slot:?}",
                def.name
            );
        }
    }

    #[test]
    fn judge_last_is_first_true_judge_op() {
        let last = |ops: &[i32]| value(prop::JUDGE_LAST, &only_ops(ops));
        assert_eq!(last(&[241]), Slot::Enum(0));
        assert_eq!(last(&[243]), Slot::Enum(2));
        assert_eq!(last(&[246]), Slot::Enum(5));
        assert_eq!(last(&[]), Slot::None);
    }

    #[test]
    fn chart_difficulty_keeps_none_as_first_variant() {
        let difficulty = |ops: &[i32]| value(prop::CHART_DIFFICULTY, &only_ops(ops));
        assert_eq!(difficulty(&[150]), Slot::Enum(0));
        assert_eq!(difficulty(&[153]), Slot::Enum(3));
        assert_eq!(difficulty(&[155]), Slot::Enum(5));
    }

    #[test]
    fn bar_lamp_skips_unused_lr2_lamps() {
        let lamp = |op: i32| value(prop::BAR_LAMP, &only_ops(&[op]));
        assert_eq!(lamp(100), Slot::Enum(0));
        assert_eq!(lamp(101), Slot::Enum(1));
        assert_eq!(lamp(103), Slot::Enum(2));
        assert_eq!(lamp(105), Slot::Enum(3));
    }

    #[test]
    fn lane_option_follows_beatoraja_button_values() {
        let option = |button: i32| {
            value(
                prop::SETTING_LANE_OPTION,
                &Fixed {
                    ops: &[],
                    numbers: &[],
                    buttons: &[(42, button)],
                },
            )
        };
        assert_eq!(option(0), Slot::Enum(0));
        assert_eq!(option(2), Slot::Enum(1));
        assert_eq!(option(3), Slot::Enum(2));
        assert_eq!(option(4), Slot::Enum(3));
        assert_eq!(option(1), Slot::Enum(4));
        assert_eq!(option(9), Slot::None);
    }

    #[test]
    fn buttons_and_numbers_with_the_same_id_are_separate() {
        let legacy = Fixed {
            ops: &[],
            numbers: &[(77, 12)],
            buttons: &[(77, 10)],
        };
        assert_eq!(value(prop::RECORD_PLAY_COUNT, &legacy), Slot::Int(12));
        assert_eq!(value(prop::SETTING_TARGET, &legacy), Slot::Int(10));
    }

    #[test]
    fn clear_type_number_is_the_enum_value() {
        let clear = |number: i32| {
            value(
                prop::RESULT_CLEAR_TYPE,
                &Fixed {
                    ops: &[],
                    numbers: &[(370, number)],
                    buttons: &[],
                },
            )
        };
        assert_eq!(clear(5), Slot::Enum(5));
        assert_eq!(clear(8), Slot::Enum(8));
        assert_eq!(clear(11), Slot::None);
        assert_eq!(clear(-1), Slot::None);
    }

    #[test]
    fn split_numbers_join_whole_and_fraction() {
        let legacy = Fixed {
            ops: &[],
            numbers: &[(102, 49), (103, 25), (107, 100), (374, -3), (375, -50)],
            buttons: &[],
        };
        assert_eq!(value(prop::SCORE_RATE, &legacy), Slot::Float(49.25));
        assert_eq!(value(prop::GAUGE_VALUE, &legacy), Slot::Float(100.0));
        assert_eq!(value(prop::TIMING_AVG_MS, &legacy), Slot::Float(-3.5));
    }

    #[test]
    fn fallback_is_used_when_primary_is_unanswered() {
        let result_screen = Fixed {
            ops: &[],
            numbers: &[(71, 30)],
            buttons: &[],
        };
        assert_eq!(value(prop::SCORE_EX, &result_screen), Slot::Int(30));
        let play_screen = Fixed {
            ops: &[],
            numbers: &[(100, 20), (71, 30)],
            buttons: &[],
        };
        assert_eq!(value(prop::SCORE_EX, &play_screen), Slot::Int(20));
    }

    /// 곡 선택 화면은 고른 곡의 점수율을 147에만 주고 110은 0이다.
    #[test]
    fn score_rate_reads_the_number_every_screen_answers() {
        struct SelectScreen;

        impl LegacyValues for SelectScreen {
            fn number(&self, _id: i32) -> Option<i32> {
                None
            }
            fn rate(&self, id: i32) -> f32 {
                if id == 147 { 0.75 } else { 0.0 }
            }
            fn text(&self, _id: i32) -> &str {
                ""
            }
            fn op(&self, _id: i32) -> bool {
                false
            }
        }

        assert_eq!(value(prop::RATE_SCORE, &SelectScreen), Slot::Float(0.75));
    }

    #[test]
    fn seconds_join_minutes_and_seconds() {
        let legacy = Fixed {
            ops: &[],
            numbers: &[(163, 2), (164, 5)],
            buttons: &[],
        };
        assert_eq!(value(prop::PLAY_LEFT_SEC, &legacy), Slot::Int(125));
        assert_eq!(value(prop::PLAY_TIME_SEC, &legacy), Slot::None);
    }

    #[test]
    fn duration_numbers_follow_legacy_layout() {
        let number_of = |name: &str| {
            let (id, _) = prismic_pskin::names::prop_by_name(name).unwrap();
            entry(id).unwrap().primary
        };
        assert_eq!(number_of("duration-ms.on.now"), Number(1312));
        assert_eq!(number_of("green.on.now"), Number(1313));
        assert_eq!(number_of("duration-ms.off.now"), Number(1314));
        assert_eq!(number_of("green.off.now"), Number(1315));
        assert_eq!(number_of("green.off.max"), Number(1327));
        assert_eq!(number_of("duration-ms.on.main"), Number(1316));
    }

    #[test]
    fn timer_numbers_follow_names() {
        assert_eq!(TIMER_NUMBERS.len(), TIMERS.len());
        for (&(name, _), timer_name) in TIMER_NUMBERS.iter().zip(TIMERS) {
            assert_eq!(name, *timer_name);
        }
        assert_eq!(timer_number(timer::SCENE), Some(0));
        assert_eq!(timer_number(timer::BOMB_SCRATCH), Some(50));
        assert_eq!(timer_number(timer::BOMB_7), Some(57));
        assert_eq!(timer_number(timer::KEY_OFF_1), Some(121));
        assert_eq!(timer_number(timer::COMBO), Some(446));
        assert_eq!(timer_number(TimerId(TIMERS.len() as u16)), None);
    }

    #[test]
    fn lane_timers_are_offset_by_lane_index() {
        for (lane, name) in prismic_pskin::names::LANES.iter().enumerate() {
            let lane = lane as i32;
            for (prefix, base) in [
                ("bomb", 50),
                ("hold", 70),
                ("key.on", 100),
                ("key.off", 120),
            ] {
                let id =
                    prismic_pskin::names::game_timer_by_name(&format!("{prefix}.{name}")).unwrap();
                assert_eq!(timer_number(id), Some(base + lane), "{prefix}.{name}");
            }
        }
    }

    #[test]
    fn timer_numbers_are_unique_and_reversible() {
        for index in 0..TIMERS.len() {
            let id = TimerId(index as u16);
            assert_eq!(timer_by_number(timer_number(id).unwrap()), Some(id));
        }
        assert_eq!(timer_by_number(9999), None);
    }
}
