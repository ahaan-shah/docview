import QtQuick

// A line of editable text with a hint.
TextInput {
    id: input
    property string hint

    color: pal.bright
    font.pixelSize: 14
    selectionColor: pal.accent
    selectedTextColor: pal.ground
    selectByMouse: true
    clip: true
    verticalAlignment: TextInput.AlignVCenter
    cursorDelegate: Rectangle {
        width: 1.5
        radius: 1
        color: pal.accent
        visible: input.cursorVisible
    }
    Label {
        anchors.fill: parent
        visible: !input.text
        text: input.hint
        color: pal.muted
        font.pixelSize: input.font.pixelSize
        horizontalAlignment: input.horizontalAlignment
    }
    HoverHandler { cursorShape: Qt.IBeamCursor }
}
