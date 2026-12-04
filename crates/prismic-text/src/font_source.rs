use std::path::PathBuf;

use crate::FontSource;

/// 한자·가나·한글이 모두 있는 시스템 폰트. 없으면 `None`이다.
pub fn find_cjk_font() -> Option<FontSource> {
    platform::find()
}

#[cfg(windows)]
mod platform {
    use super::*;

    /// 맑은 고딕에는 가나가 없다. 일본어 제목이 깨지면 폴백 폰트를 더한다.
    const CANDIDATES: &[&str] = &[r"C:\Windows\Fonts\malgun.ttf"];

    pub(super) fn find() -> Option<FontSource> {
        CANDIDATES
            .iter()
            .map(PathBuf::from)
            .find(|path| path.is_file())
            .map(|path| FontSource {
                path,
                collection_index: 0,
            })
    }
}

#[cfg(not(windows))]
mod platform {
    use std::process::Command;

    use super::*;

    /// 일본어와 한국어를 모두 요구한다. Noto Sans CJK 같은 범CJK 폰트가 걸린다.
    const PATTERN: &str = "sans-serif:lang=ja:lang=ko";

    pub(super) fn find() -> Option<FontSource> {
        let output = Command::new("fc-match")
            .args(["-f", "%{file}\n%{index}", PATTERN])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let source = parse_fc_match(&String::from_utf8_lossy(&output.stdout))?;
        source.path.is_file().then_some(source)
    }

    /// fontconfig의 `index`는 아래 16비트가 모음 안 폰트 번호이고 위 16비트는 가변 폰트의 인스턴스 번호다.
    pub(super) fn parse_fc_match(output: &str) -> Option<FontSource> {
        let (file, index) = output.trim().split_once('\n')?;
        let index: u32 = index.trim().parse().ok()?;
        (!file.is_empty()).then(|| FontSource {
            path: PathBuf::from(file),
            collection_index: index & 0xFFFF,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn keeps_only_the_collection_index_of_a_variable_instance() {
            assert_eq!(
                parse_fc_match("/fonts/NotoSansCJK-VF.ttc\n262145"),
                Some(FontSource {
                    path: PathBuf::from("/fonts/NotoSansCJK-VF.ttc"),
                    collection_index: 1,
                })
            );
            assert_eq!(parse_fc_match("\n0"), None);
            assert_eq!(parse_fc_match("/a.ttf"), None);
        }
    }
}
