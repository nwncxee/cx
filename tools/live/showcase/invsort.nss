//::///////////////////////////////////////////////
//:: invsort -- the backpack sort (tools/live/inventory_sort_regression.sh). The PC's backpack is emptied and given items of
//:: several kinds and sizes, with a ring after each that is taken away again so that holes are left. Every change of how many
//:: items it holds is marked with its tick.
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

void Watch(object oPC, int nLast, int nTick)
{
    if (!GetIsObjectValid(oPC)) return;
    int n = Count(oPC);
    if (n != nLast) Mark("count t=" + GetStringRight("000" + IntToString(nTick), 4) + " pack=" + IntToString(n));
    if (nTick >= 280) { Mark("final pack=" + IntToString(n)); return; }
    DelayCommand(0.25, Watch(oPC, n, nTick + 1));
}

void Give(object oPC, string sRef)
{
    SetIdentified(CreateItemOnObject(sRef, oPC, 1, "CXSHOW_sort"), TRUE);
    DestroyObject(CreateItemOnObject("nw_it_mring001", oPC, 1, "CXSHOW_hole"), 1.0);
}

void Set(object oPC)
{
    int i;
    for (i = 0; i < 4; i++)
    {
        Give(oPC, "nw_it_mpotion001");
        Give(oPC, "nw_wswls001");
        Give(oPC, "nw_it_mneck001");
        Give(oPC, "nw_aarcl001");
        Give(oPC, "nw_it_gem001");
        Give(oPC, "nw_ashsw001");
    }
    DelayCommand(3.0, Watch(oPC, -1, 0));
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
