using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>The shadow maps' bakes</b> of the list of casters: which views a frame bakes, what each layer was baked by, and what the lit
/// stage reads of them. They are Rust's (<c>cx_core::alloy::db::casters::bakes</c>), decided in one call a pass, which queues the views
/// in <see cref="Views"/>, and read in place.</summary>
internal static unsafe class CasterBakes
{
    /// <summary>The most cascades and cubes there can be, and the balls round what moves near a cube's light. Rust says the same.</summary>
    internal const int Cascades = 4, Cubes = 64, Balls = 16;

    /// <summary><c>bakes::asks</c>.</summary>
    [Flags]
    internal enum Asks : uint
    {
        None = 0, Invalidate = 1 << 0, Staged = 1 << 1, Selects = 1 << 2, Armed = 1 << 3, Pending = 1 << 4, Split = 1 << 5, SunSplit = 1 << 6,
        Events = 1 << 7, SeenAnew = 1 << 8, Camera = 1 << 9, Detail = 1 << 10, Levels = 1 << 11,
    }

    /// <summary><c>bakes::edges</c>: something that happens to all of the maps at once.</summary>
    internal enum Edge : byte { Release, World, Lost, Spent, Unseen, Resized, Forget }

    /// <summary><c>cover::fell</c>.</summary>
    internal enum Fell : byte { Nothing, Held, Baked }

    /// <summary><c>bakes::reserved</c>: what <see cref="Ask.Reserve"/> answers. In another map the cubes that are baked were copied, and
    /// what is in the others nobody knows.</summary>
    internal enum Room { None, Same, Another }

    /// <summary>What a frame bakes by, for all of its passes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Ask
    {
        /// <summary>Clears a layer of a map, 1 when it did and 0 when it did not; and makes room for so many cubes, a
        /// <see cref="Room"/>. Below 0 when the device takes no bake any more. Neither may throw.</summary>
        public delegate* unmanaged[Cdecl]<int, int, int> Clear;
        public delegate* unmanaged[Cdecl]<int, int> Reserve;
        public Vector3* LightAt;
        public float* LightReach;
        public nint* LightId;
        public bool* LightCarried;
        public int Lights;
        public Asks Flags;
        public int Frame, SunSize, CubeSize, MovingSize, Cascades, Cubes, Pages;
        public Vector3 Focus, Sun;
        public float SunReach;
        public int Fits, SunFull;
        public uint Grass;
        public float CubeReach, Near;
        public int Fade, FadeCubes, Ranks, Full, MostCubes, Hold;
        public float Px1, Px2, Bias;
        public Vector3 Eye, LookAt;
        public float Fovy, Aspect, EyeNear, EyeFar;
    }

    /// <summary>Where a view of the queue is baked to.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Target
    {
        public int Size, Layer;
        public CasterPass.CasterMap Map;
        public byte Set;
    }

    /// <summary>A cascade, and what its maps were baked by.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Cascade
    {
        public Matrix4x4 Key, MovingKey;
        public Vector3 Centre, Dir;
        public float Radius;
        public int Size, At, Often;
        public bool UpX, Baked, Event, Fitted, KeyCombined, Combined, MovingBaked;
    }

    /// <summary>A cube, and what it was baked by: <see cref="Id"/> 0 is nobody's.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Cube
    {
        public nint Id;
        public Vector3 At;
        public float Far;
        public Vector3 WasAt;
        public int MovedAt, MovedBefore;
        public float Fade;
        public int BakedAt, Page;
        public bool Baked, Event;
        public byte Held;
        public bool Roams, Combined;
    }

    /// <summary>Six faces of what moves near one light, whose cube is <see cref="Of"/>, below 0 for none.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Page
    {
        public int Of, Faces;
        public float Near;
        public byte Held;
        public bool Baked;
    }

    /// <summary>The view the rain falls by; <see cref="Vp"/> is all zeros while it is not to be read.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Cover
    {
        public Matrix4x4 Vp, Key;
        public Vector3 Centre;
        public int At, BakedAt;
        public bool Baked, Fitted, UpX, Came;
    }

    /// <summary>Since the last period line; the covers and the hot ones since the start.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Tally
    {
        public fixed long Why[6];
        public long Baked, Stood, Unseen, Held, Roamed, Turnovers, Pages, Faces, PagesHeld, Lights;
        public long SunBaked, SunStood, SunMoving, SunMovingHeld, SunHits, SunTails, CubeTails;
        public fixed long ByCascade[Cascades];
        public long Covers, CoversHeld, HotCubes, HotBalls, HotWithin, HotRoams;
    }

