//::///////////////////////////////////////////////
//:: spills -- the free fluids of cx_fluids.2da (spills.res packs tools/live/showcase/spills.2da as it): four stock
//:: placeables whose models the table names, each poured beside the PC in turn on a crypt's stone floor, then one with a script's own liters and
//:: throw, then one destroyed, whose fluid stays. No backdrop; the keys time the shots to the marks.
//:://////////////////////////////////////////////
#include "inc_show"

object Pour(object oPC, string sWhat, string sResref, float fAhead, float fSide, float fFacing)
{
    float fTurn = GetFacing(oPC);
    vector vAt = GetPosition(oPC);
    vAt.x += cos(fTurn) * fAhead - sin(fTurn) * fSide;
    vAt.y += sin(fTurn) * fAhead + cos(fTurn) * fSide;
    object oNew = CreateObject(OBJECT_TYPE_PLACEABLE, sResref, Location(GetArea(oPC), vAt, fTurn + fFacing), FALSE, "CXSHOW_" + sWhat);
    ShowMark(GetIsObjectValid(oNew) ? "pour " + sWhat : sWhat + "-FAILED: no " + sResref);
    return oNew;
}

void Spill(object oPC, string sWhat, string sResref, float fAhead, float fSide, float fFacing)
{
    Pour(oPC, sWhat, sResref, fAhead, fSide, fFacing);
}

// The table's water, but three liters of it thrown at 5 m/s, a quarter turn to the left and 20 degrees up.
void Throw(object oPC)
{
    object oNew = Pour(oPC, "thrown", "plc_chest1", 2.2, -1.8, 0.0);
    SetMaterialShaderUniformInt(oNew, "cx", "CxFluidLiters", 3);
    SetMaterialShaderUniformVec4(oNew, "cx", "CxFluidImpact", 5.0, 90.0, 20.0, 8.0);
}

void Look(object oPC, string sStep, float fDist, float fPitch)
{
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(sStep);
}

void Gone(object oPC)
{
    DestroyObject(GetObjectByTag("CXSHOW_wine"));
    ShowMark("wine destroyed");
}

int Crypt(object oArea)
{
    string sSet = GetTilesetResRef(oArea);
    return GetIsAreaInterior(oArea) && (sSet == "tdc01" || sSet == "tde01" || sSet == "tdm01");
}

void Show(object oPC)
{
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea) && !Crypt(oArea)) oArea = GetNextArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("crypt-FAILED: the module has no crypt, dungeon or cave area"); return; }
    NuiDestroy(oPC, NuiFindWindow(oPC, "show_backdrop"));
    vector vMid = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vMid, 0.0)));
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_LIGHT_WHITE_20), oPC);
    // nothing may stand in the picture or turn the PC
    object oIn = GetFirstObjectInArea(oArea);
    while (GetIsObjectValid(oIn))
    {
        if (GetObjectType(oIn) == OBJECT_TYPE_CREATURE && !GetIsPC(oIn)) DestroyObject(oIn);
        oIn = GetNextObjectInArea(oArea);
    }
    ShowMark("crypt " + GetName(oArea));
    DelayCommand(10.0, Look(oPC, "look", 5.0, 40.0));
    DelayCommand(13.0, Spill(oPC, "wine", "plc_barrel", 1.2, 0.8, 0.0));
    DelayCommand(13.0, Spill(oPC, "oil", "plc_keg", 1.2, -0.8, 0.0));
    DelayCommand(19.0, Spill(oPC, "blood", "plc_bloodstain", 0.0, 0.8, 0.0));
    DelayCommand(25.0, Throw(oPC));
    DelayCommand(33.0, Gone(oPC));
    DelayCommand(37.0, Look(oPC, "close", 1.8, 60.0));
}
