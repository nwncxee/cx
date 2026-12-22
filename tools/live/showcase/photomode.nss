//::///////////////////////////////////////////////
//:: photomode -- photo mode's toolset over the CX sky: the PC jumps to the module's most open outdoor area (as
//:: skyengine picks it) at noon, facing south-west, and is hidden so the camera sees past it; the camera is set
//:: looking across the ground with the sky above. The keys then enter photo mode, switch the Sky tab's CX sky
//:: on, look up, place the moon by hand and switch her, her Tears and her phase, change the look, the hour, an
//:: event and a field, copy the row, hide the toolset, leave and come back.
//:: The server sends no sky line, so everything the sky shows is the player's own.
//:://////////////////////////////////////////////
#include "inc_perf"

// A forest's canopy hides the sky, so the first rural area, else the first outdoor one that is not forest, else the
// first outdoor one (skyengine's choice).
object OpenArea()
{
    object oFirst = OBJECT_INVALID;
    object oOpen = OBJECT_INVALID;
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea))
    {
        if (!GetIsAreaInterior(oArea))
        {
            string sSet = GetTilesetResRef(oArea);
            if (sSet == "ttr01") return oArea;
            if (!GetIsObjectValid(oFirst)) oFirst = oArea;
            if (!GetIsObjectValid(oOpen) && sSet != "ttf01") oOpen = oArea;
        }
        oArea = GetNextArea();
    }
    if (GetIsObjectValid(oOpen)) return oOpen;
    return oFirst;
}

void Camera(object oPC)
{
    // Pitch 70 looks a little above the horizon: ground in the lower third, sky above it.
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), 9.0, 70.0, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark("across");
}

void Show(object oPC)
{
    object oArea = OpenArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("meadow-FAILED: the module has no outdoor area"); return; }
    SetSkyBox(SKYBOX_GRASS_CLEAR, oArea);
    SetTime(12, 0, 0, 0);
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    if (GetTilesetResRef(oArea) == "ttf01") vAt.x = 4.0;
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 225.0)));
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    ShowMark("meadow " + GetName(oArea) + " " + GetTilesetResRef(oArea));
    DelayCommand(10.0, Camera(oPC));
}
