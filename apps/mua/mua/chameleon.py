"""
MUA Chameleon Color Engine
Tracks the active desktop wallpaper and Unity's _GNOME_BACKGROUND_REPRESENTATIVE_COLORS
root property, tuning the extracted color using Unity 7's Dash/Shutdown dark-velvet
Chameleon formula so MUA apps automatically match the Dash, HUD, and Launcher.
"""

import colorsys
import os
import subprocess
import urllib.parse

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, Gio, GLib, GObject

# Fallback classic Ubuntu Unity Aubergine glass base
DEFAULT_CHAMELEON_RGB = (0x2E / 255.0, 0x0C / 255.0, 0x24 / 255.0)

CHAMELEON_PRESETS = {
    "Live Wallpaper (Auto)": None,
    "Unity Aubergine": (0.20, 0.06, 0.16),
    "Ambiance Charcoal": (0.14, 0.13, 0.12),
    "Midnight Slate": (0.09, 0.13, 0.20),
    "Deep Ocean": (0.06, 0.16, 0.22),
    "Forest Velvet": (0.07, 0.17, 0.12),
    "Warm Espresso": (0.20, 0.11, 0.08),
}


def _tune_unity_chameleon(r, g, b):
    """
    Replicates Unity 7's BGHash Dash/Shutdown glass toning:
    preserves hue, keeps saturation tasteful (0.18..0.62), and locks value/brightness
    into the signature deep translucent velvet range (0.13..0.24) so pure white
    foreground text & silhouettes always remain razor-sharp and legible.
    """
    h, s, v = colorsys.rgb_to_hsv(r, g, b)
    if s > 0.06:
        s = max(0.22, min(0.66, s * 0.95 + 0.10))
    else:
        s = min(0.14, s)
    v = max(0.13, min(0.24, 0.14 + v * 0.10))
    return colorsys.hsv_to_rgb(h, s, v)


def _read_root_representative_color():
    """Read _GNOME_BACKGROUND_REPRESENTATIVE_COLORS published by unity-78-bghash-sync."""
    try:
        out = subprocess.check_output(
            ["xprop", "-root", "_GNOME_BACKGROUND_REPRESENTATIVE_COLORS"],
            stderr=subprocess.DEVNULL,
            text=True,
            timeout=1.0,
        )
        # Format: _GNOME_BACKGROUND_REPRESENTATIVE_COLORS(STRING) = "rgb(119,33,111)"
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
        self._opacity = 0.84
        self._show_sheen = True
        self._show_noise = True
        self._preset = "Live Wallpaper (Auto)"
        self._anim_id = 0

        try:
            self._bg = Gio.Settings.new("org.gnome.desktop.background")
            self._bg.connect("changed::picture-uri", lambda *_: GLib.timeout_add(250, self._delayed_refresh))
            self._bg.connect("changed::primary-color", lambda *_: GLib.timeout_add(250, self._delayed_refresh))
        except Exception:
            self._bg = None

        self.refresh(animate=False)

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
        raw = _read_root_representative_color()
        if raw is None and self._bg is not None:
            raw = _sample_wallpaper_rgb(self._bg)
        if raw is not None:
            self._raw_rgb = raw
            tuned = _tune_unity_chameleon(*raw)
        else:
            tuned = DEFAULT_CHAMELEON_RGB
        self._set_target(tuned, animate=animate)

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
