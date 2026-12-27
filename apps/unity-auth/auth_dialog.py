#!/usr/bin/env python3
"""
Unity 7.8 MUA Authentication Dialog (auth_dialog.py)
Shared Chameleon-glass authentication dialog used by:
  - unity-polkit-agent (org.freedesktop.PolicyKit1.AuthenticationAgent)
  - unity-askpass (SUDO_ASKPASS / SSH_ASKPASS)
  - unity-sudo (graphical sudo wrapper)

Features:
  - Authentic Unity 7.8 Chameleon GPU frosted glass (_UNITY_MUA_GLASS = 1)
  - Live dynamic accent color from ChameleonEngine
  - Flat Yaru rounded lock/action badge
  - Multi-user administrator selector (with full GECOS name + username)
  - Password visibility toggle, live Caps Lock indicator, Enter/Escape bindings
  - PAM_PROMPT_ECHO_OFF / PAM_PROMPT_ECHO_ON / PAM_TEXT_INFO / PAM_ERROR_MSG support
  - Inline spinner & error banner with smooth retry without closing the dialog
  - Expandable Details panel (Action ID, Vendor, Command, Polkit details)
"""

import os
import pwd
import sys

# Ensure MUA toolkit is importable from both installed PREFIX and source tree
_HERE = os.path.dirname(os.path.abspath(__file__))
for _p in (
    os.path.join(os.environ.get("UNITY_78_PREFIX", "/opt/unity-7.8"), "lib", "mua"),
    os.path.abspath(os.path.join(_HERE, "..", "mua")),
):
    if os.path.isdir(_p) and _p not in sys.path:
        sys.path.insert(0, _p)

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk, Pango

from mua.chameleon import ChameleonEngine
from mua.theme import install_mua_css, paint_mua_glass, update_mua_accent_css
from mua.widgets import _load_icon_widget, _set_x11_mua_glass_property

_AUTH_CSS_INSTALLED = False

AUTH_EXTRA_CSS = """
window.mua-auth-dialog {
    background-color: transparent;
}
.mua-auth-title {
    font-size: 15px;
    font-weight: 700;
    color: #ffffff;
}
.mua-auth-message {
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.88);
}
.mua-auth-user-pill {
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 8px;
    padding: 6px 12px;
    color: #ffffff;
    font-weight: 600;
    font-size: 12.5px;
}
.mua-auth-prompt-lbl {
    font-size: 11.5px;
    font-weight: 600;
    color: rgba(255, 255, 255, 0.80);
}
entry.mua-auth-entry {
    background-color: rgba(0, 0, 0, 0.34);
    color: #ffffff;
    caret-color: #ffffff;
    border: 1px solid rgba(255, 255, 255, 0.28);
    border-radius: 8px;
    padding: 9px 12px;
    font-size: 13.5px;
    min-height: 22px;
}
entry.mua-auth-entry:focus {
    border-color: @mua_accent;
    box-shadow: 0 0 0 2px alpha(@mua_accent, 0.35);
}
entry.mua-auth-entry.error {
    border-color: #ff6b6b;
    box-shadow: 0 0 0 2px rgba(255, 107, 107, 0.35);
}
.mua-auth-error {
    background-color: rgba(224, 27, 36, 0.28);
    border: 1px solid rgba(255, 107, 107, 0.55);
    border-radius: 7px;
    padding: 7px 11px;
    color: #ffd6d6;
    font-size: 12px;
    font-weight: 600;
}
.mua-auth-info {
    background-color: rgba(53, 132, 228, 0.24);
    border: 1px solid rgba(114, 178, 255, 0.45);
    border-radius: 7px;
    padding: 7px 11px;
    color: #e0f0ff;
    font-size: 12px;
}
.mua-auth-caps {
    color: #fbbf24;
    font-size: 11.5px;
    font-weight: 600;
}
.mua-auth-details-box {
    background-color: rgba(0, 0, 0, 0.24);
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 7px;
    padding: 8px 10px;
}
.mua-auth-detail-key {
    color: rgba(255, 255, 255, 0.62);
    font-size: 11px;
    font-weight: 600;
}
.mua-auth-detail-val {
    color: rgba(255, 255, 255, 0.92);
    font-size: 11px;
    font-family: monospace;
}
button.mua-auth-cancel {
    background-color: rgba(255, 255, 255, 0.12);
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 8px;
    color: #ffffff;
    padding: 8px 18px;
    font-weight: 600;
    font-size: 12.5px;
}
button.mua-auth-cancel:hover {
    background-color: rgba(255, 255, 255, 0.20);
}
button.mua-auth-submit {
    background-image: none;
    background-color: @mua_accent;
    border: 1px solid rgba(255, 255, 255, 0.28);
    border-radius: 8px;
    color: #ffffff;
    padding: 8px 20px;
    font-weight: 700;
    font-size: 12.5px;
}
button.mua-auth-submit:hover {
    background-color: shade(@mua_accent, 1.12);
}
button.mua-auth-submit:disabled {
    opacity: 0.55;
}
"""


