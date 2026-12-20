//! 7K 플레이 스킨 변환. 해석은 beatoraja `JsonPlaySkinObjectLoader`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonPlaySkinObjectLoader.java

use prismic_skin::{
    BPM_CHART_COLOR_COUNT, BgaArea, BpmChart, ComboNumber, Element, GrooveGauge, HiddenCover,
    JUDGMENT_KIND_COUNT, LANE_COUNT, LaneSprites, NoteChart, NoteChartKind, NowJudge, NumberAlign,
    OFFSET_HIDDEN_COVER, OFFSET_LIFT, PlaySkin, SceneTimes, SkinObject, Source, SystemImage,
    TIMING_COLOR_COUNT, TimingChart,
};

use crate::Loaded;
use crate::bake::Condition;
use crate::convert::{Converter, ImageObject, Target};
use crate::model::{
    CoverDef, DestinationDef, Fields, GaugeDef, JudgeDef, NoteSetDef, RawDef, ValueDef,
};

/// 플레이 화면은 곡이 정해진 뒤 그리므로 곡마다 바뀌는 시스템 이미지를 모두 쓸 수 있다(LR2 경로와 같다).
const PLAY_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

/// beatoraja 7K 레인 순서는 1~7번 건반 다음이 스크래치다(`Mode.BEAT_7K`의 scratchKey = 7).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/model/Mode.java
const SKIN_SCRATCH_LANE: usize = 7;

/// beatoraja `SkinGauge`의 게이지 종류 하나가 쓰는 칸 수와, IIDX NORMAL 게이지(종류 번호 2)의 첫 칸.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/SkinGauge.java
const GAUGE_CELLS_PER_TYPE: usize = 6;
const NORMAL_GAUGE_FIRST_CELL: usize = 2 * GAUGE_CELLS_PER_TYPE;
/// `SkinGauge` 애니메이션 번호 3(깜빡임)만 빛나는 칸(4·5번)을 쓴다.
const GAUGE_FLICKER_ANIMATION: i32 = 3;
/// 깜빡임이 아닌 게이지는 켜짐·꺼짐 × 클리어선 위·아래 4칸만 쓴다. prismic 렌더러의 LR2 `#SRC_GROOVEGAUGE` 칸 배치와 같다.
const GAUGE_BASIC_CELLS: usize = 4;

/// beatoraja `JsonSkin.TimingVisualizer` 기본값.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSkin.java
const TIMING_DEFAULT_COLORS: [(&str, &str); TIMING_COLOR_COUNT] = [
    ("lineColor", "00FF00FF"),
    ("centerColor", "FFFFFFFF"),
    ("PGColor", "000088FF"),
    ("GRColor", "008800FF"),
    ("GDColor", "888800FF"),
    ("BDColor", "880000FF"),
    ("PRColor", "000000FF"),
];
const TIMING_POOR_COLOR: usize = 6;
const TIMING_MAX_LINE_WIDTH_PX: i32 = 4;
/// beatoraja `SkinTimingVisualizer.colorStringValidation`이 잘못된 색을 바꾸는 값(불투명 빨강).
const TIMING_INVALID_COLOR: [u8; 4] = [0xff, 0x00, 0x00, 0xff];

/// beatoraja `JsonSkin.BPMGraph`·`SkinBPMGraph` 기본값. 순서는 `BPM_CHART_COLOR_*`다.
const BPM_GRAPH_DEFAULT_COLORS: [(&str, [u8; 3]); BPM_CHART_COLOR_COUNT] = [
    ("mainBPMColor", [0x00, 0xff, 0x00]),
    ("minBPMColor", [0x00, 0x00, 0xff]),
    ("maxBPMColor", [0xff, 0x00, 0x00]),
    ("otherBPMColor", [0xff, 0xff, 0x00]),
    ("stopLineColor", [0xff, 0x00, 0xff]),
    ("transitionLineColor", [0x7f, 0x7f, 0x7f]),
];
const BPM_GRAPH_DEFAULT_LINE_WIDTH_PX: i32 = 2;
/// beatoraja `JsonSkin.JudgeGraph.delay` 기본값.
const JUDGE_GRAPH_DEFAULT_DELAY_MS: i32 = 500;

