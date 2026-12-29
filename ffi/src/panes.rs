//! Where everybody is in a video call, for the phone apps: see the core's
//! `call::panes`. They hand in what they know about the display and whose
//! camera is on, and draw the rest. All of it is in points, or dp.

use tether_core::call::panes::{self, Kind, Pane};

/// The room there is.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct CallDisplay {
    pub width: f64,
    pub height: f64,
    /// What the phone needs at its edges for itself, for a camera or a clock.
    pub top: f64,
    pub left: f64,
    pub right: f64,
    /// Up to there from the upper edge, and from the lower one, something lies
    /// over the pictures.
    pub head: f64,
    pub foot: f64,
}

/// Who there is to see. A picture is so many times as high as it's wide.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CallPeople {
    /// Nothing for whoever has no camera on.
    pub others: Vec<Option<f64>>,
    pub you: Option<f64>,
    /// Which of the others is to be large, with everybody else small.
    pub large: Option<u32>,
    /// Which of them shares a screen, and what shape that is.
    pub sharer: Option<u32>,
    pub screen: f64,
    /// The corner you're in.
    pub right: bool,
    pub low: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PaneKind {
    /// It fills the display together with the others.
    Filling,
    /// It has the whole display.
    Whole,
    /// It lies over them.
    Small,
    /// It does as well, and doesn't move: there's no camera on.
    Round,
}

/// Where a picture is.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct CallPane {
    pub kind: PaneKind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A straight piece of the line, between pictures.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CallPiece {
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
    /// Who's above it and below it, or on its left and right: their voices
    /// shake it.
    pub beside: Vec<u32>,
    /// Whose colour it has. Without, it goes from one's to the other's.
    pub of: Option<u32>,
}

/// Where one piece meets another, and is tied round it.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct CallKnot {
    pub x: f64,
    pub y: f64,
    /// What it's tied round goes up and down, not across.
    pub upright: bool,
    pub of: u32,
}

/// Everybody goes by their number: the others as they were given, then you,
/// then the shared screen.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CallPanes {
    pub people: Vec<CallPane>,
    pub screen: Option<CallPane>,
    pub pieces: Vec<CallPiece>,
    pub knots: Vec<CallKnot>,
    /// The small ones on their own piece of the line, one after the other. It
    /// goes on to the edge of the display.
    pub strung: Vec<u32>,
    /// Who has the display to themselves: that's where it leads.
    pub beyond: Option<u32>,
}

impl From<Pane> for CallPane {
    fn from(Pane { kind, x, y, width, height }: Pane) -> Self {
        let kind = match kind {
            Kind::Filling => PaneKind::Filling,
            Kind::Whole => PaneKind::Whole,
            Kind::Small => PaneKind::Small,
            Kind::Round => PaneKind::Round,
        };
        Self { kind, x, y, width, height }
    }
}

#[uniffi::export]
pub fn call_panes(people: CallPeople, display: CallDisplay) -> CallPanes {
    let CallDisplay { width, height, top, left, right, head, foot } = display;
    let CallPeople { others, you, large, sharer, screen, right: on_the_right, low } = people;
    let people = panes::People {
        others,
        you,
        large: large.map(|at| at as usize),
        screen: sharer.map(|at| (at as usize, screen)),
        right: on_the_right,
        low,
    };
    let panes = panes::panes(&people, &panes::Display { width, height, top, left, right, head, foot });
    let pieces = panes.pieces.into_iter().map(|piece| CallPiece {
        from_x: piece.from.0,
        from_y: piece.from.1,
        to_x: piece.to.0,
        to_y: piece.to.1,
        beside: numbers(piece.beside),
        of: piece.of.map(|at| at as u32),
    });
    let knots = panes.knots.into_iter().map(|knot| CallKnot {
        x: knot.x,
        y: knot.y,
        upright: knot.upright,
        of: knot.of as u32,
    });
    CallPanes {
        people: panes.people.into_iter().map(CallPane::from).collect(),
        screen: panes.screen.map(CallPane::from),
        pieces: pieces.collect(),
        knots: knots.collect(),
        strung: numbers(panes.strung),
        beyond: panes.beyond.map(|at| at as u32),
    }
}

fn numbers(these: Vec<usize>) -> Vec<u32> {
    these.into_iter().map(|at| at as u32).collect()
}
