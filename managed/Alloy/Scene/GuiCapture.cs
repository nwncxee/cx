using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The draw list of Alloy's GUI path. Every scene with no tile BSP (panels, menus, minimap, compass, cursor
/// overlay, previews) is walked from the scene database into layers of records -- geometry, state and the
/// content program a part's material names -- which <see cref="GuiPass"/> issues. The
/// list is BUILT here: no engine draw funnel feeds it and no draw of it is handed back to one.
/// </summary>
internal static unsafe class GuiCapture
{
    /// <summary>One GUI scene as drawn: its viewport (<c>GLRender::m_viewport</c> as <c>Camera::RenderScene</c> left it),
    /// its run of draws, and the depth treatment <c>Camera::RenderScene</c> @0x4a7920 gives the view: every GUI view
    /// shares ONE depth buffer, cleared (<c>Clear(2)</c>, depth+stencil, unscissored) only at the first GUI view after a
    /// non-GUI one, and split by depth RANGE -- the five overlay scenes in [0, 0.02], every other panel in [0.021, 0.1].</summary>
    internal struct Layer
    {
        public int X, Y, W, H, SX, SY, SW, SH, First, Count;
        public float Near, Far;
        public bool Clear;
        /// <summary>One of the two scenes the engine draws after NUI (<see cref="AlloyCamera.AfterNui"/>).</summary>
        public bool Overlay;
        /// <summary>The first of the two, the engine's load screen among it, and the last, the cursor's: the area-change
        /// effect draws in place of the one and under the other.</summary>
        public bool LoadScreen, Cursor;
        public uint Target;
        /// <summary>The run of its draws that is the load screen's bar; none where the count is 0.</summary>
        public int BarFirst, BarCount;
    }

    /// <summary>One draw in a layer. <see cref="Format"/> is the stream format the flush builds a VAO for
    /// (<see cref="Stream"/> true); <see cref="Offset"/> is an element BYTE offset when <see cref="Indexed"/>,
    /// else the first vertex.</summary>
    internal struct Draw
    {
        public bool Weighted;
        public AlloyClass ModelClass;
        public bool ModelCoverage;
        public float ModelZ;
        public bool Stream, Indexed, Blend, DepthTest, DepthWrite, Cull;
        public int Count, BaseVertex, Stride, Tex;
        /// <summary>The GL texture a <see cref="GuiCapture.FlagEnvMap"/> draw reflects; 0 = whatever is bound.</summary>
        public int EnvTex;
        public uint Prim, Format, Src, Dst;
        public long Offset;
        /// <summary>This draw's geometry is the mesh arena's, in the <see cref="ArenaFmt"/> layout; false =
        /// it is staged through the flush's own stream for <see cref="Format"/>.</summary>
        public bool Arena;
        /// <summary>With <see cref="Arena"/>: which mesh arena layout to bind the buffers of. Meaningless for a
        /// stream draw.</summary>
        public int ArenaFmt;
        /// <summary>The content program this draw runs (<see cref="GuiContent.Key"/>); 0 = Alloy's GUI program.</summary>
        public int Content;
        /// <summary>With <see cref="Content"/>: this draw's entry in <see cref="Con"/>, -1 for none.</summary>
        public int ConAt;
    }

    /// <summary>The material units past the diffuse a content stage can name: <c>texUnit1</c>..<c>texUnit10</c>.</summary>
    internal const int ConMapCount = 10;

    [System.Runtime.CompilerServices.InlineArray(ConMapCount)]
    internal struct ConMaps { private int _first; }

    /// <summary>What a GUI part's content pair reads beside its record: the pair's feature id, the <see cref="Db.ContentTable"/>
    /// row, the recipe's slot mask and the GL name of each material unit, 0 where it binds nothing.</summary>
    internal struct ConDraw
    {
        public int Feat, Row, Slots, Recipe, FailedUnits;
        public ConMaps Maps;
    }

    /// <summary>A flush's content draws (initial capacity and runaway sanity ceiling).</summary>
    internal const int InitConDraws = 256, MaxConDraws = 1 << 20;

    /// <summary>This flush's content draws and how many there are.</summary>
    internal sealed class ConState
    {
        public ConDraw[] Draws = new ConDraw[InitConDraws];
        public int N;
    }

    internal static readonly ConState Con = new();

