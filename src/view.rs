//! A pane of glass: shadow + blur + tint, with a transparent HTML page on top.
use crate::{app, apps, data_dir, rgba, v2, MSG_WEB};
use std::sync::mpsc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CreateCoreWebView2CompositionControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, WebMessageReceivedEventHandler};
use windows::core::{w, Error, Interface, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub struct View {
    /// position in the window (pixels)
    pub rect: RECT,
    /// the animated root (shadow + blur + content)
    pub root: ContainerVisual,
    pub content: ContainerVisual,
    /// layers that follow the panel size
    layers: Vec<Visual>,
    clip: Option<RectangleClip>,
    tint: Option<CompositionColorBrush>,
    back: Option<SpriteVisual>,
    shadow: Option<(SpriteVisual, f32)>,
    pub comp: ICoreWebView2CompositionController,
    pub ctl: ICoreWebView2Controller,
    pub web: ICoreWebView2,
}

impl View {
    pub unsafe fn restyle(&self, tint: Color, radius: f32) -> Result<()> {
        if let Some(t) = &self.tint {
            t.SetColor(tint)?;
        }
        if let Some(c) = &self.clip {
            let r = v2(radius, radius);
            c.SetTopLeftRadius(r)?;
            c.SetTopRightRadius(r)?;
            c.SetBottomLeftRadius(r)?;
            c.SetBottomRightRadius(r)?;
        }
        Ok(())
    }

    /// Page scale, set by hand because a panel can move between displays.
    pub unsafe fn zoom(&self, dpi: i32) -> Result<()> {
        let c: ICoreWebView2Controller3 = self.ctl.cast()?;
        c.SetShouldDetectMonitorScaleChanges(false)?;
        c.SetRasterizationScale(dpi as f64 / 96.0)
    }

    /// Uses the backdrop and the scale of another display.
    pub unsafe fn rebase(&self, brush: &CompositionSurfaceBrush, size: Vector2, dpi: i32) -> Result<()> {
        if let Some(b) = &self.back {
            b.SetBrush(brush)?;
            b.SetSize(size)?;
        }
        self.zoom(dpi)
    }

    /// Moves and resizes the panel.
    pub unsafe fn resize(&mut self, rect: RECT) -> Result<()> {
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let (fw, fh) = (w as f32, h as f32);
        self.rect = rect;
        for l in &self.layers {
            l.SetSize(v2(fw, fh))?;
        }
        if let Some(c) = &self.clip {
            c.SetRight(fw)?;
            c.SetBottom(fh)?;
        }
        if let Some((s, m)) = &self.shadow {
            s.SetSize(v2(fw - 2.0 * m, fh - 2.0 * m))?;
        }
        self.root.StopAnimation(&HSTRING::from("Offset"))?;
        self.root.SetOffset(Vector3 { X: rect.left as f32, Y: rect.top as f32, Z: 0.0 })?;
        self.ctl.SetBounds(RECT { left: 0, top: 0, right: w, bottom: h })
    }
}

pub struct Glass {
    pub brush: CompositionSurfaceBrush,
    /// how much the backdrop covers (the whole window)
    pub size: Vector2,
    pub tint: Color,
    pub radius: f32,
    pub shadow: bool,
}

fn wv(e: webview2_com::Error) -> Error {
    Error::new(E_FAIL, format!("WebView2: {e:?}"))
}

pub fn environment(dir: &std::path::Path) -> Result<ICoreWebView2Environment3> {
    let (tx, rx) = mpsc::channel();
    let d = HSTRING::from(dir.join("web").as_os_str());
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |h| unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &d, None, &h).map_err(webview2_com::Error::WindowsError) }),
        Box::new(move |e, v| {
            e?;
            let _ = tx.send(v);
            Ok(())
        }),
    )
    .map_err(wv)?;
    rx.recv().ok().flatten().ok_or(Error::from(E_FAIL))?.cast()
}

