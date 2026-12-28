"""
Unity 7.8 MUA Snap Layouts — Window Tiling Overlay & Global Drag-Mode Snap Bar
Provides Chameleon Blurred Glass Snap Layouts triggered by:
  1. Hovering over the Maximize button on MUA windows (`MuaSnapLayoutsPopup`)
  2. Dragging any window (MUA or standard X11) and holding drag or approaching the top edge (`SnapDragMonitor`)

Zones tile cleanly inside the active monitor's exact usable workarea (respecting Unity's
Top Panel and Launcher) via X11 EWMH `_NET_WM_STATE` + `_NET_MOVERESIZE_WINDOW`.
"""

import ctypes
import math
import time
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
try:
    gi.require_version("GdkX11", "3.0")
    from gi.repository import GdkX11
except Exception:
    GdkX11 = None

from gi.repository import Gdk, GLib, Gtk

from .theme import paint_mua_glass


# 6 clean tiling layouts: each item is (layout_name, [(x, y, w, h, label), ...]) in normalized [0..1] coords
SNAP_LAYOUTS = [
    ("50 / 50 Split", [
        (0.0, 0.0, 0.5, 1.0, "Left Half"),
        (0.5, 0.0, 0.5, 1.0, "Right Half"),
    ]),
    ("60 / 40 Split", [
        (0.0, 0.0, 0.6, 1.0, "Left 60%"),
        (0.6, 0.0, 0.4, 1.0, "Right 40%"),
    ]),
    ("Three Columns", [
        (0.0, 0.0, 1.0 / 3.0, 1.0, "Left Third"),
        (1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0, "Center Third"),
        (2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0, "Right Third"),
    ]),
    ("Half + Two Stacked", [
        (0.0, 0.0, 0.5, 1.0, "Left Half"),
        (0.5, 0.0, 0.5, 0.5, "Top Right"),
        (0.5, 0.5, 0.5, 0.5, "Bottom Right"),
    ]),
    ("Four Quarters", [
        (0.0, 0.0, 0.5, 0.5, "Top Left"),
        (0.5, 0.0, 0.5, 0.5, "Top Right"),
        (0.0, 0.5, 0.5, 0.5, "Bottom Left"),
        (0.5, 0.5, 0.5, 0.5, "Bottom Right"),
    ]),
    ("Focus & Maximize", [
        (0.0, 0.0, 1.0, 0.5, "Top Half"),
        (0.0, 0.5, 1.0, 0.5, "Bottom Half"),
    ]),
]


# ---------- Lightweight ctypes X11 EWMH Helpers ----------

class _XClientMessageData(ctypes.Union):
    _fields_ = [("b", ctypes.c_char * 20), ("s", ctypes.c_short * 10), ("l", ctypes.c_long * 5)]


class _XClientMessageEvent(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", _XClientMessageData),
    ]


class _XEvent(ctypes.Union):
    _fields_ = [("xclient", _XClientMessageEvent), ("pad", ctypes.c_long * 24)]


_SNAP_X11 = None
_SNAP_DPY = None
_SNAP_ATOMS = {}


def _get_x11():
    global _SNAP_X11, _SNAP_DPY
    if _SNAP_DPY:
        return _SNAP_X11, _SNAP_DPY
    try:
        x11 = ctypes.CDLL("libX11.so.6")
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        x11.XDefaultRootWindow.restype = ctypes.c_ulong
        x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        x11.XInternAtom.restype = ctypes.c_ulong
        x11.XGetWindowProperty.argtypes = [
            ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong,
            ctypes.c_long, ctypes.c_long, ctypes.c_int, ctypes.c_ulong,
            ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong),
            ctypes.POINTER(ctypes.c_void_p),
        ]
        x11.XGetWindowProperty.restype = ctypes.c_int
        x11.XFree.argtypes = [ctypes.c_void_p]
        x11.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
        x11.XSendEvent.restype = ctypes.c_int
        x11.XQueryPointer.argtypes = [
            ctypes.c_void_p, ctypes.c_ulong,
            ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong),
            ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_uint),
        ]
        x11.XQueryPointer.restype = ctypes.c_int
        x11.XTranslateCoordinates.argtypes = [
            ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong,
            ctypes.c_int, ctypes.c_int,
            ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_ulong),
        ]
        x11.XTranslateCoordinates.restype = ctypes.c_int
        x11.XFlush.argtypes = [ctypes.c_void_p]
        dpy = x11.XOpenDisplay(None)
        if dpy:
            _SNAP_X11 = x11
            _SNAP_DPY = dpy
            return x11, dpy
    except Exception:
        pass
    return None, None


