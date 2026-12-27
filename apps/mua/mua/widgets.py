"""
MUA (Modern Unity App) Declarative Widget Library
Components styled to match Unity 7's Dash & Shutdown Prompt Chameleon Glass.
"""

import os
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, Pango

from .chameleon import ChameleonEngine
from .theme import install_mua_css, paint_mua_glass


def _load_icon_widget(icon_spec, size=32):
    """Loads either an SVG/PNG path or a themed icon cleanly."""
    if icon_spec and os.path.isfile(icon_spec):
        try:
            pb = GdkPixbuf.Pixbuf.new_from_file_at_scale(icon_spec, size, size, True)
            return Gtk.Image.new_from_pixbuf(pb)
        except Exception:
            pass
    img = Gtk.Image.new_from_icon_name(icon_spec or "applications-system-symbolic", Gtk.IconSize.DIALOG)
    img.set_pixel_size(size)
    return img


class MuaApplication(Gtk.Application):
    """Base application class for all Modern Unity Apps (MUA)."""

    def __init__(self, app_id, **kwargs):
        super().__init__(application_id=app_id, flags=Gio.ApplicationFlags.FLAGS_NONE, **kwargs)
        self.chameleon = ChameleonEngine()

    def do_startup(self):
        Gtk.Application.do_startup(self)
        install_mua_css()


class MuaWindow(Gtk.ApplicationWindow):
    """
    Chameleon-tinted translucent glass window (Unity Dash / Shutdown prompt aesthetic).
    - Uses RGBA visual + custom Cairo Chameleon glass backdrop.
    - Exports a real Gtk.MenuBar to Unity's top panel Global Menu & HUD.
    - Supports both clean frameless glass chrome (Shutdown/Dash look, drag-to-move)
      and standard Compiz-decorated glass mode.
    """

    def __init__(self, app, title="MUA App", width=860, height=560, frameless=True, radius=8.0):
        super().__init__(application=app, title=title)
        self.app = app
        self.chameleon = app.chameleon
        self._radius = radius if frameless else 0.0
        self._frameless = frameless
        self._toast_timer = 0

        self.set_default_size(width, height)
        self.set_position(Gtk.WindowPosition.CENTER)
        self.get_style_context().add_class("mua-window")

        # Enable true per-pixel RGBA translucency
        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None and screen.is_composited():
            self.set_visual(visual)
        self.set_app_paintable(True)

        if frameless:
            self.set_decorated(False)

        self.connect("draw", self._on_draw)
        self.chameleon.connect("changed", lambda *_: self.queue_draw())

        self._overlay = Gtk.Overlay()
        self.add(self._overlay)

        self._root_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self._overlay.add(self._root_box)

        # Unity Global Menu / HUD bar (exported via appmenu-gtk-module to top panel & Alt HUD)
        self.menubar = Gtk.MenuBar()
        self._root_box.pack_start(self.menubar, False, False, 0)

        # Optional frameless Dash/Shutdown glass header with Unity window controls & drag support
        self.header_box = None
        if frameless:
            ev = Gtk.EventBox()
            ev.set_visible_window(False)
            ev.connect("button-press-event", self._on_header_drag)

            hdr = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            hdr.get_style_context().add_class("mua-header")

            # Classic Unity left-side window controls (Close, Minimize, Maximize)
            btn_close = Gtk.Button(label="×")
            btn_close.get_style_context().add_class("mua-win-btn")
            btn_close.get_style_context().add_class("mua-win-close")
            btn_close.set_tooltip_text("Close")
            btn_close.connect("clicked", lambda *_: self.close())

            btn_min = Gtk.Button(label="−")
            btn_min.get_style_context().add_class("mua-win-btn")
            btn_min.set_tooltip_text("Minimize")
            btn_min.connect("clicked", lambda *_: self.iconify())

            btn_max = Gtk.Button(label="+")
            btn_max.get_style_context().add_class("mua-win-btn")
            btn_max.set_tooltip_text("Maximize / Restore")
            btn_max.connect("clicked", lambda *_: self._toggle_max())

            hdr.pack_start(btn_close, False, False, 0)
            hdr.pack_start(btn_min, False, False, 0)
            hdr.pack_start(btn_max, False, False, 0)

            self.title_label = Gtk.Label(label=title)
            self.title_label.set_margin_start(8)
            self.title_label.set_markup(f"<b>{GLib.markup_escape_text(title)}</b>")
            hdr.pack_start(self.title_label, False, False, 0)

            self.header_right = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            hdr.pack_end(self.header_right, False, False, 0)

            ev.add(hdr)
            self._root_box.pack_start(ev, False, False, 0)
            self.header_box = hdr

        # Main content area
        self.content_area = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self._root_box.pack_start(self.content_area, True, True, 0)

        # Floating toast pill
        self._toast_lbl = Gtk.Label(label="")
        self._toast_lbl.get_style_context().add_class("mua-toast")
        self._toast_lbl.set_halign(Gtk.Align.CENTER)
        self._toast_lbl.set_valign(Gtk.Align.END)
        self._toast_lbl.set_margin_bottom(58)
        self._toast_lbl.set_no_show_all(True)
        self._overlay.add_overlay(self._toast_lbl)

    def _toggle_max(self):
        st = self.get_window().get_state() if self.get_window() else 0
        if st & Gdk.WindowState.MAXIMIZED:
            self.unmaximize()
        else:
            self.maximize()

    def _on_header_drag(self, _widget, event):
        if event.type == Gdk.EventType._2BUTTON_PRESS and event.button == 1:
            self._toggle_max()
            return True
        if event.button == 1:
            self.begin_move_drag(event.button, int(event.x_root), int(event.y_root), event.time)
            return True
        return False

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        paint_mua_glass(cr, alloc.width, alloc.height, self.chameleon, radius=self._radius, draw_border=self._frameless)
        return False

    def add_menu(self, label, items):
        """Register a top-level menu into Unity's Global Menu & HUD."""
        top = Gtk.MenuItem.new_with_mnemonic(label)
        sub = Gtk.Menu()
        for entry in items:
            if entry is None:
                sub.append(Gtk.SeparatorMenuItem())
            else:
                lbl, cb = entry
                mi = Gtk.MenuItem.new_with_mnemonic(lbl)
                mi.connect("activate", lambda _w, fn=cb: fn())
                sub.append(mi)
        top.set_submenu(sub)
        self.menubar.append(top)

    def set_lens_bar(self, lens_bar):
        self._root_box.pack_end(lens_bar, False, False, 0)

    def show_toast(self, message, duration_ms=2200):
        self._toast_lbl.set_text(message)
        self._toast_lbl.show()
        if self._toast_timer:
            GLib.source_remove(self._toast_timer)
        self._toast_timer = GLib.timeout_add(duration_ms, self._hide_toast)

    def _hide_toast(self):
        self._toast_timer = 0
        self._toast_lbl.hide()
        return False


