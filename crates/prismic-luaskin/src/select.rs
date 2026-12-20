//! 곡 선택 스킨 변환. 해석은 beatoraja `JsonSelectSkinObjectLoader`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSelectSkinObjectLoader.java

use std::sync::Arc;

use prismic_skin::{
    BAR_BODY_KIND_COUNT, BAR_LABEL_KIND_COUNT, BAR_LAMP_KIND_COUNT, BAR_LEVEL_KIND_COUNT,
    BAR_SLOT_COUNT, BAR_TITLE_KIND_COUNT, BPM_CHART_COLOR_COUNT, BarGraphKind, BarSkin, BarSlot,
    BpmChart, Destination, Element, GaugeChart, ImageSet, NoteChart, NoteChartKind, SceneTimes,
    SelectObject, SelectSkin, SkinImage, Source, SystemImage,
};

use crate::Loaded;
use crate::convert::{Converter, ImageObject, Target};
use crate::model::{DestinationDef, Fields, ImageSetDef, Prop, RawDef, SongListDef, ValueDef};

/// 곡 선택 화면은 고른 곡에 따라 스테이지파일·배경·배너를 모두 바꿔 그린다.
const SELECT_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

/// prismic `lamps`의 인덱스(LR2 클리어 램프 번호)에 해당하는 beatoraja 램프 번호. 앱이 LR2 번호로 램프를 고르므로
/// (`src/select_skin.rs` `bar_lamp`) beatoraja 번호를 쓰는 Lua 스킨의 부품을 이 표로 LR2 번호 자리에 옮긴다.
/// 값은 beatoraja `LR2SelectSkinLoader.lampg`의 각 줄 첫 원소다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SelectSkinLoader.java
const LR2_LAMP_TO_BEATORAJA: [usize; BAR_LAMP_KIND_COUNT] = [0, 1, 4, 5, 6, 7, 8, 9, 10, 2, 3];

/// `songlist.graph`의 `type`. -1은 램프 분포(11칸), 그 밖의 음수는 랭크 분포(28칸).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSelectSkinObjectLoader.java
const DISTRIBUTION_GRAPH_TYPE_LAMP: i32 = -1;

const BPM_CHART_DEFAULT_COLORS: [[u8; 3]; BPM_CHART_COLOR_COUNT] = [
    [0x00, 0xff, 0x00],
    [0x00, 0x00, 0xff],
    [0xff, 0x00, 0x00],
    [0xff, 0xff, 0x00],
    [0xff, 0x00, 0xff],
    [0x7f, 0x7f, 0x7f],
];
/// `bpmgraph` 필드 이름. 순서는 `BPM_CHART_COLOR_*`다.
const BPM_CHART_COLOR_KEYS: [&str; BPM_CHART_COLOR_COUNT] = [
    "mainBPMColor",
    "minBPMColor",
    "maxBPMColor",
    "otherBPMColor",
    "stopLineColor",
    "transitionLineColor",
];
const BPM_CHART_DEFAULT_LINE_WIDTH_PX: i32 = 2;
/// `gaugegraph`에는 선 굵기 필드가 없다.
const GAUGE_CHART_LINE_WIDTH_PX: i32 = 2;
const JUDGE_GRAPH_DEFAULT_DELAY_MS: i32 = 500;

pub(crate) fn convert(loaded: Loaded) -> SelectSkin {
    let mut converter = Converter::new(loaded, true, &SELECT_SYSTEM_IMAGES);
    crate::font::load_fonts(&mut converter);

    let destinations = converter.doc.destination.clone();
    let mut objects = Vec::with_capacity(destinations.len());
    let mut has_bars = false;
    for dst in &destinations {
        if let Some(object) = object_of(&mut converter, dst, &mut has_bars) {
            objects.push(object);
        }
    }
    let bar = converter
        .doc
        .songlist
        .clone()
        .map(|songlist| bar_skin(&mut converter, &songlist))
        .unwrap_or_default();
    converter.finish_warnings();

    let scene = converter.scene;
    SelectSkin {
        header: converter.header,
        scene_times: SceneTimes {
            start_input_ms: scene.input,
            fade_out_ms: scene.fadeout,
            close_ms: scene.close,
            scene_ms: scene.scene,
            ..SceneTimes::default()
        },
        images: converter.images,
        videos: converter.videos,
        system_images: converter.system_images,
        fonts: converter.fonts,
        objects,
        bar,
        offsets: converter.offsets,
    }
}

