// The Qt side of docview: window, input, scene graph, portals. What things mean is decided in
// Rust (src/app.rs); this file forwards input and shows the state and events that come back.

#include "docview/src/bridge.rs.h"

#include <QBuffer>
#include <QClipboard>
#include <QCursor>
#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusUnixFileDescriptor>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QLibrary>
#include <QQuickGraphicsConfiguration>
#include <QSGRendererInterface>
#include <QPainter>
#include <QPainterPath>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlPropertyMap>
#include <QQuickAsyncImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QSGRectangleNode>
#include <QScreen>
#include <QStyleHints>
#include <QTimer>
#include <QUrl>
#include <cmath>
#include <fcntl.h>
#include <unordered_map>

static QString qs(rust::Str s) { return QString::fromUtf8(s.data(), qsizetype(s.size())); }

/// A QImage over pixels Rust allocated; they are freed with the last copy of the image.
static QImage image(rust::Vec<uint8_t> &&data, int w, int h, QImage::Format f) {
    if (w <= 0 || h <= 0 || data.size() < size_t(w) * h * 4)
        return {};
    auto *own = new rust::Vec<uint8_t>(std::move(data));
    return QImage(own->data(), w, h, w * 4, f, [](void *p) { delete static_cast<rust::Vec<uint8_t> *>(p); }, own);
}

class PageView;

// ------------------------------------------------------------------ images

/// Icons (image://icon/name/aarrggbb) from Rust, and the corners that round off what sits in a
/// card (image://icon/corner/rrggbb: everything outside a quarter circle).
class IconProvider : public QQuickImageProvider {
public:
    IconProvider() : QQuickImageProvider(QQuickImageProvider::Image) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &want) override {
        const QString name = id.section(QLatin1Char('/'), 0, 0);
        const uint color = id.section(QLatin1Char('/'), 1).toUInt(nullptr, 16);
        const int px = qBound(4, want.width(), 512);
        QImage img;
        if (name == QLatin1String("corner")) {
            img = QImage(px, px, QImage::Format_ARGB32_Premultiplied);
            img.fill(Qt::transparent);
            QPainter p(&img);
            p.setRenderHint(QPainter::Antialiasing);
            QPainterPath path;
            path.addRect(0, 0, px, px);
            path.addEllipse(QPointF(px, px), px, px);
            p.fillPath(path, QColor::fromRgb(color | 0xff000000u));
        } else {
            const QByteArray n = name.toUtf8();
            Pixels p = icon_pixels(rust::Str(n.data(), size_t(n.size())), px, color);
            img = image(std::move(p.data), p.w, p.h, QImage::Format_ARGB32_Premultiplied);
        }
        *size = img.size();
        return img;
    }
};

/// Page and cover images, drawn by Rust's threads.
class ThumbResponse : public QQuickImageResponse {
    Q_OBJECT
public:
    ThumbResponse(QString what, int width) : what(std::move(what)), width(width), id(next.fetch_add(1)) {}
    QQuickTextureFactory *textureFactory() const override { return QQuickTextureFactory::textureFactoryForImage(img); }
    QString errorString() const override { return img.isNull() ? QStringLiteral("no image") : QString(); }
    void cancel() override;
    void finish(QImage i) {
        img = std::move(i);
        emit finished();
    }
    const QString what;
    const int width;
    const quint64 id;

private:
    QImage img;
    static inline std::atomic<quint64> next{1};
};

class ThumbProvider : public QQuickAsyncImageProvider {
public:
    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &want) override;
};

// ------------------------------------------------------------------ portal

struct FilterRule {
    uint kind;
    QString text;
};
struct Filter {
    QString name;
    QList<FilterRule> rules;
};
Q_DECLARE_METATYPE(FilterRule)
Q_DECLARE_METATYPE(Filter)
static QDBusArgument &operator<<(QDBusArgument &a, const FilterRule &r) {
    a.beginStructure();
    a << r.kind << r.text;
    a.endStructure();
    return a;
}
static const QDBusArgument &operator>>(const QDBusArgument &a, FilterRule &r) {
    a.beginStructure();
    a >> r.kind >> r.text;
    a.endStructure();
    return a;
}
static QDBusArgument &operator<<(QDBusArgument &a, const Filter &f) {
    a.beginStructure();
    a << f.name << f.rules;
    a.endStructure();
    return a;
}
static const QDBusArgument &operator>>(const QDBusArgument &a, Filter &f) {
    a.beginStructure();
    a >> f.name >> f.rules;
    a.endStructure();
    return a;
}

// ------------------------------------------------------------------ shell

class Shell : public QObject {
    Q_OBJECT
public:
    explicit Shell(rust::Box<App> app);

    /// Call into Rust, then show what came of it.
    template <class F> auto call(F f) {
        if constexpr (std::is_void_v<decltype(f(*core))>) {
            f(*core);
            drain();
        } else {
            auto r = f(*core);
            drain();
            return r;
        }
    }

    Q_INVOKABLE void run(const QString &id, const QString &arg = {}) {
        const QByteArray i = id.toUtf8(), a = arg.toUtf8();
        call([&](App &c) { c.run(rust::Str(i.data(), size_t(i.size())), rust::Str(a.data(), size_t(a.size()))); });
    }
    /// May the web page go to this address?
    Q_INVOKABLE bool allow(const QUrl &url, bool mainFrame) {
        const QByteArray u = url.toEncoded();
        return call([&](App &c) { return c.web_allow(rust::Str(u.data(), size_t(u.size())), mainFrame); });
    }

    void drain();
    void load();
    void attach(QQuickWindow *w);
    void noPlugins();
    void requestThumb(ThumbResponse *r);
    void dropThumb(quint64 id);
    bool eventFilter(QObject *, QEvent *e) override;