    /// <summary>Floats per draw record, which is <see cref="GuiPass"/>'s SSBO stride (16 vec4): mvp, mv, the texture
    /// 2x2, globalColor, ambient, diffuse, emissive, (flags, bone base, 0, 0), padding.</summary>
    internal const int RecFloats = 64;
    /// <summary>Flag bits in a record's misc word.</summary>
    internal const int FlagTex = 1, FlagVColor = 2, FlagLit = 4, FlagAlphaTest = 8, FlagSkin = 16;
    /// <summary>This draw's texture is a PLT pair texture, so the fragment stage resolves it through the
    /// master palette with the ten rows carried in the record (floats 54, 55 and 56..63).</summary>
    internal const int FlagPlt = 32;
    /// <summary>The texel's alpha is not coverage (a PLT palette's or an env map's reflectivity): the fragment stage
    /// draws it as 1.</summary>
    internal const int FlagSolidTexel = 64;
    /// <summary>A lit draw takes a server's light: the record's globalColor lane carries its direction (view space, unit
    /// length), the ambient lane its ambient and the diffuse lane its colour.</summary>
    internal const int FlagServerLight = 128;
    /// <summary>A lit draw is env-mapped: the fragment stage reflects the scene's environment map, as the engine's
    /// specular light does for a material that names one.</summary>
    internal const int FlagEnvMap = 256;
    /// <summary>With <see cref="FlagEnvMap"/>: a texture is bound for the part to reflect. Without it the part takes the grey bake.</summary>
    internal const int FlagEnvTex = 512;
    // Bits 10 and 11 are assigned at Vulkan upload for bindless images.
    internal const int FlagUvSets = 1 << 12;
    /// <summary>Initial GUI staging sizes and runaway sanity ceilings; every array doubles on demand up to its ceiling.</summary>
    internal const int InitDraws = 2048, MaxDraws = 1 << 22,
                       InitLayers = 256, MaxLayers = 1 << 20,
                       InitSkins = 64, MaxSkins = 1 << 16,
                       InitVtxBytes = 1 << 20, MaxVtxBytes = 128 << 20,
                       InitIdx = 1 << 16, IdxMax = 16 << 20;
    /// <summary>One <c>GLRender::m_bones</c> palette: 64 mat4.</summary>
    internal const int BoneFloats = AlloyRenderer.BoneFloats;

    private sealed class StagingState
    {
        public Layer[] Layers = new Layer[InitLayers];
        public Layer[] Order = new Layer[InitLayers];
        public RustP18GuiLayerOrderKey[] Keys = new RustP18GuiLayerOrderKey[InitLayers];
        public RustP18GuiLayerOrderKey[] KeyScratch = new RustP18GuiLayerOrderKey[InitLayers];
        public Draw[] Draws = new Draw[InitDraws];
        public int[] ModelOrder = new int[InitDraws];
        public GuiRec[] Records = new GuiRec[InitDraws];
        public BonePalette[] Bones = new BonePalette[InitSkins];
        public byte[] Vtx = new byte[InitVtxBytes];
        public ushort[] Idx = new ushort[InitIdx];
    }

    private static readonly StagingState _st = new();

    internal static Layer[] Layers => _st.Layers;
    internal static Draw[] Draws => _st.Draws;
    internal static GuiRec[] Records => _st.Records;
    internal static BonePalette[] Bones => _st.Bones;
    internal static byte[] Vtx => _st.Vtx;
    internal static ushort[] Idx => _st.Idx;
    internal static int LayerN, DrawN, SkinN, VtxN, IdxN;

    private static ExtenderLog? _log;

    /// <summary>Since boot: scenes and draws listed, and runs past a staging ceiling -- that last one is a hole in
    /// the GUI, so its first is an Always line and all three are on the status line.</summary>
    private static long _overflow, _layers, _draws;

    /// <summary>Take the log the ceilings report on. There is nothing to resolve: every GUI draw is built from
    /// the scene database, so no <c>GLRender</c> cache is read and no engine symbol is needed.</summary>
    internal static void Attach(ExtenderLog log) => _log = log;

    /// <summary><c>Camera::RenderScene</c>'s depth decision for one view. The RANGE is
    /// <see cref="AlloyCamera.DepthRange"/>'s, the one implementation of the name table;
    /// <paramref name="fovy"/> is needed because the engine treats ANY camera with a zero view angle as GUI.
    /// The CLEAR stays here, because the latch is per RUN of GUI views rather than per view.</summary>
    internal static void DepthOf(byte* name, ref bool latch, out float near, out float far, out bool clear,
                                float fovy = 1f)
        => RustHost.P18SceneCamDepthOf(name, ref latch, out near, out far, out clear, fovy);

    /// <summary><c>RenderOnlyGobs</c>' two strcasecmp's: the character-preview model view and the compass are the only
    /// GUI scenes it lights. A model view's scene past the first carries the digits the engine's unique-name rule appends
    /// (<c>sceneGUI_guiModelView1</c>). The engine lights the exact name only, and CX shows its own views to it as that,
    /// so here the digits are accepted after the model view's name and after no other.</summary>
    internal static bool IsLitScene(byte* name) => RustHost.P18SceneGuiIsLitScene(name);

    /// <summary>Copy one run into staging and point <paramref name="d"/> at it. Indexed: the referenced vertex span is
    /// copied and the indices rebased onto it; otherwise <paramref name="first"/>/<paramref name="count"/> vertices. Every
    /// run starts on a multiple of its stride, so a draw addresses it by base or first vertex. False = over a ceiling.</summary>
    private static bool Stage(ref Draw d, byte* vtx, int stride, uint fmt, uint glPrim, ReadOnlySpan<ushort> idx, int count, int first)
    {
        RustP18GuiStagePlanOut plan = RustHost.P18SceneGuiPlanStage(VtxN, IdxN, stride, count, first, !idx.IsEmpty, idx);
        if (plan.Ok == 0) { Overflow("staging"); return false; }
        if (!idx.IsEmpty && !EnsureIdx((long)plan.NewIdxN)) return false;
        d.Arena = false; d.ArenaFmt = 0;   // Draws[] is reused across frames: a stale layout here would bind the wrong buffers
        d.Content = 0;
        int at = (int)plan.VtxAlignedOffset;
        int bytes = (int)plan.VtxCopyBytes;
        int lo = (int)plan.MinIdx;
        if (!EnsureVtx((long)plan.NewVtxN)) return false;
        if (bytes > 0)
        {
            if (vtx == null) return false;
            fixed (byte* dst = &Vtx[at])
                Buffer.MemoryCopy(vtx + (long)lo * stride, dst, Vtx.Length - at, bytes);
        }
        VtxN = (int)plan.NewVtxN;
        d.Stream = true; d.Stride = stride; d.Format = fmt; d.Prim = glPrim; d.Count = count;
        if (!idx.IsEmpty)
        {
            Span<ushort> dst = Idx.AsSpan(IdxN);
            for (int i = 0; i < count; i++) dst[i] = (ushort)(idx[i] - lo);
            d.Indexed = true; d.Offset = IdxN * 2L; d.BaseVertex = at / stride;
            IdxN = (int)plan.NewIdxN;
        }
        else { d.Indexed = false; d.Offset = at / stride; d.BaseVertex = 0; }
        return true;
    }

