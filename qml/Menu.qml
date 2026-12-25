import QtQuick

Panel {
    id: menu
    property var rows: []
    property int at: -1
    width: 268
    height: Math.min(col.height + 16, maxHeight - 40)

    function fill(d) {
        rows = d.rows;
        at = -1;
    }
    Keys.onPressed: e => {
        if (e.key === Qt.Key_Down || e.key === Qt.Key_Up) {
            const n = rows.length;
            at = e.key === Qt.Key_Down ? (at + 1) % n : (at - 1 + n) % n;
        } else if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && at >= 0) {
            pick(rows[at].id);
        } else {
            return;
        }
        e.accepted = true;
    }
    function pick(id) {
        app.run("modal-close");
        app.run(id);
    }

    Flickable {
        anchors { fill: parent; margins: 8 }
        contentHeight: col.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Column {
            id: col
            width: parent.width
            Repeater {
                model: menu.rows
                Item {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property int gap: modelData.gap ? 11 : 0
                    width: col.width
                    height: 34 + gap
                    Rectangle { visible: row.gap > 0; x: 10; y: 5; width: parent.width - 20; height: 1; color: pal.edge }
                    Rectangle {
                        y: row.gap
                        width: parent.width
                        height: 34
                        radius: 11
                        color: menu.at === row.index ? pal.popHover : "transparent"
                        Icon { x: 11; anchors.verticalCenter: parent.verticalCenter; name: row.modelData.icon; size: 16; color: pal.muted }
                        Label { x: 38; anchors.verticalCenter: parent.verticalCenter; width: parent.width - 48 - key.width; text: row.modelData.label }
                        Icon { anchors { right: key.left; rightMargin: 8; verticalCenter: parent.verticalCenter } visible: row.modelData.on; name: "check"; size: 15; color: pal.accent }
                        Label { id: key; anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter } text: row.modelData.key; font.pixelSize: 11; color: pal.muted }
                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            // The next row is entered before this one is left.
                            onContainsMouseChanged: {
                                if (containsMouse)
                                    menu.at = row.index;
                                else if (menu.at === row.index)
                                    menu.at = -1;
                            }
                            onClicked: menu.pick(row.modelData.id)
                        }
                    }
                }
            }
        }
    }
}
