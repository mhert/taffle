//! The one object every control of the window calls into.
//!
//! Everything it shows is a [`Session`]'s: what a person is typing, what they have queued, and the
//! batch that runs it. Every slot hands its arguments to the session and then [`App::sync`]s the
//! window with whatever the session says changed: the properties QML binds to, and the two lists.
//!
//! Nothing here decides, converts, parses or schedules anything: deciding is the session's,
//! reading what was typed is [`plan`]'s, and running a batch is [`worker`]'s. This file is where
//! those meet a window.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use qtbridge::{qobject, QmlElement, QmlObject};

use super::models::{FileList, FileRow, Queue, QueueRow};
use crate::book::Book;
use crate::rows::{counted, moved_index, row_of};
use crate::session::{Batch, Changes, Session, Status};
use crate::{plan, worker};

/// The QML-facing application object.
#[derive(Default)]
pub(crate) struct App {
    /// The book being edited, the queue it joins and the batch that runs it.
    session: Session,
    /// What the session said about the panel when it last changed — read by every status property,
    /// so that saying it is worked out once per change rather than once per binding that reads it.
    status: Status,
    /// True when the process was started with `--smoke`: only then does the drill run.
    smoke: bool,
    /// True once the window has said it was built: what tells a run whose window came up from one
    /// whose window never loaded, which Qt Bridge ends with the code of a clean exit.
    loaded: bool,
    /// True once the drill has run: what tells a smoke run that drew its window from one that
    /// never loaded it.
    drilled: bool,
    /// The files of the book being edited, as the window lists them.
    files: Rc<RefCell<FileList>>,
    /// The queue, as the window lists it.
    queue: Rc<RefCell<Queue>>,
}

#[qobject(ConvertToCamelCase, NoQmlElement)]
impl App {
    qproperty!(
        "output",
        Read = output,
        Write = set_output,
        Notify = fields_changed
    );
    qproperty!(
        "chapters",
        Read = chapters,
        Write = set_chapters,
        Notify = fields_changed
    );
    qproperty!(
        "skipLeading",
        Read = skip_leading,
        Write = set_skip_leading,
        Notify = fields_changed
    );
    qproperty!(
        "skipTrailing",
        Read = skip_trailing,
        Write = set_skip_trailing,
        Notify = fields_changed
    );
    qproperty!(
        "pieces",
        Read = pieces,
        Write = set_pieces,
        Notify = fields_changed
    );
    qproperty!(
        "splitAfter",
        Read = split_after,
        Write = set_split_after,
        Notify = fields_changed
    );
    qproperty!(
        "trimLeading",
        Read = trim_leading,
        Write = set_trim_leading,
        Notify = fields_changed
    );
    qproperty!(
        "trimEachChapter",
        Read = trim_each_chapter,
        Write = set_trim_each_chapter,
        Notify = fields_changed
    );
    qproperty!(
        "addPauseLeading",
        Read = add_pause_leading,
        Write = set_add_pause_leading,
        Notify = fields_changed
    );
    qproperty!(
        "addPauseEach",
        Read = add_pause_each,
        Write = set_add_pause_each,
        Notify = fields_changed
    );
    qproperty!(
        "extractCover",
        Read = extract_cover,
        Write = set_extract_cover,
        Notify = fields_changed
    );

    qproperty!("converting", Read = converting, Notify = status_changed);
    qproperty!("fileCount", Read = file_count, Notify = status_changed);
    qproperty!("bookCount", Read = book_count, Notify = status_changed);
    qproperty!("panelError", Read = panel_error, Notify = status_changed);
    qproperty!(
        "chapterWarning",
        Read = chapter_warning,
        Notify = status_changed
    );
    qproperty!(
        "piecesPreview",
        Read = pieces_preview,
        Notify = status_changed
    );
    qproperty!(
        "derivedOutput",
        Read = derived_output,
        Notify = status_changed
    );

    /// The panel's fields were replaced or one of them was written: every field re-reads.
    #[qsignal]
    fn fields_changed(&mut self);

    /// Anything the window says about the panel or the queue may have changed.
    #[qsignal]
    fn status_changed(&mut self);

    /// The smoke drill's rows have reached both lists — see [`App::smoke_drill`].
    #[qsignal]
    fn drill_landed(&mut self);

    // The accessors below carry plain comments rather than doc comments: qtbridge 0.4 takes a
    // function for a property's getter or setter only where it has no attribute at all, and a doc
    // comment is one.

