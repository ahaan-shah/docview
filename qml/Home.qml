import QtQuick

// Without a document: what was read last.
FocusScope {
    id: home
    property var recents: []

    Column {
        anchors.centerIn: parent
        visible: home.recents.length === 0
        spacing: 14
        Icon { anchors.horizontalCenter: parent.horizontalCenter; name: "file"; size: 44; color: pal.faint }
        Label { anchors.horizontalCenter: parent.horizontalCenter; text: "Drop a PDF or web page here"; font.pixelSize: 15; color: pal.muted }
        Loader { anchors.horizontalCenter: parent.horizontalCenter; sourceComponent: openButton }
    }

    Component {
        id: openButton
        Rectangle {
            width: label.width + 34
            height: 32
            radius: 16
            color: area.containsMouse ? pal.chosen : pal.well
            Label { id: label; anchors.centerIn: parent; text: "Open file"; color: pal.bright }
            MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("open") }
        }
    }

    GridView {
        id: grid
        readonly property int columns: Math.max(1, Math.min(5, Math.floor((home.width - 48) / 178)))
        focus: true
        visible: count > 0
        anchors { top: parent.top; bottom: parent.bottom; horizontalCenter: parent.horizontalCenter }
        width: columns * cellWidth
        cellWidth: 178
        cellHeight: 256
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        cacheBuffer: 0
        keyNavigationEnabled: true
        model: home.recents
        currentIndex: 0
        Keys.onReturnPressed: open(currentIndex)
        Keys.onEnterPressed: open(currentIndex)
        function open(i) {
            if (home.recents[i])
                app.run("open-path", home.recents[i].path);
        }
        header: Item {
            width: grid.width
            height: 76
            Label { x: 10; y: 30; text: "Recent"; font.pixelSize: 20; font.weight: Font.Medium; color: pal.bright }
            Loader { anchors { right: parent.right; rightMargin: 10 } y: 26; sourceComponent: openButton }
        }
        Bar { view: grid }
        delegate: Rectangle {
            id: card
            required property var modelData
            required property int index
            readonly property bool here: GridView.isCurrentItem && grid.activeFocus
            width: 170
            height: 248
            x: 4
            radius: 14
            color: area.containsMouse ? pal.hover : here ? pal.well : "transparent"
            Behavior on color { ColorAnimation { duration: 150 } }

            Rectangle {
                id: cover
                anchors { top: parent.top; topMargin: 10; horizontalCenter: parent.horizontalCenter }
                width: 150
                height: 176
                radius: 8
                color: pal.well
                clip: true
                Icon {
                    anchors.centerIn: parent
                    visible: picture.status !== Image.Ready
                    name: card.modelData.html ? "web" : "file"
                    size: 34
                    color: pal.faint
                }
                Image {
                    id: picture
                    width: parent.width
                    height: parent.height
                    asynchronous: true
                    cache: false
                    fillMode: Image.PreserveAspectCrop
                    verticalAlignment: Image.AlignTop
                    sourceSize.width: Math.round(150 * Screen.devicePixelRatio)
                    source: card.modelData.html ? "" : "image://thumb/" + encodeURIComponent("cover/" + card.modelData.path)
                }
                Corners { radius: 8; color: card.color.a > 0.5 ? card.color : pal.card }
            }
            Label {
                id: name
                anchors { left: cover.left; right: cover.right; top: cover.bottom; topMargin: 10 }
                text: card.modelData.name
                color: pal.bright
                elide: Text.ElideMiddle
            }
            Label {
                anchors { left: cover.left; right: cover.right; top: name.bottom; topMargin: 4 }
                text: card.modelData.place || card.modelData.dir
                color: pal.muted
                font.pixelSize: 11
                elide: Text.ElideMiddle
            }
            MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("open-path", card.modelData.path) }
        }
    }
}
