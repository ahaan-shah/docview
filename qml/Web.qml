import QtQuick
import QtWebEngine

// A local HTML file. What it may load is decided in Rust (App::web_allow); the network is cut
// off with Chromium switches (src/web.rs). Keep both.
FocusScope {
    id: web
    property string hover
    property real y0: 0
    property bool moved: false

    function report(what, data) { app.run("web-" + what, JSON.stringify(data)); }

    function exec(d) {
        switch (d.cmd) {
        case "load": view.zoomFactor = d.zoom; web.y0 = d.y; view.url = d.url; break;
        case "reload": view.reload(); break;
        case "back": view.goBack(); break;
        case "forward": view.goForward(); break;
        case "zoom": view.zoomFactor = d.zoom; break;
        case "copy": view.triggerWebAction(WebEngineView.Copy); break;
        case "select-all": view.triggerWebAction(WebEngineView.SelectAll); break;
        case "find": view.findText(d.text, (d.case ? WebEngineView.FindCaseSensitively : 0) | (d.back ? WebEngineView.FindBackward : 0)); break;
        case "print": view.printToPdf(d.path); break;
        case "headings": view.headings(); break;
        case "go": view.goTo(d.i); break;
        }
    }

    WebEngineProfilePrototype {
        id: store
        storageName: "docview"
        httpCacheType: WebEngineProfile.NoCache
        persistentCookiesPolicy: WebEngineProfile.NoPersistentCookies
        persistentPermissionsPolicy: WebEngineProfile.AskEveryTime
    }
    // The profile exists only once this component is complete; a view without one crashes.
    Component.onCompleted: holder.active = true
    readonly property Item view: holder.item
    Loader {
        id: holder
        active: false
        anchors.fill: parent
        focus: true
        sourceComponent: page
    }
    Component {
        id: page
        WebEngineView {
            id: view
            focus: true
            backgroundColor: "white"

            // Kept on disk: pages remember things between visits (quiz progress, their theme).
            profile: store.instance()
            settings {
                scrollAnimatorEnabled: true
                forceDarkMode: ui.night
                localContentCanAccessRemoteUrls: false
                localContentCanAccessFileUrls: false
                javascriptCanOpenWindows: false
                javascriptCanAccessClipboard: false
                javascriptCanPaste: false
                allowWindowActivationFromJavaScript: false
                webGLEnabled: false
                pluginsEnabled: false
                screenCaptureEnabled: false
                webRTCPublicInterfacesOnly: true
                dnsPrefetchEnabled: false
                hyperlinkAuditingEnabled: false
                allowGeolocationOnInsecureOrigins: false
                navigateOnDropEnabled: false
                touchIconsEnabled: false
                autoLoadIconsForPage: false
                errorPageEnabled: false
                fullScreenSupportEnabled: false
            }

            // Runs apart from the page's own scripts.
            function js(code, then) { runJavaScript(code, WebEngineScript.ApplicationWorld, then ?? (() => {})); }
            function headings() {
                js(`(() => { window.__h = [...document.querySelectorAll("h1,h2,h3")].filter(e => e.getClientRects().length && e.innerText.trim()).slice(0, 2000);
                    const top = Math.min(...__h.map(e => +e.tagName[1]));
                    return __h.map(e => ({ t: e.innerText.trim().replace(/\\s+/g, " ").slice(0, 200), d: e.tagName[1] - top })) })()`,
                    r => { web.report("headings", r ?? []); web.track(); });
            }
            // Bring a heading to the top, or just under a bar the page keeps there.
            function goTo(i) {
                js(`(() => { const h = window.__h && __h[${i}]; if (!h) return;
                    h.scrollIntoView({ block: "start", behavior: "instant" });
                    let bar = 0;
                    for (const e of document.elementsFromPoint(innerWidth / 2, 2)) {
                        if (["fixed", "sticky"].includes(getComputedStyle(e).position) && !e.contains(h)) bar = Math.max(bar, e.getBoundingClientRect().bottom);
                    }
                    const gap = h.getBoundingClientRect().top - (bar < innerHeight / 3 ? bar : 0) - 10;
                    if (gap < 0) scrollBy({ top: gap, behavior: "instant" }) })()`);
            }
            function state() {
                web.report("state", { title: title, url: url.toString(), loading: loading, back: canGoBack, forward: canGoForward });
            }

            onTitleChanged: state()
            onUrlChanged: state()
            onCanGoBackChanged: state()
            onCanGoForwardChanged: state()
            onLoadingChanged: info => {
                state();
                if (info.status !== WebEngineView.LoadSucceededStatus)
                    return;
                if (ui.webImport && userScripts.collection.length) {
                    userScripts.collection = [];
                    web.report("imported", null);
                }
                if (web.y0 > 0 && !url.toString().includes("#"))
                    js(`scrollTo({ top: ${web.y0}, behavior: "instant" })`);
                web.y0 = 0;
                if (ui.side)
                    headings();
                web.track();
            }
            onScrollPositionChanged: web.track()

            onNavigationRequested: r => app.allow(r.url, r.isMainFrame) ? r.accept() : r.reject()
            onNewWindowRequested: r => { if (r.userInitiated && app.allow(r.requestedUrl, true)) url = r.requestedUrl; }
            onPermissionRequested: p => p.deny()
            onFileDialogRequested: r => { r.accepted = true; r.dialogReject(); app.run("say", "docview does not give files to web pages"); }
            onColorDialogRequested: r => { r.accepted = true; r.dialogReject(); }
            onAuthenticationDialogRequested: r => { r.accepted = true; r.dialogReject(); }
            onContextMenuRequested: r => { r.accepted = true; menu.open(r); }
            onTooltipRequested: r => {
                r.accepted = true;
                spot.x = r.x;
                spot.y = r.y + 14;
                r.text ? Window.window.showTip(spot, r.text, "") : Window.window.hideTip();
            }
            onJavaScriptDialogRequested: r => {
                if (r.type === JavaScriptDialogRequest.DialogTypeBeforeUnload)
                    return r.dialogAccept();
                r.accepted = true;
                dialog.sourceComponent = null;
                dialog.request = r;
                dialog.sourceComponent = box;
            }
            onLinkHovered: to => web.hover = to.toString().startsWith("file:") ? decodeURIComponent(to.toString().replace(/^file:\/\/.*\//, "")) : to.toString()
            onFindTextFinished: r => web.report("find", { n: r.numberOfMatches, i: r.activeMatch })
            onPdfPrintingFinished: (path, ok) => ok ? web.report("printed", { path: path }) : app.run("say", "Could not prepare the page for printing")
            onRenderProcessTerminated: status => { if (status !== WebEngineView.NormalTerminationStatus) app.run("say", "The page crashed. Reload it with Ctrl+R."); }

            Component.onCompleted: {
                const scripts = [{
                    // A slim scroll bar, unless the page styles its own.
                    name: "bars", worldId: WebEngineScript.ApplicationWorld, injectionPoint: WebEngineScript.DocumentReady, runsOnSubFrames: true,
                    sourceCode: "(() => { const s = document.createElement('style'); s.textContent = '::-webkit-scrollbar{width:12px;height:12px;background:transparent}::-webkit-scrollbar-thumb{background:#8887;border-radius:6px;border:3px solid transparent;background-clip:padding-box}::-webkit-scrollbar-thumb:hover{background-color:#888c}::-webkit-scrollbar-corner{background:transparent}'; document.head && document.head.prepend(s) })()"
                }];
                userScripts.collection = ui.webImport ? scripts.concat([{ name: "import", worldId: WebEngineScript.MainWorld, injectionPoint: WebEngineScript.DocumentCreation, sourceCode: ui.webImport }]) : scripts;
            }
        }
    }

    // Where the page is scrolled to, at most four times a second.
    function track() {
        moved = true;
        if (!tick.running)
            tick.start();
    }
    Timer {
        id: tick
        interval: 250
        onTriggered: {
            if (!web.moved)
                return;
            web.moved = false;
            view.js(`(() => { const e = document.documentElement, y = scrollY, max = e.scrollHeight - innerHeight; let i = -1;
                if (window.__h) for (let k = 0; k < __h.length; k++) if (__h[k].getClientRects().length && __h[k].getBoundingClientRect().top < innerHeight * 0.3) i = k;
                return [y, max > 0 ? y / max : 1, i] })()`,
                r => {
                    if (!r)
                        return;
                    web.report("scroll", { y: r[0], p: r[1] });
                    if (ui.side && r[2] >= 0)
                        web.report("section", r[2]);
                });
            start();
        }
    }

    Item { id: spot; width: 1; height: 1 }

    // Right click: copy, and nothing a reader does not need.
    Rectangle {
        id: menu
        property string link
        visible: false
        z: 2
        width: 168
        height: items.height + 12
        radius: 14
        color: pal.pop
        border { width: 1; color: pal.edge }
        function open(r) {
            link = r.linkUrl.toString();
            copyRow.visible = r.selectedText !== "";
            linkRow.visible = /^https?:|^mailto:/.test(link);
            x = Math.min(r.position.x, web.width - width - 8);
            y = Math.min(r.position.y, web.height - height - 8);
            visible = true;
        }
        component Entry: Rectangle {
            id: entry
            property string label
            property string cmd
            signal picked
            width: 156
            height: 32
            radius: 10
            color: area.containsMouse ? pal.popHover : "transparent"
            Label { x: 12; anchors.verticalCenter: parent.verticalCenter; text: entry.label }
            MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: { menu.visible = false; entry.picked(); if (entry.cmd) app.run(entry.cmd); } }
        }
        Column {
            id: items
            x: 6
            y: 6
            Entry { id: copyRow; label: "Copy"; cmd: "copy" }
            Entry { id: linkRow; label: "Copy link address"; onPicked: app.run("copy-text", menu.link) }
            Entry { label: "Find"; cmd: "find" }
            Entry { label: "Reload"; cmd: "reload" }
            Entry { label: "Open in browser"; cmd: "open-external" }
        }
    }
    MouseArea {
        anchors.fill: parent
        z: 1
        visible: menu.visible
        acceptedButtons: Qt.AllButtons
        onPressed: menu.visible = false
        onWheel: menu.visible = false
    }

    // alert(), confirm() and prompt().
    Loader {
        id: dialog
        property var request
        anchors.fill: parent
        z: 3
        onLoaded: item.forceActiveFocus()
    }
    Component {
        id: box
        FocusScope {
            id: ask
            readonly property bool alert: dialog.request.type === JavaScriptDialogRequest.DialogTypeAlert
            readonly property bool typed: dialog.request.type === JavaScriptDialogRequest.DialogTypePrompt
            function done(ok) {
                ok ? dialog.request.dialogAccept(typed ? field.text : "") : dialog.request.dialogReject();
                dialog.sourceComponent = null;
                view.forceActiveFocus();
            }
            Keys.onReturnPressed: done(true)
            Keys.onEnterPressed: done(true)
            Keys.onEscapePressed: done(false)
            Rectangle { anchors.fill: parent; color: "black"; opacity: 0.28 }
            MouseArea { anchors.fill: parent; hoverEnabled: true; onWheel: {} }
            Rectangle {
                anchors.centerIn: parent
                width: Math.min(400, parent.width - 24)
                height: words.height + 84 + (ask.typed ? 46 : 0)
                radius: 18
                color: pal.pop
                border { width: 1; color: pal.edge }
                Label { id: words; x: 22; y: 20; width: parent.width - 44; wrapMode: Text.Wrap; elide: Text.ElideNone; text: dialog.request.message; color: pal.bright }
                Rectangle {
                    visible: ask.typed
                    anchors { left: parent.left; right: parent.right; margins: 18; top: words.bottom; topMargin: 12 }
                    height: 34
                    radius: 17
                    color: pal.ground
                    Field { id: field; focus: ask.typed; anchors { fill: parent; leftMargin: 14; rightMargin: 14 } text: dialog.request.defaultText; onAccepted: ask.done(true) }
                }
                Row {
                    anchors { right: parent.right; bottom: parent.bottom; margins: 16 }
                    spacing: 8
                    component Choice: Rectangle {
                        id: choice
                        property string label
                        property bool main
                        signal picked
                        width: name.width + 32
                        height: 32
                        radius: 16
                        color: main ? pal.accent : hit.containsMouse ? pal.chosen : pal.button
                        Label { id: name; anchors.centerIn: parent; text: choice.label; color: choice.main ? pal.ground : pal.fg }
                        MouseArea { id: hit; anchors.fill: parent; hoverEnabled: true; onClicked: choice.picked() }
                    }
                    Choice { visible: !ask.alert; label: "Cancel"; onPicked: ask.done(false) }
                    Choice { main: true; label: "OK"; onPicked: ask.done(true) }
                }
            }
        }
    }
}
