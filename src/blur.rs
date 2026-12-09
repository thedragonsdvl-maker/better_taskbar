//! Own blur: captures what is behind a panel, shrinks and blurs it, and hands it to the compositor.
//! Windows acrylic is not used because it renders completely black on some PCs.
use std::cell::{Cell, RefCell};
use windows::core::{Interface, Result};
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop};
use windows::UI::Composition::*;

const STEP: usize = 8;

pub struct Gpu {
    dev: CompositionGraphicsDevice,
    ctx: ID3D11DeviceContext,
}

impl Gpu {
    pub unsafe fn new(c: &Compositor) -> Result<Gpu> {
        let make = |t: D3D_DRIVER_TYPE| -> Result<Gpu> {
            let (mut d, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                t,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d),
                None,
                Some(&mut ctx),
            )?;
            let d: ID3D11Device = d.ok_or(windows::core::Error::from(E_FAIL))?;
            let dev = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d)?;
            Ok(Gpu {
                dev,
                ctx: ctx.ok_or(windows::core::Error::from(E_FAIL))?,
            })
        };
        make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))
    }
}

impl Gpu {
    /// A PNG icon as a brush.
    pub unsafe fn image(&self, c: &Compositor, file: &std::path::Path) -> Result<CompositionSurfaceBrush> {
        let bad = |e: &dyn std::fmt::Display| windows::core::Error::new(E_FAIL, format!("{}: {e}", file.display()));
        let f = std::fs::File::open(file).map_err(|e| bad(&e))?;
        let mut r = png::Decoder::new(std::io::BufReader::new(f)).read_info().map_err(|e| bad(&e))?;
        let mut px = vec![0; r.output_buffer_size()];
        let i = r.next_frame(&mut px).map_err(|e| bad(&e))?;
        if i.color_type != png::ColorType::Rgba || i.bit_depth != png::BitDepth::Eight {
            return Err(bad(&"not RGBA"));
        }
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            let m = |v: u8| (v as u32 * a / 255) as u8;
            (p[0], p[1], p[2]) = (m(p[2]), m(p[1]), m(p[0]));
        }
        let b = c.CreateSurfaceBrushWithSurface(&self.surface(&px, i.width, i.height)?)?;
        b.SetStretch(CompositionStretch::Fill)?;
        Ok(b)
    }

    /// Premultiplied BGRA pixels as a surface.
    pub unsafe fn surface(&self, px: &[u8], w: u32, h: u32) -> Result<CompositionDrawingSurface> {
        let size = Size { Width: w as f32, Height: h as f32 };
        let s = self.dev.CreateDrawingSurface(size, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        upload(&s, &self.ctx, px, w, h)?;
        Ok(s)
    }
}

/// A picture of a part of the screen, as BGRA pixels.
pub unsafe fn shot(r: RECT) -> Option<Vec<u8>> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    let mut bits = std::ptr::null_mut();
    let mut out = None;
    if let Ok(bmp) = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, bmp.into());
        if BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).is_ok() {
            let _ = GdiFlush();
            let mut v = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            v.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            out = Some(v);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, screen);
    out
}

unsafe fn upload(s: &CompositionDrawingSurface, ctx: &ID3D11DeviceContext, px: &[u8], w: u32, h: u32) -> Result<()> {
    let s: ICompositionDrawingSurfaceInterop = s.cast()?;
    let mut o = POINT::default();
    let tex: ID3D11Texture2D = s.BeginDraw(None, &mut o)?;
    let (x, y) = (o.x as u32, o.y as u32);
    let b = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
    ctx.UpdateSubresource(&tex, 0, Some(&b), px.as_ptr() as _, w * 4, 0);
    s.EndDraw()
}

/// The blurred image of a fixed screen area.
pub struct Backdrop {
    /// captured area, in screen coordinates
    src: RECT,
    /// size of the small image
    w: usize,
    h: usize,
    surface: CompositionDrawingSurface,
    pub brush: CompositionSurfaceBrush,
    ctx: ID3D11DeviceContext,
    /// the last capture before blurring, so new settings can be previewed on it
    raw: RefCell<Vec<f32>>,
    /// blur radius and saturation
    look: Cell<(usize, f32)>,
    last: RefCell<Vec<u8>>,
}

