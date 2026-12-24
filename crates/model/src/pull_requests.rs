//! Pull requests, as a task of the tracker links to them (`issues::Link`):
//! a link pasted by hand, named from its address (`title_of`), or those
//! the GitHub CLI finds for the task's branch (`find`).
//!
//! Norma has no client of GitHub's, GitLab's or anyone's API, and calls no
//! address itself: finding is the user's own `gh` program (`gh pr list
//! --head <branch>`), run in the folder with nothing to read, given
//! [`TIME`], killed if it takes longer, as the MCP servers' programs are
//! (`agent::server_config`). What `gh` knows of the user's sign-in is its
//! own: nothing of it is read here. The program is a parameter, so a test
//! stands in for it. Only `http` and `https` addresses are links
//! (`is_link`). Knows nothing about the UI. `find` and `find_program`
//! block; the rest do not.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;

use crate::agent::server_config::{Program, run_program};

/// How long `gh` is given to list the pull requests of a branch.
pub const TIME: Duration = Duration::from_secs(20);

/// A pull request `gh` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub url: String,
    pub title: String,
    pub number: u64,
    /// `open`, `merged`, `closed` (as `gh` says it, in lower case), or
    /// empty when it said none.
    pub state: String,
}

impl Found {
    /// What a link to it is called: `PR #12 Fix save`.
    pub fn link_title(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() {
            format!("PR #{}", self.number)
        } else {
            format!("PR #{} {title}", self.number)
        }
    }
}

/// Whether `url` is a link Norma keeps and opens: an `http` or `https`
/// address with a host, and nothing in it that is blank or a control
/// character. Anything else (`file:`, `javascript:`, a path) is refused.
pub fn is_link(url: &str) -> bool {
    let url = url.trim();
    let Some(rest) = strip_scheme(url) else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Who the user is to the host, and the port, are not its name.
    let host = host.rsplit('@').next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    !name.is_empty() && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// What follows `http://` or `https://`, whatever their capitals.
fn strip_scheme(url: &str) -> Option<&str> {
    ["https://", "http://"].iter().find_map(|scheme| {
        let head = url.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &url[scheme.len()..])
    })
}

/// What a link pasted by hand is called, from its address alone: `PR #123`
/// for GitHub's `…/pull/123` and Bitbucket's `…/pull-requests/123`, `MR
/// !123` for GitLab's `…/merge_requests/123`; else its host and the last
/// piece of its path, `example.com · page` (the host alone with no path).
/// The address itself for what is not a link.
pub fn title_of(url: &str) -> String {
    let url = url.trim();
    let Some(rest) = strip_scheme(url) else {
        return url.to_string();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let pieces: Vec<&str> = parts.filter(|piece| !piece.is_empty()).collect();
    let number_after = |word: &str| {
        pieces
            .windows(2)
            .find(|pair| pair[0] == word && is_number(pair[1]))
            .map(|pair| pair[1])
    };
    if let Some(number) = number_after("pull").or_else(|| number_after("pull-requests")) {
        return format!("PR #{number}");
    }
    if let Some(number) = number_after("merge_requests") {
        return format!("MR !{number}");
    }
    match pieces.last() {
        Some(last) => format!("{host} · {last}"),
        None => host.to_string(),
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The `gh` program, where it is installed: on the path programs are
/// looked for along, or else where its installers put it (an app started
/// from the Dock is not given the path a terminal has). Never started by
/// looking. Blocking (it looks at the disk).
pub fn find_program() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["gh.exe"] } else { &["gh"] };
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let usual: Vec<PathBuf> = if cfg!(windows) {
        [
            "C:\\Program Files\\GitHub CLI",
            "C:\\Program Files (x86)\\GitHub CLI",
        ]
        .map(PathBuf::from)
        .to_vec()
    } else {
        ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
            .map(PathBuf::from)
            .to_vec()
    };
    on_path
        .into_iter()
        .chain(usual)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|program| program.is_file())
}

