using System;

namespace CX.Framework;

/// <summary>The rows of <see cref="EngineLayout"/> the CX area map reads: area name and map pins, tile
/// exploration and orientation, map-icon resrefs, the stock area-map panel handle, and party-member map
/// positions and labels.</summary>
public static unsafe partial class EngineLayout
{
    // Measured on Linux (nwmain-linux) and Windows (nwmain.exe) for build 8193.37-17 (managed/Framework/Builds/8193.37-17.tsv).
    // CNWCArea, CNWTile, CNWTileData, and CGuiInGame match identically across both OSes.
    // CNWCMapPin derives from CNWCObject and carries its standard -0x20 MSVC shift. CPanelPartyMember carries
    // -0x10 inside its embedded CCustomCreaturePortrait (name/hp) and -0x08 after CGuiStatusBar (master/area/pos).

    // ---- CNWCArea ----
    /// <summary>CNWCArea -&gt; localized area display name (<c>CExoString</c>), populated by <c>CNWCArea::LoadArea</c>
    /// (Linux @0x70e010, Windows rva 0x7dba70) and read by <c>CNWCModule::GetAreaNameFromId</c>.</summary>
    public static readonly int AreaName = Field<CX.Engine.ExoStringRec>("CNWCArea", "name");
    /// <summary>CNWCArea -&gt; <c>CExoArrayList&lt;CNWCMapPin*&gt;</c> data pointer and count, read by
    /// <c>CPanelAreaMap::RefreshDisplay</c> on both builds.</summary>
    public static readonly int AreaMapPins = Field<IntPtr>("CNWCArea", "mapPins");
    /// <inheritdoc cref="AreaMapPins"/>
    public static readonly int AreaMapPinCount = Field<int>("CNWCArea", "mapPinCount");

    // ---- CNWTile / CNWTileData ----
    /// <summary>CNWTile -&gt; tile orientation 0..3 (quarter-turns CCW), read by <c>CNWTile::RotateRealToCanonical</c>
    /// and <c>CPanelAreaMap::RefreshDisplay</c> on both builds.</summary>
    public static readonly int TileOrientation = Field<int>("CNWTile", "orientation");
    /// <summary>CNWTile -&gt; non-zero when this tile is explored by the player, read by
    /// <c>CPanelAreaMap::RefreshDisplay</c> on both builds.</summary>
    public static readonly int TileExplored = Field<int>("CNWTile", "explored", Expect.Byte01);
    /// <summary>CNWTile -&gt; <c>CNWTileData*</c>, returned by <c>CNWCTile::GetTileData</c> on both builds.</summary>
    public static readonly int TileData = Field<CX.Engine.CNWTileData>("CNWTile", "tileData");
    /// <summary>CNWTileData -&gt; 16-byte NUL-padded <c>CResRef</c> of the tile's minimap icon texture, read by
    /// <c>CNWTileData::GetMapIcon</c> (Linux @0x633620, Windows rva 0x2c5e80).</summary>
    public static readonly int TileDataMapIcon = Field<byte>("CNWTileData", "mapIcon", count: 16);

    // ---- CNWCMapPin ----
    /// <summary>The <c>CNWCObject</c> base subobject of a <c>CNWCMapPin</c> (carries <c>ObjId</c> and <c>ObjPosition</c>).</summary>
    public static readonly int MapPinAsObject = Field<CX.Engine.CNWCObject>("CNWCMapPin", "asObject", embedded: true);
    /// <summary>CNWCMapPin -&gt; non-zero when this pin is visible/enabled (<c>m_bEnabled</c>).</summary>
    public static readonly int MapPinEnabled = Field<int>("CNWCMapPin", "enabled", Expect.Byte01);
    /// <summary>CNWCMapPin -&gt; pin text note (<c>CExoString</c>), edited by <c>HandlePinTextPanelClose</c>.</summary>
    public static readonly int MapPinNote = Field<CX.Engine.ExoStringRec>("CNWCMapPin", "note");
    /// <summary>CNWCMapPin -&gt; server-assigned pin ID (<c>uint</c>, matches wire <c>pinId</c>).</summary>
    public static readonly int MapPinId = Field<uint>("CNWCMapPin", "id");
    /// <summary>CNWCMapPin -&gt; non-zero for player-created pins, zero for module/server area pins.</summary>
    public static readonly int MapPinIsPlayer = Field<int>("CNWCMapPin", "isPlayer", Expect.Byte01);

