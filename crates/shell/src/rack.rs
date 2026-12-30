//! A single camera for every hinge. Only the wallpaper and the narrow folded faces
//! live here. The sheet's controls and DWM pictures stay at their final resolution.
use crate::{
    surface::Cx,
    ui::Ui,
    views::{fold, topic},
};
use smooth_compose::{
    glass::{fade, go, span},
    Gfx, Layer,
};
use smooth_core::{
    color::Color,
    fold::{Fold, Leaf, EYE},
};
use smooth_motion::lift::{Curve, CLOSE, OPEN, TURN};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{core::*, UI::Composition::*};
use windows_numerics::{Matrix4x4, Vector2, Vector3};

pub fn shadow(v: &SpriteVisual, k: f32, blur: f32, y: f32, color: Color) -> Result<()> {
    let s = v.Compositor()?.CreateDropShadow()?;
    s.SetBlurRadius(blur * k)?;
    s.SetOffset(Vector3 { X: 0., Y: y * k, Z: 0. })?;
    s.SetColor(smooth_compose::glass::ui_color(color))?;
    s.SetMask(&v.Brush()?)?;
    v.SetShadow(&s)
}

pub struct Rack {
    pub root: ContainerVisual,
    camera: ContainerVisual,
    behind: Layer,
    add: Layer,
    faces: Vec<Face>,
    // Only while Win+Tab is open. Reversing a turn can reuse every wallpaper.
    previous: Option<(Fold, Vec<Face>)>,
    // Only the two surfaces changing between a sheet and a leaf. No copies of their pixels.
    blend: Option<(Instant, f32, Vec<SpriteVisual>)>,
    pub controls: Option<Box<crate::surface::Surface>>,
    pub layout: Fold,
    pub closing: Option<Instant>,
    /// Faded out, but not closed.
    pub away: bool,
    advancing: bool,
    full: Fold,
    art: Vec<u64>,
    hover: Option<usize>,
    query: String,
    reduced: bool,
}

#[derive(PartialEq)]
struct EmptyLabel {
    name: String,
    more: usize,
    dark: bool,
    polish: bool,
    size: [f32; 3],
}

struct Face {
    index: usize,
    layer: Layer,
    label: Layer,
    footer: Option<SpriteVisual>,
    // Empty desktops have neither icons nor counts that can go stale.
    empty_label: Option<EmptyLabel>,
    paths: [Curve; 5],
    since: Instant,
}

fn pose(f: &Fold, i: usize) -> Option<[f32; 5]> {
    if i == f.open {
        return Some([f.sheet.x, f.sheet.w, f.sheet.h, 0., 0.]);
    }
    f.leaves.iter().find(|l| l.index == i).map(|l| [l.face.x, l.face.w, l.face.h, l.z, l.angle])
}

