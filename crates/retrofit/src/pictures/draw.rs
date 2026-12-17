//! Draws a preview image as a PNG of a picture's size through GDI+. Windows' own decoders, kept current by Windows
//! Update, stand between a stranger's image and the game, so the game only ever reads PNGs written here. Transparent
//! parts of the image stay transparent, and an animated GIF gives its first frame.

use std::ffi::{CStr, c_void};
use std::fs;
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;

use retrofit_update::disk;
use windows_sys::core::{GUID, PCWSTR};

use super::store;
use crate::module;

/// The magic bytes of each format Steam accepts for a preview.
const STARTS: [&[u8]; 4] = [b"\xff\xd8\xff", b"\x89PNG\r\n\x1a\n", b"GIF87a", b"GIF89a"];
/// The largest image decoded: its sides, and its pixels at 4 bytes each.
const MOST_SIDE: u32 = 16_384;
const MOST_PIXELS: u64 = 48_000_000;

/// The CLSID of GDI+'s PNG encoder, the same on every Windows.
const PNG_ENCODER: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
/// `PixelFormat32bppARGB`, `InterpolationModeHighQualityBicubic`, `PixelOffsetModeHighQuality`,
/// `CompositingModeSourceCopy`, `WrapModeTileFlipXY`, `UnitPixel`.
const ARGB: i32 = 0x26200a;
const BICUBIC: i32 = 7;
const HALF_OFFSET: i32 = 2;
const COPY: i32 = 1;
const MIRROR: i32 = 3;
const PIXELS: i32 = 2;
const GDIPLUS_VERSION: u32 = 1;
/// A whole image may lose at most 1/20 of a side to fill its picture instead of getting bars.
const WHOLE_LOSS: i32 = 20;

type Object = *mut c_void;
type MakeFn = unsafe extern "system" fn(*mut Object) -> i32;
type FromFileFn = unsafe extern "system" fn(PCWSTR, *mut Object) -> i32;
type FromScanFn = unsafe extern "system" fn(i32, i32, i32, i32, *const u8, *mut Object) -> i32;
type SideFn = unsafe extern "system" fn(Object, *mut u32) -> i32;
type GraphicsFn = unsafe extern "system" fn(Object, *mut Object) -> i32;
type SetFn = unsafe extern "system" fn(Object, i32) -> i32;
type WrapFn = unsafe extern "system" fn(Object, i32, u32, i32) -> i32;
type DrawFn = unsafe extern "system" fn(
    Object,
    Object,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    Object,
    isize,
    *mut c_void,
) -> i32;
type SaveFn = unsafe extern "system" fn(Object, PCWSTR, *const GUID, *const c_void) -> i32;
type ClearFn = unsafe extern "system" fn(Object, u32) -> i32;
type FreeFn = unsafe extern "system" fn(Object) -> i32;
type StartupFn = unsafe extern "system" fn(*mut usize, *const StartupInput, *mut c_void) -> i32;

/// `GdiplusStartupInput`.
#[repr(C)]
struct StartupInput {
    version: u32,
    debug_callback: isize,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

// gdiplus.dll's functions, with the signatures from its headers and windows-sys.
struct Api {
    from_file: FromFileFn,
    from_scan: FromScanFn,
    width: SideFn,
    height: SideFn,
    graphics: GraphicsFn,
    set_interpolation: SetFn,
    set_pixel_offset: SetFn,
    set_compositing: SetFn,
    clear: ClearFn,
    make_attributes: MakeFn,
    set_wrap: WrapFn,
    draw: DrawFn,
    save: SaveFn,
    free_image: FreeFn,
    free_graphics: FreeFn,
    free_attributes: FreeFn,
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).as_ref().map_err(Clone::clone)
}

