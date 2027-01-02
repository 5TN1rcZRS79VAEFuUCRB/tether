// The signs in the apps for phones: Lucide's (ISC, https://lucide.dev). `node signs.mjs LUCIDE/icons` writes
// - ios/Tether/Look/Signs.xcassets and Signs.swift, as Apple's own kind of symbol, so they go with the words beside them in
//   size and weight. Such a symbol is drawn three times, thin, regular and heavy, with the same points: iOS finds what's between.
// - look/Signs.kt in the Android app, where they're lines.
// The name as it's drawn (desktop/data/name.txt, by draw.mjs) goes with them.
import fs from "node:fs";
import { flat, read } from "./lucide.mjs";

const from = process.argv[2];
const signs = [
  // Calls
  "phone", "phone-off", "phone-missed", "phone-incoming", "video", "video-off", "switch-camera", "monitor-up", "monitor", "mic", "mic-off",
  "headphones", "headphone-off", "volume-2", "volume-1", "volume", "volume-x", "car", "bluetooth", "smartphone", "maximize-2", "minimize-2",
  // Chats
  "square-pen", "plus", "minus", "smile", "smile-plus", "reply", "forward", "arrow-up", "arrow-down", "arrow-left", "message-square",
  "message-square-dot", "message-square-check", "message-square-warning", "messages-square", "pin", "pin-off", "bell", "bell-off", "bell-ring",
  "link", "pencil", "copy", "trash-2", "download", "share", "ban", "clock", "check", "check-check", "text-select", "audio-lines", "search",
  // People and settings
  "users-round", "user-round-plus", "user-round-minus", "user-round", "log-out", "shield-check", "shield-alert", "lock-keyhole", "key-round",
  "settings-2", "palette", "sticker", "laptop", "tablet", "qr-code", "camera", "eye", "eye-off", "life-buoy", "external-link", "globe",
  // Files
  "file-text", "image", "images", "film", "music", "folder", ["play", "fill"], ["pause", "fill"],
  // Everywhere
  "ellipsis", "ellipsis-vertical", "chevron-right", "chevron-left", "chevron-down", "chevron-up", "x", "triangle-alert", "circle-alert", "info",
  "rotate-cw", "wifi-off", "panel-left", "undo-2",
];
// Android has a sign of its own for sharing, and says which device a call comes out of.
const ANDROID = [...signs.filter((sign) => sign !== "share"), "share-2", "headset"];
// These say where something is on the way through the app: they point the other way where people read from the right.
const TURNS = ["reply", "forward", "arrow-left", "log-out", "chevron-right", "chevron-left", "undo-2"];

// How thick the lines are, on Lucide's square of 24.
const WEIGHTS = { Ultralight: 0.9, Regular: 1.8, Black: 3 };
const HEAVY = WEIGHTS.Black / 2;
// Apple's sheet is for letters of 100 points: this makes the square 20 points wide where they're 17. (Small signs, which are what's drawn
// here, are 0.783 of the usual size.)
const UNIT = 20 / 24 / 17 * 100 * 0.783;
// The middle of a capital letter on the sheet, and of each drawing.
const MIDDLE = 111;
const MIDDLES = { Ultralight: 265, Regular: 465, Black: 665 };

const f = (value) => String(Math.round(value * 1000) / 1000);

/** A part of a circle as curves: always as many, however thick the line is. */
const curves = (c, r, from, turn) => {
  const count = Math.max(1, Math.ceil(Math.abs(turn) / (Math.PI / 2) - 1e-6));
  const step = turn / count;
  const reach = 4 / 3 * Math.tan(step / 4) * r;
  const parts = [];
  for (let at = 0; at < count; at++) {
    const [a, b] = [from + step * at, from + step * (at + 1)];
    const [p, q] = [[c[0] + r * Math.cos(a), c[1] + r * Math.sin(a)], [c[0] + r * Math.cos(b), c[1] + r * Math.sin(b)]];
    parts.push(["C", [p[0] - reach * Math.sin(a), p[1] + reach * Math.cos(a)], [q[0] + reach * Math.sin(b), q[1] - reach * Math.cos(b)], q]);
  }
  return parts;
};

const turned = ({ a, b, c, sweep }) => {
  const start = Math.atan2(a[1] - c[1], a[0] - c[0]);
  let turn = Math.atan2(b[1] - c[1], b[0] - c[0]) - start;
  if (sweep && turn < 0) turn += 2 * Math.PI;
  if (!sweep && turn > 0) turn -= 2 * Math.PI;
  return [start, turn];
};