    /// <summary>Open a layer for draws that come through no engine funnel (nuklear's), with its own scissor. No
    /// depth clear, the full depth range: what follows is depth-test-off 2D.</summary>
    internal static bool BeginRawLayer(int x, int y, int w, int h, int sx, int sy, int sw, int sh)
    {
        if (!EnsureLayer()) return false;
        ref Layer l = ref Layers[LayerN++];
        l.X = x; l.Y = y; l.W = w; l.H = h; l.SX = sx; l.SY = sy; l.SW = sw; l.SH = sh;
        l.First = DrawN; l.Count = 0; l.Near = 0f; l.Far = 1f; l.Clear = false; l.Overlay = l.LoadScreen = l.Cursor = false; l.Target = 0; l.BarCount = 0;
        return true;
    }

    /// <summary>The longest scene name <see cref="DepthOf"/>'s table can need, plus its terminator.
    /// The names it tests are <c>sceneGUI_Viewport_Compass</c> and friends; 64 is past every one.</summary>
    internal const int MaxSceneName = 64;

    /// <summary>Open a layer for a GUI scene drawn out of the scene database -- the engine's own
    /// <c>RenderOnlyGobs</c> layer without the engine. The depth range and clear are the caller's, which asked
    /// <see cref="DepthOf"/>; so is the RECT, off the snapshot, because no engine camera writes this view's
    /// rect into <c>GLRender::m_viewport</c>, and a zero-width layer is skipped by <see cref="GuiPass"/>.</summary>
    internal static bool BeginDbLayer(int x, int y, int w, int h, float near, float far, bool clear, bool overlay)
    {
        if (!EnsureLayer()) return false;
        ref Layer l = ref Layers[LayerN++];
        l.X = l.SX = x; l.Y = l.SY = y; l.W = l.SW = w; l.H = l.SH = h;
        l.First = DrawN; l.Count = 0; l.Near = near; l.Far = far; l.Clear = clear; l.Overlay = overlay; l.LoadScreen = l.Cursor = false; l.Target = 0; l.BarCount = 0;
        return true;
    }

    /// <summary>What the open layer drew from draw <paramref name="first"/> on is the load screen's bar.</summary>
    internal static void BarDrawn(int first)
    {
        ref Layer l = ref Layers[LayerN - 1];
        (l.BarFirst, l.BarCount) = (first, DrawN - first);
    }

    /// <summary>One database part's geometry, as <see cref="DbPart"/> takes it. A struct rather than fifteen
    /// arguments, and every term is a column or an interned recipe read -- nothing here is harvested from a
    /// <c>GLRender</c> cache, because no engine draw runs to fill one.</summary>
    internal struct DbDraw
    {
        /// <summary>The primitive mode and the two blend factors, as the engine's enum values.</summary>
        public uint Prim, Src, Dst;
        /// <summary>This part draws out of the mesh arena, in this layout (<c>MeshArena.Fmt</c>).</summary>
        public bool Arena;
        public int ArenaFmt;
        public int Count, BaseVertex, Tex;
        /// <summary>The DB bone slot whose 64-matrix palette poses this draw; -1 = rigid.</summary>
        public int Bones;
        /// <summary>The material's content-program key; 0 = Alloy's GUI program.</summary>
        public int Content;
        /// <summary>With <see cref="Content"/>: what the pair reads beside the record.</summary>
        public ConDraw Con;
        public long Offset;
        public Matrix4x4 Mvp, Mv;
        public Vector3 ModelCenter;
        /// <summary>The record's <c>globalColor</c> lane: the object's tint, with the part's alpha folded in.</summary>
        public Vector4 Colour, Ambient, Diffuse, Emissive;
        public AlloyClass ModelClass;
        public bool ModelCoverage;
        public bool Blend, DepthTest, DepthWrite, Cull, AlphaTest, Lit;
        /// <summary>Draw the texel's alpha as 1: it is reflectivity here, never opacity.</summary>
        public bool SolidTexel;
        /// <summary>The draw reflects the scene's environment map (a lit, env-mapped part with a map present).</summary>
        public bool EnvMap;
        /// <summary>The GL texture the part reflects: its object's own environment map; 0 = none to reflect.</summary>
        public int EnvTex;
        /// <summary>The draw is shaded by a server's light, whose view-space direction is <see cref="LightDir"/>.</summary>
        public bool ServerLight;
        public Vector3 LightDir;
        /// <summary>The object's master-palette row per PLT layer, or null when the texture is not a PLT.
        /// <c>Gob::ReplaceTexture</c> carries exactly these to <c>Material::ReplaceTexturePLT</c>.</summary>
        public Col<ushort> PltRows;
        /// <summary>Where this draw's ten rows start in <see cref="PltRows"/>.</summary>
        public int PltAt;
    }

