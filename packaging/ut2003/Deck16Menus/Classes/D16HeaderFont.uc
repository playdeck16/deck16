// SPDX-License-Identifier: GPL-3.0-only

class D16HeaderFont extends UT2HeaderFont;

var int Width;
var Font Found;

event Font GetFont(int XRes)
{
	// Smaller screens are what the game was made for.
	if (XRes <= 1700)
		return Super.GetFont(XRes);
	if (Found == None || Width != XRes)
	{
		Width = XRes;
		// Labels with this one have a fixed height; more would be cut off.
		Found = class'D16Sizes'.static.Of("Eurostile", 21, Min(XRes, 2400));
	}
	return Found;
}
