//::///////////////////////////////////////////////
//:: photofilm -- photo mode's Camera tab: the PC jumps to the module's most open outdoor area (as skyengine picks it) at
//:: noon, facing south-west, with a creature standing a few metres ahead for the pointer to rest on; the camera is set
//:: behind and above the PC. The keys then enter photo mode, add camera points, bend a key's curve, play the path, move
//:: the picture's sliders and hide the toolset.
//:: The server sends nothing: the path, the picture and what is kept out of it are the player's own.
//:://////////////////////////////////////////////
#include "inc_perf"

// skyengine's choice: the first rural area, else the first outdoor one that is not forest, else the first outdoor one.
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

void Stage(object oPC)
{
    location lPC = GetLocation(oPC);
    vector vAhead = GetPositionFromLocation(lPC) + 3.0 * AngleToVector(GetFacing(oPC));
    object oNpc = CreateObject(OBJECT_TYPE_CREATURE, "nw_commale", Location(GetArea(oPC), vAhead, GetFacing(oPC) + 180.0));
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), 7.0, 65.0, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(GetIsObjectValid(oNpc) ? "stage" : "stage-FAILED: no commoner");
}

void Show(object oPC)
{
    object oArea = OpenArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("meadow-FAILED: the module has no outdoor area"); return; }
    SetTime(12, 0, 0, 0);
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    if (GetTilesetResRef(oArea) == "ttf01") vAt.x = 4.0;
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 225.0)));
    ShowMark("meadow " + GetName(oArea) + " " + GetTilesetResRef(oArea));
    DelayCommand(8.0, Stage(oPC));
}
