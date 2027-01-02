//! Profile pictures: the app's copy of them, avatars that show them, and
//! turning a chosen image into the small square that's shared.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use gtk::{gdk, gio, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use tether_core::Client;

use crate::{choosing, look, zoom::px};

pub const UNREADABLE: &str = "That isn't a picture Tether can read.";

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
        let texture = client.picture(user_id).ok().flatten().and_then(|bytes| shared(&glib::Bytes::from_owned(bytes)));
        self.cache.borrow_mut().insert(user_id.to_owned(), texture.clone());
        texture
    }

    pub fn forget(&self, user_id: &str) {
        self.cache.borrow_mut().remove(user_id);
    }
}

/// A picture someone shared of themselves. The window waits for it, so it's
/// only read if that's quick: what GTK doesn't know it gives to a helper,
/// which can take a minute to find out that it's nothing.
fn shared(bytes: &glib::Bytes) -> Option<gdk::Texture> {
    const LONGEST: u32 = 4096;
    let (width, height) = tether_core::shape::size_of(bytes)?;
    if width.max(height) > LONGEST {
        return None;
    }
    let known = bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xff, 0xd8]);
    if known { gdk::Texture::from_bytes(bytes).ok() } else { decoded(bytes) }
}

/// A round avatar, `size` pixels across at 100 %: the picture, or the name's
/// initials in their colour.
pub fn avatar(size: i32, name: &str, picture: Option<&gdk::Texture>) -> adw::Avatar {
    let avatar = adw::Avatar::new(px(size), Some(name), false);
    show(&avatar, picture);
    // It measures its letters as soon as it's to show some: under a picture
    // that's for nothing, and outside of the window it takes long.
    if picture.is_some() {
        avatar.set_show_initials(true);
    } else {
        avatar.connect_root_notify(|avatar| avatar.set_show_initials(true));
    }
    avatar.add_css_class("lettered");
    look::wear(&avatar, look::hue_of(name));
    avatar
}

/// Have an avatar show this picture, or the letters again.
pub fn show(avatar: &adw::Avatar, picture: Option<&gdk::Texture>) {
    if shown_in(avatar).as_ref() == picture {
        return;
    }
    avatar.set_custom_image(picture.map(Portrait::new).as_ref());
    if picture.is_none() && avatar.shows_initials() {
        // Only then are its letters measured.
        avatar.set_show_initials(false);
        avatar.set_show_initials(true);
    }
}

/// The picture an avatar shows, unless that's letters.
pub fn shown_in(avatar: &adw::Avatar) -> Option<gdk::Texture> {
    avatar.custom_image().and_downcast::<Portrait>()?.imp().picture()
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Portrait(std::cell::OnceCell<gdk::Texture>);

    impl Portrait {
        pub fn set(&self, picture: gdk::Texture) {
            let _ = self.0.set(picture);
        }

        pub fn picture(&self) -> Option<gdk::Texture> {
            self.0.get().cloned()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Portrait {
        const NAME: &'static str = "TetherPortrait";
        type Type = super::Portrait;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Portrait {}

    impl PaintableImpl for Portrait {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE | gdk::PaintableFlags::STATIC_CONTENTS
        }

        fn intrinsic_width(&self) -> i32 {
            self.0.get().map_or(0, |picture| picture.width())
        }

        fn intrinsic_height(&self) -> i32 {
            self.0.get().map_or(0, |picture| picture.height())
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let (Some(snapshot), Some(picture)) = (snapshot.downcast_ref::<gtk::Snapshot>(), self.0.get()) else {
                return;
            };
            snapshot.append_texture(picture, &graphene::Rect::new(0.0, 0.0, width as f32, height as f32));
        }
    }
}

glib::wrapper! {
    /// A picture as avatars draw it. By itself a texture is drawn beside the
    /// window first and then into it, for every frame in which something near
    /// it moves. That takes memory from the graphics card each time, which
    /// NVIDIA's driver needs milliseconds for. And one that's shown larger than
    /// it is got steps instead of smooth edges.
    pub struct Portrait(ObjectSubclass<imp::Portrait>) @implements gdk::Paintable;
}

impl Portrait {
    fn new(picture: &gdk::Texture) -> Self {
        let portrait: Self = glib::Object::new();
        portrait.imp().set(picture.clone());
        portrait
    }
}

/// The same with the line around it, for whoever a chat or a call is with.
/// It takes 10 pixels more.
pub fn tied(size: i32, name: &str, picture: Option<&gdk::Texture>) -> look::Ring {
    look::Ring::new(&avatar(size, name, picture), look::hue_of(name))
}

/// The same as `avatar`, for outside the window.
pub fn face(name: &str, picture: Option<&gdk::Texture>) -> Option<gdk::Texture> {
    const SIDE: f32 = 128.0;
    let area = graphene::Rect::new(0.0, 0.0, SIDE, SIDE);
    let snapshot = gtk::Snapshot::new();
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, SIDE / 2.0));
    let hue = look::hue_of(name);
    match picture {
        Some(picture) => {
            // It can be see-through.
            snapshot.append_color(&hue.ground(), &area);
            snapshot.append_scaled_texture(picture, gsk::ScalingFilter::Trilinear, &area);
        }
        None => {
            let ([upper, lower], _) = hue.face();
            let stops = [gsk::ColorStop::new(0.0, upper), gsk::ColorStop::new(1.0, lower)];
            snapshot.append_linear_gradient(&area, &area.top_left(), &area.bottom_right(), &stops);
            let layout = letters(&tether_core::face(name).initials, SIDE * 0.42)?;
            let (width, height) = layout.pixel_size();
            snapshot.translate(&graphene::Point::new((SIDE - width as f32) / 2.0, (SIDE - height as f32) / 2.0));
            snapshot.append_layout(&layout, &hue.face().1);
        }
    }
    snapshot.pop();
    drawn(snapshot, &area)
}

