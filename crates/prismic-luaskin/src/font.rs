//! 스킨 폰트(`font` 목록). BMFont `.fnt`는 `Lr2Font`로 바꾸고, TTF/OTF는 시스템 폰트 경로로 그린다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use prismic_skin::{Glyph, Lr2Font};

use crate::convert::Converter;

const FNT_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// `converter.doc.font`를 읽어 `converter.fonts`·`font_index`를 채운다. 글리프 텍스처는 `images` 뒤에 붙인다.
///
/// 텍스트 정의가 가리키지 않는 폰트는 읽지 않는다. 한글·이모지 페이지가 수십 MB라 쓰지 않는 화면에서 디코딩하면 낭비다.
pub(crate) fn load_fonts(converter: &mut Converter) {
    let defs = converter.doc.font.clone();
    let used: Vec<String> = converter
        .doc
        .text
        .iter()
        .map(|text| text.font.clone())
        .collect();
    let mut by_path: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for def in &defs {
        let index = converter.fonts.len();
        converter.font_index.insert(def.id.clone(), index);
        let path = converter.skin_dir.join(def.path.replace('\\', "/"));
        let is_bitmap = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("fnt"));
        if !is_bitmap {
            // 벡터 폰트: `TextElement::font`가 None이면 시스템 폰트로 그린다.
            converter.fonts.push(None);
            continue;
        }
        if !used.contains(&def.id) {
            converter.fonts.push(None);
            continue;
        }
        if let Some(&first) = by_path.get(&path) {
            let font = converter.fonts[first].clone();
            converter.fonts.push(font);
            continue;
        }
        by_path.insert(path.clone(), index);
        let font = load_bitmap_font(converter, &path);
        converter.fonts.push(font);
    }
}

