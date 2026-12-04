# 0001. SDL_GPU를 FFI 전용 크레이트에서 직접 호출한다

- 상태: 채택
- 날짜: 2026-12-04

## 배경

노트 렌더링에 SDL_GPU(Vulkan)를 쓴다. 지연 시간을 줄이고 렌더링을 직접 관리하기 위해서다. 기본값은 vsync다.

`sdl3` 0.23 크레이트에도 안전한 `sdl3::gpu` 래퍼가 있다. 하지만 이 래퍼를 쓰면 두 가지 문제가 생긴다.

- **매 프레임 힙 할당이 생긴다.** swapchain 텍스처를 받을 때 `Arc::new`가 일어나고, `submit_and_acquire_fence`에서도 `Arc::new`가 일어난다. `wait_fences`는 안에서 `Vec`를 collect한다. 그런데 CLAUDE.md는 플레이 중 힙 할당 0을 목표로 한다.
- **필요한 함수가 없다.** `SDL_SetGPUAllowedFramesInFlight`(기본값 2)와 `SDL_WindowSupportsGPUPresentMode`가 빠져 있다.
  - 펜스를 기다리는 방식으로 frames in flight를 1로 흉내 낼 수는 있다. 하지만 그러면 위의 할당이 프레임당 3회로 늘어난다.

## 결정

- `crates/prismic-gpu` 크레이트를 만든다. 이 크레이트에서 `sdl3::sys`(sdl3-sys)의 SDL_GPU 함수를 직접 호출한다.
- `unsafe`는 이 크레이트 안에만 둔다. 밖에는 안전한 API만 내보낸다.
  - 창 생성과 이벤트 처리는 지금처럼 `sdl3` 크레이트의 안전한 API로 한다.
  - `prismic-gpu`는 창의 raw 포인터만 빌려 쓰고, 수명은 `&Window`로 묶는다.
- 장치와 swapchain 설정:
  - Vulkan 드라이버로 고정한다(`SDL_CreateGPUDevice`의 `name` 인자에 `"vulkan"`).
  - 셰이더는 SPIR-V만 쓴다.
  - frames in flight는 1로 둔다.
  - present mode의 기본값은 VSYNC다. 요청한 모드를 지원하지 않으면 VSYNC로 돌아간다.
- 노트 위치 계산(스크롤, 배치)은 `prismic-render`에 둔다. 이 크레이트는 `#![forbid(unsafe_code)]`이고 SDL에 의존하지 않는다.
- CLAUDE.md의 unsafe 예외 목록에 `prismic-gpu`를 추가한다.

## 결과

- 플레이 중 프레임 루프에서 힙 할당 0을 지킨다.
- frames in flight를 1로 둬서 지연이 줄어든다. 대신 처리량은 떨어진다. 노트 렌더링은 부하가 작아서 문제가 되지 않는다.
- unsafe 코드가 PipeWire 말고 한 곳 더 늘어난다. 모든 `unsafe` 블록에 `// SAFETY:` 주석을 단다.
- SDL_GPU 구조체와 함수 시그니처는 `sdl3-sys` 버전(`Cargo.lock`)을 따른다. SDL을 올릴 때 이 크레이트를 같이 확인해야 한다.
- 바꿀 수 있는 조건: 나중에 `sdl3` 래퍼가 할당 없이 swapchain과 frames in flight를 지원하게 되면 다시 검토한다.
