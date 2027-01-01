//! Files in messages: getting them, showing what they are, opening them with
//! other programs and saving them.

use std::{
    cell::RefCell,
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::Attachment;

use crate::{choosing, look, media, pictures, rt, ui::Ui, zoom::px};

/// Pictures and videos up to this size are fetched without asking.
pub const INLINE_LIMIT: u64 = 20 * 1024 * 1024;

/// The attachment's type, guessed from its name when the sender didn't say.
pub fn mime_of(attachment: &Attachment) -> String {
    if !attachment.mime.is_empty() && attachment.mime != "application/octet-stream" {
        return attachment.mime.clone();
    }
    let (content_type, _) = gio::content_type_guess(Some(attachment.name.as_str()), None::<&[u8]>);
    gio::content_type_get_mime_type(&content_type).map(|mime| mime.to_string()).unwrap_or_default()
}

pub fn is_video(attachment: &Attachment) -> bool {
    mime_of(attachment).starts_with("video/")
}

/// Shown as itself, rather than as a file: a video, or a picture that isn't
/// huge.
pub fn viewable(attachment: &Attachment) -> bool {
    shows(&mime_of(attachment), attachment.size)
}

pub fn shows(mime: &str, size: u64) -> bool {
    (mime.starts_with("image/") && size <= INLINE_LIMIT) || mime.starts_with("video/")
}

/// Says how many percent of a file are here while it's being fetched, and
/// `None` once that's over.
struct Following(Option<glib::SourceId>, Rc<dyn Fn(Option<u8>)>);

impl Following {
    fn new(ui: &Ui, attachment: &Attachment, say: Rc<dyn Fn(Option<u8>)>) -> Self {
        let (client, attachment, tell) = (ui.client.clone(), attachment.clone(), say.clone());
        let source = glib::timeout_add_local(Duration::from_millis(250), move || {
            if let Some(percent) = client.downloaded(&attachment) {
                tell(Some(percent));
            }
            glib::ControlFlow::Continue
        });
        Self(Some(source), say)
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        if let Some(source) = self.0.take() {
            source.remove();
        }
        (self.1)(None);
    }
}

/// The decrypted bytes of an attachment, from the cache or the server.
pub async fn fetch(ui: &Rc<Ui>, attachment: &Attachment) -> Option<glib::Bytes> {
    fetch_telling(ui, attachment, Rc::new(|_| ())).await
}

/// Like `fetch`; `say` hears how many percent are here, and `None` at the
/// end.
pub async fn fetch_telling(ui: &Rc<Ui>, attachment: &Attachment, say: Rc<dyn Fn(Option<u8>)>) -> Option<glib::Bytes> {
    let _following = Following::new(ui, attachment, say);
    match try_fetch(ui, attachment).await {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            ui.toast(&format!("Couldn't get {}: {error}", attachment.name));
            None
        }
    }
}

/// Like `fetch`, without a word when it can't be had.
pub async fn try_fetch(ui: &Rc<Ui>, attachment: &Attachment) -> tether_core::Result<glib::Bytes> {
    if let Some(bytes) = ui.files.get(&attachment.file_id()) {
        return Ok(bytes);
    }
    let (client, wanted) = (ui.client.clone(), attachment.clone());
    let bytes = rt::run(async move { client.download_attachment(&wanted).await }).await?;
    let bytes = glib::Bytes::from_owned(bytes);
    ui.files.put(attachment.file_id(), bytes.clone());
    Ok(bytes)
}

/// The files last looked at, so they're there at once when they're looked at
/// again. They're all on the disk too (encrypted), so just a few.
#[derive(Default)]
pub struct Recent(RefCell<VecDeque<(String, glib::Bytes)>>);

impl Recent {
    const LIMIT: usize = 100_000_000;

    fn get(&self, id: &str) -> Option<glib::Bytes> {
        let mut all = self.0.borrow_mut();
        let at = all.iter().position(|(kept, _)| kept == id)?;
        let file = all.remove(at)?;
        let bytes = file.1.clone();
        all.push_back(file);
        Some(bytes)
    }

    fn put(&self, id: String, bytes: glib::Bytes) {
        if bytes.len() > Self::LIMIT {
            return;
        }
        let mut all = self.0.borrow_mut();
        all.retain(|(kept, _)| *kept != id);
        all.push_back((id, bytes));
        while all.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() > Self::LIMIT {
            all.pop_front();
        }
    }
}

