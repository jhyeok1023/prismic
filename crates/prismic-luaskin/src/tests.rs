use std::path::{Path, PathBuf};

use prismic_skin::{SkinSettings, SystemOps};

use super::*;
use crate::sandbox::Sandbox;

/// 개발 환경의 ModernChic(배포 스킨이라 저장소에 넣지 않는다). 없으면 그 테스트는 건너뛴다.
pub(crate) fn modern_chic() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/Skins/ModernChic");
    dir.is_dir().then_some(dir)
}

fn temp_skin_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prismic-luaskin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn reads_modern_chic_headers() {
    let Some(dir) = modern_chic() else { return };
    for (file, skin_type) in [
        ("play7_hw.luaskin", SEVEN_KEY_PLAY_SKIN_TYPE),
        ("musicselect.luaskin", MUSIC_SELECT_SKIN_TYPE),
        ("decide.luaskin", DECIDE_SKIN_TYPE),
        ("result.luaskin", RESULT_SKIN_TYPE),
    ] {
        let header = read_skin_header(&dir.join(file)).unwrap();
        assert_eq!(header.skin_type, skin_type, "{file}");
        assert_eq!(header.resolution.width_px, 1920, "{file}");
        assert!(!header.custom_options.is_empty(), "{file}");
    }
}

#[test]
fn runs_modern_chic_play_script() {
    let Some(dir) = modern_chic() else { return };
    let loaded = load(
        &dir.join("play7_hw.luaskin"),
        &SkinSettings::default(),
        SEVEN_KEY_PLAY_SKIN_TYPE,
        &SystemOps::default(),
        &|op| prismic_skin::ops::is_runtime_op(op),
    )
    .unwrap();
    assert!(loaded.doc.destination.len() > 100);
    assert!(loaded.doc.note.is_some());
    assert!(!loaded.doc.source.is_empty());
}

#[test]
fn runs_modern_chic_screen_scripts() {
    let Some(dir) = modern_chic() else { return };
    for (file, skin_type) in [
        ("musicselect.luaskin", MUSIC_SELECT_SKIN_TYPE),
        ("decide.luaskin", DECIDE_SKIN_TYPE),
        ("result.luaskin", RESULT_SKIN_TYPE),
    ] {
        let loaded = load(
            &dir.join(file),
            &SkinSettings::default(),
            skin_type,
            &SystemOps::default(),
            &|_| true,
        )
        .unwrap_or_else(|error| panic!("{file}: {error}"));
        assert!(!loaded.doc.destination.is_empty(), "{file}");
    }
}

#[test]
fn sandbox_blocks_paths_outside_skin_folder() {
    let dir = temp_skin_dir("escape");
    std::fs::write(
        dir.join("probe.lua"),
        r#"
        local results = {}
        results.parent = io.open("../escape-target.txt", "r") == nil
        results.absolute = io.open("/etc/hostname", "r") == nil
        results.write_outside = io.open("../written.txt", "w") == nil
        results.execute = os.execute == nil
        results.getenv = os.getenv == nil
        results.debug = debug == nil
        results.loadlib = package.loadlib == nil
        results.dofile = not pcall(dofile, "/etc/hostname")
        results.require = not pcall(require, "..escape")
        results.bytecode = load(string.dump(function() end)) == nil
        results.http = main_state.http_get_lines("http://example.com") == nil
        results.inside = io.open("probe.lua", "r") ~= nil
        return results
        "#,
    )
    .unwrap();
    std::fs::write(dir.parent().unwrap().join("escape-target.txt"), "secret").unwrap();
    let sandbox = Sandbox::new(&dir).unwrap();
    let probe = Rc::new(Probe {
        ops: OpContext {
            fixed: BTreeMap::new(),
            is_runtime: Box::new(|_| false),
        },
        state: RefCell::new(ProbeState::default()),
        observed_timers: RefCell::default(),
        offsets: BTreeMap::new(),
        screen_size: [1280, 720],
    });
    install_main_state(&sandbox, &probe).unwrap();
    let Value::Table(results) = sandbox.run_file(Path::new("probe.lua")).unwrap() else {
        panic!("probe did not return a table");
    };
    for pair in results.pairs::<String, bool>() {
        let (name, ok) = pair.unwrap();
        assert!(ok, "sandbox check failed: {name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sandbox_stops_infinite_loop() {
    let dir = temp_skin_dir("loop");
    std::fs::write(dir.join("loop.lua"), "while true do end").unwrap();
    let sandbox = Sandbox::new(&dir).unwrap();
    sandbox.set_deadline_for_test(std::time::Duration::from_millis(100));
    assert!(
        sandbox
            .run_file_without_reset(Path::new("loop.lua"))
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// CLI가 넘기는 상대 경로 스킨도 소스를 찾을 수 있어야 한다(상대 경로면 소스 해석이 `/` 기준이 되어 모든 이미지를 잃었다).
#[test]
fn skin_dir_is_absolute_for_relative_skin_path() {
    assert!(skin_dir_of(Path::new("Skins/ModernChic/play7_hw.luaskin")).is_absolute());
}

/// 스킨 폴더 안의 끊어진 링크로 폴더 밖 파일을 만들 수 없어야 한다.
#[test]
fn sandbox_refuses_writes_through_dangling_symlink() {
    let dir = temp_skin_dir("dangling");
    let outside = dir.parent().unwrap().join(format!(
        "prismic-luaskin-dangling-target-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&outside);
    std::os::unix::fs::symlink(&outside, dir.join("link.txt")).unwrap();
    std::fs::write(
        dir.join("probe.lua"),
        r#"
        local file = io.open("link.txt", "w")
        if file then file:write("payload"):close() end
        return file == nil
        "#,
    )
    .unwrap();
    let sandbox = Sandbox::new(&dir).unwrap();
    let refused = sandbox.run_file(Path::new("probe.lua")).unwrap();
    assert!(matches!(refused, Value::Boolean(true)));
    assert!(!outside.exists());
}

/// `io` 버퍼는 Lua 메모리 상한 밖이므로 따로 상한을 둔다.
#[test]
fn sandbox_limits_io_buffer_growth() {
    let dir = temp_skin_dir("io-budget");
    std::fs::write(
        dir.join("probe.lua"),
        r#"
        local file = io.open("big.txt", "w")
        local chunk = string.rep("a", 1024 * 1024)
        return pcall(function()
            for _ = 1, 1024 do file:write(chunk) end
        end)
        "#,
    )
    .unwrap();
    let sandbox = Sandbox::new(&dir).unwrap();
    let finished = sandbox.run_file(Path::new("probe.lua")).unwrap();
    assert!(matches!(finished, Value::Boolean(false)));
}

/// 커스텀 파일 경로의 `\`는 `/`로 바꿔야 소스 경로와 같은 키가 되어 사용자 선택이 적용된다.
#[test]
fn custom_file_path_uses_forward_slashes() {
    let dir = temp_skin_dir("filepath");
    std::fs::write(
        dir.join("test.luaskin"),
        r#"
        return {
            type = 6, name = "test", w = 1920, h = 1080,
            filepath = {{name = "Background", path = "customize\\bg\\*.png"}},
        }
        "#,
    )
    .unwrap();
    let header = read_skin_header(&dir.join("test.luaskin")).unwrap();
    let [file] = header.custom_files.as_slice() else {
        panic!("expected one custom file, got {:?}", header.custom_files);
    };
    assert!(file.path.ends_with("customize/bg/*.png"), "{}", file.path);
}
