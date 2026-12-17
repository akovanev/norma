//! A picture file shown in a tab: PNG, JPEG, GIF, WebP, BMP, ICO and
//! TIFF. Only looked at, never edited. (An SVG is text, and is edited.)
//!
//! Such a file is an open file like any other ([`OpenFile`]), so it is
//! open once, follows a rename, closes when it is deleted and is read
//! again when it changes on disk; only its [`Content`] is a picture and
//! not text. It is read on a background thread and what is kept is a copy
//! at most [`MOST_SIDE`] pixels a side, never the picture decoded whole.
//! The copy is taken out of the window's store of pictures when the file
//! is closed or read again (`forget_picture`).

use std::{io::Cursor, path::Path, sync::Arc};

use gpui::{
    App, Context, Div, ObjectFit, RenderImage, SharedString, StyledImage, div, img, prelude::*, px,
};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};

use super::{Content, Editor, FileId, OpenFile};
use crate::ui::theme::theme;

/// The longest side of the copy that is kept to draw, in pixels: as big as
/// a picture is drawn on most screens, two pixels to a point.
const MOST_SIDE: u32 = 2048;
/// The biggest picture file read.
const MOST_BYTES: u64 = 256 * 1024 * 1024;
/// The most pixels a picture is decoded with: four bytes each, for a moment.
const MOST_PIXELS: u64 = 100_000_000;

/// A picture as it is shown.
pub struct Picture {
    /// The copy that is drawn.
    pub image: Arc<RenderImage>,
    /// How big the picture is, in its own pixels.
    pub width: u32,
    pub height: u32,
    /// How big its file is.
    pub bytes: u64,
    /// What kind it is: "PNG".
    pub kind: &'static str,
}

impl Picture {
    /// What is said of it under it: "PNG · 1920 × 1080 · 245 KB".
    pub fn label(&self) -> String {
        format!(
            "{} · {} × {} · {}",
            self.kind,
            self.width,
            self.height,
            size_in_words(self.bytes)
        )
    }
}

/// The kinds of picture shown, by what the name of the file ends in.
fn kind_of(path: &Path) -> Option<(&'static str, image::ImageFormat)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => ("PNG", image::ImageFormat::Png),
        "jpg" | "jpeg" => ("JPEG", image::ImageFormat::Jpeg),
        "gif" => ("GIF", image::ImageFormat::Gif),
        "webp" => ("WebP", image::ImageFormat::WebP),
        "bmp" => ("BMP", image::ImageFormat::Bmp),
        "ico" => ("ICO", image::ImageFormat::Ico),
        "tif" | "tiff" => ("TIFF", image::ImageFormat::Tiff),
        _ => return None,
    })
}

/// Whether the file at `path` is shown as a picture, not read as text.
pub fn is_picture(path: &Path) -> bool {
    kind_of(path).is_some()
}

/// What reading a picture file came to.
pub(super) enum Read {
    Picture(Picture),
    /// Why it can't be shown.
    Note(String),
    /// It is no picture of its kind, whatever its name says: it is read
    /// as any other file is.
    NotPicture,
}

/// Reads the picture at `path` and makes the copy to draw, or says why it
/// can't be shown. Blocking: for a background thread.
pub(super) fn read(path: &Path) -> Read {
    match read_picture(path) {
        Ok(picture) => Read::Picture(picture),
        Err(Some(note)) => Read::Note(note),
        Err(None) => Read::NotPicture,
    }
}

