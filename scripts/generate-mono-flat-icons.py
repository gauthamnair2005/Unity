#!/usr/bin/env python3
"""
Unity 7.8 MUA Accent-Aware Freestanding Icon Theme Generator (Unity-Mono-Flat)
- Full-color icons ({name}.svg): Clean freestanding vector logos with NO colored
  background tiles — refined light-neutral structure paired with the active MUA
  accent color (zero funky/garish rainbow squares) to match the translucent
  Chameleon glass design language.
- Symbolic icons ({name}-symbolic.svg): Pure-filled (#bebebe) GTK3-safe flat
  monochrome silhouettes (zero stroke= attributes) for MUA bottom tab/lens bars,
  toolbars, sidebars, and Dash scope/lens consistency.
"""

import math
import os
import re
import sys
import xml.etree.ElementTree as ET

SVG_HEADER = '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24">'
SYM_SVG_HEADER = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24">'
SVG_FOOTER = '</svg>\n'

# =============================================================================
# 1. MONOCHROME SILHOUETTES (kept intact for *-symbolic.svg and base glyphs)
# =============================================================================
SYMBOLIC_ICONS = {
    # ---------- Core Unity / MUA Apps ----------
    "unity-photos": '<rect x="3.5" y="4.5" width="17" height="15" rx="2.4" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="9" cy="9.5" r="1.7" fill="#ffffff"/><path d="M4.5 17.5L9.5 12.8L13 16L15.5 13.5L19.5 17.5" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
    "unity-sound-recorder": '<rect x="9" y="3.5" width="6" height="11" rx="3" fill="#ffffff"/><path d="M5.8 11.5C5.8 15 8.4 17.5 12 17.5C15.6 17.5 18.2 15 18.2 11.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><line x1="12" y1="17.5" x2="12" y2="20.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><line x1="8.5" y1="20.5" x2="15.5" y2="20.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "unity-music": '<path d="M9.5 16.8V6.2L19 4.5V15.0" fill="none" stroke="#ffffff" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/><line x1="9.5" y1="9.6" x2="19" y2="7.9" stroke="#ffffff" stroke-width="1.8"/><circle cx="7.2" cy="17.2" r="2.4" fill="#ffffff"/><circle cx="16.7" cy="15.4" r="2.4" fill="#ffffff"/>',
    "unity-mua-studio": '<rect x="3" y="4" width="18" height="16" rx="2.4" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8.5 9.2L5.8 12L8.5 14.8M15.5 9.2L18.2 12L15.5 14.8M13.2 8.2L10.8 15.8" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "unity-calendar": '<rect x="3.5" y="5" width="17" height="15.5" rx="2.3" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="3.5" y1="9.8" x2="20.5" y2="9.8" stroke="#ffffff" stroke-width="1.8"/><line x1="8" y1="3" x2="8" y2="6.8" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="16" y1="3" x2="16" y2="6.8" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><rect x="7" y="12.5" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/><rect x="10.7" y="12.5" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/><rect x="14.4" y="12.5" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/><rect x="7" y="16" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/><rect x="10.7" y="16" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/>',
    "unity-mail": '<rect x="3" y="5.5" width="18" height="13" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M3.8 6.8L12 13.2L20.2 6.8" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "unity-maps": '<path d="M12 2.8C8.3 2.8 5.4 5.7 5.4 9.3C5.4 14.2 12 21.2 12 21.2C12 21.2 18.6 14.2 18.6 9.3C18.6 5.7 15.7 2.8 12 2.8Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><circle cx="12" cy="9.3" r="2.6" fill="#ffffff"/>',
    "unity-weather": '<circle cx="8.6" cy="8.4" r="3.1" fill="#ffffff"/><path d="M7.6 18.2H17.2A3.6 3.6 0 0 0 17.6 11.1A4.8 4.8 0 0 0 8.5 9.8A3.8 3.8 0 0 0 7.6 18.2Z" fill="#ffffff"/>',
    "unity-contacts": '<circle cx="12" cy="8.4" r="3.6" fill="#ffffff"/><path d="M5.2 19.6C5.2 15.8 8.2 13.4 12 13.4C15.8 13.4 18.8 15.8 18.8 19.6" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "unity-screenshot": '<path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8M16 4H18.5A1.5 1.5 0 0 1 20 5.5V8M20 16V18.5A1.5 1.5 0 0 1 18.5 20H16M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16" fill="none" stroke="#ffffff" stroke-width="2.0" stroke-linecap="round"/><circle cx="12" cy="12" r="3.0" fill="none" stroke="#ffffff" stroke-width="1.9"/>',
    "unity-logs": '<rect x="4" y="3.5" width="16" height="17" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="7.5" y1="8.2" x2="16.5" y2="8.2" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><line x1="7.5" y1="12" x2="16.5" y2="12" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><line x1="7.5" y1="15.8" x2="13.2" y2="15.8" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "unity-passwords": '<circle cx="8.6" cy="12" r="3.8" fill="none" stroke="#ffffff" stroke-width="2.0"/><path d="M12.4 12H20.4M17.4 12V15.4M20.2 12V14.8" fill="none" stroke="#ffffff" stroke-width="2.0" stroke-linecap="round"/>',
    "system-file-manager": '<path d="M3 5.5C3 4.4 3.9 3.5 5 3.5H9.6L11.4 5.5H19C20.1 5.5 21 6.4 21 7.5V18.5C21 19.6 20.1 20.5 19 20.5H5C3.9 20.5 3 19.6 3 18.5V5.5Z" fill="#ffffff"/><rect x="6.5" y="10" width="11" height="1.8" rx="0.9" fill="#000000" fill-opacity="0.32"/><rect x="6.5" y="14" width="7.5" height="1.8" rx="0.9" fill="#000000" fill-opacity="0.32"/>',
    "utilities-terminal": '<rect x="2.5" y="4" width="19" height="16" rx="2.5" fill="none" stroke="#ffffff" stroke-width="2"/><path d="M6.8 9.2L10.5 12L6.8 14.8" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><line x1="12.2" y1="14.8" x2="17" y2="14.8" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "accessories-text-editor": '<path d="M15.5 4.2H5.5A1.5 1.5 0 0 0 4 5.7V18.3A1.5 1.5 0 0 0 5.5 19.8H17A1.5 1.5 0 0 0 18.5 18.3V14.2" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/><line x1="7.2" y1="8.8" x2="12.5" y2="8.8" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/><line x1="7.2" y1="12.5" x2="10.5" y2="12.5" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/><path d="M12.2 15.6L18.9 8.9L21.1 11.1L14.4 17.8L11.2 18.8Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
    "unity-notes": '<rect x="4.5" y="5" width="15" height="16.2" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="8.2" y1="2.8" x2="8.2" y2="6.6" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><line x1="12" y1="2.8" x2="12" y2="6.6" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><line x1="15.8" y1="2.8" x2="15.8" y2="6.6" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><circle cx="8.2" cy="10.8" r="1.05" fill="#ffffff"/><line x1="10.8" y1="10.8" x2="16.2" y2="10.8" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/><circle cx="8.2" cy="14.4" r="1.05" fill="#ffffff"/><line x1="10.8" y1="14.4" x2="16.2" y2="14.4" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/><circle cx="8.2" cy="18" r="1.05" fill="#ffffff"/><line x1="10.8" y1="18" x2="14.5" y2="18" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/>',
    "unity-archiver": '<rect x="3.5" y="4" width="17" height="16" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="3.5" y1="9" x2="20.5" y2="9" stroke="#ffffff" stroke-width="1.7"/><rect x="10.6" y="9" width="2.8" height="2" fill="#ffffff"/><rect x="10.6" y="12.4" width="2.8" height="2" fill="#ffffff"/><rect x="10.6" y="15.8" width="2.8" height="2.4" rx="0.6" fill="#ffffff"/>',
    "unity-media-player": '<circle cx="12" cy="12" r="9.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><polygon points="10,8.2 16.8,12 10,15.8" fill="#ffffff"/>',
    "unity-clock": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 7V12.2L15.8 14.4" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "accessories-calculator": '<rect x="4.5" y="3" width="15" height="18" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="7.5" y="6" width="9" height="3.2" rx="0.8" fill="#ffffff"/><circle cx="8.5" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="12" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="15.5" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="8.5" cy="16.6" r="1.1" fill="#ffffff"/><circle cx="12" cy="16.6" r="1.1" fill="#ffffff"/><circle cx="15.5" cy="16.6" r="1.1" fill="#ffffff"/>',
    "preferences-system": '<circle cx="12" cy="12" r="3.4" fill="none" stroke="#ffffff" stroke-width="2"/><path d="M12 3V5.4M12 18.6V21M3 12H5.4M18.6 12H21M5.6 5.6L7.3 7.3M16.7 16.7L18.4 18.4M18.4 5.6L16.7 7.3M7.3 16.7L5.6 18.4" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "preferences-desktop": '<line x1="4" y1="7" x2="20" y2="7" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="9" cy="7" r="2.2" fill="#ffffff"/><line x1="4" y1="12" x2="20" y2="12" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="15.5" cy="12" r="2.2" fill="#ffffff"/><line x1="4" y1="17" x2="20" y2="17" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="10.5" cy="17" r="2.2" fill="#ffffff"/>',
    "unity-online-accounts": '<path d="M6.8 18H17.5C19.7 18 21.5 16.3 21.5 14.2C21.5 12.2 20 10.6 18 10.4C17.4 7.4 14.8 5.2 11.7 5.2C8.3 5.2 5.6 7.8 5.4 11.1C3.7 11.5 2.5 13 2.5 14.8C2.5 16.6 4 18 6.8 18Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/>',

    # ---------- Power, Digital Wellbeing, Parental Controls & Settings Panels ----------
    "preferences-system-power-management": '<rect x="3" y="6.5" width="15.5" height="11" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="19" y="10" width="2" height="4" rx="0.8" fill="#ffffff"/><path d="M11.6 8.5L8.8 12.4H11.2L10.2 15.6L13.5 11.4H11L11.6 8.5Z" fill="#ffffff"/>',
    "unity-wellbeing": '<path d="M6.5 3.5H17.5M6.5 20.5H17.5M8 3.5V7.5L12 11.5L16 7.5V3.5M8 20.5V16.5L12 12.5L16 16.5V20.5" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/><path d="M9.6 18.5H14.4L12 15.5Z" fill="#ffffff"/>',
    "unity-parental-controls": '<path d="M12 3L19.5 6.2V11.8C19.5 16.3 16.3 19.8 12 21.2C7.7 19.8 4.5 16.3 4.5 11.8V6.2L12 3Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><circle cx="12" cy="10.2" r="2" fill="#ffffff"/><path d="M8.8 16C9.2 14.1 10.4 13.2 12 13.2C13.6 13.2 14.8 14.1 15.2 16" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "preferences-system-network": '<path d="M3.5 9.5C8.2 5.2 15.8 5.2 20.5 9.5M6.5 12.8C9.5 10 14.5 10 17.5 12.8M9.5 16C10.9 14.7 13.1 14.7 14.5 16" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="18.8" r="1.4" fill="#ffffff"/>',
    "bluetooth": '<path d="M7.8 7.2L16.2 16.0L12 19.8V4.2L16.2 8.0L7.8 16.8" fill="none" stroke="#ffffff" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>',
    "bluetooth-disabled": '<path d="M7.8 7.2L16.2 16.0L12 19.8V4.2L16.2 8.0L7.8 16.8" fill="none" stroke="#ffffff" stroke-opacity="0.42" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/><line x1="4.5" y1="19.5" x2="19.5" y2="4.5" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "preferences-desktop-display-randr": '<rect x="3" y="4" width="18" height="12.5" rx="1.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="8" y1="20" x2="16" y2="20" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="12" y1="16.5" x2="12" y2="20" stroke="#ffffff" stroke-width="1.9"/>',
    "preferences-desktop-keyboard": '<rect x="2.5" y="6" width="19" height="12" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="5.5" y="9" width="2" height="2" rx="0.4" fill="#ffffff"/><rect x="9" y="9" width="2" height="2" rx="0.4" fill="#ffffff"/><rect x="12.5" y="9" width="2" height="2" rx="0.4" fill="#ffffff"/><rect x="16" y="9" width="2.5" height="2" rx="0.4" fill="#ffffff"/><rect x="7" y="13.5" width="10" height="2" rx="0.6" fill="#ffffff"/>',
    "preferences-desktop-accessibility": '<circle cx="12" cy="5.5" r="2" fill="#ffffff"/><path d="M5 9.5H19M12 9.5V14.5M12 14.5L9 20.5M12 14.5L15 20.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "preferences-desktop-locale": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.8"/><ellipse cx="12" cy="12" rx="4.2" ry="9" fill="none" stroke="#ffffff" stroke-width="1.6"/><line x1="3.5" y1="9" x2="20.5" y2="9" stroke="#ffffff" stroke-width="1.5"/><line x1="3.5" y1="15" x2="20.5" y2="15" stroke="#ffffff" stroke-width="1.5"/>',
    "preferences-system-users": '<circle cx="9.5" cy="8.2" r="3" fill="#ffffff"/><path d="M4 18.5C4.5 14.8 6.8 13 9.5 13C12.2 13 14.5 14.8 15 18.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="16.5" cy="9.5" r="2.2" fill="#ffffff" fill-opacity="0.8"/><path d="M15.8 13.5C18 13.8 19.6 15.4 20 18.2" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "preferences-system-sharing": '<circle cx="17.5" cy="6" r="2.3" fill="#ffffff"/><circle cx="6.5" cy="12" r="2.3" fill="#ffffff"/><circle cx="17.5" cy="18" r="2.3" fill="#ffffff"/><line x1="8.6" y1="10.9" x2="15.4" y2="7.1" stroke="#ffffff" stroke-width="1.8"/><line x1="8.6" y1="13.1" x2="15.4" y2="16.9" stroke="#ffffff" stroke-width="1.8"/>',
    "unity-sound-panel": '<polygon points="4,9.5 8.5,9.5 13,5.5 13,18.5 8.5,14.5 4,14.5" fill="#ffffff"/><path d="M16 8.8C17.6 10.4 17.6 13.6 16 15.2M18.6 6.5C21.4 9.5 21.4 14.5 18.6 17.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "unity-color-panel": '<circle cx="12" cy="8.5" r="4.2" fill="none" stroke="#ffffff" stroke-width="1.8"/><circle cx="8.5" cy="14.5" r="4.2" fill="none" stroke="#ffffff" stroke-width="1.8"/><circle cx="15.5" cy="14.5" r="4.2" fill="none" stroke="#ffffff" stroke-width="1.8"/>',
    "printer": '<path d="M7 8V4H17V8M6 17H4.5C3.7 17 3 16.3 3 15.5V10.5C3 9.7 3.7 9 4.5 9H19.5C20.3 9 21 9.7 21 10.5V15.5C21 16.3 20.3 17 19.5 17H18" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><rect x="7" y="13.5" width="10" height="6.5" fill="none" stroke="#ffffff" stroke-width="1.8"/>',
    "system-lock-screen": '<rect x="5.4" y="10.4" width="13.2" height="9.8" rx="2.6" fill="none" stroke="#ffffff" stroke-width="2.0"/><path d="M8.2 10.4V7.6A3.8 3.8 0 0 1 15.8 7.6V10.4" fill="none" stroke="#ffffff" stroke-width="2.0" stroke-linecap="round"/><circle cx="12" cy="14.3" r="1.4" fill="#ffffff"/><line x1="12" y1="15.2" x2="12" y2="17.6" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "system-software-update": '<path d="M12 4V14.5M12 14.5L8 10.5M12 14.5L16 10.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><rect x="4" y="17.5" width="16" height="2.4" rx="1.2" fill="#ffffff"/>',
    "org.gnome.Software": '<path d="M5 7.5H19L18 20H6L5 7.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><path d="M9 7.5V6C9 4.3 10.3 3 12 3C13.7 3 15 4.3 15 6V7.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="13.8" r="2.1" fill="#ffffff"/>',

    # ---------- Browsers & Communications ----------
    "web-browser": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><polygon points="15.8,8.2 13.6,13.6 8.2,15.8 10.4,10.4" fill="#ffffff"/>',
    "firefox": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M17.5 8.5C15.5 6.5 11.8 6.5 9.6 8.7C7.4 10.9 7.8 14.8 10.8 16.5C13.5 18 16.8 16.8 18.2 14.2" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="12.2" cy="12.2" r="2.2" fill="#ffffff"/>',
    "chromium": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="12" r="3.4" fill="#ffffff"/><line x1="12" y1="8.6" x2="20" y2="8.6" stroke="#ffffff" stroke-width="1.8"/><line x1="9" y1="13.7" x2="5" y2="6.8" stroke="#ffffff" stroke-width="1.8"/><line x1="15" y1="13.7" x2="11" y2="20.6" stroke="#ffffff" stroke-width="1.8"/>',
    "thunderbird": '<rect x="3" y="5.5" width="18" height="13" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M3.8 6.8L12 13L20.2 6.8" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/>',
    "discord": '<path d="M5.5 7.2C7.4 6.2 9.5 5.8 12 5.8C14.5 5.8 16.6 6.2 18.5 7.2L20 16.5C18.2 17.8 16.2 18.4 14.2 18.6L13.2 17H10.8L9.8 18.6C7.8 18.4 5.8 17.8 4 16.5L5.5 7.2Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><circle cx="9.2" cy="12.2" r="1.4" fill="#ffffff"/><circle cx="14.8" cy="12.2" r="1.4" fill="#ffffff"/>',
    "telegram": '<path d="M20.5 4.5L3.5 11.2L9.5 13.4L17.5 7.8L11.8 14.8L16.5 19.2L20.5 4.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
    "slack": '<path d="M9.5 5.5V18.5M14.5 5.5V18.5M5.5 9.5H18.5M5.5 14.5H18.5" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "transmission-gtk": '<path d="M12 4V16M12 16L8 12M12 16L16 12M12 4L9 7M12 4L15 7" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/><rect x="5" y="18.2" width="14" height="2" rx="1" fill="#ffffff"/>',

    # ---------- Office & Documents (LibreOffice + Viewers) ----------
    "libreoffice-writer": '<path d="M4.5 3H14L19.5 8.5V21H4.5V3Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><path d="M14 3V8.5H19.5" fill="none" stroke="#ffffff" stroke-width="1.7" stroke-linejoin="round"/><path d="M7.4 10.2L8.8 14.6L10.3 11.4L11.8 14.6L13.2 10.2" fill="none" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/><line x1="15.2" y1="11.2" x2="17" y2="11.2" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"/><line x1="15.2" y1="14.2" x2="17" y2="14.2" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"/><line x1="7.5" y1="17.8" x2="16.8" y2="17.8" stroke="#ffffff" stroke-width="1.75" stroke-linecap="round"/>',
    "libreoffice-calc": '<rect x="4" y="4" width="16" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="4" y1="9.3" x2="20" y2="9.3" stroke="#ffffff" stroke-width="1.6"/><line x1="4" y1="14.7" x2="20" y2="14.7" stroke="#ffffff" stroke-width="1.6"/><line x1="10" y1="4" x2="10" y2="20" stroke="#ffffff" stroke-width="1.6"/>',
    "libreoffice-impress": '<rect x="3.5" y="4.5" width="17" height="12" rx="1.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="7" y="10.5" width="2.4" height="3.5" fill="#ffffff"/><rect x="10.8" y="8" width="2.4" height="6" fill="#ffffff"/><rect x="14.6" y="9.2" width="2.4" height="4.8" fill="#ffffff"/><line x1="12" y1="16.5" x2="12" y2="20" stroke="#ffffff" stroke-width="1.9"/><line x1="8.5" y1="20" x2="15.5" y2="20" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "libreoffice-draw": '<circle cx="9.2" cy="9.5" r="4" fill="none" stroke="#ffffff" stroke-width="1.9"/><polygon points="14.5,9.5 19.5,18.5 9.5,18.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/>',
    "libreoffice-math": '<path d="M5 13L8 17.5L11.5 7H19" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><line x1="13.5" y1="11.5" x2="18.5" y2="16.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><line x1="18.5" y1="11.5" x2="13.5" y2="16.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "libreoffice-startcenter": '<path d="M5 3.5H14.5L19 8V20.5H5V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><path d="M14.5 3.5V8H19" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
    "atril": '<path d="M4.5 5.5C4.5 4.7 5.2 4 6 4H11.5C12.3 4 12.8 4.4 12 5V19C11.2 18.4 10 18 8.5 18H4.5V5.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M19.5 5.5C19.5 4.7 18.8 4 18 4H12.5C11.7 4 11.2 4.4 12 5V19C12.8 18.4 14 18 15.5 18H19.5V5.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
    "org.gnome.Yelp": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M9.6 9.2C9.8 7.8 10.8 7 12.1 7C13.6 7 14.6 7.9 14.6 9.2C14.6 10.5 13.4 11.1 12.4 11.8C12 12.1 12 12.6 12 13.4" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><circle cx="12" cy="16.5" r="1.2" fill="#ffffff"/>',
    "accessories-character-map": '<rect x="4" y="4" width="16" height="16" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8.5 16.5L12 7.5L15.5 16.5M9.7 13.8H14.3" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',

    # ---------- Development & Editors ----------
    "code": '<path d="M8.5 7.5L3.8 12L8.5 16.5M15.5 7.5L20.2 12L15.5 16.5M13.2 5.5L10.8 18.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "antigravity": '<path d="M12 3.5L19.5 19.5H15.6L14.1 16H9.9L8.4 19.5H4.5L12 3.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><circle cx="12" cy="11.5" r="1.6" fill="#ffffff"/>',
    "gvim": '<polygon points="4.5,5 9.5,5 9.5,14.2 15.8,5 19.8,5 10.2,19.5 6.8,19.5 6.8,8.2 4.5,8.2" fill="#ffffff"/>',
    "qemu": '<rect x="4" y="5" width="16" height="14" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="7.5" y="8.5" width="9" height="7" rx="1" fill="none" stroke="#ffffff" stroke-width="1.7"/><circle cx="12" cy="12" r="1.3" fill="#ffffff"/>',

    # ---------- Media, Graphics & Creative ----------
    "vlc": '<path d="M10.2 4.5H13.8L17.8 18.5H6.2L10.2 4.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><line x1="8.6" y1="10.5" x2="15.4" y2="10.5" stroke="#ffffff" stroke-width="1.8"/><line x1="7.4" y1="14.5" x2="16.6" y2="14.5" stroke="#ffffff" stroke-width="1.8"/><line x1="4" y1="19.5" x2="20" y2="19.5" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "spotify": '<circle cx="12" cy="12" r="9.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M7.5 9.6C10.5 8.6 14 8.9 16.8 10.4M8.2 12.6C10.7 11.9 13.6 12.1 15.9 13.3M9 15.5C11 15 13.2 15.2 15 16.1" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "org.gnome.Rhythmbox3": '<rect x="5" y="3.5" width="14" height="17" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="13.5" r="4" fill="none" stroke="#ffffff" stroke-width="1.8"/><circle cx="12" cy="13.5" r="1.3" fill="#ffffff"/><circle cx="12" cy="7" r="1.1" fill="#ffffff"/>',
    "gimp": '<path d="M4.5 18.5C6.5 18.5 8 17.3 8.5 15.5L16.8 6.8C17.6 6 18.9 6 19.6 6.8C20.3 7.5 20.3 8.8 19.5 9.5L11 17.8C9.2 19.4 6.5 19.8 4.5 18.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/>',
    "inkscape": '<polygon points="12,3.5 20,12 16,15 17.5,18.5 12,20.5 6.5,18.5 8,15 4,12" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><polygon points="12,6.2 15.2,9.8 12,11 8.8,9.8" fill="#ffffff"/>',
    "obs": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="8.2" r="2.6" fill="none" stroke="#ffffff" stroke-width="1.7"/><circle cx="8.8" cy="14.2" r="2.6" fill="none" stroke="#ffffff" stroke-width="1.7"/><circle cx="15.2" cy="14.2" r="2.6" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    "blender": '<circle cx="13" cy="13" r="5.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="13" cy="13" r="2.2" fill="#ffffff"/><line x1="10.2" y1="8.4" x2="6.2" y2="5.2" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="7.8" y1="12" x2="3.8" y2="12" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="9" y1="16.5" x2="5.5" y2="19.2" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "org.gnome.Screenshot": '<rect x="3.5" y="6" width="17" height="13" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8.5 6L10 4H14L15.5 6" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><circle cx="12" cy="12.5" r="3.4" fill="none" stroke="#ffffff" stroke-width="1.9"/>',
    "org.gnome.SimpleScan": '<rect x="4" y="4" width="16" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="4" y1="12" x2="20" y2="12" stroke="#ffffff" stroke-width="2.2"/>',

    # ---------- System Utilities & Games ----------
    "org.gnome.SystemMonitor": '<rect x="3" y="4.5" width="18" height="15" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M5.5 13H8.5L10.5 8.5L13.5 16L15.5 11.5L18.5 13" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "org.gnome.DiskUtility": '<circle cx="12" cy="12" r="8.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="12" r="2.4" fill="#ffffff"/><line x1="12" y1="12" x2="17.8" y2="17.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "gparted": '<circle cx="12" cy="12" r="8.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 12V3.2A8.8 8.8 0 0 1 20.5 14Z" fill="#ffffff" fill-opacity="0.85"/><circle cx="12" cy="12" r="2.2" fill="#000000"/>',
    "steam": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="14.8" cy="9.5" r="2.2" fill="#ffffff"/><circle cx="8.5" cy="14.5" r="1.8" fill="#ffffff"/><line x1="13.2" y1="10.8" x2="9.8" y2="13.5" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/>',
    "application-x-executable": '<rect x="4" y="4" width="16" height="16" rx="2.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="12" r="3" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 7V9M12 15V17M7 12H9M15 12H17" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "dialog-information": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="8" r="1.3" fill="#ffffff"/><line x1="12" y1="11" x2="12" y2="16.8" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "usb-creator-gtk": '<rect x="7" y="9" width="10" height="11" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="9" y="4" width="6" height="5" fill="none" stroke="#ffffff" stroke-width="1.8"/><path d="M12 12V17M9.8 14.5L12 12L14.2 14.5" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
    "applications-games": '<rect x="3" y="7" width="18" height="11" rx="4.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8.5 10.5V14.5M6.5 12.5H10.5" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="15.5" cy="11.2" r="1.1" fill="#ffffff"/><circle cx="17.5" cy="13.2" r="1.1" fill="#ffffff"/>',
    "computer": '<rect x="3" y="4" width="18" height="12.5" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="8" y1="20" x2="16" y2="20" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="12" y1="16.5" x2="12" y2="20" stroke="#ffffff" stroke-width="1.9"/>',

    # ---------- Media Player Drag & Drop, Power Plans & Software Center Tabs ----------
    "multimedia-video-player": '<rect x="3" y="4.5" width="18" height="15" rx="2.6" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-dasharray="3.2 2.2"/><polygon points="10,9 16,12 10,15" fill="#ffffff"/>',
    "power-profile-performance": '<path d="M4.2 16.5A8.5 8.5 0 1 1 19.8 16.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><path d="M12 14.5L16.8 8.2" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/><circle cx="12" cy="14.8" r="1.8" fill="#ffffff"/>',
    "power-profile-balanced": '<path d="M4.2 16.5A8.5 8.5 0 1 1 19.8 16.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><path d="M12 14.5V7.2" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/><circle cx="12" cy="14.8" r="1.8" fill="#ffffff"/>',
    "power-profile-power-saver": '<path d="M19 5C11.5 5 6 9.2 6 16.5C6 18 6.4 19 6.4 19C6.4 19 7.8 19.2 9.5 19.2C15.5 19.2 19 14.5 19 5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><path d="M6.5 18.8L14 11.2" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "system-software-install": '<path d="M5 7.5H19L18 20H6L5 7.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><path d="M9 7.5V6C9 4.3 10.3 3 12 3C13.7 3 15 4.3 15 6V7.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 10.8V16.8M9.5 14.3L12 16.8L14.5 14.3" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
    "software-update-available": '<path d="M12 4.5V15M12 4.5L8 8.5M12 4.5L16 8.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><rect x="4.5" y="18" width="15" height="2.2" rx="1.1" fill="#ffffff"/>',
    "emblem-default": '<circle cx="12" cy="12" r="8.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8 12.2L10.8 15L16.2 9.2" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>',
    "system-search": '<circle cx="10.5" cy="10.5" r="6.5" fill="none" stroke="#ffffff" stroke-width="2"/><line x1="15.3" y1="15.3" x2="20.2" y2="20.2" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/>',

    # ---------- Network, Tethering & Mobile Data ----------
    "network-wired": '<rect x="3" y="4.5" width="18" height="11" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="12" y1="15.5" x2="12" y2="19.5" stroke="#ffffff" stroke-width="1.9"/><line x1="6" y1="19.5" x2="18" y2="19.5" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "network-cellular": '<rect x="3.5" y="15.5" width="3" height="4.5" rx="0.9" fill="#ffffff"/><rect x="8.2" y="12" width="3" height="8" rx="0.9" fill="#ffffff"/><rect x="12.9" y="8.2" width="3" height="11.8" rx="0.9" fill="#ffffff"/><rect x="17.6" y="4.5" width="3" height="15.5" rx="0.9" fill="#ffffff"/>',
    "network-vpn": '<rect x="5" y="10.5" width="14" height="9.5" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M8.5 10.5V7.5C8.5 5.5 10 4 12 4C14 4 15.5 5.5 15.5 7.5V10.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="15.2" r="1.4" fill="#ffffff"/>',
    "phone": '<rect x="6.5" y="2.8" width="11" height="18.4" rx="2.4" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="18.2" r="1.1" fill="#ffffff"/>',
    "network-usb-tether": '<line x1="12" y1="4.5" x2="12" y2="18.5" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><polygon points="12,2.8 9.8,6.2 14.2,6.2" fill="#ffffff"/><path d="M12 15.5L7.5 12V9.2" fill="none" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/><circle cx="7.5" cy="8.5" r="1.4" fill="#ffffff"/><path d="M12 13.5L16.5 10.5V8.5" fill="none" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/><rect x="15.2" y="7" width="2.6" height="2.6" rx="0.5" fill="#ffffff"/><circle cx="12" cy="19.2" r="1.7" fill="#ffffff"/>',

    # ---------- Media, Navigation, Actions & Status UI ----------
    "media-playback-start": '<polygon points="7,4.8 19,12 7,19.2" fill="#ffffff"/>',
    "media-playback-pause": '<rect x="6.2" y="5" width="4.2" height="14" rx="1.2" fill="#ffffff"/><rect x="13.6" y="5" width="4.2" height="14" rx="1.2" fill="#ffffff"/>',
    "media-playback-stop": '<rect x="5.5" y="5.5" width="13" height="13" rx="2" fill="#ffffff"/>',
    "media-skip-forward": '<polygon points="4.5,5.5 13.5,12 4.5,18.5" fill="#ffffff"/><rect x="15.5" y="5.5" width="3" height="13" rx="1" fill="#ffffff"/>',
    "media-skip-backward": '<polygon points="19.5,5.5 10.5,12 19.5,18.5" fill="#ffffff"/><rect x="5.5" y="5.5" width="3" height="13" rx="1" fill="#ffffff"/>',
    "audio-volume-high": '<polygon points="3.5,9 8,9 13,5 13,19 8,15 3.5,15" fill="#ffffff"/><path d="M16 8.8C17.6 10.4 17.6 13.6 16 15.2M18.6 6.4C21.4 9.4 21.4 14.6 18.6 17.6" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "audio-volume-muted": '<polygon points="3.5,9 8,9 13,5 13,19 8,15 3.5,15" fill="#ffffff"/><line x1="16" y1="9" x2="21" y2="15" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="21" y1="9" x2="16" y2="15" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "display-brightness": '<circle cx="12" cy="12" r="4.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 3V5.2M12 18.8V21M3 12H5.2M18.8 12H21M5.6 5.6L7.2 7.2M16.8 16.8L18.4 18.4M18.4 5.6L16.8 7.2M7.2 16.8L5.6 18.4" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/>',
    "notifications-disabled": '<path d="M16.5 15.5A6.8 6.8 0 0 1 8.5 7.5A6.8 6.8 0 1 0 16.5 15.5Z" fill="#ffffff"/>',
    "go-previous": '<path d="M15 5.5L8.5 12L15 18.5" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    "go-next": '<path d="M9 5.5L15.5 12L9 18.5" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    "go-up": '<path d="M5.5 15L12 8.5L18.5 15" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    "view-refresh": '<path d="M19.0 12.6A7.1 7.1 0 1 1 17.2 7.2" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/><path d="M18.4 4.2V8.4H14.2" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>',
    "system-reboot": '<path d="M19.2 12.4A7.2 7.2 0 1 1 17.2 7.0" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/><path d="M18.6 3.8V8.4H14.0" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    "system-log-out": '<path d="M13.2 4.6H7.2C5.9 4.6 5.0 5.5 5.0 6.8V17.2C5.0 18.5 5.9 19.4 7.2 19.4H13.2" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/><line x1="10.2" y1="12.0" x2="19.4" y2="12.0" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/><path d="M15.8 8.4L19.6 12.0L15.8 15.6" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>',
    "view-grid": '<rect x="4" y="4" width="6.5" height="6.5" rx="1.4" fill="#ffffff"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.4" fill="#ffffff"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.4" fill="#ffffff"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.4" fill="#ffffff"/>',
    "view-list": '<line x1="8" y1="7" x2="20" y2="7" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="4.8" cy="7" r="1.2" fill="#ffffff"/><line x1="8" y1="12" x2="20" y2="12" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="4.8" cy="12" r="1.2" fill="#ffffff"/><line x1="8" y1="17" x2="20" y2="17" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="4.8" cy="17" r="1.2" fill="#ffffff"/>',
    "list-add": '<line x1="12" y1="5" x2="12" y2="19" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/><line x1="5" y1="12" x2="19" y2="12" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/>',
    "list-remove": '<line x1="5" y1="12" x2="19" y2="12" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/>',
    "window-close": '<line x1="6.5" y1="6.5" x2="17.5" y2="17.5" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/><line x1="17.5" y1="6.5" x2="6.5" y2="17.5" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/>',
    "edit-paste": '<rect x="5" y="5" width="14" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="8.5" y="3" width="7" height="3.5" rx="1" fill="#ffffff"/><line x1="8.5" y1="11.5" x2="15.5" y2="11.5" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/><line x1="8.5" y1="15.2" x2="14" y2="15.2" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/>',
    "view-reveal": '<path d="M2.5 12C4.8 7.8 8.2 6 12 6C15.8 6 19.2 7.8 21.5 12C19.2 16.2 15.8 18 12 18C8.2 18 4.8 16.2 2.5 12Z" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="12" cy="12" r="2.8" fill="#ffffff"/>',
    "view-conceal": '<path d="M2.5 12C4.8 7.8 8.2 6 12 6C15.8 6 19.2 7.8 21.5 12C19.2 16.2 15.8 18 12 18C8.2 18 4.8 16.2 2.5 12Z" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="4" y1="20" x2="20" y2="4" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "avatar-default": '<circle cx="12" cy="8.2" r="3.4" fill="#ffffff"/><path d="M5 19.5C5.8 15.2 8.4 13.5 12 13.5C15.6 13.5 18.2 15.2 19 19.5" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "alarm": '<circle cx="12" cy="13" r="7.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 8.8V13L15 14.8M4.5 5.5L7.5 3.5M19.5 5.5L16.5 3.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "document-save": '<path d="M5 4H16.5L20 7.5V19.5H5V4Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><rect x="8" y="4" width="6.5" height="5" fill="none" stroke="#ffffff" stroke-width="1.6"/><rect x="8" y="13" width="8" height="6.5" fill="none" stroke="#ffffff" stroke-width="1.6"/>',
    "folder-new": '<path d="M3 6C3 4.9 3.9 4 5 4H9.4L11.2 6H19C20.1 6 21 6.9 21 8V18C21 19.1 20.1 20 19 20H5C3.9 20 3 19.1 3 18V6Z" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="12" y1="10" x2="12" y2="16" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="9" y1="13" x2="15" y2="13" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "dialog-warning": '<path d="M12 3.5L21 19.5H3L12 3.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><line x1="12" y1="9.5" x2="12" y2="14" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="16.8" r="1.1" fill="#ffffff"/>',
    "system-shutdown": '<path d="M7.6 7.4A7.2 7.2 0 1 0 16.4 7.4" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/><line x1="12" y1="3.4" x2="12" y2="11.4" stroke="#ffffff" stroke-width="2.3" stroke-linecap="round"/>',

    # ---------- Places & Folders ----------
    "folder": '<path d="M3 6C3 4.9 3.9 4 5 4H9.4L11.2 6H19C20.1 6 21 6.9 21 8V18C21 19.1 20.1 20 19 20H5C3.9 20 3 19.1 3 18V6Z" fill="#ffffff"/>',
    "user-home": '<path d="M3.5 11.5L12 4L20.5 11.5V19.5H14.5V14H9.5V19.5H3.5V11.5Z" fill="#ffffff"/>',
    "user-desktop": '<rect x="3" y="4.5" width="18" height="12.5" rx="1.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="8" y1="20" x2="16" y2="20" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><line x1="12" y1="17" x2="12" y2="20" stroke="#ffffff" stroke-width="1.9"/>',
    "folder-documents": '<path d="M5.5 3.5H14.5L18.5 7.5V20.5H5.5V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><line x1="8.5" y1="11.5" x2="15.5" y2="11.5" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/><line x1="8.5" y1="15" x2="15.5" y2="15" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/>',
    "folder-download": '<path d="M12 4V14.5M12 14.5L7.5 10M12 14.5L16.5 10" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/><line x1="5" y1="19" x2="19" y2="19" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "folder-music": '<path d="M9 17.5V6.5L19 4.5V15.5" fill="none" stroke="#ffffff" stroke-width="2" stroke-linejoin="round"/><circle cx="6.8" cy="17.5" r="2.2" fill="#ffffff"/><circle cx="16.8" cy="15.5" r="2.2" fill="#ffffff"/>',
    "folder-pictures": '<rect x="3.5" y="4.5" width="17" height="15" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="8.5" cy="9.2" r="1.5" fill="#ffffff"/><path d="M4.5 17.5L9.5 12.5L13 15.8L16 12.8L19.5 17.5" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
    "folder-videos": '<rect x="3" y="5" width="18" height="14" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><polygon points="10,9 15.5,12 10,15" fill="#ffffff"/>',
    "folder-remote": '<path d="M6.8 17.5H17.5C19.5 17.5 21 16 21 14C21 12.1 19.6 10.6 17.7 10.4C17.1 7.6 14.7 5.5 11.7 5.5C8.5 5.5 5.9 8 5.7 11.1C4 11.5 3 12.9 3 14.5C3 16.2 4.4 17.5 6.8 17.5Z" fill="#ffffff"/>',
    "user-trash": '<path d="M5 7H19M9 4H15M7 7L8 20H16L17 7" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "user-trash-full": '<path d="M5 7H19M9 4H15" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round"/><path d="M7 7L8 20H16L17 7Z" fill="#ffffff"/>',
    "drive-harddisk": '<rect x="4" y="5" width="16" height="14" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="4" y1="14.5" x2="20" y2="14.5" stroke="#ffffff" stroke-width="1.6"/><circle cx="16.5" cy="17" r="1" fill="#ffffff"/>',
    "drive-removable-media": '<rect x="7" y="9" width="10" height="11" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="9" y="4" width="6" height="5" fill="none" stroke="#ffffff" stroke-width="1.8"/>',

    # ---------- Mimetypes ----------
    "text-x-generic": '<path d="M6 3.5H14.5L18.5 7.5V20.5H6V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><line x1="8.8" y1="11" x2="15.2" y2="11" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"/><line x1="8.8" y1="14.5" x2="15.2" y2="14.5" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"/>',
    "audio-x-generic": '<path d="M9.5 17V6.8L18.5 5V15.2" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><circle cx="7.4" cy="17" r="2" fill="#ffffff"/><circle cx="16.4" cy="15.2" r="2" fill="#ffffff"/>',
    "video-x-generic": '<rect x="3.5" y="5" width="17" height="14" rx="2" fill="none" stroke="#ffffff" stroke-width="1.8"/><polygon points="10.2,9 15.6,12 10.2,15" fill="#ffffff"/>',
    "image-x-generic": '<rect x="3.5" y="4.5" width="17" height="15" rx="2" fill="none" stroke="#ffffff" stroke-width="1.8"/><circle cx="8.5" cy="9" r="1.4" fill="#ffffff"/><path d="M5 17.5L9.8 12.6L13.2 15.8L16.2 13L19.2 17.5" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    "package-x-generic": '<path d="M12 3.2L20 7.4V16.6L12 20.8L4 16.6V7.4L12 3.2Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M4 7.4L12 11.6L20 7.4M12 11.6V20.8" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    "application-pdf": '<path d="M5.5 3.5H14.5L18.5 7.5V20.5H5.5V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><rect x="8" y="12" width="8" height="4.2" rx="0.8" fill="#ffffff"/>',
    "text-x-script": '<path d="M5.5 3.5H14.5L18.5 7.5V20.5H5.5V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M8.5 12L11 14L8.5 16M12.5 16H15.5" fill="none" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>',

    # ---------- Tweak & Settings Categories ----------
    "unity-tweak-launcher": '<rect x="3.5" y="4" width="17" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="5.5" y="6" width="3.2" height="12" rx="0.8" fill="#ffffff"/>',
    "unity-tweak-panel": '<rect x="3.5" y="4" width="17" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="5.5" y="6" width="13" height="2.8" rx="0.8" fill="#ffffff"/>',
    "unity-tweak-workspaces": '<rect x="4" y="4.5" width="7" height="6.5" rx="1.2" fill="#ffffff"/><rect x="13" y="4.5" width="7" height="6.5" rx="1.2" fill="none" stroke="#ffffff" stroke-width="1.7"/><rect x="4" y="13" width="7" height="6.5" rx="1.2" fill="none" stroke="#ffffff" stroke-width="1.7"/><rect x="13" y="13" width="7" height="6.5" rx="1.2" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    "unity-tweak-theme": '<circle cx="12" cy="12" r="8.5" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 3.5A8.5 8.5 0 0 1 12 20.5Z" fill="#ffffff"/>',
    "unity-tweak-icons": '<rect x="4.5" y="4.5" width="6" height="6" rx="1.4" fill="#ffffff"/><rect x="13.5" y="4.5" width="6" height="6" rx="1.4" fill="#ffffff"/><rect x="4.5" y="13.5" width="6" height="6" rx="1.4" fill="#ffffff"/><circle cx="16.5" cy="16.5" r="3.1" fill="#ffffff"/>',
    "unity-tweak-cursors": '<polygon points="6,3.5 6,19 10.5,15 14,20.5 16.4,19.2 13,13.8 18.2,13.4" fill="#ffffff"/>',
    "unity-tweak-fonts": '<path d="M5.5 18.5L11.5 5H13L19 18.5M7.8 14H16.6" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "unity-tweak-animations": '<path d="M4 17C7 10 12 7 20 6" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/><circle cx="18.5" cy="6.5" r="2.2" fill="#ffffff"/><circle cx="11.5" cy="10.2" r="1.5" fill="#ffffff" fill-opacity="0.65"/><circle cx="6.2" cy="14.5" r="1.1" fill="#ffffff" fill-opacity="0.4"/>',
    "unity-tweak-gestures": '<rect x="3.5" y="5" width="17" height="14" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M7.5 11H16.5M14 8.5L16.5 11L14 13.5" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    "unity-tweak-desktop": '<rect x="3" y="4.5" width="18" height="12.5" rx="1.8" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="15.5" y="11" width="3" height="3.5" rx="0.6" fill="#ffffff"/><line x1="8" y1="20" x2="16" y2="20" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "unity-tweak-scrolling": '<rect x="7" y="3.5" width="10" height="17" rx="5" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="12" y1="7" x2="12" y2="11.5" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "preferences-desktop-wallpaper": '<rect x="3" y="4.5" width="18" height="15" rx="2" fill="none" stroke="#ffffff" stroke-width="1.9"/><circle cx="8.5" cy="9.2" r="1.6" fill="#ffffff"/><path d="M4.5 17.5L9.5 12.2L13 15.5L16 12.5L19.5 17.5" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/>',
}


