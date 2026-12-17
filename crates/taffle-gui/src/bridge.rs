//! The one bridge between QML and Rust: every `QObject` the chrome talks to.
//!
//! The chrome is one object, and everything it decides is a [`Session`]'s: what a person is
//! typing, what they have queued, and the batch that runs it. Every invokable here hands its
//! arguments to the session and reads back what QML shows — through invokables that take a row
//! number rather than through a `QAbstractListModel`, because the queue is dozens of rows at most
//! and a bumped `revision` is what makes the delegates re-read.
//!
//! Nothing here decides, converts, parses or schedules anything: deciding is the session's,
//! reading what was typed is [`plan`]'s, and running a batch is [`worker`]'s. This file is where
//! those meet a window.

// The bridge macro generates FFI declarations the compiler calls unsafe; the exceptions are
// scoped to the bridge module and each carries its SAFETY reasoning where it stands.
#![allow(unsafe_code)]
// C++ owns every object declared below, so the macro hands each one over boxed. Clippy reads
// that as a needless box while the state behind it is still smaller than a pointerful of
// fields, and it is not ours to change. Both attributes have to be file-scoped: cxx_qt::bridge
// rejects any outer attribute on its module.
#![allow(clippy::unnecessary_box_returns)]

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::book::{Book, NO_LENGTH};
use crate::rows::{counted, moved_index, row_of};
use crate::session::{Batch, Session};
use crate::{plan, worker};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        /// From cxx-qt-lib.
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, revision)]
        #[qproperty(bool, converting)]
        #[qproperty(i32, file_count, cxx_name = "fileCount")]
        #[qproperty(i32, book_count, cxx_name = "bookCount")]
        #[qproperty(QString, panel_error, cxx_name = "panelError")]
        #[qproperty(QString, chapter_warning, cxx_name = "chapterWarning")]
        #[qproperty(QString, pieces_preview, cxx_name = "piecesPreview")]
        #[qproperty(bool, smoke_mode, cxx_name = "smokeMode")]
        /// The QML-facing application object.
        type TaffleApp = super::TaffleAppRust;

        /// Adds every file `paths` names — one filesystem path per line, which is what a file
        /// dialog's selection and a drop come to — to the book being edited, in that order.
        #[qinvokable]
        #[cxx_name = "addFiles"]
        fn add_files(self: Pin<&mut Self>, paths: &QString);

        /// Takes the file at `index` out of the book being edited.
        #[qinvokable]
        #[cxx_name = "removeFile"]
        fn remove_file(self: Pin<&mut Self>, index: i32);

        /// Moves the file at `from` to `to`. The inputs play in the order they are listed and
        /// each of them begins a chapter, so this is what the order of a book is edited with.
        ///
        /// Answers where the row at `current` sits once the move is done, which is what the list
        /// keeps its selection on: the file somebody picked is the file Remove takes out, however
        /// the list was reordered under it.
        #[qinvokable]
        #[cxx_name = "moveFile"]
        fn move_file(self: Pin<&mut Self>, from: i32, to: i32, current: i32) -> i32;

        /// The file at `index`, as it was named.
        #[qinvokable]
        #[cxx_name = "fileAt"]
        fn file_at(self: &Self, index: i32) -> QString;

        /// Where the TAF goes. Empty is the name derived from the first input.
        #[qinvokable]
        #[cxx_name = "setOutput"]
        fn set_output(self: Pin<&mut Self>, text: &QString);

        /// The chapter marks that override whatever the inputs carry, separated by commas.
        #[qinvokable]
        #[cxx_name = "setChapters"]
        fn set_chapters(self: Pin<&mut Self>, text: &QString);

        /// How much is dropped from the very start.
        #[qinvokable]
        #[cxx_name = "setSkipLeading"]
        fn set_skip_leading(self: Pin<&mut Self>, text: &QString);

        /// How much is dropped from the very end.
        #[qinvokable]
        #[cxx_name = "setSkipTrailing"]
        fn set_skip_trailing(self: Pin<&mut Self>, text: &QString);

        /// How many files the book is written as.
        #[qinvokable]
        #[cxx_name = "setPieces"]
        fn set_pieces(self: Pin<&mut Self>, text: &QString);

        /// The chapters a piece ends after, separated by commas.
        #[qinvokable]
        #[cxx_name = "setSplitAfter"]
        fn set_split_after(self: Pin<&mut Self>, text: &QString);

        /// Whether the silence the first chapter begins with is dropped.
        #[qinvokable]
        #[cxx_name = "setTrimLeading"]
        fn set_trim_leading(self: Pin<&mut Self>, on: bool);

        /// Whether the silence every chapter begins with is dropped.
        #[qinvokable]
        #[cxx_name = "setTrimEachChapter"]
        fn set_trim_each_chapter(self: Pin<&mut Self>, on: bool);

        /// How much silence goes in front of the first chapter.
        #[qinvokable]
        #[cxx_name = "setAddPauseLeading"]
        fn set_add_pause_leading(self: Pin<&mut Self>, text: &QString);

        /// How much silence goes in front of every chapter.
        #[qinvokable]
        #[cxx_name = "setAddPauseEach"]
        fn set_add_pause_each(self: Pin<&mut Self>, text: &QString);

        /// Whether the cover art an input carries is written beside the TAF.
        #[qinvokable]
        #[cxx_name = "setExtractCover"]
        fn set_extract_cover(self: Pin<&mut Self>, on: bool);

        /// What the output field holds.
        #[qinvokable]
        #[cxx_name = "outputText"]
        fn output_text(self: &Self) -> QString;

        /// Where the TAF goes while nobody has typed an output: what the field stands empty for,
        /// and nothing at all while the book holds no file to derive a name from.
        #[qinvokable]
        #[cxx_name = "derivedOutput"]
        fn derived_output(self: &Self) -> QString;

        /// What the chapter field holds.
        #[qinvokable]
        #[cxx_name = "chaptersText"]
        fn chapters_text(self: &Self) -> QString;

        /// What the skip-leading field holds.
        #[qinvokable]
        #[cxx_name = "skipLeadingText"]
        fn skip_leading_text(self: &Self) -> QString;

        /// What the skip-trailing field holds.
        #[qinvokable]
        #[cxx_name = "skipTrailingText"]
        fn skip_trailing_text(self: &Self) -> QString;

        /// What the pieces field holds.
        #[qinvokable]
        #[cxx_name = "piecesText"]
        fn pieces_text(self: &Self) -> QString;

        /// What the split-after field holds.
        #[qinvokable]
        #[cxx_name = "splitAfterText"]
        fn split_after_text(self: &Self) -> QString;

        /// Whether the leading silence is dropped.
        #[qinvokable]
        #[cxx_name = "trimLeading"]
        fn trim_leading(self: &Self) -> bool;

        /// Whether every chapter's leading silence is dropped.
        #[qinvokable]
        #[cxx_name = "trimEachChapter"]
        fn trim_each_chapter(self: &Self) -> bool;

        /// What the leading-pause field holds.
        #[qinvokable]
        #[cxx_name = "addPauseLeadingText"]
        fn add_pause_leading_text(self: &Self) -> QString;

        /// What the every-chapter-pause field holds.
        #[qinvokable]
        #[cxx_name = "addPauseEachText"]
        fn add_pause_each_text(self: &Self) -> QString;

        /// Whether the cover is written beside the TAF.
        #[qinvokable]
        #[cxx_name = "extractCover"]
        fn extract_cover(self: &Self) -> bool;

        /// Queues the book being edited and empties the panel; `false` where what was typed is
        /// no conversion or would write over another book, which `panelError` then says.
        #[qinvokable]
        #[cxx_name = "addToBatch"]
        fn add_to_batch(self: Pin<&mut Self>) -> bool;

        /// Moves the queued book at `index` back into the editing area, exactly as it was typed.
        ///
        /// A book already being edited is queued first, the way Add would queue it; where that is
        /// refused nothing moves at all and `panelError` says why.
        #[qinvokable]
        #[cxx_name = "reopenRow"]
        fn reopen_row(self: Pin<&mut Self>, index: i32);

        /// Takes the queued book at `index` out of the queue.
        #[qinvokable]
        #[cxx_name = "removeRow"]
        fn remove_row(self: Pin<&mut Self>, index: i32);

        /// What the book at `index` is called.
        #[qinvokable]
        #[cxx_name = "bookTitle"]
        fn book_title(self: &Self, index: i32) -> QString;

        /// How many files the book at `index` holds and how long they play.
        #[qinvokable]
        #[cxx_name = "bookMeta"]
        fn book_meta(self: &Self, index: i32) -> QString;

        /// What the book at `index` is doing: `ready`, `converting`, `done`, `failed` or
        /// `cancelled`.
        #[qinvokable]
        #[cxx_name = "bookStateName"]
        fn book_state_name(self: &Self, index: i32) -> QString;

        /// How much of the book at `index` has been converted, from 0 to 1 — or a negative
        /// fraction where the book states no length, which is a stripe rather than a percent.
        #[qinvokable]
        #[cxx_name = "bookProgress"]
        fn book_progress(self: &Self, index: i32) -> f64;

        /// What the book at `index` is doing or came to, in words.
        #[qinvokable]
        #[cxx_name = "bookResult"]
        fn book_result(self: &Self, index: i32) -> QString;

        /// What is worth saying about the book at `index` that converted — a cover that could not
        /// be written, a piece that never began — and nothing at all where there is nothing. A
        /// note beside a book that converted, never a failure of it — which is why the row shows
        /// it in amber, apart from what the book came to.
        #[qinvokable]
        #[cxx_name = "bookNote"]
        fn book_note(self: &Self, index: i32) -> QString;

        /// Converts every book that is waiting, the one being edited included; `false` where no
        /// batch was started.
        ///
        /// A batch that is already running is left to run and nothing is said about it — the
        /// chrome shows Cancel rather than Convert while one is on. Every other `false` is a
        /// refusal `panelError` explains: nothing waiting to be converted, a book that is no
        /// conversion, a set that would write over itself.
        #[qinvokable]
        fn convert(self: Pin<&mut Self>) -> bool;

        /// Stops the running batch: the books converting stop between chunks, and the ones
        /// waiting never start.
        #[qinvokable]
        fn cancel(self: Pin<&mut Self>);

        /// Empties the queue and the book being edited.
        #[qinvokable]
        #[cxx_name = "clearAll"]
        fn clear_all(self: Pin<&mut Self>);

        /// Puts a made-up book through a made-up conversion, so that the self-test run draws the
        /// chrome a batch draws. Nothing is converted, read or written.
        #[qinvokable]
        #[cxx_name = "smokeDrill"]
        fn smoke_drill(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for TaffleApp {}
}

