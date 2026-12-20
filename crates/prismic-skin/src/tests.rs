use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::image::decode_cim;

static NEXT_DIR_ID: AtomicUsize = AtomicUsize::new(0);

/// `<tmp>/Skins/T/` 아래에 스킨 파일을 만든다. 끝나면 지운다.
struct TempSkin {
    root: PathBuf,
}

impl TempSkin {
    fn new() -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("prismic-skin-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Skins/T")).unwrap();
        Self { root }
    }

    fn skins_root(&self) -> PathBuf {
        self.root.join("Skins")
    }

    fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.skins_root().join("T").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn write_cim(&self, relative: &str, width: u32, height: u32) -> PathBuf {
        self.write(relative, &cim_bytes(width, height, 4, &[]))
    }

    fn load(&self, skin: &str) -> PlaySkin {
        self.load_with(skin, &SkinSettings::default())
    }

    fn load_with(&self, skin: &str, settings: &SkinSettings) -> PlaySkin {
        let path = self.write("play.lr2skin", skin.as_bytes());
        load_play_skin(&path, &self.skins_root(), settings, &SystemOps::default()).unwrap()
    }
}

impl Drop for TempSkin {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn cim_bytes(width: u32, height: u32, bytes_per_pixel: u32, pixels: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    raw.extend_from_slice(&width.to_be_bytes());
    raw.extend_from_slice(&height.to_be_bytes());
    raw.extend_from_slice(&bytes_per_pixel.to_be_bytes());
    if pixels.is_empty() {
        raw.resize(raw.len() + (width * height * bytes_per_pixel) as usize, 0);
    } else {
        raw.extend_from_slice(pixels);
    }
    miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1)
}

fn image_sizes(skin: &PlaySkin) -> Vec<Option<(u32, u32)>> {
    skin.images
        .iter()
        .map(|image| image.as_ref().map(|image| (image.width, image.height)))
        .collect()
}

fn image_elements(skin: &PlaySkin) -> Vec<&Element> {
    skin.objects
        .iter()
        .filter_map(|object| match object {
            SkinObject::Image(element) => Some(element),
            _ => None,
        })
        .collect()
}

const HEADER: &str = "#INFORMATION,0,Test,maker\n#RESOLUTION,1\n";

#[test]
fn cim_rgb_gets_opaque_alpha_and_rgba_is_kept() {
    let rgb = decode_cim(&cim_bytes(2, 1, 3, &[1, 2, 3, 4, 5, 6])).unwrap();
    assert_eq!(rgb.rgba.as_slice(), [1, 2, 3, 255, 4, 5, 6, 255]);
    let rgba = decode_cim(&cim_bytes(1, 1, 4, &[9, 8, 7, 6])).unwrap();
    assert_eq!(
        (rgba.width, rgba.height, rgba.rgba.as_slice()),
        (1, 1, &[9, 8, 7, 6][..])
    );
}

#[test]
fn cim_with_overflowing_dimensions_is_rejected() {
    for bytes_per_pixel in [3, 4, u32::MAX] {
        let bytes = cim_bytes(u32::MAX, u32::MAX, bytes_per_pixel, &[0]);
        assert!(decode_cim(&bytes).is_err());
    }
}

#[test]
fn cim_with_wrong_pixel_count_is_rejected() {
    assert!(decode_cim(&cim_bytes(2, 2, 4, &[0; 4])).is_err());
}

#[test]
fn header_reads_resolution_custom_options_and_built_ins() {
    let skin = TempSkin::new();
    let path = skin.write(
        "play.lr2skin",
        b"#INFORMATION,0,Title,Maker\n#RESOLUTION,2\n#CUSTOMOPTION_ADDITION_SETTING,1,0,1,0\n\
          #CUSTOMOPTION,Side,900,1P,2P,,\n#CUSTOMFILE,Notes,.\\LR2files\\Theme\\T\\n\\*.cim,Blue\n",
    );
    let header = read_skin_header(&path).unwrap();
    assert_eq!(
        (header.title.as_str(), header.maker.as_str()),
        ("Title", "Maker")
    );
    assert_eq!(
        header.resolution,
        SkinResolution {
            width_px: 1920,
            height_px: 1080
        }
    );
    let titles: Vec<&str> = header
        .custom_options
        .iter()
        .map(|option| option.title.as_str())
        .collect();
    assert_eq!(titles, ["Side", "BGA Size", "Score Graph"]);
    assert_eq!(header.custom_options[0].ops, [900, 901]);
    assert_eq!(header.custom_files[0].default_name.as_deref(), Some("Blue"));
}

#[test]
fn select_skin_header_has_no_play_built_ins() {
    let skin = TempSkin::new();
    let path = skin.write(
        "select.lr2skin",
        b"#INFORMATION,5,Select,Maker\n#CUSTOMOPTION,Back,900,A,B\n",
    );
    let header = read_skin_header(&path).unwrap();
    let titles: Vec<&str> = header
        .custom_options
        .iter()
        .map(|option| option.title.as_str())
        .collect();
    assert_eq!(titles, ["Back"]);
}

#[test]
fn only_active_branch_images_take_indices() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 1, 1);
    skin.write_cim("b.cim", 2, 2);
    skin.write_cim("c.cim", 3, 3);
    let loaded = skin.load(&format!(
        "{HEADER}#CUSTOMOPTION,Side,900,1P,2P\n\
         #IF,901\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #ELSEIF,!901,900\n#IMAGE,.\\LR2files\\Theme\\T\\b.cim\n\
         #ELSE\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n#ENDIF\n\
         #IMAGE,.\\LR2files\\Theme\\T\\c.cim\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,10,20,30,40,0,255,255,255,255\n\
         #SRC_IMAGE,0,1,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n"
    ));
    assert_eq!(image_sizes(&loaded), [Some((2, 2)), Some((3, 3))]);
}

#[test]
fn option_choice_switches_branch() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 1, 1);
    skin.write_cim("b.cim", 2, 2);
    let source = format!(
        "{HEADER}#CUSTOMOPTION,Side,900,1P,2P\n\
         #IF,900\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n#ENDIF\n\
         #IF,901\n#IMAGE,.\\LR2files\\Theme\\T\\b.cim\n#ENDIF\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n"
    );
    let mut settings = SkinSettings::default();
    settings.option_choices.insert("Side".to_owned(), 1);
    assert_eq!(
        image_sizes(&skin.load_with(&source, &settings)),
        [Some((2, 2))]
    );
}

#[test]
fn nested_if_inside_false_branch_stays_inactive() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 1, 1);
    let loaded = skin.load(&format!(
        "{HEADER}#CUSTOMOPTION,Side,900,1P,2P\n\
         #IF,901\n#IF,900\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n#ENDIF\n#ENDIF\n"
    ));
    assert!(loaded.images.is_empty());
}

#[test]
fn include_shares_condition_state_and_resolves_case_insensitively() {
    let skin = TempSkin::new();
    skin.write_cim("Parts/Img.cim", 4, 4);
    skin.write(
        "CSV/Body.csv",
        b"#IMAGE,.\\LR2files\\Theme\\T\\parts\\img.CIM\n\
          #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n",
    );
    let loaded = skin.load(&format!(
        "{HEADER}#CUSTOMOPTION,Side,900,1P,2P\n\
         #IF,900\n#INCLUDE,.\\LR2files\\Theme\\T\\csv\\body.csv\n#ENDIF\n\
         #IF,901\n#INCLUDE,.\\LR2files\\Theme\\T\\csv\\missing.csv\n#ENDIF\n"
    ));
    assert_eq!(image_sizes(&loaded), [Some((4, 4))]);
}

