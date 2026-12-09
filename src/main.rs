mod media;
#[cfg(target_os = "macos")]
mod player;
mod queue;
mod transcript;
mod ui;

use eframe::egui::{self, Color32, RichText};
use queue::Queue;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    limit: usize,
    ffmpeg_dir: String,
    python: String,
    whisper_model: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            limit: 5,
            ffmpeg_dir: String::new(),
            python: String::new(),
            whisper_model: "small".into(),
        }
    }
}

fn preferences_path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/Video Splitter/settings.json"),
    )
}

impl Preferences {
    fn load() -> Self {
        let mut config: Self = preferences_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|contents| serde_json::from_slice(&contents).ok())
            .unwrap_or_default();
        config.limit = config.limit.clamp(1, 32);
        config
    }

    fn save(&self) -> media::Result<()> {
        use std::io::Write;
        let path = preferences_path().ok_or("无法定位用户配置目录")?;
        let directory = path.parent().ok_or("无法定位用户配置目录")?;
        std::fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.persist(path)?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Draft,
    Waiting,
    Running,
    Done,
    Failed,
}

struct Task {
    path: PathBuf,
    tab_closed: bool,
    state: State,
    settings: Option<media::Settings>,
    stage: String,
    progress: f32,
    cancel: Arc<AtomicBool>,
}

impl Task {
    fn tab_visible(&self) -> bool {
        !self.tab_closed && self.state != State::Waiting
    }

    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

enum Event {
    Progress(usize, String, f32),
    Finish(usize, media::Result<()>),
    PreviewProgress(String, Option<f32>),
    PreviewFinish(PathBuf, usize, media::Result<tempfile::TempDir>),
    Poster(PathBuf, u64, media::Result<(media::Info, image::RgbaImage)>),
    Thumbnail(usize, Option<image::RgbaImage>),
    #[cfg(target_os = "macos")]
    PlaybackOpening(Arc<AtomicBool>, Arc<tempfile::TempDir>),
    #[cfg(target_os = "macos")]
    PlaybackProxy(Arc<AtomicBool>, media::Result<Arc<tempfile::TempDir>>),
}

#[cfg(target_os = "macos")]
const OPENING_SECONDS: f64 = 65.0;

struct Audition {
    source: PathBuf,
    model: usize,
    cancel: Arc<AtomicBool>,
    stage: String,
    progress: Option<f32>,
}

struct PreviewSample {
    source: PathBuf,
    model: usize,
    _directory: tempfile::TempDir,
    #[cfg(target_os = "macos")]
    audio: player::SamplePlayer,
}

struct Splitter {
    preferences: Preferences,
    tools: Option<media::Tools>,
    tasks: Vec<Task>,
    queue: Queue,
    thumbnails: std::collections::HashMap<usize, Option<egui::TextureHandle>>,
    thumbnail_loading: bool,
    selected: Option<usize>,
    waiting_tab: bool,
    settings_open: bool,
    outputs: [bool; 4],
    source_language: &'static str,
    export_formats: [&'static str; 3],
    model: usize,
    preview_ratio: u32,
    models_open: bool,
    audition: Option<Audition>,
    samples: Vec<PreviewSample>,
    workers: Vec<thread::JoinHandle<()>>,
    info: Option<media::Info>,
    poster: Option<egui::TextureHandle>,
    poster_generation: u64,
    #[cfg(target_os = "macos")]
    player: Option<player::Player>,
    #[cfg(target_os = "macos")]
    proxy_job: Option<Arc<AtomicBool>>,
    #[cfg(target_os = "macos")]
    proxy: Option<Arc<tempfile::TempDir>>,
    #[cfg(target_os = "macos")]
    proxy_opening: bool,
    #[cfg(target_os = "macos")]
    pending_seek: Option<f64>,
    #[cfg(target_os = "macos")]
    proxy_autoplay: bool,
    position: f64,
    volume: f32,
    video_started: bool,
    notice: String,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    #[cfg(target_os = "macos")]
    menu: Option<(muda::Menu, muda::MenuItem)>,
}

impl Splitter {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        // Keep Latin, digits and Chinese text on the same font metrics.
        if let Some(data) = [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/PingFang.ttc",
        ]
        .into_iter()
        .find_map(|path| std::fs::read(path).ok())
        {
            let name = "system-cjk".to_owned();
            fonts
                .font_data
                .insert(name.clone(), Arc::new(egui::FontData::from_owned(data)));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, name.clone());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push(name);
        }
        cc.egui_ctx.set_fonts(fonts);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.set_style_of(egui::Theme::Dark, ui::style());
        let preferences = Preferences::load();
        let tools = media::Tools::detect(&preferences.ffmpeg_dir);
        let (tx, rx) = mpsc::channel();
        Self {
            preferences,
            tools,
            tasks: Vec::new(),
            queue: Queue::default(),
            thumbnails: Default::default(),
            thumbnail_loading: false,
            selected: None,
            waiting_tab: false,
            settings_open: false,
            outputs: [true; 4],
            source_language: "",
            export_formats: ["mp4", "wav", "wav"],
            model: 0,
            preview_ratio: 30,
            models_open: false,
            audition: None,
            samples: Vec::new(),
            workers: Vec::new(),
            info: None,
            poster: None,
            poster_generation: 0,
            #[cfg(target_os = "macos")]
            player: None,
            #[cfg(target_os = "macos")]
            proxy_job: None,
            #[cfg(target_os = "macos")]
            proxy: None,
            #[cfg(target_os = "macos")]
            proxy_opening: false,
            #[cfg(target_os = "macos")]
            pending_seek: None,
            #[cfg(target_os = "macos")]
            proxy_autoplay: false,
            position: 0.0,
            volume: 0.65,
            video_started: false,
            notice: String::new(),
            tx,
            rx,
            #[cfg(target_os = "macos")]
            menu: None,
        }
    }

    fn settings(&self, model: usize) -> media::Settings {
        media::Settings {
            outputs: self.outputs,
            model,
            source_language: self.source_language,
            video_extension: self.export_formats[0],
            audio_extensions: [self.export_formats[1], self.export_formats[2]],
            python: self.preferences.python.clone(),
            whisper_model: self.preferences.whisper_model.clone(),
        }
    }

