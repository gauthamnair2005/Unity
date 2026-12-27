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
_ACCENT_PROVIDER = None
_LAST_ACCENT_HEX = None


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
    screen = Gdk.Screen.get_default()
    composited = bool(screen is not None and screen.is_composited())
    glass_enabled = getattr(chameleon, "glass_enabled", True) and composited
    use_gpu_only = (
        glass_enabled
        and os.environ.get("MUA_SOFTWARE_GLASS") != "1"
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
    alpha = chameleon.opacity if glass_enabled else 1.0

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
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.94), 0 0 5px rgba(0, 0, 0, 0.58);
}

window.mua-window button,
dialog.mua-dialog button {
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.90);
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
    color: rgba(255, 255, 255, 0.82);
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
    background-color: rgba(8, 6, 12, 0.38);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 5px;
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
    background-color: rgba(8, 6, 12, 0.36);
    border-bottom: 1px solid rgba(255, 255, 255, 0.14);
    padding: 5px 10px;
}
.mua-statusbar {
    background-color: rgba(8, 6, 12, 0.46);
    border-top: 1px solid rgba(255, 255, 255, 0.14);
    padding: 4px 12px;
    font-size: 12px;
}
.mua-sidebar {
    background-color: rgba(8, 6, 12, 0.42);
    border-right: 1px solid rgba(255, 255, 255, 0.14);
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


def _lighten_hex(hex_color, factor=0.14):
    s = (hex_color or "#DD4814").strip().lstrip("#")
    if len(s) != 6:
        return "#E95420"
    r = int(s[0:2], 16)
    g = int(s[2:4], 16)
    b = int(s[4:6], 16)
    lr = min(255, int(r + (255 - r) * factor))
    lg = min(255, int(g + (255 - g) * factor))
    lb = min(255, int(b + (255 - b) * factor))
    return f"#{lr:02X}{lg:02X}{lb:02X}"


def _hex_rgba(hex_color, alpha):
    s = (hex_color or "#DD4814").strip().lstrip("#")
    if len(s) != 6:
        return f"rgba(221, 72, 20, {alpha:.2f})"
    r = int(s[0:2], 16)
    g = int(s[2:4], 16)
    b = int(s[4:6], 16)
    return f"rgba({r}, {g}, {b}, {alpha:.2f})"


def _build_accent_css(accent_hex):
    hover = _lighten_hex(accent_hex, 0.14)
    border = _lighten_hex(accent_hex, 0.42)
    return f"""
/* Dynamic Unity 7.8 Accent Color ({accent_hex}) */
@define-color mua_accent {accent_hex};
@define-color mua_accent_hover {hover};
@define-color mua_accent_border {border};

button.mua-btn-accent,
button.suggested-action,
.sw-action-install,
.sw-backend-pill-default,
.sw-filter-btn:checked,
.sw-filter-btn:hover,
.cc-tile.cc-active,
.cc-media-play,
.cc-cal-today {{
    background-color: {_hex_rgba(hover, 0.90)};
    border-color: {_hex_rgba(border, 0.65)};
    color: #FFFFFF;
}}
button.mua-btn-accent:hover,
button.suggested-action:hover,
.sw-action-install:hover,
.cc-tile.cc-active:hover,
.cc-media-play:hover,
.cc-cal-today:hover,
.cc-toast-close:hover,
.cc-toast-action:hover {{
    background-color: {hover};
    border-color: {_hex_rgba(border, 0.88)};
    color: #FFFFFF;
}}
.cc-row-btn.cc-connected {{
    background-color: {_hex_rgba(hover, 0.30)};
    border-color: {_hex_rgba(hover, 0.72)};
}}
progressbar.cc-media-prog progress {{
    background-color: {hover};
}}
switch.mua-switch:checked,
switch:checked {{
    background-color: {accent_hex};
    border-color: {_hex_rgba(border, 0.60)};
}}
scale.mua-slider highlight,
scale highlight {{
    background-color: {hover};
}}
scale.mua-slider slider:hover,
scale slider:hover {{
    border-color: {hover};
}}
progressbar progress {{
    background-color: {accent_hex};
}}
checkbutton check:checked,
radiobutton radio:checked {{
    background-color: {accent_hex};
    border-color: {_hex_rgba(border, 0.70)};
}}
button.mua-tile:active {{
    background-color: {_hex_rgba(accent_hex, 0.34)};
    border-color: {_hex_rgba(hover, 0.85)};
}}
button.mua-circle-btn:active {{
    background-color: {_hex_rgba(accent_hex, 0.55)};
    border-color: {hover};
}}
button.mua-icon-btn:active,
button.mua-icon-btn:checked {{
    background-color: {_hex_rgba(accent_hex, 0.80)};
    border-color: {_hex_rgba(border, 0.58)};
}}
window.mua-window entry:not(.mua-search):focus {{
    border-color: {_hex_rgba(hover, 0.92)};
}}
window.mua-window list row:selected,
window.mua-window treeview.view:selected,
window.mua-window iconview.view:selected {{
    background-color: {_hex_rgba(accent_hex, 0.80)};
    color: #FFFFFF;
}}
window.mua-window notebook header tab:checked {{
    border-bottom-color: {hover};
}}
window.mua-window textview.mua-editor,
window.mua-window textview.mua-editor text {{
    caret-color: {hover};
}}
"""


def sync_gtk3_user_accent_css(accent_hex):
    """Persist accent CSS for standard GTK3 apps via ~/.config/gtk-3.0/unity-accent.css."""
    try:
        gtk_dir = os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "gtk-3.0")
        os.makedirs(gtk_dir, exist_ok=True)
        accent_file = os.path.join(gtk_dir, "unity-accent.css")
        hover = _lighten_hex(accent_hex, 0.14)
        css = (
            f"/* Managed by Unity 7.8 Tweaks (Accent Color: {accent_hex}) */\n"
            f"@define-color theme_selected_bg_color {accent_hex};\n"
            f"@define-color accent_bg_color {accent_hex};\n"
            f"scale highlight, progressbar progress, switch:checked {{ background-color: {accent_hex}; }}\n"
            f"button.suggested-action {{ background-color: {accent_hex}; border-color: {hover}; color: #ffffff; }}\n"
            f"button.suggested-action:hover {{ background-color: {hover}; }}\n"
            f"selection, *:selected {{ background-color: {accent_hex}; color: #ffffff; }}\n"
        )
        with open(accent_file, "w", encoding="utf-8") as f:
            f.write(css)
        gtk_css = os.path.join(gtk_dir, "gtk.css")
        imp = '@import url("unity-accent.css");'
        existing = ""
        if os.path.isfile(gtk_css):
            with open(gtk_css, "r", encoding="utf-8") as f:
                existing = f.read()
        if imp not in existing:
            with open(gtk_css, "w", encoding="utf-8") as f:
                f.write((existing.rstrip() + "\n" + imp + "\n").lstrip())
    except Exception:
        pass


