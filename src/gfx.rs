//! Рисование через GDI+ в 32-битную картинку с прозрачностью.

use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;

const PARGB: i32 = 0x000E_200B; // PixelFormat32bppPARGB

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Запускает GDI+ один раз на всё время работы.
pub fn startup() {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 1,
    };
    let mut token = 0;
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
}

pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    image: *mut GpBitmap,
    g: *mut GpGraphics,
    family: *mut GpFontFamily,
    format: *mut GpStringFormat,
    pub width: i32,
    pub height: i32,
}

impl Canvas {
    /// Размеры при рисовании задаются в «логических» пикселях и умножаются на scale.
    pub fn new(width: f32, height: f32, scale: f32) -> Option<Canvas> {
        let (w, h) = ((width * scale).round() as i32, (height * scale).round() as i32);
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // строки сверху вниз
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, bitmap);

            let mut image = null_mut();
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut image);
            let mut g = null_mut();
            GdipGetImageGraphicsContext(image.cast(), &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);

            // тот же шрифт, что и раньше; если его нет, то Segoe UI
            let mut family = null_mut();
            for name in ["JetBrainsMono Nerd Font", "Segoe UI", "Arial"] {
                if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family) == Ok {
                    break;
                }
            }

            let mut generic = null_mut();
            GdipStringFormatGetGenericTypographic(&mut generic);
            let mut format = null_mut();
            GdipCloneStringFormat(generic, &mut format);
            GdipSetStringFormatFlags(
                format,
                StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces,
            );
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);

            Some(Canvas { dc, bitmap, previous, image, g, family, format, width: w, height: h })
        }
    }

    pub fn clear(&self, color: u32) {
        unsafe { GdipGraphicsClear(self.g, color) };
    }

    unsafe fn rounded(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = (r * 2.0).min(w).min(h).max(0.1);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        unsafe {
            let path = self.rounded(x, y, w, h, r);
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            GdipFillPath(self.g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
            GdipDeletePath(path);
        }
    }

    pub fn stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        unsafe {
            let path = self.rounded(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r);
            let mut pen = null_mut();
            GdipCreatePen1(color, 1.0, UnitPixel, &mut pen);
            GdipDrawPath(self.g, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }

    /// Мягкая тень из нескольких полупрозрачных слоёв.
    pub fn shadow(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        for i in (1..=7).rev() {
            let s = i as f32;
            self.fill(x - s, y - s + 3.0, w + 2.0 * s, h + 2.0 * s, r + s, 0x0E00_0000);
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipDrawLine(self.g, pen, x1, y1, x2, y2);
            GdipDeletePen(pen);
        }
    }

    pub fn ellipse(&self, x: f32, y: f32, w: f32, h: f32, width: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipDrawEllipse(self.g, pen, x, y, w, h);
            GdipDeletePen(pen);
        }
    }

    pub fn triangle(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathLine(path, x, y, x + w, y + h / 2.0);
            GdipAddPathLine(path, x + w, y + h / 2.0, x, y + h);
            GdipClosePathFigure(path);
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            GdipFillPath(self.g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
            GdipDeletePath(path);
        }
    }

    unsafe fn font(&self, size: f32, bold: bool) -> *mut GpFont {
        let mut font = null_mut();
        let style = if bold { FontStyleBold } else { FontStyleRegular };
        GdipCreateFont(self.family, size, style, UnitPixel, &mut font);
        font
    }

    /// Текст в строке высотой h, выровненный по центру по вертикали.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, color: u32) {
        if s.is_empty() || w <= 0.0 {
            return;
        }
        let text: Vec<u16> = s.encode_utf16().collect();
        let rect = RectF { X: x, Y: y, Width: w, Height: h };
        unsafe {
            let font = self.font(size, bold);
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            GdipDrawString(self.g, text.as_ptr(), text.len() as i32, font, &rect, self.format, brush.cast());
            GdipDeleteBrush(brush.cast());
            GdipDeleteFont(font);
        }
    }

    pub fn measure(&self, s: &str, size: f32, bold: bool) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let text: Vec<u16> = s.encode_utf16().collect();
        let layout = RectF { X: 0.0, Y: 0.0, Width: 10_000.0, Height: 100.0 };
        let mut bounds = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
        unsafe {
            let font = self.font(size, bold);
            GdipMeasureString(
                self.g,
                text.as_ptr(),
                text.len() as i32,
                font,
                &layout,
                self.format,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            GdipDeleteFont(font);
        }
        bounds.Width
    }

    pub fn clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { GdipSetClipRect(self.g, x, y, w, h, CombineModeReplace) };
    }

    pub fn unclip(&self) {
        unsafe { GdipResetClip(self.g) };
    }

    pub fn flush(&self) {
        unsafe { GdipFlush(self.g, FlushIntentionSync) };
    }

    /// Значок программы (лупа на синем квадрате).
    pub fn icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
        let mut icon = null_mut();
        if let Some(c) = Canvas::new(32.0, 32.0, 1.0) {
            c.clear(0);
            c.fill(0.0, 0.0, 32.0, 32.0, 7.0, 0xFF0A_84FF);
            c.ellipse(6.0, 6.0, 15.0, 15.0, 3.0, 0xFFFF_FFFF);
            c.line(19.0, 19.0, 26.0, 26.0, 4.0, 0xFFFF_FFFF);
            c.flush();
            unsafe { GdipCreateHICONFromBitmap(c.image, &mut icon) };
        }
        icon
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteStringFormat(self.format);
            GdipDeleteFontFamily(self.family);
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image.cast());
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Canvas {
    /// Значок файла из системы.
    pub fn draw_icon(&self, icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON, x: f32, y: f32, size: f32) {
        unsafe {
            let mut image = null_mut();
            if GdipCreateBitmapFromHICON(icon, &mut image) == Ok {
                GdipDrawImageRect(self.g, image.cast(), x, y, size, size);
                GdipDisposeImage(image.cast());
            }
        }
    }
}
