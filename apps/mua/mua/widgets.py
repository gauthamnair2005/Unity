"""
MUA (Modern Unity App) Declarative Widget Library
Components styled to match Unity 7's Dash & Shutdown Prompt Chameleon Glass:
  - Authentic Unity 7 Dash SVG window buttons (close/minimize/maximize/unmaximize)
  - Automatic X11 `_UNITY_MUA_GLASS = 1` property so Unity 7.8's Top Panel switches
    into Chameleon blurred translucent glass when maximized/fullscreen
  - Authentic Dash search bar (search_magnify.svg / search_close.svg)
  - Authentic Dash bottom Lens bar with downward white triangle pip above active icon
"""

import ctypes
import json
import os
import subprocess
import time
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
try:
    gi.require_version("GdkX11", "3.0")
    from gi.repository import GdkX11
except Exception:
    GdkX11 = None

from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, Pango

from .chameleon import ChameleonEngine
from .snap_layouts import MuaSnapLayoutsPopup, snap_gtk_window
from .theme import UNITY_ICON_DIR, install_mua_css, paint_mua_glass, update_mua_accent_css


def _mua_animation_settings():
    """Read animations_enabled and animation_duration_ms from tweak.json safely."""
    enabled = True
    dur_ms = 160
    try:
        p = os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "unity-7.8", "tweak.json")
        if os.path.isfile(p):
            with open(p, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                if "animations_enabled" in data:
                    enabled = str(data.get("animations_enabled", "true")).strip().lower() not in ("false", "0", "no", "off")
                if "animation_duration_ms" in data:
                    dur_ms = max(70, min(360, int(float(data.get("animation_duration_ms", 160)))))
    except Exception:
        pass
    return enabled, dur_ms


def _animate_window_fade_in(win, duration_ms=None):
    """Smooth cubic ease-out open animation for MUA windows and dialogs with edge-case guards."""
    enabled, cfg_dur = _mua_animation_settings()
    if not enabled:
        try:
            win.set_opacity(1.0)
        except Exception:
            pass
        return
    prev = getattr(win, "_mua_fade_tid", 0)
    if prev:
        try:
            GLib.source_remove(prev)
        except Exception:
            pass
        win._mua_fade_tid = 0
    dur = max(0.08, (duration_ms if duration_ms is not None else cfg_dur) / 1000.0)
    start = time.monotonic()
    try:
        win.set_opacity(0.08)
    except Exception:
        return

    def _step():
        try:
            if not win.get_visible():
                win._mua_fade_tid = 0
                win.set_opacity(1.0)
                return False
            t = min(1.0, max(0.0, (time.monotonic() - start) / dur))
            ease = 1.0 - (1.0 - t) ** 3
            win.set_opacity(0.08 + 0.92 * ease)
            if t >= 1.0:
                win._mua_fade_tid = 0
                win.set_opacity(1.0)
                return False
            return True
        except Exception:
            win._mua_fade_tid = 0
            return False

    win._mua_fade_tid = GLib.timeout_add(16, _step)


def _find_unity_asset(filename):
    for d in (UNITY_ICON_DIR, "/usr/share/unity/icons"):
        p = os.path.join(d, filename)
        if os.path.isfile(p):
            return p
    return None


def _load_pixbuf(path, size):
    if path and os.path.isfile(path):
        try:
            return GdkPixbuf.Pixbuf.new_from_file_at_scale(path, size, size, True)
        except Exception:
            return None
    return None


def _load_icon_widget(icon_spec, size=32):
    """Loads either an SVG/PNG path or a themed icon cleanly."""
    if icon_spec and os.path.isfile(icon_spec):
        pb = _load_pixbuf(icon_spec, size)
        if pb is not None:
            return Gtk.Image.new_from_pixbuf(pb)
    img = Gtk.Image.new_from_icon_name(icon_spec or "applications-system-symbolic", Gtk.IconSize.DIALOG)
    img.set_pixel_size(size)
    return img


_X11_LIB = None
_X11_DPY = None
_X11_ATOMS = {}


def _get_x11_handle():
    global _X11_LIB, _X11_DPY
    if _X11_DPY:
        return _X11_LIB, _X11_DPY
    try:
        x11 = ctypes.CDLL("libX11.so.6")
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        x11.XInternAtom.restype = ctypes.c_ulong
        x11.XChangeProperty.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_ulong,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_void_p,
            ctypes.c_int,
        ]
        x11.XChangeProperty.restype = ctypes.c_int
        x11.XFlush.argtypes = [ctypes.c_void_p]
        dpy = x11.XOpenDisplay(None)
        if dpy:
            _X11_LIB = x11
            _X11_DPY = dpy
            return x11, dpy
    except Exception:
        pass
    return None, None


