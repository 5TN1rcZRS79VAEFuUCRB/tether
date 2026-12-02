use gtk::gdk;

const CSS: &str = r#"
.bubble {
    padding: 6px 12px;
    border-radius: 16px;
    background-color: var(--card-bg-color);
}
.bubble:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
}
.bubble.outgoing {
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
}
.bubble .meta {
    font-size: 0.75em;
    opacity: 0.7;
}
.bubble .sender {
    font-size: 0.85em;
    font-weight: bold;
}
.notice {
    font-size: 0.85em;
}
.bubble.found {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
}
button.quote-button {
    padding: 0;
    min-height: 0;
    font-weight: normal;
}
.bubble .quote {
    border-left: 3px solid currentColor;
    padding: 2px 0 2px 8px;
    margin: 2px 0 4px 0;
    opacity: 0.8;
    font-size: 0.9em;
}
button.reaction {
    padding: 0 8px;
    min-height: 24px;
    border-radius: 999px;
    background-color: var(--card-bg-color);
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
.composer-frame textview {
    background: none;
}
.call-tile {
    border-radius: 12px;
    background-color: alpha(currentColor, 0.08);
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
    }
}
