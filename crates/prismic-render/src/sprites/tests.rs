use super::*;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn solid(rect_px: [f32; 4]) -> SpriteQuad {
    SpriteQuad::solid(rect_px, WHITE)
}

fn plain_box() -> BoxStyle {
    BoxStyle {
        fill: WHITE,
        fill_to: WHITE,
        fill_angle_deg: 0.0,
        radius_px: 0.0,
        border_width_px: 0.0,
        border_color: WHITE,
        shadow: None,
    }
}

fn assert_all_close<const N: usize>(actual: [f32; N], expected: [f32; N]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() < 1e-3, "{actual:?} != {expected:?}");
    }
}

#[test]
fn affine_applies_the_inner_transform_first() {
    let moved_then_scaled = Affine::translation([10.0, 0.0]).then(&Affine::scale(2.0, 2.0));
    assert_eq!(moved_then_scaled.apply([1.0, 1.0]), [22.0, 2.0]);
    let clockwise = Affine::rotation_deg(90.0).around([10.0, 10.0]);
    assert_all_close(clockwise.apply([20.0, 10.0]), [10.0, 20.0]);
}

#[test]
fn affine_inverse_undoes_the_transform() {
    let transform = Affine::shear(0.3, 0.1)
        .then(&Affine::rotation_deg(30.0))
        .then(&Affine::scale(2.0, 0.5))
        .then(&Affine::translation([7.0, -3.0]));
    let inverse = transform.inverse().unwrap();
    assert_all_close(inverse.apply(transform.apply([12.0, 34.0])), [12.0, 34.0]);
    assert_eq!(Affine::scale(0.0, 1.0).inverse(), None);
}

#[test]
fn nested_groups_multiply_and_end_where_they_began() {
    let mut out = SpriteList::with_capacity(4);
    let root = out.enter_group(&Affine::translation([10.0, 0.0]), [1.0, 1.0, 1.0, 0.5]);
    let outer = out.enter_group(&Affine::scale(2.0, 2.0), [0.5, 1.0, 1.0, 0.5]);
    out.push_solid(SpriteBlend::Alpha, solid([1.0, 1.0, 3.0, 4.0]));
    out.leave_group(outer);
    out.push_solid(SpriteBlend::Alpha, solid([1.0, 1.0, 3.0, 4.0]));
    out.leave_group(root);
    out.push_solid(SpriteBlend::Alpha, solid([1.0, 1.0, 3.0, 4.0]));

    let [inner, middle, outside] = out.instances() else {
        panic!("{:?}", out.instances());
    };
    assert_eq!(inner.dst_px(), [12.0, 2.0, 6.0, 8.0]);
    assert_eq!(inner.color, [0.125, 0.25, 0.25, 0.25]);
    assert_eq!(middle.dst_px(), [11.0, 1.0, 3.0, 4.0]);
    assert_eq!(middle.color, [0.5; 4]);
    assert_eq!(outside.dst_px(), [1.0, 1.0, 3.0, 4.0]);
    assert_eq!(outside.color, WHITE);
}

#[test]
fn additive_sprites_share_a_batch_and_carry_no_alpha() {
    let mut out = SpriteList::with_capacity(4);
    let quad = SpriteQuad {
        color: [1.0, 0.5, 0.0, 0.5],
        ..SpriteQuad::plain([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0])
    };
    out.push(3, SpriteBlend::Alpha, quad);
    out.push(3, SpriteBlend::Additive, quad);
    assert_eq!(out.instances()[0].color, [0.5, 0.25, 0.0, 0.5]);
    assert_eq!(out.instances()[1].color, [0.5, 0.25, 0.0, 0.0]);
    assert_eq!(
        out.batches(),
        [DrawBatch {
            image: Some(3),
            first_instance: 0,
            instance_count: 2,
        }]
    );
}

#[test]
fn clips_chain_to_the_outer_clip() {
    let mut out = SpriteList::with_capacity(4);
    let root = out.enter_group(&Affine::translation([100.0, 50.0]), WHITE);
    out.clip_group([0.0, 0.0, 40.0, 20.0], 100.0);
    let outer = out.enter_group(&Affine::IDENTITY, WHITE);
    out.clip_group([0.0, 0.0, 10.0, 10.0], 0.0);
    out.push_solid(SpriteBlend::Alpha, solid([0.0, 0.0, 1.0, 1.0]));
    out.leave_group(outer);
    out.push_solid(SpriteBlend::Alpha, solid([0.0, 0.0, 1.0, 1.0]));
    out.leave_group(root);
    out.push_solid(SpriteBlend::Alpha, solid([0.0, 0.0, 1.0, 1.0]));

    let clips: Vec<u32> = out.instances().iter().map(|sprite| sprite.clip).collect();
    assert_eq!(clips, [1, 0, NO_SHAPE]);
    let [first, second] = out.clips() else {
        panic!("{:?}", out.clips());
    };
    assert_eq!((first.outer, second.outer), (NO_SHAPE, 0));
    // 상자 가운데(120, 60)가 원점으로 옮겨지고, 반지름은 짧은 변의 절반까지다.
    assert_eq!(first.to_local_origin, [-120.0, -60.0]);
    assert_eq!(first.half_size_px, [20.0, 10.0]);
    assert_eq!(first.radius_px, 10.0);
}