/// Match the rest-to-rest Hermite curve used by the live DWM pictures.
pub(crate) fn glide(v: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, time: Duration, wait: Duration) -> Result<()> {
    if time.is_zero() {
        return smooth_compose::glass::put(v, name, to);
    }
    let v: CompositionObject = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(start) = from {
        a.InsertKeyFrame(0., start)?;
    }
    let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 1. / 3., Y: 0. }, Vector2 { X: 2. / 3., Y: 1. })?;
    a.InsertKeyFrameWithEasingFunction(1., to, &ease)?;
    a.SetDuration(span(time))?;
    if !wait.is_zero() {
        a.SetDelayTime(span(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    v.StartAnimation(name, &a)
}

fn label_gap(height: f32, n: usize, scale: f32, filtered: bool) -> (f32, f32) {
    // The last header line ends at 106. A search can shade the entire face.
    let header = (116. * scale).ceil();
    let footer = if n == 0 { 0. } else { (60. + n.min(6) as f32 * 40.) * scale };
    let gap = if filtered { 0. } else { (height * scale - header - footer).floor().max(0.) };
    (header, gap)
}

#[test]
fn compact_labels_preserve_the_bottom_icons_at_fractional_dpi() {
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for n in [0, 1, 4, 7, 32] {
            let (top, gap) = label_gap(806.4, n, scale, false);
            assert!(gap > 0. && gap.fract() == 0.);
            let used = 806.4 * scale - gap;
            assert!(used >= top && used < top + 301. * scale);
            if n > 0 {
                assert!(used - top >= (51. + 30. + (n.min(6) - 1) as f32 * 40.) * scale);
            }
            assert_eq!(label_gap(806.4, n, scale, true).1, 0.);
            assert_eq!(label_gap(100., n, scale, false).1, 0.);
        }
    }
}

impl Face {
    fn new(gfx: &Rc<Gfx>, index: usize, start: [f32; 5]) -> Result<Self> {
        let layer = gfx.layer()?;
        let label = gfx.layer()?;
        layer.visual.Children()?.InsertAtTop(&label.visual)?;
        layer.visual.SetRotationAxis(Vector3 { X: 0., Y: 1., Z: 0. })?;
        Ok(Self { index, layer, label, footer: None, empty_label: None, paths: start.map(|v| Curve::travel((v, 0.), v, 0., 0.)), since: Instant::now() })
    }

    fn paint(&self, cx: &Cx, f: &Fold, leaf: Option<Leaf>) -> Result<()> {
        let size = leaf.map_or(f.sheet, |l| l.face);
        let scale = if leaf.is_some() { cx.scale } else { cx.scale.min(0.55) };
        self.layer.paint(size.w, size.h, scale, |p| match leaf {
            Some(l) => fold::leaf(p, cx.st, f, l),
            None => fold::sheet(p, cx.st, f),
        })?;
        self.layer.stretch()?;
        let (height, v) = (size.h * cx.scale, &self.layer.visual);
        v.SetSize(Vector2 { X: size.w * cx.scale, Y: height })?;
        v.SetCenterPoint(Vector3 { X: 0., Y: height / 2., Z: 0. })?;
        self.label.visual.SetIsVisible(leaf.is_some())?;
        Ok(())
    }

    // Leave the transparent middle out of the backing texture. The footer still
    // lands at its original physical pixel, independent of DPI and hover.
    fn paint_label(&mut self, cx: &Cx, f: &Fold, mut leaf: Leaf) -> Result<()> {
        let k = cx.scale;
        let windows = cx.st.desk_windows(leaf.index).len();
        let filtered = !cx.st.draft(crate::state::Field::Filter).is_empty();
        let empty = (windows == 0 && !filtered).then(|| EmptyLabel {
            name: cx.st.desktops.name(leaf.index),
            more: leaf.more,
            dark: cx.st.pal.dark,
            polish: smooth_core::i18n::polish(),
            size: [leaf.face.w, leaf.face.h, k],
        });
        if empty.is_some() && self.empty_label == empty && !self.label.stale() {
            return Ok(());
        }
        self.empty_label = None;
        let (header, gap) = label_gap(leaf.face.h, windows, k, filtered);
        leaf.face.h -= gap / k;
        let v = &self.label.visual;
        if let Some(old) = self.footer.take() {
            v.Children()?.Remove(&old)?;
        }
        self.label.paint(leaf.face.w, leaf.face.h, k, |p| fold::label(&Ui::new(p, cx.st, cx.ctx), f, leaf))?;
        if gap > 0. && windows > 0 {
            let size = v.Size()?;
            let footer = smooth_compose::parts::slice(cx.gfx, &self.label, smooth_core::rect(0., header, size.X, size.Y - header))?;
            footer.SetOffset(Vector3 { X: 0., Y: header + gap, Z: 0. })?;
            v.SetSize(Vector2 { X: size.X, Y: header })?;
            v.Children()?.InsertAtBottom(&footer)?;
            self.footer = Some(footer);
        }
        self.empty_label = empty;
        Ok(())
    }

    fn aim(&mut self, target: [f32; 5], stage_height: f32, k: f32, time: f32, now: Instant) -> Result<()> {
        let elapsed = now.saturating_duration_since(self.since).as_secs_f32();
        let v = &self.layer.visual;
        let size = v.Size()?;
        let names = [h!("Offset.X"), h!("Scale.X"), h!("Scale.Y"), h!("Offset.Z"), h!("RotationAngle")];
        let factors = [k, k / size.X, k / size.Y, k, 1.];
        let c = v.Compositor()?;
        // An animation only takes hold a frame later. Until then the face must be where it was,
        // at its new size too.
        let from = self.paths.each_ref().map(|path| path.at(elapsed));
        let now_at: [f32; 5] = std::array::from_fn(|i| (if time > 0. { from[i].0 } else { target[i] }) * factors[i]);
        for name in names {
            v.StopAnimation(name)?;
        }
        v.SetOffset(Vector3 { X: now_at[0], Y: (stage_height * k - size.Y) / 2., Z: now_at[3] })?;
        v.SetScale(Vector3 { X: now_at[1], Y: now_at[2], Z: 1. })?;
        v.SetRotationAngle(now_at[4])?;
        for i in 0..5 {
            let from = from[i];
            let to = target[i];
            // Hover may alter just one hinge. Leave all other in-flight channels on schedule.
            let path = &mut self.paths[i];
            *path = if time > 0. && path.target == to && elapsed < path.end { path.retarget(elapsed, to) } else { Curve::travel(from, to, 0., time) };
            if path.end <= 0. || from == (to, 0.) {
                continue;
            }
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0., from.0 * factors[i])?;
            // Use the actual polynomial sent to DWM, including the braking segment.
            for (j, (t, [x, u, ..])) in path.pieces.iter().enumerate() {
                let (end, y, v) = path.pieces.get(j + 1).map_or((path.end, to, 0.), |(t, [x, v, ..])| (*t, *x, *v));
                if (y - x).abs() < 1e-5 {
                    a.InsertKeyFrame(end / path.end, y * factors[i])?;
                } else {
                    let q = (end - t) / (3. * (y - x));
                    let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 1. / 3., Y: u * q }, Vector2 { X: 2. / 3., Y: 1. - v * q })?;
                    a.InsertKeyFrameWithEasingFunction(end / path.end, y * factors[i], &ease)?;
                }
            }
            a.SetDuration(span(Duration::from_secs_f32(path.end.max(0.001))))?;
            a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
            v.StartAnimation(names[i], &a)?;
        }
        self.since = now;
        Ok(())
    }
}

