//! The two lists the window draws: the files of the book being edited, and the queue of books.
//!
//! Each holds a copy of what its rows say, and follows the session through the [`RowChange`]s a
//! change answers with — so a view hears of exactly the rows that moved, and a progress tick
//! redraws one row rather than the list.
//!
//! A list is only ever told of a change from its own turn of the event loop, through its own
//! [`qtbridge::QThreadHandle`], never from inside a call into [`App`](super::app::App): QML holds
//! every object as an `Rc<RefCell<_>>`, a row the view redraws while App is still borrowed reads
//! App, and reading an object that is borrowed for writing aborts the process.

use qtbridge::{qobject, QListModel, QListModelBase, QModelItem, QmlElement};

use crate::session::RowChange;

/// One file of the book being edited.
#[derive(QModelItem, Default, Clone, PartialEq, Eq, Debug)]
pub(crate) struct FileRow {
    /// The file, as it was named.
    pub(crate) path: String,
}

/// One book in the queue: what each line of its row says.
#[derive(QModelItem, Default, Clone, PartialEq, Debug)]
pub(crate) struct QueueRow {
    /// What the book is called.
    pub(crate) title: String,
    /// How many files the book holds and how long they play.
    pub(crate) meta: String,
    /// What the book is doing: `ready`, `converting`, `done`, `failed` or `cancelled`.
    pub(crate) state_name: String,
    /// How much of the book has been converted, from 0 to 1 — or a negative fraction where the
    /// book states no length, which is a stripe rather than a percent.
    pub(crate) progress: f64,
    /// What the book is doing or came to, in words.
    pub(crate) result: String,
    /// What is worth saying about a book that converted — a cover that could not be written, a
    /// piece that never began — and nothing at all where there is nothing.
    pub(crate) note: String,
}

/// The files of the book being edited, one row each.
#[derive(Default)]
pub(crate) struct FileList {
    /// What every row says, in list order.
    rows: Vec<FileRow>,
    /// What a reset replaces the rows with.
    staged: Vec<FileRow>,
}

#[qobject(Base = QListModel, NoQmlElement)]
impl FileList {}

impl FileList {
    /// Brings the rows to `rows` the way `changes` says they moved.
    pub(crate) fn follow(&mut self, changes: &[RowChange], rows: Vec<FileRow>) {
        follow(self, changes, rows);
    }
}

impl Staged for FileList {
    fn stage(&mut self, rows: Vec<FileRow>) {
        self.staged = rows;
    }
}

impl QListModel for FileList {
    type Item = FileRow;

    fn len(&self) -> usize {
        self.rows.len()
    }

    fn get(&self, index: usize) -> Option<&FileRow> {
        self.rows.get(index)
    }

    fn set_unnotified(&mut self, index: usize, value: FileRow) -> bool {
        replace(&mut self.rows, index, value)
    }

    fn insert_unnotified(&mut self, index: usize, value: FileRow) {
        insert(&mut self.rows, index, value);
    }

    fn remove_unnotified(&mut self, index: usize) -> FileRow {
        take(&mut self.rows, index)
    }

    fn reset_unnotified(&mut self) {
        self.rows = std::mem::take(&mut self.staged);
    }
}

impl QmlElement for FileList {
    const URI: &'static str = super::URI;
    const ELEMENT_NAME: &'static str = "FileList";
    const MAJOR_VERSION: u8 = 1;
    const MINOR_VERSION: u8 = 0;
    const IS_SINGLETON: bool = false;
}

/// The queue of books, one row each.
#[derive(Default)]
pub(crate) struct Queue {
    /// What every row says, in queue order.
    rows: Vec<QueueRow>,
    /// What a reset replaces the rows with.
    staged: Vec<QueueRow>,
}

#[qobject(Base = QListModel, NoQmlElement)]
impl Queue {}

impl Queue {
    /// Brings the rows to `rows` the way `changes` says they moved.
    pub(crate) fn follow(&mut self, changes: &[RowChange], rows: Vec<QueueRow>) {
        follow(self, changes, rows);
    }
}