const INCLUDE_FAN_OUT: usize = 6;

fn include_line(name: &str) -> String {
    format!("#INCLUDE,.\\LR2files\\Theme\\T\\{name}\n")
}

fn load_play_error(skin: &TempSkin, path: &Path) -> SkinError {
    load_play_skin(
        path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
    )
    .expect_err("skin should fail to load")
}

#[test]
fn include_fan_out_over_the_count_limit_is_an_error() {
    let skin = TempSkin::new();
    let depth = 8;
    for level in 0..depth {
        let body = include_line(&format!("l{}.csv", level + 1)).repeat(INCLUDE_FAN_OUT);
        skin.write(&format!("l{level}.csv"), body.as_bytes());
    }
    skin.write(&format!("l{depth}.csv"), b"");
    let path = skin.write(
        "play.lr2skin",
        format!("{HEADER}{}", include_line("l0.csv")).as_bytes(),
    );
    assert!(matches!(
        load_play_error(&skin, &path),
        SkinError::IncludeLimit(_)
    ));
}

#[test]
fn include_total_lines_over_the_limit_is_an_error() {
    let skin = TempSkin::new();
    skin.write("big.csv", "#BAR\n".repeat(400_000).as_bytes());
    let path = skin.write(
        "play.lr2skin",
        format!("{HEADER}{}", include_line("big.csv").repeat(3)).as_bytes(),
    );
    assert!(matches!(
        load_play_error(&skin, &path),
        SkinError::IncludeLimit(_)
    ));
}

#[test]
fn including_the_same_file_a_few_times_is_allowed() {
    let skin = TempSkin::new();
    skin.write("part.csv", b"#BAR\n");
    let path = skin.write(
        "play.lr2skin",
        format!("{HEADER}{}", include_line("part.csv").repeat(3)).as_bytes(),
    );
    load_play_skin(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
    )
    .unwrap();
}

#[test]
fn include_cycle_is_an_error() {
    let skin = TempSkin::new();
    skin.write("loop.csv", b"#INCLUDE,.\\LR2files\\Theme\\T\\loop.csv\n");
    let path = skin.write(
        "play.lr2skin",
        format!("{HEADER}#INCLUDE,.\\LR2files\\Theme\\T\\loop.csv\n").as_bytes(),
    );
    let result = load_play_skin(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
    );
    assert!(matches!(result, Err(SkinError::IncludeCycle(_))));
}

#[test]
fn wildcard_uses_custom_file_default_then_sorted_first() {
    let skin = TempSkin::new();
    skin.write_cim("notes/Blue.cim", 1, 1);
    skin.write_cim("notes/Red.cim", 2, 2);
    skin.write_cim("bg/B.png.cim", 3, 3);
    skin.write_cim("bg/A.cim", 4, 4);
    skin.write_cim("cover/X.cim", 5, 5);
    let loaded = skin.load(&format!(
        "{HEADER}#CUSTOMFILE,Notes,.\\LR2files\\Theme\\T\\notes\\*.cim,red\n\
         #IMAGE,.\\LR2files\\Theme\\T\\notes\\*.cim\n\
         #IMAGE,.\\LR2files\\Theme\\T\\bg\\*.cim\n\
         #IMAGE,.\\LR2files\\Theme\\T\\cover\\*|1P|.cim\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n\
         #SRC_IMAGE,0,1,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n\
         #SRC_IMAGE,0,2,0,0,-1,-1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n"
    ));
    assert_eq!(
        image_sizes(&loaded),
        [Some((2, 2)), Some((4, 4)), Some((5, 5))]
    );
}

#[test]
fn custom_file_candidates_list_wildcard_matches_by_stem() {
    let skin = TempSkin::new();
    skin.write_cim("notes/Red.cim", 1, 1);
    skin.write_cim("notes/Blue.cim", 1, 1);
    skin.write_cim("notes/readme.txt", 1, 1);
    let file = CustomFile {
        title: "Notes".into(),
        path: ".\\LR2files\\Theme\\T\\NOTES\\*.cim".into(),
        default_name: None,
    };
    assert_eq!(
        custom_file_candidates(&file, &skin.skins_root()),
        ["Blue", "Red"]
    );
    let missing = CustomFile {
        path: ".\\LR2files\\Theme\\T\\none\\*.cim".into(),
        ..file
    };
    assert!(custom_file_candidates(&missing, &skin.skins_root()).is_empty());
}

#[test]
fn elements_collect_keyframes_and_drop_without_destination_or_image() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 8, 6);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n#IMAGE,.\\LR2files\\Theme\\T\\missing.cim\n\
         #SRC_IMAGE,0,0,1,2,-1,3,2,1,100,5,6,7,8\n\
         #DST_IMAGE,0,0,10,20,30,40,1,255,128,64,32,2,1,90,5,1000,41,-42,241,0\n\
         #DST_IMAGE,0,500,11,21,31,41,0,0,255,255,255\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n\
         #SRC_IMAGE,0,1,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n"
    ));
    let elements = image_elements(&loaded);
    assert_eq!(elements.len(), 1);
    let element = elements[0];
    assert_eq!(
        element.source,
        Source {
            image: 0,
            x: 0,
            y: 2,
            w: 8,
            h: 3,
            div_x: 2,
            div_y: 1,
            cycle_ms: 100,
            timer: 5,
            ops: [6, 7, 8],
        }
    );
    assert_eq!(element.keyframes.len(), 2);
    let first = element.keyframes[0];
    assert_eq!((first.x, first.y, first.w, first.h), (10, 20, 30, 40));
    assert_eq!((first.a, first.r, first.g, first.b), (255, 128, 64, 32));
    assert_eq!(
        (first.blend, first.filter, first.angle, first.center),
        (2, 1, 90, 5)
    );
    assert_eq!(
        (first.loop_ms, first.timer, first.ops),
        (1000, 41, [-42, 241, 0])
    );
    assert_eq!(element.keyframes[1].time_ms, 500);
    assert_eq!(element.draw_ops, [241]);
}

#[test]
fn note_sources_map_to_lanes_and_first_definition_wins() {
    let skin = TempSkin::new();
    skin.write_cim("notes.cim", 100, 100);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\notes.cim\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n\
         #SRC_NOTE,0,0,0,0,90,36,1,1,0,0,0,0,0\n\
         #SRC_NOTE,0,0,5,5,1,1,1,1,0,0,0,0,0\n\
         #SRC_NOTE,7,0,10,0,50,36,1,1,0,0,0,0,0\n\
         #SRC_NOTE,17,0,10,0,50,36,1,1,0,0,0,0,0\n\
         #SRC_LN_BODY,3,0,20,0,50,1,1,1,0,0,0,0,0\n\
         #SRC_LN_BODY_ACTIVE,3,0,30,0,50,1,1,1,0,0,0,0,0\n\
         #DST_NOTE,0,0,75,699,90,36,0,255,255,255,255\n\
         #DST_NOTE,0,0,999,699,90,36,0,255,255,255,255\n\
         #SRC_JUDGELINE,0,0,0,0,10,10,1,1,0,0,0,0,0\n#DST_JUDGELINE,0,0,0,713,431,10,0,255,255,255,255\n"
    ));
    assert_eq!(
        loaded.lanes[0].note.map(|source| (source.x, source.w)),
        Some((0, 90))
    );
    assert_eq!(loaded.lanes[7].note.map(|source| source.x), Some(10));
    assert!(loaded.lanes[1].note.is_none());
    assert_eq!(
        loaded.lanes[3].ln_body_active.map(|source| source.x),
        Some(20)
    );
    assert_eq!(
        loaded.lanes[3].ln_body_inactive.map(|source| source.x),
        Some(20)
    );
    let area = loaded.lanes[0].note_area.unwrap();
    assert_eq!((area.x, area.y, area.w, area.h), (75, 699, 90, 36));
    assert!(matches!(
        loaded.objects.as_slice(),
        [
            SkinObject::Image(_),
            SkinObject::Notes,
            SkinObject::JudgeLine(_)
        ]
    ));
}