    rust::Box<App> core;
    QQmlPropertyMap ui, pal, tips;
    QQuickWindow *win = nullptr;
    /// Qt's plugin folders, once `noPlugins` has taken them away.
    QStringList plugins;
    PageView *view = nullptr;
    std::atomic<bool> pumping{false};

public slots:
    void pump();
    void chosen(uint code, const QVariantMap &results);

signals:
    /// Everything that is not plain state: lists, dialogs, toasts, commands for the web page.
    void sent(const QString &name, const QVariant &data);

private:
    void handle(const QString &name, const QVariant &data);
    void startEngine(const QVariantMap &m);
    void chooseFile(const QString &dir);
    void print(const QString &path, const QString &title, bool temporary);
    void rewatch();
    int focusKind() const;
    bool webWheel(QWheelEvent *e);
    void glideWeb();

    QHash<quint64, ThumbResponse *> thumbs;
    QList<std::pair<QString, QVariant>> waiting;
    bool ready = false;
    QTimer trim, docTimer, themeTimer;
    QFileSystemWatcher files;
    QString docPath, docDir, themeDir;

    // Momentum for the web page after a touchpad flick.
    struct {
        QPointF pos, global, v;
        QList<std::pair<qint64, QPointF>> trail;
        QElapsedTimer clock;
        qint64 last = 0;
        bool on = false, own = false;
    } fling;
};

static Shell *shell = nullptr;

Shell::Shell(rust::Box<App> app) : core(std::move(app)) {
    trim.setSingleShot(true);
    trim.setInterval(1200);
    connect(&trim, &QTimer::timeout, [] { trim_heap(); });
    docTimer.setSingleShot(true);
    docTimer.setInterval(350);
    connect(&docTimer, &QTimer::timeout, this, [this] { call([](App &a) { a.doc_file_changed(); }); rewatch(); });
    themeTimer.setSingleShot(true);
    themeTimer.setInterval(120);
    connect(&themeTimer, &QTimer::timeout, this, [this] { call([](App &a) { a.theme_file_changed(); }); });
    auto changed = [this](const QString &p) {
        if (p == themeDir || p.startsWith(themeDir + QLatin1Char('/')))
            themeTimer.start();
        if (p == docPath || p == docDir)
            docTimer.start();
    };
    connect(&files, &QFileSystemWatcher::directoryChanged, this, changed);
    connect(&files, &QFileSystemWatcher::fileChanged, this, changed);
}

void wake() {
    if (Shell *s = shell; s && !s->pumping.exchange(true))
        QMetaObject::invokeMethod(s, &Shell::pump, Qt::QueuedConnection);
}

/// Average speed (px/s) of the last moments of a touchpad scroll.
static QPointF flickSpeed(const QList<std::pair<qint64, QPointF>> &trail, qint64 now) {
    QPointF sum;
    qint64 first = now;
    for (const auto &[t, d] : trail)
        if (now - t <= 80) {
            sum += d;
            first = qMin(first, t);
        }
    // Fingers that rested before lifting do not flick.
    if (trail.size() < 3 || now - trail.back().first > 50)
        return {};
    return sum / (qMax<qint64>(now - first, 16) / 1000.0);
}
static constexpr double kFlickDecay = 0.325; // seconds
static constexpr double kMinFlick = 60.0;    // px/s

// ------------------------------------------------------------------ page view

/// Draws the pages: what Rust's `App::frame` says, as scene graph nodes. The groups are transform
/// nodes that do nothing: Qt's software renderer loses position and clipping under plain nodes,
/// and draws only the ready-made rectangle and image nodes.
class PageNode : public QSGTransformNode {
public:
    /// Plain colored rectangles.
    struct Fills : QSGTransformNode {
        std::vector<QSGRectangleNode *> rects;
        ~Fills() override {
            removeAllChildNodes();
            qDeleteAll(rects);
        }
        void show(QQuickWindow *w, const rust::Vec<Fill> &fills) {
            while (rects.size() > fills.size()) {
                removeChildNode(rects.back());
                delete rects.back();
                rects.pop_back();
            }
            while (rects.size() < fills.size()) {
                rects.push_back(w->createRectangleNode());
                rects.back()->setFlag(QSGNode::OwnedByParent, false);
                appendChildNode(rects.back());
            }
            for (size_t i = 0; i < rects.size(); i++) {
                const Fill &f = fills[i];
                const QRectF r(f.x, f.y, f.w, f.h);
                if (rects[i]->rect() != r)
                    rects[i]->setRect(r);
                if (const QColor c = QColor::fromRgba(f.color); rects[i]->color() != c)
                    rects[i]->setColor(c);
            }
        }
    };
    PageNode() {
        for (QSGNode *n : {static_cast<QSGNode *>(&under), static_cast<QSGNode *>(&tiles), static_cast<QSGNode *>(&over)}) {
            n->setFlag(QSGNode::OwnedByParent, false);
            appendChildNode(n);
        }
    }
    ~PageNode() override {
        removeAllChildNodes();
        tiles.removeAllChildNodes();
        qDeleteAll(images);
        for (auto &[id, t] : textures)
            delete t;
    }
    Fills under, over;
    QSGTransformNode tiles;
    std::vector<QSGImageNode *> images;
    std::unordered_map<uint64_t, QSGTexture *> textures;
};

class PageView : public QQuickItem {
    Q_OBJECT
    /// Scroll position and the visible share of the document, both 0..1.
    Q_PROPERTY(qreal position READ position NOTIFY scrolled)
    Q_PROPERTY(qreal share READ share NOTIFY scrolled)
public:
    explicit PageView(QQuickItem *parent = nullptr) : QQuickItem(parent) {
        setFlag(ItemHasContents);
        setAcceptedMouseButtons(Qt::LeftButton | Qt::MiddleButton);
        setAcceptHoverEvents(true);
        settle.setSingleShot(true);
        settle.setInterval(140);
        connect(&settle, &QTimer::timeout, this, [] { shell->call([](App &a) { a.zoom_settle(); }); });
        clock.start();
        shell->view = this;
    }
    ~PageView() override {
        if (shell)
            shell->view = nullptr;
    }