pub(crate) fn convert(loaded: Loaded) -> PlaySkin {
    let mut converter = Converter::new(loaded, false, &PLAY_SYSTEM_IMAGES);
    crate::font::load_fonts(&mut converter);
    let mut builder = Builder::default();
    let destinations = std::mem::take(&mut converter.doc.destination);
    for dst in &destinations {
        builder.add(&mut converter, dst);
    }
    converter.finish_warnings();

    let scene = converter.scene;
    let Converter {
        header,
        offsets,
        images,
        image_paths,
        fonts,
        system_images,
        ..
    } = converter;
    PlaySkin {
        header,
        scene_times: SceneTimes {
            start_input_ms: scene.input,
            // beatoraja 스킨에는 LOADSTART에 해당하는 값이 없다.
            load_start_ms: 0,
            load_end_ms: scene.loadend,
            play_start_ms: scene.playstart,
            fade_out_ms: scene.fadeout,
            close_ms: scene.close,
            finish_margin_ms: scene.finishmargin,
            scene_ms: scene.scene,
        },
        images,
        image_paths,
        objects: builder.objects,
        lanes: builder.lanes,
        bar_line: builder.bar_line,
        bpm_line: builder.bpm_line,
        stop_line: builder.stop_line,
        note_offset_ids: builder.note_offset_ids,
        judge_timer: scene.judgetimer,
        offsets,
        fonts,
        system_images,
    }
}

#[derive(Default)]
struct Builder {
    objects: Vec<SkinObject>,
    lanes: [LaneSprites; LANE_COUNT],
    bar_line: Option<Element>,
    bpm_line: Option<Element>,
    stop_line: Option<Element>,
    note_offset_ids: Vec<i32>,
}

impl Builder {
    fn add(&mut self, converter: &mut Converter, dst: &DestinationDef) {
        let object = match converter.target(&dst.id) {
            Target::Builtin(id) => converter
                .builtin_source(id)
                .and_then(|source| converter.element(dst, source))
                .map(SkinObject::Image),
            Target::Image(index) => {
                let image = converter.doc.image[index].clone();
                converter.image(&image, dst).map(|object| match object {
                    ImageObject::Plain(element) => SkinObject::Image(element),
                    ImageObject::Indexed(index) => SkinObject::ImageIndex(index),
                })
            }
            Target::Value(index) => {
                let value = converter.doc.value[index].clone();
                converter.number(&value, dst).map(SkinObject::Number)
            }
            Target::Text(index) => {
                let text = converter.doc.text[index].clone();
                converter.text(&text, dst).map(SkinObject::Text)
            }
            Target::Slider(index) => {
                let slider = converter.doc.slider[index].clone();
                converter.slider(&slider, dst).map(SkinObject::Slider)
            }
            Target::Graph(index) => {
                let graph = converter.doc.graph[index].clone();
                // type < 0은 곡 선택 화면의 분포 그래프다(beatoraja `JsonSkinObjectLoader` graph).
                if graph.graph_type < 0 && graph.value.is_none() {
                    converter.mark_unsupported("distribution graph on play screen");
                    None
                } else {
                    converter.bar_graph(&graph, dst).map(SkinObject::BarGraph)
                }
            }
            Target::JudgeGraph(index) => {
                let def = converter.doc.judgegraph[index].clone();
                note_chart(converter, &def, dst).map(SkinObject::NoteChart)
            }
            Target::BpmGraph(index) => {
                let def = converter.doc.bpmgraph[index].clone();
                bpm_chart(converter, &def, dst).map(SkinObject::BpmChart)
            }
            Target::TimingVisualizer(index) => {
                let def = converter.doc.timingvisualizer[index].clone();
                timing_chart(converter, &def, dst).map(SkinObject::TimingChart)
            }
            Target::Gauge => converter
                .doc
                .gauge
                .clone()
                .and_then(|gauge| groove_gauge(converter, &gauge, dst))
                .map(SkinObject::GrooveGauge),
            Target::Note => {
                self.add_notes(converter, dst);
                None
            }
            Target::Judge(index) => {
                let judge = converter.doc.judge[index].clone();
                now_judge(converter, &judge, dst).map(|judge| SkinObject::NowJudge(Box::new(judge)))
            }
            Target::HiddenCover(index) => {
                let cover = converter.doc.hidden_cover[index].clone();
                hidden_cover(converter, &cover, dst, true).map(SkinObject::Hidden)
            }
            Target::LiftCover(index) => {
                let cover = converter.doc.lift_cover[index].clone();
                hidden_cover(converter, &cover, dst, false).map(SkinObject::Hidden)
            }
            Target::Bga => converter.track(dst).map(|track| {
                SkinObject::Bga(BgaArea {
                    keyframes: track.keyframes,
                    draw_ops: track.draw_ops,
                    draw_table: track.draw_table,
                    offset_ids: track.offset_ids,
                })
            }),
            Target::ImageSet(_) => unsupported(converter, "imageset on play screen"),
            Target::FloatValue(_) => unsupported(converter, "floatvalue"),
            Target::GaugeGraph(_) => unsupported(converter, "gaugegraph on play screen"),
            Target::HitErrorVisualizer(_) => unsupported(converter, "hiterrorvisualizer"),
            Target::TimingDistributionGraph(_) => {
                unsupported(converter, "timingdistributiongraph on play screen")
            }
            Target::SongList => unsupported(converter, "songlist on play screen"),
            Target::Unknown => unsupported(converter, "destination id with no definition"),
        };
        if let Some(object) = object {
            self.objects.push(object);
        }
    }

