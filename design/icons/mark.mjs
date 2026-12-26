// The mark of Tether: a letter t whose bar is a line, tied round it with a clove hitch. In the name one line ties both t's.
// Everything is a real outline with real gaps, so it's sharp everywhere, works on any ground and in one colour.
const f = (n) => +n.toFixed(2);
export const NIGHT = "#262830", CREAM = "#f3ead9", LINE = "#d9824f", INK = "#17181c";
// X, Y: where the post and the line cross. W: the post, w: the line, g: the gaps, b: how far the turns stand out, l and r: the ends of the line,
// q: how slanted the piece on top is, rd: its bends, rc: round corners, top/low/end/H: the letter, stripe: the line has two strands.
const base = { X: 45, Y: 43, W: 20, H: 17.5, w: 10, g: 2.2, b: 3.4, q: 5, rd: 7, rc: 3.2, l: 14, r: 86, top: 9, low: 91, end: 82, cut: 6, ri: 6, stripe: 0 };
export const SHAPES = {
  big: { ...base, stripe: 1.4 }, plain: base,
  mid: { ...base, Y: 43.5, W: 21, H: 18, w: 11.4, g: 2.6, l: 11, r: 88, top: 7, low: 92, end: 84 },
  small: { ...base, Y: 44, W: 22, H: 18.5, w: 12.4, g: 3.4, b: 3, q: 4.6, rd: 6.5, rc: 3, l: 7, r: 91, top: 4, low: 95, end: 87, cut: 5 },
};
// The knot round one post, at 0 0. Pieces in the order in which the line is laid: in from the left, lower turn, over everything, upper turn, out to the right.
function knot(S) {
  const { W, w, g, b, q, rd, rc, stripe } = S, p = w + g, h = w / 2, d = h + g, L = Math.hypot(q, p), s = q / L, c = p / L, R = rd + d, out = W / 2 + b;
  const t = rd / Math.tan(Math.acos(-s) / 2), ox = q + t, oy = -p + rd, tx = ox - R * c, ty = oy - R * s; // the upper bend's middle; where its gap becomes straight
  const cutX = (y) => y >= ty ? -q / p * y - d * Math.hypot(1, q / p) : ox - Math.sqrt(R * R - (y - oy) ** 2);
  const edge = (y1, y2, P) => (y1 < ty ? y2 > ty ? `A${f(R)} ${f(R)} 0 0 0 ${P(tx, ty)}L` : `A${f(R)} ${f(R)} 0 0 0 ` : "L") + P(cutX(y2), y2);
  // a piece that comes from the left at x0 and ends at the gap; turn = the same, upside down, for the other side
  const left = (x0, y1, y2, r1, r2, turn) => { const k = turn ? -1 : 1, P = (x, y) => `${f(x * k)} ${f(y * k)}`; return `M${P(x0 + r1, y1)}L${P(cutX(y1), y1)}${edge(y1, y2, P)}L${P(x0 + r2, y2)}${r2 ? `A${f(r2)} ${f(r2)} 0 0 1 ${P(x0, y2 - r2)}` : ""}L${P(x0, y1 + r1)}${r1 ? `A${f(r1)} ${f(r1)} 0 0 1 ${P(x0 + r1, y1)}` : ""}Z`; };
  // the piece on top: everything between a and z beside its middle
  const over = (a, z, r1, r2) => { const n = (x, y, o) => `${f(x - c * -o)} ${f(y - s * -o)}`, A = [q - s * t, -p + c * t], B = [-q + s * t, p - c * t], P = (x, y) => `${f(x)} ${f(y)}`, arc = (r, w2) => `A${f(r)} ${f(r)} 0 0 ${w2} `; // o < 0 is left of it
    return `M${P(out - r1, -p + a)}L${P(ox, -p + a)}${arc(rd - a, 0)}${n(...A, a)}L${n(...B, a)}${arc(rd + a, 1)}${P(-ox, p + a)}L${P(-out + r1, p + a)}${r1 ? `${arc(r1, 0)}${P(-out, p + a + r1)}` : ""}L${P(-out, p + z - r2)}${r2 ? `${arc(r2, 0)}${P(-out + r2, p + z)}` : ""}L${P(-ox, p + z)}${arc(rd + z, 0)}${n(...B, z)}L${n(...A, z)}${arc(rd - z, 1)}${P(ox, -p + z)}L${P(out - r2, -p + z)}${r2 ? `${arc(r2, 0)}${P(out, -p + z - r2)}` : ""}L${P(out, -p + a + r1)}${r1 ? `${arc(r1, 0)}${P(out - r1, -p + a)}` : ""}Z`; };
  const v = stripe / 2, two = (draw) => stripe ? draw(-h, -v, 1, 0) + draw(v, h, 0, 1) : draw(-h, h, 1, 1);
  return { cutX, in: (l) => two((a, z) => left(l, a, z, 0, 0)), lower: two((a, z, i, j) => left(-out, -p + a, -p + z, rc * i, rc * j, 1)), over: two((a, z, i, j) => over(a, z, rc * i, rc * j)), upper: two((a, z, i, j) => left(-out, -p + a, -p + z, rc * i, rc * j)), out: (r) => two((a, z) => left(-r, a, z, 0, 0, 1)) };
}
// The same knot round anything else, for the lines in the app: W is what it's tied round, w the line. half is how much of W it hides.
export const hitch = ({ W, w, g = w * .3, b = w * .55, q = w * .46, rd = w * .62, rc = w * .3 }) => { const K = knot({ W, w, g, b, q, rd, rc, stripe: 0 }); return { pieces: [K.lower, K.upper, K.over], half: 1.5 * w + 2 * g, g }; };
const post = ({ X, Y, W, H, w, g, top, low, ri, end, cut }) => { const L = f(X - W / 2), R = f(X + W / 2), half = 1.5 * w + 2 * g, u = f(Y - half), o = f(Y + half); return [`M${L} ${f(top + cut)}L${R} ${f(top)}V${u}H${L}Z`, `M${L} ${o}H${R}V${f(Math.max(low - H - ri, o))}A${ri} ${ri} 0 0 0 ${f(X + W / 2 + ri)} ${f(low - H)}H${f(end)}V${f(low)}H${f(X + W / 2 + ri)}A${f(ri + W)} ${f(ri + H)} 0 0 1 ${L} ${f(low - ri - H)}Z`]; };
const at = (S, cls, d, fill) => `<path class="${cls}" transform="translate(${f(S.X)} ${f(S.Y)})" fill="${fill}" d="${d}"/>`;
export function mark({ shape = "big", ink = CREAM, line = LINE, line2 = line, ...o } = {}) {
  const S = { ...SHAPES[shape], ...o }, K = knot(S), P = post(S);
  return `<g class="po" fill="${ink}"><path d="${P[0]}"/><path d="${P[1]}"/></g><g class="ln">${at(S, "k1", K.in(S.l - S.X), line)}${at(S, "k2", K.lower, line)}${at(S, "k3", K.over, line)}${at(S, "k4", K.upper, line2)}${at(S, "k5", K.out(S.r - S.X), line2)}</g>`;
}
export const markSvg = (size, { cls = "", ...o } = {}) => { const S = { ...SHAPES[o.shape || "big"], ...o }, x = S.l, w = S.r - S.l, h = S.low - S.top; return `<svg class="mark ${cls}" viewBox="${f(x)} ${S.top} ${f(w)} ${h}" height="${f(size)}" width="${f(size * w / h)}" aria-hidden="true">${mark(o)}</svg>`; };
const SQ = "M50 0C99.4 0 100 .6 100 50S99.4 100 50 100 0 99.4 0 50 .6 0 50 0Z";
export const tileSvg = (size, { bg = NIGHT, shape = size > 90 ? "big" : size > 40 ? "mid" : "small", round, square, cls = "", ...o } = {}) => `<svg class="tile ${cls}" viewBox="0 0 100 100" width="${size}" height="${size}" aria-hidden="true">${square ? `<path d="M0 0H100V100H0Z" fill="${bg}"/>` : round ? `<circle cx="50" cy="50" r="50" fill="${bg}"/>` : `<path d="${SQ}" fill="${bg}"/>`}${round ? `<g transform="translate(16 15) scale(.7)">${mark({ shape, ...o })}</g>` : mark({ shape, ...o })}</svg>`;
// The name. Its letters are drawn here, too: straight, heavy, with the same round corners as the foot of the t.
const NAMES = {
  big: { W: 17, H: 14, w: 9, g: 2.1, b: 2.8, q: 4.4, rd: 6.2, rc: 2.8, stripe: 1.2, T: 40, B: 90, top: 3, cut: 5, sp: 7, tail: 13 },
  small: { W: 17, H: 14.5, w: 9.6, g: 2.9, b: 3, q: 4, rd: 5.6, rc: 2, stripe: 0, T: 42, B: 92, top: 1, cut: 5, sp: 7.5, tail: 12 },
};
export function name({ shape = "big", ink = CREAM, line = LINE, line2 = line, ...o } = {}) {
  const S = { X: 0, ri: 6, ...NAMES[shape], ...o }, { W, H, w, g, T, B, top, cut, ri, sp, tail } = S, ro = 23, eW = 46, tW = 38, Y = T - g - w / 2;
  const e = `M${eW - 3} ${B}H${ro}A${ro} ${ro} 0 0 1 0 ${B - ro}V${T + ro}A${ro} ${ro} 0 0 1 ${ro} ${T}H${eW - ro}A${ro} ${ro} 0 0 1 ${eW} ${T + ro}V${T + 30}H${W}V${B - H - ri}A${ri} ${ri} 0 0 0 ${W + ri} ${B - H}H${eW - 3}ZM${W} ${T + 20.5}H${eW - W}V${T + H + ri - 1}A${ri} ${ri} 0 0 0 ${eW - W - ri} ${T + H - 1}H${W + ri}A${ri} ${ri} 0 0 0 ${W} ${T + H + ri - 1}Z`;
  const h = `M0 ${top + cut}L${W} ${top}V${T}H${eW - ro}A${ro} ${ro} 0 0 1 ${eW} ${T + ro}V${B}H${eW - W}V${T + H + ri}A${ri} ${ri} 0 0 0 ${eW - W - ri} ${T + H}H${W + ri}A${ri} ${ri} 0 0 0 ${W} ${T + H + ri}V${B}H0Z`, r = `M0 ${T}H34V${T + H + 1}H${W + ri}A${ri} ${ri} 0 0 0 ${W} ${T + H + 1 + ri}V${B}H0Z`;
  const x1 = tail + W / 2, xe = tail + tW + sp, x2 = xe + eW + sp + W / 2, xh = x2 - W / 2 + tW + sp, xe2 = xh + eW + sp, xr = xe2 + eW + sp, K = knot(S), rEnd = x2 + W / 2 + tail + 4;
  const put = (c, x, d) => `<g class="${c}"><path transform="translate(${f(x)} 0)" fill-rule="evenodd" d="${d}"/></g>`, t = (c, X) => `<g class="${c}">${post({ ...S, X, Y, low: B, end: X - W / 2 + tW }).map((d) => `<path d="${d}"/>`).join("")}</g>`, k = (c, X, d, col) => at({ X, Y }, c, d, col);
  const hh = w / 2, v = S.stripe / 2, D = x2 - x1, a = (y) => -K.cutX(-y), z = (y) => D + K.cutX(y), bar = (y, y2) => `M${f(a(y))} ${f(y)}H${f(z(y))}L${f(z(y2))} ${f(y2)}H${f(a(y2))}Z`; // from the first knot to the second
  return { width: f(xr + 34), height: B, html: `<g fill="${ink}">${t("p1", x1)}${put("e1", xe, e)}${t("p2", x2)}${put("h", xh, h)}${put("e2", xe2, e)}${put("r", xr, r)}</g><g class="ln">${k("k1", x1, K.in(-x1), line)}${k("k2", x1, K.lower, line)}${k("k3", x1, K.over, line)}${k("k4", x1, K.upper, line)}${k("k5", x1, v ? bar(-hh, -v) + bar(v, hh) : bar(-hh, hh), line)}${k("j2", x2, K.lower, line2)}${k("j3", x2, K.over, line2)}${k("j4", x2, K.upper, line2)}${k("j5", x2, K.out(rEnd - x2), line2)}</g>` };
}
export const nameSvg = (size, { cls = "", shape = size > 60 ? "big" : "small", ...o } = {}) => { const n = name({ shape, ...o }), y = NAMES[shape].top; return `<svg class="name ${cls}" viewBox="0 ${y} ${n.width} ${f(n.height - y)}" height="${f(size)}" width="${f(size * n.width / (n.height - y))}" role="img" aria-label="Tether">${n.html}</svg>`; };
