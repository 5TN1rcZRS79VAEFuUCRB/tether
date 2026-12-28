// The people in the pictures of the README and the App Store, what their
// cameras show, and the photos they send:
//     node draw.mjs
// It needs rsvg-convert and ImageMagick. What they write is in week.py.
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";

const eyes = (ink) => `<g fill="${ink}"><ellipse cx="43" cy="45" rx="2.1" ry="2.6"/><ellipse cx="57" cy="45" rx="2.1" ry="2.6"/></g>`;
const smile = (ink, d = "M44,54 Q50,59 56,54") => `<path d="${d}" fill="none" stroke="${ink}" stroke-width="2.2" stroke-linecap="round"/>`;
const body = (fill) => `<path d="M10,100 C11,80 30,73 50,73 C70,73 89,80 90,100 Z" fill="${fill}"/>`;
const neck = (fill) => `<path d="M42,58 h16 v14 c0,6 -16,6 -16,0 Z" fill="${fill}"/>`;
const head = (fill) => `<ellipse cx="50" cy="45" rx="18.5" ry="21" fill="${fill}"/>`;
const ears = (fill) => `<g fill="${fill}"><circle cx="31.5" cy="47" r="4"/><circle cx="68.5" cy="47" r="4"/></g>`;

/** Each with what's behind them, in their picture and (the wall and the floor) in front of their camera. */
const PEOPLE = {
  mira: ["#f0a48f", "#e29a86", "#cf8571", `
    <path d="M25,50 C22,22 38,11 51,11 C67,11 79,23 76,50 C75,64 80,74 76,84 L24,84 C20,74 26,64 25,50Z" fill="#3b241c"/>
    ${body("#f2efe9")}${neck("#c98a66")}${head("#dda27e")}
    <path d="M30,45 C29,27 41,19 53,19 C64,19 71,28 70,45 C61,42 54,35 51,28 C46,37 39,43 30,45Z" fill="#3b241c"/>
    ${eyes("#2a1c17")}${smile("#2a1c17")}`],
  jonas: ["#7bbfa5", "#6f9e8b", "#5b8b77", `
    ${body("#24433f")}${neck("#dca284")}${ears("#efbd9f")}${head("#efbd9f")}
    <path d="M31,48 C32,67 42,71 50,71 C58,71 68,67 69,48 C66,54 61,54 57,51.5 C53,49.5 47,49.5 43,51.5 C39,54 34,54 31,48Z" fill="#a5552b"/>
    <path d="M45,57.5 Q50,61 55,57.5" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round"/>
    <path d="M30,43 C26,22 41,13 54,14 C68,15 74,27 70,43 C68,35 62,30 52,31 C42,32 34,33 30,43Z" fill="#a5552b"/>
    ${eyes("#2a1c17")}`],
  theo: ["#e9be62", "#d8b05a", "#c69a3f", `
    ${body("#e9e2d3")}${neck("#5c3826")}${ears("#774a33")}${head("#774a33")}
    <path d="M30,42 C26,21 38,14 50,14 C62,14 74,21 70,42 C68,34 63,29 50,29 C37,29 32,34 30,42Z" fill="#1d1614"/>
    ${eyes("#170f0c")}${smile("#170f0c")}
    <g fill="none" stroke="#f4efe6" stroke-width="2"><circle cx="42.5" cy="45" r="6.4"/><circle cx="57.5" cy="45" r="6.4"/><path d="M48.9,45 h2.2"/></g>`],
  priya: ["#8fb8e0", "#80a7d6", "#6890bf", `
    <circle cx="50" cy="13" r="9.5" fill="#19130f"/>
    ${body("#7a2438")}${neck("#9c6142")}${ears("#b87750")}${head("#b87750")}
    <path d="M30,46 C27,25 39,17 50,17 C61,17 73,25 70,46 C68,35 61,30 50,24 C39,30 32,35 30,46Z" fill="#19130f"/>
    ${eyes("#1b110c")}${smile("#1b110c", "M43,53 Q50,60 57,53")}
    <g fill="#f3c64e"><circle cx="31.5" cy="53" r="2.2"/><circle cx="68.5" cy="53" r="2.2"/></g>`],
  noor: ["#dfa0be", "#cf93b0", "#b97b99", `
    <path d="M24,52 C21,22 36,9 50,9 C64,9 79,22 76,52 C75,68 84,76 90,100 L10,100 C16,76 25,68 24,52Z" fill="#2f6d8c"/>
    <ellipse cx="50" cy="45" rx="16" ry="20" fill="#e3b08c"/>
    <path d="M33,62 C40,72 60,72 67,62 C66,76 58,82 50,82 C42,82 34,76 33,62Z" fill="#27597a"/>
    ${eyes("#2a1c17")}${smile("#2a1c17")}`],
  kit: ["#a8c97b", "#9aba70", "#83a35b", `
    ${body("#35502f")}${neck("#d9a88d")}${ears("#f0c8b0")}${head("#f0c8b0")}
    <path d="M29,44 C22,26 34,12 46,15 C52,8 68,12 71,24 C75,30 73,38 70,45 C69,37 66,33 60,33 C56,37 48,37 45,31 C40,36 32,37 29,44Z" fill="#d9b24a"/>
    ${eyes("#2a1c17")}${smile("#2a1c17", "M45,55 Q51,58 56,53")}
    <g fill="#d9a88d"><circle cx="38" cy="52" r="1.2"/><circle cx="41" cy="54" r="1.2"/><circle cx="59" cy="54" r="1.2"/><circle cx="62" cy="52" r="1.2"/></g>`],
  robin: ["#b9a7de", "#a897d2", "#9280bf", `
    ${body("#3a4a66")}${neck("#c8906f")}${ears("#dba987")}${head("#dba987")}
    <path d="M28,40 C27,20 38,12 50,12 C62,12 73,20 72,40 Z" fill="#b6452c"/>
    <rect x="26" y="33.5" width="48" height="8.5" rx="4.2" fill="#93351f"/>
    <circle cx="50" cy="10" r="4.6" fill="#93351f"/>
    ${eyes("#2a1c17")}${smile("#2a1c17")}`],
};

