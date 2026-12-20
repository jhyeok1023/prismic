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
    assert_eq!(number.cells_per_frame, 10);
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
    settings.options.insert("판정 위치".into(), "위".into());
    settings.files.insert("배경".into(), "day".into());
    let compiled = load(&temp.path("play.pskin"), &settings).unwrap();
    assert_eq!(compiled.skin.parts.len(), 12);
    assert_eq!(
        compiled.skin.images[1],
        ImageDef::File(temp.path("img/bg/day.png"))
    );

    settings
        .options
        .insert("판정 위치".into(), "없는 라벨".into());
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
        ("wobble", "unknown part"),
    ] {
        let message = errors_of(&format!("{HEADER}draw {{\n  {body}\n}}"));
        assert!(message.contains(expected), "{body}: {message}");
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
