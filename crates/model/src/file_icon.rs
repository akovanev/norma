//! Which icon stands beside a name in the tree: what kind of file it is,
//! told from its name alone. Nothing is read from disk.

/// A kind of file that has an icon of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileIcon {
    /// A folder; whether it is drawn open or closed is for whoever draws it.
    Folder,
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Html,
    Css,
    Markdown,
    Go,
    CSharp,
    /// Settings of some tool: TOML, YAML, INI, XML, `.env`, a Makefile.
    Config,
    Shell,
    Image,
    /// What git reads: `.gitignore` and the like.
    Git,
    /// What a package manager wrote down: `Cargo.lock` and the like.
    Lock,
    /// Plain text.
    Text,
    /// Anything else.
    File,
}

impl FileIcon {
    /// Every kind, for whoever must have something for each.
    pub const ALL: [FileIcon; 18] = [
        Self::Folder,
        Self::Rust,
        Self::Python,
        Self::JavaScript,
        Self::TypeScript,
        Self::Json,
        Self::Html,
        Self::Css,
        Self::Markdown,
        Self::Go,
        Self::CSharp,
        Self::Config,
        Self::Shell,
        Self::Image,
        Self::Git,
        Self::Lock,
        Self::Text,
        Self::File,
    ];

    /// The icon of the file or folder called `name`. Capitals don't
    /// matter, and nothing is allocated.
    pub fn of(name: &str, is_dir: bool) -> Self {
        if is_dir {
            return Self::Folder;
        }
        // A whole name says more than its ending: `package-lock.json` is
        // a lock file before it is JSON.
        if let Some(icon) = find(NAMES, name) {
            return icon;
        }
        if starts_with_ignore_case(name, ".env.") {
            return Self::Config;
        }
        match name.rsplit_once('.') {
            // A name that only starts with a dot has no ending.
            Some((stem, extension)) if !stem.is_empty() => {
                find(EXTENSIONS, extension).unwrap_or(Self::File)
            }
            _ => Self::File,
        }
    }
}

fn find(table: &[(&str, FileIcon)], key: &str) -> Option<FileIcon> {
    table
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(key))
        .map(|(_, icon)| *icon)
}