def _set_x11_cardinal_property(gdk_window, prop_name, value):
    """Sets a 32-bit XA_CARDINAL X11 property on a top-level GdkWindow (cached Display* for 60 FPS animations)."""
    if gdk_window is None or GdkX11 is None:
        return False
    try:
        xid = int(gdk_window.get_xid())
    except Exception:
        return False
    if xid <= 0:
        return False

    try:
        x11, dpy = _get_x11_handle()
        if x11 and dpy:
            atom = _X11_ATOMS.get(prop_name)
            if not atom:
                atom = x11.XInternAtom(dpy, prop_name.encode("ascii"), 0)
                _X11_ATOMS[prop_name] = atom
            xa_cardinal = 6
            prop_mode_replace = 0
            data = ctypes.c_ulong(int(value))
            x11.XChangeProperty(dpy, xid, atom, xa_cardinal, 32, prop_mode_replace, ctypes.byref(data), 1)
            x11.XFlush(dpy)
            return True
    except Exception:
        pass

    try:
        subprocess.run(
            ["xprop", "-id", str(xid), "-f", prop_name, "32c", "-set", prop_name, str(int(value))],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=2,
            check=False,
        )
        return True
    except Exception:
        return False


def _set_x11_mua_glass_property(gdk_window, value=1, radius=10):
    """
    Sets `_UNITY_MUA_GLASS = 1` and `_UNITY_MUA_RADIUS = radius` on the X11 window so
    Unity 7.8's Compiz shell renders real-time GPU Gaussian backdrop blur behind the
    window and merges its Top Panel controls & Chameleon glass on maximize.
    """
    ok = _set_x11_cardinal_property(gdk_window, "_UNITY_MUA_GLASS", value)
    _set_x11_cardinal_property(gdk_window, "_UNITY_MUA_RADIUS", int(round(radius)))
    return ok


