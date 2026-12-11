//! Profile pictures: the app's copy of them, avatars that show them, and
//! turning a chosen image into the small square that's shared.

use std::{cell::RefCell, collections::HashMap};

use gtk::{gdk, glib, prelude::*};
use tether_core::Client;

/// The side of the square that's shared, in pixels.
pub const SIZE: usize = 256;

/// Pictures by user id, read from the core once and kept until they change.
#[derive(Default)]
pub struct Pictures {
    cache: RefCell<HashMap<String, Option<gdk::Texture>>>,
}

impl Pictures {
    pub fn get(&self, client: &Client, user_id: &str) -> Option<gdk::Texture> {
        if let Some(cached) = self.cache.borrow().get(user_id) {
            return cached.clone();
        }
        let texture = client
            .picture(user_id)
            .ok()
            .flatten()
            .and_then(|bytes| gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok());
        self.cache.borrow_mut().insert(user_id.to_owned(), texture.clone());
        texture
    }

    pub fn forget(&self, user_id: &str) {
        self.cache.borrow_mut().remove(user_id);
    }
}

/// A round avatar: the picture, or the name's initials on a colour.
pub fn avatar(size: i32, name: &str, picture: Option<&gdk::Texture>) -> adw::Avatar {
    let avatar = adw::Avatar::new(size, Some(name), true);
    avatar.set_custom_image(picture);
    avatar
}

/// Ask for a picture file and make the small square that's shared from it.
/// `None` if nothing was chosen; `Err` says why it can't be used.
pub async fn choose(window: &impl IsA<gtk::Window>) -> Option<Result<glib::Bytes, String>> {
    let images = gtk::FileFilter::new();
    images.set_name(Some("Pictures"));
    for mime in ["image/png", "image/jpeg", "image/webp", "image/gif"] {
        images.add_mime_type(mime);
    }
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&images);
    let dialog = gtk::FileDialog::builder().title("Choose a Picture").filters(&filters).default_filter(&images).build();
    let file = dialog.open_future(Some(window)).await.ok()?;
    let bytes = match file.load_bytes_future().await {
        Ok((bytes, _)) => bytes,
        Err(error) => return Some(Err(format!("Couldn't open that: {error}"))),
    };
    Some(match gdk::Texture::from_bytes(&bytes) {
        Ok(texture) => Ok(square_png(&texture)),
        Err(_) => Err("That isn't a picture Tether can read.".into()),
    })
}

/// The middle square of an image, shrunk to at most `SIZE` across, as PNG.
pub fn square_png(texture: &gdk::Texture) -> glib::Bytes {
    let (width, height) = (texture.width().max(1) as usize, texture.height().max(1) as usize);
    let side = width.min(height);
    let (left, top) = ((width - side) / 2, (height - side) / 2);
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (pixels, stride) = downloader.download_bytes();
    let out = SIZE.min(side);
    let mut square = vec![0u8; out * out * 4];
    // Each new pixel is the average of the block of old ones it covers.
    for y in 0..out {
        let (y0, y1) = (top + y * side / out, top + ((y + 1) * side / out).max(y * side / out + 1));
        for x in 0..out {
            let (x0, x1) = (left + x * side / out, left + ((x + 1) * side / out).max(x * side / out + 1));
            let mut sum = [0u64; 4];
            for row in y0..y1 {
                let line = &pixels[row * stride..];
                for column in x0..x1 {
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u64::from(line[column * 4 + channel]);
                    }
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u64;
            for (channel, total) in sum.iter().enumerate() {
                square[(y * out + x) * 4 + channel] = (total / count) as u8;
            }
        }
    }
    gdk::MemoryTexture::new(
        out as i32,
        out as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(square),
        out * 4,
    )
    .save_to_png_bytes()
}

/// What conversations show of pictures and videos, by blob id, so one that's
/// drawn again is there at once.
#[derive(Default)]
pub struct Thumbnails(RefCell<HashMap<String, gdk::Texture>>);

impl Thumbnails {
    /// Memory for them; past it, they start over.
    const LIMIT: usize = 300_000_000;

    pub fn get(&self, blob_id: &str) -> Option<gdk::Texture> {
        self.0.borrow().get(blob_id).cloned()
    }

    pub fn put(&self, blob_id: &str, texture: &gdk::Texture) {
        let size = |texture: &gdk::Texture| texture.width() as usize * texture.height() as usize * 4;
        let mut all = self.0.borrow_mut();
        if all.values().map(size).sum::<usize>() + size(texture) > Self::LIMIT {
            all.clear();
        }
        all.insert(blob_id.to_owned(), texture.clone());
    }
}

/// Conversations show pictures far smaller than cameras take them; what's
/// left is at least this long.
const THUMBNAIL: usize = 960;

/// A picture on the whole screen: no bigger than screens are.
const LARGE: usize = 4096;

/// A picture as conversations show it: upright, and smaller when it's large.
pub fn thumbnail(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    upright_within(bytes, THUMBNAIL)
}

/// A picture as it's shown on the whole screen: upright, at full size
/// unless it's larger than any screen.
pub fn large(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    upright_within(bytes, LARGE)
}

fn upright_within(bytes: &glib::Bytes, longest: usize) -> Result<gdk::Texture, glib::Error> {
    let texture = gdk::Texture::from_bytes(bytes)?;
    let (width, height) = (texture.width() as usize, texture.height() as usize);
    // GTK leaves photos as they were saved, which is often sideways.
    let turn = tether_core::shape::orientation(bytes);
    // Not so far that a long, thin one has nothing left.
    let by = (width.max(height) / longest).min(width.min(height)).max(1);
    if by == 1 && turn == 1 {
        return Ok(texture);
    }
    let mut downloader = gdk::TextureDownloader::new(&texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8Premultiplied);
    let (pixels, stride) = downloader.download_bytes();
    let (width, height) = (width / by, height / by);
    let (pixels, width, height) = upright(shrink(&pixels, stride, width, height, by), width, height, turn);
    Ok(gdk::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk::MemoryFormat::R8g8b8a8Premultiplied,
        &glib::Bytes::from_owned(pixels),
        width * 4,
    )
    .upcast())
}

