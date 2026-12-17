//! The fonts a PDF is written in. The fonts every reader of PDFs has
//! know Latin letters only, so the system's own are read (TrueType
//! outlines, from a file or a collection) and what is used of them is
//! put into the file: the outlines of the glyphs drawn, under the
//! numbers they had, with the table that says which letter each is, so
//! the text can still be selected and searched. Where no such font is
//! found the reader's own Courier is used, and a letter it lacks is `?`.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    path::{Path, PathBuf},
};

use ttf_parser::{Face, GlyphId, Tag};

use super::{
    Turn,
    file::{Doc, num},
};

/// The faces a text is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
    MonoBold,
}

impl Slot {
    const ALL: [Slot; 6] = [
        Slot::Regular,
        Slot::Bold,
        Slot::Italic,
        Slot::BoldItalic,
        Slot::Mono,
        Slot::MonoBold,
    ];

    /// The face of the same family that is bold or italic as well.
    pub fn with(self, bold: bool, italic: bool) -> Slot {
        let mono = matches!(self, Slot::Mono | Slot::MonoBold);
        let bold = bold || matches!(self, Slot::Bold | Slot::BoldItalic | Slot::MonoBold);
        let italic = italic || matches!(self, Slot::Italic | Slot::BoldItalic);
        match (mono, bold, italic) {
            (true, true, _) => Slot::MonoBold,
            (true, false, _) => Slot::Mono,
            (false, true, true) => Slot::BoldItalic,
            (false, true, false) => Slot::Bold,
            (false, false, true) => Slot::Italic,
            (false, false, false) => Slot::Regular,
        }
    }

    fn bold(self) -> bool {
        matches!(self, Slot::Bold | Slot::BoldItalic | Slot::MonoBold)
    }

    fn italic(self) -> bool {
        matches!(self, Slot::Italic | Slot::BoldItalic)
    }

    /// The names of the files it may be in, the best first.
    fn names(self) -> &'static [&'static str] {
        match self {
            Slot::Regular => &[
                "Arial.ttf",
                "arial.ttf",
                "DejaVuSans.ttf",
                "LiberationSans-Regular.ttf",
            ],
            Slot::Bold => &[
                "Arial Bold.ttf",
                "arialbd.ttf",
                "DejaVuSans-Bold.ttf",
                "LiberationSans-Bold.ttf",
            ],
            Slot::Italic => &[
                "Arial Italic.ttf",
                "ariali.ttf",
                "DejaVuSans-Oblique.ttf",
                "LiberationSans-Italic.ttf",
            ],
            Slot::BoldItalic => &[
                "Arial Bold Italic.ttf",
                "arialbi.ttf",
                "DejaVuSans-BoldOblique.ttf",
                "LiberationSans-BoldItalic.ttf",
            ],
            Slot::Mono => &[
                "Menlo.ttc",
                "consola.ttf",
                "Courier New.ttf",
                "cour.ttf",
                "DejaVuSansMono.ttf",
                "LiberationMono-Regular.ttf",
            ],
            Slot::MonoBold => &[
                "Menlo.ttc",
                "consolab.ttf",
                "Courier New Bold.ttf",
                "courbd.ttf",
                "DejaVuSansMono-Bold.ttf",
                "LiberationMono-Bold.ttf",
            ],
        }
    }
}

/// Fonts with many more letters, looked in for what the others lack.
const SPARE: [&str; 6] = [
    "Arial Unicode.ttf",
    "msyh.ttc",
    "msgothic.ttc",
    "malgun.ttf",
    "seguisym.ttf",
    "DroidSansFallbackFull.ttf",
];

/// No file of a font is read past this.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;

/// The folders the system keeps its fonts in.
fn folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        "/System/Library/Fonts/Supplemental",
        "/System/Library/Fonts",
        "/Library/Fonts",
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/truetype/liberation",
        "/usr/share/fonts/truetype/droid",
        "/usr/share/fonts/TTF",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if cfg!(windows) {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        folders.insert(0, Path::new(&windows).join("Fonts"));
    }
    folders
}

/// One face, as its file has it.
struct File {
    data: Vec<u8>,
    /// Which face of a collection.
    index: u32,
}

/// The fonts read for a PDF: nothing of them is looked at until one is
/// written.
#[derive(Default)]
pub struct Fonts {
    files: Vec<File>,
    /// Where in `files` the face of each `Slot` is.
    slots: [Option<usize>; 6],
    spare: Vec<usize>,
}

impl Fonts {
    /// No fonts: the PDF names the reader's own Courier, which has
    /// Latin letters only.
    pub fn none() -> Self {
        Self::default()
    }

