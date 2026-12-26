//! Which size of someone's camera or screen to ask for: no bigger than it's
//! shown, and no more than the connection takes.

use std::time::{Duration, Instant};

use super::{Source, line::Most};

/// The three sizes that LiveKit's server has of a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Low,
    Medium,
    High,
}

impl Most {
    /// What to ask the server for: which size, if any, and how many pictures a
    /// second at most.
    pub fn of(self, source: Source) -> (Option<Size>, Option<u32>) {
        let size = match self {
            Self::Whole => Some(Size::High),
            Self::Half if source != PHONES_SCREEN => Some(Size::Medium),
            Self::Half | Self::Quarter | Self::Few => Some(Size::Low),
            Self::Nothing => None,
        };
        // The server goes by how many pictures a second it counted at first. A
        // screen may have stood still then, so the fewest are asked for: of a
        // computer's every other picture, of a phone's every fourth.
        let pictures = match (self, source) {
            (Self::Quarter, PHONES_SCREEN) | (Self::Few, Source::Camera { computer: false }) => Some(10),
            (Self::Few, _) => Some(1),
            _ => None,
        };
        (size, pictures)
    }
}

/// It comes in two sizes only, so the small one is the half. In place of a
/// quarter there are fewer pictures.
const PHONES_SCREEN: Source = Source::Screen { computer: false };

/// How long a video must be shown small before a smaller one is asked for, and
/// out of sight before none is. To see it again its sender has to make a whole
/// picture, for everyone, which isn't worth it for a glance elsewhere.
const SMALLER_AFTER: Duration = Duration::from_secs(3);
const NONE_AFTER: Duration = Duration::from_secs(10);

/// How long a screen must come in another of its three sizes than is asked for
/// before it's taken for a window that is just that big. It's more likely that
/// the server begins with it, or that the connection holds it back.
const BELIEVED_AFTER: Duration = Duration::from_secs(5);

/// How much is asked for of one video: all of it, half or a quarter.
pub struct Asked {
    source: Source,
    /// What's enough for how it's shown.
    wanted: Option<Most>,
    /// What the server knows of.
    told: Option<Most>,
    /// Since when a smaller one would do.
    smaller: Option<Instant>,
    /// The shorter side of the whole picture; 0 until it's known.
    whole: i32,
    /// As its sender has said.
    said: i32,
    /// What it would be if just what's asked for came, and since when.
    doubted: Option<(i32, Instant)>,
    /// The same for what comes now, and for what may come at best.
    comes: i32,
    best: i32,
}

/// Whether that's one of the three sizes in which a video comes that's `whole`.
fn is_part(size: i32, whole: i32) -> bool {
    [1, 2, 4].iter().any(|part| (whole / part - size).abs() <= 1)
}

impl Asked {
    pub fn new(source: Source) -> Self {
        Self { source, wanted: None, told: None, smaller: None, whole: 0, said: 0, doubted: None, comes: 0, best: 0 }
    }

    fn is_screen(&self) -> bool {
        matches!(self.source, Source::Screen { .. })
    }

    /// A shared window can be any size and change it, so its size is told by
    /// what arrives, on its shorter side. When that's small for long because of
    /// the connection, the whole is taken for smaller, too, and at worst more
    /// is asked for than needed.
    pub fn arrives(&mut self, size: i32, now: Instant) {
        self.comes = size;
        if self.told == Some(Most::Nothing) {
            // It was asked for before that.
            return;
        }
        let whole = size * self.parts();
        self.doubted = (!self.is_as_asked() && is_part(size, self.whole)).then_some((whole, now));
        if self.doubted.is_none() {
            self.takes_for_whole(whole);
        }
    }

    /// The whole is that many times as big as what's asked for.
    fn parts(&self) -> i32 {
        match self.told {
            Some(Most::Quarter | Most::Few) if self.source != PHONES_SCREEN => 4,
            Some(Most::Half | Most::Quarter | Most::Few) => 2,
            _ => 1,
        }
    }

    /// Whether what comes is that, as far as the whole is known.
    fn is_as_asked(&self) -> bool {
        (self.comes * self.parts() - self.whole).abs() <= self.parts()
    }