/** A piece of a line as a shape around it, with round ends, all of them the same way round. */
const around = (piece, half) => {
  const { a, b, r, c } = piece;
  if (r === undefined) {
    const way = Math.hypot(b[0] - a[0], b[1] - a[1]) ? Math.atan2(b[1] - a[1], b[0] - a[0]) : 0;
    const beside = (at, sign) => [at[0] + Math.sin(way) * half * sign, at[1] - Math.cos(way) * half * sign];
    return [["M", beside(a, 1)], ["L", beside(b, 1)], ...curves(b, half, way - Math.PI / 2, Math.PI), ["L", beside(a, -1)], ...curves(a, half, way + Math.PI / 2, Math.PI), ["Z"]];
  }
  const [start, turn] = turned(piece);
  if (r <= HEAVY * 1.05) {
    // Too tight for an inner edge where the lines are heavy: a few straight ones.
    const on = (u) => [c[0] + r * Math.cos(start + turn * u), c[1] + r * Math.sin(start + turn * u)];
    return flat(a, b, on, Math.max(2, Math.ceil(Math.abs(turn) / 0.6))).flatMap((part) => around(part, half));
  }
  const sign = Math.sign(turn);
  const at = (by, angle) => [c[0] + (r + by) * Math.cos(angle), c[1] + (r + by) * Math.sin(angle)];
  // Out along the left of the way, back on its right.
  const left = half * sign;
  const end = start + turn;
  return [
    ["M", at(left, start)], ...curves(c, r + left, start, turn),
    ...curves(b, half, end + (sign > 0 ? 0 : Math.PI), Math.PI), ...curves(c, r - left, end, -turn),
    ...curves(a, half, start + (sign > 0 ? Math.PI : 0), Math.PI), ["Z"],
  ];
};

const inside = ({ closed, pieces }) => (closed
  ? [["M", pieces[0].a], ...pieces.flatMap((piece) => (piece.r === undefined ? [["L", piece.b]] : curves(piece.c, piece.r, ...turned(piece)))), ["Z"]]
  : []);

const outline = (name, weight, filled) => {
  const place = ([x, y]) => `${f(MIDDLES[weight] + (x - 12) * UNIT)} ${f(MIDDLE + (y - 12) * UNIT)}`;
  return read(from, name)
    .flatMap((part) => [...(filled ? inside(part) : []), ...part.pieces.flatMap((piece) => around(piece, WEIGHTS[weight] / 2))])
    .map(([command, ...points]) => command + points.map(place).join(" ")).join("");
};

const sheet = (name, filled) => {
  const drawings = Object.keys(WEIGHTS).map((weight) => [weight, outline(name, weight, filled)]);
  const structure = new Set(drawings.map(([, d]) => d.replace(/[^A-Z]/g, "")));
  if (structure.size !== 1) throw new Error(`${name} isn't the same in all weights`);
  const lines = ["S", "M", "L"].map((size, at) => `
    <path id="Capline-${size}" d="M18,${76 + at * 200} l800,0"/>
    <path id="Baseline-${size}" d="M18,${146 + at * 200} l800,0"/>`).join("");
  const margins = drawings.map(([weight]) => ["left", "right"].map((side, at) => `
    <path id="${side}-margin-${weight}-S" d="M${f(MIDDLES[weight] + (at ? 12 : -12) * UNIT)},56 l0,110"/>`).join("")).join("");
  return `<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<svg width="800" height="600" version="1.1" xmlns="http://www.w3.org/2000/svg">
  <g id="Notes" font-family="sans-serif" font-size="9px">
    <rect x="0" y="0" width="800" height="600" fill="white"/>
    <text id="template-version" fill="#505050" x="785" y="575" text-anchor="end">Template v.3.0</text>
  </g>
  <g id="Guides" stroke="rgb(39,170,225)" stroke-width="0.5px">
    <path id="H-reference" stroke="none" d="M85,145.755 L87.685,145.755 L113.369,79.287 L114.052,79.287 L114.052,76 L112.148,76 L85,145.755 Z M95.693,121.536 L130.996,121.536 L130.263,119.313 L96.474,119.313 L95.693,121.536 Z M139.15,145.755 L141.787,145.755 L114.638,76 L113.466,76 L113.466,79.287 L139.15,145.755 Z"/>${lines}${margins}
  </g>
  <g id="Symbols">
${drawings.map(([weight, d]) => `    <g id="${weight}-S"><path d="${d}"/></g>`).join("\n")}
  </g>
</svg>
`;
};

