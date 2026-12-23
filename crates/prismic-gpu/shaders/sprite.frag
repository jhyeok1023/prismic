#version 450

// 색은 모두 premultiplied alpha다.

layout(location = 0) in vec2 in_uv;
layout(location = 1) in vec4 in_color;
layout(location = 2) in vec2 in_position_px;
layout(location = 3) flat in uvec2 in_clip_and_shape;

// ClipShape(prismic-render)와 같은 배치다.
struct Clip {
    vec4 to_local_axes;
    vec2 to_local_origin;
    vec2 half_size_px;
    float radius_px;
    uint outer;
};

// BoxShape(prismic-render)와 같은 배치다.
struct Box {
    vec4 fill;
    vec4 fill_to;
    vec4 border_color;
    vec4 shadow_color;
    vec2 half_size_px;
    vec2 gradient;
    vec2 shadow_offset_px;
    float shadow_size_px;
    float radius_px;
    float border_width_px;
};

// SDL_GPU SPIR-V 규칙: 조각 셰이더 샘플러는 set 2이고 스토리지 버퍼는 샘플러 다음 번호다.
layout(set = 2, binding = 0) uniform sampler2D sprite_texture;
layout(std430, set = 2, binding = 1) readonly buffer Clips { Clip clips[]; };
layout(std430, set = 2, binding = 2) readonly buffer Boxes { Box boxes[]; };

layout(location = 0) out vec4 out_color;

const uint NO_SHAPE = 0xFFFFFFFFu;
// prismic-pskin의 MAX_CLIP_DEPTH와 같다.
const int MAX_CLIP_DEPTH = 4;
// 모서리를 다듬지 않는 상자에서, 변 위에 놓인 화소가 보간 오차로 빠지지 않게 한다.
const float EDGE_TOLERANCE_PX = 1e-3;
const float MIN_LENGTH_PX = 1e-6;

// 둥근 사각형 가장자리까지의 거리. 안쪽이 음수다.
float box_distance(vec2 from_center, vec2 half_size, float radius) {
    vec2 beyond = abs(from_center) - half_size + radius;
    return length(max(beyond, 0.0)) + min(max(beyond.x, beyond.y), 0.0) - radius;
}

// 화소가 가장자리 안쪽에 걸친 비율. 화소 가운데가 화면 반 px 넘게 안쪽이면 1이다.
float coverage(float distance_px) {
    float pixel_length = length(vec2(dFdx(distance_px), dFdy(distance_px)));
    return clamp(0.5 - distance_px / max(pixel_length, MIN_LENGTH_PX), 0.0, 1.0);
}

vec4 box_color(Box box, vec2 from_center) {
    float edge = box_distance(from_center, box.half_size_px, box.radius_px);
    float inside = box.radius_px > 0.0 ? coverage(edge) : step(edge, EDGE_TOLERANCE_PX);

    float along = clamp(dot(from_center, box.gradient) + 0.5, 0.0, 1.0);
    vec4 body = mix(box.fill, box.fill_to, along);
    if (box.border_width_px > 0.0) {
        vec4 bordered = box.border_color + body * (1.0 - box.border_color.a);
        body = mix(bordered, body, coverage(edge + box.border_width_px));
    }

    float shadow_edge = box_distance(from_center - box.shadow_offset_px, box.half_size_px, box.radius_px);
    float shadow = 1.0 - clamp(shadow_edge / max(box.shadow_size_px, MIN_LENGTH_PX), 0.0, 1.0);
    // 제곱하면 바깥 끝에서 기울기가 0이 되어 그림자 경계가 보이지 않는다.
    return body * inside + box.shadow_color * (shadow * shadow * (1.0 - inside));
}

float clip_coverage(uint index) {
    float covered = 1.0;
    for (int depth = 0; depth < MAX_CLIP_DEPTH && index != NO_SHAPE; depth++) {
        Clip clip = clips[index];
        vec2 from_center = clip.to_local_axes.xy * in_position_px.x
                         + clip.to_local_axes.zw * in_position_px.y
                         + clip.to_local_origin;
        covered *= coverage(box_distance(from_center, clip.half_size_px, clip.radius_px));
        index = clip.outer;
    }
    return covered;
}

void main() {
    uint clip = in_clip_and_shape.x;
    uint shape = in_clip_and_shape.y;
    vec4 color = shape == NO_SHAPE ? textureLod(sprite_texture, in_uv, 0.0) : box_color(boxes[shape], in_uv);
    out_color = color * in_color * clip_coverage(clip);
}
