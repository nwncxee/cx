//::///////////////////////////////////////////////
//:: invgold -- gold from the CX inventory's gold button into an open chest (tools/live/inventory_gold_regression.sh).
//:: Standalone, as invchest: the PC's backpack is emptied and it is given 500 gold, an empty chest stands 2 m ahead, and
//:: 8 s in the PC opens it. Every change of the PC's purse and of the gold in the chest is marked, so the grade reads the
//:: server's own record of the transfer.
//:://////////////////////////////////////////////

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

int GoldIn(object oHolder)
{
    int n = 0;
    object oItem = GetFirstItemInInventory(oHolder);
    while (GetIsObjectValid(oItem))
    {
        if (GetBaseItemType(oItem) == BASE_ITEM_GOLD) n += GetItemStackSize(oItem);
        oItem = GetNextItemInInventory(oHolder);
    }
    return n;
}

void Watch(object oPC, object oChest, int nPurse, int nChest, int nTick)
{
    if (!GetIsObjectValid(oPC) || !GetIsObjectValid(oChest)) return;
    int p = GetGold(oPC), c = GoldIn(oChest);
    if (p != nPurse || c != nChest) Mark("gold t=" + GetStringRight("000" + IntToString(nTick), 4) + " purse=" + IntToString(p) + " chest=" + IntToString(c));
    if (nTick >= 240) return;
    DelayCommand(0.25, Watch(oPC, oChest, p, c, nTick + 1));
}

void Chest(object oPC)
{
    object oArea = GetArea(oPC);
    float fFace = GetFacing(oPC);
    vector vAt = GetPosition(oPC) + AngleToVector(fFace) * 2.0;
    object oChest = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_chest1", Location(oArea, vAt, fFace + 180.0), FALSE, "CXSHOW_chest");
    if (!GetIsObjectValid(oChest)) { Mark("chest-FAILED: plc_chest1"); return; }
    SetLocked(oChest, FALSE);
    Mark("chest " + ObjectToString(oChest));
}

void Open(object oPC)
{
    object oChest = GetNearestObjectByTag("CXSHOW_chest", oPC);
    int p = GetGold(oPC), c = GoldIn(oChest);
    Mark("before purse=" + IntToString(p) + " chest=" + IntToString(c));
    AssignCommand(oPC, ActionInteractObject(oChest));
    Mark("open " + ObjectToString(oChest));
    Watch(oPC, oChest, p, c, 0);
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
    GiveGoldToCreature(oPC, 500);
    Mark("enter " + GetName(oPC) + " in " + GetName(GetArea(oPC)));
    DelayCommand(2.0, Chest(oPC));
    DelayCommand(8.0, Open(oPC));
}

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