    // Where the TAF goes. Empty is the name derived from the first input.
    fn output(&self) -> String {
        self.session.panel().output_text.clone()
    }

    // Where the TAF goes.
    fn set_output(&mut self, text: String) {
        self.edit(|panel| panel.output_text = text);
    }

    // The chapter marks that override whatever the inputs carry, separated by commas.
    fn chapters(&self) -> String {
        self.session.panel().chapters_text.clone()
    }

    // The chapter marks that override whatever the inputs carry.
    fn set_chapters(&mut self, text: String) {
        self.edit(|panel| panel.chapters_text = text);
    }

    // How much is dropped from the very start.
    fn skip_leading(&self) -> String {
        self.session.panel().skip_leading_text.clone()
    }

    // How much is dropped from the very start.
    fn set_skip_leading(&mut self, text: String) {
        self.edit(|panel| panel.skip_leading_text = text);
    }

    // How much is dropped from the very end.
    fn skip_trailing(&self) -> String {
        self.session.panel().skip_trailing_text.clone()
    }

    // How much is dropped from the very end.
    fn set_skip_trailing(&mut self, text: String) {
        self.edit(|panel| panel.skip_trailing_text = text);
    }

    // How many files the book is written as.
    fn pieces(&self) -> String {
        self.session.panel().pieces_text.clone()
    }

    // How many files the book is written as.
    fn set_pieces(&mut self, text: String) {
        self.edit(|panel| panel.pieces_text = text);
    }

    // The chapters a piece ends after, separated by commas.
    fn split_after(&self) -> String {
        self.session.panel().split_after_text.clone()
    }

    // The chapters a piece ends after.
    fn set_split_after(&mut self, text: String) {
        self.edit(|panel| panel.split_after_text = text);
    }

    // Whether the silence the first chapter begins with is dropped.
    fn trim_leading(&self) -> bool {
        self.session.panel().trim_leading
    }

    // Whether the silence the first chapter begins with is dropped.
    fn set_trim_leading(&mut self, on: bool) {
        self.edit(|panel| panel.trim_leading = on);
    }

    // Whether the silence every chapter begins with is dropped.
    fn trim_each_chapter(&self) -> bool {
        self.session.panel().trim_each_chapter
    }

    // Whether the silence every chapter begins with is dropped.
    fn set_trim_each_chapter(&mut self, on: bool) {
        self.edit(|panel| panel.trim_each_chapter = on);
    }

    // How much silence goes in front of the first chapter.
    fn add_pause_leading(&self) -> String {
        self.session.panel().add_pause_leading_text.clone()
    }

    // How much silence goes in front of the first chapter.
    fn set_add_pause_leading(&mut self, text: String) {
        self.edit(|panel| panel.add_pause_leading_text = text);
    }

    // How much silence goes in front of every chapter.
    fn add_pause_each(&self) -> String {
        self.session.panel().add_pause_each_text.clone()
    }

    // How much silence goes in front of every chapter.
    fn set_add_pause_each(&mut self, text: String) {
        self.edit(|panel| panel.add_pause_each_text = text);
    }

    // Whether the cover art an input carries is written beside the TAF.
    fn extract_cover(&self) -> bool {
        self.session.panel().extract_cover
    }

    // Whether the cover art an input carries is written beside the TAF.
    fn set_extract_cover(&mut self, on: bool) {
        self.edit(|panel| panel.extract_cover = on);
    }

    // True while a batch is running: the chrome locks the editing side and Convert is Cancel.
    fn converting(&self) -> bool {
        self.session.converting()
    }

    // How many files the book being edited holds.
    fn file_count(&self) -> i32 {
        counted(self.session.panel().files.len())
    }

    // How many books are queued.
    fn book_count(&self) -> i32 {
        counted(self.session.books().len())
    }

    // Why what was typed is no conversion, or nothing at all where it is one.
    fn panel_error(&self) -> String {
        self.status.error.clone()
    }

    // That the chapter plan is longer than a box plays, or nothing at all. Not a refusal.
    fn chapter_warning(&self) -> String {
        self.status.chapter_warning.clone()
    }

    // How long each piece of the book being edited is stated to play, or nothing where it is one
    // file.
    fn pieces_preview(&self) -> String {
        self.status.pieces_preview.clone()
    }

