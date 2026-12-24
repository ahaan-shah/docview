import QtQuick

// The box a dialog sits in. `fill(data)` gives it its content; Modal.qml sets the largest size.
FocusScope {
    id: panel
    property int maxWidth: 400
    property int maxHeight: 400
    default property alias content: box.data

    Rectangle {
        id: box
        anchors.fill: parent
        radius: 18
        color: pal.pop
        border { width: 1; color: pal.edge }
        // Clicks inside do not close the dialog.
        MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons }
    }
}
