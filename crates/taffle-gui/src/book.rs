//! The books of the queue: what each is to convert to, what it states about itself, and where it
//! is — and the words a row says about all three.

use std::path::PathBuf;
use std::time::Duration;

use taffle::duration::{clock, RATE};

use crate::{plan, worker};

/// How far the bar of a running conversion goes: not quite full, because what a conversion writes
/// is not what its inputs stated it would be — every pause it adds is audio no probe ever saw — so
/// the last hundredth is filled in by the conversion saying it is done rather than by arithmetic.
pub(crate) const NEARLY_DONE: f64 = 0.99;

/// The fraction a row shows where there is no length to count against. Negative on purpose: a
/// percent cannot be negative, so it is the one answer that cannot be mistaken for one, and the
/// row shows a stripe instead.
pub(crate) const NO_LENGTH: f64 = -1.0;

/// A book in the queue: what it will convert to, how long it says it plays, and where it is.
pub(crate) struct Book {
    /// The conversion it was captured as, with the panel it was typed in kept beside it.
    pub(crate) plan: plan::BookPlan,
    /// How long the book states it plays: the sum of what its files state, where every one of
    /// them stated one. See [`stated_length`].
    pub(crate) probed: Option<Duration>,
    /// What the book is doing, or what it came to.
    pub(crate) state: BookState,
}

impl Book {
    /// The title the book is shown under: what its plan captured it as.
    pub(crate) fn title(&self) -> &str {
        &self.plan.title
    }

    /// How many files the book is written as.
    pub(crate) fn pieces(&self) -> usize {
        self.plan.job.piece_starts.len() + 1
    }

    /// What the row says under the title: how many files the book holds, how long they state
    /// they play where they state it at all, and how many pieces it is written as where that is
    /// more than one.
    pub(crate) fn meta(&self) -> String {
        let files = self.plan.job.inputs.len();
        let held = if files == 1 {
            "1 file".to_owned()
        } else {
            format!("{files} files")
        };

        let mut said = vec![held];
        said.extend(self.probed.map(clock));
        if self.pieces() > 1 {
            said.push(format!("{} pieces", self.pieces()));
        }

        said.join(" · ")
    }

    /// What the row says the book is doing or came to, and nothing at all for one that has not
    /// run: a book that is waiting has the queue's own meta line to show.
    pub(crate) fn result(&self) -> String {
        match &self.state {
            BookState::Ready => String::new(),
            // The seconds are counted the way the command line counts them: the one being encoded
            // is not counted until it has been.
            BookState::Converting { samples_done } => {
                let played = Duration::from_secs(samples_done / u64::from(RATE));
                format!("{} encoded", clock(played))
            }
            BookState::Done { result_line, .. } => result_line.clone(),
            BookState::Failed { message } => message.clone(),
            BookState::Cancelled { removed } => {
                removed_note("the conversion was stopped", *removed, self.pieces())
            }
        }
    }

    /// What is worth saying about the book that converted — a cover that could not be written, a
    /// piece that never began — and nothing at all for a book with nothing to say, or one that
    /// never got as far as converting.
    pub(crate) fn note(&self) -> String {
        match &self.state {
            BookState::Done { note, .. } => note.clone(),
            _ => String::new(),
        }
    }

    /// How much of the book has been converted, or [`NO_LENGTH`] where there is nothing to count
    /// against.
    pub(crate) fn progress(&self) -> f64 {
        let Some(probed) = self.probed else {
            return NO_LENGTH;
        };
        let total = probed.as_secs_f64() * f64::from(RATE);
        // A file that states it plays no time at all states no length to count against either,
        // and dividing by it is no fraction.
        if total <= 0.0 {
            return NO_LENGTH;
        }
        // A book is done when the conversion says so, so the count never has to reach the total —
        // and the frames a person could sit through are far inside the integers a float holds
        // exactly anyway.
        #[allow(clippy::cast_precision_loss)]
        let done = self.state.samples_done() as f64;

        (done / total).clamp(0.0, NEARLY_DONE)
    }
}