// Loads and starts GDI+ for the life of the process.
fn load() -> Result<Api, String> {
    let dll = module::system_dll("gdiplus.dll")?;
    let missing = |name: &CStr| format!("gdiplus.dll has no {}", name.to_string_lossy());
    // SAFETY: each name below is a gdiplus.dll export whose signature matches the type it is given.
    let (startup, api) = unsafe {
        (
            module::export::<StartupFn>(dll, c"GdiplusStartup").map_err(missing)?,
            Api {
                from_file: module::export(dll, c"GdipCreateBitmapFromFile").map_err(missing)?,
                from_scan: module::export(dll, c"GdipCreateBitmapFromScan0").map_err(missing)?,
                width: module::export(dll, c"GdipGetImageWidth").map_err(missing)?,
                height: module::export(dll, c"GdipGetImageHeight").map_err(missing)?,
                graphics: module::export(dll, c"GdipGetImageGraphicsContext").map_err(missing)?,
                set_interpolation: module::export(dll, c"GdipSetInterpolationMode")
                    .map_err(missing)?,
                set_pixel_offset: module::export(dll, c"GdipSetPixelOffsetMode")
                    .map_err(missing)?,
                set_compositing: module::export(dll, c"GdipSetCompositingMode").map_err(missing)?,
                clear: module::export(dll, c"GdipGraphicsClear").map_err(missing)?,
                make_attributes: module::export(dll, c"GdipCreateImageAttributes")
                    .map_err(missing)?,
                set_wrap: module::export(dll, c"GdipSetImageAttributesWrapMode")
                    .map_err(missing)?,
                draw: module::export(dll, c"GdipDrawImageRectRectI").map_err(missing)?,
                save: module::export(dll, c"GdipSaveImageToFile").map_err(missing)?,
                free_image: module::export(dll, c"GdipDisposeImage").map_err(missing)?,
                free_graphics: module::export(dll, c"GdipDeleteGraphics").map_err(missing)?,
                free_attributes: module::export(dll, c"GdipDisposeImageAttributes")
                    .map_err(missing)?,
            },
        )
    };
    let input = StartupInput {
        version: GDIPLUS_VERSION,
        debug_callback: 0,
        suppress_background_thread: 0,
        suppress_external_codecs: 0,
    };
    let mut token = 0;
    // SAFETY: the token and the input are locals. The output may be null because `suppress_background_thread` is 0,
    // so GDI+ runs its own background thread.
    done("GdiplusStartup", unsafe {
        startup(&mut token, &input, ptr::null_mut())
    })?;
    Ok(api)
}

fn done(what: &str, status: i32) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("{what} failed (status {status})"))
    }
}

// A GDI+ object, freed on drop.
struct Owned {
    raw: Object,
    free: FreeFn,
}

impl Owned {
    /// Wraps the object that `make` writes.
    fn new(
        what: &str,
        free: FreeFn,
        make: impl FnOnce(*mut Object) -> i32,
    ) -> Result<Self, String> {
        let mut raw = ptr::null_mut();
        done(what, make(&mut raw))?;
        Ok(Self { raw, free })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: GDI+ made the object, `free` is the matching free function, and nothing else frees it.
        unsafe { (self.free)(self.raw) };
    }
}

/// Whether `bytes` start like one of the formats Steam accepts for a preview.
pub fn is_image(bytes: &[u8]) -> bool {
    STARTS.iter().any(|start| bytes.starts_with(start))
}

/// How an image of different proportions goes into its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Its middle fills the picture and its ends are cut off.
    Fill,
    /// The whole image in the picture's middle, with bars of this colour (red, green, blue) beside it. An image of
    /// nearly the picture's proportions fills it instead.
    Whole([u8; 3]),
}

/// Draws the image in the file `source` as the PNG `to`, `size` pixels large. The PNG is written under a temporary name
/// and renamed, so it appears whole.
pub fn draw(source: &Path, to: &Path, size: [i32; 2], fit: Fit) -> Result<(), String> {
    let api = api()?;
    let part = to.with_file_name(store::part(
        &to.file_name().unwrap_or_default().to_string_lossy(),
    ));
    paint(api, source, &part, size, fit)?;
    fs::rename(&part, to).map_err(|error| format!("{} was not written: {error}", to.display()))
}