    /// The system's fonts. Blocking.
    pub fn system() -> Self {
        let folders = folders();
        let mut fonts = Self::default();
        for slot in Slot::ALL {
            let file = slot.names().iter().find_map(|name| {
                folders
                    .iter()
                    .find_map(|folder| read(&folder.join(name), slot.bold(), slot.italic()))
            });
            if let Some(file) = file {
                fonts.slots[slot as usize] = Some(fonts.files.len());
                fonts.files.push(file);
            }
        }
        fonts
    }

    /// The system's fonts, with those of many more letters read too if
    /// the conversation has letters the others lack. Blocking.
    pub fn for_text(title: &str, turns: &[Turn]) -> Self {
        let mut fonts = Self::system();
        let Some(regular) = fonts.slots[Slot::Regular as usize] else {
            return fonts;
        };
        let mut lacking: BTreeSet<char> = {
            let Some(face) = fonts.files[regular].face() else {
                return fonts;
            };
            std::iter::once(title)
                .chain(turns.iter().map(|turn| turn.text.as_str()))
                .flat_map(str::chars)
                .filter(|ch| !unseen(*ch) && !ch.is_whitespace())
                .filter(|ch| face.glyph_index(*ch).is_none())
                .collect()
        };
        if lacking.is_empty() {
            return fonts;
        }
        let folders = folders();
        for name in SPARE {
            let Some(file) = folders
                .iter()
                .find_map(|folder| read(&folder.join(name), false, false))
            else {
                continue;
            };
            if let Some(face) = file.face() {
                lacking.retain(|ch| face.glyph_index(*ch).is_none());
            }
            fonts.spare.push(fonts.files.len());
            fonts.files.push(file);
            if lacking.is_empty() {
                break;
            }
        }
        fonts
    }

    /// Whether the letters are put into the file, or left to the
    /// reader's own Courier.
    pub fn found(&self) -> bool {
        self.slots[Slot::Regular as usize].is_some()
    }
}

impl File {
    fn face(&self) -> Option<Face<'_>> {
        Face::parse(&self.data, self.index).ok()
    }
}

/// The face in the file at `path` that is `bold` and `italic` or not,
/// if it can be put into a PDF.
fn read(path: &Path, bold: bool, italic: bool) -> Option<File> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > LARGEST_FILE {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let count = ttf_parser::fonts_in_collection(&data);
    let index = (0..count.unwrap_or(1)).find(|index| {
        Face::parse(&data, *index).is_ok_and(|face| {
            // A file of one face is taken by its name.
            usable(&face)
                && (count.is_none() || (face.is_bold() == bold && face.is_italic() == italic))
        })
    })?;
    Some(File { data, index })
}

fn table<'a>(face: &Face<'a>, name: &[u8; 4]) -> &'a [u8] {
    face.raw_face().table(Tag::from_bytes(name)).unwrap_or(&[])
}

/// Whether `face` can be put into a PDF by `subset`: outlines of
/// TrueType's kind, one design, and leave to.
fn usable(face: &Face) -> bool {
    !face.is_variable()
        && face.permissions() != Some(ttf_parser::Permissions::Restricted)
        && face.units_per_em() > 0
        && face.number_of_glyphs() > 0
        && !table(face, b"glyf").is_empty()
        && !table(face, b"loca").is_empty()
        && !table(face, b"hmtx").is_empty()
        && table(face, b"head").len() >= 54
        && table(face, b"hhea").len() >= 36
        && table(face, b"maxp").len() >= 6
}

/// What takes no place in a line: marks that join or choose, and what
/// only tells a terminal something.
pub(super) fn unseen(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        )
}

/// A letter as it is drawn: in which face, by which number there, and
/// how wide, in parts of its size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Found {
    pub face: usize,
    pub code: u16,
    pub width: f32,
}

struct Used<'a> {
    face: Face<'a>,
    /// The glyphs drawn, and a letter each stands for.
    glyphs: BTreeMap<u16, char>,
}

/// The fonts as a PDF is written in them, and what was drawn in each.
pub(super) struct Faces<'a> {
    /// Empty where the reader's own Courier is used.
    faces: Vec<Used<'a>>,
    slots: [usize; 6],
    spare: Vec<usize>,
    /// Which of Courier's four faces were drawn in.
    courier: [bool; 4],
    found: HashMap<(Slot, char), Found>,
}

const COURIER: [&str; 4] = [
    "Courier",
    "Courier-Bold",
    "Courier-Oblique",
    "Courier-BoldOblique",
];