# =============================================================================
# 2. FREESTANDING MUA ACCENT-AWARE RENDERERS (ZERO BACKGROUND TILES)
# =============================================================================

DEFAULT_ACCENT = "#DD4814"


def _hex_to_rgb(hx: str) -> tuple[int, int, int]:
    s = (hx or DEFAULT_ACCENT).strip().lstrip("#")
    if len(s) == 3:
        s = "".join(c * 2 for c in s)
    if len(s) != 6:
        return (0xDD, 0x48, 0x14)
    try:
        return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))
    except Exception:
        return (0xDD, 0x48, 0x14)


def _rgb_to_hex(r: int, g: int, b: int) -> str:
    return f"#{max(0, min(255, r)):02X}{max(0, min(255, g)):02X}{max(0, min(255, b)):02X}"


def _shade_hex(hx: str, factor: float = 0.74) -> str:
    r, g, b = _hex_to_rgb(hx)
    return _rgb_to_hex(int(round(r * factor)), int(round(g * factor)), int(round(b * factor)))


def _tint_hex(hx: str, factor: float = 0.24) -> str:
    r, g, b = _hex_to_rgb(hx)
    return _rgb_to_hex(
        int(round(r + (255 - r) * factor)),
        int(round(g + (255 - g) * factor)),
        int(round(b + (255 - b) * factor)),
    )


