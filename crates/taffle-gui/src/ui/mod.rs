//! Where the session meets a window: the objects QML is handed, and the QML they are drawn with.
//!
//! Three objects make up module `Taffle` — [`app::App`], which every control calls into, and the
//! two lists it keeps up to date, [`models::FileList`] and [`models::Queue`]. None of them is ever
//! instantiated by QML: `main` builds all three and hands them to the window, which takes them as
//! required properties. Nothing here decides anything either; that is the session's.

pub(crate) mod app;
pub(crate) mod models;

/// The module every QML file imports these objects from.
const URI: &str = "Taffle";

/// Where the window's own QML stands once [`embed`] has put it into Qt's resources. Its sibling
/// files stand beside it, which is how `Main.qml` finds `BookRow` and `OptionsPanel` with no
/// import of their own.
pub(crate) const MAIN_QML: &str = "qrc:/taffle/qml/Main.qml";

/// Compiles every file under `qml/` into the binary and hands it to Qt's resources at
/// `qrc:/taffle/qml/`.
///
/// The directory sits beside this file rather than at the crate root because the resource path is
/// the path the files are named by from here: a `../qml` would put a `..` into the resource path,
/// which no URL can name.
// The macro hands each file to Qt as a byte-array literal, which stands on the stack for the one
// call that registers it: a few tens of kilobytes, once, at boot. The array is the macro's, not
// ours to shape.
#[allow(clippy::large_stack_arrays)]
pub(crate) fn embed() {
    qtbridge::include_bytes_qml!("qml", "taffle");
}