class MuaDashButton(Gtk.EventBox):
    """
    Authentic Unity 7 Dash window control button rendered directly from Unity's
    `{close,minimize,maximize,unmaximize}_dash{,_prelight,_pressed}.svg` assets.
    """

    def __init__(self, kind, on_click=None, tooltip="", size=19):
        super().__init__()
        self.set_visible_window(False)
        self.set_above_child(True)
        self._size = size
        self._on_click = on_click
        self._hovered = False
        self._pressed = False
        self._pixbufs = {}
        self._img = Gtk.Image()
        self.add(self._img)

        self.set_kind(kind)
        if tooltip:
            self.set_tooltip_text(tooltip)

        self.add_events(
            Gdk.EventMask.ENTER_NOTIFY_MASK
            | Gdk.EventMask.LEAVE_NOTIFY_MASK
            | Gdk.EventMask.BUTTON_PRESS_MASK
            | Gdk.EventMask.BUTTON_RELEASE_MASK
        )
        self.connect("enter-notify-event", self._on_enter)
        self.connect("leave-notify-event", self._on_leave)
        self.connect("button-press-event", self._on_press)
        self.connect("button-release-event", self._on_release)

    def set_kind(self, kind):
        self._kind = kind
        self._pixbufs = {
            "normal": _load_pixbuf(_find_unity_asset(f"{kind}_dash.svg"), self._size),
            "prelight": _load_pixbuf(_find_unity_asset(f"{kind}_dash_prelight.svg"), self._size),
            "pressed": _load_pixbuf(_find_unity_asset(f"{kind}_dash_pressed.svg"), self._size),
        }
        self._refresh()

    def _refresh(self):
        state = "pressed" if self._pressed else ("prelight" if self._hovered else "normal")
        pb = self._pixbufs.get(state) or self._pixbufs.get("normal")
        if pb is not None:
            self._img.set_from_pixbuf(pb)

    def _on_enter(self, _w, _ev):
        self._hovered = True
        self._refresh()
        return False

    def _on_leave(self, _w, _ev):
        self._hovered = False
        self._pressed = False
        self._refresh()
        return False

    def _on_press(self, _w, ev):
        if ev.button == 1:
            self._pressed = True
            self._refresh()
            return True
        return False

    def _on_release(self, _w, ev):
        if ev.button == 1:
            was_pressed = self._pressed
            self._pressed = False
            self._refresh()
            if was_pressed and self._hovered and self._on_click:
                self._on_click()
            return True
        return False


class MuaApplication(Gtk.Application):
    """Base application class for all Modern Unity Apps (MUA) with deep-link CLI routing."""

    def __init__(self, app_id, **kwargs):
        flags = kwargs.pop("flags", Gio.ApplicationFlags.HANDLES_COMMAND_LINE)
        super().__init__(application_id=app_id, flags=flags, **kwargs)
        self.chameleon = ChameleonEngine()
        self._pending_cli_args = None

    def do_command_line(self, command_line):
        args = list(command_line.get_arguments()[1:])
        self._pending_cli_args = args
        self.activate()
        return 0

    def consume_cli_args(self):
        args = self._pending_cli_args
        self._pending_cli_args = None
        return list(args) if args is not None else []

    def do_startup(self):
        Gtk.Application.do_startup(self)
        install_mua_css(self.chameleon.accent_hex)
        self.chameleon.connect("changed", lambda ch: update_mua_accent_css(ch.accent_hex))


