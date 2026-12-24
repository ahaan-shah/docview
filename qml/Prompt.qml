import QtQuick

Panel {
    id: prompt
    width: Math.min(400, maxWidth)
    height: label.height + 92

    function fill(d) {
        label.text = d.text;
        input.hint = d.hint;
        input.echoMode = d.hidden ? TextInput.Password : TextInput.Normal;
        input.text = "";
    }

    Label { id: label; x: 22; y: 20; width: parent.width - 44; wrapMode: Text.Wrap; color: pal.bright }
    Rectangle {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 18 }
        height: 36
        radius: 18
        color: pal.ground
        Field {
            id: input
            focus: true
            anchors { fill: parent; leftMargin: 16; rightMargin: 16 }
            onAccepted: app.run("answer", input.text)
        }
    }
}
