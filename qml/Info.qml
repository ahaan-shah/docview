import QtQuick

Panel {
    id: info
    width: Math.min(480, maxWidth)
    height: Math.min(col.height + 70, maxHeight)
    property var rows: []

    function fill(d, w, h) {
        maxWidth = w;
        maxHeight = h;
        title.text = d.title;
        rows = d.rows;
    }
    Keys.onReturnPressed: app.run("modal-close")

    Label { id: title; x: 22; y: 18; font.pixelSize: 15; font.weight: Font.Medium; color: pal.bright }
    Flickable {
        id: flick
        anchors { fill: parent; topMargin: 50; leftMargin: 22; rightMargin: 22; bottomMargin: 16 }
        contentHeight: col.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Column {
            id: col
            width: parent.width
            Repeater {
                model: info.rows
                Item {
                    id: row
                    required property var modelData
                    width: col.width
                    height: value.height + 10
                    Label { width: 96; text: row.modelData[0]; color: pal.muted }
                    TextEdit {
                        id: value
                        x: 104
                        width: parent.width - 104
                        text: row.modelData[1]
                        readOnly: true
                        selectByMouse: true
                        wrapMode: Text.Wrap
                        color: pal.fg
                        selectionColor: pal.accent
                        selectedTextColor: pal.ground
                        font.pixelSize: 13
                    }
                }
            }
        }
    }
}
