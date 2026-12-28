"""
MUA Chameleon Color Engine
Tracks the active desktop wallpaper and Unity's _GNOME_BACKGROUND_REPRESENTATIVE_COLORS
root property, computing the EXACT same Chameleon color as Unity 7's `BGHash::MatchColor`
(unity/unity-shared/BGHash.cpp) so MUA apps match the Dash, HUD, and Launcher 1:1.
"""

import colorsys
import json
import os
import subprocess
import threading
import urllib.parse

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, Gio, GLib, GObject

# Exact 12-color Unity 7 BGHash Chameleon palette (unity/unity-shared/BGHash.cpp)
UNITY_BGHASH_PALETTE = [
    (0x54 / 255.0, 0x0E / 255.0, 0x44 / 255.0),
    (0x6E / 255.0, 0x0B / 255.0, 0x2A / 255.0),
    (0x84 / 255.0, 0x16 / 255.0, 0x17 / 255.0),
    (0x84 / 255.0, 0x37 / 255.0, 0x1B / 255.0),
    (0x86 / 255.0, 0x4D / 255.0, 0x20 / 255.0),
    (0x85 / 255.0, 0x7F / 255.0, 0x31 / 255.0),
    (0x1D / 255.0, 0x63 / 255.0, 0x31 / 255.0),
    (0x11 / 255.0, 0x58 / 255.0, 0x2E / 255.0),
    (0x0E / 255.0, 0x59 / 255.0, 0x55 / 255.0),
    (0x19 / 255.0, 0x2B / 255.0, 0x59 / 255.0),
    (0x1B / 255.0, 0x13 / 255.0, 0x4C / 255.0),
    (0x2C / 255.0, 0x0D / 255.0, 0x46 / 255.0),
]

# Fallback classic Ubuntu Unity Aubergine glass base (unity::colors::Aubergine)
DEFAULT_CHAMELEON_RGB = (0x2C / 255.0, 0x00 / 255.0, 0x1E / 255.0)
# Exact Unity 7 BGHash::MatchColor alpha (0.72f) layered over live Compiz GPU Gaussian blur
DEFAULT_DASH_OPACITY = 0.72

# Default Ubuntu Unity accent color
DEFAULT_ACCENT_HEX = "#DD4814"

ACCENT_PRESETS = [
    ("Ubuntu Orange", "#DD4814"),
    ("Cobalt Blue", "#2A7BDE"),
    ("Teal Glass", "#16A085"),
    ("Emerald", "#27AE60"),
    ("Unity Aubergine", "#9B3B7A"),
    ("Orchid Purple", "#8E44AD"),
    ("Crimson", "#E74C3C"),
    ("Warm Amber", "#E67E22"),
    ("Rose Pink", "#D63384"),
]

TWEAK_JSON_PATH = os.path.join(
    os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")),
    "unity-7.8",
    "tweak.json",
)


def hex_to_rgb(hex_str):
    s = (hex_str or DEFAULT_ACCENT_HEX).strip().lstrip("#")
    if len(s) == 3:
        s = "".join(c * 2 for c in s)
    if len(s) != 6:
        return (0xDD / 255.0, 0x48 / 255.0, 0x14 / 255.0)
    try:
        return (int(s[0:2], 16) / 255.0, int(s[2:4], 16) / 255.0, int(s[4:6], 16) / 255.0)
    except Exception:
        return (0xDD / 255.0, 0x48 / 255.0, 0x14 / 255.0)


def rgb_to_hex(rgb):
    r, g, b = rgb
    return f"#{max(0, min(255, int(round(r * 255)))):02X}{max(0, min(255, int(round(g * 255)))):02X}{max(0, min(255, int(round(b * 255)))):02X}"


def compute_chameleon_accent(rgb):
    """
    Derive a vibrant, readable UI control accent color from the wallpaper's Chameleon RGB
    for sliders, switches, buttons, active tabs, and selection highlights.
    """
    r, g, b = rgb
    h, s, v = colorsys.rgb_to_hsv(r, g, b)
    if s < 0.08:
        # Monochrome wallpaper -> crisp modern slate-blue accent
        return (0x4A / 255.0, 0x90 / 255.0, 0xD9 / 255.0)
    acc_s = min(0.86, max(0.60, s * 1.15))
    acc_v = min(0.88, max(0.74, v * 1.65))
    return colorsys.hsv_to_rgb(h, acc_s, acc_v)