fn starts_with_ignore_case(name: &str, prefix: &str) -> bool {
    name.len() >= prefix.len()
        && name.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Whole names that are known.
const NAMES: &[(&str, FileIcon)] = &[
    (".gitignore", FileIcon::Git),
    (".gitattributes", FileIcon::Git),
    (".gitmodules", FileIcon::Git),
    (".gitkeep", FileIcon::Git),
    (".gitconfig", FileIcon::Git),
    (".mailmap", FileIcon::Git),
    ("package-lock.json", FileIcon::Lock),
    ("pnpm-lock.yaml", FileIcon::Lock),
    ("go.sum", FileIcon::Lock),
    ("go.mod", FileIcon::Config),
    ("go.work", FileIcon::Config),
    (".env", FileIcon::Config),
    (".editorconfig", FileIcon::Config),
    (".npmrc", FileIcon::Config),
    ("Makefile", FileIcon::Config),
    ("Dockerfile", FileIcon::Config),
    (".bashrc", FileIcon::Shell),
    (".bash_profile", FileIcon::Shell),
    (".zshrc", FileIcon::Shell),
    (".zprofile", FileIcon::Shell),
    (".profile", FileIcon::Shell),
    ("LICENSE", FileIcon::Text),
    ("README", FileIcon::Text),
    ("CHANGELOG", FileIcon::Text),
];

/// What comes after the last dot of a name.
const EXTENSIONS: &[(&str, FileIcon)] = &[
    ("rs", FileIcon::Rust),
    ("py", FileIcon::Python),
    ("pyi", FileIcon::Python),
    ("pyw", FileIcon::Python),
    ("js", FileIcon::JavaScript),
    ("mjs", FileIcon::JavaScript),
    ("cjs", FileIcon::JavaScript),
    ("jsx", FileIcon::JavaScript),
    ("ts", FileIcon::TypeScript),
    ("mts", FileIcon::TypeScript),
    ("cts", FileIcon::TypeScript),
    ("tsx", FileIcon::TypeScript),
    ("json", FileIcon::Json),
    ("jsonc", FileIcon::Json),
    ("json5", FileIcon::Json),
    ("orion-workspace", FileIcon::Json),
    ("html", FileIcon::Html),
    ("htm", FileIcon::Html),
    ("xhtml", FileIcon::Html),
    ("css", FileIcon::Css),
    ("scss", FileIcon::Css),
    ("sass", FileIcon::Css),
    ("less", FileIcon::Css),
    ("md", FileIcon::Markdown),
    ("markdown", FileIcon::Markdown),
    ("mdx", FileIcon::Markdown),
    ("go", FileIcon::Go),
    ("cs", FileIcon::CSharp),
    ("csx", FileIcon::CSharp),
    ("toml", FileIcon::Config),
    ("yaml", FileIcon::Config),
    ("yml", FileIcon::Config),
    ("ini", FileIcon::Config),
    ("cfg", FileIcon::Config),
    ("conf", FileIcon::Config),
    ("config", FileIcon::Config),
    ("properties", FileIcon::Config),
    ("xml", FileIcon::Config),
    ("env", FileIcon::Config),
    ("csproj", FileIcon::Config),
    ("sln", FileIcon::Config),
    ("sh", FileIcon::Shell),
    ("bash", FileIcon::Shell),
    ("zsh", FileIcon::Shell),
    ("fish", FileIcon::Shell),
    ("ps1", FileIcon::Shell),
    ("bat", FileIcon::Shell),
    ("cmd", FileIcon::Shell),
    ("png", FileIcon::Image),
    ("jpg", FileIcon::Image),
    ("jpeg", FileIcon::Image),
    ("gif", FileIcon::Image),
    ("bmp", FileIcon::Image),
    ("webp", FileIcon::Image),
    ("avif", FileIcon::Image),
    ("tif", FileIcon::Image),
    ("tiff", FileIcon::Image),
    ("ico", FileIcon::Image),
    ("icns", FileIcon::Image),
    ("svg", FileIcon::Image),
    ("lock", FileIcon::Lock),
    ("txt", FileIcon::Text),
    ("text", FileIcon::Text),
    ("log", FileIcon::Text),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(name: &str) -> FileIcon {
        FileIcon::of(name, false)
    }

    #[test]
    fn goes_by_what_follows_the_last_dot() {
        assert_eq!(icon("main.rs"), FileIcon::Rust);
        assert_eq!(icon("app.py"), FileIcon::Python);
        assert_eq!(icon("app.js"), FileIcon::JavaScript);
        assert_eq!(icon("shapes.ts"), FileIcon::TypeScript);
        assert_eq!(icon("view.tsx"), FileIcon::TypeScript);
        assert_eq!(icon("package.json"), FileIcon::Json);
        assert_eq!(icon("index.html"), FileIcon::Html);
        assert_eq!(icon("site.css"), FileIcon::Css);
        assert_eq!(icon("README.md"), FileIcon::Markdown);
        assert_eq!(icon("tabs.go"), FileIcon::Go);
        assert_eq!(icon("Shapes.cs"), FileIcon::CSharp);
        assert_eq!(icon("Cargo.toml"), FileIcon::Config);
        assert_eq!(icon("ci.yml"), FileIcon::Config);
        assert_eq!(icon("build.sh"), FileIcon::Shell);
        assert_eq!(icon("logo.png"), FileIcon::Image);
        assert_eq!(icon("notes.txt"), FileIcon::Text);
        // Only the last ending counts.
        assert_eq!(icon("archive.tar.gz"), FileIcon::File);
        assert_eq!(icon("types.d.ts"), FileIcon::TypeScript);
        assert_eq!(icon("team.orion-workspace"), FileIcon::Json);
    }

    #[test]
    fn capitals_do_not_matter() {
        assert_eq!(icon("MAIN.RS"), FileIcon::Rust);
        assert_eq!(icon("Photo.JPG"), FileIcon::Image);
        assert_eq!(icon("makefile"), FileIcon::Config);
        assert_eq!(icon(".GitIgnore"), FileIcon::Git);
    }

    #[test]
    fn a_whole_name_comes_before_its_ending() {
        assert_eq!(icon("Cargo.lock"), FileIcon::Lock);
        assert_eq!(icon("package-lock.json"), FileIcon::Lock);
        assert_eq!(icon("pnpm-lock.yaml"), FileIcon::Lock);
        assert_eq!(icon("yarn.lock"), FileIcon::Lock);
        assert_eq!(icon("go.sum"), FileIcon::Lock);
        assert_eq!(icon("go.mod"), FileIcon::Config);
        assert_eq!(icon(".gitignore"), FileIcon::Git);
        assert_eq!(icon(".gitattributes"), FileIcon::Git);
        assert_eq!(icon("Dockerfile"), FileIcon::Config);
        assert_eq!(icon("LICENSE"), FileIcon::Text);
    }

    #[test]
    fn names_with_no_ending_or_only_a_dot() {
        assert_eq!(icon("binary"), FileIcon::File);
        assert_eq!(icon(""), FileIcon::File);
        assert_eq!(icon("."), FileIcon::File);
        assert_eq!(icon("ends."), FileIcon::File);
        // `.rs` is a hidden file called "rs", not a Rust file.
        assert_eq!(icon(".rs"), FileIcon::File);
        assert_eq!(icon(".hidden"), FileIcon::File);
        assert_eq!(icon(".env"), FileIcon::Config);
        assert_eq!(icon(".env.local"), FileIcon::Config);
        assert_eq!(icon(".eslintrc.json"), FileIcon::Json);
        assert_eq!(icon(".zshrc"), FileIcon::Shell);
        // Not cut in the middle of a character.
        assert_eq!(icon("éé"), FileIcon::File);
        assert_eq!(icon("héllo.txt"), FileIcon::Text);
    }

    #[test]
    fn a_folder_is_a_folder_whatever_it_is_called() {
        assert_eq!(FileIcon::of("src", true), FileIcon::Folder);
        assert_eq!(FileIcon::of("old.rs", true), FileIcon::Folder);
        assert_eq!(FileIcon::of(".git", true), FileIcon::Folder);
    }

    #[test]
    fn all_lists_each_kind_once() {
        for (index, icon) in FileIcon::ALL.iter().enumerate() {
            assert!(!FileIcon::ALL[..index].contains(icon));
        }
    }
}
