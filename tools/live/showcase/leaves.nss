//::///////////////////////////////////////////////
//:: leaves -- two base-game trees, one behind the other, their crowns overlapping on screen, for CX-775 (CX775-8).
//:: Once the PC lands outdoors the scene steps through four phases of LEAVES_PHASE seconds: both trees, the front
//:: one alone, the back one alone, neither. leaves.keys shoots each phase and tools/live/leaves_grade.py compares
//:: them. Markers are "CXSHOW:" lines.
//:://////////////////////////////////////////////
#include "inc_tree"

const float LEAVES_PHASE = 12.0;
// "new:Tree 0, Large" in front and "new:Tree 1, Large" behind, both tno01_treefol02 leaves
const int LEAVES_FRONT = 552;
const int LEAVES_BACK = 555;

void Plant(object oPC, string sKey)
{
    vector vPC = GetPosition(oPC);
    int bFront = sKey == "front";
    vector vAt = bFront ? Vector(vPC.x + 14.0, vPC.y + 0.6, vPC.z) : Vector(vPC.x + 21.0, vPC.y - 0.6, vPC.z);
    object o = PutTree(GetArea(oPC), bFront ? LEAVES_FRONT : LEAVES_BACK, vAt, 90.0);
    SetLocalObject(GetModule(), "CXLEAVES_" + sKey, o);
    vector vGot = GetPosition(o);
    ShowMark("planted " + sKey + " " + GetTag(o) + " at " + FloatToString(vGot.x, 0, 1) + "," + FloatToString(vGot.y, 0, 1)
             + " PC at " + FloatToString(vPC.x, 0, 1) + "," + FloatToString(vPC.y, 0, 1) + " facing " + FloatToString(GetFacing(oPC), 0, 0));
}

void Phase(object oPC, string sPhase)
{
    object oFront = GetLocalObject(GetModule(), "CXLEAVES_front");
    object oBack = GetLocalObject(GetModule(), "CXLEAVES_back");
    if (sPhase == "front") DestroyObject(oBack);
    else if (sPhase == "back") { DestroyObject(oFront); Plant(oPC, "back"); }
    else if (sPhase == "none") DestroyObject(oBack);
    ShowMark("phase " + sPhase);
}

// Drifting mist, fireflies and swaying grass change the frame between shots as much as a tree does.
void Calm(object oPC)
{
    object oArea = GetArea(oPC);
    SetAreaWind(oArea, Vector(1.0, 0.0, 0.0), 0.0, 0.0, 0.0);
    int n = 0;
    object o = GetFirstObjectInArea(oArea);
    while (GetIsObjectValid(o))
    {
        int nType = GetObjectType(o);
        if (o != oPC && GetTag(o) != "CXSHOW_tree"
            && (nType == OBJECT_TYPE_PLACEABLE || nType == OBJECT_TYPE_AREA_OF_EFFECT || nType == OBJECT_TYPE_CREATURE))
        {
            DestroyObject(o);
            n++;
        }
        o = GetNextObjectInArea(oArea);
    }
    ShowMark("calmed: wind off, " + IntToString(n) + " objects removed");
}

// SetTime moves the clock DelayCommand runs on, so it comes once, before the phases are queued.
void Settle(object oPC)
{
    Calm(oPC);
    TreeLight(oPC);
    Plant(oPC, "front");
    Plant(oPC, "back");
    ShowMark("phase both");
    DelayCommand(LEAVES_PHASE, Phase(oPC, "front"));
    DelayCommand(LEAVES_PHASE * 2.0, Phase(oPC, "back"));
    DelayCommand(LEAVES_PHASE * 3.0, Phase(oPC, "none"));
}

void Show(object oPC)
{
    object oArea = OutdoorArea();
    if (!GetIsObjectValid(oArea)) return;
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0 - 10.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 0.0)));
    ShowMark("jump " + GetName(oArea));
    DelayCommand(8.0, Settle(oPC));
}