    /// <summary>One database part drawn into the open GUI layer -- a GUI control's model geometry, which has
    /// no engine funnel to be captured at. The record is the same 16 vec4 the engine's own GUI draws fill, so
    /// <see cref="GuiPass"/>'s program, SSBO and per-rect viewport are unchanged.</summary>
    internal static void DbPart(in DbDraw p)
    {
        if (p.Count <= 0 || !p.Arena || LayerN == 0 || !Room()) return;
        ref Draw d = ref Draws[DrawN];
        d.Stream = false; d.Indexed = true; d.Stride = 0; d.Format = 0;
        d.ConAt = -1;
        if (p.Content != 0 && EnsureCon())
        {
            Con.Draws[Con.N] = p.Con;
            d.ConAt = Con.N++;
        }
        d.Arena = p.Arena; d.ArenaFmt = p.ArenaFmt; d.Content = p.Content; d.Prim = p.Prim; d.Count = p.Count; d.Offset = p.Offset; d.BaseVertex = p.BaseVertex;
        d.ModelClass = p.ModelClass;
        d.ModelCoverage = p.ModelCoverage;
        d.ModelZ = p.ModelClass == AlloyClass.Blended ? Vector3.Transform(p.ModelCenter, p.Mv).Z : 0f;
        d.Blend = p.Blend; d.Src = p.Src; d.Dst = p.Dst;
        d.DepthTest = p.DepthTest; d.DepthWrite = p.DepthWrite; d.Cull = p.Cull; d.Tex = p.Tex; d.EnvTex = p.Lit && p.EnvMap ? p.EnvTex : 0;
        ref GuiRec rec = ref Records[DrawN];
        rec.Mvp = p.Mvp;
        rec.Mv = p.Mv;
        rec.TexRot = new Vector4(1f, 0f, 0f, 1f);
        rec.Colour = p.Lit && p.ServerLight ? new Vector4(p.LightDir, 0f) : p.Colour;
        rec.Ambient = p.Lit ? p.Ambient : Vector4.Zero;
        rec.Diffuse = p.Lit ? p.Diffuse : Vector4.Zero;
        rec.Emissive = p.Lit ? p.Emissive : Vector4.Zero;
        int flags = (p.Tex != 0 ? FlagTex : 0) | (p.AlphaTest ? FlagAlphaTest : 0) | (p.Lit ? FlagLit : 0)
                    | (p.SolidTexel ? FlagSolidTexel : 0) | (p.Lit && p.ServerLight ? FlagServerLight : 0)
                    | (p.Lit && p.EnvMap ? FlagEnvMap : 0) | (p.Lit && p.EnvMap && p.EnvTex != 0 ? FlagEnvTex : 0);
        if (p.Tex != 0 && p.PltRows.Length != 0)
        {
            for (int k = 0; k < 8; k++) rec.PltRows[k] = p.PltRows[p.PltAt + k];
            rec.PltRow8 = p.PltRows[p.PltAt + 8];
            rec.PltRow9 = p.PltRows[p.PltAt + 9];
            flags |= FlagPlt;
        }
        if (p.Arena && Db.MeshArena.CarriesUvSets((Db.MeshArena.Fmt)p.ArenaFmt)) flags |= FlagUvSets;
        if (p.Bones >= 0) flags = DbSkin(p.Bones, flags);
        Seal(flags);
        Layers[LayerN - 1].Count = DrawN - Layers[LayerN - 1].First;
    }

    /// <summary>Copy a DB part's solved palette beside the record. The source is the renderer's own DB bone
    /// stage -- the block the pose step wrote, not <c>GLRender::m_bones</c>, which nothing fills.
    /// <paramref name="at"/> is the part's absolute bone index.</summary>
    private static int DbSkin(int at, int flags)
    {
        if (!EnsureSkin()) return flags;
        Bones[SkinN] = AlloyRenderer.DbBoneStage(at / AlloyRenderer.BoneCount);
        // The base is an ABSOLUTE bone index, so a part holding a CELL of a slot (a rigged dangly) starts that
        // many matrices -- four vec4 each -- into the copy.
        Records[DrawN].BoneBase = SkinN * BoneFloats / 4 + at % AlloyRenderer.BoneCount * 4;
        SkinN++;
        return flags | FlagSkin;
    }

    // A DB scene is one contiguous layer. Rewind its staging cursors together so a
    // streaming preview cannot clear its last good target or leak rows into the next view.
    internal readonly record struct ModelStart(int Draw, int Skin, int Vertex, int Index, int Content)
    {
        internal static ModelStart Capture() => new(DrawN, SkinN, VtxN, IdxN, Con.N);

        internal void Defer()
        {
            LayerN--;
            DrawN = Draw;
            SkinN = Skin;
            VtxN = Vertex;
            IdxN = Index;
            Con.N = Content;
        }
    }

