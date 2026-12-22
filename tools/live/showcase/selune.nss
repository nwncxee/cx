//::///////////////////////////////////////////////
//:: selune -- the CX sky engine's own moon and Tears of Selune with nothing sent about either: the policy only
//:: drives the sky and holds its clock at 3 at night, when the built-in moon stands 41 degrees up at azimuth 249
//:: (west-south-west). The PC jumps to the module's most open outdoor area (as skyengine picks it), facing her, and
//:: is hidden so the camera sees past it; the camera looks across the ground and then up at her. No backdrop; the
//:: keys time the shots to the marks.
//:://////////////////////////////////////////////
#include "inc_perf"

// Facing 201 is azimuth 249: NWN's facing turns anticlockwise from east, the sky's azimuth clockwise from north.
const float SELUNE_FACING = 201.0;

void Camera(object oPC, string sStep, float fDist, float fPitch)
{
    AssignCommand(oPC, SetCameraFacing(SELUNE_FACING, fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(sStep);
}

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

void Show(object oPC)
{
    object oArea = OpenArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("meadow-FAILED: the module has no outdoor area"); return; }
    SetSkyBox(SKYBOX_GRASS_CLEAR, oArea);
    // The module's own night, for the ground's light; the sky goes by its sky.clock line.
    SetTime(3, 0, 0, 0);
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    if (GetTilesetResRef(oArea) == "ttf01") vAt.x = 4.0;
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, SELUNE_FACING)));
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    ShowMark("meadow " + GetName(oArea) + " " + GetTilesetResRef(oArea));
    DelayCommand(10.0, Camera(oPC, "across", 9.0, 95.0));
    // 41 degrees up: pitch 90 is level, so 131 centres her
    DelayCommand(16.0, Camera(oPC, "moon", 1.0, 131.0));
}
