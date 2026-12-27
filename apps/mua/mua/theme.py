"""
MUA Glass Theme & Cairo Surface Painter
Draws the signature Unity 7 Dash & Shutdown Dialog translucent glass:
  - Live Chameleon RGBA translucent base
  - Subtle vertical depth gradient
  - Authentic Unity Dash sheen reflection (dash_sheen.png)
  - Subtle frosted velvet grain (dash_noise.png)
  - Crisp 1px bright white translucent inner hairline + outer dark rim
"""

import math
import os
import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gtk

UNITY_ICON_DIR = "/opt/unity-7.8/share/unity/icons"
_NOISE_SURFACE = None
_SHEEN_SURFACE = None
_CSS_INSTALLED = False


def _load_textures():
    global _NOISE_SURFACE, _SHEEN_SURFACE
    if _NOISE_SURFACE is None:
        p = os.path.join(UNITY_ICON_DIR, "dash_noise.png")
        if os.path.isfile(p):
            try:
                _NOISE_SURFACE = cairo.ImageSurface.create_from_png(p)
            except Exception:
                _NOISE_SURFACE = False
        else:
            _NOISE_SURFACE = False
    if _SHEEN_SURFACE is None:
        p = os.path.join(UNITY_ICON_DIR, "dash_sheen.png")
        if os.path.isfile(p):
            try:
                _SHEEN_SURFACE = cairo.ImageSurface.create_from_png(p)
            except Exception:
                _SHEEN_SURFACE = False
        else:
            _SHEEN_SURFACE = False


def _rounded_rect(cr, x, y, w, h, r):
    if r <= 0:
        cr.rectangle(x, y, w, h)
        return
    r = min(r, w / 2.0, h / 2.0)
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
    cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
    cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
    cr.close_path()


def paint_mua_glass(cr, width, height, chameleon, radius=0.0, draw_border=True):
    """Paint the Unity Dash / Shutdown-prompt Chameleon translucent glass backdrop."""
    _load_textures()
    r, g, b = chameleon.rgb
    alpha = chameleon.opacity

    cr.save()
    cr.set_operator(cairo.OPERATOR_SOURCE)
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0)
    cr.paint()

    _rounded_rect(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius)
    cr.clip()

    # 1. Translucent Chameleon vertical glass gradient (slightly luminous top, deeper velvet base)
    cr.set_operator(cairo.OPERATOR_OVER)
    grad = cairo.LinearGradient(0, 0, 0, height)
    grad.add_color_stop_rgba(0.0, min(1.0, r * 1.24 + 0.03), min(1.0, g * 1.24 + 0.03), min(1.0, b * 1.24 + 0.03), min(0.98, alpha + 0.02))
    grad.add_color_stop_rgba(0.55, r, g, b, alpha)
    grad.add_color_stop_rgba(1.0, r * 0.78, g * 0.78, b * 0.78, min(0.98, alpha + 0.05))
    cr.set_source(grad)
    cr.paint()

    # 2. Subtle top-left Unity Dash glass sheen
    if chameleon.show_sheen:
        if _SHEEN_SURFACE and _SHEEN_SURFACE is not False:
            cr.save()
            sw = _SHEEN_SURFACE.get_width()
            sh = _SHEEN_SURFACE.get_height()
            if sw > 0 and sh > 0:
                cr.scale(width / float(sw), min(height * 0.65, 320.0) / float(sh))
                cr.set_source_surface(_SHEEN_SURFACE, 0, 0)
                cr.paint_with_alpha(0.32)
            cr.restore()
        else:
            sheen = cairo.RadialGradient(width * 0.18, 0.0, 10.0, width * 0.18, 0.0, max(width, height) * 0.72)
            sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0)
            sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.13)
            cr.set_source(sheen)
            cr.paint()

    # 3. Authentic Unity Dash velvet noise grain
    if chameleon.show_noise and _NOISE_SURFACE and _NOISE_SURFACE is not False:
        pat = cairo.SurfacePattern(_NOISE_SURFACE)
        pat.set_extend(cairo.EXTEND_REPEAT)
        cr.set_source(pat)
        cr.paint_with_alpha(0.09)

    cr.restore()

    # 4. Crisp Unity Shutdown-Dialog / Dash inner bright hairline + outer dark edge
    if draw_border:
        cr.save()
        cr.set_operator(cairo.OPERATOR_OVER)
        _rounded_rect(cr, 1.5, 1.5, width - 3.0, height - 3.0, max(0.0, radius - 1.0))
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22)
        cr.set_line_width(1.0)
        cr.stroke()

        _rounded_rect(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius)
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.60)
        cr.set_line_width(1.0)
        cr.stroke()
        cr.restore()


