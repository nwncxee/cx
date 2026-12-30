using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// Every engine-memory constant the extender reads -- struct field offsets and vtable slots -- in one table,
/// keyed by (os, build); <see cref="SymbolMap"/> answers where a FUNCTION is. Code declares, data measures: a
/// row names a class, a field and a probe, and the running build's file gives its value per OS
/// (<see cref="ClientBuilds"/>, <c>Framework/Builds/*.tsv</c>); see <c>docs/update-day.md</c> for update procedures.
/// </summary>
public static unsafe partial class EngineLayout
{
    // "Measured identical", "differs" and "Windows never looked" (a `-`) are facts about a build, so they
    // live with it; the last is the migration's completion counter. Every row resolves once at static init
    // and reads afterwards as a plain field, because Alloy reads these in the frame loop. They are declared
    // HERE rather than beside their readers so that the count is honest: a per-file static initializer runs
    // on first touch, and a count that depends on what the player has done is not a count.

    /// <summary>What every row registers into, in its own type so it exists before the first row of any
    /// part: C# leaves the order in which partial files run their field initializers unspecified.</summary>
    private static class Registry
    {
        /// <summary>Every declared row.</summary>
        internal static readonly List<Row> Rows = new();
        /// <summary>The client image: a row asks <see cref="ClientBuilds"/> for its value, which reads the build key off this.</summary>
        internal static readonly IntPtr Base = NativeLibrary.GetMainProgramHandle();
    }

    // ================= the table =================
    // Each row names the engine class it belongs to: the key the Ghidra extractor pairs rows on.

    /// <summary>CNWCObject + 0x0c: object type byte -- 5 creature, 6 item, 9 placeable, 0xa door.</summary>
    public static readonly int ObjType = Field<byte>("CNWCObject", "type");
    /// <summary>CNWCObject -&gt; its object id (uint). Every sender passes <c>obj+8</c> as the OID on both builds
    /// (<c>PerformDefaultActionOnCreature</c>'s Attack / Dialog / UseObject sends, <c>HandleLMouseDown</c>'s
    /// stack-slot <c>+8</c> read).</summary>
    public static readonly int ObjId = Field<uint>("CNWCObject", "id");
    /// <summary>CNWCCreature: "the feedback plate is currently shown for me", set at the top of
    /// ShowFeedbackBubbleText (Linux disasm @0x71a81e, Windows @0x80b240).</summary>
    public static readonly int CreaturePlated = Field<int>("CNWCCreature", "plated", Expect.Byte01);
    /// <summary>CNWCCreature -&gt; CNWCCreatureStats* (Windows via <c>ShowFeedbackBubbleText</c>
    /// @0x80b240, docs/windows-symbols.md).</summary>
    public static readonly int CreatureStats = Field<CX.Engine.CNWCCreatureStats>("CNWCCreature", "stats");
    /// <summary>CNWCCreatureStats first / last name <c>char*</c> + length pairs: <c>GetFullName</c> (Linux nm 0x74db80, Windows
    /// rva 0x7f3f00) reads them the same on both builds; the +0x40/+0x48 override (SetName, a disguise) is not these.</summary>
    public static readonly int StatsFirstName = Field<IntPtr>("CNWCCreatureStats", "firstName");
    public static readonly int StatsFirstNameLen = Field<uint>("CNWCCreatureStats", "firstNameLen");
    public static readonly int StatsLastName = Field<IntPtr>("CNWCCreatureStats", "lastName");
    public static readonly int StatsLastNameLen = Field<uint>("CNWCCreatureStats", "lastNameLen");
    /// <summary>CNWCPlaceable, same flag (Linux disasm @0x7ea8b8, Windows @0x871b60).</summary>
    public static readonly int PlaceablePlated = Field<int>("CNWCPlaceable", "plated", Expect.Byte01);
    /// <summary>Virtual slot of <c>GetPortrait(unsigned char)</c> on CNWCObject -- MSVC orders the table
    /// differently, so this is a vtable index, not a field.</summary>
    public static readonly int GetPortraitSlot = Field("CNWCObject", "vtbl.GetPortrait", Expect.VtblSlot, sig: "sret(byte size)");

    // ---- vtable slots Alloy calls through (#433) ----
    // Every one is -8 on Windows and for one reason: Itanium gives a virtual destructor TWO slots
    // (complete + deleting), MSVC gives it one, so everything declared after it shifts by a pointer.
    // Measured, not assumed -- tools/abi/vtable-slots.py prints both tables side by side.

    /// <summary>CAurTexture::AsCAurTextureBasic().</summary>
    public static readonly int TexAsBasicSlot = Field("CAurTexture", "vtbl.AsCAurTextureBasic", Expect.VtblSlot, sig: "CAurTextureBasic()");
    /// <summary>CAurTexture::GetReferencedTexture() -- the indirection every tid read goes through first.</summary>
    public static readonly int TexReferencedSlot = Field("CAurTexture", "vtbl.GetReferencedTexture", Expect.VtblSlot, sig: "CAurTexture()");
    /// <summary>CAurBehavior::AsBehaviorCameraFollow() -- the camera-follow type filter.</summary>
    public static readonly int BehaviorAsFollowSlot = Field("CAurBehavior", "vtbl.AsBehaviorCameraFollow", Expect.VtblSlot, sig: "CAurBehaviorCameraFollow()");


    // ================= Alloy: the Scene walk (#436, batch 1 of #429 section 2) =================
    // Measured 2026-09-11 with tools/ghidra/FieldDump.java over both programs in $GHIDRA_PROJECT/nwn-linux.rep,
    // diffed by tools/ghidra/field-diff.py (.scratch/436). A row is Same/Diverges only where a paired
    // function, a constructor block or a class-wide segment measured at both ends says so; where the class
    // had no validated pair, the row is Unresolved, which is the honest answer and not a failure.
    // Every value here is decompiler evidence -- a CANDIDATE until a runtime probe says otherwise.

    // ---- Scene (identical 0x0..0x1e0: 32 offsets paired over 38 functions, no conflict) ----
    /// <summary>Scene -&gt; <c>CExoArrayList&lt;Gob*&gt;</c>, EVERY gob in the scene: items at +0x130, count at
    /// +0x138. <c>Scene::ChildAdd</c> @0x461d50 appends here and <c>ManageSceneBSP</c> @0x47fa80 iterates
    /// <c>0..*(Scene+0x138)</c> over it three separate times. This is the authoritative membership list --
    /// <c>gobbucket</c> @0x19abbf0 is only the VISIBLE slice and is rebuilt every frame.</summary>
    public static readonly int SceneGobs = Field<IntPtr>("Scene", "gobs");
    /// <inheritdoc cref="SceneGobs"/>
    public static readonly int SceneGobCount = Field<int>("Scene", "gobCount");
    /// <summary>Scene -&gt; BSPNode* root (the static-geometry BSP). Linux-verified in ManageSceneBSP.</summary>
    public static readonly int SceneBspRoot = Field<IntPtr>("Scene", "bspRoot");

    /// <summary>The fog block <c>Scene::DoFog</c> @0x45f1b0 pushes into <c>GLRender::m_fog</c>: enable,
    /// start, end, and the colour <c>Scene::SetFogColor(Vector&amp;)</c> @0x45e220 writes -- also the colour
    /// <c>PartTriMesh::Mat</c> @0x450960 paints a scene-tinted gob in.</summary>
    public static readonly int SceneFogEnable = Field<int>("Scene", "fogEnable");
    /// <inheritdoc cref="SceneFogEnable"/>
    public static readonly int SceneFogStart = Field<float>("Scene", "fogStart");
    /// <inheritdoc cref="SceneFogEnable"/>
    public static readonly int SceneFogEnd = Field<float>("Scene", "fogEnd");
    /// <inheritdoc cref="SceneFogEnable"/>
    public static readonly int SceneFogColor = Field<System.Numerics.Vector3>("Scene", "fogColor");

    /// <summary>Scene -&gt; LightManager* (<c>Scene::RenderSinglePass</c> @0x46e5f0 calls
    /// <c>GetShadowLights(*(this + 0x158))</c>).</summary>
    public static readonly int SceneLightManager = Field<CX.Engine.LightManager>("Scene", "lightManager");
    /// <summary>Scene -&gt; its <c>SafePointer&lt;WindManager&gt;</c>, the slot beside
    /// <see cref="SceneLightManager"/>. <c>Scene::GetWindVector</c> @0x460c60 is one line over it, and that
    /// one line is where both builds were measured.</summary>
    public static readonly int SceneWindManager = Field<IntPtr>("Scene", "windManager");

    // ---- Gob (identical 0x0..0x4b8: 28 offsets paired over 50 functions, no conflict) ----
    /// <summary>Gob -&gt; node pointer, and the same field the fade owner is read through. MUST be non-null
    /// before appending to the gobbucket: the sort comparator <c>FUN_0055e070</c> blindly derefs
    /// <c>*(gob+0x68)+0x8e</c> (the render path null-checks it, the sort does not).</summary>
    public static readonly int GobNode = Field<CX.Engine.Model>("Gob", "node");
    /// <summary>Gob -&gt; Part* part-tree root. <c>ProcessGob</c>/<c>AddPartsTreeToDrawBuckets</c> walk it;
    /// guard non-null so a geometry-less gob is skipped, not dereferenced.</summary>
    public static readonly int GobPartTree = Field<CX.Engine.Part>("Gob", "partTree");
    /// <summary>Gob -&gt; world position (float x@+0xa8, y@+0xac, z@+0xb0).</summary>
    public static readonly int GobPosition = Field<System.Numerics.Vector3>("Gob", "position");
    /// <summary>Gob -&gt; world orientation, the engine's <c>(w, x, y, z)</c>. <c>Gob::GetOrientation</c>
    /// (Linux @0x4446a0, Windows rva 0x48520) is a plain 16-byte read of exactly this on both builds, and its
    /// <c>Gob::GetPosition</c> neighbour reads the paired <see cref="GobPosition"/>, which brackets it.</summary>
    public static readonly int GobRot = Field<CX.Engine.Quat>("Gob", "rot");
    /// <summary>Gob fields that change how a part shades, all read by <c>PartTriMesh::Mat</c> @0x450960
    /// except the env override, which <c>PartTriMesh::Draw</c> @0x4513d0 reads to reroute the whole draw to
    /// <c>RenderEnvironmentMapped</c>. The two flags ARM a modulation; the values beside them are the
    /// modulation, and <c>gob+0xfc</c> is the colour whose 12 bytes end exactly where the alpha begins.</summary>
    public static readonly int GobColourMul = Field<short>("Gob", "colourMul");
    /// <inheritdoc cref="GobColourMul"/>
    public static readonly int GobSelfIllum = Field<short>("Gob", "selfIllum");
    /// <inheritdoc cref="GobColourMul"/>
    public static readonly int GobColour = Field<System.Numerics.Vector3>("Gob", "colour");
    /// <inheritdoc cref="GobColourMul"/>
    public static readonly int GobAlpha = Field<float>("Gob", "alpha");
    /// <inheritdoc cref="GobColourMul"/>
    public static readonly int GobFadeAlpha = Field<float>("Gob", "fadeAlpha");
    /// <inheritdoc cref="GobColourMul"/>
    public static readonly int GobEmissive = Field<System.Numerics.Vector3>("Gob", "emissive");
    /// <summary>Gob -&gt; the <c>TileData*</c> of the tile it IS, or null for every other gob.
    /// <c>ProcessStaticObject</c> @0x5619e0 stores the tile here (and the gob back at <c>tile+0x40</c>);
    /// <c>Gob::Gob</c> @0x540a00 zeroes it and only tile code ever writes it, so a non-null field is a
    /// positive "this gob is tileset geometry, not an object".</summary>
    public static readonly int GobTileData = Field<CX.Engine.TileData>("Gob", "tileData");

    // ---- MdlNode and its subclasses ----
    /// <summary>MdlNode -&gt; the node name (<c>char[]</c>) <c>FindPart</c> @0x43c5b0 strcasecmp-s through
    /// <see cref="PartNodeLink"/>. Forensics only.</summary>
    public static readonly int MdlNodeName = Field<byte>("MdlNode", "name");
    /// <summary>Model -&gt; its root <c>MdlNode*</c>, which the live parse check walks to compare CX's
    /// own tree with the engine's. <c>MaxTree::InternalDestructor</c> @0x43a7c0 is the whole function
    /// (<c>mov rax,[this+0x50]; test; jmp [rax]</c>); Windows measured the same way on
    /// <c>?InternalDestructor@MaxTree@@QEAAXXZ</c> rva 0x91be0, which reads <c>[rcx+0x50]</c>.</summary>
    public static readonly int MdlParseModelRoot = Field<CX.Engine.MdlNode>("Model", "root");

    /// <summary>The node's class-kind bit set, a dword: every <c>MdlNode::AsMdlNode*</c> cast is one
    /// <c>(kind &amp; bits) == bits</c> test on it, and the bits run past the low byte (a trigger is 0x421).
    /// Same offset on both builds, same masks.</summary>
    public static readonly int MdlNodeKind = Field<uint>("MdlNode", "kind");
    /// <summary><see cref="MdlNodeKind"/>'s mask AND its expected value -- both bits must be set.</summary>
    public const int MdlNodeKindTriMesh = 0x21;
    /// <summary>MdlNode -&gt; its <c>NewController</c> array (data +0x78, count +0x80, stride
    /// <see cref="NewControllerStride"/>). <c>MdlNode::InternalControl</c> @0x4990c0 is the loop, byte-for-byte
    /// the same on both builds.</summary>
    public static readonly int MdlNodeControllers = Field<IntPtr>("MdlNode", "controllers");
    /// <inheritdoc cref="MdlNodeControllers"/>
    public static readonly int MdlNodeControllerCount = Field<int>("MdlNode", "controllerCount");
    /// <summary>A NewController record is 0xc bytes: int target-field id (the raw Part byte offset the
    /// controller writes, e.g. <see cref="LightRange"/>) at +0, short key count at +4
    /// (<c>AddGenericControllerSingle</c> @0x4486f0 hard-codes 1 for a plain <c>radius</c>/<c>color</c> line).</summary>
    public const int NewControllerStride = 0xc;
    /// <inheritdoc cref="NewControllerStride"/>
    public static readonly int NewControllerKeyCount = Field<short>("NewController", "keyCount");
    /// <summary>Where a controller's keys sit in its node's float pool (<see cref="MdlNodeControllerData"/>):
    /// the key times from float index +6, the values from +8, and at +0xa the value's width (1 float, 3 vector,
    /// 4 quaternion as x, y, z, w) with 0x10 set on Bezier keys. <c>GetKeyIndexAndAlpha</c>,
    /// <c>GetVectorValue</c> and <c>GetQuaternionValue</c> read all four the same way on both builds.</summary>
    public static readonly int NewControllerTimeKey = Field<ushort>("NewController", "timeKey");
    /// <inheritdoc cref="NewControllerTimeKey"/>
    public static readonly int NewControllerValueKey = Field<ushort>("NewController", "valueKey");
    /// <inheritdoc cref="NewControllerTimeKey"/>
    public static readonly int NewControllerFormat = Field<byte>("NewController", "format");
    /// <summary>MdlNode -&gt; the float pool its controllers' key times and values index into
    /// (<see cref="NewControllerTimeKey"/>); the same three getters read it at +0x88 on both builds.</summary>
    public static readonly int MdlNodeControllerData = Field<IntPtr>("MdlNode", "controllerData");
    /// <summary>MdlNode -&gt; its child nodes (items +0x68, count +0x70). <c>CreateInstanceTreeR</c>
    /// (Linux @0x43c6b0, Windows rva 0x8dab0) sizes the Part's child array from the count and instances each
    /// entry, and <c>AnimateHierarchy</c> (Linux @0x499990, Windows rva 0x4fe90) pairs over the same two
    /// fields -- identical offsets on both builds.</summary>
    public static readonly int MdlNodeChildren = Field<IntPtr>("MdlNode", "children");
    /// <inheritdoc cref="MdlNodeChildren"/>
    public static readonly int MdlNodeChildCount = Field<int>("MdlNode", "childCount");
    /// <summary>The MDL node NUMBER, and the one key an animation is paired to a model by.
    /// <c>CreateInstanceTreeR</c> ends with <c>part+0x30 = node+0x34</c> and
    /// <c>AnimateHierarchy</c> walks the animation's node tree beside the part tree matching exactly that
    /// pair, scanning the animation's siblings from <c>i % n</c> and wrapping once.</summary>
    public static readonly int MdlNodeId = Field<int>("MdlNode", "nodeId");

    /// <summary>MdlNodeTriMesh -&gt; how many vertices its pools hold.</summary>
    public static readonly int MdlVertexCount = Field<ushort>("MdlNodeTriMesh", "vertexCount");

    // ---- Part (identical 0x0..0x58) ----
    /// <summary>The part's own LOCAL transform, which the engine's animation step writes and every
    /// bone solve composes: <c>Vector</c> position at +0x10, <c>Quaternion</c> orientation at +0x1c stored
    /// (w,x,y,z). <c>Part::GetWorld</c> and <c>Part::GetLocal</c> touch the same eight offsets on both
    /// builds -- the compilers only order them differently, which is why the strict pairing dropped them.</summary>
    public static readonly int PartPos = Field<System.Numerics.Vector3>("Part", "pos");
    /// <inheritdoc cref="PartPos"/>
    public static readonly int PartRot = Field<CX.Engine.Quat>("Part", "rot");
    /// <summary>Part -&gt; child array (items +0x38, count +0x40). Written by
    /// <c>CreateInstanceTreeR</c> @0x43c6b0 and freed by <c>Part::~Part</c> @0x437720.</summary>
    public static readonly int PartChildren = Field<IntPtr>("Part", "children");
    /// <inheritdoc cref="PartChildren"/>
    public static readonly int PartChildCount = Field<int>("Part", "childCount");
    /// <summary>The parent back-pointer <c>SkinPose</c> walks UP as well as down.</summary>
    public static readonly int PartParent = Field<CX.Engine.Part>("Part", "parent");

    // ---- PartLight (own block from 0x64 runs +0x4; 0x64/0x68/0x6c paired, the rest is that segment) ----
    /// <summary>The MDL light node's <c>radius</c> controller (Ghidra <c>MdlNodeLight::InternalParseField</c>
    /// @0x44baf0). Directionals (sun/moon) carry ~100000 and points ~10, so it is also the discriminator.</summary>
    public static readonly int LightRange = Field<float>("PartLight", "range");
    /// <summary>Engine shadow-caster flag.</summary>
    public static readonly int LightCastShadows = Field<int>("PartLight", "castShadows");
    /// <summary>Light kind: 0 = point/directional, and a discriminant that must be zero for the walk.</summary>
    public static readonly int LightKind = Field<int>("PartLight", "kind");
    /// <summary>World position, and the direction <c>BSPCreateStaticProjections</c> bakes against.</summary>
    public static readonly int LightDir = Field<System.Numerics.Vector3>("PartLight", "pos");

    // ---- LightManager (identical 0x0..0xc0) ----
    /// <summary><c>LightManager::ControlLightsFade</c> @0x4c2050: +0xa0 is the area AMBIENT PartLight*,
    /// +0x98 the area DIFFUSE (the sun/moon) -- the two it pushes with index -1.</summary>
    public static readonly int LmAreaDiffuse = Field<CX.Engine.PartLight>("LightManager", "areaDiffuse");

    // ---- Camera (Gob base region delta 0; own block 0x4c4..0x4e4 +0x4, then +0x8) ----
    /// <summary>Camera position and orientation, measured on Camera's own accessors: Linux carries two
    /// overloads of each and Windows folds each pair into one function that reads the same offsets. NOT Gob's
    /// position and orientation, which sit 8 bytes lower.</summary>
    public static readonly int CamPos = Field<System.Numerics.Vector3>("Camera", "pos");
    /// <inheritdoc cref="CamPos"/>
    public static readonly int CamRot = Field<CX.Engine.Quat>("Camera", "rot");
    /// <summary>Camera::GetViewAngle @0x434b10.</summary>
    public static readonly int CamViewAngle = Field<float>("Camera", "viewAngle");
    /// <summary>Camera::GetClipDist @0x4aa700 -- near and far.</summary>
    public static readonly int CamNear = Field<float>("Camera", "near");
    /// <inheritdoc cref="CamNear"/>
    public static readonly int CamFar = Field<float>("Camera", "far");
    /// <summary>Camera::SetViewPort @0x4a38a0 -- width and height, inside Camera's +0x4 segment.</summary>
    public static readonly int CamViewW = Field<float>("Camera", "viewW");
    /// <inheritdoc cref="CamViewW"/>
    public static readonly int CamViewH = Field<float>("Camera", "viewH");
    /// <summary>Every camera field <c>Camera::GetCanKeyholeDissolve</c> @0x4a6f70 reads -- the enable
    /// byte, the aperture plane at +0x4..+0x10 and the height cut at +0x14 -- as one 24-byte span.
    /// <c>Camera::RenderScene</c> @0x4a7920 is their only writer, every frame, ahead of the frame anchor,
    /// so a snapshot compare at the anchor is a camera-dirty bit with no hook.</summary>
    public static readonly int CamKeyholeState = Field<byte>("Camera", "keyholeState");

    // ---- Material ----
    /// <summary>Material -&gt; SharedMaterial* override.</summary>
    public static readonly int MatShared = Field<CX.Engine.SharedMaterial>("Material", "shared");

    /// <summary>CAurTextureBasic's 32-byte name field, written by its constructor @0x487250. All thirteen
    /// of the class's functions were read by hand: every offset 0x28..0xec agrees, and Windows' extra stores
    /// are MSVC splitting Linux's 16-byte SSE ones, not layout.</summary>
    public static readonly int TexBasicName = Field<byte>("CAurTextureBasic", "name");

    // ---- VertexDataObject (0x8 delta 0; 0x14..0x44 +0x4; 0x48 and up back to delta 0) ----
    /// <summary>VDO mode (1 = indexed static).</summary>
    public static readonly int VdoMode = Field<int>("VertexDataObject", "mode");
    /// <summary>The three pool tokens whose GL names the lazy VAO build captures -- the loop
    /// @0x4d0028..0x4d0427 runs twice, over +0x24 and then +0x30. An absent token reads
    /// <see cref="VdoNoPool"/> and the engine skips it.</summary>
    public static readonly int VdoElemToken = Field<uint>("VertexDataObject", "elemToken");
    /// <inheritdoc cref="VdoElemToken"/>
    public static readonly int VdoVertToken = Field<uint>("VertexDataObject", "vertToken");
    /// <inheritdoc cref="VdoElemToken"/>
    public static readonly int VdoDynToken = Field<uint>("VertexDataObject", "dynToken");
    /// <summary>The element item table, {offset, count} per item. Windows spends four bytes low in the
    /// object and gets them back here, so the pointer blocks land at the same offsets on both.</summary>
    public static readonly int VdoElemItems = Field<IntPtr>("VertexDataObject", "elemItems");
    /// <summary>VertexDataObject element item -&gt; the element count a whole-stream draw (<c>size</c> = -1) covers.</summary>
    public static readonly int VdoElemItemCount = Field<int>("VdoElemItem", "count");
    /// <inheritdoc cref="VdoElemItemCount"/>
    public static readonly int VdoElemItemStride = Field("VdoElemItem", "stride");

    // ---- classes with no validated function pair on either side ----

    /// <summary>CNWCModule -&gt; the player's current CNWCArea*, off the engine's own
    /// HandleServerToPlayerArea chain. <c>CNWCCreature::UpdatePopUpBubble</c> (Linux @0x72e600, Windows rva
    /// 0x8107a0) dereferences it and compares area ids -- a pointer deref, not a position guess, at the same
    /// offset on both.</summary>
    public static readonly int ModuleCurrentArea = Field<CX.Engine.CNWCArea>("CNWCModule", "currentArea");
    /// <summary>CNWCArea -&gt; the ARE Flags DWORD, bit 0 = interior. The role is pinned by the WIRE ORDER,
    /// which no compiler may reorder: <c>CNWCArea::LoadArea</c> (Linux @0x70e010, Windows rva 0x7dba70)
    /// reads three ints and then this DWORD, identically on both builds.</summary>
    public static readonly int AreaFlags = Field<uint>("CNWCArea", "flags");