class MuaWindow(Gtk.ApplicationWindow):
    """
    Chameleon-tinted translucent glass window (exact Unity 7 Dash aesthetic):
    - Uses RGBA visual + custom Cairo Chameleon glass backdrop (`dash_sheen.png` + `dash_noise.png`).
    - Exports a real Gtk.MenuBar to Unity's top panel Global Menu & Alt HUD.
    - Uses Unity's authentic Dash Close / Minimize / Maximize-Unmaximize SVG controls.
    - Sets `_UNITY_MUA_GLASS = 1` on X11 so maximizing (or pressing F11) turns Unity's
      Top Panel into matching Chameleon blurred translucent glass just like the Dash!
    """

    def __init__(self, app, title="MUA App", width=860, height=560, frameless=True, radius=8.0):
        super().__init__(application=app, title=title)
        self.app = app
        self.chameleon = getattr(app, "chameleon", None)
        if self.chameleon is None:
            self.chameleon = ChameleonEngine()
            install_mua_css(self.chameleon.accent_hex)
            if app is not None:
                try:
                    app.chameleon = self.chameleon
                except Exception:
                    pass
        self._base_radius = radius if frameless else 0.0
        self._radius = self._base_radius
        self._frameless = frameless
        self._is_maximized = False
        self._toast_timer = 0
        self._snap_hover_timer = 0
        self._snap_popup = None

        self.set_default_size(width, height)
        self.set_position(Gtk.WindowPosition.CENTER)
        self.get_style_context().add_class("mua-window")

        # Enable true per-pixel RGBA translucency
        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None:
            self.set_visual(visual)
        self.set_app_paintable(True)

        if frameless:
            self.set_decorated(False)

        self.connect("realize", self._on_realize)
        self.connect("map", self._on_first_map)
        self.connect("draw", self._on_draw)
        self.connect("window-state-event", self._on_window_state)
        self.connect("key-press-event", self._on_key_press)
        self.chameleon.connect("changed", self._on_chameleon_changed)
        self._did_open_anim = False
        self._mua_fade_tid = 0
        self._sync_contrast_class()

        self._overlay = Gtk.Overlay()
        self.add(self._overlay)

        self._root_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self._overlay.add(self._root_box)

        # Unity Global Menu / HUD bar (exported via appmenu-gtk-module on X11,
        # and directly via native GIO org.gtk.Menus / org.gtk.Actions on pure Wayland Unite!)
        self.menubar = Gtk.MenuBar()
        self._is_wayland_unite = (
            os.environ.get("UNITY_78_UNITE") == "1"
            or os.environ.get("XDG_SESSION_TYPE", "").lower() == "wayland"
        )
        if self._is_wayland_unite:
            # Never show a duplicate inline menubar inside frameless glass MUA windows on Unite
            self.menubar.set_no_show_all(True)
            self.menubar.hide()
        self._root_box.pack_start(self.menubar, False, False, 0)
        self.accel_group = Gtk.AccelGroup()
        self.add_accel_group(self.accel_group)
        self._wl_gmenu = None
        self._wl_actions = None
        self._wl_dbus_conn = None
        self._wl_menu_export_id = 0
        self._wl_action_export_id = 0
        self._wl_action_seq = 0
        self._wl_menu_path = None
        if self._is_wayland_unite:
            self._init_wayland_global_menu()

        # Authentic Unity 7 Dash frameless glass control bar (windowed only; merges into Unity Top Panel when maximized!)
        self._header_ev = None
        self.header_box = None
        self.header_bar = None
        self.btn_close = None
        self.btn_min = None
        self.btn_max = None
        if frameless:
            ev = Gtk.EventBox()
            ev.set_visible_window(False)
            ev.connect("button-press-event", self._on_header_drag)

            hdr = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            hdr.get_style_context().add_class("mua-header")

            # Unity 7 Dash left-side window controls (3px exact Dash spacing)
            btn_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=3)
            btn_row.set_valign(Gtk.Align.CENTER)

            self.btn_close = MuaDashButton("close", on_click=self.close, tooltip="Close")
            self.btn_min = MuaDashButton("minimize", on_click=self.iconify, tooltip="Minimize")
            self.btn_max = MuaDashButton(
                "maximize",
                on_click=self.toggle_maximize,
                tooltip="Maximize (Hover for Snap Layouts • F11)",
            )
            self.btn_max.connect("enter-notify-event", self._on_max_enter)
            self.btn_max.connect("leave-notify-event", self._on_max_leave)
            self.btn_max.connect("button-press-event", self._on_max_press)
            self.connect("unmap", lambda *_: self._hide_snap_popup())
            self.connect("destroy", lambda *_: self._destroy_snap_popup())

            btn_row.pack_start(self.btn_close, False, False, 0)
            btn_row.pack_start(self.btn_min, False, False, 0)
            btn_row.pack_start(self.btn_max, False, False, 0)
            hdr.pack_start(btn_row, False, False, 0)

            self.title_label = Gtk.Label(label=title)
            self.title_label.set_margin_start(6)
            self.title_label.get_style_context().add_class("mua-header-title")
            hdr.pack_start(self.title_label, False, False, 0)

            self.header_right = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            hdr.pack_end(self.header_right, False, False, 0)

            ev.add(hdr)
            self._root_box.pack_start(ev, False, False, 0)
            self._header_ev = ev
            self.header_box = hdr
            self.header_bar = hdr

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

    def _on_realize(self, _widget):
        win = self.get_window()
        if win is not None:
            _set_x11_mua_glass_property(
                win,
                1 if getattr(self.chameleon, "glass_enabled", True) else 0,
                radius=self._radius,
            )

    def _on_first_map(self, _widget):
        if not self._did_open_anim:
            self._did_open_anim = True
            _animate_window_fade_in(self)

    def _sync_contrast_class(self):
        sc = self.get_style_context()
        if self.chameleon.is_light:
            sc.add_class("mua-light")
        else:
            sc.remove_class("mua-light")

    def _on_chameleon_changed(self, *_args):
        self._sync_contrast_class()
        if self.get_realized():
            _set_x11_mua_glass_property(
                self.get_window(),
                1 if getattr(self.chameleon, "glass_enabled", True) else 0,
                radius=self._radius,
            )
        self.queue_draw()

    def _on_window_state(self, _widget, event):
        is_max = bool(event.new_window_state & (Gdk.WindowState.MAXIMIZED | Gdk.WindowState.FULLSCREEN))
        if is_max != self._is_maximized:
            self._is_maximized = is_max
            self._radius = 0.0 if is_max else self._base_radius
            # Native Unity 7 panel-merge: hide in-window titlebar & controls when maximized
            # because Unity's Chameleon Glass Top Panel takes over title + Dash buttons + Global Menu!
            if self._header_ev is not None:
                if is_max:
                    self._header_ev.hide()
                else:
                    self._header_ev.show_all()
            if self.btn_max is not None:
                self.btn_max.set_kind("unmaximize" if is_max else "maximize")
            self.queue_draw()
        return False

    def _on_key_press(self, _widget, event):
        if event.keyval == Gdk.KEY_F11:
            self.toggle_maximize()
            return True
        return False

    def _on_max_enter(self, *_args):
        if self._snap_hover_timer:
            GLib.source_remove(self._snap_hover_timer)
        if self._snap_popup is not None:
            self._snap_popup.cancel_hide()
        self._snap_hover_timer = GLib.timeout_add(360, self._show_snap_popup)
        return False

    def _on_max_leave(self, *_args):
        if self._snap_hover_timer:
            GLib.source_remove(self._snap_hover_timer)
            self._snap_hover_timer = 0
        if self._snap_popup is not None and self._snap_popup.get_visible():
            self._snap_popup.schedule_hide(240)
        return False

    def _on_max_press(self, *_args):
        self._hide_snap_popup()
        return False

    def _show_snap_popup(self):
        self._snap_hover_timer = 0
        if not self.get_visible() or self.btn_max is None or not self.btn_max.get_visible():
            return False
        if self._snap_popup is None:
            self._snap_popup = MuaSnapLayoutsPopup(
                self.chameleon,
                mode="hover",
                on_select=lambda zone: snap_gtk_window(self, zone),
            )
        win_x, win_y = self.get_position()
        alloc = self.btn_max.get_allocation()
        self._snap_popup.show_at(win_x + alloc.x - 10, win_y + alloc.y + alloc.height + 6)
        return False

    def _hide_snap_popup(self):
        if self._snap_hover_timer:
            GLib.source_remove(self._snap_hover_timer)
            self._snap_hover_timer = 0
        if self._snap_popup is not None:
            self._snap_popup.hide_now()

    def _destroy_snap_popup(self):
        self._hide_snap_popup()
        if getattr(self, "_toast_timer", 0):
            try:
                GLib.source_remove(self._toast_timer)
            except Exception:
                pass
            self._toast_timer = 0
        if getattr(self, "_mua_fade_tid", 0):
            try:
                GLib.source_remove(self._mua_fade_tid)
            except Exception:
                pass
            self._mua_fade_tid = 0
        if self._snap_popup is not None:
            try:
                self._snap_popup.destroy()
            except Exception:
                pass
            self._snap_popup = None
        self._cleanup_wayland_global_menu()

    def _init_wayland_global_menu(self):
        try:
            conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            seq = getattr(MuaWindow, "_wl_win_counter", 0)
            MuaWindow._wl_win_counter = seq + 1
            path = f"/org/unity78/menu/window/{seq}"
            self._wl_gmenu = Gio.Menu()
            self._wl_actions = Gio.SimpleActionGroup()
            self._wl_dbus_conn = conn
            self._wl_menu_path = path
            self._wl_menu_export_id = conn.export_menu_model(path, self._wl_gmenu)
            self._wl_action_export_id = conn.export_action_group(path, self._wl_actions)
        except Exception:
            self._wl_gmenu = None
            self._wl_actions = None

    def _cleanup_wayland_global_menu(self):
        conn = getattr(self, "_wl_dbus_conn", None)
        if conn is not None:
            if getattr(self, "_wl_menu_export_id", 0):
                try:
                    conn.unexport_menu_model(self._wl_menu_export_id)
                except Exception:
                    pass
                self._wl_menu_export_id = 0
            if getattr(self, "_wl_action_export_id", 0):
                try:
                    conn.unexport_action_group(self._wl_action_export_id)
                except Exception:
                    pass
                self._wl_action_export_id = 0
            self._wl_dbus_conn = None

    def toggle_maximize(self):
        """
        Toggles maximized Dash-glass mode (flush against Unity's Top Panel & Launcher,
        automatically turning Unity's Top Panel into Chameleon blurred translucent glass).
        """
        st = self.get_window().get_state() if self.get_window() else 0
        if st & Gdk.WindowState.FULLSCREEN:
            self.unfullscreen()
        elif st & Gdk.WindowState.MAXIMIZED:
            self.unmaximize()
        else:
            self.maximize()

    def _on_header_drag(self, _widget, event):
        if event.type == Gdk.EventType._2BUTTON_PRESS and event.button == 1:
            self.toggle_maximize()
            return True
        if event.button == 1:
            self.begin_move_drag(event.button, int(event.x_root), int(event.y_root), event.time)
            return True
        return False

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        draw_border = self._frameless and not self._is_maximized
        paint_mua_glass(cr, alloc.width, alloc.height, self.chameleon, radius=self._radius, draw_border=draw_border)
        return False

    def add_menu(self, label, items):
        """Register a top-level menu into Unity's Global Menu & HUD (supports optional accelerator tuple)."""
        top = Gtk.MenuItem.new_with_mnemonic(label)
        sub = Gtk.Menu()
        g_sub = Gio.Menu() if getattr(self, "_wl_gmenu", None) is not None else None
        g_sec = Gio.Menu() if g_sub is not None else None
        g_sec_has_items = False

        for entry in items:
            if entry is None:
                sub.append(Gtk.SeparatorMenuItem())
                if g_sub is not None and g_sec_has_items:
                    g_sub.append_section(None, g_sec)
                    g_sec = Gio.Menu()
                    g_sec_has_items = False
            else:
                lbl = entry[0]
                cb = entry[1]
                accel = entry[2] if len(entry) > 2 else None
                mi = Gtk.MenuItem.new_with_mnemonic(lbl)
                if accel:
                    key, mods = Gtk.accelerator_parse(accel)
                    if key:
                        mi.add_accelerator("activate", self.accel_group, key, mods, Gtk.AccelFlags.VISIBLE)
                mi.connect("activate", lambda _w, fn=cb: fn())
                sub.append(mi)

                if g_sec is not None and self._wl_actions is not None:
                    self._wl_action_seq += 1
                    aid = f"m{self._wl_action_seq}"
                    act = Gio.SimpleAction.new(aid, None)
                    act.connect("activate", lambda _a, _p, fn=cb: GLib.idle_add(lambda: (fn(), False)[1]))
                    self._wl_actions.add_action(act)
                    gmi = Gio.MenuItem.new(lbl, f"win.{aid}")
                    if accel:
                        gmi.set_attribute_value("accel", GLib.Variant.new_string(accel))
                    g_sec.append_item(gmi)
                    g_sec_has_items = True

        top.set_submenu(sub)
        self.menubar.append(top)
        if g_sub is not None:
            if g_sec_has_items:
                g_sub.append_section(None, g_sec)
            self._wl_gmenu.append_submenu(label, g_sub)

    def set_lens_bar(self, lens_bar):
        self._root_box.pack_end(lens_bar, False, False, 0)

    set_bottom_bar = set_lens_bar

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
    """Authentic Unity 7 Dash translucent search input with search_magnify & search_close SVGs."""

    def __init__(self, placeholder="Search…", on_changed=None, on_activate=None):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.get_style_context().add_class("mua-search-wrap")

        mag_path = _find_unity_asset("search_magnify.svg")
        mag_widget = _load_icon_widget(mag_path or "edit-find-symbolic", 20)
        mag_widget.set_valign(Gtk.Align.CENTER)
        self.pack_start(mag_widget, False, False, 2)

        self.entry = Gtk.Entry()
        self.entry.set_has_frame(False)
        self.entry.set_placeholder_text(placeholder)
        self.entry.get_style_context().add_class("mua-search")
        self.entry.connect("focus-in-event", lambda *_: (self.get_style_context().add_class("mua-search-focused"), False)[1])
        self.entry.connect("focus-out-event", lambda *_: (self.get_style_context().remove_class("mua-search-focused"), False)[1])
        self.pack_start(self.entry, True, True, 0)

        clear_ev = Gtk.EventBox()
        clear_ev.set_visible_window(False)
        clear_path = _find_unity_asset("search_close.svg")
        clear_img = _load_icon_widget(clear_path or "edit-clear-symbolic", 16)
        clear_ev.add(clear_img)
        clear_ev.set_valign(Gtk.Align.CENTER)
        clear_ev.set_no_show_all(True)
        clear_ev.connect("button-press-event", lambda *_: (self.entry.set_text(""), True)[1])
        self.pack_end(clear_ev, False, False, 2)
        self._clear_ev = clear_ev

        def _changed(e):
            txt = e.get_text()
            self._clear_ev.set_visible(bool(txt))
            if on_changed:
                on_changed(txt)

        self.entry.connect("changed", _changed)
        if on_activate:
            self.entry.connect("activate", lambda e: on_activate(e.get_text()))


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