fn load_bitmap_font(converter: &mut Converter, path: &Path) -> Option<Lr2Font> {
    let path = prismic_skin::resolve_skin_file(path, None)?;
    let bytes = match prismic_fs::read_regular_file(&path, FNT_MAX_BYTES) {
        Ok(bytes) => bytes,
        Err(error) => {
            log::warn!("failed to read font {}: {error}", path.display());
            return None;
        }
    };
    if bytes.starts_with(b"BMF") {
        log::warn!("binary BMFont is not supported: {}", path.display());
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let Some(parsed) = parse_bmfont(&text) else {
        log::warn!("failed to parse BMFont: {}", path.display());
        return None;
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let page_paths: Vec<Option<PathBuf>> = parsed
        .pages
        .iter()
        .map(|file| {
            file.as_ref().and_then(|file| {
                prismic_skin::resolve_skin_file(&dir.join(file.replace('\\', "/")), None)
            })
        })
        .collect();
    let to_load: Vec<PathBuf> = page_paths.iter().flatten().cloned().collect();
    let mut loaded = prismic_skin::load_skin_images(&to_load).into_iter();
    let mut page_image: Vec<Option<usize>> = Vec::with_capacity(page_paths.len());
    for page_path in &page_paths {
        let Some(page_path) = page_path else {
            page_image.push(None);
            continue;
        };
        match loaded.next().flatten() {
            Some(image) => {
                page_image.push(Some(converter.images.len()));
                converter.images.push(Some(image));
                converter.image_paths.push(Some(page_path.clone()));
            }
            None => page_image.push(None),
        }
    }
    Some(parsed.into_font(&page_image))
}

struct BmChar {
    id: u32,
    x: i32,
    y: i32,
    width: i32,
    xoffset: i32,
    yoffset: i32,
    xadvance: i32,
    page: usize,
}

struct BmFont {
    line_height: i32,
    scale_w: i32,
    scale_h: i32,
    /// 페이지 번호 → 텍스처 파일 이름.
    pages: Vec<Option<String>>,
    chars: Vec<BmChar>,
}

/// BMFont 텍스트 형식. `info`는 쓰지 않는다(`xadvance`에 간격이 이미 들어 있다).
fn parse_bmfont(text: &str) -> Option<BmFont> {
    let mut font = BmFont {
        line_height: 0,
        scale_w: 0,
        scale_h: 0,
        pages: Vec::new(),
        chars: Vec::new(),
    };
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        let (tag, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match tag {
            "common" => {
                for (key, value) in fields(rest) {
                    match key {
                        "lineHeight" => font.line_height = value.parse().ok()?,
                        "scaleW" => font.scale_w = value.parse().ok()?,
                        "scaleH" => font.scale_h = value.parse().ok()?,
                        _ => {}
                    }
                }
            }
            "page" => {
                let (mut id, mut file) = (None, None);
                for (key, value) in fields(rest) {
                    match key {
                        "id" => id = value.parse::<usize>().ok(),
                        "file" => file = Some(value.to_owned()),
                        _ => {}
                    }
                }
                let id = id?;
                // 악의적인 큰 id로 메모리를 잡지 않게 한다.
                if id > 1024 {
                    return None;
                }
                if font.pages.len() <= id {
                    font.pages.resize(id + 1, None);
                }
                font.pages[id] = file;
            }
            "char" => {
                let mut glyph = BmChar {
                    id: 0,
                    x: 0,
                    y: 0,
                    width: 0,
                    xoffset: 0,
                    yoffset: 0,
                    xadvance: 0,
                    page: 0,
                };
                let mut height = 0;
                for (key, value) in fields(rest) {
                    let Ok(number) = value.parse::<i32>() else {
                        continue;
                    };
                    match key {
                        "id" => glyph.id = number.max(0) as u32,
                        "x" => glyph.x = number,
                        "y" => glyph.y = number,
                        "width" => glyph.width = number,
                        "height" => height = number,
                        "xoffset" => glyph.xoffset = number,
                        "yoffset" => glyph.yoffset = number,
                        "xadvance" => glyph.xadvance = number,
                        "page" => glyph.page = number.max(0) as usize,
                        _ => {}
                    }
                }
                if glyph.width > 0 && height > 0 {
                    font.chars.push(glyph);
                }
            }
            _ => {}
        }
    }
    (font.line_height > 0 && font.scale_w > 0 && font.scale_h > 0 && !font.pages.is_empty())
        .then_some(font)
}

/// `key=value`와 `key="값 with space"`를 나눈다.
fn fields(rest: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut remaining = rest;
    std::iter::from_fn(move || {
        remaining = remaining.trim_start();
        let (key, after) = remaining.split_once('=')?;
        let key = key.trim();
        if let Some(quoted) = after.strip_prefix('"') {
            let (value, tail) = quoted.split_once('"').unwrap_or((quoted, ""));
            remaining = tail;
            Some((key, value))
        } else {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            remaining = &after[end..];
            Some((key, &after[..end]))
        }
    })
}

impl BmFont {
    /// `Lr2Font`은 글자 칸이 `높이 = size_px`로 늘어나는 모델이라, 글리프를 `lineHeight` 높이 셀로 잡는다.
    /// 셀은 `(x - xoffset, y - yoffset)`에서 시작하는 `xadvance × lineHeight` 영역이고 텍스처 안으로 자른다.
    /// 그래서 `xoffset`·`yoffset`·`xadvance`가 위치와 간격에 반영된다. 대신 비트맵이 셀을 넘는 부분은 잘리고,
    /// 이웃 글리프 픽셀이 셀에 섞일 수 있다.
    fn into_font(self, page_image: &[Option<usize>]) -> Lr2Font {
        let mut glyphs = BTreeMap::new();
        for ch in &self.chars {
            let Some(image) = page_image.get(ch.page).copied().flatten() else {
                continue;
            };
            let Some(symbol) = char::from_u32(ch.id) else {
                continue;
            };
            let advance = if ch.xadvance > 0 {
                ch.xadvance
            } else {
                ch.width
            };
            let left = (ch.x - ch.xoffset).clamp(0, self.scale_w - 1);
            let top = (ch.y - ch.yoffset).clamp(0, self.scale_h - 1);
            let right = (ch.x - ch.xoffset + advance).clamp(left + 1, self.scale_w);
            let bottom = (ch.y - ch.yoffset + self.line_height).clamp(top + 1, self.scale_h);
            glyphs.insert(
                symbol,
                Glyph {
                    image,
                    x: left,
                    y: top,
                    w: right - left,
                    h: bottom - top,
                },
            );
        }
        Lr2Font {
            size_px: self.line_height,
            margin_px: 0,
            glyphs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::modern_chic;

    const SAMPLE: &str = "info face=\"A B\" size=40 padding=4,4,4,4 spacing=-8,-8\n\
common lineHeight=60 base=45 scaleW=256 scaleH=128 pages=1 packed=0\n\
page id=0 file=\"a.png\"\n\
chars count=2\n\
char id=65 x=10 y=20 width=14 height=38 xoffset=2 yoffset=11 xadvance=12 page=0 chnl=0\n\
char id=32 x=0 y=0 width=0 height=0 xoffset=-4 yoffset=0 xadvance=11 page=0 chnl=0\n";

    #[test]
    fn parses_bmfont_text() {
        let parsed = parse_bmfont(SAMPLE).unwrap();
        assert_eq!(parsed.pages, vec![Some("a.png".to_owned())]);
        assert_eq!(parsed.chars.len(), 1);
        let font = parsed.into_font(&[Some(7)]);
        assert_eq!(font.size_px, 60);
        let glyph = font.glyphs[&'A'];
        assert_eq!(
            (glyph.image, glyph.x, glyph.y, glyph.w, glyph.h),
            (7, 8, 9, 12, 60)
        );
    }

    #[test]
    fn rejects_binary_like_input() {
        assert!(parse_bmfont("BMF\u{3}garbage").is_none());
    }

    #[test]
    fn parses_modern_chic_fnt() {
        let Some(dir) = modern_chic() else { return };
        let text = std::fs::read_to_string(dir.join("Result/font/fnt/main.fnt")).unwrap();
        let parsed = parse_bmfont(&text).unwrap();
        assert!(parsed.line_height > 0);
        assert!(!parsed.chars.is_empty());
    }

    fn converter_for(file: &str, skin_type: i32) -> Option<Converter> {
        let dir = modern_chic()?;
        let loaded = crate::load(
            &dir.join(file),
            &prismic_skin::SkinSettings::default(),
            skin_type,
            &prismic_skin::SystemOps::default(),
            &|_| true,
        )
        .unwrap();
        Some(Converter::new(loaded, false, &[]))
    }

    #[test]
    fn loads_bitmap_font_textures() {
        let Some(mut converter) =
            converter_for("play7_hw.luaskin", crate::SEVEN_KEY_PLAY_SKIN_TYPE)
        else {
            return;
        };
        let before = converter.images.len();
        let path = converter.skin_dir.join("Play/font/fnt/info.fnt");
        let font = load_bitmap_font(&mut converter, &path).unwrap();
        assert!(font.glyphs.len() > 1000);
        assert!(converter.images.len() > before);
        assert_eq!(converter.images.len(), converter.image_paths.len());
        for glyph in font.glyphs.values() {
            assert!(converter.images[glyph.image].is_some());
        }
    }

    #[test]
    fn keeps_font_indices_for_vector_fonts() {
        let Some(mut converter) =
            converter_for("musicselect.luaskin", crate::MUSIC_SELECT_SKIN_TYPE)
        else {
            return;
        };
        load_fonts(&mut converter);
        assert_eq!(converter.fonts.len(), converter.doc.font.len());
        assert_eq!(converter.font_index.len(), converter.doc.font.len());
    }
}
