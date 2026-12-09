#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <AVKit/AVKit.h>

@interface SplitterVideoView : NSView
@property (nonatomic, strong) AVPlayer *player;
@property (nonatomic, strong) AVPictureInPictureController *pictureInPicture;
@end

@implementation SplitterVideoView
- (CALayer *)makeBackingLayer {
    AVPlayerLayer *layer = [AVPlayerLayer playerLayerWithPlayer:self.player];
    layer.videoGravity = AVLayerVideoGravityResizeAspect;
    layer.backgroundColor = NSColor.blackColor.CGColor;
    layer.cornerRadius = 9;
    layer.masksToBounds = YES;
    return layer;
}
@end

void *splitter_player_create(void *parent, const char *filename) {
    NSView *container = (__bridge NSView *)parent;
    if (![container isKindOfClass:NSView.class] || filename == NULL) {
        return NULL;
    }
    NSString *path = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:filename length:strlen(filename)];
    if (path == nil) {
        return NULL;
    }
    SplitterVideoView *view = [[SplitterVideoView alloc] initWithFrame:NSZeroRect];
    view.player = [AVPlayer playerWithURL:[NSURL fileURLWithPath:path]];
    view.wantsLayer = YES;
    [container addSubview:view positioned:NSWindowAbove relativeTo:nil];
    if (AVPictureInPictureController.isPictureInPictureSupported) {
        AVPictureInPictureControllerContentSource *source =
            [[AVPictureInPictureControllerContentSource alloc] initWithPlayerLayer:(AVPlayerLayer *)view.layer];
        view.pictureInPicture = [[AVPictureInPictureController alloc] initWithContentSource:source];
    }
    return (__bridge_retained void *)view;
}

void splitter_player_replace(void *player, const char *filename, double seconds, int resume) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    NSString *path = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:filename length:strlen(filename)];
    if (path == nil) return;
    [view.player pause];
    AVPlayerItem *item = [AVPlayerItem playerItemWithURL:[NSURL fileURLWithPath:path]];
    [view.player replaceCurrentItemWithPlayerItem:item];
    [view.player seekToTime:CMTimeMakeWithSeconds(seconds, 600)
              toleranceBefore:kCMTimeZero
               toleranceAfter:kCMTimeZero];
    if (resume) [view.player play];
}

void splitter_player_place(void *player, double x, double y, double width, double height) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    NSView *parent = view.superview;
    double bottom = parent.isFlipped ? y : NSHeight(parent.bounds) - y - height;
    [view setFrame:NSMakeRect(x, bottom, width, height)];
}

void splitter_player_destroy(void *player) {
    SplitterVideoView *view = (__bridge_transfer SplitterVideoView *)player;
    [view.pictureInPicture stopPictureInPicture];
    [view.player pause];
    [view removeFromSuperview];
}

void splitter_player_pause(void *player) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    [view.player pause];
}

void *splitter_audio_create(const char *filename) {
    NSString *path = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:filename length:strlen(filename)];
    if (path == nil) {
        return NULL;
    }
    AVAudioPlayer *player = [[AVAudioPlayer alloc] initWithContentsOfURL:[NSURL fileURLWithPath:path] error:nil];
    return player == nil ? NULL : (__bridge_retained void *)player;
}

void splitter_audio_destroy(void *audio) {
    AVAudioPlayer *player = (__bridge_transfer AVAudioPlayer *)audio;
    [player stop];
}

double splitter_audio_time(void *audio) {
    return ((__bridge AVAudioPlayer *)audio).currentTime;
}

double splitter_audio_duration(void *audio) {
    return ((__bridge AVAudioPlayer *)audio).duration;
}

void splitter_audio_seek(void *audio, double seconds) {
    ((__bridge AVAudioPlayer *)audio).currentTime = seconds;
}

int splitter_audio_playing(void *audio) {
    return ((__bridge AVAudioPlayer *)audio).isPlaying;
}

void splitter_audio_toggle(void *audio) {
    AVAudioPlayer *player = (__bridge AVAudioPlayer *)audio;
    if (player.isPlaying) {
        [player pause];
    } else {
        [player play];
    }
}

double splitter_video_time(void *player) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    return CMTimeGetSeconds(view.player.currentTime);
}

void splitter_video_seek(void *player, double seconds) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    [view.player seekToTime:CMTimeMakeWithSeconds(seconds, 600)];
}

int splitter_video_playing(void *player) {
    return ((__bridge SplitterVideoView *)player).player.rate != 0;
}

void splitter_video_toggle(void *player) {
    AVPlayer *video = ((__bridge SplitterVideoView *)player).player;
    if (video.rate != 0) [video pause];
    else [video play];
}

void splitter_video_volume(void *player, float volume) {
    ((__bridge SplitterVideoView *)player).player.volume = volume;
}

void splitter_video_fullscreen(void *player) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    if (view.window != nil) [view.window toggleFullScreen:nil];
}

void splitter_video_visible(void *player, int visible) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    view.hidden = !visible;
}


int splitter_video_pip_available(void *player) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    return view.pictureInPicture.isPictureInPicturePossible || view.pictureInPicture.isPictureInPictureActive;
}

void splitter_video_toggle_pip(void *player) {
    SplitterVideoView *view = (__bridge SplitterVideoView *)player;
    if (view.pictureInPicture.isPictureInPictureActive) {
        [view.pictureInPicture stopPictureInPicture];
    } else if (view.pictureInPicture.isPictureInPicturePossible) {
        [view.pictureInPicture startPictureInPicture];
    }
}