def _atom(name):
    x11, dpy = _get_x11()
    if not dpy:
        return 0
    a = _SNAP_ATOMS.get(name)
    if not a:
        a = x11.XInternAtom(dpy, name.encode("ascii"), 0)
        _SNAP_ATOMS[name] = a
    return a


def _get_cardinal_list(win_id, prop_name, max_len=16):
    x11, dpy = _get_x11()
    if not dpy or not win_id:
        return []
    atom = _atom(prop_name)
    if not atom:
        return []
    act_type = ctypes.c_ulong(0)
    act_fmt = ctypes.c_int(0)
    nitems = ctypes.c_ulong(0)
    bytes_after = ctypes.c_ulong(0)
    prop = ctypes.c_void_p(0)
    rc = x11.XGetWindowProperty(
        dpy, int(win_id), atom, 0, max_len, 0, 0,  # AnyPropertyType
        ctypes.byref(act_type), ctypes.byref(act_fmt),
        ctypes.byref(nitems), ctypes.byref(bytes_after), ctypes.byref(prop),
    )
    res = []
    if rc == 0 and prop.value and act_fmt.value == 32 and nitems.value > 0:
        arr = ctypes.cast(prop.value, ctypes.POINTER(ctypes.c_ulong))
        res = [int(arr[i]) for i in range(nitems.value)]
    if prop.value:
        x11.XFree(prop.value)
    return res


def get_active_x11_window():
    x11, dpy = _get_x11()
    if not dpy:
        return 0
    root = x11.XDefaultRootWindow(dpy)
    vals = _get_cardinal_list(root, "_NET_ACTIVE_WINDOW", 1)
    return vals[0] if vals else 0


def query_pointer_state():
    """Returns (root_x, root_y, mask) or None."""
    x11, dpy = _get_x11()
    if not dpy:
        return None
    root = x11.XDefaultRootWindow(dpy)
    r_ret = ctypes.c_ulong(0)
    c_ret = ctypes.c_ulong(0)
    rx = ctypes.c_int(0)
    ry = ctypes.c_int(0)
    wx = ctypes.c_int(0)
    wy = ctypes.c_int(0)
    mask = ctypes.c_uint(0)
    if x11.XQueryPointer(dpy, root, ctypes.byref(r_ret), ctypes.byref(c_ret),
                         ctypes.byref(rx), ctypes.byref(ry),
                         ctypes.byref(wx), ctypes.byref(wy), ctypes.byref(mask)):
        return rx.value, ry.value, mask.value
    return None


def get_window_root_pos(xid):
    x11, dpy = _get_x11()
    if not dpy or not xid:
        return None
    root = x11.XDefaultRootWindow(dpy)
    dx = ctypes.c_int(0)
    dy = ctypes.c_int(0)
    child = ctypes.c_ulong(0)
    try:
        ok = x11.XTranslateCoordinates(dpy, int(xid), root, 0, 0, ctypes.byref(dx), ctypes.byref(dy), ctypes.byref(child))
        if ok:
            return dx.value, dy.value
    except Exception:
        pass
    return None


def get_monitor_workarea(px=None, py=None):
    """Return usable workarea (x, y, w, h) for the monitor containing (px, py)."""
    disp = Gdk.Display.get_default()
    mon = None
    if disp is not None:
        if px is not None and py is not None:
            mon = disp.get_monitor_at_point(int(px), int(py))
        if mon is None:
            mon = disp.get_primary_monitor() or disp.get_monitor(0)
    if mon is not None:
        wa = mon.get_workarea()
        if wa.width > 100 and wa.height > 100:
            return wa.x, wa.y, wa.width, wa.height
        g = mon.get_geometry()
        return g.x, g.y + 24, g.width, max(100, g.height - 24)
    return 0, 24, 1280, 720