    fn takes_for_whole(&mut self, whole: i32) {
        self.whole = whole;
        // It may still be the connection's fault.
        if whole > self.best || !is_part(self.comes, self.best) {
            self.best = whole;
        }
    }

    /// How big the whole picture is, as its sender has said, if it has. A
    /// shared window may have another size by now, so there it's only for the
    /// beginning.
    pub fn is(&mut self, whole: i32) {
        if whole > 0 && (!self.is_screen() || !self.known()) {
            self.whole = whole;
        }
        self.said = whole;
    }

    /// Whether it's known how big it is.
    pub fn known(&self) -> bool {
        self.whole > 0
    }

    /// It's shown at `size` now, on its shorter side.
    pub fn shown(&mut self, size: i32, now: Instant) {
        if let Some((whole, since)) = self.doubted {
            if self.is_as_asked() {
                // By now it is.
                self.arrives(self.comes, now);
            } else if now - since >= BELIEVED_AFTER {
                self.doubted = None;
                self.takes_for_whole(whole);
            }
        }
        if !self.known() {
            if self.wanted == Some(Most::Nothing) {
                // Whatever size it is, somebody looks now.
                self.want(Most::Whole, now);
            }
            return;
        }
        // Cameras may be stretched a little; small text can't.
        let needed = if self.is_screen() { size } else { size * 3 / 4 };
        let enough = if needed <= self.whole / 4 && self.source != PHONES_SCREEN {
            Most::Quarter
        } else if needed <= self.whole / 2 {
            Most::Half
        } else {
            Most::Whole
        };
        self.want(enough, now);
    }

    /// There's a use for this much of it now. More is asked for at once, less
    /// only after a while.
    pub fn want(&mut self, enough: Most, now: Instant) {
        let less = match self.wanted {
            Some(before) => enough < before,
            // It may not have its place yet, and the first pictures of a screen
            // not the size it'll get to, unless that's as its sender said.
            None => enough == Most::Nothing || (self.is_screen() && enough != Most::Whole && self.whole != self.said),
        };
        let patience = if enough == Most::Nothing { NONE_AFTER } else { SMALLER_AFTER };
        if less && now - *self.smaller.get_or_insert(now) < patience {
            return;
        }
        self.smaller = None;
        self.wanted = Some(enough);
    }

    /// What there's a use for, as far as that's known.
    pub fn wanted(&self) -> Most {
        self.wanted.unwrap_or_default()
    }

    /// The shorter side of what comes now, and of what may come at best; 0
    /// until that's known.
    pub fn sizes(&self) -> (i32, i32) {
        (self.comes, self.best)
    }

    /// The server starts afresh: it has forgotten what it was asked for.
    pub fn forgotten(&mut self) {
        self.told = None;
    }

