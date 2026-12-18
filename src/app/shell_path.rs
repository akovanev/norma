//! The path programs are looked for along, as the user's own shell has it.
//!
//! An app started from Finder, the Dock or Spotlight is given only
//! `/usr/bin:/bin:/usr/sbin:/sbin`, not what the user's shell files add
//! (Homebrew, `node`, `~/.local/bin`…). Claude Code is found without it
//! (`claude::find`), but what it runs (hooks, MCP servers, Bash) and the
//! `git` hooks a commit runs inherit the path Norma has. So, started as
//! an app, Norma asks the user's shell for its path once, before anything
//! else starts, and takes it as its own.

#[cfg(target_os = "macos")]
use std::time::Duration;

/// How long the shell is given to say its path before Norma goes on with
/// the one it has.
#[cfg(target_os = "macos")]
const WAIT: Duration = Duration::from_secs(3);

/// What is written round the path, so that whatever the shell's files
/// print as it starts is told from it.
const MARK: &str = "__NORMA_PATH__";

/// Takes the path of the user's login shell when Norma was started as an
/// app (from inside a `.app` bundle), on macOS. Anywhere else, or when the
/// shell does not answer in time, the path stays as it was.
///
/// To be called first thing in `main`, while there is only one thread: it
/// sets an environment variable.
pub fn take_shell_path() {
    #[cfg(target_os = "macos")]
    {
        let in_bundle = std::env::current_exe()
            .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"));
        if !in_bundle {
            return;
        }
        if let Some(path) = ask_shell() {
            // SAFETY: called at the top of `main`, before any other thread
            // has started, so nothing reads the environment meanwhile.
            unsafe { std::env::set_var("PATH", path) };
        }
    }
}

/// The path the user's shell has once its login and interactive files
/// have run, or `None` if it can't be had within `WAIT`.
#[cfg(target_os = "macos")]
fn ask_shell() -> Option<String> {
    use std::process::{Command, Stdio};

    let shell = std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/zsh".to_string());
    let child = Command::new(shell)
        .args(["-l", "-i", "-c"])
        .arg(format!("printf '{MARK}%s{MARK}' \"$PATH\""))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let id = child.id();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(child.wait_with_output());
    });
    match receive.recv_timeout(WAIT) {
        Ok(Ok(output)) => path_in(&String::from_utf8_lossy(&output.stdout)),
        _ => {
            // SAFETY: a plain signal to the shell started above.
            unsafe { libc_kill(id as i32) };
            None
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn libc_kill(pid: i32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const SIGKILL: i32 = 9;
    unsafe { kill(pid, SIGKILL) };
}

/// The path written between the marks in what the shell printed, if it
/// is one worth taking.
fn path_in(printed: &str) -> Option<String> {
    let (_, rest) = printed.split_once(MARK)?;
    let (path, _) = rest.split_once(MARK)?;
    let path = path.trim();
    (!path.is_empty() && path.contains('/')).then(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_read_from_between_the_marks() {
        let printed = format!("Welcome!\n{MARK}/opt/homebrew/bin:/usr/bin{MARK}");
        assert_eq!(
            path_in(&printed).as_deref(),
            Some("/opt/homebrew/bin:/usr/bin")
        );
    }

    #[test]
    fn nothing_is_taken_without_both_marks_or_a_path() {
        assert_eq!(path_in("no marks here"), None);
        assert_eq!(path_in(&format!("{MARK}/usr/bin")), None);
        assert_eq!(path_in(&format!("{MARK}{MARK}")), None);
        assert_eq!(path_in(&format!("{MARK}   {MARK}")), None);
    }
}
