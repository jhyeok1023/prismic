use prismic_bms::TimingSegment;

const NANOS_PER_SECOND: f64 = 1e9;
const SECONDS_PER_MINUTE: f64 = 60.0;
// 녹색 숫자의 단위는 60fps 기준 0.1프레임이므로, 표시 시간(초) = 녹색 숫자 ÷ 600이다.
// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「緑数字」 항목)
const GREEN_NUMBER_UNITS_PER_SECOND: f64 = 600.0;
// 레인 커버가 없을 때 BPM × HS × 녹색 숫자 = 174800이다. 같은 글 「ハイスピード」 항목의 계산식.
// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000
const HI_SPEED_GREEN_NUMBER_PRODUCT: f64 = 174_800.0;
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

    /// 곡 시작 BPM `base_bpm`에서 이 녹색 숫자가 되는 IIDX HS 값. `base_bpm`은 양수여야 한다.
    pub fn hi_speed(self, base_bpm: f64) -> f64 {
        HI_SPEED_GREEN_NUMBER_PRODUCT / (base_bpm * f64::from(self.0))
    }
}

/// IIDX START+건반 한 번의 하이스피드 변경. 검은 건반(`faster`)은 HS를 올리고 흰 건반은 내린다.
/// HS는 0.50~10.00으로 자르고, 이미 끝에 있으면 녹색 숫자를 그대로 돌려준다.
/// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
///
/// `base_bpm`은 양수여야 한다.
pub fn step_hi_speed(green_number: GreenNumber, base_bpm: f64, faster: bool) -> GreenNumber {
    let hi_speed = green_number.hi_speed(base_bpm);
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
    let green = (HI_SPEED_GREEN_NUMBER_PRODUCT / (base_bpm * target)).round();
    GreenNumber::new(green.min(f64::from(u32::MAX)) as u32)
}

/// 레인 전체 길이에 해당하는 beat 수. 화면의 스크롤 속도는 BPM에 비례하므로 beat를 기준으로 거리를 정한다.
///
/// 녹색 숫자는 곡 시작 BPM을 기준으로 한다(플로팅 하이스피드는 곡 시작 때 녹색 숫자를 고정한다).
/// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
///
/// `base_bpm`은 양수여야 한다.
pub fn visible_beats(green_number: GreenNumber, base_bpm: f64) -> f64 {
    green_number.visible_sec() * base_bpm / SECONDS_PER_MINUTE
}

#[derive(Debug, Clone, Copy)]
struct ScrollSegment {
    time_ns: i64,
    beat: f64,
    beats_per_ns: f64,
    end_beat: f64,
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
            })
            .collect();
        Self { segments }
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
