//::///////////////////////////////////////////////
//:: invhelm -- a helmet hidden when equipped, taken off while the CX inventory is open, for the CX inventory's hand checks
//:: (tools/live/inventory_helm_regression.sh). Standalone, as invchest: the PC's backpack and worn items are emptied and
//:: one hidden helmet is worn. Thirty seconds in the PC takes it off; the head slot's holder is logged before and after.
//:://////////////////////////////////////////////

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

void Head(object oPC, string sWhen)
{
    object oHead = GetItemInSlot(INVENTORY_SLOT_HEAD, oPC);
    Mark(sWhen + " head " + (GetIsObjectValid(oHead) ? GetTag(oHead) : "empty"));
}

void Wear(object oPC)
{
    object oHelm = CreateItemOnObject("nw_arhe001", oPC, 1, "CXSHOW_worn");
    SetIdentified(oHelm, TRUE);
    SetHiddenWhenEquipped(oHelm, TRUE);
    AssignCommand(oPC, ActionEquipItem(oHelm, INVENTORY_SLOT_HEAD));
    Mark(GetIsObjectValid(oHelm) ? "item CXSHOW_worn " + ObjectToString(oHelm) : "item-FAILED: nw_arhe001");
}

void TakeOff(object oPC)
{
    Head(oPC, "before");
    AssignCommand(oPC, ActionUnequipItem(GetItemInSlot(INVENTORY_SLOT_HEAD, oPC)));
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
    int i;
    for (i = 0; i < NUM_INVENTORY_SLOTS; i++)
        if (i != INVENTORY_SLOT_CARMOUR && i != INVENTORY_SLOT_CWEAPON_L && i != INVENTORY_SLOT_CWEAPON_R
            && i != INVENTORY_SLOT_CWEAPON_B) DestroyObject(GetItemInSlot(i, oPC));
    Mark("enter " + GetName(oPC) + " in " + GetName(GetArea(oPC)));
    DelayCommand(1.0, Wear(oPC));
    DelayCommand(30.0, TakeOff(oPC));
    DelayCommand(36.0, Head(oPC, "after"));
}

void main()
{
    object oPC = GetEnteringObject();
    if (!GetIsPC(oPC)) return;
    Arm(oPC, 0);
}