/// What `gh` is asked for the pull requests of `branch`, open or not.
pub fn find_args(branch: &str) -> Vec<String> {
    [
        "pr",
        "list",
        "--head",
        branch,
        "--state",
        "all",
        "--json",
        "number,title,url,state",
    ]
    .map(str::to_string)
    .to_vec()
}

/// The pull requests whose branch is `branch`, as `program` (the user's
/// `gh`, or a stand-in) lists them, run in `folder` (which tells it the
/// repository). Why not, in plain words or as the program said it.
/// Blocking, for at most about [`TIME`].
pub fn find(program: &Program, folder: &Path, branch: &str) -> Result<Vec<Found>, String> {
    find_within(program, folder, branch, TIME)
}

/// [`find`], given `time`.
fn find_within(
    program: &Program,
    folder: &Path,
    branch: &str,
    time: Duration,
) -> Result<Vec<Found>, String> {
    if branch.is_empty() || branch.starts_with('-') {
        return Err(format!("'{branch}' is not a branch name."));
    }
    let said = run_program(program, &find_args(branch), folder, &[], time)?;
    read(&said)
}

/// The pull requests in what `gh pr list --json number,title,url,state`
/// wrote: a list of objects. Read loosely: one with no address that is a
/// link is passed over, a number may be written as text, the rest may be
/// missing. Anything but a list is an error. Never a panic.
pub fn read(said: &str) -> Result<Vec<Found>, String> {
    let value: Value = serde_json::from_str(said.trim())
        .map_err(|_| "gh did not answer with a list of pull requests.".to_string())?;
    let Value::Array(items) = value else {
        return Err("gh did not answer with a list of pull requests.".to_string());
    };
    Ok(items
        .iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.trim();
            if !is_link(url) {
                return None;
            }
            let number = match item.get("number") {
                Some(Value::Number(number)) => number.as_u64().unwrap_or(0),
                Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
                _ => 0,
            };
            let text = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            Some(Found {
                url: url.to_string(),
                title: text("title"),
                number,
                state: text("state").to_lowercase(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_and_https_are_links() {
        for yes in [
            "https://github.com/a/b/pull/1",
            "http://example.com",
            "HTTPS://Example.com/x?y=1#z",
            "https://user@host:8080/path",
            " https://a.b/1 ",
        ] {
            assert!(is_link(yes), "{yes}");
        }
        for no in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com",
            "https://",
            "https:///path",
            "https://a b.com",
            "https://a.com/\u{7}",
            "example.com/pull/1",
            "/Users/me/file",
            "mailto:a@b.c",
            "https://:80/x",
            "httpsx://a.b",
        ] {
            assert!(!is_link(no), "{no}");
        }
    }

    #[test]
    fn a_pasted_link_is_named_from_its_address() {
        assert_eq!(title_of("https://github.com/o/r/pull/123"), "PR #123");
        assert_eq!(title_of("https://github.com/o/r/pull/123/files"), "PR #123");
        assert_eq!(
            title_of("https://gitlab.com/g/p/-/merge_requests/7"),
            "MR !7"
        );
        assert_eq!(
            title_of("https://bitbucket.org/w/r/pull-requests/42/overview"),
            "PR #42"
        );
        assert_eq!(
            title_of("https://example.com/docs/page?x=1#top"),
            "example.com · page"
        );
        assert_eq!(title_of("http://example.com/"), "example.com");
        assert_eq!(
            title_of("https://github.com/o/r/pull/abc"),
            "github.com · abc"
        );
        assert_eq!(title_of("not a link"), "not a link");
    }

    #[test]
    fn what_gh_says_is_read_loosely() {
        let said = r#"[
            {"number": 12, "title": " Fix save ", "url": "https://github.com/o/r/pull/12", "state": "MERGED"},
            {"number": "13", "url": "https://github.com/o/r/pull/13"},
            {"number": 14, "title": "Bad", "url": "javascript:alert(1)", "state": "OPEN"},
            {"title": "no url"},
            7
        ]"#;
        let found = read(said).unwrap();
        assert_eq!(
            found,
            [
                Found {
                    url: "https://github.com/o/r/pull/12".into(),
                    title: "Fix save".into(),
                    number: 12,
                    state: "merged".into()
                },
                Found {
                    url: "https://github.com/o/r/pull/13".into(),
                    title: String::new(),
                    number: 13,
                    state: String::new()
                },
            ]
        );
        assert_eq!(found[0].link_title(), "PR #12 Fix save");
        assert_eq!(found[1].link_title(), "PR #13");
        assert_eq!(read("[]").unwrap(), []);
        assert!(read("").is_err());
        assert!(read("{}").is_err());
        assert!(read("no pull requests match your search").is_err());
    }

    #[test]
    fn every_start_of_what_gh_says_is_read() {
        let said = r#"[{"number":1,"title":"Ünïcode 😀 title","url":"https://github.com/o/r/pull/1","state":"OPEN"},{"number":"2","url":"https://x.y/pull/2"}]"#;
        for end in (0..=said.len()).filter(|end| said.is_char_boundary(*end)) {
            let _ = read(&said[..end]);
        }
        for end in 0..=40 {
            let url: String = "https://ü.example/😀/pull/1".chars().take(end).collect();
            let _ = (is_link(&url), title_of(&url));
        }
    }

    #[test]
    fn gh_is_asked_for_every_state_of_the_branch() {
        assert_eq!(
            find_args("task-1-fix"),
            [
                "pr",
                "list",
                "--head",
                "task-1-fix",
                "--state",
                "all",
                "--json",
                "number,title,url,state"
            ]
        );
    }

    #[cfg(unix)]
    mod running {
        use std::time::Instant;

        use super::*;

        fn sh(script: &str) -> Program {
            (
                "/bin/sh".to_string(),
                vec!["-c".to_string(), script.to_string(), "stand-in".to_string()],
            )
        }

        #[test]
        fn gh_is_run_in_the_folder_with_the_branch() {
            let folder = tempfile::tempdir().unwrap();
            let log = folder.path().join("argv.txt");
            let program = sh(&format!(
                "pwd > '{0}'; for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{0}'; done; \
                 echo '[{{\"number\":5,\"title\":\"T\",\"url\":\"https://g.h/o/r/pull/5\",\"state\":\"OPEN\"}}]'",
                log.display()
            ));
            let found = find(&program, folder.path(), "task-5").unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].state, "open");
            let said = std::fs::read_to_string(&log).unwrap();
            let mut lines = said.lines();
            assert_eq!(
                std::fs::canonicalize(lines.next().unwrap()).unwrap(),
                std::fs::canonicalize(folder.path()).unwrap()
            );
            assert_eq!(
                lines.map(str::to_string).collect::<Vec<_>>(),
                find_args("task-5")
            );
        }

        #[test]
        fn what_gh_says_when_it_fails_is_the_error() {
            let folder = tempfile::tempdir().unwrap();
            let program = sh("echo 'To get started, run: gh auth login' >&2; exit 4");
            assert_eq!(
                find(&program, folder.path(), "task-1").unwrap_err(),
                "To get started, run: gh auth login"
            );
            let program = ("/no/such/gh".to_string(), vec![]);
            assert!(
                find(&program, folder.path(), "task-1")
                    .unwrap_err()
                    .contains("Could not start")
            );
            // A branch that would be taken for an option is never asked.
            let ran = folder.path().join("ran");
            let program = sh(&format!("touch '{}'", ran.display()));
            assert!(find(&program, folder.path(), "-x").is_err());
            assert!(!ran.exists());
        }

        #[test]
        fn one_that_takes_too_long_is_stopped() {
            let folder = tempfile::tempdir().unwrap();
            let started = Instant::now();
            let error = find_within(
                &sh("exec sleep 30"),
                folder.path(),
                "task-1",
                Duration::from_millis(300),
            )
            .unwrap_err();
            assert!(error.contains("took more than"), "{error}");
            assert!(started.elapsed() < Duration::from_secs(10));
        }
    }
}
