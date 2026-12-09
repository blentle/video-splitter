# FFmpeg 技术评估

## 能力边界

- **媒体信息**。用 ffprobe JSON 读取时长、视频流和音轨。用 Rust 文件元数据读取原文件字节数。B 版预览顶部显示实际分辨率，例如 1920 × 1080 或 4K · 3840 × 2160。旋转视频按显示方向呈现宽高。[ffprobe 文档](https://ffmpeg.org/ffprobe.html)
- **静音画面和原始音频**。用 FFmpeg 选择指定流。静音 MP4 在容器兼容时直接复制视频流。原始音频以 PCM WAV 输出，保留所选音轨中的完整混音。多个音轨时应展示可选音轨。[FFmpeg 流选择与复制](https://ffmpeg.org/ffmpeg.html#Streamcopy)
- **背景音乐**。源文件有独立且可识别的 BGM 音轨时，可以直接导出。音乐、人声和音效混在同一个音轨时，需要独立的音源分离模型。Demucs 可作为验证候选，其去人声模式输出的是伴奏及其他非人声成分。素材含环境音时，需要用样片评估音乐纯度。[Demucs 官方文档](https://github.com/facebookresearch/demucs#separating-tracks)
- **转写文案**。具备 whisper 滤镜的 FFmpeg 构建可输出文本，需要 whisper.cpp 和模型权重。建议通过实际能力检测复用滤镜。只有在滤镜缺失时，才考虑独立 whisper.cpp 引擎，避免要求用户替换可用 FFmpeg。[FFmpeg whisper 滤镜](https://ffmpeg.org/ffmpeg-filters.html#whisper)

## macOS 依赖和导出

1. 客户端采用 Rust，分别验证 Apple Silicon 和 Intel。文件选择和视频播放由 macOS 负责，FFmpeg 作为导出子进程。
2. 检查用户指定路径、应用进程 PATH 和常见 Homebrew 路径，包括 /opt/homebrew/bin 与 /usr/local/bin。运行 ffmpeg 和 ffprobe 的版本检查，单独检测 whisper 滤镜。仅使用验证成功的可执行文件。
3. 找不到时提供安装说明、选择已有程序位置和重新检测。已有 Homebrew 的用户可运行 `brew install ffmpeg`。也可以打开 FFmpeg 下载页并选择与架构匹配的构建。Apple Silicon 与 Intel 分别验证安装来源和可执行文件。[Homebrew 安装文档](https://docs.brew.sh/Installation) · [FFmpeg 下载](https://ffmpeg.org/download.html)
4. 输出到源视频目录。用独立文件名保留源文件，遇到重名时避免静默覆盖。每项先写临时文件，成功后再发布，界面按输出项显示结果。

## 评审结论

系统 FFmpeg 能稳定承担基础拆流。转写取决于构建和模型。混音的背景音乐需要分离模型。下一阶段应在两种 Mac 上用独立 BGM 轨、带音效的单轨混音、中文对白、无音轨视频和 4K 素材验证。最低 macOS 版本及本地模型选型待实测。
