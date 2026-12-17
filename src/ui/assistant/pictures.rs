//! Pictures said with a message: what a paste is taken as, and a picture
//! made ready to send and to show.
//!
//! A picture is read once, off the UI thread ([`prepare`]): what is sent
//! is the file as it was pasted where the providers take that kind, and a
//! PNG made of it where they do not; what is shown is a small copy, so
//! that the picture at its full size is never kept decoded.

use std::{io::Cursor, sync::Arc};

use gpui::{ClipboardEntry, ClipboardItem, ImageFormat, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};

use crate::model::{agent, chats};

/// The biggest picture sent, in bytes of its file.
const MOST_BYTES: usize = 30 * 1024 * 1024;
/// The biggest that is read to make a PNG of: a bitmap is every pixel
/// written out, and many times the PNG it makes.
const MOST_READ: usize = 400 * 1024 * 1024;
/// The longest side of the copy that is shown, in pixels: twice what it
/// is drawn at, for a screen that has two to a point.
const PREVIEW_SIDE: u32 = 480;
/// The most room a picture takes in a conversation.
const SHOWN_WIDTH: f32 = 240.;
const SHOWN_HEIGHT: f32 = 160.;

/// What a paste into the message is.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pasted {
    Text(String),
    Picture(gpui::Image),
    Nothing,
}

/// What `item` is pasted as. Text, where there is any: macOS hands over
/// a picture only when there is no text, and so does this where the
/// system hands over both (cells copied from a spreadsheet on Windows).
pub(super) fn pasted(item: &ClipboardItem) -> Pasted {
    if let Some(text) = item.text().filter(|text| !text.is_empty()) {
        return Pasted::Text(text);
    }
    item.entries()
        .iter()
        .find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(Pasted::Picture(image.clone())),
            _ => None,
        })
        .unwrap_or(Pasted::Nothing)
}

/// A picture said, or to be said, with a message.
#[derive(Clone)]
pub(super) struct Picture {
    /// As it is sent. Not there in a conversation that was kept and
    /// opened again: the bytes are not kept.
    pub image: Option<agent::Image>,
    /// What is kept of it: its kind and how big it is.
    pub note: chats::Picture,
    /// A small copy, to draw. Not there without `image`.
    pub preview: Option<Arc<RenderImage>>,
}

impl Picture {
    /// One of a kept conversation, of which only the note is left.
    pub fn kept(note: chats::Picture) -> Self {
        Self {
            image: None,
            note,
            preview: None,
        }
    }

    /// How big it is drawn in a conversation, in points: as big as it
    /// is, as far as there is room, and never out of shape.
    pub fn shown_size(&self) -> (f32, f32) {
        let (width, height) = (
            self.note.width.max(1) as f32,
            self.note.height.max(1) as f32,
        );
        let scale = (SHOWN_WIDTH / width).min(SHOWN_HEIGHT / height).min(1.);
        ((width * scale).max(1.), (height * scale).max(1.))
    }

    /// What says it in words: "PNG · 640 × 480".
    pub fn label(&self) -> String {
        let kind = self
            .note
            .media_type
            .strip_prefix("image/")
            .unwrap_or(&self.note.media_type)
            .to_uppercase();
        format!("{kind} · {} × {}", self.note.width, self.note.height)
    }
}

/// The kinds both providers take as they are, and how each is read.
fn sent_as_is(format: ImageFormat) -> Option<(&'static str, image::ImageFormat)> {
    match format {
        ImageFormat::Png => Some(("image/png", image::ImageFormat::Png)),
        ImageFormat::Jpeg => Some(("image/jpeg", image::ImageFormat::Jpeg)),
        ImageFormat::Gif => Some(("image/gif", image::ImageFormat::Gif)),
        ImageFormat::Webp => Some(("image/webp", image::ImageFormat::WebP)),
        _ => None,
    }
}

/// The kinds that are made into a PNG to send.
fn read_as(format: ImageFormat) -> Option<image::ImageFormat> {
    match format {
        ImageFormat::Bmp => Some(image::ImageFormat::Bmp),
        ImageFormat::Tiff => Some(image::ImageFormat::Tiff),
        ImageFormat::Ico => Some(image::ImageFormat::Ico),
        ImageFormat::Pnm => Some(image::ImageFormat::Pnm),
        _ => None,
    }
}

const UNREADABLE: &str = "The picture on the clipboard could not be read.";

