# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

一款 BMS 播放器。

## 已实现的功能

- 支持平台:Linux、Windows
  - Windows 版本仅在 Linux 上完成了交叉编译,尚未在真实 Windows 上测试音频、输入和延迟。
- 谱面格式:`.bms`、`.bme`、`.bml`(7K SP)
- 自动识别文本编码:Shift_JIS、EUC-KR(CP949)、UTF-8
- `#RANDOM`/`#IF`、长条(`#LNTYPE 1`、`#LNOBJ`)、地雷音符
- BGA 图片与视频(FFmpeg)
- 以 beatmania IIDX 为准的判定、血槽(NORMAL)和得分
- 流速、SUD+、LIFT、判定偏移与显示偏移、自动演奏
- LR2 皮肤(游玩、选曲、决定、结算)
- 选曲:文件夹结构、选项面板、歌曲试听
- 结算画面与游玩记录(SQLite)
- 低延迟音频输出(Linux 使用 PipeWire,Windows 使用 WASAPI)和自行实现的键音混音器
- 启动器(`prismic-launcher`):设置、键位、皮肤选择、启动器语言(韩语、英语、日语、简体中文)

## 本地构建

需要 [Rust](https://rustup.rs/) 工具链(支持 edition 2024 的较新 stable 版本)以及下列依赖。

### Linux

需要 SDL3(通过 `pkg-config` 查找)、PipeWire 开发头文件、FFmpeg 开发文件和 libclang。
PipeWire 和 FFmpeg 的绑定会在构建时由 libclang 生成。

- Fedora:`sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel`(`ffmpeg-devel` 来自 RPM Fusion)
- Debian/Ubuntu:`sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev`
- Arch:`sudo pacman -S sdl3 pipewire clang ffmpeg`

### Windows

- 下载 FFmpeg 的 **LGPL 共享版**构建(包含 `include/`、`lib/` 和 `bin/`),将 `FFMPEG_DIR` 设为其根目录,并安装 LLVM(libclang)。
- 构建完成后,把 `bin/` 中的 `avcodec`、`avformat`、`avutil`、`swscale`、`swresample` 这几个 DLL 复制到 `prismic.exe` 所在目录。
- 如需在 Linux 上交叉编译,请参阅 `scripts/build-windows.sh` 和 [docs/adr/0022-windows-wasapi-and-raw-input.md](docs/adr/0022-windows-wasapi-and-raw-input.md)。

### 构建与运行

```sh
cargo build --release
cargo run --release                          # 从选曲画面启动
cargo run --release -p prismic-launcher      # 设置启动器
```

设置(`config.toml`)和游玩记录(`records.db`)保存在可执行文件所在目录,皮肤放在同一目录下的 `Skins` 文件夹中。
歌曲文件夹在启动器中指定。

遇到问题时,请附上可执行文件所在目录下 `Logs` 文件夹中的 `prismic_rCURRENT.log` 进行反馈。需要更详细的日志时,请设置环境变量 `RUST_LOG=debug` 后运行。

开发时可用以下命令检查:

```sh
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

## AI 使用说明

本项目在开发中大量使用了 AI 辅助。
大部分代码由 Claude Code 编写,方向由我来决定并负责审查。

## 许可证

本项目采用 [BSD-3-Clause](LICENSE) 许可证。
