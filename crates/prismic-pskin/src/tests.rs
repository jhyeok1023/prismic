use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::expr::{self, Slot, Values};
use crate::model::*;
use crate::names::{PropId, TimerId, prop, timer};
use crate::{Settings, load};

struct TempSkin {
    dir: PathBuf,
}

impl TempSkin {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "prismic-pskin-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

impl Drop for TempSkin {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const SAMPLE: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
meta title="Test" maker="me"

image "frame" path="img/frame.png"
image "bg" file-option="배경"
image "stagefile" system="stagefile"
atlas "judge" image="frame" x=0 y=0 w=300 h=480 cols=1 rows=6
atlas "digits" image="frame" cols=10 rows=1
font "title" path="font/title.fnt"

option "판정 위치" default="가운데" {
    choice "가운데"
    choice "위"
}
file-option "배경" pattern="img/bg/*.png" default="night"
offset "판정 보정" axes="x y"
scene input-start-ms=500 fade-out-ms=300

timer "my.full" on="gauge.full"
timer "my.ex-up" on-change="score.ex"

include "parts/beam.pskin"

draw {
    sprite x=0 y=0 w=1920 h=1080 { src image="frame" }
    repeat lane in="scratch 1 2" index=i {
        use "beam" lane="$lane" x="100 + $i * 62"
    }
    sprite show-when="option(\"판정 위치\") == \"위\"" x=0 y=0 w=10 h=10 { src image="frame" }
    sprite timer="judge" ease="out-quad" after-end="hide" blend="add" pivot="bottom" offset="sys.judge, 판정 보정" {
        src atlas="judge" cells="0..1" cycle-ms=40
        key at-ms=0 x=810 y=500 w=300 h=-80 alpha=0.5
        key at-ms=200 y=490 ease="out-elastic"
        key at-ms=500 color="#ff0000"
        track "scale" timer="my.ex-up" {
            key at-ms=0 value=1.3
            key at-ms=400 value=1.0 ease="out-elastic-half"
        }
        spring "move-y" target="lanecover.on ? 60 : 40" duration-ms=300 bounce=0.2 {
            kick on="combo" velocity=4.0
        }
        follow "alpha" target="rate.progress" half-life-ms=80
    }
    number value="int(score.rate * 100) % 100" digits=2 align="right" pad="zero" x=1500 y=40 w=24 h=32 {
        src atlas="digits"
    }
    text value="chart.title" font="title" align="center" x=960 y=100 w=800 h=32
    text literal="STAGE {lane}" x=0 y=0 w=100 h=20
    bar value="gauge.value / 100" direction="up" x=0 y=0 w=10 h=100 { src image="frame" }
    image-index value="setting.lane-option" x=0 y=0 w=10 h=10 { src atlas="judge" }
    image-set value="judge.last == pgreat ? 0 : 1" x=0 y=0 w=10 h=10 {
        src image="frame" x=0 y=0 w=5 h=5
        src image="frame" x=5 y=0 w=5 h=5
    }
}
"##;

const BEAM: &str = r##"
template "beam" lane x {
    sprite timer="key.on.{lane}" {
        src image="frame"
        key at-ms=0 x="$x" y=0 w=60 h=800 alpha=1.0
        key at-ms=100 alpha=0.0 ease="out-quad"
    }
}
"##;

fn sample_skin() -> TempSkin {
    TempSkin::new(&[
        ("play.pskin", SAMPLE),
        ("parts/beam.pskin", BEAM),
        ("img/frame.png", ""),
        ("img/bg/day.png", ""),
        ("img/bg/night.png", ""),
        ("font/title.fnt", ""),
    ])
}

#[test]
fn compiles_the_sample_skin() {
    let temp = sample_skin();
    let compiled = load(&temp.path("play.pskin"), &Settings::default()).unwrap_or_else(|error| {
        panic!("{error}");
    });
    let skin = &compiled.skin;
    assert!(compiled.warnings.is_empty());
    assert!(skin.validate());
    assert_eq!(skin.screen, Screen::Play);
    assert_eq!((skin.width, skin.height), (1920, 1080));
    assert_eq!(skin.scene.input_start_ms, 500);
    assert_eq!(skin.images.len(), 3);
    assert_eq!(
        skin.images[1],
        ImageDef::File(temp.path("img/bg/night.png"))
    );
    assert_eq!(skin.file_options[0].candidates, vec!["day", "night"]);
    // 배경 1 + 키빔 3 + 판정 1 + 숫자·글자 3 + 막대·이미지 3. 상수 거짓 조건 부품은 빠진다.
    assert_eq!(skin.parts.len(), 11);
    assert_eq!(skin.custom_timers.len(), 2);
    assert_eq!(skin.physics_count, 2);

    let Part::Sprite { motion, .. } = &skin.parts[2] else {
        panic!("beam");
    };
    assert_eq!(motion.timer, timer::KEY_ON_1);
    assert_eq!(
        motion.keys.get(&skin.keys)[0].rect,
        [162.0, 0.0, 60.0, 800.0]
    );
    assert_eq!(
        motion.keys.get(&skin.keys)[1].rect,
        [162.0, 0.0, 60.0, 800.0]
    );
    assert_eq!(motion.keys.get(&skin.keys)[1].color[3], 0.0);

    let Part::Sprite { motion, source } = &skin.parts[4] else {
        panic!("judge");
    };
    let keys = motion.keys.get(&skin.keys);
    assert_eq!(keys[0].rect, [810.0, 420.0, 300.0, 80.0]);
    assert_eq!(keys[1].rect, [810.0, 410.0, 300.0, 80.0]);
    assert_eq!(keys[0].color, [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(keys[2].color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(motion.after_end, AfterEnd::Hide);
    assert_eq!(motion.blend, Blend::Add);
    assert_eq!(motion.pivot, [0.5, 1.0]);
    assert_eq!(motion.offsets.get(&skin.offset_refs).len(), 2);
    assert_eq!(source.cells.get(&skin.cells), &[0, 1]);
    assert_eq!(motion.tracks.len, 1);
    assert_eq!(motion.physics.len, 2);

    let Part::Number(number) = &skin.parts[5] else {
        panic!("number");
    };
    assert_eq!(number.digits.cells_per_frame, 10);
    struct Rate;
    impl Values for Rate {
        fn value(&self, id: PropId) -> Slot {
            if id == prop::SCORE_RATE {
                Slot::Float(87.25)
            } else {
                Slot::None
            }
        }
        fn timer_on(&self, _id: TimerId) -> bool {
            false
        }
    }
    assert_eq!(expr::eval(skin.expr(number.value), &Rate), Slot::Int(25));

    let Part::Text(text) = &skin.parts[7] else {
        panic!("literal");
    };
    assert_eq!(text.value, TextValue::Literal("STAGE {lane}".into()));
}

#[test]
fn settings_choose_options_and_files() {
    let temp = sample_skin();
    let mut settings = Settings::default();
    settings.options.insert("판정 위치".into(), 1);
    settings.files.insert("배경".into(), "day".into());
    let compiled = load(&temp.path("play.pskin"), &settings).unwrap();
    assert_eq!(compiled.skin.parts.len(), 12);
    assert_eq!(
        compiled.skin.images[1],
        ImageDef::File(temp.path("img/bg/day.png"))
    );

    settings.options.insert("판정 위치".into(), 9);
    let compiled = load(&temp.path("play.pskin"), &settings).unwrap();
    assert_eq!(compiled.warnings.len(), 1);
    assert_eq!(compiled.skin.parts.len(), 11);
}

fn errors_of(text: &str) -> String {
    let temp = TempSkin::new(&[("s.pskin", text), ("a.png", "")]);
    load(&temp.path("s.pskin"), &Settings::default())
        .map(|_| String::new())
        .unwrap_or_else(|error| error.to_string())
}

const HEADER: &str =
    "pskin version=1 screen=\"play\" width=640 height=480\nimage \"a\" path=\"a.png\"\n";

#[test]
fn reports_mistakes_with_locations() {
    let message = errors_of(&format!(
        "{HEADER}draw {{\n  sprite x=0 y=0 w=1 h=1 colour=\"#fff\" {{ src image=\"a\" }}\n}}"
    ));
    assert!(message.contains("s.pskin:4:"), "{message}");
    assert!(message.contains("unknown property 'colour'"), "{message}");

    for (body, expected) in [
        (
            "sprite x=0 y=0 w=1 h=1 { src image=\"missing\" }",
            "unknown image",
        ),
        ("sprite x=0 y=0 w=1 { src image=\"a\" }", "x, y, w, h"),
        (
            "sprite show-when=\"score.ex\" x=0 y=0 w=1 h=1 { src image=\"a\" }",
            "must be a bool",
        ),
        (
            "sprite timer=\"nope\" x=0 y=0 w=1 h=1 { src image=\"a\" }",
            "unknown timer",
        ),
        (
            "sprite ease=\"wobble\" x=0 y=0 w=1 h=1 { src image=\"a\" }",
            "unknown easing",
        ),
        (
            "number value=1 digits=2 x=0 y=0 w=1 h=1 { src image=\"a\" cols=7 }",
            "multiple of 10",
        ),
        (
            "sprite { src image=\"a\"; key at-ms=10 x=0 y=0 w=1 h=1; key at-ms=5 }",
            "at-ms order",
        ),
        (
            "sprite x=0 y=0 w=1 h=1 { src image=\"a\"; track scale { key at-ms=0 value=1 }; spring scale target=1 }",
            "only one",
        ),
        (
            "sprite x=0 y=0 w=1 h=1 { src image=\"a\"; tween alpha target=1 }",
            "positive duration-ms",
        ),
        ("wobble", "unknown part"),
    ] {
        let message = errors_of(&format!("{HEADER}draw {{\n  {body}\n}}"));
        assert!(message.contains(expected), "{body}: {message}");
    }
}

#[test]
fn reports_timer_trigger_mistakes() {
    for (timers, expected) in [
        ("timer \"my.a\"", "exactly one of on, on-change, on-event"),
        (
            "timer \"my.a\" on=\"gauge.full\" on-event=\"judge\"",
            "exactly one of on, on-change, on-event",
        ),
        (
            "timer \"my.a\" on=\"gauge.full\" when=\"gauge.full\"",
            "when only goes with on-event",
        ),
        (
            "timer \"my.a\" on-event=\"judge\" off-when-false=#true",
            "off-when-false needs when",
        ),
        (
            "timer \"my.a\" on-event=\"my.a\"",
            "custom timer declared earlier",
        ),
        (
            "timer \"my.a\" on-event=\"my.b\"\ntimer \"my.b\" on-event=\"judge\"",
            "custom timer declared earlier",
        ),
        ("timer \"my.a\" on-event=\"nope\"", "unknown timer"),
    ] {
        let message = errors_of(&format!("{HEADER}{timers}"));
        assert!(message.contains(expected), "{timers}: {message}");
    }
}

#[test]
fn paths_cannot_leave_the_skin_folder() {
    let message = errors_of(
        "pskin version=1 screen=\"play\" width=1 height=1\nimage \"x\" path=\"../x.png\"",
    );
    assert!(message.contains("inside the skin folder"), "{message}");
    let message = errors_of(
        "pskin version=1 screen=\"play\" width=1 height=1\nimage \"x\" path=\"/etc/passwd\"",
    );
    assert!(message.contains("inside the skin folder"), "{message}");
    let message =
        errors_of("pskin version=1 screen=\"play\" width=1 height=1\ninclude \"../other.pskin\"");
    assert!(message.contains("inside the skin folder"), "{message}");

    let temp = TempSkin::new(&[(
        "s.pskin",
        "pskin version=1 screen=\"play\" width=1 height=1\nimage \"x\" path=\"link/passwd\"",
    )]);
    std::os::unix::fs::symlink("/etc", temp.path("link")).unwrap();
    let message = load(&temp.path("s.pskin"), &Settings::default())
        .unwrap_err()
        .to_string();
    assert!(message.contains("leaves the skin folder"), "{message}");
}

#[test]
fn validate_catches_corrupted_models() {
    let temp = sample_skin();
    let skin = load(&temp.path("play.pskin"), &Settings::default())
        .unwrap()
        .skin;
    let mut broken = skin.clone();
    broken.keys.clear();
    assert!(!broken.validate());
    let mut broken = skin.clone();
    broken.code.truncate(1);
    assert!(!broken.validate());
    let mut broken = skin;
    broken.offset_refs.push(OffsetId(999));
    assert!(!broken.validate());
}

#[test]
fn missing_file_is_an_error() {
    let message = load(Path::new("/nonexistent/x.pskin"), &Settings::default())
        .unwrap_err()
        .to_string();
    assert!(message.contains("cannot read"), "{message}");
}

const PLAY_PARTS: &str = r##"
pskin version=1 screen="play" width=1920 height=1080
image "a" path="a.png"
atlas "notes" image="a" cols=6 rows=1
atlas "digits" image="a" cols=10 rows=1
atlas "gauge" image="a" cols=4 rows=1

draw {
    notes offset="sys.notes, sys.lift" {
        lane "scratch" x=100 w=80 judge-y=830 note-h=12 length=700 {
            note { src atlas="notes" cells="0" }
            ln-body-active { src atlas="notes" cells="4" }
        }
        lane "7" x=600 w=60 judge-y=830 note-h=12 {
            note { src atlas="notes" cells="1" }
        }
        bar-line { src image="a"; key at-ms=0 x=100 y=829 w=560 h=2 }
    }
    judge-line x=100 y=830 w=560 h=4 { src image="a" }
    now-judge shift-by-combo=#true offset="sys.judge" {
        judge "pgreat" timer="judge" { src image="a"; key at-ms=0 x=810 y=500 w=200 h=80 }
        judge "poor" show-when="1 == 2" x=0 y=0 w=1 h=1 { src image="a" }
        combo "pgreat" digits=4 align="center" { src atlas="digits"; key at-ms=0 x=20 y=0 w=50 h=80 }
    }
    gauge cells=50 step-x=10 animation="flicker" x=100 y=1000 w=10 h=30 { src atlas="gauge" }
    bga x=0 y=0 w=512 h=512
    hidden-cover disappear-line-y=830 follows-hidden-cover=#true x=100 y=0 w=560 h=830 { src image="a" }
    timing-chart judge-width-ms=150 line-width=2 decay=#true colors="#000000 #ffffff #ffff00, #00ff00 #0000ff #ff00ff #ff0000" x=0 y=0 w=300 h=40
    note-chart kind="judge" background=#false x=0 y=0 w=300 h=100
}
"##;

#[test]
fn compiles_play_screen_parts() {
    let temp = TempSkin::new(&[("play.pskin", PLAY_PARTS), ("a.png", "")]);
    let compiled = load(&temp.path("play.pskin"), &Settings::default()).unwrap_or_else(|error| {
        panic!("{error}");
    });
    let skin = &compiled.skin;
    assert!(skin.validate());
    assert_eq!(skin.parts.len(), 8);

    let Part::Notes(notes) = &skin.parts[0] else {
        panic!("notes");
    };
    assert_eq!(notes.offsets.len, 2);
    let scratch = notes.lanes[0].unwrap();
    assert_eq!(scratch.length_px(), 700.0);
    assert!(scratch.note.is_some() && scratch.ln_body_active.is_some() && scratch.mine.is_none());
    assert!(notes.lanes[1..7].iter().all(Option::is_none));
    assert_eq!(notes.lanes[7].unwrap().length_px(), 830.0);
    assert!(notes.bar_line.is_some() && notes.bpm_line.is_none());

    let Part::NowJudge(now) = &skin.parts[2] else {
        panic!("now-judge");
    };
    assert!(now.shift_by_combo);
    assert_eq!(now.offsets.len, 1);
    assert!(now.judges[0].is_some() && now.judges[4].is_none());
    let combo = now.combos[0].unwrap();
    assert_eq!(combo.digits.digits, 4);
    assert_eq!(combo.digits.align, Align::Center);

    let Part::Gauge(gauge) = &skin.parts[3] else {
        panic!("gauge");
    };
    assert_eq!(gauge.step, [10.0, 0.0]);
    assert_eq!(gauge.animation, GaugeAnimation::Flicker);
    assert_eq!((gauge.anim_range, gauge.anim_cycle_ms), (3, 33));

    assert!(matches!(skin.parts[4], Part::Bga(_)));
    let Part::HiddenCover(cover) = &skin.parts[5] else {
        panic!("hidden-cover");
    };
    assert_eq!(cover.disappear_line_y, Some(830.0));
    assert!(cover.follows_hidden_cover && !cover.line_follows_lift);

    let Part::TimingChart(timing) = &skin.parts[6] else {
        panic!("timing-chart");
    };
    assert_eq!(timing.colors[TIMING_COLOR_LINE], [1.0; 4]);
    assert_eq!(timing.colors[6], [1.0, 0.0, 0.0, 1.0]);
    let Part::NoteChart(chart) = &skin.parts[7] else {
        panic!("note-chart");
    };
    assert_eq!(chart.kind, NoteChartKind::Judge);
    assert!(!chart.background);
}

const SELECT_PARTS: &str = r##"
pskin version=1 screen="select" width=1920 height=1080
image "a" path="a.png"
atlas "bar" image="a" cols=2 rows=1
atlas "digits" image="a" cols=11 rows=1
atlas "lamp" image="a" cols=4 rows=2
font "bar" path="bar.fnt"

draw {
    bar-list center=8 scroll="spring" scroll-duration-ms=250 scroll-bounce=0.15 {
        body "song" { src atlas="bar" cells="0" }
        body "folder" { src atlas="bar" cells="1" }
        slot 0 { off { key at-ms=0 x=1000 y=-60 w=900 h=60 } }
        slot 8 {
            on { key at-ms=0 x=960 y=480 w=900 h=60 }
            off { key at-ms=0 x=1000 y=480 w=900 h=60 }
        }
        title "song" font="bar" align="left" { key at-ms=0 x=80 y=12 w=700 h=36 }
        level "hyper" digits=2 { src atlas="digits"; key at-ms=0 x=20 y=14 w=20 h=30 }
        lamp "full-combo" { src atlas="lamp" cells="3"; key at-ms=0 x=0 y=0 w=10 h=60 }
        player-lamp "clear" { src atlas="lamp" cells="2"; key at-ms=0 x=0 y=0 w=10 h=60 }
        label "cn" { src image="a"; key at-ms=0 x=800 y=10 w=60 h=20 }
        graph kind="lamp" { src atlas="lamp"; key at-ms=0 x=700 y=40 w=180 h=8 }
    }
    bpm-chart delay-ms=500 colors="#ffffff #0000ff #ff0000 #00ff00 #ffff00 #888888" x=0 y=0 w=300 h=80
    gauge-chart line-width=2 x=0 y=0 w=300 h=80
}
"##;

#[test]
fn compiles_select_screen_parts() {
    let temp = TempSkin::new(&[
        ("select.pskin", SELECT_PARTS),
        ("a.png", ""),
        ("bar.fnt", ""),
    ]);
    let compiled = load(&temp.path("select.pskin"), &Settings::default()).unwrap_or_else(|error| {
        panic!("{error}");
    });
    let skin = &compiled.skin;
    assert!(skin.validate());
    assert_eq!(skin.parts.len(), 3);
    let Part::BarList(bars) = &skin.parts[0] else {
        panic!("bar-list");
    };
    assert_eq!(bars.center, 8);
    assert!(matches!(bars.scroll, BarScroll::Spring(_)));
    assert!(bars.bodies.iter().all(Option::is_some));
    assert!(bars.slots[0].on.is_none() && bars.slots[0].off.is_some());
    assert!(bars.slots[8].on.is_some());
    assert!(bars.titles[0].is_some() && bars.titles[2].is_none());
    assert_eq!(bars.levels[3].unwrap().digits.cells_per_frame, 11);
    assert!(bars.lamps[3].is_some() && bars.player_lamps[2].is_some());
    assert!(bars.labels[1].is_some());
    assert_eq!(bars.graph.unwrap().kind, BarGraphKind::Lamp);

    let mut broken = skin.clone();
    let Part::BarList(bars) = &mut broken.parts[0] else {
        unreachable!();
    };
    bars.center = 99;
    assert!(!broken.validate());
}

#[test]
fn reports_screen_part_mistakes() {
    let select =
        "pskin version=1 screen=\"select\" width=640 height=480\nimage \"a\" path=\"a.png\"\n";
    for (header, body, expected) in [
        (
            select,
            "bga x=0 y=0 w=1 h=1",
            "cannot be used on this screen",
        ),
        (
            HEADER,
            "notes { lane \"1\" x=0 w=1 judge-y=1 note-h=1 }\n  notes { lane \"2\" x=0 w=1 judge-y=1 note-h=1 }",
            "only one notes",
        ),
        (
            HEADER,
            "notes { lane \"8\" x=0 w=1 judge-y=1 note-h=1 }",
            "unknown lane kind",
        ),
        (
            HEADER,
            "notes { lane \"1\" x=0 w=1 note-h=1 }",
            "lane needs judge-y",
        ),
        (
            HEADER,
            "timing-chart judge-width-ms=100 colors=\"#ffffff\" x=0 y=0 w=1 h=1",
            "exactly 7 colors",
        ),
        (
            HEADER,
            "now-judge { judge \"pgreat\" x=0 y=0 w=1 h=1 { src image=\"a\" }; judge \"pgreat\" x=0 y=0 w=1 h=1 { src image=\"a\" } }",
            "duplicate judge",
        ),
        (
            select,
            "bar-list center=3 { body \"song\" { src image=\"a\" } }",
            "slot for its center",
        ),
        (
            select,
            "bar-list center=0 scroll=\"classic\" scroll-bounce=0.1 { body \"song\" { src image=\"a\" }; slot 0 { off x=0 y=0 w=1 h=1 } }",
            "need scroll=\"spring\"",
        ),
    ] {
        let message = errors_of(&format!("{header}draw {{\n  {body}\n}}"));
        assert!(message.contains(expected), "{body}: {message}");
    }
}

fn compile(text: &str) -> CompiledSkin {
    let temp = TempSkin::new(&[("s.pskin", text), ("a.png", "")]);
    load(&temp.path("s.pskin"), &Settings::default())
        .unwrap_or_else(|error| panic!("{error}"))
        .skin
}

#[test]
fn compiles_groups_and_rects() {
    let skin = compile(&format!(
        r##"{HEADER}draw {{
            group x=10 y=20 w=100 h=50 {{
                clip radius=8
                spring scale target=1
                rect x=0 y=0 w=10 h=10 fill="#ff0000" fill-to="#0000ff" fill-angle=90 radius=4 \
                    border-width=2 border-color="#00ff00" shadow-size=6 shadow-y=3 {{
                    spring shear-x target=1
                }}
                group x=0 y=0 w=10 h=10 {{ sprite x=0 y=0 w=1 h=1 {{ src image="a" }} }}
            }}
            rect x=0 y=0 w=1 h=1
        }}"##
    ));
    assert!(skin.validate());
    assert_eq!(skin.walk_parts().count(), 5);
    let [Part::Group(group), Part::Rect(plain)] = skin.parts.as_slice() else {
        panic!("{:?}", skin.parts);
    };
    assert_eq!(group.clip_radius, Some(8.0));
    let [Part::Rect(rect), Part::Group(inner)] = group.children.as_slice() else {
        panic!("{:?}", group.children);
    };
    assert_eq!(rect.fill, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(rect.fill_to, [0.0, 0.0, 1.0, 1.0]);
    assert_eq!((rect.radius, rect.border_width), (4.0, 2.0));
    assert_eq!(rect.fill_angle_deg, 90.0);
    let shadow = rect.shadow.as_ref().unwrap();
    assert_eq!((shadow.size, shadow.offset), (6.0, [0.0, 3.0]));
    assert_eq!(shadow.color, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(inner.clip_radius, None);
    assert_eq!(plain.fill, plain.fill_to);
    assert!(plain.shadow.is_none());
}

#[test]
fn validate_looks_inside_groups() {
    let mut skin = compile(&format!(
        "{HEADER}draw {{ group x=0 y=0 w=1 h=1 {{ sprite x=0 y=0 w=1 h=1 {{ src image=\"a\" }} }} }}"
    ));
    skin.images.clear();
    assert!(!skin.validate());
}

#[test]
fn reports_group_and_rect_mistakes() {
    const AREA: &str = "x=0 y=0 w=1 h=1";
    for (body, expected) in [
        (
            format!("group {AREA} blend=\"add\" {{ }}"),
            "group takes no blend",
        ),
        (format!("group {AREA} {{ clip; clip }}"), "one clip"),
        (
            format!("group {AREA} {{ clip radius=-1 }}"),
            "must not be negative",
        ),
        (format!("group {AREA} {{ wobble }}"), "unknown part"),
        (format!("rect {AREA} fit=\"cover\""), "rect takes no fit"),
        (
            format!("rect {AREA} fill-angle=90"),
            "fill-angle needs fill-to",
        ),
        (
            format!("rect {AREA} border-color=\"#ffffff\""),
            "border-color needs border-width",
        ),
        (
            format!("rect {AREA} shadow-x=1"),
            "shadow-x needs shadow-size",
        ),
        (format!("rect {AREA} fill=\"red\""), "fill must be"),
        (
            nested("group x=0 y=0 w=1 h=1 { ", MAX_GROUP_DEPTH + 1),
            "groups can be nested",
        ),
        (
            nested("group x=0 y=0 w=1 h=1 { clip; ", MAX_CLIP_DEPTH + 1),
            "clips can be nested",
        ),
        (
            "rect x=0 y=0 w=1 h=1\n".repeat(MAX_RECT_PARTS + 1),
            "at most 1024 rects",
        ),
        (
            "group x=0 y=0 w=1 h=1 { clip }\n".repeat(MAX_CLIP_GROUPS + 1),
            "at most 256 clips",
        ),
    ] {
        let message = errors_of(&format!("{HEADER}draw {{\n{body}\n}}"));
        let shown = &body[..body.len().min(80)];
        assert!(message.contains(expected), "{shown}: {message}");
    }
}

fn nested(open: &str, depth: usize) -> String {
    open.repeat(depth) + &"}".repeat(depth)
}

#[test]
fn group_that_never_shows_leaves_no_trace() {
    let play = "pskin version=1 screen=\"play\" width=640 height=480\n";
    let skin = compile(&format!(
        "{play}draw {{
            group x=0 y=0 w=1 h=1 show-when=#false {{ clip; bga x=0 y=0 w=1 h=1; rect x=0 y=0 w=1 h=1 }}
            bga x=0 y=0 w=1 h=1
        }}"
    ));
    assert_eq!(skin.walk_parts().count(), 1);
}