    /// <summary>Close the layer <see cref="BeginDbLayer"/> opened -- the LAST layer, which is the one it opened:
    /// a scene is one layer end to end, content program or not, so nothing splits it.</summary>
    internal static void EndDbLayer()
    {
        if (LayerN == 0) return;
        ref Layer cur = ref Layers[LayerN - 1];
        cur.Count = DrawN - cur.First;
        _layers++;
    }

    /// <summary>One CPU-built draw into the open raw layer -- unlit, blended with (<paramref name="src"/>,
    /// <paramref name="dst"/>), no depth, no cull, white global colour, identity texture matrix.</summary>
    internal static void Raw(byte* vtx, int stride, uint fmt, ushort* idx, int count, int first, uint glPrim,
                             in Matrix4x4 mvp, int tex, uint src, uint dst)
    {
        if (count <= 0 || !Room() || LayerN == 0) return;
        ref Draw d = ref Draws[DrawN];
        if (!Stage(ref d, vtx, stride, fmt, glPrim, idx == null ? default : new ReadOnlySpan<ushort>(idx, count), count, first)) return;
        d.Blend = true; d.Src = src; d.Dst = dst; d.DepthTest = false; d.DepthWrite = false; d.Cull = false; d.Tex = tex;
        ref GuiRec rec = ref Records[DrawN];
        rec.Mvp = mvp;
        rec.Mv = Matrix4x4.Identity;
        rec.TexRot = new Vector4(1f, 0f, 0f, 1f);
        rec.Colour = Vector4.One;
        Seal((tex != 0 ? FlagTex : 0) | ((fmt & GuiStream.FmtColor) != 0 ? FlagVColor : 0));
        Layers[LayerN - 1].Count = DrawN - Layers[LayerN - 1].First;
    }

    /// <summary>One run of CX-owned glyph quads into the open layer. The transform arrives as
    /// <paramref name="mvp"/> and the colour as <paramref name="rgba"/> (the run's markup or colour-table
    /// entry), so there is no matrix-stack or <c>globalColor</c> read; the vertices are the engine's own stream
    /// shape (format 0x804, 20 bytes, non-indexed triangles). Depth, primitive and blend pair are the CALLER's.</summary>
    internal static void TextRun(float* verts, int count, uint glPrim, in Matrix4x4 mvp, int tex,
                                 in Vector4 rgba, uint src, uint dst, bool depthTest, bool depthWrite)
    {
        if (count <= 0 || !Room() || LayerN == 0) return;
        ref Draw d = ref Draws[DrawN];
        if (!Stage(ref d, (byte*)verts, TextVertexStride, GuiStream.FmtPos | GuiStream.FmtUv0, glPrim,
                   default, count, 0)) return;
        d.Blend = true; d.Src = src; d.Dst = dst;
        d.DepthTest = depthTest; d.DepthWrite = depthWrite; d.Cull = false; d.Tex = tex;
        ref GuiRec rec = ref Records[DrawN];
        rec.Mvp = mvp;
        rec.Mv = mvp;
        rec.TexRot = new Vector4(1f, 0f, 0f, 1f);
        rec.Colour = rgba;
        Seal(tex != 0 ? FlagTex : 0);
        Layers[LayerN - 1].Count = DrawN - Layers[LayerN - 1].First;
        _textRuns++;
    }

    /// <summary>The engine's text vertex: position + uv, 20 bytes (<c>CAurFont::TextOut</c>'s stream).</summary>
    internal const int TextVertexStride = 20;
    private static long _textRuns;

    private static void Seal(int flags)
    {
        Records[DrawN].Flags = flags;
        DrawN++;
        _draws++;
    }

    private static bool EnsureLayer()
    {
        Layer[] layers = _st.Layers;
        if (LayerN < layers.Length) return true;
        int cap = RustHost.P18SceneGuiGrowCap(layers.Length, LayerN + 1, MaxLayers);
        if (cap == 0) { Overflow("layers"); return false; }
        Array.Resize(ref _st.Layers, cap);
        Array.Resize(ref _st.Order, cap);
        Array.Resize(ref _st.Keys, cap);
        Array.Resize(ref _st.KeyScratch, cap);
        return true;
    }

    private static bool Room()
    {
        Draw[] draws = _st.Draws;
        if (DrawN < draws.Length) return true;
        int cap = RustHost.P18SceneGuiGrowCap(draws.Length, DrawN + 1, MaxDraws);
        if (cap == 0) { Overflow("draws"); return false; }
        Array.Resize(ref _st.Draws, cap);
        Array.Resize(ref _st.ModelOrder, cap);
        Array.Resize(ref _st.Records, cap);
        return true;
    }

    private static bool EnsureCon()
    {
        ConDraw[] draws = Con.Draws;
        if (Con.N < draws.Length) return true;
        int cap = RustHost.P18SceneGuiGrowCap(draws.Length, Con.N + 1, MaxConDraws);
        if (cap == 0) { Overflow("content draws"); return false; }
        Array.Resize(ref Con.Draws, cap);
        return true;
    }

