#![forbid(unsafe_code)]

//! 곡 제목 같은 텍스트를 글리프 아틀라스(RGBA8 텍스처 하나)와 스프라이트로 그린다. SDL·GPU에 의존하지 않는다.

mod font_source;
mod packer;

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;

use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont, VariableFont, point};
use prismic_render::{SpriteBlend, SpriteInstance, SpriteList};

pub use font_source::find_cjk_font;
use packer::ShelfPacker;

/// 아틀라스 텍스처 한 변의 길이. 32px 한자 기준 약 3000자가 들어간다.
pub const ATLAS_SIZE_PX: u32 = 2048;
const BYTES_PER_PIXEL: usize = 4;
/// 선형 필터링이 옆 글리프를 샘플링하지 않게 글리프 사이에 둔다.
const GLYPH_PADDING_PX: u32 = 1;
/// 가변 폰트(Fedora의 NotoSansCJK-VF 등)는 기본 인스턴스가 Thin일 수 있어 Regular로 맞춘다.
const REGULAR_WEIGHT: f32 = 400.0;

/// 폰트 파일과, 폰트 모음(`.ttc`)이면 그 안의 폰트 번호.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSource {
    pub path: PathBuf,
    pub collection_index: u32,
}

#[derive(Debug)]
pub enum TextError {
    Io(std::io::Error),
    InvalidFont,
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "failed to read font: {error}"),
            Self::InvalidFont => write!(f, "invalid font file"),
        }
    }
}

impl std::error::Error for TextError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    glyph: GlyphId,
    px_size: u16,
}

#[derive(Debug, Clone, Copy)]
struct CachedGlyph {
    atlas_px: [u32; 2],
    size_px: [u32; 2],
    /// 펜 위치(베이스라인 위의 점)에서 글리프 왼쪽 위까지.
    offset_px: [f32; 2],
}

/// 아틀라스에서 바뀐 행들. 행은 아틀라스 폭 전체라서 `rgba`는 `first_row_px`부터 이어진 행들이다.
#[derive(Debug, Clone, Copy)]
pub struct AtlasUpdate<'a> {
    pub first_row_px: u32,
    /// `ATLAS_SIZE_PX` 폭의 RGBA8 행들(위에서 아래로).
    pub rgba: &'a [u8],
}

/// 폰트 하나와 그 글리프 아틀라스.
pub struct TextRenderer {
    font: FontVec,
    packer: ShelfPacker,
    /// 값이 `None`이면 그릴 픽셀이 없는 글리프(공백)다.
    glyphs: HashMap<GlyphKey, Option<CachedGlyph>>,
    rgba: Vec<u8>,
    /// 마지막 `take_atlas_update` 뒤에 바뀐 행 범위. 새 글자 하나에 아틀라스 전체(16 MiB)를 올리지 않으려고 둔다.
    dirty_rows_px: Option<Range<u32>>,
}

impl TextRenderer {
    /// # Errors
    ///
    /// 파일을 읽지 못하거나 폰트가 아니면 에러를 돌려준다.
    pub fn load(source: &FontSource) -> Result<Self, TextError> {
        let bytes = std::fs::read(&source.path).map_err(TextError::Io)?;
        Self::from_font_bytes(bytes, source.collection_index)
    }

    /// # Errors
    ///
    /// `bytes`가 폰트가 아니면 `TextError::InvalidFont`를 돌려준다.
    pub fn from_font_bytes(bytes: Vec<u8>, collection_index: u32) -> Result<Self, TextError> {
        let mut font = FontVec::try_from_vec_and_index(bytes, collection_index)
            .map_err(|_| TextError::InvalidFont)?;
        font.set_variation(b"wght", REGULAR_WEIGHT);
        let side = ATLAS_SIZE_PX as usize;
        Ok(Self {
            font,
            packer: ShelfPacker::new(ATLAS_SIZE_PX, ATLAS_SIZE_PX),
            glyphs: HashMap::new(),
            rgba: vec![0; side * side * BYTES_PER_PIXEL],
            dirty_rows_px: Some(0..ATLAS_SIZE_PX),
        })
    }

