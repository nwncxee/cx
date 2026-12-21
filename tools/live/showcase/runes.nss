//::///////////////////////////////////////////////
//:: runes -- graded-alpha placeables from CX-775: two runic circles, a runic pillar and a spell basin, dynamic as a
//:: server places them, around and ahead of the player, with the backdrop closed so the world shows. Needs their models, textures and placeables.2da rows in the
//:: run's override, which this repository does not carry; without them the rows draw nothing.
//:://////////////////////////////////////////////
#include "inc_show"

void Put(object oPC, string sKey, int nRow, float fAhead, float fSide)
{
    float fFace = GetFacing(oPC);
    vector vPC = GetPosition(oPC);
    vector vAt = Vector(vPC.x + cos(fFace) * fAhead + cos(fFace + 90.0) * fSide,
                        vPC.y + sin(fFace) * fAhead + sin(fFace + 90.0) * fSide, vPC.z);
    location lAt = Location(GetArea(oPC), vAt, fFace + 180.0);
    object oBase = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_chest1", lAt, FALSE, "CXSHOW_base");
    if (!GetIsObjectValid(oBase)) { ShowMark("spawn-FAILED: base for " + sKey); return; }
    json jApp = JsonObjectSet(JsonObjectSet(JsonObject(), "type", JsonString("dword")), "value", JsonInt(nRow));
    json j = JsonObjectSet(ObjectToJson(oBase), "Appearance", jApp);
    DestroyObject(oBase);
    object o = JsonToObject(j, lAt);
    if (!GetIsObjectValid(o)) { ShowMark("spawn-FAILED: " + sKey); return; }
    SetName(o, sKey);
    ShowMark("placed " + sKey + " row " + IntToString(nRow) + " " + ObjectToString(o));
}

void Show(object oPC)
{
    NuiDestroy(oPC, NuiFindWindow(oPC, "show_backdrop"));
    Put(oPC, "large-circle", 7894, 0.0, 0.0);
    Put(oPC, "small-circle", 7887, 2.5, 2.0);
    Put(oPC, "basin", 6220, 2.5, -2.0);
    Put(oPC, "pillar", 292, 4.0, 0.0);
}