    qreal position() const { return info.max_y > 0 ? info.y / info.max_y : 0; }
    qreal share() const { return info.max_y > 0 ? info.view_h / (info.view_h + info.max_y) : 1; }
    /// Drag of the scroll bar.
    Q_INVOKABLE void jump(qreal to) {
        stop();
        shell->call([&](App &a) { a.scroll_to(info.x, to * info.max_y); });
    }

    void changed() { polish(); }
    void stop() {
        glide = {};
        speed = {};
        trail.clear();
    }
    /// Keyboard and mouse wheel: move this much, eased.
    void glideBy(QPointF d) {
        speed = {};
        glide += d;
        polish();
    }
    double works = 0, worst = 0; // ms spent preparing frames, for the bench hook
    int frames = 0;

signals:
    void scrolled();

protected:
    void itemChange(ItemChange c, const ItemChangeData &d) override {
        if (c == ItemSceneChange && d.window)
            connect(d.window, &QQuickWindow::frameSwapped, this, [this] { if (moving) { polish(); window()->update(); } }, Qt::QueuedConnection);
        if (c == ItemDevicePixelRatioHasChanged)
            resized();
        QQuickItem::itemChange(c, d);
    }
    void geometryChange(const QRectF &now, const QRectF &old) override {
        QQuickItem::geometryChange(now, old);
        if (now.size() != old.size())
            resized();
    }
    void componentComplete() override {
        QQuickItem::componentComplete();
        resized();
    }
    void resized() {
        if (width() > 0 && height() > 0 && window())
            shell->call([&](App &a) { a.resize(width(), height(), window()->effectiveDevicePixelRatio()); });
    }

    // One step of whatever moves, then ask Rust what to draw.
    void updatePolish() override {
        QElapsedTimer cost;
        cost.start();
        // Time in whole refresh periods: the clock's jitter would show as uneven motion.
        const double period = 1.0 / qMax(30.0, window()->screen() ? window()->screen()->refreshRate() : 60.0);
        const double real = clock.nsecsElapsed() / 1e9;
        clock.restart();
        const double dt = moving ? qBound(1.0, std::round(real / period), 8.0) * period : period;
        App &a = *shell->core;
        bool more = false;
        if (!pushed.isNull()) {
            a.scroll_by(pushed.x(), pushed.y());
            pushed = {};
        }
        if (!glide.isNull()) {
            QPointF d = glide * (1 - std::exp(-dt / 0.055));
            if (std::hypot(glide.x() - d.x(), glide.y() - d.y()) < 0.5)
                d = glide;
            glide -= d;
            if (!a.scroll_by(d.x(), d.y()))
                glide = {};
            more |= !glide.isNull();
        }
        if (!speed.isNull()) {
            const double k = std::exp(-dt / kFlickDecay);
            const QPointF d = speed * kFlickDecay * (1 - k);
            speed *= k;
            if (!a.scroll_by(d.x(), d.y()) || std::hypot(speed.x(), speed.y()) < kMinFlick / 4)
                speed = {};
            more |= !speed.isNull();
        }
        if (dragging)
            more |= a.autoscroll(dt);
        moving = more;
        if (a.take_dirty()) {
            Frame f = a.frame();
            for (auto &t : f.add)
                adds.push_back(std::move(t));
            for (auto id : f.drop)
                drops.push_back(id);
            f.add.clear();
            f.drop.clear();
            frame = std::move(f);
            update();
        } else if (more) {
            window()->update();
        }
        const Scroll now = a.scroll_info();
        if (now.y != info.y || now.max_y != info.max_y || now.view_h != info.view_h || now.x != info.x) {
            info = now;
            emit scrolled();
        }
        shell->drain();
        const double ms = cost.nsecsElapsed() / 1e6;
        works += ms;
        worst = qMax(worst, ms);
        frames++;
    }

    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override {
        auto *n = static_cast<PageNode *>(old);
        if (!n) {
            n = new PageNode;
            // The scene graph was torn down and took the textures with it.
            if (std::exchange(painted, true)) {
                adds.clear();
                drops.clear();
                frame.quads.clear();
                QMetaObject::invokeMethod(this, [] { shell->call([](App &a) { a.textures_lost(); }); }, Qt::QueuedConnection);
            }
        }
        for (auto &t : adds) {
            const uint64_t id = t.id;
            const QImage img = image(std::move(t.data), t.w, t.h, QImage::Format_RGB32);
            if (!img.isNull())
                n->textures[id] = window()->createTextureFromImage(img, QQuickWindow::TextureIsOpaque);
        }
        adds.clear();
        n->under.show(window(), frame.under);
        n->over.show(window(), frame.over);
        size_t used = 0;
        for (const Quad &q : frame.quads) {
            const auto t = n->textures.find(q.id);
            if (t == n->textures.end())
                continue;
            if (used == n->images.size()) {
                auto *i = window()->createImageNode();
                i->setOwnsTexture(false);
                i->setFlag(QSGNode::OwnedByParent, false);
                n->images.push_back(i);
            }
            auto *i = n->images[used++];
            i->setTexture(t->second);
            i->setSourceRect(QRectF(QPointF(), t->second->textureSize()));
            i->setRect(QRectF(q.x, q.y, q.w, q.h));
            i->setFiltering(q.linear ? QSGTexture::Linear : QSGTexture::Nearest);
            if (!i->parent())
                n->tiles.appendChildNode(i);
        }
        while (n->images.size() > used) {
            auto *i = n->images.back();
            if (i->parent())
                n->tiles.removeChildNode(i);
            delete i;
            n->images.pop_back();
        }
        for (auto id : drops)
            if (const auto t = n->textures.find(id); t != n->textures.end()) {
                delete t->second;
                n->textures.erase(t);
            }
        drops.clear();
        return n;
    }