/// What marks something unread.
const RED: gdk::RGBA = gdk::RGBA::new(0.88, 0.11, 0.14, 1.0);

/// Tether's icon, with a dot on it while there's something unread.
pub fn app_icon(side: i32, dot: bool) -> Option<gdk::Texture> {
    let display = gdk::Display::default()?;
    let theme = gtk::IconTheme::for_display(&display);
    // Its lines are thicker where there's little room.
    let name = if side < 40 { "tether-small" } else { "tether-logo" };
    let icon = theme.lookup_icon(name, &[], side, 1, gtk::TextDirection::None, gtk::IconLookupFlags::empty());
    let size = side as f32;
    let snapshot = gtk::Snapshot::new();
    icon.snapshot(&snapshot, f64::from(size), f64::from(size));
    if dot {
        // With a gap around it, whatever colour is behind.
        let circle = |radius: f32| {
            let centre = size * 0.76;
            let area = graphene::Rect::new(centre - radius, size - centre - radius, radius * 2.0, radius * 2.0);
            gsk::RoundedRect::from_rect(area, radius)
        };
        let fill = |colour: &gdk::RGBA, radius: f32| {
            let shape = circle(radius);
            snapshot.push_rounded_clip(&shape);
            snapshot.append_color(colour, shape.bounds());
            snapshot.pop();
        };
        fill(&gdk::RGBA::WHITE, size * 0.24);
        fill(&RED, size * 0.19);
    }
    drawn(snapshot, &graphene::Rect::new(0.0, 0.0, size, size))
}

/// How many are unread, as a red circle to put on an icon.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn count(side: i32, unread: u32) -> Option<gdk::Texture> {
    let size = side as f32;
    let area = graphene::Rect::new(0.0, 0.0, size, size);
    let text = if unread > 99 { "99".to_owned() } else { unread.to_string() };
    let snapshot = gtk::Snapshot::new();
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, size / 2.0));
    snapshot.append_color(&RED, &area);
    snapshot.pop();
    let layout = letters(&text, size * if text.len() == 1 { 0.75 } else { 0.6 })?;
    let (width, height) = layout.pixel_size();
    snapshot.translate(&graphene::Point::new((size - width as f32) / 2.0, (size - height as f32) / 2.0));
    snapshot.append_layout(&layout, &gdk::RGBA::WHITE);
    drawn(snapshot, &area)
}