    fn pick(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter("视频", &["mp4", "mov", "mkv", "webm", "m4v", "avi", "mts"])
            .pick_files();
        if let Some(files) = files {
            let mut first = None;
            for path in files {
                let path = path.canonicalize().unwrap_or(path);
                if let Some(index) = self.tasks.iter().position(|task| {
                    task.path == path
                        && (task.state == State::Waiting
                            || task.state == State::Running
                            || (task.state == State::Draft && !task.tab_closed))
                }) {
                    let task = &mut self.tasks[index];
                    task.tab_closed = false;
                    if task.tab_visible() {
                        first.get_or_insert(index);
                    }
                    continue;
                }
                first.get_or_insert(self.tasks.len());
                self.tasks.push(Task {
                    path,
                    tab_closed: false,
                    state: State::Draft,
                    settings: None,
                    stage: String::new(),
                    progress: 0.0,
                    cancel: Arc::new(AtomicBool::new(false)),
                });
            }
            if let Some(index) = first {
                self.select(index);
            }
        }
    }

    fn select(&mut self, index: usize) {
        if self.selected != Some(index) {
            self.set_selection(Some(index));
        }
    }

    fn close_video_tab(&mut self, index: usize) {
        self.tasks[index].tab_closed = true;
        let source = &self.tasks[index].path;
        if let Some(audition) = self.audition.as_ref().filter(|a| &a.source == source) {
            audition.cancel.store(true, Ordering::Relaxed);
        }
        self.samples.retain(|sample| &sample.source != source);
        if self.selected == Some(index) {
            let next = (index + 1..self.tasks.len())
                .chain((0..index).rev())
                .find(|&candidate| self.tasks[candidate].tab_visible());
            self.set_selection(next);
        }
    }

    fn set_selection(&mut self, index: Option<usize>) {
        self.selected = index;
        #[cfg(target_os = "macos")]
        {
            self.player = None;
            if let Some(job) = self.proxy_job.take() {
                job.store(true, Ordering::Relaxed);
            }
            self.proxy = None;
            self.proxy_opening = false;
            self.pending_seek = None;
            self.proxy_autoplay = false;
        }
        self.info = None;
        self.poster = None;
        self.position = 0.0;
        self.video_started = false;
        self.request_poster();
    }

    #[cfg(target_os = "macos")]
    fn prepare_playback(&mut self, index: usize) {
        let Some(tools) = self.tools.clone() else {
            self.notice = "此视频需要 FFmpeg 才能在客户端内播放".into();
            return;
        };
        if self.proxy_job.is_some() {
            return;
        }
        let path = self.tasks[index].path.clone();
        let job = Arc::new(AtomicBool::new(false));
        self.proxy_job = Some(job.clone());
        let tx = self.tx.clone();
        let make_opening = self.position < OPENING_SECONDS - 2.0
            && self
                .info
                .as_ref()
                .is_some_and(|info| info.seconds > OPENING_SECONDS + 1.0);
        self.workers.push(thread::spawn(move || {
            let result = (|| {
                let directory = Arc::new(tempfile::tempdir()?);
                if make_opening
                    && media::playback_proxy(
                        &tools,
                        &path,
                        &directory.path().join("opening.mp4"),
                        Some(OPENING_SECONDS),
                        &job,
                    )
                    .is_ok()
                {
                    let _ = tx.send(Event::PlaybackOpening(job.clone(), directory.clone()));
                }
                media::playback_proxy(
                    &tools,
                    &path,
                    &directory.path().join("preview.mp4"),
                    None,
                    &job,
                )?;
                Ok(directory)
            })();
            let _ = tx.send(Event::PlaybackProxy(job, result));
        }));
    }

    fn request_poster(&mut self) {
        let (Some(tools), Some(index)) = (self.tools.clone(), self.selected) else { return; };
        self.poster_generation += 1;
        let request = self.poster_generation;
        let path = self.tasks[index].path.clone();
        let tx = self.tx.clone();
        let position = self.position;
        thread::spawn(move || {
            let result = media::probe(&tools, &path).and_then(|info| {
                let poster =
                    media::poster(&tools, &path, position.min((info.seconds - 0.1).max(0.0)))?;
                Ok((info, poster))
            });
            let _ = tx.send(Event::Poster(path, request, result));
        });
    }

    fn submit(&mut self) {
        let settings = self.settings(self.model);
        for (index, task) in self.tasks.iter_mut().enumerate() {
            if task.state == State::Draft && !task.tab_closed {
                task.state = State::Waiting;
                task.settings = Some(settings.clone());
                self.queue.push(index);
            }
        }
    }

    fn dispatch(&mut self) {
        let Some(tools) = self.tools.clone() else { return; };
        for index in self.queue.start(self.preferences.limit) {
            self.thumbnails.remove(&index);
            let task = &mut self.tasks[index];
            task.state = State::Running;
            task.stage = "读取视频".into();
            let Some(settings) = task.settings.take() else {
                self.queue.finish();
                task.state = State::Failed;
                continue;
            };
            let cancel = task.cancel.clone();
            let path = task.path.clone();
            let tools = tools.clone();
            let tx = self.tx.clone();
            self.workers.push(thread::spawn(move || {
                let result = media::export(&tools, &settings, &path, cancel, |stage, p| {
                    let _ = tx.send(Event::Progress(index, stage.into(), p));
                });
                let _ = tx.send(Event::Finish(index, result));
            }));
        }
    }

    fn start_audition(&mut self, model: usize) {
        if self.audition.is_some() {
            return;
        }
        let (Some(tools), Some(index), Some(info)) = (self.tools.clone(), self.selected, self.info.as_ref()) else { return; };
        if !info.audio || info.seconds <= 0.0 {
            return;
        }
        let source = self.tasks[index].path.clone();
        let duration = info.seconds * f64::from(self.preview_ratio) / 100.0;
        let settings = self.settings(model);
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.audition = Some(Audition {
            source: source.clone(),
            model,
            cancel: cancel.clone(),
            stage: "准备试听".into(),
            progress: None,
        });
        self.workers.push(thread::spawn(move || {
            let result = media::preview(
                &tools,
                &settings,
                &source,
                duration,
                &cancel,
                |stage, progress| {
                    let _ = tx.send(Event::PreviewProgress(stage.into(), progress));
                },
            );
            let _ = tx.send(Event::PreviewFinish(source, model, result));
        }));
    }

