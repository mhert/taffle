//! Everything the window decides, with no window in sight: the book being edited, the queue it
//! joins, the batch that runs it — and, for every change made to them, a report of which rows and
//! fields moved.
//!
//! The window only ever reads off a [`Session`]. What it shows of the panel and the queue is read
//! through [`Session::panel`] and [`Session::books`], what it says about them through
//! [`Session::status`], and what it has to redraw after a change is the [`Changes`] that change
//! answers with. Nothing here converts, parses or schedules anything: reading what was typed is
//! [`plan`]'s, and running a batch is [`worker`]'s — [`Session::convert`] only hands the batch
//! over.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use taffle::duration::RATE;

use crate::book::{
    collision_refusal, drill_book, drill_path, finished, probed, stated_length, Book, BookState,
};
use crate::{plan, worker};

/// What happened to the rows of one list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowChange {
    /// `count` rows came in, the first of them at `at`.
    Inserted {
        /// Where the first new row sits.
        at: usize,
        /// How many rows came in.
        count: usize,
    },
    /// The row at `at` went.
    Removed {
        /// Where the row sat.
        at: usize,
    },
    /// The row at `from` was taken out and put back in at `to`.
    Moved {
        /// Where the row sat.
        from: usize,
        /// Where it sits now.
        to: usize,
    },
    /// The row at `at` says something else now.
    Updated {
        /// Where the row sits.
        at: usize,
    },
    /// Every row may be another one now: the list is to be read again from the start.
    Reset,
}

/// What one change made to a [`Session`] moved, in the order it moved it. Empty where nothing did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    /// The files of the book being edited.
    pub(crate) files: Vec<RowChange>,
    /// The books of the queue.
    pub(crate) queue: Vec<RowChange>,
    /// The panel's fields were replaced wholesale (queued, reopened, cleared, drill).
    pub(crate) fields: bool,
}

impl Changes {
    /// What replacing the panel wholesale moves: every field, and every file row with them.
    fn fresh_panel() -> Self {
        Self {
            files: vec![RowChange::Reset],
            queue: Vec::new(),
            fields: true,
        }
    }
}

/// What the window says about the panel, all of it computed off the session as it stands.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Status {
    /// Why what was typed is no conversion — or the refusal of the last thing tried — or nothing
    /// at all where it is one.
    pub(crate) error: String,
    /// That the chapter plan is longer than a box plays, or nothing at all. Not a refusal.
    pub(crate) chapter_warning: String,
    /// How long each piece of the book being edited is stated to play, or nothing where it is one
    /// file.
    pub(crate) pieces_preview: String,
    /// Where the TAF goes while nobody has typed an output: what the field stands empty for, and
    /// nothing at all while the book holds no file to derive a name from.
    pub(crate) derived_output: String,
}

/// A batch [`Session::convert`] started and somebody has to run: the jobs, in the order they run,
/// and the flag that stops them.
pub(crate) struct Batch {
    /// One job per book that was waiting, in queue order.
    pub(crate) jobs: Vec<taffle::ConvertJob>,
    /// Raised by [`Session::cancel`] to stop the run.
    pub(crate) cancel: Arc<AtomicBool>,
}

/// The book being edited, the queue it joins, and the batch that runs it.
#[derive(Default)]
pub(crate) struct Session {
    /// The book being edited, as it is typed.
    panel: plan::Panel,
    /// What each panel file states about itself, index-aligned. A file that states nothing is
    /// None, and the book shows no length (a stripe, not a percent) and can be cut into no pieces.
    layouts: Vec<Option<taffle::Layout>>,
    /// The queue, in the order it was added to.
    books: Vec<Book>,
    /// Which book each job of the running batch belongs to, by its place in the queue: a batch is
    /// the books that were waiting when Convert was pressed, and the rows that already ran stay
    /// where they are — so a job's number is not a row's. Only ever meaningful while `converting`,
    /// because Convert rewrites it before the batch it describes can say a word.
    batch: Vec<usize>,
    /// Raised to stop the running batch; lowered again where the next one starts.
    cancel: Arc<AtomicBool>,
    /// True from where a batch is started until it says it is done.
    converting: bool,
    /// What the last thing tried was refused with, said over what the panel says about itself. It
    /// is the answer until the session changes, and the next change recomputes what is said.
    refusal: Option<String>,
}

impl Session {
    /// The book being edited, as it is typed.
    pub(crate) fn panel(&self) -> &plan::Panel {
        &self.panel
    }

    /// The queue, in the order it was added to.
    pub(crate) fn books(&self) -> &[Book] {
        &self.books
    }

    /// Whether a batch is running: the editing side is locked and Convert is Cancel.
    pub(crate) fn converting(&self) -> bool {
        self.converting
    }

