//! Thin GUI frontend around the `taffle` library: the Qt boot, the smoke self-test, and
//! nothing else — everything the chrome does lives behind `ui`.

mod book;
mod plan;
mod rows;
mod session;
mod ui;
mod worker;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use qtbridge::QApp;

use ui::app::App;
use ui::models::{FileList, Queue};

const HELP: &str = "\
taffle-gui (Qt frontend)

USAGE: taffle-gui [--smoke]

  --smoke   boot the whole chrome offscreen-capably and exit (self-test)
";

/// Parsed command-line arguments.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cli {
    smoke: bool,
    help: bool,
}

impl Cli {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut parsed = Self::default();
        for arg in args {
            match arg.as_str() {
                "--smoke" => parsed.smoke = true,
                "--help" | "-h" => parsed.help = true,
                other => return Err(format!("unknown argument {other} (try --help)")),
            }
        }
        Ok(parsed)
    }
}

fn main() -> ExitCode {
    let cli = match Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };
    if cli.help {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }

    // The window is handed all three objects rather than instantiating any of them, so the smoke
    // flag reaches App as a constructor argument, and App holds the very lists the window draws.
    let files = Rc::new(RefCell::new(FileList::default()));
    let queue = Rc::new(RefCell::new(Queue::default()));
    let app = Rc::new(RefCell::new(App::new(
        cli.smoke,
        files.clone(),
        queue.clone(),
    )));
    ui::embed();
    let code = QApp::new()
        .application_name("Taffle")
        .register::<App>()
        .register::<FileList>()
        .register::<Queue>()
        .set_initial_object("app", app.clone())
        .set_initial_object("files", files)
        .set_initial_object("queue", queue)
        .set_initial_property("smokeMode", &cli.smoke)
        .load_qml_from_file(ui::MAIN_QML)
        .run();
    // A root component that fails to load is reported on stderr and ends the event loop at once,
    // with the code a clean exit has: Qt Bridge offers no way to hear of the failure itself. So
    // the window says it was built, from its own completion, which a root component that failed
    // to load never reaches — and a run it never said so to has failed, whatever the code says.
    // That holds for every run: somebody who started the window and saw none come up is told so,
    // and so is whatever started it. A smoke run is held to its drill as well, which runs from the
    // same completion and puts the rows the run is there to draw behind the window; the release
    // lanes read a smoke run's exit code alone.
    let (loaded, drilled) = app
        .try_borrow()
        .map_or((false, false), |app| (app.loaded(), app.drilled()));
    if !loaded || (cli.smoke && !drilled) {
        eprintln!("error: the window never loaded");
        return ExitCode::FAILURE;
    }
    u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use super::*;

    fn args(list: &[&str]) -> Result<Cli, String> {
        Cli::parse(list.iter().map(ToString::to_string))
    }

    #[test]
    fn the_only_arguments_a_run_takes_are_smoke_and_help() {
        assert_eq!(args(&[]).unwrap(), Cli::default());
        assert!(args(&["--smoke"]).unwrap().smoke);
        assert!(args(&["--help"]).unwrap().help);
        assert!(args(&["-h"]).unwrap().help);
        assert!(args(&["--frobnicate"]).is_err(), "unknown flag");
    }

    /// Everything `dir` holds, sorted: every name in it, with how big what stands under it is and
    /// when it was last written — what a run is held to leaving unchanged.
    ///
    /// The names alone would say nothing about a file rewritten where it stands, which is how a
    /// run could damage the tree it was started in without adding anything to it.
    fn listing(dir: &std::path::Path) -> Vec<(std::ffi::OsString, u64, std::time::SystemTime)> {
        let mut held: Vec<_> = std::fs::read_dir(dir)
            .expect("listing the directory the smoke run is started in")
            .map(|entry| {
                let entry = entry.expect("an entry of it");
                let about = entry.metadata().expect("what the name stands for");
                (
                    entry.file_name(),
                    about.len(),
                    about.modified().expect("when it was last written"),
                )
            })
            .collect();
        held.sort();

        held
    }

    /// The plain `taffle-gui` binary, built by cargo into the very directory this test binary
    /// stands in.
    fn built_binary() -> std::path::PathBuf {
        // <target>/<profile>/deps/taffle_gui-<hash> → <target>/<profile>/taffle-gui
        let mut binary = std::env::current_exe().expect("test binary path");
        binary.pop();
        if binary.ends_with("deps") {
            binary.pop();
        }
        // The build below has to land in the very directory this test then launches from, so both
        // the profile and the target directory are read back off that directory rather than
        // assumed. The profile, because cargo builds its `dev` profile into `debug` and every
        // other profile into a directory of its own name. The target directory, because a run can
        // be given one that is not the default: `cargo llvm-cov` redirects the whole tree into
        // `llvm-cov-target`, and it does so with `--target-dir`, which a child cargo inherits
        // nothing of.
        let dir = binary
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .expect("the profile directory the test binary sits in");
        let profile = if dir == "debug" { "dev" } else { dir };
        let target_dir = binary
            .parent()
            .expect("the target directory the profile directory sits in");

        // `cargo test` builds this test's own harness binary, which is a separate artifact
        // from the plain bin launched below — so a green run does not by itself prove that bin
        // was rebuilt. Driving a real `cargo build` uses cargo's dependency graph instead of an
        // mtime heuristic, so an edit to the QML, this crate, or a dependency cannot leave a
        // stale binary in place and keep this test passing.
        let build = std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "-p",
                "taffle-gui",
                "--bin",
                "taffle-gui",
                "--profile",
                profile,
            ])
            .arg("--target-dir")
            .arg(target_dir)
            .output()
            .expect("running cargo build -p taffle-gui");
        assert!(
            build.status.success(),
            "build failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );

        // Windows names the artifact `taffle-gui.exe`; every other host names it `taffle-gui`.
        binary.push(format!("taffle-gui{}", std::env::consts::EXE_SUFFIX));
        assert!(
            binary.is_file(),
            "expected the taffle-gui binary at {}",
            binary.display()
        );

        binary
    }

    /// The whole budget one run of the binary gets before it is killed and reported as stuck. The
    /// boot it waits on takes 0.05 s offscreen on the machine this was written on, so the rest is
    /// headroom for a cold, loaded CI box rather than time the work needs. What the value has to
    /// clear is any honest boot; what it has to stay far below is the CI job timeout, so a run
    /// that will never finish is reported here instead of being swallowed when the job is killed.
    const DEADLINE: Duration = Duration::from_secs(30);
    /// How often a run is checked for having finished: short enough to add nothing measurable to
    /// a boot counted in tens of milliseconds, long enough to leave the CPU alone while waiting.
    const POLL: Duration = Duration::from_millis(10);

    /// The binary, set up to run the way every test here runs it: offscreen, on the software scene
    /// graph, under `style`, with Qt's messages on stderr and both streams kept for reading.
    fn headless(binary: &std::path::Path, style: &str) -> std::process::Command {
        let mut command = std::process::Command::new(binary);
        command
            // No display server needed, and a software scene graph, so the run is the same on a
            // bare CI machine as on a desktop.
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("QT_QUICK_BACKEND", "software")
            // A Qt Quick Controls style is QML in its own right, and the one a run picks up is
            // the desktop's: anything that style logs lands on the very stream the scans below
            // read, and a style the machine does not have fails the load outright. Naming the
            // style is what keeps a desktop run and a bare CI run the same run — and naming one
            // nobody has is how a test makes a window that never loads.
            .env("QT_QUICK_CONTROLS_STYLE", style)
            // Qt sends its messages to the systemd journal instead of stderr whenever it is
            // built against libsystemd and started from a journal-backed session, which would
            // leave the scans below reading an empty stream.
            .env("QT_FORCE_STDERR_LOGGING", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        command
    }

    /// Runs `command` to its end and answers how it ended and what it said on stdout and stderr,
    /// or fails the test where it has not ended by [`DEADLINE`].
    ///
    /// Waiting on a run without a deadline turns every way of not finishing — a root component
    /// that fails to load and leaves the loop running, a quit that never comes, a window that
    /// loaded in a run that was never told to leave — into a hang that reports nothing at all
    /// until CI kills the whole job.
    fn finish(command: &mut std::process::Command) -> (std::process::ExitStatus, String, String) {
        let mut run = command.spawn().expect("running taffle-gui");
        let deadline = Instant::now() + DEADLINE;
        let finished = loop {
            match run.try_wait().expect("polling the run") {
                Some(status) => break Some(status),
                None if Instant::now() >= deadline => {
                    run.kill().expect("killing a run that would not finish");
                    break None;
                }
                None => std::thread::sleep(POLL),
            }
        };
        let output = run.wait_with_output().expect("the run's output");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();

        let Some(status) = finished else {
            panic!("the run had not finished after {DEADLINE:?} and was killed:\n{stderr}");
        };

        (status, stdout, stderr)
    }

    /// End-to-end QML smoke test: boots the real binary under Qt's `offscreen` platform in
    /// `--smoke` mode, which instantiates the whole chrome and drives a fake batch through it,
    /// then exits. Any QML error (bad property, missing type, broken binding) surfaces as a
    /// diagnostic on stderr and fails the test; a run that never finishes fails it too, at the
    /// deadline.
    ///
    /// Lives in the binary's unit tests because the crate is a binary alone: there is no library
    /// target for a `tests/` integration target to link against.
    #[test]
    fn smoke_boots_the_chrome_headless() {
        let binary = built_binary();

        // Nothing of the conversion is real, so nothing of it may land on a disk: the run is held
        // to adding nothing to the directory it was started in, taking nothing out of it and
        // rewriting nothing that stands in it.
        let started_in = std::env::current_dir().expect("the directory the test runs in");
        let before = listing(&started_in);

        // The style Qt ships, which every machine with a Qt Quick Controls has.
        let (status, stdout, stderr) = finish(headless(&binary, "Basic").arg("--smoke"));

        assert!(status.success(), "smoke exited {status:?}:\n{stderr}");
        // A QML diagnostic always carries "<file>.qml:<line>" — unlike the loaded URL, Qt's own
        // logging categories, and anything console.log prints, none of which mean a failure.
        let diagnostic = stderr.lines().find(|line| line.contains(".qml:"));
        assert_eq!(
            diagnostic, None,
            "QML diagnostics in the smoke run:\n{stderr}"
        );
        // The binary writes its own refusals as "error: …" and the libraries under it write a
        // good deal of theirs the same way. Saying one is not the same as exiting on it, so the
        // exit code above does not cover this: a run that has anything to be sorry about has not
        // booted cleanly, whichever stream it said so on.
        let reported = stdout
            .lines()
            .chain(stderr.lines())
            .find(|line| line.contains("error:"));
        assert_eq!(
            reported, None,
            "the smoke run reported an error:\n{stdout}{stderr}"
        );
        assert_eq!(
            listing(&started_in),
            before,
            "the smoke run changed what stands in {}",
            started_in.display()
        );
    }

    /// A run whose window never loads fails, and says so: a Qt Quick Controls style the machine
    /// does not have fails the load outright, and Qt Bridge ends that run with the code of a clean
    /// exit. The self-test is held to it because the release lanes read its exit code alone; an
    /// ordinary run is held to it because whoever started a window that never came up is owed
    /// more than silence and a 0.
    #[test]
    fn a_run_whose_window_never_loads_fails() {
        let binary = built_binary();

        for args in [&["--smoke"][..], &[]] {
            let (status, _, stderr) = finish(headless(&binary, "TaffleNoSuchStyle").args(args));

            assert!(
                !status.success(),
                "a run with {args:?} that never loaded its window exited cleanly:\n{stderr}"
            );
            assert!(
                stderr.contains("the window never loaded"),
                "a run with {args:?} that never loaded its window did not say so:\n{stderr}"
            );
        }
    }
}
