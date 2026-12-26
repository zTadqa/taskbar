//! A notification of another program, in the upper right corner of the screen.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_platform::notify::Note;

pub const W: f32 = 364.0;
const PAD: f32 = 14.0;
const FACE: f32 = 42.0;
const CLOSE: f32 = 28.0;
const TITLE: f32 = 20.0;
const SMALL: f32 = 12.5;
/// Two lines of the text.
const LINES: f32 = 34.0;
/// How wide the words can be.
const WORDS: f32 = W - PAD - FACE - 13.0 - 6.0 - CLOSE - 10.0;

fn body(n: &Note) -> String {
    if n.body.is_empty() && !n.title.is_empty() {
        n.app.clone()
    } else {
        n.body.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}
fn words(sh: &Shared, n: &Note) -> f32 {
    sh.measure(&body(n), SMALL, 400, Some(WORDS)).1.ceil().min(LINES)
}
pub fn size(st: &State, sh: &Shared, n: u8) -> (f32, f32) {
    let text = st.card(n).map_or(0.0, |c| TITLE + 1.0 + words(sh, &c.note));
    (W, text.max(FACE) + 2.0 * PAD)
}
pub fn draw(ui: &mut Ui, n: u8) {
    let (st, c) = (ui.st, ui.c);
    let Some(card) = st.card(n) else { return };
    let (note, all) = (&card.note, ui.p.area());
    ui.spot(all, &format!("{}: {}. {}", note.app, note.title, note.body), 0.0, Act::ToastOpen(n)).glow = None;
    ui.sender(note, rect(PAD, (all.h - FACE) / 2.0, FACE, FACE));
    let high = TITLE + 1.0 + words(ui.p.shared(), note);
    let (x, y) = (PAD + FACE + 13.0, (all.h - high) / 2.0);
    ui.text(if note.title.is_empty() { &note.app } else { &note.title }, rect(x, y, WORDS, TITLE), 13.5, 600, c.text);
    ui.para(&body(note), rect(x, y + TITLE + 1.0, WORDS, LINES), SMALL, c.dim);
    ui.icon_button(rect(W - 10.0 - CLOSE, 10.0, CLOSE, CLOSE), g::CLOSE, tr("Dismiss"), Act::ToastClose(n));
}