    // ---- CGuiInGame ----
    /// <summary>CGuiInGame -&gt; stock <c>CPanelAreaMap*</c> (nullable until vanilla opens it), read by
    /// <c>CGuiInGame::ToggleMap</c> and <c>DisableGuiPanel</c> on both builds.</summary>
    public static readonly int GuiInGameAreaMap = Field<CX.Engine.CGuiPanel>("CGuiInGame", "areaMap");

    // ---- CPanelPartyMember ----
    /// <summary>CPanelPartyMember -&gt; embedded portrait's full creature name (<c>CExoString</c>), written by
    /// <c>SetCreatureData</c> and read by the portrait tooltip and <c>CGuiCreatureMapPin</c>.</summary>
    public static readonly int PartyMemberName = Field<CX.Engine.ExoStringRec>("CPanelPartyMember", "name");
    /// <summary>CPanelPartyMember -&gt; embedded portrait's current and maximum hit points (<c>int</c>).</summary>
    public static readonly int PartyMemberHp = Field<int>("CPanelPartyMember", "hp");
    /// <inheritdoc cref="PartyMemberHp"/>
    public static readonly int PartyMemberMaxHp = Field<int>("CPanelPartyMember", "maxHp");
    /// <summary>CPanelPartyMember -&gt; associate master object id (<c>0x7f000000</c> for non-associates), read by
    /// <c>CPanelPartyMember::GetMapPinControl</c> to distinguish own associates (green) from party members (red).</summary>
    public static readonly int PartyMemberMasterId = Field<uint>("CPanelPartyMember", "masterId");
    /// <summary>CPanelPartyMember -&gt; associate type (<c>int</c>), 0 for a party member who is nobody's associate. Written with
    /// the master by <c>CPanelPartyBar::SetMemberMaster</c>; <c>CGuiInvbox::HandleDropAsSource</c> (Linux nm @0x690990, Windows
    /// rva 0x8813d0) tests both before it uses a potion dropped on the member's portrait.</summary>
    public static readonly int PartyMemberAssociateType = Field<int>("CPanelPartyMember", "associateType");
    /// <summary>CPanelPartyMember -&gt; area object id the party member currently occupies, updated by
    /// <c>HandleServerToPlayerParty</c> and compared in <c>CPanelAreaMap::Update</c>.</summary>
    public static readonly int PartyMemberAreaId = Field<uint>("CPanelPartyMember", "areaId");
    /// <summary>CPanelPartyMember -&gt; world position (<c>Vector3</c>) synced from the server even beyond
    /// client perception distance, read by <c>CPanelAreaMap::Update</c>.</summary>
    public static readonly int PartyMemberPos = Field<System.Numerics.Vector3>("CPanelPartyMember", "pos");

    // ---- CCustomCreaturePortrait ----
    /// <summary>CCustomCreaturePortrait -&gt; object id of the creature it shows, the target
    /// <c>CGuiInvbox::HandleDropAsSource</c> (Linux nm @0x690990, Windows rva 0x8813d0) sends for a potion dropped on it.</summary>
    public static readonly int PortraitCreatureId = Field<uint>("CCustomCreaturePortrait", "creatureId");
    /// <summary>CCustomCreaturePortrait -&gt; the <c>CPanelPartyMember*</c> it is embedded in, null for the player's own portrait
    /// on the party bar. Read by the same drop handler on both builds.</summary>
    public static readonly int PortraitMemberPanel = Field<CX.Engine.CPanelPartyMember>("CCustomCreaturePortrait", "memberPanel");
}
