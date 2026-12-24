import QtQuick

Item {
    id: bar
    readonly property bool pdf: ui.kind === "pdf"
    readonly property bool open: ui.kind !== ""
    height: 34

    function focusPage() {
        page.forceActiveFocus();
        page.selectAll();
    }

    DragHandler {
        target: null
        onActiveChanged: if (active) Window.window.startSystemMove()
    }

    Row {
        id: left
        spacing: 2
        anchors.verticalCenter: parent.verticalCenter
        IconBtn { visible: bar.open; icon: "sidebar"; cmd: "sidebar"; on: ui.side }
        IconBtn { visible: !bar.open; icon: "open"; cmd: "open" }
        IconBtn { visible: bar.open; icon: "back"; cmd: "back"; enabled: ui.back }
        IconBtn { visible: bar.open && ui.forward; icon: "forward"; cmd: "forward" }
    }

    // Where you are: folder and name, then the page.
    Rectangle {
        anchors { left: left.right; leftMargin: 8; right: right.left; rightMargin: 8 }
        height: parent.height
        radius: height / 2
        color: pal.card
        clip: true

        MouseArea {
            id: nameArea
            anchors { left: parent.left; right: spot.left; top: parent.top; bottom: parent.bottom }
            hoverEnabled: true
            onClicked: app.run(bar.open ? "open-recent" : "open")
        }
        TextMetrics { id: dirSize; font: dir.font; text: ui.dir + "  /  " }
        Label {
            id: dir
            visible: ui.dir !== "" && bar.width > 860
            anchors { left: parent.left; leftMargin: 16; verticalCenter: parent.verticalCenter }
            width: visible ? Math.min(Math.ceil(dirSize.advanceWidth) + 1, (spot.x - 40) * 0.45) : 0
            text: dirSize.text
            elide: Text.ElideMiddle
            color: pal.muted
        }
        Label {
            anchors { left: dir.right; leftMargin: dir.visible ? 0 : 16; right: spot.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
            text: bar.open ? ui.name : "Open a document"
            elide: Text.ElideMiddle
            color: !bar.open ? pal.muted : pal.bright
            font.weight: bar.open ? Font.Medium : Font.Normal
        }
        Row {
            id: spot
            anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
            spacing: 5
            Rectangle {
                visible: bar.pdf
                width: Math.max(26, page.contentWidth + 14)
                height: 24
                radius: 12
                color: page.activeFocus ? pal.ground : pageHover.hovered ? pal.well : "transparent"
                HoverHandler { id: pageHover }
                Field {
                    id: page
                    anchors.fill: parent
                    horizontalAlignment: TextInput.AlignHCenter
                    font.pixelSize: 13
                    text: ui.label
                    onAccepted: app.run("goto", text)
                    onActiveFocusChanged: activeFocus ? selectAll() : text = Qt.binding(() => ui.label)
                }
            }
            Label {
                anchors.verticalCenter: parent.verticalCenter
                visible: bar.pdf
                text: "/ " + ui.pages
                color: pal.muted
            }
            Label {
                visible: ui.kind === "html"
                text: ui.loading ? "Loading…" : ui.progress + "%"
                color: pal.muted
            }
        }
    }

    Row {
        id: right
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        spacing: 2
        IconBtn { visible: bar.open; icon: "search"; cmd: "find"; on: ui.find }
        Row {
            visible: bar.open && bar.width > 600
            IconBtn { icon: "zoom-out"; cmd: "zoom-out" }
            Rectangle {
                width: 46
                height: 26
                radius: 13
                anchors.verticalCenter: parent.verticalCenter
                color: zoomArea.containsMouse ? pal.well : "transparent"
                Label { anchors.centerIn: parent; text: ui.zoom; font.pixelSize: 12 }
                MouseArea { id: zoomArea; anchors.fill: parent; hoverEnabled: true; onClicked: app.run("zoom-pick") }
            }
            IconBtn { icon: "zoom-in"; cmd: "zoom-in" }
        }
        Segmented {
            visible: bar.pdf && bar.width > 740
            model: [{ icon: "fit-width", value: "width", cmd: "fit-width" }, { icon: "fit-page", value: "page", cmd: "fit-page" }]
            value: ui.fit
            onPicked: v => app.run("fit-" + v)
        }
        Item { visible: bar.pdf && bar.width > 740; width: 4; height: 1 }
        IconBtn { visible: bar.pdf && bar.width > 740; icon: "dual"; cmd: "dual"; on: ui.dual }
        IconBtn { visible: bar.open && bar.width > 480; icon: "night"; cmd: "night"; on: ui.night }
        IconBtn { icon: "menu"; cmd: "menu" }
    }
}
