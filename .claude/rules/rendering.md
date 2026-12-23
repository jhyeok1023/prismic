---
paths:
  - "crates/prismic-gpu/**"
  - "crates/prismic-render/**"
  - "src/window.rs"
  - "src/texture_upload.rs"
  - "src/play_skin_textures.rs"
  - "src/skin_budget.rs"
---

# 렌더링과 창

- Linux는 기본으로 Wayland를 쓰고, `[video] xwayland`를 켜면 XWayland(SDL `x11` 드라이버)를 쓴다. 고른 드라이버로 고정하고 다른 드라이버로 폴백하지 않는다(실패하면 에러로 종료). XWayland 설정은 KWin이 화면공유 중 Wayland Vulkan FIFO를 20fps로 묶는 문제를 피하려고 둔다(docs/adr/0013-xwayland-option.md).
- 렌더링은 `prismic-gpu`가 SDL_GPU를 sdl3-sys로 직접 호출해서 한다(Vulkan 고정, 셰이더는 SPIR-V). `sdl3` 크레이트의 GPU 래퍼는 매 프레임 할당하고 `SDL_SetGPUAllowedFramesInFlight`가 없어서 쓰지 않는다(docs/adr/0001-sdl-gpu-ffi-crate.md). 셰이더는 GLSL 원본과 `glslc`로 만든 `.spv`를 같이 커밋한다(`crates/prismic-gpu/shaders/compile.sh`).
- GPU 장치는 창이 살아 있는 동안 하나만 두고, 장면마다 텍스처 세트를 만들고 지운다. 정적 이미지는 한 프레임에 8 MiB(`TEXTURE_UPLOAD_BYTES_PER_FRAME`)까지만 올린다. 장면 전환 중에도 프레임이 끊기지 않게 하려는 것이다(docs/adr/0008-scene-transition-and-texture-sets.md).
- 예외: 플레이 스킨 이미지는 VRAM 상주 텍스처로 올려 곡이 바뀌어도 남기고(원본 경로로 찾는다), `#IMAGE` 픽셀은 부팅 때 디코딩해 RAM 캐시(`SkinImageCache`)에 둔다. 플레이 스킨의 `#LR2FONT`는 그 곡 글자(`PlayInfo::skin_text_chars`)가 든 텍스처만 읽는다(docs/adr/0025-resident-play-skin-textures.md).
- present mode 기본값은 VSYNC이고, 지원하지 않는 모드를 요청하면 VSYNC로 돌아간다. frames in flight는 1이다.
- 프레임 제한은 `[video] max_fps`(0 = 제한 없음, 기본 0)이고 표시 방식과 상관없이 적용한다. swapchain을 받기 전에 마감 1ms 전까지 sleep하고 나머지는 바쁜 대기로 맞춘다. 한 간격 넘게 늦으면 밀린 프레임을 몰아 그리지 않고 지금부터 다시 센다(docs/adr/0011-frame-limit.md).
- 전체화면(`--fullscreen`)은 보더리스 데스크톱 전체화면만 쓴다(독점 모드 없음). Wayland에서 독점 모드는 viewport 확대라 버퍼가 출력 크기와 달라져 direct scanout을 막을 수 있다. 전체화면 전환을 `SDL_SyncWindow`로 기다린 뒤 swapchain을 만든다.
- 화면 시각은 swapchain 텍스처를 받은 직후 MONOTONIC으로 재고 믹서 시계 스냅샷으로 차트 시각으로 바꾼다. swapchain을 받은 뒤 화면에 나오기까지의 지연(컴포지터 포함)은 재지 않고 일정하다고 보고 디스플레이 오프셋으로 보정한다. SDL이 실제 표시 시각(`wp_presentation`)을 알려주지 않기 때문이다.
- 노트 y는 시각이 아니라 beat로 정한다(스크롤 속도가 BPM에 비례하고 STOP 동안 멈춘다). 가리지 않은 구간(SUD+ 아래 ~ LIFT 위) = 녹색 숫자 ÷ 600초 동안 곡 시작 BPM으로 진행하는 beat 수이고, 레인 전체 길이는 그것을 (1 − 흰 숫자/1000)으로 나눈 값이다. LIFT는 판정선·노트·마디선·LIFT/HIDDEN 덮개를 레인 길이 × LIFT만큼 올린다(docs/adr/0018-lane-cover-and-lift.md). 위치 계산(`prismic-render`)은 SDL에 의존하지 않는다.
- 합성은 premultiplied alpha 하나(`ONE, ONE_MINUS_SRC_ALPHA`)이고 파이프라인도 하나다. 스킨과 디코더는 알파를 곱하지 않은 색을 주고, `prismic-gpu`가 텍스처를 올릴 때와 `SpriteList`가 스프라이트를 넣을 때 곱한다. 가산 합성은 스프라이트 색의 알파를 0으로 둔다. 그래서 합성 방식이 바뀌어도 배치가 끊기지 않는다(docs/adr/0041-native-skin-groups-shapes-and-events.md).
- `SpriteInstance`·`ClipShape`·`BoxShape`(`prismic-render`)는 GPU 버퍼에 그대로 올라간다. 필드를 바꾸면 `sprite.vert`·`sprite.frag`의 구조체와 `.spv`도 같이 고친다. 어긋나도 컴파일 오류가 나지 않는다.