def update_mua_accent_css(accent_hex, sync_gtk3=False):
    global _ACCENT_PROVIDER, _LAST_ACCENT_HEX
    if not accent_hex:
        return
    hx = accent_hex.upper()
    if sync_gtk3:
        sync_gtk3_user_accent_css(hx)
    if hx == _LAST_ACCENT_HEX and _ACCENT_PROVIDER is not None:
        return
    screen = Gdk.Screen.get_default()
    if screen is None:
        return
    if _ACCENT_PROVIDER is None:
        _ACCENT_PROVIDER = Gtk.CssProvider()
        Gtk.StyleContext.add_provider_for_screen(
            screen,
            _ACCENT_PROVIDER,
            Gtk.STYLE_PROVIDER_PRIORITY_USER + 10,
        )
    try:
        _ACCENT_PROVIDER.load_from_data(_build_accent_css(hx).encode("utf-8"))
        _LAST_ACCENT_HEX = hx
    except Exception:
        pass


def install_mua_css(accent_hex=None):
    global _CSS_INSTALLED
    if not _CSS_INSTALLED:
        prov = Gtk.CssProvider()
        prov.load_from_data(MUA_CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            prov,
            Gtk.STYLE_PROVIDER_PRIORITY_USER,
        )
        _CSS_INSTALLED = True
    if accent_hex:
        update_mua_accent_css(accent_hex)
