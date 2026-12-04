use std::path::{Path, PathBuf};

/// LR2 스킨 경로(`.\LR2files\Theme\...`)를 실제 파일로 바꾼다.
pub(crate) struct PathResolver<'a> {
    pub(crate) skins_root: &'a Path,
    /// (정규화한 패턴, 고른 파일 이름). 패턴은 소문자로 비교한다.
    pub(crate) file_choices: Vec<(String, Option<String>)>,
}

const THEME_PREFIX: &str = "lr2files/theme/";
const RANDOM_CHOICE: &str = "random";

impl PathResolver<'_> {
    pub(crate) fn resolve(&self, raw: &str) -> Option<PathBuf> {
        let normalized = normalize(raw);
        let Some((dir_part, file_pattern)) = normalized.rsplit_once('/') else {
            return self.resolve_without_wildcard(&normalized);
        };
        if !file_pattern.contains('*') {
            return self.resolve_without_wildcard(&normalized);
        }
        let dir = find_case_insensitive(&self.base_path(dir_part))?;
        let choice = self
            .file_choices
            .iter()
            .find(|(pattern, _)| pattern.eq_ignore_ascii_case(&normalized))
            .and_then(|(_, choice)| choice.as_deref());
        pick_wildcard_file(&dir, file_pattern, choice)
    }

    /// 와일드카드 경로 `raw`에 맞는 파일을 정렬 순서로 돌려준다. 와일드카드가 없거나 폴더가 없으면 빈 목록이다.
    pub(crate) fn wildcard_candidates(&self, raw: &str) -> Vec<PathBuf> {
        let normalized = normalize(raw);
        let Some((dir_part, file_pattern)) = normalized.rsplit_once('/') else {
            return Vec::new();
        };
        let Some(dir) = find_case_insensitive(&self.base_path(dir_part)) else {
            return Vec::new();
        };
        wildcard_matches(&dir, file_pattern)
            .unwrap_or_default()
            .into_iter()
            .map(|(entry, _)| entry)
            .collect()
    }

    fn resolve_without_wildcard(&self, normalized: &str) -> Option<PathBuf> {
        find_case_insensitive(&self.base_path(normalized))
    }

    /// `LR2files/Theme`는 `skins_root`에 대응하고, 그 밖의 상대 경로는 LR2 루트(= `skins_root`의 부모) 기준이다.
    fn base_path(&self, normalized: &str) -> PathBuf {
        let lowered = normalized.to_ascii_lowercase();
        if lowered.starts_with(THEME_PREFIX) {
            return self.skins_root.join(&normalized[THEME_PREFIX.len()..]);
        }
        let lr2_root = self.skins_root.parent().unwrap_or(self.skins_root);
        lr2_root.join(normalized)
    }
}

/// `\`와, Shift_JIS를 다른 코드 페이지로 디코딩했을 때 나오는 `¥`를 `/`로 바꾸고 앞의 `./`를 뗀다.
pub(crate) fn normalize(raw: &str) -> String {
    let replaced: String = raw
        .trim()
        .chars()
        .map(|ch| if ch == '\\' || ch == '¥' { '/' } else { ch })
        .collect();
    let mut rest = replaced.as_str();
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped;
    }
    rest.to_owned()
}

/// 성분마다 정확히 같은 이름이 없으면 대소문자를 무시하고 찾는다. 후보가 여럿이면 정렬 순서로 첫 번째.
/// LR2 스킨은 대소문자를 구분하지 않는 Windows에서 만들어져서 경로 대소문자가 실제 파일과 다를 수 있다.
pub(crate) fn find_case_insensitive(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return Some(path.to_path_buf());
    }
    let mut resolved = PathBuf::new();
    for component in path.components() {
        let candidate = resolved.join(component);
        if candidate.exists() || resolved.as_os_str().is_empty() {
            resolved = candidate;
            continue;
        }
        let wanted = component.as_os_str().to_string_lossy().to_lowercase();
        let found = sorted_entries(&resolved)?
            .into_iter()
            .find(|entry| file_name_lower(entry) == wanted)?;
        resolved = found;
    }
    Some(resolved)
}

/// 확장자 규칙은 beatoraja `SkinLoader.getPath`를 따른다: `*` 뒤가 확장자이고, `|...|` 구간은 버린다
/// (`*|1P|.png` → `.png`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinLoader.java
///
/// beatoraja는 선택이 없을 때 후보 중 무작위로 고르지만, 로드 결과가 매번 같도록 정렬 후 첫 파일을 쓴다.
fn pick_wildcard_file(dir: &Path, file_pattern: &str, choice: Option<&str>) -> Option<PathBuf> {
    let candidates = wildcard_matches(dir, file_pattern)?;
    let chosen = choice
        .map(str::to_lowercase)
        .filter(|choice| choice != RANDOM_CHOICE)
        .and_then(|choice| {
            candidates
                .iter()
                .find(|(entry, middle)| *middle == choice || file_stem_lower(entry) == choice)
        });
    chosen
        .or(candidates.first())
        .map(|(entry, _)| entry.clone())
}

/// (파일, `*`에 해당하는 소문자 부분)을 정렬 순서로 돌려준다.
fn wildcard_matches(dir: &Path, file_pattern: &str) -> Option<Vec<(PathBuf, String)>> {
    let (prefix, after_star) = file_pattern.rsplit_once('*')?;
    let extension = strip_pipe_section(after_star);
    let prefix = prefix.to_lowercase();
    let extension = extension.to_lowercase();
    let candidates = sorted_entries(dir)?
        .into_iter()
        .filter(|entry| entry.is_file())
        .filter_map(|entry| {
            let name = file_name_lower(&entry);
            let middle = name
                .strip_prefix(prefix.as_str())?
                .strip_suffix(extension.as_str())?
                .to_owned();
            Some((entry, middle))
        })
        .collect();
    Some(candidates)
}

fn strip_pipe_section(after_star: &str) -> String {
    match (after_star.find('|'), after_star.rfind('|')) {
        (Some(first), Some(last)) if first < last => {
            format!("{}{}", &after_star[..first], &after_star[last + 1..])
        }
        (Some(first), _) => after_star[..first].to_owned(),
        _ => after_star.to_owned(),
    }
}

fn sorted_entries(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();
    Some(entries)
}

fn file_name_lower(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn file_stem_lower(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}
