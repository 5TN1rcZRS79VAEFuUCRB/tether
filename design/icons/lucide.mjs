// What Lucide draws (ISC, https://lucide.dev), as pieces: straight lines and parts of circles, on a square of 24.
// The scripts beside this one turn them into shapes, each the way the program it's for wants them.
import fs from "node:fs";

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

export const line = (a, b) => ({ a, b });

// An arc from a to b as SVG has it, with its middle.
const arc = (a, b, r, large, sweep) => {
  const [dx, dy] = [(a[0] - b[0]) / 2, (a[1] - b[1]) / 2];
  const half = Math.hypot(dx, dy);
  r = Math.max(r, half);
  const up = Math.sqrt(Math.max(0, r * r - half * half)) / half * (large === sweep ? -1 : 1);
  const c = [(a[0] + b[0]) / 2 + up * dy, (a[1] + b[1]) / 2 - up * dx];
  return { a, b, r, c, large, sweep };
};

export const flat = (a, b, at, steps) => {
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

/** The pieces of one of them, by its name; `folder` has the SVGs. */
export const read = (folder, name) => drawn(fs.readFileSync(`${folder}/${name}.svg`, "utf8").replace(/<!--[\s\S]*?-->/g, ""));
