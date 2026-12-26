//:: examine -- the examine windows: two longswords that share some properties, a creature, a placeable and the first
//:: sword once more, each examined by the player at a known second after the area is reached. Last, the item panel is
//:: disabled and the server examines the second sword for the player, which still opens it.
const string SWORD_A = "CXEXAMINE_A";
const string SWORD_B = "CXEXAMINE_B";

void Look(object oPC, object oWhat, string sWhat)
{
    AssignCommand(oPC, ClearAllActions());
    AssignCommand(oPC, ActionExamine(oWhat));
    WriteTimestampedLogEntry("CXSHOW: examine " + sWhat + (GetIsObjectValid(oWhat) ? "" : "-FAILED"));
}

// On the ground: the client fills an item panel only for an item it was sent.
object Sword(location lAt, string sTag, string sName, int nAttack, int nFire)
{
    object oSword = CreateObject(OBJECT_TYPE_ITEM, "nw_wswls001", lAt, FALSE, sTag);
    SetName(oSword, sName);
    SetDescription(oSword, "A plain blade with a <c\xff\x64\x01>red</c> gem in its pommel.\n\nThe second paragraph is long enough to wrap inside the window, and it ends here.");
    AddItemProperty(DURATION_TYPE_PERMANENT, ItemPropertyAttackBonus(nAttack), oSword);
    AddItemProperty(DURATION_TYPE_PERMANENT, ItemPropertyDamageBonus(IP_CONST_DAMAGETYPE_FIRE, nFire), oSword);
    SetIdentified(oSword, TRUE);
    return oSword;
}

void Show(object oPC)
{
    object oArea = GetArea(oPC);
    vector v = GetPosition(oPC);
    object oA = Sword(Location(oArea, v + Vector(0.5, 0.5, 0.0), 0.0), SWORD_A, "Ember", 1, IP_CONST_DAMAGEBONUS_1d6);
    object oB = Sword(Location(oArea, v + Vector(0.5, -0.5, 0.0), 0.0), SWORD_B, "Greater Ember", 3, IP_CONST_DAMAGEBONUS_2d6);
    AddItemProperty(DURATION_TYPE_PERMANENT, ItemPropertyKeen(), oB);
    object oMan = CreateObject(OBJECT_TYPE_CREATURE, "nw_innkeeper", Location(oArea, v + Vector(2.0, 1.0, 0.0), 180.0));
    object oChest = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_chest1", Location(oArea, v + Vector(2.0, -1.0, 0.0), 180.0));
    // A cut-out picture, white under its transparent part.
    SetPortraitResRef(oChest, "po_plc_dschest_");
    DelayCommand(4.0, Look(oPC, oA, "sword a"));
    DelayCommand(8.0, Look(oPC, oB, "sword b"));
    DelayCommand(24.0, Look(oPC, oMan, "creature"));
    DelayCommand(28.0, Look(oPC, oChest, "placeable"));
    DelayCommand(32.0, Look(oPC, oA, "sword a again"));
    DelayCommand(42.0, SetGuiPanelDisabled(oPC, GUI_PANEL_EXAMINE_ITEM, TRUE));
    DelayCommand(42.5, Look(oPC, oB, "sword b over a disabled panel"));
}

void Arm(object oPC, int nTries)
{
    if (GetIsObjectValid(GetArea(oPC))) { WriteTimestampedLogEntry("CXSHOW: enter " + GetName(oPC)); Show(oPC); return; }
    if (nTries > 0) DelayCommand(0.5, Arm(oPC, nTries - 1));
}

void main()
{
    object oPC = GetEnteringObject();
    if (GetIsPC(oPC)) Arm(oPC, 120);
}