def _send_ewmh_client_msg(win_id, msg_name, d0=0, d1=0, d2=0, d3=0, d4=0):
    x11, dpy = _get_x11()
    if not dpy or not win_id:
        return False
    root = x11.XDefaultRootWindow(dpy)
    ev = _XEvent()
    ev.xclient.type = 33  # ClientMessage
    ev.xclient.serial = 0
    ev.xclient.send_event = 1
    ev.xclient.display = dpy
    ev.xclient.window = int(win_id)
    ev.xclient.message_type = _atom(msg_name)
    ev.xclient.format = 32
    ev.xclient.data.l[0] = int(d0)
    ev.xclient.data.l[1] = int(d1)
    ev.xclient.data.l[2] = int(d2)
    ev.xclient.data.l[3] = int(d3)
    ev.xclient.data.l[4] = int(d4)
    substructure_mask = (1 << 20) | (1 << 19)  # SubstructureRedirectMask | SubstructureNotifyMask
    x11.XSendEvent(dpy, root, 0, substructure_mask, ctypes.byref(ev))
    x11.XFlush(dpy)
    return True


def snap_x11_window(xid, zone, monitor_point=None):
    """Snap any X11 window (by xid) into normalized zone (zx, zy, zw, zh) on the target monitor."""
    if not xid or not zone:
        return False
    zx, zy, zw, zh = zone[:4]
    px, py = monitor_point if monitor_point else (None, None)
    if px is None:
        pos = get_window_root_pos(xid)
        if pos:
            px, py = pos[0] + 60, pos[1] + 60
    wx, wy, ww, wh = get_monitor_workarea(px, py)

    max_v = _atom("_NET_WM_STATE_MAXIMIZED_VERT")
    max_h = _atom("_NET_WM_STATE_MAXIMIZED_HORZ")

    # Full maximize shortcut
    if zx <= 0.001 and zy <= 0.001 and zw >= 0.999 and zh >= 0.999:
        _send_ewmh_client_msg(xid, "_NET_WM_STATE", 1, max_v, max_h, 1, 0)
        return True

    # Remove maximized state first
    _send_ewmh_client_msg(xid, "_NET_WM_STATE", 0, max_v, max_h, 1, 0)

    # Account for decorated window frame extents (_NET_FRAME_EXTENTS: left, right, top, bottom)
    ext = _get_cardinal_list(xid, "_NET_FRAME_EXTENTS", 4)
    fl, fr, ft, fb = (ext[0], ext[1], ext[2], ext[3]) if len(ext) == 4 else (0, 0, 0, 0)

    tx = int(round(wx + zx * ww))
    ty = int(round(wy + zy * wh))
    tw = max(200, int(round(zw * ww)) - fl - fr)
    th = max(160, int(round(zh * wh)) - ft - fb)

    # StaticGravity (10) | X(1<<8) | Y(1<<9) | W(1<<10) | H(1<<11) | Source=Normal(1<<12)
    flags = 10 | (1 << 8) | (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12)
    _send_ewmh_client_msg(xid, "_NET_MOVERESIZE_WINDOW", flags, tx, ty, tw, th)
    return True


def snap_gtk_window(win, zone):
    """Snap a Gtk.Window (e.g. MuaWindow) cleanly into normalized zone (zx, zy, zw, zh)."""
    if win is None or not zone:
        return
    zx, zy, zw, zh = zone[:4]
    gdk_win = win.get_window()
    if zx <= 0.001 and zy <= 0.001 and zw >= 0.999 and zh >= 0.999:
        win.maximize()
        return

    px, py = win.get_position()
    wx, wy, ww, wh = get_monitor_workarea(px + 60, py + 60)
    tx = int(round(wx + zx * ww))
    ty = int(round(wy + zy * wh))
    tw = max(260, int(round(zw * ww)))
    th = max(200, int(round(zh * wh)))

    was_max = bool(gdk_win and (gdk_win.get_state() & (Gdk.WindowState.MAXIMIZED | Gdk.WindowState.FULLSCREEN)))
    if was_max:
        win.unfullscreen()
        win.unmaximize()

    def _apply():
        win.resize(tw, th)
        win.move(tx, ty)
        if gdk_win is not None and GdkX11 is not None:
            try:
                xid = int(gdk_win.get_xid())
                if xid > 0:
                    flags = 10 | (1 << 8) | (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12)
                    _send_ewmh_client_msg(xid, "_NET_MOVERESIZE_WINDOW", flags, tx, ty, tw, th)
            except Exception:
                pass
        return False

    if was_max:
        GLib.timeout_add(45, _apply)
    else:
        _apply()


