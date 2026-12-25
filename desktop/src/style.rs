use gtk::{gdk, glib};

#[cfg(windows)]
use crate::zoom::{bigger, enlarge_libadwaita, px, zoom};

const CSS: &str = r#"
.message {
    padding: 2px 16px;
    margin-left: 8px;
    margin-right: 8px;
    border-radius: 10px;
}
.message:hover {
    background-color: alpha(currentColor, 0.045);
}
.message-text {
    line-height: 1.35;
}
.gutter-time {
    font-size: 0.72em;
    margin-top: 4px;
    opacity: 0;
}
.message:hover .gutter-time {
    opacity: 0.55;
}
/* Floats over the message under the pointer. */
.message-tools {
    padding: 2px;
    border-radius: 10px;
    background-color: var(--popover-bg-color);
    color: var(--popover-fg-color);
    box-shadow: 0 0 0 1px alpha(currentColor, 0.1), 0 2px 6px rgba(0, 0, 0, 0.18);
}
.message-tools button {
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    border-radius: 8px;
}
.to-newest {
    min-height: 40px;
    min-width: 16px;
    padding: 0 12px;
    border-radius: 999px;
    background-color: var(--popover-bg-color);
    color: var(--popover-fg-color);
    box-shadow: 0 0 0 1px alpha(currentColor, 0.1), 0 2px 8px rgba(0, 0, 0, 0.22);
}
.to-newest:hover {
    background-color: mix(var(--popover-bg-color), var(--popover-fg-color), 0.07);
}
.divider {
    margin: 18px 24px 6px 24px;
    font-size: 0.82em;
}
.divider.day > label {
    opacity: 0.6;
}
.divider.new {
    color: var(--accent-color);
    margin-top: 12px;
}
.divider.new separator {
    background-color: alpha(var(--accent-color), 0.5);
}
.dropping {
    background-color: alpha(var(--window-bg-color), 0.92);
}
/* The conversation list. */
.chat-row {
    padding: 8px 10px;
    border-radius: 12px;
}
/* Legible over the others. */
.chat-row.dragged {
    background: var(--sidebar-bg-color);
}
/* Where a chat goes that's being dragged. */
.chat-row.drop-above {
    box-shadow: inset 0 2px var(--accent-color);
}
.chat-row.drop-below {
    box-shadow: inset 0 -2px var(--accent-color);
}
.chat-title {
    font-weight: 500;
}
.chat-time {
    font-size: 0.8em;
    opacity: 0.55;
}
.chat-preview {
    font-size: 0.9em;
    opacity: 0.62;
}
.chat-preview.accent {
    color: var(--accent-color);
    opacity: 1;
}
.chat-preview.draft {
    opacity: 0.9;
}
.chat-before {
    font-size: 0.9em;
    color: var(--error-color);
}
.unread .chat-title {
    font-weight: 600;
}
.unread .chat-preview {
    opacity: 0.9;
}
.unread .chat-time {
    color: var(--accent-color);
    opacity: 1;
}
button.join-call {
    min-height: 0;
    padding: 1px 9px;
    border-radius: 999px;
    font-size: 0.8em;
    background-color: #26a269;
    color: white;
}
button.join-call:hover {
    background-color: #2eb97a;
}
.in-call {
    color: #26a269;
}
/* GTK's own drawing (4.24) can leave a row of the last chat's name behind
   when another takes its place. Every other chat has this shade, which can't
   be seen, but gets the whole button drawn anew. */
