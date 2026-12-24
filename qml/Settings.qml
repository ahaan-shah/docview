import QtQuick

Panel {
    id: settings
    property var d: ({})
    width: Math.min(520, maxWidth)
    height: Math.min(col.height + 78, maxHeight)

    function fill(data, w, h) {
        maxWidth = w;
        maxHeight = h;
        d = data;
        first.forceActiveFocus();
    }
    function update(data) { d = data; }

    // A row lights up as a whole; Up and Down move between rows.
    component Row_: Rectangle {
        id: row
        property string label
        default property alias control: slot.data
        signal toggled
        signal step(int dir)
        width: col.width
        height: 42
        radius: 12
        activeFocusOnTab: true
        color: activeFocus ? pal.popHover : hover.hovered ? pal.popHover : "transparent"
        HoverHandler { id: hover }
        TapHandler { onTapped: { row.forceActiveFocus(); row.toggled(); } }
        Keys.onPressed: e => {
            if (e.key === Qt.Key_Down || e.key === Qt.Key_Up)
                (e.key === Qt.Key_Down ? nextItemInFocusChain(true) : nextItemInFocusChain(false)).forceActiveFocus();
            else if (e.key === Qt.Key_Space || e.key === Qt.Key_Return)
                toggled();
            else if (e.key === Qt.Key_Left || e.key === Qt.Key_Right)
                step(e.key === Qt.Key_Right ? 1 : -1);
            else
                return;
            e.accepted = true;
        }
        Label { x: 14; anchors.verticalCenter: parent.verticalCenter; text: row.label }
        Item { id: slot; anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter } width: childrenRect.width; height: childrenRect.height }
    }
    component Switch: Row_ {
        id: sw
        property string key
        readonly property bool on: settings.d[key] ?? false
        onToggled: app.run("set", key + "=" + !on)
        onStep: dir => app.run("set", key + "=" + (dir > 0))
        Rectangle {
            width: 38
            height: 22
            radius: 11
            color: sw.on ? pal.accent : pal.chosen
            Behavior on color { ColorAnimation { duration: 150 } }
            Rectangle {
                x: sw.on ? 19 : 3
                y: 3
                width: 16
                height: 16
                radius: 8
                color: sw.on ? pal.ground : pal.fg
                Behavior on x { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
            }
        }
    }
    component Choice: Row_ {
        id: ch
        property string key
        property var options: []
        onStep: dir => {
            const i = options.findIndex(o => o.value === settings.d[key]) + dir;
            if (options[i])
                app.run("set", key + "=" + options[i].value);
        }
        Segmented {
            height: 30
            raised: true
            model: ch.options
            value: settings.d[ch.key]
            onPicked: v => app.run("set", ch.key + "=" + v)
        }
    }

    Label { x: 24; y: 18; text: "Settings"; font.pixelSize: 15; font.weight: Font.Medium; color: pal.bright }
    Flickable {
        anchors { fill: parent; topMargin: 48; leftMargin: 10; rightMargin: 10; bottomMargin: 10 }
        contentHeight: col.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Column {
            id: col
            width: parent.width
            Switch { id: first; label: "Continuous scrolling"; key: "continuous" }
            Switch { label: "Two pages side by side"; key: "dual" }
            Switch { label: "Cover page on its own"; key: "cover" }
            Switch { label: "Night mode"; key: "night" }
            Switch { label: "Top bar"; key: "topbar" }
            Switch { label: "Continue where I left off"; key: "restore" }
            Choice { label: "Colors"; key: "mode"; options: [{ label: "System", value: "system" }, { label: "Light", value: "light" }, { label: "Dark", value: "dark" }] }
            Choice { label: "New documents open at"; key: "fit"; options: [{ label: "Fit width", value: "width" }, { label: "Fit page", value: "page" }, { label: "100%", value: "none" }] }
            Row_ {
                label: "Highlight color"
                onStep: dir => {
                    const s = pal.swatches, i = s.findIndex(x => x.current) + dir;
                    if (s[i])
                        app.run("set", "highlight=" + s[i].slot);
                }
                Row {
                    Repeater {
                        model: pal.swatches
                        Item {
                            id: dot
                            required property var modelData
                            width: 26
                            height: 26
                            Rectangle { anchors.centerIn: parent; width: 16; height: 16; radius: 8; color: dot.modelData.hex }
                            Rectangle { anchors.centerIn: parent; width: 23; height: 23; radius: 12; color: "transparent"; border { width: 1.5; color: pal.bright } visible: dot.modelData.current }
                            TapHandler { onTapped: app.run("set", "highlight=" + dot.modelData.slot) }
                        }
                    }
                }
            }
            Label { x: 14; height: 34; width: parent.width - 28; text: settings.d.note ?? ""; color: pal.muted; font.pixelSize: 12; elide: Text.ElideMiddle }
        }
    }
}
