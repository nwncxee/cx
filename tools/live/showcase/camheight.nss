//::///////////////////////////////////////////////
//:: camheight -- one camera offset on bodies of every height: the PC turns from a human into a dwarf, a half-orc, a
//:: wolf and a minotaur, then grows and shrinks as a human by its visual transform. The view should frame the head
//:: the same way each time.
//:://////////////////////////////////////////////
#include "inc_show"

const float CAMHEIGHT_BEARING = 90.0;
const float CAMHEIGHT_STEP = 8.0;

void Body(object oPC, string sName, int nAppearance, float fScale)
{
    SetCreatureAppearanceType(oPC, nAppearance);
    SetObjectVisualTransform(oPC, OBJECT_VISUAL_TRANSFORM_SCALE, fScale);
    AssignCommand(oPC, SetFacing(CAMHEIGHT_BEARING));
    AssignCommand(oPC, SetCameraFacing(CAMHEIGHT_BEARING, 5.0, 80.0, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark("body " + sName);
}

void Place(object oPC)
{
    NuiDestroy(oPC, NuiFindWindow(oPC, "show_backdrop"));
    SetImmortal(oPC, TRUE);
    SetTime(12, 0, 0, 0);
    ShowMark("placed");
    Body(oPC, "human", APPEARANCE_TYPE_HUMAN, 1.0);
    DelayCommand(1.0 * CAMHEIGHT_STEP, Body(oPC, "dwarf", APPEARANCE_TYPE_DWARF, 1.0));
    DelayCommand(2.0 * CAMHEIGHT_STEP, Body(oPC, "halforc", APPEARANCE_TYPE_HALF_ORC, 1.0));
    DelayCommand(3.0 * CAMHEIGHT_STEP, Body(oPC, "wolf", APPEARANCE_TYPE_DOG_WOLF, 1.0));
    DelayCommand(4.0 * CAMHEIGHT_STEP, Body(oPC, "minotaur", APPEARANCE_TYPE_MINOTAUR, 1.0));
    DelayCommand(5.0 * CAMHEIGHT_STEP, Body(oPC, "human_1.6", APPEARANCE_TYPE_HUMAN, 1.6));
    DelayCommand(6.0 * CAMHEIGHT_STEP, Body(oPC, "human_0.5", APPEARANCE_TYPE_HUMAN, 0.5));
}

void Show(object oPC)
{
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea) && GetIsAreaInterior(oArea)) oArea = GetNextArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("outdoor-FAILED: the module has no outdoor area"); return; }
    vector vMid = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vMid, CAMHEIGHT_BEARING)));
    ShowMark("jump " + GetName(oArea));
    DelayCommand(6.0, Place(oPC));
}