/// Bold text this many pixels high.
fn letters(text: &str, size: f32) -> Option<pango::Layout> {
    let layout = pango::Layout::new(&pangocairo_context()?);
    let mut font = pango::FontDescription::from_string("Sans Bold");
    font.set_absolute_size(f64::from(size) * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_text(text);
    Some(layout)
}

/// What was drawn, as a picture.
fn drawn(snapshot: gtk::Snapshot, area: &graphene::Rect) -> Option<gdk::Texture> {
    let node = snapshot.to_node()?;
    let renderer = gsk::CairoRenderer::new();
    renderer.realize_for_display(&gdk::Display::default()?).ok()?;
    let texture = renderer.render_texture(&node, Some(area));
    renderer.unrealize();
    Some(texture)
}

/// Text as the app's windows have it, without needing one of them.
fn pangocairo_context() -> Option<pango::Context> {
    Some(gtk::Label::new(None).pango_context())
}

/// Whether it says it has far more pixels than cameras do. A small file can,
/// and would fill the memory.
fn too_large(bytes: &[u8]) -> bool {
    const MOST: u64 = 300_000_000;
    match tether_core::shape::size_of(bytes) {
        Some((width, height)) => u64::from(width) * u64::from(height) > MOST,
        // Even more than the core believes.
        None => bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xff, 0xd8]),
    }
}

/// A picture of any kind Tether shows. GTK reads PNG, JPEG and TIFF by
/// itself, and others where their loaders are installed; the common ones of
/// those are read here where they aren't.
pub fn read(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    if too_large(bytes) {
        return Err(glib::Error::new(gdk::TextureError::TooLarge, "That picture is too large."));
    }
    gdk::Texture::from_bytes(bytes).or_else(|error| decoded(bytes).ok_or(error))
}

fn decoded(bytes: &[u8]) -> Option<gdk::Texture> {
    let picture = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut pixels = picture.into_raw();
    // What Windows has of a screenshot says that all of it is see-through.
    if pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
    }
    Some(texture_of(pixels, (width as usize, height as usize), gdk::MemoryFormat::R8g8b8a8))
}

fn texture_of(pixels: Vec<u8>, (width, height): (usize, usize), format: gdk::MemoryFormat) -> gdk::Texture {
    let pixels = glib::Bytes::from_owned(pixels);
    gdk::MemoryTexture::new(width as i32, height as i32, format, &pixels, width * 4).upcast()
}

/// One frame of a picture that moves, smaller when it's more than twice as
/// long as `longest`.
pub fn texture(mut frame: image::RgbaImage, longest: usize) -> gdk::Texture {
    let (width, height) = (frame.width() as usize, frame.height() as usize);
    match (width.max(height) / longest).min(width.min(height)) {
        0 | 1 => texture_of(frame.into_raw(), (width, height), gdk::MemoryFormat::R8g8b8a8),
        by => {
            // Or whatever colour it has where nothing shows would get into its edges.
            for pixel in frame.pixels_mut() {
                let alpha = u16::from(pixel[3]);
                pixel.0[..3].iter_mut().for_each(|part| *part = (u16::from(*part) * alpha / 255) as u8);
            }
            let small = shrink(&frame, width * 4, width / by, height / by, by);
            texture_of(small, (width / by, height / by), gdk::MemoryFormat::R8g8b8a8Premultiplied)
        }
    }
}

/// The memory it needs.
pub fn size_of(texture: &gdk::Texture) -> usize {
    texture.width() as usize * texture.height() as usize * 4
}

/// A small one such as an emoji, at most about twice as long as `longest`: as
/// it begins, if it moves.
pub fn little(bytes: &glib::Bytes, longest: usize) -> Option<gdk::Texture> {
    upright_within(bytes, longest).ok()
}

/// This one, and others that are half as large as the one before, down to about
/// `smallest`. Shrunk further than that all at once it gets blurred, or loses
/// its thin lines.
pub fn halves(texture: gdk::Texture, smallest: usize) -> Vec<gdk::Texture> {
    let format = gdk::MemoryFormat::R8g8b8a8Premultiplied;
    let (mut width, mut height) = (texture.width() as usize, texture.height() as usize);
    let mut downloader = gdk::TextureDownloader::new(&texture);
    downloader.set_format(format);
    let (pixels, mut stride) = downloader.download_bytes();
    let mut pixels = pixels.to_vec();
    let mut all = vec![texture];
    while width.max(height) >= smallest * 2 && width.min(height) >= 2 {
        (width, height) = (width / 2, height / 2);
        pixels = shrink(&pixels, stride, width, height, 2);
        stride = width * 4;
        all.push(texture_of(pixels.clone(), (width, height), format));
    }
    all
}

