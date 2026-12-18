//! The arithmetic of rows: which row a number names, and where a picked row is once another has
//! moved.

/// The row `index` names, where it names one of `count` rows — the checked number a row is taken
/// out of a list by, which reading one only needs `get` for.
///
/// QML counts rows in `i32` and a delegate can outlive its row by a frame, so a row number that is
/// negative or past the end is a row that is not there rather than a mistake.
pub(crate) fn row_of(index: i32, count: usize) -> Option<usize> {
    let at = usize::try_from(index).ok()?;

    (at < count).then_some(at)
}

/// Where the row at `current` sits once the row at `from` has been taken out and put back in at
/// `to`, both of which are rows of the list.
///
/// The row that was moved is picked wherever it lands, and every row the move stepped over shifts
/// by one — towards the end where the move went backwards, towards the start where it went
/// forwards. A row outside the two ends is not touched at all, and a list with nothing picked has
/// nothing to move. Simply picking the row that was dropped would be right only where that row was
/// the picked one, and would quietly aim Remove at another file in every other case.
pub(crate) fn moved_index(current: i32, from: usize, to: usize) -> i32 {
    let Ok(at) = usize::try_from(current) else {
        return current;
    };

    let landed = if at == from {
        to
    } else if from < at && at <= to {
        // Everything the row was lifted out from above closes up by one.
        at - 1
    } else if to <= at && at < from {
        // Everything it was put back in above is pushed down by one.
        at + 1
    } else {
        return current;
    };

    counted(landed)
}

/// `len` as QML counts: a list longer than an `i32` counts is not one anybody scrolled to the end
/// of, and saying it is the longest countable list is closer than saying it is empty.
pub(crate) fn counted(len: usize) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::moved_index;

    #[test]
    fn the_row_that_was_picked_stays_picked_wherever_a_move_puts_it() {
        // Reordering the inputs is editing the book — the files play in the order they are listed
        // — and what is picked is a place in that list. So Remove has to be aimed at the same file
        // after a drag as before it, wherever the drag left it.

        // The row that was dragged: it is picked, and it is where it was dropped.
        assert_eq!(moved_index(2, 2, 0), 0);
        assert_eq!(moved_index(0, 0, 3), 3);
        // A row the dragged one was pulled out from under and put back above: everything between
        // the two ends moves down by one.
        assert_eq!(moved_index(0, 3, 0), 1);
        assert_eq!(moved_index(2, 3, 0), 3);
        // The same the other way: a row the dragged one was moved past downwards moves up by one.
        assert_eq!(moved_index(3, 0, 3), 2);
        assert_eq!(moved_index(1, 0, 2), 0);
        // A row neither end of the move reaches stays exactly where it was, and a list with
        // nothing picked has nothing to move.
        assert_eq!(moved_index(4, 0, 2), 4);
        assert_eq!(moved_index(0, 1, 3), 0);
        assert_eq!(moved_index(-1, 0, 2), -1);
    }
}