    fn events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Progress(index, stage, progress) => {
                    self.tasks[index].stage = stage;
                    self.tasks[index].progress = progress;
                }
                Event::Finish(index, result) => {
                    self.queue.finish();
                    let task = &mut self.tasks[index];
                    match result {
                        Ok(()) => {
                            task.state = State::Done;
                            task.stage = "已完成".into();
                        }
                        Err(error) => {
                            task.state = State::Failed;
                            task.stage = error.to_string();
                        }
                    }
                }
                Event::PreviewProgress(stage, progress) => {
                    if let Some(audition) = &mut self.audition {
                        audition.stage = stage;
                        audition.progress = progress;
                    }
                }
                Event::PreviewFinish(path, model, result) => {
                    self.audition = None;
                    match result {
                        Ok(directory) => {
                            #[cfg(target_os = "macos")]
                            let Some(audio) = player::SamplePlayer::new(&directory.path().join("music.wav")) else {
                                self.notice = "试听音频无法播放".into();
                                continue;
                            };
                            self.samples
                                .retain(|sample| sample.source != path || sample.model != model);
                            self.samples.push(PreviewSample {
                                source: path,
                                model,
                                _directory: directory,
                                #[cfg(target_os = "macos")]
                                audio,
                            });
                        }
                        Err(error) => self.notice = error.to_string(),
                    }
                }
                Event::Poster(path, request, result)
                    if request == self.poster_generation
                        && self.selected.is_some_and(|i| self.tasks[i].path == path) =>
                {
                    match result {
                        Ok((info, image)) => {
                            let size = [image.width() as usize, image.height() as usize];
                            self.poster = Some(ctx.load_texture(
                                "video-preview",
                                egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                                Default::default(),
                            ));
                            self.info = Some(info);
                        }
                        Err(error) => self.notice = error.to_string(),
                    }
                }
                Event::Poster(..) => {}
                #[cfg(target_os = "macos")]
                Event::PlaybackOpening(job, directory) => {
                    if self
                        .proxy_job
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &job))
                    {
                        self.proxy = Some(directory);
                        self.proxy_opening = true;
                        self.proxy_autoplay = !self.waiting_tab;
                    }
                }
                #[cfg(target_os = "macos")]
                Event::PlaybackProxy(job, result) => {
                    if self
                        .proxy_job
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &job))
                    {
                        self.proxy_job = None;
                        match result {
                            Ok(directory) => {
                                self.proxy_opening = false;
                                if let Some(player) = &self.player {
                                    let position = player.position();
                                    self.position = self.pending_seek.take().unwrap_or(position);
                                    let resume =
                                        player.playing() || position >= OPENING_SECONDS - 0.3;
                                    player.replace(
                                        &directory.path().join("preview.mp4"),
                                        self.position,
                                        resume,
                                    );
                                } else {
                                    self.proxy_autoplay = !self.waiting_tab;
                                }
                                self.proxy = Some(directory);
                            }
                            Err(error) => {
                                self.pending_seek = None;
                                self.notice = format!("无法准备视频预览：{error}");
                            }
                        }
                    }
                }
                Event::Thumbnail(index, image) => {
                    self.thumbnail_loading = false;
                    let texture = image.map(|image| {
                        ctx.load_texture(
                            format!("queue-{index}"),
                            egui::ColorImage::from_rgba_unmultiplied(
                                [image.width() as usize, image.height() as usize],
                                image.as_raw(),
                            ),
                            Default::default(),
                        )
                    });
                    self.thumbnails.insert(index, texture);
                }
            }
        }
    }

    fn task_strip(&mut self, ui: &mut egui::Ui) {
        let active = self
            .tasks
            .iter()
            .filter(|t| t.state == State::Running)
            .count();
        let mut selection = None;
        let mut close_tab = None;
        ui::card(false, 10).show(ui, |ui| {
            ui.label(
                RichText::new(format!("正在处理 {active}/{}", self.preferences.limit)).strong(),
            );
            let width = ((ui.available_width() - 4.0 * 8.0) / 5.0).max(136.0);
            egui::ScrollArea::horizontal()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, task) in self
                            .tasks
                            .iter()
                            .enumerate()
                            .filter(|(_, task)| task.tab_visible())
                        {
                            let (rect, response) = ui
                                .allocate_exact_size(egui::vec2(width, 69.0), egui::Sense::click());
                            let selected = self.selected == Some(index);
                            let painter = ui.painter();
                            painter.rect_filled(
                                rect,
                                8,
                                if selected { ui::ACTIVE } else { ui::BAR },
                            );
                            painter.rect_stroke(
                                rect,
                                8,
                                egui::Stroke::new(1.0_f32, ui::BORDER),
                                egui::StrokeKind::Inside,
                            );
                            let film = egui::Rect::from_min_size(
                                rect.min + egui::vec2(12.0, 14.0),
                                egui::vec2(18.0, 14.0),
                            );
                            painter.rect_stroke(
                                film,
                                3,
                                egui::Stroke::new(1.0_f32, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                            for x in [film.left() + 4.0, film.right() - 4.0] {
                                painter.vline(
                                    x,
                                    film.y_range(),
                                    egui::Stroke::new(1.0_f32, Color32::WHITE),
                                );
                            }
                            let status = match task.state {
                                State::Running => task.stage.as_str(),
                                State::Draft => "准备导出",
                                State::Done => "已完成",
                                State::Failed => "处理失败",
                                State::Waiting => "等待中",
                            };
                            let text = painter.with_clip_rect(rect.shrink(4.0));
                            let name = task.name();
                            let close_rect = egui::Rect::from_min_size(
                                rect.right_top() + egui::vec2(-30.0, 5.0),
                                egui::vec2(24.0, 24.0),
                            );
                            let close = ui.interact(
                                close_rect,
                                response.id.with("close-video"),
                                egui::Sense::click(),
                            );
                            close.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    "关闭视频",
                                )
                            });
                            if close.hovered() || close.has_focus() {
                                painter.rect_filled(close_rect, 5, ui::BORDER);
                            }
                            let center = close_rect.center();
                            for (start, end) in
                                [((-3.5, -3.5), (3.5, 3.5)), ((-3.5, 3.5), (3.5, -3.5))]
                            {
                                painter.line_segment(
                                    [
                                        center + egui::vec2(start.0, start.1),
                                        center + egui::vec2(end.0, end.1),
                                    ],
                                    egui::Stroke::new(1.3_f32, ui::MUTED),
                                );
                            }
                            if close.on_hover_text("关闭视频").clicked() {
                                close_tab = Some(index);
                            }
                            let title = ui::single_line(&text, &name, 14.0, width - 73.0);
                            text.galley(
                                rect.left_top() + egui::vec2(39.0, 9.0),
                                title,
                                Color32::WHITE,
                            );
                            text.text(
                                rect.left_top() + egui::vec2(39.0, 28.0),
                                egui::Align2::LEFT_TOP,
                                status,
                                egui::FontId::proportional(12.0),
                                ui::MUTED,
                            );
                            let value = if task.state == State::Done {
                                1.0
                            } else {
                                task.progress
                            };
                            let track = egui::Rect::from_min_size(
                                rect.min + egui::vec2(13.0, 53.0),
                                egui::vec2(width - 56.0, 5.0),
                            );
                            painter.rect_filled(track, 3, Color32::from_rgb(58, 62, 69));
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    track.min,
                                    egui::vec2(track.width() * value.clamp(0.0, 1.0), 5.0),
                                ),
                                3,
                                ui::BLUE,
                            );
                            painter.text(
                                egui::pos2(rect.right() - 10.0, track.center().y),
                                egui::Align2::RIGHT_CENTER,
                                format!("{:.0}%", value * 100.0),
                                egui::FontId::proportional(12.0),
                                Color32::WHITE,
                            );
                            let tooltip = if task.stage.is_empty() {
                                name
                            } else {
                                format!("{name}\n{}", task.stage)
                            };
                            if response.on_hover_text(tooltip).clicked() {
                                selection = Some(index);
                            }
                        }
                        if !self.tasks.iter().any(Task::tab_visible) {
                            ui.add_space(3.0);
                            ui.weak("选择视频后，处理进度会显示在这里");
                        }
                    });
                });
        });
        if let Some(index) = close_tab {
            self.close_video_tab(index);
        } else if let Some(index) = selection {
            self.select(index);
        }
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let Some(index) = self.selected else {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.heading("选择要处理的视频");
                if ui.button("选择视频…").clicked() { self.pick(); }
            });
            return;
        };
        ui.horizontal(|ui| {
            ui::icon(ui, 0);
            let name = self.tasks[index].name();
            if let Some(info) = &self.info {
                let duration = time(info.seconds);
                let quality = if info.width >= 3840 { "4K · " } else { "" };
                let resolution = format!("{quality}{} × {}", info.width, info.height);
                let size = format!("原文件 {:.1} MB", info.bytes as f64 / 1_000_000.0);
                let font = egui::TextStyle::Body.resolve(ui.style());
                let metadata_width: f32 = [&duration, &resolution, &size]
                    .into_iter()
                    .map(|label| {
                        ui.painter()
                            .layout_no_wrap(label.clone(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                    })
                    .sum();
                let gap = ui.spacing().item_spacing.x;
                let natural_width = ui
                    .painter()
                    .layout_no_wrap(name.clone(), font, Color32::WHITE)
                    .size()
                    .x;
                let filename_width =
                    (ui.available_width() - metadata_width - 16.0 - 6.0 - 7.0 * gap)
                        .clamp(1.0, natural_width.max(1.0));
                ui.add_sized([filename_width, 21.0], egui::Label::new(&name).truncate())
                    .on_hover_text(&name);
                ui.separator();
                let (clock, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::hover());
                ui::outline_symbol(ui, clock.center(), ui::Symbol::Clock);
                ui.label(duration);
                ui.separator();
                ui.label(resolution);
                ui.separator();
                ui.label(size);
            } else {
                ui.add(egui::Label::new(&name).truncate())
                    .on_hover_text(&name);
            }
        });
        #[cfg(target_os = "macos")]
        {
            let source = &self.tasks[index].path;
            let native_container = source
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["mp4", "mov", "m4v"]
                        .iter()
                        .any(|kind| extension.eq_ignore_ascii_case(kind))
                });
            let native_codec = self.info.as_ref().is_none_or(|info| {
                matches!(
                    info.video_codec.as_str(),
                    "" | "h264" | "hevc" | "mpeg4" | "prores" | "mjpeg"
                )
            });
            let proxy_file = self.proxy.as_ref().map(|proxy| {
                proxy.path().join(if self.proxy_opening {
                    "opening.mp4"
                } else {
                    "preview.mp4"
                })
            });
            let playback_file = proxy_file.as_deref().or_else(|| {
                (native_container && native_codec && (self.info.is_some() || self.tools.is_none()))
                    .then_some(source.as_path())
            });
            if self.player.is_none() {
                if let Some(file) = playback_file {
                    self.player = player::Player::new(frame, file);
                    if let Some(player) = &self.player {
                        player.seek(self.position);
                        if std::mem::take(&mut self.proxy_autoplay) {
                            for sample in &self.samples {
                                if sample.audio.playing() {
                                    sample.audio.toggle();
                                }
                            }
                            self.video_started = true;
                            player.toggle();
                        }
                    }
                }
            }
            if let Some(player) = &self.player {
                let duration = self
                    .info
                    .as_ref()
                    .map(|info| info.seconds)
                    .unwrap_or_default();
                let controls_height = 44.0;
                let size = egui::vec2(ui.available_width(), ui.available_height().max(160.0));
                let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let controls_top = area.bottom() - controls_height;
                let rect =
                    egui::Rect::from_min_max(area.min, egui::pos2(area.right(), controls_top));
                let controls =
                    egui::Rect::from_min_max(egui::pos2(area.left(), controls_top), area.max);
                ui.painter().rect_filled(rect, 10, Color32::BLACK);
                player.place(rect);
                player.visible(self.video_started);
                if !self.video_started {
                    if let Some(poster) = &self.poster {
                        let size = poster.size_vec2();
                        let scale = (rect.width() / size.x).min(rect.height() / size.y);
                        let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                        egui::Image::new(poster)
                            .corner_radius(9)
                            .paint_at(ui, image_rect);
                    }
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
                    ui::card(false, 7).show(ui, |ui| {
                        let width = ui.available_width();
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            use ui::TransportIcon::*;
                            let play_icon = if player.playing() { Pause } else { Play };
                            if ui::transport_button(ui, play_icon, "播放 / 暂停").clicked() {
                                for sample in &self.samples {
                                    if sample.audio.playing() {
                                        sample.audio.toggle();
                                    }
                                }
                                self.video_started = true;
                                player.toggle();
                            }
                            let mut position =
                                self.pending_seek.unwrap_or_else(|| player.position());
                            let back = ui::transport_button(ui, Back, "后退 10 秒").clicked();
                            let forward = ui::transport_button(ui, Forward, "前进 10 秒").clicked();
                            ui.label(format!("{} / {}", time(position), time(duration)));
                            let dragged = ui::media_slider(
                                ui,
                                &mut position,
                                duration,
                                (width - 362.0).max(40.0),
                            )
                            .changed();
                            if back || forward || dragged {
                                if back {
                                    position = (position - 10.0).max(0.0);
                                } else if forward {
                                    position = (position + 10.0).min(duration);
                                }
                                if self.proxy_opening && position >= OPENING_SECONDS {
                                    if self.proxy_job.is_some() {
                                        self.pending_seek = Some(position);
                                    }
                                } else {
                                    self.pending_seek = None;
                                    self.video_started = true;
                                    player.seek(position);
                                }
                            }
                            if self.pending_seek.is_some()
                                || (self.proxy_job.is_some()
                                    && self.proxy_opening
                                    && player.position() >= OPENING_SECONDS - 0.15)
                            {
                                ui.spinner().on_hover_text("正在准备后续画面");
                            }
                            if ui::transport_button(ui, Volume, "静音 / 取消静音").clicked() {
                                self.volume = if self.volume > 0.0 { 0.0 } else { 1.0 };
                            }
                            let mut volume = f64::from(self.volume);
                            if ui::media_slider(ui, &mut volume, 1.0, 53.0).changed() {
                                self.volume = volume as f32;
                            }
                            player.volume(self.volume);
                            if ui
                                .add_enabled_ui(player.pip_available(), |ui| {
                                    ui::transport_button(ui, PictureInPicture, "画中画")
                                })
                                .inner
                                .clicked()
                            {
                                self.video_started = true;
                                player.toggle_pip();
                            }
                            if ui::transport_button(ui, Fullscreen, "全屏").clicked() {
                                self.video_started = true;
                                player.fullscreen();
                            }
                        });
                    });
                });
                return;
            }
        }
        if let Some(texture) = &self.poster {
            let limit = egui::vec2(
                ui.available_width(),
                (ui.available_height() - 60.0).max(150.0),
            );
            let size = texture.size_vec2();
            let scale = (limit.x / size.x).min(limit.y / size.y);
            ui.add(egui::Image::new(texture).fit_to_exact_size(size * scale));
        }
        ui.horizontal(|ui| {
            #[cfg(target_os = "macos")]
            if self.proxy_job.is_some() {
                ui.spinner();
                ui.label("正在准备视频预览…");
                if ui.button("取消").clicked() {
                    if let Some(job) = self.proxy_job.take() {
                        job.store(true, Ordering::Relaxed);
                    }
                }
            } else if ui
                .add_enabled(self.info.is_some(), egui::Button::new("▶  播放"))
                .clicked()
            {
                self.prepare_playback(index);
            }
            if ui.button("在系统播放器打开").clicked() {
                if let Err(error) = Command::new("open").arg(&self.tasks[index].path).spawn() {
                    self.notice = error.to_string();
                }
            }
            if let Some(info) = &self.info {
                let response = ui.add(
                    egui::Slider::new(&mut self.position, 0.0..=info.seconds).show_value(false),
                );
                if response.drag_stopped() || (response.changed() && !response.dragged()) {
                    self.request_poster();
                }
                ui.label(time(self.position));
            }
        });
    }

    #[cfg(target_os = "macos")]
    fn sample_controls(&self, ui: &mut egui::Ui, index: usize) {
        let audio = &self.samples[index].audio;
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            let playing = audio.playing();
            let icon = if playing { "Ⅱ" } else { "▶" };
            if ui
                .add(
                    egui::Button::new(icon)
                        .corner_radius(12)
                        .min_size(egui::vec2(24.0, 24.0)),
                )
                .on_hover_text(if playing {
                    "暂停试听"
                } else {
                    "播放试听"
                })
                .clicked()
            {
                if let Some(video) = &self.player {
                    video.pause();
                }
                for (other_index, sample) in self.samples.iter().enumerate() {
                    if other_index != index && sample.audio.playing() {
                        sample.audio.toggle();
                    }
                }
                audio.toggle();
            }
            let mut position = audio.position();
            let duration = audio.duration();
            let width = (ui.available_width() - 158.0).clamp(40.0, 180.0);
            if ui::media_slider(ui, &mut position, duration, width).changed() {
                audio.seek(position);
            }
            ui.label(
                RichText::new(format!("{} / {}", time(position), time(duration)))
                    .small()
                    .color(ui::MUTED),
            );
            ui.separator();
            ui.label(RichText::new("试听已就绪").small().color(ui::MUTED));
        });
        if audio.playing() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    fn audition_range(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("preview-range")
            .selected_text(format!("{}%", self.preview_ratio))
            .width(58.0)
            .show_ui(ui, |ui| {
                for ratio in [10, 30, 50, 75, 90] {
                    ui.selectable_value(&mut self.preview_ratio, ratio, format!("{ratio}%"));
                }
            });
    }

    fn model_panel(&mut self, ui: &mut egui::Ui) {
        let can_preview = self.tools.is_some()
            && self.audition.is_none()
            && self
                .info
                .as_ref()
                .is_some_and(|info| info.audio && info.seconds > 0.0);
        ui::card(false, 6).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.spacing_mut().interact_size.y = 20.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new("音频分离模型").small().strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.audition_range(ui);
                    ui.label(RichText::new("试听范围").small());
                });
            });
            for (model, (_, label)) in media::MODELS.iter().enumerate() {
                let running = self
                    .audition
                    .as_ref()
                    .is_some_and(|audition| audition.model == model);
                let ready = self
                    .selected
                    .and_then(|index| {
                        self.samples.iter().position(|sample| {
                            sample.source == self.tasks[index].path && sample.model == model
                        })
                    })
                    .filter(|_| !running);
                let fill = if ready.is_some() {
                    ui::ACTIVE
                } else {
                    ui::CARD
                };
                ui.separator();
                ui::panel(fill, 7, 2).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.model, model, *label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(audition) =
                                self.audition.as_ref().filter(|a| a.model == model)
                            {
                                let canceling = audition.cancel.load(Ordering::Relaxed);
                                if ui
                                    .add_enabled(
                                        !canceling,
                                        egui::Button::new(if canceling {
                                            "取消中…"
                                        } else {
                                            "取消"
                                        }),
                                    )
                                    .clicked()
                                {
                                    audition.cancel.store(true, Ordering::Relaxed);
                                }
                                ui::spinner(ui);
                            } else if ui
                                .add_enabled(
                                    can_preview,
                                    egui::Button::new("试听").min_size(egui::vec2(53.0, 20.0)),
                                )
                                .clicked()
                            {
                                self.start_audition(model);
                            }
                        });
                    });
                    if let Some(audition) = self.audition.as_ref().filter(|a| a.model == model) {
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let label = match audition.progress {
                                Some(progress) => format!("分离进度 {progress:.0}%"),
                                None => audition.stage.clone(),
                            };
                            ui.label(RichText::new(label).small());
                            if let Some(progress) = audition.progress {
                                ui.add(
                                    egui::ProgressBar::new(progress / 100.0)
                                        .desired_height(5.0)
                                        .fill(ui::BLUE),
                                );
                            }
                        })
                        .response
                        .on_hover_text(audition.source.display().to_string());
                    }
                    #[cfg(target_os = "macos")]
                    if let Some(index) = ready {
                        self.sample_controls(ui, index);
                    }
                });
            }
        });
    }

    fn exports(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
        ui.heading("导出内容");
        ui.add_space(3.0);
        let expanded = self.models_open || self.audition.is_some();
        for (index, label) in ["静音画面", "原始音频", "背景音乐", "转写文案"]
            .into_iter()
            .enumerate()
        {
            ui.separator();
            ui::panel(ui::BG, 6, 7).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui::checkbox(ui, &mut self.outputs[index], label);
                    ui::icon(ui, index);
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if index == 2
                            && expanded
                            && ui::chevron_button(ui, true, self.audition.is_none(), "收起模型")
                                .clicked()
                        {
                            self.models_open = false;
                        }
                        if index < 3 {
                            let extensions = if index == 0 {
                                ["mp4", "mov"]
                            } else {
                                ["wav", "flac"]
                            };
                            ui::choice(
                                ui,
                                ("format", index),
                                &mut self.export_formats[index],
                                extensions.map(|format| (format, format.to_ascii_uppercase())),
                                65.0,
                            );
                        } else if expanded {
                            ui.label(RichText::new("SRT / TXT").small().color(ui::MUTED));
                        }
                    });
                });
                if index == 2 && self.outputs[index] {
                    if expanded {
                        self.model_panel(ui);
                    } else {
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("{}   ▼", media::MODELS[self.model].1))
                                .clicked()
                            {
                                self.models_open = true;
                            }
                            if ui
                                .add_enabled(
                                    self.tools.is_some()
                                        && self
                                            .info
                                            .as_ref()
                                            .is_some_and(|info| info.audio && info.seconds > 0.0),
                                    egui::Button::new("▶  试听"),
                                )
                                .clicked()
                            {
                                self.models_open = true;
                                self.start_audition(self.model);
                            }
                            ui.separator();
                            ui.label(RichText::new("试听范围").small());
                            self.audition_range(ui);
                        });
                    }
                }
                if index == 3 && self.outputs[index] && !expanded {
                    ui::panel(ui::BAR, 7, 5).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.spacing_mut().interact_size.y = 19.0;
                        ui.horizontal(|ui| {
                            ui.label("源语言");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui::choice(
                                        ui,
                                        "source-language",
                                        &mut self.source_language,
                                        [("", "自动识别"), ("en", "英语"), ("zh", "中文")],
                                        134.0,
                                    );
                                },
                            );
                        });
                        for (label, kind) in [
                            ("原文 · 带时间轴", "SRT"),
                            ("原文 · 单行", "TXT"),
                            ("简体中文 · 带时间轴（英文源）", "SRT"),
                            ("简体中文 · 单行（英文源）", "TXT"),
                        ] {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui::checkmark(ui, true);
                                ui.label(label);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(RichText::new(kind).small().color(ui::MUTED));
                                    },
                                );
                            });
                        }
                    });
                }
            });
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("settings"),
            egui::ViewportBuilder::default()
                .with_title("Video Splitter 设置")
                .with_fullsize_content_view(true)
                .with_titlebar_shown(false)
                .with_title_shown(false)
                .with_inner_size([440.0, 262.0])
                .with_min_inner_size([400.0, 255.0]),
            |ctx, _| {
                egui::CentralPanel::default()
                    .frame(ui::panel(ui::CARD, 18, 14))
                    .show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add_space(10.0);
                            ui.vertical_centered(|ui| ui.heading("系统设置"));
                            ui.add_space(5.0);
                            ui.separator();
                            ui.add_space(5.0);
                            ui.horizontal(|ui| {
                                ui.label("最大同时处理视频数");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(105.0, 38.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui::panel(ui::BAR, 5, 2)
                                                    .corner_radius(6)
                                                    .stroke(egui::Stroke::new(1.0_f32, ui::BLUE))
                                                    .show(ui, |ui| {
                                                        ui.add_sized(
                                                            [56.0, 28.0],
                                                            egui::DragValue::new(
                                                                &mut self.preferences.limit,
                                                            )
                                                            .range(1..=32),
                                                        );
                                                        ui.spacing_mut().item_spacing.y = 0.0;
                                                        ui.vertical(|ui| {
                                                            if ui::chevron_button(
                                                                ui,
                                                                true,
                                                                self.preferences.limit < 32,
                                                                "增加并发数",
                                                            )
                                                            .clicked()
                                                            {
                                                                self.preferences.limit += 1;
                                                            }
                                                            if ui::chevron_button(
                                                                ui,
                                                                false,
                                                                self.preferences.limit > 1,
                                                                "减少并发数",
                                                            )
                                                            .clicked()
                                                            {
                                                                self.preferences.limit -= 1;
                                                            }
                                                        });
                                                    });
                                            },
                                        );
                                    },
                                );
                            });
                            ui.weak("空出处理名额后，将按添加顺序开始下一项。");
                            ui.add_space(6.0);
                            ui.separator();
                            ui.collapsing("高级设置", |ui| {
                                self.advanced_settings(ui);
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new("完成")
                                                .fill(ui::BLUE)
                                                .min_size(egui::vec2(82.0, 32.0)),
                                        )
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                    });
                if ctx.input(|input| input.viewport().close_requested()) {
                    close = true;
                }
            },
        );
        if close {
            if let Err(error) = self.preferences.save() {
                self.notice = error.to_string();
            }
            self.settings_open = false;
        }
    }

    fn advanced_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("FFmpeg 文件夹");
            ui.text_edit_singleline(&mut self.preferences.ffmpeg_dir);
            if ui.button("选择…").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.preferences.ffmpeg_dir = path.to_string_lossy().into_owned();
                }
            }
            if ui.button("重新检测").clicked() {
                self.tools = media::Tools::detect(&self.preferences.ffmpeg_dir);
                self.notice = if self.tools.is_some() {
                    "已找到 FFmpeg".into()
                } else {
                    "未找到 FFmpeg 与 FFprobe".into()
                };
            }
        });
        ui.horizontal(|ui| {
            ui.label("Python 解释器");
            ui.add(
                egui::TextEdit::singleline(&mut self.preferences.python)
                    .hint_text("自动检测（默认）"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Whisper 模型");
            ui.text_edit_singleline(&mut self.preferences.whisper_model);
        });
    }

    #[cfg(target_os = "macos")]
    fn native_menu(&mut self) {
        use muda::{
            accelerator::{Accelerator, Code, Modifiers},
            Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
        };
        if self.menu.is_none() {
            let item = MenuItem::new(
                "设置…",
                true,
                Some(Accelerator::new(Some(Modifiers::SUPER), Code::Comma)),
            );
            let result = Submenu::with_items(
                "Video Splitter",
                true,
                &[
                    &item,
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::quit(Some("退出 Video Splitter")),
                ],
            )
            .and_then(|submenu| Menu::with_items(&[&submenu]));
            match result {
                Ok(menu) => {
                    menu.init_for_nsapp();
                    self.menu = Some((menu, item));
                }
                Err(error) => self.notice = error.to_string(),
            }
        }
        if let Some((_, item)) = &self.menu {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == *item.id() {
                    self.settings_open = true;
                }
            }
        }
    }
}

