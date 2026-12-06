//! 런처 UI 폰트 고르기.
//!
//! cosmic-text는 지정한 폰트에 없는 글자를 자체 폴백 목록에서 찾는다. 한글이 DroidSansFallback으로
//! 가면 음절을 자모 글리프로 쪼개 그리고, 한자는 CJK 폰트 하나에서 언어와 무관한 자형으로 나온다.
//! 그래서 언어마다 그 언어 글리프가 있는 폰트를 따로 지정한다. 영어는 곡 제목·스킨 이름에 한글과
//! 일본어가 섞여도 깨지지 않도록 한국어와 같은 폰트를 쓴다.

use prismic_config::Language;

#[cfg(windows)]
pub(crate) fn family(language: Language) -> &'static str {
    match language {
        Language::Korean | Language::English => "Malgun Gothic",
        Language::Japanese => "Yu Gothic UI",
        Language::SimplifiedChinese => "Microsoft YaHei UI",
    }
}

#[cfg(not(windows))]
pub(crate) fn family(language: Language) -> &'static str {
    linux::family(language)
}

#[cfg(not(windows))]
mod linux {
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::OnceLock;

    use prismic_config::Language;

    /// 가, 저, 힣. 한글 음절 블록 처음·중간·끝이 다 있으면 음절 글리프가 있다고 본다.
    const HANGUL_SYLLABLE_CHARSET: &str = "ac00 c800 d7a3";

    static FAMILIES: [OnceLock<&'static str>; Language::ALL.len()] =
        [const { OnceLock::new() }; Language::ALL.len()];

    /// 데스크톱 UI 폰트가 그 언어 글리프를 가지면 그 폰트, 아니면 Noto Sans CJK 폴백.
    /// 언어마다 한 번만 정하므로 `Box::leak`으로 새는 문자열은 최대 언어 수만큼이다
    /// (iced `Font::with_name`은 `&'static str`만 받는다).
    pub(super) fn family(language: Language) -> &'static str {
        let index = Language::ALL
            .iter()
            .position(|&candidate| candidate == language)
            .unwrap_or(0);
        FAMILIES[index].get_or_init(|| match desktop_family() {
            Some(family) if covers_language(&family, language) => {
                Box::leak(family.into_boxed_str())
            }
            Some(family) => {
                let fallback = fallback_family(language);
                log::info!("desktop font {family} does not cover {language:?}; using {fallback}");
                fallback
            }
            None => fallback_family(language),
        })
    }

    pub(super) fn fallback_family(language: Language) -> &'static str {
        match language {
            Language::Korean | Language::English => "Noto Sans CJK KR",
            Language::Japanese => "Noto Sans CJK JP",
            Language::SimplifiedChinese => "Noto Sans CJK SC",
        }
    }

    /// fontconfig 패턴에서 폰트가 그 언어를 지원하는지 묻는 조건. 한국어는 `:lang=ko`가 한글 낱자만
    /// 있어도 참이 될 수 있어 음절 글리프로 따로 확인한다.
    pub(super) fn coverage_condition(language: Language) -> String {
        match language {
            Language::Korean | Language::English => format!(":charset={HANGUL_SYLLABLE_CHARSET}"),
            Language::Japanese => ":lang=ja".to_owned(),
            Language::SimplifiedChinese => ":lang=zh-cn".to_owned(),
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

    fn covers_language(family: &str, language: Language) -> bool {
        let pattern = format!(
            ":family={}{}",
            escape_fontconfig_value(family),
            coverage_condition(language)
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
    fn coverage_condition_depends_on_language() {
        use prismic_config::Language;
        assert_eq!(coverage_condition(Language::Japanese), ":lang=ja");
        assert_eq!(
            coverage_condition(Language::SimplifiedChinese),
            ":lang=zh-cn"
        );
        assert!(coverage_condition(Language::Korean).contains("ac00"));
        assert_eq!(fallback_family(Language::Japanese), "Noto Sans CJK JP");
    }

    #[test]
    fn fontconfig_special_characters_are_escaped() {
        assert_eq!(
            escape_fontconfig_value("Noto Sans-KR:x"),
            "Noto Sans\\-KR\\:x"
        );
    }
}