    // ---- CX-57: exosound (docs/audio.md). MSVC shifts the middle of CExoSoundSourceInternal by 4 (read off
    //      PlaySourceOn3DVoice @rva 0x1e0050 and SetPriorityGroup @rva 0x1e1610); the tail from +0x50 lines up. ----
    /// <summary>CExoSoundSourceInternal: the stored world position (<c>SetPosition</c> writes it, the play path
    /// hands it to AL as is).</summary>
    public static readonly int SoundSrcPosition = Field<CX.Engine.Vec3>("CExoSoundSourceInternal", "position");
    /// <summary>CExoSoundSourceInternal: <c>PlaybackVariance</c>, clamped to [0, 1] by <c>SetPriorityGroup</c>.</summary>
    public static readonly int SoundSrcVariance = Field<float>("CExoSoundSourceInternal", "variance");
    /// <summary>CExoSoundSourceInternal: the prioritygroups.2da row (<c>SetPriorityGroup</c>'s byte).</summary>
    public static readonly int SoundSrcGroup = Field<byte>("CExoSoundSourceInternal", "group");
    /// <summary>CExoSoundSourceInternal: the 3D voice while one is bound (<c>PlaySourceOn3DVoice</c> sets it).</summary>
    public static readonly int SoundSrcVoice3D = Field<CX.Engine.C3DVoice>("CExoSoundSourceInternal", "voice3d");
    /// <summary>CExoSoundSourceInternal: <c>MaxVolumeDist</c>, the authored full-volume radius that never reached AL.</summary>
    public static readonly int SoundSrcNear = Field<float>("CExoSoundSourceInternal", "nearDist");
    /// <summary>CExoSoundSourceInternal: <c>MinVolumeDist</c>, the far radius the engine sends as AL_MAX_DISTANCE.</summary>
    public static readonly int SoundSrcFar = Field<float>("CExoSoundSourceInternal", "farDist");
    /// <summary>CExoSoundSourceInternal: the sample offset the next play resumes from (AL_SAMPLE_OFFSET).</summary>
    public static readonly int SoundSrcOffset = Field<int>("CExoSoundSourceInternal", "sampleOffset");
    /// <summary>CExoSoundSourceInternal: the 2D voice while one is bound (<c>PlaySourceOn2DVoice</c> sets it).</summary>
    public static readonly int SoundSrcVoice2D = Field<CX.Engine.C2DVoice>("CExoSoundSourceInternal", "voice2d");
    /// <summary>CExoSoundSourceInternal: underlying <c>CResWave*</c> (inherited from <c>CResHelper</c> at +0x8 on both builds).</summary>
    public static readonly int SoundSrcRes = Field<CX.Engine.CRes>("CExoSoundSourceInternal", "res");
    /// <summary>CExoSoundSourceInternal: cached waveform duration in ms (Linux +0x24, Windows +0x28; read off <c>Play</c>).</summary>
    public static readonly int SoundSrcLength = Field<uint>("CExoSoundSourceInternal", "length");
    /// <summary>CExoSoundSourceInternal: non-zero when the source loops (Linux +0x28, Windows +0x2c; read off <c>SetLooping</c>).</summary>
    public static readonly int SoundSrcLooping = Field<int>("CExoSoundSourceInternal", "looping");
    /// <summary>CExoSoundSourceInternal: non-zero for 3D positional sources (Linux +0x2c, Windows +0x30; read off <c>GetWithinRangeOfListener</c>).</summary>
    public static readonly int SoundSrcIs3D = Field<int>("CExoSoundSourceInternal", "is3d");
    /// <summary>CExoSoundSourceInternal: non-zero for fire-and-forget one-shot sources (+0x60 on both builds).</summary>
    public static readonly int SoundSrcOneShot = Field<int>("CExoSoundSourceInternal", "oneShot");
    /// <summary>CExoSoundSourceInternal: owning <c>CExoSoundInternal*</c> (+0x70 on both builds).</summary>
    public static readonly int SoundSrcEngine = Field<CX.Engine.CExoSoundInternal>("CExoSoundSourceInternal", "soundEngine");
    /// <summary>CExoSoundSourceInternal: active list tag (0 none, 1 playing, 2 non-playing looping, 3 delayed one-shot; +0x80 on both builds).</summary>
    public static readonly int SoundSrcList = Field<byte>("CExoSoundSourceInternal", "list");
    /// <summary>CExoSoundSourceInternal: non-zero when this source currently holds a demand reference on its <c>CRes</c> (+0x90 on both builds).</summary>
    public static readonly int SoundSrcDemanded = Field<int>("CExoSoundSourceInternal", "demanded");
    /// <summary>CExoSoundSource: owning <c>CExoSoundSourceInternal*</c> (+0x8 on both builds; read off <c>SetResRef</c> and <c>Play</c>).</summary>
    public static readonly int SoundSourceInternal = Field<CX.Engine.CExoSoundSourceInternal>("CExoSoundSource", "internal");
    /// <summary>CExoSoundInternal: non-zero when audio output is initialized (+0x48 on both builds; tested at <c>Play</c> entry).</summary>
    public static readonly int SoundEngineEnabled = Field<int>("CExoSoundInternal", "enabled");
    /// <summary>C3DVoice: <c>{ owner; ALuint source; ALuint buffer; }</c> -- the AL source name.</summary>
    public static readonly int Voice3DSource = Field<uint>("C3DVoice", "source");
    /// <summary>C2DVoice: the same 16-byte slot as <see cref="Voice3DSource"/>'s.</summary>
    public static readonly int Voice2DSource = Field<uint>("C2DVoice", "source");
    /// <summary>CNWCArea -&gt; its <c>CNWCAmbientSound</c> (heap; <c>CNWCArea::Update</c> loads it to call
    /// <c>CNWCAmbientSound::Update</c>: Linux @0x707ad2, Windows rva 0x7e9038, the same <c>mov rcx,[rdi+0x2d8]</c>).</summary>
    public static readonly int AreaAmbientSound = Field<CX.Engine.CNWCAmbientSound>("CNWCArea", "ambientSound");

    // CX-120: the area's own DAY/NIGHT light palette, cached as floats by CNWCArea::LoadArea (Linux @0x7dba70,
    // Windows rva 0x7dba70) out of the ARE's byte colours: each `mov 0x98(%rdi),%ecx` then three
    // movzbl/divss-by-255 stores. CNWCArea::SetAsDay @0x8064a0 hands +0x1c8 to the ambient setter (vtbl+0x58)
    // and +0x1d4 to the diffuse one (vtbl+0x50); SetAsNight hands +0x164 and +0x170 to the same two. The
    // Windows block is instruction-for-instruction the same at the same displacements (objdump'd at
    // 0x1407de26b..0x1407de41d), and the branch that picks the pair is `cmpl $0x0,0xdc(%rdi)` at 0x1407de45c.
    /// <summary>CNWCArea -&gt; the NIGHT palette's ambient colour (Vector of floats, 0..1).</summary>
    public static readonly int AreaNightAmbient = Field<float>("CNWCArea", "nightAmbient", count: 3);
    /// <summary>CNWCArea -&gt; the NIGHT palette's diffuse (sun/moon) colour.</summary>
    public static readonly int AreaNightDiffuse = Field<float>("CNWCArea", "nightDiffuse", count: 3);
    /// <summary>CNWCArea -&gt; the DAY palette's ambient colour.</summary>
    public static readonly int AreaDayAmbient = Field<float>("CNWCArea", "dayAmbient", count: 3);
    /// <summary>CNWCArea -&gt; the DAY palette's diffuse (sun) colour.</summary>
    public static readonly int AreaDayDiffuse = Field<float>("CNWCArea", "dayDiffuse", count: 3);
    /// <summary>CNWCArea -&gt; the NIGHT palette's FOG colour, and the fog AMOUNT byte beside it.
    /// <c>SetAsNight</c> @0x806640 hands the pair to the area's own <c>SetFog</c>, and <c>SetAsDay</c> the day
    /// pair -- so the amount is what "is there fog here" MEANS at the game layer. Both are stored by
    /// <c>LoadArea</c>, at the same displacements on Windows.</summary>
    public static readonly int AreaNightFog = Field<float>("CNWCArea", "nightFog", count: 3);
    /// <inheritdoc cref="AreaNightFog"/>
    public static readonly int AreaNightFogAmount = Field<byte>("CNWCArea", "nightFogAmount");
    /// <summary>CNWCArea -&gt; the DAY palette's fog colour. <see cref="AreaNightFog"/>.</summary>
    public static readonly int AreaDayFog = Field<float>("CNWCArea", "dayFog", count: 3);
    /// <inheritdoc cref="AreaDayFog"/>
    public static readonly int AreaDayFogAmount = Field<byte>("CNWCArea", "dayFogAmount");
    /// <summary>CNWCArea -&gt; the fog AMOUNT the area last APPLIED, as a float: <c>SetFog</c> @0x802380 and
    /// <c>SetFogAmount</c> @0x8026e0 (rva 0x7e5850 / 0x7e5990) store it, and <c>CNWCModule::Update</c> places
    /// the fog start with it. Unlike the day/night pair it is the one the server's fog message took.</summary>
    public static readonly int AreaFogAmount = Field<float>("CNWCArea", "fogAmount");
    /// <summary>CNWCArea -&gt; non-zero when the area is on its NIGHT palette. <c>SetAsDay</c> clears it,
    /// <c>SetAsNight</c> sets it, and <c>LoadArea</c> branches on it to pick which of the two pairs to
    /// apply.</summary>
    public static readonly int AreaIsNight = Field<int>("CNWCArea", "isNight");
    /// <summary>CNWCArea -&gt; the area's own <c>Scene</c>: the object the game writes every area-wide render
    /// term into, which is what makes those terms readable without a name lookup. <c>CNWCArea::SetFog</c>
    /// @0x802380 refuses outright when it is null, and <c>LoadArea</c> (rva 0x7dba70) hands it to the "sun"
    /// model at the same offset on Windows. In DB mode it is CX's own scene SHELL.</summary>
    public static readonly int AreaScene = Field<CX.Engine.Scene>("CNWCArea", "scene");
    /// <summary>CNWCAmbientSound -&gt; the music stream handle (heap; <c>PlayMusic</c> @0x801b10 / rva 0x876990).</summary>
    public static readonly int AmbientMusic = Field<CX.Engine.CExoStreamingSoundSource>("CNWCAmbientSound", "music");
    /// <summary>CNWCAmbientSound -&gt; the ambient-bed stream handle (<c>PlayAmbientSound</c> @0x801f30 / rva 0x8761a0).</summary>
    public static readonly int AmbientBed = Field<CX.Engine.CExoStreamingSoundSource>("CNWCAmbientSound", "ambient");
    /// <summary>CNWCAmbientSound -&gt; nonzero in the low-sound "truncated" mode, where one stream carries both.</summary>
    public static readonly int AmbientTruncated = Field<int>("CNWCAmbientSound", "truncated");
    /// <summary>CExoStreamingSoundSource: the handle's only member, its Internal (the ctor @0x574240 zeroes it and
    /// <c>Reset</c> fills it). Every stream list the engine keeps is keyed by the Internal, never the handle.</summary>
    public static readonly int StreamInternal = Field<IntPtr>("CExoStreamingSoundSource", "internal");
    /// <summary>CAurBehaviorCameraFollow -&gt; <c>SafePointer&lt;CAurObject&gt;</c> to the followed object
    /// (the PC); raw pointer at +0. Its <see cref="GobPosition"/> is what GetTargetWorldPosition returns --
    /// and that accessor (@0x4a03a0 / rva 0x56540) is the whole measurement: one line on each build reading
    /// <c>*(this+0x20) + 0xa8</c> (the Windows half returns the Vector through the sret pointer).</summary>
    public static readonly int BehaviorTargetObj = Field<IntPtr>("CAurBehaviorCameraFollow", "target");

    // ---- the camera solve (#536): CAurBehaviorCameraFollow::Control decompiled on both builds (Linux
    //      @0x4a2290, Windows @0x140055100, name-exported) reads every field below at the same offset ----

    /// <summary>CAurBehavior -&gt; owner <c>CAurObject*</c> (= <c>Camera+8</c>). Both ctors store it at +0x18.</summary>
    public static readonly int BehaviorOwner = Field<IntPtr>("CAurBehavior", "owner");
    /// <summary>CAurBehaviorCameraFollow -&gt; smoothed focus Vector (+0x30..+0x38), written back at the end of Control.</summary>
    public static readonly int FollowFocus = Field<System.Numerics.Vector3>("CAurBehaviorCameraFollow", "focus");
    /// <summary>CAurBehaviorCameraFollow -&gt; orbit distance (float). The engine's pull-in
    /// (<c>UpdateNormalCameraCollision</c> @0x7daf80) writes it DIRECTLY at its tail (<c>+0x48 = dist</c>,
    /// <c>+0x7c = 1</c>), before Control runs -- it is not a zoom velocity.</summary>
    public static readonly int FollowDist = Field<float>("CAurBehaviorCameraFollow", "dist");
    /// <summary>CAurBehaviorCameraFollow -&gt; zoom velocity: Control reads it as <c>dist *= 2^(-v*dt*0.5)</c>
    /// and zeroes it; +0x50 next to it is the focus spring (750). Same body on both builds (§9.4).</summary>
    public static readonly int FollowZoomVel = Field<float>("CAurBehaviorCameraFollow", "zoomVel");
    /// <summary>CAurBehaviorCameraFollow -&gt; yaw, degrees, 0 = looking along +Y.</summary>
    public static readonly int FollowYaw = Field<float>("CAurBehaviorCameraFollow", "yaw");
    /// <summary>CAurBehaviorCameraFollow -&gt; yaw velocity, deg/s: Control adds <c>v*dt</c> and zeroes it. The
    /// engine's chase drivers (Linux @0x7dddd0 / @0x7de660, Windows rva 0x7d0d00 / 0x7d1c90) and
    /// <c>TurnCamera(deg, 0)</c> (Linux @0x7d8960, Windows 0x7cfe60) write it at +0x58 on both builds.</summary>
    public static readonly int FollowYawVel = Field<float>("CAurBehaviorCameraFollow", "yawVel");
    /// <summary>CAurBehaviorCameraFollow -&gt; yaw impulse, degrees added once: <c>TurnCamera(deg, 1)</c> (the drag
    /// paths) accumulates it at +0x88 on both builds; Control consumes and zeroes it.</summary>
    public static readonly int FollowYawImpulse = Field<float>("CAurBehaviorCameraFollow", "yawImpulse");
    /// <summary>CAurBehaviorCameraFollow -&gt; pitch, degrees from vertical (1 = top-down, 89 = horizontal).</summary>
    public static readonly int FollowPitch = Field<float>("CAurBehaviorCameraFollow", "pitch");
    /// <summary>CAurBehaviorCameraFollow -&gt; pitch velocity, deg/s, and pitch impulse, degrees added once: the
    /// yaw pair's twins; Control integrates velocity and impulse into the pitch and zeroes both, at the same
    /// offsets on both builds (Linux @0x4a2290, Windows @0x140055100).</summary>
    public static readonly int FollowPitchVel = Field<float>("CAurBehaviorCameraFollow", "pitchVel");
    /// <inheritdoc cref="FollowPitchVel"/>
    public static readonly int FollowPitchImpulse = Field<float>("CAurBehaviorCameraFollow", "pitchImpulse");
    /// <summary>CAurBehaviorCameraFollow -&gt; yaw / pitch / dist clamp-enabled flags (floats, 0 or 1). Set by
    /// the server's LockCamera* and the lockcamera console var; the same words the photo mode locks with.</summary>
    public static readonly int FollowYawClamp = Field<float>("CAurBehaviorCameraFollow", "yawClamp");
    /// <inheritdoc cref="FollowYawClamp"/>
    public static readonly int FollowPitchClamp = Field<float>("CAurBehaviorCameraFollow", "pitchClamp");
    /// <inheritdoc cref="FollowYawClamp"/>
    public static readonly int FollowDistClamp = Field<float>("CAurBehaviorCameraFollow", "distClamp");
    /// <summary>The clamp ranges: yaw +0x68/+0x6c, pitch +0x74/+0x78, dist +0x80/+0x84 (min, max). The mode
    /// reset pushes the client's [camera.limits] into them with the clamp ENABLED, so "enabled" is normal play;
    /// a server lock writes min = max = the current value (the Windows handler's lock arms, rva 0x77a7f0).</summary>
    public static readonly int FollowYawMin = Field<float>("CAurBehaviorCameraFollow", "yawMin", count: 2);
    /// <inheritdoc cref="FollowYawMin"/>
    public static readonly int FollowPitchMin = Field<float>("CAurBehaviorCameraFollow", "pitchMin", count: 2);
    /// <inheritdoc cref="FollowYawMin"/>
    public static readonly int FollowDistMin = Field<float>("CAurBehaviorCameraFollow", "distMin", count: 2);

    /// <summary>CNWCModule -&gt; the module <c>Camera*</c>. <c>GetModuleCamera</c> (Linux @0x63a930) and the
    /// Windows camera message handler (rva 0x77a7f0) both read <c>GetModule()+0xe8</c>.</summary>
    public static readonly int ModuleCamera = Field<CX.Engine.Camera>("CNWCModule", "camera");
    /// <summary>CNWCModule -&gt; attached object id (<c>SetCameraFollow</c>: Linux @0x7d8540, Windows rva
    /// 0x7cf6f0, reached from the camera message's AttachCamera arm; both write +0x124 and +0x140).</summary>
    public static readonly int ModuleCameraAttached = Field<uint>("CNWCModule", "cameraAttached");
    /// <summary>CNWCModule -&gt; find-clear-view pending (int 0/1). See <see cref="ModuleCameraAttached"/>.</summary>
    public static readonly int ModuleFindClearView = Field<int>("CNWCModule", "findClearView", Expect.Byte01);
    /// <summary>CNWCModule -&gt; dialog camera state byte: 0 none, 1 framing, 2 returning (<c>SetDialogCamera</c>:
    /// Linux @0x7da240, Windows rva 0x7cfa90, reached from the dialog message handler).</summary>
    public static readonly int ModuleDialogCamera = Field<byte>("CNWCModule", "dialogCamera");
    /// <summary>CNWCModule -&gt; cutscene transition rate (float; 0 = no cutscene interpolation running).
    /// <c>SetCutsceneCamera</c>: Linux @0x7dd370, Windows rva 0x7cfa00, the camera message's SetCameraFacing tail.</summary>
    public static readonly int ModuleCutsceneRate = Field<float>("CNWCModule", "cutsceneRate");
    /// <summary>CClientExoAppInternal -&gt; <c>CClientOptions*</c> (first word). <c>CClientExoApp::GetClientOptions</c>
    /// is <c>*(*(this+8))</c> on both builds (Linux @0x637ea0, Windows rva 0x6ab9b0).</summary>
    public static readonly int InternalClientOptions = Field<CX.Engine.CClientOptions>("CClientExoAppInternal", "clientOptions");
    /// <summary>CClientOptions -&gt; camera mode byte: 0 chase, 1 top-down, 2 driving (nwscript STIFF_CHASE_CAMERA). Read at +0x1d by
    /// <c>SetCameraFollow</c>/<c>UpdateCameraFollow</c> on Linux and by the Windows camera message handler's
    /// lock arms (<c>*(byte*)(opts+0x1d) &lt; 3</c>).</summary>
    public static readonly int OptionsCameraMode = Field<byte>("CClientOptions", "cameraMode");

    // ---- #571: the stock settings.tml reader (StockConfig) ----
    /// <summary>CExoBase -&gt; <c>CExoConfig*</c> (first word). Both ctors store the freshly constructed config
    /// there (Linux <c>CExoBase::CExoBase</c> @0x4dd1c0 region, Windows @0x140114b00 <c>*(this) = new CExoConfig</c>),
    /// and every engine <c>Get</c> caller loads <c>**g_pExoBase</c> for <c>this</c> (Linux
    /// <c>CGuiInGame::InitializeUserOptions</c> @0x66e24a, Windows <c>CAurora::ComputeDesiredGUIScale</c> @0x140074f70).</summary>
    public static readonly int ExoBaseConfig = Field<CX.Engine.CExoConfig>("CExoBase", "config");
    /// <summary>CExoBase -&gt; the user directory CExoString's <c>char*</c>: <c>CExoBase::CExoBase</c> stores its ctor
    /// argument there via <c>InitFromCharArray(this+0x38)</c>, identical on both builds.</summary>
    public static readonly int ExoBaseUserDir = Field<IntPtr>("CExoBase", "userDir");
    /// <summary>CExoConfig -&gt; the "initializing" byte. <c>Initialize</c> (Linux @0x4e2800) sets it for its own
    /// duration and clears it at the end; while set, <c>Get</c> reads the committed table regardless of its
    /// bool. Same test at <c>*this</c> in both builds' <c>Get&lt;bool&gt;</c> (@0x4efce0 / @0x140119650).</summary>
    public static readonly int ExoConfigInitializing = Field<byte>("CExoConfig", "initializing");
    /// <summary>CExoConfig -&gt; the WORKING cpptoml table (<c>shared_ptr</c>, pointer word first): what the engine's
    /// own <c>Get(key, false)</c> callers read, and what the options panel edits before <c>Commit</c> copies it
    /// into the committed table at +0x38. Null between the ctor and <c>Initialize</c>, which is the reader's
    /// "not yet" test; same in both <c>Get&lt;bool&gt;</c> bodies.</summary>
    public static readonly int ExoConfigWorkingTable = Field<IntPtr>("CExoConfig", "workingTable");

    /// <summary>CExoMoviePlayerInternal + 0x78 -- the GL texture name the decoder uploads each movie frame
    /// into, and the one the engine's own <c>ShowFrame</c> quad samples. CX takes the frame from the decode
    /// instead, so this is the hand-back path's texture and reading it is banned.
    /// <c>CExoMoviePlayer::GetTexture</c> is this load behind one indirection on both builds.</summary>
    public static readonly int MovieTexture = Field<uint>("CExoMoviePlayerInternal", "texture");

    /// <summary>CAppManager -&gt; <c>m_bMultiplayerEnabled</c> (int 0/1): 0 in single-player, 1 in multiplayer
    /// (including hosted LAN). Verified identical at +0x28 on Linux (<c>CClientExoApp::GetIsMultiPlayer</c> @0x736200)
    /// and Windows (<c>CServerExoApp::GetIsMultiPlayer</c> rva 0x55b630).</summary>
    public static readonly int AppManagerMultiplayerEnabled = Field<int>("CAppManager", "multiplayerEnabled", Expect.Byte01);

