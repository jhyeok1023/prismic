# 서드파티 고지

prismic은 아래 소프트웨어를 사용합니다. Rust 의존성의 라이선스 전문은 `cargo about generate about.hbs`로 만든 `THIRD-PARTY-LICENSES.html`에 있고, 배포 압축 파일에 함께 들어갑니다.

## SDL3

- 라이선스: zlib
- 출처: https://github.com/libsdl-org/SDL
- Windows 배포 압축 파일에는 `SDL3.dll`이 동적 링크용으로 들어 있습니다. Linux에서는 시스템 SDL3를 씁니다.

## FFmpeg

- 라이선스: LGPL 2.1 이상 (GPL 빌드는 쓰지 않습니다)
- 용도: BGA 동영상 디코딩
- 출처: https://ffmpeg.org/ , 소스 코드: https://ffmpeg.org/download.html
- Windows 배포 압축 파일에는 BtbN FFmpeg-Builds의 LGPL 공유 빌드(https://github.com/BtbN/FFmpeg-Builds)에서 가져온 `avcodec`, `avformat`, `avutil`, `swscale`, `swresample` DLL이 들어 있습니다. 정확한 빌드 버전은 압축 파일의 `FFMPEG-BUILD.txt`에 있습니다.
- prismic은 FFmpeg를 동적으로 링크하므로, 사용자는 같은 이름의 호환 LGPL 빌드 DLL로 바꿔 쓸 수 있습니다.
- Linux에서는 시스템 FFmpeg를 씁니다.

## Rust 의존성

- 라이선스: MIT, Apache-2.0, BSD-3-Clause, ISC, Zlib, Unicode-3.0, Apache-2.0 WITH LLVM-exception, MPL-2.0, WTFPL
- MPL-2.0 크레이트(`symphonia` 계열)는 수정 없이 crates.io 소스 그대로 사용합니다. 소스는 https://github.com/pdeljanov/Symphonia 에서 받을 수 있습니다.
- 전체 목록과 라이선스 전문은 `THIRD-PARTY-LICENSES.html`을 보세요. 목록은 `cargo about generate about.hbs`로 다시 만들 수 있습니다.