impl Staged for Queue {
    fn stage(&mut self, rows: Vec<QueueRow>) {
        self.staged = rows;
    }
}

impl QListModel for Queue {
    type Item = QueueRow;

    fn len(&self) -> usize {
        self.rows.len()
    }

    fn get(&self, index: usize) -> Option<&QueueRow> {
        self.rows.get(index)
    }

    fn set_unnotified(&mut self, index: usize, value: QueueRow) -> bool {
        replace(&mut self.rows, index, value)
    }

    fn insert_unnotified(&mut self, index: usize, value: QueueRow) {
        insert(&mut self.rows, index, value);
    }

    fn remove_unnotified(&mut self, index: usize) -> QueueRow {
        take(&mut self.rows, index)
    }

    fn reset_unnotified(&mut self) {
        self.rows = std::mem::take(&mut self.staged);
    }
}

impl QmlElement for Queue {
    const URI: &'static str = super::URI;
    const ELEMENT_NAME: &'static str = "Queue";
    const MAJOR_VERSION: u8 = 1;
    const MINOR_VERSION: u8 = 0;
    const IS_SINGLETON: bool = false;
}

/// A list whose rows a reset can replace wholesale: [`QListModelBase::reset`] takes no rows, so
/// they are put aside first and picked up by `reset_unnotified`.
trait Staged: QListModel {
    /// Puts `rows` aside for the next reset.
    fn stage(&mut self, rows: Vec<Self::Item>);
}

/// Brings `model` to `rows` — the list as the session now has it — the way `changes` says it got
/// there, telling the views of every step.
///
/// The rows that came and went are inserted and removed as `changes` lists them, in that order, so
/// a view keeps every row that stayed. Whatever a row then says that it did not is set row by row,
/// which is all an update is, and also all a move is: a move is the rows it stepped over being
/// rewritten in place rather than one row being taken out and put back, so the view keeps its
/// current row where it was, a dragged row is not torn down under the drag, and the row the
/// window picks after a move is the one it asked for. Only a reset reads the list again from the
/// start — and so does a list that somehow came out a different length, rather than show rows
/// that are not there.
fn follow<M>(model: &mut M, changes: &[RowChange], rows: Vec<M::Item>)
where
    M: QListModelBase + Staged,
    M::Item: PartialEq,
{
    if changes.is_empty() {
        return;
    }
    if changes.contains(&RowChange::Reset) {
        return refill(model, rows);
    }
    for change in changes {
        match *change {
            RowChange::Inserted { at, count } => {
                for at in at..at.saturating_add(count) {
                    if at > model.len() {
                        return refill(model, rows);
                    }
                    // What the row says is a guess where later changes shift it, and the pass
                    // below puts right whatever the guess got wrong.
                    model.insert(at, rows.get(at).cloned().unwrap_or_default());
                }
            }
            RowChange::Removed { at } => {
                if at >= model.len() {
                    return refill(model, rows);
                }
                model.remove(at);
            }
            RowChange::Moved { .. } | RowChange::Updated { .. } | RowChange::Reset => {}
        }
    }
    if model.len() != rows.len() {
        return refill(model, rows);
    }
    for (at, row) in rows.into_iter().enumerate() {
        if model.get(at) != Some(&row) {
            model.set(at, row);
        }
    }
}

/// Replaces every row of `model` with `rows`, as one reset.
fn refill<M: QListModelBase + Staged>(model: &mut M, rows: Vec<M::Item>) {
    model.stage(rows);
    model.reset();
}

/// Puts `value` in place of the row at `index`; `false` where there is no such row.
fn replace<T>(rows: &mut [T], index: usize, value: T) -> bool {
    match rows.get_mut(index) {
        Some(row) => {
            *row = value;
            true
        }
        None => false,
    }
}

/// Inserts `value` at `index`, or at the end where `index` is past it.
fn insert<T>(rows: &mut Vec<T>, index: usize, value: T) {
    rows.insert(index.min(rows.len()), value);
}

