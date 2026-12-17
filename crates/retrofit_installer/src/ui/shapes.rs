//! Antialiased shapes through the GDI+ flat API: rounded rectangles, the game's step tab, circles and strokes.
//!
//! GDI+ is started once for the window's lifetime. Each drawing creates its own graphics object on a DC and deletes it
//! before GDI text is drawn on that DC. Coordinates are pixel edges (half-pixel offset mode), so a rectangle on whole
//! pixels fills them exactly and frames sit inside their rectangle, like CSS borders.

use std::ptr;

use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::{
    DashCapFlat, FillModeAlternate, GdipAddPathArc, GdipAddPathLine, GdipAddPathLine2,
    GdipClosePathFigure, GdipCreateFromHDC, GdipCreateLineBrush, GdipCreateMatrix2, GdipCreatePath,
    GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeleteMatrix,
    GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipFillEllipse, GdipFillPath,
    GdipSetPenLineCap197819, GdipSetPenLineJoin, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
    GdipTransformPath, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics,
    GpPath, LineCapRound, LineJoinRound, PixelOffsetModeHalf, PointF, SmoothingModeAntiAlias,
    UnitPixel, WrapModeTileFlipXY,
};

use super::layout::Rect;

/// Keeps GDI+ running until dropped.
pub struct Gdiplus(usize);

impl Gdiplus {
    /// Starts GDI+. Returns None on failure, in which case the window draws no shapes.
    pub fn start() -> Option<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0;
        // SAFETY: the input is live and complete. The output pointer may be null because the background thread is
        // not suppressed.
        let status = unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) };
        (status == 0).then_some(Self(token))
    }
}

impl Drop for Gdiplus {
    fn drop(&mut self) {
        // SAFETY: the token comes from `start`, and every graphics object is deleted before the window and this guard.
        unsafe { GdiplusShutdown(self.0) };
    }
}

/// How a tab is filled: the current step with the game's yellow gradient, the others flat.
#[derive(Clone, Copy, Debug)]
pub enum Fill {
    Flat(u32),
    Gradient { top: u32, bottom: u32 },
}

/// Corner radii, clockwise from the top left.
pub type Radii = [f32; 4];

/// tan(13 degrees): the game's tabs lean out by 13 degrees on each side.
const TAB_SLANT: f32 = 0.230_868_2;

/// A GDI+ graphics object on one DC.
pub struct Canvas {
    graphics: *mut GpGraphics,
}

impl Canvas {
    /// Returns None when GDI+ cannot draw on `dc`, which means it did not start.
    pub fn on(dc: HDC) -> Option<Self> {
        let mut graphics = ptr::null_mut();
        // SAFETY: the DC is live, and the graphics object is deleted when the canvas drops, before the DC is released.
        unsafe {
            if GdipCreateFromHDC(dc, &mut graphics) != 0 || graphics.is_null() {
                return None;
            }
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
        }
        Some(Self { graphics })
    }

    pub fn fill_rounded(&self, rect: Rect, radii: Radii, rgb: u32) {
        let path = Path::new();
        path.rounded(rect_f(rect), radii);
        path.fill(self, &Brush::solid(rgb));
    }

    /// Strokes a frame `width` pixels wide inside `rect`, with outer corners rounded by `radius`.
    pub fn frame_rounded(&self, rect: Rect, radius: f32, width: f32, rgb: u32) {
        let half = width / 2.0;
        let [x, y, w, h] = rect_f(rect);
        let path = Path::new();
        let inner = (radius - half).max(0.0);
        path.rounded([x + half, y + half, w - width, h - width], [inner; 4]);
        path.stroke(self, rgb, width, false);
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, diameter: f32, rgb: u32) {
        let brush = Brush::solid(rgb);
        let radius = diameter / 2.0;
        // SAFETY: the graphics object and brush are live.
        unsafe {
            GdipFillEllipse(
                self.graphics,
                brush.0,
                cx - radius,
                cy - radius,
                diameter,
                diameter,
            );
        }
    }

    pub fn fill_polygon(&self, points: &[PointF], rgb: u32) {
        let path = Path::new();
        path.lines(points);
        path.close();
        path.fill(self, &Brush::solid(rgb));
    }

    /// Strokes a polyline through `points` with round caps and joins.
    pub fn stroke(&self, points: &[PointF], width: f32, rgb: u32) {
        let path = Path::new();
        path.lines(points);
        path.stroke(self, rgb, width, true);
    }

    /// Draws the game's step tab over `rect`: a trapezoid with rounded top corners, built from two halves leaning out
    /// from the bottom corners. `frame`, if given, strokes the sides and top but not the bottom.
    pub fn tab(&self, rect: Rect, radius: f32, fill: Fill, frame: Option<(u32, f32)>) {
        let [x, y, w, h] = rect_f(rect);
        let bottom = y + h;
        let half = w * 0.6;
        let brush = match fill {
            Fill::Flat(rgb) => Brush::solid(rgb),
            Fill::Gradient { top, bottom: low } => Brush::vertical(y, bottom, top, low),
        };
        let left = Path::new();
        left.rounded([x, y, half, h], [radius, 0.0, 0.0, 0.0]);
        left.lean(-TAB_SLANT, bottom);
        left.fill(self, &brush);
        let right = Path::new();
        right.rounded([x + w - half, y, half, h], [0.0, radius, 0.0, 0.0]);
        right.lean(TAB_SLANT, bottom);
        right.fill(self, &brush);
        let Some((rgb, width)) = frame else {
            return;
        };
        let inset = width / 2.0;
        let inner = (radius - inset).max(0.0);
        let left = Path::new();
        left.line(x + inset, bottom, x + inset, y + inset + inner);
        left.arc(x + inset, y + inset, inner, 180.0);
        left.line(x + inset + inner, y + inset, x + half, y + inset);
        left.lean(-TAB_SLANT, bottom);
        left.stroke(self, rgb, width, false);
        let right = Path::new();
        let edge = x + w - inset;
        right.line(x + w - half, y + inset, edge - inner, y + inset);
        right.arc(edge - 2.0 * inner, y + inset, inner, 270.0);
        right.line(edge, y + inset + inner, edge, bottom);
        right.lean(TAB_SLANT, bottom);
        right.stroke(self, rgb, width, false);
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the graphics object comes from `on`.
        unsafe { GdipDeleteGraphics(self.graphics) };
    }
}

