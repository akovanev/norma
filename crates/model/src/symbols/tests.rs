use super::*;

/// The lines `name` is found on for `query`, counting from 1, with `*`
/// after those that are local.
fn lines(language: Language, text: &str, name: &str, query: Query) -> Vec<String> {
    scan(language, text, name, query)
        .into_iter()
        .map(|hit| {
            assert_eq!(
                &text.split('\n').nth(hit.line).unwrap()[hit.range.clone()],
                name
            );
            format!("{}{}", hit.line + 1, if hit.local { "*" } else { "" })
        })
        .collect()
}

fn definitions(language: Language, text: &str, name: &str) -> Vec<String> {
    lines(language, text, name, Query::Definitions)
}

fn implementations(language: Language, text: &str, name: &str) -> Vec<String> {
    lines(language, text, name, Query::Implementations)
}

fn references(language: Language, text: &str, name: &str) -> Vec<String> {
    lines(language, text, name, Query::References)
}

#[test]
fn the_word_at_the_caret() {
    let line = "let wörld_2 = hello(x);";
    assert_eq!(word_at(line, 4), Some(4..12));
    assert_eq!(word_at(line, 7), Some(4..12));
    // Just after it.
    assert_eq!(word_at(line, 12), Some(4..12));
    assert_eq!(word_at(line, 13), None);
    // Inside a letter of two bytes.
    assert_eq!(word_at(line, 6), None);
    assert_eq!(word_at("x = 42", 5), None);
    assert_eq!(word_at("", 0), None);
    assert_eq!(word_at("abc", 99), Some(0..3));
}

const RUST: &str = "\
//! Shapes: a Circle.
use std::fmt;

pub trait Shape {
    fn area(&self) -> f64;
}

pub struct Circle<'a> {
    name: &'a str,
    radius: f64,
}

impl<'a> Circle<'a> {
    pub fn new(name: &'a str) -> Self {
        Circle { name, radius: 1.0 }
    }
}

impl<'a> Shape for Circle<'a> {
    fn area(&self) -> f64 {
        let radius = self.radius;
        println!(\"area of a Circle\");
        3.14 * radius * radius
    }
}

fn scaled(shape: &dyn Shape, by: f64) -> f64 {
    let mut total = shape.area();
    total *= by;
    total
}

static mut COUNT: u32 = 0;
macro_rules! circle { () => {} }
";

#[test]
fn rust() {
    let rust = Language::Rust;
    assert_eq!(definitions(rust, RUST, "Shape"), ["4"]);
    assert_eq!(definitions(rust, RUST, "Circle"), ["8"]);
    assert_eq!(definitions(rust, RUST, "area"), ["5", "20"]);
    assert_eq!(definitions(rust, RUST, "radius"), ["21*"]);
    assert_eq!(definitions(rust, RUST, "total"), ["28*"]);
    assert_eq!(definitions(rust, RUST, "shape"), ["27*"]);
    assert_eq!(definitions(rust, RUST, "COUNT"), ["33"]);
    assert_eq!(definitions(rust, RUST, "circle"), ["34"]);
    // The struct, the inherent impl and the impl of the trait; the
    // comment and the string are passed over.
    assert_eq!(references(rust, RUST, "Circle"), ["8", "13", "15", "19"]);
    assert_eq!(implementations(rust, RUST, "Shape"), ["19"]);
    assert_eq!(implementations(rust, RUST, "Circle"), ["13", "19"]);
    // The one with a body, not the trait's.
    assert_eq!(implementations(rust, RUST, "area"), ["20"]);
}

const PYTHON: &str = "\
import os

LIMIT = 3

class Base:
    pass

class Greeter(Base):
    \"\"\"Greets: Base.\"\"\"

