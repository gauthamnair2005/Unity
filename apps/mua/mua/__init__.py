"""
MUA — Modern Unity App Framework (v1.0)
Chameleon-tinted translucent glass UI stack inspired by Unity 7's Dash,
HUD, and Shutdown dialog, with full Unity Global Menu & HUD integration.
"""

from .chameleon import ChameleonEngine, CHAMELEON_PRESETS
from .os_logo import read_os_release, resolve_os_branding
from .snap_layouts import MuaSnapLayoutsPopup, SnapDragMonitor, snap_gtk_window, snap_x11_window
from .theme import (
    MUA_STYLESHEET_DEFAULT,
    install_mua_css,
    paint_mua_glass,
    reload_mua_css,
    resolve_mua_stylesheet_path,
)
from .widgets import (
    MuaActionCircle,
    MuaApplication,
    MuaComboRow,
    MuaDashButton,
    MuaDialog,
    MuaGlassCard,
    MuaLensBar,
    MuaSearchBar,
    MuaSectionHeader,
    MuaSliderRow,
    MuaSwitchRow,
    MuaTile,
    MuaTileGrid,
    MuaWindow,
)

__version__ = "1.1.0"
__all__ = [
    "__version__",
    "ChameleonEngine",
    "CHAMELEON_PRESETS",
    "install_mua_css",
    "paint_mua_glass",
    "MuaApplication",
    "MuaDashButton",
    "MuaWindow",
    "MuaSearchBar",
    "MuaSectionHeader",
    "MuaTile",
    "MuaTileGrid",
    "MuaActionCircle",
    "MuaGlassCard",
    "MuaLensBar",
    "MuaDialog",
    "MuaSwitchRow",
    "MuaSliderRow",
]