# ---------- Chameleon Glass Snap Layouts Popup ----------

def _rounded_rect(cr, x, y, w, h, r):
    r = max(0.0, min(r, w / 2.0, h / 2.0))
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
    cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
    cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
    cr.close_path()


class MuaSnapLayoutsPopup(Gtk.Window):
    """
    Chameleon Blurred Glass Snap Layouts selector.
    - Hover mode (maximize button): compact 3x2 grid anchored below the maximize button; click a zone to snap.
    - Drag mode (top-edge drag bar): sleek horizontal 6x1 strip below Unity's Top Panel; drop window onto a zone.
    """

    def __init__(self, chameleon, mode="hover", on_select=None):
        super().__init__(type=Gtk.WindowType.POPUP)
        self.chameleon = chameleon
        self._mode = mode  # "hover" or "drag"
        self._on_select = on_select
        self._hover_idx = None  # (layout_i, zone_i)
        self._zone_rects = []   # list of (x, y, w, h, layout_i, zone_i, zone_tuple)
        self._pointer_inside = False
        self._hide_timer = 0

        self.set_decorated(False)
        self.set_skip_taskbar_hint(True)
        self.set_skip_pager_hint(True)
        self.set_keep_above(True)
        self.set_accept_focus(False)
        self.set_type_hint(Gdk.WindowTypeHint.POPUP_MENU)

        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None:
            self.set_visual(visual)
        self.set_app_paintable(True)

        if mode == "drag":
            self._cols, self._rows = 6, 1
            self._cell_w, self._cell_h = 80, 48
            self._pad, self._gap = 12, 10
        else:
            self._cols, self._rows = 3, 2
            self._cell_w, self._cell_h = 80, 50
            self._pad, self._gap = 12, 10

        self._label_h = 20
        self._win_w = self._pad * 2 + self._cols * self._cell_w + (self._cols - 1) * self._gap
        self._win_h = self._pad * 2 + self._rows * self._cell_h + (self._rows - 1) * self._gap + self._label_h
        self.set_size_request(self._win_w, self._win_h)
        self._compute_zone_rects()

        self.add_events(
            Gdk.EventMask.POINTER_MOTION_MASK
            | Gdk.EventMask.BUTTON_PRESS_MASK
            | Gdk.EventMask.ENTER_NOTIFY_MASK
            | Gdk.EventMask.LEAVE_NOTIFY_MASK
        )
        self.connect("realize", self._on_realize)
        self.connect("draw", self._on_draw)
        self.connect("motion-notify-event", self._on_motion)
        self.connect("button-press-event", self._on_click)
        self.connect("enter-notify-event", self._on_enter)
        self.connect("leave-notify-event", self._on_leave)
        self._cham_hid = self.chameleon.connect("changed", self._on_chameleon_changed)
        self.connect("destroy", lambda *_: self.chameleon.disconnect(self._cham_hid) if self._cham_hid else None)

    def _compute_zone_rects(self):
        self._zone_rects.clear()
        inner_gap = 3.0
        for li, (_name, zones) in enumerate(SNAP_LAYOUTS):
            col = li % self._cols
            row = li // self._cols
            gx = self._pad + col * (self._cell_w + self._gap)
            gy = self._pad + row * (self._cell_h + self._gap)
            for zi, z in enumerate(zones):
                zx, zy, zw, zh, _lbl = z
                rx = gx + zx * self._cell_w + inner_gap / 2.0
                ry = gy + zy * self._cell_h + inner_gap / 2.0
                rw = max(6.0, zw * self._cell_w - inner_gap)
                rh = max(6.0, zh * self._cell_h - inner_gap)
                self._zone_rects.append((rx, ry, rw, rh, li, zi, z))

    def _set_glass_prop(self):
        from .widgets import _set_x11_mua_glass_property
        if self.get_realized():
            _set_x11_mua_glass_property(
                self.get_window(),
                1 if getattr(self.chameleon, "glass_enabled", True) else 0,
                radius=10,
            )

    def _on_realize(self, *_args):
        self._set_glass_prop()

    def _on_chameleon_changed(self, *_args):
        self._set_glass_prop()
        self.queue_draw()

    def _hit_test(self, lx, ly):
        for rx, ry, rw, rh, li, zi, z in self._zone_rects:
            if rx <= lx <= rx + rw and ry <= ly <= ry + rh:
                return (li, zi), z
        return None, None

    def update_hover_root_point(self, root_x, root_y):
        """Used in global drag-mode to highlight the zone under the dragged cursor."""
        if not self.get_visible():
            return None
        wx, wy = self.get_position()
        idx, zone = self._hit_test(root_x - wx, root_y - wy)
        if idx != self._hover_idx:
            self._hover_idx = idx
            self.queue_draw()
        return zone

    def get_hovered_zone(self):
        if self._hover_idx is None:
            return None
        for _rx, _ry, _rw, _rh, li, zi, z in self._zone_rects:
            if (li, zi) == self._hover_idx:
                return z
        return None

    def _on_enter(self, *_args):
        self._pointer_inside = True
        self.cancel_hide()
        return False

    def _on_leave(self, _w, ev):
        # Ignore synthetic sub-window leave events
        if ev.detail == Gdk.NotifyType.INFERIOR:
            return False
        self._pointer_inside = False
        self._hover_idx = None
        self.queue_draw()
        if self._mode == "hover":
            self.schedule_hide(240)
        return False

    def _on_motion(self, _w, ev):
        idx, _z = self._hit_test(ev.x, ev.y)
        if idx != self._hover_idx:
            self._hover_idx = idx
            self.queue_draw()
        return False

    def _on_click(self, _w, ev):
        if ev.button == 1:
            _idx, zone = self._hit_test(ev.x, ev.y)
            if zone is not None:
                self.hide_now()
                if self._on_select:
                    self._on_select(zone)
                return True
        return False

    def cancel_hide(self):
        if self._hide_timer:
            GLib.source_remove(self._hide_timer)
            self._hide_timer = 0

    def schedule_hide(self, delay_ms=260):
        self.cancel_hide()
        self._hide_timer = GLib.timeout_add(delay_ms, self._do_scheduled_hide)

    def _do_scheduled_hide(self):
        self._hide_timer = 0
        if not self._pointer_inside:
            self.hide_now()
        return False

    def hide_now(self):
        self.cancel_hide()
        if getattr(self, "_fade_tid", 0):
            try:
                GLib.source_remove(self._fade_tid)
            except Exception:
                pass
            self._fade_tid = 0
        self._hover_idx = None
        self._pointer_inside = False
        if self.get_visible():
            self.set_opacity(1.0)
            self.hide()

    def show_at(self, x, y):
        self.cancel_hide()
        self._hover_idx = None
        wx, wy, ww, wh = get_monitor_workarea(x, y)
        cx = max(wx + 6, min(wx + ww - self._win_w - 6, int(round(x))))
        cy = max(wy + 4, min(wy + wh - self._win_h - 6, int(round(y))))
        self.move(cx, cy)
        was_vis = self.get_visible()
        if not was_vis:
            self.set_opacity(0.05)
            self.show_all()
            self.move(cx, cy)
            if getattr(self, "_fade_tid", 0):
                try:
                    GLib.source_remove(self._fade_tid)
                except Exception:
                    pass
            t0 = time.monotonic()
            def _fade():
                if not self.get_visible():
                    self._fade_tid = 0
                    self.set_opacity(1.0)
                    return False
                t = min(1.0, max(0.0, (time.monotonic() - t0) / 0.135))
                self.set_opacity(0.05 + 0.95 * (1.0 - (1.0 - t) ** 3))
                if t >= 1.0:
                    self._fade_tid = 0
                    self.set_opacity(1.0)
                    return False
                return True
            self._fade_tid = GLib.timeout_add(16, _fade)
        self.queue_draw()

    def show_top_center(self, px, py):
        wx, wy, ww, _wh = get_monitor_workarea(px, py)
        cx = wx + (ww - self._win_w) // 2
        cy = wy + 6
        self.show_at(cx, cy)

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        w, h = alloc.width, alloc.height
        paint_mua_glass(cr, w, h, self.chameleon, radius=10.0, draw_border=True)

        is_light = self.chameleon.is_light
        ar, ag, ab = self.chameleon.accent_rgb

        # Draw each snap layout mini-frame & interactive zones
        hovered_label = "Snap Layouts — Hover or drop on a zone" if self._mode == "drag" else "Snap Layouts"
        for rx, ry, rw, rh, li, zi, z in self._zone_rects:
            is_hov = (self._hover_idx == (li, zi))
            if is_hov:
                hovered_label = f"{SNAP_LAYOUTS[li][0]} • {z[4]}"
            _rounded_rect(cr, rx, ry, rw, rh, 4.0)
            if is_hov:
                cr.set_source_rgba(ar, ag, ab, 0.90)
                cr.fill_preserve()
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.92)
                cr.set_line_width(1.25)
                cr.stroke()
            else:
                if is_light:
                    cr.set_source_rgba(0.08, 0.08, 0.08, 0.14)
                    cr.fill_preserve()
                    cr.set_source_rgba(0.08, 0.08, 0.08, 0.34)
                else:
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.14)
                    cr.fill_preserve()
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.34)
                cr.set_line_width(1.0)
                cr.stroke()

        # Footer hint label
        cr.select_font_face("Ubuntu", 0, 0)
        cr.set_font_size(11.5)
        ext = cr.text_extents(hovered_label)
        tx = max(self._pad, (w - ext.width) / 2.0)
        ty = h - 9.0
        if is_light:
            cr.set_source_rgba(0.08, 0.08, 0.08, 0.88)
        else:
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92)
        cr.move_to(tx, ty)
        cr.show_text(hovered_label)
        return False


