//::///////////////////////////////////////////////
//:: cutscene -- chat bubbles through a scripted cutscene: a stock creature faces the PC and speaks one line in normal
//:: play, two in cutscene mode (stock hides the HUD there and keeps the bubbles) and one after it ends. No backdrop.
//::///////////////////////////////////////////////
#include "inc_perf"

void Say(object oNpc, string sLine)
{
    AssignCommand(oNpc, SpeakString(sLine));
    ShowMark("say " + sLine);
}

void Mode(object oPC, int bOn)
{
    SetCutsceneMode(oPC, bOn);
    ShowMark("cutscene " + IntToString(bOn));
}

void Show(object oPC)
{
    object oNpc = PerfSpawn(oPC, "speaker", "nw_bandit001", 4.0, 0.0);
    if (!GetIsObjectValid(oNpc)) return;
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), 6.0, 75.0, CAMERA_TRANSITION_TYPE_SNAP));
    DelayCommand(6.0, Say(oNpc, "One: before the cutscene."));
    DelayCommand(18.0, Mode(oPC, TRUE));
    DelayCommand(20.0, Say(oNpc, "Two: in the cutscene."));
    DelayCommand(22.0, Say(oNpc, "Three: still in the cutscene."));
    DelayCommand(34.0, Mode(oPC, FALSE));
    DelayCommand(36.0, Say(oNpc, "Four: after the cutscene."));
}
