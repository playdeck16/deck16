<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Fixes to the pinned libarchive

Files under `libarchive/` take the place of the file of the same path in
`third_party/libarchive` when Deck16 builds it (see `build.rs`). Each one is
the pinned original with our fixes; `*.patch` beside them shows the change.

- `libarchive/archive_read_support_format_rar.c`, `rar4-fix.patch`: RAR 2.9
  archives that mix LZ and PPMd data, such as the official Unreal Tournament 3
  Patch 2.1. A filter block may go on in PPMd data, a filter may be defined
  inside PPMd data, the PPMd escape stays what it was when a block does not
  set it, LZ may hand over to PPMd before writing anything, and the memory of
  a new PPMd model is no longer taken for the size of the window (which wiped
  what LZ had decoded). All 439 files of that patch then come out with the
  right checksum. Worth offering upstream.

- `libarchive/archive_read_support_format_zip.c`, `zip64-fix.patch`: zip
  archives over 4 GB whose pointer to the 64-bit table counts 0 volumes
  instead of 1, such as the large HD texture pack for Unreal Gold. They were
  taken for damaged. Worth offering upstream.

- `libarchive/archive_windows.c`, `inherit-fix.patch`: on Windows a file that
  libarchive has open no longer goes to programs that are started meanwhile.
  One of those kept an archive open until it ended itself, and the archive
  could be neither moved nor deleted.
