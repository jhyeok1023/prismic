//! 한 프레임에 그릴 스프라이트 목록. 그룹(변환·색·`clip`)과 둥근 사각형도 여기서 GPU 형식으로 바꾼다
//! (docs/adr/0041-native-skin-groups-shapes-and-events.md).
//!
//! `SpriteInstance`·`ClipShape`·`BoxShape`는 GPU 버퍼에 그대로 올라간다. 필드 순서와 크기를 바꾸면
//! `prismic-gpu`의 `sprite.vert`·`sprite.frag`도 같이 고친다.

use prismic_pskin::model::{MAX_CLIP_GROUPS, MAX_RECT_PARTS};

use crate::affine::Affine;

pub const WHITE: [f32; 4] = [1.0; 4];
const WHOLE_TEXTURE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// `SpriteInstance::clip`·`shape`와 `ClipShape::outer`가 아무것도 가리키지 않는다는 표시.
const NO_SHAPE: u32 = u32::MAX;
/// 둥근 모서리의 가장자리를 다듬을 여백. 스킨이 화면의 두 배 크기일 때까지 화면 반 px을 덮는다.
const SMOOTH_EDGE_PADDING_PX: f32 = 1.0;

/// `f32` 곱셈의 반올림 오차만 봐주는 허용치. 화면 폭(4096px)을 지나도 반 픽셀을 넘지 않는다.
const SCREEN_SIZED_TOLERANCE: f32 = 1e-4;

/// 어떤 점도 안에 들지 않는 `clip` 크기.
const CLIPS_EVERYTHING: [f32; 2] = [-1e6; 2];

/// 합성 방식. LR2 DST `blend` 2는 가산이고, 나머지는 일반 알파 합성으로 그린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpriteBlend {
    #[default]
    Alpha,
    Additive,
}

/// 그릴 사각형 하나. 그룹 안이면 좌표는 그룹 기준이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteQuad {
    /// 변환하기 전 `[x, y, w, h]`.
    pub rect_px: [f32; 4],
    /// `rect_px`에 거는 변환.
    pub transform: Affine,
    /// `[u0, v0, u1, v1]`(텍스처 왼쪽 위 원점, 0~1).
    pub uv: [f32; 4],
    /// 텍스처 색에 곱하는 `[r, g, b, a]`(0~1). 알파를 곱하지 않은 값이다.
    pub color: [f32; 4],
}

impl SpriteQuad {
    /// 색을 바꾸지 않고 변환하지 않는 사각형.
    pub fn plain(rect_px: [f32; 4], uv: [f32; 4]) -> Self {
        Self {
            rect_px,
            transform: Affine::IDENTITY,
            uv,
            color: WHITE,
        }
    }

    /// `SpriteList::push_solid`로 칠할 단색 사각형.
    pub fn solid(rect_px: [f32; 4], color: [f32; 4]) -> Self {
        Self {
            color,
            ..Self::plain(rect_px, WHOLE_TEXTURE)
        }
    }
}

/// GPU에 올라가는 스프라이트 하나. 그룹의 변환과 색이 이미 곱해져 있다.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteInstance {
    /// 사각형의 윗변과 왼변 벡터 `[윗변 x, 윗변 y, 왼변 x, 왼변 y]`(스킨 px).
    pub edges_px: [f32; 4],
    /// 왼쪽 위 꼭짓점(스킨 px).
    pub origin_px: [f32; 2],
    clip: u32,
    shape: u32,
    /// 텍스처 좌표. 둥근 사각형이면 상자 가운데를 원점으로 한 px 좌표다.
    pub uv: [f32; 4],
    /// premultiplied alpha. 가산 합성이면 알파가 0이다.
    pub color: [f32; 4],
}

impl SpriteInstance {
    /// 이어진 `u32` 둘(`clip`, `shape`)의 자리. 정점 셰이더가 `uvec2` 하나로 읽는다.
    pub const CLIP_AND_SHAPE_OFFSET: usize = std::mem::offset_of!(Self, clip);
}

#[cfg(test)]
impl SpriteInstance {
    /// 돌리거나 기울이지 않은 스프라이트의 `[x, y, w, h]`.
    pub(crate) fn dst_px(&self) -> [f32; 4] {
        let [w, w_slant, h_slant, h] = self.edges_px;
        assert_eq!([w_slant, h_slant], [0.0; 2], "rotated or sheared");
        [self.origin_px[0], self.origin_px[1], w, h]
    }
}

