# SPDX-License-Identifier: GPL-3.0-only
#
# How the window of the disk image looks, for dmgbuild. The measures are
# those of the approved design: a window of 760 x 500 points, icons of 96 at
# (220, 150) and (540, 150), labels in 13. Called by scripts/build-dmg.sh with
# -D app=<Deck16.app> -D background=<the picture in both sizes>.

format = "ULMO"
filesystem = "HFS+"
files = [defines["app"]]
symlinks = {"Applications": "/Applications"}

background = defines["background"]
window_rect = ((200, 140), (760, 500))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
show_icon_preview = False
include_icon_view_settings = True
include_list_view_settings = False

arrange_by = None
icon_size = 96
text_size = 13
label_pos = "bottom"
icon_locations = {"Deck16.app": (220, 150), "Applications": (540, 150)}
