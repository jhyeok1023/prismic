//! `.pskin` 파일을 읽어 펼치고 컴파일한다.

use std::path::{Component, Path, PathBuf};

use crate::compile::{self, Compiled, Settings};
use crate::expand::{self, Includes};
use crate::syntax;
use crate::tree::{Diagnostic, Diagnostics, Loc, Node, SourceFiles};

/// `.pskin` 파일 하나의 크기 상한. 손으로 쓰는 문서라 넉넉하다.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// `path`의 `.pskin`을 읽어 컴파일한다. 경로는 그 파일의 폴더(스킨 폴더) 밖으로 나갈 수 없다.
///
/// # Errors
///
/// 파일을 읽지 못함, 문법·펼치기·컴파일 오류. 오류마다 파일·줄·열이 붙는다.
pub fn load(path: &Path, settings: &Settings) -> Result<Compiled, Diagnostics> {
    let skin_dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut files = SourceFiles::default();
    let root_file = files.add(path.to_path_buf());
    let fail = |files: SourceFiles, items: Vec<Diagnostic>| Diagnostics { files, items };
    let nodes = match read_nodes(path, root_file) {
        Ok(nodes) => nodes,
        Err(items) => return Err(fail(files, items)),
    };
    let root_key = canonical_key(path);
    let mut includes = FsIncludes {
        skin_dir: &skin_dir,
        files: &mut files,
    };
    let expanded = match expand::expand(&nodes, &root_key, &mut includes) {
        Ok(expanded) => expanded,
        Err(items) => return Err(fail(files, items)),
    };
    match compile::compile(&expanded, &skin_dir, settings) {
        Ok(compiled) => Ok(Compiled { files, ..compiled }),
        Err(items) => Err(fail(files, items)),
    }
}

fn read_nodes(path: &Path, file: u32) -> Result<Vec<Node>, Vec<Diagnostic>> {
    let at_file = Loc {
        file,
        line: 0,
        column: 0,
    };
    let bytes = prismic_fs::read_regular_file(path, MAX_FILE_BYTES)
        .map_err(|error| vec![Diagnostic::new(at_file, format!("cannot read: {error}"))])?;
    let text =
        String::from_utf8(bytes).map_err(|_| vec![Diagnostic::new(at_file, "not UTF-8 text")])?;
    syntax::parse(&text, file)
}

fn canonical_key(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

struct FsIncludes<'a> {
    skin_dir: &'a Path,
    files: &'a mut SourceFiles,
}

impl Includes for FsIncludes<'_> {
    fn load(&mut self, from: Loc, path: &str) -> Result<(Vec<Node>, String), Diagnostic> {
        let relative = Path::new(path);
        let safe = !path.is_empty()
            && relative
                .components()
                .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
        if !safe {
            return Err(Diagnostic::new(
                from,
                format!("include path '{path}' must stay inside the skin folder"),
            ));
        }
        let resolved: PathBuf = self.skin_dir.join(relative);
        if let (Ok(real), Ok(root)) = (resolved.canonicalize(), self.skin_dir.canonicalize())
            && !real.starts_with(&root)
        {
            return Err(Diagnostic::new(
                from,
                format!("include path '{path}' leaves the skin folder"),
            ));
        }
        let file = self.files.add(resolved.clone());
        let nodes = read_nodes(&resolved, file).map_err(|mut errors| errors.swap_remove(0))?;
        Ok((nodes, canonical_key(&resolved)))
    }
}