class MuaSearchBar(Gtk.Box):
    """Authentic Unity Dash translucent search input pill."""

    def __init__(self, placeholder="Search…", on_changed=None):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.entry = Gtk.Entry()
        self.entry.set_placeholder_text(placeholder)
        self.entry.set_icon_from_icon_name(Gtk.EntryIconPosition.PRIMARY, "edit-find-symbolic")
        self.entry.set_icon_from_icon_name(Gtk.EntryIconPosition.SECONDARY, "edit-clear-symbolic")
        self.entry.get_style_context().add_class("mua-search")
        self.entry.connect("icon-press", self._on_icon)
        if on_changed:
            self.entry.connect("changed", lambda e: on_changed(e.get_text()))
        self.pack_start(self.entry, True, True, 0)

    def _on_icon(self, entry, pos, _ev):
        if pos == Gtk.EntryIconPosition.SECONDARY:
            entry.set_text("")


class MuaSectionHeader(Gtk.Box):
    """Dash-style section header with pure white icon + title + optional right detail."""

    def __init__(self, title, icon=None, right_text=""):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.set_margin_top(6)
        self.set_margin_bottom(4)
        if icon:
            self.pack_start(_load_icon_widget(icon, 18), False, False, 0)
        lbl = Gtk.Label(label=title, xalign=0)
        lbl.get_style_context().add_class("mua-section-title")
        self.pack_start(lbl, False, False, 0)
        if right_text:
            r = Gtk.Label(label=right_text, xalign=1)
            r.get_style_context().add_class("mua-dim")
            self.pack_end(r, False, False, 0)


