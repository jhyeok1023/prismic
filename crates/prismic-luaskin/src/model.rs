//! 스킨 Lua가 돌려준 테이블을 beatoraja `JsonSkin`과 같은 모양의 구조체로 옮긴다. 필드 이름과 기본값은 `JsonSkin`을 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSkin.java
//!
//! Lua 함수일 수 있는 필드(`draw`, `value`, `timer` 등)는 `Prop`으로 남기고, 화면별 변환에서 `bake`로 굽는다.

use mlua::{Function, Table, Value};

/// 숫자(번호), 문자열(이름), Lua 함수 중 하나인 필드. beatoraja `*Property`에 해당한다.
#[derive(Debug, Clone, Default)]
pub(crate) enum Prop {
    #[default]
    None,
    Id(i32),
    Name(String),
    Func(Function),
}

impl Prop {
    pub(crate) fn from_value(value: Value) -> Self {
        match value {
            Value::Integer(id) => i32::try_from(id).map_or(Self::None, Self::Id),
            Value::Number(id) => Self::Id(id as i32),
            Value::String(name) => Self::Name(name.to_string_lossy()),
            Value::Function(function) => Self::Func(function),
            _ => Self::None,
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// Lua 테이블에서 필드를 꺼내는 도우미. 타입이 다르거나 없으면 기본값이다.
pub(crate) trait Fields {
    fn value(&self, key: &str) -> Value;

    fn int_or(&self, key: &str, default: i32) -> i32 {
        match self.value(key) {
            Value::Integer(value) => i32::try_from(value).unwrap_or(default),
            Value::Number(value) => value as i32,
            Value::Boolean(value) => i32::from(value),
            _ => default,
        }
    }

    fn int(&self, key: &str) -> i32 {
        self.int_or(key, 0)
    }

    fn opt_int(&self, key: &str) -> Option<i32> {
        match self.value(key) {
            Value::Integer(value) => i32::try_from(value).ok(),
            Value::Number(value) => Some(value as i32),
            _ => None,
        }
    }

    fn bool_or(&self, key: &str, default: bool) -> bool {
        match self.value(key) {
            Value::Boolean(value) => value,
            Value::Integer(value) => value != 0,
            Value::Number(value) => value != 0.0,
            _ => default,
        }
    }

    /// 숫자 id도 문자열로 바꾼다(`id = 1`과 `id = "1"`을 같게 본다).
    fn string(&self, key: &str) -> Option<String> {
        match self.value(key) {
            Value::String(text) => Some(text.to_string_lossy()),
            Value::Integer(value) => Some(value.to_string()),
            Value::Number(value) => Some(value.to_string()),
            _ => None,
        }
    }

    fn string_or_empty(&self, key: &str) -> String {
        self.string(key).unwrap_or_default()
    }

    fn prop(&self, key: &str) -> Prop {
        Prop::from_value(self.value(key))
    }

    fn table(&self, key: &str) -> Option<Table> {
        match self.value(key) {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    /// 배열 필드의 테이블 원소. 테이블이 아닌 원소는 건너뛴다.
    fn tables(&self, key: &str) -> Vec<Table> {
        self.table(key)
            .map(|table| {
                table
                    .sequence_values::<Value>()
                    .filter_map(|value| match value {
                        Ok(Value::Table(table)) => Some(table),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn ints(&self, key: &str) -> Vec<i32> {
        self.table(key)
            .map(|table| {
                table
                    .sequence_values::<Value>()
                    .filter_map(|value| match value {
                        Ok(Value::Integer(value)) => i32::try_from(value).ok(),
                        Ok(Value::Number(value)) => Some(value as i32),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn strings(&self, key: &str) -> Vec<String> {
        self.table(key)
            .map(|table| {
                table
                    .sequence_values::<Value>()
                    .filter_map(|value| match value {
                        Ok(Value::String(text)) => Some(text.to_string_lossy()),
                        Ok(Value::Integer(value)) => Some(value.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn floats(&self, key: &str) -> Vec<f64> {
        self.table(key)
            .map(|table| {
                table
                    .sequence_values::<Value>()
                    .filter_map(|value| match value {
                        Ok(Value::Integer(value)) => Some(value as f64),
                        Ok(Value::Number(value)) => Some(value),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Fields for Table {
    fn value(&self, key: &str) -> Value {
        self.get::<Value>(key).unwrap_or(Value::Nil)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PropertyItem {
    pub(crate) name: String,
    pub(crate) op: i32,
}

/// 커스텀 옵션. `def`는 기본 항목 이름이다.
#[derive(Debug, Clone)]
pub(crate) struct Property {
    pub(crate) name: String,
    pub(crate) items: Vec<PropertyItem>,
    pub(crate) def: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Filepath {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) def: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct OffsetDef {
    pub(crate) name: String,
    pub(crate) id: i32,
    /// x, y, w, h, r, a.
    pub(crate) allowed: [bool; 6],
}

/// 헤더에 해당하는 루트 필드.
#[derive(Debug, Clone)]
pub(crate) struct HeaderDoc {
    pub(crate) skin_type: i32,
    pub(crate) name: String,
    pub(crate) author: String,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) property: Vec<Property>,
    pub(crate) filepath: Vec<Filepath>,
    pub(crate) offset: Vec<OffsetDef>,
}

impl HeaderDoc {
    pub(crate) fn read(table: &Table) -> Self {
        Self {
            skin_type: table.int_or("type", -1),
            name: table.string_or_empty("name"),
            author: table.string_or_empty("author"),
            w: table.int_or("w", 1280),
            h: table.int_or("h", 720),
            property: table
                .tables("property")
                .iter()
                .map(|property| Property {
                    name: property.string_or_empty("name"),
                    items: property
                        .tables("item")
                        .iter()
                        .map(|item| PropertyItem {
                            name: item.string_or_empty("name"),
                            op: item.int("op"),
                        })
                        .collect(),
                    def: property.string("def"),
                })
                .collect(),
            filepath: table
                .tables("filepath")
                .iter()
                .map(|file| Filepath {
                    name: file.string_or_empty("name"),
                    path: file.string_or_empty("path"),
                    def: file.string("def"),
                })
                .collect(),
            offset: table
                .tables("offset")
                .iter()
                .map(|offset| OffsetDef {
                    name: offset.string_or_empty("name"),
                    id: offset.int("id"),
                    allowed: ["x", "y", "w", "h", "r", "a"].map(|axis| offset.bool_or(axis, false)),
                })
                .collect(),
        }
    }
}

/// 루트의 씬 시간 필드(ms).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SceneDoc {
    pub(crate) fadeout: i32,
    pub(crate) input: i32,
    pub(crate) scene: i32,
    pub(crate) close: i32,
    pub(crate) loadend: i32,
    pub(crate) playstart: i32,
    pub(crate) judgetimer: i32,
    pub(crate) finishmargin: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct SourceDef {
    pub(crate) id: String,
    pub(crate) path: String,
}

#[derive(Debug, Clone)]
pub(crate) struct FontDef {
    pub(crate) id: String,
    pub(crate) path: String,
}

/// `image`, `value`, `slider`, `graph`, `hiddenCover` 등이 같이 갖는 SRC 필드.
#[derive(Debug, Clone)]
pub(crate) struct SourceRect {
    pub(crate) src: String,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) divx: i32,
    pub(crate) divy: i32,
    pub(crate) timer: Prop,
    pub(crate) cycle: i32,
}

impl SourceRect {
    fn read(table: &Table) -> Self {
        Self {
            src: table.string_or_empty("src"),
            x: table.int("x"),
            y: table.int("y"),
            w: table.int("w"),
            h: table.int("h"),
            divx: table.int_or("divx", 1),
            divy: table.int_or("divy", 1),
            timer: table.prop("timer"),
            cycle: table.int("cycle"),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ImageDef {
    pub(crate) id: String,
    pub(crate) rect: SourceRect,
    pub(crate) len: i32,
    pub(crate) ref_id: i32,
    /// `ref` 대신 쓰는 값 함수(IntegerProperty). JsonSkin에는 없지만 Lua 스킨이 `value`로 주기도 한다.
    pub(crate) value: Prop,
    pub(crate) has_act: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ImageSetDef {
    pub(crate) id: String,
    pub(crate) ref_id: i32,
    pub(crate) value: Prop,
    pub(crate) images: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ValueDef {
    pub(crate) id: String,
    pub(crate) rect: SourceRect,
    pub(crate) align: i32,
    pub(crate) digit: i32,
    pub(crate) padding: i32,
    pub(crate) zeropadding: i32,
    pub(crate) space: i32,
    pub(crate) ref_id: i32,
    pub(crate) value: Prop,
    /// 자릿수별 오프셋(`offset` 배열) 수. prismic은 지원하지 않아 수만 센다.
    pub(crate) offset_count: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct FloatValueDef {
    pub(crate) value_def: ValueDef,
}

#[derive(Debug, Clone)]
pub(crate) struct TextDef {
    pub(crate) id: String,
    pub(crate) font: String,
    pub(crate) align: i32,
    pub(crate) ref_id: i32,
    pub(crate) value: Prop,
    pub(crate) constant_text: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct SliderDef {
    pub(crate) id: String,
    pub(crate) rect: SourceRect,
    pub(crate) angle: i32,
    pub(crate) range: i32,
    pub(crate) slider_type: i32,
    pub(crate) value: Prop,
    pub(crate) is_ref_num: bool,
    pub(crate) min: i32,
    pub(crate) max: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct GraphDef {
    pub(crate) id: String,
    pub(crate) rect: SourceRect,
    pub(crate) angle: i32,
    pub(crate) graph_type: i32,
    pub(crate) value: Prop,
    pub(crate) is_ref_num: bool,
}

/// 색·폭 필드가 많은 그래프 계열(gaugegraph, judgegraph, bpmgraph, hiterrorvisualizer, timingvisualizer,
/// timingdistributiongraph). 필드는 쓰는 쪽에서 `Fields`로 읽는다.
#[derive(Debug, Clone)]
pub(crate) struct RawDef {
    pub(crate) id: String,
    pub(crate) table: Table,
}

#[derive(Debug, Clone)]
pub(crate) struct CoverDef {
    pub(crate) id: String,
    pub(crate) rect: SourceRect,
    pub(crate) disappear_line: i32,
    pub(crate) line_follows_lift: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct JudgeDef {
    pub(crate) id: String,
    pub(crate) index: i32,
    pub(crate) images: Vec<DestinationDef>,
    pub(crate) numbers: Vec<DestinationDef>,
    pub(crate) shift: bool,
}

/// 레인 영역 등 키프레임 하나짜리 사각형(`NoteSet.dst`).
#[derive(Debug, Clone)]
pub(crate) struct AnimationDef {
    pub(crate) time: Option<i32>,
    pub(crate) x: Option<i32>,
    pub(crate) y: Option<i32>,
    pub(crate) w: Option<i32>,
    pub(crate) h: Option<i32>,
    pub(crate) acc: Option<i32>,
    pub(crate) a: Option<i32>,
    pub(crate) r: Option<i32>,
    pub(crate) g: Option<i32>,
    pub(crate) b: Option<i32>,
    pub(crate) angle: Option<i32>,
}

impl AnimationDef {
    fn read(table: &Table) -> Self {
        Self {
            time: table.opt_int("time"),
            x: table.opt_int("x"),
            y: table.opt_int("y"),
            w: table.opt_int("w"),
            h: table.opt_int("h"),
            acc: table.opt_int("acc"),
            a: table.opt_int("a"),
            r: table.opt_int("r"),
            g: table.opt_int("g"),
            b: table.opt_int("b"),
            angle: table.opt_int("angle"),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NoteSetDef {
    pub(crate) id: String,
    pub(crate) note: Vec<String>,
    pub(crate) lnstart: Vec<String>,
    pub(crate) lnend: Vec<String>,
    pub(crate) lnbody: Vec<String>,
    pub(crate) lnbody_active: Vec<String>,
    pub(crate) lnactive: Vec<String>,
    pub(crate) hcnstart: Vec<String>,
    pub(crate) hcnend: Vec<String>,
    pub(crate) hcnbody: Vec<String>,
    pub(crate) hcnbody_active: Vec<String>,
    pub(crate) hcndamage: Vec<String>,
    pub(crate) hcnbody_miss: Vec<String>,
    pub(crate) hcnreactive: Vec<String>,
    pub(crate) hcnbody_reactive: Vec<String>,
    pub(crate) mine: Vec<String>,
    pub(crate) dst: Vec<AnimationDef>,
    pub(crate) size: Vec<f64>,
    pub(crate) group: Vec<DestinationDef>,
    pub(crate) bpm: Vec<DestinationDef>,
    pub(crate) stop: Vec<DestinationDef>,
    pub(crate) time: Vec<DestinationDef>,
}

#[derive(Debug, Clone)]
pub(crate) struct GaugeDef {
    pub(crate) id: String,
    pub(crate) nodes: Vec<String>,
    pub(crate) parts: i32,
    pub(crate) gauge_type: i32,
    pub(crate) range: i32,
    pub(crate) cycle: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct SongListDef {
    pub(crate) id: String,
    pub(crate) center: i32,
    pub(crate) listoff: Vec<DestinationDef>,
    pub(crate) liston: Vec<DestinationDef>,
    pub(crate) text: Vec<DestinationDef>,
    pub(crate) level: Vec<DestinationDef>,
    pub(crate) lamp: Vec<DestinationDef>,
    pub(crate) playerlamp: Vec<DestinationDef>,
    pub(crate) rivallamp: Vec<DestinationDef>,
    pub(crate) trophy: Vec<DestinationDef>,
    pub(crate) label: Vec<DestinationDef>,
    pub(crate) graph: Option<DestinationDef>,
}

#[derive(Debug, Clone)]
pub(crate) struct CustomTimerDef {
    pub(crate) id: i32,
    pub(crate) timer: Prop,
}

/// `destination` 원소의 `op` 배열 원소. 번호이거나 Lua 함수(BooleanProperty)다.
#[derive(Debug, Clone)]
pub(crate) enum OpEntry {
    Id(i32),
    Func(Function),
}

#[derive(Debug, Clone)]
pub(crate) struct DestinationDef {
    pub(crate) id: String,
    pub(crate) blend: i32,
    pub(crate) filter: i32,
    pub(crate) timer: Prop,
    pub(crate) loop_ms: i32,
    pub(crate) center: i32,
    pub(crate) offset: i32,
    pub(crate) offsets: Vec<i32>,
    pub(crate) stretch: i32,
    pub(crate) op: Vec<OpEntry>,
    pub(crate) draw: Prop,
    pub(crate) dst: Vec<AnimationDef>,
}

impl DestinationDef {
    pub(crate) fn read(table: &Table) -> Self {
        let op = table
            .table("op")
            .map(|ops| {
                ops.sequence_values::<Value>()
                    .filter_map(|value| match value {
                        Ok(Value::Integer(id)) => i32::try_from(id).ok().map(OpEntry::Id),
                        Ok(Value::Number(id)) => Some(OpEntry::Id(id as i32)),
                        Ok(Value::Function(function)) => Some(OpEntry::Func(function)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id: table.string_or_empty("id"),
            blend: table.int("blend"),
            filter: table.int("filter"),
            timer: table.prop("timer"),
            loop_ms: table.int("loop"),
            center: table.int("center"),
            offset: table.int("offset"),
            offsets: table.ints("offsets"),
            stretch: table.int_or("stretch", -1),
            op,
            draw: table.prop("draw"),
            dst: table.tables("dst").iter().map(AnimationDef::read).collect(),
        }
    }
}

/// 스킨 전체.
#[derive(Debug, Clone)]
pub(crate) struct SkinDoc {
    pub(crate) header: HeaderDoc,
    pub(crate) scene: SceneDoc,
    pub(crate) source: Vec<SourceDef>,
    pub(crate) font: Vec<FontDef>,
    pub(crate) image: Vec<ImageDef>,
    pub(crate) imageset: Vec<ImageSetDef>,
    pub(crate) value: Vec<ValueDef>,
    pub(crate) floatvalue: Vec<FloatValueDef>,
    pub(crate) text: Vec<TextDef>,
    pub(crate) slider: Vec<SliderDef>,
    pub(crate) graph: Vec<GraphDef>,
    pub(crate) gaugegraph: Vec<RawDef>,
    pub(crate) judgegraph: Vec<RawDef>,
    pub(crate) bpmgraph: Vec<RawDef>,
    pub(crate) hiterrorvisualizer: Vec<RawDef>,
    pub(crate) timingvisualizer: Vec<RawDef>,
    pub(crate) timingdistributiongraph: Vec<RawDef>,
    pub(crate) hidden_cover: Vec<CoverDef>,
    pub(crate) lift_cover: Vec<CoverDef>,
    pub(crate) judge: Vec<JudgeDef>,
    pub(crate) note: Option<NoteSetDef>,
    pub(crate) gauge: Option<GaugeDef>,
    pub(crate) bga: Option<String>,
    pub(crate) songlist: Option<SongListDef>,
    pub(crate) custom_timers: Vec<CustomTimerDef>,
    /// 이벤트는 실행하지 않는다. 경고용으로 수만 센다.
    pub(crate) custom_event_count: usize,
    pub(crate) destination: Vec<DestinationDef>,
    /// 변환이 아직 다루지 않는 루트 필드(경고용).
    pub(crate) unhandled_root_keys: Vec<String>,
}

const HANDLED_ROOT_KEYS: [&str; 46] = [
    "type",
    "name",
    "author",
    "w",
    "h",
    "fadeout",
    "input",
    "scene",
    "close",
    "loadend",
    "playstart",
    "judgetimer",
    "finishmargin",
    "category",
    "property",
    "filepath",
    "offset",
    "source",
    "font",
    "image",
    "imageset",
    "value",
    "floatvalue",
    "text",
    "slider",
    "graph",
    "gaugegraph",
    "judgegraph",
    "bpmgraph",
    "hiterrorvisualizer",
    "timingvisualizer",
    "timingdistributiongraph",
    "hiddenCover",
    "liftCover",
    "judge",
    "note",
    "gauge",
    "bga",
    "songlist",
    "customTimers",
    "customEvents",
    "destination",
    "number",
    "practice",
    "skinSelect",
    "pmchara",
];

fn destinations(table: &Table, key: &str) -> Vec<DestinationDef> {
    table.tables(key).iter().map(DestinationDef::read).collect()
}

fn raw_defs(table: &Table, key: &str) -> Vec<RawDef> {
    table
        .tables(key)
        .into_iter()
        .map(|table| RawDef {
            id: table.string_or_empty("id"),
            table,
        })
        .collect()
}

fn value_def(table: &Table) -> ValueDef {
    ValueDef {
        id: table.string_or_empty("id"),
        rect: SourceRect::read(table),
        align: table.int("align"),
        digit: table.int("digit"),
        padding: table.int("padding"),
        zeropadding: table.int("zeropadding"),
        space: table.int("space"),
        ref_id: table.int("ref"),
        value: table.prop("value"),
        offset_count: table.tables("offset").len(),
    }
}

fn cover_def(table: &Table, line_follows_lift_default: bool) -> CoverDef {
    CoverDef {
        id: table.string_or_empty("id"),
        rect: SourceRect::read(table),
        disappear_line: table.int_or("disapearLine", -1),
        line_follows_lift: table.bool_or("isDisapearLineLinkLift", line_follows_lift_default),
    }
}

impl SkinDoc {
    pub(crate) fn read(root: &Table) -> Self {
        let unhandled_root_keys = root
            .pairs::<Value, Value>()
            .filter_map(|pair| match pair {
                Ok((Value::String(key), _)) => Some(key.to_string_lossy()),
                _ => None,
            })
            .filter(|key| !HANDLED_ROOT_KEYS.contains(&key.as_str()))
            .collect();
        Self {
            header: HeaderDoc::read(root),
            scene: SceneDoc {
                fadeout: root.int("fadeout"),
                input: root.int("input"),
                scene: root.int("scene"),
                close: root.int("close"),
                loadend: root.int("loadend"),
                playstart: root.int("playstart"),
                judgetimer: root.int_or("judgetimer", 1),
                finishmargin: root.int("finishmargin"),
            },
            source: root
                .tables("source")
                .iter()
                .map(|source| SourceDef {
                    id: source.string_or_empty("id"),
                    path: source.string_or_empty("path"),
                })
                .collect(),
            font: root
                .tables("font")
                .iter()
                .map(|font| FontDef {
                    id: font.string_or_empty("id"),
                    path: font.string_or_empty("path"),
                })
                .collect(),
            image: root
                .tables("image")
                .iter()
                .map(|image| ImageDef {
                    id: image.string_or_empty("id"),
                    rect: SourceRect::read(image),
                    len: image.int("len"),
                    ref_id: image.int("ref"),
                    value: image.prop("value"),
                    has_act: !image.prop("act").is_none(),
                })
                .collect(),
            imageset: root
                .tables("imageset")
                .iter()
                .map(|set| ImageSetDef {
                    id: set.string_or_empty("id"),
                    ref_id: set.int("ref"),
                    value: set.prop("value"),
                    images: set.strings("images"),
                })
                .collect(),
            value: root.tables("value").iter().map(value_def).collect(),
            floatvalue: root
                .tables("floatvalue")
                .iter()
                .map(|value| FloatValueDef {
                    value_def: value_def(value),
                })
                .collect(),
            text: root
                .tables("text")
                .iter()
                .map(|text| TextDef {
                    id: text.string_or_empty("id"),
                    font: text.string_or_empty("font"),
                    align: text.int("align"),
                    ref_id: text.int("ref"),
                    value: text.prop("value"),
                    constant_text: text.string("constantText"),
                })
                .collect(),
            slider: root
                .tables("slider")
                .iter()
                .map(|slider| SliderDef {
                    id: slider.string_or_empty("id"),
                    rect: SourceRect::read(slider),
                    angle: slider.int("angle"),
                    range: slider.int("range"),
                    slider_type: slider.int("type"),
                    value: slider.prop("value"),
                    is_ref_num: slider.bool_or("isRefNum", false),
                    min: slider.int("min"),
                    max: slider.int("max"),
                })
                .collect(),
            graph: root
                .tables("graph")
                .iter()
                .map(|graph| GraphDef {
                    id: graph.string_or_empty("id"),
                    rect: SourceRect::read(graph),
                    angle: graph.int_or("angle", 1),
                    graph_type: graph.int("type"),
                    value: graph.prop("value"),
                    is_ref_num: graph.bool_or("isRefNum", false),
                })
                .collect(),
            gaugegraph: raw_defs(root, "gaugegraph"),
            judgegraph: raw_defs(root, "judgegraph"),
            bpmgraph: raw_defs(root, "bpmgraph"),
            hiterrorvisualizer: raw_defs(root, "hiterrorvisualizer"),
            timingvisualizer: raw_defs(root, "timingvisualizer"),
            timingdistributiongraph: raw_defs(root, "timingdistributiongraph"),
            hidden_cover: root
                .tables("hiddenCover")
                .iter()
                .map(|cover| cover_def(cover, true))
                .collect(),
            lift_cover: root
                .tables("liftCover")
                .iter()
                .map(|cover| cover_def(cover, false))
                .collect(),
            judge: root
                .tables("judge")
                .iter()
                .map(|judge| JudgeDef {
                    id: judge.string_or_empty("id"),
                    index: judge.int("index"),
                    images: destinations(judge, "images"),
                    numbers: destinations(judge, "numbers"),
                    shift: judge.bool_or("shift", false),
                })
                .collect(),
            note: root.table("note").map(|note| NoteSetDef {
                id: note.string_or_empty("id"),
                note: note.strings("note"),
                lnstart: note.strings("lnstart"),
                lnend: note.strings("lnend"),
                lnbody: note.strings("lnbody"),
                lnbody_active: note.strings("lnbodyActive"),
                lnactive: note.strings("lnactive"),
                hcnstart: note.strings("hcnstart"),
                hcnend: note.strings("hcnend"),
                hcnbody: note.strings("hcnbody"),
                hcnbody_active: note.strings("hcnbodyActive"),
                hcndamage: note.strings("hcndamage"),
                hcnbody_miss: note.strings("hcnbodyMiss"),
                hcnreactive: note.strings("hcnreactive"),
                hcnbody_reactive: note.strings("hcnbodyReactive"),
                mine: note.strings("mine"),
                dst: note.tables("dst").iter().map(AnimationDef::read).collect(),
                size: note.floats("size"),
                group: destinations(&note, "group"),
                bpm: destinations(&note, "bpm"),
                stop: destinations(&note, "stop"),
                time: destinations(&note, "time"),
            }),
            gauge: root.table("gauge").map(|gauge| GaugeDef {
                id: gauge.string_or_empty("id"),
                nodes: gauge.strings("nodes"),
                parts: gauge.int_or("parts", 50),
                gauge_type: gauge.int("type"),
                range: gauge.int_or("range", 3),
                cycle: gauge.int_or("cycle", 33),
            }),
            bga: root.table("bga").map(|bga| bga.string_or_empty("id")),
            songlist: root.table("songlist").map(|list| SongListDef {
                id: list.string_or_empty("id"),
                center: list.int("center"),
                listoff: destinations(&list, "listoff"),
                liston: destinations(&list, "liston"),
                text: destinations(&list, "text"),
                level: destinations(&list, "level"),
                lamp: destinations(&list, "lamp"),
                playerlamp: destinations(&list, "playerlamp"),
                rivallamp: destinations(&list, "rivallamp"),
                trophy: destinations(&list, "trophy"),
                label: destinations(&list, "label"),
                graph: list
                    .table("graph")
                    .map(|graph| DestinationDef::read(&graph)),
            }),
            custom_timers: root
                .tables("customTimers")
                .iter()
                .map(|timer| CustomTimerDef {
                    id: timer.int("id"),
                    timer: timer.prop("timer"),
                })
                .collect(),
            custom_event_count: root.tables("customEvents").len(),
            destination: destinations(root, "destination"),
            unhandled_root_keys,
        }
    }
}
