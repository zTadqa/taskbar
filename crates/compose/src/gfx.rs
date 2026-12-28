//! Devices shared by the whole process, and surfaces to paint on.
use crate::painter::{Made, Painter, Shared};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HANDLE, HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2};

pub struct Gfx {
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    /// Made when there is something to paint; see `rest`.
    device: RefCell<Option<Rc<Device>>>,
    /// Windows would not take the pictures, so the device stays.
    stays: Cell<bool>,
    pub shared: Rc<Shared>,
    /// Changes when every surface must be painted again.
    generation: Cell<u64>,
    /// How often something was painted, how many surfaces were made or resized for it, and how long it took.
    pub work: Rc<Cell<(u32, u32, Duration)>>,
    /// The second device, for what opens, and whether this is that one.
    big: RefCell<Option<Rc<Gfx>>>,
    brief: bool,
    /// What was made of pictures for it.
    lent: RefCell<Vec<Weak<RefCell<Made>>>>,
    /// What all its layers show.
    faces: RefCell<Vec<Weak<Face>>>,
}

struct Device {
    d2d: ID2D1Device,
    d3d: ID3D11Device,
    surfaces: CompositionGraphicsDevice,
    id: u64,
}

/// No two are the same.
fn next() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Relaxed) + 1
}

/// Painting happens on the processor: a page is a few milliseconds of work, once, and every
/// movement after that belongs to the system compositor. A device on the graphics card paints no
/// faster and costs some 80 MB of driver memory, a dozen threads, and on laptops an awake card.
///
/// Even for a new figure on the clock it calls up to 14 threads to help, and keeps 0.9 MB for each. With `alone` it
/// paints on the calling thread: as quick for small things, two to three times slower for a page.
fn d3d_device(alone: bool) -> Result<ID3D11Device> {
    let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT | if alone { D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS } else { Default::default() };
    unsafe {
        let mut dev = None;
        let mut last = Error::empty();
        for kind in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
            match D3D11CreateDevice(None, kind, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut dev), None, None) {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        dev.ok_or(last)
    }
}

