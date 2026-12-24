import QtQuick

Panel {
    id: picker
    width: Math.min(580, maxWidth)
    height: 54 + (list.count ? Math.min(list.contentHeight, maxHeight * 0.72 - 60) + 8 : 40)

    // Labels line up, whether or not their row has an icon.
    property bool iconed: false

    function fill(d, w, h) {
        iconed = d.items.some(i => i.icon || i.dot);
        maxWidth = w;
        maxHeight = h;
        input.hint = d.hint;
        input.text = "";
        list.model = d.items;
        list.currentIndex = 0;
    }
    function update(items) {
        list.model = items;
        list.currentIndex = 0;
    }

    Icon { x: 18; y: 18; name: "search"; size: 17; color: pal.muted }
    Field {
        id: input
        focus: true
        anchors { left: parent.left; leftMargin: 46; right: parent.right; rightMargin: 18; top: parent.top }
        height: 52
        onTextEdited: app.run("picker-filter", text)
        onAccepted: list.count ? app.run("picker-pick", list.currentIndex) : app.run("picker-enter", text)
        Keys.onPressed: e => {
            const page = 8;
            const step = { [Qt.Key_Down]: 1, [Qt.Key_Up]: -1, [Qt.Key_PageDown]: page, [Qt.Key_PageUp]: -page, [Qt.Key_Tab]: 1, [Qt.Key_Backtab]: -1 }[e.key];
            if (!step)
                return;
            const n = list.count, i = list.currentIndex + step;
            list.currentIndex = Math.abs(step) === 1 ? (i + n) % Math.max(1, n) : Math.max(0, Math.min(n - 1, i));
            e.accepted = true;
        }
    }
    Label { visible: !list.count; x: 20; y: 56; text: "Nothing matches"; color: pal.muted }
    ListView {
        id: list
        anchors { fill: parent; topMargin: 52; leftMargin: 8; rightMargin: 8; bottomMargin: 8 }
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        highlightMoveDuration: 0
        Bar { view: list }
        delegate: Rectangle {
            id: row
            required property var modelData
            required property int index
            readonly property int inset: 12 + Math.min(modelData.depth, 8) * 16
            width: list.width
            height: 34
            radius: 11
            color: ListView.isCurrentItem ? pal.focusRow : "transparent"
            Icon {
                x: 12
                anchors.verticalCenter: parent.verticalCenter
                visible: row.modelData.icon !== ""
                name: row.modelData.icon
                size: 16
                color: pal.muted
            }
            Rectangle { x: 13; anchors.verticalCenter: parent.verticalCenter; visible: row.modelData.dot !== ""; width: 14; height: 14; radius: 7; color: row.modelData.dot || "transparent" }
            Label {
                anchors { left: parent.left; leftMargin: picker.iconed ? 40 : row.inset; right: hint.left; rightMargin: 14; verticalCenter: parent.verticalCenter }
                text: row.modelData.label
                elide: Text.ElideMiddle
                color: row.ListView.isCurrentItem ? pal.bright : pal.fg
            }
            Label {
                id: hint
                anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
                width: Math.min(implicitWidth, row.width * 0.45)
                text: row.modelData.hint
                color: pal.muted
                font.pixelSize: 12
            }
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                // Only a real move picks a row: the list scrolling under a still pointer does not.
                onPositionChanged: list.currentIndex = row.index
                onClicked: app.run("picker-pick", row.index)
            }
        }
    }
}