    void pressed(QMouseEvent *e) {
        const bool again = e->button() == Qt::LeftButton && since.isValid() && since.elapsed() < QGuiApplication::styleHints()->mouseDoubleClickInterval()
            && (e->position() - at).manhattanLength() < 8;
        clicks = again ? clicks % 3 + 1 : 1;
        since.start();
        at = e->position();
        stop();
        forceActiveFocus(Qt::MouseFocusReason);
        dragging = true;
        if (e->button() == Qt::MiddleButton) {
            shell->core->pan_start();
            setCursor(Qt::ClosedHandCursor);
        } else {
            shell->call([&](App &a) { a.press(clicks, at.x(), at.y(), e->modifiers() & Qt::ShiftModifier); });
        }
        e->accept();
    }
    void mousePressEvent(QMouseEvent *e) override { pressed(e); }
    void mouseDoubleClickEvent(QMouseEvent *e) override { pressed(e); }
    void mouseMoveEvent(QMouseEvent *e) override {
        shell->call([&](App &a) { a.drag_to(e->position().x(), e->position().y(), at.x(), at.y()); });
        // Past an edge the view keeps scrolling without further mouse events.
        if (!contains(e->position()))
            polish();
    }
    void released() {
        dragging = false;
        shell->call([](App &a) { a.release(); });
        point(at);
    }
    void mouseReleaseEvent(QMouseEvent *e) override {
        at = since.isValid() ? at : e->position();
        released();
    }
    void mouseUngrabEvent() override {
        if (dragging)
            released();
    }
    void point(QPointF p) {
        static constexpr Qt::CursorShape shapes[] = {Qt::ArrowCursor, Qt::IBeamCursor, Qt::PointingHandCursor, Qt::ClosedHandCursor};
        setCursor(shapes[shell->call([&](App &a) { return a.hover(p.x(), p.y()); }) & 3]);
    }
    void hoverEnterEvent(QHoverEvent *e) override { point(e->position()); }
    void hoverMoveEvent(QHoverEvent *e) override { point(e->position()); }
    void hoverLeaveEvent(QHoverEvent *) override { shell->call([](App &a) { a.leave(); }); }

    void zoomBy(double factor, QPointF p) {
        stop();
        shell->call([&](App &a) { a.zoom_live(factor, p.x(), p.y()); });
        settle.start();
    }
    void wheelEvent(QWheelEvent *e) override {
        e->accept();
        const bool pad = e->phase() != Qt::NoScrollPhase;
        QPointF d = pad && !e->pixelDelta().isNull() ? QPointF(e->pixelDelta()) : QPointF(e->angleDelta()) / 120.0 * 100.0;
        if (e->modifiers() & Qt::ControlModifier) {
            if (d.y() != 0)
                zoomBy(std::exp(d.y() * (pad ? 0.006 : 0.0016)), e->position());
            return;
        }
        if ((e->modifiers() & Qt::ShiftModifier) && d.x() == 0)
            d = QPointF(d.y(), 0);
        d = -d;
        if (!pad) {
            glideBy(d);
            return;
        }
        const qint64 now = qint64(e->timestamp());
        if (e->phase() == Qt::ScrollBegin)
            stop();
        if (e->phase() == Qt::ScrollEnd) {
            const QPointF v = flickSpeed(trail, now);
            stop();
            if (std::hypot(v.x(), v.y()) > kMinFlick)
                speed = v;
        } else {
            speed = {};
            glide = {};
            trail.append({now, d});
            if (trail.size() > 24)
                trail.removeFirst();
            pushed += d;
        }
        polish();
    }
    bool event(QEvent *e) override {
        if (e->type() == QEvent::NativeGesture) {
            auto *g = static_cast<QNativeGestureEvent *>(e);
            if (g->gestureType() == Qt::ZoomNativeGesture) {
                zoomBy(1.0 + g->value(), g->position());
                return true;
            }
        }
        return QQuickItem::event(e);
    }

private:
    Frame frame{};
    std::vector<TileData> adds;
    std::vector<uint64_t> drops;
    Scroll info{};
    QPointF pushed, glide, speed;
    QList<std::pair<qint64, QPointF>> trail;
    QElapsedTimer clock, since;
    QTimer settle;
    QPointF at;
    int clicks = 0;
    bool moving = false, dragging = false, painted = false;
};

// ------------------------------------------------------------------ shell, continued

void ThumbResponse::cancel() {
    QMetaObject::invokeMethod(shell, [id = id] { shell->dropThumb(id); }, Qt::QueuedConnection);
}

QQuickImageResponse *ThumbProvider::requestImageResponse(const QString &id, const QSize &want) {
    auto *r = new ThumbResponse(QUrl::fromPercentEncoding(id.toUtf8()), qMax(16, want.width()));
    QMetaObject::invokeMethod(shell, [r] { shell->requestThumb(r); }, Qt::QueuedConnection);
    return r;
}

void Shell::requestThumb(ThumbResponse *r) {
    thumbs.insert(r->id, r);
    const QByteArray w = r->what.toUtf8();
    core->thumb(r->id, rust::Str(w.data(), size_t(w.size())), r->width);
}

void Shell::dropThumb(quint64 id) {
    if (ThumbResponse *r = thumbs.take(id)) {
        core->cancel_thumb(id);
        r->finish({});
    }
}

void Shell::pump() {
    pumping = false;
    call([](App &a) { a.pump(); });
    for (Pixels &p : core->take_thumbs())
        if (ThumbResponse *r = thumbs.take(p.id))
            r->finish(image(std::move(p.data), p.w, p.h, QImage::Format_RGB32));
    trim.start();
}

void Shell::drain() {
    for (const UiEvent &e : core->take_events()) {
        const QString name = qs(rust::Str(e.name));
        const QVariant data = QJsonDocument::fromJson(QByteArray::fromRawData(e.data.data(), qsizetype(e.data.size()))).toVariant();
        handle(name, data);
    }
    if (view && core->frame_wanted())
        view->changed();
}