const pine = (x, y, s, fill) => `<path fill="${fill}" d="M${x},${y - 46 * s} l${11 * s},${18 * s} h-${5 * s} l${10 * s},${15 * s} h-${5 * s} l${9 * s},${13 * s} h-${40 * s} l${9 * s},-${13 * s} h-${5 * s} l${10 * s},-${15 * s} h-${5 * s}Z"/>`;
const stripes = (fill, rows) => `<g fill="${fill}">${rows.map(([x, y, wide]) => `<rect x="${x}" y="${y}" width="${wide}" height="3" rx="1.5"/>`).join("")}</g>`;

/** A lake, a cabin and its dock at dusk. */
const CABIN = [320, 200, `
  <rect width="320" height="200" fill="#f4c9a4"/>
  <path d="M0,0 H320 V26 C292,40 268,28 238,36 S186,54 146,44 S78,30 48,40 S12,48 0,42Z" fill="#e9a98d"/>
  <circle cx="226" cy="74" r="17" fill="#fff1d6"/>
  <path d="M0,104 L44,62 L78,90 L122,46 L170,96 L214,72 L262,100 L320,66 V130 H0Z" fill="#8d8aa6"/>
  <path d="M0,112 C60,92 120,104 170,108 C230,112 270,96 320,104 V130 H0Z" fill="#4d6470"/>
  <rect y="122" width="320" height="78" fill="#5f8fa3"/>
  ${stripes("#86b0bf", [[196, 132, 62], [206, 141, 42], [214, 150, 26], [14, 150, 40], [262, 166, 40]])}
  <path d="M0,132 C40,116 120,116 186,126 L190,134 C120,130 60,136 0,146Z" fill="#33474c"/>
  ${pine(28, 128, 1.25, "#33474c")}${pine(56, 126, 0.95, "#28393d")}${pine(150, 126, 0.85, "#33474c")}
  <path d="M76,96 h54 v30 h-54Z" fill="#6b3f2f"/><path d="M68,98 L103,72 L138,98 Z" fill="#41251d"/>
  <rect x="118" y="74" width="8" height="16" fill="#41251d"/>
  <rect x="84" y="104" width="13" height="12" fill="#ffd98a"/><rect x="109" y="104" width="13" height="22" fill="#41251d"/>
  <path d="M112,128 h12 l40,34 h-20Z" fill="#a77a58"/>
  <g stroke="#41251d" stroke-width="3"><path d="M128,140 v14 M146,158 v14 M162,160 v14"/></g>`];