impl<'a> Faces<'a> {
    pub fn new(fonts: &'a Fonts) -> Self {
        let mut faces: Vec<Used<'a>> = fonts
            .files
            .iter()
            .filter_map(File::face)
            .map(|face| Used {
                face,
                glyphs: BTreeMap::new(),
            })
            .collect();
        let regular = fonts.slots[Slot::Regular as usize];
        // All of them or none: a face that is not read now was read
        // when it was chosen.
        if faces.len() != fonts.files.len() || regular.is_none() {
            faces.clear();
        }
        let regular = regular.unwrap_or(0);
        let at = |slot: Slot, or: usize| fonts.slots[slot as usize].unwrap_or(or);
        let bold = at(Slot::Bold, regular);
        let mono = at(Slot::Mono, regular);
        Self {
            faces,
            slots: [
                regular,
                bold,
                at(Slot::Italic, regular),
                at(Slot::BoldItalic, bold),
                mono,
                at(Slot::MonoBold, mono),
            ],
            spare: fonts.spare.clone(),
            courier: [false; 4],
            found: HashMap::new(),
        }
    }

    /// How `ch` is drawn in the face of `slot`: there, or else in a
    /// face that has it, or as the mark of a letter that is missing.
    pub fn glyph(&mut self, slot: Slot, ch: char) -> Found {
        if let Some(found) = self.found.get(&(slot, ch)) {
            return *found;
        }
        let found = if self.faces.is_empty() {
            let face = match slot {
                Slot::Regular | Slot::Mono => 0,
                Slot::Bold | Slot::MonoBold => 1,
                Slot::Italic => 2,
                Slot::BoldItalic => 3,
            };
            self.courier[face] = true;
            Found {
                face,
                code: u16::from(win_ansi(ch).unwrap_or(b'?')),
                width: 0.6,
            }
        } else {
            let first = self.slots[slot as usize];
            let order = std::iter::once(first)
                .chain(self.spare.iter().copied())
                .chain(std::iter::once(self.slots[0]));
            let hit = order
                .filter_map(|at| {
                    let id = self.faces.get(at)?.face.glyph_index(ch)?;
                    (id.0 != 0).then_some((at, id))
                })
                .next();
            let (at, id, stands_for) = match hit {
                Some((at, id)) => (at, id, ch),
                None => (first, GlyphId(0), '\u{FFFD}'),
            };
            match self.faces.get_mut(at) {
                Some(used) => {
                    used.glyphs.entry(id.0).or_insert(stands_for);
                    let advance = used.face.glyph_hor_advance(id).unwrap_or(0);
                    Found {
                        face: at,
                        code: id.0,
                        width: f32::from(advance) / f32::from(used.face.units_per_em().max(1)),
                    }
                }
                None => Found {
                    face: 0,
                    code: 0,
                    width: 0.,
                },
            }
        };
        self.found.insert((slot, ch), found);
        found
    }

    /// The glyphs numbered `codes` of the face at `face`, as a PDF
    /// shows them.
    pub fn shown(&self, codes: &[u16], out: &mut String) {
        out.push('<');
        for code in codes {
            if self.faces.is_empty() {
                let _ = write!(out, "{:02X}", code & 0xFF);
            } else {
                let _ = write!(out, "{code:04X}");
            }
        }
        out.push('>');
    }

    /// Writes the faces that were drawn in, and says the object each
    /// is, by its place.
    pub fn write(&self, doc: &mut Doc) -> Vec<(usize, usize)> {
        let mut written = Vec::new();
        if self.faces.is_empty() {
            for (face, name) in COURIER.iter().enumerate() {
                if self.courier[face] {
                    let id = doc.reserve();
                    doc.set(
                        id,
                        &format!(
                            "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
                        ),
                    );
                    written.push((face, id));
                }
            }
            return written;
        }
        for (at, used) in self.faces.iter().enumerate() {
            if !used.glyphs.is_empty() {
                written.push((at, embed(doc, at, used)));
            }
        }
        written
    }
}

/// The byte of `ch` in the encoding the reader's own fonts are asked
/// for in (Windows' Latin one), if it has one.
fn win_ansi(ch: char) -> Option<u8> {
    Some(match ch {
        ' '..='~' => ch as u8,
        '\u{A0}'..='\u{FF}' => ch as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        _ => return None,
    })
}