    private static bool EnsureSkin()
    {
        BonePalette[] bones = _st.Bones;
        if (SkinN < bones.Length) return true;
        int cap = RustHost.P18SceneGuiGrowCap(bones.Length, SkinN + 1, MaxSkins);
        if (cap == 0) { Overflow("skinned draws"); return false; }
        Array.Resize(ref _st.Bones, cap);
        return true;
    }

    private static bool EnsureIdx(long need)
    {
        long want = (need + 1) & ~1L;
        ushort[] idx = _st.Idx;
        if (want <= idx.Length) return true;
        int cap = want > IdxMax ? 0 : RustHost.P18SceneGuiGrowCap(idx.Length, (int)want, IdxMax);
        if (cap == 0) { Overflow("indices"); return false; }
        Array.Resize(ref _st.Idx, cap);
        return true;
    }

    private static bool EnsureVtx(long need)
    {
        long want = (need + 3) & ~3L;
        byte[] vtx = _st.Vtx;
        if (want <= vtx.Length) return true;
        int cap = want > MaxVtxBytes ? 0 : RustHost.P18SceneGuiGrowCap(vtx.Length, (int)want, MaxVtxBytes);
        if (cap == 0) { Overflow("vertex bytes"); return false; }
        Array.Resize(ref _st.Vtx, cap);
        return true;
    }

    private static void Overflow(string what)
    {
        _overflow++;
        if (_overflow == 1)
            _log?.Always($"GuiCapture: a frame's GUI ran past the {what} staging ceiling -- the rest of it is NOT DRAWN (raise the cap)");
    }

    /// <summary><see cref="Partition(Span{Layer}, int, Span{Layer}, out int)"/> over this frame's list. Hot; allocates nothing.</summary>
    internal static int Partition(int nui, out int front) => Partition(Layers.AsSpan(0, LayerN), nui, _st.Order, out front);

    /// <summary>Order a frame's layers as the engine draws them: the views' panels, NUI (<c>[0, nui)</c>, recorded first
    /// at <c>nk_sdl_render</c>), then the views' overlay layers, order kept within each run. Returns the panels' count;
    /// <paramref name="front"/> is where the overlays start. An overlay's depth clear moves to the panel after it;
    /// an overlay no panel follows keeps its own.</summary>
    internal static int Partition(Span<Layer> layers, int nui, Span<Layer> scratch, out int front)
    {
        int n = layers.Length;
        if (n == 0) { front = 0; return 0; }
        if (n > _st.Keys.Length)
        {
            int cap = RustHost.P18SceneGuiGrowCap(_st.Keys.Length, n, MaxLayers);
            if (cap == 0) { front = 0; return 0; }
            Array.Resize(ref _st.Keys, cap);
            Array.Resize(ref _st.KeyScratch, cap);
        }
        Span<RustP18GuiLayerOrderKey> keys = _st.Keys.AsSpan(0, n);
        Span<RustP18GuiLayerOrderKey> kScratch = _st.KeyScratch.AsSpan(0, n);
        for (int i = 0; i < n; i++)
            keys[i] = new RustP18GuiLayerOrderKey
            {
                OrigIndex = (uint)i,
                Overlay = layers[i].Overlay ? (byte)1 : (byte)0,
                Clear = layers[i].Clear ? (byte)1 : (byte)0,
            };
        RustP18GuiPartitionOut part = RustHost.P18SceneGuiPartitionLayers(keys, nui, kScratch);
        for (int i = 0; i < n; i++)
        {
            scratch[i] = layers[(int)keys[i].OrigIndex];
            scratch[i].Clear = keys[i].Clear != 0;
        }
        scratch[..n].CopyTo(layers);
        front = (int)part.Front;
        return (int)part.Panels;
    }

    /// <summary>Consumed by a flush: the next scene starts a fresh list.</summary>
    internal static void Reset() { LayerN = 0; DrawN = 0; SkinN = 0; VtxN = 0; IdxN = 0; Con.N = 0; }

    internal static string Stats()
        => $"{_layers} scenes, {_draws} draws listed"
           + (_textRuns == 0 && Db.TextQuads.Stale == 0 && Db.TextFontBake.Baked == 0
              && Db.TextFontBake.Bitmaps == 0 && Db.DbAnim.TextOffsetsApplied == 0 ? "" :
              $"; text: {_textRuns} CX glyph runs issued with no matrix-stack read, "
            + $"{Db.TextObjects.Builds} quad list(s) built / {Db.TextObjects.CacheHits} reused, "
            + $"{Db.TextFontBake.Baked} TTF atlas(es) + {Db.TextFontBake.Bitmaps} bitmap font(s), "
            + $"{Db.TextFontBake.Refused} font(s) NOT LOADED, {Db.TextQuads.Stale} stale list(s) NOT DRAWN, "
            + $"{Db.TextSlots.CornersMissed} corner box(es) unresolved, "
            + $"{Db.DbAnim.TextOffsetsApplied} position offset(s) applied / {Db.TextSlots.OffsetRefused} refused "
            + "(no AttachTranslate behaviour, as vanilla refuses them)") +
           (_overflow == 0 ? "" : $"; NOT DRAWN: {_overflow} over-cap");

