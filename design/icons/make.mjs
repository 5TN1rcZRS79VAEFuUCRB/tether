// The icons in the desktop app: Lucide's (ISC, https://lucide.dev), under the names GTK and Adwaita know them by.
// `node make.mjs LUCIDE/icons` writes desktop/data/icons.txt: a name, the shape for 16 pixels (heavier lines) and the
// shape for anything larger, a line each. Lucide draws with lines; GTK fills symbolic icons, so the lines become shapes.
import fs from "node:fs";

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
  "notifications": "bell", "notifications-disabled": "bell-off", "preferences-system-notifications": "bell",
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
  "view-fullscreen": "maximize-2", "view-restore": "minimize-2", "view-reveal": "eye", "view-conceal": "eye-off",
  "dialog-warning": "triangle-alert", "dialog-error": "circle-alert", "dialog-information": "info", "dialog-question": "circle-question-mark",
  "value-increase": "plus", "value-decrease": "minus", "document-open": "folder-open", "folder": "folder",
  "applications-graphics": "palette",
  "system-search": "search", "channel-secure": "lock-keyhole", "adw-avatar-default": "user-round", "caps-lock": "arrow-big-up",
  "info-outline": "info", "edit-delete": "trash-2", "edit-undo": "undo-2", "edit-redo": "redo-2",
  "emoji-recent": "clock", "emoji-people": "smile", "emoji-body": "hand", "emoji-nature": "leaf", "emoji-food": "utensils",
  "emoji-activities": "volleyball", "emoji-travel": "car", "emoji-objects": "lightbulb", "emoji-symbols": "hash", "emoji-flags": "flag",
};

// ---- What Lucide draws, as pieces: straight lines and parts of circles.

const numbers = (text) => {
  // In an arc, the two flags may stand right against what follows.
  const found = [];
  const commands = [...text.matchAll(/([a-zA-Z])([^a-zA-Z]*)/g)];
  for (const [, command, rest] of commands) {
    const values = [];
    let left = rest;
    while ((left = left.replace(/^[\s,]+/, ""))) {
      const flag = command.toLowerCase() === "a" && [3, 4].includes(values.length % 7);
      const match = left.match(flag ? /^[01]/ : /^[-+]?(\d*\.\d+|\d+\.?)(e[-+]?\d+)?/i);
      if (!match) throw new Error(`can't read ${left} in ${text}`);
      values.push(Number(match[0]));
      left = left.slice(match[0].length);
    }
    found.push([command, values]);
  }
  return found;
};

const line = (a, b) => ({ a, b });

// An arc from a to b as SVG has it, with its middle.
const arc = (a, b, r, large, sweep) => {
  const [dx, dy] = [(a[0] - b[0]) / 2, (a[1] - b[1]) / 2];
  const half = Math.hypot(dx, dy);
  r = Math.max(r, half);
  const up = Math.sqrt(Math.max(0, r * r - half * half)) / half * (large === sweep ? -1 : 1);
  const c = [(a[0] + b[0]) / 2 + up * dy, (a[1] + b[1]) / 2 - up * dx];
  return { a, b, r, c, large, sweep };
};

const flat = (a, b, at, steps) => {
  const pieces = [];
  let before = a;
  for (let step = 1; step <= steps; step++) {
    const next = step === steps ? b : at(step / steps);
    pieces.push(line(before, next));
    before = next;
  }
  return pieces;
};

// Part of an ellipse: a circle that's pressed, as a few straight lines.
const oval = (a, b, [rx, ry, , large, sweep]) => {
  const press = ry / rx;
  const { r, c } = arc([a[0], a[1] / press], [b[0], b[1] / press], rx, large, sweep);
  const angle = (at) => Math.atan2(at[1] / press - c[1], at[0] - c[0]);
  let turn = angle(b) - angle(a);
  if (sweep && turn < 0) turn += 2 * Math.PI;
  if (!sweep && turn > 0) turn -= 2 * Math.PI;
  const on = (u) => [c[0] + r * Math.cos(angle(a) + turn * u), (c[1] + r * Math.sin(angle(a) + turn * u)) * press];
  return flat(a, b, on, Math.max(3, Math.ceil(Math.abs(turn) / 0.25)));
};

