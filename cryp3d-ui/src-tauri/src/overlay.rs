use crate::math::Vec2;

#[derive(Debug, Clone)]
pub struct EspBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub health_ratio: f32,
    pub name: String,
    pub foot: Vec2,
    pub chams_polys: Vec<Vec<(i32, i32)>>,
}

#[derive(Debug, Clone, Default)]
pub struct OverlayFrame {
    pub boxes: Vec<EspBox>,
    pub draw_boxes: bool,
    pub draw_tracers: bool,
    pub draw_chams: bool,
    pub draw_life: bool,
    pub box_color: (u8, u8, u8),
    pub fov_radius_px: Option<i32>,
}

#[cfg(target_os = "windows")]
mod win32_overlay {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
        CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, FillRect, GdiFlush, GetDC,
        GetStockObject, LineTo, MoveToEx, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
        TextOutW, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
        NULL_BRUSH, PS_SOLID, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
        GetClientRect, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
        PeekMessageW, RegisterClassExW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
        TranslateMessage, GW_OWNER, HWND_TOPMOST, LWA_COLORKEY, MSG, PM_REMOVE,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    #[repr(C)]
    struct BlendFunction {
        blend_op: u8,
        blend_flags: u8,
        source_constant_alpha: u8,
        alpha_format: u8,
    }