void Shell::handle(const QString &name, const QVariant &data) {
    const QVariantMap m = data.toMap();
    const auto fillMap = [&](QQmlPropertyMap &to) {
        for (auto i = m.begin(); i != m.end(); ++i)
            to.insert(i.key(), i.value());
    };
    if (name == QLatin1String("state")) {
        fillMap(ui);
    } else if (name == QLatin1String("theme")) {
        fillMap(pal);
    } else if (name == QLatin1String("tips")) {
        fillMap(tips);
    } else if (name == QLatin1String("web-engine")) {
        startEngine(m);
    } else if (name == QLatin1String("copy")) {
        const bool primary = m[QStringLiteral("primary")].toBool();
        QGuiApplication::clipboard()->setText(m[QStringLiteral("text")].toString(), primary ? QClipboard::Selection : QClipboard::Clipboard);
    } else if (name == QLatin1String("watch")) {
        docPath = m[QStringLiteral("path")].toString();
        docDir = QFileInfo(docPath).path();
        rewatch();
    } else if (name == QLatin1String("watch-theme")) {
        themeDir = m[QStringLiteral("dir")].toString();
        rewatch();
    } else if (name == QLatin1String("halt")) {
        if (view)
            view->stop();
    } else if (name == QLatin1String("glide")) {
        if (view)
            view->glideBy({m[QStringLiteral("dx")].toDouble(), m[QStringLiteral("dy")].toDouble()});
    } else if (name == QLatin1String("choose")) {
        chooseFile(m[QStringLiteral("dir")].toString());
    } else if (name == QLatin1String("print")) {
        print(m[QStringLiteral("path")].toString(), m[QStringLiteral("title")].toString(), m[QStringLiteral("temporary")].toBool());
    } else if (name == QLatin1String("close")) {
        if (win)
            QMetaObject::invokeMethod(win, "close", Qt::QueuedConnection);
    } else if (name == QLatin1String("fullscreen")) {
        if (win)
            win->setVisibility(m[QStringLiteral("on")].toBool() ? QWindow::FullScreen : QWindow::Windowed);
    } else if (!ready) {
        waiting.append({name, data});
    } else {
        emit sent(name, data);
    }
}

/// Watch the document (and its directory, for files that are replaced) and pywal's directory.
void Shell::rewatch() {
    QStringList want;
    for (const QString &p : {docPath, docDir, themeDir, themeDir + QStringLiteral("/colors.json")})
        if (!p.isEmpty() && QFileInfo::exists(p))
            want << p;
    const QStringList have = files.files() + files.directories();
    QStringList gone, fresh;
    for (const QString &p : have)
        if (!want.contains(p))
            gone << p;
    for (const QString &p : want)
        if (!have.contains(p))
            fresh << p;
    if (!gone.isEmpty())
        files.removePaths(gone);
    if (!fresh.isEmpty())
        files.addPaths(fresh);
}

/// Load Qt WebEngine now. docview does not link to it: PDFs never pay for it, and it is not
/// needed to install docview.
void Shell::startEngine(const QVariantMap &m) {
    QByteArray flags = m[QStringLiteral("flags")].toString().toUtf8();
    // Pages drawn with Vulkan, like the window, instead of through a second (OpenGL) driver: 20 MB
    // less memory and 260 MB less graphics memory.
    if (QQuickWindow::graphicsApi() == QSGRendererInterface::Vulkan)
        flags += " --use-gl=angle --use-angle=vulkan";
    // DOCVIEW_WEB_FLAGS: more Chromium flags, to try things out.
    qputenv("QTWEBENGINE_CHROMIUM_FLAGS", flags + ' ' + qgetenv("DOCVIEW_WEB_FLAGS"));
    ui.insert(QStringLiteral("webImport"), m[QStringLiteral("import")]);
    // Chromium's start needs a Wayland plugin (without it pages stay blank); see noPlugins.
    if (!plugins.isEmpty()) {
        QCoreApplication::setLibraryPaths(plugins);
        QTimer::singleShot(4000, this, &Shell::noPlugins);
    }
    QLibrary lib(QStringLiteral("Qt6WebEngineQuick"), 6);
    const auto init = lib.load() ? reinterpret_cast<void (*)()>(lib.resolve("_ZN16QtWebEngineQuick10initializeEv")) : nullptr;
    if (init)
        init();
    else
        QMetaObject::invokeMethod(this, [this] { run(QStringLiteral("web-missing")); }, Qt::QueuedConnection);
}

/// Everything Qt needs from its plugin folders is loaded once the window is up. Later it would
/// only look there for image formats: checking the clipboard, at every start, loads all that are
/// installed (HEIF, AVIF, video codecs), 20 MB that docview has no use for.
void Shell::noPlugins() {
    if (plugins.isEmpty())
        plugins = QCoreApplication::libraryPaths();
    QCoreApplication::setLibraryPaths({});
}

int Shell::focusKind() const {
    const QQuickItem *f = win ? win->activeFocusItem() : nullptr;
    if (f && (f->inherits("QQuickTextInput")))
        return f->objectName() == QLatin1String("find") ? 2 : 1;
    return ui.value(QStringLiteral("kind")).toString() == QLatin1String("html") ? 3 : 0;
}

bool Shell::eventFilter(QObject *, QEvent *e) {
    switch (e->type()) {
    case QEvent::KeyPress: {
        auto *k = static_cast<QKeyEvent *>(e);
        const bool taken = call([&](App &a) { return a.key(k->key(), uint(k->modifiers().toInt()) & 0x1e000000u, uint8_t(focusKind())); });
        return taken;
    }
    case QEvent::Wheel:
        return !fling.own && webWheel(static_cast<QWheelEvent *>(e));
    case QEvent::MouseButtonPress:
        fling.on = false;
        // The mouse's back and forward buttons.
        if (auto b = static_cast<QMouseEvent *>(e)->button(); b == Qt::BackButton || b == Qt::ForwardButton) {
            run(b == Qt::BackButton ? QStringLiteral("back") : QStringLiteral("forward"));
            return true;
        }
        return false;
    case QEvent::Close:
        core->closing();
        return false;
    default:
        return false;
    }
}

