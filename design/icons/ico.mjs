// Windows' icon, every size Windows asks for in one file:
//     node ico.mjs
// It needs rsvg-convert. The drawing itself is in mark.mjs.
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { tileSvg } from "./mark.mjs";

// The small ones are drawn on whole pixels, or their edges would blur: mark.mjs's numbers, in pixels of that size.
const FIT = {
  16: { X: 7, W: 4, H: 3, w: 2, g: 1, b: .5, q: .6, rd: 1, top: 0, low: 16, Y: 7, l: 1, r: 14, end: 13, cut: .7, rc: .5, ri: 1 },
  20: { X: 9, W: 5, H: 4, w: 3, g: 1, b: 1, q: .9, rd: 1.3, top: 0, low: 20, Y: 9.5, l: 1, r: 18, end: 17, cut: 1, rc: .7, ri: 0 },
  24: { X: 11, W: 6, H: 5, w: 3, g: 1, b: 1, q: 1, rd: 1.4, top: 1, low: 23, Y: 10.5, l: 1, r: 22, end: 21, cut: 1.2, rc: .8, ri: 1 },
  30: { X: 13.5, W: 7, H: 6, w: 4, g: 1, b: 1, q: 1.4, rd: 1.9, top: 1, low: 29, Y: 13, l: 2, r: 27, end: 26, cut: 1.5, rc: 1, ri: 1.5 },
  32: { X: 14.5, W: 7, H: 6, w: 4, g: 1, b: 1, q: 1.5, rd: 2, top: 1, low: 31, Y: 14, l: 2, r: 29, end: 28, cut: 1.6, rc: 1, ri: 2 },
  36: { X: 16, W: 8, H: 7, w: 5, g: 1, b: 1, q: 1.7, rd: 2.4, top: 1, low: 35, Y: 15.5, l: 2, r: 33, end: 31, cut: 1.8, rc: 1.1, ri: 2 },
  40: { X: 18.5, W: 9, H: 7, w: 5, g: 1, b: 1, q: 1.9, rd: 2.6, top: 2, low: 38, Y: 17.5, l: 4, r: 36, end: 35, cut: 2.2, rc: 1.2, ri: 2 },
  48: { X: 22, W: 10, H: 9, w: 6, g: 1, b: 1.5, q: 2.3, rd: 3.1, top: 3, low: 45, Y: 21, l: 5, r: 43, end: 41, cut: 2.8, rc: 1.5, ri: 2.5 },
};
const SIZES = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];

const pictures = SIZES.map((size) => {
  const fit = Object.fromEntries(Object.entries(FIT[size] ?? {}).map(([name, pixels]) => [name, pixels * 100 / size]));
  const svg = tileSvg(size, fit).replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ');
  return execFileSync("rsvg-convert", ["-w", size, "-h", size], { input: svg });
});

// How many there are; then for each its size, and where it is in the file (0 stands for 256).
const head = Buffer.alloc(6 + 16 * SIZES.length);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(SIZES.length, 4);
let at = head.length;
SIZES.forEach((size, index) => {
  const entry = 6 + 16 * index;
  head.writeUInt8(size % 256, entry);
  head.writeUInt8(size % 256, entry + 1);
  head.writeUInt16LE(1, entry + 4);
  head.writeUInt16LE(32, entry + 6);
  head.writeUInt32LE(pictures[index].length, entry + 8);
  head.writeUInt32LE(at, entry + 12);
  at += pictures[index].length;
});
writeFileSync(new URL("../../desktop/windows/tether.ico", import.meta.url), Buffer.concat([head, ...pictures]));
console.log(`${SIZES.length} sizes, ${at} bytes`);
