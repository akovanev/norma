//! Mermaid diagrams, for the preview of Markdown: the text of a block of
//! code in the language `mermaid` drawn as SVG, in the colours of the dark
//! or the light theme. The `mermaid-rs-renderer` crate parses, lays out
//! and draws; nothing here touches the disk. Blocking.

use mermaid_rs_renderer::{
    RenderOptions, Theme, compute_layout, measure_svg_dimensions, parse_mermaid, render_svg,
};

/// A diagram drawn as SVG, and how big it is drawn at its own size.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub svg: String,
    pub width: f32,
    pub height: f32,
}

/// Whether a block of code in `language` is a diagram.
pub fn is_diagram(language: &str) -> bool {
    language.trim().eq_ignore_ascii_case("mermaid")
}

/// The diagram `source` drawn as SVG, or what is wrong with it.
pub fn svg(source: &str, dark: bool) -> Result<Drawn, String> {
    if source.trim().is_empty() {
        return Err("The diagram is empty.".to_string());
    }
    let mut options = RenderOptions::modern();
    if dark {
        options.theme = Theme::dark();
    }
    // Not the crate's strict reading, which refuses what Mermaid itself
    // draws (a participant of a sequence that was not declared first).
    let parsed = parse_mermaid(source).map_err(|error| {
        let error = error.to_string();
        let first = error.lines().next().unwrap_or("").trim();
        if first.is_empty() {
            "The diagram can't be read.".to_string()
        } else {
            first.to_string()
        }
    })?;
    let layout = compute_layout(&parsed.graph, &options.theme, &options.layout);
    let size = measure_svg_dimensions(&layout, &options.layout, None);
    Ok(Drawn {
        svg: render_svg(&layout, &options.theme, &options.layout),
        width: size.width,
        height: size.height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIAGRAMS: &[&str] = &[
        "flowchart TD\n    A[Start ж] --> B{Is it 😀?}\n    B -->|Yes| C[OK]\n    B -- No --> D((Stop))\n    C -.-> E[(Store)]\n    subgraph one [Один]\n      E --> F\n    end\n",
        "graph LR; A-->B; B-->C; C-->A",
        "sequenceDiagram\n    participant A as Алиса\n    A->>B: Hello 😀\n    B-->>A: Hi\n    Note over A,B: a note\n    loop Every minute\n        A->>B: ping\n    end\n",
        "classDiagram\n    class Animal {\n        +String name\n        +eat() void\n    }\n    Animal <|-- Duck\n",
        "stateDiagram-v2\n    [*] --> Still\n    Still --> Moving : go\n    Moving --> [*]\n",
        "erDiagram\n    CUSTOMER ||--o{ ORDER : places\n    ORDER ||--|{ LINE : contains\n",
        "pie title Pets\n    \"Dogs\" : 386\n    \"Cats\" : 85\n",
        "gantt\n    title A plan\n    dateFormat YYYY-MM-DD\n    section One\n    Task :a1, 2024-01-01, 30d\n",
        "%%{init: {'theme':'forest'}}%%\nflowchart LR\n  A --> B",
    ];

    /// The diagrams of the pages in `docs/`, which are read in the
    /// preview: each is drawn, with its words in it.
    /// `NORMA_DOCS_SAMPLE=<dir>` writes them there as SVG, to look at.
    #[test]
    fn the_diagrams_of_the_docs_are_drawn() {
        let page = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/model-chains.md"
        ));
        let diagrams: Vec<String> = crate::markdown::parse(page)
            .into_iter()
            .filter_map(|block| match block {
                crate::markdown::Block::Code { language, text } if is_diagram(&language) => {
                    Some(text)
                }
                _ => None,
            })
            .collect();
        assert_eq!(diagrams.len(), 3);
        // A few words of each, short enough not to be wrapped.
        let words = ["Did it answer?", "delegate: chain,", "Answered?"];
        for (at, (source, words)) in diagrams.iter().zip(words).enumerate() {
            for dark in [false, true] {
                let drawn = svg(source, dark).unwrap_or_else(|e| panic!("{source}: {e}"));
                if let Some(folder) = std::env::var_os("NORMA_DOCS_SAMPLE") {
                    let name = format!(
                        "model-chains-{at}-{}.svg",
                        if dark { "dark" } else { "light" }
                    );
                    std::fs::write(std::path::Path::new(&folder).join(name), &drawn.svg).unwrap();
                }
                assert!(drawn.width > 100. && drawn.height > 100., "{source}");
                assert!(drawn.svg.contains(words), "{words} is not in {source}");
            }
        }
    }

    #[test]
    fn diagrams_are_drawn_in_both_themes() {
        for source in DIAGRAMS {
            for dark in [false, true] {
                let svg = svg(source, dark).unwrap_or_else(|e| panic!("{source}: {e}"));
                assert!(svg.svg.contains("<svg"), "{source}");
                assert!(svg.width > 10. && svg.height > 10., "{source}");
            }
        }
        assert!(
            svg("flowchart TD\n A --> B", true).unwrap()
                != svg("flowchart TD\n A --> B", false).unwrap()
        );
    }

    #[test]
    fn what_is_not_a_diagram_is_said() {
        assert!(svg("", false).is_err());
        assert!(svg("   \n", true).is_err());
        assert!(svg("this is not mermaid at all", false).is_err());
    }

    #[test]
    fn only_mermaid_is_a_diagram() {
        assert!(is_diagram("mermaid"));
        assert!(is_diagram(" Mermaid "));
        assert!(!is_diagram("rust"));
        assert!(!is_diagram(""));
    }

    /// A diagram is drawn again at each key typed into it, and a panic
    /// ends a release build: every start of every diagram must come to an
    /// answer.
    #[test]
    fn every_start_of_a_diagram_is_read() {
        for source in DIAGRAMS {
            for (end, _) in source.char_indices().chain([(source.len(), ' ')]) {
                let _ = svg(&source[..end], true);
            }
        }
    }
}