/// Keep what's shown of a picture or video, and its size for next time.
pub fn remember(ui: &Ui, attachment: &Attachment, texture: &gdk::Texture) {
    ui.thumbnails.put(&attachment.file_id(), texture);
    // Most are known already, from the file itself.
    if ui.client.media_size(attachment).is_none()
        && let Err(error) =
            ui.client.set_media_size(attachment, Some((texture.width() as u32, texture.height() as u32)))
    {
        tracing::warn!("couldn't remember a picture's size: {error}");
    }
}

/// A picture, or a video's first frame, as conversations show it. Nothing
/// is said when it can't be had. Without a connection it's tried again after a
/// while, for as long as `wanted`.
pub async fn thumbnail(ui: &Rc<Ui>, attachment: &Attachment, wanted: impl Fn() -> bool) -> Option<gdk::Texture> {
    if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
        return Some(texture);
    }
    if attachment.size > INLINE_LIMIT {
        return None;
    }
    let mut wait = 2;
    let bytes = loop {
        match try_fetch(ui, attachment).await {
            Ok(bytes) => break bytes,
            Err(error) if error.is_temporary() => glib::timeout_future_seconds(wait).await,
            Err(_) => return None,
        }
        if !wanted() {
            return None;
        }
        wait = (wait * 2).min(30);
    };
    let texture = if is_video(attachment) {
        media::first_frame(bytes).await?
    } else {
        // Large ones take a while: not on the thread that draws.
        gio::spawn_blocking(move || pictures::thumbnail(&bytes)).await.ok()?.ok()?
    };
    remember(ui, attachment, &texture);
    Some(texture)
}

/// A small square of a picture, beside what answers it.
pub fn square(ui: &Rc<Ui>, attachment: &Attachment, side: i32) -> gtk::Widget {
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
    picture.set_accessible_role(gtk::AccessibleRole::Presentation);
    let square = gtk::Box::builder()
        .width_request(px(side))
        .height_request(px(side))
        .valign(gtk::Align::Center)
        // What's in it wants room; it doesn't.
        .hexpand(false)
        .vexpand(false)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["square"])
        .build();
    // The box alone says how big it is, not the picture in it.
    let over = gtk::Overlay::builder().child(&gtk::Box::builder().hexpand(true).vexpand(true).build()).build();
    over.add_overlay(&picture);
    square.append(&over);
    let attachment = attachment.clone();
    glib::spawn_future_local(clone!(
        #[weak]
        ui,
        #[weak]
        picture,
        async move {
            let there = picture.downgrade();
            let wanted = || there.upgrade().is_some_and(|picture| picture.root().is_some());
            if let Some(texture) = thumbnail(&ui, &attachment, wanted).await {
                look::arrive(&picture, &texture, |_| ());
            }
        }
    ));
    square.upcast()
}

pub fn icon_of(attachment: &Attachment) -> &'static str {
    icon_for(&mime_of(attachment))
}

pub fn icon_for(mime: &str) -> &'static str {
    match mime.split('/').next() {
        Some("image") => "image-x-generic-symbolic",
        Some("video") => "video-x-generic-symbolic",
        Some("audio") => "audio-x-generic-symbolic",
        _ => "text-x-generic-symbolic",
    }
}

/// What other programs may be handed: documents, pictures, sound and video.
/// Never anything the computer would run, whatever a message calls it.
const OPENED: &[&str] = &[
    "pdf", "txt", "md", "csv", "log", "json", "epub", "rtf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods",
    "odp", "ics", "vcf", "gpx", "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "bmp", "tif", "tiff", "mp3",
    "ogg", "oga", "opus", "flac", "wav", "m4a", "aac", "mp4", "m4v", "mkv", "webm", "mov", "avi", "zip", "7z", "tar",
    "gz", "xz", "zst", "rar",
];

