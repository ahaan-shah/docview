import QtQuick
import Docview

Window {
    id: win
    width: 1100
    height: 740
    minimumWidth: 240
    minimumHeight: 160
    flags: Qt.Window | Qt.FramelessWindowHint
    color: pal.ground
    title: ui.title

    // Focus mode and presentations: the document alone, edge to edge.
    readonly property int gap: ui.bare ? 0 : 10
    readonly property Item web: webLoader.item

    // ---- document

    Rectangle {
        id: card
        anchors {
            fill: parent
            margins: win.gap
            topMargin: ui.bar ? win.gap + top.height + 8 : win.gap
            leftMargin: ui.side ? side.width + win.gap + 8 : win.gap
        }
        radius: ui.bare ? 0 : 18
        color: pal.card

        PageView {
            id: page
            anchors.fill: parent
            visible: ui.kind === "pdf"
            clip: true
        }
        Loader {
            id: webLoader
            anchors.fill: parent
            active: ui.kind === "html"
            source: "Web.qml"
        }
        Loader {
            id: homeLoader
            anchors.fill: parent
            active: ui.kind === ""
            focus: true
            sourceComponent: Home { focus: true; recents: win.recents }
        }
        Loader {
            anchors.fill: parent
            active: !ui.bare && ui.kind !== ""
            sourceComponent: Corners { radius: card.radius; color: pal.ground }
        }
        ScrollThumb {
            view: page
            visible: page.visible && page.share < 1
            anchors { right: parent.right; top: parent.top; bottom: parent.bottom; topMargin: card.radius; bottomMargin: card.radius }
        }
        Loader {
            active: ui.pop
            anchors.fill: parent
            sourceComponent: Item { SelectionBar {} }
        }
        Loader {
            id: find
            active: ui.find
            anchors { right: parent.right; top: parent.top; margins: 12 }
            sourceComponent: Item {
                width: Math.min(380, card.width - 24)
                height: 40
                property alias bar: findBar
                FindBar { id: findBar; parent: find.item }
            }
        }

        // Where the link under the pointer goes.
        Rectangle {
            readonly property string to: ui.hover || (win.web ? win.web.hover : "")
            visible: to !== ""
            anchors { left: parent.left; bottom: parent.bottom; margins: 10 }
            width: Math.min(link.implicitWidth + 24, parent.width * 0.7)
            height: 26
            radius: 13
            color: pal.pop
            border { width: 1; color: pal.edge }
            Label { id: link; anchors { fill: parent; leftMargin: 12; rightMargin: 12 } text: parent.to; font.pixelSize: 12; elide: Text.ElideMiddle }
        }
    }

    // ---- around it

    TopBar {
        id: top
        visible: ui.bar
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: win.gap }
    }
    Loader {
        id: side
        active: ui.side
        width: 244
        anchors { left: parent.left; top: card.top; bottom: card.bottom; leftMargin: win.gap }
        sourceComponent: Sidebar { outline: win.outline; marks: win.marks }
    }

    DropArea {
        id: drop
        anchors.fill: parent
        onEntered: d => { if (!d.hasUrls) d.accepted = false; }
        onDropped: d => app.run("open-path", decodeURIComponent(d.urls[0].toString().replace(/^file:\/\//, "")))
        Rectangle {
            anchors { fill: parent; margins: 6 }
            visible: drop.containsDrag
            radius: 22
            color: "transparent"
            border { width: 2; color: pal.accent }
        }
    }

    Modal { id: modal; anchors.fill: parent }

    // ---- toast and tooltip

    Rectangle {
        id: toast
        anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 34 }
        width: Math.min(toastText.implicitWidth + 36, win.width - 40)
        height: toastText.height + 18
        radius: Math.min(height / 2, 18)
        color: pal.pop
        border { width: 1; color: pal.edge }
        opacity: toastTimer.running ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 150 } }
        Label {
            id: toastText
            anchors.centerIn: parent
            width: Math.min(implicitWidth, win.width - 76)
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: pal.bright
        }
        Timer { id: toastTimer; interval: Math.max(1800, toastText.text.length * 55) }
    }

    property Item tipFor: null
    function showTip(item, text, key) {
        tipFor = item;
        tipText.text = text;
        tipKey.text = key;
        tipDelay.restart();
    }
    function hideTip() {
        tipDelay.stop();
        tip.visible = false;
    }
    Timer {
        id: tipDelay
        interval: 550
        onTriggered: {
            if (!win.tipFor)
                return;
            const p = win.tipFor.mapToItem(null, win.tipFor.width / 2, win.tipFor.height + 6);
            tip.x = Math.max(6, Math.min(win.width - tip.width - 6, p.x - tip.width / 2));
            tip.y = p.y + tip.height > win.height ? p.y - win.tipFor.height - tip.height - 12 : p.y;
            tip.visible = true;
        }
    }
    Rectangle {
        id: tip
        visible: false
        width: Math.min(tipRow.width + 20, win.width - 12)
        height: 26
        radius: 13
        color: pal.pop
        border { width: 1; color: pal.edge }
        Row {
            id: tipRow
            anchors.centerIn: parent
            spacing: 8
            Label { id: tipText; font.pixelSize: 12; width: Math.min(implicitWidth, win.width - 80) }
            Label { id: tipKey; font.pixelSize: 12; color: pal.muted; visible: text }
        }
    }

    // ---- what Rust sends

    property var recents: []
    property var outline: []
    property var marks: null

    Connections {
        target: ui
        function onValueChanged(key) {
            if (key === "kind" || key === "thumbs" && ui.kind === "")
                win.marks = null;
        }
    }
    Connections {
        target: app
        function onSent(name, data) {
            switch (name) {
            case "recents": win.recents = data; break;
            case "outline": win.outline = data; break;
            case "marks": win.marks = data; break;
            case "toast": toastText.text = data.text; toastTimer.restart(); break;
            case "web": if (win.web) win.web.exec(data); break;
            case "find-text": if (find.item) find.item.bar.open(data.text); break;
            case "modal": case "picker": case "settings": modal.show(name, data); break;
            case "focus":
                if (data.what === "find" && find.item)
                    find.item.bar.open();
                else if (data.what === "page")
                    top.focusPage();
                else
                    (ui.kind === "pdf" ? page : win.web ?? homeLoader.item ?? page).forceActiveFocus();
                break;
            }
        }
    }
}
