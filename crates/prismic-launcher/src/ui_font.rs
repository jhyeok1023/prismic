//! 런처 기본 폰트 고르기.
//!
//! cosmic-text는 지정한 폰트에 없는 글자를 자체 폴백 목록에서 찾는다. 한글이 DroidSansFallback으로
//! 가면 음절을 자모 글리프로 쪼개 그리므로, 한글 음절이 있는 폰트를 기본으로 지정해야 한다.

#[cfg(windows)]
pub(crate) fn family() -> &'static str {
    "Malgun Gothic"
}

#[cfg(not(windows))]
pub(crate) fn family() -> &'static str {
    linux::family()
}

#[cfg(not(windows))]
mod linux {
    use std::path::PathBuf;
    use std::process::Command;

    const FALLBACK_FAMILY: &str = "Noto Sans CJK KR";
    /// 가, 저, 힣. 한글 음절 블록 처음·중간·끝이 다 있으면 음절 글리프가 있다고 본다.
    const HANGUL_SYLLABLE_CHARSET: &str = "ac00 c800 d7a3";

    /// 데스크톱 UI 폰트에 한글 음절이 있으면 그 폰트, 아니면 `FALLBACK_FAMILY`.
    pub(super) fn family() -> &'static str {
        match desktop_family() {
            Some(family) if has_hangul_syllables(&family) => {
                // iced `Font::with_name`은 `&'static str`만 받는다. 시작할 때 한 번만 부른다.
                Box::leak(family.into_boxed_str())
            }
            Some(family) => {
                log::info!(
                    "desktop font {family} has no Hangul syllables; using {FALLBACK_FAMILY}"
                );
                FALLBACK_FAMILY
            }
            None => FALLBACK_FAMILY,
        }
    }

    /// fontconfig의 sans-serif가 아니라 데스크톱 환경 설정의 UI 폰트를 읽는다. KDE·GNOME은 UI 폰트를
    /// fontconfig 별칭에 반영하지 않는다.
    fn desktop_family() -> Option<String> {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("KDE"))
        {
            kde_family().or_else(gnome_family)
        } else {
            gnome_family()
        }
    }

    fn kde_family() -> Option<String> {
        let config_dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        let text = std::fs::read_to_string(config_dir.join("kdeglobals")).ok()?;
        parse_kdeglobals_font(&text)
    }

    fn gnome_family() -> Option<String> {
        let output = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "font-name"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        parse_gsettings_font_name(&String::from_utf8_lossy(&output.stdout))
    }

    fn has_hangul_syllables(family: &str) -> bool {
        let pattern = format!(
            ":family={}:charset={HANGUL_SYLLABLE_CHARSET}",
            escape_fontconfig_value(family)
        );
        Command::new("fc-list")
            .args([pattern.as_str(), "family"])
            .output()
            .is_ok_and(|output| output.status.success() && !output.stdout.trim_ascii().is_empty())
    }

    /// `[General]`의 `font=패밀리,크기,...`(Qt `QFont::toString`)에서 패밀리.
    pub(super) fn parse_kdeglobals_font(text: &str) -> Option<String> {
        let mut in_general = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_general = line == "[General]";
                continue;
            }
            if !in_general {
                continue;
            }
            if let Some(value) = line.strip_prefix("font=") {
                let family = value.split(',').next()?.trim();
                return (!family.is_empty()).then(|| family.to_owned());
            }
        }
        None
    }

    /// `'패밀리 [스타일] 크기'`(Pango 글꼴 설명)에서 끝의 크기를 뗀다. 스타일 단어는 구분할 수 없어 남는다.
    pub(super) fn parse_gsettings_font_name(output: &str) -> Option<String> {
        let description = output.trim().trim_matches('\'').trim();
        let without_size = match description.rsplit_once(char::is_whitespace) {
            Some((rest, size)) if size.parse::<f32>().is_ok() => rest.trim_end(),
            _ => description,
        };
        (!without_size.is_empty()).then(|| without_size.to_owned())
    }

    /// fontconfig 패턴에서 특별한 뜻을 가진 문자를 이스케이프한다.
    pub(super) fn escape_fontconfig_value(value: &str) -> String {
        let mut escaped = String::with_capacity(value.len());
        for ch in value.chars() {
            if matches!(ch, '\\' | '-' | ':' | ',' | '=') {
                escaped.push('\\');
            }
            escaped.push(ch);
        }
        escaped
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::linux::*;

    #[test]
    fn kdeglobals_font_family_is_first_field_of_general_font() {
        let text = "[Colors:View]\nfont=Wrong,1\n\n[General]\nfixed=Fira Code,10\n\
                    font=Pretendard Variable,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\n";
        assert_eq!(
            parse_kdeglobals_font(text).as_deref(),
            Some("Pretendard Variable")
        );
        assert_eq!(parse_kdeglobals_font("[General]\nfixed=Mono,10\n"), None);
    }

    #[test]
    fn gsettings_font_name_drops_quotes_and_size() {
        assert_eq!(
            parse_gsettings_font_name("'Pretendard Variable  10'\n").as_deref(),
            Some("Pretendard Variable")
        );
        assert_eq!(
            parse_gsettings_font_name("'Cantarell 11.5'").as_deref(),
            Some("Cantarell")
        );
        assert_eq!(parse_gsettings_font_name("''"), None);
    }

    #[test]
    fn fontconfig_special_characters_are_escaped() {
        assert_eq!(
            escape_fontconfig_value("Noto Sans-KR:x"),
            "Noto Sans\\-KR\\:x"
        );
    }
}
