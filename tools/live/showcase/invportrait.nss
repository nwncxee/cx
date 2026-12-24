//::///////////////////////////////////////////////
//:: invportrait -- a hurt henchman and one healing potion, for the CX inventory's portrait-drop test
//:: (tools/live/inventory_portrait_regression.sh). Standalone, with its own main, as invtarget: the PC's backpack is
//:: emptied and given one potion of cure light wounds, and an ogre joins as the henchman and is brought down to 5 hit
//:: points. The potion's holder and the henchman's hit points are logged twice: before the keys act and once they are done.
//::////////////////////////////////////////////////

const string POTION_TAG = "CXSHOW_potion";
const string FRIEND_TAG = "CXSHOW_friend";

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

void Give(object oPC)
{
    object oItem = CreateItemOnObject("nw_it_mpotion001", oPC, 1, POTION_TAG);
    SetIdentified(oItem, TRUE);
    Mark(GetIsObjectValid(oItem) ? "item " + ObjectToString(oItem) : "item-FAILED: nw_it_mpotion001");
}

void Befriend(object oPC)
{
    object oFriend = CreateObject(OBJECT_TYPE_CREATURE, "nw_ogre01", GetLocation(oPC), FALSE, FRIEND_TAG);
    if (!GetIsObjectValid(oFriend)) { Mark("friend-FAILED: nw_ogre01"); return; }
    AddHenchman(oPC, oFriend);
    SetEventScript(oFriend, EVENT_SCRIPT_CREATURE_ON_HEARTBEAT, "");
    SetEventScript(oFriend, EVENT_SCRIPT_CREATURE_ON_DAMAGED, "");
    ApplyEffectToObject(DURATION_TYPE_INSTANT, EffectDamage(GetCurrentHitPoints(oFriend) - 5), oFriend);
    Mark("friend " + ObjectToString(oFriend) + (GetMaster(oFriend) == oPC ? " joined" : " did not join"));
}

void Report(object oPC, string sWhen)
{
    object oFriend = GetHenchman(oPC);
    Mark(sWhen + " friend hp " + IntToString(GetCurrentHitPoints(oFriend)) + " of " + IntToString(GetMaxHitPoints(oFriend)));
    Mark(sWhen + " potion " + (GetIsObjectValid(GetItemPossessedBy(oPC, POTION_TAG)) ? "held" : "gone"));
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
    DelayCommand(1.0, Give(oPC));
    DelayCommand(2.0, Befriend(oPC));
    DelayCommand(12.0, Report(oPC, "before"));
    DelayCommand(45.0, Report(oPC, "after"));
}

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