/// Wheel over the web page. Ctrl zooms like on a PDF. Chromium leaves touchpad momentum to the
/// platform and Wayland has none, so docview adds it.
bool Shell::webWheel(QWheelEvent *e) {
    if (ui.value(QStringLiteral("kind")).toString() != QLatin1String("html"))
        return false;
    if (e->modifiers() & Qt::ControlModifier) {
        static int sum = 0;
        sum += e->angleDelta().y();
        if (std::abs(sum) >= 120) {
            run(sum > 0 ? QStringLiteral("zoom-in") : QStringLiteral("zoom-out"));
            sum = 0;
        }
        return true;
    }
    if (e->phase() == Qt::NoScrollPhase)
        return false;
    fling.on = false;
    const qint64 now = qint64(e->timestamp());
    if (e->phase() == Qt::ScrollBegin)
        fling.trail.clear();
    if (e->phase() != Qt::ScrollEnd) {
        fling.trail.append({now, QPointF(e->pixelDelta())});
        if (fling.trail.size() > 24)
            fling.trail.removeFirst();
        return false;
    }
    fling.v = flickSpeed(fling.trail, now);
    fling.trail.clear();
    if (std::hypot(fling.v.x(), fling.v.y()) < kMinFlick)
        return false;
    // Hold the end back: the page goes on scrolling until the momentum is spent.
    fling.pos = e->position();
    fling.global = e->globalPosition();
    fling.on = true;
    fling.clock.start();
    fling.last = 0;
    glideWeb();
    return true;
}

void Shell::glideWeb() {
    if (!win)
        return;
    const double hz = qMax(30.0, win->screen()->refreshRate());
    const auto send = [&](QPoint d, Qt::ScrollPhase phase) {
        QWheelEvent w(fling.pos, fling.global, d, d, Qt::NoButton, Qt::NoModifier, phase, false);
        fling.own = true;
        QCoreApplication::sendEvent(win, &w);
        fling.own = false;
    };
    const qint64 ns = fling.clock.nsecsElapsed();
    const double dt = fling.last ? (ns - fling.last) / 1e9 : 1.0 / hz;
    fling.last = ns;
    const double k = std::exp(-dt / kFlickDecay);
    const QPointF d = fling.v * kFlickDecay * (1 - k);
    fling.v *= k;
    if (!fling.on || std::hypot(fling.v.x(), fling.v.y()) < kMinFlick / 2) {
        send({}, Qt::ScrollEnd);
        fling.on = false;
        return;
    }
    send(d.toPoint(), Qt::ScrollUpdate);
    QTimer::singleShot(int(1000 / hz), Qt::PreciseTimer, this, &Shell::glideWeb);
}

// ---------------------------------------------------------------- portals

static const QString kPortal = QStringLiteral("org.freedesktop.portal.Desktop");
static const QString kPortalPath = QStringLiteral("/org/freedesktop/portal/desktop");

void Shell::chooseFile(const QString &dir) {
    qDBusRegisterMetaType<FilterRule>();
    qDBusRegisterMetaType<QList<FilterRule>>();
    qDBusRegisterMetaType<Filter>();
    qDBusRegisterMetaType<QList<Filter>>();
    const auto rules = [](std::initializer_list<const char *> mimes) {
        QList<FilterRule> r;
        for (auto *m : mimes)
            r << FilterRule{1, QLatin1String(m)};
        return r;
    };
    const QList<Filter> filters{
        {QStringLiteral("Documents (PDF, HTML)"), rules({"application/pdf", "text/html", "application/xhtml+xml"})},
        {QStringLiteral("PDF documents"), rules({"application/pdf"})},
        {QStringLiteral("Web pages"), rules({"text/html", "application/xhtml+xml"})},
        {QStringLiteral("All files"), {{0, QStringLiteral("*")}}},
    };
    static int n = 0;
    auto bus = QDBusConnection::sessionBus();
    const QString token = QStringLiteral("docview%1").arg(++n);
    const QString sender = bus.baseService().mid(1).replace(QLatin1Char('.'), QLatin1Char('_'));
    // Listen before asking, so a fast answer is not missed.
    bus.connect(kPortal, kPortalPath + QStringLiteral("/request/") + sender + QLatin1Char('/') + token, QStringLiteral("org.freedesktop.portal.Request"),
                QStringLiteral("Response"), this, SLOT(chosen(uint, QVariantMap)));
    QVariantMap opts{{QStringLiteral("handle_token"), token}, {QStringLiteral("filters"), QVariant::fromValue(filters)}};
    if (!dir.isEmpty())
        opts[QStringLiteral("current_folder")] = QFile::encodeName(dir) + '\0';
    auto msg = QDBusMessage::createMethodCall(kPortal, kPortalPath, QStringLiteral("org.freedesktop.portal.FileChooser"), QStringLiteral("OpenFile"));
    msg << QString() << QStringLiteral("Open document") << opts;
    auto *w = new QDBusPendingCallWatcher(bus.asyncCall(msg), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, w] {
        w->deleteLater();
        if (w->isError())
            run(QStringLiteral("say"), QStringLiteral("No file dialog: xdg-desktop-portal is not running. You can drop a file here instead."));
    });
}

void Shell::chosen(uint code, const QVariantMap &results) {
    const QStringList uris = results[QStringLiteral("uris")].toStringList();
    if (code == 0 && !uris.isEmpty())
        run(QStringLiteral("open-path"), QUrl(uris.first()).toLocalFile());
}