fn time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl eframe::App for Splitter {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        self.native_menu();
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.settings_open = true;
        }
        self.workers.retain(|handle| !handle.is_finished());
        self.events(ctx);
        self.dispatch();
        ctx.request_repaint_after(Duration::from_millis(150));

        egui::TopBottomPanel::top("native-title")
            .frame(ui::panel(ui::BAR, 0, 0))
            .exact_height(38.0)
            .show(ctx, |ui| {
                let r = ui.available_rect_before_wrap();
                let drag = ui.interact(r, ui.id().with("drag"), egui::Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                let center = r.center();
                let tile = egui::Rect::from_center_size(
                    center - egui::vec2(70.0, 0.0),
                    egui::vec2(26.0, 26.0),
                );
                ui.painter().rect_filled(tile, 6, ui::BLUE);
                ui.painter().rect_stroke(
                    tile.shrink(4.0),
                    2,
                    egui::Stroke::new(1.0_f32, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
                for inset in [7.5, 18.5] {
                    ui.painter().vline(
                        tile.left() + inset,
                        (tile.top() + 5.0)..=(tile.bottom() - 5.0),
                        egui::Stroke::new(1.0_f32, Color32::WHITE),
                    );
                }
                ui.painter().text(
                    center + egui::vec2(16.0, 0.0),
                    egui::Align2::CENTER_CENTER,
                    "Video Splitter",
                    egui::FontId::proportional(20.0),
                    Color32::WHITE,
                );
            });
        egui::TopBottomPanel::top("toolbar")
            .frame(ui::panel(
                ui::BAR,
                20,
                if self.waiting_tab { 15 } else { 8 },
            ))
            .exact_height(if self.waiting_tab { 87.0 } else { 56.0 })
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let choose = egui::Rect::from_min_size(rect.left_top(), egui::vec2(158.0, 38.0));
                if ui
                    .put(
                        choose,
                        egui::Button::new("      选择视频…").fill(ui::ACTIVE),
                    )
                    .clicked()
                {
                    self.pick();
                }
                ui::outline_symbol(
                    ui,
                    choose.left_center() + egui::vec2(25.0, 0.0),
                    ui::Symbol::Film,
                );
                let queue_toolbar = self.waiting_tab;
                let group = if queue_toolbar {
                    egui::Rect::from_min_size(
                        choose.right_top() + egui::vec2(44.0, 0.0),
                        egui::vec2(280.0, 42.0),
                    )
                } else {
                    egui::Rect::from_center_size(rect.center(), egui::vec2(250.0, 38.0))
                };
                let midway = group.center().x;
                for (waiting, segment, title) in [
                    (
                        false,
                        egui::Rect::from_min_max(group.min, egui::pos2(midway, group.bottom())),
                        "主页".to_owned(),
                    ),
                    (
                        true,
                        egui::Rect::from_min_max(egui::pos2(midway, group.top()), group.max),
                        "待处理".to_owned(),
                    ),
                ] {
                    let active = waiting == self.waiting_tab;
                    let title = if queue_toolbar {
                        format!("    {title}")
                    } else {
                        title
                    };
                    let button = egui::Button::new(title)
                        .fill(if active { ui::ACTIVE } else { ui::CARD })
                        .stroke(egui::Stroke::new(1.0_f32, ui::BORDER));
                    if ui.put(segment, button).clicked() {
                        self.waiting_tab = waiting;
                    }
                    if queue_toolbar {
                        let icon = if waiting {
                            ui::Symbol::Queue
                        } else {
                            ui::Symbol::Home
                        };
                        ui::outline_symbol(ui, segment.left_center() + egui::vec2(30.0, 0.0), icon);
                    }
                    if waiting {
                        let badge = egui::Rect::from_center_size(
                            segment.center() + egui::vec2(45.0, 0.0),
                            egui::vec2(20.0, 20.0),
                        );
                        ui.painter().rect_filled(badge, 10, ui::BORDER);
                        ui.painter().text(
                            badge.center(),
                            egui::Align2::CENTER_CENTER,
                            self.queue.waiting().count(),
                            egui::FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                    }
                }
            });

        if !self.waiting_tab {
            egui::TopBottomPanel::bottom("export-footer")
                .frame(ui::panel(ui::BAR, 20, 21))
                .show(ctx, |ui| {
                    if !self.notice.is_empty() {
                        ui.label(&self.notice);
                    }
                    if self.tools.is_none() {
                        ui.horizontal(|ui| {
                            ui.label("未找到 FFmpeg 与 FFprobe");
                            ui.hyperlink_to("下载安装", "https://ffmpeg.org/download.html");
                            if ui.button("重新检测").clicked() {
                                self.tools = media::Tools::detect(&self.preferences.ffmpeg_dir);
                                self.request_poster();
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("保存到：");
                        let folders: std::collections::BTreeSet<_> = self
                            .tasks
                            .iter()
                            .filter(|task| {
                                !task.tab_closed
                                    || matches!(task.state, State::Running | State::Waiting)
                            })
                            .filter_map(|task| task.path.parent())
                            .collect();
                        let menu = ui
                            .add_enabled_ui(!folders.is_empty(), |ui| {
                                let button = egui::Button::new("各源视频所在文件夹")
                                    .min_size(egui::vec2(347.0, 37.0))
                                    .fill(ui::CARD)
                                    .stroke(egui::Stroke::new(1.0_f32, ui::BORDER))
                                    .corner_radius(7);
                                egui::menu::menu_custom_button(ui, button, |ui| {
                                    for folder in folders {
                                        if ui.button(folder.display().to_string()).clicked() {
                                            if let Err(error) =
                                                Command::new("open").arg(folder).spawn()
                                            {
                                                self.notice = error.to_string();
                                            }
                                            ui.close_menu();
                                        }
                                    }
                                })
                                .response
                            })
                            .inner;
                        ui::outline_symbol(
                            ui,
                            menu.rect.left_center() + egui::vec2(20.0, 0.0),
                            ui::Symbol::Folder,
                        );
                        ui::outline_symbol(
                            ui,
                            menu.rect.right_center() - egui::vec2(19.0, 0.0),
                            ui::Symbol::ChevronDown,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ready = self.tools.is_some()
                                && self
                                    .tasks
                                    .iter()
                                    .any(|task| task.state == State::Draft && !task.tab_closed)
                                && self.outputs.iter().any(|value| *value);
                            let button = egui::Button::new(
                                RichText::new("     开始导出")
                                    .size(18.0)
                                    .color(Color32::WHITE),
                            )
                            .fill(ui::BLUE)
                            .corner_radius(11)
                            .min_size(egui::vec2(198.0, 47.0));
                            let response = ui.add_enabled(ready, button);
                            let painter = ui.painter_at(response.rect);
                            ui::paint_symbol(
                                &painter,
                                response.rect.left_center() + egui::vec2(46.0, 0.0),
                                ui::Symbol::Export,
                            );
                            if response.clicked() {
                                self.submit();
                            }
                        });
                    });
                });
        }

        if self.waiting_tab {
            #[cfg(target_os = "macos")]
            {
                self.player = None;
            }
            if !self.thumbnail_loading {
                let next = self
                    .queue
                    .waiting()
                    .find(|index| !self.thumbnails.contains_key(index))
                    .copied();
                if let (Some(index), Some(tools)) = (next, self.tools.clone()) {
                    self.thumbnail_loading = true;
                    let path = self.tasks[index].path.clone();
                    let sender = self.tx.clone();
                    thread::spawn(move || {
                        let image = media::poster(&tools, &path, 0.0)
                            .ok()
                            .map(|poster| image::imageops::thumbnail(&poster, 256, 144));
                        let _ = sender.send(Event::Thumbnail(index, image));
                    });
                }
            }
            egui::CentralPanel::default()
                .frame(ui::panel(ui::BG, 20, 24))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("待处理").size(26.0).strong());
                            ui.label(RichText::new("按添加顺序处理").size(15.0).color(ui::MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let running = self
                                .tasks
                                .iter()
                                .filter(|t| t.state == State::Running)
                                .count();
                            ui.label(format!("正在处理 {running} / {}", self.preferences.limit));
                        });
                    });
                    ui.add_space(12.0);
                    let row =
                        |ui: &mut egui::Ui,
                         order: &str,
                         name: &str,
                         state: &str,
                         header: bool,
                         thumbnail: Option<&egui::TextureHandle>| {
                            let width = ui.available_width();
                            let height = if header { 43.0 } else { 82.0 };
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(width, height),
                                egui::Sense::hover(),
                            );
                            let y = rect.center().y;
                            let font = egui::FontId::proportional(if header { 16.0 } else { 18.0 });
                            let text = Color32::from_rgb(240, 244, 249);
                            let painter = ui.painter().clone();
                            if header {
                                painter.rect_filled(rect, 5, ui::CARD);
                            }
                            painter.text(
                                egui::pos2(rect.left() + 53.0, y),
                                egui::Align2::CENTER_CENTER,
                                order,
                                font.clone(),
                                text,
                            );
                            let column = rect.left() + 136.0;
                            if !header {
                                let thumb_rect = egui::Rect::from_min_size(
                                    egui::pos2(column, y - 34.0),
                                    egui::vec2(136.0, 68.0),
                                );
                                if let Some(thumbnail) = thumbnail {
                                    let source = thumbnail.size_vec2();
                                    let scale = (thumb_rect.width() / source.x)
                                        .max(thumb_rect.height() / source.y);
                                    let visible = thumb_rect.size() / (source * scale);
                                    let uv =
                                        egui::Rect::from_center_size(egui::pos2(0.5, 0.5), visible);
                                    egui::Image::new(thumbnail)
                                        .uv(uv)
                                        .corner_radius(7)
                                        .paint_at(ui, thumb_rect);
                                } else {
                                    painter.rect_filled(thumb_rect, 7, ui::BG);
                                }
                            }
                            painter.text(
                                egui::pos2(column + if header { 0.0 } else { 158.0 }, y),
                                egui::Align2::LEFT_CENTER,
                                name,
                                font.clone(),
                                text,
                            );
                            let status = egui::pos2(rect.left() + width * 0.78, y);
                            if !header {
                                let badge = egui::Rect::from_center_size(
                                    status + egui::vec2(38.0, 0.0),
                                    egui::vec2(76.0, 29.0),
                                );
                                painter.rect_filled(badge, 7, ui::CARD);
                                painter.rect_stroke(
                                    badge,
                                    7,
                                    egui::Stroke::new(1.0_f32, ui::BORDER),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            painter.text(
                                status + egui::vec2(if header { 0.0 } else { 12.0 }, 0.0),
                                egui::Align2::LEFT_CENTER,
                                state,
                                font,
                                text,
                            );
                        };
                    let table_height = ui.available_height();
                    ui::card(false, 0).fill(ui::BG).show(ui, |ui| {
                        ui.set_min_height((table_height - 2.0).max(70.0));
                        ui.set_width(ui.available_width());
                        row(ui, "顺序", "视频", "状态", true, None);
                        ui.separator();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for (order, index) in self.queue.waiting().enumerate() {
                                row(
                                    ui,
                                    &(order + 1).to_string(),
                                    &self.tasks[*index].name(),
                                    "等待中",
                                    false,
                                    self.thumbnails.get(index).and_then(Option::as_ref),
                                );
                                ui.separator();
                            }
                            if self.queue.waiting().next().is_none() {
                                ui.weak("队列为空");
                            }
                        });
                    });
                });
        } else {
            egui::TopBottomPanel::top("active-tasks")
                .frame(ui::panel(ui::BG, 16, 9))
                .show(ctx, |ui| self.task_strip(ui));
            let width = (ctx.screen_rect().width() * 0.399).max(350.0);
            egui::SidePanel::right("outputs")
                .exact_width(width)
                .frame(ui::panel(ui::BG, 16, 11))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.exports(ui));
                });
            egui::CentralPanel::default()
                .frame(ui::panel(ui::BG, 18, 12))
                .show(ctx, |ui| self.preview_panel(ui, frame));
        }
        self.settings_window(ctx);
    }
}

impl Drop for Splitter {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(audition) = &self.audition {
            audition.cancel.store(true, Ordering::Relaxed);
        }
        #[cfg(target_os = "macos")]
        if let Some(job) = &self.proxy_job {
            job.store(true, Ordering::Relaxed);
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Video Splitter",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_fullsize_content_view(true)
                .with_title_shown(false)
                .with_titlebar_shown(false)
                .with_inner_size([1320.0, 825.0])
                .with_min_inner_size([960.0, 620.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Splitter::new(cc)))),
    )
}
