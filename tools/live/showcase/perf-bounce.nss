//:: perf-bounce -- the PC and eight creatures filling the view among an inn's lamps, standing still: what light.bounce
//:: costs for each of their pixels. Run it with --cfg light.bounce=0 and with the strength to be measured.
#include "inc_perf"

void Close(object oPC)
{
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), 1.0, 85.0, CAMERA_TRANSITION_TYPE_SNAP));
}

void Show(object oPC)
{
    int i;
    for (i = 0; i < 8; i++)
        PerfSpawn(oPC, "c" + IntToString(i), "nw_elfmerc001", 0.9 + IntToFloat(i / 4) * 0.8, (IntToFloat(i % 4) - 1.5) * 0.7);
    DelayCommand(3.0, Close(oPC));
    DelayCommand(8.0, Close(oPC));
}