/// The same as a small picture, upright and at most `longest`, as PNG. `None`:
/// that isn't one.
pub fn small_png(file: &glib::Bytes, longest: u32) -> Option<glib::Bytes> {
    let texture = upright_within(file, longest as usize).ok()?;
    let (width, height) = (texture.width() as u32, texture.height() as u32);
    if width.max(height) <= longest {
        return Some(texture.save_to_png_bytes());
    }
    // What nothing shows of mustn't get into its edges.
    let format = gdk::MemoryFormat::R8g8b8a8Premultiplied;
    let mut downloader = gdk::TextureDownloader::new(&texture);
    downloader.set_format(format);
    let (pixels, stride) = downloader.download_bytes();
    let lines = pixels.chunks(stride).flat_map(|line| line[..width as usize * 4].iter().copied());
    let picture = image::RgbaImage::from_raw(width, height, lines.collect())?;
    let part = |side: u32| (side * longest / width.max(height)).max(1);
    let small = image::imageops::resize(&picture, part(width), part(height), image::imageops::FilterType::Triangle);
    let size = (small.width() as usize, small.height() as usize);
    Some(texture_of(small.into_raw(), size, format).save_to_png_bytes())
}

/// The picture that was copied, if that's what was.
pub async fn copied(clipboard: &gdk::Clipboard) -> Result<Option<gdk::Texture>, glib::Error> {
    let error = match clipboard.read_texture_future().await {
        Err(error) => error,
        read => return read,
    };
    // Windows only has BMP of screenshots, which its GTK can't read.
    let priority = glib::Priority::DEFAULT;
    let Ok((stream, _)) = clipboard.read_future(&["image/bmp", "image/webp", "image/gif"], priority).await else {
        return Err(error);
    };
    let whole = gio::MemoryOutputStream::new_resizable();
    let close = gio::OutputStreamSpliceFlags::CLOSE_SOURCE | gio::OutputStreamSpliceFlags::CLOSE_TARGET;
    whole.splice_future(&stream, close, priority).await?;
    let bytes = whole.steal_as_bytes();
    let read = gio::spawn_blocking(move || decoded(&bytes)).await;
    read.ok().flatten().map(Some).ok_or(error)
}

/// Ask for a picture file.
pub async fn choose_file(window: &impl IsA<gtk::Window>) -> Option<gio::File> {
    let images = gtk::FileFilter::new();
    images.set_name(Some("Pictures"));
    for mime in ["image/png", "image/jpeg", "image/webp", "image/gif"] {
        images.add_mime_type(mime);
    }
    choosing::file(window, "Choose a Picture", &images).await
}

/// Ask for a picture file and make the small square that's shared from it.
/// `None` if nothing was chosen; `Err` says why it can't be used.
pub async fn choose(window: &impl IsA<gtk::Window>) -> Option<Result<glib::Bytes, String>> {
    let file = choose_file(window).await?;
    let bytes = match file.load_bytes_future().await {
        Ok((bytes, _)) => bytes,
        Err(error) => return Some(Err(format!("Couldn't open that: {error}"))),
    };
    let square = gio::spawn_blocking(move || read(&bytes).map(|texture| square_png(&texture))).await;
    Some(square.ok().and_then(Result::ok).ok_or_else(|| UNREADABLE.into()))
}

/// The middle square of an image, shrunk to at most `SIZE` across, as PNG.
pub fn square_png(texture: &gdk::Texture) -> glib::Bytes {
    let format = gdk::MemoryFormat::R8g8b8a8;
    let square = square(texture, format);
    let side = (square.len() / 4).isqrt();
    gdk::MemoryTexture::new(side as i32, side as i32, format, &glib::Bytes::from_owned(square), side * 4)
        .save_to_png_bytes()
}

/// The same as `Client::look_at_picture` takes it.
pub fn rgba(texture: &gdk::Texture) -> Vec<u8> {
    square(texture, gdk::MemoryFormat::R8g8b8a8Premultiplied)
}

/// `format` has four bytes for each pixel.
fn square(texture: &gdk::Texture, format: gdk::MemoryFormat) -> Vec<u8> {
    let (width, height) = (texture.width().max(1) as usize, texture.height().max(1) as usize);
    let side = width.min(height);
    let (left, top) = ((width - side) / 2, (height - side) / 2);
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(format);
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
    square
}

/// What conversations show of pictures and videos, by blob id, so one that's
/// drawn again is there at once.
#[derive(Default)]
pub struct Thumbnails {
    /// Each with when it was last asked for.
    all: RefCell<HashMap<String, (gdk::Texture, u64)>>,
    asked: Cell<u64>,
}

impl Thumbnails {
    /// Memory for them; past it, the ones go that nobody asked for the longest.
    const LIMIT: usize = 300_000_000;

