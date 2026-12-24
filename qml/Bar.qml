import QtQuick

// A thin scroll bar for lists: shows how far along `view` is.
Rectangle {
    required property Flickable view
    readonly property real share: view.visibleArea.heightRatio

    parent: view
    x: view.width - width - 1
    y: view.visibleArea.yPosition * view.height
    width: 4
    height: Math.max(24, share * view.height)
    radius: 2
    color: pal.faint
    opacity: share < 1 && view.moving ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 200 } }
}
