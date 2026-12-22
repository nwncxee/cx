//::///////////////////////////////////////////////
//:: storm -- the CX storm inside the CX sky engine: the PC stands where skyengine puts it, hidden, and the module
//:: sends the sky over cx_policy as a server would, a heavy storm by day and then by night with a bolt and a sheet in
//:: each, the stormplane and avernus looks each with a strike, and last a clear sky whose strike is heat lightning on
//:: the horizon. The explicit storm strikes on its own as well. No backdrop; the keys time the shots to the marks.
//:://////////////////////////////////////////////
#include "inc_perf"

// The sky lines in sJson (one JSON object, a key per line), sent the way a server sends them.
void Sky(object oPC, string sStep, string sJson)
{
    json jMsg = JsonObjectSet(JsonObject(), "cx_policy", JsonParse(sJson));
    int nToken = NuiCreate(oPC, jMsg, "cx_policy");
    NuiDestroy(oPC, nToken);
    ShowMark(sStep);
}

void Camera(object oPC, string sStep, float fDist, float fPitch)
{
    AssignCommand(oPC, SetCameraFacing(GetFacing(oPC), fDist, fPitch, CAMERA_TRANSITION_TYPE_SNAP));
    ShowMark(sStep);
}

// skyengine's choice: the first rural area, else the first outdoor one that is not forest, else the first outdoor one.
object OpenArea()
{
    object oFirst = OBJECT_INVALID;
    object oOpen = OBJECT_INVALID;
    object oArea = GetFirstArea();
    while (GetIsObjectValid(oArea))
    {
        if (!GetIsAreaInterior(oArea))
        {
            string sSet = GetTilesetResRef(oArea);
            if (sSet == "ttr01") return oArea;
            if (!GetIsObjectValid(oFirst)) oFirst = oArea;
            if (!GetIsObjectValid(oOpen) && sSet != "ttf01") oOpen = oArea;
        }
        oArea = GetNextArea();
    }
    if (GetIsObjectValid(oOpen)) return oOpen;
    return oFirst;
}

const string STORM_BOLT = "{\"sky.flash\":{\"kind\":\"bolt\",\"power\":1.5}}";
const string STORM_SHEET = "{\"sky.flash\":{\"kind\":\"sheet\",\"power\":1.5}}";
const string STORM_ANY = "{\"sky.flash\":{\"power\":1.5}}";

// SetTime forward runs every DelayCommand still waiting, so the night's steps are scheduled after it, from here.
void Night(object oPC)
{
    SetTime(23, 0, 0, 0);
    Sky(oPC, "night", "{\"sky.clock\":{\"hour\":23}}");
    Camera(oPC, "night-across", 9.0, 80.0);
    DelayCommand(3.0, Sky(oPC, "night-bolt", STORM_BOLT));
    DelayCommand(6.0, Sky(oPC, "night-sheet", STORM_SHEET));
    DelayCommand(9.0, Camera(oPC, "night-up", 1.0, 125.0));
    DelayCommand(11.0, Sky(oPC, "night-up-bolt", STORM_BOLT));
    DelayCommand(14.0, Camera(oPC, "looks-across", 9.0, 80.0));
    DelayCommand(14.0, Sky(oPC, "stormplane", "{\"sky.look\":\"stormplane\"}"));
    DelayCommand(17.0, Sky(oPC, "stormplane-strike", STORM_ANY));
    DelayCommand(20.0, Sky(oPC, "avernus", "{\"sky.look\":\"avernus\"}"));
    DelayCommand(23.0, Sky(oPC, "avernus-strike", STORM_ANY));
    // the cover takes some seconds to ease away; the hour again, since the harness sends the policy file a second time
    DelayCommand(26.0, Sky(oPC, "clear", "{\"sky.clock\":{\"hour\":23},\"sky.look\":\"default\",\"sky.scene\":{\"cover\":0,\"storm\":0}}"));
    DelayCommand(37.0, Sky(oPC, "clear-heat", STORM_ANY));
}

void Show(object oPC)
{
    object oArea = OpenArea();
    if (!GetIsObjectValid(oArea)) { ShowMark("meadow-FAILED: the module has no outdoor area"); return; }
    SetSkyBox(SKYBOX_GRASS_CLEAR, oArea);
    SetTime(14, 0, 0, 0);
    vector vAt = Vector(GetAreaSize(AREA_WIDTH, oArea) * 5.0, GetAreaSize(AREA_HEIGHT, oArea) * 5.0, 0.0);
    if (GetTilesetResRef(oArea) == "ttf01") vAt.x = 4.0;
    AssignCommand(oPC, JumpToLocation(Location(oArea, vAt, 225.0)));
    ApplyEffectToObject(DURATION_TYPE_PERMANENT, EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY), oPC);
    ShowMark("meadow " + GetName(oArea) + " " + GetTilesetResRef(oArea));
    DelayCommand(10.0, Camera(oPC, "day-across", 9.0, 80.0));
    DelayCommand(12.0, Sky(oPC, "day-bolt", STORM_BOLT));
    DelayCommand(15.0, Sky(oPC, "day-sheet", STORM_SHEET));
    DelayCommand(18.0, Camera(oPC, "day-up", 1.0, 125.0));
    DelayCommand(20.0, Sky(oPC, "day-up-bolt", STORM_BOLT));
    DelayCommand(23.0, Night(oPC));
}