    /// beatoraja는 note destination을 만날 때 레인 그림과 마디선을 만든다. prismic의 노트 레이어는 하나라서
    /// 두 번째 note destination은 무시한다.
    fn add_notes(&mut self, converter: &mut Converter, dst: &DestinationDef) {
        if self.objects.contains(&SkinObject::Notes) {
            converter.mark_unsupported("second note destination");
            return;
        }
        let Some(note) = converter.doc.note.clone() else {
            return;
        };
        self.objects.push(SkinObject::Notes);
        self.note_offset_ids = Converter::offset_ids(dst);
        self.lanes = lane_sprites(converter, &note);
        self.bar_line = line_element(converter, &note.group, "bar line");
        self.bpm_line = line_element(converter, &note.bpm, "bpm line");
        self.stop_line = line_element(converter, &note.stop, "stop line");
        if !note.time.is_empty() {
            converter.mark_unsupported("note time line");
        }
    }
}

fn unsupported(converter: &mut Converter, feature: &str) -> Option<SkinObject> {
    converter.mark_unsupported(feature);
    None
}

/// beatoraja 레인 번호(0~6 건반, 7 스크래치) → prismic 레인 번호(0 스크래치, 1~7 건반).
fn prismic_lane(skin_lane: usize) -> Option<usize> {
    match skin_lane {
        SKIN_SCRATCH_LANE => Some(0),
        key if key < SKIN_SCRATCH_LANE => Some(key + 1),
        _ => None,
    }
}