#[test]
fn static_draw_ops_drop_elements_and_runtime_ops_are_kept() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 4, 4);
    let loaded = skin.load(&format!(
        "{HEADER}#CUSTOMOPTION,Side,900,1P,2P\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,1,0,1,1,0,255,255,255,255,0,0,0,0,0,0,901,0,0\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,2,0,1,1,0,255,255,255,255,0,0,0,0,0,0,900,!1243,0\n\
         #DST_IMAGE,0,10,2,0,1,1,0,255,255,255,255,0,0,0,0,0,0,901,0,0\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,3,0,1,1,0,255,255,255,255,0,0,0,0,0,0,!77777,0,0\n"
    ));
    let elements = image_elements(&loaded);
    let kept: Vec<(i32, &[i32])> = elements
        .iter()
        .map(|element| (element.keyframes[0].x, element.draw_ops.as_slice()))
        .collect();
    assert_eq!(kept, [(2, &[-1243][..]), (3, &[][..])]);
}

#[test]
fn now_judge_and_combo_map_lr2_indices_to_judgments() {
    let skin = TempSkin::new();
    skin.write_cim("judge.cim", 100, 100);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\judge.cim\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n\
         #SRC_NOWJUDGE_1P,5,0,0,0,50,20,1,3,60,46,0,0,0\n\
         #SRC_NOWJUDGE_1P,0,0,0,20,50,10,1,1,0,46,0,1,0\n\
         #DST_NOWJUDGE_1P,5,0,200,500,50,20,0,255,255,255,255,0,0,0,0,-1,46,0,0,0\n\
         #DST_NOWJUDGE_1P,5,500,200,500,50,20,0,255,255,255,255\n\
         #SRC_NOWCOMBO_1P,5,0,0,40,100,20,10,1,0,46,0,1,4,,2\n\
         #DST_NOWCOMBO_1P,5,0,60,0,10,20,0,255,255,255,255,0,0,0,0,-1,46,0,0,0\n\
         #SRC_NOWJUDGE_1P,9,0,0,0,1,1,1,1,0,0,0,0,0\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n"
    ));
    let [
        SkinObject::Image(_),
        SkinObject::NowJudge(now_judge),
        SkinObject::Image(_),
    ] = loaded.objects.as_slice()
    else {
        panic!("unexpected objects: {:?}", loaded.objects);
    };
    assert!(now_judge.shift_by_combo);
    let pgreat = now_judge.judgments[0].as_ref().unwrap();
    assert_eq!((pgreat.source.div_y, pgreat.keyframes.len()), (3, 2));
    assert!(now_judge.judgments[5].is_none(), "no DST for empty POOR");
    let combo = now_judge.combos[0].as_ref().unwrap();
    assert_eq!(
        (
            combo.digits,
            combo.align,
            combo.space_px,
            combo.element.keyframes[0].x
        ),
        (4, NumberAlign::Center, 2, 60)
    );
}

#[test]
fn bar_line_is_kept_apart_from_draw_order() {
    let skin = TempSkin::new();
    skin.write_cim("line.cim", 10, 10);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\line.cim\n\
         #SRC_LINE,0,0,0,0,10,2,1,1,0,0,0,0,0\n#DST_LINE,0,0,75,720,431,3,0,255,255,255,255\n\
         #SRC_LINE,2,0,0,0,10,2,1,1,0,0,0,0,0\n#DST_LINE,2,0,75,720,431,3,0,255,255,255,255\n"
    ));
    assert!(loaded.objects.is_empty());
    let bar_line = loaded.bar_line.unwrap();
    assert_eq!(
        (bar_line.keyframes.len(), bar_line.keyframes[0].y),
        (1, 720)
    );
}

#[test]
fn bga_area_keeps_draw_order_and_ignores_destination_time() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 4, 4);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #SRC_IMAGE,0,0,0,0,1,1,1,1,0,0,0,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n\
         #SRC_BGA\n\
         #DST_BGA,0,500,40,50,256,256,0,255,255,255,255,0,0,0,0,0,0,241,0,0\n\
         #SRC_BGA\n"
    ));
    let [SkinObject::Image(_), SkinObject::Bga(area)] = loaded.objects.as_slice() else {
        panic!("{:?}", loaded.objects);
    };
    assert_eq!(area.keyframes.len(), 1);
    let keyframe = area.keyframes[0];
    assert_eq!(
        (
            keyframe.time_ms,
            keyframe.x,
            keyframe.y,
            keyframe.w,
            keyframe.h
        ),
        (0, 40, 50, 256, 256)
    );
    assert_eq!(area.draw_ops, [241]);
}

#[test]
fn play_numbers_keep_value_id_cells_and_gauge_full_op() {
    let skin = TempSkin::new();
    skin.write_cim("num.cim", 100, 10);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\num.cim\n\
         #SRC_NUMBER,0,0,0,0,100,10,10,1,0,0,107,0,3\n\
         #DST_NUMBER,0,0,10,20,10,10,0,255,255,255,255,0,0,0,0,0,0,240,0,0\n\
         #SRC_NUMBER,0,0,0,0,100,10,10,1,0,0,407,0,1\n\
         #DST_NUMBER,0,0,40,20,10,10,0,255,255,255,255\n"
    ));
    let numbers: Vec<(i32, u32, i32, &[i32])> = loaded
        .objects
        .iter()
        .filter_map(|object| match object {
            SkinObject::Number(number) => Some((
                number.value_id,
                number.digits,
                number.element.keyframes[0].x,
                number.element.draw_ops.as_slice(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, [(107, 3, 10, &[240][..]), (407, 1, 40, &[][..])]);
}

#[test]
fn signed_number_with_empty_zeropadding_column_pins_sign_to_the_left() {
    let skin = TempSkin::new();
    skin.write_cim("parts.cim", 100, 100);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\parts.cim\n\
         #SRC_NUMBER,0,0,0,0,96,20,12,2,0,0,153,0,4,,\n#DST_NUMBER,0,0,0,0,8,10,0,255,255,255,255\n\
         #SRC_NUMBER,0,0,0,0,96,20,12,2,0,0,153,0,4,0\n#DST_NUMBER,0,0,0,0,8,10,0,255,255,255,255\n"
    ));
    let paddings: Vec<_> = loaded
        .objects
        .iter()
        .filter_map(|object| match object {
            SkinObject::Number(number) => Some((number.digits, number.padding)),
            _ => None,
        })
        .collect();
    assert_eq!(
        paddings,
        [(5, NumberPadding::FillerCell), (5, NumberPadding::Blank)]
    );
}

#[test]
fn play_skin_reads_text_graph_slider_covers_and_system_images() {
    let skin = TempSkin::new();
    skin.write_cim("parts.cim", 100, 100);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\parts.cim\n\
         #SRC_TEXT,0,2,12,2\n#DST_TEXT,0,0,50,60,400,24,0,255,255,255,255\n\
         #SRC_BARGRAPH,0,0,0,0,10,100,1,1,0,0,10,1\n#DST_BARGRAPH,0,0,5,5,10,100,0,255,255,255,255\n\
         #SRC_SLIDER,0,0,0,0,10,10,1,1,0,140,2,609,6,1\n#DST_SLIDER,0,0,41,47,10,10,0,255,255,255,255\n\
         #SRC_HIDDEN,0,0,0,0,100,100,1,1,0,0,723\n#DST_HIDDEN,0,0,75,723,100,100,0,255,255,255,255\n\
         #SRC_LIFT,0,0,0,0,100,100,1,1,0,0,,0\n#DST_LIFT,0,0,75,723,100,100,0,255,255,255,255\n\
         #SRC_IMAGE,0,100,0,0,-1,-1,1,1,0,0\n#DST_IMAGE,0,0,10,10,640,480,0,255,255,255,255\n\
         #SRC_IMAGE,0,110,0,0,1,1,1,1,0,0\n#DST_IMAGE,0,0,0,0,10,10,0,255,255,255,255\n"
    ));
    let objects = &loaded.objects;
    assert_eq!(objects.len(), 7);
    let SkinObject::Text(text) = &objects[0] else {
        panic!()
    };
    assert_eq!(
        (
            text.font,
            text.text_id,
            text.align,
            text.track.keyframes[0].y
        ),
        (Some(2), 12, TextAlign::Right, 60)
    );
    let SkinObject::BarGraph(graph) = &objects[1] else {
        panic!()
    };
    assert_eq!(
        (graph.value_id, graph.direction),
        (110, BarGraphDirection::Down)
    );
    let SkinObject::Slider(slider) = &objects[2] else {
        panic!()
    };
    assert_eq!(
        (slider.direction, slider.range_px, slider.value_id),
        (SliderDirection::Down, 609, 6)
    );
    let SkinObject::Hidden(hidden) = &objects[3] else {
        panic!()
    };
    assert_eq!(
        (
            hidden.disappear_line_y,
            hidden.line_follows_lift,
            hidden.follows_hidden_cover
        ),
        (Some(723), true, true)
    );
    let SkinObject::Hidden(lift) = &objects[4] else {
        panic!()
    };
    assert_eq!(
        (
            lift.disappear_line_y,
            lift.line_follows_lift,
            lift.follows_hidden_cover
        ),
        (None, false, false)
    );
    let SkinObject::Image(stage_file) = &objects[5] else {
        panic!()
    };
    assert_eq!(
        loaded.system_images,
        [SystemImageSlot {
            image: stage_file.source.image,
            kind: SystemImage::StageFile
        }]
    );
    assert!(loaded.images[stage_file.source.image].is_none());
    let SkinObject::Image(transparent) = &objects[6] else {
        panic!()
    };
    assert_eq!(
        *loaded.images[transparent.source.image]
            .as_ref()
            .unwrap()
            .rgba,
        [255, 0, 0, 0]
    );
}

