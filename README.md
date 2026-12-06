# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

BMS 플레이어

## 지원 기능

- 지원 환경: Linux, Windows
  - Windows 빌드는 Linux에서 교차 빌드만 확인했고, 실제 Windows에서 소리·입력·지연은 아직 테스트하지 않았습니다.
- 차트 형식: `.bms`, `.bme`, `.bml` (7K SP)
- 텍스트 인코딩 자동 감지: Shift_JIS, EUC-KR(CP949), UTF-8
- `#RANDOM`/`#IF`, 롱노트(`#LNTYPE 1`, `#LNOBJ`), 지뢰 노트
- BGA 이미지·동영상(FFmpeg)
- beatmania IIDX 기준 판정, 게이지(NORMAL), 점수
- 하이스피드, SUD+, LIFT, 판정·디스플레이 오프셋, 오토플레이
- LR2 스킨(플레이, 곡 선택, 결정, 결과)
- 곡 선택: 폴더 구조, 옵션 패널, 곡 미리듣기
- 결과 화면과 플레이 기록(SQLite)
- 낮은 지연의 오디오 출력(Linux는 PipeWire, Windows는 WASAPI)과 직접 구현한 키음 믹서
- 런처(`prismic-launcher`): 설정, 키 배치, 스킨 선택, 런처 언어(한국어·영어·일본어·중국어 간체)

## 로컬 빌드

[Rust](https://rustup.rs/) 툴체인(edition 2024를 지원하는 최신 stable)과 아래 의존성이 필요합니다.

### Linux

SDL3(`pkg-config`로 찾습니다), PipeWire 개발 헤더, FFmpeg 개발 파일, libclang이 필요합니다.
PipeWire와 FFmpeg 바인딩을 빌드할 때 libclang으로 생성하기 때문입니다.

- Fedora: `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel` (`ffmpeg-devel`은 RPM Fusion)
- Debian/Ubuntu: `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev`
- Arch: `sudo pacman -S sdl3 pipewire clang ffmpeg`

### Windows

- FFmpeg **LGPL 공유 빌드**(`include/`, `lib/`, `bin/` 포함)를 받아 `FFMPEG_DIR`을 그 루트로 지정하고, LLVM(libclang)을 설치합니다.
- 빌드 후 `bin/`의 `avcodec`, `avformat`, `avutil`, `swscale`, `swresample` DLL을 `prismic.exe` 옆에 복사합니다.
- Linux에서 교차 빌드하려면 `scripts/build-windows.sh`와 [docs/adr/0022-windows-wasapi-and-raw-input.md](docs/adr/0022-windows-wasapi-and-raw-input.md)를 참고하세요.

### 배포 압축 파일

태그 `vX.Y.Z`를 푸시하면 GitHub Actions가 Linux(tar.gz)와 Windows(zip) 압축 파일을 draft Release로 올립니다([docs/adr/0028-release-pipeline.md](docs/adr/0028-release-pipeline.md)). 압축 파일에는 빈 `Skins/` 폴더가 들어 있으니 스킨을 그 안에 넣으세요. Linux 압축 파일은 SDL3, PipeWire, FFmpeg 런타임 라이브러리를 시스템에서 찾습니다.

### 빌드와 실행

```sh
cargo build --release
cargo run --release                          # 곡 선택 화면으로 시작
cargo run --release -p prismic-launcher      # 설정 런처
```

설정(`config.toml`)과 플레이 기록(`records.db`)은 실행 파일 옆에 저장됩니다. 스킨은 실행 파일 옆 `Skins` 폴더에 넣습니다.
곡 폴더는 런처에서 지정합니다.

문제가 생기면 실행 파일 옆 `Logs` 폴더의 `prismic_rCURRENT.log`를 첨부해 알려 주세요. 더 자세한 로그가 필요하면 환경변수 `RUST_LOG=debug`로 실행합니다.

개발 중에는 다음 명령으로 확인합니다.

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
