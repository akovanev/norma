//! SVG files, for their preview: how big the picture is at its own size,
//! read by the `usvg` crate (the one GPUI draws SVG with, so the two agree),
//! and how much smaller it is to be made so as to take no more pixels than
//! it may. Drawing it is the window's (GPUI's renderer, which knows the
//! system's fonts). Nothing here touches the disk: a picture an SVG names
//! in a file is not read. Blocking. Whatever the text, an answer, not a
//! panic.

use usvg::{ImageHrefResolver, Options, Tree};

/// The most pixels the picture of an SVG is made of. One that would take
/// more (it is made at twice its size, for sharp edges) is made with fewer
/// and drawn as large. As for a diagram.
pub const MOST_PIXELS: f32 = 8_000_000.;

/// How many pixels a picture is made of for each of its own, along each
/// side: GPUI draws an SVG at twice its size.
const SHARPER: f32 = 2.;

/// An SVG's own size, in pixels, and the scale it is to be made at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
    /// What to multiply its size by when it is made into pixels (before
    /// GPUI doubles it): 1, or less for a large one.
    pub scale: f32,
}

/// How big the SVG `text` is at its own size, and the scale to make it at;
/// or what is wrong with it.
pub fn size(text: &str) -> Result<Size, String> {
    if text.trim().is_empty() {
        return Err("The file is empty.".to_string());
    }
    let options = Options {
        // A picture in another file, or in the SVG itself: only how big the
        // SVG is matters here, and the disk is not to be read for it.
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    let tree = Tree::from_str(text, &options).map_err(|error| {
        let error = error.to_string();
        let first = error.lines().next().unwrap_or("").trim();
        if first.is_empty() {
            "The SVG can't be read.".to_string()
        } else {
            format!("The SVG can't be read: {first}")
        }
    })?;
    let own = tree.size();
    let (width, height) = (own.width(), own.height());
    if !(width.is_finite() && height.is_finite() && width > 0. && height > 0.) {
        return Err("The SVG has no size.".to_string());
    }
    Ok(Size {
        width,
        height,
        scale: scale_for(width, height),
    })
}

/// What to multiply a picture `width` by `height` by so that, made at
/// twice that, it takes no more than [`MOST_PIXELS`].
pub fn scale_for(width: f32, height: f32) -> f32 {
    let pixels = (width * SHARPER) as f64 * (height * SHARPER) as f64;
    let scale = (MOST_PIXELS as f64 / pixels.max(1.)).sqrt().min(1.) as f32;
    if scale.is_finite() && scale > 0. {
        scale
    } else {
        // Nothing sensible to make of it: as small as it goes.
        f32::MIN_POSITIVE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SVGs with text in several scripts, and of sizes that make no sense.
    const SVGS: &[&str] = &[
        r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment ж -->
<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120" viewBox="0 0 240 120">
  <rect x="4" y="4" width="232" height="112" rx="12" fill="#2a7ae2"/>
  <circle cx="60" cy="60" r="36" fill="#f5c542"/>
  <text x="110" y="70" font-size="24" fill="#ffffff">Привет 😀 中文</text>
</svg>"##,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M1 1 L15 8 L1 15 Z" fill="red"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"><rect width="10" height="10"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="-50" height="-10" viewBox="0 0 -5 -5"><rect width="10" height="10"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e9"><rect width="1e9" height="1e9" fill="blue"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1"><rect width="1e9" height="1"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1e9 1e9"><text y="5e8" font-size="1e8">ж</text></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1e9 -1e9 1e-9 1e-9" width="100%" height="10cm"/>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e40" height="NaN"/>"#,
    ];

    #[test]
    fn an_svg_is_as_big_as_it_says() {
        let size = size(SVGS[0]).unwrap();
        assert_eq!((size.width, size.height, size.scale), (240., 120., 1.));
        // With no width or height, the view box's.
        let size = super::size(SVGS[1]).unwrap();
        assert_eq!((size.width, size.height), (16., 16.));
    }

    #[test]
    fn a_large_svg_is_made_smaller() {
        let size = size(SVGS[4]).unwrap();
        assert_eq!((size.width, size.height), (1e9, 1e9));
        let made = (size.width * size.scale * SHARPER) * (size.height * size.scale * SHARPER);
        assert!(made <= MOST_PIXELS * 1.01, "{made}");
        let size = super::size(SVGS[6]).unwrap();
        assert!(size.scale < 1e-4);
    }

    #[test]
    fn what_is_not_an_svg_is_said() {
        assert!(size("").is_err());
        assert!(size("  \n").is_err());
        assert!(size("not an svg at all").is_err());
        assert!(size(SVGS[2]).is_err());
        assert!(size(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10""#).is_err());
    }

    #[test]
    fn the_scale_is_never_nothing() {
        for (width, height) in [
            (0., 0.),
            (1e30, 1e30),
            (f32::MAX, f32::MAX),
            (f32::INFINITY, 1.),
            (1., 1.),
        ] {
            let scale = scale_for(width, height);
            assert!(scale > 0. && scale <= 1., "{width}×{height}: {scale}");
        }
    }

    /// An SVG is read again at each key typed into it, and a panic ends a
    /// release build: every start of every SVG must come to an answer, and
    /// what it comes to is never more pixels than may be.
    #[test]
    fn every_start_of_an_svg_is_read() {
        for svg in SVGS {
            for (end, _) in svg.char_indices().chain([(svg.len(), ' ')]) {
                if let Ok(size) = size(&svg[..end]) {
                    assert!(size.width > 0. && size.height > 0.);
                    assert!(size.scale > 0. && size.scale <= 1.);
                    let made = (size.width as f64 * (size.scale * SHARPER) as f64)
                        * (size.height as f64 * (size.scale * SHARPER) as f64);
                    assert!(made <= MOST_PIXELS as f64 * 1.01, "{made}");
                }
            }
        }
    }
}
