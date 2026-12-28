//::///////////////////////////////////////////////
//:: effects -- emitters whose materials say CxEffect, in the area effects.py beside this file makes: from left to right a ball of
//:: gas that bursts, gas that burns, smoke with a stock flame behind it, flames with everything on, with CxEffect alone, and stock.
//:: By night, then by day, then the smoke up close.
//:://////////////////////////////////////////////
#include "inc_show"

const float EFFECTS_FACE = 90.0;

void Look(object oPC, string sStep, float fX, float fY, float fDist, float fPitch)
{
    AssignCommand(oPC, JumpToLocation(Location(GetArea(oPC), Vector(fX, fY, 0.0), EFFECTS_FACE)));
    DelayCommand(1.5, AssignCommand(oPC, SetCameraFacing(EFFECTS_FACE, fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP)));
    ShowMark(sStep);
}

void Day(object oPC)
{
    SetTime(12, 0, 0, 0);
    DelayCommand(9.0, Look(oPC, "close", 18.5, 21.0, 2.0, 85.0));
    ShowMark("day");
}

void Arrive(object oPC, object oArea, int nTries)
{
    if (GetArea(oPC) != oArea)
    {
        if (nTries > 0) DelayCommand(1.0, Arrive(oPC, oArea, nTries - 1));
        else ShowMark("arrive-FAILED");
        return;
    }
    NuiDestroy(oPC, NuiFindWindow(oPC, "show_backdrop"));
    ShowMark("arrived " + GetName(oArea));
    Look(oPC, "night", 20.0, 14.0, 4.0, 80.0);
    DelayCommand(14.0, Day(oPC));
}

void Show(object oPC)
{
    object oArea = CreateArea("cxeffects");
    if (!GetIsObjectValid(oArea)) { ShowMark("area-FAILED: cxeffects"); return; }
    SetTime(23, 0, 0, 0);
    SetPlotFlag(oPC, TRUE);
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    AssignCommand(oPC, ClearAllActions());
    AssignCommand(oPC, JumpToLocation(Location(oArea, Vector(20.0, 18.0, 0.0), EFFECTS_FACE)));
    DelayCommand(1.0, Arrive(oPC, oArea, 40));
}