impl Gfx {
    /// The calling thread needs a dispatcher queue.
    pub fn new() -> Result<Rc<Gfx>> {
        let compositor = Compositor::new()?;
        let factory: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let shared = Rc::new(Shared::new(&factory)?);
        Self::make(compositor, factory, shared, Rc::default(), false)
    }
    fn make(compositor: Compositor, factory: ID2D1Factory1, shared: Rc<Shared>, work: Rc<Cell<(u32, u32, Duration)>>, brief: bool) -> Result<Rc<Gfx>> {
        let gfx = Rc::new(Gfx {
            compositor,
            shared,
            factory,
            device: Default::default(),
            stays: Default::default(),
            generation: Cell::new(next()),
            work,
            big: Default::default(),
            brief,
            lent: Default::default(),
            faces: Default::default(),
        });
        gfx.device()?;
        Ok(gfx)
    }
    fn device(&self) -> Result<Rc<Device>> {
        if let Some(d) = &*self.device.borrow() {
            return Ok(d.clone());
        }
        unsafe {
            let d3d = d3d_device(!self.brief)?;
            let d2d = self.factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let surfaces = self.compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let d = Rc::new(Device { d2d, d3d, surfaces, id: next() });
            *self.device.borrow_mut() = Some(d.clone());
            Ok(d)
        }
    }
    /// The device for what opens. It paints with every core, and once all that has closed it goes as a whole: Windows keeps
    /// the surfaces of a device that stays for as long as nothing else is painted with it, some 15 MB after a while.
    pub fn big(self: &Rc<Self>) -> Rc<Gfx> {
        if self.brief {
            return self.clone();
        }
        let mut big = self.big.borrow_mut();
        if big.is_none() {
            *big = Self::make(self.compositor.clone(), self.factory.clone(), self.shared.clone(), self.work.clone(), true).ok();
        }
        big.as_ref().unwrap_or(self).clone()
    }
    /// Whether that device is gone.
    pub fn rested(&self) -> bool {
        !self.brief && self.big.borrow().is_none()
    }
    /// Paint with it where nobody sees it. What takes long is not a page but its first one: the brushes are compiled, the
    /// threads get their memory, every letter and picture is brought in.
    pub fn rehearse(self: &Rc<Self>, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) {
        let _ = self.big().bitmap((w * scale).ceil() as u32, (h * scale).ceil() as u32, scale, draw);
    }
    /// Only what is needed to measure text.
    pub fn fonts() -> Result<Shared> {
        unsafe { Shared::new(&D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?) }
    }
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
    /// Whether it paints on the calling thread.
    pub(crate) fn alone(&self) -> bool {
        !self.brief
    }
    /// A picture lives on when its copy is of no more use, and must not keep it.
    pub(crate) fn lend(&self, made: &Rc<RefCell<Made>>) {
        let mut lent = self.lent.borrow_mut();
        lent.retain(|m| m.strong_count() > 0);
        lent.push(Rc::downgrade(made));
    }
    fn take_back(&self) {
        for m in self.lent.take().iter().filter_map(Weak::upgrade) {
            m.take();
        }
    }
    /// Which device pictures have to be on.
    pub(crate) fn device_id(&self) -> u64 {
        self.device.borrow().as_ref().map_or(0, |d| d.id)
    }
    /// Call when the display changes or painting fails. Returns true when everything must be repainted.
    pub fn recover(&self) -> bool {
        let big = self.big.borrow().as_ref().is_some_and(|b| b.recover());
        if self.device.borrow().as_ref().is_some_and(|d| unsafe { d.d3d.GetDeviceRemovedReason().is_err() }) {
            self.leave();
        }
        // What Windows has in its hands may be gone as well, also when something else was painted since.
        let lost = self.faces.borrow().iter().filter_map(Weak::upgrade).any(|f| f.painted.borrow().is_none() && f.size.get() != (0, 0));
        if lost {
            self.generation.set(next());
        }
        lost || big
    }
    fn leave(&self) {
        for f in self.faces.borrow().iter().filter_map(Weak::upgrade) {
            if f.painted.take().is_some() {
                f.copy.take();
                let _ = f.brush.SetSurface(None);
            }
        }
        self.take_back();
        self.device.take();
        self.stays.set(false);
    }
    /// Give back memory kept for speed; called when nothing is open.
    pub fn trim(&self) {
        self.big.take();
        self.take_back();
        self.shared.trim();
        if let Some(d) = &*self.device.borrow() {
            unsafe {
                d.d2d.ClearResources(0);
                if let Ok(d) = d.d3d.cast::<IDXGIDevice3>() {
                    d.Trim();
                }
            }
        }
    }
    /// Whether `rest` has something to do.
    pub fn awake(&self) -> bool {
        self.device.borrow().is_some() && !self.stays.get()
    }
    /// Nothing changes for now: hand what is on screen over to Windows, which goes on showing it, and let go of the device.
    /// That is 5 MB, and it takes 7 ms to paint the first thing after it. Call it again a moment later while it returns
    /// false: a copy takes the place of its picture only when it has surely arrived.
    pub fn rest(&self) -> bool {
        let Some(d) = self.device.borrow().clone().filter(|_| self.awake()) else { return true };
        let faces: Vec<_> = self.faces.borrow().iter().filter_map(Weak::upgrade).collect();
        let mut done = true;
        for f in &faces {
            if let (Some((_, from)), copy @ None) = (&*f.painted.borrow(), &mut *f.copy.borrow_mut()) {
                *copy = Still::new(&d.d3d, &self.compositor, from, f.size.get()).inspect_err(|_| self.stays.set(true)).ok();
                done = false;
            }
        }
        if done {
            for f in &faces {
                if f.painted.borrow().is_some() && f.copy.borrow().as_ref().is_some_and(|c| f.brush.SetSurface(&c.surface).is_ok()) {
                    f.painted.take();
                }
            }
            self.leave();
        }
        done
    }
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        let (visual, brush) = (self.compositor.CreateSpriteVisual()?, self.compositor.CreateSurfaceBrush()?);
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        visual.SetBrush(&brush)?;
        let face = Rc::new(Face { brush, painted: RefCell::default(), copy: RefCell::default(), size: Cell::default() });
        let mut faces = self.faces.borrow_mut();
        faces.retain(|f| f.strong_count() > 0);
        faces.push(Rc::downgrade(&face));
        Ok(Layer { visual, face, gfx: self.clone(), painted: Cell::new(0) })
    }
    pub(crate) fn bitmap(&self, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<(ID2D1DeviceContext, ID2D1Bitmap1)> {
        unsafe {
            let dc = self.device()?.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: w, height: h };
            let target = dc.CreateBitmap(size, None, 0, &props)?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 };
            draw(&mut Painter::new(&dc, self, base, scale, (w as f32 / scale, h as f32 / scale)));
            dc.EndDraw(None, None)?;
            Ok((dc, target))
        }
    }
    /// Paint into memory instead of on screen. Pixels are premultiplied BGRA.
    pub fn offscreen(&self, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<u8>> {
        let (dc, target) = self.bitmap(w, h, scale, draw)?;
        unsafe {
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
            let read = dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props)?;
            read.CopyFromBitmap(None, &target, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4));
            }
            read.Unmap()?;
            Ok(out)
        }
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        self.take_back();
    }
}

