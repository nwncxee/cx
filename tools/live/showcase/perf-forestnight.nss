//::///////////////////////////////////////////////
//:: perf-forest -- a forest of base-game trees for the CX-775 foliage cost (CX775-7): the PC jumps to the module's
//:: first outdoor area, noon, clear weather, the camera snapped to look east into 120 trees whose leaves blend for
//:: their soft alpha, as vanilla draws them: dense enough that the leaves, not the present, bound the frame (thirty
//:: trees left the GPU mostly idle on 2026-11-28). Markers are "CXSHOW:" lines.
//:://////////////////////////////////////////////
#include "inc_tree"
// scratch: night variant with lamps spread through the forest

// placeables.2da rows: "new:Tree" t01..t91, ta1 (Large), the large willow w01 and the large birch b01
const string FOREST_ROWS = "[552,555,558,561,564,567,570,573,576,579,582,549,537]";

int ForestRow(int n)
{
    json jRows = JsonParse(FOREST_ROWS);
    return JsonGetInt(JsonArrayGet(jRows, n % JsonGetLength(jRows)));
}

void Settle(object oPC)
{
    vector vPC = GetPosition(oPC);
    int nTree = 0;
    int nRow; int nCol;
    for (nRow = 0; nRow < 12; nRow++)
        for (nCol = 0; nCol < 10; nCol++)
        {
            float fAhead = 5.0 + 3.0 * IntToFloat(nRow);
            float fSide = -15.0 + 3.0 * IntToFloat(nCol) + IntToFloat(nRow % 2) * 1.5;
            PutTree(GetArea(oPC), ForestRow(nTree), Vector(vPC.x + fAhead, vPC.y + fSide, vPC.z), IntToFloat(nTree * 37 % 360));
            nTree++;
        }
    TreeLight(oPC);
    SetTime(0, 0, 0, 0);
    int nL;
    for (nL = 0; nL < 40; nL++)
    {
        float fA = 6.0 + 4.0 * IntToFloat(nL / 5);
        float fS = -12.0 + 6.0 * IntToFloat(nL % 5);
        object oL = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_invisobj", Location(GetArea(oPC), Vector(vPC.x + fA, vPC.y + fS, vPC.z + 2.0), 0.0));
        ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(nL % 2 == 0 ? VFX_DUR_LIGHT_YELLOW_20 : VFX_DUR_LIGHT_ORANGE_15), oL);
    }
    // from above, as a player looks over a forest area: the crowns, not the trunks, fill the screen
    AssignCommand(oPC, SetCameraFacing(0.0, 20.0, 50.0, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark("forest of " + IntToString(nTree) + " in " + GetName(GetArea(oPC)));
}

void Show(object oPC)
{
    object oArea = OutdoorArea();
    if (!GetIsObjectValid(oArea)) return;
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0 - 15.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 0.0)));
    ShowMark("jump " + GetName(oArea));
    DelayCommand(8.0, Settle(oPC));
}