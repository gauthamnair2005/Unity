#!/usr/bin/env python3
"""
Unity-Mono-Flat Icon Theme Generator
Generates clean, flat, pure-white (#FFFFFF) monochrome SVG silhouettes modeled
directly after Unity 7's Dash scope/lens navigation icons — zero gradients,
zero multi-color skeuomorphism, crisp geometric legibility on Chameleon glass.
"""

import os
import sys

SVG_HEADER = '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24">'
SVG_FOOTER = '</svg>\n'

# Pure flat monochrome Dash-lens-style SVG shapes (viewBox 0 0 24 24, #ffffff)
ICONS = {
    # Core Apps
    "system-file-manager": '<path d="M3 5.5C3 4.4 3.9 3.5 5 3.5H9.6L11.4 5.5H19C20.1 5.5 21 6.4 21 7.5V18.5C21 19.6 20.1 20.5 19 20.5H5C3.9 20.5 3 19.6 3 18.5V5.5Z" fill="#ffffff"/><rect x="6.5" y="10" width="11" height="1.8" rx="0.9" fill="#000000" fill-opacity="0.32"/><rect x="6.5" y="14" width="7.5" height="1.8" rx="0.9" fill="#000000" fill-opacity="0.32"/>',
    "utilities-terminal": '<rect x="2.5" y="4" width="19" height="16" rx="2.5" fill="none" stroke="#ffffff" stroke-width="2"/><path d="M6.8 9.2L10.5 12L6.8 14.8" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><line x1="12.2" y1="14.8" x2="17" y2="14.8" stroke="#ffffff" stroke-width="2" stroke-linecap="round"/>',
    "accessories-text-editor": '<path d="M5 3.5H15L19 7.5V20.5H5V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><line x1="8" y1="10" x2="16" y2="10" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><line x1="8" y1="13.5" x2="16" y2="13.5" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><line x1="8" y1="17" x2="13" y2="17" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/>',
    "unity-archiver": '<rect x="3.5" y="4" width="17" height="16" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><line x1="3.5" y1="9" x2="20.5" y2="9" stroke="#ffffff" stroke-width="1.7"/><rect x="10.6" y="9" width="2.8" height="2" fill="#ffffff"/><rect x="10.6" y="12.4" width="2.8" height="2" fill="#ffffff"/><rect x="10.6" y="15.8" width="2.8" height="2.4" rx="0.6" fill="#ffffff"/>',
    "unity-media-player": '<circle cx="12" cy="12" r="9.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><polygon points="10,8.2 16.8,12 10,15.8" fill="#ffffff"/>',
    "unity-clock": '<circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.9"/><path d="M12 7V12.2L15.8 14.4" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "accessories-calculator": '<rect x="4.5" y="3" width="15" height="18" rx="2.2" fill="none" stroke="#ffffff" stroke-width="1.9"/><rect x="7.5" y="6" width="9" height="3.2" rx="0.8" fill="#ffffff"/><circle cx="8.5" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="12" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="15.5" cy="12.8" r="1.1" fill="#ffffff"/><circle cx="8.5" cy="16.6" r="1.1" fill="#ffffff"/><circle cx="12" cy="16.6" r="1.1" fill="#ffffff"/><circle cx="15.5" cy="16.6" r="1.1" fill="#ffffff"/>',
    "preferences-system": '<circle cx="12" cy="12" r="3.4" fill="none" stroke="#ffffff" stroke-width="2"/><path d="M12 3V5.4M12 18.6V21M3 12H5.4M18.6 12H21M5.6 5.6L7.3 7.3M16.7 16.7L18.4 18.4M18.4 5.6L16.7 7.3M7.3 16.7L5.6 18.4" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round"/>',
    "preferences-desktop": '<line x1="4" y1="7" x2="20" y2="7" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="9" cy="7" r="2.2" fill="#ffffff"/><line x1="4" y1="12" x2="20" y2="12" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="15.5" cy="12" r="2.2" fill="#ffffff"/><line x1="4" y1="17" x2="20" y2="17" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/><circle cx="10.5" cy="17" r="2.2" fill="#ffffff"/>',
    "unity-online-accounts": '<path d="M6.8 18H17.5C19.7 18 21.5 16.3 21.5 14.2C21.5 12.2 20 10.6 18 10.4C17.4 7.4 14.8 5.2 11.7 5.2C8.3 5.2 5.6 7.8 5.4 11.1C3.7 11.5 2.5 13 2.5 14.8C2.5 16.6 4 18 6.8 18Z" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/>',
    # Places & Folders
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
    # Mimetypes
    "text-x-generic": '<path d="M6 3.5H14.5L18.5 7.5V20.5H6V3.5Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><line x1="8.8" y1="11" x2="15.2" y2="11" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"/><line x1="8.8" y1="14.5" x2="15.2" y2="14.5" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"/>',
    "audio-x-generic": '<path d="M9.5 17V6.8L18.5 5V15.2" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linejoin="round"/><circle cx="7.4" cy="17" r="2" fill="#ffffff"/><circle cx="16.4" cy="15.2" r="2" fill="#ffffff"/>',
    "video-x-generic": '<rect x="3.5" y="5" width="17" height="14" rx="2" fill="none" stroke="#ffffff" stroke-width="1.8"/><polygon points="10.2,9 15.6,12 10.2,15" fill="#ffffff"/>',
    "image-x-generic": '<rect x="3.5" y="4.5" width="17" height="15" rx="2" fill="none" stroke="#ffffff" stroke-width="1.8"/><circle cx="8.5" cy="9" r="1.4" fill="#ffffff"/><path d="M5 17.5L9.8 12.6L13.2 15.8L16.2 13L19.2 17.5" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    "package-x-generic": '<path d="M12 3.2L20 7.4V16.6L12 20.8L4 16.6V7.4L12 3.2Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M4 7.4L12 11.6L20 7.4M12 11.6V20.8" fill="none" stroke="#ffffff" stroke-width="1.7"/>',
    # Tweak & Settings Categories (pure flat white silhouettes)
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

ALIASES = {
    "folder-home": "user-home",
    "unity-files": "system-file-manager",
    "unity-notes": "accessories-text-editor",
    "unity-terminal": "utilities-terminal",
    "gnome-terminal": "utilities-terminal",
    "unity-tweak-tool": "preferences-desktop",
    "unity-control-center": "preferences-system",
    "unity-calculator": "accessories-calculator",
}

INDEX_THEME = """[Icon Theme]
Name=Unity-Mono-Flat
Comment=Flat monochrome Dash-lens-inspired icon theme for Unity 7.8.1 (MUA)
Inherits=Adwaita,hicolor
Directories=scalable/apps,scalable/places,scalable/mimetypes,scalable/categories

[scalable/apps]
Size=48
MinSize=16
MaxSize=256
Type=Scalable
Context=Applications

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

PLACES_KEYS = {
    "folder", "folder-home", "user-home", "user-desktop", "folder-documents",
    "folder-download", "folder-music", "folder-pictures", "folder-videos",
    "folder-remote", "user-trash", "user-trash-full", "drive-harddisk",
}
MIME_KEYS = {"text-x-generic", "audio-x-generic", "video-x-generic", "image-x-generic", "package-x-generic"}


def generate(out_root):
    for sub in ("scalable/apps", "scalable/places", "scalable/mimetypes", "scalable/categories"):
        os.makedirs(os.path.join(out_root, sub), exist_ok=True)
    with open(os.path.join(out_root, "index.theme"), "w", encoding="utf-8") as f:
        f.write(INDEX_THEME)

    all_icons = dict(ICONS)
    for alias, target in ALIASES.items():
        all_icons[alias] = ICONS[target]

    for name, body in all_icons.items():
        if name in PLACES_KEYS:
            sub = "scalable/places"
        elif name in MIME_KEYS:
            sub = "scalable/mimetypes"
        else:
            sub = "scalable/apps"
        svg = SVG_HEADER + body + SVG_FOOTER
        with open(os.path.join(out_root, sub, f"{name}.svg"), "w", encoding="utf-8") as f:
            f.write(svg)
        # Also provide -symbolic variant so GTK symbolic lookups match seamlessly
        with open(os.path.join(out_root, sub, f"{name}-symbolic.svg"), "w", encoding="utf-8") as f:
            f.write(svg)


if __name__ == "__main__":
    dest = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "themes", "icons", "Unity-Mono-Flat")
    generate(dest)
    print(f"Generated Unity-Mono-Flat icon theme in {dest}")