def mua_folder(emblem: str = "", body: str = DEFAULT_ACCENT, tab: str | None = None, lip: str | None = None) -> str:
    """Clean freestanding flat rounded folder tinted with the active MUA accent (zero background tile)."""
    tab = tab or _shade_hex(body, 0.76)
    lip = lip or _tint_hex(body, 0.22)
    parts = [
        f'<path d="M2.2 5.4C2.2 4.1 3.3 3.0 4.6 3.0H9.4C10.1 3.0 10.7 3.3 11.2 3.8L12.6 5.2H19.4C20.7 5.2 21.8 6.3 21.8 7.6V18.4C21.8 19.7 20.7 20.8 19.4 20.8H4.6C3.3 20.8 2.2 19.7 2.2 18.4V5.4Z" fill="{tab}"/>',
        f'<rect x="2.2" y="7.0" width="19.6" height="13.8" rx="3.0" fill="{body}"/>',
        f'<path d="M5.2 7.0H18.8C20.46 7.0 21.8 8.34 21.8 10.0V10.6C21.8 8.94 20.46 7.7 18.8 7.7H5.2C3.54 7.7 2.2 8.94 2.2 10.6V10.0C2.2 8.34 3.54 7.0 5.2 7.0Z" fill="{lip}"/>',
        '<path d="M2.2 17.4V17.8C2.2 19.46 3.54 20.8 5.2 20.8H18.8C20.46 20.8 21.8 19.46 21.8 17.8V17.4C21.8 19.06 20.46 20.0 18.8 20.0H5.2C3.54 20.0 2.2 19.06 2.2 17.4Z" fill="#000000" fill-opacity="0.16"/>',
    ]
    if emblem:
        parts.append(f'<g transform="translate(6.6,8.6) scale(0.45)" opacity="0.95">{emblem}</g>')
    return "".join(parts)