    /// <summary>Off-device: the lit-scene test is the engine's case-insensitive compare, whole-string.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        byte* a = stackalloc byte[32];
        void Put(string s) { for (int i = 0; i < s.Length; i++) a[i] = (byte)s[i]; a[s.Length] = 0; }
        Put("sceneGUI_guiModelView"); check.Expect(IsLitScene(a), "the model view is lit");
        Put("SCENEGUI_VIEWPORT_COMPASS"); check.Expect(IsLitScene(a), "the compass is lit, compared case-insensitively");
        Put("sceneGUI_guiModelViewX"); check.Expect(!IsLitScene(a), "a longer name is not the model view");
        Put("sceneGUI_guiModelView1"); check.Expect(IsLitScene(a), "the second model view's scene, numbered by the unique-name rule, is lit");
        Put("sceneGUI_guiModelView12"); check.Expect(IsLitScene(a), "...and so is the twelfth");
        Put("sceneGUI_guiModelView1x"); check.Expect(!IsLitScene(a), "digits then anything else is not a model view");
        Put("sceneGUI_Viewport_Compass1"); check.Expect(!IsLitScene(a), "the compass takes no number");
        Put("sceneGUI_minimap"); check.Expect(!IsLitScene(a), "any other panel is unlit");
        bool latch = false;
        DepthOf(a, ref latch, out float n0, out float f0, out bool c0);
        check.Expect(c0 && n0 == 0.021f && f0 == 0.1f, "the first panel of a frame clears and takes the panel range");
        Put("sceneGUI_MouseOverlay"); DepthOf(a, ref latch, out float n1, out float f1, out bool c1);
        check.Expect(!c1 && n1 == 0f && f1 == 0.02f, "the cursor overlay shares the depth buffer, in front of every panel");
        Put("sceneGUI_OverlayX"); DepthOf(a, ref latch, out _, out float f2, out _);
        check.Expect(f2 == 0.02f, "the overlay names are prefix compares, as repz cmpsb over the literal is");
        Put("sceneGUI_mouseoverlay"); DepthOf(a, ref latch, out _, out float f3, out _);
        check.Expect(f3 == 0.1f, "...and case-sensitive");
        Put("sceneArea"); DepthOf(a, ref latch, out float n4, out float f4, out bool c4);
        check.Expect(!c4 && n4 == 0f && f4 == 1f && !latch, "a non-GUI view takes the full range and drops the latch");
        Put("sceneGUI_minimap"); DepthOf(a, ref latch, out _, out _, out bool c5);
        check.Expect(c5, "...so the next GUI view clears again");
        CheckPartition(check);
        var rec = new GuiRec();
        check.Expect(sizeof(GuiRec) == 256 && (byte*)&rec.Flags - (byte*)&rec == 208 && (byte*)&rec.PltRows - (byte*)&rec == 224,
            "the GUI record is sixteen vec4: flags at float 52, the PLT rows at float 56");
        CheckGrowth(check);
        log.Info(check.Ok ? "GuiCapture.SelfCheck: passed" : "GuiCapture.SelfCheck: FAILED");
    }

    /// <summary>Staging arrays double seamlessly past every initial cap without dropping or corrupting earlier entries.</summary>
    private static void CheckGrowth(Checker check)
    {
        long wasLayers = _layers, wasDraws = _draws, wasOverflow = _overflow;
        Reset();
        try
        {
            int wantLayers = InitLayers + 17;
            for (int i = 0; i < wantLayers; i++)
                check.Expect(BeginDbLayer(i, i, 10, 10, 0f, 1f, false, false), $"layer {i} accepted past initial cap");
            EndDbLayer();
            check.Expect(LayerN == wantLayers && Layers.Length >= wantLayers && _st.Order.Length >= wantLayers && Layers[0].X == 0 && Layers[wantLayers - 1].X == wantLayers - 1,
                         "layers doubled past initial capacity while keeping earlier layers");

            int wantDraws = InitDraws + 25;
            var d = new DbDraw { Arena = true, Count = 3, Content = 2, Con = new ConDraw { Feat = 2, Row = 9 }, Colour = Vector4.One };
            for (int i = 0; i < wantDraws; i++) DbPart(in d);
            check.Expect(DrawN == wantDraws && Con.N == wantDraws && Draws.Length >= wantDraws && Con.Draws.Length >= wantDraws
                         && Draws[0].ConAt == 0 && Draws[wantDraws - 1].ConAt == wantDraws - 1 && Con.Draws[wantDraws - 1].Row == 9,
                         "draws and content draws doubled past initial capacities cleanly");

            ModelStart start = ModelStart.Capture();
            BeginDbLayer(0, 0, 64, 64, 0f, 1f, true, false);
            Layers[LayerN - 1].Target = 77;
            DbPart(in d);
            SkinN++; VtxN++; IdxN++;
            start.Defer();
            check.Expect(LayerN == wantLayers && ModelStart.Capture() == start && Layers[LayerN - 1].Count == wantDraws,
                         "deferring a streaming model preserves earlier views and restores every staging cursor");
            BeginDbLayer(0, 0, 64, 64, 0f, 1f, false, false);
            DbPart(in d);
            EndDbLayer();
            check.Expect(Layers[LayerN - 1].Target == 0 && Layers[LayerN - 1].First == wantDraws &&
                         Draws[wantDraws].ConAt == wantDraws && Con.N == wantDraws + 1,
                         "the following panel reuses the deferred space without inheriting its target");

            check.Expect(EnsureIdx(InitIdx + 33) && Idx.Length >= ((InitIdx + 34) & ~1),
                         "index staging doubled on demand past initial capacity");
            check.Expect(_overflow == wasOverflow, "dynamic growth did not record an overflow");
        }
        finally
        {
            Reset();
            _layers = wasLayers; _draws = wasDraws; _overflow = wasOverflow;
        }
    }

    /// <summary>A frame's list as captured: two NUI layers, then the views -- a panel, the overlay, a panel, the cursor.
    /// Oracle: the draw order the engine's <c>CGuiMan::UpdateAndRender</c> keeps, written here by hand as layer ids.</summary>
    private static void CheckPartition(Checker check)
    {
        Span<Layer> l = stackalloc Layer[6], scratch = stackalloc Layer[6];
        ReadOnlySpan<char> captured = "nNpOqM";
        for (int i = 0; i < l.Length; i++) l[i] = new Layer { First = captured[i], Overlay = captured[i] is 'O' or 'M' };
        int panels = Partition(l, 2, scratch, out int front);
        Span<char> got = stackalloc char[6];
        for (int i = 0; i < l.Length; i++) got[i] = (char)l[i].First;
        check.Expect(got.SequenceEqual("pqnNOM") && panels == 2 && front == 4,
            $"the panels lead NUI and the overlay then the cursor follow it: {got.ToString()}, panels {panels}, front {front}");
        l[0] = new Layer { First = 'O', Overlay = true, Clear = true };
        l[1] = new Layer { First = 'p' };
        l[2] = new Layer { First = 'q' };
        Partition(l[..3], 0, scratch, out int front2);
        check.Expect(l[0].First == 'p' && l[0].Clear && !l[1].Clear && l[2].First == 'O' && !l[2].Clear && front2 == 2,
            "an overlay that opened the GUI run hands its depth clear to the panel after it, and to no other");
        l[0] = new Layer { First = 'p' };
        l[1] = new Layer { First = 'M', Overlay = true, Clear = true };
        Partition(l[..2], 0, scratch, out _);
        check.Expect(l[1].First == 'M' && l[1].Clear && !l[0].Clear,
            "an overlay no panel follows keeps its own depth clear");
        Partition(l[..0], 0, scratch, out int front3);
        check.Expect(front3 == 0, "an empty frame partitions to nothing");
    }
}