def _ensure_auth_css(chameleon: ChameleonEngine):
    global _AUTH_CSS_INSTALLED
    install_mua_css()
    update_mua_accent_css(chameleon.accent_hex)
    if not _AUTH_CSS_INSTALLED:
        prov = Gtk.CssProvider()
        prov.load_from_data(AUTH_EXTRA_CSS.encode("utf-8"))
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            prov,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 12,
        )
        _AUTH_CSS_INSTALLED = True


def format_user_label(username: str) -> str:
    try:
        pw = pwd.getpwnam(username)
        gecos = (pw.pw_gecos or "").split(",")[0].strip()
        if gecos and gecos != username:
            return f"{gecos} ({username})"
    except Exception:
        pass
    return username


class MuaAuthDialog(Gtk.Window):
    """
    Reusable Unity 7.8 MUA Chameleon-glass Authentication Dialog.

    Callbacks:
      - on_submit(username: str, secret: str) -> None
      - on_cancel() -> None
      - on_user_changed(username: str) -> None  (optional)
    """

    def __init__(
        self,
        title: str = "Authentication Required",
        message: str = "Enter your password to perform administrative tasks.",
        users: list[str] | None = None,
        icon_name: str = "system-lock-screen",
        details: dict[str, str] | None = None,
        prompt_label: str = "Password:",
        submit_label: str = "Authenticate",
        on_submit=None,
        on_cancel=None,
        on_user_changed=None,
    ):
        super().__init__(type=Gtk.WindowType.TOPLEVEL, title=title)
        self.chameleon = ChameleonEngine()
        _ensure_auth_css(self.chameleon)
        self.chameleon.connect("changed", self._on_chameleon_change)

        self._on_submit = on_submit
        self._on_cancel = on_cancel
        self._on_user_changed = on_user_changed
        self._closed = False
        self._busy = False
        self._users = list(users) if users else [os.environ.get("USER") or pwd.getpwuid(os.getuid()).pw_name]

        # Window properties: centered modal-like floating Chameleon glass card
        self.set_decorated(False)
        self.set_resizable(False)
        self.set_position(Gtk.WindowPosition.CENTER_ALWAYS)
        self.set_type_hint(Gdk.WindowTypeHint.DIALOG)
        self.set_keep_above(True)
        self.set_skip_taskbar_hint(True)
        self.set_skip_pager_hint(True)
        self.set_urgency_hint(True)
        self.set_default_size(450, -1)
        self.get_style_context().add_class("mua-dialog")
        self.get_style_context().add_class("mua-auth-dialog")

        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        if visual is not None and screen.is_composited():
            self.set_visual(visual)
        self.set_app_paintable(True)

        self.connect("realize", self._on_realize)
        self.connect("draw", self._on_draw)
        self.connect("key-press-event", self._on_key_press)
        self.connect("delete-event", self._on_delete)
        self.connect("button-press-event", self._on_drag_start)

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        root.set_border_width(22)
        self.add(root)

        # --- Header: Flat Yaru Lock/Action Icon + Title + Message ---
        hdr = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=14)
        icon_widget = _load_icon_widget(icon_name or "system-lock-screen", size=48)
        icon_widget.set_valign(Gtk.Align.START)
        hdr.pack_start(icon_widget, False, False, 0)

        txt_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=5)
        self.title_lbl = Gtk.Label(label=title, xalign=0)
        self.title_lbl.get_style_context().add_class("mua-auth-title")
        self.title_lbl.set_line_wrap(True)
        self.title_lbl.set_max_width_chars(38)
        txt_col.pack_start(self.title_lbl, False, False, 0)

        self.msg_lbl = Gtk.Label(label=message, xalign=0)
        self.msg_lbl.get_style_context().add_class("mua-auth-message")
        self.msg_lbl.set_line_wrap(True)
        self.msg_lbl.set_max_width_chars(44)
        txt_col.pack_start(self.msg_lbl, False, False, 0)

        hdr.pack_start(txt_col, True, True, 0)
        root.pack_start(hdr, False, False, 0)

        # --- Identity Selector / User Pill ---
        self._user_combo = None
        if len(self._users) > 1:
            u_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            u_lbl = Gtk.Label(label="Identity:", xalign=0)
            u_lbl.get_style_context().add_class("mua-auth-prompt-lbl")
            u_row.pack_start(u_lbl, False, False, 0)
            self._user_combo = Gtk.ComboBoxText()
            for u in self._users:
                self._user_combo.append(u, format_user_label(u))
            self._user_combo.set_active(0)
            self._user_combo.connect("changed", self._on_combo_changed)
            u_row.pack_start(self._user_combo, True, True, 0)
            root.pack_start(u_row, False, False, 0)
        else:
            pill = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            pill.get_style_context().add_class("mua-auth-user-pill")
            u_ic = Gtk.Image.new_from_icon_name("avatar-default-symbolic", Gtk.IconSize.MENU)
            pill.pack_start(u_ic, False, False, 0)
            u_txt = Gtk.Label(label=format_user_label(self._users[0]), xalign=0)
            pill.pack_start(u_txt, True, True, 0)
            root.pack_start(pill, False, False, 0)

        # --- Prompt + Password Entry + Show/Hide Toggle ---
        entry_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.prompt_lbl = Gtk.Label(label=prompt_label, xalign=0)
        self.prompt_lbl.get_style_context().add_class("mua-auth-prompt-lbl")
        entry_col.pack_start(self.prompt_lbl, False, False, 0)

        self.entry = Gtk.Entry()
        self.entry.set_visibility(False)
        self.entry.set_invisible_char("●")
        self.entry.set_activates_default(True)
        self.entry.set_placeholder_text("Enter password")
        self.entry.get_style_context().add_class("mua-auth-entry")
        self.entry.set_icon_from_icon_name(Gtk.EntryIconPosition.SECONDARY, "view-reveal-symbolic")
        self.entry.set_icon_tooltip_text(Gtk.EntryIconPosition.SECONDARY, "Show/Hide Password")
        self.entry.connect("icon-press", self._on_toggle_visibility)
        self.entry.connect("activate", lambda *_: self._trigger_submit())
        self.entry.connect("changed", self._on_entry_changed)
        entry_col.pack_start(self.entry, False, False, 0)

        # Caps Lock warning (shown dynamically)
        self.caps_lbl = Gtk.Label(label="⚠ Caps Lock is on", xalign=0)
        self.caps_lbl.get_style_context().add_class("mua-auth-caps")
        self.caps_lbl.set_no_show_all(True)
        entry_col.pack_start(self.caps_lbl, False, False, 0)
        root.pack_start(entry_col, False, False, 0)

        # --- Inline Info / Error Banners ---
        self.info_lbl = Gtk.Label(xalign=0)
        self.info_lbl.set_line_wrap(True)
        self.info_lbl.get_style_context().add_class("mua-auth-info")
        self.info_lbl.set_no_show_all(True)
        root.pack_start(self.info_lbl, False, False, 0)

        self.error_lbl = Gtk.Label(xalign=0)
        self.error_lbl.set_line_wrap(True)
        self.error_lbl.get_style_context().add_class("mua-auth-error")
        self.error_lbl.set_no_show_all(True)
        root.pack_start(self.error_lbl, False, False, 0)

        # --- Optional Expandable Details ---
        clean_details = {k: v for k, v in (details or {}).items() if v}
        if clean_details:
            exp = Gtk.Expander(label="Details")
            dbox = Gtk.Grid(column_spacing=12, row_spacing=4)
            dbox.get_style_context().add_class("mua-auth-details-box")
            for idx, (k, v) in enumerate(clean_details.items()):
                kl = Gtk.Label(label=f"{k}:", xalign=0)
                kl.get_style_context().add_class("mua-auth-detail-key")
                vl = Gtk.Label(label=str(v), xalign=0)
                vl.set_selectable(True)
                vl.set_ellipsize(Pango.EllipsizeMode.MIDDLE)
                vl.set_max_width_chars(38)
                vl.get_style_context().add_class("mua-auth-detail-val")
                dbox.attach(kl, 0, idx, 1, 1)
                dbox.attach(vl, 1, idx, 1, 1)
            exp.add(dbox)
            root.pack_start(exp, False, False, 0)

        # --- Footer: Spinner + Cancel + Authenticate ---
        footer = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        footer.set_margin_top(4)

        self.spinner = Gtk.Spinner()
        self.spinner.set_no_show_all(True)
        footer.pack_start(self.spinner, False, False, 0)

        self.status_lbl = Gtk.Label(label="", xalign=0)
        self.status_lbl.get_style_context().add_class("mua-auth-prompt-lbl")
        self.status_lbl.set_no_show_all(True)
        footer.pack_start(self.status_lbl, True, True, 0)

        self.btn_submit = Gtk.Button(label=submit_label)
        self.btn_submit.get_style_context().add_class("mua-auth-submit")
        self.btn_submit.set_can_default(True)
        self.btn_submit.connect("clicked", lambda *_: self._trigger_submit())
        footer.pack_end(self.btn_submit, False, False, 0)

        self.btn_cancel = Gtk.Button(label="Cancel")
        self.btn_cancel.get_style_context().add_class("mua-auth-cancel")
        self.btn_cancel.connect("clicked", lambda *_: self.cancel())
        footer.pack_end(self.btn_cancel, False, False, 0)

        root.pack_start(footer, False, False, 0)

        # Track Caps Lock state changes live
        try:
            self._keymap = Gdk.Keymap.get_for_display(Gdk.Display.get_default())
            self._keymap.connect("state-changed", lambda *_: self._update_caps_lock())
        except Exception:
            self._keymap = None

        self.show_all()
        self._update_caps_lock()
        GLib.idle_add(self._grab_entry_focus)

    # ---------- Window & Glass Helpers ----------
    def _on_realize(self, *_args):
        _set_x11_mua_glass_property(self.get_window(), 1 if self.chameleon.glass_enabled else 0, radius=12)

    def _on_draw(self, widget, cr):
        alloc = widget.get_allocation()
        paint_mua_glass(cr, alloc.width, alloc.height, self.chameleon, radius=12.0, draw_border=True)
        return False

    def _on_chameleon_change(self, *_args):
        update_mua_accent_css(self.chameleon.accent_hex)
        if self.get_realized():
            _set_x11_mua_glass_property(self.get_window(), 1 if self.chameleon.glass_enabled else 0, radius=12)
        self.queue_draw()

    def _on_drag_start(self, _w, ev):
        if ev.button == 1 and ev.type == Gdk.EventType.BUTTON_PRESS:
            # Allow dragging the frameless dialog by its background
            if not isinstance(self.get_focus(), Gtk.Entry) or ev.y < 85:
                self.begin_move_drag(ev.button, int(ev.x_root), int(ev.y_root), ev.time)
        return False

    def _grab_entry_focus(self):
        if not self._closed:
            self.present_with_time(Gdk.CURRENT_TIME)
            self.entry.grab_focus()
        return False

    def _update_caps_lock(self):
        try:
            on = bool(self._keymap and self._keymap.get_caps_lock_state())
            self.caps_lbl.set_visible(on and not self.entry.get_visibility())
        except Exception:
            pass

    def _on_toggle_visibility(self, entry, icon_pos, _event):
        if icon_pos == Gtk.EntryIconPosition.SECONDARY:
            vis = not entry.get_visibility()
            entry.set_visibility(vis)
            entry.set_icon_from_icon_name(
                Gtk.EntryIconPosition.SECONDARY,
                "view-conceal-symbolic" if vis else "view-reveal-symbolic",
            )
            self._update_caps_lock()

    def _on_entry_changed(self, *_args):
        self.entry.get_style_context().remove_class("error")

    def _on_combo_changed(self, *_args):
        if self._on_user_changed:
            self._on_user_changed(self.get_selected_user())

    def _on_key_press(self, _w, ev):
        if ev.keyval == Gdk.KEY_Escape:
            self.cancel()
            return True
        return False

    def _on_delete(self, *_args):
        self.cancel()
        return True

    # ---------- Public API ----------
    def get_selected_user(self) -> str:
        if self._user_combo is not None:
            uid = self._user_combo.get_active_id()
            if uid:
                return uid
        return self._users[0]

    def set_prompt(self, text: str, echo_on: bool = False):
        clean = (text or "Password:").strip()
        if clean and not clean.endswith(":"):
            clean += ":"
        self.prompt_lbl.set_text(clean)
        self.entry.set_visibility(echo_on)
        self.entry.set_placeholder_text("Enter response" if echo_on else "Enter password")
        self.set_busy(False)
        self.entry.set_text("")
        self.entry.grab_focus()
        self._update_caps_lock()

    def set_info(self, text: str):
        if text:
            self.info_lbl.set_text(text.strip())
            self.info_lbl.set_visible(True)
        else:
            self.info_lbl.set_visible(False)

    def set_error(self, text: str):
        self.set_busy(False)
        if text:
            self.error_lbl.set_text(text.strip())
            self.error_lbl.set_visible(True)
            self.entry.get_style_context().add_class("error")
            self.entry.set_text("")
            self.entry.grab_focus()
        else:
            self.error_lbl.set_visible(False)
            self.entry.get_style_context().remove_class("error")

    def set_busy(self, busy: bool, status_text: str = "Authenticating…"):
        self._busy = busy
        self.entry.set_sensitive(not busy)
        self.btn_submit.set_sensitive(not busy)
        if self._user_combo is not None:
            self._user_combo.set_sensitive(not busy)
        if busy:
            self.spinner.set_visible(True)
            self.spinner.start()
            self.status_lbl.set_text(status_text)
            self.status_lbl.set_visible(True)
        else:
            self.spinner.stop()
            self.spinner.set_visible(False)
            self.status_lbl.set_visible(False)

    def _trigger_submit(self):
        if self._busy or self._closed:
            return
        secret = self.entry.get_text()
        self.error_lbl.set_visible(False)
        self.set_busy(True)
        if self._on_submit:
            self._on_submit(self.get_selected_user(), secret)

    def cancel(self):
        if self._closed:
            return
        self._closed = True
        self.entry.set_text("")
        self.destroy()
        if self._on_cancel:
            self._on_cancel()

    def close_success(self):
        if self._closed:
            return
        self._closed = True
        self.entry.set_text("")
        self.destroy()
