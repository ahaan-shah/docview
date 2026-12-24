import QtQuick

// A round, borderless button. `cmd` is the command it runs; its label and key are the tooltip.
Rectangle {
    id: btn
    property string icon
    property string cmd
    property string arg
    property string tip
    property bool on: false
    property int size: 32
    property int glyph: 18
    signal clicked

    width: size
    height: size
    radius: size / 2
    opacity: enabled ? 1 : 0.35
    color: area.pressed ? pal.button : on ? pal.chosen : area.containsMouse ? pal.well : "transparent"
    Behavior on color { ColorAnimation { duration: 120 } }

    Icon {
        anchors.centerIn: parent
        name: btn.icon
        size: btn.glyph
        color: btn.on || area.containsMouse ? pal.bright : pal.fg
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        onClicked: {
            Window.window.hideTip();
            btn.clicked();
            if (btn.cmd)
                app.run(btn.cmd, btn.arg);
        }
        onContainsMouseChanged: {
            const t = tips[btn.cmd];
            if (containsMouse && (btn.tip || t))
                Window.window.showTip(btn, btn.tip || t.label, btn.tip ? "" : t.key);
            else
                Window.window.hideTip();
        }
    }
}