    #[repr(C)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn UpdateLayeredWindow(
            hwnd: HWND,
            hdc_dst: HDC,
            ppt_dst: *const POINT,
            psize: *const Size,
            hdc_src: HDC,
            ppt_src: *const POINT,
            cr_key: u32,
            pblend: *const BlendFunction,
            dw_flags: u32,
        ) -> i32;
        fn SetThreadDpiAwarenessContext(dpi_context: *mut c_void) -> *mut c_void;
    }

    const ULW_ALPHA: u32 = 0x0000_0002;
    const AC_SRC_OVER: u8 = 0x00;
    const AC_SRC_ALPHA: u8 = 0x01;
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

    const CLASS_NAME: &[u16] = &[
        b'C' as u16, b'r' as u16, b'y' as u16, b'p' as u16, b'3' as u16, b'd' as u16,
        b'O' as u16, b'v' as u16, b'l' as u16, 0,
    ];

    fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    struct FindTargetData {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        let data = &mut *(lparam as *mut FindTargetData);
        let mut win_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut win_pid);
        if win_pid == data.pid
            && IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
        {
            let mut rc: RECT = zeroed();
            if GetClientRect(hwnd, &mut rc) != 0 && (rc.right - rc.left) > 100 && (rc.bottom - rc.top) > 100 {
                data.hwnd = hwnd;
                return 0;
            }
        }
        1
    }

    pub fn find_target_window(pid: u32) -> Option<(HWND, RECT, bool)> {
        unsafe {
            let mut data = FindTargetData {
                pid,
                hwnd: null_mut(),
            };
            EnumWindows(Some(enum_windows_cb), &mut data as *mut _ as LPARAM);
            if data.hwnd.is_null() {
                return None;
            }
            let mut rc: RECT = zeroed();
            if GetClientRect(data.hwnd, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT { x: rc.left, y: rc.top };
            ClientToScreen(data.hwnd, &mut pt);
            let screen_rc = RECT {
                left: pt.x,
                top: pt.y,
                right: pt.x + (rc.right - rc.left),
                bottom: pt.y + (rc.bottom - rc.top),
            };
            let focused = GetForegroundWindow() == data.hwnd;
            Some((data.hwnd, screen_rc, focused))
        }
    }

    pub struct OverlayWindow {
        hwnd: HWND,
        mem_dc: HDC,
        bmp: HBITMAP,
        old_bmp: HGDIOBJ,
        dib_bits: *mut u32,
        win11_mode: bool,
        visible: bool,
        last_rect: RECT,
        width: i32,
        height: i32,
    }

    impl Drop for OverlayWindow {
        fn drop(&mut self) {
            unsafe {
                if !self.mem_dc.is_null() && !self.old_bmp.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = null_mut();
                }
                if !self.bmp.is_null() {
                    DeleteObject(self.bmp as HGDIOBJ);
                }
                if !self.mem_dc.is_null() {
                    DeleteDC(self.mem_dc);
                }
                if !self.hwnd.is_null() {
                    DestroyWindow(self.hwnd);
                }
            }
        }
    }

    impl OverlayWindow {
        #[allow(dead_code)]
        pub fn new() -> Result<Self, String> {
            Self::new_with_mode(false)
        }

        pub fn new_with_mode(win11_mode: bool) -> Result<Self, String> {
            unsafe {
                if win11_mode {
                    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as *mut c_void);
                }

                let hinst = GetModuleHandleW(null());
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinst,
                    lpszClassName: CLASS_NAME.as_ptr(),
                    ..zeroed()
                };
                RegisterClassExW(&wc);

                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    CLASS_NAME.as_ptr(),
                    CLASS_NAME.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    hinst,
                    null::<c_void>(),
                );
                if hwnd.is_null() {
                    return Err("CreateWindowExW failed for overlay.".into());
                }
                if !win11_mode {
                    SetLayeredWindowAttributes(hwnd, 0, 0, LWA_COLORKEY);
                }

                Ok(Self {
                    hwnd,
                    mem_dc: null_mut(),
                    bmp: null_mut(),
                    old_bmp: null_mut(),
                    dib_bits: null_mut(),
                    win11_mode,
                    visible: false,
                    last_rect: zeroed(),
                    width: 0,
                    height: 0,
                })
            }
        }

        pub fn hide(&mut self) {
            if !self.visible {
                return;
            }
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }

        pub fn pump_messages(&self) {
            unsafe {
                let mut msg: MSG = zeroed();
                while PeekMessageW(&mut msg, self.hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        fn ensure_backbuffer(&mut self, screen_dc: HDC, w: i32, h: i32) -> bool {
            if self.width == w && self.height == h && !self.mem_dc.is_null() && !self.bmp.is_null() {
                return true;
            }
            unsafe {
                if !self.mem_dc.is_null() && !self.old_bmp.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = null_mut();
                }
                if !self.bmp.is_null() {
                    DeleteObject(self.bmp as HGDIOBJ);
                    self.bmp = null_mut();
                }
                if !self.mem_dc.is_null() {
                    DeleteDC(self.mem_dc);
                    self.mem_dc = null_mut();
                }
                self.dib_bits = null_mut();

                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc.is_null() {
                    return false;
                }

                let bmp = if self.win11_mode {
                    let mut bmi: BITMAPINFO = zeroed();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h, // top-down DIB
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..zeroed()
                    };
                    let mut bits: *mut c_void = null_mut();
                    let dib = CreateDIBSection(
                        screen_dc,
                        &bmi,
                        DIB_RGB_COLORS,
                        &mut bits,
                        null_mut(),
                        0,
                    );
                    self.dib_bits = bits as *mut u32;
                    dib
                } else {
                    CreateCompatibleBitmap(screen_dc, w, h)
                };

                if bmp.is_null() {
                    DeleteDC(mem_dc);
                    return false;
                }

                self.old_bmp = SelectObject(mem_dc, bmp as HGDIOBJ);
                self.mem_dc = mem_dc;
                self.bmp = bmp;
                self.width = w;
                self.height = h;
                true
            }
        }

        pub fn render(&mut self, rect: RECT, frame: &OverlayFrame) {
            let w = (rect.right - rect.left).max(1);
            let h = (rect.bottom - rect.top).max(1);

            unsafe {
                let rect_changed = rect.left != self.last_rect.left
                    || rect.top != self.last_rect.top
                    || rect.right != self.last_rect.right
                    || rect.bottom != self.last_rect.bottom;

                if !self.visible || rect_changed {
                    let flags = SWP_NOACTIVATE
                        | if self.visible { 0 } else { SWP_SHOWWINDOW }
                        | if rect_changed { 0 } else { SWP_NOMOVE | SWP_NOSIZE };
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        rect.left,
                        rect.top,
                        w,
                        h,
                        flags,
                    );
                    if !self.visible {
                        ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                        self.visible = true;
                    }
                    self.last_rect = rect;
                }

                let hdc = GetDC(self.hwnd);
                if hdc.is_null() {
                    return;
                }
                if !self.ensure_backbuffer(hdc, w, h) {
                    ReleaseDC(self.hwnd, hdc);
                    return;
                }

                if self.win11_mode && !self.dib_bits.is_null() {
                    std::ptr::write_bytes(self.dib_bits, 0, (w as usize) * (h as usize));
                } else {
                    let clear_brush = CreateSolidBrush(0);
                    let full_rc = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    FillRect(self.mem_dc, &full_rc, clear_brush);
                    DeleteObject(clear_brush as HGDIOBJ);
                }

                SetBkMode(self.mem_dc, TRANSPARENT as i32);
                SetTextColor(self.mem_dc, rgb(240, 240, 245));

                let (br, bg, bb) = frame.box_color;
                let (br, bg, bb) = if br == 0 && bg == 0 && bb == 0 {
                    (1, 1, 1)
                } else {
                    (br, bg, bb)
                };
                let box_pen = CreatePen(PS_SOLID, 1, rgb(br, bg, bb));
                let tracer_pen = CreatePen(PS_SOLID, 1, rgb(180, 210, 255));
                let fov_pen = CreatePen(PS_SOLID, 1, rgb(220, 220, 235));
                let chams_pen = CreatePen(PS_SOLID, 1, rgb(170, 235, 255));
                let chams_brush = CreateSolidBrush(rgb(95, 195, 255));
                let null_brush = GetStockObject(NULL_BRUSH as i32);
                let old_brush = SelectObject(self.mem_dc, null_brush);

                if let Some(r) = frame.fov_radius_px {
                    if r > 2 {
                        let old_pen = SelectObject(self.mem_dc, fov_pen as HGDIOBJ);
                        let cx = w / 2;
                        let cy = h / 2;
                        windows_sys::Win32::Graphics::Gdi::Ellipse(
                            self.mem_dc,
                            cx - r,
                            cy - r,
                            cx + r,
                            cy + r,
                        );
                        SelectObject(self.mem_dc, old_pen);
                    }
                }

                if frame.draw_chams {
                    let prev_pen = SelectObject(self.mem_dc, chams_pen as HGDIOBJ);
                    let prev_brush = SelectObject(self.mem_dc, chams_brush as HGDIOBJ);
                    for b in &frame.boxes {
                        for poly in &b.chams_polys {
                            if poly.len() >= 3 {
                                let pts: Vec<POINT> =
                                    poly.iter().map(|&(px, py)| POINT { x: px, y: py }).collect();
                                windows_sys::Win32::Graphics::Gdi::Polygon(
                                    self.mem_dc,
                                    pts.as_ptr(),
                                    pts.len() as i32,
                                );
                            }
                        }
                    }
                    SelectObject(self.mem_dc, prev_brush);
                    SelectObject(self.mem_dc, prev_pen);
                }

                for b in &frame.boxes {
                    if frame.draw_boxes {
                        let old_pen = SelectObject(self.mem_dc, box_pen as HGDIOBJ);
                        windows_sys::Win32::Graphics::Gdi::Rectangle(
                            self.mem_dc,
                            b.x,
                            b.y,
                            b.x + b.w,
                            b.y + b.h,
                        );
                        SelectObject(self.mem_dc, old_pen);
                    }

                    if frame.draw_tracers {
                        let old_pen = SelectObject(self.mem_dc, tracer_pen as HGDIOBJ);
                        MoveToEx(self.mem_dc, w / 2, h, null_mut());
                        LineTo(self.mem_dc, b.foot.x.round() as i32, b.foot.y.round() as i32);
                        SelectObject(self.mem_dc, old_pen);
                    }

                    if frame.draw_life {
                        let ratio = b.health_ratio.clamp(0.0, 1.0);
                        let bar_h = ((b.h as f32) * ratio).round() as i32;
                        let g = (ratio * 220.0).round() as u8;
                        let r = ((1.0 - ratio) * 235.0).round() as u8;
                        let bar_brush = CreateSolidBrush(rgb(r, g, 60));
                        let bar_rc = RECT {
                            left: b.x - 5,
                            top: b.y + (b.h - bar_h),
                            right: b.x - 2,
                            bottom: b.y + b.h,
                        };
                        FillRect(self.mem_dc, &bar_rc, bar_brush);
                        DeleteObject(bar_brush as HGDIOBJ);
                    }

                    let wide: Vec<u16> = b.name.encode_utf16().collect();
                    if !wide.is_empty() {
                        let text_y = (b.y - 16).max(2);
                        TextOutW(self.mem_dc, b.x, text_y, wide.as_ptr(), wide.len() as i32);
                    }
                }

                SelectObject(self.mem_dc, old_brush);
                DeleteObject(box_pen as HGDIOBJ);
                DeleteObject(tracer_pen as HGDIOBJ);
                DeleteObject(fov_pen as HGDIOBJ);
                DeleteObject(chams_pen as HGDIOBJ);
                DeleteObject(chams_brush as HGDIOBJ);

                GdiFlush();
                if self.win11_mode && !self.dib_bits.is_null() {
                    // GDI writes 0 into the alpha channel; mark any drawn pixel opaque for ULW_ALPHA.
                    let len = (w as usize) * (h as usize);
                    let pixels = std::slice::from_raw_parts_mut(self.dib_bits, len);
                    for px in pixels {
                        if (*px & 0x00FF_FFFF) != 0 {
                            *px |= 0xFF00_0000;
                        }
                    }
                    let dst_pt = POINT { x: rect.left, y: rect.top };
                    let src_pt = POINT { x: 0, y: 0 };
                    let sz = Size { cx: w, cy: h };
                    let blend = BlendFunction {
                        blend_op: AC_SRC_OVER,
                        blend_flags: 0,
                        source_constant_alpha: 255,
                        alpha_format: AC_SRC_ALPHA,
                    };
                    UpdateLayeredWindow(
                        self.hwnd,
                        hdc,
                        &dst_pt,
                        &sz,
                        self.mem_dc,
                        &src_pt,
                        0,
                        &blend,
                        ULW_ALPHA,
                    );
                } else {
                    BitBlt(hdc, 0, 0, w, h, self.mem_dc, 0, 0, SRCCOPY);
                }
                ReleaseDC(self.hwnd, hdc);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use win32_overlay::{find_target_window, OverlayWindow};
