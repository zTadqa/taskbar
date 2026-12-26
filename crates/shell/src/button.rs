//! The little piece of the bar that comes out first.
use crate::layout::MARGIN;
use crate::state::State;
use crate::surface::px;
use crate::ui::moves::{Kind, When};
use crate::ui::{g, Ctx};
use crate::views::bar;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Painter, Shape};
use smooth_core::button::{Button, HEIGHT, WIDTH};
use smooth_core::color::{Color, Palette};
use smooth_core::config::Edge;
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::rc::Rc;
use std::time::Instant;
use windows::core::Result;

const RADIUS: f32 = 7.0;
const LONG: f32 = WIDTH - 20.0;

// The far corners are beyond the screen until the button goes up with the bar.
fn place(st: &State, ctx: Ctx, b: Button) -> Rect {
    let depth = match b {
        Button::Up => MARGIN + bar::pill_height(st) + 5.0,
        Button::Away => -19.0,
        _ => 0.0,
    };
    let extra = if b == Button::Up { 0.0 } else { RADIUS };
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - depth - 11.0 } else { depth - extra };
    rect((ctx.w - LONG) / 2.0, y, LONG, 11.0 + extra)
}

pub fn target(st: &State, ctx: Ctx, b: Button) -> Rect {
    let r = place(st, ctx, b);
    let y = if st.cfg.bar.edge == Edge::Bottom { r.y - 3.0 } else { r.bottom() - 11.0 };
    rect(r.cx() - WIDTH / 2.0, y, WIDTH, HEIGHT)
}

fn palette(st: &State, ready: bool) -> Palette {
    let mut p = st.pal;
    if ready {
        let light = |c: Color| c.mix(Color::WHITE, 0.16);
        p.bar = (light(p.bar.0), light(p.bar.1));
    }
    p
}

fn arrow(p: &Painter, st: &State, up: bool, r: Rect) {
    let down = up == (st.cfg.bar.edge == Edge::Bottom);
    p.icon(if down { g::DOWN } else { g::UP }, r, 10.0, st.pal.text);
}

pub fn preview(p: &Painter, st: &State, ctx: Ctx, b: Button) {
    let r = place(st, ctx, b);
    let (a, z) = palette(st, b == Button::Armed).bar;
    p.fill_gradient(r, RADIUS.min(r.h / 2.0), &[(0.0, a), (1.0, z)], false);
    arrow(p, st, b == Button::Up, rect(r.x, r.y, r.w, 11.0));
}

pub struct Handle {
    pub glass: Glass,
    arrow: Layer,
    until: Instant,
    last: Option<(Button, bool, Rect)>,
}

impl Handle {
    pub fn new(gfx: &Rc<Gfx>, st: &State, ctx: Ctx, k: f32, style: &GlassStyle) -> Result<Self> {
        let glass = Glass::new(gfx, (ctx.w * k, ctx.h * k))?;
        glass.style(style, &st.pal, true)?;
        glass.without_edges()?;
        glass.set_anchor(0.0, if st.cfg.bar.edge == Edge::Top { 1.0 } else { 0.0 })?;
        let holder = gfx.compositor.CreateContainerVisual()?;
        let arrow = gfx.layer()?;
        holder.SetSize(windows_numerics::Vector2 { X: LONG * k, Y: 11.0 * k })?;
        holder.Children()?.InsertAtTop(&arrow.visual)?;
        glass.pin(&holder)?;
        glass.content.Children()?.InsertAtTop(&holder)?;
        glass.move_to(Shape { rect: px(place(st, ctx, Button::Away), k), radius: RADIUS * k }, None)?;
        glass.show()?;
        Ok(Self { glass, arrow, until: Instant::now(), last: None })
    }

    pub fn out(&self) -> bool {
        self.last.is_some_and(|(b, ..)| b != Button::Away)
    }

    pub fn move_to(&mut self, st: &State, ctx: Ctx, k: f32, motion: Motion, b: Button, hot: bool) -> Result<()> {
        let r = place(st, ctx, b);
        let ready = b == Button::Armed || b == Button::Up && hot;
        if self.last == Some((b, ready, r)) {
            return Ok(());
        }
        self.glass.tint(&palette(st, ready), true)?;
        self.arrow.paint(LONG, 11.0, k, |p| arrow(p, st, b == Button::Up, p.area()))?;
        let now = Instant::now();
        let down = (b == Button::Up) == (st.cfg.bar.edge == Edge::Bottom);
        let glyph = Kind::Glyph(if down { g::DOWN } else { g::UP });
        let click = matches!((self.last.map(|s| s.0), b), (Some(Button::Armed), Button::Up) | (Some(Button::Up), Button::Away));
        if click || ready && !self.last.is_some_and(|s| s.1) {
            let busy = self.until > now;
            if let Some((m, time)) = glyph.play(if click { When::Activate } else { When::Enter }, busy, motion) {
                crate::animation::animate(&self.arrow.visual, &m, 10. * k, time, busy)?;
                self.until = now + time;
            }
        }
        let spring = if b == Button::Away { Spring::new(24.0, 1.0) } else { Spring::new(26.0, 0.68) };
        self.glass.move_to(Shape { rect: px(r, k), radius: RADIUS * k }, (!motion.reduced).then_some(spring))?;
        self.last = Some((b, ready, r));
        Ok(())
    }
}