def mua_document(accent: str, emblem: str, page_bg: str = "#F1F5F9") -> str:
    """Clean freestanding frosted-white document sheet with restrained accent fold & emblem."""
    return (
        f'<path d="M4.2 3.8C4.2 2.4 5.3 1.3 6.7 1.3H14.5L19.8 6.6V20.2C19.8 21.6 18.7 22.7 17.3 22.7H6.7C5.3 22.7 4.2 21.6 4.2 20.2V3.8Z" fill="{page_bg}" stroke="#1E293B" stroke-opacity="0.18" stroke-width="0.6"/>'
        f'<path d="M14.5 1.3V5.2C14.5 6.0 15.1 6.6 15.9 6.6H19.8L14.5 1.3Z" fill="{accent}"/>'
        f'<rect x="4.2" y="18.2" width="15.6" height="4.5" rx="2.0" fill="{accent}"/>'
        f'<rect x="4.2" y="18.2" width="15.6" height="2.2" fill="{accent}"/>'
        f'<g transform="translate(5.4,5.4) scale(0.55)">{emblem}</g>'
    )


# Icons where the main freestanding logo uses refined MUA accent highlights
# (instead of pure light-neutral) — zero background tiles, zero garish rainbow colors.
ACCENT_FEATURED_ICONS = {
    "unity-online-accounts",
    "preferences-system-power-management",
    "unity-wellbeing",
    "unity-parental-controls",
    "preferences-system-network",
    "bluetooth",
    "preferences-desktop-display-randr",
    "preferences-desktop-accessibility",
    "preferences-desktop-locale",
    "preferences-system-users",
    "preferences-system-sharing",
    "unity-sound-panel",
    "system-lock-screen",
    "system-software-update",
    "web-browser",
    "firefox",
    "chromium",
    "thunderbird",
    "discord",
    "telegram",
    "slack",
    "transmission-gtk",
    "libreoffice-writer",
    "libreoffice-calc",
    "libreoffice-impress",
    "libreoffice-draw",
    "libreoffice-math",
    "atril",
    "org.gnome.Yelp",
    "code",
    "antigravity",
    "gvim",
    "qemu",
    "vlc",
    "spotify",
    "org.gnome.Rhythmbox3",
    "gimp",
    "inkscape",
    "obs",
    "blender",
    "org.gnome.Screenshot",
    "org.gnome.SimpleScan",
    "org.gnome.SystemMonitor",
    "gparted",
    "steam",
    "usb-creator-gtk",
    "applications-games",
    "multimedia-video-player",
    "power-profile-performance",
    "power-profile-balanced",
    "power-profile-power-saver",
    "system-software-install",
    "software-update-available",
    "emblem-default",
    "network-wired",
    "network-cellular",
    "network-vpn",
    "network-usb-tether",
    "unity-tweak-launcher",
    "unity-tweak-panel",
    "unity-tweak-workspaces",
    "unity-tweak-theme",
    "unity-tweak-icons",
    "unity-tweak-cursors",
    "unity-tweak-fonts",
    "unity-tweak-animations",
    "unity-tweak-gestures",
    "unity-tweak-desktop",
    "unity-tweak-scrolling",
    "preferences-desktop-wallpaper",
    "folder-new",
}