fn object_of(
    converter: &mut Converter,
    dst: &DestinationDef,
    has_bars: &mut bool,
) -> Option<SelectObject> {
    match converter.target(&dst.id) {
        Target::Builtin(id) => {
            let source = converter.builtin_source(id)?;
            converter.element(dst, source).map(SelectObject::Image)
        }
        Target::Image(index) => {
            let image = converter.doc.image[index].clone();
            Some(match converter.image(&image, dst)? {
                ImageObject::Plain(element) => SelectObject::Image(element),
                ImageObject::Indexed(indexed) => SelectObject::ImageIndex(indexed),
            })
        }
        Target::ImageSet(index) => {
            let set = converter.doc.imageset[index].clone();
            image_set(converter, &set, dst)
        }
        Target::Value(index) => {
            let value = converter.doc.value[index].clone();
            converter.number(&value, dst).map(SelectObject::Number)
        }
        Target::Text(index) => {
            let text = converter.doc.text[index].clone();
            converter.text(&text, dst).map(SelectObject::Text)
        }
        Target::Slider(index) => {
            let slider = converter.doc.slider[index].clone();
            converter.slider(&slider, dst).map(SelectObject::Slider)
        }
        Target::Graph(index) => {
            let graph = converter.doc.graph[index].clone();
            if graph.graph_type < 0 {
                // 분포 그래프는 `songlist.graph`가 가리킬 때만 의미가 있다(beatoraja도 바 안에서만 그린다).
                converter.mark_unsupported("distribution graph outside songlist");
                return None;
            }
            converter.bar_graph(&graph, dst).map(SelectObject::BarGraph)
        }
        Target::GaugeGraph(_) => gauge_chart(converter, dst),
        Target::JudgeGraph(index) => {
            let def = converter.doc.judgegraph[index].clone();
            note_chart(converter, &def, dst)
        }
        Target::BpmGraph(index) => {
            let def = converter.doc.bpmgraph[index].clone();
            bpm_chart(converter, &def, dst)
        }
        Target::SongList => {
            // 바 레이어는 한 번만 그린다. beatoraja도 `songlist`를 가리키는 첫 destination이 `SkinBar`가 된다.
            if std::mem::replace(has_bars, true) {
                converter.mark_unsupported("second songlist destination");
                return None;
            }
            Some(SelectObject::Bars)
        }
        Target::FloatValue(_) => {
            converter.mark_unsupported("floatvalue on music select");
            None
        }
        Target::HitErrorVisualizer(_) | Target::TimingVisualizer(_) => {
            converter.mark_unsupported("timing visualizer on music select");
            None
        }
        Target::TimingDistributionGraph(_) => {
            converter.mark_unsupported("timing distribution graph on music select");
            None
        }
        Target::Gauge
        | Target::Note
        | Target::Judge(_)
        | Target::HiddenCover(_)
        | Target::LiftCover(_)
        | Target::Bga => {
            converter.mark_unsupported("play-only part on music select");
            None
        }
        Target::Unknown => {
            converter.mark_unsupported("destination id that matches no definition");
            None
        }
    }
}

/// beatoraja `imageset`: 값(`ref`·`value`)이 고르는 image 하나를 그린다. 소스의 `timer`·`cycle`은 첫 image의 값이다
/// (`JsonSelectSkinObjectLoader`가 바 본문을 만들 때와 같은 규칙).
fn image_set(
    converter: &mut Converter,
    set: &ImageSetDef,
    dst: &DestinationDef,
) -> Option<SelectObject> {
    let mut sources = converter.image_set_sources(set);
    let first = *sources.first()?;
    for source in &mut sources {
        source.cycle_ms = first.cycle_ms;
        source.timer = first.timer;
    }
    let what = format!("imageset {}", set.id);
    let value_id = match converter.baker.number(&set.value, set.ref_id, &what) {
        crate::bake::NumberRef::Id(id) => id,
        crate::bake::NumberRef::Const(value) => {
            // 로드 때 값이 정해지면 그 image 하나만 그리면 된다.
            let source = *usize::try_from(value as i64)
                .ok()
                .and_then(|index| sources.get(index))
                .unwrap_or(&first);
            return converter.element(dst, source).map(SelectObject::Image);
        }
    };
    let element = converter.element(dst, first)?;
    Some(SelectObject::ImageSet(ImageSet {
        element,
        sources,
        value_id,
    }))
}

