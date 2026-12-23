//::///////////////////////////////////////////////
//:: legs_nui -- the legs showcase's chat handler: "body <appearance row> <gender>" turns the speaker into that body, back
//:: at the start and facing the same way.
//:://////////////////////////////////////////////

void main()
{
    object oPC = GetPCChatSpeaker();
    string sLine = GetPCChatMessage();
    if (GetStringLeft(sLine, 5) != "body ") return;
    int nRow = StringToInt(GetSubString(sLine, 5, 9));
    int nGender = StringToInt(GetStringRight(sLine, 1));
    SetPCChatMessage("");
    SetGender(oPC, nGender);
    SetCreatureAppearanceType(oPC, nRow);
    AssignCommand(oPC, ClearAllActions(TRUE));
    AssignCommand(oPC, JumpToLocation(GetLocalLocation(GetModule(), "LEGS_START")));
    WriteTimestampedLogEntry("CXSHOW: body " + IntToString(nRow) + " " + IntToString(nGender));
}