fn paint(api: &Api, source: &Path, to: &Path, size: [i32; 2], fit: Fit) -> Result<(), String> {
    let (source, to) = (disk::wide(source), disk::wide(to));
    let [width, height] = size;
    // SAFETY: every path is NUL-terminated, every object is live until its Owned drops at the end (the graphics before
    // the bitmap it draws on), and every out pointer is to a local.
    unsafe {
        let image = Owned::new("GdipCreateBitmapFromFile", api.free_image, |out| {
            (api.from_file)(source.as_ptr(), out)
        })?;
        let mut sides = [0; 2];
        done(
            "GdipGetImageWidth",
            (api.width)(image.raw, &raw mut sides[0]),
        )?;
        done(
            "GdipGetImageHeight",
            (api.height)(image.raw, &raw mut sides[1]),
        )?;
        let sides = drawable(sides)?;
        let filling = middle(sides, size);
        let bars = match fit {
            Fit::Whole(bars) if !nearly(filling, sides) => Some(bars),
            _ => None,
        };
        let ([x, y, drawn_width, drawn_height], [left, top, shown_width, shown_height]) =
            if bars.is_some() {
                (middle(size, sides), [0, 0, sides[0], sides[1]])
            } else {
                ([0, 0, width, height], filling)
            };
        let bitmap = Owned::new("GdipCreateBitmapFromScan0", api.free_image, |out| {
            (api.from_scan)(width, height, 0, ARGB, ptr::null(), out)
        })?;
        let graphics = Owned::new("GdipGetImageGraphicsContext", api.free_graphics, |out| {
            (api.graphics)(bitmap.raw, out)
        })?;
        done(
            "GdipSetInterpolationMode",
            (api.set_interpolation)(graphics.raw, BICUBIC),
        )?;
        done(
            "GdipSetPixelOffsetMode",
            (api.set_pixel_offset)(graphics.raw, HALF_OFFSET),
        )?;
        done(
            "GdipSetCompositingMode",
            (api.set_compositing)(graphics.raw, COPY),
        )?;
        if let Some([red, green, blue]) = bars {
            let colour = u32::from_be_bytes([255, red, green, blue]);
            done("GdipGraphicsClear", (api.clear)(graphics.raw, colour))?;
        }
        // Past the image's edge the filter reads it mirrored; read as transparent, the edge would fade out.
        let attributes = Owned::new("GdipCreateImageAttributes", api.free_attributes, |out| {
            (api.make_attributes)(out)
        })?;
        done(
            "GdipSetImageAttributesWrapMode",
            (api.set_wrap)(attributes.raw, MIRROR, 0, 0),
        )?;
        done(
            "GdipDrawImageRectRectI",
            (api.draw)(
                graphics.raw,
                image.raw,
                x,
                y,
                drawn_width,
                drawn_height,
                left,
                top,
                shown_width,
                shown_height,
                PIXELS,
                attributes.raw,
                0,
                ptr::null_mut(),
            ),
        )?;
        drop(graphics);
        done(
            "GdipSaveImageToFile",
            (api.save)(bitmap.raw, to.as_ptr(), &PNG_ENCODER, ptr::null()),
        )
    }
}

/// An image's sides, refused when it is empty or too large to decode.
fn drawable(sides: [u32; 2]) -> Result<[i32; 2], String> {
    let pixels = u64::from(sides[0]) * u64::from(sides[1]);
    if pixels == 0 || pixels > MOST_PIXELS || sides.iter().any(|&side| side > MOST_SIDE) {
        return Err(format!("an image of {} x {} pixels", sides[0], sides[1]));
    }
    Ok(sides.map(|side| side as i32))
}

/// Whether the part `[_, _, width, height]` covers all but a sliver of an image of `sides`.
fn nearly([_, _, width, height]: [i32; 4], sides: [i32; 2]) -> bool {
    let sliver = |part: i32, side: i32| side - part <= side / WHOLE_LOSS;
    sliver(width, sides[0]) && sliver(height, sides[1])
}