button.title-button.odd:not(:hover):not(:active) {
    background-color: alpha(currentColor, 0.005);
}
headerbar.narrow > windowhandle > box > box.start,
headerbar.narrow > windowhandle > box > box.end {
    border-spacing: 2px;
}
headerbar.narrow button.title-button {
    padding: 4px 6px;
}
button.title-button {
    padding: 4px 12px;
    border-radius: 10px;
    font-weight: normal;
}
.title-button .name {
    font-weight: 600;
}
.title-button .detail {
    font-size: 0.82em;
    opacity: 0.6;
}
row.button label {
    font-weight: 500;
}
.composer undershoot,
.composer overshoot {
    background: none;
    box-shadow: none;
}
.details-name {
    font-size: 1.4em;
    font-weight: 600;
}
.people-picker {
    border-radius: 12px;
}
.empty-page > scrolledwindow > viewport > box > clamp > box > .icon {
    -gtk-icon-size: 96px;
}
.empty-page .title,
.compact .title {
    font-weight: 600;
}
.keycap {
    min-width: 14px;
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 0.85em;
    background-color: alpha(currentColor, 0.08);
    box-shadow: inset 0 -1px alpha(currentColor, 0.18);
}
/* Voice messages, files and calls: a quiet box around what belongs together. */
.card-line {
    padding: 8px 12px;
    margin: 3px 0;
    border-radius: 12px;
    background-color: alpha(currentColor, 0.06);
}
.file-icon {
    min-width: 36px;
    min-height: 36px;
    border-radius: 9px;
    background-color: alpha(var(--accent-bg-color), 0.18);
    color: var(--accent-color);
}
.voice-play {
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
}
button.speed {
    min-height: 0;
    min-width: 26px;
    padding: 1px 9px;
    border-radius: 999px;
    font-size: 0.8em;
}
.photo {
    border-radius: 12px;
}
.video-start:disabled {
    filter: none;
}
.photo.coming {
    background-color: alpha(currentColor, 0.06);
}
.album {
    border-radius: 12px;
    background-color: alpha(currentColor, 0.05);
}
.message:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: -2px;
}
.message.found {
    background-color: alpha(var(--accent-bg-color), 0.25);
}
@keyframes arriving {
    from { opacity: 0; transform: translateY(12px); }
}
@keyframes appearing {
    from { opacity: 0; }
}
.arriving {
    animation: arriving 200ms ease-out;
}
.meta.appearing {
    animation: appearing 300ms ease-out;
}
.message.selected {
    background-color: alpha(var(--accent-bg-color), 0.25);
}
.link-card {
    border-radius: 12px;
    background-color: alpha(currentColor, 0.06);
    padding: 10px 12px;
}
.link-card .title {
    font-weight: 600;
}
.video {
    border-radius: 12px;
    background-color: black;
}
button.video-start {
    min-width: 48px;
    min-height: 48px;
}
.video-window {
    background-color: black;
}
.message-heading {
    padding-bottom: 2px;
}
.message-heading .sender {
    font-weight: 600;
}
.message-heading .sender.mine {
    color: var(--accent-color);
}
.meta {
    font-size: 0.8em;
    opacity: 0.65;
}
button.again {
    min-height: 0;
    padding: 1px 6px;
    font-size: 0.8em;
    color: var(--accent-color);
}
.meta.error {
    color: var(--error-color);
    opacity: 1;
}
.notice {
    font-size: 0.85em;
}
button.quote-button {
    padding: 0;
    min-height: 0;
    font-weight: normal;
}
.message .quote {
    border-left: 3px solid alpha(var(--accent-color), 0.7);
    border-radius: 3px;
    padding: 1px 0 1px 10px;
    margin: 2px 0 2px 0;
    opacity: 0.8;
    font-size: 0.9em;
}
.message .quote .sender {
    font-weight: 600;
}
.square {
    border-radius: 6px;
    background-color: alpha(currentColor, 0.08);
}
button.reaction {
    padding: 1px 9px;
    min-height: 24px;
    border-radius: 999px;
    font-weight: normal;
    background-color: alpha(currentColor, 0.07);
}
button.reaction:hover {
    background-color: alpha(currentColor, 0.13);
}
button.reaction.mine {
    background-color: alpha(var(--accent-bg-color), 0.25);
    box-shadow: inset 0 0 0 1px alpha(var(--accent-color), 0.6);
}
.common-reactions button {
    min-width: 36px;
    min-height: 36px;
    padding: 0;
    border-radius: 999px;
}
.common-reactions button label {
    font-size: 1.5em;
    font-weight: normal;
}
.common-reactions button.mine {
    background-color: alpha(var(--accent-bg-color), 0.25);
}
.recording-dot {
    color: var(--error-color);
}
/* Over the chat while a call goes on. */
.call-bar {
    margin: 0 8px 8px 8px;
    padding: 4px;
    border-radius: 999px;
    background-color: #26a269;
    color: white;
}
.call-bar button {
    min-height: 32px;
    min-width: 32px;
    padding: 0;
    color: white;
}
.call-bar > button:first-child {
    padding: 0 12px;
    border-radius: 999px;
}
/* The chat: what conversation.rs and conversation/ add. */
.offered-emoji {
    font-size: 1.25em;
}
/* The end of the chat's section. */
.typing {
    font-size: 0.85em;
    padding: 1px 10px;
    border-radius: 999px;
    background-color: var(--window-bg-color);
    color: alpha(var(--window-fg-color), 0.65);
}
.replying {
    font-size: 0.9em;
    padding: 6px 6px 6px 14px;
    border-radius: 14px;
    background-color: alpha(currentColor, 0.06);
}
.unread-badge.quiet,
.unread-dot.quiet {
    background-color: alpha(currentColor, 0.18);
    color: inherit;
}
.unread-dot {
    background-color: var(--accent-bg-color);
    border-radius: 999px;
    min-width: 12px;
    min-height: 12px;
    margin-right: 3px;
}
.unread-badge {
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
    border-radius: 999px;
    padding: 1px 6px;
    min-width: 8px;
    font-size: 0.78em;
    font-weight: 600;
}
/* Everything you write with, in one box. */
.composer {
    border-radius: 22px;
    background-color: alpha(currentColor, 0.08);
    padding: 4px;
}
.composer:focus-within {
    box-shadow: inset 0 0 0 1px alpha(var(--accent-color), 0.5);
}
.composer button {
    min-width: 36px;
    min-height: 36px;
    padding: 0;
}
.composer textview {
    background: none;
}
.composer-hint {
    opacity: 0.5;
}
/* Around the box a message is edited in. */
.composer-frame {
    border-radius: 14px;
    background-color: alpha(currentColor, 0.1);
    padding: 7px 12px;
}
.editing {
    margin: 2px 0 4px 0;
}
.picked {
    border-radius: 10px;
    background-color: alpha(currentColor, 0.1);
}
.composer-frame textview {
    background: none;
}
.share-preview {
    border-radius: 8px;
    background-color: alpha(currentColor, 0.08);
}
.mirrored {
    transform: scaleX(-1);
}
/* Dark whatever the rest is, as pictures look best. */
.call-window {
    background-color: #131417;
    color: white;
}
.call-window headerbar {
    background: none;
    box-shadow: none;
    color: white;
}
.call-window > .bottom-bar,
.call-window > .top-bar {
    background: none;
    box-shadow: none;
}
.call-stage {
    margin: 0 8px;
}
.call-tile {
    border-radius: 14px;
    background-color: #23252b;
    color: white;
    transition: outline-color 150ms;
    outline: 3px solid transparent;
    outline-offset: -3px;
}
/* The one in the corner stands out from the one it's on. */
.call-tile.floating {
    background-color: #363942;
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.5);
}
.call-tile.speaking {
    outline-color: #33d17a;
}
/* A frame round nearly the whole window would be a bit much. */
.call-tile.large.speaking {
    outline-color: transparent;
}
.call-tile.large.speaking .call-name {
    background-color: #26a269;
}
.call-picture.video {
    background-color: #0a0b0c;
}
.call-window:focus {
    outline: none;
}
.call-tile avatar {
    transition: box-shadow 150ms;
}
.call-tile.speaking avatar {
    box-shadow: 0 0 0 5px alpha(#33d17a, 0.45);
}
/* One person's camera or screen on the whole window. */
.call-full {
    background-color: black;
}
.call-full .call-stage {
    margin: 0;
}
.call-full .call-tile {
    border-radius: 0;
    background-color: black;
    outline-color: transparent;
}
.call-ringing {
    border-radius: 9999px;
    animation: call-ringing 2s ease-out infinite;
}
@keyframes call-ringing {
    from { box-shadow: 0 0 0 0 alpha(#33d17a, 0.55); }
    70% { box-shadow: 0 0 0 26px alpha(#33d17a, 0); }
    to { box-shadow: 0 0 0 26px alpha(#33d17a, 0); }
}
.call-status {
    margin: 12px;
    padding: 6px 14px;
    border-radius: 999px;
    background-color: rgba(0, 0, 0, 0.7);
    color: #f8e45c;
}
.call-status > button {
    margin-right: -6px;
    border-radius: 999px;
    background-color: rgba(255, 255, 255, 0.16);
    color: white;
}
.call-status > button:hover {
    background-color: rgba(255, 255, 255, 0.26);
}
.call-name {
    margin: 8px;
    padding: 2px 8px;
    border-radius: 6px;
    background-color: rgba(0, 0, 0, 0.55);
    color: white;
}
.call-tile.small .call-name {
    margin: 5px;
    padding: 1px 6px;
    font-size: 0.85em;
}
.call-connection {
    color: #f8e45c;
}
.call-warning {
    margin: 8px;
    padding: 2px 8px;
    border-radius: 6px;
    background-color: var(--error-bg-color);
    color: var(--error-fg-color);
}
.call-tools {
    opacity: 0;
    transition: opacity 150ms;
}
.call-tile:hover .call-tools,
.call-tools:focus-within {
    opacity: 1;
}
.idle .call-tile .call-tools {
    opacity: 0;
}
.call-tool,
.call-volume > button {
    min-width: 34px;
    min-height: 34px;
    padding: 0;
    border-radius: 9999px;
    background: none;
    background-color: rgba(0, 0, 0, 0.6);
    color: white;
}
.call-tool:hover,
.call-volume > button:hover,
.call-volume > button:checked {
    background-color: rgba(0, 0, 0, 0.85);
}
.call-tile.small .call-tool,
.call-tile.small .call-volume > button {
    min-width: 28px;
    min-height: 28px;
}
.call-controls.osd {
    padding: 10px 18px;
    border-radius: 24px;
    background-color: rgba(20, 21, 24, 0.85);
}
.call-control {
    min-width: 50px;
    min-height: 50px;
    padding: 0;
    background-color: rgba(255, 255, 255, 0.13);
    color: white;
}
.call-control:hover {
    background-color: rgba(255, 255, 255, 0.2);
}
/* What others can see of you: lit while they can. */
.call-control.shows:checked {
    background-color: white;
    color: #131417;
}
/* Nobody hears you, or you hear nobody: not to be missed. */
.call-control.hears:not(:checked),
.call-control.deafen:checked {
    background-color: #f66151;
    color: #2b0906;
}
.call-more {
    min-width: 22px;
    min-height: 28px;
    padding: 0;
    margin-bottom: 20px;
    color: white;
}
.call-caption {
    font-size: 0.8em;
    opacity: 0.75;
}
button.hang-up {
    background-color: #e01b24;
    color: white;
}
button.hang-up:hover {
    background-color: #ed333b;
}
button.answer {
    background-color: #26a269;
    color: white;
}
button.answer:hover {
    background-color: #2ec27e;
}
.call-answer {
    min-width: 64px;
    min-height: 64px;
    -gtk-icon-size: 26px;
}
button.small {
    padding: 2px 12px;
    min-height: 24px;
}
.link-code {
    font-family: monospace;
}
entry.link-entry {
    font-family: monospace;
    font-size: 1.4em;
    padding: 8px 12px;
}
/* Over the message box, rather than on what's being typed. */
toastoverlay.over-composer > toast {
    margin-bottom: 76px;
}
toastoverlay.over-call > toast {
    margin-bottom: 104px;
}
/* Headings in the list of chats, while searching. */
.list-heading {
    margin: 10px 18px 2px 18px;
    font-size: 0.85em;
    font-weight: 600;
    opacity: 0.65;
}
/* Finding a message in the open chat. */
.finding {
    padding: 4px 12px 8px 12px;
}
.mentions > contents {
    padding: 4px;
}
.picker > row {
    border-radius: 10px;
}
.picker row.activatable {
    padding: 2px 4px;
}
/* In the composer's place: a request to accept, or that it's over. */
.request {
    margin: 12px;
    padding: 20px;
    border-radius: 18px;
    background-color: alpha(currentColor, 0.06);
}
.left-note {
    margin: 14px;
}
.call-card {
    padding: 9px 14px;
}
button.file-open {
    padding: 0;
    font-weight: normal;
    background: none;
}
.file-card button.circular {
    margin-left: 8px;
}
.album-count {
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 0.8em;
}
/* Photos and files in a conversation's details. */
button.tile {
    padding: 0;
    border-radius: 8px;
    background-color: alpha(currentColor, 0.08);
}
button.tile:hover {
    filter: brightness(1.08);
}
.tile-mark {
    padding: 2px 6px;
    border-radius: 999px;
    font-size: 0.75em;
}
button.quick,
.quick > button {
    padding: 10px 6px;
    border-radius: 14px;
    font-weight: normal;
}
button.picture-button {
    padding: 4px;
}
.picture-badge {
    padding: 7px;
    border-radius: 999px;
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
    box-shadow: 0 0 0 3px var(--dialog-bg-color);
}
.round-icon {
    min-width: 36px;
    min-height: 36px;
    border-radius: 999px;
    background-color: alpha(var(--accent-bg-color), 0.18);
    color: var(--accent-color);
}
row.danger {
    color: var(--error-color);
}
.safety-number {
    font-size: 1.3em;
    line-height: 1.5;
}
/* Photos and videos on the whole screen. */
.viewer {
    color: white;
}
.viewer-top {
    padding: 12px 12px 36px 16px;
    background-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.7), rgba(0, 0, 0, 0));
}
.viewer-caption {
    margin: 24px;
    padding: 8px 16px;
    border-radius: 14px;
    background-color: rgba(0, 0, 0, 0.6);
}
button.viewer-step {
    margin: 16px;
    min-width: 44px;
    min-height: 44px;
}
.video-controls {
    margin: 24px;
    padding: 4px 10px;
    min-width: 420px;
    border-radius: 999px;
}
"#;

pub fn load() {
    let provider = gtk::CssProvider::new();
    #[cfg(windows)]
    let css = &bigger(&CSS.replace("font-family: monospace", "font-family: Consolas, monospace"), zoom());
    #[cfg(not(windows))]
    let css = CSS;
    provider.load_from_string(css);
    if let Some(display) = gdk::Display::default() {
        #[cfg(windows)]
        if zoom() > 1.0 {
            enlarge_libadwaita(&display);
        }
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        icons(&display);
        #[cfg(windows)]
        window_buttons(&display);
    }
}

/// The window's buttons as Windows 11 has them: flat, side by side, up to the
/// corner, with thin shapes, and Close red under the pointer.
#[cfg(windows)]
const WINDOW_BUTTONS: &str = r#"
windowcontrols.end {
    border-spacing: 0;
    /* The room around everything in a title bar. */
    margin: -6px -7px -7px 0;
}
windowcontrols > button {
    min-width: 46px;
    min-height: 47px;
    padding: 0;
    border-radius: 0;
}
windowcontrols > button.image-button:hover {
    background: alpha(currentColor, 0.1);
}
windowcontrols > button.image-button:active {
    background: alpha(currentColor, 0.06);
}
windowcontrols > button.image-button.close:hover {
    background: #c42b1c;
    color: white;
}
windowcontrols > button.image-button.close:active {
    background: alpha(#c42b1c, 0.9);
    color: rgba(255, 255, 255, 0.7);
}
windowcontrols > button > image,
windowcontrols > button:hover > image,
windowcontrols > button:active > image {
    margin: MIDDLE;
    padding: 0;
    border-radius: 0;
    box-shadow: none;
    background-color: transparent;
    background-repeat: no-repeat;
    background-position: center;
    background-size: 10px 10px;
    -gtk-icon-size: 10px;
    -gtk-icon-filter: opacity(0);
}
windowcontrols > button.minimize > image {
    background-image: -gtk-recolor(url("ICONS/windows-minimize-symbolic.svg"));
}
windowcontrols > button.maximize > image {
    background-image: -gtk-recolor(url("ICONS/windows-maximize-symbolic.svg"));
}
window.maximized windowcontrols > button.maximize > image {
    background-image: -gtk-recolor(url("ICONS/windows-restore-symbolic.svg"));
}
windowcontrols > button.close > image {
    background-image: -gtk-recolor(url("ICONS/windows-close-symbolic.svg"));
}
window.csd:not(.maximized):not(.fullscreen) {
    --window-radius: RADIUS;
}
/* Windows rounds it off. */
window.windows-frame.csd:not(.maximized):not(.fullscreen),
window.windows-frame {
    --window-radius: 0px;
}
"#;

#[cfg(windows)]
fn window_buttons(display: &gdk::Display) {
    use gtk::{gio, prelude::FileExt};

    // Between two pixels, the shapes' lines would blur.
    let (width, height, shape) = (px(46), px(47), px(10));
    let middle = format!("0 {}px {}px 0", (width - shape) % 2, (height - shape) % 2);
    let css = bigger(WINDOW_BUTTONS, zoom())
        .replace("ICONS", &gio::File::for_path(icon_dir()).uri())
        .replace("RADIUS", &format!("{}px", if windows_11() { px(8) } else { 0 }))
        .replace("MIDDLE", &middle);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    gtk::style_context_add_provider_for_display(display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

/// Windows 10 has no round corners.
#[cfg(windows)]
fn windows_11() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (key, name) = (wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), wide("CurrentBuildNumber"));
    let mut build = [0u16; 16];
    let mut size = size_of_val(&build) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            build.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let build = String::from_utf16_lossy(&build);
    status == 0 && build.trim_end_matches('\0').parse().is_ok_and(|build: u32| build >= 22000)
}

/// Icons the theme lacks, kept in the program and written out where GTK
/// looks for them, so they take the theme's colours like its own.
const ICONS: &[(&str, &str)] = &[
    ("headphones-disabled-symbolic.svg", include_str!("../data/icons/headphones-disabled-symbolic.svg")),
    ("send-message-symbolic.svg", include_str!("../data/icons/send-message-symbolic.svg")),
    ("reaction-add-symbolic.svg", include_str!("../data/icons/reaction-add-symbolic.svg")),
    ("tether-logo.svg", include_str!("../data/tether.svg")),
    #[cfg(windows)]
    ("windows-minimize-symbolic.svg", include_str!("../data/icons/windows-minimize-symbolic.svg")),
    #[cfg(windows)]
    ("windows-maximize-symbolic.svg", include_str!("../data/icons/windows-maximize-symbolic.svg")),
    #[cfg(windows)]
    ("windows-restore-symbolic.svg", include_str!("../data/icons/windows-restore-symbolic.svg")),
    #[cfg(windows)]
    ("windows-close-symbolic.svg", include_str!("../data/icons/windows-close-symbolic.svg")),
];

fn icon_dir() -> std::path::PathBuf {
    glib::user_cache_dir().join("tether").join("icons")
}

fn icons(display: &gdk::Display) {
    // The program is drawn for Adwaita's icons. Another desktop's own (KDE's
    // Breeze) have other shapes under the same names, or lack some.
    gtk::Settings::for_display(display).set_gtk_icon_theme_name(Some("Adwaita"));
    let dir = icon_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, svg) in ICONS {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) && std::fs::write(&path, svg).is_err() {
            tracing::warn!("couldn't write the icon {name}");
        }
    }
    gtk::IconTheme::for_display(display).add_search_path(&dir);
}
