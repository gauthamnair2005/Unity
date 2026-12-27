"""
MUA Glass Theme & Cairo Surface Painter
Replicates the signature Unity 7 Dash & Shutdown Dialog translucent Chameleon glass:
  - Live Chameleon RGBA translucent base synced with the active desktop wallpaper
  - Authentic Unity Dash vertical depth & velvet dark overlay
  - Authentic Unity Dash top-left sheen reflection (dash_sheen.png)
  - Subtle frosted velvet grain (dash_noise.png)
  - Crisp 1px bright white translucent inner hairline + outer dark rim (windowed),
    or seamless flush edge when maximized against Unity's Chameleon Glass Top Panel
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
    """
    GPU-first Chameleon Dash glass painter:
      - In default Unity 7.8 Live Wallpaper mode, Compiz's hardware GPU shader
        (`paintMuaBackdropBlur`) renders 100% of the Gaussian blur, BGHash Chameleon
        OVERLAY blend, 1:1 dash_sheen.png specular beam, SDF rounded corners, and 1px
        inner/outer borders directly on the iGPU/GPU/dGPU — so Cairo simply clears to
        pure transparent (0% CPU!) and GTK only paints crisp white foreground UI.
      - When custom presets/opacity/software-fallback are explicitly requested, falls
        back cleanly to software Cairo tinting over the GPU blur.
    """
    use_gpu_only = (
        os.environ.get("MUA_SOFTWARE_GLASS") != "1"
        and chameleon.preset == "Live Wallpaper (Auto)"
        and abs(chameleon.opacity - 0.72) < 0.015
        and chameleon.show_sheen
        and not chameleon.show_noise
    )
    if use_gpu_only:
        cr.save()
        cr.set_operator(cairo.OPERATOR_CLEAR)
        cr.paint()
        cr.restore()
        return

    _load_textures()
    r, g, b = chameleon.rgb
    alpha = chameleon.opacity

    # Unity OverlayRenderer.cpp bg_darken_layer_ = nux::Color(0.9f, 0.9f, 0.9f, 1.0f)
    dr = r * 0.90
    dg = g * 0.90
    db = b * 0.90

    cr.save()
    cr.set_operator(cairo.OPERATOR_SOURCE)
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0)
    cr.paint()

    inset = 0.5 if draw_border else 0.0
    _rounded_rect(cr, inset, inset, width - 2.0 * inset, height - 2.0 * inset, radius)
    cr.clip()

    # 1. Exact uniform Dash Chameleon base (no artificial vertical gradient!)
    cr.set_operator(cairo.OPERATOR_SOURCE)
    cr.set_source_rgba(dr, dg, db, alpha)
    cr.paint()

    # 2. Exact Unity Dash 1:1 unscaled sheen: dst_rgb *= (1 + sheen_a), dst_a unchanged!
    if chameleon.show_sheen:
        if _SHEEN_SURFACE and _SHEEN_SURFACE is not False:
            cr.save()
            cr.set_operator(cairo.OPERATOR_ATOP)
            cr.set_source_rgba(min(1.0, dr * 2.0), min(1.0, dg * 2.0), min(1.0, db * 2.0), 1.0)
            cr.mask_surface(_SHEEN_SURFACE, 0, 0)
            # Subtle white specular lift matching Unity's OVERLAY composition over blurred highlights
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14)
            cr.mask_surface(_SHEEN_SURFACE, 0, 0)
            cr.restore()
        else:
            cr.save()
            cr.set_operator(cairo.OPERATOR_ATOP)
            sheen = cairo.RadialGradient(width * 0.16, 0.0, 8.0, width * 0.16, 0.0, max(width, height) * 0.72)
            sheen.add_color_stop_rgba(0.0, min(1.0, dr * 1.9 + 0.06), min(1.0, dg * 1.9 + 0.06), min(1.0, db * 1.9 + 0.06), 0.35)
            sheen.add_color_stop_rgba(1.0, dr, dg, db, 0.0)
            cr.set_source(sheen)
            cr.paint()
            cr.restore()

    # 3. Optional ultra-subtle frosted grain (off by default to match OverlayRenderer.cpp cleanly)
    if chameleon.show_noise and _NOISE_SURFACE and _NOISE_SURFACE is not False:
        cr.save()
        cr.set_operator(cairo.OPERATOR_ATOP)
        pat = cairo.SurfacePattern(_NOISE_SURFACE)
        pat.set_extend(cairo.EXTEND_REPEAT)
        cr.set_source(pat)
        cr.paint_with_alpha(0.035)
        cr.restore()

    cr.restore()

    # 4. Crisp Unity Dash / Shutdown-Dialog inner bright hairline + outer dark edge
    if draw_border:
        cr.save()
        cr.set_operator(cairo.OPERATOR_OVER)
        _rounded_rect(cr, 1.5, 1.5, width - 3.0, height - 3.0, max(0.0, radius - 1.0))
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22)
        cr.set_line_width(1.0)
        cr.stroke()

        _rounded_rect(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius)
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.68)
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
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.85), 0 0 5px rgba(0, 0, 0, 0.42);
}

window.mua-window button,
dialog.mua-dialog button {
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.78);
}

/* Adaptive Light-Surface Contrast (auto-toggled when Chameleon luminance > 0.50) */
window.mua-window.mua-light,
window.mua-window.mua-light label,
dialog.mua-dialog.mua-light,
dialog.mua-dialog.mua-light label {
    color: #141414;
    text-shadow: 0 1px 2px rgba(255, 255, 255, 0.85);
}
window.mua-window.mua-light .mua-dim,
window.mua-window.mua-light .mua-subtitle {
    color: rgba(20, 20, 20, 0.72);
    text-shadow: 0 1px 2px rgba(255, 255, 255, 0.70);
}
window.mua-window.mua-light button,
window.mua-window.mua-light button label {
    color: #141414;
    text-shadow: 0 1px 2px rgba(255, 255, 255, 0.80);
}
window.mua-window.mua-light button.mua-btn-accent,
window.mua-window.mua-light button.mua-btn-accent label {
    color: #FFFFFF;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.65);
}
window.mua-window.mua-light .mua-card {
    background-color: rgba(0, 0, 0, 0.06);
    border-color: rgba(0, 0, 0, 0.16);
}

.mua-subtitle,
.mua-dim {
    color: rgba(255, 255, 255, 0.68);
}

.mua-title {
    font-size: 20px;
    font-weight: 300;
    color: #FFFFFF;
    letter-spacing: 0.2px;
}

.mua-section-title {
    font-size: 14px;
    font-weight: 400;
    color: rgba(255, 255, 255, 0.94);
}

/* Authentic Unity 7 Dash Top Control Strip */
.mua-header {
    background-color: rgba(0, 0, 0, 0.14);
    border-bottom: 1px solid rgba(255, 255, 255, 0.09);
    padding: 4px 10px;
    min-height: 24px;
}

.mua-header-max {
    background-color: transparent;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    padding: 4px 10px;
    min-height: 24px;
}

.mua-header-title {
    font-size: 13px;
    font-weight: 500;
    color: rgba(255, 255, 255, 0.92);
}

/* Authentic Unity 7 Dash Search Box */
.mua-search-wrap {
    background-color: rgba(0, 0, 0, 0.36);
    border: 1px solid rgba(255, 255, 255, 0.50);
    border-radius: 3px;
    padding: 5px 10px;
    box-shadow: inset 0 1px 4px rgba(0, 0, 0, 0.42);
}
.mua-search-wrap.mua-search-focused {
    border-color: rgba(255, 255, 255, 0.85);
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.22), inset 0 1px 4px rgba(0, 0, 0, 0.42);
}
entry.mua-search {
    background-image: none;
    background-color: transparent;
    color: #FFFFFF;
    caret-color: #FFFFFF;
    border: none;
    padding: 2px 4px;
    font-size: 16px;
    font-weight: 300;
    box-shadow: none;
}
entry.mua-search:focus {
    box-shadow: none;
    border: none;
}

/* Glass Cards */
.mua-card {
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.13);
    border-radius: 4px;
    padding: 12px 14px;
}

/* Dash-style Glass Tiles */
button.mua-tile {
    background-image: none;
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 10px 8px;
    color: #FFFFFF;
    box-shadow: none;
    transition: all 130ms ease-out;
}
button.mua-tile:hover {
    background-color: rgba(255, 255, 255, 0.14);
    border-color: rgba(255, 255, 255, 0.36);
    box-shadow: 0 0 14px rgba(255, 255, 255, 0.14);
}
button.mua-tile:active {
    background-color: rgba(221, 72, 20, 0.32);
    border-color: rgba(233, 84, 32, 0.85);
}

/* Unity Shutdown-Prompt Circular Action Buttons */
button.mua-circle-btn {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 999px;
    min-width: 68px;
    min-height: 68px;
    padding: 0;
    color: #FFFFFF;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.28);
    transition: all 140ms ease-out;
}
button.mua-circle-btn:hover {
    background-color: rgba(255, 255, 255, 0.20);
    border-color: rgba(255, 255, 255, 0.75);
    box-shadow: 0 0 18px rgba(255, 255, 255, 0.25);
}
button.mua-circle-btn:active {
    background-color: rgba(221, 72, 20, 0.55);
    border-color: #E95420;
}

/* Glass Pill Buttons */
button.mua-btn {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 3px;
    padding: 6px 14px;
    color: #FFFFFF;
    box-shadow: none;
}
button.mua-btn:hover {
    background-color: rgba(255, 255, 255, 0.20);
    border-color: rgba(255, 255, 255, 0.56);
}
button.mua-btn-accent {
    background-color: rgba(221, 72, 20, 0.86);
    border-color: rgba(255, 175, 140, 0.45);
}
button.mua-btn-accent:hover {
    background-color: #E95420;
    border-color: rgba(255, 205, 180, 0.80);
}

/* Authentic Unity 7 Dash Bottom Lens Navigation Bar */
.mua-lens-bar {
    background-color: rgba(0, 0, 0, 0.36);
    border-top: 1px solid rgba(255, 255, 255, 0.11);
    padding: 0 12px 4px 12px;
    min-height: 44px;
}
button.mua-lens-btn {
    background-image: none;
    background-color: transparent;
    border: none;
    border-radius: 0;
    padding: 2px 14px 4px 14px;
    color: rgba(255, 255, 255, 0.50);
    opacity: 0.48;
    box-shadow: none;
    transition: opacity 120ms ease-out;
}
button.mua-lens-btn:hover {
    background-color: transparent;
    color: #FFFFFF;
    opacity: 0.85;
}
button.mua-lens-btn.mua-lens-active {
    color: #FFFFFF;
    opacity: 1.0;
    background-color: transparent;
}

/* Sleek Glass Controls (Switch, Scale, Code View, Scrollbars) */
switch.mua-switch {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.16);
    border: 1px solid rgba(255, 255, 255, 0.26);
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
    background-color: rgba(0, 0, 0, 0.62);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 18px;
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

/* Shared MUA Glass Chrome for Native Apps (Toolbars, Sidebars, Lists, Trees, Tabs, Inputs) */
.mua-toolbar {
    background-color: rgba(0, 0, 0, 0.16);
    border-bottom: 1px solid rgba(255, 255, 255, 0.10);
    padding: 5px 10px;
}
.mua-statusbar {
    background-color: rgba(0, 0, 0, 0.24);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    padding: 4px 12px;
    font-size: 12px;
}
.mua-sidebar {
    background-color: rgba(0, 0, 0, 0.20);
    border-right: 1px solid rgba(255, 255, 255, 0.10);
}
window.mua-window paned > separator {
    background-color: rgba(255, 255, 255, 0.12);
    min-width: 1px;
    min-height: 1px;
}
button.mua-icon-btn {
    background-image: none;
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 4px 7px;
    color: #FFFFFF;
    box-shadow: none;
    transition: all 110ms ease-out;
}
button.mua-icon-btn:hover {
    background-color: rgba(255, 255, 255, 0.16);
    border-color: rgba(255, 255, 255, 0.28);
}
button.mua-icon-btn:active,
button.mua-icon-btn:checked {
    background-color: rgba(221, 72, 20, 0.78);
    border-color: rgba(255, 185, 155, 0.55);
}
button.mua-icon-btn:disabled {
    opacity: 0.42;
}
window.mua-window entry:not(.mua-search),
window.mua-window spinbutton {
    background-image: none;
    background-color: rgba(0, 0, 0, 0.34);
    color: #FFFFFF;
    caret-color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.30);
    border-radius: 4px;
    padding: 4px 8px;
    box-shadow: none;
}
window.mua-window entry:not(.mua-search):focus {
    border-color: rgba(233, 84, 32, 0.90);
}
window.mua-window combobox button.combo {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.09);
    color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 4px;
    padding: 4px 10px;
    box-shadow: none;
}
window.mua-window combobox button.combo:hover {
    background-color: rgba(255, 255, 255, 0.18);
    border-color: rgba(255, 255, 255, 0.44);
}
window.mua-window list {
    background-color: transparent;
    color: #FFFFFF;
}
window.mua-window list row {
    background-color: transparent;
    border-radius: 5px;
    margin: 1px 4px;
    padding: 5px 8px;
    color: #FFFFFF;
}
window.mua-window list row:hover {
    background-color: rgba(255, 255, 255, 0.12);
}
window.mua-window list row:selected {
    background-color: rgba(221, 72, 20, 0.78);
    color: #FFFFFF;
}
window.mua-window treeview.view,
window.mua-window iconview.view {
    background-color: transparent;
    color: #FFFFFF;
}
window.mua-window treeview.view:selected,
window.mua-window iconview.view:selected {
    background-color: rgba(221, 72, 20, 0.78);
    color: #FFFFFF;
    border-radius: 5px;
}
window.mua-window treeview header button {
    background-image: none;
    background-color: rgba(0, 0, 0, 0.24);
    color: rgba(255, 255, 255, 0.85);
    border: none;
    border-bottom: 1px solid rgba(255, 255, 255, 0.14);
    border-right: 1px solid rgba(255, 255, 255, 0.08);
    padding: 5px 8px;
    box-shadow: none;
}
window.mua-window notebook,
window.mua-window notebook stack {
    background-color: transparent;
    border: none;
}
window.mua-window notebook header {
    background-color: rgba(0, 0, 0, 0.22);
    border-bottom: 1px solid rgba(255, 255, 255, 0.12);
}
window.mua-window notebook header tab {
    background-image: none;
    background-color: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    padding: 6px 12px;
    color: rgba(255, 255, 255, 0.70);
    box-shadow: none;
}
window.mua-window notebook header tab:hover {
    background-color: rgba(255, 255, 255, 0.08);
    color: #FFFFFF;
}
window.mua-window notebook header tab:checked {
    background-color: rgba(255, 255, 255, 0.10);
    border-bottom-color: #E95420;
    color: #FFFFFF;
}
window.mua-window textview.mua-editor,
window.mua-window textview.mua-editor text {
    background-color: rgba(0, 0, 0, 0.22);
    color: #FFFFFF;
    caret-color: #E95420;
}
window.mua-window scrollbar {
    background-color: transparent;
}
window.mua-window scrollbar slider {
    background-color: rgba(255, 255, 255, 0.28);
    border-radius: 6px;
    min-width: 6px;
    min-height: 6px;
}
window.mua-window scrollbar slider:hover {
    background-color: rgba(255, 255, 255, 0.48);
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