    /// What the window says about the panel as it stands.
    pub(crate) fn status(&self) -> Status {
        let mut status = match plan::capture(&self.panel, &self.layouts) {
            // A panel nobody has put a file in yet is not a mistake, it is a panel being filled
            // in — so nothing is said about it here. Having nothing to convert is the answer
            // where a book is added, and that is where it is said.
            Err(plan::CaptureError::NoFiles) => Status::default(),
            Err(error) => Status {
                error: error.to_string(),
                ..Status::default()
            },
            Ok(plan) => Status {
                // A box counts the chapters of a file, so a book cut into pieces is counted piece
                // by piece.
                chapter_warning: plan
                    .pieces
                    .as_ref()
                    .map_or_else(
                        || plan::chapter_warning(&plan.job.options.chapter_mode),
                        plan::piece_warning,
                    )
                    .unwrap_or_default(),
                pieces_preview: plan
                    .pieces
                    .as_ref()
                    .map(plan::pieces_preview)
                    .unwrap_or_default(),
                ..Status::default()
            },
        };
        status.derived_output = plan::derived_output(&self.panel)
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        // A refusal is said over what the panel says about itself, and stands until the next
        // change takes it down.
        if let Some(why) = &self.refusal {
            status.error.clone_from(why);
        }

        status
    }

