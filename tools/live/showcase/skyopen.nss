//::///////////////////////////////////////////////
//:: skyopen -- the CX sky engine in an area whose skybox model is open at the top (skyopen.py beside this file makes
//:: both): the PC stands in the flat area at noon, hidden; the camera looks across it and then up past the dome's rim,
//:: which stands 37 degrees up. No backdrop; the keys time the shots to the marks.
//:://////////////////////////////////////////////
#include "inc_perf"

const float OPEN_FACE = 225.0;

void Look(object oPC, string sStep, float fDist, float fPitch)
{
    AssignCommand(oPC, SetCameraFacing(OPEN_FACE, fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(sStep);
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
    // Wide apart, so a slow load still has each shot in its own view.
    DelayCommand(4.0, Look(oPC, "across", 9.0, 80.0));
    DelayCommand(20.0, Look(oPC, "up", 1.0, 125.0));
}

void Show(object oPC)
{
    object oArea = CreateArea("cxskyopen");
    if (!GetIsObjectValid(oArea)) { ShowMark("area-FAILED: cxskyopen"); return; }
    SetTime(12, 0, 0, 0);
    // The up view puts the camera at the PC's feet, where its body would fill the frame.
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    AssignCommand(oPC, ClearAllActions());
    AssignCommand(oPC, JumpToLocation(Location(oArea, Vector(20.0, 20.0, 0.0), OPEN_FACE)));
    DelayCommand(1.0, Arrive(oPC, oArea, 40));
}
