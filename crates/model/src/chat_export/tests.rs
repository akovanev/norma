use std::collections::BTreeSet;

use super::{fonts::Slot, layout::document, *};

fn turn(mine: bool, text: &str) -> Turn {
    Turn {
        mine,
        text: text.to_string(),
    }
}

/// An answer with every kind of block in it, and letters of two, three
/// and four bytes.
const ANSWER: &str = "## Sådan virker det\n\nÆndringer gemmes af sig **selv** efter et sekund, i `saving.rs`: \
se [vejledningen](https://example.com/hjælp) og ~~gammelt~~ *nyt* — 中文, ž, 🙂.\n\n\
1. Første\n2. Anden\n   - indlejret\n   - [x] færdig\n\n> Et citat\n> på to linjer\n\n\
```rust\nfn main() {\n\tprintln!(\"Hej, verden: æøå\");\n}\n```\n\n---\n\n\
| Navn | Hvad |\n|---|---|\n| `a` | første |\n| b | anden |\n";

/// Where each object of a PDF is said to start, it does; and the
/// count of them.
fn objects(pdf: &[u8]) -> usize {
    let text = String::from_utf8_lossy(pdf);
    assert!(pdf.starts_with(b"%PDF-1."), "no header");
    assert!(text.ends_with("%%EOF\n"), "no end");
    let at = text.rfind("startxref\n").expect("startxref");
    let table: usize = text[at + 10..].lines().next().unwrap().parse().unwrap();
    assert!(
        pdf[table..].starts_with(b"xref\n"),
        "the table is elsewhere"
    );
    let table = std::str::from_utf8(&pdf[table..]).expect("the table is text");
    let mut lines = table.lines().skip(1);
    let count: usize = lines
        .next()
        .unwrap()
        .strip_prefix("0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(lines.next().unwrap(), "0000000000 65535 f ");
    for number in 1..count {
        let line = lines.next().unwrap();
        let start: usize = line[..10].parse().unwrap();
        let head = format!("{number} 0 obj\n");
        assert!(pdf[start..].starts_with(head.as_bytes()), "object {number}");
    }
    count - 1
}

fn has(pdf: &[u8], text: &str) -> bool {
    pdf.windows(text.len()).any(|part| part == text.as_bytes())
}

fn pages(pdf: &[u8]) -> usize {
    String::from_utf8_lossy(pdf).matches("/Type /Page ").count()
}

#[test]
fn markdown_has_each_turn_under_its_heading() {
    let turns = [
        turn(true, "How does saving work?"),
        turn(false, "## Saving\n\nBy **itself**."),
        turn(true, "(a picture)"),
        turn(false, "A picture."),
    ];
    assert_eq!(
        markdown("How does\nsaving work?", &turns),
        "# How does saving work?\n\n---\n\n## You\n\nHow does saving work?\n\n---\n\n## Assistant\n\n\
         ## Saving\n\nBy **itself**.\n\n---\n\n## You\n\n(a picture)\n\n---\n\n## Assistant\n\nA picture.\n"
    );
    assert_eq!(markdown("Empty", &[]), "# Empty\n");
}

#[test]
fn markdown_closes_code_an_answer_stopped_in() {
    let turns = [
        turn(false, "So:\n\n```rust\nfn main() {"),
        turn(true, "And?"),
    ];
    let text = markdown("t", &turns);
    assert!(
        text.contains("fn main() {\n```\n\n---\n\n## You\n\nAnd?\n"),
        "{text}"
    );
    // One that is closed is left as it is, whatever is in it.
    assert_eq!(open_fence("```\n~~~\n```"), None);
    assert_eq!(open_fence("````md\n```\nx\n```"), Some("````".to_string()));
    assert_eq!(open_fence("~~~\n```"), Some("~~~".to_string()));
    assert_eq!(open_fence("a `` ` `` b\n    ```"), None);
    assert_eq!(open_fence("```a`b"), None);
}

#[test]
fn a_file_is_named_after_the_conversation() {
    assert_eq!(
        file_name("How does saving work?", "md"),
        "How does saving work.md"
    );
    assert_eq!(file_name("a/b\\c: d", "pdf"), "a b c d.pdf");
    assert_eq!(file_name("  ..  ", "md"), "Conversation.md");
    assert_eq!(
        file_name("what is in main.rs, v1.2?", "pdf"),
        "what is in main rs, v1 2.pdf"
    );
    assert_eq!(file_name("", "pdf"), "Conversation.pdf");
    assert_eq!(
        file_name("Hvordan virker det på Ærø?\nvidere", "md"),
        "Hvordan virker det på Ærø videre.md"
    );
    let long = file_name(&"å".repeat(500), "md");
    assert_eq!(long.chars().count(), 63);
}

#[test]
fn a_pdf_without_fonts_is_whole() {
    let turns = [turn(true, "What is in main.rs?"), turn(false, ANSWER)];
    let pdf = document("Title (one)", &turns, &Fonts::none(), false);
    objects(&pdf);
    assert_eq!(pages(&pdf), 1);
    assert!(has(&pdf, "/BaseFont /Courier-Bold"));
    assert!(has(&pdf, "/BaseFont /Courier "));
    // "YOU" over what the user said, in the encoding of the font.
    assert!(has(&pdf, "<594F55> Tj"));
    // A link that leads somewhere, its letters as an address has them.
    assert!(has(&pdf, "/URI (https://example.com/hj%C3%A6lp"));
    // Packed, it is still whole, and smaller.
    let packed = pdf_with("Title (one)", &turns, &Fonts::none());
    objects(&packed);
    assert!(packed.len() < pdf.len());
}

#[test]
fn a_pdf_in_the_systems_fonts_has_the_letters_used() {
    let turns = [turn(true, "Hvad står der i main.rs?"), turn(false, ANSWER)];
    let fonts = Fonts::for_text("Samtale", &turns);
    if cfg!(target_os = "macos") {
        assert!(fonts.found(), "macOS has Arial");
    }
    if !fonts.found() {
        return;
    }
    let pdf = document("Samtale", &turns, &fonts, false);
    objects(&pdf);
    assert!(has(&pdf, "/Subtype /CIDFontType2"));
    assert!(has(&pdf, "/FontFile2"));
    // Which letter a glyph is: the Danish ones, and another of two
    // bytes.
    for letter in ["00E6", "00F8", "00E5", "017E"] {
        assert!(has(&pdf, &format!("> <{letter}>\n")), "{letter}");
    }
    if cfg!(target_os = "macos") {
        // From the font of many letters, read for these.
        assert!(has(&pdf, "> <4E2D>\n"));
        // Code is in a face of its own.
        assert!(has(&pdf, "+Menlo-Regular"));
    }
    // Only what is used of each font is in the file.
    assert!(pdf.len() < 600_000, "{} bytes", pdf.len());
    let packed = pdf_with("Samtale", &turns, &fonts);
    objects(&packed);
    assert!(packed.len() < 200_000, "{} bytes", packed.len());
}

#[test]
fn a_long_conversation_takes_several_pages() {
    let mut turns = Vec::new();
    for index in 0..40 {
        turns.push(turn(true, &format!("Spørgsmål {index}?")));
        turns.push(turn(false, ANSWER));
    }
    for fonts in [Fonts::none(), Fonts::system()] {
        let pdf = document("En lang samtale", &turns, &fonts, false);
        objects(&pdf);
        assert!(pages(&pdf) > 5, "{} pages", pages(&pdf));
        assert!(has(&pdf, &format!("/Count {}", pages(&pdf))));
    }
}

#[test]
fn every_start_of_a_conversation_is_written() {
    let fonts = [Fonts::none(), Fonts::for_text("", &[turn(false, ANSWER)])];
    let odd = "\u{0}\u{7}\r\n\t\u{200d}\u{feff}e\u{301}\u{10ffff}";
    let text = format!("{ANSWER}{odd}");
    for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
        let start = &text[..end];
        let turns = [turn(true, start), turn(false, start)];
        let written = markdown(start, &turns);
        assert!(written.starts_with("# "));
        for fonts in &fonts {
            let pdf = document(start, &turns, fonts, false);
            objects(&pdf);
        }
    }
}

