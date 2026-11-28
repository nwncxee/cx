//::///////////////////////////////////////////////
//:: leaves -- two base-game trees, one behind the other, their crowns overlapping on screen, for CX-775 (CX775-8).
//:: Once the PC lands outdoors the scene steps through four phases of LEAVES_PHASE seconds: both trees, the front
//:: one alone, the back one alone, neither. leaves.keys shoots each phase and tools/live/leaves_grade.py compares
//:: them. Markers are "CXSHOW:" lines.
//:://////////////////////////////////////////////
#include "inc_tree"

const float LEAVES_PHASE = 12.0;
// "new:Tree 0, Large" (tno01_treefol02) in front, the large birch (tno01_treefol04) behind
const int LEAVES_FRONT = 552;
const int LEAVES_BACK = 537;

void Plant(object oPC, string sKey)
{
    vector vPC = GetPosition(oPC);
    int bFront = sKey == "front";
    vector vAt = bFront ? Vector(vPC.x + 7.0, vPC.y + 0.8, vPC.z) : Vector(vPC.x + 12.0, vPC.y - 0.8, vPC.z);
    object o = PutTree(GetArea(oPC), bFront ? LEAVES_FRONT : LEAVES_BACK, vAt, 90.0);
    SetLocalObject(GetModule(), "CXLEAVES_" + sKey, o);
}

void Phase(object oPC, string sPhase)
{
    object oFront = GetLocalObject(GetModule(), "CXLEAVES_front");
    object oBack = GetLocalObject(GetModule(), "CXLEAVES_back");
    if (sPhase == "front") DestroyObject(oBack);
    else if (sPhase == "back") { DestroyObject(oFront); Plant(oPC, "back"); }
    else if (sPhase == "none") DestroyObject(oBack);
    TreeLight(oPC);
    ShowMark("phase " + sPhase);
}

void Settle(object oPC)
{
    Plant(oPC, "front");
    Plant(oPC, "back");
    TreeLight(oPC);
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
