use eframe::egui::Rect;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{c_char, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
};

extern "C" {
    fn splitter_player_create(parent: *mut c_void, file: *const c_char) -> *mut c_void;
    fn splitter_player_place(player: *mut c_void, x: f64, y: f64, width: f64, height: f64);
    fn splitter_player_replace(player: *mut c_void, file: *const c_char, seconds: f64, resume: i32);
    fn splitter_player_destroy(player: *mut c_void);
}

pub struct Player(NonNull<c_void>);

impl Player {
    pub fn new(frame: &eframe::Frame, path: &Path) -> Option<Self> {
        let handle = frame.window_handle().ok()?.as_raw();
        let RawWindowHandle::AppKit(handle) = handle else { return None; };
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        // eframe supplies a live NSView on the AppKit main thread.
        let pointer = unsafe { splitter_player_create(handle.ns_view.as_ptr(), path.as_ptr()) };
        NonNull::new(pointer).map(Self)
    }

    pub fn replace(&self, path: &Path, seconds: f64, resume: bool) {
        if let Ok(path) = CString::new(path.as_os_str().as_bytes()) {
            unsafe {
                splitter_player_replace(self.0.as_ptr(), path.as_ptr(), seconds, i32::from(resume))
            };
        }
    }

    pub fn place(&self, rect: Rect) {
        // The retained AVPlayerView lives until this Player is dropped.
        unsafe {
            splitter_player_place(
                self.0.as_ptr(),
                rect.left().into(),
                rect.top().into(),
                rect.width().into(),
                rect.height().into(),
            )
        };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { splitter_player_destroy(self.0.as_ptr()) };
    }
}

extern "C" {
    fn splitter_player_pause(player: *mut c_void);
    fn splitter_audio_create(file: *const c_char) -> *mut c_void;
    fn splitter_audio_destroy(audio: *mut c_void);
    fn splitter_audio_time(audio: *mut c_void) -> f64;
    fn splitter_audio_duration(audio: *mut c_void) -> f64;
    fn splitter_audio_seek(audio: *mut c_void, seconds: f64);
    fn splitter_audio_playing(audio: *mut c_void) -> i32;
    fn splitter_audio_toggle(audio: *mut c_void);
}

impl Player {
    pub fn pause(&self) {
        unsafe { splitter_player_pause(self.0.as_ptr()) };
    }
}

pub struct SamplePlayer(NonNull<c_void>);

impl SamplePlayer {
    pub fn new(path: &Path) -> Option<Self> {
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        NonNull::new(unsafe { splitter_audio_create(path.as_ptr()) }).map(Self)
    }

    pub fn position(&self) -> f64 {
        unsafe { splitter_audio_time(self.0.as_ptr()) }
    }

    pub fn duration(&self) -> f64 {
        unsafe { splitter_audio_duration(self.0.as_ptr()) }
    }

    pub fn playing(&self) -> bool {
        unsafe { splitter_audio_playing(self.0.as_ptr()) != 0 }
    }

    pub fn seek(&self, seconds: f64) {
        unsafe { splitter_audio_seek(self.0.as_ptr(), seconds) };
    }

    pub fn toggle(&self) {
        unsafe { splitter_audio_toggle(self.0.as_ptr()) };
    }
}

impl Drop for SamplePlayer {
    fn drop(&mut self) {
        unsafe { splitter_audio_destroy(self.0.as_ptr()) };
    }
}

extern "C" {
    fn splitter_video_time(player: *mut c_void) -> f64;
    fn splitter_video_seek(player: *mut c_void, seconds: f64);
    fn splitter_video_playing(player: *mut c_void) -> i32;
    fn splitter_video_toggle(player: *mut c_void);
    fn splitter_video_volume(player: *mut c_void, volume: f32);
    fn splitter_video_fullscreen(player: *mut c_void);
}

impl Player {
    pub fn position(&self) -> f64 {
        unsafe { splitter_video_time(self.0.as_ptr()) }.max(0.0)
    }
    pub fn seek(&self, time: f64) {
        unsafe { splitter_video_seek(self.0.as_ptr(), time.max(0.0)) };
    }
    pub fn playing(&self) -> bool {
        unsafe { splitter_video_playing(self.0.as_ptr()) != 0 }
    }
    pub fn toggle(&self) {
        unsafe { splitter_video_toggle(self.0.as_ptr()) };
    }
    pub fn volume(&self, volume: f32) {
        unsafe { splitter_video_volume(self.0.as_ptr(), volume) };
    }
    pub fn fullscreen(&self) {
        unsafe { splitter_video_fullscreen(self.0.as_ptr()) };
    }
}

extern "C" {
    fn splitter_video_visible(player: *mut c_void, visible: i32);
}

impl Player {
    pub fn visible(&self, visible: bool) {
        unsafe { splitter_video_visible(self.0.as_ptr(), i32::from(visible)) };
    }
}

extern "C" {
    fn splitter_video_pip_available(player: *mut c_void) -> i32;
    fn splitter_video_toggle_pip(player: *mut c_void);
}

impl Player {
    pub fn pip_available(&self) -> bool {
        unsafe { splitter_video_pip_available(self.0.as_ptr()) != 0 }
    }

    pub fn toggle_pip(&self) {
        unsafe { splitter_video_toggle_pip(self.0.as_ptr()) };
    }
}
