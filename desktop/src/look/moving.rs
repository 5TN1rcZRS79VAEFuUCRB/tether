//! Painting what looks different in the next frame already. GTK keeps the shape
//! of every path it has drawn for half a minute and longer, in case it's needed
//! again. A line that sways is a new path in every frame: that took 60 MB a
//! second, up to 2 GB. What cairo paints is gone with its frame.

use gtk::{cairo, gdk, graphene, gsk, prelude::*};

use super::line::{Point, point};

/// What a line is drawn with.
#[derive(Debug, Clone, Copy)]
pub enum Ink {
    One(gdk::RGBA),
    /// One colour until a point, another from the next one on.
    Two((Point, gdk::RGBA), (Point, gdk::RGBA)),
}

impl Ink {
    /// From one colour to another, or that one if they're the same.
    pub fn between(from: (Point, gdk::RGBA), to: (Point, gdk::RGBA)) -> Self {
        if from.1 == to.1 { Self::One(from.1) } else { Self::Two(from, to) }
    }

    fn dip(self, cairo: &cairo::Context) -> Result<(), cairo::Error> {
        match self {
            Self::One(colour) => cairo.set_source_color(&colour),
            Self::Two((from, one), (to, other)) => {
                let gradient = cairo::LinearGradient::new(from.0, from.1, to.0, to.1);
                for (at, colour) in [(0.0, one), (1.0, other)] {
                    let [red, green, blue, alpha] =
                        [colour.red(), colour.green(), colour.blue(), colour.alpha()].map(f64::from);
                    gradient.add_color_stop_rgba(at, red, green, blue, alpha);
                }
                cairo.set_source(&gradient)?;
            }
        }
        Ok(())
    }
}

/// Something within `area` that moves.
pub fn moving(
    snapshot: &gtk::Snapshot,
    area: &graphene::Rect,
    paint: impl FnOnce(&cairo::Context) -> Result<(), cairo::Error>,
) {
    // The pixels at its edges that are only partly covered are part of it.
    let cairo = snapshot.append_cairo(&area.inset_r(-1.0, -1.0));
    if let Err(error) = paint(&cairo) {
        tracing::debug!("can't paint: {error}");
    }
}

/// A line that moves.
pub fn moving_line(snapshot: &gtk::Snapshot, path: &gsk::Path, stroke: &gsk::Stroke, ink: Ink) {
    let Some(area) = path.stroke_bounds(stroke) else { return };
    moving(snapshot, &area, |cairo| {
        path.to_cairo(cairo);
        stroke.to_cairo(cairo);
        ink.dip(cairo)?;
        cairo.stroke()
    });
}

/// A line that stays as it is for as long as somebody has this.
#[expect(clippy::disallowed_methods)]
pub fn lasting_line(path: &gsk::Path, stroke: &gsk::Stroke, ink: Ink) -> Option<gsk::RenderNode> {
    let area = path.stroke_bounds(stroke)?;
    let snapshot = gtk::Snapshot::new();
    snapshot.push_stroke(path, stroke);
    match ink {
        Ink::One(colour) => snapshot.append_color(&colour, &area),
        Ink::Two((from, one), (to, other)) => {
            let stops = [gsk::ColorStop::new(0.0, one), gsk::ColorStop::new(1.0, other)];
            snapshot.append_linear_gradient(&area, &point(from), &point(to), &stops);
        }
    }
    snapshot.pop();
    snapshot.to_node()
}

/// A ring that's `across` wide on its outside: the graphics card draws those
/// without any path.
pub fn ring(snapshot: &gtk::Snapshot, middle: Point, across: f64, thick: f64, colour: gdk::RGBA) {
    if across <= 0.0 || thick <= 0.0 {
        return;
    }
    let half = across / 2.0;
    let area = graphene::Rect::new((middle.0 - half) as f32, (middle.1 - half) as f32, across as f32, across as f32);
    let outline = gsk::RoundedRect::from_rect(area, half as f32);
    snapshot.append_border(&outline, &[thick.min(half) as f32; 4], &[colour; 4]);
}