def mua_freestanding_glyph(glyph: str, accent: str, accent_fills: bool = False) -> str:
    """
    Render a clean freestanding vector logo with NO background tile:
      - Primary stroked wireframe stays crisp light-neutral (#F1F5F9) so it floats cleanly
        on translucent dark Chameleon glass and reads sharply at all sizes.
      - When `accent_fills` is True, filled focal elements (or the primary strokes if the
        glyph has no filled focal elements) carry the refined MUA accent color.
    """
    fg = "#F1F5F9"
    if not accent_fills:
        return glyph.replace('fill="#ffffff"', f'fill="{fg}"').replace('stroke="#ffffff"', f'stroke="{fg}"')
    # If the glyph has both stroked structure and filled focal accents, keep structure crisp
    # light-neutral and tint the filled focal elements with the active MUA accent!
    has_stroke = 'stroke="#ffffff"' in glyph
    has_fill = 'fill="#ffffff"' in glyph
    if has_stroke and has_fill:
        return glyph.replace('stroke="#ffffff"', f'stroke="{fg}"').replace('fill="#ffffff"', f'fill="{accent}"')
    # Purely filled or purely stroked logo -> tint the main logo itself with the refined accent
    return glyph.replace('fill="#ffffff"', f'fill="{accent}"').replace('stroke="#ffffff"', f'stroke="{accent}"')


def build_color_icon(name: str, accent: str = DEFAULT_ACCENT) -> str:
    """Build the freestanding, accent-aware MUA vector SVG body for `name` (no background tiles)."""
    acc = (accent or DEFAULT_ACCENT).upper()
    acc_dark = _shade_hex(acc, 0.74)
    acc_light = _tint_hex(acc, 0.24)

    # --- Bespoke Core MUA Apps (Freestanding, zero background tiles) ---
    if name == "system-file-manager":
        # Freestanding sleek two-drawer Files cabinet in MUA accent + crisp white handles
        return (
            f'<rect x="3.2" y="3.0" width="17.6" height="18.0" rx="3.0" fill="{acc}"/>'
            f'<path d="M6.2 3.0H17.8C19.46 3.0 20.8 4.34 20.8 6.0V6.6C20.8 4.94 19.46 3.7 17.8 3.7H6.2C4.54 3.7 3.2 4.94 3.2 6.6V6.0C3.2 4.34 4.54 3.0 6.2 3.0Z" fill="{acc_light}"/>'
            f'<line x1="3.2" y1="12.0" x2="20.8" y2="12.0" stroke="{acc_dark}" stroke-width="1.6"/>'
            '<rect x="8.8" y="6.8" width="6.4" height="1.9" rx="0.95" fill="#F8FAFC"/>'
            '<rect x="8.8" y="15.3" width="6.4" height="1.9" rx="0.95" fill="#F8FAFC"/>'
        )

    if name == "org.gnome.Software":
        # Freestanding sleek Software shopping bag in MUA accent + crisp white handle & emblem
        return (
            '<path d="M8.6 7.8V5.8C8.6 4.0 10.1 2.6 12.0 2.6C13.9 2.6 15.4 4.0 15.4 5.8V7.8" fill="none" stroke="#F1F5F9" stroke-width="2.0" stroke-linecap="round"/>'
            f'<path d="M4.2 7.6H19.8L18.7 19.6C18.6 20.5 17.8 21.2 16.9 21.2H7.1C6.2 21.2 5.4 20.5 5.3 19.6L4.2 7.6Z" fill="{acc}"/>'
            f'<path d="M4.2 7.6H19.8L19.7 8.5H4.3Z" fill="{acc_light}"/>'
            '<circle cx="12.0" cy="14.3" r="2.6" fill="none" stroke="#F8FAFC" stroke-width="1.8"/>'
            '<circle cx="12.0" cy="14.3" r="0.9" fill="#F8FAFC"/>'
        )

    if name == "utilities-terminal":
        # Freestanding minimalist dark-slate terminal frame + crisp white > and MUA accent _ cursor
        return (
            '<rect x="2.4" y="3.8" width="19.2" height="16.4" rx="2.8" fill="#1E2430" stroke="#CBD5E1" stroke-width="1.5"/>'
            '<path d="M6.4 8.8L10.6 12.0L6.4 15.2" fill="none" stroke="#F8FAFC" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>'
            f'<line x1="12.2" y1="15.2" x2="17.6" y2="15.2" stroke="{acc}" stroke-width="2.3" stroke-linecap="round"/>'
        )

    if name == "accessories-text-editor":
        # Freestanding clean sheet + MUA accent pencil
        return (
            '<path d="M15.4 3.6H5.6A1.8 1.8 0 0 0 3.8 5.4V18.6A1.8 1.8 0 0 0 5.6 20.4H16.8A1.8 1.8 0 0 0 18.6 18.6V14.2" fill="none" stroke="#F1F5F9" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>'
            '<line x1="7.0" y1="8.4" x2="12.4" y2="8.4" stroke="#94A3B8" stroke-width="1.7" stroke-linecap="round"/>'
            '<line x1="7.0" y1="12.0" x2="10.4" y2="12.0" stroke="#94A3B8" stroke-width="1.7" stroke-linecap="round"/>'
            f'<path d="M12.0 15.8L18.6 9.2L20.8 11.4L14.2 18.0L11.0 19.0Z" fill="{acc}" stroke="#F8FAFC" stroke-width="0.9" stroke-linejoin="round"/>'
        )

    if name == "unity-notes":
        # Freestanding clean ringed notepad + MUA accent bullet markers
        return (
            '<rect x="4.4" y="4.8" width="15.2" height="16.4" rx="2.4" fill="#F1F5F9" stroke="#334155" stroke-opacity="0.25" stroke-width="0.7"/>'
            '<line x1="8.2" y1="2.8" x2="8.2" y2="6.6" stroke="#94A3B8" stroke-width="2.0" stroke-linecap="round"/>'
            '<line x1="12.0" y1="2.8" x2="12.0" y2="6.6" stroke="#94A3B8" stroke-width="2.0" stroke-linecap="round"/>'
            '<line x1="15.8" y1="2.8" x2="15.8" y2="6.6" stroke="#94A3B8" stroke-width="2.0" stroke-linecap="round"/>'
            f'<circle cx="8.0" cy="10.6" r="1.15" fill="{acc}"/>'
            '<line x1="10.6" y1="10.6" x2="16.4" y2="10.6" stroke="#475569" stroke-width="1.65" stroke-linecap="round"/>'
            f'<circle cx="8.0" cy="14.0" r="1.15" fill="{acc}"/>'
            '<line x1="10.6" y1="14.0" x2="16.4" y2="14.0" stroke="#475569" stroke-width="1.65" stroke-linecap="round"/>'
            f'<circle cx="8.0" cy="17.4" r="1.15" fill="{acc}"/>'
            '<line x1="10.6" y1="17.4" x2="14.6" y2="17.4" stroke="#475569" stroke-width="1.65" stroke-linecap="round"/>'
        )

    if name == "unity-archiver":
        # Freestanding clean archive box + MUA accent zipper teeth
        return (
            '<rect x="3.4" y="3.8" width="17.2" height="16.4" rx="2.6" fill="none" stroke="#F1F5F9" stroke-width="1.9"/>'
            '<line x1="3.4" y1="8.8" x2="20.6" y2="8.8" stroke="#CBD5E1" stroke-width="1.6"/>'
            f'<rect x="10.5" y="8.8" width="3.0" height="2.2" rx="0.4" fill="{acc}"/>'
            f'<rect x="10.5" y="12.2" width="3.0" height="2.2" rx="0.4" fill="{acc}"/>'
            f'<rect x="10.5" y="15.6" width="3.0" height="2.6" rx="0.6" fill="{acc}"/>'
        )

    if name == "unity-media-player":
        # Freestanding crisp ring + MUA accent play triangle
        return (
            '<circle cx="12" cy="12" r="9.2" fill="none" stroke="#F1F5F9" stroke-width="1.9"/>'
            f'<polygon points="9.8,7.9 17.0,12.0 9.8,16.1" fill="{acc}"/>'
        )

    if name == "unity-clock":
        # Freestanding crisp clock ring + white hour hand & MUA accent minute hand
        return (
            '<circle cx="12" cy="12" r="9.1" fill="none" stroke="#F1F5F9" stroke-width="1.9"/>'
            '<path d="M12 6.6V12.0" fill="none" stroke="#F1F5F9" stroke-width="2.0" stroke-linecap="round"/>'
            f'<path d="M12 12.0L16.2 14.5" fill="none" stroke="{acc}" stroke-width="2.1" stroke-linecap="round"/>'
            '<circle cx="12" cy="12" r="1.4" fill="#F8FAFC"/>'
        )

    if name == "accessories-calculator":
        # Freestanding clean calculator frame + muted display & MUA accent '=' key
        return (
            '<rect x="4.4" y="2.8" width="15.2" height="18.4" rx="2.6" fill="none" stroke="#F1F5F9" stroke-width="1.85"/>'
            '<rect x="7.2" y="5.6" width="9.6" height="3.5" rx="0.9" fill="#CBD5E1"/>'
            '<circle cx="8.5" cy="12.5" r="1.15" fill="#F1F5F9"/>'
            '<circle cx="12.0" cy="12.5" r="1.15" fill="#F1F5F9"/>'
            '<circle cx="15.5" cy="12.5" r="1.15" fill="#F1F5F9"/>'
            '<circle cx="8.5" cy="16.5" r="1.15" fill="#F1F5F9"/>'
            '<circle cx="12.0" cy="16.5" r="1.15" fill="#F1F5F9"/>'
            f'<circle cx="15.5" cy="16.5" r="1.4" fill="{acc}"/>'
        )

    if name == "preferences-system":
        # Freestanding Settings gear in crisp light-neutral with MUA accent core ring
        return (
            f'<circle cx="12" cy="12" r="3.6" fill="none" stroke="{acc}" stroke-width="2.2"/>'
            '<path d="M12 2.8V5.4M12 18.6V21.2M2.8 12H5.4M18.6 12H21.2M5.5 5.5L7.4 7.4M16.6 16.6L18.5 18.5M18.5 5.5L16.6 7.4M7.4 16.6L5.5 18.5" stroke="#F1F5F9" stroke-width="2.2" stroke-linecap="round"/>'
        )

    if name == "preferences-desktop":
        # Freestanding Tweaks sliders with MUA accent knobs
        return (
            '<line x1="3.6" y1="6.8" x2="20.4" y2="6.8" stroke="#CBD5E1" stroke-width="1.8" stroke-linecap="round"/>'
            f'<circle cx="8.8" cy="6.8" r="2.3" fill="{acc}"/>'
            '<line x1="3.6" y1="12.0" x2="20.4" y2="12.0" stroke="#CBD5E1" stroke-width="1.8" stroke-linecap="round"/>'
            f'<circle cx="15.4" cy="12.0" r="2.3" fill="{acc}"/>'
            '<line x1="3.6" y1="17.2" x2="20.4" y2="17.2" stroke="#CBD5E1" stroke-width="1.8" stroke-linecap="round"/>'
            f'<circle cx="10.4" cy="17.2" r="2.3" fill="{acc}"/>'
        )

    if name == "unity-color-panel":
        # Freestanding tasteful muted triad rings (no dark box, no neon)
        return (
            '<circle cx="12" cy="8.5" r="4.3" fill="none" stroke="#D97766" stroke-width="2.0"/>'
            '<circle cx="8.4" cy="14.5" r="4.3" fill="none" stroke="#5B9A8B" stroke-width="2.0"/>'
            '<circle cx="15.6" cy="14.5" r="4.3" fill="none" stroke="#5B82B8" stroke-width="2.0"/>'
        )

    if name == "drive-harddisk":
        return (
            '<rect x="3.6" y="4.8" width="16.8" height="14.4" rx="2.4" fill="none" stroke="#F1F5F9" stroke-width="1.9"/>'
            '<line x1="3.6" y1="14.4" x2="20.4" y2="14.4" stroke="#CBD5E1" stroke-width="1.6"/>'
            f'<circle cx="16.6" cy="16.8" r="1.35" fill="{acc}"/>'
        )

    if name == "user-trash-full":
        return (
            '<path d="M5 7H19M9 4H15" stroke="#F1F5F9" stroke-width="2.0" stroke-linecap="round"/>'
            '<path d="M7 7L8 20H16L17 7Z" fill="#CBD5E1"/>'
            f'<rect x="9.2" y="10.5" width="5.6" height="1.8" rx="0.9" fill="{acc}"/>'
        )

    # --- Freestanding MUA Accent Folders ---
    if name == "folder":
        return mua_folder(body=acc)
    if name == "user-home":
        return mua_folder(SYMBOLIC_ICONS["user-home"], body=acc)
    if name == "folder-documents":
        return mua_folder(SYMBOLIC_ICONS["folder-documents"], body=acc)
    if name == "folder-download":
        return mua_folder(SYMBOLIC_ICONS["folder-download"], body=acc)
    if name == "folder-music":
        return mua_folder(SYMBOLIC_ICONS["folder-music"], body=acc)
    if name == "folder-pictures":
        return mua_folder(SYMBOLIC_ICONS["folder-pictures"], body=acc)
    if name == "folder-videos":
        return mua_folder(SYMBOLIC_ICONS["folder-videos"], body=acc)
    if name == "folder-remote":
        return mua_folder(SYMBOLIC_ICONS["folder-remote"], body="#4B6B8A")

    # --- Freestanding Clean Mimetypes ---
    if name == "text-x-generic":
        emblem = (
            '<line x1="4" y1="6" x2="20" y2="6" stroke="#475569" stroke-width="2.2" stroke-linecap="round"/>'
            '<line x1="4" y1="11.5" x2="20" y2="11.5" stroke="#475569" stroke-width="2.2" stroke-linecap="round"/>'
            '<line x1="4" y1="17" x2="14" y2="17" stroke="#475569" stroke-width="2.2" stroke-linecap="round"/>'
        )
        return mua_document("#64748B", emblem)
    if name == "application-pdf":
        emblem = (
            '<rect x="3" y="6" width="18" height="11" rx="2.2" fill="#B91C1C"/>'
            '<text x="12" y="14.2" text-anchor="middle" font-family="sans-serif" font-weight="700" font-size="7.5" fill="#ffffff">PDF</text>'
        )
        return mua_document("#B91C1C", emblem)
    if name == "audio-x-generic":
        emblem = (
            f'<path d="M9.5 17.5V6.5L19 4.5V15.5" fill="none" stroke="{acc}" stroke-width="2.4" stroke-linejoin="round"/>'
            f'<circle cx="7.2" cy="17.5" r="2.6" fill="{acc}"/>'
            f'<circle cx="16.8" cy="15.5" r="2.6" fill="{acc}"/>'
        )
        return mua_document(acc, emblem)
    if name == "video-x-generic":
        emblem = (
            f'<rect x="2.5" y="4.5" width="19" height="15" rx="2.6" fill="{acc}"/>'
            '<polygon points="9.8,8.5 16.5,12 9.8,15.5" fill="#ffffff"/>'
        )
        return mua_document(acc, emblem)
    if name == "image-x-generic":
        emblem = (
            '<rect x="2.5" y="4.5" width="19" height="15" rx="2.6" fill="#475569"/>'
            f'<circle cx="8" cy="9.2" r="1.9" fill="{acc_light}"/>'
            '<path d="M4 18L9.5 12L13.5 15.8L16.5 12.8L20 18Z" fill="#F8FAFC"/>'
        )
        return mua_document("#475569", emblem)
    if name == "text-x-script":
        emblem = (
            f'<path d="M5 8L10.5 12L5 16" fill="none" stroke="{acc}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>'
            f'<line x1="12.5" y1="16" x2="19.5" y2="16" stroke="{acc}" stroke-width="2.5" stroke-linecap="round"/>'
        )
        return mua_document(acc, emblem)
    if name == "package-x-generic":
        return (
            '<path d="M12 3.0L20.2 7.3V16.7L12 21.0L3.8 16.7V7.3L12 3.0Z" fill="#E2E8F0" fill-opacity="0.16" stroke="#F1F5F9" stroke-width="1.9" stroke-linejoin="round"/>'
            f'<path d="M3.8 7.3L12 11.6L20.2 7.3M12 11.6V21.0" fill="none" stroke="{acc}" stroke-width="1.8" stroke-linecap="round"/>'
        )

    # --- All other icons: clean freestanding vector logo (zero background tile) ---
    return mua_freestanding_glyph(SYMBOLIC_ICONS[name], acc, accent_fills=(name in ACCENT_FEATURED_ICONS))