fn lane_sprites(converter: &mut Converter, note: &NoteSetDef) -> [LaneSprites; LANE_COUNT] {
    let mut lanes: [LaneSprites; LANE_COUNT] = Default::default();
    // 몸통 이름은 두 체계가 있다. `lnbodyActive`가 있으면 `lnbody`가 비활성 몸통이고, 없으면 `lnbody`가 누르는 동안의
    // 몸통, `lnactive`가 비활성 몸통이다(beatoraja `JsonPlaySkinObjectLoader`의 lns[2]·lns[3]).
    let (ln_active, ln_inactive) = if note.lnbody_active.is_empty() {
        (&note.lnbody, &note.lnactive)
    } else {
        (&note.lnbody_active, &note.lnbody)
    };
    let (hcn_body, hcn_damage, hcn_reactive) = if note.hcnbody_active.is_empty() {
        (&note.hcnbody, &note.hcndamage, &note.hcnreactive)
    } else {
        (
            &note.hcnbody_active,
            &note.hcnbody_miss,
            &note.hcnbody_reactive,
        )
    };
    for (skin_lane, area) in note.dst.iter().enumerate() {
        let Some(lane) = prismic_lane(skin_lane) else {
            converter.mark_unsupported("note lane outside 7K SP");
            continue;
        };
        let mut source = |ids: &[String]| note_source(converter, ids, skin_lane);
        let sprites = LaneSprites {
            note: source(&note.note),
            mine: source(&note.mine),
            ln_start: source(&note.lnstart),
            ln_end: source(&note.lnend),
            ln_body_active: source(ln_active),
            ln_body_inactive: source(ln_inactive),
            hcn_start: source(&note.hcnstart),
            hcn_end: source(&note.hcnend),
            hcn_body: source(hcn_body),
            hcn_damage: source(hcn_damage),
            hcn_reactive: source(hcn_reactive),
            note_area: None,
            lane_length: None,
        };
        // 노트 높이는 `size`가 있으면 그 값, 없으면 노트 그림 한 칸 높이다(beatoraja `JsonPlaySkinObjectLoader`의 scale).
        let note_height = match note.size.get(skin_lane) {
            Some(size) => Some(size.round() as i32),
            None => sprites.note.map(|source| source.h / source.div_y.max(1)),
        };
        let Some(note_height) = note_height else {
            converter.mark_unsupported("note lane without note image or size");
            lanes[lane] = sprites;
            continue;
        };
        // beatoraja 레인 영역은 아래 변이 판정선이고 높이가 레인 길이다. prismic `note_area`는 LR2 `#DST_NOTE`처럼
        // 바닥이 판정선에 닿은 노트 한 개의 자리이므로, 판정선(뒤집은 영역의 아래 변) 위에 노트 높이만큼 놓는다.
        let lane_rect = converter.rect(area);
        let judge_line_y = lane_rect.y + lane_rect.h;
        lanes[lane] = LaneSprites {
            note_area: Some(prismic_skin::Destination {
                y: judge_line_y - note_height,
                h: note_height,
                ..lane_rect
            }),
            lane_length: Some(lane_rect.h),
            ..sprites
        };
    }
    lanes
}

fn note_source(converter: &mut Converter, ids: &[String], skin_lane: usize) -> Option<Source> {
    let id = ids.get(skin_lane)?;
    let Some(image) = converter.image_def(id).cloned() else {
        converter.mark_unsupported("note image id with no image definition");
        return None;
    };
    converter.source(&image.rect, &format!("note image {id}"))
}

/// 1P 선(`dsts[0]`). beatoraja는 선 destination의 id를 `image`에서만 찾는다.
/// 선 하나의 자리는 판정선에 놓인 선이고, 그릴 때 노트처럼 위로 옮긴다(`LaneRenderer`의 `line.draw(..., y - hl)`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/LaneRenderer.java
fn line_element(converter: &mut Converter, dsts: &[DestinationDef], what: &str) -> Option<Element> {
    let dst = dsts.first()?;
    if dsts.len() > 1 {
        converter.mark_unsupported(&format!("{what} for 2P"));
    }
    let Some(image) = converter.image_def(&dst.id).cloned() else {
        converter.mark_unsupported(&format!("{what} id with no image definition"));
        return None;
    };
    let source = converter.source(&image.rect, what)?;
    converter.element(dst, source)
}

/// beatoraja `SkinHidden`. 오프셋은 `JsonPlaySkinObjectLoader`처럼 destination 오프셋 뒤에 LIFT(덮개가 HIDDEN이면
/// HIDDEN_COVER도)를 붙인다. 사라지는 선은 beatoraja 좌표(아래가 0)라 위에서 잰 y로 뒤집는다.
fn hidden_cover(
    converter: &mut Converter,
    cover: &CoverDef,
    dst: &DestinationDef,
    follows_hidden_cover: bool,
) -> Option<HiddenCover> {
    let what = format!("cover {}", cover.id);
    let source = converter.source(&cover.rect, &what)?;
    let mut element = converter.element(dst, source)?;
    let mut push_offset = |id: i32| {
        if !element.offset_ids.contains(&id) {
            element.offset_ids.push(id);
        }
    };
    push_offset(OFFSET_LIFT);
    if follows_hidden_cover {
        push_offset(OFFSET_HIDDEN_COVER);
    }
    Some(HiddenCover {
        element,
        // beatoraja는 0도 유효한 선으로 본다(`disapearLine >= 0`). LR2 경로는 0을 "선 없음"으로 읽는다.
        disappear_line_y: (cover.disappear_line >= 0)
            .then(|| converter.skin_height - cover.disappear_line),
        line_follows_lift: cover.line_follows_lift,
        follows_hidden_cover,
    })
}