    /// <summary>CClientExoApp -&gt; CClientExoAppInternal*. <c>CClientExoApp::GetInGameGui</c> (Linux
    /// @0x737c70, Windows rva 0x6abbc0) is the same one line on both builds.</summary>
    public static readonly int ExoAppInternal = Field<CX.Engine.CClientExoAppInternal>("CClientExoApp", "internal");
    /// <summary>CClientExoAppInternal -&gt; CGuiInGame*. Same one-line getter as <see cref="ExoAppInternal"/>.</summary>
    public static readonly int InternalInGameGui = Field<CX.Engine.CGuiInGame>("CClientExoAppInternal", "inGameGui");
    /// <summary>CClientExoAppInternal -&gt; the live <c>CMainMenuPanel*</c>. <c>DisplayMainMenu</c> (Linux nm
    /// 0x63c320, Windows rva 0x6d74f0) returns when it is non-null, else news the panel and stores it here;
    /// <c>DestroyMainMenuPanel</c> (Linux nm 0x63a650) deactivates, deletes and nulls it. Non-null = the main menu is
    /// up (it stays up under the pregame Options modal, which only hides the panel).</summary>
    public static readonly int InternalMainMenuPanel = Field<IntPtr>("CClientExoAppInternal", "mainMenuPanel");
    /// <summary>CClientExoAppInternal -&gt; "reached the main menu" latch (int 0/1): the same <c>DisplayMainMenu</c>
    /// sets it to 1 on the first display on both builds, <c>CClientExoApp::GetReachedMainMenu</c> (Linux nm 0x638cf0)
    /// reads it, nothing clears it -- past-the-intro, not menu-is-up.</summary>
    public static readonly int InternalReachedMainMenu = Field<int>("CClientExoAppInternal", "reachedMainMenu", Expect.Byte01);
    /// <summary>CClientExoAppInternal -&gt; "the in-game Options panel is open" int.
    /// <c>CClientExoApp::SetOptionsPanelOpen(int)</c> (Linux nm 0x638d30, Windows rva 0x6acbf0) is its one
    /// store: 1 after the panel activates, 0 from its close callback. Stays 1 under the Game/Video/Controls
    /// sub-panels, which only hide the Options panel.</summary>
    public static readonly int InternalOptionsPanelOpen = Field<int>("CClientExoAppInternal", "optionsPanelOpen", Expect.Byte01);
    /// <summary>CClientExoAppInternal -&gt; cutscene-mode int: <c>CClientExoAppInternal::SetCutsceneMode</c> (Linux @0x745580,
    /// Windows rva 0x6df430, unexported) compares and stores its first argument here on both builds, and
    /// <c>CClientExoApp::InCutscene</c> (Linux nm 0x638dc0; not exported on Windows) returns it.</summary>
    public static readonly int InternalCutsceneMode = Field<int>("CClientExoAppInternal", "cutsceneMode", Expect.Byte01);
    /// <summary>CNWCPlayer -&gt; character (creature) name CExoString. <c>CClientExoAppInternal::GetPlayerByCreatureName</c>
    /// (Linux @0x642350, Windows rva 0x6d8910) strcmp()s <c>*(player+0x40)</c> after comparing the length at +0x48
    /// on both builds; the player/account name is the +0x10/+0x18 pair (<c>GetPlayerByPlayerName</c>, rva 0x6d8a20).</summary>
    public static readonly int PlayerCreatureName = Field<IntPtr>("CNWCPlayer", "creatureName");
    /// <summary>CNWCPlayer -&gt; character name length (the CExoString's second word). See <see cref="PlayerCreatureName"/>.</summary>
    public static readonly int PlayerCreatureNameLen = Field<uint>("CNWCPlayer", "creatureNameLen");
    /// <summary>CNWCPlayer -&gt; player (account) name CExoString, the name <c>/tp</c> takes.
    /// <c>CClientExoAppInternal::GetPlayerByPlayerName</c> (Linux @0x63f1f0, Windows rva 0x6d8a20) strcmp()s
    /// <c>*(player+0x10)</c> after comparing the length at +0x18, and <c>CGuiInGame::PrepChatPromptForTellToPlayer</c>
    /// (Linux @0x66f980, Windows rva 0x6f9ec0) formats it into <c>/tp "%s" </c>, on both builds.</summary>
    public static readonly int PlayerAccountName = Field<IntPtr>("CNWCPlayer", "playerName");
    /// <summary>CNWCPlayer -&gt; player name length (the CExoString's second word). See <see cref="PlayerAccountName"/>.</summary>
    public static readonly int PlayerAccountNameLen = Field<uint>("CNWCPlayer", "playerNameLen");
    /// <summary>CNWCPlayer -&gt; the connection-scoped player id (what AppendToMsgBuffer passes and the id-based
    /// tell send takes). <c>CClientExoAppInternal::GetPlayerByPlayerID</c> (Linux nm 0x63f1b0, Windows rva
    /// 0x6d89f0) is a list walk comparing <c>*(player+0x8)</c> on both builds.</summary>
    public static readonly int PlayerId = Field<uint>("CNWCPlayer", "playerId");
    /// <summary>CNWCPlayer -&gt; that player's creature object id. <c>CClientExoAppInternal::GetPlayerByGameObjectID</c>
    /// (Linux nm 0x63f280, Windows rva 0x6d89c0) compares <c>*(player+0x34)</c> on both builds.</summary>
    public static readonly int PlayerCreatureId = Field<uint>("CNWCPlayer", "creatureId");
    /// <summary>CNWCPlayer -&gt; the object id a party invitation names. <c>CGuiInGameChatPrompt::ParseChatString</c>
    /// (Linux nm 0x6780b0, Windows rva 0x87b590) passes <c>*(player+0x38)</c> to
    /// <c>SendPlayerToServerParty_Action</c> for <c>/invite</c> on both builds.</summary>
    public static readonly int PlayerPartyObjectId = Field<uint>("CNWCPlayer", "partyObjectId");
    /// <summary>CClientExoAppInternal -&gt; CNWCPlayer** roster base; count at <see cref="InternalPlayerCount"/>. Every
    /// GetPlayerBy* walker above reads <c>*(internal+0x38)</c> .. <c>+ *(int*)(internal+0x40)</c> on both builds.</summary>
    public static readonly int InternalPlayers = Field<IntPtr>("CClientExoAppInternal", "players");
    /// <summary>CClientExoAppInternal -&gt; roster entry count (int). See <see cref="InternalPlayers"/>.</summary>
    public static readonly int InternalPlayerCount = Field<int>("CClientExoAppInternal", "playerCount");
    /// <summary>CClientExoAppInternal -&gt; the local player's creature object id. <c>CClientExoApp::GetPlayerCreatureId</c>
    /// (Linux nm 0x6377a0, Windows rva 0x6ac1c0) is the one-liner <c>*(*(this+8)+0x48)</c> on both builds.</summary>
    public static readonly int InternalPlayerCreatureId = Field<uint>("CClientExoAppInternal", "playerCreatureId");
    // ---- CX-100: the one loading screen. The engine's loadscreen panel is the progress and the phase. ----
    /// <summary>CClientExoAppInternal -&gt; the live <c>CGuiAreaLoadscreen*</c>, null when no load bar is up.
    /// <c>CClientExoAppInternal::StartLoadBar</c> news it here and <c>EndLoadBar</c> deletes and nulls it
    /// (Linux @0x6433e0 / @0x642fd0, Windows 0x1406e37f0 / 0x1406d7650 -- both read <c>+0x448</c>, and the
    /// state int <c>GetLoadBarState</c> returns sits at <c>+0x450</c> on both).</summary>
    public static readonly int InternalLoadscreen = Field<CX.Engine.CGuiAreaLoadscreen>("CClientExoAppInternal", "loadscreen");
    /// <summary>CGuiAreaLoadscreen -&gt; its embedded <c>CGuiStatusBar</c> ("LoadBar"). The ctor constructs it in place
    /// (Linux @0x66bcd0 <c>this+0x130</c>, Windows @0x140836f60 <c>lea rcx,[r14+0x120]</c> into the exported
    /// <c>??0CGuiStatusBar@@QEAA@XZ</c>), and every load-progress call passes exactly this address to
    /// <c>CGuiStatusBar::SetStatus</c>.</summary>
    public static readonly int LoadscreenStatusBar = Field<CX.Engine.CGuiStatusBar>("CGuiAreaLoadscreen", "statusBar", embedded: true);
    /// <summary>CGuiAreaLoadscreen -&gt; waiting-for-player flag (int). Set to 1 when <c>HandleServerToPlayerUpdate_WorkRemaining</c>
    /// finishes loading and cleared to 0 by <c>CGuiAreaLoadscreen::Update</c> once the player creature and its gob exist,
    /// before removing the status bar and fading out (Linux @0x76ba00 <c>+0x2e8</c>, Windows @0x140837a30 <c>+0x2e0</c>).</summary>
    public static readonly int LoadscreenWaitingForPlayer = Field<int>("CGuiAreaLoadscreen", "waitingForPlayer");
    /// <summary>CClientExoAppInternal -&gt; CNetLayer*. <c>CClientExoApp::GetNetLayer</c> (Linux nm 0x6361a0, Windows
    /// rva 0x6abfb0, unexported: anchored in docs/windows-symbols.md) is the one-liner <c>*(*(this+8)+0x18)</c> on both builds.</summary>
    public static readonly int InternalNetLayer = Field<CX.Engine.CNetLayer>("CClientExoAppInternal", "netLayer");
    /// <summary>CNWCModule -&gt; server-synced game hour (u32). <c>CNWCMessage::HandleServerToPlayerModuleUpdate_Time</c>
    /// (Linux nm 0x76c630, Windows rva 0x7a58e0) stores the flag-2 byte at <c>module+0x16c</c> on both builds.</summary>
    public static readonly int ModuleHour = Field<int>("CNWCModule", "hour");
    /// <summary>CNWCModule -&gt; real minutes per game hour (byte). <c>CNWCModule::SetTimeOfDayState</c> (Linux nm
    /// 0x7d96e0, Windows rva 0x7cfbb0) computes <c>+0x178 = byte[+0x15c] * 60.0</c> on both builds.</summary>
    public static readonly int ModuleMinutesPerHour = Field<byte>("CNWCModule", "minutesPerHour");
    /// <summary>CGuiInGameChatPrompt -&gt; shown flag (int). <c>CGuiInGameChatPrompt::Show</c> tests-then-sets it:
    /// Linux nm 0x6779b0 at +0x230, Windows rva 0x87cc00 at +0x200 (the ctor zeroes the same slot).</summary>
    public static readonly int ChatPromptShown = Field<int>("CGuiInGameChatPrompt", "shown");
    /// <summary>CGuiInGameChatPrompt -&gt; the embedded CGuiEdit. <c>HandleEnter</c> (Linux nm 0x679c50, Windows
    /// rva 0x87b0d0) hands <c>this+off</c> to <c>CGuiEdit::GetText</c>, <c>SetCaretPos</c> and <c>LoseFocus</c> on both.
    /// Embedded, not a pointer: the row hands out the sub-object's address.</summary>
    public static readonly int ChatPromptEdit = Field<CX.Engine.CGuiEdit>("CGuiInGameChatPrompt", "edit", embedded: true);
    /// <summary>CGuiInGameChatWindow -&gt; the window it was split from, null on the primary. <c>DoSplitScreen</c> (Linux
    /// nm 0x67b310, Windows rva 0x879560) forwards itself to a non-null one first thing on both builds.</summary>
    public static readonly int ChatWindowParent = Field<CX.Engine.CGuiInGameChatWindow>("CGuiInGameChatWindow", "parent");
    /// <summary>CGuiInGameChatWindow -&gt; the split-off (combat) window, null when none: <c>DoSplitScreen</c> filters it
    /// and then shows it, on both builds.</summary>
    public static readonly int ChatWindowSplit = Field<CX.Engine.CGuiInGameChatWindow>("CGuiInGameChatWindow", "split");
    /// <summary>CGuiInGameChatWindow -&gt; shown flag (int). <c>Show</c> (Linux nm 0x67b140, Windows rva 0x87a940) tests-then-sets
    /// it; Windows' <c>DoSplitScreen</c> inlines the same test-activate-set at +0xaf0.</summary>
    public static readonly int ChatWindowShown = Field<int>("CGuiInGameChatWindow", "shown");
    /// <summary>CGuiInGameChatWindow -&gt; non-zero while the chat is one window, 0 once it is split (int). The split-off window
    /// exists either way. <c>DoSplitScreen</c> (Linux nm 0x67b310, Windows rva 0x879560) returns when it is 0 already and
    /// clears it after, at +0xc70 / +0xaf8.</summary>
    public static readonly int ChatWindowCombined = Field<int>("CGuiInGameChatWindow", "combined");
    /// <summary>CGuiEdit -&gt; <c>CAurString* m_pString</c>, the text object <c>CGuiEdit::GetText</c> (exported on both,
    /// Linux nm 0x592680 / Windows 0x1e93b0) reads its lines from; HandleEnter clears it through the same pointer.</summary>
    public static readonly int GuiEditString = Field<CX.Engine.CAurString>("CGuiEdit", "string");
    /// <summary>CGuiEdit -&gt; <c>bool m_bReadOnly</c>: <c>SetReadOnly</c> (Linux nm 0x5928d0, Windows rva 0x1ec1b0) stores
    /// its argument to +0x110 / +0xe8 and <c>HandleLMouseDown</c> (nm 0x593270, rva 0x1e9fe0) tests the same byte.</summary>
    public static readonly int GuiEditReadOnly = Field<byte>("CGuiEdit", "readOnly");
    /// <summary>Virtual slot of <c>CAurString::SetText(const char*)</c> -- the clear HandleEnter runs on the edit's string
    /// (Linux <c>*vtbl+0xd8</c> = the <c>StringGob</c> thunk <c>_ZThn1216_N9StringGob7SetTextEPKc</c>; Windows <c>+0xd0</c>,
    /// MSVC's single-slot virtual destructor). Both read off the HandleEnter bodies.</summary>
    public static readonly int AurStringSetTextSlot = Field("CAurString", "vtbl.SetText", Expect.VtblSlot, sig: "void(IntPtr text)");
    /// <summary>Virtual slots of <c>CAurString::GetTextLine(int)</c> / <c>GetTextLineCount()</c> (Linux 29/30, the StringGob
    /// thunks @0x492310/@0x495ad0; Windows 28/29, <c>tools/seam/aurora-seam-vtables.tsv</c>). The virtual call is the only
    /// read that works in DB mode, where the string is a CX facade the exported <c>StringGob</c> bodies cannot read.</summary>
    public static readonly int AurStringGetTextLineSlot = Field("CAurString", "vtbl.GetTextLine", Expect.VtblSlot, sig: "IntPtr(int line)");
    /// <inheritdoc cref="AurStringGetTextLineSlot"/>
    public static readonly int AurStringGetTextLineCountSlot = Field("CAurString", "vtbl.GetTextLineCount", Expect.VtblSlot, sig: "int()");
    /// <summary>CGuiInGame -&gt; CPanelQuickBar*. <c>CGuiInGame::Initialize</c> (Linux @0x772600, Windows rva
    /// 0x6f9190 -- the one caller of the CPanelQuickBar ctor) stores the freshly built panel here on
    /// both.</summary>
    public static readonly int InGameGuiQuickbar = Field<IntPtr>("CGuiInGame", "quickbar");
    /// <summary>CGuiInGame -&gt; the stock <c>CGuiInGameChatDialog*</c>, null while no engine conversation panel is
    /// up. <c>ShowDialogEntry</c> news it into +0x70 when null, <c>ShowDialogReplies</c> (Linux @0x770c30,
    /// Windows rva 0x6fb8e0) is a no-op on null +0x70, and <c>CloseDialog</c> (Linux @0x770320, rva 0x6f6d80)
    /// virtual-deletes it, nulls +0x70 and runs <c>ResetGuiState(0x298)</c> -- all on both builds.</summary>
    public static readonly int InGameGuiDialog = Field<IntPtr>("CGuiInGame", "dialog");
    /// <summary>CGuiInGame -&gt; the primary <c>CGuiInGameChatWindow*</c>, null until a module loads (the in-module
    /// signal the frame gate reads). <c>AppendToMsgBuffer</c> (Linux @0x76d550, Windows rva 0x6f68d0) loads it as
    /// <c>this[1]</c> first thing on both builds; <c>PrimaryMsgWindowIsVisible</c> (Linux @0x76e380) forwards it.</summary>
    public static readonly int InGameGuiChatWindow = Field<IntPtr>("CGuiInGame", "chatWindow");
    /// <summary>CGuiInGame -&gt; the live in-game <c>COptionsPanel*</c> (the ESC menu), null while it is down.
    /// <c>HandleOptionsButton</c> (Linux @0x76de30, Windows rva 0x6f86c0 -- the caller of the ctor that owns
    /// <c>"OPTIONS_MAIN"</c>) toggles an open panel closed, else news one here and activates it;
    /// <c>HandleOptionsPanelClose</c> nulls it before <c>CGuiPanel::Deactivate</c> deletes it.</summary>
    public static readonly int InGameGuiOptionsPanel = Field<IntPtr>("CGuiInGame", "optionsPanel");
    /// <summary>CGuiInGame -&gt; the lazily-created <c>CGuiFadePanel*</c> driven by <c>FadeToBlack</c>,
    /// <c>FadeFromBlack</c>, <c>StopFade</c> and <c>BlackScreen</c> (Cutscene minors 3–6), null until first used.
    /// <c>CGuiInGame::GetFadePanel</c> (Linux @0x76df50, Windows rva 0x6f7820) caches it at +0xe0 on both builds;
    /// <c>CGuiFadePanel</c> inherits <c>CGuiPanel</c>, so <see cref="CX.Engine.CGuiPanel.Shown"/> tracks whether the
    /// full-screen fade quad is active.</summary>
    public static readonly int InGameGuiFadePanel = Field<CX.Engine.CGuiPanel>("CGuiInGame", "fadePanel");
    /// <summary>CGuiPanel -&gt; state bits: 1 active, 2 hidden (<c>Hide</c>/<c>UnHide</c>), 4 force-hidden (<c>ForceVisible</c>
    /// clears both); the engine's own "shown" test is <c>== 1</c> (<c>Activate</c>'s event choice, <c>Hide</c>'s scene
    /// detach). Exported <c>Hide</c>/<c>UnHide</c>/<c>Activate</c> read it at Linux +0xb8 (@0x687160 / 0x687740 / 0x6878b0),
    /// Windows +0xb0 (rva 0x1fc800 / 0x1fd0d0 / 0x1fbe70); the scene view behind it is +0xc0 / +0xb8.</summary>
    public static readonly int GuiPanelState = Field<uint>("CGuiPanel", "state");
    /// <summary>CGuiMan viewport width / height (int32 pair). <c>CGuiMan::SetGuiSize</c> (exported, Linux
    /// @0x67efc0 / Windows rva 0x1f6640) stores its two arguments here on both.</summary>
    public static readonly int GuiManVpW = Field<int>("CGuiMan", "vpWidth");
    public static readonly int GuiManVpH = Field<int>("CGuiMan", "vpHeight");
    /// <summary>CGuiMan's tracked mouse position (int32 pair, engine GUI space: Y flipped), the point its own
    /// press/wheel handlers hit-test. <c>CGuiMan::HandleLMouseDown</c> reads the pair on both builds.</summary>
    public static readonly int GuiManMouseX = Field<int>("CGuiMan", "mouseX");
    public static readonly int GuiManMouseY = Field<int>("CGuiMan", "mouseY");
    /// <summary>CGuiMan's modal-panel stack depth (the <c>CExoArrayList&lt;CGuiPanel*&gt;</c> count at +0x88/+0x90):
    /// <c>SetModal</c> / <c>UnSetModal</c> (Linux @0x680390 / 0x680330, Windows rva 0x1f66f0 / 0x1f7080) read it on both builds;
    /// every <c>CGuiModalPanel::Activate</c> pushes.</summary>
    public static readonly int GuiManModalCount = Field<int>("CGuiMan", "modalCount");
    /// <summary>CGuiMan's tooltip countdown (int, microseconds; armed from +0x9c on a mouse move, fires at &lt;= 0),
    /// the object it last fired for, and the <c>CGuiTextBubble*</c> it shows. <c>HandleGuiTimer</c> /
    /// <c>TriggerToolTip</c> (Linux @0x57df70 / 0x57f9e0, Windows rva 0x1f5190 / 0x1f6fc0) read +0x98 and +0x68 on
    /// both; the bubble is Linux +0x178, Windows +0x170.</summary>
    public static readonly int GuiManTipTimer = Field<int>("CGuiMan", "tooltipTimer");
    public static readonly int GuiManTipObject = Field<IntPtr>("CGuiMan", "tooltipObject");
    public static readonly int GuiManTipBubble = Field<IntPtr>("CGuiMan", "tooltipBubble");
    /// <summary>CGuiObject's model (<c>CAurObject*</c>): <c>CGuiTextBubble::FixAlignment</c> (Linux @0x588a50,
    /// Windows rva 0x1fd480) reads it at +0x10 on both.</summary>
    public static readonly int GuiObjectModel = Field<IntPtr>("CGuiObject", "model");
    /// <summary>CGuiMan's keyboard-capture object: <c>CaptureKeyboard</c> (Linux nm 0x57d8f0, Windows rva 0x1f4570)
    /// stores it to +0x50 and <c>HandleKeyPress</c> (nm 0x57e060, rva 0x1f52d0) forwards every key to it, on both.</summary>
    public static readonly int GuiManKeyboard = Field<IntPtr>("CGuiMan", "keyboardFocus");
    /// <summary>CGuiMan's double-click flag (int): <c>HandleLMouseDown(int)</c> (nm 0x57e9f0, rva 0x1f5300) stores its
    /// argument to +0xb0 on both, and <c>CGuiTreeview</c>'s click handler reads it nonzero as the double click.</summary>
    public static readonly int GuiManDoubleClick = Field<int>("CGuiMan", "doubleClick");
    /// <summary>CGuiMan's last GUI hit point (3 floats, world space): <c>GuiObjectHitCheck</c> (nm 0x57da40, rva 0x1f4e30)
    /// writes x,y at +0x108 and z at +0x110, and <c>CGuiEdit::HandleLMouseDown</c> hands that Vector to
    /// <c>MoveCaretTo</c> on both builds.</summary>
    public static readonly int GuiManHitPoint = Field<float>("CGuiMan", "hitPoint", count: 3);
    /// <summary>CGuiMan's last hit GUI object (null when the point hit none): <c>GuiObjectHitCheck</c> stores its result
    /// to +0x78 at the end on both builds (nm 0x57da40 / rva 0x1f4e30) and returns it from there when not asked afresh.</summary>
    public static readonly int GuiManHitObject = Field<IntPtr>("CGuiMan", "hitObject");
    /// <summary>CGuiMan's mouse captor (<c>CaptureMouse</c>/<c>ReleaseMouse</c> write +0x58 on both); a live drag's source.</summary>
    public static readonly int GuiManCapture = Field<IntPtr>("CGuiMan", "mouseCapture");
    /// <summary>CGuiMan's currently highlighted GUI object under the pointer (null when none; +0x60 on both builds).</summary>
    public static readonly int GuiManHiliteObject = Field<IntPtr>("CGuiMan", "hiliteObject");
    /// <summary>CGuiMan's active panel list (<c>CExoLinkedList&lt;CGuiPanel*&gt;*</c>), scene view array, overlay views, and mouse model.
    /// <c>m_pLastClickedObject</c> (+0x80 on both builds) is deliberately NOT exposed: <c>CGuiMan::CleanupDanglingPointers</c>
    /// never nulls it on destruction, so dereferencing it after a targeting cursor or self-closing widget causes a UAF; use <see cref="GuiManHitObject"/> (+0x78) instead.</summary>
    public static readonly int GuiManActivePanels = Field<IntPtr>("CGuiMan", "activePanels");
    public static readonly int GuiManSceneViews = Field<IntPtr>("CGuiMan", "sceneViews");
    public static readonly int GuiManSceneViewCount = Field<int>("CGuiMan", "sceneViewCount");
    public static readonly int GuiManOverlaySceneView = Field<IntPtr>("CGuiMan", "overlaySceneView");
    public static readonly int GuiManMouseOverlaySceneView = Field<IntPtr>("CGuiMan", "mouseOverlaySceneView");
    public static readonly int GuiManMouseModel = Field<IntPtr>("CGuiMan", "mouseModel");
    /// <summary>CGuiObject parent pointer and virtual slots for panel identification and passive-frame check.</summary>
    public static readonly int GuiObjectParent = Field<IntPtr>("CGuiObject", "parent");
    public static readonly int GuiObjectAsGuiPanelSlot = Field("CGuiObject", "vtbl.AsGuiPanel", Expect.VtblSlot, sig: "IntPtr()");
    public static readonly int GuiObjectHandleLMouseDownSlot = Field("CGuiObject", "vtbl.HandleLMouseDown", Expect.VtblSlot);
    /// <summary>CGuiPanel's scene view (<c>CSceneView*</c>) and panel-event subscriber list (<c>CExoArrayList&lt;CGuiObject*&gt;</c>).</summary>
    public static readonly int GuiPanelPanelEventObjects = Field<IntPtr>("CGuiPanel", "panelEventObjects");
    public static readonly int GuiPanelPanelEventCount = Field<int>("CGuiPanel", "panelEventCount");
    public static readonly int GuiPanelSceneView = Field<IntPtr>("CGuiPanel", "sceneView");
    /// <summary>CGuiDragBar's drag offset (scene XY) and dragged model pointer (<c>CAurObject*</c>).</summary>
    public static readonly int GuiDragBarOffsetX = Field<float>("CGuiDragBar", "dragOffsetX");
    public static readonly int GuiDragBarOffsetY = Field<float>("CGuiDragBar", "dragOffsetY");
    public static readonly int GuiDragBarDraggedModel = Field<IntPtr>("CGuiDragBar", "draggedModel");
    /// <summary>CSceneView fields: scene (<c>CAurScene*</c>), camera (<c>CAurCamera*</c>), active flag, and inline name buffer.</summary>
    public static readonly int SceneViewScene = Field<IntPtr>("CSceneView", "scene");
    public static readonly int SceneViewCamera = Field<IntPtr>("CSceneView", "camera");
    public static readonly int SceneViewActive = Field<byte>("CSceneView", "active");
    public static readonly int SceneViewName = Field<byte>("CSceneView", "name", count: 0x47);
    /// <summary>CGuiDragSource: the <c>HandleMouseMoveCaptured</c> slot, its drag flag past the slop, and the dragged <c>CGuiIcon*</c>.</summary>
    public static readonly int DragMoveSlot = Field("CGuiDragSource", "vtbl.HandleMouseMoveCaptured", Expect.VtblSlot);
    public static readonly int DragSourceLive = Field<int>("CGuiDragSource", "dragging");
    public static readonly int DragSourceIcon = Field<IntPtr>("CGuiDragSource", "icon");
    /// <summary><c>CGuiQuickButton::HandleTriggerTooltip</c>: builds the button's text and hands it to <c>ShowTooltipText</c> (<c>TriggerToolTip</c> calls the slot).</summary>
    public static readonly int QuickButtonTipSlot = Field("CGuiQuickButton", "vtbl.HandleTriggerTooltip", Expect.VtblSlot, sig: "void()");

    /// <summary>What to add to a vtable SYMBOL to reach slot 0. Itanium puts offset-to-top and the typeinfo
    /// pointer in front of the function pointers, so <c>_ZTV&lt;class&gt;</c> is two words short of the
    /// table; MSVC's <c>??_7&lt;class&gt;@@6B@</c> already points at slot 0. Measured by construction in
    /// <c>tools/abi/vtable-slots.py</c>, which prints both tables side by side.</summary>
    public static readonly int VtblSymbolHeader = Field("(abi)", "vtblSymbolHeader");

    // ================= Alloy: the passes (#441, batch 2 of #429 section 2) =================
    // Every value here is decompiler evidence -- a CANDIDATE until a runtime probe says otherwise.

    // ---- Part: the base fields the pass walkers read (identical 0x0..0x58, #436) ----

    /// <summary>Part -&gt; its MdlNode. <c>PartEmitter::Initialize</c> @0x4aaaa0 reads it as
    /// <c>MdlNodeEmitter*</c> and <c>Scene::RenderLensFlares</c> @0x471860 as the light's node -- one field,
    /// whichever subclass of node the part instantiates.</summary>
    public static readonly int PartNodeLink = Field<CX.Engine.MdlNode>("Part", "node");

    // ---- PartTrigger (CX-83: the area-transition highlight). Every row pairs at delta 0, read off
    //      PartTrigger::SetHighlighted (Linux @0x4da090 / Windows rva 0xf0940), SetHighlightColor
    //      (@0x4d9ff0 / rva 0xf0910) and Scene::DoHighlightTriggers (@0x462310 / rva 0xc8930).

    /// <summary>The trigger's own 2D outline: a <c>CExoArrayList&lt;Vector&gt;</c>, points at +0x90 and the
    /// count at +0x98. Built once in <c>PartTrigger::PartTrigger</c> @0x4d9dd0 from the MDL node;
    /// <c>SetHighlighted</c> loops the count over the data to extrude the highlight volume, which is the pair
    /// both offsets were read on.</summary>
    public static readonly int TriggerPoints = Field<IntPtr>("PartTrigger", "points");
    /// <inheritdoc cref="TriggerPoints"/>
    public static readonly int TriggerPointCount = Field<int>("PartTrigger", "pointCount");
    /// <summary>"This trigger is highlighted" and the HALF of the bucket it belongs to -- the two bytes
    /// <c>DoHighlightTriggers</c> filters on (<c>+0xd8 != 0 &amp;&amp; half == +0xe0</c>). Both are written by
    /// <c>SetHighlighted</c>, whose only caller chain passes <c>true, true</c> on every branch, DM
    /// included.</summary>
    public static readonly int TriggerHighlighted = Field<byte>("PartTrigger", "highlighted");
    /// <inheritdoc cref="TriggerHighlighted"/>
    public static readonly int TriggerHalf = Field<byte>("PartTrigger", "half");
    /// <summary>Half the height the outline is extruded by, in world units: <c>SetHighlighted</c> stores
    /// <c>abs(param)</c> here and builds the volume at <c>z ± this</c>.</summary>
    public static readonly int TriggerHeight = Field<float>("PartTrigger", "height");
    /// <summary>The highlight colour, RGB then ALPHA -- four contiguous floats
    /// <c>PartTrigger::SetHighlightColor</c> writes and <c>DoHighlightTriggers</c> hands to
    /// <c>SetColorv</c>. The alpha is the gate: <c>UpdateTriggerColor</c> writes 0.0 for a trigger that is
    /// not under the cursor, which is how the engine draws the rest of the bucket invisibly.</summary>
    public static readonly int TriggerColour = Field<float>("PartTrigger", "highlightColour", count: 4);
    /// <summary>The prism's triangles as <c>Vector</c> triples (<c>Decompose</c>'s output) and how many VERTICES
    /// there are: <c>PartTrigger::HitCheckGeom</c> (Linux nm 0x4d9cb0, Windows rva 0xf06d0) walks +0x100 in 0x24-byte
    /// steps while the index is below +0x108, on both builds.</summary>
    public static readonly int TriggerTris = Field<IntPtr>("PartTrigger", "tris");
    /// <inheritdoc cref="TriggerTris"/>
    public static readonly int TriggerTriVerts = Field<int>("PartTrigger", "triVerts");
    /// <summary>What a hit reports at <c>CHitInfo+0x70</c> -- <c>AurPartTriggerCreate</c>'s last argument, stored at
    /// +0xd0 and copied by <c>HitCheckGeom</c> on both builds (the same two functions as above).</summary>
    public static readonly int TriggerPayload = Field<IntPtr>("PartTrigger", "payload");