def load_accent_settings():
    """Read accent_mode ('chameleon' | 'custom') and accent_color from tweak.json."""
    mode = "custom"
    color = DEFAULT_ACCENT_HEX
    if os.path.isfile(TWEAK_JSON_PATH):
        try:
            with open(TWEAK_JSON_PATH, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                m = str(data.get("accent_mode", "")).strip().lower()
                if m in ("chameleon", "custom"):
                    mode = m
                c = str(data.get("accent_color", "")).strip()
                if c.startswith("#") and len(c) in (4, 7):
                    color = c.upper()
        except Exception:
            pass
    return mode, color


def load_mua_glass_enabled():
    """Read mua_blur_transparency (default True) from tweak.json. Does not affect Unity Dash."""
    if os.path.isfile(TWEAK_JSON_PATH):
        try:
            with open(TWEAK_JSON_PATH, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict) and "mua_blur_transparency" in data:
                val = data.get("mua_blur_transparency")
                if isinstance(val, bool):
                    return val
                return str(val).strip().lower() not in ("false", "0", "no", "off")
        except Exception:
            pass
    return True


CHAMELEON_PRESETS = {
    "Live Wallpaper (Auto)": None,
    "Unity Aubergine": (0x3D / 255.0, 0x07 / 255.0, 0x31 / 255.0),
    "Ambiance Charcoal": (46 / 255.0, 52 / 255.0, 54 / 255.0),
    "Midnight Slate": (0x0C / 255.0, 0x16 / 255.0, 0x30 / 255.0),
    "Deep Ocean": (0x06 / 255.0, 0x2A / 255.0, 0x28 / 255.0),
    "Forest Velvet": (0x08 / 255.0, 0x2B / 255.0, 0x16 / 255.0),
    "Warm Espresso": (0x3F / 255.0, 0x19 / 255.0, 0x0B / 255.0),
    "Bright Frost": (0.86, 0.89, 0.93),
}


def _bghash_match_color(r, g, b):
    """
    Exact 1:1 Python port of `unity::BGHash::MatchColor` (unity/unity-shared/BGHash.cpp):
      - Grayscale (saturation < 0.08) -> rgb(46, 52, 54)
      - Color -> snaps to closest hue in Unity's 12-color palette, then:
          sat = min(base_sat, pal_sat); sat *= (2.0 - sat)
          val = min(base_val, pal_val, 0.26)
    """
    base_h, base_s, base_v = colorsys.rgb_to_hsv(r, g, b)
    if base_s < 0.08:
        return (46.0 / 255.0, 52.0 / 255.0, 54.0 / 255.0)

    chosen = UNITY_BGHASH_PALETTE[0]
    closest_diff = 200.0
    for pal in UNITY_BGHASH_PALETTE:
        pal_h, _, _ = colorsys.rgb_to_hsv(*pal)
        diff = abs(base_h - pal_h)
        if diff < closest_diff:
            chosen = pal
            closest_diff = diff

    ch_h, ch_s, ch_v = colorsys.rgb_to_hsv(*chosen)
    ch_s = min(base_s, ch_s)
    ch_s *= (2.0 - ch_s)
    ch_v = min(base_v, ch_v, 0.26)
    return colorsys.hsv_to_rgb(ch_h, ch_s, ch_v)


def _read_root_representative_color():
    """Read _GNOME_BACKGROUND_REPRESENTATIVE_COLORS published by unity-78-bghash-sync."""
    try:
        out = subprocess.check_output(
            ["xprop", "-root", "_GNOME_BACKGROUND_REPRESENTATIVE_COLORS"],
            stderr=subprocess.DEVNULL,
            text=True,
            timeout=1.0,
        )
        if "rgb(" in out:
            inner = out.split("rgb(", 1)[1].split(")", 1)[0]
            parts = [int(p.strip()) for p in inner.split(",")[:3]]
            if len(parts) == 3:
                return tuple(max(0, min(255, c)) / 255.0 for c in parts)
    except Exception:
        pass
    return None


def _sample_wallpaper_rgb(bg_settings):
    """Directly sample average RGB from the current wallpaper if root property isn't present."""
    try:
        uri = (bg_settings.get_string("picture-uri") or "").strip()
        if uri:
            path = urllib.parse.unquote(uri[7:] if uri.startswith("file://") else uri)
            if os.path.isfile(path):
                pb = GdkPixbuf.Pixbuf.new_from_file_at_scale(path, 24, 24, False)
                pixels = pb.get_pixels()
                n_ch = pb.get_n_channels()
                rowstride = pb.get_rowstride()
                w, h = pb.get_width(), pb.get_height()
                tr = tg = tb = cnt = 0
                for y in range(h):
                    row_off = y * rowstride
                    for x in range(w):
                        off = row_off + x * n_ch
                        tr += pixels[off]
                        tg += pixels[off + 1]
                        tb += pixels[off + 2]
                        cnt += 1
                if cnt > 0:
                    return (tr / (cnt * 255.0), tg / (cnt * 255.0), tb / (cnt * 255.0))
    except Exception:
        pass
    return None


class ChameleonEngine(GObject.Object):
    """Live Chameleon color provider with smooth RGB crossfade transitions."""

    __gsignals__ = {
        "changed": (GObject.SignalFlags.RUN_LAST, None, ()),
    }

    def __init__(self):
        super().__init__()
        self._rgb = DEFAULT_CHAMELEON_RGB
        self._target_rgb = DEFAULT_CHAMELEON_RGB
        self._raw_rgb = DEFAULT_CHAMELEON_RGB
        self._opacity = DEFAULT_DASH_OPACITY
        self._show_sheen = True
        self._show_noise = False
        self._preset = "Live Wallpaper (Auto)"
        self._anim_id = 0
        self._accent_mode, self._custom_accent_hex = load_accent_settings()
        self._glass_enabled = load_mua_glass_enabled()
        self._tweak_monitor = None

        try:
            self._bg = Gio.Settings.new("org.gnome.desktop.background")
            self._bg.connect("changed::picture-uri", lambda *_: GLib.timeout_add(250, self._delayed_refresh))
            self._bg.connect("changed::primary-color", lambda *_: GLib.timeout_add(250, self._delayed_refresh))
            for _key in ("picture-uri-dark", "picture-options", "secondary-color"):
                try:
                    self._bg.connect(f"changed::{_key}", lambda *_: GLib.timeout_add(250, self._delayed_refresh))
                except Exception:
                    pass
        except Exception:
            self._bg = None

        try:
            cfg_dir = os.path.dirname(TWEAK_JSON_PATH)
            os.makedirs(cfg_dir, exist_ok=True)
            self._tweak_monitor = Gio.File.new_for_path(cfg_dir).monitor_directory(Gio.FileMonitorFlags.NONE, None)
            self._tweak_monitor.connect("changed", self._on_tweak_file_changed)
        except Exception:
            self._tweak_monitor = None

        self.refresh(animate=False)
        # Wallpapers set through Compiz/root-pixmap paths don't always touch GSettings:
        # lightly re-sample while the accent follows the wallpaper so it applies live.
        GLib.timeout_add_seconds(4, self._poll_wallpaper_accent)

    def _poll_wallpaper_accent(self):
        if self._accent_mode == "chameleon" and self._preset == "Live Wallpaper (Auto)":
            self.refresh(animate=True)
        return True

    def _on_tweak_file_changed(self, _mon, gfile, other_file, _ev):
        paths = [f.get_path() for f in (gfile, other_file) if f is not None]
        if TWEAK_JSON_PATH in paths:
            GLib.idle_add(self.reload_accent)

    def reload_accent(self):
        mode, color = load_accent_settings()
        glass_en = load_mua_glass_enabled()
        mode_changed = mode != self._accent_mode
        if mode_changed or color != self._custom_accent_hex or glass_en != self._glass_enabled:
            self._accent_mode = mode
            self._custom_accent_hex = color
            self._glass_enabled = glass_en
            self.emit("changed")
            if mode == "chameleon" and self._preset == "Live Wallpaper (Auto)":
                self.refresh(animate=True)
        return False

    @property
    def glass_enabled(self):
        return self._glass_enabled

    def set_glass_enabled(self, enabled):
        val = bool(enabled)
        if val != self._glass_enabled:
            self._glass_enabled = val
            self.emit("changed")

    @property
    def accent_mode(self):
        return self._accent_mode

    @property
    def custom_accent_hex(self):
        return self._custom_accent_hex

    @property
    def chameleon_accent_rgb(self):
        return compute_chameleon_accent(self._raw_rgb if self._preset == "Live Wallpaper (Auto)" else self._rgb)

    @property
    def chameleon_accent_hex(self):
        return rgb_to_hex(self.chameleon_accent_rgb)

    @property
    def accent_rgb(self):
        if self._accent_mode == "chameleon":
            return self.chameleon_accent_rgb
        return hex_to_rgb(self._custom_accent_hex)

    @property
    def accent_hex(self):
        return rgb_to_hex(self.accent_rgb)

    def set_accent(self, mode, hex_color=None):
        self._accent_mode = "chameleon" if mode == "chameleon" else "custom"
        if hex_color:
            self._custom_accent_hex = hex_color.upper()
        self.emit("changed")

    def _delayed_refresh(self):
        if self._preset == "Live Wallpaper (Auto)":
            self.refresh(animate=True)
        return False

    @property
    def rgb(self):
        return self._rgb

    @property
    def raw_rgb(self):
        return self._raw_rgb

    @property
    def luminance(self):
        r, g, b = self._rgb
        return 0.2126 * r + 0.7152 * g + 0.0722 * b

    @property
    def raw_luminance(self):
        r, g, b = self._raw_rgb
        return 0.2126 * r + 0.7152 * g + 0.0722 * b

    @property
    def effective_panel_luminance(self):
        """Matches Unity PanelView's OVERLAY(wallpaper, average_color) * 0.9 luminance."""
        rr, rg, rb = self._raw_rgb
        ar, ag, ab = self._rgb
        def _ov(base, blend):
            return (2.0 * base * blend) if base < 0.5 else (1.0 - 2.0 * (1.0 - base) * (1.0 - blend))
        er = _ov(rr, ar) * 0.90
        eg = _ov(rg, ag) * 0.90
        eb = _ov(rb, ab) * 0.90
        return 0.2126 * er + 0.7152 * eg + 0.0722 * eb

    @property
    def is_light_panel(self):
        return self.luminance > 0.50 or self.effective_panel_luminance > 0.54

    @property
    def is_light(self):
        return self.luminance > 0.50

    @property
    def hex_color(self):
        r, g, b = self._rgb
        return f"#{int(r * 255):02X}{int(g * 255):02X}{int(b * 255):02X}"

    @property
    def opacity(self):
        return self._opacity

    @opacity.setter
    def opacity(self, val):
        self._opacity = max(0.45, min(0.98, float(val)))
        self.emit("changed")

    @property
    def show_sheen(self):
        return self._show_sheen

    @show_sheen.setter
    def show_sheen(self, val):
        self._show_sheen = bool(val)
        self.emit("changed")

    @property
    def show_noise(self):
        return self._show_noise

    @show_noise.setter
    def show_noise(self, val):
        self._show_noise = bool(val)
        self.emit("changed")

    @property
    def preset(self):
        return self._preset

    def set_preset(self, name):
        self._preset = name
        if name == "Live Wallpaper (Auto)" or CHAMELEON_PRESETS.get(name) is None:
            self.refresh(animate=True)
        else:
            self._set_target(CHAMELEON_PRESETS[name], animate=True)

    def refresh(self, animate=True):
        """Non-blocking background wallpaper/BGHash color sampling (never stalls UI)."""
        def _worker():
            raw = _read_root_representative_color()
            if raw is None and self._bg is not None:
                raw = _sample_wallpaper_rgb(self._bg)
            if raw is not None:
                tuned = _bghash_match_color(*raw)
            else:
                tuned = DEFAULT_CHAMELEON_RGB

            def _apply():
                raw_changed = False
                if raw is not None:
                    old = self._raw_rgb
                    raw_changed = max(abs(old[i] - raw[i]) for i in range(3)) > 0.004
                    self._raw_rgb = raw
                self._set_target(tuned, animate=animate)
                # The Chameleon *accent* derives from the raw wallpaper colour; make sure listeners
                # (Control/Notification Center, apps) re-apply it even when the tuned tint is unchanged.
                if raw_changed and self._anim_id == 0 and self._accent_mode == "chameleon":
                    self.emit("changed")
                return False

            GLib.idle_add(_apply)

        threading.Thread(target=_worker, daemon=True).start()

    def _set_target(self, target, animate=True):
        self._target_rgb = target
        if not animate:
            self._rgb = target
            self.emit("changed")
            return
        if self._anim_id == 0:
            self._anim_id = GLib.timeout_add(16, self._on_anim_tick)

    def _on_anim_tick(self):
        r, g, b = self._rgb
        tr, tg, tb = self._target_rgb
        step = 0.16
        nr = r + (tr - r) * step
        ng = g + (tg - g) * step
        nb = b + (tb - b) * step
        if abs(tr - nr) < 0.002 and abs(tg - ng) < 0.002 and abs(tb - nb) < 0.002:
            self._rgb = self._target_rgb
            self._anim_id = 0
            self.emit("changed")
            return False
        self._rgb = (nr, ng, nb)
        self.emit("changed")
        return True