/// <summary>A <c>VertexStreamDataObject</c>'s interleaved layout, from its attribute flags. The order and sizes
/// are <c>GLRender::SetVertexStreamDataObject</c> @0x4d07a0's <c>VertexAttribPointer</c> chain; the four the GUI program
/// reads are located, the rest only occupy bytes. Pure, so it is checked off-device.</summary>
internal static class GuiStream
{
    internal const uint FmtColor = 0x1, FmtNormal = 0x2, FmtPos = 0x4, FmtUv0 = 0x800;   // not-an-offset: stream attribute flag bits
    /// <summary>Not an engine format -- nuklear's vertex (<c>{vec2 pos, vec2 uv, u8x4 colour}</c>, 20 bytes),
    /// on a bit the engine's flags never use.</summary>
    internal const uint FmtNuklear = 0x80000000 | FmtColor;   // not-an-offset: a CX-private format tag

    /// <summary>Byte offsets within a vertex; -1 = absent. <see cref="PosN"/> is the position's component count.</summary>
    internal struct Offsets { public int Pos, PosN, Uv, Color, Normal; }

    /// <summary>Lay <paramref name="fmt"/> out. False = no position, or the flags do not add up to the stride the
    /// engine stored -- i.e. this table no longer describes the build, which is a refusal, not a guess.</summary>
    internal static bool Layout(uint fmt, int stride, out Offsets o)
    {
        RustP18GuiStreamOffsets r = RustHost.P18SceneGuiStreamLayout(fmt, stride);
        o = new Offsets { Pos = r.Pos, PosN = r.PosN, Uv = r.Uv, Color = r.Color, Normal = r.Normal };
        return r.Valid != 0;
    }

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GuiStream.SelfCheck");
        check.Expect(Layout(FmtPos | FmtUv0, 20, out var a) && a.Pos == 0 && a.Uv == 12 && a.Color < 0,
          "position + uv: 20 bytes, uv after position");
        check.Expect(Layout(FmtColor | FmtPos | FmtUv0, 24, out var b) && b.Color == 0 && b.Pos == 4 && b.Uv == 16,
          "colour leads the interleave, as the engine binds it at offset 0");
        check.Expect(Layout(FmtNormal | FmtPos, 24, out var c) && c.Normal == 0 && c.Pos == 12,
          "the normal comes before the position");
        check.Expect(!Layout(FmtPos | FmtUv0, 24, out _), "a stride the flags do not add up to is refused");
        check.Expect(!Layout(FmtUv0, 8, out _), "no position is refused");
        check.Expect(Layout(FmtPos | 0x400, 12, out _), "bit 0x400 takes no room");
        check.Expect(Layout(FmtNuklear, 20, out var n) && n.PosN == 2 && n.Uv == 8 && n.Color == 16,
          "nuklear's vertex: vec2 position, uv at 8, colour at 16");
        log.Info(check.Ok ? "GuiStream.SelfCheck: passed" : "GuiStream.SelfCheck: FAILED");
    }
}
