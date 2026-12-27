// The phones' icon:
//     node phones.mjs
// It needs rsvg-convert and magick. The drawing itself is in mark.mjs.
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { tileSvg } from "./mark.mjs";

// iPhones cut the corners themselves, and make the dark and the tinted one out of this: it's dark as it is. The App Store takes no see-through pictures.
const svg = tileSvg(1024, { square: true }).replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ');
const png = execFileSync("rsvg-convert", ["-w", 1024, "-h", 1024], { input: svg });
const to = fileURLToPath(new URL("../../ios/Tether/Assets.xcassets/AppIcon.appiconset/icon.png", import.meta.url));
execFileSync("magick", ["png:-", "-alpha", "off", "-strip", `PNG24:${to}`], { input: png });
