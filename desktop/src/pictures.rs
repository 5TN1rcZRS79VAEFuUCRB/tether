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
