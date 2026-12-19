// SPDX-License-Identifier: GPL-3.0-only

class D16SmallHeaderFont extends UT2SmallHeaderFont;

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
		Found = class'D16Sizes'.static.Of("Eurostile", 14, XRes);
	}
	return Found;
}