/// The largest part of `[width, height]` with the proportions of `like`, in its middle: its left, top, width and
/// height.
fn middle([width, height]: [i32; 2], like: [i32; 2]) -> [i32; 4] {
    let [like_width, like_height] = like;
    let too_wide =
        i64::from(width) * i64::from(like_height) > i64::from(height) * i64::from(like_width);
    let [part_width, part_height] = if too_wide {
        [scaled(height, like_width, like_height), height]
    } else {
        [width, scaled(width, like_height, like_width)]
    };
    [
        (width - part_width) / 2,
        (height - part_height) / 2,
        part_width,
        part_height,
    ]
}

/// `side * over / under`, rounded, at least 1.
fn scaled(side: i32, over: i32, under: i32) -> i32 {
    (f64::from(side) * f64::from(over) / f64::from(under))
        .round()
        .max(1.0) as i32
}

#[cfg(test)]
pub mod tests {
    use super::super::tests::Folder;
    use super::*;

    /// A BMP of `width` by `height` 24-bit pixels, each coloured (red, green, blue) by `colour` for its position from
    /// the top left. The tests give it to GDI+ to decode.
    pub fn bmp(width: usize, height: usize, colour: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let row = (3 * width).next_multiple_of(4);
        let mut bytes = b"BM".to_vec();
        for word in [
            (54 + row * height) as u32,
            0,
            54,
            40,
            width as u32,
            height as u32,
            24 << 16 | 1,
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            bytes.extend(word.to_le_bytes());
        }
        for y in (0..height).rev() {
            let from = bytes.len();
            for x in 0..width {
                let [red, green, blue] = colour(x, y);
                bytes.extend([blue, green, red]);
            }
            bytes.resize(from + row, 0);
        }
        bytes
    }

    /// The pixels of the PNG `file`, `size` large, at each of `places`, as alpha, red, green and blue.
    fn pixels(file: &Path, size: [i32; 2], places: &[[i32; 2]]) -> Vec<[u8; 4]> {
        type PixelFn = unsafe extern "system" fn(Object, i32, i32, *mut u32) -> i32;
        let api = api().expect("GDI+");
        let dll = module::system_dll("gdiplus.dll").expect("GDI+");
        let path = disk::wide(file);
        // SAFETY: GdipBitmapGetPixel is a gdiplus.dll export with this signature; the path is NUL-terminated and the
        // image stays live throughout.
        unsafe {
            let pixel: PixelFn = module::export(dll, c"GdipBitmapGetPixel").expect("its export");
            let image = Owned::new("the PNG", api.free_image, |out| {
                (api.from_file)(path.as_ptr(), out)
            })
            .expect("a PNG");
            let mut sides = [0; 2];
            (api.width)(image.raw, &raw mut sides[0]);
            (api.height)(image.raw, &raw mut sides[1]);
            assert_eq!(sides.map(|side| side as i32), size);
            places
                .iter()
                .map(|&[x, y]| {
                    let mut argb = 0;
                    assert_eq!(pixel(image.raw, x, y, &mut argb), 0);
                    argb.to_be_bytes()
                })
                .collect()
        }
    }

    #[test]
    fn the_middle_fills_the_picture_up_to_its_edges() {
        let folder = Folder::new("draw");
        let source = folder.0.join("source.bmp");
        // Twice as wide as the picture: red and blue quarters at its sides are cut off.
        let wide_image = bmp(80, 20, |x, _| match x {
            0..20 => [255, 0, 0],
            20..60 => [0, 255, 0],
            _ => [0, 0, 255],
        });
        fs::write(&source, wide_image).expect("written");
        let to = folder.0.join("made.png");
        draw(&source, &to, [40, 20], Fit::Fill).expect("drawn");
        assert_eq!(
            pixels(&to, [40, 20], &[[1, 1], [20, 10], [38, 18]]),
            [[255, 0, 255, 0]; 3]
        );
        assert!(!folder.0.join("made.part").exists());
    }

