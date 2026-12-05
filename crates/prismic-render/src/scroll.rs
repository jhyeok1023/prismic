use prismic_bms::TimingSegment;

const NANOS_PER_SECOND: f64 = 1e9;
const SECONDS_PER_MINUTE: f64 = 60.0;
// 녹색 숫자의 단위는 60fps 기준 0.1프레임이므로, 표시 시간(초) = 녹색 숫자 ÷ 600이다.
// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「緑数字」 항목)
const GREEN_NUMBER_UNITS_PER_SECOND: f64 = 600.0;
// BPM × HS × 녹색 숫자 = 174800 × (1000 − 흰 숫자) / 1000이다. 같은 글의 HS·흰 숫자 계산식.
// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000
const HI_SPEED_GREEN_NUMBER_PRODUCT: f64 = 174_800.0;
/// 흰 숫자는 레인 전체 길이를 1000으로 본 가린 길이다.
pub const WHITE_NUMBER_FULL: u32 = 1000;
// 같은 글은 START+건반 한 번의 변화량을 0.50과 0.25로 다르게 적었다. RemyWiki(Hi-Speed 항목)의
// 0.25 간격을 따르기로 사용자가 정했다. https://remywiki.com/Beatmania_IIDX
const HI_SPEED_STEP: f64 = 0.25;
// FHS의 HS 범위 자료를 찾지 못해 사용자가 정했다.
const MIN_HI_SPEED: f64 = 0.5;
const MAX_HI_SPEED: f64 = 10.0;
const MIN_GREEN_NUMBER: u32 = 1;

/// IIDX 녹색 숫자. 기준 BPM에서 노트가 레인 위쪽 끝에서 판정선까지 내려오는 시간이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GreenNumber(pub u32);

impl GreenNumber {
    /// 0은 1로 바꾼다(레인 길이가 0이 되지 않게).
    pub fn new(value: u32) -> Self {
        Self(value.max(MIN_GREEN_NUMBER))
    }

    pub fn visible_sec(self) -> f64 {
        f64::from(self.0) / GREEN_NUMBER_UNITS_PER_SECOND
    }

    /// 곡 시작 BPM `base_bpm`에서 `cover`로 가린 채 이 녹색 숫자가 되는 IIDX HS 값. `base_bpm`은 양수여야 한다.
    pub fn hi_speed(self, base_bpm: f64, cover: LaneCover) -> f64 {
        HI_SPEED_GREEN_NUMBER_PRODUCT * cover.visible_fraction() / (base_bpm * f64::from(self.0))
    }
}

/// 레인을 가리는 덮개(SUD+, LIFT). 흰 숫자는 레인 전체 길이를 1000으로 본 가린 길이다.
/// 녹색 숫자는 가리지 않은 구간(SUD+ 아래 ~ LIFT 위)을 지나는 시간이다.
/// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LaneCover {
    pub sudden_plus: bool,
    /// SUD+ 덮개 길이. SUD+를 꺼도 값은 남는다.
    pub sudden_white: u32,
    /// LIFT로 판정선을 올린 길이. 0이면 LIFT를 쓰지 않는다.
    pub lift_white: u32,
}

impl LaneCover {
    /// 레인이 다 가려지지 않게, 가린 길이 합이 1000 이상이면 SUD+ 길이를 0으로 한다.
    pub fn new(sudden_plus: bool, sudden_white: u32, lift_white: u32) -> Self {
        let lift_white = lift_white.min(WHITE_NUMBER_FULL - 1);
        let sudden_white = if sudden_white + lift_white >= WHITE_NUMBER_FULL {
            0
        } else {
            sudden_white
        };
        Self {
            sudden_plus,
            sudden_white,
            lift_white,
        }
    }

    /// 지금 가리고 있는 SUD+ 길이. SUD+를 껐으면 0이다.
    pub fn active_sudden_white(self) -> u32 {
        if self.sudden_plus {
            self.sudden_white
        } else {
            0
        }
    }

    pub fn hidden_white(self) -> u32 {
        self.active_sudden_white() + self.lift_white
    }

    pub fn lift_fraction(self) -> f64 {
        f64::from(self.lift_white) / f64::from(WHITE_NUMBER_FULL)
    }

    pub fn sudden_fraction(self) -> f64 {
        f64::from(self.active_sudden_white()) / f64::from(WHITE_NUMBER_FULL)
    }

    fn visible_fraction(self) -> f64 {
        f64::from(WHITE_NUMBER_FULL - self.hidden_white()) / f64::from(WHITE_NUMBER_FULL)
    }

    pub fn toggle_sudden_plus(self) -> Self {
        Self {
            sudden_plus: !self.sudden_plus,
            ..self
        }
    }

    /// SUD+ 덮개를 `step_white`만큼 내린다. 레인을 다 가리게 되면 0으로 돌아간다. SUD+를 껐으면 그대로다.
    pub fn lower_sudden(self, step_white: u32) -> Self {
        if !self.sudden_plus {
            return self;
        }
        let lowered = self.sudden_white + step_white;
        let sudden_white = if lowered + self.lift_white >= WHITE_NUMBER_FULL {
            0
        } else {
            lowered
        };
        Self {
            sudden_white,
            ..self
        }
    }
}