/// Reads `pasted`, upright as its file says it is.
fn decode(bytes: &[u8], format: image::ImageFormat) -> Option<DynamicImage> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some(picture)
}

/// Makes a pasted picture ready to send and to show, or says why it is
/// not taken. Reads all of it, so for a background thread.
pub(super) fn prepare(pasted: gpui::Image) -> Result<Picture, String> {
    let too_big = |bytes: usize| {
        format!(
            "The picture is too big to send ({} MB; at most {} MB).",
            bytes / (1024 * 1024),
            MOST_BYTES / (1024 * 1024)
        )
    };
    let as_is = sent_as_is(pasted.format);
    let most = if as_is.is_some() {
        MOST_BYTES
    } else {
        MOST_READ
    };
    if pasted.bytes.len() > most {
        return Err(too_big(pasted.bytes.len()));
    }
    let format = as_is
        .map(|(_, format)| format)
        .or_else(|| read_as(pasted.format))
        .ok_or_else(|| {
            format!(
                "A picture of this kind ({}) can't be sent.",
                pasted.format.mime_type()
            )
        })?;
    let picture = decode(&pasted.bytes, format).ok_or_else(|| UNREADABLE.to_string())?;
    let (width, height) = (picture.width(), picture.height());
    if width == 0 || height == 0 {
        return Err(UNREADABLE.to_string());
    }
    let (media_type, bytes) = match as_is {
        Some((media_type, _)) => (media_type, pasted.bytes),
        None => {
            let mut png = Vec::new();
            picture
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .map_err(|_| UNREADABLE.to_string())?;
            if png.len() > MOST_BYTES {
                return Err(too_big(png.len()));
            }
            ("image/png", png)
        }
    };
    let small = if width > PREVIEW_SIDE || height > PREVIEW_SIDE {
        picture.thumbnail(PREVIEW_SIDE, PREVIEW_SIDE)
    } else {
        picture
    };
    // GPUI draws blue first.
    let mut pixels = small.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Picture {
        image: Some(agent::Image {
            media_type: media_type.to_string(),
            bytes: Arc::from(bytes),
        }),
        note: chats::Picture {
            media_type: media_type.to_string(),
            width,
            height,
        },
        preview: Some(Arc::new(RenderImage::new([Frame::new(pixels)]))),
    })
}

#[cfg(test)]
mod tests {
    use gpui::ClipboardString;

    use super::*;

    /// A picture of `width` by `height`, red on the left and blue on the
    /// right, as a file of `format`.
    fn file(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let pixels = image::RgbImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                image::Rgb([220, 40, 40])
            } else {
                image::Rgb([40, 80, 220])
            }
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(pixels)
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    fn picture(format: ImageFormat, bytes: Vec<u8>) -> gpui::Image {
        gpui::Image::from_bytes(format, bytes)
    }

    #[test]
    fn a_paste_is_text_where_there_is_any() {
        let png = picture(ImageFormat::Png, file(4, 4, image::ImageFormat::Png));
        let text = |text: &str| ClipboardEntry::String(ClipboardString::new(text.to_string()));
        // As macOS hands over a picture: alone.
        let alone = ClipboardItem::new_image(&png);
        assert_eq!(pasted(&alone), Pasted::Picture(png.clone()));
        // As Windows hands over cells copied from a spreadsheet: both,
        // in either order.
        for entries in [
            vec![text("a\tb"), ClipboardEntry::Image(png.clone())],
            vec![ClipboardEntry::Image(png.clone()), text("a\tb")],
        ] {
            assert_eq!(
                pasted(&ClipboardItem { entries }),
                Pasted::Text("a\tb".to_string())
            );
        }
        // Text that is nothing is not what was copied.
        let empty = ClipboardItem {
            entries: vec![text(""), ClipboardEntry::Image(png.clone())],
        };
        assert_eq!(pasted(&empty), Pasted::Picture(png));
        assert_eq!(
            pasted(&ClipboardItem::new_string("hello".to_string())),
            Pasted::Text("hello".to_string())
        );
        assert_eq!(
            pasted(&ClipboardItem {
                entries: Vec::new()
            }),
            Pasted::Nothing
        );
    }

