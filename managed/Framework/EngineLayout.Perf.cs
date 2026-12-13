namespace CX.Framework;

/// <summary>Engine struct field offsets and vtable slots used by the Rust engine performance
/// acceleration services (Tier 1 &amp; Tier 2), measured on both Linux and Windows builds.</summary>
public static unsafe partial class EngineLayout
{
    // ---- C2DA ----
    public static readonly int TwoDaColumns = Field<int>("C2DA", "columns");
    public static readonly int TwoDaArrayData = Field<IntPtr>("C2DA", "arrayData");
    public static readonly int TwoDaRowLabel = Field<IntPtr>("C2DA", "rowLabel");
    public static readonly int TwoDaColumnLabel = Field<IntPtr>("C2DA", "columnLabel");
    public static readonly int TwoDaDefaultValuePtr = Field<IntPtr>("C2DA", "defaultValuePtr");
    public static readonly int TwoDaDefaultValueLen = Field<uint>("C2DA", "defaultValueLen");
    public static readonly int TwoDaLoaded = Field<int>("C2DA", "loaded");

    // ---- CExoResMan / CExoKeyTable / CExoEncapsulatedFile / CExoFile ----
    public static readonly int ResManKeyTables = Field<IntPtr>("CExoResMan", "keyTables");
    public static readonly int ResManKeyTableCount = Field<int>("CExoResMan", "keyTableCount");
    public static readonly int ResManLogMissing = Field<byte>("CExoResMan", "logMissing");
    public static readonly int ResManOverrides = Field<IntPtr>("CExoResMan", "overrides");
    public static readonly int ResManOverridesElemCount = Field<ulong>("CExoResManOverrides", "elemCount");
    public static readonly int KeyTableDisabled = Field<int>("CExoKeyTable", "disabled");
    public static readonly int KeyTableEntryCount = Field<uint>("CExoKeyTable", "entryCount");
    public static readonly int KeyTableEntries = Field<IntPtr>("CExoKeyTable", "entries");
    public static readonly int KeyTableId = Field<uint>("CExoKeyTable", "tableId");
    public static readonly int KeyEntryStride = Field("CKeyTableEntry", "stride");
    public static readonly int EncapFileSize = Field<uint>("CExoEncapsulatedFile", "fileSize");
    public static readonly int EncapFileObj = Field<IntPtr>("CExoEncapsulatedFile", "fileObj");
    public static readonly int EncapFileLoaded = Field<int>("CExoEncapsulatedFile", "loaded");
    public static readonly int EncapHeaderLoaded = Field<int>("CExoEncapsulatedFile", "headerLoaded");
    public static readonly int EncapHeader = Field<IntPtr>("CExoEncapsulatedFile", "header");
    public static readonly int EncapHeaderEntryCount = Field<uint>("EncapsulatedHeader", "entryCount");
    public static readonly int ExoFileInternal = Field<IntPtr>("CExoFile", "internal");
    public static readonly int ExoFileInternalMode = Field<int>("CExoFileInternal", "mode");
    public static readonly int ExoFileInternalResolvedName = Field<byte>("CExoFileInternal", "resolvedName", count: 16);

    // ---- Client AI leaves ----
    public static readonly int CreatureLookAtSlots = Field<uint>("CNWCCreature", "lookAtSlots", count: 4);
    public static readonly int ObjDialogTarget = Field<uint>("CNWCObject", "dialogTarget");
    public static readonly int ObjTalkFlagA = Field<int>("CNWCObject", "talkFlagA");
    public static readonly int ObjTalkFlagB = Field<int>("CNWCObject", "talkFlagB");
    public static readonly int StatsIsDm = Field<int>("CNWCCreatureStats", "isDm");
    public static readonly int StatsDmVisible = Field<int>("CNWCCreatureStats", "dmVisible");
    public static readonly int GameObjAsNWCCreatureSlot = Field("CGameObject", "vtbl.AsNWCCreature", Expect.VtblSlot, sig: "CNWCCreature()");
    public static readonly int PlayerAsNWCDmSlot = Field("CNWCPlayer", "vtbl.AsNWCDungeonMaster", Expect.VtblSlot, sig: "IntPtr()");
    public static readonly int InternalPauseState = Field<byte>("CClientExoAppInternal", "pauseState");

