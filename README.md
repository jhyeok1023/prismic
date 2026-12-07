# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

BMS 플레이어

## 지원 기능

- 지원 환경: Linux, Windows
- 차트 형식: `.bms`, `.bme`, `.bml` (7K SP)
- 텍스트 인코딩 자동 감지: Shift_JIS, EUC-KR(CP949), UTF-8
- `#RANDOM`/`#IF`, 롱노트(`#LNTYPE 1`, `#LNOBJ`), 지뢰 노트
- BGA 이미지·동영상
- beatmania IIDX 기준 판정, 게이지(NORMAL), 점수
- 하이스피드, SUD+, LIFT, 판정·디스플레이 오프셋, 오토플레이
- LR2 스킨(곡 선택, 결정, 플레이, 결과)
- 곡 선택: 폴더 구조, 옵션 패널, 곡 미리듣기
- 플레이 기록 저장
- 낮은 지연의 오디오 출력(Linux는 PipeWire, Windows는 WASAPI)
- 설정 런처: 키 배치, 스킨 선택, 런처 언어(한국어·영어·일본어·중국어 간체)

> [!NOTE]
> Windows는 Linux에서 교차 빌드만 확인했습니다. 실제 Windows에서 소리·입력·지연은 아직 테스트하지 않았습니다.

## 설치

[Releases](https://github.com/jhyeok1023/prismic/releases)에서 Linux(`.tar.gz`) 또는 Windows(`.zip`) 압축 파일을 받아 풉니다.
Linux 압축 파일은 SDL3, PipeWire, FFmpeg 런타임 라이브러리가 시스템에 설치되어 있어야 합니다.

## 사용법

1. 스킨을 실행 파일 옆 `Skins` 폴더에 넣습니다.
2. `prismic-launcher`를 실행해 곡 폴더, 키 배치, 스킨을 설정합니다.
3. `prismic`을 실행하면 곡 선택 화면으로 시작합니다.

설정(`config.toml`)과 플레이 기록(`records.db`)은 실행 파일 옆에 저장됩니다.

### 문제 보고

실행 파일 옆 `Logs/prismic_rCURRENT.log`를 첨부해 주세요. 더 자세한 로그가 필요하면 환경변수 `RUST_LOG=debug`로 실행합니다.

## 소스에서 빌드

[Rust](https://rustup.rs/) 최신 stable 툴체인(edition 2024)과 아래 의존성이 필요합니다.

### Linux

SDL3, PipeWire 개발 헤더, FFmpeg 개발 파일, libclang(바인딩 생성용)을 설치합니다.

| 배포판 | 명령 |
|---|---|
| Fedora | `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel` (`ffmpeg-devel`은 RPM Fusion) |
| Debian/Ubuntu | `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev` |
| Arch | `sudo pacman -S sdl3 pipewire clang ffmpeg` |

```sh
cargo run --release                       # 게임
cargo run --release -p prismic-launcher   # 설정 런처
```

### Windows

1. FFmpeg **LGPL 공유 빌드**(`include/`, `lib/`, `bin/` 포함)를 받아 환경변수 `FFMPEG_DIR`을 그 루트로 지정합니다.
2. LLVM(libclang)을 설치합니다.
3. 빌드 후 FFmpeg `bin/`의 `avcodec`, `avformat`, `avutil`, `swscale`, `swresample` DLL을 `prismic.exe` 옆에 복사합니다.

Linux에서 교차 빌드하려면 `scripts/build-windows.sh`와 [ADR 0022](docs/adr/0022-windows-wasapi-and-raw-input.md)를 참고하세요.

### 개발 확인

```sh
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

## AI 사용

이 프로젝트는 AI의 도움을 많이 받아 개발합니다.
코드의 대부분은 Claude Code로 작성하며, 방향은 제가 정하고 검토합니다.

## 라이선스

이 프로젝트는 [BSD-3-Clause](LICENSE) 라이선스를 따릅니다.