    pub fn get(&self, blob_id: &str) -> Option<gdk::Texture> {
        let mut all = self.all.borrow_mut();
        let (texture, asked) = all.get_mut(blob_id)?;
        *asked = self.next();
        Some(texture.clone())
    }

    pub fn put(&self, blob_id: &str, texture: &gdk::Texture) {
        self.put_within(Self::LIMIT, blob_id, texture);
    }

    fn put_within(&self, limit: usize, blob_id: &str, texture: &gdk::Texture) {
        let mut all = self.all.borrow_mut();
        all.insert(blob_id.to_owned(), (texture.clone(), self.next()));
        let size = |texture: &gdk::Texture| texture.width() as usize * texture.height() as usize * 4;
        let mut needs: usize = all.values().map(|(texture, _)| size(texture)).sum();
        while needs > limit && all.len() > 1 {
            let oldest = all.iter().min_by_key(|(_, (_, asked))| *asked).map(|(id, _)| id.clone());
            let gone = oldest.and_then(|oldest| all.remove(&oldest));
            needs -= gone.map_or(0, |(texture, _)| size(&texture));
        }
    }

    fn next(&self) -> u64 {
        self.asked.update(|asked| asked + 1);
        self.asked.get()
    }
}

/// Conversations show pictures far smaller than cameras take them; what's
/// left is at least this long.
pub const THUMBNAIL: usize = 960;

/// A photo in a notification: at most this wide and high. Windows shows
/// them as wide as the whole notification.
const SMALL: (f32, f32) = if cfg!(windows) { (728.0, 360.0) } else { (250.0, 100.0) };

/// A picture on the whole screen: no bigger than screens are.
pub const LARGE: usize = 4096;

/// A picture as conversations show it: upright, and smaller when it's large.
pub fn thumbnail(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    upright_within(bytes, THUMBNAIL)
}

/// A photo nearly as small as notifications have room for.
pub fn smaller(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    upright_within(bytes, SMALL.0 as usize)
}

/// And then the rest of the way.
pub fn small(texture: gdk::Texture) -> gdk::Texture {
    let (width, height) = (texture.width() as f32, texture.height() as f32);
    let scale = (SMALL.0 / width).min(SMALL.1 / height);
    if scale >= 1.0 {
        return texture;
    }
    let area = graphene::Rect::new(0.0, 0.0, (width * scale).round().max(1.0), (height * scale).round().max(1.0));
    let snapshot = gtk::Snapshot::new();
    snapshot.append_scaled_texture(&texture, gsk::ScalingFilter::Trilinear, &area);
    drawn(snapshot, &area).unwrap_or(texture)
}

/// A picture as it's shown on the whole screen: upright, at full size
/// unless it's larger than any screen.
pub fn large(bytes: &glib::Bytes) -> Result<gdk::Texture, glib::Error> {
    upright_within(bytes, LARGE)
}