class MuaComboRow(Gtk.Box):
    """Sleek MUA glass dropdown selector row."""

    def __init__(self, title, options, active_id=None, subtitle="", on_change=None):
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

        self.combo = Gtk.ComboBoxText()
        self.combo.set_valign(Gtk.Align.CENTER)
        for item in options:
            if isinstance(item, (tuple, list)) and len(item) >= 2:
                self.combo.append(str(item[0]), str(item[1]))
            else:
                self.combo.append(str(item), str(item))
        if active_id is not None:
            self.combo.set_active_id(str(active_id))
        if self.combo.get_active() < 0 and options:
            self.combo.set_active(0)
        if on_change:
            self.combo.connect("changed", lambda cb: on_change(cb.get_active_id() or cb.get_active_text() or ""))
        self.pack_end(self.combo, False, False, 0)


class _DashLensPip(Gtk.DrawingArea):
    """Draws Unity 7 Dash's tiny crisp white downward triangle pip above the active lens icon."""

    def __init__(self):
        super().__init__()
        self.active = False
        self.set_size_request(12, 7)
        self.connect("draw", self._on_draw)

    def set_active(self, active):
        self.active = bool(active)
        self.queue_draw()

    def _on_draw(self, widget, cr):
        if not self.active:
            return False
        alloc = widget.get_allocation()
        cx = alloc.width / 2.0
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.96)
        cr.move_to(cx - 4.5, 1.0)
        cr.line_to(cx + 4.5, 1.0)
        cr.line_to(cx, 6.0)
        cr.close_path()
        cr.fill()
        return False


