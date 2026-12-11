//! Pure geometry for the capture screen: points to pixels, cropping, window hit-testing, and the
//! Markdown link text. Nothing here touches the screen, so it is tested on Linux.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A rectangle in points (a display's logical pixels). Origin is the top-left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// Whether the point lies inside (left/top edges inclusive, right/bottom exclusive).
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// A rectangle in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Turn a selection in points into pixels of an `img_w` × `img_h` image: each edge value is
/// `round(value × scale)`, and the result is clamped to the image. `None` when nothing is left.
pub fn pixel_rect(rect: Rect, scale: f64, img_w: u32, img_h: u32) -> Option<PixelRect> {
    if ![rect.x, rect.y, rect.w, rect.h, scale]
        .iter()
        .all(|v| v.is_finite())
        || scale <= 0.0
    {
        return None;
    }
    let edge = |start: f64, len: f64, max: u32| -> (u32, u32) {
        let max = f64::from(max);
        let a = (start * scale).round();
        let b = a + (len * scale).round();
        (a.clamp(0.0, max) as u32, b.clamp(0.0, max) as u32)
    };
    let (x0, x1) = edge(rect.x, rect.w, img_w);
    let (y0, y1) = edge(rect.y, rect.h, img_h);
    (x1 > x0 && y1 > y0).then(|| PixelRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// A decoded RGBA image (8 bits per channel, rows top to bottom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Why an image could not be decoded, cropped or encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageError(pub String);

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "image error: {}", self.0)
    }
}

impl std::error::Error for ImageError {}

fn img_err(e: impl fmt::Display) -> ImageError {
    ImageError(e.to_string())
}

/// Decode a PNG into RGBA.
pub fn decode_png(data: &[u8]) -> Result<Image, ImageError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(img_err)?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| img_err("too large"))?
    ];
    let info = reader.next_frame(&mut buf).map_err(img_err)?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Indexed => return Err(img_err("unexpanded palette")),
    };
    Ok(Image {
        width: info.width,
        height: info.height,
        rgba,
    })
}

impl Image {
    /// Encode as PNG.
    pub fn to_png(&self) -> Result<Vec<u8>, ImageError> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(img_err)?;
        w.write_image_data(&self.rgba).map_err(img_err)?;
        w.finish().map_err(img_err)?;
        Ok(out)
    }

    /// The pixels inside `r` (which must lie within the image).
    fn crop_pixels(&self, r: PixelRect) -> Image {
        let stride = self.width as usize * 4;
        let mut rgba = Vec::with_capacity(r.w as usize * r.h as usize * 4);
        for row in r.y..r.y + r.h {
            let start = row as usize * stride + r.x as usize * 4;
            rgba.extend_from_slice(&self.rgba[start..start + r.w as usize * 4]);
        }
        Image {
            width: r.w,
            height: r.h,
            rgba,
        }
    }

    /// Shrink (area average) so the longer side is at most `max` pixels; never enlarges.
    pub fn thumbnail(&self, max: u32) -> Image {
        let longest = self.width.max(self.height);
        if longest <= max || max == 0 {
            return self.clone();
        }
        let f = f64::from(max) / f64::from(longest);
        let tw = ((f64::from(self.width) * f).round() as u32).max(1);
        let th = ((f64::from(self.height) * f).round() as u32).max(1);
        let mut rgba = Vec::with_capacity(tw as usize * th as usize * 4);
        for ty in 0..th {
            let y0 = (u64::from(ty) * u64::from(self.height) / u64::from(th)) as u32;
            let y1 =
                ((u64::from(ty + 1) * u64::from(self.height) / u64::from(th)) as u32).max(y0 + 1);
            for tx in 0..tw {
                let x0 = (u64::from(tx) * u64::from(self.width) / u64::from(tw)) as u32;
                let x1 = ((u64::from(tx + 1) * u64::from(self.width) / u64::from(tw)) as u32)
                    .max(x0 + 1);
                let mut sum = [0u64; 4];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let i = (y as usize * self.width as usize + x as usize) * 4;
                        for (c, s) in sum.iter_mut().enumerate() {
                            *s += u64::from(self.rgba[i + c]);
                        }
                    }
                }
                let n = u64::from(y1 - y0) * u64::from(x1 - x0);
                rgba.extend(sum.iter().map(|s| ((s + n / 2) / n) as u8));
            }
        }
        Image {
            width: tw,
            height: th,
            rgba,
        }
    }
}

/// Crop the selection `rect` (points, relative to the display) out of a display's frozen PNG,
/// which has `scale` pixels per point.
pub fn crop_png(png_data: &[u8], rect: Rect, scale: f64) -> Result<Image, ImageError> {
    let image = decode_png(png_data)?;
    let r = pixel_rect(rect, scale, image.width, image.height)
        .ok_or_else(|| img_err("empty selection"))?;
    Ok(image.crop_pixels(r))
}

/// A window on screen, in global points.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub id: u32,
    pub rect: Rect,
}

