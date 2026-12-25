// SPDX-License-Identifier: GPL-3.0-only
//=============================================================================
// Follow: keeps the camera on the player while Unreal II XMP shows a recording
// that was made while playing on a server.
//
// Such a recording hands the screen to the player who made it, as they were
// in the match. What that player lacks is the figure: the recording does not
// name it to them, they wait for it without end, and the picture stays where
// they stood before entering the field while the figure runs off. Seen in
// the log of the game: its player has no figure for the whole of a recording.
//
// This looks once a picture and points the camera of that player at the
// figure they steer, from behind and along their own line of sight, which
// the recording does carry. It hands over nothing else: given the figure
// itself, the game goes on to ask a server that is not there, and ends with
// an error.
//
// XMP loads it through the list of plug-ins of its console. Deck16 lays the
// package beside the game and names it only in the settings the game is
// started with to show a recording, see crates/core/src/xmp_camera.rs. It
// keeps nothing from one picture to the next, so nothing of a level is held
// when the game leaves it.
//=============================================================================
class Follow extends ConsolePlugIn;

event PostRender( Canvas C )
{
	local PlayerController Shown;
	local Pawn Each, Figure;

	Shown = Outer.Viewport.Actor;
	// Only while a recording is shown, and not where the game has given the
	// player the figure itself.
	if( Shown == None || !Shown.bDemoOwner || Shown.Pawn != None )
		return;
	// The figure the player of the recording steers is the one that is
	// their own to move; all others only follow the server.
	foreach Shown.DynamicActors( class'Pawn', Each )
	{
		if( Each.Role == ROLE_AutonomousProxy && !Each.bTearOff && !Each.bDeleteMe && Each.Health > 0 )
		{
			Figure = Each;
			break;
		}
	}
	// Before the player enters the field and after they fall, the game
	// shows what the recording says.
	if( Figure == None )
		return;
	if( Shown.ViewTarget != Figure )
		Shown.SetViewTarget( Figure );
	Shown.bBehindView = true;
}