impl Backdrop {
    pub unsafe fn new(c: &Compositor, gpu: &Gpu, src: RECT) -> Result<Backdrop> {
        let w = ((src.right - src.left) as usize / STEP).max(1);
        let h = ((src.bottom - src.top) as usize / STEP).max(1);
        let surface = gpu.dev.CreateDrawingSurface(
            Size {
                Width: w as f32,
                Height: h as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        Ok(Backdrop {
            src,
            w,
            h,
            surface,
            brush,
            ctx: gpu.ctx.clone(),
            raw: Default::default(),
            look: Cell::new((5, 1.3)),
            last: Default::default(),
        })
    }

    /// Captures the area again. Takes a few milliseconds.
    pub unsafe fn refresh(&self) -> Result<()> {
        let Some(px) = self.grab() else { return Ok(()) };
        *self.raw.borrow_mut() = px;
        self.paint()
    }

    pub unsafe fn tune(&self, radius: usize, saturation: f32) {
        if self.look.replace((radius, saturation)) != (radius, saturation) && !self.raw.borrow().is_empty() {
            let _ = self.paint();
        }
    }

    unsafe fn paint(&self) -> Result<()> {
        let mut px = self.raw.borrow().clone();
        let (r, sat) = self.look.get();
        saturate(&mut px, sat);
        for _ in 0..3 {
            box_pass(&mut px, self.w, self.h, r, true);
            box_pass(&mut px, self.w, self.h, r.min(self.h / 2), false);
        }
        let out: Vec<u8> = px.chunks(3).flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255]).collect();
        if *self.last.borrow() == out {
            return Ok(());
        }
        upload(&self.surface, &self.ctx, &out, self.w as u32, self.h as u32)?;
        *self.last.borrow_mut() = out;
        Ok(())
    }

    unsafe fn grab(&self) -> Option<Vec<f32>> {
        let (fw, fh) = ((self.w * STEP) as i32, (self.h * STEP) as i32);
        let px = shot(RECT { right: self.src.left + fw, bottom: self.src.top + fh, ..self.src })?;
        let row = fw as usize * 4;
        let mut v = Vec::with_capacity(self.w * self.h * 3);
        for y in 0..self.h {
            for x in 0..self.w {
                let mut s = [0u32; 3];
                for j in (0..STEP).step_by(2) {
                    for i in (0..STEP).step_by(2) {
                        let k = (y * STEP + j) * row + (x * STEP + i) * 4;
                        for c in 0..3 {
                            s[c] += px[k + c] as u32;
                        }
                    }
                }
                let n = (STEP * STEP / 4) as f32;
                v.extend(s.map(|c| c as f32 / n));
            }
        }
        Some(v)
    }
}

fn saturate(px: &mut [f32], k: f32) {
    for p in px.chunks_mut(3) {
        let l = p[0] * 0.07 + p[1] * 0.72 + p[2] * 0.21;
        for c in p.iter_mut() {
            *c = (l + (*c - l) * k).clamp(0.0, 255.0);
        }
    }
}

/// Sliding average in one direction; three passes approximate a Gaussian blur.
fn box_pass(px: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, n, step, next) = if horizontal { (h, w, 3, w * 3) } else { (w, h, w * 3, 3) };
    let mut line = vec![0f32; n];
    let k = 1.0 / (2 * r + 1) as f32;
    for l in 0..lines {
        for c in 0..3 {
            let base = l * next + c;
            for (i, v) in line.iter_mut().enumerate() {
                *v = px[base + i * step];
            }
            let at = |i: isize| line[i.clamp(0, n as isize - 1) as usize];
            let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
            for i in 0..n as isize {
                px[base + i as usize * step] = sum * k;
                sum += at(i + r as isize + 1) - at(i - r as isize);
            }
        }
    }
}
