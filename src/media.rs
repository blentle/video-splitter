use crate::transcript::{render, Segment};
use serde_json::Value;
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const MODELS: [(&str, &str); 5] = [
    ("bandit", "BandIt v2"),
    ("demucs", "Demucs HTDemucs"),
    ("mdx", "UVR MDX-Net"),
    ("roformer", "UVR BS-RoFormer"),
    ("spleeter", "Spleeter 2stems"),
];

#[derive(Clone)]
pub struct Settings {
    pub outputs: [bool; 4],
    pub model: usize,
    pub python: String,
    pub whisper_model: String,
    pub source_language: &'static str,
    pub video_extension: &'static str,
    pub audio_extensions: [&'static str; 2],
}

#[derive(Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    pub fn detect(custom: &str) -> Option<Self> {
        let mut directories = Vec::new();
        if !custom.trim().is_empty() {
            directories.push(PathBuf::from(custom.trim()));
        }
        directories.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        directories
            .extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
        if let Some(home) = std::env::var_os("HOME") {
            directories.push(
                PathBuf::from(home).join("Library/Application Support/wtf.tonho.omniget/bin"),
            );
        }
        directories.into_iter().find_map(|dir| {
            let ffmpeg = dir.join("ffmpeg");
            let ffprobe = dir.join("ffprobe");
            let works = |path: &Path| {
                Command::new(path)
                    .arg("-version")
                    .output()
                    .is_ok_and(|out| out.status.success())
            };
            (works(&ffmpeg) && works(&ffprobe)).then_some(Self { ffmpeg, ffprobe })
        })
    }
}

pub struct Info {
    pub seconds: f64,
    pub width: u64,
    pub height: u64,
    pub bytes: u64,
    pub audio: bool,
    pub video_codec: String,
}

pub fn probe(tools: &Tools, input: &Path) -> Result<Info> {
    let output = Command::new(&tools.ffprobe)
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(input)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let root: Value = serde_json::from_slice(&output.stdout)?;
    let streams = root["streams"].as_array().ok_or("无法读取媒体流")?;
    let stream = streams
        .iter()
        .find(|stream| {
            stream["codec_type"] == "video" && stream["disposition"]["attached_pic"] != 1
        })
        .ok_or("没有视频流")?;
    let rotation = stream["side_data_list"]
        .as_array()
        .iter()
        .flat_map(|list| list.iter())
        .find_map(|value| value["rotation"].as_i64())
        .unwrap_or_default();
    let (mut width, mut height) = (
        stream["width"].as_u64().unwrap_or_default(),
        stream["height"].as_u64().unwrap_or_default(),
    );
    if rotation.rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Info {
        width,
        height,
        seconds: root["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or_default(),
        bytes: fs::metadata(input)?.len(),
        audio: streams.iter().any(|stream| stream["codec_type"] == "audio"),
        video_codec: stream["codec_name"].as_str().unwrap_or_default().to_owned(),
    })
}