class MuaLensBar(Gtk.Box):
    """
    Authentic Unity 7 Dash bottom lens navigation bar:
    pure white flat monochrome icons with the signature white triangle pip above the active lens.
    """

    def __init__(self, lenses, on_select, show_labels=True):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        self.get_style_context().add_class("mua-lens-bar")
        self.set_halign(Gtk.Align.FILL)
        inner = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=14)
        inner.set_halign(Gtk.Align.CENTER)
        self.pack_start(inner, True, True, 0)

        self._buttons = {}
        self._pips = {}
        self._on_select = on_select
        for lid, title, icon in lenses:
            btn = Gtk.Button()
            btn.get_style_context().add_class("mua-lens-btn")
            btn.set_tooltip_text(title)

            col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
            col.set_halign(Gtk.Align.CENTER)
            pip = _DashLensPip()
            col.pack_start(pip, False, False, 0)

            hb = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            hb.set_halign(Gtk.Align.CENTER)
            hb.pack_start(_load_icon_widget(icon, 20), False, False, 0)
            if show_labels:
                lbl = Gtk.Label(label=title)
                hb.pack_start(lbl, False, False, 0)
            col.pack_start(hb, False, False, 0)

            btn.add(col)
            btn.connect("clicked", lambda _b, k=lid: self.select(k))
            inner.pack_start(btn, False, False, 0)
            self._buttons[lid] = btn
            self._pips[lid] = pip

    def set_active(self, lid):
        """Highlight active lens button & pip without re-invoking the on_select callback."""
        for k, b in self._buttons.items():
            sc = b.get_style_context()
            is_sel = k == lid
            if is_sel:
                sc.add_class("mua-lens-active")
            else:
                sc.remove_class("mua-lens-active")
            self._pips[k].set_active(is_sel)

    def select(self, lid):
        self.set_active(lid)
        if self._on_select:
            self._on_select(lid)


