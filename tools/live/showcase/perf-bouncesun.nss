//:: perf-bouncesun -- perf-bounce in the module's first outdoor area at noon: the sun's share of light.bounce.
#include "inc_perf"

void Close(object oPC)
{
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), 1.0, 85.0, CAMERA_TRANSITION_TYPE_SNAP));
}

void Crowd(object oPC)
{
    int i;
    SetTime(12, 0, 0, 0);
    SetWeather(GetArea(oPC), WEATHER_CLEAR);
    for (i = 0; i < 8; i++)
        PerfSpawn(oPC, "c" + IntToString(i), "nw_elfmerc001", 0.9 + IntToFloat(i / 4) * 0.8, (IntToFloat(i % 4) - 1.5) * 0.7);
    DelayCommand(1.0, Close(oPC));
    DelayCommand(4.0, Close(oPC));
}

void Show(object oPC)
{
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea) && GetIsAreaInterior(oArea)) oArea = GetNextArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("outdoor-FAILED: the module has no outdoor area"); return; }
    vector vMid = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    AssignCommand(oPC, JumpToLocation(Location(oArea, vMid, 0.0)));
    ShowMark("jump " + GetName(oArea));
    DelayCommand(8.0, Crowd(oPC));
}