    /// Adds every one of `paths` to the book being edited, in that order.
    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>) -> Changes {
        self.refusal = None;
        if paths.is_empty() {
            return Changes::default();
        }
        // Each file is asked how long it plays as it lands, so a row states the length of what is
        // about to be converted before any of it has been.
        let layouts = probed(&paths);
        let at = self.panel.files.len();
        let count = paths.len();
        self.panel.files.extend(paths);
        self.layouts.extend(layouts);

        Changes {
            files: vec![RowChange::Inserted { at, count }],
            ..Changes::default()
        }
    }

    /// Takes the file at `row` out of the book being edited.
    pub(crate) fn remove_file(&mut self, row: usize) -> Changes {
        if row >= self.panel.files.len() {
            return Changes::default();
        }
        self.refusal = None;
        self.panel.files.remove(row);
        // The lengths are index-aligned with the files, so the check above is the check for both
        // and one leaves with the other.
        self.layouts.remove(row);

        Changes {
            files: vec![RowChange::Removed { at: row }],
            ..Changes::default()
        }
    }

    /// Moves the file at `from` to `to`. The inputs play in the order they are listed and each of
    /// them begins a chapter, so this is what the order of a book is edited with.
    pub(crate) fn move_file(&mut self, from: usize, to: usize) -> Changes {
        let count = self.panel.files.len();
        if from >= count || to >= count || from == to {
            return Changes::default();
        }
        self.refusal = None;
        let moved = self.panel.files.remove(from);
        self.panel.files.insert(to, moved);
        // Both rows were in range, so taking one out leaves the other one still in range.
        let layout = self.layouts.remove(from);
        self.layouts.insert(to, layout);

        Changes {
            files: vec![RowChange::Moved { from, to }],
            ..Changes::default()
        }
    }

    /// Changes one typed field or switch of the panel, the way `edit` says.
    pub(crate) fn edit(&mut self, edit: impl FnOnce(&mut plan::Panel)) -> Changes {
        self.refusal = None;
        edit(&mut self.panel);

        // The field was changed where it is shown, so nothing has to be drawn again: what it
        // changes is said through `status`.
        Changes::default()
    }

    /// Queues the book being edited and leaves a fresh panel behind; `false` where what was typed
    /// is no conversion or would write over another book, which `status().error` then says.
    pub(crate) fn add_to_batch(&mut self) -> (Changes, bool) {
        self.refusal = None;
        let plan = match plan::capture(&self.panel, &self.layouts) {
            Ok(plan) => plan,
            Err(error) => {
                self.refuse(error.to_string());
                return (Changes::default(), false);
            }
        };

        // The book joining the queue is held against every book already in it, while there is
        // still nothing on the disk to undo.
        let refused = {
            let mut plans = self.plans(&self.waiting());
            plans.push(&plan);
            let jobs: Vec<taffle::ConvertJob> = plans.iter().map(|plan| plan.job.clone()).collect();

            taffle::refuse_collisions(&jobs)
                .err()
                .map(|error| collision_refusal(&plans, &error))
        };
        if let Some(why) = refused {
            self.refuse(why);
            return (Changes::default(), false);
        }

        let at = self.books.len();
        self.books.push(Book {
            plan,
            probed: stated_length(&self.layouts),
            state: BookState::Ready,
        });
        // What is left behind is a panel at its own defaults, the cover switch included — adding
        // a book starts the next one rather than leaving the last one's settings on.
        self.panel = plan::Panel::default();
        self.layouts.clear();

        let mut changes = Changes::fresh_panel();
        changes.queue.push(RowChange::Inserted { at, count: 1 });

        (changes, true)
    }

    /// Moves the queued book at `row` back into the editing area, exactly as it was typed.
    ///
    /// A book already being edited is queued first, the way Add would queue it; where that is
    /// refused nothing moves at all and `status().error` says why.
    pub(crate) fn reopen_row(&mut self, row: usize) -> Changes {
        // A running batch names its books by where they sit in the queue, so nothing moves in it
        // while one runs.
        if self.converting {
            return Changes::default();
        }
        // A book that has run is a result to read and not a book to edit; only one still waiting
        // comes back.
        if !matches!(
            self.books.get(row).map(|book| &book.state),
            Some(BookState::Ready)
        ) {
            return Changes::default();
        }
        self.refusal = None;

        // The book already in the editing area is not thrown away to make room for the one coming
        // back: it is queued exactly as pressing Add would queue it, which is the same capture
        // Convert makes of it. A book that cannot be queued — a typed time that is no time, an
        // output another book already writes — keeps the editing area and the panel says why,
        // because a click that silently destroyed what somebody had typed would be the one
        // mistake here with no way back. Adding puts it at the end of the queue, so the row being
        // reopened is still the row that was clicked.
        let mut changes = Changes::default();
        if !self.panel.files.is_empty() {
            let (queued, added) = self.add_to_batch();
            if !added {
                return queued;
            }
            changes = queued;
        }

        // The row leaves the queue with its panel: a book being edited again is being edited, not
        // queued twice — and a second row for it would collide with the first over the one file
        // both of them write. What comes back is what was typed, down to `12:34` rather than the
        // frames it was read as.
        let panel = self.books.remove(row).plan.panel;
        // Only the sum of the files' lengths was kept with the book, and it is the per-file
        // lengths a panel needs, so they are read off the files again.
        self.layouts = probed(&panel.files);
        self.panel = panel;

        changes.queue.push(RowChange::Removed { at: row });
        changes.files = vec![RowChange::Reset];
        changes.fields = true;

        changes
    }

    /// Takes the queued book at `row` out of the queue.
    pub(crate) fn remove_row(&mut self, row: usize) -> Changes {
        // See `reopen_row`: the queue does not move under a running batch.
        if self.converting || row >= self.books.len() {
            return Changes::default();
        }
        self.refusal = None;
        self.books.remove(row);

        Changes {
            queue: vec![RowChange::Removed { at: row }],
            ..Changes::default()
        }
    }

    /// Starts converting every book that is waiting, the one being edited included, and hands the
    /// batch over to whoever runs it; no batch where none was started.
    ///
    /// A batch that is already running is left to run and nothing is said about it — the chrome
    /// shows Cancel rather than Convert while one is on. Every other refusal is said through
    /// `status().error`: nothing waiting to be converted, a book that is no conversion, a set that
    /// would write over itself.
    pub(crate) fn convert(&mut self) -> (Changes, Option<Batch>) {
        // A second batch would take the queue over from the one already running, and the run
        // that is on is stopped rather than joined.
        if self.converting {
            return (Changes::default(), None);
        }
        self.refusal = None;
        // The book being edited converts with the rest, captured exactly as adding it would
        // capture it: the flow that converts one book never has to press Add.
        let mut changes = Changes::default();
        if !self.panel.files.is_empty() {
            let (queued, added) = self.add_to_batch();
            if !added {
                return (queued, None);
            }
            changes = queued;
        }

        let batch = self.waiting();
        if batch.is_empty() {
            // A queue whose books have all run is a window where Convert is still there to press,
            // and pressing it has to answer something: a batch of nothing started is a refusal
            // like any other, not a button that does nothing at all.
            self.refuse("there is nothing to convert: no book in the queue is waiting".to_owned());
            return (changes, None);
        }
        let (jobs, refused) = {
            let plans = self.plans(&batch);
            let jobs: Vec<taffle::ConvertJob> = plans.iter().map(|plan| plan.job.clone()).collect();
            // Every book was held against the queue as it stood when it was added; this is the
            // whole set as it will actually run, held against itself once more.
            let refused = taffle::refuse_collisions(&jobs)
                .err()
                .map(|error| collision_refusal(&plans, &error));

            (jobs, refused)
        };
        if let Some(why) = refused {
            self.refuse(why);
            return (changes, None);
        }

        self.batch = batch;
        // A run begins with the flag down, whatever the run before it left it as.
        self.cancel.store(false, Ordering::SeqCst);
        self.converting = true;

        (
            changes,
            Some(Batch {
                jobs,
                cancel: Arc::clone(&self.cancel),
            }),
        )
    }

    /// Stops the running batch: the books converting stop between chunks, and the ones waiting
    /// never start.
    pub(crate) fn cancel(&self) {
        // Nothing is said here about what the rows are doing: the batch reports every book it was
        // started with, stopped ones included, and each row hears about itself then.
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Empties the queue and the book being edited.
    pub(crate) fn clear(&mut self) -> Changes {
        // See `reopen_row`: the queue does not move under a running batch.
        if self.converting {
            return Changes::default();
        }
        self.refusal = None;
        self.books.clear();
        self.panel = plan::Panel::default();
        self.layouts.clear();

        let mut changes = Changes::fresh_panel();
        changes.queue.push(RowChange::Reset);

        changes
    }

    /// Where one word from the running batch leaves the queue.
    ///
    /// Which row a job is about is looked up rather than assumed — see [`Session::batch`] — and a
    /// job number that names no row is a batch nobody is showing any more, which is nothing to do
    /// rather than something to report.
    pub(crate) fn adopt(&mut self, event: worker::Event) -> Changes {
        self.refusal = None;
        let job = match &event {
            worker::Event::Started { index }
            | worker::Event::Progress { index, .. }
            | worker::Event::Finished { index, .. } => *index,
            // The last word of a batch is about the run rather than about a row.
            worker::Event::BatchDone => {
                self.converting = false;
                return Changes::default();
            }
        };
        // What a finished job is held against is the plan of its own book, so the row is looked
        // up before the word is read.
        let Some(&at) = self.batch.get(job) else {
            return Changes::default();
        };
        let Some(book) = self.books.get_mut(at) else {
            return Changes::default();
        };

        book.state = match event {
            worker::Event::Progress { samples_done, .. } => BookState::Converting { samples_done },
            worker::Event::Finished { result, .. } => finished(result, book.pieces()),
            _ => BookState::Converting { samples_done: 0 },
        };

        Changes {
            queue: vec![RowChange::Updated { at }],
            ..Changes::default()
        }
    }

    /// Puts a made-up batch of books through made-up conversions.
    ///
    /// The self-test boots the whole window and leaves on the first frame it draws, and an empty
    /// window draws none of what a batch draws: no row, no bar, no line saying what a book came
    /// to. So the drill queues one book for every way a batch can leave one — converted, failed,
    /// stopped — and hands a whole batch's worth of words to the very [`Self::adopt`] a running
    /// batch reports through. The state left behind is that of a batch that has just finished:
    /// three rows, each saying what became of its book, and the next book already being filled
    /// in underneath.
    ///
    /// Nothing is converted, read or written: the paths name files that are not there, and what
    /// the conversions came to is fabricated. Whether the drill may run at all is the window's to
    /// decide — it is only ever the self-test's.
    pub(crate) fn smoke_drill(&mut self) -> Changes {
        /// What the drill's books are named after: one of them per state a book that has run can
        /// be left in, each named after the state it is driven to.
        const STEM: &str = "taffle-smoke-drill";
        /// How long the fabricated conversion says it wrote: a second past the minute every drill
        /// book states it plays, which is what a conversion that adds a pause writes.
        const WRITTEN: Duration = Duration::from_secs(61);

        self.refusal = None;
        let converted = format!("{STEM}-converted");
        let failed = format!("{STEM}-failed");
        let first = self.books.len();
        self.books.extend([
            drill_book(&converted),
            drill_book(&failed),
            drill_book(&format!("{STEM}-stopped")),
        ]);
        // The jobs of this batch are the books just queued, in the order they were queued,
        // wherever they landed.
        self.batch = (first..self.books.len()).collect();
        // A run is on from where it is started until it says it is done, so the drill's is too:
        // what turns it off again is `BatchDone` going through `adopt`, the way a real one's does.
        self.converting = true;

        let second = |seconds: u64| seconds * u64::from(RATE);
        for event in [
            worker::Event::Started { index: 0 },
            // A quarter of the book, then half of it, then three quarters: every step leaves the
            // bar somewhere a bar can be read.
            worker::Event::Progress {
                index: 0,
                samples_done: second(15),
            },
            worker::Event::Progress {
                index: 0,
                samples_done: second(30),
            },
            worker::Event::Progress {
                index: 0,
                samples_done: second(45),
            },
            worker::Event::Finished {
                index: 0,
                result: Ok(vec![taffle::JobOutcome {
                    taf_path: drill_path(&converted, "taf"),
                    cover_path: None,
                    cover_error: None,
                    report: taffle::ConversionReport {
                        chapters: vec![],
                        duration: WRITTEN,
                        cover: None,
                        audio_id: taffle::AudioId::new(1),
                    },
                }]),
            },
            worker::Event::Started { index: 1 },
            worker::Event::Finished {
                index: 1,
                // The layer a conversion gives up at and what was said under it, joined the way
                // the batch joins a chain. The input really is not there, so this is where a run
                // of this job would give up; the words under it are made up, because asking the
                // filesystem for the real ones is the reading the drill does not do. A job that
                // gives up there has not written a thing, so there is nothing removed to report.
                result: Err(worker::BookFailure::Failed {
                    chain: format!(
                        "cannot open input {}: the file is not there",
                        drill_path(&failed, "m4b").display()
                    ),
                    removed: false,
                }),
            },
            // The last book is reported without ever starting, which is what a batch somebody
            // stopped here would say about the one still waiting — and one that never started
            // wrote nothing there was to take away again.
            worker::Event::Finished {
                index: 2,
                result: Err(worker::BookFailure::Cancelled { removed: false }),
            },
            worker::Event::BatchDone,
        ] {
            self.adopt(event);
        }

        // The editing area is drawn as well, holding the book that is filled in next — which is
        // what stands in it once a batch is over. The file goes in behind `add_files`, which would
        // read a length off a file that is not there.
        self.panel
            .files
            .push(drill_path(&format!("{STEM}-next"), "m4b"));
        // The lengths are index-aligned with the files, and nothing was probed.
        self.layouts.push(None);

        let mut changes = Changes::fresh_panel();
        changes.queue.push(RowChange::Reset);

        changes
    }

    /// Says `why` about the panel, over what the panel says about itself, until the next change.
    fn refuse(&mut self, why: String) {
        self.refusal = Some(why);
    }

    /// Where the books that are still waiting sit in the queue, in the order they will run.
    fn waiting(&self) -> Vec<usize> {
        self.books
            .iter()
            .enumerate()
            .filter(|(_, book)| matches!(book.state, BookState::Ready))
            .map(|(at, _)| at)
            .collect()
    }

    /// The plans of the books at `rows`, in the order the rows are named.
    fn plans(&self, rows: &[usize]) -> Vec<&plan::BookPlan> {
        rows.iter()
            .filter_map(|at| self.books.get(*at))
            .map(|book| &book.plan)
            .collect()
    }
}

