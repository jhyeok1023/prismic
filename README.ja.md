# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

BMS プレイヤーです。

## 実装済みの機能

- 対応環境: Linux、Windows
  - Windows 版は Linux でのクロスビルドのみ確認済みで、実機の Windows での音声・入力・遅延はまだテストしていません。
- 譜面形式: `.bms`、`.bme`、`.bml`(7K SP)
- 文字コードの自動判別: Shift_JIS、EUC-KR(CP949)、UTF-8
- `#RANDOM`/`#IF`、ロングノート(`#LNTYPE 1`、`#LNOBJ`)、地雷ノート
- BGA の画像・動画(FFmpeg)
- beatmania IIDX に準拠した判定、ゲージ(NORMAL)、スコア
- ハイスピード、SUD+、LIFT、判定・表示オフセット、オートプレイ
- LR2 スキン(プレイ、選曲、決定、リザルト)
- 選曲: フォルダ構造、オプションパネル、曲のプレビュー
- リザルト画面とプレイ記録(SQLite)
- 低遅延のオーディオ出力(Linux は PipeWire、Windows は WASAPI)と自前のキー音ミキサー
- ランチャー(`prismic-launcher`): 設定、キー配置、スキン選択、ランチャーの表示言語(韓国語・英語・日本語・簡体字中国語)

## ローカルでのビルド

[Rust](https://rustup.rs/) のツールチェーン(edition 2024 に対応した最新の stable)と、以下の依存ライブラリが必要です。

### Linux

SDL3(`pkg-config` で検出します)、PipeWire の開発用ヘッダー、FFmpeg の開発用ファイル、libclang が必要です。
PipeWire と FFmpeg のバインディングは、ビルド時に libclang で生成されます。

- Fedora: `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel`(`ffmpeg-devel` は RPM Fusion のパッケージです)
- Debian/Ubuntu: `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev`
- Arch: `sudo pacman -S sdl3 pipewire clang ffmpeg`

### Windows

- FFmpeg の **LGPL 共有ビルド**(`include/`、`lib/`、`bin/` を含むもの)を入手し、`FFMPEG_DIR` にそのルートを指定したうえで、LLVM(libclang)をインストールします。
- ビルド後、`bin/` にある `avcodec`、`avformat`、`avutil`、`swscale`、`swresample` の DLL を `prismic.exe` と同じフォルダーにコピーします。
- Linux からクロスビルドする場合は、`scripts/build-windows.sh` と [docs/adr/0022-windows-wasapi-and-raw-input.md](docs/adr/0022-windows-wasapi-and-raw-input.md) を参照してください。

### ビルドと実行

```sh
cargo build --release
cargo run --release                          # 選曲画面から起動
cargo run --release -p prismic-launcher      # 設定用ランチャー
```

設定(`config.toml`)とプレイ記録(`records.db`)は実行ファイルと同じ場所に保存されます。スキンは実行ファイルの隣にある `Skins` フォルダーに置きます。
曲フォルダーはランチャーで指定します。

問題が起きたときは、実行ファイルの隣にある `Logs` フォルダーの `prismic_rCURRENT.log` を添付して報告してください。より詳しいログが必要な場合は、環境変数 `RUST_LOG=debug` を付けて実行します。

開発中は、次のコマンドで確認します。

```sh
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

## AI の利用について

このプロジェクトは、AI の支援を大いに受けて開発しています。
コードの大部分は Claude Code で書いており、方向性の決定とレビューは私が行っています。

## ライセンス

このプロジェクトは [BSD-3-Clause](LICENSE) ライセンスのもとで公開されています。
