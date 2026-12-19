// SPDX-License-Identifier: GPL-3.0-only

// The fonts Unreal Tournament 2003 comes with, by the width of the screen. Its
// own menus know screens up to 1600 x 1200. Nothing gets larger than the place
// there is for it on a screen of 16 to 9.
class D16Sizes extends Object;

static function Font Of(string Family, int Usual, int XRes)
{
	local int Size;

	Size = Max(Usual, static.Nearest(Usual * XRes / 1700));
	return Font(DynamicLoadObject("UT2003Fonts.Font" $ Family $ Size, class'Font'));
}

// Both families come in these sizes.
static function int Nearest(int Size)
{
	if (Size >= 33) return 37;
	if (Size >= 27) return 29;
	if (Size >= 23) return 24;
	if (Size >= 19) return 21;
	if (Size >= 16) return 17;
	if (Size >= 13) return 14;
	if (Size >= 12) return 12;
	return 11;
}