#[test]
fn flattened_clip_hides_its_group() {
    let mut out = SpriteList::with_capacity(1);
    let root = out.enter_group(&Affine::scale(0.0, 1.0), WHITE);
    out.clip_group([0.0, 0.0, 40.0, 20.0], 0.0);
    out.leave_group(root);
    assert_eq!(out.clips()[0].half_size_px, CLIPS_EVERYTHING);
}

#[test]
fn box_quad_grows_for_smooth_corners_and_shadow() {
    let mut out = SpriteList::with_capacity(4);
    let quad = solid([10.0, 10.0, 20.0, 10.0]);
    out.push_box(SpriteBlend::Alpha, quad, &plain_box());
    let shadowed = BoxStyle {
        radius_px: 3.0,
        shadow: Some(BoxShadow {
            color: RED,
            size_px: 6.0,
            offset_px: [2.0, 8.0],
        }),
        ..plain_box()
    };
    out.push_box(SpriteBlend::Alpha, quad, &shadowed);
    let sprites = out.instances();
    assert_eq!(sprites[0].dst_px(), [10.0, 10.0, 20.0, 10.0]);
    assert_eq!(sprites[0].uv, [-10.0, -5.0, 10.0, 5.0]);
    // 왼쪽 6−2, 오른쪽 6+2, 위는 다듬을 여백 1, 아래 6+8.
    assert_eq!(sprites[1].dst_px(), [6.0, 9.0, 32.0, 25.0]);
    assert_eq!(sprites[1].uv, [-14.0, -6.0, 18.0, 19.0]);
    assert_eq!((sprites[0].shape, sprites[1].shape), (0, 1));
}

#[test]
fn gradient_runs_from_corner_to_corner() {
    let half_size_px = [30.0, 10.0];
    for (angle_deg, end) in [
        (0.0, [30.0, 10.0]),
        (90.0, [30.0, 10.0]),
        (45.0, [30.0, 10.0]),
    ] {
        let [x, y] = gradient(angle_deg, half_size_px);
        assert_all_close([x * end[0] + y * end[1] + 0.5], [1.0]);
    }
}

#[test]
fn empty_box_is_not_drawn_and_extra_boxes_are_dropped() {
    let mut out = SpriteList::with_capacity(SpriteList::MAX_BOXES + 1);
    out.push_box(
        SpriteBlend::Alpha,
        solid([0.0, 0.0, 0.0, 5.0]),
        &plain_box(),
    );
    assert!(out.instances().is_empty());
    for _ in 0..=SpriteList::MAX_BOXES {
        out.push_box(
            SpriteBlend::Alpha,
            solid([0.0, 0.0, 5.0, 5.0]),
            &plain_box(),
        );
    }
    assert_eq!(out.boxes().len(), SpriteList::MAX_BOXES);
    assert_eq!(out.dropped_count(), 1);
}

#[test]
fn group_snaps_to_screen_px_only_when_drawn_at_screen_size() {
    const SCREEN_SCALE: f32 = 1.5;
    let origin_after_snap = |linear: Affine| {
        let mut sprites = SpriteList::with_capacity(1);
        let to_parent = linear.then(&Affine::translation([10.3, 20.1]));
        let outer = sprites.enter_group(&to_parent, WHITE);
        sprites.snap_group_to_screen(SCREEN_SCALE);
        sprites.push(
            0,
            SpriteBlend::Alpha,
            SpriteQuad::plain([0.0, 0.0, 1.0, 1.0], WHOLE_TEXTURE),
        );
        sprites.leave_group(outer);
        sprites.instances()[0].origin_px
    };
    let screen_sized = Affine::scale(1.0 / SCREEN_SCALE, 1.0 / SCREEN_SCALE);
    assert_eq!(origin_after_snap(screen_sized), [10.0, 20.0]);
    assert_eq!(origin_after_snap(Affine::IDENTITY), [10.3, 20.1]);
    assert_eq!(
        origin_after_snap(screen_sized.then(&Affine::rotation_deg(5.0))),
        [10.3, 20.1]
    );
}
