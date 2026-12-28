/* SPDX-License-Identifier: GPL-3.0-only */

/* Included before everything else in libunshield for Windows.
 *
 * A file opened with fopen() goes to every program that is started while it
 * is open, and stays open there until that program ends. The maker of a port
 * runs for half an hour: it kept a map of Unreal Tournament 2004 that was
 * being unpacked at the moment it was started, and nobody could move it. */
#ifndef DECK16_CLOSED_TO_CHILDREN_H
#define DECK16_CLOSED_TO_CHILDREN_H
#ifdef _WIN32

#include <stdio.h>

FILE *deck16_fopen(const char *name, const char *modes);

/* Also names the member of a struct, in all of its files the same way. */
#define fopen deck16_fopen

#endif
#endif
