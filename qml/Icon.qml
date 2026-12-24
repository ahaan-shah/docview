import QtQuick

// An icon from src/icons.rs in any color.
Image {
    property string name
    property color color: pal.fg
    property int size: 18

    width: size
    height: size
    sourceSize.width: Math.round(size * Screen.devicePixelRatio)
    source: name ? "image://icon/" + name + "/" + hex(color) : ""

    function hex(c) {
        const s = c.toString().slice(1);
        return s.length === 8 ? s : "ff" + s;
    }
}
