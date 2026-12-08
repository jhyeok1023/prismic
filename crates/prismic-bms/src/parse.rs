use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::chart::{BgaLayer, Lane};
use crate::id::{ID_COUNT, ObjId, parse_hex_byte};
use crate::lex::{Line, LineKind};

const OBJ_PAIR_LEN: usize = 2;
const SUPPORTED_PLAYER: &str = "1";
const SUPPORTED_LN_TYPE: &str = "1";
const IGNORED_METADATA_HEADERS: &[&str] = &["BACKBMP", "COMMENT", "MAKER", "EMAIL", "URL"];

/// 마디 안의 위치. 기약분수로 저장해서 같은 위치는 항상 같은 값이 된다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Position {
    pub(crate) measure: u16,
    pub(crate) numerator: u32,
    pub(crate) denominator: u32,
}

impl Position {
    fn new(measure: u16, numerator: u32, denominator: u32) -> Self {
        let divisor = gcd(numerator, denominator);
        Self {
            measure,
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        }
    }
}

impl Ord for Position {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = u64::from(self.numerator) * u64::from(other.denominator);
        let rhs = u64::from(other.numerator) * u64::from(self.denominator);
        self.measure.cmp(&other.measure).then(lhs.cmp(&rhs))
    }
}

impl PartialOrd for Position {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for Position {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "#{:03} {}/{}",
            self.measure, self.numerator, self.denominator
        )
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum RawNoteKind {
    Visible,
    Invisible,
    Long,
    Mine,
}

/// 같은 위치에서 BPM 변경을 STOP보다 먼저 적용해야 해서 변형 순서가 의미를 가진다.
/// 03과 08이 같은 위치에 있으면 08이 나중에 적용되어 이긴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum RawChannel {
    Bgm,
    BpmHex,
    BpmRef,
    Stop,
    Bga(BgaLayer),
    Note { lane: Lane, kind: RawNoteKind },
}

/// `value`는 `BpmHex`면 16진수 BPM, 그 밖에는 `ObjId` 값이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RawObject {
    pub(crate) pos: Position,
    pub(crate) channel: RawChannel,
    pub(crate) value: u16,
}

impl RawObject {
    pub(crate) fn id(&self) -> ObjId {
        ObjId::from_value(self.value)
    }
}

#[derive(Debug, Default)]
pub(crate) struct RawChart {
    pub(crate) title: Option<String>,
    pub(crate) subtitle: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) sub_artist: Option<String>,
    pub(crate) genre: Option<String>,
    pub(crate) play_level: Option<u8>,
    pub(crate) difficulty: Option<u8>,
    pub(crate) rank: Option<i64>,
    pub(crate) def_ex_rank: Option<i64>,
    pub(crate) total: Option<f64>,
    pub(crate) bpm: Option<f64>,
    pub(crate) stage_file: Option<String>,
    pub(crate) banner: Option<String>,
    pub(crate) preview: Option<String>,
    pub(crate) wav_paths: Vec<Option<String>>,
    pub(crate) bmp_paths: Vec<Option<String>>,
    pub(crate) bpm_defs: Vec<Option<f64>>,
    pub(crate) stop_defs: Vec<Option<f64>>,
    pub(crate) lnobj_ids: Vec<ObjId>,
    pub(crate) measure_lengths: BTreeMap<u16, f64>,
    /// 위치순으로 정렬돼 있고, 같은 채널·같은 위치의 중복은 이미 합쳐져 있다.
    pub(crate) objects: Vec<RawObject>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OutOfScope {
    Header(String),
    Channel([u8; 2]),
}

impl std::fmt::Display for OutOfScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Header(name) => write!(f, "unsupported command #{name}"),
            Self::Channel([high, low]) => write!(
                f,
                "unsupported channel {}{}",
                char::from(*high),
                char::from(*low)
            ),
        }
    }
}

/// 노트 채널 종류만 본 결과.
#[derive(Debug, Default)]
pub(crate) struct RawHeader {
    pub(crate) has_1p_notes: bool,
    pub(crate) has_2p_notes: bool,
    /// 1P 건반 6·7번 채널(x8·x9)에 `00`이 아닌 노트가 있다. 없으면 5K 차트다.
    pub(crate) has_1p_keys_6_7: bool,
}