void Shell::print(const QString &path, const QString &title, bool temporary) {
    const int fd = ::open(QFile::encodeName(path).constData(), O_RDONLY | O_CLOEXEC);
    if (temporary)
        QFile::remove(path);
    if (fd < 0)
        return run(QStringLiteral("say"), QStringLiteral("Could not read the document to print"));
    QDBusUnixFileDescriptor file;
    file.giveFileDescriptor(fd);
    auto msg = QDBusMessage::createMethodCall(kPortal, kPortalPath, QStringLiteral("org.freedesktop.portal.Print"), QStringLiteral("Print"));
    msg << QString() << title << QVariant::fromValue(file) << QVariantMap();
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, w] {
        w->deleteLater();
        if (w->isError())
            run(QStringLiteral("say"), QStringLiteral("Printing needs xdg-desktop-portal with a print backend (xdg-desktop-portal-gtk)"));
    });
}

// ---------------------------------------------------------------- start

void Shell::attach(QQuickWindow *w) {
    win = w;
    w->installEventFilter(this);
    connect(w, &QWindow::visibilityChanged, this, [this](QWindow::Visibility v) {
        run(QStringLiteral("fullscreen-is"), v == QWindow::FullScreen ? QStringLiteral("true") : QStringLiteral("false"));
    });
    ready = true;
    for (const auto &[name, data] : std::exchange(waiting, {}))
        emit sent(name, data);
}

/// Qt says "the scene graph is about to stop" each time the window is hidden (another workspace),
/// and the web view then frees the image of the page, though the scene still draws it when the
/// window is back: noise, from whatever has that graphics memory by then. So the web view does not
/// get to hear it. It still frees the image when the scene graph really goes, or the view does.
/// Runs on the render thread while the main thread waits.
static void keepPage(QQuickWindow *win, QQuickItem *item) {
    if (item->inherits("QtWebEngineCore::RenderWidgetHostViewQtDelegateItem"))
        QObject::disconnect(win, &QQuickWindow::sceneGraphAboutToStop, item, nullptr);
    for (QQuickItem *child : item->childItems())
        keepPage(win, child);
}

/// DOCVIEW_RUN="cmd;cmd arg;sleep:300;type:text;key:Escape;click:x,y;dclick:x,y;drag:x0,y0,x1,y1;
/// wheel:x,y,dy;flick:x,y,dy;bench:N": commands and fake input for tests (window coordinates).
static void script(QQuickWindow *win, QStringList steps) {
    if (steps.isEmpty())
        return;
    const QString s = steps.takeFirst().trimmed();
    int wait = 30;
    const QString arg = s.section(QLatin1Char(':'), 1);
    QList<double> n;
    for (const QString &x : arg.split(QLatin1Char(',')))
        n << x.toDouble();
    n.resize(4);
    const auto mouse = [&](QEvent::Type t, QPointF p, Qt::MouseButton b, Qt::MouseButtons down) {
        QMouseEvent e(t, p, win->mapToGlobal(p), b, down, Qt::NoModifier);
        QCoreApplication::sendEvent(win, &e);
    };
    const auto wheel = [win](QPointF p, QPoint px, QPoint angle, Qt::ScrollPhase phase, quint64 t) {
        QWheelEvent e(p, win->mapToGlobal(p), px, angle, Qt::NoButton, Qt::NoModifier, phase, false);
        e.setTimestamp(t);
        QCoreApplication::sendEvent(win, &e);
    };
    if (s.startsWith(QLatin1String("sleep:"))) {
        wait = arg.toInt();
    } else if (s.startsWith(QLatin1String("type:"))) {
        for (const QChar c : arg) {
            QKeyEvent p(QEvent::KeyPress, c.toUpper().unicode(), Qt::NoModifier, QString(c)), r(QEvent::KeyRelease, c.toUpper().unicode(), Qt::NoModifier, QString(c));
            QCoreApplication::sendEvent(win, &p);
            QCoreApplication::sendEvent(win, &r);
        }
    } else if (s.startsWith(QLatin1String("key:"))) {
        const QKeyCombination k = QKeySequence::fromString(arg)[0];
        QKeyEvent p(QEvent::KeyPress, k.key(), k.keyboardModifiers()), r(QEvent::KeyRelease, k.key(), k.keyboardModifiers());
        QCoreApplication::sendEvent(win, &p);
        QCoreApplication::sendEvent(win, &r);
    } else if (s.startsWith(QLatin1String("click:")) || s.startsWith(QLatin1String("dclick:")) || s.startsWith(QLatin1String("drag:"))) {
        const QPointF a(n[0], n[1]), b = s.startsWith(QLatin1String("drag:")) ? QPointF(n[2], n[3]) : a;
        mouse(QEvent::MouseMove, a, Qt::NoButton, Qt::NoButton);
        for (int i = 0; i < (s.startsWith(QLatin1Char('d')) && a == b ? 2 : 1); i++) {
            mouse(QEvent::MouseButtonPress, a, Qt::LeftButton, Qt::LeftButton);
            for (int k = 1; a != b && k <= 8; k++)
                mouse(QEvent::MouseMove, a + (b - a) * k / 8, Qt::NoButton, Qt::LeftButton);
            mouse(QEvent::MouseButtonRelease, b, Qt::LeftButton, Qt::NoButton);
        }
    } else if (s.startsWith(QLatin1String("move:"))) {
        mouse(QEvent::MouseMove, {n[0], n[1]}, Qt::NoButton, Qt::NoButton);
    } else if (s.startsWith(QLatin1String("wheel:"))) {
        wheel({n[0], n[1]}, {}, {0, int(n[2])}, Qt::NoScrollPhase, 0);
    } else if (s.startsWith(QLatin1String("flick:"))) {
        // A touchpad flick: 10 steps 8 ms apart, then the fingers lift.
        for (int i = 0; i < 10; i++)
            wheel({n[0], n[1]}, {0, int(n[2])}, {0, int(n[2])}, i ? Qt::ScrollUpdate : Qt::ScrollBegin, 1000 + i * 8);
        wheel({n[0], n[1]}, {}, {}, Qt::ScrollEnd, 1084);
    } else if (s.startsWith(QLatin1String("resize:"))) {
        win->resize(int(n[0]), int(n[1]));
    } else if (s.startsWith(QLatin1String("grab:"))) {
        // The window as docview draws it, whatever the compositor shows of it.
        win->grabWindow().save(arg);
    } else if (s.startsWith(QLatin1String("expose:"))) {
        // What a workspace change does: expose:0 hides the window from Qt, expose:1 shows it.
        using Expose = bool (*)(QWindow *, const QRegion &);
        const auto f = reinterpret_cast<Expose>(QLibrary::resolve(QStringLiteral("Qt6Gui"), 6, "_ZN22QWindowSystemInterface17handleExposeEventINS_19SynchronousDeliveryEEEbP7QWindowRK7QRegion"));
        if (f)
            f(win, n[0] ? QRegion(QRect(QPoint(), win->size())) : QRegion());
        else
            fprintf(stderr, "expose: not available\n");
    } else if (s.startsWith(QLatin1String("bench:")) && shell->view) {
        shell->view->works = shell->view->worst = 0;
        shell->view->frames = 0;
        shell->view->glideBy({0, arg.toDouble()});
        QTimer::singleShot(2500, win, [] {
            const auto *v = shell->view;
            fprintf(stderr, "bench: %d frames, %.2f ms each on average, %.2f ms worst\n", v->frames, v->works / qMax(1, v->frames), v->worst);
        });
        wait = 2600;
    } else {
        shell->run(s.section(QLatin1Char(' '), 0, 0), s.section(QLatin1Char(' '), 1));
    }
    QTimer::singleShot(wait, win, [win, steps] { script(win, steps); });
}