impl qobject::TaffleApp {
    /// Adds every file `paths` names to the book being edited.
    pub fn add_files(mut self: Pin<&mut Self>, paths: &QString) {
        let added: Vec<PathBuf> = paths
            .to_string()
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect();
        self.as_mut().rust_mut().session.add_files(added);
        self.as_mut().refresh();
    }

    /// Takes the file at `index` out of the book being edited.
    pub fn remove_file(mut self: Pin<&mut Self>, index: i32) {
        let Some(at) = row_of(index, self.rust().session.panel().files.len()) else {
            return;
        };
        self.as_mut().rust_mut().session.remove_file(at);
        self.as_mut().refresh();
    }

    /// Moves the file at `from` to `to`, and answers where the row at `current` sits afterwards.
    pub fn move_file(mut self: Pin<&mut Self>, from: i32, to: i32, current: i32) -> i32 {
        let count = self.rust().session.panel().files.len();
        let (Some(from), Some(to)) = (row_of(from, count), row_of(to, count)) else {
            return current;
        };
        let changes = self.as_mut().rust_mut().session.move_file(from, to);
        if changes.files.is_empty() {
            return current;
        }
        self.as_mut().refresh();

        moved_index(current, from, to)
    }

    /// The file at `index`, as it was named.
    pub fn file_at(&self, index: i32) -> QString {
        let named = usize::try_from(index)
            .ok()
            .and_then(|at| self.rust().session.panel().files.get(at))
            .map(|path| path.display().to_string())
            .unwrap_or_default();

        QString::from(named.as_str())
    }