pub fn poster(tools: &Tools, input: &Path, time: f64) -> Result<image::RgbaImage> {
    let output = ffmpeg(tools)
        .args(["-ss", &format!("{time:.3}")])
        .arg("-i")
        .arg(input)
        .args([
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=900:-2",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .output()?;
    Ok(image::load_from_memory_with_format(&output.stdout, image::ImageFormat::Png)?.to_rgba8())
}

fn ffmpeg(tools: &Tools) -> Command {
    let mut command = Command::new(&tools.ffmpeg);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    command
}

pub fn run(
    command: &mut Command,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32),
) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let log = tempfile::tempfile()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(log.try_clone()?)
        .spawn()?;
    let stdout = child.stdout.take().ok_or("无法读取任务输出")?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let status = loop {
        for line in receiver.try_iter() {
            if let Some(percent) = line
                .strip_prefix("progress=")
                .and_then(|s| s.parse::<f32>().ok())
            {
                progress(percent.clamp(0.0, 100.0));
            }
        }
        if cancel.load(Ordering::Relaxed) {
            #[cfg(unix)]
            unsafe {
                extern "C" {
                    fn kill(pid: i32, signal: i32) -> i32;
                }
                // The media worker was launched into its own group above.
                kill(-(child.id() as i32), 9);
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("已取消".into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(45));
    };
    let _ = reader.join();
    if status.success() {
        return Ok(());
    }
    use std::io::{Read, Seek};
    let mut log = log;
    log.rewind()?;
    let mut message = String::new();
    log.take(16_384).read_to_string(&mut message)?;
    Err(if message.trim().is_empty() {
        format!("进程退出 {status}")
    } else {
        message.trim().to_owned()
    }
    .into())
}

fn publish(input: &Path, temporary: &Path, label: &str, ext: &str) -> Result<PathBuf> {
    let directory = input.parent().ok_or("源文件没有文件夹")?;
    let stem = input.file_stem().ok_or("源文件没有文件名")?;
    for index in 0.. {
        let mut name = OsString::from(stem);
        name.push(format!(
            ".{label}{}.{ext}",
            if index == 0 {
                String::new()
            } else {
                format!("-{index}")
            }
        ));
        let target = directory.join(name);
        match fs::hard_link(temporary, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!()
}

fn audio(
    tools: &Tools,
    input: &Path,
    output: &Path,
    duration: Option<f64>,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut command = ffmpeg(tools);
    command
        .arg("-i")
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-c:a", "pcm_s16le"]);
    if let Some(duration) = duration {
        command.args(["-t", &format!("{duration:.3}")]);
    }
    run(command.arg(output), cancel, |_| {})
}

fn invoke(
    tools: &Tools,
    settings: &Settings,
    work: &Path,
    args: &[&std::ffi::OsStr],
    cancel: &AtomicBool,
    progress: impl FnMut(f32),
) -> Result<()> {
    let worker = work.join("worker.py");
    fs::write(&worker, include_str!("worker.py"))?;
    let runtime = match args {
        [action, ..] if *action == "transcribe" => "speech",
        [_, model, ..] if *model == "spleeter" => "spleeter",
        [_, model, ..] if *model == "mdx" || *model == "roformer" => "uvr",
        _ => "music",
    };
    let mut python = PathBuf::from(settings.python.trim());
    if python.as_os_str().is_empty() {
        let home = std::env::var_os("HOME").ok_or("没有用户目录，无法找到模型运行环境")?;
        let root = std::env::var_os("VIDEO_SPLITTER_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(home).join("Library/Application Support/Video Splitter/runtime")
            });
        python = root.join(runtime).join("bin/python");
        if !python.is_file() {
            return Err(format!(
                "缺少 {runtime} 模型运行环境，请先运行 scripts/setup-models.sh {runtime}"
            )
            .into());
        }
    }
    let mut paths = vec![tools
        .ffmpeg
        .parent()
        .unwrap_or(Path::new("/usr/bin"))
        .to_owned()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    run(
        Command::new(python)
            .env("PATH", std::env::join_paths(paths)?)
            .env("PYTORCH_ENABLE_MPS_FALLBACK", "1")
            .arg(worker)
            .args(args),
        cancel,
        progress,
    )
}

#[cfg(target_os = "macos")]
pub fn playback_proxy(
    tools: &Tools,
    source: &Path,
    output: &Path,
    max_duration: Option<f64>,
    cancel: &AtomicBool,
) -> Result<()> {
    let encode = |codec: &[&str]| {
        let mut command = ffmpeg(tools);
        command.arg("-i").arg(source);
        if let Some(seconds) = max_duration {
            command.args(["-t", &seconds.to_string()]);
        }
        run(
            command
                .args(["-map", "0:V:0", "-map", "0:a:0?", "-sn", "-dn",
                    "-vf", "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
                    "-pix_fmt", "yuv420p"])
                .args(codec)
                .args(["-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"])
                .arg(output),
            cancel,
            |_| {},
        )
    };
    encode(&[
        "-c:v",
        "h264_videotoolbox",
        "-b:v",
        "2500k",
        "-realtime",
        "1",
    ])
    .or_else(|_| encode(&["-c:v", "libx264", "-preset", "ultrafast", "-crf", "24"]))
}

pub fn preview(
    tools: &Tools,
    settings: &Settings,
    input: &Path,
    duration: f64,
    cancel: &AtomicBool,
    mut message: impl FnMut(&str, Option<f32>),
) -> Result<tempfile::TempDir> {
    let work = tempfile::tempdir()?;
    let mix = work.path().join("input.wav");
    let music = work.path().join("music.wav");
    message("提取试听片段", None);
    audio(tools, input, &mix, Some(duration), cancel)?;
    message("分离背景音乐", None);
    separate(tools, settings, work.path(), &mix, &music, cancel, |p| {
        message("分离背景音乐", Some(p))
    })?;
    Ok(work)
}

fn separate(
    tools: &Tools,
    settings: &Settings,
    work: &Path,
    mix: &Path,
    music: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f32),
) -> Result<()> {
    invoke(
        tools,
        settings,
        work,
        &[
            "music".as_ref(),
            MODELS[settings.model].0.as_ref(),
            mix.as_os_str(),
            music.as_os_str(),
        ],
        cancel,
        progress,
    )?;
    if fs::metadata(music)?.len() <= 44 {
        return Err("模型没有输出音频".into());
    }
    Ok(())
}

fn publish_audio(
    tools: &Tools,
    input: &Path,
    wav: &Path,
    label: &str,
    extension: &str,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    if extension == "wav" {
        return publish(input, wav, label, extension);
    }
    let converted = wav.with_extension(extension);
    run(
        ffmpeg(tools)
            .arg("-i")
            .arg(wav)
            .args(["-c:a", "flac"])
            .arg(&converted),
        cancel,
        |_| {},
    )?;
    publish(input, &converted, label, extension)
}

pub fn export(
    tools: &Tools,
    settings: &Settings,
    input: &Path,
    cancel: Arc<AtomicBool>,
    mut message: impl FnMut(&str, f32),
) -> Result<()> {
    let info = probe(tools, input)?;
    let directory = input.parent().ok_or("无法定位源视频目录")?;
    let work = tempfile::Builder::new()
        .prefix(".video-splitter-")
        .tempdir_in(directory)?;
    let mut failures = Vec::new();
    let total = settings.outputs.iter().filter(|enabled| **enabled).count() as f32;
    let mut done = 0.0;
    if settings.outputs[0] {
        message("导出静音画面", done / total);
        let output = work
            .path()
            .join(format!("silent.{}", settings.video_extension));
        let convert = |codec: &str| {
            run(
                ffmpeg(tools)
                    .arg("-i")
                    .arg(input)
                    .args([
                        "-map",
                        "0:V:0",
                        "-an",
                        "-c:v",
                        codec,
                        "-movflags",
                        "+faststart",
                    ])
                    .arg(&output),
                &cancel,
                |_| {},
            )
        };
        let result = convert("copy")
            .or_else(|_| convert("libx264"))
            .and_then(|_| publish(input, &output, "silent", settings.video_extension));
        if let Err(error) = result {
            failures.push(format!("静音画面：{error}"));
        }
        done += 1.0;
    }
    if settings.outputs[1..].iter().any(|enabled| *enabled) {
        if !info.audio {
            failures.push("视频没有音轨，音频和文案未导出".into());
            return Err(failures.join("\n").into());
        }
        message("提取原始音频", done / total);
        let mix = work.path().join("original.wav");
        audio(tools, input, &mix, None, &cancel)?;
        if settings.outputs[1] {
            publish_audio(
                tools,
                input,
                &mix,
                "audio",
                settings.audio_extensions[0],
                &cancel,
            )?;
            done += 1.0;
        }
        if settings.outputs[2] {
            message("分离背景音乐", done / total);
            let music = work.path().join("music.wav");
            let result = separate(tools, settings, work.path(), &mix, &music, &cancel, |p| {
                message("分离背景音乐", (done + p / 100.0) / total)
            })
            .and_then(|_| {
                publish_audio(
                    tools,
                    input,
                    &music,
                    "music",
                    settings.audio_extensions[1],
                    &cancel,
                )
            });
            if let Err(error) = result {
                failures.push(format!("背景音乐：{error}"));
            }
            done += 1.0;
        }
        if settings.outputs[3] {
            message("转写文案", done / total);
            let speech = work.path().join("speech.json");
            invoke(
                tools,
                settings,
                work.path(),
                &[
                    "transcribe".as_ref(),
                    mix.as_os_str(),
                    speech.as_os_str(),
                    settings.whisper_model.as_ref(),
                    settings.source_language.as_ref(),
                ],
                &cancel,
                |p| message("转写文案", (done + p / 100.0) / total),
            )?;
            let data: Value = serde_json::from_slice(&fs::read(speech)?)?;
            let groups = data.as_object().ok_or("转写结果格式错误")?;
            for (language, list) in groups {
                if !["original", "zh"].contains(&language.as_str()) {
                    continue;
                }
                let segments = list
                    .as_array()
                    .ok_or("转写片段格式错误")?
                    .iter()
                    .map(|segment| Segment {
                        start: segment["start"].as_u64().unwrap_or_default(),
                        end: segment["end"].as_u64().unwrap_or_default(),
                        text: segment["text"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect::<Vec<_>>();
                let (srt, txt) = render(&segments);
                for (extension, contents) in [("srt", srt), ("txt", txt)] {
                    let file = work.path().join(format!("{language}.{extension}"));
                    fs::write(&file, contents)?;
                    publish(input, &file, language, extension)?;
                }
            }
            if let Some(error) = data["translation_error"].as_str() {
                failures.push(error.to_owned());
            }
        }
    }
    if failures.is_empty() {
        message("已完成", 1.0);
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn exports_media_and_four_subtitle_files_without_overwriting() -> Result<()> {
        let Some(tools) = Tools::detect("") else {
            eprintln!("FFmpeg and FFprobe unavailable; media integration test skipped");
            return Ok(());
        };
        let directory = tempfile::tempdir()?;
        let input = directory.path().join("视频 sample.mp4");
        let status = ffmpeg(&tools)
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=96x64:rate=12",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=200",
                "-t",
                "1",
                "-c:v",
                "mpeg4",
                "-c:a",
                "aac",
            ])
            .arg(&input)
            .status()?;
        assert!(status.success());
        let original = directory.path().join("视频 sample.silent.mp4");
        fs::write(&original, b"existing")?;
        let python = directory.path().join("test-transcriber");
        fs::write(
            &python,
            r#"#!/bin/sh
test "$2" = transcribe || exit 1
printf '%s' '{"original":[{"start":125,"end":900,"text":"Hello, world!"}],"zh":[{"start":125,"end":900,"text":"你好，世界！"}]}' > "$4"
"#,
        )?;
        fs::set_permissions(&python, fs::Permissions::from_mode(0o755))?;
        let settings = Settings {
            outputs: [true, true, false, true],
            model: 0,
            python: python.to_string_lossy().into_owned(),
            source_language: "",
            video_extension: "mp4",
            audio_extensions: ["wav"; 2],
            whisper_model: "small".into(),
        };
        export(
            &tools,
            &settings,
            &input,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )?;
        assert_eq!(fs::read(original)?, b"existing");
        assert!(!probe(&tools, &directory.path().join("视频 sample.silent-1.mp4"))?.audio);
        assert!(directory.path().join("视频 sample.audio.wav").is_file());
        assert_eq!(
            fs::read_to_string(directory.path().join("视频 sample.original.txt"))?,
            "Hello, world!"
        );
        assert_eq!(
            fs::read_to_string(directory.path().join("视频 sample.zh.txt"))?,
            "你好，世界！"
        );
        for language in ["original", "zh"] {
            assert!(fs::read_to_string(
                directory.path().join(format!("视频 sample.{language}.srt"))
            )?
            .contains("00:00:00,125 --> 00:00:00,900"));
        }
        let alternate = Settings {
            outputs: [true, true, false, false],
            video_extension: "mov",
            audio_extensions: ["flac", "wav"],
            ..settings
        };
        export(
            &tools,
            &alternate,
            &input,
            Arc::new(AtomicBool::new(false)),
            |_, _| {},
        )?;
        assert!(!probe(&tools, &directory.path().join("视频 sample.silent.mov"))?.audio);
        let flac = directory.path().join("视频 sample.audio.flac");
        assert_eq!(&fs::read(flac)?[..4], b"fLaC");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vp9_mp4_produces_a_playable_h264_preview() -> Result<()> {
        let Some(tools) = Tools::detect("") else {
            eprintln!("FFmpeg and FFprobe unavailable; playback integration test skipped");
            return Ok(());
        };
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("vp9 with audio.mp4");
        let cancel = AtomicBool::new(false);
        run(
            ffmpeg(&tools)
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=96x64:rate=12",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=300",
                    "-t",
                    "1",
                    "-c:v",
                    "libvpx-vp9",
                    "-c:a",
                    "aac",
                ])
                .arg(&source),
            &cancel,
            |_| {},
        )?;
        assert_eq!(probe(&tools, &source)?.video_codec, "vp9");
        let original_size = fs::metadata(&source)?.len();
        let preview_path = directory.path().join("preview.mp4");
        playback_proxy(&tools, &source, &preview_path, Some(0.5), &cancel)?;
        let opening = probe(&tools, &preview_path)?;
        assert_eq!(opening.video_codec, "h264");
        assert!((opening.seconds - 0.5).abs() < 0.09);
        playback_proxy(&tools, &source, &preview_path, None, &cancel)?;
        let converted = probe(&tools, &preview_path)?;
        assert_eq!(converted.video_codec, "h264");
        assert!(converted.audio);
        assert!((converted.seconds - 1.0).abs() < 0.05);
        assert_eq!(fs::metadata(&source)?.len(), original_size);
        Ok(())
    }

    #[test]
    fn an_inflight_media_process_can_be_cancelled() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let trigger = cancelled.clone();
        let thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            trigger.store(true, Ordering::Relaxed);
        });
        let error = run(
            Command::new("/bin/sh").args(["-c", "sleep 30"]),
            &cancelled,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "已取消");
        thread.join().unwrap();
    }
}
