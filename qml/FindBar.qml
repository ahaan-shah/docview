import QtQuick

// A pill that floats over the document's corner.
Rectangle {
    id: bar
    width: Math.min(380, parent.width - 24)
    height: 40
    radius: 20
    color: pal.pop
    border { width: 1; color: pal.edge }

    function open(text) {
        if (text !== undefined)
            input.text = text;
        input.forceActiveFocus();
        input.selectAll();
    }

    Icon { id: glass; x: 14; anchors.verticalCenter: parent.verticalCenter; name: "search"; size: 15; color: pal.muted }
    Field {
        id: input
        objectName: "find"
        anchors { left: glass.right; leftMargin: 9; right: count.left; rightMargin: 8; top: parent.top; bottom: parent.bottom }
        hint: "Find"
        font.pixelSize: 13
        onTextEdited: wait.restart()
        onAccepted: {
            // Enter right after typing searches at once; after that it goes to the next match.
            if (wait.running) {
                wait.stop();
                app.run("find-text", text);
            } else {
                app.run("find-next");
            }
        }
        Timer { id: wait; interval: 150; onTriggered: app.run("find-text", input.text) }
    }
    Label { id: count; anchors { right: buttons.left; rightMargin: 6; verticalCenter: parent.verticalCenter } text: ui.matches; color: pal.muted; font.pixelSize: 12 }
    Row {
        id: buttons
        anchors { right: parent.right; rightMargin: 6; verticalCenter: parent.verticalCenter }
        IconBtn { size: 28; glyph: 15; icon: "case"; tip: "Match case"; on: ui.findCase; onClicked: app.run("find-case") }
        IconBtn { size: 28; glyph: 15; icon: "up"; cmd: "find-prev" }
        IconBtn { size: 28; glyph: 15; icon: "down"; cmd: "find-next" }
        IconBtn { size: 28; glyph: 14; icon: "close"; tip: "Close"; onClicked: app.run("escape") }
    }
}
