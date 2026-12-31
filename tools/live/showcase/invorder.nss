//::///////////////////////////////////////////////
//:: invorder -- the orders of the backpack sort, and stacks put together (tools/live/inventory_order_regression.sh). The PC's
//:: backpack is emptied and given part stacks of potions, gems, healing kits and arrows, armor, swords, and a ring worth more
//:: than any of them. Two kits have other tags and two stacks of arrows other properties, so neither pair is one item. Each
//:: item's stack is marked at the end.
//:://////////////////////////////////////////////

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

object Give(object oPC, string sRef, int nStack = 1, string sTag = "")
{
    object oItem = CreateItemOnObject(sRef, oPC, nStack, sTag);
    SetIdentified(oItem, TRUE);
    return oItem;
}

// A new stack goes into one with room, so all are made full and cut down after.
void Stack(object oPC, string sRef, int nFull, int nStack, string sTag = "", int bFire = FALSE)
{
    object oItem = Give(oPC, sRef, nFull, sTag);
    if (bFire) AddItemProperty(DURATION_TYPE_PERMANENT, ItemPropertyDamageBonus(IP_CONST_DAMAGETYPE_FIRE, IP_CONST_DAMAGEBONUS_1d6), oItem);
    DelayCommand(1.0, SetItemStackSize(oItem, nStack));
}

void Tell(object oPC)
{
    object oItem = GetFirstItemInInventory(oPC);
    while (GetIsObjectValid(oItem))
    {
        Mark("final " + GetResRef(oItem) + "=" + IntToString(GetItemStackSize(oItem)));
        oItem = GetNextItemInInventory(oPC);
    }
}

void Set(object oPC)
{
    Stack(oPC, "nw_it_mpotion001", 10, 4);
    Stack(oPC, "nw_it_gem001", 10, 6);
    Give(oPC, "nw_wswls001");
    Stack(oPC, "nw_it_mpotion001", 10, 5);
    Stack(oPC, "nw_it_medkit001", 10, 3, "CXSHOW_a");
    Give(oPC, "nw_aarcl001");
    Stack(oPC, "nw_it_gem001", 10, 2);
    Stack(oPC, "nw_wamar001", 99, 20);
    Stack(oPC, "nw_it_medkit001", 10, 4, "CXSHOW_b");
    Stack(oPC, "nw_wamar001", 99, 30, "", TRUE);
    Give(oPC, "nw_wswls001");
    Stack(oPC, "nw_it_mpotion001", 10, 3);
    Mark("dearest " + ObjectToString(Give(oPC, "nw_it_mring008")));
    DelayCommand(70.0, Tell(oPC));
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