    /// Where the TAF goes.
    pub fn set_output(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.output_text = text);
    }

    /// The chapter marks that override whatever the inputs carry.
    pub fn set_chapters(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.chapters_text = text);
    }

    /// How much is dropped from the very start.
    pub fn set_skip_leading(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.skip_leading_text = text);
    }

    /// How much is dropped from the very end.
    pub fn set_skip_trailing(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.skip_trailing_text = text);
    }

    /// How many files the book is written as.
    pub fn set_pieces(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.pieces_text = text);
    }

    /// The chapters a piece ends after, separated by commas.
    pub fn set_split_after(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.split_after_text = text);
    }

    /// Whether the silence the first chapter begins with is dropped.
    pub fn set_trim_leading(self: Pin<&mut Self>, on: bool) {
        self.edit(|panel| panel.trim_leading = on);
    }

    /// Whether the silence every chapter begins with is dropped.
    pub fn set_trim_each_chapter(self: Pin<&mut Self>, on: bool) {
        self.edit(|panel| panel.trim_each_chapter = on);
    }

    /// How much silence goes in front of the first chapter.
    pub fn set_add_pause_leading(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.add_pause_leading_text = text);
    }

    /// How much silence goes in front of every chapter.
    pub fn set_add_pause_each(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.edit(|panel| panel.add_pause_each_text = text);
    }

    /// Whether the cover art an input carries is written beside the TAF.
    pub fn set_extract_cover(self: Pin<&mut Self>, on: bool) {
        self.edit(|panel| panel.extract_cover = on);
    }

    /// What the output field holds.
    pub fn output_text(&self) -> QString {
        QString::from(self.panel().output_text.as_str())
    }

    /// Where the TAF goes while nobody has typed an output.
    pub fn derived_output(&self) -> QString {
        QString::from(self.rust().session.status().derived_output.as_str())
    }

    /// What the chapter field holds.
    pub fn chapters_text(&self) -> QString {
        QString::from(self.panel().chapters_text.as_str())
    }

    /// What the skip-leading field holds.
    pub fn skip_leading_text(&self) -> QString {
        QString::from(self.panel().skip_leading_text.as_str())
    }

    /// What the skip-trailing field holds.
    pub fn skip_trailing_text(&self) -> QString {
        QString::from(self.panel().skip_trailing_text.as_str())
    }

    /// What the pieces field holds.
    pub fn pieces_text(&self) -> QString {
        QString::from(self.panel().pieces_text.as_str())
    }

    /// What the split-after field holds.
    pub fn split_after_text(&self) -> QString {
        QString::from(self.panel().split_after_text.as_str())
    }

    /// Whether the leading silence is dropped.
    pub fn trim_leading(&self) -> bool {
        self.panel().trim_leading
    }

    /// Whether every chapter's leading silence is dropped.
    pub fn trim_each_chapter(&self) -> bool {
        self.panel().trim_each_chapter
    }

    /// What the leading-pause field holds.
    pub fn add_pause_leading_text(&self) -> QString {
        QString::from(self.panel().add_pause_leading_text.as_str())
    }

    /// What the every-chapter-pause field holds.
    pub fn add_pause_each_text(&self) -> QString {
        QString::from(self.panel().add_pause_each_text.as_str())
    }

    /// Whether the cover is written beside the TAF.
    pub fn extract_cover(&self) -> bool {
        self.panel().extract_cover
    }

    /// Queues the book being edited and leaves a fresh panel behind.
    pub fn add_to_batch(mut self: Pin<&mut Self>) -> bool {
        let (_, queued) = self.as_mut().rust_mut().session.add_to_batch();
        self.as_mut().refresh();

        queued
    }

    /// Moves the queued book at `index` back into the editing area.
    pub fn reopen_row(mut self: Pin<&mut Self>, index: i32) {
        let Some(at) = row_of(index, self.rust().session.books().len()) else {
            return;
        };
        self.as_mut().rust_mut().session.reopen_row(at);
        self.as_mut().refresh();
    }

    /// Takes the queued book at `index` out of the queue.
    pub fn remove_row(mut self: Pin<&mut Self>, index: i32) {
        let Some(at) = row_of(index, self.rust().session.books().len()) else {
            return;
        };
        self.as_mut().rust_mut().session.remove_row(at);
        self.as_mut().refresh();
    }

    /// What the book at `index` is called.
    pub fn book_title(&self, index: i32) -> QString {
        self.about(index, |book| book.title().to_owned())
    }

    /// How many files the book at `index` holds and how long they play.
    pub fn book_meta(&self, index: i32) -> QString {
        self.about(index, Book::meta)
    }

    /// What the book at `index` is doing.
    pub fn book_state_name(&self, index: i32) -> QString {
        self.about(index, |book| book.state.name().to_owned())
    }

    /// How much of the book at `index` has been converted.
    pub fn book_progress(&self, index: i32) -> f64 {
        // A row that is no longer there has no length either, and a stripe is what a row that
        // states none shows.
        self.book(index).map_or(NO_LENGTH, Book::progress)
    }

    /// What the book at `index` is doing or came to, in words.
    pub fn book_result(&self, index: i32) -> QString {
        self.about(index, Book::result)
    }

    /// What is worth saying about the book at `index` that converted.
    pub fn book_note(&self, index: i32) -> QString {
        self.about(index, Book::note)
    }

    /// Converts every book that is waiting, the one being edited included.
    pub fn convert(mut self: Pin<&mut Self>) -> bool {
        let (_, batch) = self.as_mut().rust_mut().session.convert();
        self.as_mut().refresh();
        let Some(Batch { jobs, cancel }) = batch else {
            return false;
        };

        let qt = self.as_ref().qt_thread();
        // The batch runs off the GUI thread and hands every word about itself to the Qt thread's
        // own queue, which is what puts it back on the thread the rows are drawn on.
        std::thread::spawn(move || {
            worker::run_batch(
                &jobs,
                worker::concurrency_cap(),
                &cancel,
                taffle::run_convert,
                |event| {
                    // A queue that finds nobody home is a window that has already gone.
                    let _ = qt.queue(move |app| app.apply(event));
                },
            );
        });

        true
    }

    /// Stops the running batch.
    pub fn cancel(self: Pin<&mut Self>) {
        self.rust().session.cancel();
    }

    /// Empties the queue and the book being edited.
    pub fn clear_all(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().session.clear();
        self.as_mut().refresh();
    }

    /// Puts a made-up batch of books through made-up conversions — see [`Session::smoke_drill`].
    pub fn smoke_drill(mut self: Pin<&mut Self>) {
        // Only ever the self-test's. The drill sits on the object the shipped window holds, which
        // is the only place QML could reach it from, and a window that ran it would be showing
        // books nobody queued.
        if !*self.as_ref().smoke_mode() {
            return;
        }
        self.as_mut().rust_mut().session.smoke_drill();
        self.as_mut().refresh();
    }

    /// Adopts one word from the running batch onto the GUI thread, where it was queued by
    /// [`Threading`] — never exposed to QML.
    fn apply(mut self: Pin<&mut Self>, event: worker::Event) {
        self.as_mut().rust_mut().session.adopt(event);
        self.as_mut().refresh();
    }

    /// Changes one field or switch of the panel the way `edit` says.
    fn edit(mut self: Pin<&mut Self>, edit: impl FnOnce(&mut plan::Panel)) {
        self.as_mut().rust_mut().session.edit(edit);
        self.as_mut().refresh();
    }

    /// Recomputes everything QML reads off the panel and the queue, and bumps the revision the
    /// delegates re-read on.
    fn refresh(mut self: Pin<&mut Self>) {
        let (files, books, converting, status) = {
            let session = &self.rust().session;

            (
                counted(session.panel().files.len()),
                counted(session.books().len()),
                session.converting(),
                session.status(),
            )
        };
        self.as_mut().set_file_count(files);
        self.as_mut().set_book_count(books);
        self.as_mut().set_converting(converting);
        self.as_mut()
            .set_panel_error(QString::from(status.error.as_str()));
        self.as_mut()
            .set_chapter_warning(QString::from(status.chapter_warning.as_str()));
        self.as_mut()
            .set_pieces_preview(QString::from(status.pieces_preview.as_str()));
        // What a delegate reads the revision for is that it is not what it was, so a bump that
        // wrapped is still a bump — and it is one number rather than an arithmetic overflow.
        let bumped = self.as_ref().revision().wrapping_add(1);
        self.as_mut().set_revision(bumped);
    }

    /// The panel as it is typed.
    fn panel(&self) -> &plan::Panel {
        self.rust().session.panel()
    }

    /// What `say` says about the book at `index`, and nothing at all where there is no such book:
    /// a delegate can outlive the row it was drawn for by a frame, and nothing draws nothing.
    fn about(&self, index: i32, say: impl Fn(&Book) -> String) -> QString {
        let said = self.book(index).map(say).unwrap_or_default();

        QString::from(said.as_str())
    }

    /// The book at `index`, where there is one.
    fn book(&self, index: i32) -> Option<&Book> {
        self.rust()
            .session
            .books()
            .get(usize::try_from(index).ok()?)
    }
}

