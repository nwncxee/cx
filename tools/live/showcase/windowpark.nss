//::///////////////////////////////////////////////
//:: windowpark -- does a window the server hid stay hidden, and where does it come back?
//:: A server keeps a built window by giving it no height below the screen's edge, and shows it again later without
//:: sending it again. Window A is shown, parked, then shown again after B opened over its place.
//:: Shots: a-shown (A alone), b-parked (nothing), c-back (A again, beside or under B).
//:://////////////////////////////////////////////
#include "inc_show"

const float PARK_DROP = 100000.0;

int OpenMovable(object oPC, string sId, json jRect)
{
    json jRoot = NuiCol(JsonArrayInsert(JsonArray(), NuiLabel(JsonString(sId), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE))));
    json jWin = NuiWindow(jRoot, JsonString(sId), NuiBind("geometry"),
                          JsonBool(FALSE), JsonBool(FALSE), JsonBool(TRUE), JsonBool(FALSE), JsonBool(TRUE));
    int nToken = NuiCreate(oPC, jWin, sId);
    NuiSetBind(oPC, nToken, "geometry", jRect);
    ShowMark("open " + sId + " token " + IntToString(nToken));
    return nToken;
}

void Place(object oPC, int nToken, string sStep, json jRect)
{
    NuiSetBind(oPC, nToken, "geometry", jRect);
    ShowMark(sStep);
}

void OpenOver(object oPC)
{
    OpenMovable(oPC, "show_b", NuiRect(300.0, 200.0, 400.0, 250.0));
}

void Run(object oPC)
{
    int nA = OpenMovable(oPC, "show_a", NuiRect(100.0, 100.0, 400.0, 250.0));
    DelayCommand(6.0, Place(oPC, nA, "park show_a", NuiRect(100.0, 100.0 + PARK_DROP, 400.0, 0.0)));
    DelayCommand(12.0, OpenOver(oPC));
    DelayCommand(14.0, Place(oPC, nA, "show show_a", NuiRect(100.0, 100.0, 400.0, 250.0)));
}

// A second after the backdrop: windows opened in the same frame as it draw under it.
void Show(object oPC)
{
    DelayCommand(1.0, Run(oPC));
}