#[test]
fn non_play_skin_is_rejected() {
    let skin = TempSkin::new();
    let path = skin.write("select.lr2skin", b"#INFORMATION,5,Select,maker\n");
    let result = load_play_skin(
        Path::new(&path),
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
    );
    assert!(matches!(
        result,
        Err(SkinError::WrongSkinType {
            expected: 0,
            found: 5
        })
    ));
}

fn load_select(skin: &TempSkin, text: &str) -> SelectSkin {
    let path = skin.write("select.lr2skin", text.as_bytes());
    load_select_skin(&path, &skin.skins_root(), &SkinSettings::default()).unwrap()
}

const SELECT_HEADER: &str = "#INFORMATION,5,Select,maker\n#RESOLUTION,2\n";

#[test]
fn select_skin_reads_bar_slots_parts_and_center() {
    let skin = TempSkin::new();
    skin.write_cim("bar.cim", 800, 240);
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\bar.cim\n\
         #SRC_BAR_BODY,0,0,0,0,800,60,1,1,0,0\n\
         #SRC_BAR_BODY,1,0,0,60,800,60,1,1,0,0\n\
         #DST_BAR_BODY_OFF,0,0,100,0,800,60,0,255,255,255,255\n\
         #DST_BAR_BODY_ON,1,0,90,60,800,60,0,255,255,255,255\n\
         #DST_BAR_BODY_OFF,1,0,100,60,800,60,0,255,255,255,255\n\
         #BAR_CENTER,1\n\
         #SRC_BAR_TITLE,2,0,0,2\n\
         #DST_BAR_TITLE,2,0,148,10,600,40,0,255,255,255,255\n\
         #SRC_BAR_LEVEL,3,0,0,120,430,38,10,1,0,0,0,2,2\n\
         #DST_BAR_LEVEL,3,0,30,11,43,38,0,255,255,255,255\n\
         #SRC_BAR_LAMP,0,0,0,180,48,60,1,1,0,0\n\
         #DST_BAR_LAMP,0,0,-7,-7,48,75,0,255,255,255,255\n\
         #SRC_BAR_LAMP,11,0,0,180,48,60,1,1,0,0\n"
    );
    let select = load_select(&skin, &text);
    assert_eq!(select.objects, [SelectObject::Bars]);
    let bar = &select.bar;
    assert_eq!(bar.center_slot, 1);
    assert_eq!(bar.bodies[BAR_BODY_SONG].unwrap().y, 0);
    assert_eq!(bar.bodies[BAR_BODY_FOLDER].unwrap().y, 60);
    assert!(bar.slots[0].off.is_some() && bar.slots[0].on.is_none());
    assert!(bar.slots[1].on.is_some() && bar.slots[1].off.is_some());
    assert!(bar.slots[2].off.is_none());
    let title = bar.titles[BAR_TITLE_SONG].as_ref().unwrap();
    assert_eq!(
        (title.font, title.align, title.track.keyframes[0].x),
        (Some(0), TextAlign::Right, 148)
    );
    let level = bar.levels[3].as_ref().unwrap();
    assert_eq!(
        (
            level.cells_per_frame,
            level.digits,
            level.align,
            level.padding
        ),
        (10, 2, NumberAlign::Center, NumberPadding::Blank)
    );
    assert_eq!(
        bar.lamps[BAR_LAMP_NO_PLAY]
            .as_ref()
            .unwrap()
            .keyframes
            .len(),
        1
    );
}

#[test]
fn select_skin_image_sets_pick_listed_sources_and_skip_unreadable_ones() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 40, 40);
    // 두 번째 #IMAGESET은 없는 이미지(gr 5)라 건너뛰고, 세 번째가 인덱스 1이 된다(beatoraja와 같다).
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #IMAGESET,0,0,0,0,10,10,1,1\n\
         #IMAGESET,0,5,0,10,10,10,1,1\n\
         #IMAGESET,0,0,0,20,10,20,1,2\n\
         #SRC_IMAGESET,100,21,42,2,1,0\n\
         #DST_IMAGE,0,0,5,6,10,10,0,255,255,255,255\n\
         #SRC_IMAGESET,0,0,40,2,0,7\n\
         #DST_IMAGE,0,0,5,6,10,10,0,255,255,255,255\n"
    );
    let select = load_select(&skin, &text);
    let [SelectObject::ImageSet(set)] = select.objects.as_slice() else {
        panic!("{:?}", select.objects);
    };
    assert_eq!(set.value_id, 42);
    let positions: Vec<(i32, i32, i32)> = set
        .sources
        .iter()
        .map(|source| (source.y, source.h, source.div_y))
        .collect();
    assert_eq!(positions, [(20, 20, 2), (0, 10, 1)]);
    assert!(
        set.sources
            .iter()
            .all(|source| (source.cycle_ms, source.timer) == (100, 21))
    );
    assert_eq!(set.element.source, set.sources[0]);
    assert_eq!(set.element.keyframes.len(), 1);
}

