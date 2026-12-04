use prismic_bms::TimingSegment;

const NANOS_PER_SECOND: f64 = 1e9;
const SECONDS_PER_MINUTE: f64 = 60.0;
// 녹색 숫자의 단위는 60fps 기준 0.1프레임이므로, 표시 시간(초) = 녹색 숫자 ÷ 600이다.
// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「緑数字」 항목)
const GREEN_NUMBER_UNITS_PER_SECOND: f64 = 600.0;

/// IIDX 녹색 숫자. 기준 BPM에서 노트가 레인 위쪽 끝에서 판정선까지 내려오는 시간이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GreenNumber(pub u32);

impl GreenNumber {
    pub fn visible_sec(self) -> f64 {
        f64::from(self.0) / GREEN_NUMBER_UNITS_PER_SECOND
    }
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