#[test]
fn text_of_any_shape_is_laid_out() {
    let deep_list: String = (0..60)
        .map(|depth| format!("{}- x\n", "  ".repeat(depth)))
        .collect();
    let texts = [
        String::new(),
        "\n\n\n".to_string(),
        "x".repeat(20_000),
        "blåbærgrød ".repeat(5_000),
        ">".repeat(200) + " deep",
        deep_list,
        format!("|{}\n|{}\n", "a|".repeat(300), "-|".repeat(300)),
        format!("```\n{}\n", "\t".repeat(500)),
        "# ".to_string() + &"overskrift på ".repeat(400),
    ];
    for fonts in [Fonts::none(), Fonts::system()] {
        for text in &texts {
            let pdf = document(text, &[turn(true, text), turn(false, text)], &fonts, false);
            objects(&pdf);
        }
    }
}

#[test]
fn what_is_kept_of_a_font_is_still_a_font() {
    let fonts = Fonts::system();
    if !fonts.found() {
        return;
    }
    let pdf = document("t", &[turn(false, "Æble é `kød`")], &fonts, false);
    // The font's file, as it is in the PDF: not packed here.
    let mut at = 0;
    let mut seen = 0;
    while let Some(found) = pdf[at..].windows(8).position(|part| part == b"/Length1") {
        let dict = at + found;
        let stream = dict
            + pdf[dict..]
                .windows(7)
                .position(|part| part == b"stream\n")
                .unwrap()
            + 7;
        let length: usize = String::from_utf8_lossy(&pdf[dict + 9..dict + 20])
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let file = &pdf[stream..stream + length];
        let face = ttf_parser::Face::parse(file, 0).expect("a font");
        assert!(face.number_of_glyphs() > 1);
        // An outline that was kept can be read; glyph 0 always is.
        struct Count(usize);
        impl ttf_parser::OutlineBuilder for Count {
            fn move_to(&mut self, _: f32, _: f32) {
                self.0 += 1;
            }
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        let mut drawn = Count(0);
        let last = ttf_parser::GlyphId(face.number_of_glyphs() - 1);
        assert!(
            face.outline_glyph(last, &mut drawn).is_some(),
            "the last glyph kept"
        );
        assert!(drawn.0 > 0);
        // The sum of the whole file is what a font's is to be.
        let sum = file.chunks(4).fold(0u32, |sum, chunk| {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(word))
        });
        assert_eq!(sum, 0xB1B0_AFBA);
        seen += 1;
        at = stream + length;
    }
    assert!(seen >= 2, "a face for the text and one for the code");
}

