import QtQuick

// Contents, pages and highlights. Only the open tab exists.
Rectangle {
    id: side
    property var outline: []
    property var marks: null
    readonly property bool pdf: ui.kind === "pdf"

    radius: 18
    color: pal.card

    Segmented {
        id: tabs
        visible: side.pdf
        x: 8
        y: 8
        height: 30
        raised: true
        model: [{ label: "Contents", value: "contents" }, { label: "Pages", value: "pages" }, { label: "Highlights", value: "marks" }]
        value: ui.tab
        onPicked: v => app.run("tab", v)
    }
    Label {
        visible: !side.pdf
        x: 18
        y: 14
        text: "Contents"
        color: pal.muted
        font.pixelSize: 12
    }
    Loader {
        anchors { fill: parent; topMargin: 46; leftMargin: 8; rightMargin: 8; bottomMargin: 8 }
        sourceComponent: ui.tab === "pages" ? pages : ui.tab === "marks" ? marks : contents
    }

    component Note: Label {
        anchors { left: parent.left; right: parent.right; margins: 10 }
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        color: pal.muted
        font.pixelSize: 12
        lineHeight: 1.25
    }

    Component {
        id: contents
        ListView {
            id: list
            model: side.outline
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            currentIndex: ui.section ?? -1
            highlightFollowsCurrentItem: false
            onCurrentIndexChanged: if (currentIndex >= 0 && !hover.hovered) positionViewAtIndex(currentIndex, ListView.Contain)
            HoverHandler { id: hover }
            Bar { view: list }
            Note {
                visible: list.count === 0
                text: side.pdf ? "This PDF has no table of contents." : "This page has no headings."
            }
            delegate: Rectangle {
                id: row
                required property var modelData
                required property int index
                readonly property bool here: ListView.isCurrentItem
                width: list.width
                height: 30
                radius: 10
                color: here ? pal.current : area.containsMouse ? pal.hover : "transparent"
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: app.run("outline-go", row.index)
                    onContainsMouseChanged: {
                        if (containsMouse && title.truncated)
                            Window.window.showTip(row, row.modelData.t, "");
                        else
                            Window.window.hideTip();
                    }
                }
                Item {
                    id: fold
                    x: 2 + Math.min(row.modelData.d, 6) * 12
                    width: 20
                    height: parent.height
                    visible: row.modelData.kids
                    Icon {
                        anchors.centerIn: parent
                        name: "down"
                        size: 13
                        color: foldArea.containsMouse ? pal.bright : pal.muted
                        rotation: row.modelData.open ? 0 : -90
                    }
                    MouseArea { id: foldArea; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("outline-fold", row.index) }
                }
                Label {
                    id: title
                    anchors { left: parent.left; leftMargin: fold.x + 21; right: num.left; rightMargin: 6; verticalCenter: parent.verticalCenter }
                    text: row.modelData.t
                    color: row.here ? pal.bright : pal.fg
                    font.weight: row.here || row.modelData.d === 0 && row.modelData.kids ? Font.Medium : Font.Normal
                }
                Label {
                    id: num
                    anchors { right: parent.right; rightMargin: 10; verticalCenter: parent.verticalCenter }
                    text: row.modelData.p
                    color: pal.muted
                    font.pixelSize: 11
                }
            }
        }
    }

    Component {
        id: pages
        GridView {
            id: grid
            readonly property int thumb: Math.floor(cellWidth - 14)
            model: ui.pages
            clip: true
            cellWidth: Math.floor(width / 2)
            cellHeight: Math.round(thumb / Math.max(0.3, ui.ratio)) + 30
            boundsBehavior: Flickable.StopAtBounds
            cacheBuffer: 0
            currentIndex: ui.page
            highlightFollowsCurrentItem: false
            onCurrentIndexChanged: if (!hover.hovered) positionViewAtIndex(currentIndex, GridView.Contain)
            Component.onCompleted: positionViewAtIndex(ui.page, GridView.Center)
            HoverHandler { id: hover }
            Bar { view: grid }
            delegate: Item {
                id: cell
                required property int index
                readonly property bool here: GridView.isCurrentItem
                width: grid.cellWidth
                height: grid.cellHeight
                Rectangle {
                    id: sheet
                    x: 7
                    y: 5
                    width: grid.thumb
                    height: grid.cellHeight - 30
                    radius: 4
                    color: ui.night ? pal.ground : "white"
                    opacity: picture.status === Image.Ready ? 1 : 0.25
                    Image {
                        id: picture
                        anchors.fill: parent
                        asynchronous: true
                        cache: false
                        fillMode: Image.PreserveAspectFit
                        sourceSize.width: Math.round(grid.thumb * Screen.devicePixelRatio)
                        source: "image://thumb/page/" + ui.thumbs + "/" + cell.index
                    }
                }
                Rectangle {
                    anchors { fill: sheet; margins: -3 }
                    radius: 6
                    color: "transparent"
                    border { width: 2; color: cell.here ? pal.accent : area.containsMouse ? pal.faint : "transparent" }
                }
                Label {
                    anchors { top: sheet.bottom; topMargin: 6; horizontalCenter: sheet.horizontalCenter }
                    text: cell.index + 1
                    font.pixelSize: 11
                    color: cell.here ? pal.bright : pal.muted
                }
                MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("show-page", cell.index) }
            }
        }
    }

    Component {
        id: marks
        ListView {
            id: list
            model: side.marks ?? []
            clip: true
            spacing: 2
            boundsBehavior: Flickable.StopAtBounds
            Bar { view: list }
            Note {
                visible: list.count === 0
                text: side.marks ? "No highlights yet. Select some text and pick a color." : "Looking for highlights…"
            }
            delegate: Rectangle {
                id: row
                required property var modelData
                required property int index
                width: list.width
                height: words.height + 18
                radius: 10
                color: area.containsMouse ? pal.hover : "transparent"
                Rectangle { x: 8; y: 9; width: 4; height: parent.height - 18; radius: 2; color: row.modelData.c }
                Label {
                    id: words
                    anchors { left: parent.left; leftMargin: 20; right: num.left; rightMargin: 8 }
                    y: 9
                    wrapMode: Text.Wrap
                    maximumLineCount: 3
                    font.pixelSize: 12
                    lineHeight: 1.15
                    text: row.modelData.t
                }
                Label {
                    id: num
                    anchors { right: parent.right; rightMargin: 10; top: words.top }
                    text: row.modelData.p
                    color: pal.muted
                    font.pixelSize: 11
                }
                MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("mark-go", row.index) }
            }
        }
    }
}
