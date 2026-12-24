import QtQuick

Panel {
    id: sheet
    property var sections: []
    readonly property int columns: maxWidth > 760 ? 2 : 1
    width: Math.min(columns === 2 ? 860 : 440, maxWidth)
    height: maxHeight * 0.92

    function fill(d, w, h) {
        maxWidth = w;
        maxHeight = h;
        note.text = d.note;
        sections = d.sections;
    }
    Keys.onPressed: e => {
        const step = { [Qt.Key_Down]: 60, [Qt.Key_Up]: -60, [Qt.Key_PageDown]: flick.height * 0.9, [Qt.Key_PageUp]: -flick.height * 0.9 }[e.key];
        if (!step)
            return;
        flick.contentY = Math.max(0, Math.min(flick.contentHeight - flick.height, flick.contentY + step));
        e.accepted = true;
    }

    Label { x: 24; y: 18; text: "Keyboard shortcuts"; font.pixelSize: 15; font.weight: Font.Medium; color: pal.bright }
    Flickable {
        id: flick
        anchors { fill: parent; topMargin: 50; leftMargin: 24; rightMargin: 24; bottomMargin: 44 }
        contentHeight: Math.max(one.height, two.height)
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Bar { view: flick }
        // The sections in two balanced columns.
        component Group: Column {
            id: group
            property var part: []
            width: (flick.width - (sheet.columns - 1) * 36) / sheet.columns
            Repeater {
                model: group.part
                Column {
                    id: section
                    required property var modelData
                    width: group.width
                    Label { height: 34; text: section.modelData[0]; color: pal.accent; font.pixelSize: 12; font.weight: Font.Medium }
                    Repeater {
                        model: section.modelData[1]
                        Item {
                            id: row
                            required property var modelData
                            width: section.width
                            height: 27
                            Label { width: parent.width - keys.width - 12; text: row.modelData[0] }
                            Label { id: keys; anchors.right: parent.right; text: row.modelData[1]; color: pal.muted; font.pixelSize: 12 }
                        }
                    }
                    Item { width: 1; height: 8 }
                }
            }
        }
        readonly property int half: {
            const size = s => s[1].length + 1.6;
            const all = sheet.sections.reduce((n, s) => n + size(s), 0);
            let n = 0, i = 0;
            while (i < sheet.sections.length && n + size(sheet.sections[i]) / 2 < all / 2)
                n += size(sheet.sections[i++]);
            return sheet.columns === 1 ? sheet.sections.length : i;
        }
        Group { id: one; part: sheet.sections.slice(0, flick.half) }
        Group { id: two; x: width + 36; part: sheet.sections.slice(flick.half) }
    }
    Label { id: note; anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 24; bottomMargin: 14 } color: pal.muted; font.pixelSize: 12 }
}