ALIASES = {
    # Core apps & desktop aliases
    "folder-home": "user-home",
    "unity-files": "system-file-manager",
    "lomiri-filemanager-app": "system-file-manager",
    "unity-software": "org.gnome.Software",
    "unity-terminal": "utilities-terminal",
    "gnome-terminal": "utilities-terminal",
    "org.gnome.Terminal": "utilities-terminal",
    "org.gnome.Terminal.Preferences": "utilities-terminal",
    "lomiri-terminal-app": "utilities-terminal",
    "mini.xterm": "utilities-terminal",
    "unity-tweak-tool": "preferences-desktop",
    "unity-control-center": "preferences-system",
    "applications-system": "preferences-system",
    "unity-calculator": "accessories-calculator",
    "lomiri-calculator-app": "accessories-calculator",
    "engrampa": "unity-archiver",
    "org.gnome.FileRoller": "unity-archiver",
    # Settings & panels
    "unity-power-panel": "preferences-system-power-management",
    "org.gnome.PowerStats": "preferences-system-power-management",
    "unity-display-panel": "preferences-desktop-display-randr",
    "unity-datetime-panel": "unity-clock",
    "time-admin": "unity-clock",
    "activity-log-manager": "unity-wellbeing",
    "preferences-digital-wellbeing": "unity-wellbeing",
    "security-medium": "unity-parental-controls",
    "preferences-system-parental-controls": "unity-parental-controls",
    "dialog-password": "system-lock-screen",
    "preferences-desktop-screensaver": "system-lock-screen",
    "preferences-desktop-user-password": "system-lock-screen",
    "org.gnome.seahorse.Application": "system-lock-screen",
    "kwalletmanager": "system-lock-screen",
    "system-users": "preferences-system-users",
    "config-users": "preferences-system-users",
    "preferences-desktop-keyboard-shortcuts": "preferences-desktop-keyboard",
    "input-keyboard": "preferences-desktop-keyboard",
    "onboard": "preferences-desktop-keyboard",
    "ibus": "preferences-desktop-locale",
    "ibus-setup": "preferences-desktop-locale",
    "fcitx": "preferences-desktop-locale",
    "orca": "preferences-desktop-accessibility",
    "input-mouse": "unity-tweak-scrolling",
    "input-tablet": "gimp",
    "preferences-desktop-theme-global": "unity-tweak-theme",
    "kvantum": "unity-tweak-theme",
    "org.xfce.workspaces": "unity-tweak-workspaces",
    "org.xfce.xfwm4": "unity-tweak-panel",
    "org.xfce.xfwm4-tweaks": "unity-tweak-animations",
    "software-properties": "system-software-update",
    "livepatch": "system-software-update",
    "apport": "org.gnome.Yelp",
    "jockey": "application-x-executable",
    "system-run": "utilities-terminal",
    # Browsers & Comms
    "chromium-browser": "chromium",
    "google-chrome": "chromium",
    "brave-browser": "web-browser",
    "epiphany": "web-browser",
    "org.gnome.Evolution-alarm-notify": "thunderbird",
    "network-workgroup": "folder-remote",
    "map-globe": "preferences-desktop-locale",
    # Media, Photos, Viewers
    "eom": "folder-pictures",
    "org.gnome.Shotwell": "folder-pictures",
    "rhythmbox": "org.gnome.Rhythmbox3",
    "audacity": "audio-x-generic",
    "kdenlive": "folder-videos",
    "evince": "atril",
    "org.gnome.Evince": "atril",
    "bookmarks-organize": "atril",
    # Dev & System
    "visual-studio-code": "code",
    "sublime-text": "code",
    "vim": "gvim",
    "nvim": "gvim",
    "antigravity-app": "antigravity",
    "org.gnome.Resources": "org.gnome.SystemMonitor",
    "synaptic": "org.gnome.Software",
    # Mimetype aliases
    "application-x-archive": "package-x-generic",
    "application-zip": "package-x-generic",
    "application-gzip": "package-x-generic",
    "application-x-tar": "package-x-generic",
    "application-x-7z-compressed": "package-x-generic",
    "application-x-deb": "package-x-generic",
    "application-x-rpm": "package-x-generic",
    "x-office-document": "libreoffice-writer",
    "x-office-spreadsheet": "libreoffice-calc",
    "x-office-presentation": "libreoffice-impress",
    "text-html": "web-browser",
    "text-plain": "text-x-generic",
    "text-markdown": "text-x-generic",
    "text-x-python": "text-x-script",
    "text-x-csrc": "text-x-script",
    "application-json": "text-x-script",
    "application-xml": "text-x-script",
    "image-png": "image-x-generic",
    "image-jpeg": "image-x-generic",
    "audio-mpeg": "audio-x-generic",
    "video-mp4": "video-x-generic",
    # Places & categories aliases
    "inode-directory": "folder",
    "folder-publicshare": "folder",
    "folder-templates": "folder-documents",
    "network-server": "folder-remote",
    "org.gnome.Mahjongg": "applications-games",
    "org.gnome.Mines": "applications-games",
    "org.gnome.Sudoku": "applications-games",
    "gnome-aisleriot": "applications-games",
    "applications-accessories": "accessories-calculator",
    "applications-development": "code",
    "applications-graphics": "gimp",
    "applications-internet": "web-browser",
    "applications-multimedia": "unity-media-player",
    "applications-office": "libreoffice-writer",
    "applications-other": "application-x-executable",
    "applications-science": "libreoffice-math",
    "applications-utilities": "utilities-terminal",
    # UI, Power, Network, Software & Media aliases
    "speedometer": "power-profile-balanced",
    "unity-drop-media": "multimedia-video-player",
    "insert-object": "multimedia-video-player",
    "network-wireless": "preferences-system-network",
    "network-wireless-signal-excellent": "preferences-system-network",
    "network-wireless-signal-good": "preferences-system-network",
    "network-wireless-signal-ok": "preferences-system-network",
    "network-wireless-signal-weak": "preferences-system-network",
    "network-wireless-offline": "preferences-system-network",
    "network-wired-disconnected": "network-wired",
    "network-cellular-signal-excellent": "network-cellular",
    "network-cellular-4g": "network-cellular",
    "network-cellular-5g": "network-cellular",
    "bluetooth-active": "bluetooth",
    "edit-find": "system-search",
    "preferences-system-time": "unity-clock",
    "appointment-soon": "unity-clock",
    "help-about": "dialog-information",
    "weather-overcast": "unity-online-accounts",
    "audio-volume-medium": "audio-volume-high",
    "audio-volume-low": "audio-volume-high",
    "process-stop": "window-close",
    "application-exit": "system-log-out",
    "dialog-error": "dialog-warning",
    "dialog-question": "org.gnome.Yelp",
    # New MUA suite
    "unity-task-manager": "org.gnome.SystemMonitor",
    "unity-disks": "org.gnome.DiskUtility",
    "unity-document-viewer": "atril",
    "unity-camera": "org.gnome.Screenshot",
    "unity-connectivity": "preferences-system-network",
}

INDEX_THEME = """[Icon Theme]
Name=Unity-Mono-Flat
Comment=MUA freestanding accent-aware flat icon theme for Unity 7.8.1 (zero background tiles, pure-filled symbolic UI & Dash lens icons)
Inherits=Adwaita,hicolor
Directories=scalable/apps,scalable/actions,scalable/status,scalable/places,scalable/mimetypes,scalable/categories

[scalable/apps]
Size=48
MinSize=16
MaxSize=256
Type=Scalable
Context=Applications

[scalable/actions]
Size=16
MinSize=8
MaxSize=256
Type=Scalable
Context=Actions

[scalable/status]
Size=16
MinSize=8
MaxSize=256
Type=Scalable
Context=Status

[scalable/places]
Size=48
MinSize=16
MaxSize=256
Type=Scalable
Context=Places

[scalable/mimetypes]
Size=48
MinSize=16
MaxSize=256
Type=Scalable
Context=MimeTypes

[scalable/categories]
Size=48
MinSize=16
MaxSize=256
Type=Scalable
Context=Categories
"""

