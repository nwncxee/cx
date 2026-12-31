//::///////////////////////////////////////////////
//:: dlgstore -- two merchants whose conversation a store must end, as it does in the stock client.
//:: The first opens the store from the merchant's own line, so the store arrives between the line and its
//:: replies. The second opens it while the replies are up. The conversation (dlgstore.py) runs this same
//:: script as that line's action and as its abort script. "busy=0" is the merchant free for the next customer.
//:://////////////////////////////////////////////

const string DLG = "cxshop";
const string AT_ONCE = "CXSHOW_LINE";   // opens the store from its line
const string LATER = "CXSHOW_LATE";     // the timeline opens the store

void Mark(string sStep)
{
    WriteTimestampedLogEntry("CXSHOW: " + sStep);
}

void Open(object oNpc, object oPC)
{
    object oStore = CreateObject(OBJECT_TYPE_STORE, "nw_storgenral001", GetLocation(oNpc), FALSE, GetTag(oNpc) + "_STORE");
    if (!GetIsObjectValid(oStore)) { Mark("store-FAILED: nw_storgenral001"); return; }
    OpenStore(oStore, oPC);
    Mark("store " + GetTag(oNpc));
}

void Talk(object oPC, string sTag)
{
    vector v = GetPosition(oPC);
    object oNpc = CreateObject(OBJECT_TYPE_CREATURE, "nw_innkeeper", Location(GetArea(oPC), Vector(v.x + 2.0, v.y, v.z), 180.0), FALSE, sTag);
    if (!GetIsObjectValid(oNpc)) { Mark("talk-FAILED: nw_innkeeper"); return; }
    AssignCommand(oNpc, ActionStartConversation(oPC, DLG, FALSE, FALSE));
}

void Busy(string sTag)
{
    Mark("busy=" + IntToString(IsInConversation(GetObjectByTag(sTag))) + " " + sTag);
}

void Clear(string sTag)
{
    DestroyObject(GetObjectByTag(sTag + "_STORE"));
    DestroyObject(GetObjectByTag(sTag));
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
    Mark("enter " + GetName(oPC) + " in " + GetName(GetArea(oPC)));
    DelayCommand(10.0, Talk(oPC, AT_ONCE));
    DelayCommand(18.0, Busy(AT_ONCE));
    DelayCommand(19.0, Clear(AT_ONCE));
    DelayCommand(22.0, Talk(oPC, LATER));
    DelayCommand(29.0, Busy(LATER));
    DelayCommand(30.0, Open(GetObjectByTag(LATER), oPC));
    DelayCommand(38.0, Busy(LATER));
    DelayCommand(39.0, Mark("done"));
}

void main()
{
    object oPC = GetPCSpeaker();
    if (GetIsObjectValid(oPC))
    {
        if (GetLocalInt(OBJECT_SELF, "said")) { Mark("aborted " + GetTag(OBJECT_SELF)); return; }
        SetLocalInt(OBJECT_SELF, "said", TRUE);
        Mark("line " + GetTag(OBJECT_SELF));
        if (GetTag(OBJECT_SELF) == AT_ONCE) Open(OBJECT_SELF, oPC);
        return;
    }
    oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