#[test]
fn select_skin_image_set_count_is_clamped_to_the_present_columns() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 40, 40);
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #IMAGESET,0,0,0,0,10,10,1,1\n\
         #SRC_IMAGESET,0,0,40,2000000000,0\n\
         #DST_IMAGE,0,0,5,6,10,10,0,255,255,255,255\n"
    );
    let select = load_select(&skin, &text);
    let [SelectObject::ImageSet(set)] = select.objects.as_slice() else {
        panic!("{:?}", select.objects);
    };
    assert_eq!(set.sources.len(), 1);
}

#[test]
fn select_skin_keeps_non_custom_ops_for_runtime_and_drops_false_custom_ones() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 4, 4);
    let text = format!(
        "{SELECT_HEADER}#CUSTOMOPTION,Back,900,A,B\n#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0\n#DST_IMAGE,0,0,0,0,4,4,0,255,255,255,255,0,0,0,0,0,0,2,-151,900\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0\n#DST_IMAGE,0,0,0,0,4,4,0,255,255,255,255,0,0,0,0,0,0,901\n"
    );
    let select = load_select(&skin, &text);
    let [SelectObject::Image(element)] = select.objects.as_slice() else {
        panic!("{:?}", select.objects);
    };
    assert_eq!(element.draw_ops, [2, -151]);
}

#[test]
fn select_bar_graph_adds_100_to_type_and_reads_direction() {
    let skin = TempSkin::new();
    skin.write_cim("bar.cim", 812, 100);
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\bar.cim\n\
         #SRC_BARGRAPH,0,0,0,0,812,23,1,1,0,0,47,0\n\
         #DST_BARGRAPH,0,0,85,999,812,23,0,255,255,255,255,2,0,0,0,150,0,200,0,0\n\
         #SRC_BARGRAPH,0,0,0,23,10,50,1,1,0,0,3,1\n\
         #DST_BARGRAPH,0,0,0,0,10,50,0,255,255,255,255\n\
         #SRC_BARGRAPH,0,100,0,0,10,10,1,1,0,0,47,0\n\
         #DST_BARGRAPH,0,0,0,0,10,10,0,255,255,255,255\n"
    );
    let select = load_select(&skin, &text);
    let graphs: Vec<(i32, BarGraphDirection, &[i32])> = select
        .objects
        .iter()
        .filter_map(|object| match object {
            SelectObject::BarGraph(graph) => Some((
                graph.value_id,
                graph.direction,
                graph.element.draw_ops.as_slice(),
            )),
            _ => None,
        })
        .collect();
    // 시스템 이미지(gr 100)를 쓰는 막대는 버린다.
    assert_eq!(
        graphs,
        [
            (147, BarGraphDirection::Right, &[200][..]),
            (103, BarGraphDirection::Down, &[][..])
        ]
    );
}

#[test]
fn select_skin_numbers_text_system_images_and_videos() {
    let skin = TempSkin::new();
    skin.write_cim("num.cim", 110, 10);
    skin.write("bg.mp4", b"not decoded here");
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\num.cim\n#IMAGE,.\\LR2files\\Theme\\T\\bg.mp4\n\
         #SRC_IMAGE,0,1,0,0,-1,-1,1,1,0,0\n#DST_IMAGE,0,0,0,0,1920,1080,0,255,255,255,255\n\
         #SRC_IMAGE,0,100,0,0,-1,-1,1,1,0,11\n#DST_IMAGE,0,0,10,10,640,480,0,255,255,255,255\n\
         #SRC_IMAGE,0,111,0,0,1,1,1,1,0,0\n#DST_IMAGE,0,0,0,0,10,10,0,255,255,255,255\n\
         #SRC_NUMBER,0,0,0,0,110,10,11,1,0,0,96,0,3,0,2\n#DST_NUMBER,0,0,5,5,10,10,0,255,255,255,255\n\
         #SRC_TEXT,0,3,10,1\n#DST_TEXT,0,0,50,50,400,40,0,255,255,255,255\n"
    );
    let select = load_select(&skin, &text);
    assert_eq!(select.videos.len(), 1);
    assert_eq!(select.videos[0].image, 1);
    assert!(select.images[1].is_none());
    let kinds: Vec<_> = select.objects.iter().collect();
    let SelectObject::Image(video) = kinds[0] else {
        panic!()
    };
    assert_eq!((video.source.image, video.source.w), (1, -1));
    let SelectObject::Image(stagefile) = kinds[1] else {
        panic!()
    };
    assert_eq!(
        select.system_images,
        [SystemImageSlot {
            image: stagefile.source.image,
            kind: SystemImage::StageFile
        }]
    );
    let SelectObject::Image(white) = kinds[2] else {
        panic!()
    };
    let white_image = select.images[white.source.image].as_ref().unwrap();
    assert_eq!(*white_image.rgba, [255; 4]);
    let SelectObject::Number(number) = kinds[3] else {
        panic!()
    };
    assert_eq!(
        (
            number.value_id,
            number.cells_per_frame,
            number.padding,
            number.align,
            number.space_px
        ),
        (96, 11, NumberPadding::FillerCell, NumberAlign::Right, 2)
    );
    let SelectObject::Text(text) = kinds[4] else {
        panic!()
    };
    assert_eq!(
        (text.font, text.text_id, text.align),
        (Some(3), 10, TextAlign::Center)
    );
}

#[test]
fn lr2_font_glyphs_point_at_appended_textures() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 2, 2);
    skin.write_cim("font/font_00.cim", 64, 40);
    skin.write(
        "font/font.lr2font",
        b"#S,40,\n#M,-2,\n#T,0,font_00.cim\n#T,1,missing.cim\n#R,65,0,7,0,10,38,\n#R,66,1,0,0,10,38,\n",
    );
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #LR2FONT,.\\LR2files\\Theme\\T\\font\\font.lr2font\n#LR2FONT,.\\LR2files\\Theme\\T\\none.lr2font\n"
    );
    let select = load_select(&skin, &text);
    assert_eq!(select.fonts.len(), 2);
    assert!(select.fonts[1].is_none());
    let font = select.fonts[0].as_ref().unwrap();
    assert_eq!((font.size_px, font.margin_px), (40, -2));
    let glyph = font.glyphs[&'A'];
    assert_eq!((glyph.image, glyph.x, glyph.w), (1, 7, 10));
    assert_eq!(select.images[1].as_ref().unwrap().width, 64);
    assert!(!font.glyphs.contains_key(&'B'));
}

#[test]
fn decide_skin_reads_scene_times_and_rejects_other_types() {
    let skin = TempSkin::new();
    skin.write_cim("bg.cim", 4, 4);
    let path = skin.write(
        "decide.lr2skin",
        b"#INFORMATION,6,Decide,maker\n#RESOLUTION,2\n\
          #STARTINPUT,500\n#SCENETIME,2500\n#FADEOUT,400\n\
          #IMAGE,.\\LR2files\\Theme\\T\\bg.cim\n\
          #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0\n\
          #DST_IMAGE,0,0,0,0,1920,1080,0,255,255,255,255\n",
    );
    let decide = load_decide_skin(&path, &skin.skins_root(), &SkinSettings::default()).unwrap();
    assert_eq!(
        (
            decide.scene_times.start_input_ms,
            decide.scene_times.scene_ms,
            decide.scene_times.fade_out_ms
        ),
        (500, 2500, 400)
    );
    assert_eq!(decide.objects.len(), 1);

    let select = skin.write("select.lr2skin", SELECT_HEADER.as_bytes());
    assert!(matches!(
        load_decide_skin(&select, &skin.skins_root(), &SkinSettings::default()),
        Err(SkinError::WrongSkinType {
            expected: DECIDE_SKIN_TYPE,
            found: MUSIC_SELECT_SKIN_TYPE
        })
    ));
}

