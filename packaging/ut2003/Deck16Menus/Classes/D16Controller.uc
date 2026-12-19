// SPDX-License-Identifier: GPL-3.0-only

// The menus of Unreal Tournament 2003 with texts that grow with the screen.
// Deck16 names this class in the settings instead of the game's own.
class D16Controller extends GUIController;

event bool OpenMenu(string NewMenuName, optional string Param1, optional string Param2)
{
	local bool Opened;
	local int i, j;
	local GUITabControl Tabs;

	Opened = Super.OpenMenu(NewMenuName, Param1, Param2);
	if (Opened && ActivePage != None)
		for (i = 0; i < ActivePage.Controls.Length; i++)
		{
			Tabs = GUITabControl(ActivePage.Controls[i]);
			if (Tabs != None)
				for (j = 0; j < Tabs.TabStack.Length; j++)
					Widen(Tabs.TabStack[j].MyPanel);
		}
	return Opened;
}

// "2 - 6 players" on the picture of a map stands in a label that is lower
// than the larger letters.
function Widen(GUITabPanel Panel)
{
	local GUILabel Label;
	local string Size;

	if (Tab_InstantActionMain(Panel) != None)
		Label = GUILabel(Panel.Controls[14]);
	else if (Tab_MultiplayerHostMain(Panel) != None)
		Label = GUILabel(Panel.Controls[16]);
	if (Label == None || Label.WinHeight <= 1)
		return;
	// Above 1 the height is in pixels, made for small screens.
	Size = Panel.PlayerOwner().ConsoleCommand("GETCURRENTRES");
	if (int(Left(Size, InStr(Size, "x"))) > 1700)
		Label.WinHeight = Max(Label.WinHeight, 64);
}

defaultproperties
{
	Begin Object Class=D16MenuFont Name=D16Menu
		Name="D16Menu"
	End Object
	FontStack(0)=D16MenuFont'D16Menu'
	Begin Object Class=D16DefaultFont Name=D16Default
		Name="D16Default"
	End Object
	FontStack(1)=D16DefaultFont'D16Default'
	Begin Object Class=D16LargeFont Name=D16Large
		Name="D16Large"
	End Object
	FontStack(2)=D16LargeFont'D16Large'
	Begin Object Class=D16HeaderFont Name=D16Header
		Name="D16Header"
	End Object
	FontStack(3)=D16HeaderFont'D16Header'
	Begin Object Class=D16SmallFont Name=D16Small
		Name="D16Small"
	End Object
	FontStack(4)=D16SmallFont'D16Small'
	Begin Object Class=D16MidGameFont Name=D16MidGame
		Name="D16MidGame"
	End Object
	FontStack(5)=D16MidGameFont'D16MidGame'
	Begin Object Class=D16SmallHeaderFont Name=D16SmallHeader
		Name="D16SmallHeader"
	End Object
	FontStack(6)=D16SmallHeaderFont'D16SmallHeader'
	Begin Object Class=D16ServerListFont Name=D16ServerList
		Name="D16ServerList"
	End Object
	FontStack(7)=D16ServerListFont'D16ServerList'
	Begin Object Class=D16IRCFont Name=D16IRC
		Name="D16IRC"
	End Object
	FontStack(8)=D16IRCFont'D16IRC'
}