    // Where the TAF goes while nobody has typed an output: what the field stands empty for, and
    // nothing at all while the book holds no file to derive a name from.
    fn derived_output(&self) -> String {
        self.status.derived_output.clone()
    }

    /// Adds every file `paths` names to the book being edited, in that order.
    #[qslot]
    fn add_files(&mut self, paths: Vec<String>) {
        let added = paths
            .into_iter()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect();
        let changes = self.session.add_files(added);
        self.sync(changes);
    }

    /// Takes the file at `row` out of the book being edited.
    #[qslot]
    fn remove_file(&mut self, row: i32) {
        let Some(at) = row_of(row, self.session.panel().files.len()) else {
            return;
        };
        let changes = self.session.remove_file(at);
        self.sync(changes);
    }

    /// Moves the file at `from` to `to`. The inputs play in the order they are listed and each of
    /// them begins a chapter, so this is what the order of a book is edited with.
    ///
    /// Answers where the row at `current` sits once the move is done, which is what the list keeps
    /// its selection on: the file somebody picked is the file Remove takes out, however the list
    /// was reordered under it.
    #[qslot]
    fn move_file(&mut self, from: i32, to: i32, current: i32) -> i32 {
        let count = self.session.panel().files.len();
        let (Some(from), Some(to)) = (row_of(from, count), row_of(to, count)) else {
            return current;
        };
        let changes = self.session.move_file(from, to);
        if changes.files.is_empty() {
            return current;
        }
        self.sync(changes);

        moved_index(current, from, to)
    }

    /// Queues the book being edited and empties the panel; `false` where what was typed is no
    /// conversion or would write over another book, which `panelError` then says.
    #[qslot]
    fn add_to_batch(&mut self) -> bool {
        let (changes, queued) = self.session.add_to_batch();
        self.sync(changes);

        queued
    }

    /// Moves the queued book at `row` back into the editing area, exactly as it was typed.
    ///
    /// A book already being edited is queued first, the way Add would queue it; where that is
    /// refused nothing moves at all and `panelError` says why.
    #[qslot]
    fn reopen_row(&mut self, row: i32) {
        let Some(at) = row_of(row, self.session.books().len()) else {
            return;
        };
        let changes = self.session.reopen_row(at);
        self.sync(changes);
    }

    /// Takes the queued book at `row` out of the queue.
    #[qslot]
    fn remove_row(&mut self, row: i32) {
        let Some(at) = row_of(row, self.session.books().len()) else {
            return;
        };
        let changes = self.session.remove_row(at);
        self.sync(changes);
    }

    /// Converts every book that is waiting, the one being edited included; `false` where no batch
    /// was started.
    ///
    /// A batch that is already running is left to run and nothing is said about it — the chrome
    /// shows Cancel rather than Convert while one is on. Every other `false` is a refusal
    /// `panelError` explains: nothing waiting to be converted, a book that is no conversion, a set
    /// that would write over itself.
    #[qslot]
    fn convert(&mut self) -> bool {
        let (changes, batch) = self.session.convert();
        self.sync(changes);
        let Some(Batch { jobs, cancel }) = batch else {
            return false;
        };

        let handle = self.get_thread_handle();
        // The batch runs off the GUI thread and hands every word about itself to the Qt thread's
        // own event loop, which is what puts it back on the thread the rows are drawn on. A word
        // that arrives after the window has gone is dropped there, unread.
        std::thread::spawn(move || {
            worker::run_batch(
                &jobs,
                worker::concurrency_cap(),
                &cancel,
                taffle::run_convert,
                |event| handle.invoke_mut(move |app| app.apply(event)),
            );
        });

        true
    }

    /// Stops the running batch: the books converting stop between chunks, and the ones waiting
    /// never start.
    #[qslot]
    fn cancel(&self) {
        self.session.cancel();
    }

    /// Empties the queue and the book being edited.
    #[qslot]
    fn clear_all(&mut self) {
        let changes = self.session.clear();
        self.sync(changes);
    }

    /// Says the window was built. The window calls it from its own completion, which no root
    /// component that failed to load ever reaches, so it is what `main` tells a run whose window
    /// came up from one whose window never did — every run, not only the self-test.
    #[qslot]
    fn window_loaded(&mut self) {
        self.loaded = true;
    }

