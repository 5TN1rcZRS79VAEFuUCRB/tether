//! The knot from the icon, a clove hitch, as it's tied round whatever the line
//! meets. (`design/icons` has the same in the icon.)

use gtk::gsk;

/// At 0 0, where the line comes from the right and what it's tied round
/// stands upright.
pub struct Hitch {
    /// In the order they're drawn in, each over the ones before.
    pub pieces: [gsk::Path; 3],
    /// How much of what it's tied round it hides, up and down.
    pub half: f32,
    /// How wide the gaps are between the pieces.
    pub gap: f32,
}

/// Tied round something `post` wide with a line that's `line` wide.
pub fn hitch(post: f64, line: f64) -> Hitch {
    let gap = line * 0.3;
    // How slanted the piece on top is, how round its bends and the ends are.
    let (slant, bend, corner) = (line * 0.46, line * 0.62, line * 0.3);
    let half = line / 2.0;
    let (turn, beside) = (line + gap, half + gap);
    let length = slant.hypot(turn);
    let (sin, cos) = (slant / length, turn / length);
    let round = bend + beside;
    let out = post / 2.0 + line * 0.55;
    let straight = bend / ((-sin).acos() / 2.0).tan();
    let (bend_x, bend_y) = (slant + straight, -turn + bend);
    // Round something thin there's less room for the corners next to the bends.
    let inner = corner.min(out - bend_x).max(0.0);
    // Where the gap beside the upper bend becomes straight.
    let (from_x, from_y) = (bend_x - round * cos, bend_y - round * sin);
    let cut = |y: f64| {
        if y >= from_y {
            -slant / turn * y - beside * 1f64.hypot(slant / turn)
        } else {
            bend_x - (round * round - (y - bend_y).powi(2)).sqrt()
        }
    };
    let arc = |radius: f64, sweep: u8| format!("A {radius} {radius} 0 0 {sweep} ");
    // A turn that comes from the left and ends at the piece on top; or the
    // same upside down, on the other side.
    let side = |sign: f64| {
        let at = |x: f64, y: f64| format!("{} {} ", x * sign, y * sign);
        let (top, bottom, left) = (-turn - half, -turn + half, -out);
        let along = match (top < from_y, bottom > from_y) {
            (true, true) => format!("{}{}L ", arc(round, 0), at(from_x, from_y)),
            (true, false) => arc(round, 0),
            _ => "L ".into(),
        };
        format!(
            "M {}L {}{along}{}L {}{}{}L {}{}{}Z",
            at(left + corner, top),
            at(cut(top), top),
            at(cut(bottom), bottom),
            at(left + corner, bottom),
            arc(corner, 1),
            at(left, bottom - corner),
            at(left, top + corner),
            arc(corner, 1),
            at(left + corner, top),
        )
    };
    let over = {
        let at = |x: f64, y: f64| format!("{x} {y} ");
        let beside = |(x, y): (f64, f64), by: f64| at(x + cos * by, y + sin * by);
        let upper = (slant - sin * straight, -turn + cos * straight);
        let lower = (-slant + sin * straight, turn - cos * straight);
        let (a, z) = (-half, half);
        [
            format!("M {}L {}", at(out - corner, -turn + a), at(bend_x, -turn + a)),
            format!("{}{}L {}", arc(bend - a, 0), beside(upper, a), beside(lower, a)),
            format!("{}{}L {}", arc(bend + a, 1), at(-bend_x, turn + a), at(-out + inner, turn + a)),
            format!("{}{}L {}", arc(inner, 0), at(-out, turn + a + inner), at(-out, turn + z - corner)),
            format!("{}{}L {}", arc(corner, 0), at(-out + corner, turn + z), at(-bend_x, turn + z)),
            format!("{}{}L {}", arc(bend + z, 0), beside(lower, z), beside(upper, z)),
            format!("{}{}L {}", arc(bend - z, 1), at(bend_x, -turn + z), at(out - inner, -turn + z)),
            format!("{}{}L {}", arc(inner, 0), at(out, -turn + z - inner), at(out, -turn + a + corner)),
            format!("{}{}Z", arc(corner, 0), at(out - corner, -turn + a)),
        ]
        .concat()
    };
    let path = |drawn: String| gsk::Path::parse(&drawn).expect("the knot can be drawn");
    Hitch {
        pieces: [path(side(-1.0)), path(side(1.0)), path(over)],
        half: (1.5 * line + 2.0 * gap) as f32,
        gap: gap as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_the_same_upside_down() {
        for (post, line) in [(5.0, 5.0), (3.2, 3.2), (20.0, 10.0)] {
            let knot = hitch(post, line);
            let bounds = |path: &gsk::Path| path.bounds().expect("it has a size");
            let [lower, upper, over] = &knot.pieces;
            let near = |a: f32, b: f32| assert!((a - b).abs() < 0.05, "{a} and {b}");
            let (lower, upper, over) = (bounds(lower), bounds(upper), bounds(over));
            near(lower.y() + lower.height(), -upper.y());
            near(lower.x() + lower.width(), -upper.x());
            near(over.y() + over.height(), -over.y());
            near(over.x() + over.width(), -over.x());
            // The turns lie above and below the line, as far as it hides.
            near(-over.y(), knot.half - knot.gap);
        }
    }
}