fn gauge_chart(converter: &mut Converter, dst: &DestinationDef) -> Option<SelectObject> {
    let white = converter.white_source();
    let element = converter.element(dst, white)?;
    Some(SelectObject::GaugeChart(GaugeChart {
        element,
        line_width_px: GAUGE_CHART_LINE_WIDTH_PX,
        delay_ms: 0,
    }))
}

fn note_chart(
    converter: &mut Converter,
    def: &RawDef,
    dst: &DestinationDef,
) -> Option<SelectObject> {
    let kind = match def.table.int("type") {
        0 => NoteChartKind::Notes,
        1 => NoteChartKind::Judge,
        2 => NoteChartKind::EarlyLate,
        _ => {
            converter.mark_unsupported("judgegraph type outside 0..=2");
            return None;
        }
    };
    let white = converter.white_source();
    let element = converter.element(dst, white)?;
    let table = &def.table;
    Some(SelectObject::NoteChart(NoteChart {
        element,
        kind,
        delay_ms: table.int_or("delay", JUDGE_GRAPH_DEFAULT_DELAY_MS),
        background_off: table.int("backTexOff") == 1,
        order_reverse: table.int("orderReverse") == 1,
        no_gap: table.int("noGap") == 1,
        no_gap_x: table.int("noGapX") == 1,
    }))
}

fn bpm_chart(
    converter: &mut Converter,
    def: &RawDef,
    dst: &DestinationDef,
) -> Option<SelectObject> {
    let white = converter.white_source();
    let element = converter.element(dst, white)?;
    let table = &def.table;
    let colors = std::array::from_fn(|index| {
        table
            .string(BPM_CHART_COLOR_KEYS[index])
            .and_then(|text| parse_hex_color(&text))
            .unwrap_or(BPM_CHART_DEFAULT_COLORS[index])
    });
    let line_width_px = table.int_or("lineWidth", BPM_CHART_DEFAULT_LINE_WIDTH_PX);
    Some(SelectObject::BpmChart(BpmChart {
        element,
        delay_ms: table.int("delay").max(0),
        line_width_px: if line_width_px > 0 {
            line_width_px
        } else {
            BPM_CHART_DEFAULT_LINE_WIDTH_PX
        },
        colors,
    }))
}

/// beatoraja `SkinBPMGraph.normalizeColorString`처럼 16진수가 아닌 글자를 버리고 앞 6자리를 RGB로 읽는다.
fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let digits: Vec<u8> = text
        .chars()
        .filter_map(|c| c.to_digit(16))
        .take(6)
        .map(|digit| digit as u8)
        .collect();
    let [r1, r0, g1, g0, b1, b0] = digits[..] else {
        return None;
    };
    Some([r1 << 4 | r0, g1 << 4 | g0, b1 << 4 | b0])
}

/// beatoraja `songlist`를 `BarSkin`으로.
///
/// 부품(제목, 레벨, 램프, 라벨, 분포 막대)의 좌표는 beatoraja에서 바 본문 왼쪽 아래 기준 오프셋이고
/// (`BarRenderer`가 `ba.x`, `ba.y` = 본문 왼쪽 아래를 `SkinObject.draw`의 offset으로 넘긴다), prismic은 본문 왼쪽 위
/// 기준이다. `Converter::keyframes`가 이미 `y = 스킨높이 - y - h`로 뒤집었으므로, 본문 높이 H를 써서
/// `H - y - h = (스킨높이 - y - h) + H - 스킨높이`로 옮긴다(`relocate`).
fn bar_skin(converter: &mut Converter, songlist: &SongListDef) -> BarSkin {
    let mut bar = BarSkin {
        center_slot: usize::try_from(songlist.center)
            .ok()
            .filter(|slot| *slot < BAR_SLOT_COUNT)
            .unwrap_or(0),
        ..BarSkin::default()
    };

    bar.bodies = bar_bodies(converter, songlist);
    for (slot, track) in bar.slots.iter_mut().enumerate() {
        *track = BarSlot {
            on: songlist
                .liston
                .get(slot)
                .and_then(|dst| converter.track(dst)),
            off: songlist
                .listoff
                .get(slot)
                .and_then(|dst| converter.track(dst)),
        };
    }
    let body_height = body_height(&bar);
    let dy = body_height - converter.skin_height;

    for (kind, dst) in songlist.text.iter().take(BAR_TITLE_KIND_COUNT).enumerate() {
        let Some(text) = converter.doc.text.iter().find(|t| t.id == dst.id).cloned() else {
            converter.mark_unsupported("songlist text that is not a text");
            continue;
        };
        if let Some(mut title) = converter.text(&text, dst) {
            // 바 제목은 곡마다 그리는 쪽이 문자열을 준다.
            title.text_id = 0;
            relocate(&mut title.track.keyframes, dy);
            bar.titles[kind] = Some(title);
        }
    }
    for (kind, dst) in songlist.level.iter().take(BAR_LEVEL_KIND_COUNT).enumerate() {
        let Some(value) = converter.value_def(&dst.id).cloned() else {
            converter.mark_unsupported("songlist level that is not a value");
            continue;
        };
        if let Some(mut level) = bar_level(converter, &value, dst) {
            relocate(&mut level.element.keyframes, dy);
            bar.levels[kind] = Some(level);
        }
    }
    bar.lamps = lamp_parts(converter, &songlist.lamp, dy);
    bar.player_lamps = lamp_parts(converter, &songlist.playerlamp, dy);
    for (kind, dst) in songlist.label.iter().take(BAR_LABEL_KIND_COUNT).enumerate() {
        bar.labels[kind] = part_image(converter, dst, dy);
    }
    if !songlist.rivallamp.is_empty() || !songlist.trophy.is_empty() {
        converter.mark_unsupported("songlist rivallamp/trophy");
    }
    if let Some(dst) = &songlist.graph {
        distribution_graph(converter, &mut bar, dst, dy);
    }
    bar
}

