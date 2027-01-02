// The icons in the desktop app: Lucide's (ISC, https://lucide.dev), under the names GTK and Adwaita know them by.
// `node make.mjs LUCIDE/icons` writes desktop/data/icons.txt: a name, the shape for 16 pixels (heavier lines) and the
// shape for anything larger, a line each. Lucide draws with lines; GTK fills symbolic icons, so the lines become shapes.
import fs from "node:fs";
import { flat, read } from "./lucide.mjs";

const from = process.argv[2];
const icons = {
  // Calls
  "call-start": "phone", "call-stop": "phone-off", "call-missed": "phone-missed", "phone": "smartphone",
  "camera-web": "video", "camera-disabled": "video-off", "camera-photo": "camera",
  "video-display": "monitor-up", "screen-shared": "monitor-x", "computer": "monitor", "focus-windows": "app-window",
  "audio-input-microphone": "mic", "microphone-disabled": "mic-off", "audio-headphones": "headphones", "headphones-disabled": "headphone-off",
  "audio-volume-high": "volume-2", "audio-volume-medium": "volume-1", "audio-volume-low": "volume", "audio-volume-muted": "volume-x",
  // Chats
  "chat-message-new": "square-pen", "list-add": "plus", "list-remove": "minus", "mail-attachment": "plus", "face-smile": "smile",
  "reaction-add": "smile-plus", "mail-reply-sender": "reply", "mail-forward": "forward", "send-message": "arrow-up",
  "mail-unread": "message-square", "view-pin": "pin", "system-users": "users-round", "contact-new": "user-round-plus", "avatar-default": "user-round",
  "notifications": "bell", "notifications-disabled": "bell-off", "preferences-system-notifications": "bell", "bell-ringing": "bell-ring",
  "insert-link": "link", "document-edit": "pencil", "edit-copy": "copy", "user-trash": "trash-2", "document-save": "download",
  "action-unavailable": "ban", "system-log-out": "log-out", "security-high": "shield-check", "dialog-password": "lock-keyhole",
  "open-menu": "settings-2", "view-more": "ellipsis-vertical", "view-more-horizontal": "ellipsis", "edit-find": "search", "sidebar-show-right": "panel-right",
  // Files
  "text-x-generic": "file-text", "image-x-generic": "image", "video-x-generic": "film", "audio-x-generic": "music", "folder-pictures": "images",
  "media-playback-start": ["play", "fill"], "media-playback-pause": ["pause", "fill"],
  // Everywhere, GTK's own parts too
  "go-next": "chevron-right", "go-previous": "arrow-left", "go-up": "arrow-up", "go-down": "arrow-down", "go-bottom": "arrow-down",
  "pan-down": "chevron-down", "pan-up": "chevron-up", "pan-end": "chevron-right", "pan-start": "chevron-left",
  "object-select": "check", "edit-clear": "x", "window-new": "square-arrow-out-up-right", "adw-external-link": "external-link",
  "window-close": "x", "window-minimize": "minus", "window-maximize": "square", "window-restore": "copy",
  "view-fullscreen": "maximize-2", "view-restore": "minimize-2", "view-grid": "layout-grid", "view-reveal": "eye", "view-conceal": "eye-off",
  "dialog-warning": "triangle-alert", "dialog-error": "circle-alert", "dialog-information": "info", "dialog-question": "circle-question-mark",
  "value-increase": "plus", "value-decrease": "minus", "document-open": "folder-open", "folder": "folder",
  "applications-graphics": "palette",
  "system-search": "search", "channel-secure": "lock-keyhole", "globe": "globe", "adw-avatar-default": "user-round", "caps-lock": "arrow-big-up",
  "info-outline": "info", "edit-delete": "trash-2", "edit-undo": "undo-2", "edit-redo": "redo-2",
  "emoji-recent": "clock", "emoji-people": "smile", "emoji-body": "hand", "emoji-nature": "leaf", "emoji-food": "utensils",
  "emoji-activities": "volleyball", "emoji-travel": "car", "emoji-objects": "lightbulb", "emoji-symbols": "hash", "emoji-flags": "flag",
  "emoji-own": "sticker",
};

// ---- Each piece as a shape as wide as the line, with round ends. Together, filled, they are the line.

const f = (value) => String(Math.round(value * 100) / 100).replace(/^(-?)0\./, "$1.");
const point = ([x, y]) => `${f(x)} ${f(y)}`;

const around = (piece, half) => {
  const { a, b, r, c, large, sweep } = piece;
  if (r === undefined) {
    const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
    const n = length ? [(b[1] - a[1]) / length * half, -(b[0] - a[0]) / length * half] : [0, -half];
    const beside = (at, sign) => point([at[0] + n[0] * sign, at[1] + n[1] * sign]);
    const end = `A${f(half)} ${f(half)} 0 0 1 `;
    return `M${beside(a, 1)}L${beside(b, 1)}${end}${beside(b, -1)}L${beside(a, -1)}${end}${beside(a, 1)}Z`;
  }
  if (r <= half * 1.05) {
    // Too tight for an inner edge: a few straight ones.
    const from = Math.atan2(a[1] - c[1], a[0] - c[0]);
    let turn = Math.atan2(b[1] - c[1], b[0] - c[0]) - from;
    if (sweep && turn < 0) turn += 2 * Math.PI;
    if (!sweep && turn > 0) turn -= 2 * Math.PI;
    const on = (u) => [c[0] + r * Math.cos(from + turn * u), c[1] + r * Math.sin(from + turn * u)];
    return flat(a, b, on, Math.max(2, Math.ceil(Math.abs(turn) / 0.6))).map((part) => around(part, half)).join("");
  }
  const beside = (at, by) => point([c[0] + (at[0] - c[0]) * (r + by) / r, c[1] + (at[1] - c[1]) * (r + by) / r]);
  // The same way round as the straight ones: along the left of the way, back on the right.
  const [left, right] = sweep ? [half, -half] : [-half, half];
  const end = `A${f(half)} ${f(half)} 0 0 1 `;
  const along = (by, way) => `A${f(r + by)} ${f(r + by)} 0 ${large} ${way} `;
  return `M${beside(a, left)}${along(left, sweep)}${beside(b, left)}${end}${beside(b, right)}${along(right, 1 - sweep)}${beside(a, right)}${end}${beside(a, left)}Z`;
};

const shape = (name, width, filled) => {
  return read(from, name)
    .map((part) => (filled && part.closed ? part.pieces.map((piece) => (piece.r === undefined ? `L${point(piece.b)}` : `A${f(piece.r)} ${f(piece.r)} 0 ${piece.large} ${piece.sweep} ${point(piece.b)}`)).join("").replace(/^/, `M${point(part.pieces[0].a)}`) + "Z" : "") + part.pieces.map((piece) => around(piece, width / 2)).join(""))
    .join("");
};

const lines = Object.entries(icons).map(([name, icon]) => {
  const [shapeName, filled] = [icon].flat();
  return [`${name}-symbolic`, shape(shapeName, 2.25, filled), shape(shapeName, 1.85, filled)].join("\t");
});
fs.writeFileSync(new URL("../../desktop/data/icons.txt", import.meta.url), lines.sort().join("\n") + "\n");
console.log(`${lines.length} icons`);
