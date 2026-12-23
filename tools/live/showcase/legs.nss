//::///////////////////////////////////////////////
//:: legs -- every player body under the same keys, for leg recordings (/anim record): the PC stands in the middle of the
//:: module's first outdoor area, and a chat line "body <appearance row> <gender>" makes it that body there again.
//:: legs_nui.nss is the chat handler, legs.keys a human, a dwarf, a gnome and a halfling one after the other.
//:://////////////////////////////////////////////
#include "inc_perf"

const float LEGS_BEARING = 90.0;

void Ready(object oPC)
{
    SetTime(12, 0, 0, 0);
    AssignCommand(oPC, SetFacing(LEGS_BEARING));
    SetLocalLocation(GetModule(), "LEGS_START", GetLocation(oPC));
    SetEventScript(GetModule(), EVENT_SCRIPT_MODULE_ON_PLAYER_CHAT, "legs_nui");
    ShowMark("legs ready");
}

void Show(object oPC)
{
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea) && GetIsAreaInterior(oArea)) oArea = GetNextArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("outdoor-FAILED: the module has no outdoor area"); return; }
    vector vMid = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vMid, LEGS_BEARING)));
    ShowMark("jump " + GetName(oArea));
    DelayCommand(6.0, Ready(oPC));
}