/// Where a book is: waiting, running, or what it came to.
pub(crate) enum BookState {
    /// Queued, and nothing has been done to it.
    Ready,
    /// Converting right now.
    Converting {
        /// How much audio has gone into the file, in frames of one channel at 48 kHz.
        samples_done: u64,
    },
    /// Converted. Holds the line the command line prints for exactly this outcome.
    Done {
        /// What was written, how long it plays and how many chapters it holds.
        result_line: String,
        /// What is worth saying about a book that converted — a cover that could not be written,
        /// a piece that never began — or nothing at all. Held apart from the line above because
        /// the row shows it in amber: it is a warning about a book that converted, not part of
        /// what converting came to.
        note: String,
    },
    /// Did not convert.
    Failed {
        /// The rendered failure chain, and — where there was one — that the files it had begun
        /// are gone.
        message: String,
    },
    /// Stopped, before or during the conversion.
    Cancelled {
        /// Whether there were begun files to remove: a book the batch never started wrote
        /// nothing, and says nothing about a file.
        removed: bool,
    },
}

impl BookState {
    /// What the chrome calls this state.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Converting { .. } => "converting",
            Self::Done { .. } => "done",
            Self::Failed { .. } => "failed",
            Self::Cancelled { .. } => "cancelled",
        }
    }

    /// How much audio has gone into the file so far, and none for a book that is not running: a
    /// row only counts against a total while it is converting.
    pub(crate) fn samples_done(&self) -> u64 {
        match self {
            Self::Converting { samples_done } => *samples_done,
            _ => 0,
        }
    }
}

/// What a job that is over leaves its row in, where `planned` is how many files its book was to be
/// written as.
pub(crate) fn finished(
    result: Result<Vec<taffle::JobOutcome>, worker::BookFailure>,
    planned: usize,
) -> BookState {
    match result {
        Ok(outcomes) => BookState::Done {
            result_line: report_line(&outcomes),
            note: note(&outcomes, planned),
        },
        Err(worker::BookFailure::Failed { chain, removed }) => BookState::Failed {
            message: removed_note(&chain, removed, planned),
        },
        // Being stopped is the one failure somebody asked for, and the row says so rather than
        // rendering a chain nobody needs to read.
        Err(worker::BookFailure::Cancelled { removed }) => BookState::Cancelled { removed },
    }
}

/// What a converted book says: the line the command line prints for it, and the cover beside it
/// where one was written.
///
/// The cover is a file beside the file, so it is a line of its own the way the command line writes
/// it. A cover that could *not* be written is no part of this: it is [`note`], because it is
/// a warning about a book that converted and this is what converting came to.
fn report_line(outcomes: &[taffle::JobOutcome]) -> String {
    let lines: Vec<String> = outcomes
        .iter()
        .map(|outcome| {
            let chapters = outcome.report.chapters.len();
            let plural = if chapters == 1 { "chapter" } else { "chapters" };
            let mut lines = vec![format!(
                "wrote {} ({}, {chapters} {plural})",
                outcome.taf_path.display(),
                clock(outcome.report.duration),
            )];

            if let Some(cover) = &outcome.cover_path {
                lines.push(format!("wrote {}", cover.display()));
            }

            lines.join("\n")
        })
        .collect();

    lines.join("\n")
}

/// What is worth saying about a book that converted — a cover that could not be written, a piece
/// that never began — and nothing at all where there is nothing to say.
///
/// Kept apart from [`report_line`] so that the row can show it in the amber a warning is shown in:
/// the book converted, and what a row says about a conversion that went through is green. A cover
/// is a file beside the book and never the book itself, so a cover nothing could be made of is a
/// note and never a failure. `planned` is how many files the book was to be written as.
fn note(outcomes: &[taffle::JobOutcome], planned: usize) -> String {
    let mut lines: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| outcome.cover_error.as_ref())
        .map(|why| format!("no cover was written: {why}"))
        .collect();
    // A cut is made where its chapter begins, and a chapter with no audio left begins nowhere.
    lines.extend(taffle::fewer_pieces(outcomes.len(), planned));

    lines.join("\n")
}

