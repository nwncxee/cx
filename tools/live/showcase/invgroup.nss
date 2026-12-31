//::///////////////////////////////////////////////
//:: invgroup -- a chest's page moved into a bag and back with its layout kept (inc_group;
//:: tools/live/inventory_group_regression.sh).
//:://////////////////////////////////////////////
#include "inc_group"

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 0);
}