/// `clip` 하나. std430 배치다.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipShape {
    /// 스킨 px → 상자 가운데를 원점으로 한 좌표로 바꾸는 변환의 두 축과 원점.
    to_local_axes: [f32; 4],
    to_local_origin: [f32; 2],
    half_size_px: [f32; 2],
    radius_px: f32,
    /// 이 `clip`을 감싸는 바깥 `clip`.
    outer: u32,
    padding: [f32; 2],
}

/// 둥근 사각형 하나. std430 배치이고 색은 premultiplied alpha다.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShape {
    fill: [f32; 4],
    fill_to: [f32; 4],
    border_color: [f32; 4],
    shadow_color: [f32; 4],
    half_size_px: [f32; 2],
    /// 가운데 기준 좌표와 내적해 0.5를 더하면 그라데이션 위치(0~1)가 되는 벡터.
    gradient: [f32; 2],
    shadow_offset_px: [f32; 2],
    shadow_size_px: f32,
    radius_px: f32,
    border_width_px: f32,
    padding: [f32; 3],
}

/// 둥근 사각형의 모양. 색은 알파를 곱하지 않은 값이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxStyle {
    pub fill: [f32; 4],
    /// `fill`과 같으면 단색이다.
    pub fill_to: [f32; 4],
    /// 그라데이션 진행 방향. 0도가 오른쪽, 90도가 아래쪽이다.
    pub fill_angle_deg: f32,
    /// 짧은 변의 절반보다 크면 절반으로 본다.
    pub radius_px: f32,
    pub border_width_px: f32,
    pub border_color: [f32; 4],
    pub shadow: Option<BoxShadow>,
}

/// 상자 밖으로만 보이는 그림자.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow {
    pub color: [f32; 4],
    /// 상자 가장자리에서 바깥으로 사라질 때까지의 폭.
    pub size_px: f32,
    pub offset_px: [f32; 2],
}

/// 같은 텍스처로 그리는 연속된 인스턴스 범위.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawBatch {
    /// 텍스처 세트의 이미지 인덱스. 텍스처 없이 색만 칠하면 `None`이다.
    pub image: Option<usize>,
    pub first_instance: u32,
    pub instance_count: u32,
}

/// 뒤이어 넣는 스프라이트에 곱할 그룹 상태. `SpriteList::enter_group`이 돌려준 것을 `leave_group`에 준다.
#[derive(Debug, Clone, Copy, PartialEq)]
#[must_use = "leave_group에 돌려주지 않으면 그룹이 끝나지 않는다"]
pub struct GroupState {
    transform: Affine,
    color: [f32; 4],
    clip: u32,
}

impl GroupState {
    const ROOT: Self = Self {
        transform: Affine::IDENTITY,
        color: WHITE,
        clip: NO_SHAPE,
    };
}

/// 한 프레임에 그릴 스프라이트. 생성할 때 정한 용량을 넘으면 더 넣지 않고 버린 수만 센다.
#[derive(Debug)]
pub struct SpriteList {
    instances: Vec<SpriteInstance>,
    batches: Vec<DrawBatch>,
    clips: Vec<ClipShape>,
    boxes: Vec<BoxShape>,
    group: GroupState,
    dropped_count: u64,
}

impl SpriteList {
    /// 한 프레임에 쓸 수 있는 `clip`과 둥근 사각형 수. 스킨 컴파일러가 이 수를 넘는 스킨을 거절한다.
    pub const MAX_CLIPS: usize = MAX_CLIP_GROUPS;
    pub const MAX_BOXES: usize = MAX_RECT_PARTS;