const look = new URL("../../ios/Tether/Look/", import.meta.url);
const assets = new URL("Signs.xcassets/", look);
const json = (value) => JSON.stringify({ info: { author: "xcode", version: 1 }, ...value }, null, 2) + "\n";
fs.rmSync(assets, { recursive: true, force: true });
// In a folder of their own, so none is taken for a picture with the same name.
fs.mkdirSync(new URL("sign/", assets), { recursive: true });
fs.writeFileSync(new URL("Contents.json", assets), json({}));
fs.writeFileSync(new URL("sign/Contents.json", assets), json({ properties: { "provides-namespace": true } }));
const cases = [];
for (const sign of signs) {
  const [name, filled] = [sign].flat();
  const set = new URL(`sign/${name}.symbolset/`, assets);
  fs.mkdirSync(set);
  fs.writeFileSync(new URL(`${name}.svg`, set), sheet(name, filled));
  fs.writeFileSync(new URL("Contents.json", set), json({ symbols: [{ filename: `${name}.svg`, idiom: "universal" }] }));
  const swift = name.replace(/-(\w)/g, (_, letter) => letter.toUpperCase());
  cases.push(swift === name ? `    case ${swift}` : `    case ${swift} = "${name}"`);
}
fs.writeFileSync(new URL("Signs.swift", look), `// Written by design/icons/signs.mjs: change it there.

/// The signs on buttons and beside words, by their names at https://lucide.dev (ISC).
enum Sign: String, CaseIterable {
${cases.join("\n")}
}
`);

// In its own colours, and sharp however large it's shown.
const [size, ...shapes] = fs.readFileSync(new URL("../../desktop/data/name.txt", import.meta.url), "utf8").trim().split("\n").map((row) => row.split("\t"));
const PAINTS = { ink: "#f3ead9", line: "#d9824f" };
const name = new URL("drawn-name.imageset/", assets);
fs.mkdirSync(name);
fs.writeFileSync(new URL("name.svg", name), `<svg xmlns="http://www.w3.org/2000/svg" width="${size[1]}" height="${size[2]}" viewBox="0 0 ${size[1]} ${size[2]}">
${shapes.map(([paint, x, y, d]) => `  <path transform="translate(${x} ${y})" fill="${PAINTS[paint]}" fill-rule="evenodd" d="${d}"/>`).join("\n")}
</svg>
`);
fs.writeFileSync(new URL("Contents.json", name), json({
  images: [{ filename: "name.svg", idiom: "universal" }],
  properties: { "preserves-vector-representation": true, "template-rendering-intent": "original" },
}));

/** The lines themselves. */
const lines = (name) => read(from, name).map(({ closed, pieces }) => {
  let [d, at] = ["", null];
  const spot = ([x, y]) => `${short(x)} ${short(y)}`;
  for (const { a, b, r, large, sweep } of pieces) {
    if (!at || Math.hypot(at[0] - a[0], at[1] - a[1]) > 1e-6) d += `M${spot(a)}`;
    d += r === undefined ? `L${spot(b)}` : `A${short(r)} ${short(r)} 0 ${Number(large)} ${Number(sweep)} ${spot(b)}`;
    at = b;
  }
  return closed ? `${d}Z` : d;
}).join("");
const short = (value) => String(Math.round(value * 100) / 100);

const app = new URL("../../android/app/src/main/", import.meta.url);
const kotlin = ANDROID.map((sign) => {
  const [name, filled] = [sign].flat();
  const called = name.replace(/(?:^|-)(\w)/g, (_, letter) => letter.toUpperCase());
  const how = [filled && "filled = true", TURNS.includes(name) && "turns = true"].filter(Boolean).map((part) => `, ${part}`).join("");
  return `    ${called}("${lines(name)}"${how}),`;
});
fs.writeFileSync(new URL("kotlin/xyz/t3500000/tether/look/Signs.kt", app), `// Written by design/icons/signs.mjs: change it there.
package xyz.t3500000.tether.look

/** The signs on buttons and beside words, by their names at https://lucide.dev (ISC): lines on a square of 24. */
enum class Sign(
    internal val lines: String,
    /** What they go around is filled. */
    internal val filled: Boolean = false,
    /** It points the other way where people read from the right. */
    internal val turns: Boolean = false,
) {
${kotlin.join("\n")}
}
`);
fs.writeFileSync(new URL("res/drawable/drawn_name.xml", app), `<?xml version="1.0" encoding="utf-8"?>
<!-- Written by design/icons/signs.mjs: change it there. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="${size[1]}dp"
    android:height="${size[2]}dp"
    android:viewportWidth="${size[1]}"
    android:viewportHeight="${size[2]}">
${shapes.map(([paint, x, y, d]) => `    <group
        android:translateX="${x}"
        android:translateY="${y}">
        <path
            android:fillColor="${PAINTS[paint]}"
            android:fillType="evenOdd"
            android:pathData="${d}" />
    </group>`).join("\n")}
</vector>
`);
// Android itself draws the buttons in a call's small window.
for (const name of ["mic", "mic-off", "phone-off"]) {
  fs.writeFileSync(new URL(`res/drawable/sign_${name.replaceAll("-", "_")}.xml`, app), `<?xml version="1.0" encoding="utf-8"?>
<!-- Written by design/icons/signs.mjs: change it there. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">
    <path
        android:pathData="${lines(name)}"
        android:strokeWidth="2"
        android:strokeColor="#ffffff"
        android:strokeLineCap="round"
        android:strokeLineJoin="round" />
</vector>
`);
}
console.log(`${signs.length} signs for iPhones, ${ANDROID.length} for Android, and the name`);