impl Rack {
    pub fn new(cx: &Cx) -> Result<Self> {
        let c = &cx.gfx.compositor;
        let root = c.CreateContainerVisual()?;
        let camera = c.CreateContainerVisual()?;
        let behind = cx.gfx.layer()?;
        let add = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&behind.visual)?;
        root.Children()?.InsertAtTop(&camera)?;
        root.Children()?.InsertAtTop(&add.visual)?;
        add.paint(48., 48., cx.scale, |p| fold::plus(p, cx.st))?;
        let full = fold::layout(cx.st, cx.ctx, true);
        Ok(Self {
            root,
            camera,
            behind,
            add,
            faces: vec![],
            previous: None,
            blend: None,
            controls: None,
            layout: full.clone(),
            closing: None,
            away: false,
            advancing: false,
            full,
            art: vec![],
            hover: None,
            query: String::new(),
            reduced: cx.motion.reduced,
        })
    }

    /// Cache the wallpaper surfaces with the rest of the style. Nothing is attached
    /// to the screen or animated until the shortcut arrives.
    pub fn prepare(cx: &Cx) -> Result<Self> {
        let mut rack = Self::new(cx)?;
        rack.place(cx, topic::ALL, false, true)?;
        Ok(rack)
    }

    fn detach_blend(&mut self) -> Option<(Instant, f32)> {
        let (since, amount, layers) = self.blend.take()?;
        for layer in layers {
            let _ = layer.Parent().and_then(|v| v.Children()).and_then(|c| c.Remove(&layer));
        }
        Some((since, amount))
    }

    #[cfg(test)]
    pub fn blending(&self) -> usize {
        self.blend.as_ref().map_or(0, |(_, _, v)| v.len())
    }

    pub fn drop_previous(&mut self) {
        self.detach_blend();
        self.previous = None;
    }

    pub fn place(&mut self, cx: &Cx, dirty: u32, opening: bool, prepare: bool) -> Result<()> {
        let (k, st) = (cx.scale, cx.st);
        let f = fold::layout(st, cx.ctx, false);
        let start = self.faces.is_empty() || opening;
        let returning = self.closing.take().is_some();
        self.away &= !(start || returning);
        let turn = self.layout.open != f.open;
        if self.advancing && st.desktops.pending.is_some() && !opening && !turn && f.stage == self.layout.stage && dirty != topic::ALL && !self.behind.stale() {
            return Ok(());
        }
        let reversed = std::mem::take(&mut self.advancing);
        let geometry = reversed || start || returning || f != self.layout || self.reduced != cx.motion.reduced;
        let invalid = self.art != st.desktops.art || dirty == topic::ALL || self.behind.stale() || self.layout.stage != f.stage;
        if invalid {
            self.drop_previous();
        }
        let paint = self.faces.is_empty() || turn || f.sheet != self.layout.sheet || invalid;
        let query = st.draft(crate::state::Field::Filter);
        let count_changed = self.faces.len() != f.leaves.len() + 1;
        let sides = paint || count_changed || self.query != query || dirty & (topic::ICONS | topic::EDIT | topic::APPS) != 0;
        if !geometry && !sides {
            return Ok(());
        }
        self.full = fold::layout(st, cx.ctx, true);
        self.reduced = cx.motion.reduced;
        let stage = f.stage.scale(k);
        if paint {
            self.root.SetSize(Vector2 { X: stage.w, Y: stage.h })?;
            self.root.SetOffset(Vector3 { X: stage.x, Y: stage.y, Z: 0. })?;
            let d = EYE * k;
            self.camera.SetTransformMatrix(Matrix4x4 { M11: 1., M22: 1., M33: 1., M44: 1., M31: -stage.w / (2. * d), M32: -stage.h / (2. * d), M34: -1. / d, ..Default::default() })?;
            // The sheets keep clear of the bar, what lies behind them covers the whole screen.
            let (w, h) = (cx.ctx.w, cx.ctx.h);
            // A shared wallpaper fills the whole stage independently of its open sheet.
            let same = !invalid && turn && self.art.get(f.open).is_some_and(|id| self.art.get(self.layout.open) == Some(id));
            if !same || self.faces.is_empty() {
                self.behind.paint(w, h, (480. / w).min(k), |p| fold::background(p, st, &f))?;
                self.behind.stretch()?;
            }
            self.behind.visual.SetSize(Vector2 { X: w * k, Y: h * k })?;
            self.behind.visual.SetOffset(Vector3 { X: -stage.x, Y: -stage.y, Z: 0. })?;
            self.art.clone_from(&st.desktops.art);
        }
        let time = if self.reduced {
            0.
        } else if start || returning {
            OPEN
        } else if !turn {
            cx.motion.content_in().as_secs_f32()
        } else {
            TURN
        };
        let kids = self.camera.Children()?;
        // Their order changes only with the open one: a pointer passing over them must not rebuild it.
        let restack = start || returning || turn || count_changed;
        let last_blend = if restack || self.reduced { self.detach_blend() } else { None };
        let mut reuse = false;
        if restack {
            kids.RemoveAll()?;
            if turn && !start && !returning && !invalid {
                let mut other = match self.previous.take() {
                    Some((previous, faces)) => {
                        reuse = previous.open == f.open
                            && previous.sheet == f.sheet
                            && previous.leaves.len() == f.leaves.len()
                            && previous.leaves.iter().zip(&f.leaves).all(|(a, b)| a.index == b.index && a.face.w == b.face.w && a.face.h == b.face.h && a.angle.signum() == b.angle.signum())
                            && faces.iter().all(|a| !a.layer.stale());
                        faces
                    }
                    None => Vec::new(),
                };
                // Keep the position and velocity of each physical hinge, not those of the cached page.
                for face in &mut other {
                    if let Some(last) = self.faces.iter().find(|a| a.index == face.index) {
                        face.paths.clone_from(&last.paths);
                        face.since = last.since;
                    } else if let Some(to) = pose(&self.full, face.index) {
                        face.paths = to.map(|v| Curve::travel((v, 0.), v, 0., 0.));
                    }
                }
                self.previous = Some((self.layout.clone(), std::mem::replace(&mut self.faces, other)));
            }
            self.faces.retain(|a| pose(&f, a.index).is_some());
        }
        for (i, leaf) in f.leaves.iter().map(|l| (l.index, Some(*l))).chain([(f.open, None)]) {
            let to = pose(&f, i).unwrap();
            let face = if let Some(n) = self.faces.iter().position(|a| a.index == i) {
                &mut self.faces[n]
            } else {
                let from = pose(&self.full, i).unwrap_or(to);
                let mut fresh = Face::new(cx.gfx, i, from)?;
                if let Some(last) = self.previous.as_ref().and_then(|(_, faces)| faces.iter().find(|a| a.index == i)) {
                    fresh.paths.clone_from(&last.paths);
                    fresh.since = last.since;
                }
                self.faces.push(fresh);
                self.faces.last_mut().unwrap()
            };
            if (paint || count_changed) && !reuse {
                face.paint(cx, &f, leaf)?;
            }
            if turn && !start {
                // A page can come back before its initial fade has finished.
                fade(&face.layer.visual, None, 1., Duration::ZERO, Duration::ZERO)?;
            }
            if let Some(l) = leaf.filter(|_| sides) {
                if invalid {
                    face.empty_label = None;
                }
                face.paint_label(cx, &f, l)?;
                // A reused label may still be fading from a previous turn.
                if turn {
                    fade(&face.label.visual, None, 1., Duration::ZERO, Duration::ZERO)?;
                }
                // Let the outgoing sheet narrow before its label appears.
                if !start && !self.reduced && self.layout.open == i {
                    glide(&face.label.visual, h!("Opacity"), Some(0.), 1., Duration::from_millis(90), Duration::from_millis(190))?;
                }
            }
            let over = st.desktops.hover == Some(i);
            if turn || over != (self.hover == Some(i)) || self.reduced && over {
                let lift = if over && !self.reduced { -4. * k } else { 0. };
                go(&face.label.visual, h!("Offset.Y"), None, lift, cx.motion.feedback(), Duration::ZERO)?;
            }
            if geometry && !prepare && restack {
                kids.InsertAtTop(&face.layer.visual)?;
            }
        }
        if turn && !start && !returning && !self.reduced && !invalid {
            // A narrow sharp crop stretched across the old wide sheet would flash on the
            // first frame. Fade its cached brush with the same hinge, below the new label.
            if let Some((last, faces)) = &self.previous {
                // Finish the extra wallpaper layers before the live tiles reach full size.
                let duration = Duration::from_millis(96);
                let now = Instant::now();
                let amount = last_blend.filter(|_| reuse).map_or(1., |(since, initial)| {
                    // A quick A-B-A exchanges the two brushes. Keep their visible weights.
                    let p = (now.duration_since(since).as_secs_f32() / duration.as_secs_f32()).min(1.);
                    1. - initial * (1. - p * p * (3. - 2. * p))
                });
                let mut layers = Vec::with_capacity(2);
                for index in [last.open, f.open] {
                    let Some(old) = faces.iter().find(|a| a.index == index) else { continue };
                    let Some(face) = self.faces.iter().find(|a| a.index == index) else { continue };
                    let layer = cx.gfx.compositor.CreateSpriteVisual()?;
                    layer.SetBrush(&old.layer.visual.Brush()?)?;
                    layer.SetSize(face.layer.visual.Size()?)?;
                    glide(&layer, h!("Opacity"), Some(amount), 0., duration, Duration::ZERO)?;
                    face.layer.visual.Children()?.InsertAtBottom(&layer)?;
                    layers.push(layer);
                }
                self.blend = Some((now, amount, layers));
            }
        }
        if geometry && !prepare {
            // Painting a newly selected wallpaper can take a frame. Sample only after painting.
            let now = Instant::now();
            for face in &mut self.faces {
                let i = face.index;
                let Some(to) = pose(&f, i) else { continue };
                if !restack && !paint && !self.reduced && face.paths.iter().zip(to).all(|(path, end)| path.target == end) {
                    continue;
                }
                if start && !returning {
                    face.paths = pose(&self.full, i).unwrap_or(to).map(|v| Curve::travel((v, 0.), v, 0., 0.));
                }
                face.aim(to, f.stage.h, k, time, now)?;
            }
        }
        self.hover = st.desktops.hover;
        if restack || paint || self.layout.add.y != f.add.y {
            self.add.visual.StopAnimation(h!("Offset.X"))?;
            self.add.visual.SetOffset(Vector3 { X: f.add.x * k, Y: (f.add.y - f.stage.y) * k, Z: 0. })?;
        } else if self.layout.add.x != f.add.x {
            go(&self.add.visual, h!("Offset.X"), None, f.add.x * k, cx.motion.feedback(), Duration::ZERO)?;
        }
        if !prepare && (start || returning || turn && self.reduced) {
            self.light(if returning { None } else { Some(0.) }, 1., Duration::from_millis(if self.reduced { 65 } else { 120 }), Duration::ZERO)?;
        }
        query.clone_into(&mut self.query);
        self.layout = f;
        Ok(())
    }

    /// Each on its own. A fade of them all together makes the compositor draw the whole screen aside in every frame.
    fn light(&self, from: Option<f32>, to: f32, time: Duration, wait: Duration) -> Result<()> {
        for l in [&self.behind, &self.add].into_iter().chain(self.faces.iter().map(|f| &f.layer)) {
            glide(&l.visual, h!("Opacity"), from, to, time, wait)?;
        }
        Ok(())
    }

    /// Start unfolding under the live windows while Explorer confirms the switch.
    /// A refusal retargets the same curves to the chooser in place().
    pub fn begin_open(&mut self, k: f32) -> Result<()> {
        if self.reduced || self.closing.is_some() || self.advancing {
            return Ok(());
        }
        self.advancing = true;
        let now = Instant::now();
        for face in &mut self.faces {
            if let (Some(at), Some(end)) = (pose(&self.layout, face.index), pose(&self.full, face.index)) {
                let part = std::array::from_fn(|i| at[i] + (end[i] - at[i]) * 0.28);
                face.aim(part, self.full.stage.h, k, TURN, now)?;
            }
        }
        Ok(())
    }

    pub fn step_back(&mut self, time: Duration) -> Result<()> {
        self.away = true;
        self.light(None, 0., time, Duration::ZERO)
    }

    pub fn close(&mut self, k: f32, unfold: bool, wait: Duration, time: Duration) -> Result<()> {
        if self.closing.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        self.advancing = false;
        if !self.reduced && unfold {
            for face in &mut self.faces {
                if let Some(to) = pose(&self.full, face.index) {
                    face.aim(to, self.full.stage.h, k, CLOSE, now)?;
                }
            }
        }
        let (wait, time) = if self.reduced { (Duration::ZERO, time.min(Duration::from_millis(65))) } else { (wait, time) };
        self.light(None, 0., time, wait)?;
        self.closing = Some(now + wait + time);
        Ok(())
    }
}