const path = (d) => {
  const pieces = [];
  let [at, start, bent] = [[0, 0], [0, 0], null];
  for (const [command, values] of numbers(d)) {
    const kind = command.toUpperCase();
    const relative = command !== kind;
    const count = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7, Z: 0 }[kind];
    const to = (x, y) => (relative ? [at[0] + x, at[1] + y] : [x, y]);
    if (kind === "Z") {
      if (Math.hypot(at[0] - start[0], at[1] - start[1]) > 1e-6) pieces.push(line(at, start));
      [at, bent] = [start, null];
      continue;
    }
    for (let i = 0; i < values.length; i += count) {
      const v = values.slice(i, i + count);
      let next;
      let bend = null;
      if (kind === "M" && i === 0) {
        [at, start] = [to(...v), to(...v)];
        bent = null;
        continue;
      }
      if (kind === "M" || kind === "L") next = to(...v);
      if (kind === "H") next = [relative ? at[0] + v[0] : v[0], at[1]];
      if (kind === "V") next = [at[0], relative ? at[1] + v[0] : v[0]];
      if (kind === "A") {
        next = to(v[5], v[6]);
        if (Math.hypot(next[0] - at[0], next[1] - at[1]) > 1e-6) {
          if (Math.abs(v[0] - v[1]) > 1e-6) pieces.push(...oval(at, next, v));
          else pieces.push(arc(at, next, v[0], v[3], v[4]));
        }
      } else if ("CSQT".includes(kind)) {
        let [one, two] = [];
        const mirrored = bent ? [2 * at[0] - bent[0], 2 * at[1] - bent[1]] : at;
        if (kind === "C") [one, two, next] = [to(v[0], v[1]), to(v[2], v[3]), to(v[4], v[5])];
        if (kind === "S") [one, two, next] = [mirrored, to(v[0], v[1]), to(v[2], v[3])];
        if (kind === "Q" || kind === "T") {
          const middle = kind === "Q" ? to(v[0], v[1]) : mirrored;
          next = kind === "Q" ? to(v[2], v[3]) : to(v[0], v[1]);
          const part = (end) => [end[0] + (middle[0] - end[0]) * 2 / 3, end[1] + (middle[1] - end[1]) * 2 / 3];
          [one, two, bend] = [part(at), part(next), middle];
        } else bend = two;
        const [p, q] = [at, next];
        const on = (u) => [0, 1].map((k) => (1 - u) ** 3 * p[k] + 3 * (1 - u) ** 2 * u * one[k] + 3 * (1 - u) * u * u * two[k] + u ** 3 * q[k]);
        pieces.push(...flat(p, q, on, Math.max(4, Math.ceil(Math.hypot(p[0] - q[0], p[1] - q[1]) * 1.6))));
      } else pieces.push(line(at, next));
      [at, bent] = [next, bend];
    }
  }
  return pieces;
};

const circle = (x, y, r) => [arc([x - r, y], [x + r, y], r, 0, 1), arc([x + r, y], [x - r, y], r, 0, 1)];

const drawn = (svg) => {
  const pieces = [];
  for (const [, kind, rest] of svg.replace(/^[\s\S]*?<svg[\s\S]*?>/, "").matchAll(/<(\w+)([^>]*?)\/?>/g)) {
    const has = Object.fromEntries([...rest.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, name, value]) => [name, value]));
    const number = (name) => Number(has[name] ?? 0);
    if (kind === "path") pieces.push({ closed: /z\s*$/i.test(has.d), pieces: path(has.d), d: has.d });
    else if (kind === "circle") pieces.push({ closed: true, pieces: circle(number("cx"), number("cy"), number("r")) });
    else if (kind === "line") pieces.push({ pieces: [line([number("x1"), number("y1")], [number("x2"), number("y2")])] });
    else if (kind === "polyline" || kind === "polygon") {
      const d = `M${has.points}${kind === "polygon" ? "Z" : ""}`;
      pieces.push({ closed: kind === "polygon", pieces: path(d), d });
    } else if (kind === "rect") {
      const [x, y, w, h] = ["x", "y", "width", "height"].map(number);
      const r = Number(has.rx ?? has.ry ?? 0);
      const d = `M${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w} ${y + r}V${y + h - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}H${x + r}A${r} ${r} 0 0 1 ${x} ${y + h - r}V${y + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z`;
      pieces.push({ closed: true, pieces: path(d), d });
    } else throw new Error(`<${kind}>`);
  }
  return pieces;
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
  const svg = fs.readFileSync(`${from}/${name}.svg`, "utf8").replace(/<!--[\s\S]*?-->/g, "");
  return drawn(svg)
    .map((part) => (filled && part.closed ? part.pieces.map((piece) => (piece.r === undefined ? `L${point(piece.b)}` : `A${f(piece.r)} ${f(piece.r)} 0 ${piece.large} ${piece.sweep} ${point(piece.b)}`)).join("").replace(/^/, `M${point(part.pieces[0].a)}`) + "Z" : "") + part.pieces.map((piece) => around(piece, width / 2)).join(""))
    .join("");
};

const lines = Object.entries(icons).map(([name, icon]) => {
  const [shapeName, filled] = [icon].flat();
  return [`${name}-symbolic`, shape(shapeName, 2.25, filled), shape(shapeName, 1.85, filled)].join("\t");
});
fs.writeFileSync(new URL("../../desktop/data/icons.txt", import.meta.url), lines.sort().join("\n") + "\n");
console.log(`${lines.length} icons`);
