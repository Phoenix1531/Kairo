#!/usr/bin/env python3
# Regenerates the stroke icon set (Iris + muted variants) used by kairo-ui.
# Usage: tools/gen_icons.py crates/kairo-ui/resources/icons/scalable/actions
import math, sys, pathlib
out = pathlib.Path(sys.argv[1])
IRIS, MUTED = "#A78BFA", "#A3ACBB"

def gear():
    # 8-tooth gear outline around (12,12)
    pts = []
    teeth, ro, ri = 8, 9.2, 7.0
    for i in range(teeth * 4):
        a = (i / (teeth * 4)) * 2 * math.pi - math.pi / 2
        r = ro if i % 4 in (1, 2) else ri
        pts.append(f"{12 + r*math.cos(a):.2f} {12 + r*math.sin(a):.2f}")
    return f'<path d="M{" L".join(pts)} Z"/><circle cx="12" cy="12" r="3"/>'

SHAPES = {
  "text-extractor": '<path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8M16 4h2.5A1.5 1.5 0 0 1 20 5.5V8M20 16v2.5a1.5 1.5 0 0 1-1.5 1.5H16M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16"/><path d="M8.5 9h7M12 9v7"/>',
  "color-picker": '<path d="M14.6 4.4a2.1 2.1 0 0 1 3 0l2 2a2.1 2.1 0 0 1 0 3L17 12l-5-5z"/><path d="M11 6l7 7"/><path d="M12.5 7.5l-7.8 7.8a1 1 0 0 0-.3.7V19.6h3.6a1 1 0 0 0 .7-.3l7.8-7.8"/>',
  "clipboard": '<rect x="5" y="5" width="14" height="16" rx="2"/><rect x="9" y="3" width="6" height="4" rx="1"/><path d="M9 12h6M9 16h4"/>',
  "emoji": '<circle cx="12" cy="12" r="9"/><path d="M8.5 14.5a4.5 4.5 0 0 0 7 0"/><path d="M9 9.8v.4M15 9.8v.4" stroke-width="2.4"/>',
  "launcher": '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>',
  "power-rename": '<path d="M4 7h10M4 12h7M4 17h4"/><path d="M14 20v-2.5l5.5-5.5 2.5 2.5-5.5 5.5z"/>',
  "screen-ruler": '<rect x="3" y="8" width="18" height="8" rx="1.5"/><path d="M7 8v3M11 8v4M15 8v3"/>',
  "app-manager": '<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/>',
  "paste-feedback": '<rect x="4" y="5" width="12" height="16" rx="2"/><rect x="7" y="3" width="6" height="4" rx="1"/><path d="M19.5 9v4M17.5 11h4M7.5 12h5M7.5 16h3"/>',
  "voice-typing": '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M8.5 21h7"/>',
  "draw": '<path d="M3 19c2.5-3 4.5-3 6 0s3.5 3 6 0"/><path d="M15 4l3 3-7.5 7.5H7.5v-3z"/>',
  "cat": '<path d="M5 20v-8.5L4 5l4.5 3h7L20 5l-1 6.5V20z"/><path d="M9.5 13v.4M14.5 13v.4" stroke-width="2.4"/><path d="M11 16.2l1 .8 1-.8"/>',
  "idle-screen": '<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M9 21h6M12 17v4"/><path d="M13.8 7.6a3.2 3.2 0 1 0 2.6 4.6 2.6 2.6 0 0 1-2.6-4.6z"/>',
  "closing-effect": '<path d="M14 20H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v8"/><path d="M3 9h18"/><path d="M17.5 17.3v.2M20.8 16.8v.2M19.3 20.5v.2" stroke-width="2.4"/>',
  "always-on-top": '<path d="M8.5 3.5h7M9.5 3.5v5.5L6 13.5h12L14.5 9V3.5M12 13.5v7"/>',
  "window-zones": '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9.5 4v16M15 4v16M15 12h6"/>',
  "magic-lamp": '<path d="M4 3.5h16v5c0 6-10.5 4-10.5 12h-3C6.5 14 4 13 4 8.5z"/><path d="M4 7h16"/>',
  "desktop-cube": '<path d="M4 7.5l8 3v10.5l-8-3zM20 7.5l-8 3v10.5l8-3z"/><path d="M4 7.5L12 4.5l8 3"/>',
  "pen":'<path d="M16.5 3.5l4 4L8 20H4v-4z"/><path d="M14 6l4 4"/>',
  "highlighter": '<path d="M9 14l-4 4v2h5l3-3"/><path d="M9 14l7.5-7.5a2.1 2.1 0 0 1 3 3L12 17z"/><path d="M15 21h5"/>',
  "eraser": '<path d="M8.5 20H20"/><path d="M5.6 15.6l8.5-8.5a2 2 0 0 1 2.8 0l2 2a2 2 0 0 1 0 2.8L12.4 18.4a2 2 0 0 1-2.8 0l-4-4a2 2 0 0 1 0-2.8z" transform="translate(0 0)"/><path d="M9.5 11.5l5 5"/>',
  "screen-time": '<path d="M7 3h10M7 21h10M8 3v2.5a4 4 0 0 0 1.6 3.2L12 10.5l2.4-1.8A4 4 0 0 0 16 5.5V3M8 21v-2.5a4 4 0 0 1 1.6-3.2L12 13.5l2.4 1.8a4 4 0 0 1 1.6 3.2V21"/>',
  "home": '<path d="M4 10.5L12 4l8 6.5V18.5a1.5 1.5 0 0 1-1.5 1.5H15v-6H9v6H5.5A1.5 1.5 0 0 1 4 18.5z"/>',
  "utilities": '<rect x="3.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.8"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.8"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.8"/>',
  "settings": gear(),
  "about": '<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><path d="M12 7.6v.2" stroke-width="2.4"/>',
  "productivity": '<rect x="3" y="7" width="18" height="13" rx="2"/><path d="M9 7V5.5A1.5 1.5 0 0 1 10.5 4h3A1.5 1.5 0 0 1 15 5.5V7M3 12.5h18"/>',
  "design": '<path d="M12 3a9 9 0 1 0 0 18c1 0 1.6-.8 1.6-1.6 0-.9-.8-1.4-.8-2.3 0-1 .8-1.7 1.8-1.7H17a4 4 0 0 0 4-4C21 6.9 17 3 12 3z"/><path d="M7.5 11.5v.2M10 7.5v.2M14.5 7.5v.2" stroke-width="2.4"/>',
  "system": '<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9.5 3v3M14.5 3v3M9.5 18v3M14.5 18v3M3 9.5h3M3 14.5h3M18 9.5h3M18 14.5h3"/>',
  "windows": '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M10 9v11"/>',
  "files": '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  "keyboard": '<rect x="2.5" y="6" width="19" height="12" rx="2"/><path d="M6.5 10h.01M10 10h.01M13.5 10h.01M17 10h.01M8 14.5h8" stroke-width="2"/>',
  "general": '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  "copy": '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  "eye": '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="3"/>',
  "sound": '<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  "service": '<path d="M12 3v8"/><path d="M6.3 6.8a8 8 0 1 0 11.4 0"/>',
  "timer": '<circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 2.5M9.5 2.5h5"/>',
  "folder-open": '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v1H7.5a2 2 0 0 0-1.9 1.4L3 19z"/><path d="M3 19l2.6-7.6A2 2 0 0 1 7.5 10H21l-2.4 7.6A2 2 0 0 1 16.7 19z"/>',
  "terminal": '<rect x="3" y="4.5" width="18" height="15" rx="2"/><path d="M7 9.5l3 2.5-3 2.5M12.5 15H17"/>',
}
for name, body in SHAPES.items():
    for suffix, color in (("", IRIS), ("-muted", MUTED)):
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" '
               f'fill="none" stroke="{color}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{body}</svg>\n')
        (out / f"kairo-{name}{suffix}.svg").write_text(svg)
print(len(SHAPES) * 2, "icons")
