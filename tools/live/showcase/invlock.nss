//::///////////////////////////////////////////////
//:: invlock -- locked items of the CX inventory (tools/live/inventory_lock_regression.sh). The PC's backpack is emptied and
//:: given a sword, an armor, a helmet and a potion, which the player locks in their places. The script then drops the sword
//:: and picks it up, takes items away and gives identical ones, and does so with the sword over and over. Last a store opens,
//:: and what the PC still has and their gold are marked every second.
//:://////////////////////////////////////////////

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

object Find(object oPC, string sTag)
{
    object oItem = GetFirstItemInInventory(oPC);
    while (GetIsObjectValid(oItem))
    {
        if (GetTag(oItem) == sTag) return oItem;
        oItem = GetNextItemInInventory(oPC);
    }
    return OBJECT_INVALID;
}

void Give(object oPC, string sRef, string sTag)
{
    object oItem = CreateItemOnObject(sRef, oPC, 1, sTag);
    SetIdentified(oItem, TRUE);
    if (sTag == "CXSHOW_sword") SetName(oItem, "Old Faithful");
    Mark("give " + sTag + " " + ObjectToString(oItem));
}

void GiveSword(object oPC) { Give(oPC, "nw_wswls001", "CXSHOW_sword"); }
void GiveArmor(object oPC) { Give(oPC, "nw_aarcl001", "CXSHOW_armor"); }
void GiveHelm(object oPC) { Give(oPC, "nw_arhe001", "CXSHOW_helm"); }
void GivePotion(object oPC) { Give(oPC, "nw_it_mpotion001", "CXSHOW_potion"); }

void Take(object oPC, string sTag)
{
    object oItem = Find(oPC, sTag);
    Mark("take " + sTag + " " + ObjectToString(oItem));
    DestroyObject(oItem);
}

void TakeAll(object oPC)
{
    Take(oPC, "CXSHOW_sword");
    Take(oPC, "CXSHOW_armor");
    Take(oPC, "CXSHOW_helm");
    Take(oPC, "CXSHOW_potion");
}

void Down(object oPC)
{
    object oItem = Find(oPC, "CXSHOW_sword");
    Mark("drop " + ObjectToString(oItem));
    AssignCommand(oPC, ActionPutDownItem(oItem));
}

void Up(object oPC)
{
    object oItem = GetNearestObjectByTag("CXSHOW_sword", oPC);
    Mark("pick up " + ObjectToString(oItem));
    AssignCommand(oPC, ActionPickUpItem(oItem));
}

void OpenTheStore(object oPC)
{
    object oStore = CreateObject(OBJECT_TYPE_STORE, "nw_storgenral001", GetLocation(oPC), FALSE, "CXSHOW_store");
    if (!GetIsObjectValid(oStore)) { Mark("store-FAILED: nw_storgenral001"); return; }
    OpenStore(oStore, oPC);
    Mark("store open " + ObjectToString(oStore));
}

void Watch(object oPC, int nLeft)
{
    if (!GetIsObjectValid(oPC) || nLeft == 0) return;
    Mark("has sword=" + IntToString(GetIsObjectValid(Find(oPC, "CXSHOW_sword"))) + " armor=" + IntToString(GetIsObjectValid(Find(oPC, "CXSHOW_armor")))
         + " helm=" + IntToString(GetIsObjectValid(Find(oPC, "CXSHOW_helm"))) + " potion=" + IntToString(GetIsObjectValid(Find(oPC, "CXSHOW_potion")))
         + " gold=" + IntToString(GetGold(oPC)));
    DelayCommand(1.0, Watch(oPC, nLeft - 1));
}

void Plan(object oPC)
{
    GiveSword(oPC); GiveArmor(oPC); GiveHelm(oPC); GivePotion(oPC);
    // The same sword, dropped and picked up.
    DelayCommand(40.0, Down(oPC));
    DelayCommand(46.0, Up(oPC));
    // Another one like it.
    DelayCommand(54.0, Take(oPC, "CXSHOW_sword"));
    DelayCommand(57.0, GiveSword(oPC));
    // All four, given back in another order.
    DelayCommand(63.0, TakeAll(oPC));
    DelayCommand(68.0, GivePotion(oPC));
    DelayCommand(68.2, GiveHelm(oPC));
    DelayCommand(68.4, GiveArmor(oPC));
    DelayCommand(68.6, GiveSword(oPC));
    // The armor alone, while the player looks at page II.
    DelayCommand(74.0, Take(oPC, "CXSHOW_armor"));
    DelayCommand(77.0, GiveArmor(oPC));
    // The sword over and over.
    int i;
    for (i = 0; i < 6; i++)
    {
        DelayCommand(84.0 + 2.0 * i, Take(oPC, "CXSHOW_sword"));
        DelayCommand(85.0 + 2.0 * i, GiveSword(oPC));
    }
    DelayCommand(100.0, OpenTheStore(oPC));
    DelayCommand(100.0, Watch(oPC, 60));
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
    Mark("enter in " + GetName(GetArea(oPC)));
    DelayCommand(2.0, Plan(oPC));
}

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
