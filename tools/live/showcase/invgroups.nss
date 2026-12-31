//::///////////////////////////////////////////////
//:: invgroups -- a player's own group of items in the CX inventory (tools/live/inventory_item_groups_regression.sh). The PC's
//:: backpack is emptied and given a potion, a sword and a gem with "Mending" in their names, one name colored whole and one
//:: colored in the middle of the word, among other items. The three are marked with their ids.
//:://////////////////////////////////////////////
#include "x3_inc_string"

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

object Give(object oPC, string sRef, string sName = "")
{
    object oItem = CreateItemOnObject(sRef, oPC);
    SetIdentified(oItem, TRUE);
    if (sName != "")
    {
        SetName(oItem, sName);
        Mark("mending " + ObjectToString(oItem));
    }
    return oItem;
}

void Set(object oPC)
{
    Give(oPC, "nw_it_mpotion004");
    Give(oPC, "nw_it_mpotion001", StringToRGBString("Elixir of Mending", STRING_COLOR_GREEN));
    Give(oPC, "nw_wswls001");
    Give(oPC, "nw_wswss001", "Mending Blade");
    Give(oPC, "nw_aarcl001");
    Give(oPC, "nw_it_gem001", "Men" + StringToRGBString("ding", STRING_COLOR_RED) + " Stone");
    Give(oPC, "nw_it_medkit001");
}

void Arm(object oPC, int nTry)
{
    if (!GetIsObjectValid(oPC)) return;
    if (!GetIsObjectValid(GetArea(oPC)))
    {
        if (nTry >= 120) { Mark("arm-FAILED: the PC never landed in an area"); return; }
        DelayCommand(0.5, Arm(oPC, nTry + 1));
        return;
    }
    SetImmortal(oPC, TRUE);
    object oItem = GetFirstItemInInventory(oPC);
    while (GetIsObjectValid(oItem))
    {
        DestroyObject(oItem);
        oItem = GetNextItemInInventory(oPC);
    }
    Mark("enter " + GetName(oPC) + " in " + GetName(GetArea(oPC)));
    DelayCommand(2.0, Set(oPC));
}

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