    /// What to ask for now, if it's something else, when the connection takes
    /// `most`.
    pub fn ask(&mut self, most: Most) -> Option<Most> {
        if self.told.is_none() && self.wanted.is_none() && most == Most::Whole {
            return None;
        }
        let ask = self.wanted().min(most);
        if ask == Most::Nothing {
            self.doubted = None;
        }
        (self.told.replace(ask) != Some(ask)).then_some(ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: Source = Source::Camera { computer: true };
    const SCREEN: Source = Source::Screen { computer: true };

    /// A video that's looked at every half second.
    struct Shown {
        asked: Asked,
        now: Instant,
    }

    impl Shown {
        fn new(source: Source, whole: i32) -> Self {
            let mut asked = Asked::new(source);
            asked.is(whole);
            Self { asked, now: Instant::now() }
        }

        fn arrives(&mut self, size: i32) {
            self.asked.arrives(size, self.now);
        }

        fn change(&mut self, size: i32) -> Option<Most> {
            self.now += Duration::from_millis(500);
            self.asked.shown(size, self.now);
            self.asked.ask(Most::Whole)
        }

        /// What is asked for once it has been shown like that for long.
        fn settle(&mut self, size: i32) -> Option<Most> {
            (0..8).find_map(|_| self.change(size))
        }
    }

    #[test]
    fn a_small_window_is_not_mistaken_for_a_full_screen() {
        let mut shown = Shown::new(SCREEN, 0);
        assert_eq!(shown.settle(500), None, "nothing is known of it yet");
        shown.arrives(600);
        assert_eq!(shown.settle(500), Some(Most::Whole));
        // Shown in a corner.
        assert_eq!(shown.change(140), None, "it may be enlarged again right away");
        assert_eq!(shown.settle(140), Some(Most::Quarter));
        shown.arrives(150);
        assert_eq!(shown.settle(140), None);
        // The window grew.
        shown.arrives(270);
        assert_eq!(shown.settle(140), None);
        assert_eq!(shown.change(300), Some(Most::Half));
        shown.arrives(540);
        assert_eq!(shown.change(800), Some(Most::Whole));
    }

    #[test]
    fn a_slow_connection_gets_smaller_pictures_than_the_window_wants() {
        let mut shown = Shown::new(SCREEN, 1080);
        assert_eq!(shown.asked.ask(Most::Whole), None, "that's what comes by itself");
        assert_eq!(shown.asked.ask(Most::Half), Some(Most::Half), "even if it isn't known yet how it's shown");
        assert_eq!(shown.change(1000), Some(Most::Whole));
        assert_eq!(shown.asked.ask(Most::Few), Some(Most::Few));
        shown.arrives(270);
        assert_eq!(shown.asked.sizes(), (270, 1080));
        assert_eq!(shown.asked.ask(Most::Nothing), Some(Most::Nothing));
        assert_eq!(shown.asked.ask(Most::Whole), Some(Most::Whole));
        // The window needs less than there's room for.
        assert_eq!(shown.settle(200), Some(Most::Quarter));
        assert_eq!(shown.asked.ask(Most::Half), None);
        shown.asked.forgotten();
        assert_eq!(shown.asked.ask(Most::Half), Some(Most::Quarter));
    }

    #[test]
    fn a_small_tile_asks_for_a_small_camera_picture_at_once() {
        let mut shown = Shown::new(CAMERA, 720);
        assert_eq!(shown.change(240), Some(Most::Quarter));
        assert_eq!(shown.change(480), Some(Most::Half));
        assert_eq!(shown.change(470), None);
        assert_eq!(shown.change(500), Some(Most::Whole));
    }

    #[test]
    fn a_small_screen_is_asked_for_before_it_comes() {
        let mut shown = Shown::new(SCREEN, 1080);
        assert_eq!(shown.change(400), Some(Most::Half), "its sender has said how big it is");
        shown.arrives(540);
        assert_eq!(shown.change(400), None);
        assert_eq!(shown.change(600), Some(Most::Whole));
        // It's a window, smaller than it was said to be.
        let mut shown = Shown::new(SCREEN, 1080);
        assert_eq!(shown.change(400), Some(Most::Half));
        shown.arrives(350);
        assert_eq!(shown.change(400), Some(Most::Whole));
    }

    #[test]
    fn the_server_may_begin_with_another_size() {
        let mut shown = Shown::new(SCREEN, 1080);
        shown.arrives(270);
        assert_eq!(shown.asked.sizes(), (270, 0), "nobody knows yet");
        assert_eq!(shown.change(500), Some(Most::Half), "at once");
        shown.arrives(540);
        assert_eq!(shown.asked.sizes(), (540, 1080));
        // It's subscribed to anew.
        shown.asked.forgotten();
        for begins_with in [270, 1080] {
            assert_eq!(shown.settle(500), (begins_with == 270).then_some(Most::Half));
            shown.arrives(begins_with);
            assert_eq!(shown.settle(500), None, "the right one is on its way");
            shown.arrives(540);
            assert_eq!(shown.asked.sizes(), (540, 1080));
        }
        // The window has shrunk by half.
        shown.arrives(270);
        assert_eq!(shown.settle(500), None);
        assert_eq!(shown.settle(500), Some(Most::Whole));
        shown.arrives(540);
        assert_eq!(shown.settle(500), None);
        // By something else.
        shown.arrives(400);
        assert_eq!(shown.asked.sizes(), (400, 400));
        shown.arrives(700);
        assert_eq!(shown.change(300), None);
        assert_eq!(shown.settle(300), Some(Most::Half));
        shown.arrives(200);
        assert_eq!(shown.change(300), Some(Most::Whole), "at once");
    }

    #[test]
    fn what_comes_by_itself_may_be_the_right_size() {
        let mut shown = Shown::new(SCREEN, 1080);
        shown.arrives(540);
        assert_eq!(shown.change(500), Some(Most::Half));
        for _ in 0..4 {
            assert_eq!(shown.settle(500), None);
        }
        assert_eq!(shown.asked.sizes(), (540, 1080));
        // It was hidden before the right one came.
        assert_eq!(shown.change(200), None);
        assert_eq!(shown.settle(200), Some(Most::Quarter));
        assert_eq!(shown.asked.ask(Most::Nothing), Some(Most::Nothing));
        shown.now += BELIEVED_AFTER;
        assert_eq!(shown.change(500), Some(Most::Half));
    }

    #[test]
    fn what_nobody_sees_isnt_asked_for() {
        let mut shown = Shown::new(CAMERA, 720);
        let mut want = |enough| {
            shown.now += NONE_AFTER / 2;
            shown.asked.want(enough, shown.now);
            shown.asked.ask(Most::Whole)
        };
        assert_eq!(want(Most::Nothing), None, "it may not have its place yet");
        assert_eq!(want(Most::Nothing), None);
        assert_eq!(want(Most::Nothing), Some(Most::Nothing));
        assert_eq!(want(Most::Whole), Some(Most::Whole), "at once");
        assert_eq!(want(Most::Nothing), None);
        assert_eq!(want(Most::Whole), None, "it was just a glance elsewhere");
        assert_eq!(want(Most::Nothing), None);
    }

    #[test]
    fn what_never_came_is_asked_for_once_somebody_looks() {
        let mut asked = Asked::new(SCREEN);
        let start = Instant::now();
        asked.want(Most::Nothing, start);
        asked.want(Most::Nothing, start + NONE_AFTER);
        assert_eq!(asked.ask(Most::Whole), Some(Most::Nothing));
        // The last of what came by itself.
        asked.arrives(540, start + NONE_AFTER);
        assert!(!asked.known());
        asked.shown(500, start + NONE_AFTER * 2);
        assert_eq!(asked.ask(Most::Whole), Some(Most::Whole));
    }

    #[test]
    fn a_phones_screen_has_no_quarter() {
        let mut shown = Shown::new(PHONES_SCREEN, 1080);
        assert_eq!(shown.change(200), Some(Most::Half));
        shown.arrives(540);
        assert_eq!(shown.asked.ask(Most::Quarter), Some(Most::Quarter));
        assert_eq!(shown.asked.ask(Most::Few), Some(Most::Few));
        shown.now += BELIEVED_AFTER;
        assert_eq!(shown.change(500), Some(Most::Half), "it hasn't become a bigger one");
        assert_eq!(shown.asked.sizes(), (540, 1080));
        assert_eq!(shown.change(600), Some(Most::Whole));
        // There's no room for more from the beginning.
        let mut shown = Shown::new(PHONES_SCREEN, 0);
        assert_eq!(shown.asked.ask(Most::Quarter), Some(Most::Quarter));
        shown.arrives(540);
        assert_eq!(shown.asked.sizes(), (540, 1080));
    }

    #[test]
    fn the_server_is_asked_for_what_it_has() {
        assert_eq!(Most::Whole.of(SCREEN), (Some(Size::High), None));
        assert_eq!(Most::Half.of(CAMERA), (Some(Size::Medium), None));
        assert_eq!(Most::Few.of(SCREEN), (Some(Size::Low), Some(1)));
        assert_eq!(Most::Few.of(Source::Camera { computer: false }), (Some(Size::Low), Some(10)));
        let phones = [Most::Whole, Most::Half, Most::Quarter, Most::Few].map(|most| most.of(PHONES_SCREEN));
        let small = Some(Size::Low);
        assert_eq!(phones, [(Some(Size::High), None), (small, None), (small, Some(10)), (small, Some(1))]);
        assert_eq!(Most::Nothing.of(CAMERA), (None, None));
    }
}