    // ---- PartEmitter: four segments and a sign change (#430's worst case, now measured) ----
    // Anchored on eight function pairs (RenderEmitter, RenderNothing, GetTileAlpha, chkRandom,
    // chkParticleLife, moveParticle, moveParticleP2PGrav, moveParticleP2PBezier):
    //   0x00..0x50  delta 0     0x64..0xd8  +0x4     0xf8..0x158  +0x8
    //   0x188..0x1a8 delta 0    0x1c0 and up  -0x8
    // The -0x8 is corroborated by the object's own end: moveParticle pairs 0x1f8 -> 0x1f0.

    /// <summary>The Material whose slot-0 texture every quad samples. First field of the -0x8 segment.</summary>
    public static readonly int EmMaterial = Field<CX.Engine.Material>("PartEmitter", "material");

    // ---- Particle (identical 0x0..0x77) ----
    // Two anchors, and both are exact: Particle::Particle touches the same thirteen offsets on both builds,
    // and Particle::initialize the same twenty-two -- including every offset below.

    /// <summary>Position, and the position the previous simulation step left. The previous one is only read
    /// by the motion-blurred type, where it is the far edge of a stretched quad.</summary>
    public static readonly int ParticlePos = Field<System.Numerics.Vector3>("Particle", "pos");
    /// <inheritdoc cref="ParticlePos"/>
    public static readonly int ParticlePrevPos = Field<System.Numerics.Vector3>("Particle", "prevPos");
    /// <summary>Roll about the billboard normal, in radians (the engine feeds it to <c>sincosf</c> after
    /// halving, i.e. as a quaternion half-angle).</summary>
    public static readonly int ParticleRoll = Field<float>("Particle", "roll");
    /// <summary>The particle's own orientation quaternion, (w, x, y, z) -- render type 5's whole basis.</summary>
    public static readonly int ParticleQuat = Field<CX.Engine.Quat>("Particle", "quat");
    /// <summary>UV-grid frame index, and the age at which it last advanced. Both are WRITTEN by the vertex
    /// build: owning the build means owning that advance, or every animated particle freezes.</summary>
    public static readonly int ParticleFrame = Field<int>("Particle", "frame");
    /// <inheritdoc cref="ParticleFrame"/>
    public static readonly int ParticleFrameTime = Field<float>("Particle", "frameTime");
    /// <summary>The splat normal, used as the billboard's reference axis on a splat emitter.</summary>
    public static readonly int ParticleSplatNormal = Field<System.Numerics.Vector3>("Particle", "splatNormal");
    /// <summary>Splat flag (one byte) and age.</summary>
    public static readonly int ParticleSplat = Field<byte>("Particle", "splat");
    /// <inheritdoc cref="ParticleSplat"/>
    public static readonly int ParticleAge = Field<float>("Particle", "age");
    /// <summary>The three fields only the SIMULATION touches -- velocity, the inherited velocity a
    /// spawn snapshot of the emitter's own motion leaves, and the scalar that decays it toward zero at
    /// <c>(1 - dt)</c> per step. All three pair at delta 0 on <c>Particle::initialize</c> @0x4abbf0 and
    /// <c>Particle::inheritVelocity</c> @0x4ab950, inside the class's identical 0x0..0x77 run.</summary>
    public static readonly int ParticleVel = Field<System.Numerics.Vector3>("Particle", "vel");
    /// <inheritdoc cref="ParticleVel"/>
    public static readonly int ParticleInhVel = Field<System.Numerics.Vector3>("Particle", "inhVel");
    /// <inheritdoc cref="ParticleVel"/>
    public static readonly int ParticleInhDecay = Field<float>("Particle", "inhDecay");
    /// <summary><c>sizeof(Particle)</c>, which is what lets <see cref="CX.Alloy.EmitterSim"/>'s pool
    /// hand <c>Particles</c> the same <c>Particle*</c> array the engine used to. <c>operator new(0x78)</c> in
    /// every one of the four spawn sites on Linux, and on Windows <c>ChunkyParticle</c>'s own field lands at
    /// 0x78, which puts the base class's end there too.</summary>
    public static readonly int ParticleStride = Field("Particle", "stride");

    // ---- MdlNodeTriMesh: the faces the grass binner reads ----

    /// <summary>MdlNodeTriMesh -&gt; how many faces its face array holds, the count
    /// <c>Scene::AddFacesToBins</c> @0x460ef0 walks the engine's own grass source by.</summary>
    public static readonly int MeshFaceCount = Field<int>("MdlNodeTriMesh", "faceCount");

    // ---- Gob: four more fields and one vtable slot ----

    /// <summary>Gob -&gt; its cached bounding box, min at +0x160 and max at +0x16c.
    /// <c>Gob::GetBoundingBox</c> @0x436ee0 is a plain read of exactly these two, no recompute, and it pairs
    /// at delta 0. Only the EXTENT is used (the pair's space is not established, and the extent is the same
    /// either way); it is centred on <see cref="GobPosition"/>, which is unambiguously world.</summary>
    public static readonly int GobBoundsMin = Field<System.Numerics.Vector3>("Gob", "boundsMin");
    /// <inheritdoc cref="GobBoundsMin"/>
    public static readonly int GobBoundsMax = Field<System.Numerics.Vector3>("Gob", "boundsMax");
    /// <summary>Gob -&gt; the attachment link whose chain multiplies a further lerped scale into the gob's
    /// own. Paired three times at delta 0, and the highest Gob field measured.</summary>
    public static readonly int GobAttach = Field<CX.Engine.CAurBehavior>("Gob", "attach");
    /// <summary>CAurBehavior -&gt; the SafePointer&lt;CAurObject&gt; naming the object the behaviour hangs its gob
    /// off: the parent for the five CAurBehaviorAttach* classes (body parts, held items), the follow target
    /// for the camera ones, zero for Navigate. The raw pointer is the SafePointer's first word, and both
    /// constructors write it at the same offset (Linux @0x5a2d50, Windows @0x140053b30).</summary>
    public static readonly int BehaviorTarget = Field<CX.Engine.Gob>("CAurBehavior", "target");

    // ---- the grass classes ----


    /// <summary><c>CAurGrassInfo</c>, 0x54 bytes: 32-char texture name, density, blade height (the quad is
    /// height wide AND height tall), diffuse and ambient colours, and the four 2x2-atlas selection
    /// probabilities. Read live off <c>g_GrassInfo</c>, which a server <c>AddGrassOverride</c> rewrites. The
    /// class's one function, its constructor, is the only anchor to be had.</summary>
    public static readonly int GrassInfoName = Field<byte>("CAurGrassInfo", "name");
    /// <summary>Blades per face in <c>AddTriangle</c> are <c>|cross| * 0.5 * density</c>, i.e. face area
    /// times this.</summary>
    public static readonly int GrassInfoDensity = Field<float>("CAurGrassInfo", "density");
    /// <inheritdoc cref="GrassInfoName"/>
    public static readonly int GrassInfoHeight = Field<float>("CAurGrassInfo", "height");
    /// <inheritdoc cref="GrassInfoName"/>
    public static readonly int GrassInfoDiffuse = Field<System.Numerics.Vector3>("CAurGrassInfo", "diffuse");
    /// <inheritdoc cref="GrassInfoName"/>
    public static readonly int GrassInfoAmbient = Field<System.Numerics.Vector3>("CAurGrassInfo", "ambient");
    /// <inheritdoc cref="GrassInfoName"/>
    public static readonly int GrassInfoProb = Field<float>("CAurGrassInfo", "prob", count: 4);
    /// <inheritdoc cref="GrassInfoName"/>
    public static readonly int GrassInfoInUse = Field<byte>("CAurGrassInfo", "inUse");
    /// <summary>Record size of <see cref="GrassInfoName"/>'s class -- the stride <c>g_GrassInfo</c> is
    /// indexed by. A SIZE, and the one row resting on an ABI argument rather than a reading: the ctor puts
    /// the last member at the same place on both, the largest member is a float, and the class has no base --
    /// and base tail-padding reuse, the whole cause of divergence, needs a base to reuse.</summary>
    public static readonly int GrassInfoStride = Field("CAurGrassInfo", "stride");

    // ---- aurMatrixStack ----

    /// <summary>The engine's software matrix stack: the top matrix's 16 floats at +0x18, and 0x58 bytes to
    /// the next stack (PROJECTION=0, VIEW=1, MODEL=2 inside <c>m_aurMtxStack</c>).
    /// <para>All seven of the class's functions pair and touch nothing outside 0x18..0x57 on either build,
    /// which measures the top AND the stride: the stride is the class's own size.</para></summary>
    public static readonly int MtxStackTop = Field<System.Numerics.Matrix4x4>("aurMatrixStack", "top");
    /// <inheritdoc cref="MtxStackTop"/>
    public static readonly int MtxStackStride = Field("aurMatrixStack", "stride");

    // ---- classes the pass reads that no sweep can pair ----

    /// <summary>The two <c>List&lt;MaterialParameter&gt;</c> the .mtr's declared values reach. Shared first,
    /// instance second, so a per-part override still wins -- the instance list is only SIZED to the shared
    /// count and carries defaults until something overrides. Two function pairs measure it:
    /// <c>Material::InitSharedMaterial</c> and <c>CheckAndBindCustomShader</c>.</summary>
    public static readonly int MatParams = Field<IntPtr>("Material", "params");
    /// <inheritdoc cref="MatParams"/>
    public static readonly int MatParamCount = Field<int>("Material", "paramCount");
    /// <summary>The shared half of <see cref="MatParams"/>. <c>SharedMaterial::Init</c> reads
    /// <c>1d8:4 / 1d0:8</c> on both builds, and Windows <c>ParseField</c> reads the same pair -- a direct
    /// pairing, not neighbour corroboration.</summary>
    public static readonly int SharedParams = Field<IntPtr>("SharedMaterial", "params");
    /// <inheritdoc cref="SharedParams"/>
    public static readonly int SharedParamCount = Field<int>("SharedMaterial", "paramCount");

    /// <summary>One <c>MaterialParameter</c>: name at +0, value at +0x44, type at +0x5c (0 = float),
    /// component count at +0x60 as a ushort, 100 bytes a record. Nothing takes one as <c>this</c>, so it is
    /// read out of <c>SharedMaterial::BindShaderParameters</c> (@0x4c5480 / @0x82aa0), which walks the whole
    /// record byte for byte the same on both.</summary>
    public static readonly int ParamValue = Field<float>("MaterialParameter", "value");
    /// <inheritdoc cref="ParamValue"/>
    public static readonly int ParamType = Field<int>("MaterialParameter", "type");
    /// <inheritdoc cref="ParamValue"/>
    public static readonly int ParamComps = Field<ushort>("MaterialParameter", "comps");
    /// <inheritdoc cref="ParamValue"/>
    public static readonly int ParamStride = Field("MaterialParameter", "stride");

    /// <summary>CNWCArea -&gt; tile grid width (+0xc) and height (+0x10): <c>CNWCArea::LoadBorder</c>
    /// (Linux @0x70a5c0, Windows rva 0x7dea10) multiplies exactly these for the tile count and bounds its
    /// strip loops on them. Width is the row-index MULTIPLIER and height the loop bound on both:
    /// <c>(height - 1) * width</c> is the last row's first tile in either decompilation.</summary>
    public static readonly int AreaTileWidth = Field<int>("CNWCArea", "tileWidth");
    /// <inheritdoc cref="AreaTileWidth"/>
    public static readonly int AreaTileHeight = Field<int>("CNWCArea", "tileHeight");

    /// <summary>A <c>List&lt;T&gt;</c> / <c>CExoArrayList&lt;T&gt;</c> in this engine is {element pointer,
    /// count}: the symbol's own address is the list, not the elements. Both builds, every paired list.</summary>
    public static readonly int ListItems = Field("(abi)", "list.items");
    /// <inheritdoc cref="ListItems"/>
    public static readonly int ListItemCount = Field("(abi)", "list.count");

    // ================= Alloy: the renderer, textures, buffers and shim (#443, batch 3 of #429 section 2) ==
    // Decompiler evidence: a CANDIDATE until probed.

    // ---- CAurTextureBasic (identical 0x28..0xec; #436 read the class by hand, this batch pairs the rest) ----

    /// <summary>The texture a wrapper stands in for; null = the wrapper answers for itself. <c>GetReferencedTexture</c>
    /// is <c>this+0x18 ?: this</c> on both builds (Linux @0x484200, Windows rva 0xebb00).</summary>
    public static readonly int TexReferenced = Field<CX.Engine.CAurTexture>("CAurTexture", "referenced");

    /// <summary>The decoded image buffer. <c>ConstructImage</c> fills it, <c>FreeImage</c> releases it, and
    /// <c>BuildAndStoreTexture</c> refuses without it -- all three read +0x58 on both builds.</summary>
    public static readonly int TexBasicImage = Field<IntPtr>("CAurTextureBasic", "image");

    /// <summary>The GL name the engine bound for a single-cell texture. <c>Reset</c> clears it and
    /// <c>glImageBasic</c> writes it, both at +0x6c on both builds.</summary>
    public static readonly int TexBasicGlId = Field<int>("CAurTextureBasic", "glId");

    /// <summary>The compressed byte count, zero for a sheet that came down the UNCOMPRESSED path.
    /// <c>ConstructImage</c> writes it; <c>BuildAndStoreTexture</c> and <c>GetMemoryUsage</c> read it, at the
    /// same offset on both.</summary>
    public static readonly int TexBasicCompressedSize = Field<int>("CAurTextureBasic", "compressedSize");

    /// <summary>Sheet dimensions and bytes per texel. <c>CheckAttributes</c> reads and rewrites all three
    /// on both builds, which is as clean a pair as this class offers.</summary>
    public static readonly int TexBasicWidth = Field<int>("CAurTextureBasic", "width");
    /// <inheritdoc cref="TexBasicWidth"/>
    public static readonly int TexBasicHeight = Field<int>("CAurTextureBasic", "height");
    /// <inheritdoc cref="TexBasicWidth"/>
    public static readonly int TexBasicBpp = Field<int>("CAurTextureBasic", "bpp");

    /// <summary>The format/kind word, 4 for a PLT. <c>glImageBasic</c> takes the GPU-composite branch on
    /// <c>== 4</c> and nothing else, so this is the ONLY test separating a build Alloy must copy from one it
    /// has already uploaded. <c>FreeImage</c> and <c>glImageBasic</c> read +0x84 on both.</summary>
    public static readonly int TexBasicPltKind = Field<int>("CAurTextureBasic", "pltKind");

    /// <summary><c>uint*</c>, the <c>numX*numY</c> GL names <c>glImageBasic</c> generates, one per cell.
    /// <c>Reset</c> frees and nulls it at +0x50 on both builds.</summary>
    public static readonly int TexBasicCellNames = Field<IntPtr>("CAurTextureBasic", "cellNames");

    /// <summary>The PLT layer scheme (<c>int*</c>) and its <c>short</c> count -- the other half of the
    /// engine's own texture identity. <c>SetScheme</c> writes both and <c>CalculateHashID</c> reads both,
    /// at +0x48/+0xd4 on either build.</summary>
    public static readonly int TexBasicSchemes = Field<IntPtr>("CAurTextureBasic", "schemes");
    /// <inheritdoc cref="TexBasicSchemes"/>
    public static readonly int TexBasicSchemeCount = Field<short>("CAurTextureBasic", "schemeCount");

    /// <summary>The <c>short</c> atlas grid the engine de-atlases into one GL texture per cell.
    /// <c>Reset</c> and the destructor read both on both builds (MSVC emits them in the other order, which
    /// is scheduling, not layout).</summary>
    public static readonly int TexBasicNumX = Field<short>("CAurTextureBasic", "numX");
    /// <inheritdoc cref="TexBasicNumX"/>
    public static readonly int TexBasicNumY = Field<short>("CAurTextureBasic", "numY");

    /// <summary>The mean-alpha cache and the animation controller pointer. The constructor writes the whole
    /// 0x28..0x37 region on both builds (Linux as two 8-byte stores, Windows as four dwords),
    /// <c>ConstructImage</c> rewrites the mean and <c>ParseField</c> walks the controller, at both
    /// ends.</summary>
    public static readonly int TexBasicAlphaMean = Field<float>("CAurTextureBasic", "alphaMean");
    /// <inheritdoc cref="TexBasicAlphaMean"/>
    public static readonly int TexBasicController = Field<IntPtr>("CAurTextureBasic", "controller");

    /// <summary>The RESOLVED texture name -- <c>char[0x20]</c> that <c>LoadImage</c> fills and
    /// <c>CAurTexture::Restore</c> re-acquires by, stable across a delete/rebuild, which is what makes it an
    /// identity. NOT <see cref="TexBasicName"/>: there are two 32-byte name fields, the requested name and
    /// this one, and both constructors write both runs.</summary>
    public static readonly int TexBasicResolvedName = Field<byte>("CAurTextureBasic", "resolvedName");

    /// <summary>The four state bytes <c>UnbuiltDiag</c> reads: cube map, image constructed, "no image and no
    /// controller", and never-build. <c>Reset</c> writes 0xe6/0xe7 (Windows as ONE 2-byte store over the
    /// pair), <c>BuildAndStoreTexture</c> reads 0xe6/0xe8 and <c>glImageBasic</c> 0xe3 -- all on both
    /// builds.</summary>
    public static readonly int TexBasicFlagCube = Field<byte>("CAurTextureBasic", "flagCube");
    /// <inheritdoc cref="TexBasicFlagCube"/>
    public static readonly int TexBasicFlagBuilt = Field<byte>("CAurTextureBasic", "flagBuilt");
    /// <inheritdoc cref="TexBasicFlagCube"/>
    public static readonly int TexBasicFlagNoImage = Field<byte>("CAurTextureBasic", "flagNoImage");
    /// <inheritdoc cref="TexBasicFlagCube"/>
    public static readonly int TexBasicFlagNeverBuild = Field<byte>("CAurTextureBasic", "flagNeverBuild");
    /// <summary>The byte <c>AurTextureBuildAndStoreAll</c> @0x48e680 tests per queued entry -- non-zero is
    /// skipped (not built) and still dropped with the rest when the count goes to 0. Both drains read it
    /// (Windows rva 0xe6910); its writer was not chased.</summary>
    public static readonly int TexBasicFlagNoDrain = Field<byte>("CAurTextureBasic", "flagNoDrain");
    /// <summary>The TXI <c>filerange</c> count -- non-zero makes <c>LoadImage</c> @0x487980 stack
    /// <c>%s%d</c> sub-files instead of reading the resolved name once (Windows RVA 0xEC570, identical).</summary>
    public static readonly int TexBasicFileRange = Field<short>("CAurTextureBasic", "fileRange");
    /// <summary>The TXI bump-map flag -- <c>CheckAttributes</c> @0x485d70 discards a bump image of more
    /// than one byte per pixel through <c>FreeImage</c> (Windows: inlined in <c>ConstructImage</c>, identical).</summary>
    public static readonly int TexBasicFlagBump = Field<byte>("CAurTextureBasic", "flagBump");
    /// <summary>How <c>FreeImage</c> @0x485140 frees <see cref="TexBasicImage"/> -- non-zero through
    /// <c>AurReleaseRaster</c>, zero through the engine's <c>delete[]</c> (<c>AurTextureFreeImage</c> @0x4850f0).
    /// <c>LoadImage</c> sets it whenever the decoder slot answered (Windows RVA 0xEC570, identical).</summary>
    public static readonly int TexBasicFlagRasterRelease = Field<byte>("CAurTextureBasic", "flagRasterRelease");

    // ---- CAurTexture's vtable: the ten accessors TexScan reads a sheet through (#219) ----
    // All -8 for #433's virtual-destructor reason EXCEPT GetCompressedSize(), where MSVC's overload
    // REVERSAL cancels the shift exactly. That is the trap #433 named, caught here by measuring rather
    // than by applying the rule: tools/abi/vtable-slots.py CAurTexture prints both tables.