    #[test]
    fn a_whole_image_stands_between_bars() {
        let folder = Folder::new("whole");
        let source = folder.0.join("source.bmp");
        let halves = bmp(
            80,
            20,
            |x, _| if x < 40 { [255, 0, 0] } else { [0, 0, 255] },
        );
        fs::write(&source, halves).expect("written");
        let to = folder.0.join("made.png");
        draw(&source, &to, [40, 40], Fit::Whole([1, 2, 3])).expect("drawn");
        let (red, blue, bar) = ([255, 255, 0, 0], [255, 0, 0, 255], [255, 1, 2, 3]);
        assert_eq!(
            pixels(
                &to,
                [40, 40],
                &[
                    [0, 15],
                    [39, 24],
                    [0, 24],
                    [39, 15],
                    [20, 14],
                    [20, 25],
                    [0, 0]
                ]
            ),
            [red, blue, red, blue, bar, bar, bar]
        );
    }

    #[test]
    fn a_whole_image_of_nearly_the_pictures_proportions_has_no_bars() {
        let folder = Folder::new("nearly");
        let source = folder.0.join("source.bmp");
        fs::write(&source, bmp(96, 54, |_, _| [200, 100, 50])).expect("written");
        let to = folder.0.join("made.png");
        draw(&source, &to, [84, 46], Fit::Whole([1, 2, 3])).expect("drawn");
        assert_eq!(
            pixels(&to, [84, 46], &[[0, 0], [83, 45], [0, 45], [83, 0]]),
            [[255, 200, 100, 50]; 4]
        );
        assert!(nearly([0, 0, 95, 100], [100, 100]));
        assert!(!nearly([0, 0, 94, 100], [100, 100]));
        assert!(!nearly([0, 0, 100, 94], [100, 100]));
    }

    #[test]
    fn a_plain_image_stays_plain_and_solid_to_the_last_pixel() {
        let folder = Folder::new("edge");
        let source = folder.0.join("source.bmp");
        fs::write(&source, bmp(7, 5, |_, _| [200, 100, 50])).expect("written");
        let to = folder.0.join("made.png");
        draw(&source, &to, [70, 50], Fit::Fill).expect("drawn");
        assert_eq!(
            pixels(&to, [70, 50], &[[0, 0], [69, 0], [0, 49], [69, 49]]),
            [[255, 200, 100, 50]; 4]
        );
    }

    #[test]
    fn what_gdi_cannot_decode_says_so_and_leaves_no_picture() {
        let folder = Folder::new("broken");
        let source = folder.0.join("source.part");
        fs::write(&source, b"\xff\xd8\xffnot a picture").expect("written");
        let to = folder.0.join("made.png");
        let why = draw(&source, &to, [4, 4], Fit::Fill).expect_err("no image");
        assert!(why.starts_with("GdipCreateBitmapFromFile failed"), "{why}");
        assert!(!to.exists());
    }

    #[test]
    fn the_middle_has_the_pictures_proportions() {
        assert_eq!(middle([512, 512], [280, 160]), [0, 109, 512, 293]);
        assert_eq!(middle([1920, 1080], [840, 680]), [293, 0, 1334, 1080]);
        assert_eq!(middle([280, 160], [280, 160]), [0, 0, 280, 160]);
        assert_eq!(middle([1, 900], [280, 160]), [0, 449, 1, 1]);
        assert_eq!(middle([840, 680], [1920, 1080]), [0, 103, 840, 473]);
    }

    #[test]
    fn an_image_too_large_or_empty_is_not_decoded() {
        assert_eq!(drawable([8000, 6000]), Ok([8000, 6000]));
        for sides in [[8000, 6001], [MOST_SIDE + 1, 1], [0, 5], [5, 0]] {
            assert!(drawable(sides).is_err(), "{sides:?}");
        }
    }

    #[test]
    fn only_the_formats_steam_takes_are_images() {
        for bytes in [
            &b"\xff\xd8\xff\xe0"[..],
            b"\x89PNG\r\n\x1a\n....",
            b"GIF89a..",
            b"GIF87a..",
        ] {
            assert!(is_image(bytes), "{bytes:?}");
        }
        for bytes in [&b""[..], b"BM....", b"RIFF....WEBP", b"<html>", b"\xff\xd8"] {
            assert!(!is_image(bytes), "{bytes:?}");
        }
    }
}
