use std::path::PathBuf;

/// 7K SP의 레인. 화면 왼쪽부터 오른쪽 순서다(1P 기준, 스크래치가 왼쪽).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lane {
    Scratch,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
}

impl Lane {
    pub const COUNT: usize = 8;
    /// `index()` 순서(화면 왼쪽부터)다.
    pub const ALL: [Lane; Lane::COUNT] = [
        Lane::Scratch,
        Lane::Key1,
        Lane::Key2,
        Lane::Key3,
        Lane::Key4,
        Lane::Key5,
        Lane::Key6,
        Lane::Key7,
    ];

    /// `0..Lane::COUNT`. 스크래치가 0이다.
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// `Chart::keysounds`의 인덱스.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeysoundId(pub u16);

/// 키음 파일 한 구간. BMS는 파일마다 파일 전체를 가리키는 슬라이스가 하나씩 있다.
/// bmson은 한 파일을 노트마다 잘라 이어 재생하므로 노트마다 슬라이스가 하나씩 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeysoundSlice {
    /// `Chart::keysound_paths`의 인덱스.
    pub file: u16,
    /// 파일 처음부터 잰 재생 시작 위치.
    pub start_ns: i64,
    /// `None`이면 파일 끝까지 재생한다.
    pub length_ns: Option<i64>,
}

impl KeysoundSlice {
    pub const fn whole_file(file: u16) -> Self {
        Self {
            file,
            start_ns: 0,
            length_ns: None,
        }
    }
}

/// 게이지 회복량을 정하는 TOTAL 값.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChartTotal {
    /// BMS `#TOTAL`. 그대로 TOTAL로 쓴다.
    Absolute(f64),
    /// bmson `total`. 100이 IIDX 기본 TOTAL 식의 값이고, 그에 대한 백분율이다.
    PercentOfDefault(f64),
}

/// `Chart::bga_paths`의 인덱스.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BgaImageId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteKind {
    Normal,
    /// 시작과 끝만 담는다. CN·HCN·BSS 중 무엇으로 판정할지는 판정 쪽에서 정한다.
    Long {
        end_time_ns: i64,
        end_beat: f64,
        end_keysound: Option<KeysoundId>,
    },
    /// `damage_raw`는 차트에 적힌 값을 36진수로 읽은 정수다(`ZZ` = 1295). 해석은 게이지 쪽에서 한다.
    /// 지뢰의 `Note::keysound`는 밟았을 때 재생할 `#WAV00`이다.
    Mine {
        damage_raw: u16,
    },
}

/// `beat`는 4/4 마디 기준 4분음표 수로 센 스크롤 위치다. 시계가 아니라 표시용 값이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub lane: Lane,
    pub time_ns: i64,
    pub beat: f64,
    pub keysound: Option<KeysoundId>,
    pub kind: NoteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvisibleNote {
    pub lane: Lane,
    pub time_ns: i64,
    pub keysound: Option<KeysoundId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgmEvent {
    pub time_ns: i64,
    pub keysound: KeysoundId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BgaLayer {
    Base,
    Overlay,
    Poor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgaEvent {
    pub time_ns: i64,
    pub layer: BgaLayer,
    pub image: BgaImageId,
}

/// `time_ns`부터 다음 구간 전까지 `bpm`으로 스크롤한다.
/// STOP이 있으면 같은 `beat`에 구간이 두 개 생긴다. 뒤 구간의 `time_ns`는 STOP이 끝난 시각이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingSegment {
    pub time_ns: i64,
    pub beat: f64,
    pub bpm: f64,
}

/// 스크롤 속도가 바뀌는 시각. 곡 선택 BPM 그래프에 쓴다. STOP 동안은 `bpm`이 0이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedChange {
    pub time_ns: i64,
    pub bpm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopEvent {
    pub time_ns: i64,
    pub duration_ns: i64,
}

/// `#RANK`, `#DEFEXRANK`(bmson `judge_rank`)는 판정에 쓰지 않고 원값만 보관한다.
/// `total`은 게이지 회복량에 쓴다(`prismic-judge`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartMeta {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub artist: Option<String>,
    pub sub_artist: Option<String>,
    pub genre: Option<String>,
    pub play_level: Option<u8>,
    pub difficulty: Option<u8>,
    pub rank: Option<i64>,
    pub def_ex_rank: Option<i64>,
    pub total: Option<ChartTotal>,
    pub initial_bpm: f64,
    pub stage_file: Option<PathBuf>,
    pub banner: Option<PathBuf>,
    /// `#PREVIEW`. 곡 선택 미리듣기 오디오 파일.
    pub preview: Option<PathBuf>,
    /// 차트 파일 바이트 전체의 SHA-256. 플레이 기록의 차트 키다.
    pub sha256: [u8; 32],
}

/// 로드가 끝난 7K SP 차트. 모든 이벤트 목록은 시각순이다.
/// 경로는 `load_chart`면 차트에 적힌 그대로, `load_chart_file`이면 차트 폴더 기준으로 합친 경로다.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub meta: ChartMeta,
    pub notes: Vec<Note>,
    pub invisible_notes: Vec<InvisibleNote>,
    pub bgm_events: Vec<BgmEvent>,
    pub bga_events: Vec<BgaEvent>,
    pub bar_lines_ns: Vec<i64>,
    pub timing: Vec<TimingSegment>,
    pub stops: Vec<StopEvent>,
    /// 키음 파일 목록. 노트는 이 목록이 아니라 `keysounds`를 가리킨다.
    pub keysound_paths: Vec<PathBuf>,
    pub keysounds: Vec<KeysoundSlice>,
    pub bga_paths: Vec<PathBuf>,
    /// `#RANDOM`에 쓴 시드. `load_chart_with_seed`에 넘기면 같은 차트를 다시 만든다.
    pub random_seed: u64,
}