class MuaDialog(Gtk.Window):
    """
    Authentic Unity Shutdown-Prompt style Chameleon translucent glass dialog.
    Centered, frameless glass with crisp 1px white inner hairline & circular action buttons.
    """

    def __init__(self, parent, chameleon, title, message=None, actions=None):
        if isinstance(chameleon, str) and actions is None:
            actions = message if message is not None else []
            message = title
            title = chameleon
            chameleon = getattr(parent, "chameleon", None) or ChameleonEngine()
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
        if visual is not None:
            self.set_visual(visual)
        self.set_app_paintable(True)
        self.connect(
            "realize",
            lambda *_: _set_x11_mua_glass_property(
                self.get_window(),
                1 if getattr(self.chameleon, "glass_enabled", True) else 0,
                radius=10,
            ),
        )
        self.connect("draw", self._on_draw)
        self.connect("map", lambda *_: _animate_window_fade_in(self, duration_ms=145))
        self.connect("key-press-event", self._on_key)
        self._cham_hid = self.chameleon.connect("changed", self._on_chameleon_changed)
        def _on_destroy(*_):
            if getattr(self, "_mua_fade_tid", 0):
                try:
                    GLib.source_remove(self._mua_fade_tid)
                except Exception:
                    pass
                self._mua_fade_tid = 0
            if self._cham_hid:
                try:
                    self.chameleon.disconnect(self._cham_hid)
                except Exception:
                    pass
                self._cham_hid = 0
        self.connect("destroy", _on_destroy)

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

    def _on_chameleon_changed(self, *_args):
        if self.get_realized():
            _set_x11_mua_glass_property(
                self.get_window(),
                1 if getattr(self.chameleon, "glass_enabled", True) else 0,
                radius=10,
            )
        self.queue_draw()

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        paint_mua_glass(cr, alloc.width, alloc.height, self.chameleon, radius=10.0, draw_border=True)
        return False

    def _on_key(self, _w, ev):
        if ev.keyval == Gdk.KEY_Escape:
            self.destroy()
            return True
        return False