    // ---- CTlkTable / STR_RES / CGameObjectArray / CResGFF ----
    public static readonly int TlkFileMale = Field<IntPtr>("CTlkTable", "fileMale");
    public static readonly int TlkFileFemale = Field<IntPtr>("CTlkTable", "fileFemale");
    public static readonly int TlkFileAltMale = Field<IntPtr>("CTlkTable", "fileAltMale");
    public static readonly int TlkFileAltFemale = Field<IntPtr>("CTlkTable", "fileAltFemale");
    public static readonly int TlkCurrentGender = Field<byte>("CTlkTable", "currentGender");
    public static readonly int StrResText = Field<byte>("STR_RES", "text", count: 16);
    public static readonly int StrResSoundResRef = Field<byte>("STR_RES", "soundResRef", count: 17);
    public static readonly int StrResSoundLength = Field<float>("STR_RES", "soundLength");
    public static readonly int GameObjArrayBuckets = Field<IntPtr>("CGameObjectArray", "buckets");
    public static readonly int GameObjArraySize = Field<uint>("CGameObjectArray", "arraySize");
    public static readonly int GameObjArrayAllocatedBuckets = Field<uint>("CGameObjectArray", "allocatedBuckets");
    public static readonly int GffHeader = Field<IntPtr>("CResGFF", "header");
    public static readonly int GffStructs = Field<IntPtr>("CResGFF", "structs");
    public static readonly int GffFields = Field<IntPtr>("CResGFF", "fields");
    public static readonly int GffLabels = Field<IntPtr>("CResGFF", "labels");
    public static readonly int GffFieldIndices = Field<IntPtr>("CResGFF", "fieldIndices");
    public static readonly int GffReadOnly = Field<int>("CResGFF", "readOnly");

    // ---- CNWTileSurfaceMesh & CNWTileSurfaceMeshAABBNode ----
    public static readonly int WalkMeshNumVertices = Field<int>("CNWTileSurfaceMesh", "NumVertices");
    public static readonly int WalkMeshNumTriangles = Field<int>("CNWTileSurfaceMesh", "NumTriangles");
    public static readonly int WalkMeshTriangles = Field<IntPtr>("CNWTileSurfaceMesh", "Triangles");
    public static readonly int WalkMeshTriangleMaterials = Field<IntPtr>("CNWTileSurfaceMesh", "TriangleMaterials");
    public static readonly int WalkMeshTriangleDistances = Field<IntPtr>("CNWTileSurfaceMesh", "TriangleDistances");
    public static readonly int WalkMeshTriangleNormals = Field<IntPtr>("CNWTileSurfaceMesh", "TriangleNormals");
    public static readonly int WalkMeshVertices = Field<IntPtr>("CNWTileSurfaceMesh", "Vertices");
    public static readonly int WalkMeshNumDeniedVertices = Field<int>("CNWTileSurfaceMesh", "NumDeniedVertices");
    public static readonly int WalkMeshDeniedVertices = Field<IntPtr>("CNWTileSurfaceMesh", "DeniedVertices");
    public static readonly int WalkMeshNumDeniedTriangles = Field<int>("CNWTileSurfaceMesh", "NumDeniedTriangles");
    public static readonly int WalkMeshDeniedTriangles = Field<IntPtr>("CNWTileSurfaceMesh", "DeniedTriangles");
    public static readonly int WalkMeshDeniedTriangleMaterials = Field<IntPtr>("CNWTileSurfaceMesh", "DeniedTriangleMaterials");
    public static readonly int WalkMeshDeniedTriangleDistances = Field<IntPtr>("CNWTileSurfaceMesh", "DeniedTriangleDistances");
    public static readonly int WalkMeshDeniedTriangleNormals = Field<IntPtr>("CNWTileSurfaceMesh", "DeniedTriangleNormals");
    public static readonly int WalkMeshAabbTree = Field<IntPtr>("CNWTileSurfaceMesh", "AabbTree");
    public static readonly int WalkAabbBMin = Field<System.Numerics.Vector3>("CNWTileSurfaceMeshAABBNode", "BMin");
    public static readonly int WalkAabbBMax = Field<System.Numerics.Vector3>("CNWTileSurfaceMeshAABBNode", "BMax");
    public static readonly int WalkAabbLeafFace = Field<int>("CNWTileSurfaceMeshAABBNode", "LeafFace");
    public static readonly int WalkAabbLeafList = Field<int>("CNWTileSurfaceMeshAABBNode", "LeafList");
    public static readonly int WalkAabbSplitPlaneBits = Field<int>("CNWTileSurfaceMeshAABBNode", "SplitPlaneBits");
    public static readonly int WalkAabbLeft = Field<IntPtr>("CNWTileSurfaceMeshAABBNode", "Left");
    public static readonly int WalkAabbRight = Field<IntPtr>("CNWTileSurfaceMeshAABBNode", "Right");

    // ---- CNetLayerInternal & CGuiInGamePopUpBubble ----
    public static readonly int NetInternalCrcTable = Field<uint>("CNetLayerInternal", "crcTable", count: 256);
    public static readonly int TextBubbleWidth = Field<float>("CGuiTextBubble", "width");
    public static readonly int TextBubbleHeight = Field<float>("CGuiTextBubble", "height");
    public static readonly int BubbleAnchorZ = Field<float>("CGuiInGamePopUpBubble", "anchorZ");
}