/// IIDX START+건반 한 번의 하이스피드 변경. 검은 건반(`faster`)은 HS를 올리고 흰 건반은 내린다.
/// HS는 0.50~10.00으로 자르고, 이미 끝에 있으면 녹색 숫자를 그대로 돌려준다.
/// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
///
/// `base_bpm`은 양수여야 한다.
pub fn step_hi_speed(
    green_number: GreenNumber,
    base_bpm: f64,
    cover: LaneCover,
    faster: bool,
) -> GreenNumber {
    let hi_speed = green_number.hi_speed(base_bpm, cover);
    let step = if faster {
        HI_SPEED_STEP
    } else {
        -HI_SPEED_STEP
    };
    let target = (hi_speed + step).clamp(MIN_HI_SPEED, MAX_HI_SPEED);
    // 범위 밖에서 시작했으면(설정 파일 값) clamp가 반대 방향으로 움직일 수 있으므로 막는다.
    let moves_requested_way = if faster {
        target > hi_speed
    } else {
        target < hi_speed
    };
    if !moves_requested_way {
        return green_number;
    }
    let green =
        (HI_SPEED_GREEN_NUMBER_PRODUCT * cover.visible_fraction() / (base_bpm * target)).round();
    GreenNumber::new(green.min(f64::from(u32::MAX)) as u32)
}

/// 레인 전체 길이에 해당하는 beat 수. 화면의 스크롤 속도는 BPM에 비례하므로 beat를 기준으로 거리를 정한다.
///
/// 녹색 숫자는 곡 시작 BPM을 기준으로 한다(플로팅 하이스피드는 곡 시작 때 녹색 숫자를 고정한다).
/// 녹색 숫자는 가리지 않은 구간의 시간이므로 덮개를 움직여도 녹색 숫자는 그대로이고 레인 전체 beat가 바뀐다.
/// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
///
/// `base_bpm`은 양수여야 한다.
pub fn lane_beats(green_number: GreenNumber, base_bpm: f64, cover: LaneCover) -> f64 {
    green_number.visible_sec() * base_bpm / SECONDS_PER_MINUTE / cover.visible_fraction()
}

#[derive(Debug, Clone, Copy)]
struct ScrollSegment {
    time_ns: i64,
    beat: f64,
    beats_per_ns: f64,
    end_beat: f64,
    bpm: f64,
}

/// 차트 시각 → 스크롤 위치(beat). 로드 때 한 번 만들고 플레이 중에는 조회만 한다.
#[derive(Debug, Clone)]
pub struct ScrollMap {
    segments: Vec<ScrollSegment>,
}

impl ScrollMap {
    /// `timing`은 `Chart::timing`이다(시각순, 첫 구간은 시각 0).
    pub fn new(timing: &[TimingSegment]) -> Self {
        let segments = timing
            .iter()
            .enumerate()
            .map(|(index, segment)| ScrollSegment {
                time_ns: segment.time_ns,
                beat: segment.beat,
                beats_per_ns: segment.bpm / SECONDS_PER_MINUTE / NANOS_PER_SECOND,
                end_beat: timing
                    .get(index + 1)
                    .map_or(f64::INFINITY, |next| next.beat),
                bpm: segment.bpm,
            })
            .collect();
        Self { segments }
    }

    /// 차트 시각 `time_ns`의 BPM. 첫 구간보다 이르면 첫 구간의 BPM이다.
    pub fn bpm_at(&self, time_ns: i64) -> f64 {
        self.segment_index(time_ns)
            .and_then(|index| self.segments.get(index))
            .map_or(0.0, |segment| segment.bpm)
    }

    fn segment_index(&self, time_ns: i64) -> Option<usize> {
        (!self.segments.is_empty()).then(|| {
            self.segments
                .partition_point(|segment| segment.time_ns <= time_ns)
                .saturating_sub(1)
        })
    }

    /// 차트 시각 `time_ns`의 스크롤 위치. 첫 구간보다 이르면 첫 구간의 BPM으로 거꾸로 늘린다.
    pub fn beat_at(&self, time_ns: i64) -> f64 {
        let index = self
            .segments
            .partition_point(|segment| segment.time_ns <= time_ns)
            .saturating_sub(1);
        let Some(segment) = self.segments.get(index) else {
            return 0.0;
        };
        // STOP 동안에는 beat가 멈춘다. STOP이 끝나는 구간이 같은 beat에서 시작하므로 다음 구간의 beat에서 자른다.
        // IIDX 停止 중 스크롤 자료를 찾지 못해 BMS 플레이어(LR2, beatoraja) 관례를 따른다.
        let elapsed_ns = (time_ns - segment.time_ns) as f64;
        (segment.beat + elapsed_ns * segment.beats_per_ns).min(segment.end_beat)
    }
}
