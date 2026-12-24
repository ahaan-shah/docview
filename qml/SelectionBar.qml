import QtQuick

// Beside a selection or a clicked highlight: colors, copy, remove.
Rectangle {
    id: bar
    readonly property bool mark: ui.popColor !== ""
    readonly property bool above: ui.popTop > height + 14

    x: Math.round(Math.max(8, Math.min(parent.width - width - 8, ui.popX - width / 2)))
    y: Math.round(above ? ui.popTop - height - 8 : Math.min(parent.height - height - 8, ui.popBottom + 8))
    width: row.width + 16
    height: 38
    radius: 19
    color: pal.pop
    border { width: 1; color: pal.edge }
    // Clicks between the buttons stay here.
    MouseArea { anchors.fill: parent }

    Row {
        id: row
        x: 8
        height: parent.height
        Repeater {
            model: pal.swatches
            Item {
                id: swatch
                required property var modelData
                readonly property bool on: bar.mark ? modelData.hex === ui.popColor : modelData.current
                width: 27
                height: parent.height
                Rectangle {
                    anchors.centerIn: parent
                    width: area.containsMouse ? 20 : 17
                    height: width
                    radius: width / 2
                    color: swatch.modelData.hex
                    Behavior on width { NumberAnimation { duration: 100 } }
                    Rectangle { anchors { fill: parent; margins: -3 } radius: width / 2; color: "transparent"; border { width: 1.5; color: pal.bright } visible: swatch.on }
                }
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: app.run("color", swatch.modelData.slot)
                }
            }
        }
        Rectangle { width: 1; height: 18; anchors.verticalCenter: parent.verticalCenter; color: pal.edge }
        Item { width: 3; height: 1 }
        IconBtn { visible: !bar.mark; anchors.verticalCenter: parent.verticalCenter; size: 30; glyph: 16; icon: "copy"; cmd: "copy" }
        IconBtn { visible: !bar.mark; anchors.verticalCenter: parent.verticalCenter; size: 30; glyph: 16; icon: "search"; cmd: "find" }
        IconBtn { visible: bar.mark; anchors.verticalCenter: parent.verticalCenter; size: 30; glyph: 16; icon: "trash"; cmd: "unhighlight" }
    }
}