/// The state behind [`qobject::TaffleApp`]: the properties QML binds to, and the session every one
/// of them is read off.
pub struct TaffleAppRust {
    /// Bumped whenever anything a delegate reads may have changed; QML re-reads on the bump.
    revision: i32,
    /// True while a batch is running: the chrome locks the editing side and Convert is Cancel.
    converting: bool,
    /// How many files the book being edited holds.
    file_count: i32,
    /// How many books are queued.
    book_count: i32,
    /// Why what was typed is no conversion, or nothing at all where it is one.
    panel_error: QString,
    /// That the chapter plan is longer than a box plays, or nothing at all. Not a refusal.
    chapter_warning: QString,
    /// How long each piece of the book being edited is stated to play, or nothing where it is one
    /// file.
    pieces_preview: QString,
    /// The book being edited, the queue it joins and the batch that runs it.
    session: Session,
    /// True when the process was started with `--smoke`: the window reads it and runs the drill.
    smoke_mode: bool,
}

impl Default for TaffleAppRust {
    fn default() -> Self {
        Self {
            revision: 0,
            converting: false,
            file_count: 0,
            book_count: 0,
            panel_error: QString::default(),
            chapter_warning: QString::default(),
            pieces_preview: QString::default(),
            session: Session::default(),
            // QML instantiates this object, so a constructor argument cannot carry the flag;
            // it arrives through the process-wide parsed CLI instead.
            smoke_mode: crate::cli().smoke,
        }
    }
}
