//::///////////////////////////////////////////////
//:: inc_group -- the module of the group move showcases (invgroup; tools/live/inventory_group_regression.sh). The PC's
//:: backpack is emptied but for one magic bag, and a chest with items of several sizes stands 2 m ahead. The PC opens the
//:: chest 8, 24 and 44 s in; between those the keys open the bag, which closes the chest. Every change of what the chest,
//:: the bag and the backpack hold is marked with its tick.
//:://////////////////////////////////////////////

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

int Count(object oHolder)
{
    int n = 0;
    object oItem = GetFirstItemInInventory(oHolder);
    while (GetIsObjectValid(oItem)) { n++; oItem = GetNextItemInInventory(oHolder); }
    return n;
}

void Watch(object oPC, object oChest, object oBag, string sLast, int nTick)
{
    if (!GetIsObjectValid(oPC) || !GetIsObjectValid(oChest)) return;
    // A creature's inventory lists what its bags hold too, and the bag itself.
    int b = Count(oBag);
    string s = "chest=" + IntToString(Count(oChest)) + " bag=" + IntToString(b) + " pack=" + IntToString(Count(oPC) - b - 1);
    if (s != sLast) Mark("count t=" + GetStringRight("000" + IntToString(nTick), 4) + " " + s);
    if (nTick >= 320) { Mark("final " + s); return; }
    DelayCommand(0.25, Watch(oPC, oChest, oBag, s, nTick + 1));
}

void Put(object oChest, string sRef, int n)
{
    while (n-- > 0) CreateItemOnObject(sRef, oChest, 1, "CXSHOW_group");
}

object Chest(object oPC)
{
    object oArea = GetArea(oPC);
    float fFace = GetFacing(oPC);
    vector vAt = GetPosition(oPC) + AngleToVector(fFace) * 2.0;
    object oChest = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_chest1", Location(oArea, vAt, fFace + 180.0), FALSE, "CXSHOW_chest");
    if (!GetIsObjectValid(oChest)) { Mark("chest-FAILED: plc_chest1"); return oChest; }
    SetLocked(oChest, FALSE);
    // The blueprint's own scripts fill it with random treasure.
    SetEventScript(oChest, EVENT_SCRIPT_PLACEABLE_ON_OPEN, "");
    SetEventScript(oChest, EVENT_SCRIPT_PLACEABLE_ON_DEATH, "");
    Put(oChest, "nw_aarcl001", 2);
    Put(oChest, "nw_wswls001", 2);
    Put(oChest, "nw_it_mring001", 3);
    Put(oChest, "nw_ashsw001", 1);
    Put(oChest, "nw_it_mneck001", 2);
    return oChest;
}

void Open(object oPC, object oChest, int n)
{
    AssignCommand(oPC, ActionInteractObject(oChest));
    Mark("open " + IntToString(n) + " " + ObjectToString(oChest));
}

void Set(object oPC)
{
    object oBag = CreateItemOnObject("nw_it_contain001", oPC);
    object oChest = Chest(oPC);
    Mark("bag " + ObjectToString(oBag) + " chest " + ObjectToString(oChest));
    Watch(oPC, oChest, oBag, "", 0);
    DelayCommand(6.0, Open(oPC, oChest, 1));
    DelayCommand(22.0, Open(oPC, oChest, 2));
    DelayCommand(42.0, Open(oPC, oChest, 3));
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