    /// Puts a made-up book through a made-up conversion, so that the self-test run draws the
    /// chrome a batch draws — see [`Session::smoke_drill`]. Nothing is converted, read or written.
    #[qslot]
    fn smoke_drill(&mut self) {
        // Only ever the self-test's. The drill sits on the object the shipped window holds, which
        // is the only place QML could reach it from, and a window that ran it would be showing
        // books nobody queued.
        if !self.smoke {
            return;
        }
        let changes = self.session.smoke_drill();
        self.drilled = true;
        self.sync(changes);
        // The rows reach the lists on turns `sync` posted, so the window cannot tell from the
        // drill returning that they are in, and the self-test is held to drawing them. This turn
        // is posted behind those, through the same event loop, which runs turns in the order they
        // were posted: by the time it says the drill landed, both lists hold its rows.
        let handle = self.get_thread_handle();
        handle.invoke_mut(App::drill_landed);
    }
}

impl App {
    /// The object the window is handed: an empty session, and the two lists it keeps up to date.
    pub(crate) fn new(
        smoke: bool,
        files: Rc<RefCell<FileList>>,
        queue: Rc<RefCell<Queue>>,
    ) -> Self {
        let session = Session::default();
        let status = session.status();

        Self {
            session,
            status,
            smoke,
            loaded: false,
            drilled: false,
            files,
            queue,
        }
    }

    /// Whether the window was built — see [`App::window_loaded`].
    pub(crate) fn loaded(&self) -> bool {
        self.loaded
    }

    /// Whether the smoke drill has run — which it does from the window's own completion, so a
    /// smoke run whose window never loaded has not.
    pub(crate) fn drilled(&self) -> bool {
        self.drilled
    }

    /// Adopts one word from the running batch, on the GUI thread its handle put it on.
    fn apply(&mut self, event: worker::Event) {
        let changes = self.session.adopt(event);
        self.sync(changes);
    }

    /// Changes one field or switch of the panel the way `edit` says.
    fn edit(&mut self, edit: impl FnOnce(&mut plan::Panel)) {
        let changes = self.session.edit(edit);
        // The property was written, so it says it changed — whatever the session made of it.
        self.sync(Changes {
            fields: true,
            ..changes
        });
    }

    /// Brings the window up to what the session now says: the lists by the rows `changes` names,
    /// the fields where they were replaced, and what is said about all of it every time.
    ///
    /// Each list is handed its rows through its own thread handle rather than told of them here —
    /// see [`super::models`] for why. The handle runs them on its next turn of the event loop, in
    /// the order they were handed over, which is the order the session changed in.
    ///
    /// Asking a list for its handle borrows it, and borrowing a list that is mid-change aborts the
    /// process. None ever is by the time this runs: a list is only written inside the closure its
    /// handle runs, on a turn of its own, and nothing a list's change sets off in the window calls
    /// back into App — the views redraw rows, the queue scrolls to its end in a smoke run, and the
    /// Remove button re-reads the current row, none of which is a slot. What reaches this is a
    /// slot a person's click or keystroke called, or a word from the batch on its own turn, and
    /// neither can arrive while a list is being written. A handler that called App from a list's
    /// change signal would undo this, and is what to look for here first.
    fn sync(&mut self, changes: Changes) {
        let Changes {
            files,
            queue,
            fields,
        } = changes;
        self.status = self.session.status();
        if !files.is_empty() {
            let rows: Vec<FileRow> = self
                .session
                .panel()
                .files
                .iter()
                .map(|path| FileRow {
                    path: path.display().to_string(),
                })
                .collect();
            let handle = self.files.borrow().get_thread_handle();
            handle.invoke_mut(move |list| list.follow(&files, rows));
        }
        if !queue.is_empty() {
            let rows: Vec<QueueRow> = self.session.books().iter().map(queue_row).collect();
            let handle = self.queue.borrow().get_thread_handle();
            handle.invoke_mut(move |list| list.follow(&queue, rows));
        }
        if fields {
            self.fields_changed();
        }
        self.status_changed();
    }
}

/// What the queue's row for `book` says.
fn queue_row(book: &Book) -> QueueRow {
    QueueRow {
        title: book.title().to_owned(),
        meta: book.meta(),
        state_name: book.state.name().to_owned(),
        progress: book.progress(),
        result: book.result(),
        note: book.note(),
    }
}

impl QmlElement for App {
    const URI: &'static str = super::URI;
    const ELEMENT_NAME: &'static str = "App";
    const MAJOR_VERSION: u8 = 1;
    const MINOR_VERSION: u8 = 0;
    const IS_SINGLETON: bool = false;
}