struct Face {
    brush: CompositionSurfaceBrush,
    /// What it was painted on, and by which device.
    painted: RefCell<Option<(u64, CompositionDrawingSurface)>>,
    /// On its way to Windows while there is still something painted, and what is shown after that.
    copy: RefCell<Option<Still>>,
    size: Cell<(i32, i32)>,
}
/// A picture that belongs to Windows. It needs neither the device nor anything else that painted it.
struct Still {
    surface: ICompositionSurface,
    _handle: Owned<HANDLE>,
}
impl Still {
    fn new(d3d: &ID3D11Device, c: &Compositor, from: &CompositionDrawingSurface, (w, h): (i32, i32)) -> Result<Still> {
        unsafe {
            let handle = Owned::new(DCompositionCreateSurfaceHandle((COMPOSITIONOBJECT_READ | COMPOSITIONOBJECT_WRITE) as u32, None)?);
            let factory: IDXGIFactoryMedia = d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w as u32,
                Height: h as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForCompositionSurfaceHandle(d3d, Some(*handle), &desc, None)?;
            from.cast::<ICompositionDrawingSurfaceInterop2>()?.CopySurface(&chain.GetBuffer::<ID3D11Texture2D>(0)?, 0, 0, None)?;
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
            Ok(Still { surface: c.cast::<ICompositorInterop>()?.CreateCompositionSurfaceForHandle(*handle)?, _handle: handle })
        }
    }
}

/// A piece of painted content: one visual, one surface.
pub struct Layer {
    pub visual: SpriteVisual,
    face: Rc<Face>,
    gfx: Rc<Gfx>,
    painted: Cell<u64>,
}

impl Layer {
    /// Paint `w`×`h` DIPs at `scale`. The surface is reused while the size stays the same.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let px = ((w * scale).ceil().max(1.0) as i32, (h * scale).ceil().max(1.0) as i32);
        let (f, d) = (&self.face, self.gfx.device()?);
        let (started, new) = (Instant::now(), f.size.get() != px);
        unsafe {
            let mut painted = f.painted.borrow_mut();
            let interop: ICompositionDrawingSurfaceInterop = match &*painted {
                Some((by, s)) if *by == d.id => {
                    let s: ICompositionDrawingSurfaceInterop = s.cast()?;
                    if new {
                        s.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                    }
                    s
                }
                _ => {
                    let s = d.surfaces.CreateDrawingSurface(Size { Width: px.0 as f32, Height: px.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
                    f.brush.SetSurface(&s)?;
                    let interop = s.cast()?;
                    *painted = Some((d.id, s));
                    interop
                }
            };
            f.copy.take();
            f.size.set(px);
            self.visual.SetSize(Vector2 { X: px.0 as f32, Y: px.1 as f32 })?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: at.x as f32, M32: at.y as f32 };
            dc.SetTransform(&base);
            dc.Clear(None);
            draw(&mut Painter::new(&dc, &self.gfx, base, scale, (w, h)));
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            let (paints, made, took) = self.gfx.work.get();
            self.gfx.work.set((paints + 1, made + new as u32, took + started.elapsed()));
            Ok(())
        }
    }
    /// Pixels that scale with the visual, for things that get magnified.
    pub fn stretch(&self) -> Result<()> {
        self.face.brush.SetStretch(CompositionStretch::Fill)
    }
    /// The device was replaced since this was painted.
    pub fn stale(&self) -> bool {
        self.painted.get() != self.gfx.generation()
    }
    pub fn brush(&self) -> &CompositionSurfaceBrush {
        &self.face.brush
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// After sleep the clock is painted first. That brings a device back while all the rest is still in the hands of Windows.
    #[test]
    fn what_windows_holds_is_painted_again() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        let gfx = Gfx::new()?;
        let (clock, rest) = (gfx.layer()?, gfx.layer()?);
        let paint = |l: &Layer| l.paint(20.0, 10.0, 1.0, |_| {});
        paint(&clock)?;
        paint(&rest)?;
        assert!(!gfx.recover() && !rest.stale(), "nothing was lost yet");
        while !gfx.rest() {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gfx.device.borrow().is_none(), "Windows has the pictures");
        paint(&clock)?;
        assert!(gfx.recover() && rest.stale() && clock.stale(), "they may be gone");
        paint(&clock)?;
        paint(&rest)?;
        assert!(!gfx.recover() && !rest.stale(), "once is enough");
        Ok(())
    }
}