# ---------- Global Window Drag-Mode Snap Bar Monitor ----------

class SnapDragMonitor:
    """
    Lightweight global X11 drag detector (runs inside unity-78-panel-shell):
    When the user drags any window (MUA or traditional app) and keeps dragging for >= 420ms
    or brings the pointer near the top edge, reveals the Chameleon Snap Layouts bar centered
    below Unity's Top Panel. Releasing the mouse over a zone snaps that window cleanly.
    """

    def __init__(self, chameleon):
        self.chameleon = chameleon
        self._popup = MuaSnapLayoutsPopup(chameleon, mode="drag")
        self._drag_xid = 0
        self._start_pos = None
        self._last_pos = None
        self._is_dragging = False
        self._drag_started_at = 0.0
        self._bar_visible = False
        self._last_hover_zone = None
        self._last_monitor_pt = (0, 0)
        GLib.timeout_add(75, self._tick)

    def _reset(self):
        self._drag_xid = 0
        self._start_pos = None
        self._last_pos = None
        self._is_dragging = False
        self._drag_started_at = 0.0
        self._last_hover_zone = None
        if self._bar_visible:
            self._bar_visible = False
            self._popup.hide_now()

    def _tick(self):
        pt = query_pointer_state()
        if pt is None:
            return True
        rx, ry, mask = pt
        btn1 = bool(mask & (1 << 8))  # Button1Mask

        if btn1:
            if not self._drag_xid:
                xid = get_active_x11_window()
                if xid > 0:
                    pos = get_window_root_pos(xid)
                    if pos is not None:
                        self._drag_xid = xid
                        self._start_pos = pos
                        self._last_pos = pos
            else:
                pos = get_window_root_pos(self._drag_xid)
                if pos is not None:
                    if not self._is_dragging:
                        dx = abs(pos[0] - self._start_pos[0])
                        dy = abs(pos[1] - self._start_pos[1])
                        if dx >= 10 or dy >= 10:
                            self._is_dragging = True
                            self._drag_started_at = time.monotonic()
                    self._last_pos = pos

                if self._is_dragging:
                    self._last_monitor_pt = (rx, ry)
                    wx, wy, _ww, _wh = get_monitor_workarea(rx, ry)
                    near_top = (ry - wy) <= 72
                    held_long = (time.monotonic() - self._drag_started_at) >= 0.45
                    if not self._bar_visible and (near_top or held_long):
                        self._bar_visible = True
                        self._popup.show_top_center(rx, ry)
                    if self._bar_visible:
                        self._last_hover_zone = self._popup.update_hover_root_point(rx, ry)
        else:
            if self._is_dragging and self._bar_visible and self._last_hover_zone is not None and self._drag_xid > 0:
                target_xid = self._drag_xid
                target_zone = self._last_hover_zone
                target_pt = self._last_monitor_pt
                self._reset()
                # Wait briefly for Compiz move grab to finalize before applying EWMH tile geometry
                GLib.timeout_add(45, lambda: (snap_x11_window(target_xid, target_zone, target_pt), False)[1])
            elif self._drag_xid or self._bar_visible:
                self._reset()
        return True