/// 바 본문 종류별 SRC. `imageset`의 j번째 image가 본문 종류 j(`BarRenderer`의 `ba.value`)다.
/// beatoraja는 칸마다 `liston[i].id`·`listoff[i].id`로 imageset을 따로 고르지만 prismic은 종류마다 SRC 하나이므로
/// 처음 찾은 imageset을 쓰고, 다른 imageset을 쓰는 칸은 센다.
fn bar_bodies(
    converter: &mut Converter,
    songlist: &SongListDef,
) -> [Option<Source>; BAR_BODY_KIND_COUNT] {
    let mut bodies = [None; BAR_BODY_KIND_COUNT];
    let mut chosen: Option<String> = None;
    for dst in songlist.liston.iter().chain(&songlist.listoff) {
        match &chosen {
            None => {
                if converter.doc.imageset.iter().any(|set| set.id == dst.id) {
                    chosen = Some(dst.id.clone());
                }
            }
            Some(id) if *id != dst.id => {
                converter.mark_unsupported("songlist slot with a different bar imageset");
            }
            Some(_) => {}
        }
    }
    let Some(set) =
        chosen.and_then(|id| converter.doc.imageset.iter().find(|s| s.id == id).cloned())
    else {
        return bodies;
    };
    let mut timing: Option<(i32, i32)> = None;
    for (kind, id) in set.images.iter().take(BAR_BODY_KIND_COUNT).enumerate() {
        let Some(image) = converter.image_def(id).cloned() else {
            converter.mark_unsupported("bar imageset entry that is not an image");
            continue;
        };
        let Some(mut source) = converter.source(&image.rect, &format!("bar imageset {}", set.id))
        else {
            continue;
        };
        let (cycle_ms, timer) = *timing.get_or_insert((source.cycle_ms, source.timer));
        source.cycle_ms = cycle_ms;
        source.timer = timer;
        bodies[kind] = Some(source);
    }
    bodies
}

/// 부품 좌표를 옮길 기준인 바 본문 높이. 선택한 칸의 본문, 없으면 처음 있는 본문의 첫 키프레임 높이다.
fn body_height(bar: &BarSkin) -> i32 {
    let first_height = |slot: &BarSlot| {
        [&slot.on, &slot.off]
            .into_iter()
            .flatten()
            .find_map(|track| track.keyframes.first().map(|keyframe| keyframe.h))
    };
    bar.slots
        .get(bar.center_slot)
        .and_then(first_height)
        .or_else(|| bar.slots.iter().find_map(first_height))
        .unwrap_or(0)
}

fn relocate(keyframes: &mut [Destination], dy: i32) {
    for keyframe in keyframes {
        keyframe.y += dy;
    }
}

