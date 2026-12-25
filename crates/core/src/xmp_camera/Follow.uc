// SPDX-License-Identifier: GPL-3.0-only
//=============================================================================
// Follow: keeps the camera on the player while Unreal II XMP shows a recording
// that was made while playing on a server, and lets their figure walk.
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
// A figure nobody steers has no way of moving either. Seen in the log too:
// the place and the speed of the figure arrive, its way of moving stays
// "none" from the first picture to the last. The game picks how a figure
// stands, runs, lands and hangs in the air from that way and does nothing
// for "none", so the figure slid along in the one stance it had. So this
// also tells the figure how it moves, by the rule the game has for the
// figures of all other players, and the game picks the stance as it does for
// them. The figure is not moved by it: the game works out no movement for
// the figure that is a player's own, its place stays the one recorded.
//
// XMP loads it through the list of plug-ins of its console. Deck16 lays the
// package beside the game and names it only in the settings the game is
// started with to show a recording, see crates/core/src/xmp_camera.rs. It
// keeps nothing from one picture to the next, so nothing of a level is held
// when the game leaves it.
//
// It is bound to nothing but Core and Engine, and must stay so. The game
// reads the settings of its console, and loads this with them, while it
// takes in the library the console is in; a package that needs one more
// library of the game at that moment ends the game with an error before the
// first map. What this needs of the figures of the game it names instead.
//=============================================================================
class Follow extends ConsolePlugIn;

// Whether the figure has ground under it. Asked as the game asks it for the
// figure of another player, with its lengths: none on the way up; moving
// level, ground down to one and a half times the way from its middle to its
// feet; on the way down, ground within 8 units under its feet; and a slope
// too steep to stand on is none.
function bool Stands( Pawn Figure )
{
	local vector Extent, End, HitLocation, HitNormal;

	if( Figure.Velocity.Z > 0 )
		return false;
	Extent.X = Figure.CollisionRadius;
	Extent.Y = Figure.CollisionRadius;
	End = Figure.Location;
	if( Figure.Velocity.Z == 0 )
	{
		Extent.Z = 4;
		End.Z -= 1.5 * Figure.CollisionHeight;
	}
	else
	{
		Extent.Z = Figure.CollisionHeight;
		End.Z -= 8;
	}
	if( Figure.Trace( HitLocation, HitNormal, End, Figure.Location, true, Extent, , Figure.TRACE_AllBlocking ) == None )
		return false;
	return HitNormal.Z >= 0.7;
}

// The steps the run of the figure would sound. A recording carries what its
// player heard, their own steps among it, so these would come on top. They
// are taken from this one figure; what the recording carries stays. Each of
// the three lists of step sounds of the figures of XMP becomes a list of
// one sound that is none, which the game plays as nothing. The lists are
// reached by their names, see above.
function Hush( Pawn Figure )
{
	if( !Figure.IsA( 'U2Pawn' ) )
		return;
	if( Figure.GetPropertyText( "SoundFootstepsDefault" ) == "(None)" )
		return;
	Figure.SetPropertyText( "SoundFootstepsDefault", "(None)" );
	Figure.SetPropertyText( "SoundFootstepsTerrain", "(None)" );
	Figure.SetPropertyText( "SoundFootstepsWater", "(None)" );
}

// Tells the figure how it moves: swimming in water, climbing on a ladder,
// walking with ground under it, falling without. Flying is left out, the
// game takes that from a word of the server this does not count on.
function Moves( Pawn Figure )
{
	// Only where the game picks the stance from the way of moving, and only
	// out of the ways this rule gives: a vehicle, a gun and whatever else
	// the game moves in a way of its own stay as they are.
	if( !Figure.bPhysicsAnimUpdate )
		return;
	if( Figure.Physics != PHYS_None && Figure.Physics != PHYS_Walking && Figure.Physics != PHYS_Falling
		&& Figure.Physics != PHYS_Swimming && Figure.Physics != PHYS_Ladder )
		return;
	Hush( Figure );
	if( Figure.PhysicsVolume != None && Figure.PhysicsVolume.bWaterVolume )
	{
		if( Figure.Physics != PHYS_Swimming )
			Figure.SetPhysics( PHYS_Swimming );
	}
	else if( Figure.bCanClimbLadders && LadderVolume(Figure.PhysicsVolume) != None )
	{
		if( Figure.Physics != PHYS_Ladder )
			Figure.SetPhysics( PHYS_Ladder );
	}
	else if( Stands( Figure ) )
	{
		if( Figure.Physics != PHYS_Walking )
			Figure.SetPhysics( PHYS_Walking );
	}
	else if( Figure.Physics != PHYS_Falling )
		Figure.SetPhysics( PHYS_Falling );
}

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
	Moves( Figure );
}
