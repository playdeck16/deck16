// SPDX-License-Identifier: GPL-3.0-only
//
// Counts the pictures of Unreal Tournament 2004 on Windows, where Deck16
// measures how fast the game runs. An actor is asked once for every picture.
// Once the pictures come without a gap for a while, so after everything is
// loaded, they are counted. Then the result is written into Deck16Meter.ini
// and the game ends. See crates/core/src/measure.rs.
class Meter extends Mutator config(Deck16Meter);

var config float Average, Low, Seconds;
var config int Pictures;

// Seconds without a gap before it counts, and seconds it counts.
const WARM = 5.0;
const LONG = 30.0;

var bool bCounts, bDone;
var float Before, Since, All, Over;
var int Count, Beyond;
// How many pictures took so many tenths of a millisecond.
var int Took[2000];

event Tick(float Delta)
{
    local float Now, Real;

    if (bDone)
        return;
    // The clock of the machine: Delta has its limits, and the game its pace.
    Now = Level.Minute * 60.0 + Level.Second + Level.Millisecond / 1000.0;
    Real = Now - Before;
    Before = Now;
    if (Real < 0)
        Real += 3600.0;
    if (!bCounts)
    {
        // A pause this long is a map being loaded.
        if (Real > 1.0)
            Since = 0;
        else
            Since += Real;
        bCounts = Since >= WARM;
        return;
    }
    All += Real;
    Count++;
    Delta /= Level.TimeDilation;
    if (Delta < 0.2)
        Took[int(Delta * 10000.0)]++;
    else
    {
        Beyond++;
        Over += FMax(Real, Delta);
    }
    if (All >= LONG)
        Finish();
}

function Finish()
{
    local int Few, Left, Step, Some;
    local float Slow;
    local PlayerController P;

    bDone = true;
    // The slowest hundredth of the pictures, as if all were like them.
    Few = Max(Count / 100, 1);
    if (Beyond > 0)
        Slow = Over / Beyond * Min(Beyond, Few);
    Left = Few - Min(Beyond, Few);
    for (Step = 1999; Step >= 0 && Left > 0; Step--)
    {
        Some = Min(Took[Step], Left);
        Slow += Some * (Step + 0.5) / 10000.0;
        Left -= Some;
    }
    Average = Count / All;
    Low = Few / Slow;
    Seconds = All;
    Pictures = Count;
    SaveConfig();
    foreach AllActors(class'PlayerController', P)
        P.ConsoleCommand("exit");
}

defaultproperties
{
    FriendlyName="Deck16 Meter"
    Description="Measures how fast the game runs."
}