fn load_cleared_result(skin: &TempSkin, body: &str) -> SelectSkin {
    let text = format!("#INFORMATION,7,Result,maker\n#RESOLUTION,2\n{body}");
    let path = skin.write("result.lr2skin", text.as_bytes());
    let cleared = SystemOps {
        enabled: [90].into_iter().collect(),
        disabled: [91].into_iter().collect(),
    };
    load_result_skin(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &cleared,
    )
    .unwrap()
}

#[test]
fn result_charts_use_the_chart_size_and_the_dst_y_as_the_bottom_edge() {
    let skin = TempSkin::new();
    let result = load_cleared_result(
        &skin,
        "#SRC_GAUGECHART_1P,0,111,0,0,1,1,1,1,0,0,514,253,500,750\n\
         #DST_GAUGECHART_1P,0,0,64,327,1,1,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n\
         #SRC_NOTECHART_1P,2,111,0,0,1,1,1,1,0,0,514,86,0,0,300,1,0,1\n\
         #DST_NOTECHART_1P,2,0,1343,414,1,1,0,255,255,255,255,0,0,0,0,0,0,90,0,0\n",
    );
    let [
        SelectObject::GaugeChart(gauge),
        SelectObject::NoteChart(notes),
    ] = result.objects.as_slice()
    else {
        panic!("unexpected objects {:?}", result.objects);
    };
    assert_eq!((gauge.line_width_px, gauge.delay_ms), (1, 250));
    let frame = gauge.element.keyframes[0];
    assert_eq!((frame.x, frame.y, frame.w, frame.h), (64, 74, 514, 253));
    let white = result.images[gauge.element.source.image].as_ref().unwrap();
    assert_eq!(
        (white.width, white.height, white.rgba.as_slice()),
        (1, 1, &[255u8; 4][..])
    );

    assert_eq!(notes.kind, NoteChartKind::EarlyLate);
    assert_eq!(notes.delay_ms, 300);
    assert!(notes.background_off && !notes.order_reverse && notes.no_gap && !notes.no_gap_x);
    let frame = notes.element.keyframes[0];
    assert_eq!((frame.x, frame.y, frame.w, frame.h), (1343, 328, 514, 86));
    assert_eq!(notes.element.source.image, gauge.element.source.image);
}

#[test]
fn result_buttons_group_cells_by_value_and_stretch_applies_to_following_images() {
    let skin = TempSkin::new();
    skin.write_cim("parts.cim", 60, 110);
    let result = load_cleared_result(
        &skin,
        "#IMAGE,.\\LR2files\\Theme\\T\\parts.cim\n\
         #SRC_BUTTON,0,0,0,0,60,110,6,11,192,0,370,0,0,0,11\n\
         #DST_BUTTON,0,0,10,20,10,10,0,255,255,255,255\n\
         #SRC_BUTTON,0,0,0,0,10,100,1,10,0,0,42,0,0,0\n\
         #DST_BUTTON,0,0,10,20,10,10,0,255,255,255,255\n\
         #STRETCH,3\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n\
         #DST_IMAGE,0,0,0,0,1920,1080,0,255,255,255,255\n\
         #STRETCH,-1\n\
         #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0,0,0,0\n\
         #DST_IMAGE,0,0,0,0,1920,1080,0,255,255,255,255\n",
    );
    let [
        SelectObject::ImageIndex(lamp),
        SelectObject::ImageIndex(random),
        SelectObject::Image(stretched),
        SelectObject::Image(plain),
    ] = result.objects.as_slice()
    else {
        panic!("unexpected objects {:?}", result.objects);
    };
    assert_eq!((lamp.value_id, lamp.cells_per_value), (370, 6));
    assert_eq!(lamp.element.source.ops, [0; 3]);
    assert!(lamp.element.draw_ops.is_empty());
    assert_eq!((random.value_id, random.cells_per_value), (42, 1));
    assert_eq!(stretched.stretch, StretchType::FitOuterTrimmed);
    assert_eq!(plain.stretch, StretchType::Stretch);
}

#[test]
fn result_skin_reads_numbers_and_rejects_other_types() {
    let skin = TempSkin::new();
    skin.write_cim("num.cim", 100, 10);
    let path = skin.write(
        "result.lr2skin",
        b"#INFORMATION,7,Result,maker\n#RESOLUTION,2\n\
          #IF,90\n#STARTINPUT,600,2000\n#ENDIF\n#IF,91\n#STARTINPUT,300\n#ENDIF\n#FADEOUT,500\n\
          #IMAGE,.\\LR2files\\Theme\\T\\num.cim\n\
          #SRC_NUMBER,0,0,0,0,100,10,10,1,0,0,71,0,5,0,0\n\
          #DST_NUMBER,0,0,10,20,10,10,0,255,255,255,255\n\
          #SRC_GAUGECHART_1P,0,0,0,0,10,10,1,1,0,0,300,100,0,1000\n\
          #DST_GAUGECHART_1P,0,0,0,0,300,100,0,255,255,255,255\n",
    );
    let cleared = SystemOps {
        enabled: [90].into_iter().collect(),
        disabled: [91].into_iter().collect(),
    };
    let result = load_result_skin(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &cleared,
    )
    .unwrap();
    assert_eq!(
        (
            result.scene_times.start_input_ms,
            result.scene_times.fade_out_ms
        ),
        (600, 500)
    );
    assert_eq!(result.objects.len(), 2);
    assert!(matches!(
        &result.objects[0],
        SelectObject::Number(number) if number.value_id == 71
    ));
    assert!(matches!(
        &result.objects[1],
        SelectObject::GaugeChart(chart) if chart.delay_ms == 1000 && chart.element.keyframes.len() == 1
    ));

    let failed = SystemOps {
        enabled: [91].into_iter().collect(),
        disabled: [90].into_iter().collect(),
    };
    let result =
        load_result_skin(&path, &skin.skins_root(), &SkinSettings::default(), &failed).unwrap();
    assert_eq!(result.scene_times.start_input_ms, 300);

    let select = skin.write("select.lr2skin", SELECT_HEADER.as_bytes());
    assert!(matches!(
        load_result_skin(
            &select,
            &skin.skins_root(),
            &SkinSettings::default(),
            &cleared
        ),
        Err(SkinError::WrongSkinType {
            expected: RESULT_SKIN_TYPE,
            found: MUSIC_SELECT_SKIN_TYPE
        })
    ));
}

#[test]
fn select_note_and_bpm_charts_use_the_chart_size_and_the_dst_y_as_the_bottom_edge() {
    let skin = TempSkin::new();
    // LITONE5 select.lr2skin과 같은 줄.
    let text = format!(
        "{SELECT_HEADER}#SRC_NOTECHART,0,111,0,0,0,0,0,0,0,0,848,202,0,0,300,1,0,1,,,\n\
         #DST_NOTECHART,0,0,67,1031,0,0,0,0,255,255,255,1,0,0,0,150,0,2,921,0,\n\
         #SRC_BPMCHART,848,202,300,2,00ff00,0000ff,ff0000,#ffff00,,7f7f7f,,,,,,,,,,,\n\
         #DST_BPMCHART,0,0,67,1031,0,0,0,0,255,255,255,1,0,0,0,150,0,2,921,0,\n"
    );
    let select = load_select(&skin, &text);
    let [SelectObject::NoteChart(notes), SelectObject::BpmChart(bpm)] = select.objects.as_slice()
    else {
        panic!("unexpected objects {:?}", select.objects);
    };
    assert_eq!((notes.kind, notes.delay_ms), (NoteChartKind::Notes, 300));
    assert!(notes.background_off && notes.no_gap);
    let frame = notes.element.keyframes[0];
    assert_eq!((frame.x, frame.y, frame.w, frame.h), (67, 829, 848, 202));

    assert_eq!((bpm.delay_ms, bpm.line_width_px), (300, 2));
    assert_eq!(bpm.colors[BPM_CHART_COLOR_OTHER], [0xff, 0xff, 0]);
    // 빈 칸은 beatoraja 기본 색이다.
    assert_eq!(bpm.colors[BPM_CHART_COLOR_STOP], [0xff, 0, 0xff]);
    assert_eq!(bpm.colors[BPM_CHART_COLOR_TRANSITION], [0x7f, 0x7f, 0x7f]);
    let frame = bpm.element.keyframes[0];
    assert_eq!((frame.x, frame.y, frame.w, frame.h), (67, 829, 848, 202));
    assert_eq!(bpm.element.source.image, notes.element.source.image);
}

