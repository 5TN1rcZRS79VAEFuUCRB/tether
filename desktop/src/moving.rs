//! Pictures that move: GIFs and WebP ones play over and over, while they can
//! be seen.

use std::{io::Cursor, time::Duration};

use gtk::{gdk, glib, graphene, prelude::*};
use image::AnimationDecoder;
use tether_core::Attachment;

use crate::{files, pictures};

/// How often to look whether one can be seen again.
const LOOK: Duration = Duration::from_millis(300);

/// Whether a file could be one that moves, as far as its kind says.
pub fn may(attachment: &Attachment) -> bool {
    matches!(files::mime_of(attachment).as_str(), "image/gif" | "image/webp")
}

/// Play the file that `load` gets, if it moves, for as long as `widget` is
/// around: `show` gets one picture after the other, at most about twice as
/// large as `longest`. Not for people who want nothing to move.
pub fn play<W: IsA<gtk::Widget>>(
    widget: &W,
    load: impl AsyncFn() -> Option<glib::Bytes> + 'static,
    longest: usize,
    show: impl Fn(&W, gdk::Texture) + 'static,
) {
    let widget = widget.downgrade();
    glib::spawn_future_local(async move {
        // The next frames, while it's playing.
        let mut playing = None;
        loop {
            let Some(seen) = widget.upgrade().map(|widget| seen(widget.upcast_ref())) else { return };
            if !seen {
                playing = None;
                glib::timeout_future(LOOK).await;
                continue;
            }
            if playing.is_none() {
                let Some(bytes) = load().await.filter(|bytes| tether_core::shape::moves(bytes)) else { return };
                playing = Some(decode(bytes, longest));
            }
            let Some(frames) = &playing else { continue };
            let Ok((texture, shown_for)) = frames.recv().await else { return };
            let Some(widget) = widget.upgrade() else { return };
            show(&widget, texture);
            drop(widget);
            glib::timeout_future(shown_for).await;
        }
    });
}

fn seen(widget: &gtk::Widget) -> bool {
    let Some(window) = widget.root().and_downcast::<gtk::Window>() else { return false };
    let all = graphene::Rect::new(0.0, 0.0, window.width() as f32, window.height() as f32);
    widget.is_mapped()
        && !window.is_suspended()
        && widget.settings().is_gtk_enable_animations()
        && widget.compute_bounds(&window).is_some_and(|area| area.intersection(&all).is_some())
}

/// The most memory for a picture's frames. One that needs more is read again
/// each time around: all of its frames can be hundreds of megabytes.
const KEEP: usize = 32_000_000;

/// Frames and how long each stays, from the first to the last and again,
/// until nobody takes them any more.
fn decode(bytes: glib::Bytes, longest: usize) -> async_channel::Receiver<(gdk::Texture, Duration)> {
    let (sender, receiver) = async_channel::bounded(2);
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut size = 0;
        while kept.is_empty() {
            let mut any = false;
            for frame in frames(&bytes).into_iter().flatten().map_while(Result::ok) {
                any = true;
                let shown_for = shown_for(Duration::from(frame.delay()));
                let texture = pictures::texture(frame.into_buffer(), longest);
                size += texture.width() as usize * texture.height() as usize * 4;
                if size <= KEEP {
                    kept.push((texture.clone(), shown_for));
                } else {
                    kept = Vec::new();
                }
                if sender.send_blocking((texture, shown_for)).is_err() {
                    return;
                }
            }
            if !any {
                return;
            }
        }
        // All of it fits.
        for frame in kept.iter().cycle() {
            if sender.send_blocking(frame.clone()).is_err() {
                return;
            }
        }
    });
    receiver
}

fn frames(bytes: &[u8]) -> Option<image::Frames<'_>> {
    let file = Cursor::new(bytes);
    if bytes.starts_with(b"GIF8") {
        Some(image::codecs::gif::GifDecoder::new(file).ok()?.into_frames())
    } else {
        Some(image::codecs::webp::WebPDecoder::new(file).ok()?.into_frames())
    }
}

/// Files that ask for no pause at all mean the usual one, as browsers have it.
fn shown_for(asked: Duration) -> Duration {
    if asked < Duration::from_millis(20) { Duration::from_millis(100) } else { asked }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_again_and_again() {
        let mut file = Vec::new();
        {
            let mut gif = image::codecs::gif::GifEncoder::new(&mut file);
            for (colour, pause) in [(10, 0), (200, 50)] {
                let picture = image::RgbaImage::from_pixel(8, 4, image::Rgba([colour, 0, 0, 255]));
                let pause = image::Delay::from_numer_denom_ms(pause, 1);
                gif.encode_frame(image::Frame::from_parts(picture, 0, 0, pause)).unwrap();
            }
        }
        assert!(tether_core::shape::moves(&file));
        let playing = decode(glib::Bytes::from_owned(file), 4);
        let red = |texture: &gdk::Texture| {
            let mut downloader = gdk::TextureDownloader::new(texture);
            downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
            downloader.download_bytes().0[0]
        };
        for (dark, pause) in [(true, 100), (false, 50), (true, 100), (false, 50)] {
            let (texture, shown_for) = playing.recv_blocking().unwrap();
            assert_eq!((texture.width(), texture.height()), (4, 2));
            assert_eq!((red(&texture) < 100, shown_for), (dark, Duration::from_millis(pause)));
        }
    }
}