struct Parser {
    chart: RawChart,
    /// `true`면 메타데이터 헤더만 해석하고, 채널 줄은 1P·2P 노트 채널인지만 본다. 경고도 메타데이터 값 오류만 남긴다.
    header_only: bool,
    has_1p_notes: bool,
    has_2p_notes: bool,
    has_1p_keys_6_7: bool,
    ln_type_supported: bool,
    /// 같은 항목은 횟수로 묶는다. 2P 채널이 수백 줄 있어도 로그가 넘치지 않게 하기 위해서다.
    out_of_scope: Vec<(OutOfScope, usize)>,
}

pub(crate) fn parse(lines: &[Line<'_>]) -> RawChart {
    let mut parser = Parser::new(
        RawChart {
            wav_paths: vec![None; ID_COUNT],
            bmp_paths: vec![None; ID_COUNT],
            bpm_defs: vec![None; ID_COUNT],
            stop_defs: vec![None; ID_COUNT],
            ..RawChart::default()
        },
        false,
    );
    parser.feed(lines);
    if !parser.ln_type_supported {
        parser.chart.objects.retain(|obj| {
            !matches!(
                obj.channel,
                RawChannel::Note {
                    kind: RawNoteKind::Long,
                    ..
                }
            )
        });
    }
    for (item, count) in &parser.out_of_scope {
        log::warn!("{item} (seen {count} times); ignoring");
    }
    merge_same_slot(&mut parser.chart.objects);
    parser.chart
}

/// 곡 목록용 7K SP 검사. 노트 위치와 키음·BGA 정의는 만들지 않는다.
pub(crate) fn parse_header(lines: &[Line<'_>]) -> RawHeader {
    let mut parser = Parser::new(RawChart::default(), true);
    parser.feed(lines);
    RawHeader {
        has_1p_notes: parser.has_1p_notes,
        has_2p_notes: parser.has_2p_notes,
        has_1p_keys_6_7: parser.has_1p_keys_6_7,
    }
}

/// https://hitkey.bms.ms/cmds.htm#BEHAVIOR-IN-GENERAL-IMPLEMENTATION :
/// 같은 마디·같은 채널 줄은 합치고, 같은 위치에서는 뒤 줄이 이긴다(`00`은 애초에 오브젝트로 만들지 않았다).
/// BGM(01)만은 합치지 않고 모든 줄을 살린다.
fn merge_same_slot(objects: &mut Vec<RawObject>) {
    // 안정 정렬이므로 같은 키 안에서는 파일 순서가 유지되고, 마지막 것이 뒤 줄이다.
    objects.sort_by_key(|obj| (obj.pos, obj.channel));
    let mut merged: Vec<RawObject> = Vec::with_capacity(objects.len());
    for obj in objects.drain(..) {
        match merged.last_mut() {
            Some(last)
                if obj.channel != RawChannel::Bgm
                    && last.channel == obj.channel
                    && last.pos == obj.pos =>
            {
                *last = obj;
            }
            _ => merged.push(obj),
        }
    }
    *objects = merged;
}

impl Parser {
    fn new(chart: RawChart, header_only: bool) -> Self {
        Self {
            chart,
            header_only,
            has_1p_notes: false,
            has_2p_notes: false,
            has_1p_keys_6_7: false,
            ln_type_supported: true,
            out_of_scope: Vec::new(),
        }
    }

    fn feed(&mut self, lines: &[Line<'_>]) {
        for line in lines {
            match &line.kind {
                LineKind::Header { name, args } => self.header(line.line_no, name, args),
                LineKind::Message {
                    measure,
                    channel,
                    data,
                } => self.message(line.line_no, *measure, *channel, data),
            }
        }
    }

    fn warn_out_of_scope(&mut self, item: OutOfScope) {
        match self
            .out_of_scope
            .iter_mut()
            .find(|(existing, _)| *existing == item)
        {
            Some((_, count)) => *count += 1,
            None => self.out_of_scope.push((item, 1)),
        }
    }

    /// 같은 헤더가 다시 나오면 덮어쓴다. 파일 끝에 가까운 정의가 이긴다.
    /// https://hitkey.bms.ms/cmds.htm#BEHAVIOR-IN-GENERAL-IMPLEMENTATION
    fn header(&mut self, line_no: usize, name: &str, args: &str) {
        let chart = &mut self.chart;
        match name {
            "PLAYER" => {
                if args != SUPPORTED_PLAYER && !self.header_only {
                    log::warn!(
                        "line {line_no}: #PLAYER {args} is not supported; reading only 1P 7K lanes"
                    );
                }
            }
            "TITLE" => chart.title = Some(args.to_string()),
            "SUBTITLE" => chart.subtitle = Some(args.to_string()),
            "ARTIST" => chart.artist = Some(args.to_string()),
            "SUBARTIST" => chart.sub_artist = Some(args.to_string()),
            "GENRE" => chart.genre = Some(args.to_string()),
            "PLAYLEVEL" => chart.play_level = parse_or_warn(line_no, name, args),
            "DIFFICULTY" => chart.difficulty = parse_or_warn(line_no, name, args),
            "RANK" => chart.rank = parse_or_warn(line_no, name, args),
            "DEFEXRANK" => chart.def_ex_rank = parse_or_warn(line_no, name, args),
            "TOTAL" => chart.total = parse_or_warn(line_no, name, args),
            "BPM" => chart.bpm = parse_positive(line_no, name, args).or(chart.bpm),
            "STAGEFILE" => chart.stage_file = Some(args.to_string()),
            "BANNER" => chart.banner = Some(args.to_string()),
            "PREVIEW" => chart.preview = Some(args.to_string()),
            _ if self.header_only => {}
            "LNTYPE" => {
                self.ln_type_supported = args == SUPPORTED_LN_TYPE;
                if !self.ln_type_supported {
                    log::warn!(
                        "line {line_no}: #LNTYPE {args} is not supported; ignoring long note channels"
                    );
                }
            }
            "LNOBJ" => match ObjId::parse(args) {
                Some(id) => chart.lnobj_ids.push(id),
                None => log::warn!("line {line_no}: invalid #LNOBJ id {args:?}"),
            },
            _ if IGNORED_METADATA_HEADERS.contains(&name) => {}
            _ => {
                if !self.id_header(line_no, name, args) {
                    self.warn_out_of_scope(OutOfScope::Header(name.to_string()));
                }
            }
        }
    }

    fn id_header(&mut self, line_no: usize, name: &str, args: &str) -> bool {
        let Some((prefix, id)) = split_id_header(name) else {
            return false;
        };
        let chart = &mut self.chart;
        match prefix {
            "WAV" => chart.wav_paths[id.index()] = Some(args.to_string()),
            "BMP" => chart.bmp_paths[id.index()] = Some(args.to_string()),
            // https://hitkey.bms.ms/cmds.htm#CHANNEL-MAPPING-TABLE : 08 채널은 #BPMxx와 #EXBPMxx를 같이 쓴다.
            "BPM" | "EXBPM" => {
                if let Some(bpm) = parse_positive(line_no, name, args) {
                    chart.bpm_defs[id.index()] = Some(bpm);
                }
            }
            "STOP" => match args.parse::<f64>() {
                // https://hitkey.bms.ms/cmds.htm#STOPXX : 음수 STOP은 구현마다 동작이 달라서 받지 않는다.
                Ok(units) if units.is_finite() && units >= 0.0 => {
                    chart.stop_defs[id.index()] = Some(units);
                }
                _ => log::warn!("line {line_no}: #{name} {args:?} is not a non-negative number"),
            },
            _ => return false,
        }
        true
    }

    fn message(&mut self, line_no: usize, measure: u16, channel: [u8; 2], data: &str) {
        if self.header_only {
            // 노트가 모두 `00`인 줄도 노트가 있다고 본다. 목록에서 거르는 용도라 이 정도로 충분하다.
            match note_side(channel) {
                Some(PlayerSide::One) => {
                    self.has_1p_notes = true;
                    // beatoraja(jbms-parser)는 x8·x9 채널에 `00`이 아닌 노트가 있어야 5K를 7K로 올린다:
                    // https://github.com/exch-bms2/jbms-parser/blob/master/src/bms/model/Section.java
                    if matches!(channel[1], b'8' | b'9') && has_non_zero_object(data) {
                        self.has_1p_keys_6_7 = true;
                    }
                }
                Some(PlayerSide::Two) => self.has_2p_notes = true,
                None => {}
            }
            return;
        }
        if &channel == b"02" {
            match data.parse::<f64>() {
                // https://hitkey.bms.ms/cmds.htm#BEHAVIOR-IN-GENERAL-IMPLEMENTATION : #xxx02도 뒤 줄이 이긴다.
                Ok(length) if length.is_finite() && length > 0.0 => {
                    self.chart.measure_lengths.insert(measure, length);
                }
                _ => log::warn!("line {line_no}: invalid measure length {data:?}"),
            }
            return;
        }
        let Some(raw_channel) = classify_channel(channel) else {
            self.warn_out_of_scope(OutOfScope::Channel(channel));
            return;
        };

        let compact;
        let mut data = data;
        if data.contains(char::is_whitespace) {
            log::warn!("line {line_no}: removed whitespace inside channel data");
            compact = data.split_whitespace().collect::<String>();
            data = &compact;
        }
        if !data.is_ascii() {
            log::warn!(
                "line {line_no}: channel data contains non-ASCII characters; ignoring the line"
            );
            return;
        }
        if !data.len().is_multiple_of(OBJ_PAIR_LEN) {
            log::warn!(
                "line {line_no}: channel data has odd length; dropping the trailing character"
            );
        }
        let count = (data.len() / OBJ_PAIR_LEN) as u32;
        for (index, pair) in data
            .as_bytes()
            .as_chunks::<OBJ_PAIR_LEN>()
            .0
            .iter()
            .enumerate()
        {
            let text = std::str::from_utf8(pair).unwrap_or_default();
            if text == "00" {
                continue;
            }
            let value = match raw_channel {
                RawChannel::BpmHex => parse_hex_byte(text).map(u16::from),
                _ => ObjId::parse(text).map(ObjId::value),
            };
            let Some(value) = value else {
                log::warn!("line {line_no}: invalid object value {text:?}; skipping");
                continue;
            };
            self.chart.objects.push(RawObject {
                pos: Position::new(measure, index as u32, count),
                channel: raw_channel,
                value,
            });
        }
    }
}

fn has_non_zero_object(data: &str) -> bool {
    data.as_bytes()
        .as_chunks::<OBJ_PAIR_LEN>()
        .0
        .iter()
        .any(|pair| pair != b"00")
}

fn split_id_header(name: &str) -> Option<(&str, ObjId)> {
    let split_at = name.len().checked_sub(OBJ_PAIR_LEN)?;
    let (prefix, id) = name.split_at_checked(split_at)?;
    Some((prefix, ObjId::parse(id)?))
}

enum PlayerSide {
    One,
    Two,
}

/// https://hitkey.bms.ms/cmds.htm#KEYMAP-TABLE : 1P는 1x(보이는 노트)·3x(숨은 노트)·5x(롱노트)·Dx(지뢰),
/// 2P는 2x·4x·6x·Ex다. 건반 번호 x 중 7은 7K SP에서 쓰지 않는다(`classify_channel`과 같다).
fn note_side(channel: [u8; 2]) -> Option<PlayerSide> {
    let [kind, key] = channel;
    if !matches!(key, b'1'..=b'6' | b'8' | b'9') {
        return None;
    }
    match kind {
        b'1' | b'3' | b'5' | b'D' => Some(PlayerSide::One),
        b'2' | b'4' | b'6' | b'E' => Some(PlayerSide::Two),
        _ => None,
    }
}

/// https://hitkey.bms.ms/cmds.htm#KEYMAP-TABLE : BME 7K는 16이 스크래치, 11-15가 1-5번, 18·19가 6·7번 건반이다.
fn classify_channel(channel: [u8; 2]) -> Option<RawChannel> {
    let simple = match &channel {
        b"01" => Some(RawChannel::Bgm),
        b"03" => Some(RawChannel::BpmHex),
        b"04" => Some(RawChannel::Bga(BgaLayer::Base)),
        b"06" => Some(RawChannel::Bga(BgaLayer::Poor)),
        b"07" => Some(RawChannel::Bga(BgaLayer::Overlay)),
        b"08" => Some(RawChannel::BpmRef),
        b"09" => Some(RawChannel::Stop),
        _ => None,
    };
    if simple.is_some() {
        return simple;
    }
    let [kind, key] = channel;
    let kind = match kind {
        b'1' => RawNoteKind::Visible,
        b'3' => RawNoteKind::Invisible,
        b'5' => RawNoteKind::Long,
        b'D' => RawNoteKind::Mine,
        _ => return None,
    };
    let lane = match key {
        b'6' => Lane::Scratch,
        b'1' => Lane::Key1,
        b'2' => Lane::Key2,
        b'3' => Lane::Key3,
        b'4' => Lane::Key4,
        b'5' => Lane::Key5,
        b'8' => Lane::Key6,
        b'9' => Lane::Key7,
        _ => return None,
    };
    Some(RawChannel::Note { lane, kind })
}

fn parse_or_warn<T: std::str::FromStr>(line_no: usize, name: &str, args: &str) -> Option<T> {
    let value = args.parse().ok();
    if value.is_none() {
        log::warn!("line {line_no}: could not parse #{name} {args:?}");
    }
    value
}

fn parse_positive(line_no: usize, name: &str, args: &str) -> Option<f64> {
    match args.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => Some(value),
        _ => {
            log::warn!("line {line_no}: #{name} {args:?} is not a positive number");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::lex;

    fn parse_source(source: &str) -> RawChart {
        parse(&lex(source))
    }

    #[test]
    fn same_slot_keeps_later_line_and_zero_does_not_overwrite() {
        // hitkey 예시: 11111111 + 0022332255224400 + 0066 → 1122332266224400
        let chart = parse_source("#00113:11111111\n#00113:0022332255224400\n#00113:0066\n");
        let ids: Vec<String> = chart
            .objects
            .iter()
            .map(|obj| format!("{}@{}", obj.id(), obj.pos))
            .collect();
        assert_eq!(
            ids,
            vec![
                "11@#001 0/1",
                "22@#001 1/8",
                "33@#001 1/4",
                "22@#001 3/8",
                "66@#001 1/2",
                "22@#001 5/8",
                "44@#001 3/4",
            ]
        );
    }

    #[test]
    fn bgm_lines_are_layered_not_merged() {
        let chart = parse_source("#00101:01\n#00101:02\n");
        assert_eq!(chart.objects.len(), 2);
    }

    #[test]
    fn later_header_definition_wins() {
        let chart = parse_source("#WAV01 first.wav\n#wav01 second.wav\n#BPM 120\n#BPM 150\n");
        assert_eq!(chart.wav_paths[1].as_deref(), Some("second.wav"));
        assert_eq!(chart.bpm, Some(150.0));
    }

    #[test]
    fn odd_length_data_drops_last_char() {
        let chart = parse_source("#00111:01020\n");
        assert_eq!(chart.objects.len(), 2);
        assert_eq!(chart.objects[1].pos, Position::new(1, 1, 2));
    }

    #[test]
    fn classifies_7k_channels_and_rejects_others() {
        assert_eq!(
            classify_channel(*b"16"),
            Some(RawChannel::Note {
                lane: Lane::Scratch,
                kind: RawNoteKind::Visible
            })
        );
        assert_eq!(
            classify_channel(*b"59"),
            Some(RawChannel::Note {
                lane: Lane::Key7,
                kind: RawNoteKind::Long
            })
        );
        for rejected in [b"17", b"21", b"26", b"E1", b"1A", b"05", b"A0"] {
            assert_eq!(classify_channel(*rejected), None);
        }
    }

    #[test]
    fn out_of_scope_items_are_counted_once() {
        let mut parser = Parser::new(RawChart::default(), false);
        for line in lex("#00121:01\n#00221:01\n#VOLWAV 80\n#BACKBMP a.bmp\n") {
            if let LineKind::Header { name, args } = &line.kind {
                parser.header(line.line_no, name, args);
            } else if let LineKind::Message {
                measure,
                channel,
                data,
            } = line.kind
            {
                parser.message(line.line_no, measure, channel, data);
            }
        }
        assert_eq!(
            parser.out_of_scope,
            vec![
                (OutOfScope::Channel(*b"21"), 2),
                (OutOfScope::Header("VOLWAV".into()), 1),
            ]
        );
    }
}
