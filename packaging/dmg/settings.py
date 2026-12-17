# SPDX-License-Identifier: GPL-3.0-only
#
# How the window of the disk image looks, for dmgbuild. The measures are
# those of the approved design: a window of 760 x 500 points, icons of 96 at
# (220, 82) and (540, 82), labels in 13. Called by scripts/build-dmg.sh with
# -D app=<Deck16.app> -D background=<the picture in both sizes>.
#
# The 500 points are the whole window. What the Finder puts on top of the
# picture differs: a title bar of 28 points, and since macOS 26 a bar for
# tabs of 40 more where the user has it on. So everything that has to be
# read ends 432 points below the top of the picture, and what follows is
# only more of its dark ground.
#
# The Finder writes the name of an icon in black on any picture, and on
# older systems in white when the Mac is set to dark. So the picture has a
# plate where each name comes to stand, 147 points below its top, in a
# tone both colours can be read on. Whoever moves an icon moves its plate,
# in background.html, and makes the pictures anew with render.swift.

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
icon_locations = {"Deck16.app": (220, 82), "Applications": (540, 82)}