fn part_image(converter: &mut Converter, dst: &DestinationDef, dy: i32) -> Option<Element> {
    let Some(image) = converter.image_def(&dst.id).cloned() else {
        converter.mark_unsupported("songlist part that is not an image");
        return None;
    };
    let mut element = match converter.image(&image, dst)? {
        ImageObject::Plain(element) => element,
        ImageObject::Indexed(indexed) => indexed.element,
    };
    relocate(&mut element.keyframes, dy);
    Some(element)
}

/// `lamp`·`playerlamp` 배열(beatoraja 램프 번호 순서)을 LR2 램프 번호 자리로 옮긴다.
fn lamp_parts(
    converter: &mut Converter,
    parts: &[DestinationDef],
    dy: i32,
) -> [Option<Element>; BAR_LAMP_KIND_COUNT] {
    let mut by_beatoraja: Vec<Option<Element>> = parts
        .iter()
        .take(BAR_LAMP_KIND_COUNT)
        .map(|dst| part_image(converter, dst, dy))
        .collect();
    std::array::from_fn(|lr2| {
        by_beatoraja
            .get_mut(LR2_LAMP_TO_BEATORAJA[lr2])
            .and_then(Option::take)
    })
}

fn bar_level(
    converter: &mut Converter,
    value: &ValueDef,
    dst: &DestinationDef,
) -> Option<prismic_skin::NumberElement> {
    // 바 레벨의 값은 곡마다 그리는 쪽이 준다. `ref`(96 등)는 선택한 곡의 레벨이라 쓰지 않는다.
    let fixed = ValueDef {
        value: Prop::None,
        ref_id: 0,
        ..value.clone()
    };
    let mut level = converter.number(&fixed, dst)?;
    level.value_id = 0;
    Some(level)
}

/// `songlist.graph`. type -1은 램프 분포, 그 밖의 음수는 랭크 분포다.
fn distribution_graph(converter: &mut Converter, bar: &mut BarSkin, dst: &DestinationDef, dy: i32) {
    let Some(graph) = converter
        .doc
        .graph
        .iter()
        .find(|graph| graph.id == dst.id && graph.graph_type < 0)
        .cloned()
    else {
        converter.mark_unsupported("songlist graph that is not a distribution graph");
        return;
    };
    let kind = if graph.graph_type == DISTRIBUTION_GRAPH_TYPE_LAMP {
        BarGraphKind::Lamp
    } else {
        BarGraphKind::Rank
    };
    let Some(source) = converter.source(&graph.rect, &format!("graph {}", graph.id)) else {
        return;
    };
    let source = match kind {
        BarGraphKind::Lamp => lamp_graph_in_lr2_order(converter, source),
        BarGraphKind::Rank => source,
    };
    if let Some(mut element) = converter.element(dst, source) {
        relocate(&mut element.keyframes, dy);
        bar.graph = Some(element);
        bar.graph_kind = kind;
    }
}

/// 램프 분포 SRC의 칸을 beatoraja 램프 번호 순서에서 LR2 램프 번호 순서로 바꾼 이미지를 만든다.
/// 앱이 분포를 LR2 번호로 세므로(`Folder::lamp_counts`) 칸 순서가 beatoraja 번호인 SRC를 그대로 쓰면 색이 어긋난다.
/// 칸 수가 11의 배수가 아니면 순서를 알 수 없어 그대로 둔다.
fn lamp_graph_in_lr2_order(converter: &mut Converter, source: Source) -> Source {
    let kinds = BAR_LAMP_KIND_COUNT as i32;
    let cells = source.div_x * source.div_y;
    let (div_x, div_y) = (source.div_x as usize, source.div_y as usize);
    if cells <= 0 || cells % kinds != 0 || source.w <= 0 || source.h <= 0 {
        converter.mark_unsupported("lamp distribution graph with unexpected cell count");
        return source;
    }
    let Some(Some(image)) = converter.images.get(source.image) else {
        return source;
    };
    let (cell_w, cell_h) = (source.w as usize / div_x, source.h as usize / div_y);
    let (width, height) = (cell_w * div_x, cell_h * div_y);
    let image_width = image.width as usize;
    let image_height = image.height as usize;
    let (source_x, source_y) = (source.x.max(0) as usize, source.y.max(0) as usize);
    if cell_w == 0
        || cell_h == 0
        || source_x + width > image_width
        || source_y + height > image_height
    {
        return source;
    }
    let mut rgba = vec![0u8; width * height * 4];
    let cell_origin = |cell: usize| ((cell / div_x) * cell_h, (cell % div_x) * cell_w);
    for cell in 0..cells as usize {
        let (frame, lr2_kind) = (cell / BAR_LAMP_KIND_COUNT, cell % BAR_LAMP_KIND_COUNT);
        let from = frame * BAR_LAMP_KIND_COUNT + LR2_LAMP_TO_BEATORAJA[lr2_kind];
        let (to_row, to_col) = cell_origin(cell);
        let (from_row, from_col) = cell_origin(from);
        for row in 0..cell_h {
            let from_start = ((source_y + from_row + row) * image_width + source_x + from_col) * 4;
            let to_start = ((to_row + row) * width + to_col) * 4;
            rgba[to_start..to_start + cell_w * 4]
                .copy_from_slice(&image.rgba[from_start..from_start + cell_w * 4]);
        }
    }
    let index = converter.images.len();
    converter.images.push(Some(SkinImage {
        width: width as u32,
        height: height as u32,
        rgba: Arc::new(rgba),
    }));
    converter.image_paths.push(None);
    Source {
        image: index,
        x: 0,
        y: 0,
        w: width as i32,
        h: height as i32,
        ..source
    }
}

