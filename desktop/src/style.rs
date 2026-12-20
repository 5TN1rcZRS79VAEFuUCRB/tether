use gtk::{gdk, glib};

const CSS: &str = r#"
.message {
    padding: 2px 16px;
}
.message:hover {
    background-color: alpha(currentColor, 0.04);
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
    border-left: 3px solid var(--accent-color);
    border-radius: 6px;
    background-color: alpha(currentColor, 0.06);
    padding: 8px 12px;
}
.link-card .title {
    font-weight: bold;
}
.video {
    border-radius: 8px;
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
    font-weight: bold;
}
.message-heading .sender.mine {
    color: var(--accent-color);
}
.meta {
    font-size: 0.8em;
    opacity: 0.65;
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
    border-left: 3px solid alpha(currentColor, 0.4);
    padding: 1px 0 1px 8px;
    margin: 2px 0 2px 0;
    opacity: 0.8;
    font-size: 0.9em;
}
.message .quote .sender {
    font-weight: bold;
}
button.reaction {
    padding: 0 8px;
    min-height: 22px;
    border-radius: 8px;
    background-color: alpha(currentColor, 0.08);
}
button.reaction.mine {
    background-color: alpha(var(--accent-bg-color), 0.35);
}
.recording-dot {
    color: var(--error-color);
}
.call-banner > revealer > widget {
    background-color: var(--success-bg-color);
    color: var(--success-fg-color);
}
.typing {
    font-size: 0.85em;
}
.replying {
    font-size: 0.9em;
}
.unread-badge {
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
    border-radius: 999px;
    padding: 0 7px;
    font-size: 0.8em;
    font-weight: bold;
}
.request-pill {
    background-color: alpha(var(--warning-color), 0.2);
    border-radius: 999px;
    padding: 0 7px;
    font-size: 0.8em;
}
.composer-frame {
    border-radius: 18px;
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
.composer-frame .composer-emoji {
    margin: -6px -8px -6px 4px;
    min-width: 32px;
    min-height: 32px;
    padding: 0;
}
.share-preview {
    border-radius: 8px;
    background-color: alpha(currentColor, 0.08);
}
.mirrored {
    transform: scaleX(-1);
}
.call-tile {
    border-radius: 12px;
    background-color: alpha(currentColor, 0.08);
}
/* One person's camera or screen on the whole window. */
.call-full {
    background-color: black;
}
.call-full .call-tile {
    border-radius: 0;
    background-color: black;
}
.call-tile.speaking {
    outline: 3px solid var(--accent-color);
    outline-offset: -3px;
}
.call-name {
    margin: 8px;
    padding: 2px 8px;
    border-radius: 6px;
    background-color: rgba(0, 0, 0, 0.55);
    color: white;
}
.call-warning {
    margin: 8px;
    padding: 2px 8px;
    border-radius: 6px;
    background-color: var(--error-bg-color);
    color: var(--error-fg-color);
}
.call-volume > button {
    min-width: 32px;
    min-height: 32px;
    padding: 0;
    border-radius: 9999px;
    background-color: rgba(0, 0, 0, 0.55);
    color: white;
}
.call-volume > button:hover,
.call-volume > button:checked {
    background-color: rgba(0, 0, 0, 0.75);
}
.call-control {
    min-width: 52px;
    min-height: 52px;
}
button.small {
    padding: 2px 12px;
    min-height: 24px;
}
.link-code {
    font-family: monospace;
}
"#;

pub fn load() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        icons(&display);
    }
}

/// Icons the theme lacks, kept in the program and written out where GTK
/// looks for them, so they take the theme's colours like its own.
const ICONS: &[(&str, &str)] =
    &[("headphones-disabled-symbolic.svg", include_str!("../data/icons/headphones-disabled-symbolic.svg"))];

fn icons(display: &gdk::Display) {
    // The program is drawn for Adwaita's icons. Another desktop's own (KDE's
    // Breeze) have other shapes under the same names, or lack some.
    gtk::Settings::for_display(display).set_gtk_icon_theme_name(Some("Adwaita"));
    let dir = glib::user_cache_dir().join("tether").join("icons");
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