#[test]
fn select_slider_player_lamps_and_last_bar_graph_are_read_and_rival_parts_are_ignored() {
    let skin = TempSkin::new();
    skin.write_cim("parts.cim", 200, 200);
    let text = format!(
        "{SELECT_HEADER}#IMAGE,.\\LR2files\\Theme\\T\\parts.cim\n\
         #SRC_SLIDER,0,0,0,0,56,95,1,1,0,0,2,430,1\n\
         #DST_SLIDER,0,0,1842,281,56,95,2,255,255,255,255\n\
         #SRC_BAR_MY_LAMP,1,0,0,0,48,46,1,1,0,0\n\
         #DST_BAR_MY_LAMP,1,0,-7,-7,48,46,0,255,255,255,255\n\
         #SRC_BAR_RIVAL_LAMP,1,0,0,46,48,46,1,1,0,0\n\
         #DST_BAR_RIVAL_LAMP,1,0,-7,21,48,46,0,255,255,255,255\n\
         #SRC_BAR_TROPHY,0,0,0,0,40,40,1,1,0,0\n\
         #SRC_BAR_GRAPH,0,0,0,0,11,60,11,6,192,0\n\
         #SRC_BAR_GRAPH,1,0,0,60,28,10,28,2,0,0\n\
         #DST_BAR_GRAPH,0,0,300,40,-200,-8,0,255,255,255,255\n"
    );
    let select = load_select(&skin, &text);
    let [SelectObject::Slider(slider)] = select.objects.as_slice() else {
        panic!("unexpected objects {:?}", select.objects);
    };
    assert_eq!(
        (slider.direction, slider.range_px, slider.value_id),
        (SliderDirection::Down, 430, 1)
    );
    assert_eq!(slider.element.keyframes[0].x, 1842);
    assert!(select.bar.lamps[1].is_none());
    assert_eq!(
        select.bar.player_lamps[1].as_ref().unwrap().keyframes[0].y,
        -7
    );
    // beatoraja처럼 막대는 하나이고 마지막 `#SRC_BAR_GRAPH`(DJ LEVEL 분포)가 이긴다.
    assert_eq!(select.bar.graph_kind, crate::BarGraphKind::Rank);
    let graph = select.bar.graph.as_ref().unwrap();
    assert_eq!((graph.source.div_x, graph.source.div_y), (28, 2));
    let frame = graph.keyframes[0];
    assert_eq!((frame.x, frame.y, frame.w, frame.h), (100, 32, 200, 8));
}

#[test]
fn play_charts_timing_and_buttons_use_the_chart_size_and_value_cells() {
    let skin = TempSkin::new();
    skin.write_cim("button.cim", 40, 10);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\button.cim\n\
         #SRC_NOTECHART_1P,1,111,0,0,1,1,1,1,0,41,560,150,0,500,500,1,1,1\n\
         #DST_NOTECHART_1P,0,0,100,400,1,1,0,255,255,255,255,0,0,0,0,0,0,0,0,0,43\n\
         #SRC_BPMCHART,560,150,500,2,00ff00,0000ff,ff0000,ffff00,ff00ff,7f7f7f\n\
         #DST_BPMCHART,0,0,100,400,1,1,0,255,255,255,255\n\
         #SRC_TIMING_1P,0,0,0,560,125,250,9,00ff00ff,ffffff,0088ffcc,zz,ffff00cc,ff8800cc,ff0000cc,1,1\n\
         #DST_TIMING_1P,0,0,100,600,1,1,0,255,255,255,255\n\
         #SRC_BUTTON,0,0,0,0,40,10,4,1,0,0,72,0,0,0,2\n\
         #DST_BUTTON,0,0,10,20,20,10,0,255,255,255,255\n"
    ));
    let [
        SkinObject::NoteChart(notes),
        SkinObject::BpmChart(bpm),
        SkinObject::TimingChart(timing),
        SkinObject::ImageIndex(button),
    ] = loaded.objects.as_slice()
    else {
        panic!("{:?}", loaded.objects);
    };
    assert_eq!(notes.kind, NoteChartKind::Judge);
    assert_eq!(notes.element.offset_ids, [43]);
    let keyframe = notes.element.keyframes[0];
    assert_eq!((keyframe.y, keyframe.w, keyframe.h), (250, 560, 150));
    assert_eq!(bpm.element.keyframes[0].y, 250);
    let keyframe = timing.element.keyframes[0];
    assert_eq!((keyframe.y, keyframe.w, keyframe.h), (475, 560, 125));
    assert_eq!(
        (
            timing.judge_width_ms,
            timing.line_width_px,
            timing.draw_decay
        ),
        (250, 4, true)
    );
    assert_eq!(timing.colors[TIMING_COLOR_LINE], [0x00, 0xff, 0x00, 0xff]);
    assert_eq!(timing.colors[TIMING_COLOR_CENTER], [0xff, 0xff, 0xff, 0xff]);
    assert_eq!(
        timing.colors[TIMING_COLOR_PGREAT + 1],
        [0xff, 0x00, 0x00, 0xff]
    );
    assert_eq!(timing.colors[TIMING_COLOR_COUNT - 1], [0; 4]);
    assert_eq!((button.value_id, button.cells_per_value), (72, 2));
}

#[test]
fn bpm_and_stop_lines_and_note_area_read_offset_ids() {
    let skin = TempSkin::new();
    skin.write_cim("line.cim", 10, 10);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\line.cim\n\
         #SRC_LINE,2,0,0,0,10,2,1,1,0,0\n#DST_LINE,2,0,75,720,431,3,0,255,255,255,255,0,0,0,0,0,0,0,0,0,49\n\
         #SRC_LINE,4,0,0,0,10,2,1,1,0,0\n#DST_LINE,4,0,75,720,431,3,0,255,255,255,255\n\
         #SRC_LINE,6,0,0,0,10,2,1,1,0,0\n\
         #SRC_NOTE,1,0,0,0,10,2,1,1,0,0\n\
         #DST_NOTE,1,0,10,700,20,10,0,255,255,255,255,0,0,0,0,0,0,0,0,0,49\n\
         #DST_NOTE,2,0,30,700,20,10,0,255,255,255,255,0,0,0,0,0,0,0,0,0,50\n"
    ));
    assert!(loaded.bar_line.is_none());
    assert_eq!(loaded.bpm_line.unwrap().offset_ids, [OFFSET_LIFT, 49]);
    assert_eq!(loaded.stop_line.unwrap().offset_ids, [OFFSET_LIFT]);
    assert_eq!(loaded.note_offset_ids, [OFFSET_NOTES_1P, 49]);
}