/// beatoraja `SkinGauge`는 게이지 종류 6개 × 6칸(36칸) 표를 `nodes`로 채우고, prismic은 IIDX NORMAL만 그린다.
/// prismic 렌더러는 LR2 `#SRC_GROOVEGAUGE`처럼 한 이미지의 규칙적인 칸(켜진 위·아래, 꺼진 위·아래, 빛나는 위·아래)을
/// 쓰므로, NORMAL 칸의 그림이 한 텍스처에 격자로 놓여 있을 때만 그 격자를 `Source` 하나로 묶는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSkinObjectLoader.java
fn groove_gauge(
    converter: &mut Converter,
    gauge: &GaugeDef,
    dst: &DestinationDef,
) -> Option<GrooveGauge> {
    let Some(node_of_cell) = normal_gauge_nodes(gauge.nodes.len()) else {
        converter.mark_unsupported("gauge nodes count other than 4, 8, 12, 36");
        return None;
    };
    let mut cells = Vec::with_capacity(GAUGE_CELLS_PER_TYPE);
    for node in node_of_cell {
        let id = &gauge.nodes[node];
        let Some(image) = converter.image_def(id).cloned() else {
            converter.mark_unsupported("gauge node with no image definition");
            return None;
        };
        cells.push(converter.source(&image.rect, &format!("gauge node {id}"))?);
    }
    let wanted = if gauge.gauge_type == GAUGE_FLICKER_ANIMATION {
        GAUGE_CELLS_PER_TYPE
    } else {
        GAUGE_BASIC_CELLS
    };
    // 빛나는 칸이 격자에 맞지 않으면 기본 4칸으로 그린다. 렌더러는 빛나는 칸 자리에 켜진 칸을 쓴다.
    let source = grid_source(&cells[..wanted]).or_else(|| grid_source(&cells[..GAUGE_BASIC_CELLS]));
    let Some(source) = source else {
        converter.mark_unsupported("gauge nodes not laid out on one texture grid");
        return None;
    };
    let element = converter.element(dst, source)?;
    Some(GrooveGauge {
        element,
        ex: false,
        // 0이면 렌더러가 DST 폭·높이를 그대로 쓴다(LR2 `#SRC_GROOVEGAUGE`의 add_x·add_y가 없는 경우).
        add_x: 0,
        add_y: 0,
        parts: gauge.parts,
        anim_type: gauge.gauge_type,
        anim_range: gauge.range,
        anim_cycle_ms: gauge.cycle,
    })
}

/// NORMAL 게이지 6칸(36칸 표의 12~17번)이 쓰는 `nodes` 번호. beatoraja `JsonSkinObjectLoader`의 indexmap을
/// NORMAL 칸에 대해서만 거꾸로 본 것이다.
fn normal_gauge_nodes(node_count: usize) -> Option<[usize; GAUGE_CELLS_PER_TYPE]> {
    match node_count {
        4 | 8 => Some([0, 1, 2, 3, 0, 1]),
        12 => Some([0, 1, 2, 3, 8, 9]),
        36 => Some(std::array::from_fn(|cell| NORMAL_GAUGE_FIRST_CELL + cell)),
        _ => None,
    }
}

/// 칸 그림들이 같은 이미지에 왼쪽 위부터 행 우선으로 같은 크기 격자로 놓여 있으면 그 격자 전체를 가리키는 `Source`.
/// 각 그림이 여러 칸으로 나뉘어 있으면 첫 칸만 본다(beatoraja `SkinGauge`는 타이머 0·주기 0이라 첫 칸만 그린다).
fn grid_source(cells: &[Source]) -> Option<Source> {
    let first = cells.first()?;
    let cell_w = first.w / first.div_x.max(1);
    let cell_h = first.h / first.div_y.max(1);
    let count = i32::try_from(cells.len()).ok()?;
    (1..=count)
        .filter(|columns| count % columns == 0)
        .find_map(|columns| {
            let fits = cells.iter().zip(0..).all(|(cell, index)| {
                cell.image == first.image
                    && cell.w / cell.div_x.max(1) == cell_w
                    && cell.h / cell.div_y.max(1) == cell_h
                    && cell.x == first.x + (index % columns) * cell_w
                    && cell.y == first.y + (index / columns) * cell_h
            });
            fits.then(|| Source {
                image: first.image,
                x: first.x,
                y: first.y,
                w: cell_w * columns,
                h: cell_h * (count / columns),
                div_x: columns,
                div_y: count / columns,
                cycle_ms: 0,
                timer: 0,
                ops: [0; 3],
            })
        })
}

