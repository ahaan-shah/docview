import QtQuick

// The document's scroll bar: shows while scrolling, grows when the pointer is near.
MouseArea {
    id: area
    required property Item view
    readonly property real size: Math.max(32, view.share * height)
    readonly property bool wide: containsMouse || pressed

    width: 14
    hoverEnabled: true
    visible: view.share < 1
    preventStealing: true
    property real grab: 0
    function to(y) { view.jump(Math.max(0, Math.min(1, (y - grab) / (height - size)))); }
    onPressed: m => {
        const inside = m.y >= thumb.y && m.y <= thumb.y + size;
        grab = inside ? m.y - thumb.y : size / 2;
        to(m.y);
    }
    onPositionChanged: m => { if (pressed) to(m.y); }
    onWheel: w => w.accepted = false

    Connections {
        target: area.view
        function onScrolled() { rest.restart(); }
    }
    Timer { id: rest; interval: 900 }

    Rectangle {
        id: thumb
        anchors { right: parent.right; rightMargin: 3 }
        y: area.view.position * (area.height - area.size)
        width: area.wide ? 8 : 4
        height: area.size
        radius: width / 2
        color: area.pressed ? pal.muted : pal.faint
        opacity: area.wide || rest.running ? 0.9 : 0
        Behavior on width { NumberAnimation { duration: 120 } }
        Behavior on opacity { NumberAnimation { duration: 200 } }
    }
}