pub unsafe fn create(
    c: &Compositor,
    env: &ICoreWebView2Environment3,
    parent: &ContainerVisual,
    hwnd: HWND,
    kind: usize,
    rect: RECT,
    glass: Option<Glass>,
) -> Result<View> {
    let (w, h) = ((rect.right - rect.left) as f32, (rect.bottom - rect.top) as f32);
    let root = c.CreateContainerVisual()?;
    root.SetSize(v2(w, h))?;
    root.SetOffset(Vector3 {
        X: rect.left as f32,
        Y: rect.top as f32,
        Z: 0.0,
    })?;
    parent.Children()?.InsertAtTop(&root)?;

    let body = c.CreateContainerVisual()?;
    body.SetSize(v2(w, h))?;
    let mut layers: Vec<Visual> = vec![root.cast()?, body.cast()?];
    let (mut clip, mut shadow, mut brush, mut behind) = (None, None, None, None);
    if let Some(g) = glass {
        let r = v2(g.radius, g.radius);
        if g.shadow {
            let s = c.CreateDropShadow()?;
            s.SetBlurRadius(h * 0.045)?;
            s.SetColor(rgba(255, 0, 0, 0))?;
            s.SetOpacity(0.34)?;
            s.SetOffset(Vector3 { X: 0.0, Y: h * 0.008, Z: 0.0 })?;
            let sv = c.CreateSpriteVisual()?;
            let m = g.radius * 0.5;
            sv.SetSize(v2(w - 2.0 * m, h - 2.0 * m))?;
            sv.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
            sv.SetShadow(&s)?;
            root.Children()?.InsertAtBottom(&sv)?;
            shadow = Some((sv, m));
        }
        if g.radius > 0.0 {
            let k = c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, w, h, r, r, r, r)?;
            body.SetClip(&k)?;
            clip = Some(k);
        }
        let back = c.CreateSpriteVisual()?;
        back.SetSize(g.size)?;
        back.SetBrush(&g.brush)?;
        // the panel grows and moves, but the image behind it stays fixed on screen
        for (prop, f) in [
            ("Scale", "Vector3(1 / r.Scale.X, 1 / r.Scale.Y, 1)"),
            (
                "Offset",
                "Vector3(r.CenterPoint.X - (r.CenterPoint.X + r.Offset.X) / r.Scale.X, r.CenterPoint.Y - (r.CenterPoint.Y + r.Offset.Y) / r.Scale.Y, 0)",
            ),
        ] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(&HSTRING::from("r"), &root)?;
            back.StartAnimation(&HSTRING::from(prop), &e)?;
        }
        body.Children()?.InsertAtBottom(&back)?;
        behind = Some(back);
        let tint = c.CreateSpriteVisual()?;
        tint.SetSize(v2(w, h))?;
        let b = c.CreateColorBrushWithColor(g.tint)?;
        tint.SetBrush(&b)?;
        brush = Some(b);
        body.Children()?.InsertAtTop(&tint)?;
        layers.push(tint.cast()?);
    }
    let content = c.CreateContainerVisual()?;
    content.SetSize(v2(w, h))?;
    body.Children()?.InsertAtTop(&content)?;
    layers.push(content.cast()?);
    root.Children()?.InsertAtTop(&body)?;

    let (tx, rx) = mpsc::channel();
    let e2 = env.clone();
    CreateCoreWebView2CompositionControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |h| unsafe { e2.CreateCoreWebView2CompositionController(hwnd, &h).map_err(webview2_com::Error::WindowsError) }),
        Box::new(move |e, v| {
            e?;
            let _ = tx.send(v);
            Ok(())
        }),
    )
    .map_err(wv)?;
    let comp = rx.recv().ok().flatten().ok_or(Error::from(E_FAIL))?;
    comp.SetRootVisualTarget(&content)?;
    let ctl: ICoreWebView2Controller = comp.cast()?;
    ctl.cast::<ICoreWebView2Controller2>()?
        .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 })?;
    ctl.SetBounds(RECT {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    })?;
    ctl.SetIsVisible(true)?;
    let web = ctl.CoreWebView2()?;
    let s = web.Settings()?;
    s.SetAreDefaultContextMenusEnabled(false)?;
    s.SetAreDevToolsEnabled(false)?;
    s.SetIsZoomControlEnabled(false)?;
    s.SetIsStatusBarEnabled(false)?;
    if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
        s3.SetAreBrowserAcceleratorKeysEnabled(false)?;
    }
    web.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
        w!("blurdesk.example"),
        &HSTRING::from(data_dir().join("ui").as_os_str()),
        COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    )?;
    let mut tok = 0;
    web.add_WebMessageReceived(
        // messages are queued: WebView2 does not allow message loops (menus) inside its callback
        &WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
            if let (Some(a), Some(app)) = (a, app()) {
                let mut p = PWSTR::null();
                unsafe {
                    a.TryGetWebMessageAsString(&mut p)?;
                    app.queue.borrow_mut().push((kind, apps::take(p)));
                    let _ = PostMessageW(Some(app.bar), MSG_WEB, WPARAM(0), LPARAM(0));
                }
            }
            Ok(())
        })),
        &mut tok,
    )?;
    Ok(View {
        rect,
        root,
        content, layers, clip, shadow, tint: brush, back: behind,
        comp,
        ctl,
        web,
    })
}
