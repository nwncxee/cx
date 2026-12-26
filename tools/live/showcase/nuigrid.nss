//::///////////////////////////////////////////////
//:: nuigrid -- a character creator's parts in one stock window: 24 still views of the player's head, two dice to
//:: drag onto a slot, a button that captures a key, and a text field with one long line that wraps
//:: The settings are nuigrid.policy's. Page two (+30 s) turns the first eight views to other heads, page one comes
//:: back 1.5 s later, so a picture finished late for page two must not show on page one.
//:://////////////////////////////////////////////
#include "inc_show"

const int COLS = 8;
const int ROWS = 3;
const float CELL = 80.0;

json Cell(string sKey)
{
    return NuiId(NuiHeight(NuiWidth(NuiImage(JsonString("@model:" + sKey), JsonInt(NUI_ASPECT_STRETCH),
        JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE)), CELL), CELL), "cell_" + sKey);
}

json Tile(string sId, string sLabel)
{
    return NuiId(NuiHeight(NuiWidth(NuiButton(JsonString(sLabel)), 130.0), 48.0), sId);
}

json Grid(int nPage)
{
    json jCol = JsonArray();
    int nRow, nCell;
    for (nRow = 0; nRow < ROWS; nRow++)
    {
        json jRow = JsonArray();
        for (nCell = 0; nCell < COLS; nCell++)
        {
            string sKey = (nPage == 2 && nRow == 0 ? "p" : "h") + IntToString(nRow * COLS + nCell);
            jRow = JsonArrayInsert(jRow, Cell(sKey));
        }
        jCol = JsonArrayInsert(jCol, NuiRow(jRow));
    }
    return NuiCol(jCol);
}

void Page(object oPC, int nToken, int nPage)
{
    NuiSetGroupLayout(oPC, nToken, "grid", Grid(nPage));
    ShowMark("page " + IntToString(nPage));
}

void Show(object oPC)
{
    json jTiles = JsonArray();
    jTiles = JsonArrayInsert(jTiles, Tile("die_0", "die 18"));
    jTiles = JsonArrayInsert(jTiles, Tile("die_1", "die 12"));
    jTiles = JsonArrayInsert(jTiles, Tile("slot_0", "Strength"));
    jTiles = JsonArrayInsert(jTiles, Tile("cap", "Press a key"));
    json jText = NuiId(NuiHeight(NuiWidth(NuiTextEdit(JsonString("Write here"), NuiBind("text"), 2000, TRUE), 660.0), 130.0), "txt");
    json jCol = JsonArray();
    jCol = JsonArrayInsert(jCol, NuiId(NuiHeight(NuiWidth(NuiGroup(Grid(1), FALSE, NUI_SCROLLBARS_NONE), 720.0), 290.0), "grid"));
    jCol = JsonArrayInsert(jCol, NuiHeight(NuiRow(jTiles), 60.0));
    jCol = JsonArrayInsert(jCol, jText);
    json jWin = NuiWindow(NuiCol(jCol), JsonString("Grid"), NuiRect(40.0, 40.0, 760.0, 580.0),
        JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(TRUE));
    int nToken = ShowRegister(oPC, jWin, "nuigrid");
    NuiSetBind(oPC, nToken, "text", JsonString("The tide took the lamp first, then the oar, and by the time the harbour bell rang there was nothing left of the skiff but a rope and a very wet cat that nobody in Westgate would admit to owning, though it answered to three different names. Averyveryverylongwordwithoutasinglespaceinitthatmustbreaksomewherebecausethefieldisnarrowerthanthewordisandnobodywantsascrollbar end."));
    DelayCommand(30.0, Page(oPC, nToken, 2));
    DelayCommand(31.5, Page(oPC, nToken, 1));
}