    /// <summary>The numbers of the maps. C# writes what the frame around the passes does.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Shown
    {
        public int Queued, Views, Cascades, Cubes, CascadesAt, CubesAt, Balls, Window;
        public Vector3 Focus;
        public float Near;
        public bool UpX, Full, SunRan, SunWhole, CubesRan, CubesWhole;
        public Tally Tally;
    }

    /// <summary>What the sun's pass came to: a bit in <see cref="Grass"/> for each cascade grass is drawn into, and in the other for
    /// each whose map of what moves it is.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct SunDid
    {
        public int Fitted, Baked;
        public uint Grass, GrassMoving;
    }

    /// <summary>What the cubes' pass came to: cubes, those that wait, and pages of what moves.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct CubesDid
    {
        public int Baked, Held, Moving;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BakesView
    {
        public Shown* Shown;
        public Matrix4x4* CascadeVp;
        public float* CascadeTexel, CascadeRange, CascadeFit, CascadeMoving;
        public CubeCaster* CubeLit;
        public nint* CubeId;
        public float* CubePage, CubeNear, CubeFade;
        public Vector4* Balls;
        public Cascade* Cascade;
        public Cube* Cube;
        public Page* Page;
        public Cover* Cover;
        public CasterViewRec* Seen;
        public Target* Target;
        public int CascadesMost, CubesMost, BallsMost, ViewsMost;
    }

    [DllImport("cxrs")] private static extern byte cxrs_bakes_open(IntPtr t, BakesView* view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_bakes_sun(IntPtr t, Ask* ask, SunDid* did);
    [DllImport("cxrs")] private static extern void cxrs_bakes_cubes(IntPtr t, Ask* ask, CubesDid* did);
    [DllImport("cxrs")] private static extern Fell cxrs_bakes_cover(IntPtr t, Ask* ask, Vector3* dir, float reach);
    [DllImport("cxrs")] private static extern byte cxrs_bakes_sky(IntPtr t, Ask* ask, Matrix4x4* vp, Vector3* centre, float reach, int size);
    [DllImport("cxrs")] private static extern byte cxrs_bakes_lightmap(IntPtr t, Ask* ask, Vector3* at, float near, float far, int size, int slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_bakes_edge(IntPtr t, Edge what);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_bakes_recorded(IntPtr t, int frame);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_bakes_passed(IntPtr t, Ask* ask, byte sound);

    private static readonly BakesView _bakes = Open();

    private static BakesView Open()
    {
        Ask a; CasterViewRec s; Target t; Cascade c; Cube q; Page p; Cover w; Tally y; Shown h; SunDid d; CubesDid e; BakesView v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Ask), At(&a, &a.Clear), At(&a, &a.Reserve), At(&a, &a.LightAt), At(&a, &a.LightReach), At(&a, &a.LightId), At(&a, &a.LightCarried), At(&a, &a.Lights),
            At(&a, &a.Flags), At(&a, &a.Frame), At(&a, &a.SunSize), At(&a, &a.CubeSize), At(&a, &a.MovingSize), At(&a, &a.Cascades), At(&a, &a.Cubes),
            At(&a, &a.Pages), At(&a, &a.Focus), At(&a, &a.Sun), At(&a, &a.SunReach), At(&a, &a.Fits), At(&a, &a.SunFull), At(&a, &a.Grass),
            At(&a, &a.CubeReach), At(&a, &a.Near), At(&a, &a.Fade), At(&a, &a.FadeCubes), At(&a, &a.Ranks), At(&a, &a.Full), At(&a, &a.MostCubes),
            At(&a, &a.Hold), At(&a, &a.Px1), At(&a, &a.Px2), At(&a, &a.Bias), At(&a, &a.Eye), At(&a, &a.LookAt), At(&a, &a.Fovy), At(&a, &a.Aspect),
            At(&a, &a.EyeNear), At(&a, &a.EyeFar),
            sizeof(CasterViewRec), At(&s, &s.Vp), At(&s, &s.Focus), At(&s, &s.Reach), At(&s, &s.Dir), At(&s, &s.Along), At(&s, &s.Receiver),
            At(&s, &s.Point), At(&s, &s.Set), At(&s, &s.Layer), At(&s, &s.LodR1), At(&s, &s.LodR2), At(&s, &s.SpareA),
            sizeof(Target), At(&t, &t.Size), At(&t, &t.Layer), At(&t, &t.Map), At(&t, &t.Set),
            sizeof(Cascade), At(&c, &c.Key), At(&c, &c.MovingKey), At(&c, &c.Centre), At(&c, &c.Dir), At(&c, &c.Radius), At(&c, &c.Size), At(&c, &c.At),
            At(&c, &c.Often), At(&c, &c.UpX), At(&c, &c.Baked), At(&c, &c.Event), At(&c, &c.Fitted), At(&c, &c.KeyCombined), At(&c, &c.Combined),
            At(&c, &c.MovingBaked),
            sizeof(Cube), At(&q, &q.Id), At(&q, &q.At), At(&q, &q.Far), At(&q, &q.WasAt), At(&q, &q.MovedAt), At(&q, &q.MovedBefore), At(&q, &q.Fade),
            At(&q, &q.BakedAt), At(&q, &q.Page), At(&q, &q.Baked), At(&q, &q.Event), At(&q, &q.Held), At(&q, &q.Roams), At(&q, &q.Combined),
            sizeof(Page), At(&p, &p.Of), At(&p, &p.Faces), At(&p, &p.Near), At(&p, &p.Held), At(&p, &p.Baked),
            sizeof(Cover), At(&w, &w.Vp), At(&w, &w.Key), At(&w, &w.Centre), At(&w, &w.At), At(&w, &w.BakedAt), At(&w, &w.Baked), At(&w, &w.Fitted),
            At(&w, &w.UpX), At(&w, &w.Came),
            sizeof(Tally), At(&y, y.Why), At(&y, &y.Baked), At(&y, &y.Stood), At(&y, &y.Unseen), At(&y, &y.Held), At(&y, &y.Roamed),
            At(&y, &y.Turnovers), At(&y, &y.Pages), At(&y, &y.Faces), At(&y, &y.PagesHeld), At(&y, &y.Lights), At(&y, &y.SunBaked), At(&y, &y.SunStood),
            At(&y, &y.SunMoving), At(&y, &y.SunMovingHeld), At(&y, &y.SunHits), At(&y, &y.SunTails), At(&y, &y.CubeTails), At(&y, y.ByCascade),
            At(&y, &y.Covers), At(&y, &y.CoversHeld), At(&y, &y.HotCubes), At(&y, &y.HotBalls), At(&y, &y.HotWithin), At(&y, &y.HotRoams),
            sizeof(Shown), At(&h, &h.Queued), At(&h, &h.Views), At(&h, &h.Cascades), At(&h, &h.Cubes), At(&h, &h.CascadesAt), At(&h, &h.CubesAt),
            At(&h, &h.Balls), At(&h, &h.Window), At(&h, &h.Focus), At(&h, &h.Near), At(&h, &h.UpX), At(&h, &h.Full), At(&h, &h.SunRan),
            At(&h, &h.SunWhole), At(&h, &h.CubesRan), At(&h, &h.CubesWhole), At(&h, &h.Tally),
            sizeof(SunDid), At(&d, &d.Fitted), At(&d, &d.Baked), At(&d, &d.Grass), At(&d, &d.GrassMoving),
            sizeof(CubesDid), At(&e, &e.Baked), At(&e, &e.Held), At(&e, &e.Moving),
            sizeof(BakesView), At(&v, &v.Shown), At(&v, &v.CascadeVp), At(&v, &v.CascadeTexel), At(&v, &v.CascadeRange), At(&v, &v.CascadeFit),
            At(&v, &v.CascadeMoving), At(&v, &v.CubeLit), At(&v, &v.CubeId), At(&v, &v.CubePage), At(&v, &v.CubeNear),
            At(&v, &v.CubeFade), At(&v, &v.Balls),
            At(&v, &v.Cascade), At(&v, &v.Cube), At(&v, &v.Page), At(&v, &v.Cover), At(&v, &v.Seen), At(&v, &v.Target), At(&v, &v.CascadesMost),
            At(&v, &v.CubesMost), At(&v, &v.BallsMost), At(&v, &v.ViewsMost),
        ];
        BakesView view = default;
        byte same;
        fixed (int* at = layout) same = cxrs_bakes_open(CasterTable.Table, &view, at, layout.Length);
        if (same == 0 || (view.CascadesMost, view.CubesMost, view.BallsMost) != (Cascades, Cubes, Cubes * Balls))
            throw new InvalidOperationException("the shadow maps' structs are not Rust's");
        return view;
    }

    private static readonly Shown* _shown = _bakes.Shown;
    internal static ref Shown Maps => ref *_shown;
    internal static ref Cover CoverMap => ref *_bakes.Cover;

    /// <summary>What the lit stage reads, a row to a cascade: the matrix its layer was drawn with, the metres of a texel, of the depth and of
    /// the fit, and 1 where what moves has a map to be read.</summary>
    internal static readonly Col<Matrix4x4> CascadeVp = new(_bakes.CascadeVp, _bakes.CascadesMost);
    internal static readonly Col<float> CascadeTexel = new(_bakes.CascadeTexel, _bakes.CascadesMost), CascadeRange = new(_bakes.CascadeRange, _bakes.CascadesMost),
                                        CascadeFit = new(_bakes.CascadeFit, _bakes.CascadesMost), CascadeMoving = new(_bakes.CascadeMoving, _bakes.CascadesMost);
    /// <summary>...and a row to a cube: the light it was baked for, the page of what moves plus 1, the near plane of that, and how strong its
    /// shadow is; and round what moves near it <see cref="Balls"/> balls, of which one of a radius below 0 is none.</summary>
    internal static readonly Col<CubeCaster> CubeLit = new(_bakes.CubeLit, _bakes.CubesMost);
    internal static readonly Col<nint> CubeId = new(_bakes.CubeId, _bakes.CubesMost);
    internal static readonly Col<float> CubePage = new(_bakes.CubePage, _bakes.CubesMost), CubeNear = new(_bakes.CubeNear, _bakes.CubesMost),
                                        CubeFade = new(_bakes.CubeFade, _bakes.CubesMost),
                                        BallsAt = new(_bakes.Balls, _bakes.BallsMost * 4);
    /// <summary>What the maps were baked by.</summary>
    internal static readonly Col<Cascade> CascadeOf = new(_bakes.Cascade, _bakes.CascadesMost);
    internal static readonly Col<Cube> CubeOf = new(_bakes.Cube, _bakes.CubesMost);
    internal static readonly Col<Page> PageOf = new(_bakes.Page, _bakes.CubesMost);
    /// <summary>The queue.</summary>
    internal static readonly Lent<CasterViewRec> Views = new(_bakes.Seen, _bakes.ViewsMost);
    internal static readonly Lent<Target> Targets = new(_bakes.Target, _bakes.ViewsMost);

    internal static SunDid BakeSun(Ask* ask) { SunDid did; cxrs_bakes_sun(CasterTable.Table, ask, &did); return did; }
    internal static CubesDid BakeCubes(Ask* ask) { CubesDid did; cxrs_bakes_cubes(CasterTable.Table, ask, &did); return did; }
    internal static Fell BakeCover(Ask* ask, Vector3 dir, float reach) => cxrs_bakes_cover(CasterTable.Table, ask, &dir, reach);
    internal static bool BakeSky(Ask* ask, Matrix4x4 vp, Vector3 centre, float reach, int size) => cxrs_bakes_sky(CasterTable.Table, ask, &vp, &centre, reach, size) != 0;
    /// <summary>The six faces round a light of the lightmap's, into cube <paramref name="slot"/> of its own array.</summary>
    internal static bool BakeLightmap(Ask* ask, Vector3 at, float near, float far, int size, int slot)
        => cxrs_bakes_lightmap(CasterTable.Table, ask, &at, near, far, size, slot) != 0;
    internal static void Happened(Edge what) => cxrs_bakes_edge(CasterTable.Table, what);
    /// <summary>The views of <paramref name="frame"/> are in a command list; below 0 when they are not.</summary>
    internal static void Recorded(int frame) => cxrs_bakes_recorded(CasterTable.Table, frame);
    /// <summary>The frame's passes are done. What they went by is kept for the next one when the list stood.</summary>
    internal static void Passed(Ask* ask, bool stood) => cxrs_bakes_passed(CasterTable.Table, ask, stood ? (byte)1 : (byte)0);
}