/// A session whose queue is `books`, with `batch` naming the row each job of the running batch
/// belongs to.
#[cfg(test)]
pub(crate) fn with_queue(books: Vec<Book>, batch: Vec<usize>) -> Session {
    Session {
        books,
        batch,
        ..Session::default()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::path::PathBuf;
    use std::time::Duration;

    use super::{with_queue, Changes, RowChange, Session};
    use crate::book::tests::{book, cut_book};
    use crate::book::{Book, BookState};
    use crate::worker::{BookFailure, Event};

    /// A queued book captured from the one file `path`, waiting and stating no length.
    fn ready(path: &str) -> Book {
        book(&[path], None)
    }

    /// The book at `at` in the queue.
    fn row(session: &Session, at: usize) -> &Book {
        session.books().get(at).expect("a row")
    }

    /// What a conversion came to: `chapters` marks over `duration` of audio, and no cover.
    fn outcome(chapters: usize, duration: Duration) -> taffle::JobOutcome {
        taffle::JobOutcome {
            taf_path: PathBuf::from("out/book.taf"),
            cover_path: None,
            cover_error: None,
            report: taffle::ConversionReport {
                chapters: (0..chapters)
                    .map(|at| taffle::ChapterOut {
                        page: taffle::BlockIndex::new(u32::try_from(at).expect("a block index")),
                        start: Duration::ZERO,
                        title: None,
                    })
                    .collect(),
                duration,
                cover: None,
                audio_id: taffle::AudioId::new(1),
            },
        }
    }

    #[test]
    fn what_the_batch_says_lands_on_the_row_the_job_belongs_to() {
        let mut converted = ready("a.mp3");
        converted.state = BookState::Done {
            result_line: "wrote a.taf (0:30, 1 chapter)".to_owned(),
            note: String::new(),
        };
        // A book that has already converted stays in the queue, so the one job of this batch is
        // the second row — which is the whole reason a job's index is looked up and not used.
        let mut s = with_queue(vec![converted, ready("b.mp3")], vec![1]);

        s.adopt(Event::Started { index: 0 });
        assert!(matches!(
            row(&s, 1).state,
            BookState::Converting { samples_done: 0 }
        ));
        assert_eq!(row(&s, 1).state.name(), "converting");

        s.adopt(Event::Progress {
            index: 0,
            samples_done: 96_000,
        });
        assert!(matches!(
            row(&s, 1).state,
            BookState::Converting {
                samples_done: 96_000
            }
        ));
        // The row that already converted is nobody's job, and says what it always said.
        assert_eq!(row(&s, 0).result(), "wrote a.taf (0:30, 1 chapter)");
    }

    #[test]
    fn a_book_that_converted_says_what_the_command_line_says_about_it() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![0]);
        s.adopt(Event::Finished {
            index: 0,
            result: Ok(vec![outcome(16, Duration::from_secs(3852))]),
        });
        assert_eq!(row(&s, 0).state.name(), "done");
        assert_eq!(
            row(&s, 0).result(),
            "wrote out/book.taf (1:04:12, 16 chapters)"
        );
    }

    #[test]
    fn the_cover_beside_the_book_is_a_line_of_its_own() {
        let mut written = outcome(1, Duration::from_secs(30));
        written.cover_path = Some(PathBuf::from("out/book.png"));
        let mut with_cover = with_queue(vec![ready("a.mp3")], vec![0]);
        with_cover.adopt(Event::Finished {
            index: 0,
            result: Ok(vec![written]),
        });
        assert_eq!(
            row(&with_cover, 0).result(),
            "wrote out/book.taf (0:30, 1 chapter)\nwrote out/book.png"
        );

        // A book that converted says so, and has nothing to say about a cover it wrote no note
        // about.
        assert_eq!(row(&with_cover, 0).note(), "");
    }

    #[test]
    fn a_cover_that_could_not_be_written_is_a_note_and_not_the_result() {
        let mut refused = outcome(1, Duration::from_secs(30));
        refused.cover_error = Some("the picture is a WEBP, which nothing here writes".to_owned());
        let mut without_cover = with_queue(vec![ready("a.mp3")], vec![0]);
        without_cover.adopt(Event::Finished {
            index: 0,
            result: Ok(vec![refused]),
        });
        // A cover that could not be written is a note beside a book that converted, never a
        // failure of it — so it is kept out of the result the row colours by state, which for a
        // book that converted is green.
        assert_eq!(row(&without_cover, 0).state.name(), "done");
        assert_eq!(
            row(&without_cover, 0).result(),
            "wrote out/book.taf (0:30, 1 chapter)"
        );
        assert_eq!(
            row(&without_cover, 0).note(),
            "no cover was written: the picture is a WEBP, which nothing here writes"
        );
    }

    #[test]
    fn a_book_that_failed_says_why_and_that_nothing_half_written_was_left_behind() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![0]);
        s.adopt(Event::Finished {
            index: 0,
            result: Err(BookFailure::Failed {
                chain: "the encoder gave up half way".to_owned(),
                removed: true,
            }),
        });
        assert_eq!(row(&s, 0).state.name(), "failed");
        assert_eq!(
            row(&s, 0).result(),
            "the encoder gave up half way; the unfinished file was removed"
        );
    }

    #[test]
    fn a_book_that_never_wrote_a_file_says_only_why() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![0]);
        s.adopt(Event::Finished {
            index: 0,
            result: Err(BookFailure::Failed {
                chain: "cannot open input a.mp3: no such file or directory".to_owned(),
                removed: false,
            }),
        });
        // The commonest failure of all gives up before the output exists, and a row that said the
        // unfinished file was removed would be stating something that did not happen.
        assert_eq!(
            row(&s, 0).result(),
            "cannot open input a.mp3: no such file or directory"
        );
    }

    #[test]
    fn a_book_that_was_stopped_is_cancelled_rather_than_failed() {
        let mut stopped_early = with_queue(vec![ready("a.mp3")], vec![0]);
        stopped_early.adopt(Event::Finished {
            index: 0,
            result: Err(BookFailure::Cancelled { removed: false }),
        });
        assert_eq!(row(&stopped_early, 0).state.name(), "cancelled");
        // A book the batch never started wrote nothing, and says nothing about a file.
        assert_eq!(
            row(&stopped_early, 0).result(),
            "the conversion was stopped"
        );

        let mut stopped_writing = with_queue(vec![ready("a.mp3")], vec![0]);
        stopped_writing.adopt(Event::Finished {
            index: 0,
            result: Err(BookFailure::Cancelled { removed: true }),
        });
        assert_eq!(
            row(&stopped_writing, 0).result(),
            "the conversion was stopped; the unfinished file was removed"
        );
    }

    #[test]
    fn a_word_about_a_job_this_batch_does_not_hold_changes_nothing() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![0]);
        assert_eq!(s.adopt(Event::Started { index: 7 }), Changes::default());
        // The last word of a batch is about the run and not about a row: it ends the run, and
        // leaves every row saying what it said.
        assert_eq!(s.adopt(Event::BatchDone), Changes::default());
        assert_eq!(row(&s, 0).state.name(), "ready");
        assert_eq!(row(&s, 0).result(), "");
    }

    #[test]
    fn a_book_written_as_pieces_says_every_file_it_wrote() {
        let mut s = with_queue(vec![cut_book(&[1])], vec![0]);
        let second = taffle::JobOutcome {
            taf_path: PathBuf::from("out/book-2.taf"),
            ..outcome(2, Duration::from_secs(30))
        };

        s.adopt(Event::Finished {
            index: 0,
            result: Ok(vec![outcome(1, Duration::from_secs(60)), second]),
        });

        assert_eq!(
            row(&s, 0).result(),
            "wrote out/book.taf (1:00, 1 chapter)\nwrote out/book-2.taf (0:30, 2 chapters)"
        );
        assert_eq!(row(&s, 0).note(), "");
    }

    #[test]
    fn fewer_pieces_than_planned_is_a_note_on_a_book_that_converted() {
        let mut s = with_queue(vec![cut_book(&[1, 2])], vec![0]);

        s.adopt(Event::Finished {
            index: 0,
            result: Ok(vec![
                outcome(1, Duration::from_secs(60)),
                outcome(1, Duration::from_secs(60)),
            ]),
        });

        assert_eq!(row(&s, 0).state.name(), "done");
        assert_eq!(
            row(&s, 0).note(),
            "only 2 of the 3 pieces planned were written: a chapter that was to begin one never began"
        );
    }

    #[test]
    fn a_book_of_pieces_that_failed_says_its_files_are_gone() {
        let mut s = with_queue(vec![cut_book(&[1]), cut_book(&[])], vec![0, 1]);
        let failed = |index| Event::Finished {
            index,
            result: Err(BookFailure::Failed {
                chain: "boom".to_owned(),
                removed: true,
            }),
        };

        s.adopt(failed(0));
        s.adopt(failed(1));

        assert_eq!(
            row(&s, 0).result(),
            "boom; the files it had written were removed"
        );
        assert_eq!(row(&s, 1).result(), "boom; the unfinished file was removed");
    }

    #[test]
    fn a_refusal_stands_until_the_next_change() {
        let mut s = Session::default();
        let (_, started) = s.convert();
        assert!(started.is_none());
        assert_eq!(
            s.status().error,
            "there is nothing to convert: no book in the queue is waiting"
        );
        s.edit(|panel| panel.chapters_text = "1".to_owned());
        assert_eq!(s.status().error, "");
    }

    #[test]
    fn a_progress_tick_changes_only_its_own_row() {
        let mut s = with_queue(vec![ready("a.mp3"), ready("b.mp3")], vec![1]);
        let changes = s.adopt(Event::Progress {
            index: 0,
            samples_done: 48_000,
        });
        assert_eq!(
            changes,
            Changes {
                queue: vec![RowChange::Updated { at: 1 }],
                ..Changes::default()
            }
        );
    }

    #[test]
    fn files_nothing_can_be_read_off_are_added_without_a_length() {
        let mut s = Session::default();
        let changes = s.add_files(vec![
            PathBuf::from("/nowhere/a.mp3"),
            PathBuf::from("/nowhere/b.mp3"),
        ]);
        assert_eq!(changes.files, vec![RowChange::Inserted { at: 0, count: 2 }]);
        assert_eq!(s.panel().files.len(), 2);
        let (_, queued) = s.add_to_batch();
        assert!(queued);
        assert_eq!(row(&s, 0).meta(), "2 files");
    }

    #[test]
    fn reopening_over_a_book_that_cannot_be_queued_moves_nothing() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![]);
        s.add_files(vec![PathBuf::from("b.mp3")]);
        s.edit(|panel| panel.skip_leading_text = "not a time".to_owned());
        let changes = s.reopen_row(0);
        assert_eq!(changes.queue, vec![]);
        assert!(!changes.fields);
        assert_eq!(s.books().len(), 1);
        assert_ne!(s.status().error, "");
    }

    #[test]
    fn row_operations_outside_the_list_change_nothing() {
        let mut s = Session::default();
        s.add_files(vec![PathBuf::from("a.mp3")]);
        assert_eq!(s.remove_file(5), Changes::default());
        assert_eq!(s.move_file(0, 0), Changes::default());
        assert_eq!(s.move_file(0, 9), Changes::default());
        assert_eq!(s.remove_row(0), Changes::default());
    }

    #[test]
    fn queueing_a_book_reports_the_new_row_and_a_fresh_panel() {
        let mut s = Session::default();
        s.add_files(vec![PathBuf::from("a.mp3")]);
        let (changes, queued) = s.add_to_batch();
        assert!(queued);
        assert_eq!(
            changes,
            Changes {
                files: vec![RowChange::Reset],
                queue: vec![RowChange::Inserted { at: 0, count: 1 }],
                fields: true
            }
        );
    }

    #[test]
    fn the_queue_does_not_move_under_a_running_batch() {
        let mut s = Session::default();
        s.add_files(vec![PathBuf::from("a.mp3")]);
        let (_, batch) = s.convert();
        assert!(batch.is_some() && s.converting());
        assert_eq!(s.remove_row(0), Changes::default());
        assert_eq!(s.clear(), Changes::default());
        s.adopt(Event::BatchDone);
        assert!(!s.converting());
    }

    #[test]
    fn each_row_operation_reports_the_rows_it_moved() {
        let mut s = with_queue(vec![ready("x.mp3"), ready("y.mp3")], vec![]);
        s.add_files(vec![
            PathBuf::from("a.mp3"),
            PathBuf::from("b.mp3"),
            PathBuf::from("c.mp3"),
        ]);

        assert_eq!(
            s.remove_file(1),
            Changes {
                files: vec![RowChange::Removed { at: 1 }],
                ..Changes::default()
            }
        );
        assert_eq!(
            s.move_file(0, 1),
            Changes {
                files: vec![RowChange::Moved { from: 0, to: 1 }],
                ..Changes::default()
            }
        );
        assert_eq!(
            s.panel().files,
            vec![PathBuf::from("c.mp3"), PathBuf::from("a.mp3")]
        );
        assert_eq!(
            s.remove_row(1),
            Changes {
                queue: vec![RowChange::Removed { at: 1 }],
                ..Changes::default()
            }
        );
        assert_eq!(s.books().len(), 1);
        assert_eq!(
            s.clear(),
            Changes {
                files: vec![RowChange::Reset],
                queue: vec![RowChange::Reset],
                fields: true
            }
        );
        assert!(s.books().is_empty() && s.panel().files.is_empty());
    }

    #[test]
    fn reopening_into_an_empty_panel_takes_the_row_out_and_fills_the_fields() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![]);
        assert_eq!(
            s.reopen_row(0),
            Changes {
                files: vec![RowChange::Reset],
                queue: vec![RowChange::Removed { at: 0 }],
                fields: true
            }
        );
        assert!(s.books().is_empty());
        assert_eq!(s.panel().files, vec![PathBuf::from("a.mp3")]);
    }

    #[test]
    fn reopening_over_a_filled_panel_queues_it_before_taking_the_row_out() {
        let mut s = with_queue(vec![ready("a.mp3")], vec![]);
        s.add_files(vec![PathBuf::from("b.mp3")]);
        assert_eq!(
            s.reopen_row(0),
            Changes {
                files: vec![RowChange::Reset],
                queue: vec![
                    RowChange::Inserted { at: 1, count: 1 },
                    RowChange::Removed { at: 0 }
                ],
                fields: true
            }
        );
        assert_eq!(s.books().len(), 1);
        assert_eq!(row(&s, 0).title(), "b");
        assert_eq!(s.panel().files, vec![PathBuf::from("a.mp3")]);
    }

    #[test]
    fn converting_a_filled_panel_reports_it_queued_and_a_fresh_panel() {
        let mut s = Session::default();
        s.add_files(vec![PathBuf::from("a.mp3")]);
        let (changes, batch) = s.convert();
        assert_eq!(batch.map(|batch| batch.jobs.len()), Some(1));
        assert_eq!(
            changes,
            Changes {
                files: vec![RowChange::Reset],
                queue: vec![RowChange::Inserted { at: 0, count: 1 }],
                fields: true
            }
        );
    }

    /// A session editing the one file `b.m4b`, stating what `layout` says it plays — what a probe
    /// would have read off it, put there without a file to read. The Audible skips a fresh panel
    /// starts with are cleared, so the lengths a test reads are the file's own.
    fn editing(layout: Option<taffle::Layout>) -> Session {
        let mut session = Session::default();
        session.edit(|panel| {
            panel.files = vec![PathBuf::from("b.m4b")];
            panel.skip_leading_text = String::new();
            panel.skip_trailing_text = String::new();
        });
        session.layouts = vec![layout];
        session
    }

    #[test]
    fn what_was_typed_wrong_is_what_the_panel_says() {
        let mut session = editing(None);
        session.edit(|panel| panel.pieces_text = "two".into());

        let status = session.status();

        assert!(
            status.error.contains("two"),
            "the panel should say what is wrong with what was typed: {:?}",
            status.error
        );
        // A book that is no conversion has no chapters to count and no pieces to preview.
        assert_eq!(status.chapter_warning, "");
        assert_eq!(status.pieces_preview, "");
    }

    #[test]
    fn a_chapter_plan_longer_than_a_box_plays_is_a_warning_and_not_a_refusal() {
        let mut session = editing(None);
        let marks: Vec<String> = (0..=taffle::MAX_CHAPTERS)
            .map(|at| at.to_string())
            .collect();
        session.edit(|panel| panel.chapters_text = marks.join(","));

        let status = session.status();

        assert_eq!(status.error, "");
        assert_eq!(
            status.chapter_warning,
            "100 chapters is more than the 99 a Toniebox plays"
        );
    }

    #[test]
    fn a_book_typed_into_pieces_says_how_long_each_of_them_plays() {
        // Two chapters, five seconds each.
        let mut session = editing(Some(taffle::Layout {
            frames: 480_000,
            marks: vec![0, 240_000],
        }));
        session.edit(|panel| panel.pieces_text = "2".into());

        let status = session.status();

        assert_eq!(status.error, "");
        assert_eq!(status.pieces_preview, "≈ 0:05 · 0:05");
    }

    #[test]
    fn cancelling_raises_the_flag_the_running_batch_was_handed() {
        let mut session = Session::default();
        session.add_files(vec![PathBuf::from("a.mp3")]);
        let (_, batch) = session.convert();
        let batch = batch.expect("a batch was started");
        assert!(!batch.cancel.load(std::sync::atomic::Ordering::SeqCst));

        session.cancel();

        assert!(batch.cancel.load(std::sync::atomic::Ordering::SeqCst));
    }
}