const cup = (x, y) => `
  <path d="M${x + 25},${y + 5} c13,-3 13,17 -3,15" fill="none" stroke="#f4efe6" stroke-width="4"/>
  <path d="M${x - 27},${y} h54 c0,17 -8,29 -18,29 h-18 c-10,0 -18,-12 -18,-29Z" fill="#f4efe6"/>
  <ellipse cx="${x}" cy="${y}" rx="27" ry="6.5" fill="#f4efe6"/><ellipse cx="${x}" cy="${y + 0.5}" rx="22.5" ry="4.6" fill="#5b3a29"/>
  <ellipse cx="${x}" cy="${y + 32}" rx="37" ry="6" fill="#dcd3c3"/>
  <path d="M${x - 8},${y - 13} c-6,-8 6,-12 0,-21 M${x + 8},${y - 13} c-6,-8 6,-12 0,-21" fill="none" stroke="#f4efe6" stroke-width="3" stroke-linecap="round" opacity=".7"/>`;

/** Two coffees on a table by a window. */
const COFFEE = [240, 200, `
  <rect width="240" height="200" fill="#b98a6b"/>
  <rect x="34" y="-10" width="172" height="136" rx="5" fill="#7c5440"/>
  <rect x="42" y="-10" width="156" height="128" fill="#a9cdd3"/>
  <circle cx="160" cy="34" r="14" fill="#fff1d6"/>
  <path d="M42,84 C70,62 98,74 124,66 S176,50 198,62 V118 H42Z" fill="#7ea58f"/>
  <path d="M42,100 C80,84 128,96 198,86 V118 H42Z" fill="#567f6c"/>
  ${pine(66, 112, 0.7, "#345a4d")}${pine(180, 110, 0.85, "#345a4d")}
  <path d="M116,-10 h8 v128 h-8Z M42,44 h156 v6 h-156Z" fill="#7c5440"/>
  <path d="M0,140 h240 v60 h-240Z" fill="#6b3f2f"/><path d="M0,140 h240 v8 h-240Z" fill="#8a5640"/>
  ${cup(82, 136)}${cup(162, 146)}`];

const svg = (wide, high, inside, view = `0 0 ${wide} ${high}`) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${wide}" height="${high}" viewBox="${view}">${inside}</svg>`;

const here = (name) => new URL(name, import.meta.url).pathname;

function png(name, picture) {
  execFileSync("rsvg-convert", ["-o", here(name)], { input: picture });
  execFileSync("magick", [here(name), "-colors", "255", `PNG8:${here(name)}`]);
}

function photo(name, [wide, high, inside], across) {
  const picture = svg(across, (across * high) / wide, inside, `0 0 ${wide} ${high}`);
  execFileSync("magick", ["-", "-quality", "88", here(name)], { input: execFileSync("rsvg-convert", [], { input: picture }) });
}

/** What a camera shows of somebody at home: a phone's is upright, a computer's isn't. */
function camera([, wall, floor, person], upright) {
  const [wide, high, frame] = upright ? [720, 960, [470, 96]] : [1280, 720, [930, 80]];
  const [x, y] = frame;
  return svg(wide, high, `<rect width="${wide}" height="${high}" fill="${wall}"/>
    <rect x="${x}" y="${y}" width="210" height="160" rx="6" fill="${floor}"/><rect x="${x + 18}" y="${y + 18}" width="174" height="124" fill="#f4ead2" opacity=".6"/>
    <rect y="${high - 120}" width="${wide}" height="120" fill="${floor}"/>
    <svg x="${(wide - 720) / 2}" y="${high - 710}" width="720" height="720" viewBox="0 0 100 100">${person}</svg>`);
}

mkdirSync(here("cameras"), { recursive: true });
for (const [name, person] of Object.entries(PEOPLE)) {
  png(`${name}.png`, svg(256, 256, `<rect width="100" height="100" fill="${person[0]}"/>${person[3]}`, "0 0 100 100"));
  // The app calls whoever holds the phone "you".
  if (name !== "noor" && name !== "kit") png(`cameras/${name === "robin" ? "you" : name}.png`, camera(person, name !== "jonas"));
}
photo("cabin.jpg", CABIN, 1600);
photo("coffee.jpg", COFFEE, 1440);