/// beatoraja `SkinJudge`. `images[i]`·`numbers[i]`의 i는 PGREAT, GREAT, GOOD, BAD, POOR, 空POOR 순서이고
/// prismic `NowJudge` 인덱스와 같다. 7번째(게이지 최대일 때의 PGREAT)는 그리지 않는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/SkinJudge.java
fn now_judge(
    converter: &mut Converter,
    judge: &JudgeDef,
    dst: &DestinationDef,
) -> Option<NowJudge> {
    if judge.index != 0 {
        converter.mark_unsupported("judge for player other than 1P");
        return None;
    }
    let what = format!("judge {}", judge.id);
    // judge destination 자체의 조건은 판정 문자·콤보 전체에 걸린다(beatoraja는 `SkinJudge` 오브젝트에 건다).
    let (_, timer_condition) = converter.baker.timer_with_condition(&dst.timer, &what);
    let condition = converter
        .baker
        .condition(&dst.op, &dst.draw, timer_condition, &what)?;
    if judge.images.len() > JUDGMENT_KIND_COUNT {
        converter.mark_unsupported("judge image for PGREAT at max gauge");
    }
    let mut now_judge = NowJudge {
        shift_by_combo: judge.shift,
        ..NowJudge::default()
    };
    for (kind, image_dst) in judge.images.iter().enumerate().take(JUDGMENT_KIND_COUNT) {
        let Some(image) = converter.image_def(&image_dst.id).cloned() else {
            converter.mark_unsupported("judge image id with no image definition");
            continue;
        };
        let Some(source) = converter.source(&image.rect, &what) else {
            continue;
        };
        now_judge.judgments[kind] = converter
            .element(image_dst, source)
            .map(|element| with_condition(converter, element, &condition));
        let number = judge.numbers.get(kind).and_then(|number_dst| {
            let value = converter.value_def(&number_dst.id).cloned()?;
            combo_number(converter, &value, number_dst, &condition)
        });
        now_judge.combos[kind] = number;
    }
    now_judge
        .judgments
        .iter()
        .any(Option::is_some)
        .then_some(now_judge)
}

/// 콤보 숫자는 판정 문자 기준 상대 좌표다. beatoraja는 숫자 y를 판정 문자 아래 변(위가 +y)에서 재므로, prismic
/// `ComboNumber`(판정 문자 아래 변 기준, 아래가 +y인 `y + h`)로 바꾸려면 부호만 뒤집는다. `Converter::keyframes`가
/// 이미 `skin_height - y - h`로 뒤집었으므로 `y + h - skin_height`가 `-y`다. 정렬은 beatoraja처럼 항상 가운데이고,
/// beatoraja가 x에서 빼는 `w × digit / 2`는 렌더러의 가운데 정렬이 뺀다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonPlaySkinObjectLoader.java
fn combo_number(
    converter: &mut Converter,
    value: &ValueDef,
    dst: &DestinationDef,
    condition: &Condition,
) -> Option<ComboNumber> {
    if value.offset_count > 0 {
        converter.mark_unsupported("per-digit combo number offset");
    }
    let source = converter.source(&value.rect, &format!("combo {}", value.id))?;
    let mut element = converter.element(dst, source)?;
    for keyframe in &mut element.keyframes {
        keyframe.y = keyframe.y + keyframe.h - converter.skin_height;
    }
    Some(ComboNumber {
        element: with_condition(converter, element, condition),
        digits: u32::try_from(value.digit).unwrap_or(0),
        align: NumberAlign::Center,
        space_px: value.space,
    })
}

/// 부모 destination의 조건을 자식 `element`에 더한다. 진리표가 둘이면 합칠 수 없어 부모 것을 버린다.
fn with_condition(
    converter: &mut Converter,
    mut element: Element,
    condition: &Condition,
) -> Element {
    for op in &condition.ops {
        if !element.draw_ops.contains(op) {
            element.draw_ops.push(*op);
        }
    }
    if let Some(table) = condition.table {
        if element.draw_table.is_some() {
            converter.mark_unsupported("judge draw condition table on a conditioned child");
        } else {
            element.draw_table = Some(table);
        }
    }
    element
}

