// The one window: the queue of books over the book being edited, the options panel beside them,
// and what a batch is started and stopped with underneath. Nothing is decided here — every control
// calls into App, and every row reads back off the two lists App keeps up to date.
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import Taffle

ApplicationWindow {
    id: window
    title: qsTr("Taffle")
    width: 900
    // The queue, the book being edited and the options are all shown at once, and this is the size
    // at which each of them still holds a path somebody can read; narrower than this, all three are
    // ellipsis.
    minimumWidth: 900
    // The options are a column that does not scroll, so the window is never shorter than that
    // column and what stands under it: the margins, the row of buttons and the gap over it. An
    // option added to the panel lengthens the column and with it the window, rather than pushing
    // the options under it out of sight. 560 is the floor the queue and the file list still read
    // well at where the options need less. There is no height of its own: a window shorter than
    // its minimum is grown to it, so this is also the height it opens at — and a window somebody
    // made taller stays the height they made it.
    minimumHeight: Math.max(560, options.implicitHeight + actions.implicitHeight
                                 + 2 * content.anchors.margins + content.spacing)
    visible: true

    // The objects every control calls into and every row is read off, handed over by the process
    // that opened the window rather than made here: App, the files of the book being edited, the
    // queue, and whether this run is the self-test. Held as properties of the window, so that a
    // delegate taking one as a property of its own can be handed it by name without naming itself.
    required property App app
    required property FileList files
    required property Queue queue
    required property bool smokeMode

    // An empty window instantiates none of what a batch shows — no row, no bar, no line saying
    // what a book came to — so a smoke run of one would boot half the chrome and call it proof.
    // The drill puts a finished batch behind the window, and the run quits on the first frame
    // drawn once it is there (see below), so that frame has drawn the whole of it. The queue is
    // then left at its end: a view creates only the rows it is showing, the drill queues one book
    // for every way a batch can leave one, and three of those rows stand taller than the third of
    // the window the queue keeps — so the last of them, the book that was stopped, is drawn only
    // from there. The rows arrive on the queue's own turn of the event loop rather than with the
    // drill, so the queue is put at its end where they land (see the queue below).
    //
    // Before any of that, the window says it was built, in every run: a root component that fails
    // to load never gets here, and Qt Bridge ends that run with the code of a clean exit, so this
    // call is the only thing that tells the process its window came up.
    Component.onCompleted: {
        window.app.windowLoaded()
        if (window.smokeMode)
            window.app.smokeDrill()
    }

    // Whether the drill's rows have reached both lists — set once App says so, in a smoke run
    // alone.
    property bool drillLanded: false
    // Whether the smoke run has said how it ends. Qt.exit ends the loop on a turn of its own, and
    // a frame drawn before that turn would otherwise say it a second time.
    property bool smokeAnswered: false

    // The drill's rows reach the lists on turns of the event loop of their own, and App says the
    // drill has landed on a turn it posts behind them, which the event loop runs in the order they
    // were posted. Where the first frame falls among those turns is the platform's to decide, not
    // the window's: offscreen has drawn it after the rows were in, and Cocoa — which draws when
    // AppKit puts the window on screen rather than from a turn posted behind ours — has drawn it
    // before either list held a single row. So the first frame is no proof of the rows, and the
    // run does not quit on it. A frame is asked for once the rows are in, since a platform that
    // had already drawn everything the lists set off would otherwise have nothing left to draw.
    Connections {
        target: window.app
        enabled: window.smokeMode

        function onDrillLanded() {
            window.drillLanded = true
            window.update()
        }
    }

    // The smoke run leaves on the window's own frames rather than after a wall-clock interval,
    // which would only ever be a guess at how slowly the slowest machine boots. afterAnimating is
    // emitted on the GUI thread (the other scene graph signals are not) every time the render loop
    // is about to draw a frame, so the first one after the drill landed is the observable proof
    // that the whole tree was instantiated, the window came up, and what the drill put in it is
    // there to be drawn. The run then says whether that frame drew it: the drill's three books in
    // the queue and the one file in the book being edited, or a failed run where either list is
    // not what the drill left it. A failed run says what the frame held, since an exit code alone
    // cannot tell a list that never filled from one that filled wrong.
    onAfterAnimating: {
        if (!window.smokeMode || !window.drillLanded || window.smokeAnswered)
            return
        window.smokeAnswered = true
        const drawn = queue.count === 3 && fileList.count === 1
        if (!drawn)
            console.error("smoke: the first frame after the drill drew " + queue.count
                          + " queued books and " + fileList.count
                          + " files, where the drill leaves 3 and 1")
        Qt.exit(drawn ? 0 : 1)
    }

    // What a file dialog and a drop hand over is a URL, and every call into App takes a plain
    // filesystem path; QML has no call of its own that turns the one into the other. This is the
    // only place in the window that does it, so the dialogs and the panel beside them all hand
    // their URLs here. Only a "file://" URL names something this machine can open, so anything
    // else — a browser's http:// drop, a trash:// entry — has no path at all and comes back empty
    // for the caller to leave out. What is left is unescaped: a URL with no host is its own path
    // ("file:///tmp/a.mp3" is "/tmp/a.mp3"), a URL with a host keeps it as a UNC path
    // ("file://box/share/a.mp3" is "//box/share/a.mp3"), and the leading slash only a path without
    // a drive letter keeps is dropped ("file:///C:/a.mp3" is "C:/a.mp3").
    function localPath(url) {
        const text = url.toString()
        if (!text.startsWith("file://"))
            return ""
        // Whether a third slash follows the two is what says the URL names no host, and the
        // unescaping comes after that reading so an escaped slash in a name cannot pose as one.
        const rest = text.substring("file://".length)
        const path = decodeURIComponent(rest.startsWith("/") ? rest : "//" + rest)
        return /^\/[A-Za-z]:/.test(path) ? path.substring(1) : path
    }

    // What addFiles reads: the plain paths, in the order they were handed over. A URL that names
    // no local file is left out rather than passed on as if it were a path, so a drop that carries
    // nothing openable adds nothing.
    function localPaths(urls) {
        let paths = []
        for (let at = 0; at < urls.length; ++at) {
            const path = window.localPath(urls[at])
            if (path !== "")
                paths.push(path)
        }
        return paths
    }

    FileDialog {
        id: addDialog
        title: qsTr("Add audio files")
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Audio files") + " (*.m4b *.m4a *.mp3 *.opus *.ogg *.flac *.wav)"]
        onAccepted: window.app.addFiles(window.localPaths(addDialog.selectedFiles))
    }

    ColumnLayout {
        id: content
        anchors.fill: parent
        anchors.margins: 12
        spacing: 12

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 6

                Frame {
                    id: queueFrame
                    // A queue nobody has put a book in is not a queue, and the book being edited
                    // has the whole column to itself.
                    visible: window.app.bookCount > 0
                    Layout.fillWidth: true
                    // The queue grows with what is in it and stops at a third of the window: the
                    // book being edited keeps the rest of the column, however long the batch gets.
                    Layout.preferredHeight: Math.min(queue.contentHeight + queueFrame.topPadding
                                                     + queueFrame.bottomPadding, window.height / 3)

                    ListView {
                        id: queue
                        anchors.fill: parent
                        clip: true
                        spacing: 4
                        // Each row is a book of the queue, and says what its roles say: a book
                        // that moves on redraws its own row and no other.
                        model: window.queue
                        delegate: BookRow {
                            app: window.app
                            width: queue.width
                        }
                        // See the drill above: the self-test's rows are drawn from the end.
                        onCountChanged: if (window.smokeMode)
                            queue.positionViewAtEnd()

                        ScrollBar.vertical: ScrollBar {}
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 6
                    // A running batch converts the queue as it stood when it was started, so
                    // nothing about the book being edited is touched while one runs.
                    enabled: !window.app.converting

                    Label {
                        text: qsTr("New audiobook")
                        font.bold: true
                    }

                    Frame {
                        Layout.fillWidth: true
                        Layout.fillHeight: true

                        // Files dropped in from outside. It lies under the list so that a row's own
                        // target is what an internal drag lands on; the keys tell the two kinds of
                        // drag apart in any case, and neither ever sees the other's.
                        DropArea {
                            anchors.fill: parent
                            keys: ["text/uri-list"]
                            onDropped: drop => {
                                if (drop.hasUrls)
                                    window.app.addFiles(window.localPaths(drop.urls))
                            }
                        }

                        ListView {
                            id: fileList
                            anchors.fill: parent
                            clip: true
                            model: window.files

                            ScrollBar.vertical: ScrollBar {}

                            // The inputs play in the order they are listed and each of them begins
                            // a chapter, so dragging a row is editing the book rather than tidying
                            // a view. The move commits on the drop and not while the row is held:
                            // a move rewrites the rows it steps over, and rewriting them
                            // mid-gesture would rebind the very row being dragged.
                            delegate: Item {
                                id: row
                                width: fileList.width
                                height: content.height
                                required property int index
                                required property string path

                                Rectangle {
                                    id: content
                                    width: row.width
                                    height: label.implicitHeight + 8
                                    color: dropTarget.containsDrag ? palette.midlight : (row.ListView.isCurrentItem ? palette.highlight : "transparent")

                                    Label {
                                        id: label
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.leftMargin: 6
                                        anchors.rightMargin: 6
                                        anchors.verticalCenter: parent.verticalCenter
                                        elide: Text.ElideMiddle
                                        color: row.ListView.isCurrentItem ? palette.highlightedText : palette.text
                                        text: row.path
                                    }

                                    Drag.active: dragArea.drag.active
                                    Drag.source: row
                                    Drag.keys: ["taffle-file-row"]
                                    Drag.hotSpot.y: content.height / 2
                                    states: State {
                                        when: dragArea.drag.active
                                        ParentChange {
                                            target: content
                                            parent: fileList
                                        }
                                    }

                                    MouseArea {
                                        id: dragArea
                                        anchors.fill: parent
                                        drag.target: content
                                        drag.axis: Drag.YAxis
                                        onReleased: content.Drag.drop()
                                        onClicked: fileList.currentIndex = row.index
                                    }
                                }

                                DropArea {
                                    id: dropTarget
                                    anchors.fill: parent
                                    keys: ["taffle-file-row"]
                                    // The move takes the selection with it: App answers
                                    // with where the picked row ended up, so Remove stays aimed at
                                    // the file it was aimed at before the drag.
                                    onDropped: drop => {
                                        fileList.currentIndex = window.app.moveFile(drop.source.index, row.index, fileList.currentIndex)
                                    }
                                }
                            }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        Button {
                            text: qsTr("Add files…")
                            onClicked: addDialog.open()
                        }
                        Button {
                            text: qsTr("Remove")
                            // An empty list has no current row, and no row is nothing to remove.
                            enabled: fileList.currentIndex >= 0
                            onClicked: window.app.removeFile(fileList.currentIndex)
                        }
                        Item {
                            Layout.fillWidth: true
                        }
                    }

                    Button {
                        Layout.fillWidth: true
                        text: qsTr("＋ Add audiobook to batch")
                        // A book that is no conversion stays where it is and the panel says why.
                        onClicked: window.app.addToBatch()
                    }
                }
            }

            OptionsPanel {
                id: options
                app: window.app
                onOutputPicked: file => window.app.output = window.localPath(file)
                Layout.fillHeight: true
                // A third of the window, and no more: a layout inside a layout would otherwise be
                // handed every pixel the column beside it does not ask for, and the queue and the
                // file list — which are what show whole paths — need those.
                Layout.fillWidth: false
                Layout.preferredWidth: window.width / 3
                // See the editing area above: the options are the book's, and a running batch
                // converts what it was given.
                enabled: !window.app.converting
            }
        }

        RowLayout {
            id: actions
            Layout.fillWidth: true
            spacing: 8

            Item {
                Layout.fillWidth: true
            }
            Button {
                text: qsTr("Clear")
                // The queue does not move under a running batch, so it is not emptied under one.
                enabled: !window.app.converting
                onClicked: window.app.clearAll()
            }
            Button {
                text: window.app.converting ? qsTr("Cancel") : qsTr("Convert")
                highlighted: true
                // A window holding no book at all has nothing to convert and nothing to stop, so
                // there is nothing for this button to do; a batch that is running always has.
                enabled: window.app.converting || window.app.bookCount > 0 || window.app.fileCount > 0
                onClicked: {
                    // Whether a batch started is what this button and the rows under it then show;
                    // a refusal that has anything to say says it in the panel.
                    if (window.app.converting)
                        window.app.cancel()
                    else
                        window.app.convert()
                }
            }
        }
    }
}