/// Turn a picture (four bytes a pixel) the right way up, given how Exif says
/// it was saved. Also gives its new width and height.
fn upright(pixels: Vec<u8>, width: usize, height: usize, turn: u8) -> (Vec<u8>, usize, usize) {
    if !(2..=8).contains(&turn) {
        return (pixels, width, height);
    }
    let (new_width, new_height) = if turn >= 5 { (height, width) } else { (width, height) };
    let mut turned = Vec::with_capacity(pixels.len());
    for y in 0..new_height {
        for x in 0..new_width {
            // Where this pixel was saved.
            let (from_x, from_y) = match turn {
                2 => (width - 1 - x, y),
                3 => (width - 1 - x, height - 1 - y),
                4 => (x, height - 1 - y),
                5 => (y, x),
                6 => (y, height - 1 - x),
                7 => (width - 1 - y, height - 1 - x),
                _ => (width - 1 - y, x),
            };
            let at = (from_y * width + from_x) * 4;
            turned.extend_from_slice(&pixels[at..at + 4]);
        }
    }
    (turned, new_width, new_height)
}

/// Each new pixel is the average of `by` × `by` old ones (four bytes each).
fn shrink(bytes: &[u8], stride: usize, width: usize, height: usize, by: usize) -> Vec<u8> {
    let mut small = Vec::with_capacity(width * height * 4);
    let mut sums = vec![0u32; width * 4];
    for row in 0..height {
        sums.fill(0);
        for line in 0..by {
            let from = (row * by + line) * stride;
            for (column, pixels) in bytes[from..from + width * by * 4].chunks_exact(by * 4).enumerate() {
                for (at, byte) in pixels.iter().enumerate() {
                    sums[column * 4 + at % 4] += u32::from(*byte);
                }
            }
        }
        small.extend(sums.iter().map(|sum| (sum / (by * by) as u32) as u8));
    }
    small
}

#[cfg(test)]
mod tests {
    #[test]
    fn turns_upright() {
        // Two wide, one high: A B.
        let saved: Vec<u8> = b"AB".iter().flat_map(|&pixel| [pixel; 4]).collect();
        let turned = |turn| {
            let (pixels, width, height) = super::upright(saved.clone(), 2, 1, turn);
            (pixels.iter().step_by(4).map(|&pixel| char::from(pixel)).collect::<String>(), width, height)
        };
        assert_eq!(turned(1), ("AB".into(), 2, 1));
        assert_eq!(turned(3), ("BA".into(), 2, 1));
        // A quarter clockwise puts the left end on top; the other way, the right end.
        assert_eq!(turned(6), ("AB".into(), 1, 2));
        assert_eq!(turned(8), ("BA".into(), 1, 2));
    }

    #[test]
    fn shrinks_by_averaging() {
        // Two by two pixels into one, with padding after each line.
        let bytes = [0, 10, 20, 255, 4, 10, 20, 255, 9, 9, 8, 10, 20, 255, 4, 10, 40, 255, 9, 9];
        assert_eq!(super::shrink(&bytes, 10, 1, 1, 2), [4, 10, 25, 255]);
    }
}
