// One book in the queue: what it is called, what it holds, and where it is — waiting, converting,
// or what it came to. Every line is one of the row's roles, handed over by the queue, so a book
// that moves on redraws its own row and nothing else.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Taffle

ItemDelegate {
    id: row

    // What a click on the row is answered by, and where in the queue this row sits: the view hands
    // the number over, and App takes the row by it.
    required property App app
    required property int index

    // What the book is called, what it holds, what it is doing, how far it is and what it came to.
    required property string title
    required property string meta
    required property string state_name
    required property string result
    required property real progress
    // Whatever is worth saying about a book that converted — a cover that could not be written, a
    // piece that never began. A line of its own rather than part of the result, because it is a
    // warning about a book that converted.
    required property string note

    // A book that has not run is a book to edit again; one that has is a result to read. The queue
    // does not move under a running batch either, so neither does anything on a row.
    readonly property bool waiting: row.state_name === "ready" && !row.app.converting

    // What a book came to, in the three colours it can come to it in. The palette names no colour
    // for a conversion that went wrong, so these are named here: converted, did not convert, and
    // the amber of a book somebody stopped — which is the colour of the cover note as well,
    // because neither of those two is a failure.
    readonly property color convertedColor: "#2e7d32"
    readonly property color failedColor: "#c62828"
    readonly property color warningColor: "#b26a00"

    // A row that cannot be opened does not light up under the pointer as though it could.
    hoverEnabled: row.waiting
    onClicked: if (row.waiting)
        row.app.reopenRow(row.index)

    contentItem: ColumnLayout {
        spacing: 2

        RowLayout {
            Layout.fillWidth: true
            spacing: 4

            Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                font.bold: true
                text: row.title
            }
            ToolButton {
                // A glyph rather than a word, and the same one in every language.
                text: "✕"
                visible: row.waiting
                onClicked: row.app.removeRow(row.index)
            }
        }

        Label {
            Layout.fillWidth: true
            elide: Text.ElideRight
            // What the book holds is read after what it is called, and stands behind the title
            // rather than beside it.
            opacity: 0.7
            text: row.meta
        }

        ProgressBar {
            Layout.fillWidth: true
            // Only a book that is running has anything to count: a book that has converted counts
            // nothing at all, and says what it wrote instead.
            visible: row.state_name === "converting"
            // A book that states no length has nothing to count against, and shows a stripe rather
            // than a percent nobody could stand behind.
            indeterminate: row.progress < 0
            value: row.progress
        }

        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            visible: row.result !== ""
            text: row.result
            color: {
                switch (row.state_name) {
                case "done":
                    return row.convertedColor;
                case "failed":
                    return row.failedColor;
                case "cancelled":
                    return row.warningColor;
                // A running book says how much audio is in, which is no verdict on anything.
                default:
                    return palette.text;
                }
            }
        }

        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            // A cover is a file beside the book and never the book itself, so a cover that could
            // not be written, or a piece that never began, is a note on a book that converted:
            // amber, and apart from the green line above saying what the conversion came to.
            visible: row.note !== ""
            text: row.note
            color: row.warningColor
        }
    }
}