    /// `capacity`는 한 프레임의 최대 인스턴스 수다. 이 크기만큼 미리 할당하고 다시 할당하지 않는다.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            instances: Vec::with_capacity(capacity),
            batches: Vec::with_capacity(capacity),
            clips: Vec::with_capacity(Self::MAX_CLIPS),
            boxes: Vec::with_capacity(Self::MAX_BOXES),
            group: GroupState::ROOT,
            dropped_count: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.instances.capacity()
    }

    /// 목록을 비우고 그룹 밖으로 나간다. 버린 수는 누적값이라 남긴다.
    pub fn clear(&mut self) {
        self.instances.clear();
        self.batches.clear();
        self.clips.clear();
        self.boxes.clear();
        self.group = GroupState::ROOT;
    }

    /// 이 뒤로 넣는 스프라이트에 `transform`과 `color`를 곱한다. 이미 그룹 안이면 그 안에 겹친다.
    pub fn enter_group(&mut self, transform: &Affine, color: [f32; 4]) -> GroupState {
        let outer = self.group;
        self.group.transform = transform.then(&outer.transform);
        self.group.color = multiplied(outer.color, color);
        outer
    }

    /// 지금 그룹에 넣는 스프라이트를 `rect_px`(그룹 좌표) 안으로 자른다. 바깥 그룹의 `clip`도 계속 적용된다.
    pub fn clip_group(&mut self, rect_px: [f32; 4], radius_px: f32) {
        if self.clips.len() == Self::MAX_CLIPS {
            debug_assert!(false, "the skin compiler limits clips");
            return;
        }
        let half_size_px = half_size(rect_px);
        let center =
            Affine::translation([rect_px[0] + half_size_px[0], rect_px[1] + half_size_px[1]]);
        let to_local = center.then(&self.group.transform).inverse();
        let index = self.clips.len() as u32;
        self.clips.push(ClipShape {
            to_local_axes: axes(&to_local.unwrap_or_default()),
            to_local_origin: to_local.unwrap_or_default().origin,
            // 넓이가 0으로 눌린 그룹은 모두 잘라 낸다.
            half_size_px: to_local.map_or(CLIPS_EVERYTHING, |_| half_size_px),
            radius_px: clamped_radius(radius_px, half_size_px),
            outer: self.group.clip,
            padding: [0.0; 2],
        });
        self.group.clip = index;
    }

    /// 지금 그룹의 원점을 가장 가까운 화면 픽셀로 옮긴다. 그룹 1px이 화면 1px이 아니면(돌리거나 늘린 그룹)
    /// 맞출 격자가 없으므로 그대로 둔다. `screen_scale`은 스킨 1px이 차지하는 화면 px 수다.
    pub fn snap_group_to_screen(&mut self, screen_scale: f32) {
        let transform = &mut self.group.transform;
        let is_screen_sized = axes(transform)
            .into_iter()
            .zip(axes(&Affine::IDENTITY))
            .all(|(axis, unit)| (axis * screen_scale - unit).abs() < SCREEN_SIZED_TOLERANCE);
        if is_screen_sized {
            transform.origin = transform
                .origin
                .map(|origin_px| (origin_px * screen_scale).round() / screen_scale);
        }
    }

    /// `outer`는 이 그룹에 들어올 때 `enter_group`이 돌려준 값이다.
    pub fn leave_group(&mut self, outer: GroupState) {
        self.group = outer;
    }

    pub fn push(&mut self, image: usize, blend: SpriteBlend, quad: SpriteQuad) {
        self.push_instance(Some(image), blend, &quad, NO_SHAPE);
    }

    /// 텍스처 없이 `quad.color`로 칠한다. 가장자리를 다듬지 않아 이어 붙인 사각형 사이에 틈이 없다.
    pub fn push_solid(&mut self, blend: SpriteBlend, quad: SpriteQuad) {
        self.push_instance(None, blend, &quad, NO_SHAPE);
    }

    /// `quad.rect_px`에 둥근 사각형을 그린다. `quad.color`는 채우기·테두리·그림자에 모두 곱하고 `quad.uv`는 쓰지 않는다.
    /// 폭이나 높이가 0이면 그리지 않는다.
    pub fn push_box(&mut self, blend: SpriteBlend, quad: SpriteQuad, style: &BoxStyle) {
        let [x, y, w, h] = quad.rect_px;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if self.boxes.len() == Self::MAX_BOXES {
            self.dropped_count += 1;
            return;
        }
        let half_size_px = half_size(quad.rect_px);
        let radius_px = clamped_radius(style.radius_px, half_size_px);
        let shadow = style.shadow.unwrap_or(BoxShadow {
            color: [0.0; 4],
            size_px: 0.0,
            offset_px: [0.0; 2],
        });
        let shape = self.boxes.len() as u32;
        self.boxes.push(BoxShape {
            fill: premultiplied(style.fill),
            fill_to: premultiplied(style.fill_to),
            border_color: premultiplied(style.border_color),
            shadow_color: premultiplied(shadow.color),
            half_size_px,
            gradient: gradient(style.fill_angle_deg, half_size_px),
            shadow_offset_px: shadow.offset_px,
            shadow_size_px: shadow.size_px,
            radius_px,
            border_width_px: style.border_width_px,
            padding: [0.0; 3],
        });

        let edge_px = if radius_px > 0.0 {
            SMOOTH_EDGE_PADDING_PX
        } else {
            0.0
        };
        let [shadow_x, shadow_y] = shadow.offset_px;
        let left = edge_px.max(shadow.size_px - shadow_x);
        let right = edge_px.max(shadow.size_px + shadow_x);
        let top = edge_px.max(shadow.size_px - shadow_y);
        let bottom = edge_px.max(shadow.size_px + shadow_y);
        let [half_w, half_h] = half_size_px;
        let quad = SpriteQuad {
            rect_px: [x - left, y - top, w + left + right, h + top + bottom],
            uv: [
                -half_w - left,
                -half_h - top,
                half_w + right,
                half_h + bottom,
            ],
            ..quad
        };
        self.push_instance(None, blend, &quad, shape);
    }

    fn push_instance(
        &mut self,
        image: Option<usize>,
        blend: SpriteBlend,
        quad: &SpriteQuad,
        shape: u32,
    ) {
        if self.instances.len() == self.instances.capacity() {
            self.dropped_count += 1;
            return;
        }
        let first_instance = self.instances.len() as u32;
        self.instances
            .push(instance(&self.group, blend, quad, shape));
        match self.batches.last_mut() {
            Some(batch) if batch.image == image => batch.instance_count += 1,
            _ => self.batches.push(DrawBatch {
                image,
                first_instance,
                instance_count: 1,
            }),
        }
    }

    pub fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    pub fn batches(&self) -> &[DrawBatch] {
        &self.batches
    }

    pub fn clips(&self) -> &[ClipShape] {
        &self.clips
    }

    pub fn boxes(&self) -> &[BoxShape] {
        &self.boxes
    }

    /// 용량이 모자라 버린 인스턴스의 누적 수.
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count
    }
}