/// `reason`, and — where `removed` says there was a file to take away — that it is gone: the batch
/// removes the file a conversion had only half written, so a row that had one says nothing was
/// left behind.
///
/// A conversion that gave up before writing anything says only why. The note is about a file, and
/// a row claiming one was removed where none was ever written states something that did not happen.
/// A book written as more than one of `pieces` says the files, since any of them may have been.
fn removed_note(reason: &str, removed: bool, pieces: usize) -> String {
    match (removed, pieces > 1) {
        (false, _) => reason.to_owned(),
        (true, false) => format!("{reason}; the unfinished file was removed"),
        (true, true) => format!("{reason}; the files it had written were removed"),
    }
}

/// The made-up book the smoke drill queues under `stem`: one input named after it, an output
/// beside it, and a length it states.
///
/// Built rather than captured: `plan::capture` answers with a `Result`, and a drill that could
/// quietly decline to run would leave the self-test passing while proving nothing. Neither of the
/// two paths is ever opened.
pub(crate) fn drill_book(stem: &str) -> Book {
    /// How long a drill book states it plays. A book that states none shows a stripe instead of a
    /// percent, and a bar counting a real fraction is the one worth drawing.
    const STATED: Duration = Duration::from_secs(60);

    let panel = plan::Panel {
        files: vec![drill_path(stem, "m4b")],
        ..plan::Panel::default()
    };

    Book {
        plan: plan::BookPlan {
            // A captured book takes its title from its first input, so a hand-built one says the
            // same.
            title: stem.to_owned(),
            job: taffle::ConvertJob {
                inputs: panel.files.clone(),
                output: Some(drill_path(stem, "taf")),
                options: taffle::Conversion::default(),
                write_cover: panel.extract_cover,
                piece_starts: Vec::new(),
            },
            panel,
            pieces: None,
        },
        probed: Some(STATED),
        state: BookState::Ready,
    }
}

/// What a drill file named `stem` would be called, if anything ever wrote one: a name under the
/// temp directory, so that a path which did escape the drill could not land in anybody's work.
pub(crate) fn drill_path(stem: &str, extension: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{stem}.{extension}"))
}

/// What each of `files` states about itself, index-aligned with them.
///
/// Every way a file can state nothing — one that cannot be read, a container this build does not
/// know, one that states no length — is the same answer to a row and to a plan of pieces: nothing
/// to count against. So none of them is told apart here.
pub(crate) fn probed(files: &[PathBuf]) -> Vec<Option<taffle::Layout>> {
    files
        .iter()
        .map(|path| taffle::probe_layout(path).ok())
        .collect()
}

/// How long a book states it plays: the sum of what its files state, and nothing at all where any
/// one of them states none.
///
/// A sum that is missing a file is not the length of the book, and a row showing it would state a
/// length that is wrong — with a percent counted against it that is wrong by the same amount.
pub(crate) fn stated_length(layouts: &[Option<taffle::Layout>]) -> Option<Duration> {
    let rate = u64::from(RATE);
    let frames = layouts
        .iter()
        .map(|layout| layout.as_ref().map(|layout| layout.frames))
        .sum::<Option<u64>>()?;
    let nanos = u32::try_from((frames % rate) * 1_000_000_000 / rate).unwrap_or(0);

    Some(Duration::new(frames / rate, nanos))
}

