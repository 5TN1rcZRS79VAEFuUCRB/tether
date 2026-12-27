// The phones' icon:
//     node phones.mjs
// It needs rsvg-convert and magick. The drawing itself is in mark.mjs.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { fileURLToPath } from "node:url";
import { NIGHT, SHAPES, mark, tileSvg } from "./mark.mjs";

// iPhones cut the corners themselves, and make the dark and the tinted one out of this: it's dark as it is. The App Store takes no see-through pictures.
const svg = tileSvg(1024, { square: true }).replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ');
const png = execFileSync("rsvg-convert", ["-w", 1024, "-h", 1024], { input: svg });
const to = fileURLToPath(new URL("../../ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png", import.meta.url));
execFileSync("magick", ["png:-", "-alpha", "off", "-strip", `PNG24:${to}`], { input: png });

// Android cuts it into whatever shape the home screen has: 72 in the middle of 108 are seen, and a circle of 66 is always safe. The same in
// one colour is for home screens that dye every icon, and for notifications.
const res = new URL("../../android/app/src/main/res/", import.meta.url);
const n = (value) => String(+value.toFixed(3));
const drawing = (size, scale, [x, y], look) => {
  const parts = [...mark(look).matchAll(/<g class="(?:po|ln)"(?: fill="(#\w+)")?>(.*?)<\/g>/g)].flatMap(([, ink, inside]) =>
    [...inside.matchAll(/<path(?: class="\w+" transform="translate\((\S+) (\S+)\)" fill="(#\w+)")? d="([^"]+)"\/>/g)].map(([, at, down, fill, d]) => [at ?? 0, down ?? 0, fill ?? ink, d]));
  const paths = parts.map(([at, down, fill, d]) => `        <group
            android:translateX="${at}"
            android:translateY="${down}">
            <path
                android:fillColor="${fill}"
                android:pathData="${d}" />
        </group>`);
  return `<?xml version="1.0" encoding="utf-8"?>
<!-- Written by design/icons/phones.mjs: change it there. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="${size}dp"
    android:height="${size}dp"
    android:viewportWidth="${size}"
    android:viewportHeight="${size}">
    <group
        android:scaleX="${n(scale)}"
        android:scaleY="${n(scale)}"
        android:translateX="${n(x)}"
        android:translateY="${n(y)}">
${paths.join("\n")}
    </group>
</vector>
`;
};
const WHITE = "#ffffff";
const only = { ink: WHITE, line: WHITE };
// A little to the right, as in the round icon on computers: the post stands left of the middle.
const [scale, middle] = [0.576, [54.7, 54]];
const from = middle.map((at) => at - 50 * scale);
fs.writeFileSync(new URL("drawable/ic_launcher_foreground.xml", res), drawing(108, scale, from));
fs.writeFileSync(new URL("drawable/ic_launcher_monochrome.xml", res), drawing(108, scale, from, { shape: "plain", ...only }));
const { l, r, top, low } = SHAPES.small;
const tall = 22 / (low - top);
fs.writeFileSync(new URL("drawable/ic_notification.xml", res), drawing(24, tall, [12 - (l + r) / 2 * tall, 12 - (top + low) / 2 * tall], { shape: "small", ...only }));
const colours = new URL("values/colors.xml", res);
fs.writeFileSync(colours, fs.readFileSync(colours, "utf8").replace(/(name="icon_background">)#\w+/, `$1${NIGHT.replace("#", "#FF").toUpperCase()}`));
