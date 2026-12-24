import QtQuick

// A pill with a few choices; the chosen one sits under a round thumb that slides over.
// `model`: [{icon or label, value, cmd (its tooltip)}]
Rectangle {
    id: seg
    property var model: []
    property var value
    property int cell: 34
    property bool raised: false
    signal picked(var value)

    readonly property int index: model.findIndex(m => m.value === value)
    readonly property Item current: index >= 0 && cells.count > index ? cells.itemAt(index) : null

    implicitWidth: row.width + 4
    implicitHeight: 34
    radius: height / 2
    color: raised ? pal.ground : pal.card

    Rectangle {
        visible: seg.current
        x: 2 + (seg.current ? seg.current.x : 0)
        y: 2
        width: seg.current ? seg.current.width : 0
        height: seg.height - 4
        radius: height / 2
        color: pal.chosen
        Behavior on x { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on width { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
    }
    Row {
        id: row
        x: 2
        Repeater {
            id: cells
            model: seg.model
            Item {
                id: one
                required property var modelData
                required property int index
                readonly property bool on: index === seg.index
                width: modelData.icon ? seg.cell : text.implicitWidth + 22
                height: seg.height
                Icon {
                    anchors.centerIn: parent
                    visible: !!one.modelData.icon
                    name: one.modelData.icon ?? ""
                    color: one.on || area.containsMouse ? pal.bright : pal.fg
                }
                Label {
                    id: text
                    anchors.centerIn: parent
                    text: one.modelData.label ?? ""
                    font.pixelSize: 12
                    font.weight: one.on ? Font.Medium : Font.Normal
                    color: one.on || area.containsMouse ? pal.bright : pal.muted
                }
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: seg.picked(one.modelData.value)
                    onContainsMouseChanged: {
                        const t = tips[one.modelData.cmd ?? ""];
                        if (containsMouse && t)
                            Window.window.showTip(one, t.label, t.key);
                        else
                            Window.window.hideTip();
                    }
                }
            }
        }
    }
}
