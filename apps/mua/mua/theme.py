"""
MUA Glass Theme & Cairo Surface Painter
Replicates the signature Unity 7 Dash & Shutdown Dialog translucent Chameleon glass:
  - Live Chameleon RGBA translucent base synced with the active desktop wallpaper
  - Authentic Unity Dash vertical depth & velvet dark overlay
  - Authentic Unity Dash top-left sheen reflection (dash_sheen.png)
  - Subtle frosted velvet grain (dash_noise.png)
  - Crisp 1px bright white translucent inner hairline + outer dark rim (windowed),
    or seamless flush edge when maximized against Unity's Chameleon Glass Top Panel
  - Single canonical runtime stylesheet (`/opt/unity-7.8/share/mua/mua.css`) with
    live Gio.FileMonitor hot-reload across all running MUA apps.
"""

import math
import os
import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gio, GLib, Gtk

UNITY_ICON_DIR = "/opt/unity-7.8/share/unity/icons"
MUA_STYLESHEET_DEFAULT = "/opt/unity-7.8/share/mua/mua.css"

_NOISE_SURFACE = None
_SHEEN_SURFACE = None
_CSS_INSTALLED = False
_BASE_PROVIDER = None
_OVERRIDE_PROVIDER = None
_ACCENT_PROVIDER = None
_LAST_ACCENT_HEX = None
_FILE_MONITORS = []
_RELOAD_SCHEDULED = False

# Minimal emergency fallback used ONLY if mua.css cannot be found anywhere on disk
_FALLBACK_CSS = b"""
@define-color mua_accent #DD4814;
@define-color mua_accent_hover #E95420;
@define-color mua_accent_border #F19A7C;
window.mua-window, dialog.mua-dialog { background-color: transparent; color: #FFFFFF; }
"""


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


_BLUR_WP_CACHE = (None, None)  # (path, cairo.ImageSurface)