fn instance(
    group: &GroupState,
    blend: SpriteBlend,
    quad: &SpriteQuad,
    shape: u32,
) -> SpriteInstance {
    let [x, y, w, h] = quad.rect_px;
    let to_screen = quad.transform.then(&group.transform);
    let [x_axis_x, x_axis_y, y_axis_x, y_axis_y] = axes(&to_screen);
    let mut color = premultiplied(multiplied(group.color, quad.color));
    if blend == SpriteBlend::Additive {
        // 합성식이 `원본 + 바탕 × (1 − 원본 알파)`라서 알파를 0으로 두면 더하기만 한다.
        color[3] = 0.0;
    }
    SpriteInstance {
        edges_px: [x_axis_x * w, x_axis_y * w, y_axis_x * h, y_axis_y * h],
        origin_px: to_screen.apply([x, y]),
        clip: group.clip,
        shape,
        uv: quad.uv,
        color,
    }
}

fn axes(transform: &Affine) -> [f32; 4] {
    let ([x0, x1], [y0, y1]) = (transform.x_axis, transform.y_axis);
    [x0, x1, y0, y1]
}

fn half_size([_, _, w, h]: [f32; 4]) -> [f32; 2] {
    [w / 2.0, h / 2.0]
}

fn clamped_radius(radius_px: f32, [half_w, half_h]: [f32; 2]) -> f32 {
    radius_px.min(half_w).min(half_h).max(0.0)
}

/// 시작 색과 끝 색이 상자의 마주 보는 모서리에 딱 닿게 한다(CSS `linear-gradient`와 같은 길이).
fn gradient(angle_deg: f32, [half_w, half_h]: [f32; 2]) -> [f32; 2] {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    let length_px = 2.0 * (half_w * cos.abs() + half_h * sin.abs());
    [cos / length_px, sin / length_px]
}

fn multiplied(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|channel| a[channel] * b[channel])
}

fn premultiplied([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    [r * a, g * a, b * a, a]
}

#[cfg(test)]
mod tests;
