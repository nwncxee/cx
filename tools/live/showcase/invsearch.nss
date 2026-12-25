//::///////////////////////////////////////////////
//:: invsearch -- the inventory search in a chest of many pages (inc_take; tools/live/inventory_search_regression.sh). The
//:: chest is filled with rings before the PC opens it, and one item named CXSHOW Needle goes in after them, so it lies on
//:: the last page (35 cells each) of what was put there.
//:://////////////////////////////////////////////
#include "inc_take"

void Stuff(object oPC, int nTry)
{
    object oChest = GetNearestObjectByTag("CXSHOW_chest", oPC);
    if (!GetIsObjectValid(oChest))
    {
        if (nTry >= 120) { Mark("stuff-FAILED: no chest"); return; }
        DelayCommand(0.5, Stuff(oPC, nTry + 1));
        return;
    }
    int i;
    for (i = 0; i < 205; i++) CreateItemOnObject("nw_it_mring001", oChest, 1, "CXSHOW_fill");
    object oNeedle = CreateItemOnObject("nw_it_mring001", oChest, 1, "CXSHOW_needle");
    SetName(oNeedle, "CXSHOW Needle");
    SetIdentified(oNeedle, TRUE);
    Mark("stuffed chest=" + IntToString(Count(oChest)));
}

void main()
{
    object oPC = GetEnteringObject();
    if (!GetIsPC(oPC)) return;
    Arm(oPC, 0, 0);
    DelayCommand(0.5, Stuff(oPC, 0));
}