    #[test]
    fn a_png_is_sent_as_it_was_pasted() {
        let bytes = file(1200, 600, image::ImageFormat::Png);
        let ready = prepare(picture(ImageFormat::Png, bytes.clone())).unwrap();
        let sent = ready.image.as_ref().unwrap();
        assert_eq!(sent.media_type, "image/png");
        assert_eq!(&sent.bytes[..], &bytes[..]);
        assert_eq!((ready.note.width, ready.note.height), (1200, 600));
        assert_eq!(ready.label(), "PNG · 1200 × 600");
        // Shown small, in shape, and blue first.
        let preview = ready.preview.as_ref().unwrap();
        let size = preview.size(0);
        assert_eq!((size.width.0, size.height.0), (480, 240));
        assert_eq!(&preview.as_bytes(0).unwrap()[..4], &[40, 40, 220, 255]);
        assert_eq!(ready.shown_size(), (240., 120.));
    }

    #[test]
    fn what_the_providers_do_not_take_is_made_a_png() {
        // As Windows hands over a picture (a bitmap), and macOS one that
        // another program copied (a TIFF).
        for (format, written) in [
            (ImageFormat::Bmp, image::ImageFormat::Bmp),
            (ImageFormat::Tiff, image::ImageFormat::Tiff),
        ] {
            let ready = prepare(picture(format, file(20, 10, written))).unwrap();
            let sent = ready.image.as_ref().unwrap();
            assert_eq!(sent.media_type, "image/png");
            assert_eq!(ready.note.media_type, "image/png");
            assert!(sent.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            let again = image::load_from_memory(&sent.bytes).unwrap();
            assert_eq!((again.width(), again.height()), (20, 10));
            // One smaller than its room is shown as big as it is.
            assert_eq!(ready.shown_size(), (20., 10.));
            assert_eq!(ready.preview.as_ref().unwrap().size(0).width.0, 20);
        }
        let jpeg = file(8, 8, image::ImageFormat::Jpeg);
        let ready = prepare(picture(ImageFormat::Jpeg, jpeg.clone())).unwrap();
        let sent = ready.image.unwrap();
        assert_eq!(sent.media_type, "image/jpeg");
        assert_eq!(&sent.bytes[..], &jpeg[..]);
    }

    #[test]
    fn what_is_no_picture_is_not_taken() {
        // Cut anywhere, a file is refused in words or read as far as it
        // goes (one that lacks only its end), never a panic.
        let png = file(16, 16, image::ImageFormat::Png);
        for end in 0..png.len() {
            match prepare(picture(ImageFormat::Png, png[..end].to_vec())) {
                Ok(read) => assert_eq!((read.note.width, read.note.height), (16, 16)),
                Err(why) => assert_eq!(why, UNREADABLE, "cut at {end}"),
            }
        }
        let start = prepare(picture(ImageFormat::Png, png[..40].to_vec()));
        assert_eq!(start.err().as_deref(), Some(UNREADABLE));
        let said_png = prepare(picture(ImageFormat::Png, b"not a picture".to_vec()));
        assert_eq!(said_png.err().as_deref(), Some(UNREADABLE));
        let svg = prepare(picture(ImageFormat::Svg, b"<svg/>".to_vec()));
        assert!(svg.is_err_and(|why| why.contains("image/svg+xml")));
        let big = prepare(picture(ImageFormat::Png, vec![0; MOST_BYTES + 1]));
        assert!(big.is_err_and(|why| why.contains("too big")));
    }

    #[test]
    fn a_big_bitmap_is_sent_as_the_small_png_it_makes() {
        // A screen as Windows hands it over: every pixel written out.
        let bitmap = file(3600, 3000, image::ImageFormat::Bmp);
        assert!(bitmap.len() > MOST_BYTES);
        let ready = prepare(picture(ImageFormat::Bmp, bitmap)).unwrap();
        assert!(ready.image.unwrap().bytes.len() < MOST_BYTES / 10);
        assert_eq!((ready.note.width, ready.note.height), (3600, 3000));
    }

    #[test]
    fn a_kept_picture_is_only_its_note() {
        let kept = Picture::kept(chats::Picture {
            media_type: "image/jpeg".to_string(),
            width: 4000,
            height: 3000,
        });
        assert!(kept.image.is_none() && kept.preview.is_none());
        assert_eq!(kept.label(), "JPEG · 4000 × 3000");
        let (width, height) = kept.shown_size();
        assert!((width - 213.33).abs() < 0.1 && height == 160.);
    }
}