/// What a refused set of conversions reads as beside a queue of titles: what the check said,
/// behind the name of the book it is about.
///
/// A collision names a path and a person is looking at names, so the title of the book that writes
/// that path goes in front of it. Every plan resolves its own output where it is captured, so the
/// book is found by the path it states rather than by deriving one here.
pub(crate) fn collision_refusal(
    plans: &[&plan::BookPlan],
    error: &taffle::CollisionError,
) -> String {
    let written = match error {
        taffle::CollisionError::OutputIsInput { output }
        | taffle::CollisionError::DuplicateOutput { output } => Some(output),
        // The check may come to refuse something that names no file; it still reads as what it is.
        _ => None,
    };
    let culprit = written.and_then(|output| {
        plans
            .iter()
            .find(|plan| plan.job.output.as_deref() == Some(output.as_path()))
    });

    match culprit {
        Some(plan) => format!("{}: {error}", plan.title),
        None => error.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::path::PathBuf;
    use std::time::Duration;

    use super::{collision_refusal, stated_length, Book, BookState};
    use crate::plan::{capture, Panel};

    /// A queued book of `files`, stating the length `probed` says it plays.
    pub(crate) fn book(files: &[&str], probed: Option<Duration>) -> Book {
        let panel = Panel {
            files: files.iter().map(PathBuf::from).collect(),
            ..Panel::default()
        };
        Book {
            plan: capture(&panel, &[]).expect("a plan"),
            probed,
            state: BookState::Ready,
        }
    }

    /// A queued book of one file, cut where `piece_starts` says.
    pub(crate) fn cut_book(piece_starts: &[usize]) -> Book {
        let mut book = book(&["a.m4b"], Some(Duration::from_secs(600)));
        book.plan.job.piece_starts = piece_starts.to_vec();

        book
    }

    #[test]
    fn the_bar_counts_the_audio_that_is_in_against_the_length_the_files_state() {
        let mut converting = book(&["a.mp3"], Some(Duration::from_secs(100)));
        converting.state = BookState::Converting {
            samples_done: 50 * 48_000,
        };
        assert!((converting.progress() - 0.5).abs() < f64::EPSILON);

        // A conversion writes more audio than its inputs stated wherever it adds a pause, and a
        // book is not converted until it says so — so the bar stops short of full.
        converting.state = BookState::Converting {
            samples_done: 200 * 48_000,
        };
        assert!((converting.progress() - 0.99).abs() < f64::EPSILON);

        // Every way a probe can come to nothing is one answer here: no length to count against,
        // which a row shows as a stripe rather than a percent.
        assert!(book(&["a.mp3"], None).progress() < 0.0);
        assert!(book(&["a.mp3"], Some(Duration::ZERO)).progress() < 0.0);
    }

    #[test]
    fn a_converting_row_says_how_much_audio_is_in() {
        let mut converting = book(&["a.mp3"], None);
        converting.state = BookState::Converting {
            samples_done: 96_500,
        };
        // The seconds are counted the way the command line counts them: the one being encoded is
        // not counted until it has been.
        assert_eq!(converting.result(), "0:02 encoded");
    }

    #[test]
    fn a_row_says_how_many_files_it_holds_and_how_long_they_play() {
        assert_eq!(
            book(&["a.mp3"], Some(Duration::from_secs(3852))).meta(),
            "1 file · 1:04:12"
        );
        // A book nothing could be read off states no length, and says the files alone.
        assert_eq!(book(&["a.mp3", "b.mp3"], None).meta(), "2 files");
    }

    #[test]
    fn a_row_says_how_many_pieces_its_book_is_written_as() {
        assert_eq!(cut_book(&[]).meta(), "1 file · 10:00");
        assert_eq!(cut_book(&[3, 7]).meta(), "1 file · 10:00 · 3 pieces");
    }

    #[test]
    fn a_book_states_a_length_only_where_every_one_of_its_files_states_a_layout() {
        let stating = |seconds: u64| {
            Some(taffle::Layout {
                frames: seconds * 48_000,
                marks: Vec::new(),
            })
        };

        assert_eq!(
            stated_length(&[stating(60), stating(30)]),
            Some(Duration::from_secs(90))
        );
        assert_eq!(stated_length(&[stating(60), None]), None);
        assert_eq!(
            stated_length(&[Some(taffle::Layout {
                frames: 72_000,
                marks: Vec::new()
            })]),
            Some(Duration::from_millis(1_500))
        );
    }

    #[test]
    fn a_refused_set_of_conversions_names_the_book_it_is_about() {
        let over_itself = Panel {
            files: vec![PathBuf::from("a/01.mp3")],
            output_text: "a/01.mp3".to_owned(),
            ..Panel::default()
        };
        let plan = capture(&over_itself, &[]).expect("a plan");
        let error =
            taffle::refuse_collisions(std::slice::from_ref(&plan.job)).expect_err("a collision");

        assert_eq!(
            collision_refusal(&[&plan], &error),
            "01: the output a/01.mp3 is one of the inputs: converting it would write over the audio being read"
        );
    }
}