/// The picture at `path`, or why it can't be shown; `None` when it can't
/// be read as a picture at all.
fn read_picture(path: &Path) -> Result<Picture, Option<String>> {
    let (kind, format) = kind_of(path).ok_or(None)?;
    let bytes = std::fs::metadata(path)
        .map_err(|error| Some(error.to_string()))?
        .len();
    if bytes > MOST_BYTES {
        return Err(Some(format!(
            "This picture is too large to show ({}).",
            size_in_words(bytes)
        )));
    }
    let data = std::fs::read(path).map_err(|error| Some(error.to_string()))?;
    // What can't be decoded is shown as any other file is.
    let mut decoder = ImageReader::with_format(Cursor::new(&data[..]), format)
        .into_decoder()
        .map_err(|_| None)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return Err(None);
    }
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(Some(format!(
            "This picture is too large to show ({width} × {height} pixels)."
        )));
    }
    let orientation = decoder.orientation().map_err(|_| None)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| None)?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let small = if width > MOST_SIDE || height > MOST_SIDE {
        picture.thumbnail(MOST_SIDE, MOST_SIDE)
    } else {
        picture
    };
    // GPUI draws blue first.
    let mut pixels = small.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new([Frame::new(pixels)]));
    Ok(Picture {
        image,
        width,
        height,
        bytes,
        kind,
    })
}

fn size_in_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

impl OpenFile {
    /// The picture the file is, when it is one and has been read.
    pub fn picture(&self) -> Option<&Picture> {
        match &self.content {
            Content::Image(picture) => Some(picture),
            _ => None,
        }
    }
}

impl Editor {
    /// Reads the picture file `id` on a background thread and shows it.
    pub(super) fn load_picture(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(path) = self.file_by_id(id).map(|file| file.path.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn({
                    let path = path.clone();
                    async move {
                        let stamp = super::file_ops::stamp(&path).ok();
                        (read(&path), stamp)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(file) = this.file_by_id_mut(id) else {
                    // Closed meanwhile: the copy was never drawn.
                    return;
                };
                if file.path != path {
                    // Renamed meanwhile.
                    return this.load(id, cx);
                }
                // Text typed in one that was not a picture is kept.
                if file.is_dirty() || file.writing {
                    return;
                }
                let (read, stamp) = read;
                let content = match read {
                    Read::Picture(picture) => Content::Image(picture),
                    Read::Note(note) => Content::Failed(note),
                    Read::NotPicture => return this.load_text(id, path, cx),
                };
                file.stamp = stamp;
                file.problem = None;
                let old = std::mem::replace(&mut file.content, content);
                forget_picture(old, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The picture the pane at `index` shows, if it shows one: as big as
    /// it is, or smaller to fit, in the middle, with what it is under it.
    pub(super) fn render_picture(&self, index: usize) -> Option<Div> {
        let theme = theme();
        let pane = &self.panes[index];
        let (_, file) = self.shown_at(index)?;
        let picture = file.picture()?;
        // In points, as big as it is in pixels (as a browser shows it).
        let (width, height) = (picture.width as f32, picture.height as f32);
        Some(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .bg(theme.background)
                // The keyboard is here while the pane is the active one,
                // though no key does anything to a picture.
                .track_focus(&pane.focus)
                .key_context("Picture")
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .p_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(picture.image.clone())
                                .id(("picture", pane.id.0))
                                .size_full()
                                .max_w(px(width))
                                .max_h(px(height))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .pb_2()
                        .flex()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(picture.label())),
                ),
        )
    }

    /// What the picture shown in the active pane is, as it is said under
    /// it; `None` when the pane shows no picture. For tests.
    pub fn picture_label(&self) -> Option<String> {
        Some(self.file()?.picture()?.label())
    }
}

/// Takes the copy of a picture that is no longer shown out of the store
/// of pictures of every window, which would keep it otherwise.
pub(super) fn forget_picture(content: Content, cx: &mut App) {
    if let Content::Image(picture) = content {
        cx.drop_image(picture.image, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_told_by_their_names() {
        for name in [
            "a.png", "b.JPG", "c.jpeg", "d.gif", "e.webp", "f.bmp", "g.ico", "h.tiff",
        ] {
            assert!(is_picture(Path::new(name)), "{name}");
        }
        for name in ["a.txt", "png", "b.md", "c.pngx", "d.svg"] {
            assert!(!is_picture(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn sizes_in_words() {
        assert_eq!(size_in_words(12), "12 bytes");
        assert_eq!(size_in_words(250_880), "245 KB");
        assert_eq!(size_in_words(3 * 1_048_576 + 524_288), "3.5 MB");
    }
}
