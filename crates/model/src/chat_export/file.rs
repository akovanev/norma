//! The file a PDF is: numbered objects one after another, then where
//! each starts.

use std::fmt::Write as _;

/// The objects of a file, numbered from 1 in the order they were asked
/// for, each written when what is in it is known.
pub(super) struct Doc {
    objects: Vec<Vec<u8>>,
    /// Streams are packed.
    pack: bool,
}

impl Doc {
    pub fn new(pack: bool) -> Self {
        Self {
            objects: Vec::new(),
            pack,
        }
    }

    /// The number of an object to be written later.
    pub fn reserve(&mut self) -> usize {
        self.objects.push(Vec::new());
        self.objects.len()
    }

    pub fn set(&mut self, id: usize, body: &str) {
        if let Some(object) = self.objects.get_mut(id.wrapping_sub(1)) {
            *object = body.as_bytes().to_vec();
        }
    }

    /// An object that is a stream of `data`, with `entries` in its
    /// dictionary beside its length.
    pub fn set_stream(&mut self, id: usize, entries: &str, data: &[u8]) {
        let packed;
        let (data, filter) = if self.pack {
            packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
            (packed.as_slice(), " /Filter /FlateDecode")
        } else {
            (data, "")
        };
        let mut body =
            format!("<< {entries} /Length {}{filter} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        if let Some(object) = self.objects.get_mut(id.wrapping_sub(1)) {
            *object = body;
        }
    }

    /// The file, which starts at the object `root` and is described by
    /// the object `info`.
    pub fn finish(self, root: usize, info: usize) -> Vec<u8> {
        // The second line says that not all of the file is text.
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut starts = Vec::with_capacity(self.objects.len());
        for (index, object) in self.objects.iter().enumerate() {
            starts.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let table = out.len();
        let count = self.objects.len() + 1;
        let mut end = format!("xref\n0 {count}\n0000000000 65535 f \n");
        for start in starts {
            let _ = writeln!(end, "{start:010} 00000 n ");
        }
        let _ = write!(
            end,
            "trailer\n<< /Size {count} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{table}\n%%EOF\n"
        );
        out.extend_from_slice(end.as_bytes());
        out
    }
}

/// A number as a PDF has it.
pub(super) fn num(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// Text as a string of a PDF that any letter can be in: UTF-16, in hex.
pub(super) fn text_string(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// An address as a string of a PDF: what is not plain is written by its
/// number, as addresses have it.
pub(super) fn address_string(address: &str) -> String {
    let mut out = String::from("(");
    for byte in address.bytes() {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(byte as char);
            }
            0x21..=0x7E => out.push(byte as char),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out.push(')');
    out
}