/// Puts what was drawn of a face into the file, and says which object
/// the font is.
fn embed(doc: &mut Doc, at: usize, used: &Used) -> usize {
    let face = &used.face;
    let per_em = 1000. / f32::from(face.units_per_em().max(1));
    let scaled = |value: i16| num(f32::from(value) * per_em);
    // Six letters in front say that only a part of the font is here.
    let mut tag = String::new();
    let mut rest = at;
    for _ in 0..6 {
        tag.push((b'A' + (rest % 26) as u8) as char);
        rest /= 26;
    }
    let name: String = face
        .names()
        .into_iter()
        .find(|name| name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        // Kept as Unicode, or else in an encoding whose plain letters
        // are the same.
        .map(|name| {
            name.to_string()
                .unwrap_or_else(|| name.name.iter().map(|byte| *byte as char).collect())
        })
        .unwrap_or_default()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .take(60)
        .collect();
    let name = if name.is_empty() {
        format!("{tag}+Font{at}")
    } else {
        format!("{tag}+{name}")
    };

    let (font, child, descriptor, file, letters) = (
        doc.reserve(),
        doc.reserve(),
        doc.reserve(),
        doc.reserve(),
        doc.reserve(),
    );
    doc.set(
        font,
        &format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
             /DescendantFonts [{child} 0 R] /ToUnicode {letters} 0 R >>"
        ),
    );
    let mut widths = String::new();
    for id in used.glyphs.keys() {
        let advance = face.glyph_hor_advance(GlyphId(*id)).unwrap_or(0);
        let _ = write!(widths, "{id} [{}] ", num(f32::from(advance) * per_em));
    }
    doc.set(
        child,
        &format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {descriptor} 0 R /DW 1000 /W [{widths}] /CIDToGIDMap /Identity >>"
        ),
    );
    let bounds = face.global_bounding_box();
    // "Symbolic": its letters are told by the table, not by an encoding.
    let mut flags = 4;
    if face.is_monospaced() {
        flags |= 1;
    }
    if face.is_italic() {
        flags |= 64;
    }
    doc.set(
        descriptor,
        &format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} \
             /FontBBox [{} {} {} {}] /ItalicAngle {} /Ascent {} /Descent {} /CapHeight {} \
             /StemV {} /FontFile2 {file} 0 R >>",
            scaled(bounds.x_min),
            scaled(bounds.y_min),
            scaled(bounds.x_max),
            scaled(bounds.y_max),
            num(face.italic_angle()),
            scaled(face.ascender()),
            scaled(face.descender()),
            scaled(face.capital_height().unwrap_or(face.ascender())),
            if face.is_bold() { 120 } else { 80 },
        ),
    );
    let ids: BTreeSet<u16> = used.glyphs.keys().copied().collect();
    let data = subset(face, &ids);
    doc.set_stream(file, &format!("/Length1 {}", data.len()), &data);

    // Which letter each glyph is, for selecting and searching.
    let mut map = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let pairs: Vec<(&u16, &char)> = used.glyphs.iter().collect();
    for group in pairs.chunks(100) {
        let _ = writeln!(map, "{} beginbfchar", group.len());
        for (id, ch) in group {
            let _ = write!(map, "<{id:04X}> <");
            for unit in ch.encode_utf16(&mut [0; 2]) {
                let _ = write!(map, "{unit:04X}");
            }
            map.push_str(">\n");
        }
        map.push_str("endbfchar\n");
    }
    map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    doc.set_stream(letters, "", map.as_bytes());
    font
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// The outline of glyph `id` as the font's file has it: nothing for one
/// with no outline, or a file that is not as it should be.
fn outline<'a>(glyf: &'a [u8], loca: &[u8], long: bool, id: u16) -> &'a [u8] {
    let place = |id: usize| -> Option<usize> {
        if long {
            u32_at(loca, id * 4).map(|at| at as usize)
        } else {
            u16_at(loca, id * 2).map(|at| usize::from(at) * 2)
        }
    };
    let id = usize::from(id);
    match (place(id), place(id + 1)) {
        (Some(from), Some(to)) if from < to => glyf.get(from..to).unwrap_or(&[]),
        _ => &[],
    }
}

/// The glyphs an outline made of other glyphs is made of.
fn components(outline: &[u8]) -> Vec<u16> {
    let mut ids = Vec::new();
    // Fewer than no contours: made of others.
    if u16_at(outline, 0).is_none_or(|contours| contours < 0x8000) {
        return ids;
    }
    let mut at = 10;
    // No more than could be in it, whatever it says.
    for _ in 0..outline.len() / 4 {
        let (Some(flags), Some(id)) = (u16_at(outline, at), u16_at(outline, at + 2)) else {
            break;
        };
        ids.push(id);
        at += 4;
        at += if flags & 0x0001 != 0 { 4 } else { 2 };
        at += match flags {
            flags if flags & 0x0008 != 0 => 2,
            flags if flags & 0x0040 != 0 => 4,
            flags if flags & 0x0080 != 0 => 8,
            _ => 0,
        };
        if flags & 0x0020 == 0 {
            break;
        }
    }
    ids
}

