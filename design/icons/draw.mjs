// Tether's icon and its name, as files the programs use:
//     node draw.mjs
// The drawing itself is in mark.mjs.
import { writeFileSync } from "node:fs";
import { INK, NIGHT, CREAM, LINE, SHAPES, name, tileSvg } from "./mark.mjs";

const data = new URL("../../desktop/data/", import.meta.url);
const file = (svg) => svg.replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ').replace(/ class="[^"]*"/g, "").replace(' aria-hidden="true"', "") + "\n";

// The icon, for all sizes; with two strands, for pages where it's large; and
// with thicker lines, for the smallest.
writeFileSync(new URL("tether.svg", data), file(tileSvg(128, { shape: "mid" })));
writeFileSync(new URL("tether-large.svg", data), file(tileSvg(128, { shape: "big" })));
writeFileSync(new URL("tether-small.svg", data), file(tileSvg(128, { shape: "small" })));

// The name as shapes for GTK: how large all of it is, and then for each
// whether it's a letter or the line, where it is, and its outline.
const { width, height, html } = name({ shape: "small" });
const rows = [`size\t${width}\t${height}`];
for (const [group, paint] of [[html.split('<g class="ln">')[0], "ink"], [html.split('<g class="ln">')[1], "line"]]) {
  for (const [, before, d] of group.matchAll(/<path ([^>]*?)d="([^"]+)"/g)) {
    const [, x = 0, y = 0] = before.match(/translate\(([-\d.]+) ([-\d.]+)\)/) ?? [];
    rows.push([paint, x, y, d].join("\t"));
  }
}
writeFileSync(new URL("name.txt", data), rows.join("\n") + "\n");
console.log(`the icon in ${NIGHT}, ${CREAM} and ${LINE} (on light grounds ${INK}), ${Object.keys(SHAPES).length} shapes; the name of ${rows.length - 1} pieces`);
