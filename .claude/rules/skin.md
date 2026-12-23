---
paths:
  - "crates/prismic-skin/**"
  - "crates/prismic-luaskin/**"
  - "crates/prismic-text/**"
  - "crates/prismic-render/**"
  - "crates/prismic-pskin/**"
  - "crates/prismic-skin-loader/**"
  - "src/skin_*.rs"
  - "src/select_skin.rs"
  - "src/play_values.rs"
---

# 스킨과 텍스트

- LR2 스킨(`.lr2skin`·CSV)은 `prismic-skin` 크레이트에서 직접 파싱한다. 이 크레이트는 SDL·GPU에 의존하지 않고 이미지를 RGBA8 바이트로만 넘긴다. 스킨 속 `LR2files\Theme` 경로는 실행 파일 옆 `Skins` 폴더로 바꾼다.
- 스킨 런타임(LR2 타이머, 플레이 중 op, DST 보간, 판정 문자·콤보·게이지 그리기)은 `prismic-render`의 `skin_state`·`skin_draw` 모듈에 둔다. DST 해석은 beatoraja `SkinObject`를 따른다(docs/adr/0003-skin-runtime-in-prismic-render.md).
- 플레이 스킨의 숫자·글자·막대 그래프는 곡 선택과 같은 부품(`prismic-render`의 `skin_parts`)으로 그리고, 값은 앱이 `PlaySource`(`src/play_values.rs`)로 준다. 번호는 beatoraja `SkinProperty`이고 상수는 `src/skin_property.rs`에 둔다. 시스템 폰트 글리프는 곡 로드 때 미리 만든다(docs/adr/0016-play-skin-values.md).
- 스킨 타이머는 디스플레이 시각과 같은 차트 시각 축에 둔다. READY(40)는 차트 시각 −max(시작 대기, `#PLAYSTART`), PLAY(41)는 차트 시각 0이다.
- DST 그리기 조건 op는 로드 때 평가해 거짓이면 오브젝트를 버리고, 플레이 중에 바뀌는 op(`prismic_skin::ops`)만 남긴다.
- 스킨 DST 오프셋(21열부터)은 사용자 값(`[skin.<화면>] offsets`, 런처에서 고친다)과 런타임 값(LIFT, SUD+)의 합으로 beatoraja `SkinObject`처럼 적용한다. LIFT는 이 경로로 올린다(docs/adr/0023-play-skin-graphs-timing-and-offsets.md).
- `#LR2FONT` 비트맵 폰트는 `prismic-skin`이 읽고, 폰트에 없는 글자는 시스템 폰트(`prismic-text`)로 그린다. `prismic-render`는 `SystemFont` 트레이트로만 시스템 폰트를 쓴다(`prismic-text`가 `prismic-render`에 의존하므로).
- 스킨 시스템 이미지 중 스테이지파일·배경·배너(100~102)는 고정 크기 스트리밍 텍스처이고, 곡을 고를 때마다 별도 스레드에서 디코딩·리사이즈해 올린다. 스킨 배경 동영상은 `prismic_bga::open_looping_video`로 디코더 EOF에서 다시 열어 반복한다.
- 게임 안 텍스트는 `prismic-text`가 그린다. ab_glyph로 글리프를 래스터화해 아틀라스(RGBA8 스트리밍 텍스처 하나)에 쌓고 글자마다 스프라이트를 낸다. 가변 폰트는 `wght` 400으로 맞춘다(Fedora 기본 CJK 폰트가 가변 폰트이고 기본 인스턴스가 Thin이다). fontdue는 가변 축을 못 바꿔서 쓰지 않는다.
- `[skin.<화면>] resolution`(`sd`·`hd`·`fullhd`·`uhd`)은 스킨 헤더의 `#RESOLUTION`을 덮어쓴다. `#RESOLUTION`이 없는 FHD 좌표 스킨(REMI-S)용이다(docs/adr/0030-skin-resolution-override.md).
- 스킨이 가리키는 파일(`.lr2skin`, `#INCLUDE`, `#IMAGE`, `#LR2FONT`와 그 텍스처, 배경 동영상)은 일반 파일일 때만 크기 상한을 두고 읽는다(`prismic-fs`). FIFO·장치 파일로 로더가 멈추거나 메모리를 다 쓰지 않게 하려는 것이다. 스킨 폴더 밖 경로는 막지 않는다(LR2 스킨은 `Theme` 아래 다른 스킨 파일도 쓴다).
- beatoraja Lua 스킨(`.luaskin`)은 `prismic-luaskin`이 샌드박스(스킨 폴더 안 파일만, HTTP 차단, 메모리·시간 상한)에서 실행해 `prismic-skin` 모델로 바꾼다. 플레이 중에는 Lua를 부르지 않는다. `draw`·`value`·`timer` 함수는 로드 때 굽고(op 조건·`DrawTable` 진리표·번호 통과), 굽지 못한 부품은 경고하고 건너뛴다(docs/adr/0039-beatoraja-lua-skin.md).
- 자체 형식 스킨(`.pskin`)은 `prismic-pskin`이 컴파일하고 `prismic-render`의 `NativeRenderer`가 그린다. 앱과 런처는 스킨을 `prismic-skin-loader`로만 읽는다. 시험 기간에는 `[experimental] skin_pipeline = "native"`일 때만 쓰고, 값은 `pskin_map` 대응표를 거쳐 옛 경로(플레이는 `PlayView`·`SkinState`, 곡 선택·결정·결과는 `SelectSource`·`SelectState`)에서 읽는다(docs/adr/0040-native-skin-format.md). 그룹·도형·사건 타이머의 결정과 남은 단계(가져오기 순서)는 docs/adr/0041-native-skin-groups-shapes-and-events.md에 있다. 그룹의 변형·색·`clip`은 `SpriteList`가 스프라이트를 넣을 때 곱하므로 부품은 자기가 그룹 안인지 몰라도 된다. 글자는 화면 픽셀 크기로 글리프를 만들어(`native/text.rs`) 스킨 좌표로 줄여 놓고, 곡 로드 때 `NativeRenderer::prewarm_text`로 미리 만든다. 스트리밍 이미지(스테이지파일·배너·동영상)는 스킨 이미지 번호와 GPU 텍스처 번호가 다르므로 `NativeRenderer::stream_image`로 짝을 알려 준다. LIFT·SUD+ 오프셋은 레인 길이에 비례하므로 앱이 `CompiledSkin::lane_length_px`를 `SkinState::set_lane_length_px`로 넘긴다. 문법은 `docs/skin-format.md`, 예제는 `docs/skin-examples/`에 있다(`minimal-play`·`minimal-screens`는 문법 예, `prismic`은 네 화면이 한 벌인 실제로 쓸 스킨이고 그림은 `prismic/tools/`의 스크립트로만 고친다). 게임 없이 화면을 PNG·동영상으로 뽑는 도구는 `tools/skin-preview`다(워크스페이스 밖이라 `cargo test --workspace`에 끼지 않는다).