/// A font file with the outlines of the glyphs `ids` of `face` only
/// (and of those they are made of), under the numbers they had, and
/// without the tables a PDF has no use for. The glyphs after the last
/// one drawn are left off.
fn subset(face: &Face, ids: &BTreeSet<u16>) -> Vec<u8> {
    let (head, hhea, maxp) = (
        table(face, b"head"),
        table(face, b"hhea"),
        table(face, b"maxp"),
    );
    let (glyf, loca, hmtx) = (
        table(face, b"glyf"),
        table(face, b"loca"),
        table(face, b"hmtx"),
    );
    let long = u16_at(head, 50) == Some(1);
    let count = face.number_of_glyphs();

    // The missing glyph is always there.
    let mut kept: BTreeSet<u16> = BTreeSet::new();
    let mut todo: Vec<u16> = ids.iter().copied().chain([0]).collect();
    while let Some(id) = todo.pop() {
        if id < count && kept.insert(id) {
            todo.extend(components(outline(glyf, loca, long, id)));
        }
    }
    let glyphs = kept.last().map_or(1, |last| last + 1);

    let mut outlines = Vec::new();
    let mut places = Vec::with_capacity((usize::from(glyphs) + 1) * 4);
    for id in 0..glyphs {
        places.extend_from_slice(&(outlines.len() as u32).to_be_bytes());
        if kept.contains(&id) {
            outlines.extend_from_slice(outline(glyf, loca, long, id));
            while outlines.len() % 4 != 0 {
                outlines.push(0);
            }
        }
    }
    places.extend_from_slice(&(outlines.len() as u32).to_be_bytes());

    let mut head = head.to_vec();
    if head.len() >= 54 {
        // Its sum is written last; places are four bytes each.
        head[8..12].fill(0);
        head[50..52].copy_from_slice(&1u16.to_be_bytes());
    }
    let mut maxp = maxp.to_vec();
    if maxp.len() >= 6 {
        maxp[4..6].copy_from_slice(&glyphs.to_be_bytes());
    }
    // The widths: a full entry for the first glyphs, half a one after.
    let full_before = u16_at(hhea, 34).unwrap_or(0);
    let full = full_before.min(glyphs);
    let mut hhea = hhea.to_vec();
    if hhea.len() >= 36 {
        hhea[34..36].copy_from_slice(&full.to_be_bytes());
    }
    let mut widths = hmtx.get(..usize::from(full) * 4).unwrap_or(hmtx).to_vec();
    let halves = usize::from(glyphs - full) * 2;
    let from = usize::from(full_before) * 4;
    widths.extend_from_slice(hmtx.get(from..from + halves).unwrap_or(&[]));
    // Whatever the file lacked, the table is as long as it says.
    widths.resize(usize::from(full) * 4 + halves, 0);

    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"glyf", outlines),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", widths),
        (*b"loca", places),
        (*b"maxp", maxp),
    ];
    // What the outlines' own instructions use.
    for name in [b"cvt ", b"fpgm", b"prep"] {
        let data = table(face, name);
        if !data.is_empty() {
            tables.push((*name, data.to_vec()));
        }
    }
    tables.sort_by_key(|(name, _)| *name);
    font_file(tables)
}

fn sum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// A font file of `tables`, which are in the order of their names.
fn font_file(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let count = tables.len() as u16;
    // The largest power of two no more than the count, as the file
    // says it three ways.
    let power = 15u16.saturating_sub(count.max(1).leading_zeros() as u16);
    let range = (1u16 << power) * 16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.extend_from_slice(&range.to_be_bytes());
    out.extend_from_slice(&power.to_be_bytes());
    out.extend_from_slice(&(count * 16 - range).to_be_bytes());
    let mut place = 12 + tables.len() * 16;
    let mut head_at = None;
    for (name, data) in &tables {
        if name == b"head" {
            head_at = Some(place);
        }
        out.extend_from_slice(name);
        out.extend_from_slice(&sum(data).to_be_bytes());
        out.extend_from_slice(&(place as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        place += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    // What makes the sum of the whole file the number it is to be.
    let whole = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    if let Some(at) = head_at
        && let Some(bytes) = out.get_mut(at + 8..at + 12)
    {
        bytes.copy_from_slice(&whole.to_be_bytes());
    }
    out
}