class MuaTile(Gtk.Button):
    """Unity Dash translucent glass tile."""

    def __init__(self, title, subtitle="", icon=None, on_click=None, keywords=""):
        super().__init__()
        self.title_text = title
        self.subtitle_text = subtitle
        self.keywords = f"{title} {subtitle} {keywords}".lower()
        self.get_style_context().add_class("mua-tile")
        self.set_size_request(132, 108)

        vb = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        vb.set_halign(Gtk.Align.CENTER)
        vb.set_valign(Gtk.Align.CENTER)
        vb.pack_start(_load_icon_widget(icon, 36), False, False, 0)

        lbl = Gtk.Label(label=title)
        lbl.set_ellipsize(Pango.EllipsizeMode.END)
        lbl.set_max_width_chars(16)
        vb.pack_start(lbl, False, False, 0)

        if subtitle:
            sub = Gtk.Label(label=subtitle)
            sub.get_style_context().add_class("mua-dim")
            sub.set_ellipsize(Pango.EllipsizeMode.END)
            sub.set_max_width_chars(18)
            sub.set_markup(f"<small>{GLib.markup_escape_text(subtitle)}</small>")
            vb.pack_start(sub, False, False, 0)

        self.add(vb)
        if on_click:
            self.connect("clicked", lambda *_: on_click())


class MuaTileGrid(Gtk.FlowBox):
    """Responsive Dash-style grid of MuaTiles with live search filtering."""

    def __init__(self, max_cols=5):
        super().__init__()
        self.set_selection_mode(Gtk.SelectionMode.NONE)
        self.set_homogeneous(True)
        self.set_max_children_per_line(max_cols)
        self.set_min_children_per_line(2)
        self.set_column_spacing(10)
        self.set_row_spacing(10)
        self.set_valign(Gtk.Align.START)
        self._tiles = []

    def add_tile(self, tile):
        self._tiles.append(tile)
        self.add(tile)

    def filter_text(self, query):
        q = (query or "").strip().lower()
        for child in self.get_children():
            t = child.get_child()
            vis = (not q) or (q in getattr(t, "keywords", ""))
            child.set_visible(vis)


class MuaActionCircle(Gtk.Box):
    """Authentic Unity Shutdown-Dialog circular glass action button with caption."""

    def __init__(self, label, icon, on_click=None):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.set_halign(Gtk.Align.CENTER)
        btn = Gtk.Button()
        btn.get_style_context().add_class("mua-circle-btn")
        btn.set_halign(Gtk.Align.CENTER)
        btn.add(_load_icon_widget(icon, 28))
        if on_click:
            btn.connect("clicked", lambda *_: on_click())
        self.pack_start(btn, False, False, 0)

        lbl = Gtk.Label(label=label)
        lbl.set_justify(Gtk.Justification.CENTER)
        self.pack_start(lbl, False, False, 0)


class MuaGlassCard(Gtk.Box):
    """Frosted translucent panel card."""

    def __init__(self, spacing=8):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=spacing)
        self.get_style_context().add_class("mua-card")


class MuaSwitchRow(Gtk.Box):
    """Sleek MUA glass toggle row."""

    def __init__(self, title, subtitle="", active=False, on_toggle=None):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        vb = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        lbl = Gtk.Label(label=title, xalign=0)
        vb.pack_start(lbl, False, False, 0)
        if subtitle:
            sub = Gtk.Label(xalign=0)
            sub.get_style_context().add_class("mua-dim")
            sub.set_markup(f"<small>{GLib.markup_escape_text(subtitle)}</small>")
            vb.pack_start(sub, False, False, 0)
        self.pack_start(vb, True, True, 0)

        self.switch = Gtk.Switch()
        self.switch.set_valign(Gtk.Align.CENTER)
        self.switch.set_active(active)
        self.switch.get_style_context().add_class("mua-switch")
        if on_toggle:
            self.switch.connect("notify::active", lambda sw, _: on_toggle(sw.get_active()))
        self.pack_end(self.switch, False, False, 0)