/// Takes the row at `index` out; an empty row where there is no such row, which a caller that
/// checked never sees.
fn take<T: Default>(rows: &mut Vec<T>, index: usize) -> T {
    if index < rows.len() {
        rows.remove(index)
    } else {
        T::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Vec<FileRow> {
        paths
            .iter()
            .map(|path| FileRow {
                path: (*path).to_owned(),
            })
            .collect()
    }

    fn list(paths: &[&str]) -> FileList {
        let mut list = FileList::default();
        list.follow(&[RowChange::Reset], files(paths));
        list
    }

    fn shown(list: &FileList) -> Vec<String> {
        (0..list.len())
            .filter_map(|at| list.get(at))
            .map(|row| row.path.clone())
            .collect()
    }

    #[test]
    fn a_reset_replaces_every_row() {
        let mut list = list(&["a", "b"]);
        list.follow(&[RowChange::Reset], files(&["c"]));
        assert_eq!(shown(&list), ["c"]);
    }

    #[test]
    fn rows_come_in_where_they_were_inserted() {
        let mut list = list(&["a", "d"]);
        list.follow(
            &[RowChange::Inserted { at: 1, count: 2 }],
            files(&["a", "b", "c", "d"]),
        );
        assert_eq!(shown(&list), ["a", "b", "c", "d"]);
    }

    #[test]
    fn changes_are_applied_in_the_order_they_are_listed() {
        // What a reopen with a filled panel reports: the panel is queued at the end, then the
        // reopened row leaves — so the inserted row lands one place earlier than it went in.
        let mut list = list(&["a", "b", "c"]);
        list.follow(
            &[
                RowChange::Inserted { at: 3, count: 1 },
                RowChange::Removed { at: 1 },
            ],
            files(&["a", "c", "new"]),
        );
        assert_eq!(shown(&list), ["a", "c", "new"]);
    }

    #[test]
    fn a_move_rewrites_the_rows_it_stepped_over() {
        let mut list = list(&["a", "b", "c", "d"]);
        list.follow(
            &[RowChange::Moved { from: 0, to: 2 }],
            files(&["b", "c", "a", "d"]),
        );
        assert_eq!(shown(&list), ["b", "c", "a", "d"]);
    }

    #[test]
    fn an_update_rewrites_its_row() {
        let mut list = list(&["a", "b"]);
        list.follow(&[RowChange::Updated { at: 1 }], files(&["a", "B"]));
        assert_eq!(shown(&list), ["a", "B"]);
    }

    #[test]
    fn no_change_leaves_the_rows_alone() {
        let mut list = list(&["a"]);
        list.follow(&[], files(&["something else"]));
        assert_eq!(shown(&list), ["a"]);
    }

    #[test]
    fn changes_that_do_not_fit_the_rows_read_the_list_again() {
        let mut list = list(&["a"]);
        list.follow(&[RowChange::Removed { at: 5 }], files(&["x", "y"]));
        assert_eq!(shown(&list), ["x", "y"]);

        let mut list = self::list(&["a"]);
        list.follow(&[RowChange::Inserted { at: 9, count: 1 }], files(&["z"]));
        assert_eq!(shown(&list), ["z"]);

        let mut list = self::list(&["a"]);
        list.follow(&[RowChange::Updated { at: 0 }], files(&["a", "b"]));
        assert_eq!(shown(&list), ["a", "b"]);
    }

    #[test]
    fn the_queue_follows_the_same_way() {
        let row = |title: &str, progress: f64| QueueRow {
            title: title.to_owned(),
            progress,
            ..QueueRow::default()
        };
        let mut queue = Queue::default();
        queue.follow(&[RowChange::Reset], vec![row("a", 0.0), row("b", 0.0)]);
        queue.follow(
            &[RowChange::Updated { at: 1 }],
            vec![row("a", 0.0), row("b", 0.5)],
        );
        assert_eq!(queue.get(1).map(|row| row.progress), Some(0.5));
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn a_row_that_is_not_there_is_neither_set_nor_taken() {
        let mut rows = vec![1, 2];
        assert!(!replace(&mut rows, 2, 9));
        assert_eq!(take(&mut rows, 2), 0);
        insert(&mut rows, 7, 3);
        assert_eq!(rows, [1, 2, 3]);
    }
}
