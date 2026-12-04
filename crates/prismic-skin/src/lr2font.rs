//! LR2 비트맵 폰트(`.lr2font`). 해석은 beatoraja `LR2FontLoader`와 같다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2FontLoader.java

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use encoding_rs::SHIFT_JIS;

use crate::csv;
use crate::image::{SkinImage, load_image};
use crate::path::find_case_insensitive;
use crate::text::decode_skin_text;

/// 글자 하나의 그림. `image`는 스킨 이미지(`SelectSkin::images`) 인덱스이고, `x`·`y`·`w`·`h`는 그 이미지의 픽셀 좌표다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub image: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// 글자 높이가 DST 높이에 맞게 늘어난다: 글자 폭 = `w * DST 높이 / size_px`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lr2Font {
    /// `#S`. 원본 이미지에서 글자 칸의 높이(px).
    pub size_px: i32,
    /// `#M`. 글자 사이 간격(DST px). 크기에 따라 늘지 않는다.
    pub margin_px: i32,
    pub glyphs: BTreeMap<char, Glyph>,
}

pub(crate) struct LoadedFont {
    pub(crate) font: Lr2Font,
    /// `Glyph::image`가 가리키는 텍스처. 읽지 못한 텍스처를 쓰는 글자는 이미 뺐다.
    pub(crate) textures: Vec<SkinImage>,
}

/// LR2 폰트 코드 288은 Shift_JIS 0x8160이다. 이 바이트는 디코더에 따라 WAVE DASH(Java)나
/// FULLWIDTH TILDE(WHATWG, encoding_rs)가 되므로 beatoraja처럼 두 문자에 같은 그림을 붙인다.
const WAVE_DASH_CODE: i32 = 288;
const WAVE_DASH: char = '\u{301C}';
const SINGLE_BYTE_CODE_END: i32 = 256;
const SECOND_RANGE_CODE_START: i32 = 8127;
/// 256 → 0x8140(2바이트 첫 문자). 8127부터는 0xE040부터 이어진다.
const FIRST_RANGE_SJIS_OFFSET: i32 = 0x8040;
const SECOND_RANGE_SJIS_OFFSET: i32 = 0xC081;

/// 텍스처를 읽지 못해도 폰트 자체는 돌려준다(그 텍스처의 글자만 빠진다).
pub(crate) fn load_lr2_font(path: &Path) -> std::io::Result<LoadedFont> {
    let bytes = std::fs::read(path)?;
    let lines = csv::lex(&decode_skin_text(&bytes), &Rc::new(path.to_path_buf()));
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut font = Lr2Font {
        size_px: 0,
        margin_px: 0,
        glyphs: BTreeMap::new(),
    };
    let mut texture_slots: BTreeMap<i32, Option<usize>> = BTreeMap::new();
    let mut textures = Vec::new();
    for line in &lines {
        match line.command.as_str() {
            "S" => font.size_px = line.int(1),
            "M" => font.margin_px = line.int(1),
            "T" => {
                let slot = find_case_insensitive(&dir.join(line.text(2))).and_then(|texture| {
                    match load_image(&texture) {
                        Ok(image) => {
                            textures.push(image);
                            Some(textures.len() - 1)
                        }
                        Err(error) => {
                            log::warn!("LR2 font texture {}: {error}", texture.display());
                            None
                        }
                    }
                });
                texture_slots.insert(line.int(1), slot);
            }
            "R" => {
                let Some(&Some(image)) = texture_slots.get(&line.int(2)) else {
                    continue;
                };
                let glyph = Glyph {
                    image,
                    x: line.int(3),
                    y: line.int(4),
                    w: line.int(5),
                    h: line.int(6),
                };
                let code = line.int(1);
                for ch in chars_of_code(code).into_iter().flatten() {
                    font.glyphs.insert(ch, glyph);
                }
            }
            _ => {}
        }
    }
    Ok(LoadedFont { font, textures })
}

fn chars_of_code(code: i32) -> [Option<char>; 2] {
    let sjis = if code >= SECOND_RANGE_CODE_START {
        code + SECOND_RANGE_SJIS_OFFSET
    } else if code >= SINGLE_BYTE_CODE_END {
        code + FIRST_RANGE_SJIS_OFFSET
    } else {
        code & 0xFF
    };
    let decoded = if code >= SINGLE_BYTE_CODE_END {
        decode_one(&[((sjis >> 8) & 0xFF) as u8, (sjis & 0xFF) as u8])
    } else {
        decode_one(&[sjis as u8])
    };
    let extra = (code == WAVE_DASH_CODE).then_some(WAVE_DASH);
    [decoded, extra]
}

fn decode_one(bytes: &[u8]) -> Option<char> {
    let (text, _, had_errors) = SHIFT_JIS.decode(bytes);
    if had_errors {
        return None;
    }
    let mut chars = text.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_through_shift_jis() {
        assert_eq!(chars_of_code(65), [Some('A'), None]);
        // 256 + 0x8040 = 0x8140 = 全角スペース
        assert_eq!(chars_of_code(256), [Some('\u{3000}'), None]);
        // 0x82A0 = あ
        assert_eq!(chars_of_code(0x82A0 - 0x8040), [Some('あ'), None]);
        assert_eq!(
            chars_of_code(WAVE_DASH_CODE),
            [Some('\u{FF5E}'), Some(WAVE_DASH)]
        );
        // 8127 → 0xE040 = 漾(JIS 第2水準 끝 쪽)
        assert_eq!(chars_of_code(8127), [Some('漾'), None]);
    }
}
