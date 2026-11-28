//::///////////////////////////////////////////////
//:: perf-forest -- a forest of base-game trees for the CX-775 foliage cost (CX775-7): the PC jumps to the module's
//:: first outdoor area, noon, clear weather, the camera snapped to look east into thirty trees whose leaves blend for
//:: their soft alpha, as vanilla draws them. Markers are "CXSHOW:" lines.
//:://////////////////////////////////////////////
#include "inc_tree"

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
    for (nRow = 0; nRow < 5; nRow++)
        for (nCol = 0; nCol < 6; nCol++)
        {
            float fAhead = 7.0 + 4.5 * IntToFloat(nRow);
            float fSide = -11.0 + 4.4 * IntToFloat(nCol) + IntToFloat(nRow % 2) * 2.2;
            PutTree(GetArea(oPC), ForestRow(nTree), Vector(vPC.x + fAhead, vPC.y + fSide, vPC.z), IntToFloat(nTree * 37 % 360));
            nTree++;
        }
    TreeLight(oPC);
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