MUA_CSS = b"""
/* Base transparent glass containers */
window.mua-window,
dialog.mua-dialog {
    background-color: transparent;
    color: #FFFFFF;
    font-family: "Ubuntu", "Cantarell", sans-serif;
}

window.mua-window label,
dialog.mua-dialog label {
    color: #FFFFFF;
}

.mua-subtitle,
.mua-dim {
    color: rgba(255, 255, 255, 0.70);
}

.mua-title {
    font-size: 20px;
    font-weight: 300;
    color: #FFFFFF;
    letter-spacing: 0.3px;
}

.mua-section-title {
    font-size: 14px;
    font-weight: 500;
    color: rgba(255, 255, 255, 0.92);
}

/* Frameless Glass Header Bar */
.mua-header {
    background-color: rgba(0, 0, 0, 0.18);
    border-bottom: 1px solid rgba(255, 255, 255, 0.12);
    padding: 6px 12px;
}

.mua-win-btn {
    min-width: 20px;
    min-height: 20px;
    padding: 0;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.20);
    background-image: none;
    background-color: rgba(255, 255, 255, 0.10);
    color: #FFFFFF;
    box-shadow: none;
}
.mua-win-btn:hover {
    background-color: rgba(255, 255, 255, 0.24);
}
.mua-win-close {
    background-color: rgba(221, 72, 20, 0.85);
    border-color: rgba(255, 160, 120, 0.45);
}
.mua-win-close:hover {
    background-color: #E95420;
}

/* Authentic Unity Dash Search Input */
entry.mua-search {
    background-image: none;
    background-color: rgba(0, 0, 0, 0.32);
    color: #FFFFFF;
    caret-color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.34);
    border-radius: 5px;
    padding: 8px 12px;
    font-size: 15px;
    font-weight: 300;
    box-shadow: inset 0 1px 4px rgba(0, 0, 0, 0.35);
}
entry.mua-search:focus {
    border-color: rgba(255, 255, 255, 0.78);
    box-shadow: 0 0 0 2px rgba(221, 72, 20, 0.45), inset 0 1px 4px rgba(0, 0, 0, 0.35);
}

/* Glass Cards */
.mua-card {
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 7px;
    padding: 12px 14px;
}

/* Dash-style Glass Tiles */
button.mua-tile {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 7px;
    padding: 10px 8px;
    color: #FFFFFF;
    box-shadow: none;
    transition: all 140ms ease-out;
}
button.mua-tile:hover {
    background-color: rgba(255, 255, 255, 0.16);
    border-color: rgba(255, 255, 255, 0.42);
    box-shadow: 0 0 14px rgba(255, 255, 255, 0.14);
}
button.mua-tile:active {
    background-color: rgba(221, 72, 20, 0.35);
    border-color: rgba(233, 84, 32, 0.85);
}

/* Unity Shutdown-Prompt Circular Action Buttons */
button.mua-circle-btn {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 999px;
    min-width: 68px;
    min-height: 68px;
    padding: 0;
    color: #FFFFFF;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.25);
    transition: all 140ms ease-out;
}
button.mua-circle-btn:hover {
    background-color: rgba(255, 255, 255, 0.20);
    border-color: rgba(255, 255, 255, 0.72);
    box-shadow: 0 0 18px rgba(255, 255, 255, 0.24);
}
button.mua-circle-btn:active {
    background-color: rgba(221, 72, 20, 0.55);
    border-color: #E95420;
}

/* Glass Pill Buttons */
button.mua-btn {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 5px;
    padding: 6px 14px;
    color: #FFFFFF;
    box-shadow: none;
}
button.mua-btn:hover {
    background-color: rgba(255, 255, 255, 0.20);
    border-color: rgba(255, 255, 255, 0.50);
}
button.mua-btn-accent {
    background-color: rgba(221, 72, 20, 0.82);
    border-color: rgba(255, 165, 130, 0.45);
}
button.mua-btn-accent:hover {
    background-color: #E95420;
    border-color: rgba(255, 200, 175, 0.75);
}

/* Dash Bottom Lens Navigation Bar */
.mua-lens-bar {
    background-color: rgba(0, 0, 0, 0.28);
    border-top: 1px solid rgba(255, 255, 255, 0.12);
    padding: 4px 12px;
}
button.mua-lens-btn {
    background-image: none;
    background-color: transparent;
    border: none;
    border-radius: 5px;
    padding: 6px 14px;
    color: rgba(255, 255, 255, 0.55);
    box-shadow: none;
}
button.mua-lens-btn:hover {
    background-color: rgba(255, 255, 255, 0.10);
    color: #FFFFFF;
}
button.mua-lens-btn.mua-lens-active {
    color: #FFFFFF;
    border-top: 2px solid #FFFFFF;
    border-radius: 0;
    background-color: rgba(255, 255, 255, 0.08);
}

/* Sleek Glass Controls (Switch, Scale, Combo, ScrolledWindow, Code View) */
switch.mua-switch {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.16);
    border: 1px solid rgba(255, 255, 255, 0.25);
    border-radius: 14px;
    color: transparent;
}
switch.mua-switch:checked {
    background-color: #DD4814;
    border-color: rgba(255, 180, 145, 0.55);
}
switch.mua-switch slider {
    background-image: none;
    background-color: #FFFFFF;
    border-radius: 12px;
}

scale.mua-slider trough {
    background-color: rgba(255, 255, 255, 0.18);
    border: none;
    border-radius: 4px;
    min-height: 5px;
}
scale.mua-slider highlight {
    background-color: #E95420;
    border-radius: 4px;
}
scale.mua-slider slider {
    background-image: none;
    background-color: #FFFFFF;
    border: 1px solid rgba(0, 0, 0, 0.35);
    border-radius: 999px;
    min-width: 15px;
    min-height: 15px;
}

.mua-toast {
    background-color: rgba(0, 0, 0, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 20px;
    padding: 5px 14px;
    color: #FFFFFF;
}

textview.mua-code,
textview.mua-code text {
    background-color: rgba(0, 0, 0, 0.34);
    color: #F2F1F0;
    font-family: "Ubuntu Mono", monospace;
    font-size: 12px;
}

scrolledwindow,
viewport {
    background-color: transparent;
}

separator.mua-sep {
    background-color: rgba(255, 255, 255, 0.14);
    min-height: 1px;
}
"""


def install_mua_css():
    global _CSS_INSTALLED
    if _CSS_INSTALLED:
        return
    prov = Gtk.CssProvider()
    prov.load_from_data(MUA_CSS)
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(),
        prov,
        Gtk.STYLE_PROVIDER_PRIORITY_USER,
    )
    _CSS_INSTALLED = True