#[test]
fn resolution_override_replaces_the_header_resolution() {
    let skin = TempSkin::new();
    let settings = SkinSettings {
        resolution_override: Some(SkinResolution {
            width_px: 1920,
            height_px: 1080,
        }),
        ..SkinSettings::default()
    };
    let loaded = skin.load_with(HEADER, &settings);
    assert_eq!(loaded.header.resolution.width_px, 1920);
    let unchanged = skin.load_with(HEADER, &SkinSettings::default());
    assert_eq!(unchanged.header.resolution.width_px, 1280);
}

#[test]
fn custom_offsets_take_user_values_only_on_allowed_axes() {
    let skin = TempSkin::new();
    let offset = SkinOffset {
        x: 5,
        y: 6,
        w: 7,
        h: 8,
        r: 9,
        a: -10,
    };
    let settings = SkinSettings {
        offsets: [
            ("Frame".to_owned(), offset),
            ("Judge offset".to_owned(), offset),
        ]
        .into(),
        ..SkinSettings::default()
    };
    let loaded = skin.load_with(
        &format!("{HEADER}#CUSTOMOFFSET,Frame,40,1,0,1,0,0,1\n#CUSTOMOFFSET,Lane,41\n"),
        &settings,
    );
    let titles: Vec<&str> = loaded
        .header
        .custom_offsets
        .iter()
        .map(|offset| offset.title.as_str())
        .collect();
    assert_eq!(titles, ["Frame", "Lane", "Notes offset", "Judge offset"]);
    assert_eq!(
        loaded.offsets.get(40),
        SkinOffset {
            x: 5,
            w: 7,
            a: -10,
            ..SkinOffset::default()
        }
    );
    assert_eq!(loaded.offsets.get(41), SkinOffset::default());
    assert_eq!(
        loaded.offsets.get(OFFSET_JUDGE_1P),
        SkinOffset { r: 0, ..offset }
    );
}

#[test]
fn setoption_changes_later_conditions_and_play_timings_are_read() {
    let skin = TempSkin::new();
    skin.write_cim("a.cim", 4, 4);
    let loaded = skin.load(&format!(
        "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
         #SETOPTION,900,1\n#JUDGETIMER,2\n#FINISHMARGIN,1500\n#DST_NOTE2,600\n#DST_NOTE_EXPANSION_RATE,120,120\n\
         #STRETCH,1\n\
         #IF,900\n#SRC_IMAGE,0,0,0,0,1,1,1,1,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n#ENDIF\n\
         #IF,901\n#SRC_IMAGE,0,0,0,0,1,1,1,1,0,0\n#DST_IMAGE,0,0,0,0,1,1,0,255,255,255,255\n#ENDIF\n\
         #SRC_SLIDER_REFNUMBER,0,0,0,0,1,1,1,1,0,0,1,100,313,0,1,9999\n\
         #DST_SLIDER,0,0,0,0,1,1,0,255,255,255,255\n"
    ));
    let images = image_elements(&loaded);
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].stretch, StretchType::FitInner);
    assert_eq!(loaded.judge_timer, 2);
    assert_eq!(loaded.scene_times.finish_margin_ms, 1500);
    let Some(SkinObject::Slider(slider)) = loaded.objects.last() else {
        panic!("{:?}", loaded.objects);
    };
    assert_eq!(
        (slider.value_id, slider.number_range),
        (313, Some([1, 9999]))
    );
}

fn play_skin_with_font(skin: &TempSkin) -> PathBuf {
    skin.write_cim("a.cim", 2, 2);
    skin.write_cim("font/font_00.cim", 64, 40);
    skin.write_cim("font/font_01.cim", 32, 40);
    skin.write(
        "font/font.lr2font",
        b"#S,40,\n#M,0,\n#T,0,font_00.cim\n#T,1,font_01.cim\n#R,65,0,7,0,10,38,\n#R,66,1,0,0,10,38,\n",
    );
    skin.write(
        "play.lr2skin",
        format!(
            "{HEADER}#IMAGE,.\\LR2files\\Theme\\T\\a.cim\n\
             #LR2FONT,.\\LR2files\\Theme\\T\\font\\font.lr2font\n\
             #SRC_IMAGE,0,0,0,0,-1,-1,1,1,0,0\n\
             #DST_IMAGE,0,0,0,0,2,2,0,255,255,255,255\n"
        )
        .as_bytes(),
    )
}

#[test]
fn font_chars_read_only_the_textures_of_those_chars() {
    let skin = TempSkin::new();
    let path = play_skin_with_font(&skin);
    let chars = BTreeSet::from(['A']);
    let loaded = load_play_skin_with(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
        PlaySkinLoad {
            font_chars: Some(&chars),
            ..PlaySkinLoad::default()
        },
    )
    .unwrap();
    let font = loaded.fonts[0].as_ref().unwrap();
    assert!(font.glyphs.contains_key(&'A'));
    assert!(!font.glyphs.contains_key(&'B'));
    assert_eq!(image_sizes(&loaded), [Some((2, 2)), Some((64, 40))]);
    let names: Vec<Option<String>> = loaded
        .image_paths
        .iter()
        .map(|path| {
            path.as_ref()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    assert_eq!(
        names,
        [Some("a.cim".to_owned()), Some("font_00.cim".to_owned())]
    );

    let all = load_play_skin(
        &path,
        &skin.skins_root(),
        &SkinSettings::default(),
        &SystemOps::default(),
    )
    .unwrap();
    assert!(all.fonts[0].as_ref().unwrap().glyphs.contains_key(&'B'));
    assert_eq!(all.images.len(), 3);
    assert_eq!(all.image_paths.len(), 3);
}

#[test]
fn cached_images_share_pixels_and_build_the_same_skin() {
    let skin = TempSkin::new();
    let path = play_skin_with_font(&skin);
    let settings = SkinSettings::default();
    let ops = SystemOps::default();
    let cache = preload_play_skin_images(&path, &skin.skins_root(), &settings, &ops, None).unwrap();
    assert_eq!(cache.len(), 3);
    let cached = load_play_skin_with(
        &path,
        &skin.skins_root(),
        &settings,
        &ops,
        PlaySkinLoad {
            image_cache: Some(&cache),
            ..PlaySkinLoad::default()
        },
    )
    .unwrap();
    let uncached = load_play_skin(&path, &skin.skins_root(), &settings, &ops).unwrap();
    assert_eq!(cached, uncached);
    let image_path = cached.image_paths[0].as_ref().unwrap();
    let shared = cache.get(image_path).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &shared.rgba,
        &cached.images[0].as_ref().unwrap().rgba
    ));
}

#[test]
fn include_pointing_at_a_fifo_fails_without_blocking() {
    let skin = TempSkin::new();
    let fifo = skin.skins_root().join("T/fifo.csv");
    match std::process::Command::new("mkfifo").arg(&fifo).status() {
        Ok(status) if status.success() => {}
        result => {
            eprintln!("skipping: mkfifo unavailable ({result:?})");
            return;
        }
    }
    let path = skin.write(
        "play.lr2skin",
        format!("{HEADER}{}", include_line("fifo.csv")).as_bytes(),
    );
    let skins_root = skin.skins_root();
    let (sender, receiver) = std::sync::mpsc::channel();
    // 막히면 테스트가 끝나지 않으므로 다른 스레드에서 읽고 시간 제한을 둔다.
    std::thread::spawn(move || {
        let result = load_play_skin(
            &path,
            &skins_root,
            &SkinSettings::default(),
            &SystemOps::default(),
        );
        let _ = sender.send(matches!(result, Err(SkinError::Io { .. })));
    });
    let failed_with_io_error = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("loading the skin blocked on the FIFO");
    assert!(failed_with_io_error);
}