def _get_blurred_wallpaper_surface():
    global _BLUR_WP_CACHE
    try:
        schema_src = Gio.SettingsSchemaSource.get_default()
        if not schema_src or not schema_src.lookup("org.gnome.desktop.background", True):
            return None
        uri = Gio.Settings.new("org.gnome.desktop.background").get_string("picture-uri").strip()
        if not uri:
            return None
        path = uri[7:] if uri.startswith("file://") else uri
        path = path.replace("%20", " ")
        if not os.path.isfile(path):
            return None
        if _BLUR_WP_CACHE[0] == path and _BLUR_WP_CACHE[1] is not None:
            return _BLUR_WP_CACHE[1]
        # Fast Gaussian blur via Pillow if available, else multi-step bilinear Gaussian pyramid via GdkPixbuf
        surf = None
        try:
            from PIL import Image, ImageFilter
            im = Image.open(path).convert("RGBA").resize((384, 216), Image.Resampling.BILINEAR)
            im = im.filter(ImageFilter.GaussianBlur(radius=14))
            # Convert RGBA -> BGRA premultiplied for Cairo ARGB32
            r_ch, g_ch, b_ch, a_ch = im.split()
            bgra = Image.merge("RGBA", (b_ch, g_ch, r_ch, a_ch)).tobytes()
            surf = cairo.ImageSurface.create_for_data(bytearray(bgra), cairo.FORMAT_ARGB32, 384, 216, 384 * 4)
        except Exception:
            pb = GdkPixbuf.Pixbuf.new_from_file_at_scale(path, 36, 20, False)
            pb = pb.scale_simple(384, 216, GdkPixbuf.InterpType.BILINEAR)
            surf = Gdk.cairo_surface_create_from_pixbuf(pb, 1, None)
        _BLUR_WP_CACHE = (path, surf)
        return surf
    except Exception:
        return None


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
    display = Gdk.Display.get_default()
    is_wayland = (
        os.environ.get("UNITY_78_UNITE") == "1"
        or (os.environ.get("XDG_SESSION_TYPE") == "wayland" and not os.environ.get("UNITY_78_WAYLAND_HOSTED"))
        or (display is not None and "Wayland" in type(display).__name__)
    )
    glass_enabled = getattr(chameleon, "glass_enabled", True) and composited
    use_gpu_only = (
        glass_enabled
        and not is_wayland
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

    # 1. Gaussian blurred wallpaper backdrop + Dash Chameleon glass tint
    bwp = _get_blurred_wallpaper_surface() if glass_enabled else None
    if bwp is not None:
        bw = max(1.0, float(bwp.get_width()))
        bh = max(1.0, float(bwp.get_height()))
        sc = max(width / bw, height / bh)
        cr.save()
        cr.set_operator(cairo.OPERATOR_SOURCE)
        cr.translate((width - bw * sc) / 2.0, (height - bh * sc) / 2.0)
        cr.scale(sc, sc)
        cr.set_source_surface(bwp, 0.0, 0.0)
        cr.get_source().set_filter(cairo.FILTER_BILINEAR)
        cr.paint()
        cr.restore()

        cr.set_operator(cairo.OPERATOR_OVER)
        cr.set_source_rgba(dr, dg, db, min(0.84, max(0.50, alpha * 0.78)))
        cr.paint()
    else:
        cr.set_operator(cairo.OPERATOR_SOURCE)
        cr.set_source_rgba(dr, dg, db, alpha)
        cr.paint()

    # 2. Exact Unity Dash 1:1 unscaled sheen
    if chameleon.show_sheen:
        if _SHEEN_SURFACE and _SHEEN_SURFACE is not False:
            cr.save()
            cr.set_operator(cairo.OPERATOR_ATOP)
            cr.set_source_rgba(min(1.0, dr * 2.0), min(1.0, dg * 2.0), min(1.0, db * 2.0), 1.0)
            cr.mask_surface(_SHEEN_SURFACE, 0, 0)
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

    # 3. Optional ultra-subtle frosted grain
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


def resolve_mua_stylesheet_path():
    """
    Resolve the single canonical MUA runtime stylesheet:
      1. $MUA_STYLESHEET environment override (for testing MUA 2.0 themes / SDK preview)
      2. Source checkout `themes/mua/mua.css` when running directly from a repo tree
      3. Installed system runtime `/opt/unity-7.8/share/mua/mua.css`
      4. Fallback distro path `/usr/share/mua/mua.css`
    """
    env_path = os.environ.get("MUA_STYLESHEET", "").strip()
    if env_path and os.path.isfile(env_path):
        return env_path

    # If running from source tree: <repo>/apps/mua/mua/theme.py -> <repo>/themes/mua/mua.css
    repo_candidate = os.path.abspath(
        os.path.join(os.path.dirname(__file__), "..", "..", "..", "themes", "mua", "mua.css")
    )
    if os.path.isfile(repo_candidate):
        return repo_candidate

    for cand in (MUA_STYLESHEET_DEFAULT, "/usr/share/mua/mua.css"):
        if os.path.isfile(cand):
            return cand
    return MUA_STYLESHEET_DEFAULT


def resolve_mua_user_override_path():
    cfg_home = os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config"))
    return os.path.join(cfg_home, "unity-7.8", "mua-override.css")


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


def _build_accent_css(accent_hex):
    """
    Dynamic semantic accent token override layer (PRIORITY_USER + 10).
    All widget rules live in the single canonical `mua.css` stylesheet and
    reference `@mua_accent`, `@mua_accent_hover`, and `@mua_accent_border`,
    so updating `mua.css` redesigns every MUA app without interference.
    """
    hover = _lighten_hex(accent_hex, 0.14)
    border = _lighten_hex(accent_hex, 0.42)
    return (
        f"/* Dynamic Unity 7.8 Accent Tokens ({accent_hex}) */\n"
        f"@define-color mua_accent {accent_hex};\n"
        f"@define-color mua_accent_hover {hover};\n"
        f"@define-color mua_accent_border {border};\n"
        f"@define-color theme_selected_bg_color {accent_hex};\n"
        f"@define-color accent_bg_color {accent_hex};\n"
    )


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


def reload_mua_css():
    """Reload the canonical `mua.css` stylesheet (and optional user override) live."""
    global _RELOAD_SCHEDULED
    _RELOAD_SCHEDULED = False
    if _BASE_PROVIDER is not None:
        sheet = resolve_mua_stylesheet_path()
        loaded = False
        if sheet and os.path.isfile(sheet):
            try:
                _BASE_PROVIDER.load_from_path(sheet)
                loaded = True
            except Exception:
                loaded = False
        if not loaded:
            try:
                _BASE_PROVIDER.load_from_data(_FALLBACK_CSS)
            except Exception:
                pass
    if _OVERRIDE_PROVIDER is not None:
        ovr = resolve_mua_user_override_path()
        if os.path.isfile(ovr):
            try:
                _OVERRIDE_PROVIDER.load_from_path(ovr)
            except Exception:
                pass
        else:
            try:
                _OVERRIDE_PROVIDER.load_from_data(b"")
            except Exception:
                pass
    return False


def _schedule_reload():
    global _RELOAD_SCHEDULED
    if not _RELOAD_SCHEDULED:
        _RELOAD_SCHEDULED = True
        GLib.timeout_add(60, reload_mua_css)


def _setup_stylesheet_monitors():
    """Watch both the canonical `mua.css` and user `mua-override.css` for live hot-reload."""
    if _FILE_MONITORS:
        return
    targets = [resolve_mua_stylesheet_path(), resolve_mua_user_override_path()]
    watched_dirs = {}
    for t in targets:
        d = os.path.dirname(os.path.abspath(t))
        b = os.path.basename(t)
        watched_dirs.setdefault(d, set()).add(b)

    for directory, basenames in watched_dirs.items():
        if not os.path.isdir(directory):
            continue
        try:
            gdir = Gio.File.new_for_path(directory)
            mon = gdir.monitor_directory(Gio.FileMonitorFlags.WATCH_MOVES, None)

            def _on_changed(_mon, gfile, other_file, event_type, names=basenames):
                # Check BOTH gfile and other_file so atomic os.replace / install triggers reload
                for candidate in (gfile, other_file):
                    if candidate is not None:
                        try:
                            if candidate.get_basename() in names:
                                _schedule_reload()
                                return
                        except Exception:
                            pass

            mon.connect("changed", _on_changed)
            _FILE_MONITORS.append(mon)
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
    global _CSS_INSTALLED, _BASE_PROVIDER, _OVERRIDE_PROVIDER
    if not _CSS_INSTALLED:
        screen = Gdk.Screen.get_default()
        if screen is not None:
            _BASE_PROVIDER = Gtk.CssProvider()
            Gtk.StyleContext.add_provider_for_screen(
                screen,
                _BASE_PROVIDER,
                Gtk.STYLE_PROVIDER_PRIORITY_USER,
            )
            _OVERRIDE_PROVIDER = Gtk.CssProvider()
            Gtk.StyleContext.add_provider_for_screen(
                screen,
                _OVERRIDE_PROVIDER,
                Gtk.STYLE_PROVIDER_PRIORITY_USER + 5,
            )
            reload_mua_css()
            _setup_stylesheet_monitors()
            _CSS_INSTALLED = True
    if accent_hex:
        update_mua_accent_css(accent_hex)
