//::///////////////////////////////////////////////
//:: skyengine -- the CX sky engine over a stock skybox: the PC jumps to the module's most open outdoor area (rural if
//:: it has one, else any but forest, else the first; in a forest the middle of its west edge) at noon, facing
//:: south-west, and is hidden so the camera sees past it; the camera looks across the ground and then up into the
//:: sky, and at 23:00, under a saturated blue fog thin enough for the air to show, the same two views again. No
//:: backdrop; the keys time the shots to the marks.
//:://////////////////////////////////////////////
#include "inc_perf"

void Camera(object oPC, string sStep, float fDist, float fPitch)
{
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(sStep);
}

// A forest's canopy hides the sky, so the first rural area, else the first outdoor one that is not forest, else the
// first outdoor one.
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

void Show(object oPC)
{
    object oArea = OpenArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("meadow-FAILED: the module has no outdoor area"); return; }
    SetSkyBox(SKYBOX_GRASS_CLEAR, oArea);
    SetTime(12, 0, 0, 0);
    SetWeather(oArea, WEATHER_CLEAR);
    SetFogAmount(FOG_TYPE_SUN, 0, oArea);
    // South-west: the noon sun stands south and the afternoon sun lowers in the west.
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    // A forest's middle is all canopy. The stock module's only outdoor area is a forest whose west edge gives onto a
    // treeless pit, so in a forest the PC stands at the middle of the west edge and looks out over it.
    if (GetTilesetResRef(oArea) == "ttf01") vAt.x = 4.0;
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 225.0)));
    // The up views put the camera at the PC's feet, where its body would fill the frame.
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    ShowMark("meadow " + GetName(oArea) + " " + GetTilesetResRef(oArea));
    DelayCommand(8.0, Camera(oPC, "down", 25.0, 45.0));
    DelayCommand(34.0, Camera(oPC, "across", 25.0, 75.0));
    DelayCommand(40.0, Camera(oPC, "shafts", 1.0, 105.0));
}