ACTION_KEYS = {
    "go-previous", "go-next", "go-up", "view-refresh", "view-grid", "view-list",
    "list-add", "list-remove", "window-close", "process-stop", "edit-paste",
    "edit-find", "system-search", "view-reveal", "view-conceal", "document-save",
    "folder-new", "system-shutdown", "system-reboot", "system-log-out",
    "system-lock-screen", "application-exit", "help-about",
    "media-playback-start", "media-playback-pause", "media-playback-stop",
    "media-skip-forward", "media-skip-backward",
}
STATUS_KEYS = {
    "bluetooth", "bluetooth-active", "bluetooth-disabled",
    "audio-volume-high", "audio-volume-medium", "audio-volume-low", "audio-volume-muted",
    "display-brightness", "notifications-disabled", "emblem-default",
    "power-profile-performance", "power-profile-balanced", "power-profile-power-saver",
    "speedometer", "network-wired", "network-wireless", "network-cellular",
    "network-cellular-signal-excellent", "network-cellular-4g", "network-cellular-5g",
    "network-vpn", "network-usb-tether", "software-update-available",
    "dialog-information", "dialog-warning", "dialog-error", "dialog-question",
    "avatar-default", "alarm", "appointment-soon", "weather-overcast",
}

PLACES_KEYS = {
    "folder", "folder-home", "user-home", "user-desktop", "folder-documents",
    "folder-download", "folder-music", "folder-pictures", "folder-videos",
    "folder-remote", "user-trash", "user-trash-full", "drive-harddisk",
    "drive-removable-media", "network-workgroup", "inode-directory",
    "folder-publicshare", "folder-templates", "computer", "network-server",
}
MIME_KEYS = {
    "text-x-generic", "audio-x-generic", "video-x-generic", "image-x-generic",
    "package-x-generic", "application-pdf", "text-x-script",
    "application-x-archive", "application-zip", "application-gzip",
    "application-x-tar", "application-x-7z-compressed", "application-x-deb",
    "application-x-rpm", "x-office-document", "x-office-spreadsheet",
    "x-office-presentation", "text-html", "text-plain", "text-markdown",
    "text-x-python", "text-x-csrc", "application-json", "application-xml",
    "image-png", "image-jpeg", "audio-mpeg", "video-mp4",
}

HICOLOR_APP_ICONS = [
    "unity-archiver",
    "unity-clock",
    "unity-media-player",
    "unity-notes",
    "unity-software",
    "unity-tweak-animations",
    "unity-tweak-cursors",
    "unity-tweak-desktop",
    "unity-tweak-fonts",
    "unity-tweak-gestures",
    "unity-tweak-icons",
    "unity-tweak-launcher",
    "unity-tweak-panel",
    "unity-tweak-scrolling",
    "unity-tweak-theme",
    "unity-tweak-workspaces",
]


# =============================================================================
# 4. GTK3-SAFE SYMBOLIC STROKE-TO-FILL CONVERTER
#    GTK3's gtkicontheme.c forces `fill: <fg> !important; stroke: none !important;`
#    on every *-symbolic.svg shape. Converting all stroked primitives into pure
#    filled geometry guarantees zero blob artifacts and crisp light/dark recoloring.
# =============================================================================

_PATH_TOKEN_RE = re.compile(r"[MmLlHhVvCcQqAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def _arc_to_points(x1, y1, rx, ry, phi_deg, large_arc, sweep, x2, y2):
    """Flatten an SVG elliptical arc (endpoint parameterization) into polyline points."""
    rx, ry = abs(rx), abs(ry)
    if rx < 1e-6 or ry < 1e-6 or (abs(x1 - x2) < 1e-6 and abs(y1 - y2) < 1e-6):
        return [(x2, y2)]
    phi = math.radians(phi_deg % 360.0)
    cos_p, sin_p = math.cos(phi), math.sin(phi)
    dx2, dy2 = (x1 - x2) / 2.0, (y1 - y2) / 2.0
    x1p = cos_p * dx2 + sin_p * dy2
    y1p = -sin_p * dx2 + cos_p * dy2
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx *= s
        ry *= s
    num = max(0.0, rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p)
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(num / den) if den > 1e-12 else 0.0
    if large_arc == sweep:
        coef = -coef
    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cos_p * cxp - sin_p * cyp + (x1 + x2) / 2.0
    cy = sin_p * cxp + cos_p * cyp + (y1 + y2) / 2.0

    def _ang(ux, uy, vx, vy):
        dot = ux * vx + uy * vy
        mag = math.hypot(ux, uy) * math.hypot(vx, vy)
        c = max(-1.0, min(1.0, dot / mag)) if mag > 1e-12 else 1.0
        a = math.acos(c)
        return -a if (ux * vy - uy * vx) < 0 else a

    ux, uy = (x1p - cxp) / rx, (y1p - cyp) / ry
    vx, vy = (-x1p - cxp) / rx, (-y1p - cyp) / ry
    t1 = _ang(1.0, 0.0, ux, uy)
    dt = _ang(ux, uy, vx, vy)
    if not sweep and dt > 0:
        dt -= 2.0 * math.pi
    elif sweep and dt < 0:
        dt += 2.0 * math.pi

    steps = max(8, int(math.ceil(abs(dt) * max(rx, ry) / 0.75)))
    pts = []
    for i in range(1, steps + 1):
        t = t1 + dt * (i / steps)
        px = rx * math.cos(t)
        py = ry * math.sin(t)
        pts.append((cos_p * px - sin_p * py + cx, sin_p * px + cos_p * py + cy))
    return pts


def _parse_svg_path(d: str):
    """Parse an SVG path d-string into a list of flattened subpaths: [(pts, closed), ...]."""
    toks = _PATH_TOKEN_RE.findall(d or "")
    idx = 0
    n = len(toks)
    subpaths = []
    cur = []
    cx = cy = sx = sy = 0.0
    cmd = ""

    def _next_f():
        nonlocal idx
        v = float(toks[idx])
        idx += 1
        return v

    while idx < n:
        if toks[idx].isalpha():
            cmd = toks[idx]
            idx += 1
        if cmd in ("M", "m"):
            if cur:
                subpaths.append((cur, False))
                cur = []
            x, y = _next_f(), _next_f()
            if cmd == "m":
                x, y = cx + x, cy + y
            cx, cy = sx, sy = x, y
            cur = [(cx, cy)]
            cmd = "L" if cmd == "M" else "l"
        elif cmd in ("L", "l"):
            x, y = _next_f(), _next_f()
            if cmd == "l":
                x, y = cx + x, cy + y
            cx, cy = x, y
            cur.append((cx, cy))
        elif cmd in ("H", "h"):
            x = _next_f()
            cx = (cx + x) if cmd == "h" else x
            cur.append((cx, cy))
        elif cmd in ("V", "v"):
            y = _next_f()
            cy = (cy + y) if cmd == "v" else y
            cur.append((cx, cy))
        elif cmd in ("C", "c"):
            x1, y1, x2, y2, x3, y3 = (_next_f() for _ in range(6))
            if cmd == "c":
                x1, y1, x2, y2, x3, y3 = cx + x1, cy + y1, cx + x2, cy + y2, cx + x3, cy + y3
            x0, y0 = cx, cy
            for i in range(1, 13):
                t = i / 12.0
                mt = 1.0 - t
                px = mt**3 * x0 + 3 * mt**2 * t * x1 + 3 * mt * t**2 * x2 + t**3 * x3
                py = mt**3 * y0 + 3 * mt**2 * t * y1 + 3 * mt * t**2 * y2 + t**3 * y3
                cur.append((px, py))
            cx, cy = x3, y3
        elif cmd in ("Q", "q"):
            x1, y1, x2, y2 = (_next_f() for _ in range(4))
            if cmd == "q":
                x1, y1, x2, y2 = cx + x1, cy + y1, cx + x2, cy + y2
            x0, y0 = cx, cy
            for i in range(1, 11):
                t = i / 10.0
                mt = 1.0 - t
                px = mt * mt * x0 + 2 * mt * t * x1 + t * t * x2
                py = mt * mt * y0 + 2 * mt * t * y1 + t * t * y2
                cur.append((px, py))
            cx, cy = x2, y2
        elif cmd in ("A", "a"):
            rx, ry, rot = _next_f(), _next_f(), _next_f()
            la, sw = int(_next_f()), int(_next_f())
            x2, y2 = _next_f(), _next_f()
            if cmd == "a":
                x2, y2 = cx + x2, cy + y2
            cur.extend(_arc_to_points(cx, cy, rx, ry, rot, la, sw, x2, y2))
            cx, cy = x2, y2
        elif cmd in ("Z", "z"):
            if cur:
                if math.hypot(cur[-1][0] - sx, cur[-1][1] - sy) > 1e-4:
                    cur.append((sx, sy))
                subpaths.append((cur, True))
                cur = []
            cx, cy = sx, sy
            cmd = ""
        else:
            idx += 1

    if cur:
        subpaths.append((cur, False))
    return subpaths


def _capsule_subpath(x1, y1, x2, y2, r):
    """Return a single closed SVG subpath for a rounded-cap stadium capsule of radius r."""
    dx, dy = x2 - x1, y2 - y1
    dist = math.hypot(dx, dy)
    if dist < 1e-4:
        return f"M{x1 - r:.2f} {y1:.2f}A{r:.2f} {r:.2f} 0 1 0 {x1 + r:.2f} {y1:.2f}A{r:.2f} {r:.2f} 0 1 0 {x1 - r:.2f} {y1:.2f}Z"
    nx, ny = -dy / dist * r, dx / dist * r
    ax, ay = x1 + nx, y1 + ny
    bx, by = x2 + nx, y2 + ny
    cx, cy = x2 - nx, y2 - ny
    ex, ey = x1 - nx, y1 - ny
    return (
        f"M{ax:.2f} {ay:.2f}L{bx:.2f} {by:.2f}"
        f"A{r:.2f} {r:.2f} 0 1 0 {cx:.2f} {cy:.2f}"
        f"L{ex:.2f} {ey:.2f}"
        f"A{r:.2f} {r:.2f} 0 1 0 {ax:.2f} {ay:.2f}Z"
    )


def _dash_polyline(pts, dash_vals):
    """Split a polyline into dashed sub-polylines according to dash_vals."""
    if not dash_vals or len(pts) < 2:
        return [pts]
    pat = [float(v) for v in dash_vals if float(v) > 0]
    if not pat:
        return [pts]
    if len(pat) % 2 == 1:
        pat = pat * 2
    out = []
    drawing = True
    pi = 0
    rem = pat[0]
    cur = [pts[0]]
    for i in range(len(pts) - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        seg_len = math.hypot(x1 - x0, y1 - y0)
        if seg_len < 1e-5:
            continue
        pos = 0.0
        while pos < seg_len - 1e-5:
            step = min(rem, seg_len - pos)
            pos += step
            t = pos / seg_len
            nx, ny = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
            if drawing:
                cur.append((nx, ny))
            rem -= step
            if rem <= 1e-5:
                if drawing and len(cur) >= 2:
                    out.append(cur)
                drawing = not drawing
                pi = (pi + 1) % len(pat)
                rem = pat[pi]
                cur = [(nx, ny)] if drawing else []
    if drawing and len(cur) >= 2:
        out.append(cur)
    return out


def _rounded_rect_subpath(x, y, w, h, rx, cw=True):
    rx = max(0.0, min(rx, w / 2.0, h / 2.0))
    if cw:
        return (
            f"M{x + rx:.2f} {y:.2f}H{x + w - rx:.2f}"
            f"A{rx:.2f} {rx:.2f} 0 0 1 {x + w:.2f} {y + rx:.2f}V{y + h - rx:.2f}"
            f"A{rx:.2f} {rx:.2f} 0 0 1 {x + w - rx:.2f} {y + h:.2f}H{x + rx:.2f}"
            f"A{rx:.2f} {rx:.2f} 0 0 1 {x:.2f} {y + h - rx:.2f}V{y + rx:.2f}"
            f"A{rx:.2f} {rx:.2f} 0 0 1 {x + rx:.2f} {y:.2f}Z"
        )
    return (
        f"M{x + rx:.2f} {y:.2f}A{rx:.2f} {rx:.2f} 0 0 0 {x:.2f} {y + rx:.2f}"
        f"V{y + h - rx:.2f}A{rx:.2f} {rx:.2f} 0 0 0 {x + rx:.2f} {y + h:.2f}"
        f"H{x + w - rx:.2f}A{rx:.2f} {rx:.2f} 0 0 0 {x + w:.2f} {y + h - rx:.2f}"
        f"V{y + rx:.2f}A{rx:.2f} {rx:.2f} 0 0 0 {x + w - rx:.2f} {y:.2f}Z"
    )


def symbolic_stroke_to_fill(inner_svg: str) -> str:
    """Convert all stroked SVG elements into pure filled geometry safe for GTK3 load_symbolic()."""
    root = ET.fromstring(f"<g>{inner_svg}</g>")
    out = []

    for el in root:
        tag = el.tag.split("}")[-1]
        fill = el.attrib.get("fill", "#ffffff")
        stroke = el.attrib.get("stroke", "none")
        sw = float(el.attrib.get("stroke-width", "1.9"))
        r = sw / 2.0
        fill_op = el.attrib.get("fill-opacity")
        stroke_op = el.attrib.get("stroke-opacity")
        dash = el.attrib.get("stroke-dasharray", "").replace(",", " ").split()

        # Skip black negative cutouts on symbolic icons (GTK3 would force-fill them white!)
        if fill.lower() in ("#000", "#000000") and stroke == "none":
            continue

        # 1. Preserve genuinely filled shapes (strip stroke so GTK3 doesn't misrender)
        if fill != "none" and fill.lower() not in ("#000", "#000000"):
            attrs = {k: v for k, v in el.attrib.items() if not k.startswith("stroke")}
            attrs["fill"] = "#bebebe"
            attr_s = " ".join(f'{k}="{v}"' for k, v in attrs.items())
            out.append(f"<{tag} {attr_s}/>")

        # 2. Convert stroked shapes into pure filled geometry
        if stroke == "none":
            continue
        op_attr = f' fill-opacity="{stroke_op}"' if stroke_op else ""

        if tag == "line":
            x1, y1 = float(el.attrib["x1"]), float(el.attrib["y1"])
            x2, y2 = float(el.attrib["x2"]), float(el.attrib["y2"])
            out.append(f'<path d="{_capsule_subpath(x1, y1, x2, y2, r)}" fill="#bebebe"{op_attr}/>')
        elif tag == "circle":
            cx, cy, cr = float(el.attrib["cx"]), float(el.attrib["cy"]), float(el.attrib["r"])
            ro, ri = cr + r, max(0.2, cr - r)
            d = (
                f"M{cx - ro:.2f} {cy:.2f}A{ro:.2f} {ro:.2f} 0 1 0 {cx + ro:.2f} {cy:.2f}A{ro:.2f} {ro:.2f} 0 1 0 {cx - ro:.2f} {cy:.2f}Z"
                f"M{cx - ri:.2f} {cy:.2f}A{ri:.2f} {ri:.2f} 0 1 1 {cx + ri:.2f} {cy:.2f}A{ri:.2f} {ri:.2f} 0 1 1 {cx - ri:.2f} {cy:.2f}Z"
            )
            out.append(f'<path d="{d}" fill="#bebebe" fill-rule="evenodd"{op_attr}/>')
        elif tag == "ellipse":
            cx, cy = float(el.attrib["cx"]), float(el.attrib["cy"])
            rx, ry = float(el.attrib["rx"]), float(el.attrib["ry"])
            rxo, ryo = rx + r, ry + r
            rxi, ryi = max(0.2, rx - r), max(0.2, ry - r)
            d = (
                f"M{cx - rxo:.2f} {cy:.2f}A{rxo:.2f} {ryo:.2f} 0 1 0 {cx + rxo:.2f} {cy:.2f}A{rxo:.2f} {ryo:.2f} 0 1 0 {cx - rxo:.2f} {cy:.2f}Z"
                f"M{cx - rxi:.2f} {cy:.2f}A{rxi:.2f} {ryi:.2f} 0 1 1 {cx + rxi:.2f} {cy:.2f}A{rxi:.2f} {ryi:.2f} 0 1 1 {cx - rxi:.2f} {cy:.2f}Z"
            )
            out.append(f'<path d="{d}" fill="#bebebe" fill-rule="evenodd"{op_attr}/>')
        elif tag == "rect":
            x, y = float(el.attrib["x"]), float(el.attrib["y"])
            w, h = float(el.attrib["width"]), float(el.attrib["height"])
            rx = float(el.attrib.get("rx", "0"))
            if dash:
                # Flatten rounded rect perimeter & dash it
                rr = _parse_svg_path(_rounded_rect_subpath(x, y, w, h, rx, cw=True))
                caps = []
                for pts, _cl in rr:
                    for seg in _dash_polyline(pts, dash):
                        for i in range(len(seg) - 1):
                            caps.append(_capsule_subpath(seg[i][0], seg[i][1], seg[i + 1][0], seg[i + 1][1], r))
                if caps:
                    out.append(f'<path d="{"".join(caps)}" fill="#bebebe"{op_attr}/>')
            else:
                d = (
                    _rounded_rect_subpath(x - r, y - r, w + 2 * r, h + 2 * r, rx + r, cw=True)
                    + _rounded_rect_subpath(x + r, y + r, max(0.4, w - 2 * r), max(0.4, h - 2 * r), max(0.0, rx - r), cw=False)
                )
                out.append(f'<path d="{d}" fill="#bebebe" fill-rule="evenodd"{op_attr}/>')
        elif tag == "polygon":
            raw = [float(v) for v in re.findall(r"[-+]?(?:\d+\.?\d*|\.\d+)", el.attrib.get("points", ""))]
            pts = [(raw[i], raw[i + 1]) for i in range(0, len(raw) - 1, 2)]
            if len(pts) >= 2:
                pts.append(pts[0])
                caps = [_capsule_subpath(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1], r) for i in range(len(pts) - 1)]
                out.append(f'<path d="{"".join(caps)}" fill="#bebebe"{op_attr}/>')
        elif tag == "path":
            subpaths = _parse_svg_path(el.attrib.get("d", ""))
            caps = []
            for pts, _closed in subpaths:
                for seg in (_dash_polyline(pts, dash) if dash else [pts]):
                    for i in range(len(seg) - 1):
                        caps.append(_capsule_subpath(seg[i][0], seg[i][1], seg[i + 1][0], seg[i + 1][1], r))
            if caps:
                out.append(f'<path d="{"".join(caps)}" fill="#bebebe"{op_attr}/>')

    return "".join(out)


TONE_LIGHT = "#F8FAFC"
TONE_DARK = "#14171C"


def resolve_tone(tone: str | None) -> str:
    """Resolve 'white'/'light', 'black'/'dark' or 'auto' into a flat monochrome hex.

    auto: honour ~/.config/unity-7.8/tweak.json `icon_tone`, else go dark-on-light only when a
    light GTK theme is active (Chameleon glass is dark by default -> white logos).
    """
    t = (tone or "auto").strip().lower()
    if t in ("white", "light"):
        return TONE_LIGHT
    if t in ("black", "dark"):
        return TONE_DARK
    try:
        import json
        p = os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "unity-7.8", "tweak.json")
        with open(p, encoding="utf-8") as f:
            pref = str(json.load(f).get("icon_tone", "auto")).strip().lower()
        if pref in ("white", "light"):
            return TONE_LIGHT
        if pref in ("black", "dark"):
            return TONE_DARK
    except Exception:
        pass
    try:
        import subprocess
        out = subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "gtk-theme"],
                             capture_output=True, text=True, timeout=2).stdout.lower()
        if "light" in out and "dark" not in out:
            return TONE_DARK
    except Exception:
        pass
    return TONE_LIGHT