pub fn can_open(attachment: &Attachment) -> bool {
    let name = plain_name(&attachment.name);
    name.rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && OPENED.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Where opened files are while Tether runs: they aren't encrypted there.
fn opened() -> PathBuf {
    let profile = std::env::var("TETHER_PROFILE").unwrap_or_default();
    // On Linux that's memory rather than a disk, and gone after signing out.
    let folder = if cfg!(windows) { std::env::temp_dir() } else { glib::user_runtime_dir() };
    folder.join(format!("tether-opened{profile}"))
}

/// Remove what was opened: when starting, and when quitting.
pub fn forget_opened() {
    let folder = opened();
    if folder.exists()
        && let Err(error) = std::fs::remove_dir_all(&folder)
    {
        tracing::info!("couldn't remove opened files: {error}");
    }
}

/// Show a file in the program for it, or offer to save it if it's nothing
/// to open.
pub async fn open(ui: Rc<Ui>, attachment: Attachment) {
    open_telling(ui, attachment, Rc::new(|_| ())).await;
}

async fn open_telling(ui: Rc<Ui>, attachment: Attachment, say: Rc<dyn Fn(Option<u8>)>) {
    let window: gtk::Window = ui.window.clone().upcast();
    if !can_open(&attachment) {
        return save_telling(ui, window, attachment, say).await;
    }
    let Some(bytes) = fetch_telling(&ui, &attachment, say).await else { return };
    let folder = opened().join(format!("{:016x}", rand::random::<u64>()));
    let path = folder.join(plain_name(&attachment.name));
    let written = path.clone();
    let result = rt::run(async move {
        tokio::fs::create_dir_all(&folder).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tokio::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).await?;
        }
        tokio::fs::write(&written, &bytes[..]).await
    })
    .await;
    if let Err(error) = result {
        return ui.toast(&format!("Couldn't open {}: {error}", attachment.name));
    }
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
    if let Err(error) = launcher.launch_future(Some(&window)).await
        && !error.matches(gtk::DialogError::Dismissed)
    {
        tracing::info!("couldn't open a file: {error}");
        ui.toast("No program here opens files like this. You can save it instead.");
    }
}

/// Ask where to save a file, over `parent`, and save it.
pub async fn save(ui: Rc<Ui>, parent: gtk::Window, attachment: Attachment) {
    save_telling(ui, parent, attachment, Rc::new(|_| ())).await;
}

async fn save_telling(ui: Rc<Ui>, parent: gtk::Window, attachment: Attachment, say: Rc<dyn Fn(Option<u8>)>) {
    let name = plain_name(&attachment.name);
    let Some(file) = choosing::place(&parent, "Save File", name).await else { return };
    let path = match choosing::path(&file) {
        Ok(path) => path,
        Err(why) => return ui.toast(&format!("Couldn't save it: {why}.")),
    };
    let Some(bytes) = fetch_telling(&ui, &attachment, say).await else { return };
    let to = path.clone();
    match rt::run(async move { tokio::fs::write(&to, &bytes[..]).await }).await {
        Ok(()) => said_saved(&ui, &format!("Saved to {}.", place(&path)), path),
        Err(error) => ui.toast(&format!("Couldn't save it: {error}")),
    }
}

/// Save everything sent together into a folder, each under its own name.
pub async fn save_all(ui: Rc<Ui>, parent: gtk::Window, attachments: Vec<Attachment>) {
    let Some(folder) = choosing::folder(&parent, "Save All To", "Save Here").await else { return };
    let folder = match choosing::path(&folder) {
        Ok(folder) => folder,
        Err(why) => return ui.toast(&format!("Couldn't save them: {why}.")),
    };
    let mut saved = Vec::new();
    for attachment in &attachments {
        let Some(bytes) = fetch(&ui, attachment).await else { continue };
        let path = free_name(&folder, &attachment.name);
        let to = path.clone();
        if let Err(error) = rt::run(async move { tokio::fs::write(&to, &bytes[..]).await }).await {
            return ui.toast(&format!("Couldn't save {}: {error}", attachment.name));
        }
        saved.push(path);
    }
    let Some(last) = saved.last().cloned() else { return };
    let where_to = place(&last);
    let text = if saved.len() == attachments.len() {
        format!("Saved all {} to {where_to}.", saved.len())
    } else {
        format!("Saved {} of {} to {where_to}.", saved.len(), attachments.len())
    };
    said_saved(&ui, &text, last);
}

/// The folder a file is in, by its name.
fn place(path: &Path) -> String {
    let folder = path.parent().and_then(|folder| folder.file_name()).and_then(|name| name.to_str());
    folder.unwrap_or("that folder").to_owned()
}

/// Say it's saved, with a way to where it is.
fn said_saved(ui: &Rc<Ui>, text: &str, path: PathBuf) {
    let toast = adw::Toast::builder().title(glib::markup_escape_text(text)).button_label("Show").build();
    let window = ui.window.clone();
    toast.connect_button_clicked(move |_| {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
        launcher.open_containing_folder(Some(&window), gio::Cancellable::NONE, |_| {});
    });
    ui.add_toast(toast);
}

/// Only the name: what came in a message mustn't point anywhere else.
fn plain_name(name: &str) -> &str {
    last_part(name, cfg!(windows))
}

/// On Windows, "C:a.dll" isn't in the folder it's put together with, but in
/// the one that Tether was started in.
fn last_part(name: &str, windows: bool) -> &str {
    let ends = |character| matches!(character, '/' | '\\') || (windows && character == ':');
    let last = name.rsplit(ends).next().unwrap_or_default();
    if matches!(last, "" | "." | "..") { "file" } else { last }
}