#[test]
fn bold_and_italic_choose_the_face() {
    assert_eq!(Slot::Regular.with(true, true), Slot::BoldItalic);
    assert_eq!(Slot::Bold.with(false, true), Slot::BoldItalic);
    assert_eq!(Slot::Mono.with(true, true), Slot::MonoBold);
    assert_eq!(Slot::Italic.with(false, false), Slot::Italic);
    let all: BTreeSet<String> = [false, true]
        .iter()
        .flat_map(|bold| {
            [false, true].map(|italic| format!("{:?}", Slot::Regular.with(*bold, italic)))
        })
        .collect();
    assert_eq!(all.len(), 4);
}

/// `ORION_PDF_SAMPLE=<dir> cargo test -p orion-model chat_export` writes
/// a conversation there as it is exported, to be looked at: in the
/// system's fonts (`sample.pdf`), without them (`plain.pdf`), and as
/// Markdown (`sample.md`).
#[test]
fn a_sample_is_written_where_asked() {
    let Ok(folder) = std::env::var("ORION_PDF_SAMPLE") else {
        return;
    };
    let folder = std::path::Path::new(&folder);
    let mut turns = vec![
        turn(
            true,
            "Hvad står der i main.rs?\n    og hvordan\tvirker det, når linjen er meget lang og skal brydes \
             over på den næste linje på siden, fordi der ikke er plads til den?",
        ),
        turn(false, ANSWER),
    ];
    for index in 0..6 {
        turns.push(turn(
            true,
            &format!("Question {index}: how does **saving** work?"),
        ));
        turns.push(turn(false, ANSWER));
    }
    turns.push(turn(
        false,
        "# One\n## Two\n### Three\n\nA long line of code:\n\n```\nlet value = \
         some_function_with_a_long_name(argument_one, argument_two, argument_three, \
         argument_four, argument_five);\n```\n\n- [ ] todo\n- [x] done\n\n10. ten\n11. eleven\n\n\
         > quote **bold** *italic* ***both*** `code`\n>\n> second",
    ));
    let title = "En samtale om at gemme";
    std::fs::write(folder.join("sample.pdf"), pdf(title, &turns)).unwrap();
    std::fs::write(
        folder.join("plain.pdf"),
        pdf_with(title, &turns, &Fonts::none()),
    )
    .unwrap();
    std::fs::write(folder.join("sample.md"), markdown(title, &turns)).unwrap();
}
