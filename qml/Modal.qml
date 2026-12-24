import QtQuick

// Dialogs, one at a time. Nothing of them exists while none is open.
Item {
    id: modal
    property var data_: ({})
    readonly property string kind: data_.kind ?? ""
    readonly property bool menu: kind === "menu"
    visible: scrim.opacity > 0 || panel.item !== null

    function show(name, data) {
        if (name === "modal")
            data_ = data;
        else if (panel.item && panel.item.update)
            panel.item.update(data);
    }

    Rectangle {
        id: scrim
        anchors.fill: parent
        color: "black"
        opacity: modal.kind && !modal.menu ? 0.28 : 0
        Behavior on opacity { NumberAnimation { duration: 140 } }
    }
    MouseArea {
        anchors.fill: parent
        enabled: modal.kind !== ""
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        onPressed: app.run("modal-close")
        onWheel: {}
    }

    Loader {
        id: panel
        property string shown
        x: modal.menu ? modal.width - width - 10 : Math.round((modal.width - width) / 2)
        y: modal.menu ? 50 : Math.round(Math.max(12, modal.kind === "picker" ? modal.height * 0.12 : (modal.height - height) * 0.42))
        source: {
            switch (modal.kind) {
            case "picker": return "Picker.qml";
            case "prompt": return "Prompt.qml";
            case "menu": return "Menu.qml";
            case "settings": return "Settings.qml";
            case "info": return "Info.qml";
            case "shortcuts": return "Shortcuts.qml";
            default: return "";
            }
        }
        onLoaded: {
            shown = modal.kind;
            // Bound, not set: a dialog can open before the window has its size.
            item.maxWidth = Qt.binding(() => modal.width - 24);
            item.maxHeight = Qt.binding(() => modal.height - 24);
            item.fill(modal.data_);
            item.forceActiveFocus();
            appear.restart();
        }
        NumberAnimation { id: appear; target: panel; property: "opacity"; from: 0; to: 1; duration: 130; easing.type: Easing.OutCubic }
    }
    // Another dialog of the same kind (a picker opened from the palette): fill it again.
    onData_Changed: if (panel.item && data_.kind === panel.shown) {
        panel.item.fill(data_);
        panel.item.forceActiveFocus();
    }
}