/// `name` in `folder`, numbered if something there has that name already.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let name = plain_name(name);
    let path = folder.join(name);
    if !path.exists() {
        return path;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|number| folder.join(format!("{stem} ({number}){extension}")))
        .find(|path| !path.exists())
        .expect("some number is free")
}

/// A file in a message: what it is and how big. A click opens it, or saves
/// what can't be opened; there's a button to save it too.
pub fn card(ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
    let opens = can_open(attachment);
    let icon = gtk::Image::from_icon_name(icon_of(attachment));
    icon.add_css_class("file-icon");
    let name = gtk::Label::builder()
        .label(&attachment.name)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(36)
        .xalign(0.0)
        .build();
    let size = gtk::Label::builder().label(glib::format_size(attachment.size)).xalign(0.0).build();
    size.add_css_class("meta");
    // How much of it is here, while it's being fetched.
    let say: Rc<dyn Fn(Option<u8>)> = {
        let (size, whole) = (size.downgrade(), glib::format_size(attachment.size));
        Rc::new(move |percent| {
            let Some(size) = size.upgrade() else { return };
            match percent {
                Some(percent) => size.set_label(&format!("{percent}% of {whole}")),
                None => size.set_label(&whole),
            }
        })
    };
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    words.append(&name);
    words.append(&size);
    let inside = gtk::Box::builder().spacing(px(10)).build();
    inside.append(&icon);
    inside.append(&words);
    let open_button = gtk::Button::builder()
        .child(&inside)
        .tooltip_text(if opens { "Open" } else { "Save" })
        .css_classes(["flat", "file-open"])
        .build();
    open_button.connect_clicked(clone!(
        #[weak]
        ui,
        #[strong]
        attachment,
        #[strong]
        say,
        move |button| {
            // Fetching a large one takes a while: not twice.
            button.set_sensitive(false);
            glib::spawn_future_local(clone!(
                #[weak]
                button,
                #[strong]
                attachment,
                #[strong]
                say,
                async move {
                    open_telling(ui, attachment, say).await;
                    button.set_sensitive(true);
                }
            ));
        }
    ));
    let card = gtk::Box::builder().halign(gtk::Align::Start).css_classes(["card-line", "file-card"]).build();
    card.append(&open_button);
    if opens {
        card.append(&save_button(ui, attachment, say));
    } else {
        let save = gtk::Image::from_icon_name("document-save-symbolic");
        save.set_margin_start(px(8));
        inside.append(&save);
    }
    card.upcast()
}

/// A round button that saves a file.
fn save_button(ui: &Rc<Ui>, attachment: &Attachment, say: Rc<dyn Fn(Option<u8>)>) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .build();
    let attachment = attachment.clone();
    button.connect_clicked(clone!(
        #[weak]
        ui,
        move |_| {
            let window = ui.window.clone().upcast();
            glib::spawn_future_local(save_telling(ui, window, attachment.clone(), say.clone()));
        }
    ));
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_never_overwrites_or_leaves_the_folder() {
        let folder = std::env::temp_dir().join(format!("tether-save-all-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a.png"));
        std::fs::write(folder.join("a.png"), b"x").unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a (2).png"));
        std::fs::write(folder.join("a (2).png"), b"x").unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a (3).png"));
        assert_eq!(free_name(&folder, "../../etc/passwd"), folder.join("passwd"));
        assert_eq!(free_name(&folder, "..\\..\\boot.ini"), folder.join("boot.ini"));
        assert_eq!(free_name(&folder, ".."), folder.join("file"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_drive_isnt_part_of_a_name() {
        assert_eq!(last_part("C:a.dll", true), "a.dll");
        assert_eq!(last_part("a.txt:b", true), "b");
        assert_eq!(last_part("C:", true), "file");
        assert_eq!(last_part("Today, 12:30.png", false), "Today, 12:30.png");
    }

    #[test]
    fn only_documents_and_media_are_opened() {
        let named = |name: &str| Attachment::file(String::new(), Vec::new(), Vec::new(), 0, "", name);
        for name in ["a.pdf", "Photo.JPG", "notes.txt", "x.tar.gz"] {
            assert!(can_open(&named(name)), "{name}");
        }
        for name in
            ["setup.exe", "a.pdf.exe", "run.sh", "x.desktop", "a.docm", "pdf", ".pdf", "page.html", "a.pdf/b.bat"]
        {
            assert!(!can_open(&named(name)), "{name}");
        }
    }
}
