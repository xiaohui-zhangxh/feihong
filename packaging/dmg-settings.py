# dmgbuild settings for 飞鸿 Feihong.
# Invoked by scripts/build-app.sh with -Dapp=..., -Dcommand=..., -Dreadme=...
#
# The Finder window is 680×460 with a cover image (assets/dmg-background.png + @2x):
#   飞鸿.app          left   (170, 192)
#   Applications      right  (510, 192)  ← created as a symlink to /Applications
#   安装飞鸿.command   bottom (270, 338)
#   安装说明.txt       bottom (460, 338)
# Coordinates are Finder icon-view points measured from the window's top-left.
import os

# dmgbuild execs this file without __file__, so the build script passes -Droot=<repo root>.
ROOT = os.path.abspath(defines.get("root", os.getcwd()))
app = defines.get("app", os.path.join(ROOT, "dist", "飞鸿.app"))
command = defines.get("command", os.path.join(ROOT, "packaging", "安装飞鸿.command"))
readme = defines.get("readme", os.path.join(ROOT, "packaging", "安装说明.txt"))

files = [app, command, readme]
symlinks = {"Applications": "/Applications"}

icon = os.path.join(ROOT, "assets", "icon.icns")
background = os.path.join(ROOT, "assets", "dmg-background.png")
window_rect = ((240, 120), (680, 460))
default_view = "icon-view"
show_icon_preview = True
icon_size = 96.0
text_size = 13.0
arrange_by = None
label_pos = "bottom"
format = "UDZO"
filesystem = "HFS+"

icon_locations = {
    "飞鸿.app": (170, 192),
    "Applications": (510, 192),
    "安装飞鸿.command": (270, 338),
    "安装说明.txt": (460, 338),
}