/// The frontmost window containing the point. `windows` is ordered front to back, as macOS
/// lists them. `None` over the bare desktop.
pub fn hit_test(windows: &[Window], x: f64, y: f64) -> Option<&Window> {
    windows.iter().find(|w| w.rect.contains(x, y))
}

/// The Markdown image link for an upload; `]` and `\` in the title are escaped.
pub fn markdown(title: &str, url: &str) -> String {
    let mut alt = String::with_capacity(title.len());
    for c in title.chars() {
        if c == '\\' || c == ']' {
            alt.push('\\');
        }
        alt.push(c);
    }
    format!("![{alt}]({url})")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pattern where every pixel is unique within 256 × 256 × 4 and tells its own position.
    fn patterned(w: u32, h: u32) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[x as u8, y as u8, (x / 256 + 4 * (y / 256)) as u8, 255]);
            }
        }
        Image {
            width: w,
            height: h,
            rgba,
        }
    }

    fn px(img: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * img.width as usize + x as usize) * 4;
        img.rgba[i..i + 4].try_into().unwrap()
    }

    // LAB-97-P1
    #[test]
    fn crop_takes_exactly_the_rounded_pixels() {
        for scale in [1.0, 2.0] {
            let (pw, ph) = ((300.0 * scale) as u32, (200.0 * scale) as u32);
            let src = patterned(pw, ph);
            let data = src.to_png().unwrap();
            let rects = [
                Rect::new(0.0, 0.0, 300.0, 200.0),
                Rect::new(10.0, 20.0, 50.0, 30.0),
                Rect::new(10.5, 20.25, 49.5, 30.75),
                Rect::new(299.0, 199.0, 1.0, 1.0),
                Rect::new(33.3, 7.7, 100.4, 120.6),
            ];
            for r in rects {
                let got = crop_png(&data, r, scale).unwrap();
                let x0 = (r.x * scale).round() as u32;
                let y0 = (r.y * scale).round() as u32;
                assert_eq!(got.width, (r.w * scale).round() as u32, "{r:?} @{scale}");
                assert_eq!(got.height, (r.h * scale).round() as u32, "{r:?} @{scale}");
                for y in 0..got.height {
                    for x in 0..got.width {
                        assert_eq!(px(&got, x, y), px(&src, x0 + x, y0 + y), "{r:?} @{scale}");
                    }
                }
            }
        }
    }

    #[test]
    fn crop_is_clamped_to_the_image() {
        let src = patterned(100, 80);
        let data = src.to_png().unwrap();
        let got = crop_png(&data, Rect::new(90.0, 70.0, 50.0, 50.0), 1.0).unwrap();
        assert_eq!((got.width, got.height), (10, 10));
        assert_eq!(px(&got, 0, 0), px(&src, 90, 70));
        let got = crop_png(&data, Rect::new(-5.0, -5.0, 20.0, 20.0), 1.0).unwrap();
        assert_eq!((got.width, got.height), (15, 15));
        assert!(crop_png(&data, Rect::new(200.0, 0.0, 10.0, 10.0), 1.0).is_err());
        assert!(crop_png(&data, Rect::new(0.0, 0.0, 0.0, 10.0), 1.0).is_err());
        assert!(crop_png(&data, Rect::new(f64::NAN, 0.0, 10.0, 10.0), 1.0).is_err());
    }

    #[test]
    fn png_round_trips_and_thumbnail_shrinks() {
        let src = patterned(200, 100);
        assert_eq!(decode_png(&src.to_png().unwrap()).unwrap(), src);
        let t = src.thumbnail(64);
        assert_eq!((t.width, t.height), (64, 32));
        assert_eq!(t.rgba.len(), 64 * 32 * 4);
        assert_eq!(src.thumbnail(500), src);
    }

    // LAB-97-P2
    #[test]
    fn hit_test_returns_the_frontmost_window() {
        let windows = [
            Window {
                id: 1,
                rect: Rect::new(100.0, 100.0, 200.0, 200.0),
            },
            Window {
                id: 2,
                rect: Rect::new(0.0, 0.0, 500.0, 400.0),
            },
        ];
        assert_eq!(hit_test(&windows, 150.0, 150.0).unwrap().id, 1);
        assert_eq!(hit_test(&windows, 10.0, 10.0).unwrap().id, 2);
        assert_eq!(hit_test(&windows, 300.0, 300.0).unwrap().id, 2);
        assert!(hit_test(&windows, 600.0, 10.0).is_none());
        assert!(hit_test(&windows, 500.0, 400.0).is_none());
        assert!(hit_test(&[], 1.0, 1.0).is_none());
    }

    // LAB-97-P4
    #[test]
    fn markdown_escapes_title() {
        assert_eq!(
            markdown("Screenshot 2026-12-11 10:00:00", "https://g.test/abc"),
            "![Screenshot 2026-12-11 10:00:00](https://g.test/abc)"
        );
        assert_eq!(
            markdown(r"a]b\c", "https://g.test/x"),
            r"![a\]b\\c](https://g.test/x)"
        );
    }
}