static void resources() { Q_INIT_RESOURCE(docview); }

std::int32_t run_shell(rust::Box<App> app) {
    resources();
    QElapsedTimer t;
    t.start();
    QCoreApplication::setApplicationName(QStringLiteral("docview"));
    QGuiApplication::setDesktopFileName(QStringLiteral("dev.docview.app"));
    int argc = 1;
    char name[] = "docview";
    char *argv[] = {name, nullptr};
    QGuiApplication gui(argc, argv);
    QFont font(QStringLiteral("Inter"));
    for (auto *f : {":/fonts/Inter-Regular.ttf", ":/fonts/Inter-Medium.ttf"})
        QFontDatabase::addApplicationFont(QLatin1String(f));
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);

    int code = 0;
    {
        Shell s(std::move(app));
        shell = &s;
        auto *hints = QGuiApplication::styleHints();
        const auto dark = [hints] { return hints->colorScheme() != Qt::ColorScheme::Light; };
        s.core->desktop_theme(dark());
        QObject::connect(hints, &QStyleHints::colorSchemeChanged, &s, [&] { s.call([&](App &a) { a.desktop_theme(dark()); }); });
        // The state must exist before the interface binds to it. This opens the document too.
        s.run(QStringLiteral("start"));
        const QString family = s.pal.value(QStringLiteral("font")).toString();
        font.setFamilies({family.isEmpty() ? QStringLiteral("Inter") : family, QStringLiteral("Inter")});
        font.setPixelSize(13);
        QGuiApplication::setFont(font);

        qmlRegisterType<PageView>("Docview", 1, 0, "PageView");
        QQmlApplicationEngine engine;
        engine.addImageProvider(QStringLiteral("icon"), new IconProvider);
        engine.addImageProvider(QStringLiteral("thumb"), new ThumbProvider);
        auto *ctx = engine.rootContext();
        ctx->setContextProperty(QStringLiteral("app"), &s);
        ctx->setContextProperty(QStringLiteral("ui"), &s.ui);
        ctx->setContextProperty(QStringLiteral("pal"), &s.pal);
        ctx->setContextProperty(QStringLiteral("tips"), &s.tips);
        engine.load(QUrl(QStringLiteral("qrc:/qml/Main.qml")));
        auto *win = engine.rootObjects().isEmpty() ? nullptr : qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        if (!win)
            return 1;
        if (const QStringList wh = qEnvironmentVariable("DOCVIEW_SIZE").split(QLatin1Char('x')); wh.size() == 2)
            win->resize(wh[0].toInt(), wh[1].toInt());
        s.attach(win);
        // Chromium hands its pages over as dma-bufs. The device is made now, before anyone knows
        // whether a web page will be opened, so ask for what that takes (pages stay blank without).
        QQuickGraphicsConfiguration gpu = win->graphicsConfiguration();
        gpu.setDeviceExtensions({"VK_KHR_external_memory_fd", "VK_EXT_external_memory_dma_buf", "VK_EXT_image_drm_format_modifier"});
        win->setGraphicsConfiguration(gpu);
        // First in line for this signal, so ahead of the web view's own handler.
        QObject::connect(win, &QQuickWindow::sceneGraphAboutToStop, win, [win] { keepPage(win, win->contentItem()); }, Qt::DirectConnection);
        win->show();
        s.noPlugins();
        if (debug_on()) {
            fprintf(stderr, "window after %lld ms\n", t.elapsed());
            QObject::connect(win, &QQuickWindow::frameSwapped, &s, [&t] { fprintf(stderr, "first frame after %lld ms\n", t.elapsed()); }, Qt::SingleShotConnection);
        }
        if (const QString steps = qEnvironmentVariable("DOCVIEW_RUN"); !steps.isEmpty())
            QTimer::singleShot(700, win, [win, steps] { script(win, steps.split(QLatin1Char(';'), Qt::SkipEmptyParts)); });
        code = QGuiApplication::exec();
        // The interface goes first and still talks to the shell, which goes last.
    }
    shell = nullptr;
    return code;
}

#include "shell.moc"