    /// <summary><c>GetImage()</c> -- the pixel pointer every scan starts from.</summary>
    public static readonly int TexGetImageSlot = Field("CAurTexture", "vtbl.GetImage", Expect.VtblSlot, sig: "IntPtr()");
    /// <summary><c>GetWidth()</c> / <c>GetHeight()</c> / <c>GetBPP()</c> -- the sheet's shape.</summary>
    public static readonly int TexGetWidthSlot = Field("CAurTexture", "vtbl.GetWidth", Expect.VtblSlot, sig: "int()");
    /// <inheritdoc cref="TexGetWidthSlot"/>
    public static readonly int TexGetHeightSlot = Field("CAurTexture", "vtbl.GetHeight", Expect.VtblSlot, sig: "int()");
    /// <inheritdoc cref="TexGetWidthSlot"/>
    public static readonly int TexGetBppSlot = Field("CAurTexture", "vtbl.GetBPP", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetNumX()</c> / <c>GetNumY()</c> -- the atlas grid an uncompressed sheet is cut on.</summary>
    public static readonly int TexGetNumXSlot = Field("CAurTexture", "vtbl.GetNumX", Expect.VtblSlot, sig: "int()");
    /// <inheritdoc cref="TexGetNumXSlot"/>
    public static readonly int TexGetNumYSlot = Field("CAurTexture", "vtbl.GetNumY", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetCompressedSize()</c>, the no-argument overload -- and the one slot in this table that
    /// does NOT move. MSVC emits the overload set <c>(int,int)</c>-then-<c>()</c> where Itanium emits
    /// <c>()</c>-then-<c>(int,int)</c>, so the swap gives back exactly the pointer the virtual destructor
    /// took away. Identify it by signature; "the Nth GetCompressedSize" is meaningless.</summary>
    public static readonly int TexCompressedSizeSlot = Field("CAurTexture", "vtbl.GetCompressedSize", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetNumMipHeaderBytes()</c> -- the header run to skip before the first texel.</summary>
    public static readonly int TexHeaderSkipSlot = Field("CAurTexture", "vtbl.GetNumMipHeaderBytes", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetMipMap()</c>.</summary>
    public static readonly int TexMipMapSlot = Field("CAurTexture", "vtbl.GetMipMap", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetClamp()</c> -- the wrap word: bit 0 clamps S, bit 1 clamps T, clear repeats.</summary>
    public static readonly int TexClampSlot = Field("CAurTexture", "vtbl.GetClamp", Expect.VtblSlot, sig: "int()");
    /// <summary><c>GetFilter()</c> -- non-zero is linear filtering, zero nearest.</summary>
    public static readonly int TexFilterSlot = Field("CAurTexture", "vtbl.GetFilter", Expect.VtblSlot, sig: "byte()");
    /// <summary><c>GetCompressedSize(int, int)</c> -- the byte size of one compressed level of that shape.</summary>
    public static readonly int TexLevelSizeSlot = Field("CAurTexture", "vtbl.GetLevelSize", Expect.VtblSlot, sig: "int(int w, int h)");
    /// <summary><c>GetCompressionFormat()</c> -- the index into <c>textureFormatTranslationTable</c>
    /// @0x12f5080 where 7 = DXT1 and 8 = DXT5.</summary>
    public static readonly int TexFormatSlot = Field("CAurTexture", "vtbl.GetCompressionFormat", Expect.VtblSlot, sig: "int()");

    // ---- Scene's vtable: the slots RspShim calls through (#132/#232/#233/#235) ----
    // Displacements from the loaded vptr, exactly as Scene::RenderSinglePass uses them. All -8.

    /// <summary><c>Scene::DoBinBucket()</c> -- the per-bucket draw RSP runs for each of the sixteen.</summary>
    public static readonly int SceneDoBinBucketSlot = Field("Scene", "vtbl.DoBinBucket", Expect.VtblSlot, sig: "void()");
    /// <summary><c>Scene::DoEmitterBucket()</c>.</summary>
    public static readonly int SceneDoEmitterBucketSlot = Field("Scene", "vtbl.DoEmitterBucket", Expect.VtblSlot, sig: "void()");

    // ---- the Scene highlight list, and the gob flag the walk reads (#232) ----

    /// <summary>The gob byte <c>Scene::DoHighlightGob</c> tests before recursing into attached children.
    /// <c>Gob::SetPropagateHighlightEffects</c> is its only writer on either build, which is also what
    /// NAMES it -- it is not the gob's own visible byte.</summary>
    public static readonly int GobPropagateHilite = Field<byte>("Gob", "propagateHilite");

    // ---- CX-95: the GUI scene path ----

    /// <summary>The scene's NUL-terminated name, <c>"sceneGUI_&lt;panel&gt;"</c> for a panel scene.
    /// <c>Scene::RenderOnlyGobs</c> strcasecmp's it at this offset on both builds (Linux @0x46837c
    /// <c>lea 0xf0(%rbx)</c>, Windows rva 0xcfaf5 <c>lea rcx,[rbx+0xf0]</c>) to pick its two lit scenes.</summary>
    public static readonly int SceneName = Field<byte>("Scene", "name");

    /// <summary>The three fields of nuklear's <c>nk_context</c> that its flush touches, identical on both
    /// builds: <c>delta_time_seconds</c>, which <c>nk_sdl_render</c> stores first, and the
    /// <c>cmd_count</c>/<c>cmd_offset</c> pair inside <c>ctx-&gt;draw_list</c> that
    /// <c>nk__draw_list_begin</c> @0xde0e60 reads.</summary>
    public static readonly int NkCtxDeltaTime = Field<float>("NkContext", "deltaTime");
    /// <inheritdoc cref="NkCtxDeltaTime"/>
    public static readonly int NkCtxDrawCmdCount = Field<int>("NkContext", "drawCmdCount");
    /// <inheritdoc cref="NkCtxDeltaTime"/>
    public static readonly int NkCtxDrawCmdOffset = Field<long>("NkContext", "drawCmdOffset");

    /// <summary>More of <c>nk_context</c>, identical on both builds: the queue's base pointer and end offset, the window list head and the frame seq.</summary>
    public static readonly int NkCtxMemPtr = Field<IntPtr>("NkContext", "memPtr");
    public static readonly int NkCtxMemAllocated = Field<ulong>("NkContext", "memAllocated");
    public static readonly int NkCtxWindowBegin = Field<IntPtr>("NkContext", "windowBegin");
    public static readonly int NkCtxSeq = Field<uint>("NkContext", "seq");
    /// <summary><c>nk_window</c>, read on Linux and shared by the Windows link pass (the name and bounds follow from the struct order): a window equals the context's <c>seq</c> when begun this frame; its name is the id a NUI server gave it; bit 0x4000 of flags is HIDDEN.</summary>
    public static readonly int NkWinSeq = Field<uint>("NkWindow", "seq");
    public static readonly int NkWinName = Field<byte>("NkWindow", "name", count: 64);
    public static readonly int NkWinFlags = Field<uint>("NkWindow", "flags");
    public static readonly int NkWinBounds = Field<float>("NkWindow", "bounds", count: 4);
    /// <summary>The window's command buffer: <c>begin</c> and <c>end</c> bound its commands in the queue (offsets), <c>last</c> is its last in the main chain.</summary>
    public static readonly int NkWinBufBegin = Field<ulong>("NkWindow", "bufBegin");
    public static readonly int NkWinBufEnd = Field<ulong>("NkWindow", "bufEnd");
    public static readonly int NkWinBufLast = Field<ulong>("NkWindow", "bufLast");
    public static readonly int NkWinNext = Field<IntPtr>("NkWindow", "next");

    // ---- CNWCAnimBase: the highlight CHANNELS (#336) ----
    // No CNWC* class is name-exported on Windows, so the class sweep dumps it EMPTY. #446 took #420's RVA
    // path instead: CNWCAnimBase::RefreshHilite is Linux @0x9cb260 / Windows rva 0x966170, paired on its own
    // ExoLog line ("nwcanimbase.cpp", 0x123a, "Attempting to unhighlight a gob in a null scene"), and all
    // three offsets are read off that one body on each build. No probe: Hilite writes the global
    // HiliteEnabled into the active flag rather than a literal 1, and a fresh CNWCAnimBase has every channel
    // zeroed -- a Byte01 here would pass on any offset that happens to be zero, and a probe that cannot fail
    // is not a probe.

    /// <summary>A hilite is written into one of five channel slots -- active flag at +0x9c[ch], colour at
    /// +0x60[ch] (12 bytes), "also add a glow gob" at +0xb0[ch] -- and <c>RefreshHilite</c> takes the LOWEST
    /// active slot as the winner. Tab and mouseover arrive on channel 2, every VFX on 3, which is why a Tab
    /// over a glowing creature shows the Tab colour. The Linux constructor writes +0x9c and +0xc8.</summary>
    public static readonly int AnimHiliteActive = Field<int>("CNWCAnimBase", "hiliteActive", count: 5);
    /// <inheritdoc cref="AnimHiliteActive"/>
    public static readonly int AnimHiliteGlow = Field<int>("CNWCAnimBase", "hiliteGlow", count: 5);
    /// <summary>CNWCAnimBase -&gt; its <c>Gob*</c>: the one the winning hilite channel is published against
    /// (<c>RefreshHilite</c> guards the whole body on it), and the one <c>CNWCAnimBase::SetPosition</c> @0x9c9d60
    /// / Windows rva 0x9680a0 forwards to.</summary>
    public static readonly int AnimGob = Field<CX.Engine.Gob>("CNWCAnimBase", "gob");

    // ---- GLRender::m_shaderExposedRuntimeData (#123/#124/#347) ----
    // The struct the engine's own SetUniforms uploads its scalar shader inputs from. Nothing takes it as
    // `this`, so it is read here the way #441 read the fade fields: off GLRender::SetUniforms decompiled on
    // both builds (@0x4ccbf0 / @0xb8380). The symbol is exported at Linux 0x19e1ea0 and Windows rva
    // 0x128ea10, and every displacement below appears in SetUniforms on BOTH builds at the SAME offset --
    // the field-by-field pairing this batch could not get out of the PROG_FIXED slot map alone.

    // #352: the module calendar the content post chain reads (rays/flare derive the sun from it). Paired
    // by NAME through ConnectShaderData's slot map: slot +0xb08 is "moduleHour" and GLRender::SetUniforms feeds it the
    // struct's first int; +0xb04 "moduleDay" <- +0x04, +0xb00 "moduleMonth" <- +0x08, +0xb0c
    // "moduleTimeIntoTransition" <- +0x10 (float). Identical displacements in the Windows SetUniforms
    // (@0xb8380, _m_shaderExposedRuntimeData rva 0x128ea10).
    /// <summary><c>moduleHour</c>, the calendar hour the shaders see.</summary>
    public static readonly int RtModuleHour = Field<int>("ShaderExposedRuntimeData", "moduleHour");
    /// <summary><c>moduleDay</c>.</summary>
    public static readonly int RtModuleDay = Field<int>("ShaderExposedRuntimeData", "moduleDay");
    /// <summary><c>moduleMonth</c>.</summary>
    public static readonly int RtModuleMonth = Field<int>("ShaderExposedRuntimeData", "moduleMonth");
    /// <summary><c>moduleTimeIntoTransition</c> (float), seconds into the current hour transition.</summary>
    public static readonly int RtModuleTimeIntoTransition = Field<float>("ShaderExposedRuntimeData", "moduleTimeIntoTransition");

    // CX-88: four more of the same struct, for the sky stage Alloy now compiles itself. Paired the same way
    // -- by NAME through ConnectShaderData's slot map, then by the displacement SetUniforms feeds that slot
    // from: +0xafc is "moduleYear" <- +0x0c, +0xaf0 "moduleDawnHour" <- +0x1c, +0xaf4 "moduleDuskHour" <-
    // +0x20, +0xb1c "areaWeatherDensity" <- +0x38 (a float; the int at +0x34 beside it is areaWeatherType and
    // nothing here reads it). Every one of the four appears at the SAME displacement in the Windows
    // SetUniforms (@0xb8380, m_shaderExposedRuntimeData rva 0x128ea10) -- read off the four rip-relative
    // loads at 0x1400b8711/8727/8753 and the movss at 0x1400b8827 -- and the pre-existing areaFlags row at
    // +0x3c, uploaded from the same run, is the cross-check that the pairing did not slip a field.
    /// <summary><c>moduleYear</c>: the content sky's lunar phase and star seed run off it.</summary>
    public static readonly int RtModuleYear = Field<int>("ShaderExposedRuntimeData", "moduleYear");
    /// <summary><c>moduleDawnHour</c> / <c>moduleDuskHour</c>: the module's day boundaries, which is what a
    /// sky stage turns the calendar hour into a sun elevation with.</summary>
    public static readonly int RtModuleDawnHour = Field<int>("ShaderExposedRuntimeData", "moduleDawnHour");
    /// <inheritdoc cref="RtModuleDawnHour"/>
    public static readonly int RtModuleDuskHour = Field<int>("ShaderExposedRuntimeData", "moduleDuskHour");
    /// <summary><c>areaWeatherDensity</c> (float), the engine's own cover value.</summary>
    public static readonly int RtAreaWeatherDensity = Field<float>("ShaderExposedRuntimeData", "areaWeatherDensity");

    /// <summary>Time of day, 0..1 -- what the sky and the wind phase run off.</summary>
    public static readonly int RtTimeOfDay = Field<int>("ShaderExposedRuntimeData", "timeOfDay");
    /// <summary>The area wind vector.</summary>
    public static readonly int RtAreaWind = Field<System.Numerics.Vector3>("ShaderExposedRuntimeData", "areaWind");
    /// <summary>The area flag word the roof-fade and interior tests read.</summary>
    public static readonly int RtAreaFlags = Field<int>("ShaderExposedRuntimeData", "areaFlags");
    /// <summary>The controlled character's position.</summary>
    public static readonly int RtPlayerPos = Field<System.Numerics.Vector3>("ShaderExposedRuntimeData", "playerPos");
    /// <summary>The camera EYE position.</summary>
    public static readonly int RtCamPos = Field<System.Numerics.Vector3>("ShaderExposedRuntimeData", "camPos");
    /// <summary>Camera pitch and player-camera distance -- the keyhole aperture's inputs.</summary>
    public static readonly int RtCamPitch = Field<float>("ShaderExposedRuntimeData", "camPitch");
    /// <inheritdoc cref="RtCamPitch"/>
    public static readonly int RtCamDist = Field<float>("ShaderExposedRuntimeData", "camDist");
    /// <summary>The camera PIVOT, uploaded under the name <c>cameraFocus</c>. Not the eye
    /// (<see cref="RtCamPos"/>): in chase cam the pivot sits on the controlled character at roughly chest
    /// height, which is what content measures a sight range against.</summary>
    public static readonly int RtCamFocus = Field<System.Numerics.Vector3>("ShaderExposedRuntimeData", "camFocus");

    // ---- the rest ----



    /// <summary>Stride between the texture slots of a <c>Material</c> -- a <c>SafePointer</c>, pointer plus
    /// a refcount int. The constructor writes slots at 0x00/0x10/../0x60 on both builds and Windows
    /// <c>ClearTextures</c> walks each one's +8 refcount, so 0x10 is measured rather than assumed.</summary>
    public static readonly int MatSlotStride = Field("Material", "slotStride");

    /// <summary>Where a <c>SharedMaterial</c>'s own eleven texture slots begin -- they win over the
    /// Material's three. <c>SharedMaterial::BindAllStandardTextures</c> reads +0xd8 on both builds; the
    /// stride between slots is <see cref="MatSlotStride"/>, measured on the Material array.</summary>
    public static readonly int SharedSlot0 = Field("SharedMaterial", "slot0");

    /// <summary><c>CAuroraTTFTexture</c>: underlying <c>CResTTF*</c> (inherited from <c>CResHelper</c> at +0x8 on both builds).</summary>
    public static readonly int AuroraTtfRes = Field<CX.Engine.CRes>("CAuroraTTFTexture", "res");

    /// <summary><c>sizeof(CRes)</c> -- what <c>CExoResMan::Get</c> passes to operator new. Both
    /// constructors' highest write is <c>0x58:8</c>, so the object is 0x60 on both.</summary>
    public static readonly int SizeOfCRes = Field("CRes", "sizeof");
    /// <summary><c>CRes::GetData</c> and <c>CRes::GetSize</c> -- the raw file bytes of a serviced .shd and
    /// their length. One-line accessors reading +0x20 and +0x30 on both builds: the cleanest pair in the
    /// batch.</summary>
    public static readonly int CResData = Field<IntPtr>("CRes", "data");
    /// <inheritdoc cref="CResData"/>
    public static readonly int CResSize = Field<int>("CRes", "size");
    /// <summary><c>CRes</c> carries no restype of its own; it points at its key-table entry, whose
    /// restype is a ushort (<c>CExoKeyTable::FindKey</c>, entry stride 0x38). Same offsets on both builds.</summary>
    public static readonly int CResKeyEntry = Field<IntPtr>("CRes", "keyEntry");
    /// <summary><c>CRes</c> status flags word; bit 2 (<c>0x04</c>) marks the resource serviced after
    /// <see cref="CResOnResourceServicedSlot"/> succeeds. Identical displacement on Linux and Windows.</summary>
    public static readonly int CResStatus = Field<uint>("CRes", "status");
    /// <summary><c>CRes</c> demand reference count (<c>CRes::GetDemands</c> reads <c>*(ushort*)(this + 0x8)</c> on both builds).</summary>
    public static readonly int CResDemands = Field<ushort>("CRes", "demands");
    /// <summary><c>CResWave</c> compressed flag (<c>CResWave::IsCompressed</c> reads <c>*(int*)(this + 0x60)</c> on both builds:
    /// set to 1 by <c>OnResourceServiced</c> after decoding a <c>BMU V1.0</c> MP3 payload into RIFF/WAVE PCM).</summary>
    public static readonly int CResWaveCompressed = Field<int>("CResWave", "compressed");
    /// <summary>Virtual slot of <c>CRes::OnResourceServiced()</c>: Linux +0x28 (two destructor slots), Windows +0x20
    /// (one destructor slot). Measured off both <c>CExoResMan::ServiceFromManifest</c> bodies.</summary>
    public static readonly int CResOnResourceServicedSlot = Field("CRes", "vtbl.OnResourceServiced", Expect.VtblSlot, sig: "int()");
    /// <summary>The first int of the 16-byte <c>RESID</c> a <c>CRes</c> carries -- the container the
    /// resource is read from. <c>CExoResMan::Demand</c> (Linux @0x53ae70 / Windows rva 0x18ef90) dispatches
    /// on it: 0 nowhere, 1 KEY/BIF, 2 ERF/hak/mod, 3 loose, 5 NWSync. NOT the table kind, which
    /// <c>BuildNewTable</c> @0x5345a0 writes with 2 and 3 the other way round.</summary>
    public static readonly int CResSourceKind = Field<int>("CRes", "sourceKind");
    /// <inheritdoc cref="CResKeyEntry"/>
    public static readonly int KeyEntryResType = Field<ushort>("CKeyTableEntry", "resType");
    /// <summary>The entry's 16-byte resref leads it (<c>CExoKeyTable::FindKey</c> compares the entry itself as a
    /// <c>CResRef</c>, Linux @0x631340 / Windows RVA 0x18AD70).</summary>
    public static readonly int KeyEntryResRef = Field<byte>("CKeyTableEntry", "resRef", count: 16);
    /// <summary><c>Hash::SHA1</c> is <c>{ bool empty; byte raw[20]; char hex[41]; }</c>. Its constructor
    /// @0x534cd0 sets the flag, hex-encodes the raw bytes and clears the flag only once 40 digits parsed, so
    /// <c>empty</c> is INVERTED (non-zero = no hash). Same offsets on Windows, where
    /// <c>CExoResMan::AddManifest</c> rva 0x18e7a0 tests and reads the same two.</summary>
    public static readonly int Sha1Empty = Field<byte>("Sha1", "empty");
    /// <inheritdoc cref="Sha1Empty"/>
    public static readonly int Sha1Hex = Field<byte>("Sha1", "hex", count: 41);

    /// <summary>The live <c>CRes*</c> of an entry, or null. <c>CExoKeyTable::GetRes</c> returns exactly
    /// <c>*(CRes**)(entry+0x18)</c> on Linux @0x531430 and Windows RVA 0x18B1C0. A non-null one means the bytes
    /// are already in memory, so a worker must not read the file for them.</summary>
    public static readonly int KeyEntryRes = Field<IntPtr>("CKeyTableEntry", "res");
    /// <summary>The 16-byte <c>RESID</c> -- <c>[0]</c> source kind (1 BIF, 2 ERF/HAK, 3 loose file,
    /// 5 NWSync), <c>[1]</c> file index in the table's file array, <c>[2]</c> the owning table's id,
    /// <c>[3]</c> the entry index inside that file. <c>CExoKeyTable::GetResID</c> copies both halves from
    /// <c>entry+0x20</c> on Linux @0x531460 and Windows RVA 0x18B1E0.</summary>
    public static readonly int KeyEntryResId = Field<uint>("CKeyTableEntry", "resId", count: 4);
    /// <summary>The table's container kind -- 1 KEY, 2 directory, 3 ERF, 5 manifest, which is what
    /// <c>CExoResMan::Exists</c> answers and what the texture-format race compares.
    /// <c>CExoKeyTable::BuildNewTable</c> writes <c>+0x20</c> in all four branches, Linux @0x5345a0 and
    /// Windows RVA 0x18A690.</summary>
    public static readonly int KeyTableKind = Field<int>("CExoKeyTable", "kind");
    /// <summary>The table's alias name (<c>"HAK:foo"</c>, <c>"OVERRIDE:"</c>, an NWSync manifest sha1) as a
    /// <c>CExoString</c>; <see cref="SymbolMap.AliasResolveFileName"/> turns it into a filesystem path.
    /// <c>BuildNewTable</c> initialises it at <c>+0x28</c> on both builds.</summary>
    public static readonly int KeyTableName = Field<IntPtr>("CExoKeyTable", "name");
    /// <summary>The table's array of <c>CExoResFile*</c> (KEY) or <c>CExoEncapsulatedFile*</c> (ERF).
    /// Every <c>ServiceFrom*</c> indexes <c>*(void**)(table+0x50)</c> on both builds.</summary>
    public static readonly int KeyTableFiles = Field<IntPtr>("CExoKeyTable", "files");
    /// <summary>A BIF's alias name (<c>"HD0LOCINSTALL:data/nwn_base"</c>, no extension) and its parsed
    /// variable-resource table. <c>CExoResFile::LoadHeader</c> hands <c>this+8</c> to <c>CExoFile</c> on both
    /// builds; the entry array is <c>+0x40</c> on Linux @0x52f460 and <c>+0x48</c> on Windows RVA 0x18BD80 --
    /// the one layout divergence in this batch, read straight off both <c>ReadResource</c> bodies.</summary>
    public static readonly int ResFileName = Field<IntPtr>("CExoResFile", "name");
    /// <inheritdoc cref="ResFileName"/>
    public static readonly int ResFileEntries = Field<IntPtr>("CExoResFile", "entries");
    /// <summary>A hak/mod/erf's alias name (copied verbatim from <see cref="KeyTableName"/> by
    /// <c>AddEncapsulatedContents</c>) and its resource list. Both <c>+0x08</c> and <c>+0x50</c> on Linux
    /// @0x5340c0 and Windows RVA 0x18CA10.</summary>
    public static readonly int EncapFileName = Field<IntPtr>("CExoEncapsulatedFile", "name");
    /// <inheritdoc cref="EncapFileName"/>
    public static readonly int EncapFileEntries = Field<IntPtr>("CExoEncapsulatedFile", "entries");
    /// <summary>One <c>CSteam::InstalledMod</c> record in <c>CExoArrayList&lt;CSteam::InstalledMod&gt;</c>.
    /// <c>CSteam::InstalledMod::~InstalledMod</c> (@0x599610) and
    /// <c>CExoArrayList&lt;CSteam::InstalledMod&gt;::SetSize</c> (@0x5a2940) measure stride <c>0x48</c> and three
    /// <c>CExoString</c> fields at <c>+0x08</c>, <c>+0x18</c>, <c>+0x28</c>; all fields are naturally aligned,
    /// identical on Linux and Windows.</summary>
    public static readonly int InstalledModStride = Field("CSteamInstalledMod", "stride");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModId = Field<ulong>("CSteamInstalledMod", "id");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModPath = Field<IntPtr>("CSteamInstalledMod", "path");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModTitle = Field<IntPtr>("CSteamInstalledMod", "title");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModDesc = Field<IntPtr>("CSteamInstalledMod", "desc");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModState = Field<uint>("CSteamInstalledMod", "state");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModTimeUpdated = Field<uint>("CSteamInstalledMod", "timeUpdated");
    /// <inheritdoc cref="InstalledModStride"/>
    public static readonly int InstalledModSize = Field<ulong>("CSteamInstalledMod", "size");
    /// <summary>One BIF variable-resource entry, as <c>CExoResFile::LoadHeader</c> expands it -- a
    /// <c>V1</c> file's 16 on-disk bytes plus a zero compressed flag and the size repeated, or a <c>E1</c>
    /// file's 0x18 bytes verbatim. <c>ReadResource</c> seeks to <c>+4</c>, reads <c>+8</c> bytes, and takes the
    /// compressed branch when <c>+0x10</c> is 1, decompressing to <c>+0x14</c>. Identical on both builds.</summary>
    public static readonly int BifEntryStride = Field("BiffVarResEntry", "stride");
    /// <inheritdoc cref="BifEntryStride"/>
    public static readonly int BifEntryOffset = Field<int>("BiffVarResEntry", "offset");
    /// <inheritdoc cref="BifEntryStride"/>
    public static readonly int BifEntryStored = Field<int>("BiffVarResEntry", "storedSize");
    /// <inheritdoc cref="BifEntryStride"/>
    public static readonly int BifEntryCompressed = Field<int>("BiffVarResEntry", "compressed");
    /// <inheritdoc cref="BifEntryStride"/>
    public static readonly int BifEntryPlain = Field<int>("BiffVarResEntry", "plainSize");
    /// <summary>One ERF/HAK resource-list entry. <c>CExoEncapsulatedFile::ReadResource</c> seeks to
    /// <c>+0</c>, reads <c>+4</c> bytes, takes the compressed branch on <c>+8 == 1</c> and decompresses to
    /// <c>+0xc</c> (what <c>GetResourceSize</c> returns). Identical on both builds.</summary>
    public static readonly int ErfEntryStride = Field("ErfResListEntry", "stride");
    /// <inheritdoc cref="ErfEntryStride"/>
    public static readonly int ErfEntryOffset = Field<int>("ErfResListEntry", "offset");
    /// <inheritdoc cref="ErfEntryStride"/>
    public static readonly int ErfEntryStored = Field<int>("ErfResListEntry", "storedSize");
    /// <inheritdoc cref="ErfEntryStride"/>
    public static readonly int ErfEntryCompressed = Field<int>("ErfResListEntry", "compressed");
    /// <inheritdoc cref="ErfEntryStride"/>
    public static readonly int ErfEntryPlain = Field<int>("ErfResListEntry", "plainSize");
    /// <summary><c>CExoBase</c> -&gt; the <c>CExoAliasList*</c> every path resolution goes through.
    /// <c>BuildNewTable</c> and <c>CExoAliasListInternal::ResolveFileName</c> both load
    /// <c>*(CExoAliasList**)(g_pExoBase+0x20)</c> on both builds.</summary>
    public static readonly int ExoBaseAliasList = Field<CX.Engine.CExoAliasList>("CExoBase", "aliasList");
    /// <summary>How many <c>CNWTileData</c> records a loaded tileset has -- the bound
    /// <c>CNWTileSet::GetTileData(int)</c> tests before indexing its array (Linux @0x5e10d0 <c>+0x4c</c>,
    /// Windows rva 0x2c67d0 <c>+0x54</c>, one EXOWARNING past it), so the model-prefetch walk stops here
    /// instead of probing for the end.</summary>
    public static readonly int TileSetTileCount = Field<int>("CNWTileSet", "tileCount");
    /// <summary>CNWTileSet -&gt; the area's HEIGHT STEP, the multiplier <c>CNWCArea::LoadArea</c> applies to
    /// a tile record's height index. A field, not a call: <c>CNWTileSet::GetHeightTransition</c> @0x5e10c0 is
    /// one load and the Windows export (rva 0x2c67c0) the same load 8 bytes higher -- the delta
    /// <see cref="TileSetTileCount"/> also has, so both were read and neither assumed.</summary>
    public static readonly int TileSetHeightTransition = Field<float>("CNWTileSet", "heightTransition");

    /// <summary>The 0x38-byte helper <c>GetCompressedRaster</c> leaks as the owner of a DDS it hands
    /// out (the pointer stored 8 bytes before the resource) holds its <c>CRes*</c> here --
    /// <c>LoadCompressedTexture</c> @0x1133ab0 / Windows RVA 0xF3100 both demand <c>*(CRes**)(this+0x18)</c>.</summary>
    public static readonly int DdsHelperRes = Field<IntPtr>("CAuroraCompressedTextureDDS", "res");
    /// <summary><c>CResTGA</c>'s parse state, set by <c>OnResourceServiced</c> (@0x1154a60 / Windows rva
    /// 0x1a4730, which read and write the same offsets): the header (the resource bytes), the colour map, the
    /// pixels (in place, or a fresh RLE buffer) and the parsed latch.</summary>
    public static readonly int TgaHeader = Field<IntPtr>("CResTGA", "header");
    /// <inheritdoc cref="TgaHeader"/>
    public static readonly int TgaColorMap = Field<IntPtr>("CResTGA", "colorMap");
    /// <inheritdoc cref="TgaHeader"/>
    public static readonly int TgaPixels = Field<IntPtr>("CResTGA", "pixels");
    /// <inheritdoc cref="TgaHeader"/>
    public static readonly int TgaParsed = Field<int>("CResTGA", "parsed");
    /// <summary>Ownership: the rest of <c>OnResourceServiced</c>'s writes, same offsets on both OSes.
    /// <c>owned</c> = the pixels are a <c>new[]</c> rather than the resource's own, <c>colorMapped</c> (TGA
    /// type 1/9), <c>compressed</c> (9/10), <c>size</c> the pixel bytes and <c>srcSize</c> the file span an
    /// RLE image was read from.</summary>
    public static readonly int TgaOwned = Field<int>("CResTGA", "owned");
    /// <inheritdoc cref="TgaOwned"/>
    public static readonly int TgaColorMapped = Field<int>("CResTGA", "colorMapped");
    /// <inheritdoc cref="TgaOwned"/>
    public static readonly int TgaCompressed = Field<int>("CResTGA", "compressed");
    /// <inheritdoc cref="TgaOwned"/>
    public static readonly int TgaSize = Field<int>("CResTGA", "size");
    /// <inheritdoc cref="TgaOwned"/>
    public static readonly int TgaSrcSize = Field<int>("CResTGA", "srcSize");

    // ---- the camera flags ----

    /// <summary>CNWCModule -&gt; the <c>CAMERA_FLAG_*</c> bitmask the server's <c>SetCameraFlags</c> lands in;
    /// bit <see cref="CameraFlagDisableCollision"/> is what <c>UpdateCameraCollision</c> tests. Paired on
    /// that function: Linux @0x7dce30 and Windows rva 0x7d07d0 both read <c>+0x140 == 0 &amp;&amp;
    /// (byte)+0x2bc &amp; 2</c> before dispatching on <c>CClientOptions+0x1d</c>.</summary>
    public static readonly int ModuleCameraFlags = Field<int>("CNWCModule", "cameraFlags");

    // ---- camera-relative drive (#540): UpdateDriveMode's own fields. Linux @0x65f780 and Windows rva 0x6f1e40
    //      read every one of these at the SAME offsets (one decompile per build, tools/ghidra/DecompOne.java);
    //      the creature rows below are the two the function gates on, shifted -0x20 on Windows like `plated`. ----

    /// <summary>CClientExoAppInternal -&gt; "drive input changed" latch (int 0/1): HandleInputEvent raises it on
    /// any drive key edge, UpdateDriveMode sends <c>DriveControl</c> while it is up and clears it. No Byte01
    /// probe: the ctor zeroes +0x1b4.. but never +0x1b0, so before the first UpdateDriveMode returns it holds heap
    /// garbage and a probe there fails at random (the "camera drive stopped working" of 2026-09-16).</summary>
    public static readonly int InternalDriveChanged = Field<int>("CClientExoAppInternal", "driveChanged");
    /// <summary>CClientExoAppInternal -&gt; the walk-forward key (int 0/1): keymap action 0x59 "Drive Mode Forward",
    /// held like the six below (press/release, release aborts). UpdateDriveMode reads it only while
    /// <see cref="InternalDriveKeys"/>[0] is clear and then flags walk (0x01), or run (0x03) when
    /// <c>CClientOptions::m_bAlwaysRun</c> (<c>[[app]+4]</c>) is set. Not an auto-run toggle.</summary>
    public static readonly int InternalDriveWalk = Field<int>("CClientExoAppInternal", "driveWalk", Expect.Byte01);
    /// <summary>CClientExoAppInternal -&gt; six int key booleans in a row: forward run (action 0x5a "Drive Mode Forward
    /// Run"; flags run 0x03, or walk 0x01 under the Shift walk modifier <c>creature+0x2b0</c>), backward, turn left,
    /// turn right, strafe left, strafe right (+0x1b8..+0x1cc). <c>ClearDriveMode</c> zeroes +0x1b4..+0x1cf in one go.</summary>
    public static readonly int InternalDriveKeys = Field<int>("CClientExoAppInternal", "driveKeys", Expect.Byte01, count: 6);
    /// <summary>CClientExoAppInternal -&gt; microsecond stamp of the last drive packet (the 500 ms keep-alive
    /// compares against it); rewritten on every send, so a change across the call means a packet went out.</summary>
    public static readonly int InternalDriveLastSend = Field<long>("CClientExoAppInternal", "driveLastSend");
    /// <summary>CNWCObject -&gt; orientation Vector (x, y, z); position is the Vector at +0x38. UpdateDriveMode reads
    /// +0x44/+0x48 for the wire angle and TurnOnSpot rotates +0x44..+0x4c on both builds.</summary>
    public static readonly int ObjOrientation = Field<System.Numerics.Vector3>("CNWCObject", "orientation");
    /// <summary>CNWCObject -&gt; position Vector, the 12 bytes before <see cref="ObjOrientation"/> (<c>SetPosition</c>
    /// Linux @0x7e9180 writes +0x38..+0x40; the Windows orientation row at the same +0x44 pins it).</summary>
    public static readonly int ObjPosition = Field<System.Numerics.Vector3>("CNWCObject", "position");
    // ---- action-camera aim assist / auto-target / contextual crosshair (CX-125) ----
    // Every row below was read off ONE function pair: CNWCArea::HiliteAreaObjects (Linux @0x7119f0, Windows rva
    // 0x7db2f0), CClientExoAppInternal::UpdateMouseCursorAppearance (Linux @0x6629b0, Windows rva 0x6f2830),
    // CActionTarget::HandleLMouseDown (Linux @0x965840, Windows rva 0x83be00) and
    // CCachedMouseCursorManager::SetMouseCursor (Linux @0x6b72a0, Windows rva 0x83b3e0).

    /// <summary>CNWCObject -&gt; the live fade state (ONE byte, 1 = faded in / on screen). The highlight
    /// walk's first filter: <c>HiliteAreaObjects</c> skips the object while it is 0, reading a byte on both
    /// builds. Its writers are <c>CNWCObject::FadeObject</c> @0x7e7720 and <c>SetDesiredFadeState</c>. Read as
    /// a byte: the three above it are the desired state and padding, so no <c>Byte01</c> probe.</summary>
    public static readonly int ObjVisible = Field<byte>("CNWCObject", "visible");
    /// <summary>CNWCObject -&gt; "may be highlighted right now" (int). Same walk: zero and the engine un-hilites
    /// instead of hiliting. Identical offset on both builds. <b>Placeables carry it elsewhere</b> -- the type-9
    /// branch reads it through <see cref="GameObjAsNWCPlaceableSlot"/>, not on the CNWCObject.</summary>
    public static readonly int ObjHighlightable = Field<int>("CNWCObject", "highlightable");
    /// <summary>CNWCArea -&gt; the area's object-id array (<c>uint*</c>) and its count. <c>HiliteAreaObjects</c>
    /// walks <c>*(uint*)(*(area+0x318) + i*4)</c> for <c>*(int*)(area+0x320)</c> entries on both builds.</summary>
    public static readonly int AreaObjectIds = Field<IntPtr>("CNWCArea", "objectIds");
    /// <inheritdoc cref="AreaObjectIds"/>
    public static readonly int AreaObjectCount = Field<int>("CNWCArea", "objectCount");
    /// <summary>CNWCArea -&gt; how many entries its placeable-light registry holds, the count
    /// <c>CNWCArea::GetPlaceableObjectLight</c> @0x7057e0 bounds its walk by.</summary>
    public static readonly int AreaPlaceableLightCount = Field<int>("CNWCArea", "placeableLightCount");
    /// <summary>CNWCArea -&gt; how many object ids its Static-placeable list holds (the list head is
    /// the word before it, filled by <c>AddPlaceableObjectStatic</c> @0x7091c0).</summary>
    public static readonly int AreaStaticPlaceableCount = Field<int>("CNWCArea", "staticPlaceableCount");
    /// <summary>The client's message read cursor: the buffer being read, its length and the byte offset
    /// reached. <c>CNWMessage::ReadDWORD</c> and friends (@0x5e8450 / rva 0x2d9bc0) are plain little-endian
    /// loads at the cursor, so a fixed-shape record still ahead in the buffer can be read without disturbing
    /// the engine's own parse. Only sub-byte widths go through <c>ReadBits</c>.</summary>
    public static readonly int MsgBuffer = Field<IntPtr>("CNWMessage", "buffer");
    /// <inheritdoc cref="MsgBuffer"/>
    public static readonly int MsgLength = Field<uint>("CNWMessage", "length");
    /// <inheritdoc cref="MsgBuffer"/>
    public static readonly int MsgCursor = Field<uint>("CNWMessage", "cursor");
    /// <summary><c>CNWRules</c> -&gt; its 2DA table, and that table -&gt; placeables.2da. Both hops read
    /// straight off <c>g_pRules</c> in <c>CNWCArea::AddPlaceableObjectStatic</c> and
    /// <c>RespawnStaticPlaceablesForTile</c>, and the Windows side (rva 0x7d95a0) takes the same two.</summary>
    public static readonly int RulesTwoDimArrays = Field<IntPtr>("CNWRules", "twoDimArrays");
    /// <inheritdoc cref="RulesTwoDimArrays"/>
    public static readonly int TwoDimPlaceables = Field<IntPtr>("CTwoDimArrays", "placeables");
    /// <summary>The 2DA table -&gt; appearance.2da (+0x100), surfacemat.2da (+0x110) and footstepsounds.2da (+0x200):
    /// the three tables <c>CNWCCreature::PlayFootstep</c> reads (Linux @0x72ff90, Windows rva 0x8057c0), the same
    /// hops on both builds.</summary>
    public static readonly int TwoDimAppearance = Field<IntPtr>("CTwoDimArrays", "appearance");
    /// <inheritdoc cref="TwoDimAppearance"/>
    public static readonly int TwoDimSurfaceMat = Field<IntPtr>("CTwoDimArrays", "surfaceMat");
    /// <inheritdoc cref="TwoDimAppearance"/>
    public static readonly int TwoDimFootstepSounds = Field<IntPtr>("CTwoDimArrays", "footstepSounds");
    /// <summary>CNWCObject -&gt; its <c>CNWCArea*</c>, the area <c>PlayFootstep</c> asks <c>GetSurfaceMaterial</c> (+0x30 on
    /// both builds: a CNWCObject field, no creature shift).</summary>
    public static readonly int ObjAreaPtr = Field<IntPtr>("CNWCObject", "areaPtr");
    /// <summary>CNWCObject -&gt; nonzero = <c>PlayFootstep</c> returns at once, no sound and no visual (+0x108 on both
    /// builds). Only that use is known.</summary>
    public static readonly int ObjFootstepSkip = Field<int>("CNWCObject", "footstepSkip");
    /// <summary>CNWCCreature -&gt; the footstepsounds.2da row override; -1 = the appearance's <c>FootstepType</c>.
    /// <c>PlayFootstep</c>'s first read (Linux +0x3dc, Windows +0x3bc: the class's usual -0x20).</summary>
    public static readonly int CreatureFootstepType = Field<int>("CNWCCreature", "footstepType");
    /// <summary>CNWCCreature -&gt; 1 forces footstepsounds row 3 ("soft") whatever the type, in <c>PlayFootstep</c>
    /// (Linux +0x258, Windows +0x238).</summary>
    public static readonly int CreatureSoftStep = Field<int>("CNWCCreature", "softStep");
    /// <summary>CNWCCreature -&gt; the hovered object id mirrored onto the PLAYER creature (0x7f000000 = nothing).
    /// <c>UpdateMouseCursorAppearance</c> is the only writer: it stores the newly picked id there and clears it to
    /// 0x7f000000 when the hover drops. Linux +0x448, Windows +0x428 -- the same -0x20 CNWCCreature delta
    /// <see cref="CreaturePlated"/> and the nameplate rows carry.</summary>
    public static readonly int CreatureHoveredOid = Field<uint>("CNWCCreature", "hoveredOid");
    /// <summary>CClientExoAppInternal -&gt; CCachedMouseCursorManager*. Every <c>SetMouseCursor</c> call site in
    /// <c>UpdateMouseCursorAppearance</c> passes <c>*(internal + 0xc8)</c> on both builds.</summary>
    public static readonly int InternalCursorManager = Field<CX.Engine.CCachedMouseCursorManager>("CClientExoAppInternal", "cursorManager");
    /// <summary>CCachedMouseCursorManager -&gt; the live cursor id (int), the one <c>SetMouseCursor</c> early-outs on
    /// and then stores. 1 default, 3 walk, 7 attack, 0x1d magic, 0x5b pickup... (the id table is in the research
    /// doc); 0x125 is the ceiling the setter enforces. Same offset on both builds.</summary>
    public static readonly int CursorCurrentId = Field<int>("CCachedMouseCursorManager", "currentCursor");
    /// <summary>CActionTarget -&gt; the allowed-target array: pairs of int {objectType, cursorId}, stride 8, count
    /// at <see cref="ActionTargetAllowedCount"/>. Type 2 is the synthetic "ground point" (AoE); the rest are the
    /// engine object types. Read off both <c>HandleLMouseDown</c> bodies; MSVC packs the CGuiCallback
    /// members in 16 bytes where Itanium needs 24, so everything past +0x80 shifts.</summary>
    public static readonly int ActionTargetAllowed = Field<IntPtr>("CActionTarget", "allowed");
    /// <inheritdoc cref="ActionTargetAllowed"/>
    public static readonly int ActionTargetAllowedCount = Field<int>("CActionTarget", "allowedCount");
    /// <summary>CClientExoAppInternal -&gt; the live <c>CActionTarget*</c>: <c>RegisterActionTargetGUI</c> (Linux
    /// @0x645530, Windows rva 0x6de8e0) is a one-line store to +0x108 on both, called with <c>this</c> from
    /// <c>ActivateTargetMode</c> and with null from <c>Cleanup</c> (both the fire and the cancel path), so it is
    /// the "is this mode still up" read a deferred cast checks before touching the pointer again.</summary>
    public static readonly int InternalActionTarget = Field<CX.Engine.CActionTarget>("CClientExoAppInternal", "actionTarget");
    /// <summary>CNWCCreature -&gt; the server-sent attitude byte: 1 friend, 0 neutral, anything else (2) hostile.
    /// <c>HiliteAreaObjects</c> picks the enemy/friend/neutral colour on it and <c>PerformDefaultActionOnCreature</c>
    /// talks below 2 and attacks at 2. Linux +0x3a8, Windows +0x388 (the Windows HiliteAreaObjects, rva 0x7db2f0,
    /// same three-way branch).</summary>
    public static readonly int CreatureAttitude = Field<byte>("CNWCCreature", "attitude");
    /// <summary>CNWCObject -&gt; the script highlight colour override (Vector; x &lt; 0 = none), the first thing every
    /// <c>HiliteAreaObjects</c> branch tests before falling back to the type's global. Same offset on both.</summary>
    public static readonly int ObjHiliteColour = Field<float>("CNWCObject", "hiliteColour", count: 3);
    /// <summary>Virtual slots of <c>CNWCObject::Hilite(Vector, uchar channel, float, int glow)</c> and
    /// <c>UnHilite(uchar channel)</c>, called through the vtable because CNWCCreature overrides both.
    /// <c>HiliteAreaObjects</c> calls them with <c>(colour, 2, 0.0f, 1)</c> and <c>(2)</c> on both builds; the
    /// Vector crosses by value in the <see cref="CX.Engine.VectorArg"/> shape.</summary>
    public static readonly int ObjHiliteSlot = Field("CNWCObject", "vtbl.Hilite", Expect.VtblSlot,
                                                    sig: "void(VectorArg colour, byte channel, float fade, int glow)");
    /// <inheritdoc cref="ObjHiliteSlot"/>
    public static readonly int ObjUnHiliteSlot = Field("CNWCObject", "vtbl.UnHilite", Expect.VtblSlot, sig: "int(byte channel)");
    /// <summary>Virtual slots of <c>CNWCObject::MouseOver(int)</c> and <c>MouseOff()</c>, which the creature
    /// and door arms of <c>HiliteAreaObjects</c> call on both builds. <c>MouseOver(1)</c> raises the feedback
    /// plate (<c>ShowFeedbackBubbleText</c> and the flag <see cref="CreaturePlated"/>) and <c>MouseOff</c>
    /// drops it -- the tab-target lock's plate.</summary>
    public static readonly int ObjMouseOverSlot = Field("CNWCObject", "vtbl.MouseOver", Expect.VtblSlot, sig: "void(int on)");
    /// <inheritdoc cref="ObjMouseOverSlot"/>
    public static readonly int ObjMouseOffSlot = Field("CNWCObject", "vtbl.MouseOff", Expect.VtblSlot, sig: "void()");
    /// <summary>Virtual slot of <c>CNWCObject::AttachToScene(CAurScene*)</c>; null takes the object's model out of the scene.
    /// <c>ShowWalkToRingVFX</c> calls it on <see cref="InternalWalkRing"/> on both builds (Linux nm @0x663750, Windows rva 0x6f1c20).</summary>
    public static readonly int ObjAttachToSceneSlot = Field("CNWCObject", "vtbl.AttachToScene", Expect.VtblSlot, sig: "void(IntPtr scene)");
    /// <summary>CClientExoAppInternal -&gt; the walk ring (<c>CNWCVisualEffect*</c>, model <c>gui_walkto</c>), null until the first
    /// click to walk. <c>ShowWalkToRingVFX</c> makes it once and moves it after that; same offset on both builds.</summary>
    public static readonly int InternalWalkRing = Field<CX.Engine.CNWCObject>("CClientExoAppInternal", "walkRing");
    /// <summary>Virtual slot of <c>CGameObject::AsNWCObject()</c> -- what the area walk calls on every id it
    /// resolves. Linux <c>vtbl+0x20</c>, Windows <c>vtbl+0x18</c>: the usual Itanium two-dtor-slot shift.</summary>
    public static readonly int GameObjAsNWCObjectSlot = Field("CGameObject", "vtbl.AsNWCObject", Expect.VtblSlot, sig: "CNWCObject()");
    /// <summary>Virtual slot of <c>CGameObject::AsNWCPlaceable()</c> -- the walk's placeable branch tests
    /// <see cref="ObjHighlightable"/> on what THIS answers rather than on the CNWCObject. The base answers
    /// null and <c>CNWCPlaceable</c>'s override is an identity <c>return this</c>, so it is a type test that
    /// hands back the same address; mirroring it keeps a non-placeable carrying type byte 9 out.</summary>
    public static readonly int GameObjAsNWCPlaceableSlot = Field("CGameObject", "vtbl.AsNWCPlaceable", Expect.VtblSlot, sig: "CNWCObject()");

    // ---- what the player is doing right now: the action camera's crosshair feedback (CX-123) ----
    // Measured 2026-09-17 by decompiling the same function on both programs, never by extrapolating a class delta.

    /// <summary>CGuiInGame -&gt; CPanelActionQueue*, the client's mirror of the player's action queue. Both
    /// <c>HandleServerToPlayerUpdate_PlayerInfo</c> bodies (Linux @0x8a9f90, Windows rva 0x7b4f70) null-check
    /// <c>GetInGameGui()+0xa8</c> and hand exactly that to <c>ClearAllActions</c> / <c>AddAction</c>.</summary>
    public static readonly int GuiInGameActionQueue = Field<CX.Engine.CPanelActionQueue>("CGuiInGame", "actionQueuePanel");

    /// <summary>CGuiInGame -&gt; CPanelPartyBar*, the party portrait bar panel allocated during
    /// <c>CGuiInGame::Initialize</c> (Linux +0x58, Windows +0x58).</summary>
    public static readonly int GuiInGamePartyBar = Field<CX.Engine.CPanelPartyBar>("CGuiInGame", "partyBarPanel");
    /// <summary>CPanelPartyBar -&gt; <c>CPanelPartyMember**</c> array holding every party member and associate panel
    /// (Linux +0x1320, Windows +0x1190, verified in <c>FindMemberPanel</c> and <c>AddPartyMember</c>).</summary>
    public static readonly int PartyBarMembers = Field<IntPtr>("CPanelPartyBar", "members");
    /// <summary>CPanelPartyBar -&gt; member panel count (int), 8 bytes after <see cref="PartyBarMembers"/>
    /// (Linux +0x1328, Windows +0x1198).</summary>
    public static readonly int PartyBarMemberCount = Field<int>("CPanelPartyBar", "memberCount");
    /// <summary>CPanelPartyMember -&gt; member creature object id (uint), written in <c>AddPartyMember</c> and read in
    /// <c>HandlePortraitClick</c> and <c>FindMemberPanel</c> (Linux +0x330, Windows +0x328).</summary>
    public static readonly int PartyMemberObjectId = Field<uint>("CPanelPartyMember", "objectId");

    /// <summary>CPanelActionQueue -&gt; the "Current" button slot (<c>CPanelActionQueueButton*</c>, null = idle).
    /// <c>AddAction</c> fills it first and only overflows into the queued list, so "an action is pending" is this
    /// plus <see cref="ActionQueueCount"/>. Linux @0x7761b0 stores to <c>+0x158</c>, Windows rva 0x873df0 to
    /// <c>+0x150</c>.</summary>
    public static readonly int ActionQueueCurrent = Field<IntPtr>("CPanelActionQueue", "current");

    /// <summary>CPanelActionQueue -&gt; the queued-button count (int), the list at <c>current-8</c>'s array.
    /// <c>ClearAllActions</c> drains <c>while (0 &lt; count)</c> and <c>DeleteAction</c> early-outs on
    /// <c>count &lt; 1</c> on both builds (Linux @0x776100 / @0x776020, Windows rva 0x874670 / 0x8748b0).</summary>
    public static readonly int ActionQueueCount = Field<int>("CPanelActionQueue", "queuedCount");

    /// <summary>CNWCCreature -&gt; the server-sent AI state byte; <b>2 = attacking</b> and nothing else in the
    /// enumeration is established. Two independent call sites on each build:
    /// <c>WalkPlayerToPoint</c> (Linux @0x763950, Windows rva 0x6f3650) gates its "already close to my target"
    /// test on <c>== 2</c>, and <c>CPanelQuickBar::UpdateAttackButtons</c> paints IR_DISENGAGE on it.</summary>
    public static readonly int CreatureAiState = Field<byte>("CNWCCreature", "aiState");

    /// <summary>CNWCCreature -&gt; whom that creature is attacking (object id), written by
    /// <c>CreatureUpdate_Update</c> only while <see cref="CreatureAiState"/> is 2. Both
    /// <c>WalkPlayerToPoint</c> bodies resolve <c>GetGameObject(*(uint*)(creature + this))</c> inside the
    /// <c>== 2</c> branch.</summary>
    public static readonly int CreatureAiTarget = Field<uint>("CNWCCreature", "aiTarget");

    /// <summary>CNWCObject -&gt; current animation (short): <c>GetCurrentAnimation</c> is <c>*(short*)(this+0x5c)</c> on
    /// both builds (Linux @0x7e3f70, Windows rva 0x7630d0, the chase driver's own callee). Locomotion = 2, 3, 4,
    /// 0x4e, 0x4f, 0x54..0x57 (the chase drivers' test).</summary>
    public static readonly int ObjAnimation = Field<short>("CNWCObject", "animation");
    /// <summary>CNWCObject -&gt; looping idle animation (ushort): <c>GetLoopingAnimation</c> reads <c>*(ushort*)(this+0x64)</c>
    /// on both builds (Linux @0x8e4110, Windows rva 0x763220). Restored by <c>WalkUpdateLocation</c> when a walk ends.</summary>
    public static readonly int ObjLoopingAnimation = Field<ushort>("CNWCObject", "loopingAnimation");
    /// <summary>CNWCCreature -&gt; the server's <c>m_nAIState</c> WORD: UpdateDriveMode and DrivePlayer both
    /// refuse unless bit 2 is set. <b>0 = inert</b> -- the update handler puts such a creature on the
    /// hit-check ignore list and the click default treats it as a corpse to loot, so the tab-target lock reads
    /// 0 as "dead".</summary>
    public static readonly int CreatureAiFlags = Field<short>("CNWCCreature", "aiFlags");
    /// <summary>CNWCCreature -&gt; int that must be non-zero for drive input to act at all (UpdateDriveMode's second
    /// gate). Linux +0x43c, Windows +0x41c.</summary>
    public static readonly int CreatureDriveEnabled = Field<int>("CNWCCreature", "driveEnabled");
    /// <summary>CNWCCreature -&gt; the local facing target Vector the model turns toward: DrivePlayer's ±30° turn arm
    /// writes it alone, and UpdateDriveMode writes it together with <see cref="CreatureFacingTargetB"/> right after
    /// every drive packet. Linux +0x2c8, Windows +0x2a8.</summary>
    public static readonly int CreatureFacingTarget = Field<System.Numerics.Vector3>("CNWCCreature", "facingTarget");
    /// <summary>CNWCCreature -&gt; the second Vector of that pair (+0x2d4 / +0x2b4), written with the same direction on
    /// the send path and by TurnOnSpot; its own reader is not identified.</summary>
    public static readonly int CreatureFacingTargetB = Field<System.Numerics.Vector3>("CNWCCreature", "facingTargetB");
    /// <summary>CNWCCreature -&gt; the desired position Vector: <c>WalkUpdateLocation</c> steps it along the waypoints each
    /// frame (WalkUpdateLocationDistance starts from it) and <c>MoveCreatureToPosition</c> lerps the displayed +0x38
    /// toward it; the update handler and EvaluateNewWayPoints overwrite it from the server. Every drive line
    /// test starts here. Read off the <c>WalkUpdateLocation</c> bodies on both builds.</summary>
    public static readonly int CreatureDesiredPos = Field<System.Numerics.Vector3>("CNWCCreature", "desiredPos");
    /// <summary>CNWCCreature -&gt; int 0/1 "I am driving": set by ClientSideWalkCommand in drive mode and by a server
    /// update that says so, cleared when the walk ends. Linux +0x318, Windows +0x2f8. No Byte01 probe: the ctor
    /// is not known to zero it.</summary>
    public static readonly int CreatureDriving = Field<int>("CNWCCreature", "driving");

    // ---- CX-67: the gait signals. Every row below is read off ONE function pair, CNWCCreature::WalkUpdateLocation
    // (Linux @0x725830, Windows rva 0x8114d0), which on Windows carries ComputeSpeedFactor inlined -- so the ramp
    // divisor, the path walk and the trapezoid step are all in the one body. The block shift is the CNWCCreature
    // -0x20 the rows above already carry. CX-148.

    /// <summary>CNWCCreature -&gt; the speed factor, 0.1..1.0, that <c>ComputeSpeedFactor</c> returns and
    /// <c>WalkUpdateLocation</c> stores: the fraction of the rate the body is travelling at, and the engine's own
    /// ramp and stop ease. Reset to 0 on arrival. Linux +0x2fc, Windows +0x2dc -- both bodies read it as the
    /// trapezoid's previous term and write the new one back at the same slot.</summary>
    public static readonly int CreatureSpeedFactor = Field<float>("CNWCCreature", "speedFactor");
    /// <summary>CNWCCreature -&gt; the special-walk rate multiplier, applied to the rate on the driving arm only
    /// (1.0 in practice). Linux +0x300, Windows +0x2e0: the <c>rate *= this</c> immediately under the driving
    /// test in both bodies.</summary>
    public static readonly int CreatureSpecialWalk = Field<float>("CNWCCreature", "specialWalk");
    /// <summary>CNWCCreature -&gt; the walk and run rates in mm/s, server-supplied. <c>WalkUpdateLocation</c> picks
    /// the walk on animation 2, 3, 0x54, 0x55 (and looks WALKDIST up) and the run on 4, 0x56, 0x57 (RUNDIST);
    /// the pure sidesteps 0x4e/0x4f use a hardcoded 1600 mm/s instead. Linux +0x310/+0x314, Windows
    /// +0x2f0/+0x2f4 -- the same two animation-id chains reach them on both builds.</summary>
    public static readonly int CreatureWalkRate = Field<float>("CNWCCreature", "walkRate");
    /// <inheritdoc cref="CreatureWalkRate"/>
    public static readonly int CreatureRunRate = Field<float>("CNWCCreature", "runRate");
    /// <summary>CNWCCreature -&gt; the path's provenance (int): 1 = the server sent it (<c>EvaluateNewWayPoints</c>)
    /// and the speed factor ramps over divisor 500, 0 = the client predicted it (<c>ClientSideWalkCommand</c>) and
    /// the divisor is 1000. <b>Not</b> the driving flag, which is <see cref="CreatureDriving"/>. Both builds
    /// show the same <c>== 1</c> picking 500.0 over 1000.0, at the head of ComputeSpeedFactor.</summary>
    public static readonly int CreaturePathFromServer = Field<int>("CNWCCreature", "pathFromServer");
    /// <summary>CNWCCreature -&gt; the waypoint array (<c>Vector*</c>, stride 12), the cursor into it, and the
    /// count (ushort). The remaining path is <c>|cursor[0] - desiredPos|</c> plus every leg from there to
    /// <c>array + count</c>, measured in 2-D (z is forced to 0 in every leg). Linux +0x2b8/+0x2c0/+0x2f0,
    /// Windows +0x298/+0x2a0/+0x2d0 -- the one path-length loop, identical on both builds.</summary>
    public static readonly int CreatureWaypoints = Field<IntPtr>("CNWCCreature", "waypoints");
    /// <inheritdoc cref="CreatureWaypoints"/>
    public static readonly int CreatureWaypointCursor = Field<IntPtr>("CNWCCreature", "waypointCursor");
    /// <inheritdoc cref="CreatureWaypoints"/>
    public static readonly int CreatureWaypointCount = Field<ushort>("CNWCCreature", "waypointCount");
    /// <summary>CNWCCreature -&gt; the server-correction countdown in milliseconds, 0 in the normal case:
    /// <c>MoveCreatureToPosition</c> (Linux @0x71cd70, Windows rva 0x804840) snaps the drawn position onto the
    /// desired one once <see cref="ObjStepMs"/> reaches it and otherwise closes the gap by
    /// <c>this/(this + step)</c>. <c>ResetDesiredPositionTimer</c> sets it to 512.</summary>
    public static readonly int CreatureCorrectionMs = Field<uint>("CNWCCreature", "correctionMs");
    /// <summary>CNWCObject -&gt; the world-time delta of this AI update, whole milliseconds. It is the clock
    /// the position steps on -- the pose layer's own float seconds are a different clock -- so a speed read
    /// off the engine divides by this, not by the frame time. A CNWCObject field, so the CNWCCreature shift
    /// does not apply: the same offset on both.</summary>
    public static readonly int ObjStepMs = Field<uint>("CNWCObject", "stepMs");
    /// <summary>CNWCCreature -&gt; pointer to the creature's pathfind block (the object whose +0xcc ushort indexes
    /// creaturespeed.2da). Linux +0x320, Windows +0x300.</summary>
    public static readonly int CreaturePathfind = Field<CX.Engine.CPathfindInformation>("CNWCCreature", "pathfind");
    /// <summary>Pathfind block -&gt; two consecutive floats (+0xe0, +0xe4) that ClientSideWalkCommand, WalkPlayerToPoint
    /// and EvaluateNewWayPoints hand <c>CNWCArea::TestDirectLine</c> as its 4th and 5th arguments (personal space and
    /// height, order as the engine passes them). Same on both builds (WalkPlayerToPoint rva 0x6f3650).</summary>
    public static readonly int PathfindSpaceArgs = Field<float>("CPathfindInformation", "spaceArgs", count: 2);
    /// <summary>Pathfind block -&gt; the ushort <c>PlayFootstep</c> hands appearance.2da as the row of its
    /// <c>FootstepType</c> and <c>SIZECATEGORY</c> reads (+0xcc on both builds; the creature's appearance).</summary>
    public static readonly int PathfindAppearance = Field<ushort>("CPathfindInformation", "appearance");
    /// <summary>Virtual slot of <c>CNWCCreature::SetPosition(Vector)</c>: MoveCreatureToPosition calls Linux
    /// <c>vtbl+0x130</c> (@0x71cd70), Windows <c>+0x128</c> (rva 0x804840), the class's usual -8. The Vector crosses by
    /// value (SysV xmm0/xmm1, Win64 a pointer to a copy), which is <see cref="CX.Engine.VectorArg"/>.</summary>
    public static readonly int CreatureSetPositionSlot = Field("CNWCCreature", "vtbl.SetPosition", Expect.VtblSlot,
                                                               sig: "void(VectorArg pos)");
    /// <summary>CNWCModule -&gt; "chase suppressed" (int 0/1): <c>UpdateCameraModeChaseCam/EQ</c> set it the frame the
    /// user moved the camera (+0x134) and skip the chase while it holds; cleared on the creature's next
    /// idle-to-locomotion edge, which <see cref="ModuleChaseWasIdle"/> records. Same on Windows (rva 0x7d0d00 /
    /// 0x7d1c90 read all four).</summary>
    public static readonly int ModuleChaseSuppressed = Field<int>("CNWCModule", "chaseSuppressed", Expect.Byte01);
    /// <summary>CNWCModule -&gt; "creature was idle" (int 0/1) the chase drivers set on a non-locomotion animation and
    /// consume (clearing <see cref="ModuleChaseSuppressed"/>) on the first locomotion frame after.</summary>
    public static readonly int ModuleChaseWasIdle = Field<int>("CNWCModule", "chaseWasIdle", Expect.Byte01);
    /// <summary>CNWCModule -&gt; the server's <c>SetCameraLimits</c> max distance (float; -1 = not set, use the client
    /// config). Linux @0x7def00 writes the four in order (min pitch, max pitch, min dist, max dist) and
    /// Windows rva 0x7cf9d0 the same; it is the camera's leash radius when set.</summary>
    public static readonly int ModuleCameraMaxDist = Field<float>("CNWCModule", "cameraMaxDist");
    /// <summary>CNWCCreature -&gt; combat state int, server-fed: <c>SetCombatState(int)</c> (Linux @0x722160, Windows
    /// rva 0x80a230, the callee right after the AI-flags cluster in the creature update handler) stores it
    /// first thing. Photo mode stands down on it.</summary>
    public static readonly int CreatureCombatState = Field<int>("CNWCCreature", "combatState");
    /// <summary>CGuiInGame -&gt; "toggled off" int: <c>ToggleOff</c> returns early when set, <c>UnToggleOff</c> when
    /// clear, and <c>SetCutsceneMode</c> reads it to know whether the exit should un-toggle. Linux +0x3d4, Windows +0x374.</summary>
    public static readonly int GuiInGameToggledOff = Field<int>("CGuiInGame", "toggledOff", Expect.Byte01);
    /// <summary>CGuiInGame -&gt; the first of its 23 sets of disabled targets, one <c>std::set&lt;unsigned int&gt;</c> per
    /// <c>GUI_PANEL_*</c> constant, embedded back to back (0x30 bytes each on Linux, 0x10 on Windows). The row is the
    /// address of panel 0's set, never a value to read on its own: <c>cx_core::ui::gui_panels</c> walks the set for a
    /// panel. <c>DisableGuiPanel</c> (Linux nm 0x6709f0, Windows rva 0x6f7160) inserts into <c>this + off + panel *
    /// stride</c>, and <c>GetGuiPanelIsDisabled</c> (Linux nm 0x66fcc0, Windows rva 0x6f7870) searches it, on both.</summary>
    public static readonly int GuiInGameDisabledPanels = Field<IntPtr>("CGuiInGame", "disabledPanels");
    /// <summary>CGuiInGame -&gt; int set for the length of a <c>PopUpGuiPanel</c> call (Linux nm 0x6723b0, Windows rva
    /// 0x6f9c40), the server opening a panel itself. While it is set <c>GetGuiPanelIsDisabled</c> answers no, so the
    /// server may open a panel it has disabled. The constructor clears it on both builds.</summary>
    public static readonly int GuiInGameServerPopup = Field<int>("CGuiInGame", "serverPopup", Expect.Byte01);

    // ---- head tracking: the LookAtAnimation the engine already owns ----
    // One function pair carries every row: LookAtAnimation::Control (Linux @0x4973c0, Windows rva 0x50650, the
    // name-exported ?Control@LookAtAnimation@@UEAAXXZ) reads all four, and the ctor (Linux @0x49d480, Windows
    // rva 0x4d0a0) writes them in the same order on both builds. The class is laid out identically.

    /// <summary>CNWCCreature -&gt; virtual slot of <c>GetModel(unsigned char, int)</c>, which answers the
    /// creature's Gob (<c>*(animBase + 0xc8)</c>, <see cref="AnimGob"/>). Measured on the one function
    /// that calls it on both builds, <c>CNWCCreature::LookAt</c> (Linux @0x726890 uses +0x148, Windows rva
    /// 0x803f20 uses +0x140): the -8 every virtual destructor costs MSVC.</summary>
    public static readonly int CreatureGetModelSlot =
        Field("CNWCCreature", "vtbl.GetModel", Expect.VtblSlot, sig: "IntPtr(byte part, int flag)");

    /// <summary>LookAtAnimation -&gt; the "finished" byte <c>Deactivate</c> sets and <c>Gob::Animate</c> deletes
    /// the object on. Control's own gate: set, the aim block is skipped for the release latch at +0x68.</summary>
    public static readonly int LookAtFinished = Field<byte>("LookAtAnimation", "finished");

    // ---- CX-106 anim: the owned animation runtime (CX-106) ----
    // Every row below was measured on BOTH builds by disassembling the same function pair on each:
    // Scene::Animate (0x469810 / rva 0xc5210), Gob::Animate (0x49d8c0 / rva 0x4dbd0),
    // AnimateHierarchy (0x499990 / rva 0x4fe90), AnimateEvents (0x497f30 / rva 0x4fce0) and
    // MdlNodeAnimMesh::InternalControl (0x499320 / rva 0x51e60). Only two of them move.

    /// <summary>Gob -&gt; "I am a wind point source", with <see cref="GobWindStrength"/> its falloff. Only
    /// <c>Gob::SetWind</c> @0x436f40 writes them (a bool store and a float), reached through the Gob vtable
    /// (+0x1c0) from <c>CNWCObject::SetWind</c> @0x7e8df0 -- so moving creatures DO raise gusts. The Gob ctor
    /// zeroes the byte alone: its two neighbours are padding.</summary>
    public static readonly int GobWindSource = Field<byte>("Gob", "windSource", Expect.Byte01);
    /// <inheritdoc cref="GobWindSource"/>
    public static readonly int GobWindStrength = Field<float>("Gob", "windStrength");
    /// <summary>Gob -&gt; its <c>CExoArrayList&lt;SafePointer&lt;CAurObject&gt;*&gt;</c> (data +0x8, count
    /// +0x10, capacity +0x14). <c>Gob::~Gob</c> zeroes every registered <c>SafePointer</c>, which is how
    /// <c>Gob::Animate</c> and <c>Gob::DoEvent</c> notice that an event they fired destroyed the gob.</summary>
    public static readonly int GobSafePointers = Field<IntPtr>("Gob", "safePointers");
    /// <summary>Gob -&gt; its <c>CallBack*</c> array and the number of entries in it. The registry is PER
    /// GOB -- there is no global one -- grown by <c>Gob::RegisterCallBack</c> @0x497db0 and walked in reverse
    /// by <c>Gob::DoEvent</c> (@0x49d760 / rva 0x50d50), which fires an entry whose name matches the event
    /// case-insensitively, or is empty, or begins with <c>*</c> (a wildcard that hears every event).</summary>
    public static readonly int GobCallbacks = Field<IntPtr>("Gob", "callbacks");

    /// <summary>Virtual slot of <c>Part::GetWorld(Vector&amp;, Quaternion&amp;)</c> -- the ONE <c>Part</c>
    /// slot the game layer calls through, and so the one slot <c>PartShell</c> has to implement. Measured with
    /// <c>tools/abi/vtable-slots.py Part</c>: slot 4 on Linux, slot 3 on Windows.</summary>
    public static readonly int PartGetWorldSlot = Field("Part", "vtbl.GetWorld", Expect.VtblSlot);
    /// <summary>Virtual slot of a <c>CAurBehavior</c>'s <c>Control(float dt)</c> -- dispatched once per gob
    /// from <c>Gob::Animate</c>, BEFORE the pose and before any event. The base implementation recurses into
    /// each dependency gob's <c>Gob::Animate</c>, so an attach parent is animated before its child.</summary>
    public static readonly int BehaviorControlSlot = Field("CAurBehavior", "vtbl.Control", Expect.VtblSlot, sig: "void(float dt)");
    /// <summary>LookAtAnimation -&gt; the looker's <c>Gob*</c>: the distance check reads its position at +0xa8 on
    /// both builds, and the ctor stores its third argument here.</summary>
    public static readonly int LookAtGob = Field<CX.Engine.Gob>("LookAtAnimation", "gob");
    /// <summary>LookAtAnimation -&gt; the looker's head <c>Part*</c> (HEAD_NAME's node). Control calls
    /// <c>Part::GetWorld</c> through it and copies its local rotation (<see cref="PartRot"/>) into the first
    /// keyframe.</summary>
    public static readonly int LookAtHeadPart = Field<CX.Engine.Part>("LookAtAnimation", "headPart");
    /// <summary>LookAtAnimation -&gt; <c>float*</c> into the synthetic animation's second keyframe: the four
    /// floats Control writes as <c>(x, y, z, w)</c>, which <c>AnimateHierarchy</c> then blends onto the head
    /// part. This is the seam the head aim is overwritten at.</summary>
    public static readonly int LookAtTargetKey = Field<IntPtr>("LookAtAnimation", "targetKey");

    /// <summary>Gob -&gt; the kind of game object behind <c>SetExternalData</c>: 5 creature
    /// (<c>CNWCCreature::LoadModel</c> @0x72a4b0), 9 placeable (@0x7ec500), 10 door (@0x755ec0), through
    /// vtable <c>SetExternalDataType</c>. The accessor pair is one line on both builds: Linux @0x444720,
    /// Windows rva 0x48450 read <c>+0x498</c>.</summary>
    public static readonly int GobExternalType = Field<int>("Gob", "externalType");
    /// <summary>The <see cref="GobExternalType"/> a creature's gob carries.</summary>
    public const int GobKindCreature = 5;
    /// <summary>The <see cref="GobExternalType"/> a placeable's gob carries.</summary>
    public const int GobKindPlaceable = 9;

    /// <summary>Gob -&gt; the Scene it animates in. <c>Gob::Animate</c> reads it for the wind manager at
    /// <c>scene+0x160</c> (Linux @0x49d8c0, Windows @0x14004dbd0, both <c>this+0x88</c>).</summary>
    public static readonly int GobScene = Field<IntPtr>("Gob", "scene");
    /// <summary>Gob -&gt; its <c>CExoArrayList&lt;AnimRun*&gt;</c> (items +0xe0, count +0xe8), newest last:
    /// <c>Gob::Animate</c> fires <c>"start%s"</c> on the LAST entry's animation name on both builds (Linux
    /// @0x49d8c0, Windows @0x14004dbd0), so the last run is the animation being blended TO.</summary>
    public static readonly int GobAnimRuns = Field<IntPtr>("Gob", "animRuns");
    /// <inheritdoc cref="GobAnimRuns"/>
    public static readonly int GobAnimRunCount = Field<int>("Gob", "animRunCount");
    /// <summary>AnimRun -&gt; its <c>Animation*</c> (first word), and Animation -&gt; the name
    /// (<c>char[]</c>, inline): <c>sprintf("start%s", *run + 0x10)</c> and the <c>"loop%s"</c>/<c>"done%s"</c>
    /// events read it there in <c>Gob::Animate</c> on both builds.</summary>
    public static readonly int AnimRunAnimation = Field<CX.Engine.Animation>("AnimRun", "animation");
    /// <inheritdoc cref="AnimRunAnimation"/>
    public static readonly int AnimationName = Field<byte>("Animation", "name");
    /// <summary>Animation -&gt; its length in seconds. <c>Gob::Animate</c> wraps and clamps
    /// <see cref="AnimRunTime"/> against it and publishes it as <c>AnimRun::m_AnimLength</c> on both builds
    /// (Linux @0x49d8c0, Windows rva 0x4dbd0). The Windows <c>Animation</c> layout shifts +4 from here on, so
    /// pair any further field of this class on its own.</summary>
    public static readonly int AnimationLength = Field<float>("Animation", "length");
    /// <summary>AnimRun -&gt; its playback rate (float, signed): <c>Gob::Animate</c> advances <c>+0x14</c> by
    /// <c>dt * rate</c>; <c>Gob::PlayAnimation</c> writes it, and <c>CNWCCreature::WalkUpdateLocation</c> re-paces
    /// walk/run through it every AI update. Same offset on both builds.</summary>
    public static readonly int AnimRunRate = Field<float>("AnimRun", "rate");
    /// <summary>AnimRun -&gt; its blend weight, 0..1 while fading in, counting down while fading out
    /// (<c>Gob::Animate</c>, both builds; same research, Q1).</summary>
    public static readonly int AnimRunBlend = Field<float>("AnimRun", "blend");
    /// <summary>AnimRun -&gt; flags (bit 0 = fading out), the current time in seconds, and the blend
    /// duration in seconds. <c>Gob::Animate</c> and <c>Gob::PlayAnimation</c> read the same offsets on both
    /// builds.</summary>
    public static readonly int AnimRunFlags = Field<uint>("AnimRun", "flags");
    /// <inheritdoc cref="AnimRunFlags"/>
    public static readonly int AnimRunTime = Field<float>("AnimRun", "time");
    /// <inheritdoc cref="AnimRunFlags"/>
    public static readonly int AnimRunBlendTime = Field<float>("AnimRun", "blendTime");
    /// <summary>The two <see cref="AnimRunFlags"/> bits that say a run's <see cref="AnimRunBlend"/> is not
    /// the weight the parts carry: <c>Queued</c> holds the whole per-run body of <c>Gob::Animate</c> behind a
    /// mask test, and <c>FadingOut</c> counts the weight down by <c>2*dt/blendTime</c> until the run is
    /// dropped (a zero blend time puts it at 1.0 for the one frame before that).</summary>
    public const uint AnimRunQueued = 0x20, AnimRunFadingOut = 0x1;
    /// <summary>Gob -&gt; the <c>CNWCObject*</c> behind <c>SetExternalData</c>, the pointer just before
    /// <see cref="GobExternalType"/>: <c>Gob::GetExternalData</c> reads the same offset on both builds (Linux
    /// @0x444700, Windows rva 0x58d00).</summary>
    public static readonly int GobExternalData = Field<IntPtr>("Gob", "externalData");

    /// <summary>CNWCCreature -&gt; the object id it is locked onto in combat (<c>0x7f000000</c> = none), written by
    /// every creature update and read by <c>SetDesiredOrientationForLock</c> to face the victim.</summary>
    public static readonly int CreatureLockTarget = Field<uint>("CNWCCreature", "lockTarget");

    /// <summary>CNWCCombatAttackData -&gt; the attacker's object id (<c>0x7f000000</c> on a projectile's synthetic
    /// record), the damage (i16), and the result byte (1 hit, 3 critical on the projectile path). The class
    /// is identical on both builds; the rows rest on the wire order the creature update handler reads it
    /// in.</summary>
    public static readonly int AtkAttacker = Field<uint>("CNWCCombatAttackData", "attacker");
    /// <inheritdoc cref="AtkAttacker"/>
    public static readonly int AtkDamage = Field<short>("CNWCCombatAttackData", "damage");
    /// <inheritdoc cref="AtkAttacker"/>
    public static readonly int AtkResult = Field<byte>("CNWCCombatAttackData", "result");
    /// <summary>CNWCCombatAttackData -&gt; which weapon struck: 1 the right hand's, 2 the left's, 3 to 5 a creature's own, 6 the
    /// right hand's extra attacks, 7 and 8 bare fists. <c>SpawnHitVisuals</c> compares the byte with 7 on both builds (Linux
    /// @0x82b310, Windows rva 0x80bd3e).</summary>
    public static readonly int AtkHand = Field<byte>("CNWCCombatAttackData", "hand");

    /// <summary>Non-zero stops <c>Scene::HitCheck</c> after the static pass. A DWORD, written by
    /// <c>CHitInfo::Reset</c> (@0x45fa90 / rva 0xd3090); the whole record is 0x80 bytes and identical on both
    /// builds, as <c>Reset</c>, <c>ClearOutput</c> (@0x45fa20 / rva 0xc5a90) and <c>Scene::HitCheckGob</c>
    /// (@0x45f860 / rva 0xc9f50) agree store for store.</summary>
    public static readonly int HitInfoMode = Field<int>("CHitInfo", "mode");
    /// <inheritdoc cref="HitInfoMode"/>
    public static readonly int HitInfoIgnoreList = Field<IntPtr>("CHitInfo", "ignoreList");
    /// <inheritdoc cref="HitInfoMode"/>
    public static readonly int HitInfoIgnoreCount = Field<int>("CHitInfo", "ignoreCount");
    /// <inheritdoc cref="HitInfoMode"/>
    public static readonly int HitInfoKind = Field<int>("CHitInfo", "kind");
    /// <inheritdoc cref="HitInfoMode"/>
    public static readonly int HitInfoPoint = Field<System.Numerics.Vector3>("CHitInfo", "point");
    /// <inheritdoc cref="HitInfoMode"/>
    public static readonly int HitInfoGob = Field<IntPtr>("CHitInfo", "gob");
    /// <inheritdoc cref="HitInfoMode"/>
    public const int SizeOfHitInfo = 0x80;

    // The rest of CHitInfo. A cast must fill it byte-identically, because the game layer reads the record
    // the engine filled; the INPUT fields are the caller's and a cast leaves them untouched. Verified on both
    // builds by disassembling CHitInfo::ClearOutput (rva 0xc5a90) and Reset (rva 0xd3090): the same set of
    // stores at the same offsets as Linux.

    /// <summary>INPUT: a 64-bit surface mask, tested as <c>mask &gt;&gt; face.surface &amp; 1</c> by
    /// <c>HitCheckAABBnode</c> @0x43da50 and, for bit 30, by <c>PartTrigger::HitCheckGeom</c>.</summary>
    public static readonly int HitInfoSurfaceMask = Field<long>("CHitInfo", "surfaceMask");
    /// <summary>INPUT: non-zero makes <c>PartTriMesh::HitCheckGeom</c> test the expanded box and no
    /// triangles, which is what every mouse pick does (<c>GameCameraHitCheck</c> @0x63a270 sets it).</summary>
    public static readonly int HitInfoBoxOnly = Field<int>("CHitInfo", "boxOnly");
    /// <summary>OUTPUT: the hit point in the hit PART's own space -- written at the leaf and never
    /// transformed back up, unlike <see cref="HitInfoPoint"/>.</summary>
    public static readonly int HitInfoLocalPoint = Field<System.Numerics.Vector3>("CHitInfo", "localPoint");
    /// <summary>OUTPUT: the hit surface as <c>1 &lt;&lt; id</c>.</summary>
    public static readonly int HitInfoSurface = Field<long>("CHitInfo", "surface");
    /// <summary>OUTPUT: the SafePointer's back-index into the hit object, -1 when unlinked.</summary>
    public static readonly int HitInfoSafeIndex = Field<int>("CHitInfo", "safeIndex");
    /// <summary>OUTPUT: the face index the hit landed on.</summary>
    public static readonly int HitInfoFace = Field<int>("CHitInfo", "face");
    /// <summary>OUTPUT: the hit normal, which a <c>PartTriMesh</c> TRIANGLE hit deliberately leaves zero --
    /// the engine's <c>polyhit</c> has no normal out -- while the AABB walk and the box faces write one.</summary>
    public static readonly int HitInfoNormal = Field<System.Numerics.Vector3>("CHitInfo", "normal");
    /// <summary>OUTPUT: the hit part's name pointer.</summary>
    public static readonly int HitInfoPartName = Field<IntPtr>("CHitInfo", "partName");
    /// <summary>OUTPUT: the hit trigger's payload, copied off the <c>PartTrigger</c>.</summary>
    public static readonly int HitInfoTrigger = Field<long>("CHitInfo", "trigger");
    /// <summary>INPUT: non-zero refuses a segment that starts inside a part's box.</summary>
    public static readonly int HitInfoRejectInside = Field<int>("CHitInfo", "rejectInside");
    /// <summary>INPUT: adds classification 4 to the skip set.</summary>
    public static readonly int HitInfoSkipCharacters = Field<byte>("CHitInfo", "skipCharacters");
    /// <summary>INPUT: 1 after <c>Reset</c>, which turns on the door gate <c>mindooralpha &lt;
    /// Gob+0x10c</c>.</summary>
    public static readonly int HitInfoDoorAlpha = Field<byte>("CHitInfo", "doorAlpha");

    // ================= engine constants that are not offsets =================

    /// <summary>The engine's "no such pool" token, tested at every one of the three VDO token fields
    /// (<c>cmp $0xffffffff,%eax</c> @0x4d003a) -- an absent token is skipped, not an error.</summary>
    public const uint VdoNoPool = 0xFFFFFFFF;

    /// <summary>Range that tells a directional (sun/moon) light from a placed one: directionals carry
    /// ~100000, points ~10. Read off <see cref="LightRange"/> by everything that has to tell them apart.</summary>
    public const float DirectionalRange = 1000f;

    /// <summary><c>CAMERA_FLAG_DISABLE_COLLISION</c> (nwscript.nss), the <see cref="ModuleCameraFlags"/> bit
    /// <c>UpdateCameraCollision</c> refuses on.</summary>
    public const int CameraFlagDisableCollision = 0x02;

    // ================= build key =================

    /// <summary>The running client's build key, whatever it is -- logged even on mismatch, so the stand-down
    /// line can name what was actually loaded.</summary>
    public static string BuildKey => _key ??= RustHost.DetectImageIdentity(out _imageLo, out _imageHi, out _);

    /// <summary>Where the client image is loaded: the module base on Windows; on Linux the exe's lowest mapping (its
    /// first PT_LOAD sits at vaddr 0, so nm addresses are offsets from it), which the build-key read takes from
    /// <c>/proc/self/maps</c>.</summary>
    public static IntPtr ImageBase { get { _ = BuildKey; return (IntPtr)(long)_imageLo; } }

    /// <summary>True when <paramref name="p"/> lies inside the client image's mappings. A build key is not proof of the
    /// image: run-demo's stub host carries the client's build-id around a few KB of code.</summary>
    public static bool InImage(IntPtr p) { _ = BuildKey; return (ulong)p >= _imageLo && (ulong)p < _imageHi; }

    /// <summary>Is the running client a build we have measured (<see cref="ClientBuilds"/>)? The extender's
    /// one rot policy: <see cref="ServiceHost.Run"/> asks it before discovery and stands the whole unit down,
    /// so no per-feature gate can be the first to notice.</summary>
    public static bool KeyOk => ClientBuilds.Current != null;

    /// <summary>Rows the running build's file gives no Windows value (<c>-</c>). Zero is the section-3 finish
    /// line. Counted on BOTH platforms -- the migration is worked on Linux, and a counter that only moves on
    /// Windows is not visible where the work happens.</summary>
    public static int UnresolvedCount { get; private set; }

    /// <summary>Rows with no value for the OS we are running on -- read as 0, so <see cref="Require"/> stands
    /// down every feature that reads one.</summary>
    public static int MissingCount { get; private set; }

    /// <summary>Unit gate, <see cref="SymbolMap.Require"/>'s pattern for layout rather than symbols: a
    /// feature that reads engine memory calls this at the top of <c>Initialize</c> and stands down whole if
    /// the answer is no, because an offset measured on a different build renders garbage.</summary>
    /// <param name="classes">The engine classes this feature reads; empty means "every row".</param>
    public static bool Require(ExtenderLog log, string feature, params string[] classes)
    {
        if (!KeyOk)
        {
            log.Always($"{feature}: standing down as a unit -- client build {BuildKey} is not a known build " +
                       $"({ClientBuilds.Known}) (rot: docs/update-day.md)");
            return false;
        }
        int missing = classes.Length == 0 ? MissingCount : MissingIn(classes);
        if (missing > 0)
        {
            log.Always($"{feature}: standing down as a unit -- {missing} engine offset(s) have no value for " +
                       $"this OS in build {ClientBuilds.Current?.Name} (docs/update-day.md)");
            return false;
        }
        return true;
    }

    /// <summary>Join <c>/knobs</c>. Once, from the host.</summary>
    public static void Register() => KnobSurface.Note(() =>
        $"engine layout: {Registry.Rows.Count} offset(s), {UnresolvedCount} without a Windows value, {MissingCount} missing here; " +
        $"build {BuildKey} = {ClientBuilds.Current?.Name ?? $"UNKNOWN -- ROT (known: {ClientBuilds.Known})"}");

    // ================= probes =================

    /// <summary>What a resolved offset can assert about live memory before anything renders off it.</summary>
    private enum Expect
    {
        /// <summary>Nothing this offset can cheaply claim.</summary>
        None,
        /// <summary>A boolean field: the dword is 0 or 1. A wrong offset lands in a pointer or a float.</summary>
        Byte01,
        /// <summary><see cref="Byte01"/> on a ONE-byte field, which is what <c>Field&lt;byte&gt;</c> turns it into:
        /// the dword read would take in padding bytes no constructor writes (Gob+0x199's two neighbours stood
        /// the renderer down on heap garbage).</summary>
        Bool8,
        /// <summary>A vtable slot: <c>*(*obj + off)</c> is a code address inside the client image.</summary>
        VtblSlot,
    }

    /// <summary>
    /// Validate this class's resolved offsets against a live instance, once, and stand the caller down
    /// loudly rather than let it render off a wrong offset. Call at the first sighting of a pointer of that
    /// class, behind the caller's own one-shot latch -- a name lookup does not belong in a frame loop.
    /// </summary>
    /// <returns>false if any probe failed -- the caller should treat that as rot.</returns>
    public static bool Probe(string cls, IntPtr obj, ExtenderLog? log)
    {
        if (obj == IntPtr.Zero) return true;
        _ = BuildKey;   // the key readers are also what fill the image range VtblSlot compares against
        bool ok = true;
        for (int i = 0; i < Registry.Rows.Count; i++)
        {
            Row r = Registry.Rows[i];
            if (r.Class != cls || r.Expect == Expect.None) continue;
            if (Holds(r, obj)) continue;
            log?.Always($"layout: probe FAILED -- {r.Class}.{r.Field} at +0x{r.Value:x} " +
                        $"(build {BuildKey}); re-measure, docs/update-day.md");
            ok = false;
        }
        return ok;
    }

    private static bool Holds(Row r, IntPtr obj)
    {
        switch (r.Expect)
        {
            case Expect.Byte01:
                int v = *(int*)(obj + r.Value);
                return v == 0 || v == 1;
            case Expect.Bool8:
                byte b = *(byte*)(obj + r.Value);
                return b <= 1;
            case Expect.VtblSlot:
                IntPtr vtbl = *(IntPtr*)obj;
                if (vtbl == IntPtr.Zero) return true;   // no instance to judge, not a failed probe
                IntPtr fn = *(IntPtr*)(vtbl + r.Value);
                return (ulong)fn >= _imageLo && (ulong)fn < _imageHi;
            default:
                return true;
        }
    }

    // ---- CX-103/104/105 ----

    /// <summary>Gob -&gt; its <c>CAurObjectVisualTransformData</c>, whose FIRST member is the scale
    /// <c>LerpFloat</c> that <c>Gob::GetAdjustedScale</c> @0x437cf0 reads. The gob loop of
    /// <c>Scene::AddPartsToDrawBuckets</c> folds each attach-chain ancestor's <c>Lerped</c> into the pushed
    /// scale -- the one placement term <c>Part::GetWorld</c> does not carry.</summary>
    public static readonly int GobScaleLerp = Field<CX.Engine.LerpFloat>("Gob", "scaleLerp", embedded: true);
    /// <summary>The other factor of <c>Gob::GetAdjustedScale</c> -- <c>Lerped(gob+0x1c0) *
    /// *(float*)(gob+0x49c)</c>. Read only as a CHANGE-DETECTION input (a plain load, where the getter is six
    /// <c>LerpFloat::Lerped</c> calls); the composed scale still comes from the getter.</summary>
    public static readonly int GobScaleBase = Field<float>("Gob", "scaleBase");
    /// <summary><c>LerpFloat</c>: the value a settled one holds. <c>LerpFloat::Lerped</c> (@0x5f8fc0 /
    /// rva 0x2e9a80) returns it unchanged while the record's mode word is 0.</summary>
    public static readonly int LerpValue = Field<float>("LerpFloat", "value");
    /// <summary>LerpFloat -&gt; the value the lerp starts from (<c>WriteGFF</c> rva 0x2ea250 writes it as ValueFrom);
    /// <see cref="LerpValue"/> is where it ends. <c>Gob::Gob</c> seeds both with the same start.</summary>
    public static readonly int LerpFrom = Field<float>("LerpFloat", "from");
    /// <summary>The gob's bounding sphere, in the form the engine's own BSP visitor @0x481000 uses --
    /// radius at +0x178, LOCAL centre at +0x17c. That visitor computes the LOD distance as
    /// <c>|camPos - (gob.position + gob.rot * centre)|^2</c>, and <c>Scene::AddPartsToDrawBuckets</c> feeds the
    /// same pair to <c>SphereAbovePlane</c>. Alloy's visible-gob list uses it the same way.</summary>
    public static readonly int GobRadius = Field<float>("Gob", "radius");
    /// <inheritdoc cref="GobRadius"/>
    public static readonly int GobCentre = Field<System.Numerics.Vector3>("Gob", "centre");
    /// <summary>The gob loop's <c>SynchronizeHierarchies(gob+0x90, parent+0x90)</c> gate. An attached
    /// gob with this set has its part tree's locals OVERWRITTEN from its parent's every frame, by
    /// <c>Scene::AddPartsToDrawBuckets</c>. The owned composition reads the locals AFTER that write, so the
    /// field is a "this gob's locals are the parent's" note rather than a term of the matrix.</summary>
    public static readonly int GobSyncHier = Field<byte>("Gob", "syncHier");
    /// <summary><c>Gob::SetLODModel</c>'s output level, 0/1/2, and the two switch distances it picks it
    /// by -- each scaled by <c>g_fLODScaleFactor</c> and compared against the squared camera distance.</summary>
    public static readonly int GobLodLevel = Field<int>("Gob", "lodLevel");
    /// <inheritdoc cref="GobLodLevel"/>
    public static readonly int GobLodNear = Field<float>("Gob", "lodNear");
    /// <inheritdoc cref="GobLodLevel"/>
    public static readonly int GobLodFar = Field<float>("Gob", "lodFar");

    // ================= plumbing =================

    private readonly record struct Row(string Class, string Field, int Value, Expect Expect, bool Missing);

    private static string? _key;

    /// <summary>Declare a row: its value for this OS is the running build's (<see cref="ClientBuilds"/>).
    /// No value reads as 0 and counts as missing, which <see cref="Require"/> refuses.</summary>
    /// <param name="sig">A <c>vtbl.*</c> row's signature, <c>"R(T name, ...)"</c> without <c>this</c>: for
    /// <c>tools/engine/views.py</c>, which emits the typed virtual call.</param>

    // ---- CX-120 seam-obj: the Aurora seam shell. These are the offsets at which the SEAM places the
    // fields the game layer reads without a vtable, and they are the engine's own, per build and per OS
    // -- a shell whose words sat anywhere else would be a facade the game writes past the end of
    // (CX-182, managed/Alloy/Seam/README.md). ----
    /// <summary>EnableForceAnimations / IsForceAnimated.</summary>
    public static readonly int SeamGobForceAnim = Field<byte>("Gob", "seamForceAnim");
    /// <summary>EnableAnimations / IsAnimating.</summary>
    public static readonly int SeamGobAnimEnabled = Field<byte>("Gob", "seamAnimEnabled");
    /// <summary>inline char[0x40]; Gob::GetName returns its address.</summary>
    public static readonly int SeamGobName = Field<byte>("Gob", "seamName", count: 0x40);
    /// <summary>TurnOnShadows / TurnOffShadows, a 16-bit store.</summary>
    public static readonly int SeamGobShadows = Field<short>("Gob", "seamShadows");
    /// <summary>SetRenderPersonalSpace.</summary>
    public static readonly int SeamGobPersonalSpace = Field<byte>("Gob", "seamPersonalSpace");
    /// <summary>ScaleObject's two channels, 0x4a0 and 0x4a4.</summary>
    public static readonly int SeamGobScaleChannel = Field<float>("Gob", "seamScaleChannel");
    /// <summary>CExoArrayList<Gob*> of attachments.</summary>
    public static readonly int SeamGobAttachList = Field<IntPtr>("Gob", "seamAttachList");
    /// <summary>GetRandomPart's cached total, -1 = stale.</summary>
    public static readonly int SeamGobTriMeshArea = Field<float>("Gob", "seamTriMeshArea");
    /// <summary>NewCAurObject's operator new size.</summary>
    public static readonly int SeamGobSizeof = Field<int>("Gob", "seamSizeof");
    /// <summary>SafePointerList array pointer.</summary>
    public static readonly int SeamSceneSafeList = Field<IntPtr>("Scene", "seamSafeList");
    /// <summary>NewCAurScene's operator new size.</summary>
    public static readonly int SeamSceneSizeof = Field<int>("Scene", "seamSizeof");
    /// <summary>The <c>CAurString</c> sub-object's vptr inside a <c>StringGob</c>, 0x4c0 on BOTH images
    /// (<c>RemoveAuroraString</c>'s <c>lea -0x4c0(%rcx)</c> on Windows, the argument minus 0x4c0 on Linux). It
    /// is NOT the exported <c>StringGob</c> readers' this-adjust, which is 0 on Windows: wiring the shell to that
    /// one put the CAurString vtable over the primary vptr at +0.</summary>
    public static readonly int SeamStringGobStringSub = Field<IntPtr>("StringGob", "seamStringSub");
    /// <summary>NewCAurString's operator new size.</summary>
    public static readonly int SeamStringGobSizeof = Field<int>("StringGob", "seamSizeof");
    /// <summary>the CAurObject (Gob) sub-object.</summary>
    public static readonly int SeamCameraGobSub = Field<byte>("Camera", "seamGobSub");
    /// <summary>Camera::Camera's operator new size -- the ONE class whose size differs per OS.</summary>
    public static readonly int SeamCameraSizeof = Field<int>("Camera", "seamSizeof");

    /// <summary>the callback function pointer.</summary>
    public static readonly int SeamCallBackFn = Field<IntPtr>("CallBack", "seamFn");
    /// <summary>the callback's registered user data.</summary>
    public static readonly int SeamCallBackData = Field<IntPtr>("CallBack", "seamData");
    /// <summary>Gob::RegisterCallBack's operator new size.</summary>
    public static readonly int SeamCallBackSizeof = Field<int>("CallBack", "seamSizeof");
    /// <summary><c>CallBack</c>: the event name, a NUL-terminated array inline at the start of the record.</summary>
    public static readonly int SeamCallBackName = Field<byte>("CallBack", "seamName", count: 0x20);
    /// <summary>Itanium slot 1; MSVC's single scalar-deleting destructor is slot 0.</summary>
    public static readonly int SeamCAurBehaviorVtblDtorDeleting = Field("CAurBehavior", "vtbl.dtorDeleting", Expect.VtblSlot);
    /// <summary>CAurBehavior::Message(char const*).</summary>
    public static readonly int SeamCAurBehaviorVtblMessage = Field("CAurBehavior", "vtbl.Message", Expect.VtblSlot);
    /// <summary>CAurBehavior::GetType() -> int.</summary>
    public static readonly int SeamCAurBehaviorVtblGetType = Field("CAurBehavior", "vtbl.GetType", Expect.VtblSlot);

    private static int Field(string cls, string field, Expect probe = Expect.None, string? sig = null)
    {
        (int? linux, int? win) = ClientBuilds.Offset(cls, field);
        int? mine = OperatingSystem.IsWindows() ? win : linux;
        if (win == null) UnresolvedCount++;
        if (mine == null) MissingCount++;
        Registry.Rows.Add(new Row(cls, field, mine ?? 0, probe, mine == null));
        return mine ?? 0;
    }

    /// <summary>A row whose field holds a <typeparamref name="T"/> -- an engine view (<c>CX.Engine</c>) for
    /// a pointer to a class, else the primitive. The type is for <c>tools/engine/views.py</c>.</summary>
    /// <param name="count">Non-zero: an embedded array of that many, so the view gets a <c>Span</c>.</param>
    /// <param name="embedded">The field IS a <typeparamref name="T"/> record, not a pointer to one.</param>
    private static int Field<T>(string cls, string field, Expect probe = Expect.None, int count = 0, bool embedded = false) where T : allows ref struct
        => Field(cls, field, probe == Expect.Byte01 && typeof(T) == typeof(byte) ? Expect.Bool8 : probe);

    /// <summary>Every declared (class, field), for <see cref="ClientBuilds"/>' completeness check.</summary>
    internal static IEnumerable<(string Class, string Field)> Declared
    {
        get
        {
            foreach (Row r in Registry.Rows) yield return (r.Class, r.Field);
        }
    }

    /// <summary>The resolved value of row <c>cls.field</c>, or null when no such row is declared. For
    /// <see cref="ClientBuilds"/>' check that an override names a real row and actually landed.</summary>
    internal static int? RowValue(string cls, string field)
    {
        foreach (Row r in Registry.Rows)
            if (r.Class == cls && r.Field == field) return r.Value;
        return null;
    }

    /// <summary>Missing rows belonging to these engine classes. The gate is per feature, so the counter it
    /// reads has to be too: a renderer class nobody has measured must not stand the nameplates down.</summary>
    private static int MissingIn(string[] classes)
    {
        int n = 0;
        for (int i = 0; i < Registry.Rows.Count; i++)
            if (Registry.Rows[i].Missing && Array.IndexOf(classes, Registry.Rows[i].Class) >= 0) n++;
        return n;
    }

    // ---- build key readers ----

    private static ulong _imageLo, _imageHi;

    /// <summary>A <c>/proc/self/maps</c> line with no path: address, perms, offset, device, inode, nothing else.</summary>
    internal static bool IsAnonymous(string line) => RustHost.IsAnonymousMapsLine(line);

    // ---- CX-109/110 ----

    /// <summary>Camera -&gt; the <c>Scene*</c> the camera renders. <c>Camera::RenderScene</c> (@0x4a7920 /
    /// rva 0x5a5d0) returns at once when it is null and dispatches <c>Scene::Render</c> on it;
    /// <c>Camera::AttachToScene</c> is its writer. Same offset on both builds, below Camera's measured
    /// <c>+0x4</c> segment (<see cref="CamViewX"/>).</summary>
    public static readonly int CameraScene = Field<CX.Engine.Scene>("Camera", "scene");

    /// <summary>The whole object's size, so a CX scene shell can own one. <c>Scene::Scene</c> allocates it
    /// with <c>operator new(0x870)</c> on BOTH OSes -- read off the Linux decompile @0x4724f0 and the Windows
    /// <c>??0Scene@@QEAA@PEBD@Z</c> (<c>mov $0x870,%ecx</c> immediately before the ctor call), not assumed
    /// equal.</summary>
    public static readonly int WindManagerSize = Field<int>("WindManager", "size");
    /// <summary>WindManager -&gt; the base wind <c>Vector</c>. Zero in normal play: the default ctor zeroes
    /// it and its only writer is the <c>setglobalwind</c> console command. Read each tick anyway, so a console
    /// or script-set wind still blows (<see cref="CX.Alloy.AlloyWind"/>). Every WindManager row here is
    /// identical on Windows, read off <c>updateTimer</c>, <c>GetGlobalWind</c> and <c>pointSourceWindVector</c>.</summary>
    public static readonly int WindBase = Field<System.Numerics.Vector3>("WindManager", "baseWind");
    /// <summary>WindManager -&gt; the maximum yaw deviation, in the units
    /// <c>WindManager::GetGlobalWind</c> @0x490ab0 hands <c>sincosf</c> (so the quaternion turns by twice it).
    /// The default ctor writes 130.0; <c>WindManager::SetMaximumDeviation</c> @0x4904d0 is the other writer.
    /// <inheritdoc cref="WindBase"/></summary>
    public static readonly int WindMaxYaw = Field<float>("WindManager", "maxYaw");
    /// <summary>WindManager -&gt; the maximum PITCH deviation, the second of
    /// <c>SetMaximumDeviation</c>'s pair. Default 0, i.e. vanilla wind does not tilt.
    /// <inheritdoc cref="WindBase"/></summary>
    public static readonly int WindMaxPitch = Field<float>("WindManager", "maxPitch");
    /// <summary>WindManager -&gt; how long one noise field lasts, in seconds
    /// (<c>WindManager::SetUpdateTimeoutValue</c> @0x490450; default 0.5). The accumulator at <c>+0x854</c>
    /// and the blend at <c>+0x850</c> are the ENGINE's clock and Alloy keeps its own, so neither has a row.
    /// <inheritdoc cref="WindBase"/></summary>
    public static readonly int WindPeriod = Field<float>("WindManager", "period");

    // ---- CX-113: the engine's model/animation tables, read ONLY by the live verify (CX.Alloy.ModelVerify).
    //      Measured on both builds: Linux from the decompilation of FindAnimation @0x497c30 and FindAnimScale
    //      @0x499b10, Windows by disassembling their own exports (?FindAnimation@@YAPEAVAnimation@@PEAVModel@@PEBD@Z
    //      rva 0x50f80, ?FindAnimScale@@YAMPEAVModel@@PEAVAnimation@@@Z rva 0x50ed0) -- the same +0x98 / +0xa0 /
    //      +0xa8 / +0xcc loads appear in both, so every value below is identical on the two platforms. The name
    //      Model's own name has no row of its own: it is MaxTree's field, which Model and Animation both derive
    //      from (MaxTree::MaxTree @0x43a5b0 strncpy()s it to this+0x10 with a 0x3f cap, i.e. char[64]), so the
    //      existing AnimationName row reads both. ----

    /// <summary>Model -&gt; its own <c>Animation*</c> array, and how many entries it has. Grown by
    /// <c>newanim</c> @0x447fe0 and walked by <c>FindAnimation</c>; the supermodel's are NOT in it, which is
    /// why the lookup is a chain walk.</summary>
    public static readonly int MdlcModelAnims = Field<IntPtr>("Model", "anims");
    /// <inheritdoc cref="MdlcModelAnims"/>
    public static readonly int MdlcModelAnimCount = Field<int>("Model", "animCount");
    /// <summary>Model -&gt; its supermodel, the one reference <c>setsupermodel</c> @0x44cd20 takes and
    /// <c>Model::InternalDestructor</c> @0x443de0 drops.</summary>
    public static readonly int MdlcModelSuper = Field<CX.Engine.Model>("Model", "super");
    /// <summary>Model -&gt; <c>setanimationscale</c> @0x446210's value, 1.0 unless the file sets it.
    /// <c>FindAnimScale</c> multiplies it in for every model BELOW the one owning the animation.</summary>
    public static readonly int MdlcModelAnimScale = Field<float>("Model", "animScale");
    /// <summary>
    /// The one runnable check. Proves the three forms register and count, that the build key reads,
    /// and -- the part that matters -- that a deliberately wrong offset makes a probe FAIL rather than pass
    /// quietly. Off-device: the probe runs against a hand-built fake object, not the client.
    /// </summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)] public static void SelfCheck(ExtenderLog log)
    {
        int before = Registry.Rows.Count, unresolvedBefore = UnresolvedCount, missingBefore = MissingCount;
        // A row no build file gives a value: it must read 0, count as missing, and gate its class.
        int gap = Field("SelfCheck", "gap");
        if (gap != 0 || Registry.Rows.Count != before + 1) { log.Always("layout selfcheck FAIL: a gap did not read 0"); return; }
        if (MissingCount != missingBefore + 1 || MissingIn(["SelfCheck"]) != 1 || MissingIn(["Nope"]) != 0)
        { log.Always("layout selfcheck FAIL: missing counter"); return; }

        // A probe that cannot fail is not a probe: +0x40 holds 2, which no boolean does.
        long* fake = stackalloc long[16];
        for (int i = 0; i < 16; i++) fake[i] = 0;
        *(int*)((byte*)fake + 0x38) = 1;
        *(int*)((byte*)fake + 0x40) = 2;
        Registry.Rows.Add(new Row("SelfCheckProbe", "good", 0x38, Expect.Byte01, false));
        if (!Probe("SelfCheckProbe", (IntPtr)fake, null)) { log.Always("layout selfcheck FAIL: good probe rejected"); return; }
        Registry.Rows.Add(new Row("SelfCheckProbe", "bad", 0x40, Expect.Byte01, false));
        if (Probe("SelfCheckProbe", (IntPtr)fake, null)) { log.Always("layout selfcheck FAIL: bad probe accepted"); return; }

        // The .bss tail is a nameless maps line; [heap] and the exe's own lines are not.
        if (!IsAnonymous("01a12000-01bbb000 rw-p 00000000 00:00 0 ")
            || IsAnonymous("5600a000-5600c000 rw-p 00000000 00:00 0                          [heap]")
            || IsAnonymous("00400000-01a37000 r-xp 00000000 08:02 1234 /games/nwmain-linux"))
        { log.Always("layout selfcheck FAIL: a maps line was misread -- nuklear's .bss buffers fall outside the image"); return; }

        Registry.Rows.RemoveRange(before, Registry.Rows.Count - before);
        UnresolvedCount = unresolvedBefore;
        MissingCount = missingBefore;
        log.Info($"layout selfcheck ok: {Registry.Rows.Count} offset(s), {UnresolvedCount} without a Windows value, " +
                 $"{MissingCount} missing here, build {BuildKey}");
    }
}
