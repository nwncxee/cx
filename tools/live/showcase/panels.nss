//::///////////////////////////////////////////////
//:: panels -- the server's panel switches (SetGuiPanelDisabled) against the CX windows that replace stock
//:: panels. Ten seconds in, the area map and the spellbook are disabled; twelve seconds later they are enabled
//:: again. The keys take a shot in each state and try to open the spellbook and the map in the disabled one.
//:: Logs "CXSHOW: panels disabled" and "CXSHOW: panels enabled".
//:://////////////////////////////////////////////
#include "inc_show"

void PanelsSet(object oPC, int bDisabled, string sMark)
{
    SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, bDisabled);
    SetGuiPanelDisabled(oPC, GUI_PANEL_SPELLBOOK, bDisabled);
    ShowMark(sMark);
}

void Show(object oPC)
{
    NuiDestroy(oPC, NuiFindWindow(oPC, "show_backdrop"));
    SetTime(12, 0, 0, 0);
    DelayCommand(10.0, PanelsSet(oPC, TRUE, "panels disabled"));
    DelayCommand(22.0, PanelsSet(oPC, FALSE, "panels enabled"));
    ShowMark("panels ready");
}
