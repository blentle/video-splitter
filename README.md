# Video Splitter

Video Splitter 是一款用 Rust 开发的 macOS 工具。可以同时添加多个视频，导出静音画面、原始音频、背景音乐和转写文案。每个视频的结果保存在源文件所在目录，重名时自动追加编号。

## 界面

| 主页 · 预览和导出 | 待处理 · 按添加顺序排队 |
| --- | --- |
| ![主页显示视频预览、分辨率、原文件大小、任务进度和导出选项](docs/screenshots/home.png) | ![待处理页显示视频缩略图、文件名和排队状态](docs/screenshots/queue.png) |

| 模型列表 · 选择模型和试听范围 | 系统设置 · 调整并发上限 |
| --- | --- |
| ![背景音乐面板显示五个模型、试听按钮和试听范围](docs/screenshots/models.png) | ![从 macOS 应用菜单打开的系统设置窗口](docs/screenshots/settings.png) |

截图使用合成演示视频。

## 使用

1. 点击「选择视频…」添加一个或多个文件。主页可预览视频，也可用卡片右上角的 **×** 关闭预览。
2. 勾选要导出的内容。静音画面可选 MP4 或 MOV，原始音频和背景音乐可选 WAV 或 FLAC。
3. 点击「开始导出」。超过并发上限的视频按添加顺序进入「待处理」。可通过 macOS 菜单栏的「Video Splitter → 设置…」或快捷键 `⌘,` 调整并发数，默认 5，可设为 1–32。

背景音乐默认使用 BandIt v2，也可选择 Demucs HTDemucs、UVR MDX-Net、UVR BS-RoFormer 或 Spleeter 2stems。每个模型可单独试听，范围为视频开头的 10%、30%、50%、75% 或 90%，默认 30%。试听可取消，完成后可播放分离出的背景音乐。

转写生成带时间轴的 `.original.srt` 和保留标点的单行 `.original.txt`。识别为英语时，还会生成简体中文 `.zh.srt` 和 `.zh.txt`，中文 SRT 沿用原文时间轴。需要时可在导出区手动指定源语言。

## 从源码编译

支持 macOS 12 或更新版本，目标架构为 Apple 芯片（arm64）和 Intel（x86_64）。编译需要 Xcode 命令行工具和通过 rustup 安装的稳定版 Rust。

1. 安装 Xcode 命令行工具。已经安装时可跳过。

   ```sh
   xcode-select --install
   ```

2. 克隆仓库，安装编译目标并打包。

   ```sh
   git clone https://github.com/blentle/video-splitter.git
   cd video-splitter
   rustup update stable
   rustup target add --toolchain stable aarch64-apple-darwin x86_64-apple-darwin
   RUSTUP_TOOLCHAIN=stable ./scripts/package-macos.sh
   ```

   默认产物为 `dist/Video Splitter.app`，包含两种架构并使用本地临时签名。目标路径已存在时，可以指定新路径重新打包，例如 `./scripts/package-macos.sh "dist/Video Splitter Updated.app"`。

3. 可选。检查产物和签名，或直接运行源码。

   ```sh
   xcrun lipo -archs "dist/Video Splitter.app/Contents/MacOS/Video Splitter"
   codesign --verify --strict "dist/Video Splitter.app"
   cargo +stable run --locked
   ```

## 在 Mac 上安装

1. 编译完成后，在 Finder 中打开仓库的 `dist` 目录，把 `Video Splitter.app` 拖入「应用程序」，再从「应用程序」打开。也可以先用 `open "dist/Video Splitter.app"` 直接运行本机构建。
2. 确保本机有 FFmpeg 和 FFprobe。程序会检测已安装的工具，包括 Homebrew 和 OmniGet 的常见路径。使用 Homebrew 时可运行 `brew install ffmpeg`。也可在「设置… → 高级设置」选择包含两者的目录并重新检测。
3. 如需背景音乐分离或转写，安装 [uv](https://docs.astral.sh/uv/getting-started/installation/)，再在源码目录执行以下命令。静音画面和原始音频只需要 FFmpeg。

   ```sh
   ./scripts/setup-models.sh
   ```

   脚本创建独立的 Python 3.11 环境，默认安装在 `~/Library/Application Support/Video Splitter/runtime/`。请在实际运行应用的 Mac 上用本机架构的终端执行。首次安装和首次使用部分模型时需要联网下载。

   只安装所需功能时，可按环境名称运行 `./scripts/setup-models.sh music`，或在同一个命令中提供多个名称。

   | 环境 | 功能 |
   | --- | --- |
   | `music` | BandIt v2、Demucs HTDemucs |
   | `uvr` | UVR MDX-Net、UVR BS-RoFormer |
   | `spleeter` | Spleeter 2stems |
   | `speech` | faster-whisper 转写和 Argos 英译中 |

   如果应用提示「缺少 music 模型运行环境」，安装 `music` 后重新执行试听或导出。

[技术设计](docs/superpowers/plans/2026-12-09-client.md) · [FFmpeg 评估](docs/ffmpeg-evaluation.md)
