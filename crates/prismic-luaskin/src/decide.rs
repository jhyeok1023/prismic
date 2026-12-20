//! 결정 화면 스킨 변환. 결과 화면 스킨(`result.rs`)도 같은 `convert_screen`을 쓴다.
//! 오브젝트 해석은 beatoraja `JsonSkinObjectLoader.loadSkinObject`를 따른다(결정·결과 전용 로더는 없다).
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSkinObjectLoader.java

use prismic_skin::{
    BPM_CHART_COLOR_COUNT, BPM_CHART_COLOR_MAIN, BPM_CHART_COLOR_MAX, BPM_CHART_COLOR_MIN,
    BPM_CHART_COLOR_OTHER, BPM_CHART_COLOR_STOP, BPM_CHART_COLOR_TRANSITION, BarSkin, BpmChart,
    GaugeChart, ImageSet, NoteChart, NoteChartKind, SceneTimes, SelectObject, SelectSkin,
    SystemImage,
};

use crate::Loaded;
use crate::convert::{Converter, ImageObject, Target};
use crate::model::{Fields, RawDef};

/// 곡마다 바뀌는 이미지 종류. LR2 곡 선택·결정·결과 조립기(`SELECT_SYSTEM_IMAGES`)가 같은 세 가지를 허용한다.
const SCREEN_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

/// beatoraja `SkinGaugeGraphObject`의 기본값. JSON 로더는 `gaugegraph`의 지연·선 굵기를 읽지 않는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/result/SkinGaugeGraphObject.java
const GAUGE_CHART_DELAY_MS: i32 = 1500;
const GAUGE_CHART_LINE_WIDTH_PX: i32 = 2;

/// beatoraja `JsonSkin.JudgeGraph.delay` 기본값.
const NOTE_CHART_DEFAULT_DELAY_MS: i32 = 500;

/// beatoraja `JsonSkin.BPMGraph`의 색 기본값(`mainBPMColor` … `transitionLineColor`). `BPM_CHART_COLOR_*` 순서다.
const BPM_CHART_DEFAULT_COLORS: [[u8; 3]; BPM_CHART_COLOR_COUNT] = [
    [0x00, 0xff, 0x00],
    [0x00, 0x00, 0xff],
    [0xff, 0x00, 0x00],
    [0xff, 0xff, 0x00],
    [0xff, 0x00, 0xff],
    [0x7f, 0x7f, 0x7f],
];
const BPM_CHART_DEFAULT_LINE_WIDTH_PX: i32 = 2;

pub(crate) fn convert(loaded: Loaded) -> SelectSkin {
    convert_screen(loaded)
}

/// 곡 바가 빈 `SelectSkin`으로 바꾼다. 결정·결과 화면이 같다.
pub(crate) fn convert_screen(loaded: Loaded) -> SelectSkin {
    let mut converter = Converter::new(loaded, true, &SCREEN_SYSTEM_IMAGES);
    crate::font::load_fonts(&mut converter);
    // `converter.doc`를 빌린 채 `&mut converter` 메서드를 부를 수 없어 로드 때 한 번 복제한다.
    let destinations = converter.doc.destination.clone();
    let mut objects = Vec::with_capacity(destinations.len());
    for dst in &destinations {
        if let Some(object) = convert_destination(&mut converter, dst) {
            objects.push(object);
        }
    }
    converter.finish_warnings();
    let scene = converter.scene;
    SelectSkin {
        header: converter.header,
        scene_times: SceneTimes {
            start_input_ms: scene.input,
            load_end_ms: scene.loadend,
            play_start_ms: scene.playstart,
            fade_out_ms: scene.fadeout,
            close_ms: scene.close,
            finish_margin_ms: scene.finishmargin,
            scene_ms: scene.scene,
            ..SceneTimes::default()
        },
        images: converter.images,
        videos: converter.videos,
        system_images: converter.system_images,
        fonts: converter.fonts,
        objects,
        bar: BarSkin::default(),
        offsets: converter.offsets,
    }
}

fn convert_destination(
    converter: &mut Converter,
    dst: &crate::model::DestinationDef,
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
                ImageObject::Indexed(index) => SelectObject::ImageIndex(index),
            })
        }
        Target::ImageSet(index) => {
            let set = converter.doc.imageset[index].clone();
            let what = format!("imageset {}", set.id);
            let sources = converter.image_set_sources(&set);
            let first = *sources.first()?;
            let value_id = match converter.baker.number(&set.value, set.ref_id, &what) {
                crate::bake::NumberRef::Id(id) => id,
                crate::bake::NumberRef::Const(_) => {
                    converter.mark_unsupported("imageset value computed by lua function");
                    return None;
                }
            };
            let element = converter.element(dst, first)?;
            Some(SelectObject::ImageSet(ImageSet {
                element,
                sources,
                value_id,
            }))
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
            converter.bar_graph(&graph, dst).map(SelectObject::BarGraph)
        }
        Target::GaugeGraph(_) => {
            let white = converter.white_source();
            let element = converter.element(dst, white)?;
            Some(SelectObject::GaugeChart(GaugeChart {
                element,
                line_width_px: GAUGE_CHART_LINE_WIDTH_PX,
                delay_ms: GAUGE_CHART_DELAY_MS,
            }))
        }
        Target::JudgeGraph(index) => {
            let def = converter.doc.judgegraph[index].clone();
            let white = converter.white_source();
            let element = converter.element(dst, white)?;
            note_chart(converter, &def, element).map(SelectObject::NoteChart)
        }
        Target::BpmGraph(index) => {
            let def = converter.doc.bpmgraph[index].clone();
            let white = converter.white_source();
            let element = converter.element(dst, white)?;
            Some(SelectObject::BpmChart(bpm_chart(&def, element)))
        }
        Target::FloatValue(_) => {
            converter.mark_unsupported("floatvalue");
            None
        }
        Target::Gauge => {
            // `SelectSkin`에는 게이지 막대를 그릴 자리가 없다.
            converter.mark_unsupported("gauge on this screen");
            None
        }
        Target::HitErrorVisualizer(_) | Target::TimingVisualizer(_) => {
            converter.mark_unsupported("hit error / timing visualizer");
            None
        }
        Target::TimingDistributionGraph(_) => {
            converter.mark_unsupported("timing distribution graph");
            None
        }
        Target::HiddenCover(_) | Target::LiftCover(_) | Target::Bga | Target::SongList => {
            converter.mark_unsupported("play/select-only part on this screen");
            None
        }
        Target::Note | Target::Judge(_) | Target::Unknown => {
            converter.mark_unsupported(&format!("destination {}", dst.id));
            None
        }
    }
}