fn rect_f(rect: Rect) -> [f32; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(|value| value as f32)
}

/// Opaque GDI+ ARGB.
const fn argb(rgb: u32) -> u32 {
    0xff00_0000 | rgb
}

struct Brush(*mut GpBrush);

impl Brush {
    fn solid(rgb: u32) -> Self {
        let mut brush = ptr::null_mut();
        // SAFETY: an out pointer to a local. A failed call leaves it null, which GDI+ rejects harmlessly later.
        unsafe { GdipCreateSolidFill(argb(rgb), &mut brush) };
        Self(brush.cast())
    }

    fn vertical(top: f32, bottom: f32, from: u32, to: u32) -> Self {
        let (start, end) = (PointF { X: 0.0, Y: top }, PointF { X: 0.0, Y: bottom });
        let mut brush = ptr::null_mut();
        // SAFETY: as above. Flipped tiling stops the edge rows of the gradient from wrapping to the other colour.
        unsafe {
            GdipCreateLineBrush(
                &start,
                &end,
                argb(from),
                argb(to),
                WrapModeTileFlipXY,
                &mut brush,
            );
        }
        Self(brush.cast())
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: the brush was created by this wrapper, or is null.
        unsafe { GdipDeleteBrush(self.0) };
    }
}

struct Path(*mut GpPath);

impl Path {
    fn new() -> Self {
        let mut path = ptr::null_mut();
        // SAFETY: an out pointer to a local.
        unsafe { GdipCreatePath(FillModeAlternate, &mut path) };
        Self(path)
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        // SAFETY: the path is live, or null, which GDI+ rejects.
        unsafe { GdipAddPathLine(self.0, x1, y1, x2, y2) };
    }

    fn lines(&self, points: &[PointF]) {
        // SAFETY: as above; the points outlive the call.
        unsafe {
            GdipAddPathLine2(
                self.0,
                points.as_ptr(),
                i32::try_from(points.len()).unwrap_or(0),
            );
        }
    }

    /// Adds a quarter circle of `radius` in the square at (`x`, `y`), from `start` degrees clockwise.
    fn arc(&self, x: f32, y: f32, radius: f32, start: f32) {
        if radius > 0.0 {
            // SAFETY: as above.
            unsafe { GdipAddPathArc(self.0, x, y, 2.0 * radius, 2.0 * radius, start, 90.0) };
        }
    }

    fn close(&self) {
        // SAFETY: as above.
        unsafe { GdipClosePathFigure(self.0) };
    }

    /// Adds a closed rectangle at `[x, y, width, height]` with rounded corners.
    fn rounded(&self, [x, y, w, h]: [f32; 4], [tl, tr, br, bl]: Radii) {
        self.line(x + tl, y, x + w - tr, y);
        self.arc(x + w - 2.0 * tr, y, tr, 270.0);
        self.line(x + w, y + tr, x + w, y + h - br);
        self.arc(x + w - 2.0 * br, y + h - 2.0 * br, br, 0.0);
        self.line(x + w - br, y + h, x + bl, y + h);
        self.arc(x, y + h - 2.0 * bl, bl, 90.0);
        self.line(x, y + h - bl, x, y + tl);
        self.arc(x, y, tl, 180.0);
        self.close();
    }

    /// Skews the path horizontally by `slant` per pixel of height above `bottom`, which stays put. This is CSS skewX
    /// with the origin on the bottom edge.
    fn lean(&self, slant: f32, bottom: f32) {
        let mut matrix = ptr::null_mut();
        // SAFETY: the matrix is created and deleted around one transform of a live path.
        unsafe {
            if GdipCreateMatrix2(1.0, 0.0, slant, 1.0, -slant * bottom, 0.0, &mut matrix) == 0 {
                GdipTransformPath(self.0, matrix);
                GdipDeleteMatrix(matrix);
            }
        }
    }

    fn fill(&self, canvas: &Canvas, brush: &Brush) {
        // SAFETY: the graphics object, brush and path are live.
        unsafe { GdipFillPath(canvas.graphics, brush.0, self.0) };
    }

    fn stroke(&self, canvas: &Canvas, rgb: u32, width: f32, round: bool) {
        let mut pen = ptr::null_mut();
        // SAFETY: the pen is created and deleted around one stroke of a live path.
        unsafe {
            if GdipCreatePen1(argb(rgb), width, UnitPixel, &mut pen) != 0 {
                return;
            }
            if round {
                GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
                GdipSetPenLineJoin(pen, LineJoinRound);
            }
            GdipDrawPath(canvas.graphics, pen, self.0);
            GdipDeletePen(pen);
        }
    }
}

impl Drop for Path {
    fn drop(&mut self) {
        // SAFETY: the path was created by this wrapper, or is null.
        unsafe { GdipDeletePath(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slant_is_the_tangent_of_thirteen_degrees() {
        assert!((TAB_SLANT - 13f32.to_radians().tan()).abs() < 1e-6);
    }
}