/// beatoraja `SkinNoteDistributionGraph`. 그래프 영역은 destination이 정한다(LR2처럼 SRC가 크기를 정하지 않는다).
fn note_chart(converter: &mut Converter, def: &RawDef, dst: &DestinationDef) -> Option<NoteChart> {
    let table = &def.table;
    let kind = match table.int("type") {
        0 => NoteChartKind::Notes,
        1 => NoteChartKind::Judge,
        2 => NoteChartKind::EarlyLate,
        _ => {
            converter.mark_unsupported("judgegraph type outside 0..=2");
            return None;
        }
    };
    let white = converter.white_source();
    Some(NoteChart {
        element: converter.element(dst, white)?,
        kind,
        delay_ms: table.int_or("delay", JUDGE_GRAPH_DEFAULT_DELAY_MS),
        background_off: table.int("backTexOff") == 1,
        order_reverse: table.int("orderReverse") == 1,
        no_gap: table.int("noGap") == 1,
        no_gap_x: table.int("noGapX") == 1,
    })
}

/// beatoraja `SkinBPMGraph`. 0 이하의 delay·lineWidth와 읽지 못한 색은 기본값이다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinBPMGraph.java
fn bpm_chart(converter: &mut Converter, def: &RawDef, dst: &DestinationDef) -> Option<BpmChart> {
    let table = &def.table;
    let colors = BPM_GRAPH_DEFAULT_COLORS.map(|(key, default)| {
        table
            .string(key)
            .and_then(|text| hex_rgb(&text))
            .unwrap_or(default)
    });
    let white = converter.white_source();
    Some(BpmChart {
        element: converter.element(dst, white)?,
        delay_ms: table.int("delay").max(0),
        line_width_px: match table.int("lineWidth") {
            width if width > 0 => width,
            _ => BPM_GRAPH_DEFAULT_LINE_WIDTH_PX,
        },
        colors,
    })
}

/// beatoraja `SkinTimingVisualizer`. 그래프 영역은 destination이 정한다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTimingVisualizer.java
fn timing_chart(
    converter: &mut Converter,
    def: &RawDef,
    dst: &DestinationDef,
) -> Option<TimingChart> {
    let table = &def.table;
    let mut colors = TIMING_DEFAULT_COLORS.map(|(key, default)| {
        timing_rgba(&table.string(key).unwrap_or_else(|| default.to_owned()))
    });
    if table.int("transparent") == 1 {
        colors[TIMING_POOR_COLOR] = [0; 4];
    }
    let white = converter.white_source();
    Some(TimingChart {
        element: converter.element(dst, white)?,
        judge_width_ms: table.int_or("judgeWidthMillis", 150).max(0),
        line_width_px: table
            .int_or("lineWidth", 1)
            .clamp(1, TIMING_MAX_LINE_WIDTH_PX),
        colors,
        draw_decay: table.int_or("drawDecay", 1) == 1,
    })
}

