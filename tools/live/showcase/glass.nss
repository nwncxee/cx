//::///////////////////////////////////////////////
//:: glass -- an area of every CxTransmission configuration, a row each, made by glass.py beside this file.
//:: The camera goes from row to row, GLASS_STEP seconds at each, then the first ones again at night by a lamp.
//:: Each exhibit is a placeable named after its material's settings, so a visitor reads them by pointing at it.
//:: Markers are "CXSHOW:" lines.
//:://////////////////////////////////////////////
#include "inc_perf"

const float GLASS_FIRST = 45.0;
const float GLASS_STEP = 7.0;
// glass.py's FIRST_Y, STEP and MID_X
const float GLASS_ROW0 = 9.0;
const float GLASS_ROW = 13.0;
const float GLASS_MID = 20.0;

void Look(object oPC, string sName, float fX, float fY, float fFace, float fDist, float fPitch)
{
    AssignCommand(oPC, JumpToLocation(Location(GetArea(oPC), Vector(fX, fY, 0.0), fFace)));
    DelayCommand(1.5, AssignCommand(oPC, SetCameraFacing(fFace, fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP)));
    ShowMark("look " + sName);
}

// Row nRow from fBack metres north of it, fDx off its middle, at step nAt.
void Row(object oPC, int nAt, string sName, int nRow, float fDx, float fBack, float fFace, float fDist, float fPitch)
{
    DelayCommand(GLASS_FIRST + nAt * GLASS_STEP,
                 Look(oPC, sName, GLASS_MID + fDx, GLASS_ROW0 + nRow * GLASS_ROW + fBack, fFace, fDist, fPitch));
}

void Night(object oPC)
{
    SetTime(23, 0, 0, 0);
    int n;
    for (n = 0; n < 2; n++)
    {
        location lAt = Location(GetArea(oPC), Vector(GLASS_MID - 3.0 + 6.0 * n, GLASS_ROW0 - 1.6, 0.0), 0.0);
        CreateObject(OBJECT_TYPE_PLACEABLE, "plc_brazier", lAt);
    }
    ShowMark("night");
}

void Arrive(object oPC, object oArea, int nTries)
{
    if (GetArea(oPC) != oArea)
    {
        if (nTries > 0) DelayCommand(1.0, Arrive(oPC, oArea, nTries - 1));
        else ShowMark("arrive-FAILED");
        return;
    }
    ShowMark("arrived " + GetName(oArea));
}

void Show(object oPC)
{
    object oArea = CreateArea("cxglass");
    if (!GetIsObjectValid(oArea)) { ShowMark("area-FAILED: cxglass"); return; }
    SetTime(12, 0, 0, 0);
    SetPlotFlag(oPC, TRUE);
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    AssignCommand(oPC, ClearAllActions());
    AssignCommand(oPC, JumpToLocation(Location(oArea, Vector(GLASS_MID, 13.0, 0.0), 270.0)));
    DelayCommand(1.0, Arrive(oPC, oArea, 40));
    Row(oPC, 0, "panes", 0, 0.0, 4.0, 270.0, 4.5, 80.0);
    Row(oPC, 1, "frost", 1, 0.0, 4.0, 270.0, 4.5, 80.0);
    Row(oPC, 2, "index", 2, 0.0, 3.5, 270.0, 4.0, 80.0);
    Row(oPC, 3, "depth", 3, 0.0, 4.0, 270.0, 4.0, 80.0);
    Row(oPC, 4, "depth side", 3, 5.0, 3.5, 225.0, 3.0, 80.0);
    Row(oPC, 5, "mixed", 4, 0.0, 3.0, 270.0, 4.0, 80.0);
    Row(oPC, 6, "stack", 5, 1.5, 5.0, 255.0, 3.0, 80.0);
    Row(oPC, 7, "kinds", 6, 0.0, 4.0, 270.0, 6.5, 80.0);
    DelayCommand(GLASS_FIRST + 8.0 * GLASS_STEP - 0.5, Night(oPC));
    Row(oPC, 9, "night panes", 0, 0.0, 4.0, 270.0, 4.5, 80.0);
}
