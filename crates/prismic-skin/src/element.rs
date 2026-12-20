use crate::csv::{Line, parse_int};
use crate::header::OFFSET_ID_MAX;

/// SRC 줄. `x, y, w, h`는 원본 이미지 픽셀 좌표이고, 로드 후 `w`·`h`는 항상 양수다
/// (LR2의 `-1` = 이미지 전체는 로드 때 실제 크기로 바꾼다). 이미지를 `div_x * div_y`칸으로 나눠 `cycle_ms` 동안 돌린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Source {
    pub image: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub div_x: i32,
    pub div_y: i32,
    pub cycle_ms: i32,
    pub timer: i32,
    pub ops: [i32; 3],
}

/// DST 줄 하나(키프레임). 좌표는 `SkinResolution` 기준, 왼쪽 위 원점이다.
/// `timer`·`loop_ms`·`ops`·`blend` 등은 줄마다 원값 그대로 둔다. 해석은 렌더링 쪽에서 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destination {
    pub time_ms: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub accel: i32,
    pub a: i32,
    pub r: i32,
    pub g: i32,
    pub b: i32,
    pub blend: i32,
    pub filter: i32,
    pub angle: i32,
    pub center: i32,
    pub loop_ms: i32,
    pub timer: i32,
    pub ops: [i32; 3],
}

/// SRC 하나와 그 뒤에 이어지는 DST 키프레임들(시각순이 아닐 수 있다).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element {
    pub source: Source,
    pub keyframes: Vec<Destination>,
    /// 플레이 중에 평가해야 하는 그리기 조건 op(음수는 부정). 모두 참일 때만 그린다.
    /// 로드 때 값이 정해지는 op는 이미 평가했고, 거짓이면 오브젝트를 만들지 않았다.
    pub draw_ops: Vec<i32>,
    /// `draw_ops`와 함께 참이어야 그린다. LR2 스킨은 항상 `None`이다.
    pub draw_table: Option<DrawTable>,
    /// SRC를 DST에 맞추는 방법(`#STRETCH`). 곡 선택 계열 스킨의 `#DST_IMAGE`만 쓴다.
    pub stretch: StretchType,
    /// DST에 더할 오프셋 번호(`OffsetTable`, 런타임 오프셋). 첫 DST 줄의 것만 쓴다.
    pub offset_ids: Vec<i32>,
}

/// AND로 나타낼 수 없는 그리기 조건. op `ops[..len]`의 참·거짓 조합을 비트 인덱스
/// (i번째 op가 참이면 i번 비트가 1)로 삼아 `truth_bits`의 그 비트가 1이면 그린다.
/// beatoraja Lua 스킨의 `draw` 함수를 로드 때 평가해 만든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawTable {
    pub ops: [i32; DRAW_TABLE_MAX_OPS],
    pub len: u8,
    pub truth_bits: u16,
}

/// `DrawTable`이 담는 op 수 상한. 진리표가 `u16` 하나에 들어간다.
pub const DRAW_TABLE_MAX_OPS: usize = 4;

impl DrawTable {
    /// `op(id)`로 각 op 값을 물어 그릴지 정한다.
    pub fn eval(&self, mut op: impl FnMut(i32) -> bool) -> bool {
        let mut index = 0u32;
        for (bit, id) in self.ops.iter().take(usize::from(self.len)).enumerate() {
            if op(*id) {
                index |= 1 << bit;
            }
        }
        self.truth_bits & (1 << index) != 0
    }
}

/// `#STRETCH` 번호. 번호와 동작은 beatoraja `StretchType`과 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/StretchType.java
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StretchType {
    /// DST 사각형을 그대로 채운다.
    #[default]
    Stretch,
    FitInner,
    FitOuter,
    FitOuterTrimmed,
    FitWidth,
    FitWidthTrimmed,
    FitHeight,
    FitHeightTrimmed,
    NoExpanding,
    NoResize,
    NoResizeTrimmed,
}

impl StretchType {
    /// 범위 밖 번호(`#STRETCH,-1` 포함)는 기본값으로 되돌린다.
    pub fn from_lr2(id: i32) -> Self {
        match id {
            1 => Self::FitInner,
            2 => Self::FitOuter,
            3 => Self::FitOuterTrimmed,
            4 => Self::FitWidth,
            5 => Self::FitWidthTrimmed,
            6 => Self::FitHeight,
            7 => Self::FitHeightTrimmed,
            8 => Self::NoExpanding,
            9 => Self::NoResize,
            10 => Self::NoResizeTrimmed,
            _ => Self::Stretch,
        }
    }
}

/// 열 순서는 beatoraja `LR2SkinCSVLoader`의 SRC_IMAGE 처리와 같다:
/// `#SRC_X, index, gr, x, y, w, h, div_x, div_y, cycle, timer, op1, op2, op3`.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java
pub(crate) fn parse_source(line: &Line, image: usize) -> Source {
    Source {
        image,
        x: line.int(3),
        y: line.int(4),
        w: line.int(5),
        h: line.int(6),
        div_x: line.int(7).max(1),
        div_y: line.int(8).max(1),
        cycle_ms: line.int(9),
        timer: line.int(10),
        ops: [line.int(11), line.int(12), line.int(13)],
    }
}

/// DST 21번 열부터의 오프셋 번호. 로더가 붙이는 `defaults`가 앞에 온다. 범위 밖 번호와 중복은 버린다.
/// beatoraja `LR2SkinCSVLoader.readOffset`·`SkinObject.setOffsetID`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java
pub(crate) fn parse_offset_ids(line: &Line, defaults: &[i32]) -> Vec<i32> {
    let mut ids: Vec<i32> = Vec::new();
    let listed = line
        .fields
        .iter()
        .skip(OFFSET_FIRST_COLUMN)
        .filter_map(|field| {
            let digits: String = field
                .chars()
                .filter(|ch| ch.is_ascii_digit() || *ch == '-')
                .collect();
            parse_int(&digits)
        });
    for id in defaults.iter().copied().chain(listed) {
        if (1..=OFFSET_ID_MAX).contains(&id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// 아직 오프셋 번호가 없을 때만 이 줄의 번호를 쓴다(beatoraja `SkinObject.setOffsetID`는 처음 것만 받는다).
pub(crate) fn set_offset_ids(target: &mut Vec<i32>, line: &Line, defaults: &[i32]) {
    if target.is_empty() {
        *target = parse_offset_ids(line, defaults);
    }
}

const OFFSET_FIRST_COLUMN: usize = 21;

/// 열 순서: `#DST_X, index, time, x, y, w, h, acc, a, r, g, b, blend, filter, angle, center, loop, timer, op1, op2, op3`.
/// 21번 열부터는 오프셋 번호다(`parse_offset_ids`).
pub(crate) fn parse_destination(line: &Line) -> Destination {
    Destination {
        time_ms: line.int(2),
        x: line.int(3),
        y: line.int(4),
        w: line.int(5),
        h: line.int(6),
        accel: line.int(7),
        a: line.int(8),
        r: line.int(9),
        g: line.int(10),
        b: line.int(11),
        blend: line.int(12),
        filter: line.int(13),
        angle: line.int(14),
        center: line.int(15),
        loop_ms: line.int(16),
        timer: line.int(17),
        ops: [line.int(18), line.int(19), line.int(20)],
    }
}