#[cfg(test)]
mod tests {
    use prismic_skin::SkinSettings;

    use super::*;

    fn modern_chic_select() -> Option<SelectSkin> {
        let dir = crate::tests::modern_chic()?;
        Some(
            crate::load_select_skin(&dir.join("musicselect.luaskin"), &SkinSettings::default())
                .unwrap(),
        )
    }

    #[test]
    fn converts_modern_chic_music_select() {
        let Some(skin) = modern_chic_select() else {
            return;
        };
        let bars = skin
            .objects
            .iter()
            .filter(|object| matches!(object, SelectObject::Bars))
            .count();
        assert_eq!(bars, 1);
        assert!(skin.objects.len() > 50, "{} objects", skin.objects.len());

        let bar = &skin.bar;
        assert_eq!(bar.center_slot, 8);
        let on = bar.slots.iter().filter(|slot| slot.on.is_some()).count();
        let off = bar.slots.iter().filter(|slot| slot.off.is_some()).count();
        assert_eq!((on, off), (17, 17));
        assert!(bar.bodies[0].is_some() && bar.bodies[1].is_some());
        assert_eq!(bar.bodies.iter().flatten().count(), 7);
        assert!(bar.titles.iter().all(Option::is_some));
        assert!(bar.levels.iter().filter(|level| level.is_some()).count() == 6);
        assert!(bar.lamps.iter().all(Option::is_some));
        assert!(bar.player_lamps.iter().all(Option::is_some));
        assert!(bar.labels.iter().all(Option::is_some));
        assert!(bar.graph.is_some());
        assert_eq!(bar.graph_kind, BarGraphKind::Lamp);
    }

    #[test]
    fn bar_parts_are_relative_to_the_body_top() {
        let Some(skin) = modern_chic_select() else {
            return;
        };
        let bar = &skin.bar;
        let body = bar.slots[bar.center_slot].on.as_ref().unwrap().keyframes[0];
        assert_eq!(body.h, 70);
        // 곡 선택 스킨 높이 1080, 제목 y 15·h 35는 본문(h 70) 위에서 70 - 15 - 35 = 20 아래에 놓인다.
        let title = bar.titles[0].as_ref().unwrap().track.keyframes[0];
        assert_eq!((title.x, title.y, title.h), (130, 20, 35));
        for part in bar
            .lamps
            .iter()
            .flatten()
            .chain(bar.labels.iter().flatten())
        {
            let keyframe = part.keyframes[0];
            assert!(keyframe.y > -100 && keyframe.y < 100, "{keyframe:?}");
        }
        let lamp = bar.lamps[0].as_ref().unwrap().keyframes[0];
        // y -7, h 84 → 70 - (-7) - 84 = -7
        assert_eq!((lamp.x, lamp.y, lamp.h), (-8, -7, 84));
    }

    #[test]
    fn lamp_parts_use_lr2_lamp_numbers() {
        let Some(skin) = modern_chic_select() else {
            return;
        };
        // LR2 번호 3(NORMAL)은 beatoraja 5번 램프(lamp-normal, 소스 y 828)다.
        let normal = skin.bar.lamps[3].as_ref().unwrap().source;
        assert_eq!(normal.y, 828);
        let full_combo = skin.bar.lamps[6].as_ref().unwrap().source;
        assert_eq!(full_combo.y, 1080);
    }
}
