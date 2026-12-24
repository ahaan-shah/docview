import QtQuick

// Rounds off the corners of whatever is under it, by covering them with the color around.
Item {
    id: corners
    property int radius: 18
    property color color
    anchors.fill: parent

    component Corner: Image {
        width: corners.radius
        height: corners.radius
        sourceSize.width: Math.round(corners.radius * Screen.devicePixelRatio)
        source: "image://icon/corner/" + corners.color.toString().slice(-6)
    }
    Corner {}
    Corner { anchors.right: parent.right; rotation: 90 }
    Corner { anchors { right: parent.right; bottom: parent.bottom } rotation: 180 }
    Corner { anchors.bottom: parent.bottom; rotation: 270 }
}