class MuaSliderRow(Gtk.Box):
    """Sleek MUA glass slider row."""

    def __init__(self, title, min_v, max_v, step, value, fmt=lambda v: f"{int(v)}", on_change=None):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        lbl = Gtk.Label(label=title, xalign=0)
        lbl.set_width_chars(18)
        self.pack_start(lbl, False, False, 0)

        self.scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, min_v, max_v, step)
        self.scale.set_draw_value(False)
        self.scale.set_value(value)
        self.scale.get_style_context().add_class("mua-slider")
        self.pack_start(self.scale, True, True, 0)

        self.val_lbl = Gtk.Label(label=fmt(value), xalign=1)
        self.val_lbl.set_width_chars(6)
        self.val_lbl.get_style_context().add_class("mua-dim")
        self.pack_end(self.val_lbl, False, False, 0)

        def _changed(sc):
            v = sc.get_value()
            self.val_lbl.set_text(fmt(v))
            if on_change:
                on_change(v)

        self.scale.connect("value-changed", _changed)


class MuaLensBar(Gtk.Box):
    """Authentic Unity Dash bottom lens navigation bar with flat white icons."""

    def __init__(self, lenses, on_select):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        self.get_style_context().add_class("mua-lens-bar")
        self.set_halign(Gtk.Align.FILL)
        inner = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        inner.set_halign(Gtk.Align.CENTER)
        self.pack_start(inner, True, True, 0)

        self._buttons = {}
        self._on_select = on_select
        for lid, title, icon in lenses:
            btn = Gtk.Button()
            btn.get_style_context().add_class("mua-lens-btn")
            btn.set_tooltip_text(title)
            hb = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            hb.pack_start(_load_icon_widget(icon, 18), False, False, 0)
            hb.pack_start(Gtk.Label(label=title), False, False, 0)
            btn.add(hb)
            btn.connect("clicked", lambda _b, k=lid: self.select(k))
            inner.pack_start(btn, False, False, 0)
            self._buttons[lid] = btn

    def select(self, lid):
        for k, b in self._buttons.items():
            sc = b.get_style_context()
            if k == lid:
                sc.add_class("mua-lens-active")
            else:
                sc.remove_class("mua-lens-active")
        if self._on_select:
            self._on_select(lid)


class MuaDialog(Gtk.Window):
    """
    Authentic Unity Shutdown-Prompt style Chameleon translucent glass dialog.
    Centered, frameless glass with crisp 1px white inner hairline & circular action buttons.
    """

    def __init__(self, parent, chameleon, title, message, actions):
        super().__init__(type=Gtk.WindowType.TOPLEVEL, title=title)
        self.chameleon = chameleon
        self.set_transient_for(parent)
        self.set_modal(True)
        self.set_decorated(False)
        self.set_position(Gtk.WindowPosition.CENTER_ON_PARENT)
        self.set_default_size(460, 220)
        self.get_style_context().add_class("mua-dialog")

        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None and screen.is_composited():
            self.set_visual(visual)
        self.set_app_paintable(True)
        self.connect("draw", self._on_draw)
        self.connect("key-press-event", self._on_key)

        vb = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        vb.set_border_width(22)
        self.add(vb)

        t_lbl = Gtk.Label(xalign=0)
        t_lbl.get_style_context().add_class("mua-title")
        t_lbl.set_text(title)
        vb.pack_start(t_lbl, False, False, 0)

        m_lbl = Gtk.Label(label=message, xalign=0)
        m_lbl.set_line_wrap(True)
        m_lbl.get_style_context().add_class("mua-subtitle")
        vb.pack_start(m_lbl, False, False, 0)

        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=24)
        row.set_halign(Gtk.Align.CENTER)
        row.set_margin_top(6)
        for lbl, icon, cb in actions:
            def _wrap(fn=cb):
                self.destroy()
                if fn:
                    fn()
            row.pack_start(MuaActionCircle(lbl, icon, on_click=_wrap), False, False, 0)
        vb.pack_start(row, True, True, 0)

        self.show_all()

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        paint_mua_glass(cr, alloc.width, alloc.height, self.chameleon, radius=10.0, draw_border=True)
        return False

    def _on_key(self, _w, ev):
        if ev.keyval == Gdk.KEY_Escape:
            self.destroy()
            return True
        return False