    /// 마지막으로 부른 뒤 아틀라스가 바뀌었으면 바뀐 행들을 돌려준다.
    /// `draw`가 새 글자를 넣으므로 한 프레임의 `draw`를 모두 마친 뒤 부르고, 같은 프레임에 올린다.
    pub fn take_atlas_update(&mut self) -> Option<AtlasUpdate<'_>> {
        let rows_px = self.dirty_rows_px.take()?;
        let row_bytes = ATLAS_SIZE_PX as usize * BYTES_PER_PIXEL;
        Some(AtlasUpdate {
            first_row_px: rows_px.start,
            rgba: &self.rgba[rows_px.start as usize * row_bytes..rows_px.end as usize * row_bytes],
        })
    }

    /// 다음 `take_atlas_update`가 아틀라스 전체를 돌려주게 한다. 아틀라스를 새 텍스처(장면)로 옮길 때 쓴다.
    pub fn mark_atlas_dirty(&mut self) {
        self.dirty_rows_px = Some(0..ATLAS_SIZE_PX);
    }

    fn mark_rows_dirty(&mut self, rows_px: Range<u32>) {
        self.dirty_rows_px = Some(match self.dirty_rows_px.take() {
            Some(dirty) => dirty.start.min(rows_px.start)..dirty.end.max(rows_px.end),
            None => rows_px,
        });
    }

    /// 한 줄의 높이(px). `draw`의 `top_left_px`에서 다음 줄까지의 거리로 쓴다.
    pub fn line_height_px(&self, px_size: u16) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(f32::from(px_size)));
        scaled.height() + scaled.line_gap()
    }

    /// `text`를 `px_size`로 그렸을 때 폭(px).
    pub fn measure(&self, text: &str, px_size: u16) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(f32::from(px_size)));
        let mut pen_x = 0.0;
        let mut previous = None;
        for c in text.chars() {
            let glyph = scaled.glyph_id(c);
            if let Some(previous) = previous {
                pen_x += scaled.kern(previous, glyph);
            }
            pen_x += scaled.h_advance(glyph);
            previous = Some(glyph);
        }
        pen_x
    }

    /// `text`를 한 줄로 그리고 그린 폭(px)을 돌려준다. `top_left_px`는 줄 상자의 왼쪽 위이고,
    /// `image`는 아틀라스를 올린 텍스처의 이미지 인덱스다. 캐시에 있는 글자만 쓰면 할당하지 않는다.
    /// `max_width_px`를 넘는 글자는 그리지 않는다.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        text: &str,
        top_left_px: [f32; 2],
        px_size: u16,
        max_width_px: f32,
        color: [f32; 4],
        image: usize,
        sprites: &mut SpriteList,
    ) -> f32 {
        self.draw_scaled(
            text,
            top_left_px,
            px_size,
            1.0,
            max_width_px,
            color,
            image,
            sprites,
        )
    }

    /// `draw`와 같지만 가로만 `x_scale`배로 그린다. 돌려주는 폭과 `max_width_px`도 늘인 뒤의 값이다.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_scaled(
        &mut self,
        text: &str,
        top_left_px: [f32; 2],
        px_size: u16,
        x_scale: f32,
        max_width_px: f32,
        color: [f32; 4],
        image: usize,
        sprites: &mut SpriteList,
    ) -> f32 {
        let scale = PxScale::from(f32::from(px_size));
        let ascent = self.font.as_scaled(scale).ascent();
        // 정수 픽셀에 맞춰야 글리프가 흐려지지 않는다.
        let baseline_y = (top_left_px[1] + ascent).round();
        let origin_x = top_left_px[0].round();
        let mut pen_x = 0.0_f32;
        let mut previous = None;
        for c in text.chars() {
            let (glyph, advance, kern) = {
                let scaled = self.font.as_scaled(scale);
                let glyph = scaled.glyph_id(c);
                let kern = previous.map_or(0.0, |previous| scaled.kern(previous, glyph));
                (glyph, scaled.h_advance(glyph), kern)
            };
            pen_x += kern;
            if (pen_x + advance) * x_scale > max_width_px {
                break;
            }
            if let Some(cached) = self.glyph(glyph, px_size) {
                let x = origin_x + (pen_x * x_scale).round() + cached.offset_px[0] * x_scale;
                let y = baseline_y + cached.offset_px[1];
                let [atlas_width, height] = cached.size_px.map(|v| v as f32);
                let width = atlas_width * x_scale;
                let [u, v] = cached.atlas_px.map(|v| v as f32 / ATLAS_SIZE_PX as f32);
                let uv_size = [atlas_width, height].map(|v| v / ATLAS_SIZE_PX as f32);
                sprites.push(
                    image,
                    SpriteBlend::Alpha,
                    SpriteInstance {
                        color,
                        ..SpriteInstance::plain(
                            [x, y, width, height],
                            [u, v, u + uv_size[0], v + uv_size[1]],
                        )
                    },
                );
            }
            pen_x += advance;
            previous = Some(glyph);
        }
        pen_x * x_scale
    }

    fn glyph(&mut self, glyph: GlyphId, px_size: u16) -> Option<CachedGlyph> {
        let key = GlyphKey { glyph, px_size };
        if let Some(cached) = self.glyphs.get(&key) {
            return *cached;
        }
        let cached = self.rasterize(key);
        self.glyphs.insert(key, cached);
        cached
    }

    fn rasterize(&mut self, key: GlyphKey) -> Option<CachedGlyph> {
        let outlined = self.font.outline_glyph(
            key.glyph
                .with_scale_and_position(f32::from(key.px_size), point(0.0, 0.0)),
        )?;
        let bounds = outlined.px_bounds();
        let size_px = [bounds.width() as u32, bounds.height() as u32];
        if size_px[0] == 0 || size_px[1] == 0 {
            return None;
        }
        let padded = size_px.map(|v| v + GLYPH_PADDING_PX);
        let atlas_px = match self.packer.allocate(padded[0], padded[1]) {
            Some(position) => position,
            None => {
                // 이번 프레임에 이미 넣은 글리프의 UV가 한 프레임 동안 틀리지만, 아틀라스가 가득 차는 일은 드물다.
                log::info!("glyph atlas is full; clearing it");
                self.glyphs.clear();
                self.packer.clear();
                self.rgba.fill(0);
                self.mark_atlas_dirty();
                self.packer.allocate(padded[0], padded[1])?
            }
        };
        let stride = ATLAS_SIZE_PX as usize * BYTES_PER_PIXEL;
        let rgba = &mut self.rgba;
        outlined.draw(|x, y, coverage| {
            let column = (atlas_px[0] + x) as usize;
            let row = (atlas_px[1] + y) as usize;
            let index = row * stride + column * BYTES_PER_PIXEL;
            rgba[index..index + BYTES_PER_PIXEL].copy_from_slice(&[
                u8::MAX,
                u8::MAX,
                u8::MAX,
                (coverage.clamp(0.0, 1.0) * f32::from(u8::MAX)).round() as u8,
            ]);
        });
        self.mark_rows_dirty(atlas_px[1]..atlas_px[1] + size_px[1]);
        Some(CachedGlyph {
            atlas_px,
            size_px,
            offset_px: [bounds.min.x, bounds.min.y],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn renderer() -> Option<TextRenderer> {
        let source = find_cjk_font()?;
        Some(TextRenderer::load(&source).expect("system font should load"))
    }

    #[test]
    fn draws_one_sprite_per_visible_glyph_and_reuses_the_cache() {
        let Some(mut text) = renderer() else {
            eprintln!("no CJK font found; skipping");
            return;
        };
        let mut sprites = SpriteList::with_capacity(16);
        let width = text.draw("가 あ", [0.0, 0.0], 24, f32::MAX, [1.0; 4], 0, &mut sprites);
        assert_eq!(sprites.instances().len(), 2);
        assert!((width - text.measure("가 あ", 24)).abs() < 1.0);
        assert!(text.take_atlas_update().is_some());

        sprites.clear();
        text.draw("あ가", [0.0, 0.0], 24, f32::MAX, [1.0; 4], 0, &mut sprites);
        assert!(text.take_atlas_update().is_none());
    }

    #[test]
    fn new_glyphs_update_only_their_rows() {
        let Some(mut text) = renderer() else {
            return;
        };
        let row_bytes = ATLAS_SIZE_PX as usize * BYTES_PER_PIXEL;
        let initial = text.take_atlas_update().expect("new atlas is dirty");
        assert_eq!(initial.first_row_px, 0);
        assert_eq!(initial.rgba.len(), ATLAS_SIZE_PX as usize * row_bytes);

        let mut sprites = SpriteList::with_capacity(16);
        text.draw("가", [0.0, 0.0], 24, f32::MAX, [1.0; 4], 0, &mut sprites);
        let update = text.take_atlas_update().expect("new glyph is dirty");
        assert_eq!(update.first_row_px, 0);
        assert!(update.rgba.len().is_multiple_of(row_bytes));
        let rows = update.rgba.len() / row_bytes;
        assert!((1..=24).contains(&rows), "{rows} rows");
        assert!(
            update
                .rgba
                .iter()
                .skip(3)
                .step_by(4)
                .any(|&alpha| alpha > 0)
        );

        text.mark_atlas_dirty();
        let full = text.take_atlas_update().expect("marked dirty");
        assert_eq!(full.rgba.len(), ATLAS_SIZE_PX as usize * row_bytes);
    }

    #[test]
    fn stops_at_max_width() {
        let Some(mut text) = renderer() else {
            return;
        };
        let mut sprites = SpriteList::with_capacity(16);
        let one = text.measure("A", 24);
        text.draw("AAAA", [0.0, 0.0], 24, one * 2.5, [1.0; 4], 0, &mut sprites);
        assert_eq!(sprites.instances().len(), 2);
    }
}