fn note_chart(
    converter: &mut Converter,
    def: &RawDef,
    element: prismic_skin::Element,
) -> Option<NoteChart> {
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
    Some(NoteChart {
        element,
        kind,
        delay_ms: table.int_or("delay", NOTE_CHART_DEFAULT_DELAY_MS),
        background_off: table.int("backTexOff") == 1,
        order_reverse: table.int("orderReverse") == 1,
        no_gap: table.int("noGap") == 1,
        no_gap_x: table.int("noGapX") == 1,
    })
}

fn bpm_chart(def: &RawDef, element: prismic_skin::Element) -> BpmChart {
    let table = &def.table;
    let mut colors = BPM_CHART_DEFAULT_COLORS;
    for (index, key) in [
        (BPM_CHART_COLOR_MAIN, "mainBPMColor"),
        (BPM_CHART_COLOR_MIN, "minBPMColor"),
        (BPM_CHART_COLOR_MAX, "maxBPMColor"),
        (BPM_CHART_COLOR_OTHER, "otherBPMColor"),
        (BPM_CHART_COLOR_STOP, "stopLineColor"),
        (BPM_CHART_COLOR_TRANSITION, "transitionLineColor"),
    ] {
        if let Some(color) = table.string(key).as_deref().and_then(hex_color) {
            colors[index] = color;
        }
    }
    let line_width_px = table.int("lineWidth");
    BpmChart {
        element,
        delay_ms: table.int("delay").max(0),
        line_width_px: if line_width_px > 0 {
            line_width_px
        } else {
            BPM_CHART_DEFAULT_LINE_WIDTH_PX
        },
        colors,
    }
}

/// `RRGGBB` 또는 `RRGGBBAA`. 알파는 쓰지 않는다.
fn hex_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() < 6 || !digits.is_char_boundary(6) {
        return None;
    }
    let value = u32::from_str_radix(&digits[..6], 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

#[cfg(test)]
pub(crate) mod tests {
    use prismic_skin::{SelectObject, SelectSkin, SkinSettings, SystemOps};

    use crate::tests::modern_chic;

    pub(crate) fn assert_on_screen(skin: &SelectSkin, file: &str) {
        let width = i32::try_from(skin.header.resolution.width_px).unwrap();
        let height = i32::try_from(skin.header.resolution.height_px).unwrap();
        let mut checked = 0;
        for object in &skin.objects {
            let element = match object {
                SelectObject::Image(element) => element,
                SelectObject::Number(number) => &number.element,
                SelectObject::Text(text) => {
                    let visible = text.track.keyframes.iter().any(|key| {
                        key.x < width && key.y < height && key.x > -width && key.y > -height
                    });
                    assert!(visible, "{file}: text never on screen");
                    continue;
                }
                SelectObject::GaugeChart(chart) => &chart.element,
                SelectObject::NoteChart(chart) => &chart.element,
                SelectObject::BpmChart(chart) => &chart.element,
                SelectObject::ImageSet(set) => &set.element,
                SelectObject::ImageIndex(index) => &index.element,
                SelectObject::BarGraph(graph) => &graph.element,
                SelectObject::Slider(slider) => &slider.element,
                SelectObject::Bars => continue,
            };
            // 슬라이드 인 연출은 첫 키프레임이 화면 밖이라 키프레임 하나라도 화면에 걸리면 된다.
            let visible = element.keyframes.iter().any(|key| {
                key.x < width && key.y < height && key.x + key.w > 0 && key.y + key.h > 0
            });
            assert!(visible, "{file}: never on screen: {:?}", element.keyframes);
            checked += 1;
        }
        assert!(checked > 0, "{file}: no keyframes");
    }

    #[test]
    fn converts_modern_chic_decide() {
        let Some(dir) = modern_chic() else { return };
        let skin =
            crate::load_decide_skin(&dir.join("decide.luaskin"), &SkinSettings::default()).unwrap();
        assert!(!skin.objects.is_empty());
        assert!(!skin.images.is_empty());
        assert!(skin.scene_times.scene_ms > 0, "{:?}", skin.scene_times);
        assert_on_screen(&skin, "decide");
    }

    #[test]
    fn converts_modern_chic_result_for_both_clear_states() {
        let Some(dir) = modern_chic() else { return };
        let mut counts = Vec::new();
        for (enabled, disabled) in [(vec![90], vec![91]), (vec![91], vec![90])] {
            let ops = SystemOps {
                enabled: enabled.into_iter().collect(),
                disabled: disabled.into_iter().collect(),
            };
            let skin = crate::load_result_skin(
                &dir.join("result.luaskin"),
                &SkinSettings::default(),
                &ops,
            )
            .unwrap();
            assert!(!skin.objects.is_empty());
            assert_on_screen(&skin, "result");
            counts.push(skin.objects.len());
        }
        eprintln!("result object counts (clear, failed): {counts:?}");
    }
}