    def greet(self, name: str, times=LIMIT):
        count = 0
        for word in name.split():
            count += 1
        return [f\"hello {name}\" for _ in range(times)]
";

#[test]
fn python() {
    let python = Language::Python;
    assert_eq!(definitions(python, PYTHON, "LIMIT"), ["3"]);
    assert_eq!(definitions(python, PYTHON, "Base"), ["5"]);
    assert_eq!(definitions(python, PYTHON, "greet"), ["11"]);
    assert_eq!(definitions(python, PYTHON, "name"), ["11*"]);
    assert_eq!(definitions(python, PYTHON, "times"), ["11*"]);
    assert_eq!(definitions(python, PYTHON, "count"), ["12*"]);
    assert_eq!(definitions(python, PYTHON, "word"), ["13*"]);
    assert_eq!(references(python, PYTHON, "Base"), ["5", "8"]);
    assert_eq!(implementations(python, PYTHON, "Base"), ["8"]);
}

const TYPESCRIPT: &str = "\
export interface Shape {
  readonly name: string;
  area(): number;
}

type Id = number | undefined;

export class Circle implements Shape {
  readonly name = \"circle\";
  constructor(private radius: number) {}
  area(): number {
    const twice = this.radius * 2;
    return Math.PI * this.radius ** 2;
  }
}

export abstract class Solid extends Circle {}

const shapes: Array<Shape> = [new Circle(1.5)];
let total = shapes.map((shape) => shape.area());
function* counter(limit: number) {}
const title = `a Circle`; // a Circle
";

#[test]
fn typescript() {
    let ts = Language::TypeScript;
    assert_eq!(definitions(ts, TYPESCRIPT, "Shape"), ["1"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "Id"), ["6"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "Circle"), ["8"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "name"), ["2", "9"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "area"), ["3", "11"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "radius"), ["10"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "twice"), ["12*"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "shapes"), ["19"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "total"), ["20"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "counter"), ["21"]);
    assert_eq!(definitions(ts, TYPESCRIPT, "limit"), ["21*"]);
    assert_eq!(references(ts, TYPESCRIPT, "Circle"), ["8", "17", "19"]);
    assert_eq!(implementations(ts, TYPESCRIPT, "Shape"), ["8"]);
    assert_eq!(implementations(ts, TYPESCRIPT, "Circle"), ["17"]);
    assert_eq!(implementations(ts, TYPESCRIPT, "area"), ["11"]);
}

const JAVASCRIPT: &str = "\
import { readFile } from 'node:fs';

export async function count(path, limit = 10) {
\tconst text = await readFile(path, \"utf8\");
\treturn text.split(/count/g).length; // count
}

count('x');
";

#[test]
fn javascript() {
    let js = Language::JavaScript;
    assert_eq!(definitions(js, JAVASCRIPT, "count"), ["3"]);
    assert_eq!(definitions(js, JAVASCRIPT, "text"), ["4*"]);
    // In the regular expression and the comment it is not a name.
    assert_eq!(references(js, JAVASCRIPT, "count"), ["3", "8"]);
}

const GO: &str = "\
package shapes

import \"fmt\"

type Shape interface {
\tArea() float64
}

type Circle struct {
\tRadius float64
}

const (
\tPi = 3.14
\tTau = 2 * Pi
)

var usage = \"Circle\"

func (c *Circle) Area() float64 {
\treturn Pi * c.Radius * c.Radius
}

func serve(w io.Writer, shapes []Shape) (n int, err error) {
\ttotal := 0
\tfor i, s := range shapes {
\t\ttotal += i
\t}
\tc := &Circle{Radius: 1.5}
\tfmt.Fprintln(w, c.Area(), s)
\treturn
}
";

#[test]
fn go() {
    let go = Language::Go;
    assert_eq!(definitions(go, GO, "Shape"), ["5"]);
    assert_eq!(definitions(go, GO, "Circle"), ["9"]);
    assert_eq!(definitions(go, GO, "Pi"), ["14"]);
    assert_eq!(definitions(go, GO, "Tau"), ["15"]);
    assert_eq!(definitions(go, GO, "usage"), ["18"]);
    assert_eq!(definitions(go, GO, "Area"), ["20"]);
    assert_eq!(definitions(go, GO, "c"), ["20*", "29*"]);
    assert_eq!(definitions(go, GO, "w"), ["24*"]);
    assert_eq!(definitions(go, GO, "shapes"), ["24*"]);
    assert_eq!(definitions(go, GO, "err"), ["24*"]);
    assert_eq!(definitions(go, GO, "total"), ["25*"]);
    assert_eq!(definitions(go, GO, "i"), ["26*"]);
    assert_eq!(definitions(go, GO, "s"), ["26*"]);
    assert_eq!(references(go, GO, "Circle"), ["9", "20", "29"]);
    // A method with a body; Go's interfaces are met without saying so.
    assert_eq!(implementations(go, GO, "Area"), ["20"]);
    assert_eq!(implementations(go, GO, "Shape"), Vec::<String>::new());
}

const CSHARP: &str = "\
using System;

namespace Shapes
{
    public interface IShape
    {
        double Area();
    }

    /* A Circle. */
    public class Circle : IShape
    {
        private readonly double _radius = 1.5;

        public Circle(double radius)
        {
            _radius = radius;
        }

        public double Area() => Math.PI * _radius * _radius;

        public override string ToString()
        {
            var text = \"a Circle\";
            double area = Area();
            return $\"{text}: {area}\";
        }
    }
}
";

#[test]
fn csharp() {
    let cs = Language::CSharp;
    assert_eq!(definitions(cs, CSHARP, "Shapes"), ["3"]);
    assert_eq!(definitions(cs, CSHARP, "IShape"), ["5"]);
    assert_eq!(definitions(cs, CSHARP, "Circle"), ["11", "15"]);
    assert_eq!(definitions(cs, CSHARP, "_radius"), ["13"]);
    assert_eq!(definitions(cs, CSHARP, "radius"), ["15*"]);
    assert_eq!(definitions(cs, CSHARP, "Area"), ["20"]);
    assert_eq!(definitions(cs, CSHARP, "ToString"), ["22"]);
    assert_eq!(definitions(cs, CSHARP, "text"), ["24*"]);
    assert_eq!(definitions(cs, CSHARP, "area"), ["25*"]);
    assert_eq!(references(cs, CSHARP, "Circle"), ["11", "15"]);
    assert_eq!(implementations(cs, CSHARP, "IShape"), ["11"]);
    assert_eq!(implementations(cs, CSHARP, "Area"), ["20"]);
}

#[test]
fn files_that_are_not_code_have_no_names() {
    assert!(!has_names(Language::Markdown));
    assert!(has_names(Language::TypeScript));
    assert!(scan(Language::Json, "{\"a\": 1}", "a", Query::References).is_empty());
}

#[test]
fn every_start_of_a_line_is_scanned_safely() {
    // Cut anywhere, in letters of several bytes too, nothing panics.
    for text in [
        RUST,
        PYTHON,
        TYPESCRIPT,
        GO,
        CSHARP,
        "fn größe(x: ü) { let ä = 1; }",
    ] {
        for language in [
            Language::Rust,
            Language::Python,
            Language::TypeScript,
            Language::Go,
            Language::CSharp,
        ] {
            for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
                for name in ["Circle", "x", "ä", "area"] {
                    for query in [
                        Query::Definitions,
                        Query::Implementations,
                        Query::References,
                    ] {
                        scan(language, &text[..end], name, query);
                    }
                }
            }
        }
    }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("norma-symbols-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn searching_goes_through_the_files_of_the_same_languages() {
    let root = temp("search");
    let main = root.join("main.rs");
    let shapes = root.join("shapes.rs");
    let script = root.join("app.ts");
    fs::write(&main, "mod shapes;\nfn main() {\n    let c = Circle::new(\"c\");\n    let x = 1;\n    let x = x + 1;\n    c.area(x);\n}\n").unwrap();
    fs::write(&shapes, RUST).unwrap();
    fs::write(&script, "class Circle {}\n").unwrap();
    let files = vec![main.clone(), shapes.clone(), script.clone()];
    let ask = |name: &str, line: usize, query: Query| Request {
        path: main.clone(),
        language: Language::Rust,
        name: name.to_string(),
        position: Position::new(line, 8),
        query,
    };
    let found = |places: Vec<Place>| -> Vec<String> {
        places
            .iter()
            .map(|place| {
                let name = place.path.file_name().unwrap().to_string_lossy();
                format!("{name}:{}", place.line + 1)
            })
            .collect()
    };

    // In another file, not the TypeScript one.
    let places = search(&ask("Circle", 2, Query::Definitions), &files, &[]);
    assert_eq!(found(places.clone()), ["shapes.rs:8"]);
    assert_eq!(places[0].text, "pub struct Circle<'a> {");
    assert_eq!(places[0].range, 11..17);
    // A local: the nearest one above the caret, and none from other files.
    assert_eq!(
        found(search(&ask("x", 5, Query::Definitions), &files, &[])),
        ["main.rs:5"]
    );
    assert_eq!(
        found(search(&ask("x", 3, Query::Definitions), &files, &[])),
        ["main.rs:4"]
    );
    assert_eq!(
        found(search(&ask("radius", 5, Query::Definitions), &files, &[])),
        Vec::<String>::new()
    );
    // The file it was asked in first.
    assert_eq!(
        found(search(&ask("Circle", 2, Query::References), &files, &[])),
        [
            "main.rs:3",
            "shapes.rs:8",
            "shapes.rs:13",
            "shapes.rs:15",
            "shapes.rs:19"
        ]
    );
    assert_eq!(
        found(search(&ask("area", 5, Query::Implementations), &files, &[])),
        ["shapes.rs:20"]
    );
    // The text of an open file instead of what is on disk.
    let open = vec![(shapes.clone(), "\n\nstruct Circle;\n".to_string())];
    assert_eq!(
        found(search(&ask("Circle", 2, Query::Definitions), &files, &open)),
        ["shapes.rs:3"]
    );
    fs::remove_dir_all(root).ok();
}
