//::///////////////////////////////////////////////
//:: inc_tree -- base-game trees placed the way a server places a placeable, for the CX-775 foliage showcases.
//:://////////////////////////////////////////////
#include "inc_perf"

// The tree on placeables.2da row nRow at vAt: a stock chest turned into it through its Appearance field.
object PutTree(object oArea, int nRow, vector vAt, float fFace)
{
    location lAt = Location(oArea, vAt, fFace);
    object oBase = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_chest1", lAt, FALSE, "CXSHOW_tree");
    if (!GetIsObjectValid(oBase)) { ShowMark("spawn-FAILED: base for tree row " + IntToString(nRow)); return oBase; }
    json jApp = JsonObjectSet(JsonObjectSet(JsonObject(), "type", JsonString("dword")), "value", JsonInt(nRow));
    json j = JsonObjectSet(ObjectToJson(oBase), "Appearance", jApp);
    DestroyObject(oBase);
    object o = JsonToObject(j, lAt);
    if (!GetIsObjectValid(o)) ShowMark("spawn-FAILED: tree row " + IntToString(nRow));
    return o;
}

// The module's first outdoor area, or OBJECT_INVALID with an outdoor-FAILED marker.
object OutdoorArea()
{
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea) && GetIsAreaInterior(oArea)) oArea = GetNextArea();
    if (!GetIsObjectValid(oArea)) ShowMark("outdoor-FAILED: the module has no outdoor area");
    return oArea;
}

// Noon, clear weather, and the camera looking due east from above the PC, snapped.
void TreeLight(object oPC)
{
    SetTime(12, 0, 0, 0);
    SetWeather(GetArea(oPC), WEATHER_CLEAR);
    AssignCommand(oPC, SetCameraFacing(0.0, 9.0, 78.0, CAMERA_TRANSITION_TYPE_SNAP));
}
