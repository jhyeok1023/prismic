#version 450

// SpriteInstance(prismic-render)와 같은 순서다.
layout(location = 0) in vec4 in_edges_px;
layout(location = 1) in vec2 in_origin_px;
layout(location = 2) in uvec2 in_clip_and_shape;
layout(location = 3) in vec4 in_uv;
layout(location = 4) in vec4 in_color;

// SDL_GPU SPIR-V 규칙: 정점 셰이더 유니폼은 set 1.
layout(set = 1, binding = 0) uniform Projection {
    vec2 skin_size_px;
    vec2 padding;
};

layout(location = 0) out vec2 out_uv;
layout(location = 1) out vec4 out_color;
layout(location = 2) out vec2 out_position_px;
layout(location = 3) flat out uvec2 out_clip_and_shape;

void main() {
    // 정점별 데이터 없이 gl_VertexIndex와 TRIANGLESTRIP 정점 4개로 사각형 하나를 만든다: (0,0) (1,0) (0,1) (1,1).
    vec2 corner = vec2(float(gl_VertexIndex & 1), float(gl_VertexIndex >> 1));
    vec2 position_px = in_origin_px + in_edges_px.xy * corner.x + in_edges_px.zw * corner.y;
    // SDL_GPU NDC는 백엔드와 상관없이 +Y가 위다. 스킨 좌표는 +Y가 아래라 뒤집는다.
    vec2 ndc = vec2(position_px.x / skin_size_px.x * 2.0 - 1.0,
                    1.0 - position_px.y / skin_size_px.y * 2.0);
    gl_Position = vec4(ndc, 0.0, 1.0);
    out_uv = mix(in_uv.xy, in_uv.zw, corner);
    out_color = in_color;
    out_position_px = position_px;
    out_clip_and_shape = in_clip_and_shape;
}