/// 16진수 6자리(RGB). 16진수가 아닌 글자는 건너뛴다(prismic LR2 경로의 색 읽기와 같다).
fn hex_rgb(text: &str) -> Option<[u8; 3]> {
    const RGB_DIGITS: usize = 6;
    let digits: String = text
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(RGB_DIGITS)
        .collect();
    if digits.len() < RGB_DIGITS {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(&digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// beatoraja `SkinTimingVisualizer.colorStringValidation`과 libGDX `Color.valueOf`처럼 RGB(A) 16진수를 읽는다.
/// 16진수가 아닌 글자가 있거나 6자리보다 짧으면 불투명 빨강, 알파가 없으면 불투명이다.
fn timing_rgba(text: &str) -> [u8; 4] {
    const RGB_DIGITS: usize = 6;
    const RGBA_DIGITS: usize = 8;
    if text.len() < RGB_DIGITS || !text.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return TIMING_INVALID_COLOR;
    }
    let Some([r, g, b]) = hex_rgb(text) else {
        return TIMING_INVALID_COLOR;
    };
    let a = text
        .get(RGB_DIGITS..RGBA_DIGITS)
        .and_then(|alpha| u8::from_str_radix(alpha, 16).ok())
        .unwrap_or(u8::MAX);
    [r, g, b, a]
}

#[cfg(test)]
mod tests {
    use prismic_skin::{SEVEN_KEY_PLAY_SKIN_TYPE, SkinSettings, SystemOps};

    use super::*;

    fn modern_chic_play() -> Option<PlaySkin> {
        let dir = crate::tests::modern_chic()?;
        Some(
            crate::load_play_skin(
                &dir.join("play7_hw.luaskin"),
                &SkinSettings::default(),
                &SystemOps::default(),
            )
            .unwrap(),
        )
    }

    #[test]
    fn converts_modern_chic_play_skin() {
        let Some(skin) = modern_chic_play() else {
            return;
        };
        assert_eq!(skin.header.skin_type, SEVEN_KEY_PLAY_SKIN_TYPE);
        assert!(skin.objects.len() > 100, "{} objects", skin.objects.len());
        for (lane, sprites) in skin.lanes.iter().enumerate() {
            assert!(sprites.note.is_some(), "lane {lane} note");
            let area = sprites.note_area.expect("note area");
            assert!(area.h > 0, "lane {lane} note height");
            assert!(area.x >= 0 && area.x + area.w <= 1920, "lane {lane} x");
            assert!(area.y >= 0 && area.y + area.h <= 1080, "lane {lane} y");
        }
        // 스크래치는 ModernChic에서 가장 넓은 레인이다.
        let scratch_w = skin.lanes[0].note_area.unwrap().w;
        assert!(
            skin.lanes[1..]
                .iter()
                .all(|lane| lane.note_area.unwrap().w < scratch_w)
        );
        assert!(skin.objects.contains(&SkinObject::Notes));
        assert!(skin.bar_line.is_some());
        assert!(
            skin.objects
                .iter()
                .any(|object| matches!(object, SkinObject::GrooveGauge(_)))
        );
        let now_judge = skin
            .objects
            .iter()
            .find_map(|object| match object {
                SkinObject::NowJudge(judge) => Some(judge),
                _ => None,
            })
            .expect("now judge");
        assert!(now_judge.judgments[0].is_some());
        assert!(now_judge.combos[0].is_some());
        assert!(now_judge.shift_by_combo);
    }

    #[test]
    fn modern_chic_gauge_uses_normal_gauge_cells() {
        let Some(skin) = modern_chic_play() else {
            return;
        };
        let gauge = skin
            .objects
            .iter()
            .find_map(|object| match object {
                SkinObject::GrooveGauge(gauge) => Some(gauge),
                _ => None,
            })
            .expect("groove gauge");
        // gauge-r1, gauge-b1, gauge-r2, gauge-b2가 8px 간격으로 한 줄에 놓여 있다.
        let source = gauge.element.source;
        assert_eq!((source.x, source.y, source.w, source.h), (0, 0, 32, 35));
        assert_eq!((source.div_x, source.div_y), (4, 1));
        assert_eq!(gauge.parts, 50);
    }

    #[test]
    fn skin_lane_order_puts_scratch_first() {
        assert_eq!(prismic_lane(7), Some(0));
        assert_eq!(prismic_lane(0), Some(1));
        assert_eq!(prismic_lane(6), Some(7));
        assert_eq!(prismic_lane(8), None);
    }

    #[test]
    fn grid_source_accepts_two_rows() {
        let cell = |x, y| Source {
            x,
            y,
            w: 8,
            h: 10,
            div_x: 1,
            div_y: 1,
            ..Source::default()
        };
        let source = grid_source(&[cell(0, 0), cell(8, 0), cell(0, 10), cell(8, 10)]).unwrap();
        assert_eq!(
            (source.div_x, source.div_y, source.w, source.h),
            (2, 2, 16, 20)
        );
        assert!(grid_source(&[cell(0, 0), cell(16, 0)]).is_none());
    }

    #[test]
    fn timing_color_falls_back_to_red() {
        assert_eq!(timing_rgba("00ff0080"), [0, 255, 0, 128]);
        assert_eq!(timing_rgba("00ff00"), [0, 255, 0, 255]);
        assert_eq!(timing_rgba("xyz"), TIMING_INVALID_COLOR);
    }
}