def flat_glyph_for_tile(inner_svg: str) -> str:
    """Bolden outline glyphs and give closed outlines a soft tonal body so logos read as flat solids."""
    def _bold(m):
        return f'stroke-width="{float(m.group(1)) * 1.28:.2f}"'
    s = re.sub(r'stroke-width="([0-9.]+)"', _bold, inner_svg)

    def _body(m):
        el = m.group(0)
        if 'fill="none"' not in el or 'stroke=' not in el:
            return el
        tag = m.group(1)
        if tag == "path" and not re.search(r'd="[^"]*[Zz]\s*"', el):
            return el
        if tag in ("line",):
            return el
        return el.replace('fill="none"', 'fill="#ffffff" fill-opacity="0.34"', 1)
    s = re.sub(r'<(circle|rect|ellipse|polygon|path)\b[^>]*/>', _body, s)
    return s


def flat_tile_icon(name: str, filled_glyph: str, tone: str) -> str:
    """Modern flat monochrome app logo: a solid rounded tile in `tone` with the glyph knocked out."""
    mid = "m_" + re.sub(r"\W", "_", name)
    cut = filled_glyph.replace("#bebebe", "#000000")
    return (
        f'<defs><mask id="{mid}" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">'
        f'<rect width="24" height="24" fill="#ffffff"/>'
        f'<g transform="translate(3.36,3.36) scale(0.72)">{cut}</g></mask></defs>'
        f'<rect x="1.2" y="1.2" width="21.6" height="21.6" rx="5.6" fill="{tone}" mask="url(#{mid})"/>'
    )


def generate(out_root: str, hicolor_apps_dir: str | None = None, accent: str = DEFAULT_ACCENT, tone: str = "auto") -> int:
    tone_hex = resolve_tone(tone)
    for sub in ("scalable/apps", "scalable/actions", "scalable/status", "scalable/places", "scalable/mimetypes", "scalable/categories"):
        os.makedirs(os.path.join(out_root, sub), exist_ok=True)
    with open(os.path.join(out_root, "index.theme"), "w", encoding="utf-8") as f:
        f.write(INDEX_THEME)

    color_map = {name: build_color_icon(name, accent=accent) for name in SYMBOLIC_ICONS}
    sym_map = {name: symbolic_stroke_to_fill(glyph) for name, glyph in SYMBOLIC_ICONS.items()}
    for alias, target in ALIASES.items():
        color_map[alias] = color_map[target]
        sym_map[alias] = sym_map[target]

    for name in color_map:
        if name in PLACES_KEYS:
            sub = "scalable/places"
        elif name in MIME_KEYS:
            sub = "scalable/mimetypes"
        elif name in ACTION_KEYS:
            sub = "scalable/actions"
        elif name in STATUS_KEYS:
            sub = "scalable/status"
        else:
            sub = "scalable/apps"
        if sub == "scalable/apps":
            body = flat_tile_icon(name, symbolic_stroke_to_fill(flat_glyph_for_tile(SYMBOLIC_ICONS[ALIASES.get(name, name)])), tone_hex)
        else:
            body = sym_map[name].replace("#bebebe", tone_hex)
        color_map[name] = body
        color_svg = SVG_HEADER + body + SVG_FOOTER
        sym_svg = SYM_SVG_HEADER + sym_map[name] + SVG_FOOTER
        # Flat monochrome logo (white or black tone)
        with open(os.path.join(out_root, sub, f"{name}.svg"), "w", encoding="utf-8") as f:
            f.write(color_svg)
        # Pure-filled GTK3-safe monochrome symbolic icon (zero stroke attributes!)
        with open(os.path.join(out_root, sub, f"{name}-symbolic.svg"), "w", encoding="utf-8") as f:
            f.write(sym_svg)

    if hicolor_apps_dir:
        os.makedirs(hicolor_apps_dir, exist_ok=True)
        for name in HICOLOR_APP_ICONS:
            if name in color_map:
                with open(os.path.join(hicolor_apps_dir, f"{name}.svg"), "w", encoding="utf-8") as f:
                    f.write(SVG_HEADER + color_map[name] + SVG_FOOTER)

    return len(color_map)


if __name__ == "__main__":
    args = sys.argv[1:]
    accent_hex = DEFAULT_ACCENT
    tone_arg = "auto"
    pos = []
    i = 0
    while i < len(args):
        if args[i] == "--tone" and i + 1 < len(args):
            tone_arg = args[i + 1].strip()
            i += 2
        elif args[i].startswith("--tone="):
            tone_arg = args[i].split("=", 1)[1].strip()
            i += 1
        elif args[i] == "--accent" and i + 1 < len(args):
            accent_hex = args[i + 1].strip()
            i += 2
        elif args[i].startswith("--accent="):
            accent_hex = args[i].split("=", 1)[1].strip()
            i += 1
        else:
            pos.append(args[i])
            i += 1
    dest = pos[0] if len(pos) > 0 else os.path.join(os.path.dirname(__file__), "..", "themes", "icons", "Unity-Mono-Flat")
    hicolor_dir = pos[1] if len(pos) > 1 else None
    n = generate(dest, hicolor_dir, accent=accent_hex, tone=tone_arg)
    print(f"Generated Unity-Mono-Flat freestanding MUA icon theme (accent={accent_hex}, {n} freestanding icons + {n} symbolic variants) in {dest}")