fn upright_within(bytes: &glib::Bytes, longest: usize) -> Result<gdk::Texture, glib::Error> {
    let texture = read(bytes)?;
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
    fn reads_what_gtk_may_not() {
        use gtk::prelude::*;
        use image::ImageFormat;
        // See-through all over, as Windows has it of screenshots; or half.
        for (alpha, expected) in [([0, 0], [255, 255]), ([0, 255], [0, 255])] {
            let picture = image::RgbaImage::from_fn(2, 1, |x, _| image::Rgba([200, 100, 50, alpha[x as usize]]));
            for format in [ImageFormat::Bmp, ImageFormat::WebP, ImageFormat::Gif] {
                let mut bytes = std::io::Cursor::new(Vec::new());
                picture.write_to(&mut bytes, format).expect("encoded");
                let texture = super::decoded(bytes.get_ref()).expect("read");
                let mut downloader = gtk::gdk::TextureDownloader::new(&texture);
                downloader.set_format(gtk::gdk::MemoryFormat::R8g8b8a8);
                let (pixels, _) = downloader.download_bytes();
                assert_eq!((texture.width(), texture.height()), (2, 1));
                assert_eq!([pixels[3], pixels[7]], expected, "{format:?}");
            }
        }
        assert!(super::decoded(b"not a picture").is_none());
    }

    #[test]
    fn the_ones_nobody_asks_for_go_first() {
        use gtk::{gdk, glib, prelude::*};
        let pixel = glib::Bytes::from_static(&[0; 4]);
        let pixel: gdk::Texture = gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::R8g8b8a8, &pixel, 4).upcast();
        let all = super::Thumbnails::default();
        for id in ["a", "b", "c"] {
            all.put_within(12, id, &pixel);
        }
        assert!(all.get("a").is_some());
        all.put_within(12, "d", &pixel);
        assert!(all.get("b").is_none());
        assert!(["a", "c", "d"].iter().all(|id| all.get(id).is_some()));
        // One that needs more than that is there all the same.
        all.put_within(2, "e", &pixel);
        assert!(all.get("e").is_some() && all.get("a").is_none());
    }

    #[test]
    fn leaves_huge_and_unknown_ones() {
        use gtk::{gdk, glib, prelude::*};
        // The start of a PNG, which says how large it is.
        let png = |side: u32| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend([side.to_be_bytes(), side.to_be_bytes()].concat());
            glib::Bytes::from_owned(bytes)
        };
        for side in [20_000, 60_000] {
            let error = super::read(&png(side)).expect_err("too large");
            assert!(error.matches(gdk::TextureError::TooLarge), "{error}");
        }
        assert!(super::shared(&png(5_000)).is_none());
        assert!(super::shared(&glib::Bytes::from_static(b"not a picture")).is_none());
        let small = gdk::MemoryTexture::new(
            1,
            1,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_static(&[200, 100, 50, 255]),
            4,
        );
        assert!(super::shared(&small.save_to_png_bytes()).is_some());
    }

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

    /// The left half is red, and there's nothing in the right half.
    fn half_red(width: usize, height: usize) -> gtk::gdk::Texture {
        let line = (0..width).flat_map(|x| if x * 2 < width { [255, 0, 0, 255] } else { [0; 4] });
        let line: Vec<u8> = line.collect();
        super::texture_of(line.repeat(height), (width, height), gtk::gdk::MemoryFormat::R8g8b8a8)
    }

    fn pixel(texture: &gtk::gdk::Texture, x: usize, y: usize) -> [u8; 4] {
        let mut downloader = gtk::gdk::TextureDownloader::new(texture);
        downloader.set_format(gtk::gdk::MemoryFormat::R8g8b8a8);
        let (pixels, stride) = downloader.download_bytes();
        std::array::from_fn(|at| pixels[y * stride + x * 4 + at])
    }

    #[test]
    fn has_halves_down_to_the_smallest() {
        use gtk::prelude::*;
        let sizes = |width, height, smallest| {
            let all = super::halves(half_red(width, height), smallest);
            assert!(all.iter().all(|one| pixel(one, 0, 0) == [255, 0, 0, 255]), "the red got lighter");
            assert!(
                all.iter().all(|one| pixel(one, one.width() as usize - 1, 0)[3] == 0),
                "something came from nothing"
            );
            all.iter().map(|one| (one.width(), one.height())).collect::<Vec<_>>()
        };
        assert_eq!(sizes(64, 48, 10), [(64, 48), (32, 24), (16, 12)]);
        assert_eq!(sizes(20, 20, 10), [(20, 20), (10, 10)]);
        assert_eq!(sizes(19, 19, 10), [(19, 19)]);
        // As far as there's something to halve.
        assert_eq!(sizes(64, 2, 10), [(64, 2), (32, 1)]);
    }

    #[test]
    fn makes_small_ones_and_leaves_what_is_small() {
        use gtk::{gdk, glib, prelude::*};
        let small = |width, height| {
            let png = half_red(width, height).save_to_png_bytes();
            let small = super::small_png(&png, 100).expect("a picture");
            let texture = gdk::Texture::from_bytes(&small).expect("a PNG");
            // Its edge is red all the way: nothing black got in.
            let edge = (0..texture.width() as usize).map(|x| pixel(&texture, x, 0));
            assert!(edge.filter(|pixel| pixel[3] > 0).all(|pixel| pixel[0] > 250 && pixel[1] == 0));
            (texture.width(), texture.height())
        };
        assert_eq!(small(640, 320), (100, 50));
        assert_eq!(small(30, 90), (30, 90));
        assert_eq!(small(5000, 3), (100, 1));
        assert!(super::small_png(&glib::Bytes::from_static(b"not a picture"), 100).is_none());
    }

    #[test]
    fn shrinks_by_averaging() {
        // Two by two pixels into one, with padding after each line.
        let bytes = [0, 10, 20, 255, 4, 10, 20, 255, 9, 9, 8, 10, 20, 255, 4, 10, 40, 255, 9, 9];
        assert_eq!(super::shrink(&bytes, 10, 1, 1, 2), [4, 10, 25, 255]);
    }
}
