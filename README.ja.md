# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

BMS プレイヤーです。

## 実装済みの機能

- 対応環境: Linux、Windows
- 譜面形式: `.bms`、`.bme`、`.bml`(7K SP)
- 文字コードの自動判別: Shift_JIS、EUC-KR(CP949)、UTF-8
- `#RANDOM`/`#IF`、ロングノート(`#LNTYPE 1`、`#LNOBJ`)、地雷ノート
- BGA の画像・動画
- beatmania IIDX に準拠した判定、ゲージ(NORMAL)、スコア
- ハイスピード、SUD+、LIFT、判定・表示オフセット、オートプレイ
- LR2 スキン(選曲、決定、プレイ、リザルト)
- 選曲: フォルダ構造、オプションパネル、曲のプレビュー
- プレイ記録の保存
- 低遅延のオーディオ出力(Linux は PipeWire、Windows は WASAPI)
- 設定用ランチャー: キー配置、スキン選択、ランチャーの表示言語(韓国語・英語・日本語・簡体字中国語)

> [!NOTE]
> Windows 版は Linux でのクロスビルドのみ確認済みです。実機の Windows での音声・入力・遅延はまだテストしていません。

## インストール

[Releases](https://github.com/jhyeok1023/prismic/releases) から Linux(`.tar.gz`)または Windows(`.zip`)のアーカイブをダウンロードして展開します。
Linux 版のアーカイブを使うには、SDL3、PipeWire、FFmpeg のランタイムライブラリがシステムにインストールされている必要があります。

## 使い方

1. スキンを実行ファイルの隣にある `Skins` フォルダーに置きます。
2. `prismic-launcher` を実行し、曲フォルダー、キー配置、スキンを設定します。
3. `prismic` を実行すると選曲画面から起動します。

設定(`config.toml`)とプレイ記録(`records.db`)は実行ファイルと同じ場所に保存されます。

### 不具合の報告

実行ファイルの隣にある `Logs/prismic_rCURRENT.log` を添付してください。より詳しいログが必要な場合は、環境変数 `RUST_LOG=debug` を付けて実行します。

## ソースからのビルド

[Rust](https://rustup.rs/) の最新 stable ツールチェーン(edition 2024)と、以下の依存ライブラリが必要です。

### Linux

SDL3、PipeWire の開発用ヘッダー、FFmpeg の開発用ファイル、libclang(バインディング生成用)をインストールします。

| ディストリビューション | コマンド |
|---|---|
| Fedora | `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel`(`ffmpeg-devel` は RPM Fusion のパッケージです) |
| Debian/Ubuntu | `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev` |
| Arch | `sudo pacman -S sdl3 pipewire clang ffmpeg` |

```sh
cargo run --release                       # ゲーム
cargo run --release -p prismic-launcher   # 設定用ランチャー
```

### Windows

1. FFmpeg の **LGPL 共有ビルド**(`include/`、`lib/`、`bin/` を含むもの)を入手し、環境変数 `FFMPEG_DIR` にそのルートを指定します。
2. LLVM(libclang)をインストールします。
3. ビルド後、FFmpeg の `bin/` にある `avcodec`、`avformat`、`avutil`、`swscale`、`swresample` の DLL を `prismic.exe` と同じフォルダーにコピーします。

Linux からクロスビルドする場合は、`scripts/build-windows.sh` と [ADR 0022](docs/adr/0022-windows-wasapi-and-raw-input.md) を参照してください。

### 開発時の確認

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
