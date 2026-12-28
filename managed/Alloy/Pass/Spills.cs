using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The free fluids' side of the scene: an object whose model <c>cx_fluids.2da</c> names is not drawn, and pours
/// where it stands; the blood of a hit is not drawn either, but thrown, dripped
/// from the struck part and left on the weapon; feet tread in what lies and carry it on.
/// What pours, and when, is Rust's (<c>cx_core::alloy::sims::spill</c>).</summary>
internal static class Spills
{
    [AreaState]
    private struct SpillArea
    {
        public bool Entered;
        public int Frames;
    }

    private sealed class SpillState
    {
        public readonly AreaSlot<SpillArea> Area = new();
        public long TableEdge = -1;
        public int Fluids;
        public bool On;
        /// <summary>Somebody bled: what the fluids need on the device is made then, not for a player who never fights.</summary>
        public bool Bled;
        /// <summary>The effects of hits, whose own splash is not drawn, and the next to forget.</summary>
        public readonly DbId[] Splashes = new DbId[SplashesMax];
        public int Splash;
        /// <summary>The weapons that carry blood, as last told.</summary>
        public readonly DbId[] Blades = new DbId[BladesMax];
        public int Bladed;
        public bool SaidSmear;
        public Matrix4x4 Camera;
        public double Clock;
    }

    private const int SplashesMax = 64, BladesMax = 256;
    /// <summary>Surface <c>surfacemat.2da</c> has for grass, which no footprint knows.</summary>
    private const int SurfaceGrass = 3;

    private static readonly SpillState _s = new();

    /// <summary>World frames before a floor is captured: an area's meshes come up over its first ones.</summary>
    private const int CaptureAfter = 30;

    /// <summary>Feet farther from the player than this leave nothing, m.</summary>
    private const float StepsWithin = 40f;

    /// <summary>Counts the tables read, for what is made of their rows.</summary>
    internal static long TableEdge => _s.TableEdge;

    /// <summary>The fluids run: the setting is on and the module names some, or somebody bled.</summary>
    internal static bool Runs => _s.On && _s.Fluids > 0 || _s.Bled;

    /// <summary>The seconds the fluids were moved by so far.</summary>
    internal static double Clock => _s.Clock;

    /// <summary>They run, or do once somebody bleeds.</summary>
    internal static bool MayRun => Runs || Water.Blood.V;

    /// <summary>A weapon carries blood.</summary>
    internal static bool AnyBlood => _s.Bladed > 0;

    /// <summary>The area's meshes are there to be captured.</summary>
    internal static bool FloorStands => _s.Area.Current.Frames >= CaptureAfter;

    /// <summary>An object came up. Game thread.</summary>
    internal static void Minted(DbId obj, string model)
    {
        EnsureTable();
        if (RustHost.SpillHit(obj.Value, model, Water.Blood.V))
        {
            if (Water.Blood.V) _s.Splashes[_s.Splash++ % SplashesMax] = obj;
            return;
        }
        if (_s.Fluids > 0) RustHost.SpillMint(obj.Value, model);
    }

    internal static void Died(DbId obj)
    {
        RustHost.SpillDied(obj.Value);
        FluidWater.Bloody(obj.Index, 0);
    }

    /// <summary>A script's uniform on an object: true for one that is a fluid's.</summary>
    internal static bool Set(DbId obj, string name, string value) => RustHost.SpillSet(obj.Value, name, value);

    /// <summary>Ahead of the frame's draw order, which leaves out what is hidden here.</summary>
    internal static void Tick()
    {
        SpillState s = _s;
        ref SpillArea a = ref s.Area.Current;
        a.Frames++;
        if (!a.Entered)
        {
            a.Entered = true;
            RustHost.SpillClear(area: true);
        }
        bool on = Water.Spills.V;
        if (s.On && !on)
        {
            RustHost.SpillClear(area: false);
            for (int i = 0; RustHost.SpillSource(i) is not 0 and var o; i++) Show(new DbId(o), true);
        }
        s.On = on;
        EnsureTable();
        float dt = FrameDelta.Delta(0f);
        if (on && s.Fluids > 0) Stand(dt);
        Bleed(dt);
        Smear();
        Carry(dt);
        if (!MayRun) return;
        s.Clock += Math.Max(dt, 0f);
        RustHost.SpillFrame(dt);
    }

    /// <summary>Every object that is a fluid, where it stands.</summary>
    private static void Stand(float dt)
    {
        Vector3 player = AlloyRenderer.PlayerPos;
        for (int i = 0; RustHost.SpillSource(i) is not 0 and var o; i++)
        {
            var id = new DbId(o);
            if (!SceneDb.Objects.Valid(id)) continue;
            if (!InWorld(id)) continue;
            Matrix4x4 w = SceneDb.ObjWorld[id.Index];
            Vector3 at = w.Translation;
            Show(id, !RustHost.SpillStand(o, at, new Vector2(w.M21, w.M22), Vector3.Distance(at, player), InView(in _s.Camera, at), dt));
        }
    }

    /// <summary>The camera the last frame was drawn with.</summary>
    internal static void Sees(in Matrix4x4 vp) => _s.Camera = vp;

    /// <summary>Does a fluid a metre round <paramref name="at"/> show on the screen of <paramref name="vp"/>? Before there is
    /// a camera it counts as shown.</summary>
    internal static bool InView(in Matrix4x4 vp, Vector3 at)
    {
        if (vp == default) return true;
        Vector4 c = Vector4.Transform(at, vp);
        float wide = new Vector3(vp.M11, vp.M21, vp.M31).Length(), high = new Vector3(vp.M12, vp.M22, vp.M32).Length();
        return c.W > -1f && MathF.Abs(c.X) <= MathF.Max(c.W, 0f) + wide && MathF.Abs(c.Y) <= MathF.Max(c.W, 0f) + high;
    }

    /// <summary>What rides on another, as an effect does on a creature, is in the scene of what it rides.</summary>
    private static bool InWorld(DbId id)
    {
        DbId sc = SceneDb.ObjScene[id.Index], root = SceneDb.ObjRunRoot[id.Index];
        if (!SceneDb.Scenes.Valid(sc) && SceneDb.Objects.Valid(root)) sc = SceneDb.ObjScene[root.Index];
        return SceneDb.Scenes.Valid(sc) && SceneDb.SceneIsWorld[sc.Index];
    }

    /// <summary>The hits of this frame throw their blood, and the wounds drip where their body part is now.</summary>
    private static void Bleed(float dt)
    {
        if (!Water.Blood.V)
        {
            RustHost.SpillStaunch(0);
            return;
        }
        foreach (DbId splash in _s.Splashes) Show(splash, false);
        // a strike takes its effect off the list
        for (int i = 0; RustHost.SpillFresh(i) is not 0 and var o;)
        {
            var id = new DbId(o);
            if (!SceneDb.Objects.Valid(id) || !InWorld(id)) { i++; continue; }
            Matrix4x4 w = SceneDb.ObjWorld[id.Index];
            DbId on = SceneDb.ObjAttachTo[id.Index], root = SceneDb.ObjRunRoot[id.Index];
            int part = SceneDb.ObjAttachPart[id.Index];
            var s = new CxSpillStruck { At = w.Translation, Faces = new Vector2(w.M21, w.M22), Mid = new Vector2(w.M41, w.M42), From = w.Translation, Part = -1 };
            if (SceneDb.Objects.Valid(on) && on != id && Place(on, part, out Vector3 from))
            {
                Vector3 mid = SceneDb.ObjWorld[(SceneDb.Objects.Valid(root) ? root : on).Index].Translation;
                (s.Mid, s.From, s.Body, s.Part) = (new Vector2(mid.X, mid.Y), from, on.Value, part);
            }
            RustHost.SpillStrike(o, in s);
            _s.Bled = true;
        }
        for (int i = 0; RustHost.SpillWound(i, out int part) is not 0 and var b; i++)
        {
            var on = new DbId(b);
            Vector3 at = default;
            bool seen = SceneDb.Objects.Valid(on) && Place(on, part, out at) && SceneDb.ObjVisible[on.Index];
            RustHost.SpillBleed(i, at, seen, dt);
        }
    }

    /// <summary>The swings that drew blood leave it on what they struck with.</summary>
    private static void Smear()
    {
        while (RustHost.SpillDrew(out IntPtr who, out bool off))
        {
            DbId body = Weather.BodyOf(who);
            int hand = SceneDb.Objects.Valid(body) ? ObjectSlots.PartByName(body, off ? "lhand" : "rhand") : -1;
            if (hand < 0) continue;
            int struck = Held(body, hand, 0);
            if (_s.SaidSmear) continue;
            _s.SaidSmear = true;
            KnobGroup.Log?.Info($"Spills: the first swing that drew blood had {struck} piece(s) of a weapon to leave it on");
        }
    }

    /// <summary>Smears what rides on part <paramref name="hand"/> of <paramref name="on"/>, any part of it when below 0, and what
    /// rides on that in turn; how many there were.</summary>
    private static int Held(DbId on, int hand, int depth)
    {
        int n = 0;
        for (int k = SceneDb.FirstRider(on.Index); k != 0; k = SceneDb.NextRider(k - 1))
        {
            int c = k - 1;
            if (!SceneDb.Objects.LiveAt(c) || SceneDb.RiderParent(c).Value != on.Value) continue;
            if (hand >= 0 && SceneDb.ObjAttachPart[c] != hand) continue;
            Smear(SceneDb.Objects.IdAt(c), depth);
            n++;
        }
        return n;
    }

    /// <summary>A weapon made of parts hangs them on one another or side by side in the hand; the grip stays clean.</summary>
    private static void Smear(DbId weapon, int depth)
    {
        string name = SceneDb.ObjSeamModelName[weapon.Index] ?? SceneDb.ObjModel[weapon.Index]?.Name ?? "";
        if (!name.Contains("_b_", StringComparison.OrdinalIgnoreCase)) RustHost.SpillSmear(weapon.Value);
        if (depth >= 3) return;
        foreach (DbId c in SceneDb.Pieces(weapon)) Smear(c, depth + 1);
        Held(weapon, -1, depth + 1);
    }

    /// <summary>Every weapon's word to its draw records.</summary>
    private static void Carry(float dt)
    {
        SpillState s = _s;
        int n = 0;
        for (; n < BladesMax && RustHost.SpillBlade(n, out uint word) is not 0 and var o; n++)
        {
            var id = new DbId(o);
            if (n < s.Bladed && s.Blades[n] != id || n >= s.Bladed) Clean(s, n);
            s.Blades[n] = id;
            if (!SceneDb.Objects.Valid(id)) continue;
            if (FluidWater.Bloody(id.Index, word)) SceneDb.Touch(id, Dirty.Visible);
            if (SceneDb.ObjRunRoot[id.Index] is var root && SceneDb.Objects.Valid(root) && FluidWater.IsObjectWet(root.Index)) RustHost.SpillWash(n, dt);
        }
        Clean(s, n);
        s.Bladed = n;
    }

    /// <summary>What was told from place <paramref name="from"/> on is told anew, or clean.</summary>
    private static void Clean(SpillState s, int from)
    {
        for (; s.Bladed > from; s.Bladed--)
        {
            DbId id = s.Blades[s.Bladed - 1];
            if (SceneDb.Objects.Valid(id) && FluidWater.Bloody(id.Index, 0)) SceneDb.Touch(id, Dirty.Visible);
        }
    }

    /// <summary>What the ground of a captured floor is made of, in squares, as <see cref="RustHost.SpillFloor"/> takes it.</summary>
    internal static void Ground(in CxSpillAsk a, ReadOnlySpan<float> depth, Span<byte> kinds)
    {
        const int side = RustHost.SpillSheet, n = RustHost.SpillKinds, square = side / n;
        for (int i = 0; i < kinds.Length; i++)
        {
            int x = i % n * square + square / 2, y = i / n * square + square / 2;
            float d = depth.Slice(y * side, side)[x];
            const float cell = RustHost.SpillSheetSide / side;
            var at = new Vector3(a.X + x * cell, a.Y + y * cell, a.Top - (1f - d) * RustHost.SpillSheetDepth);
            int surface = d > 0f ? Weather.SurfaceAt(FrameInputs.AreaPtr, at, -1) : -1;
            kinds[i] = surface == SurfaceGrass ? (byte)RustHost.SpillGrass : (byte)Weather.SurfacePrintKind(surface);
        }
    }

    /// <summary>Where part <paramref name="part"/> of <paramref name="on"/> is, or the object itself without one.</summary>
    private static bool Place(DbId on, int part, out Vector3 at)
    {
        int first = SceneDb.ObjPartFirst[on.Index];
        bool own = part >= first && part < first + SceneDb.ObjPartCount[on.Index];
        at = own ? DbAnim.PartWorld(part).Translation : SceneDb.ObjWorld[on.Index].Translation;
        return float.IsFinite(at.X + at.Y + at.Z);
    }

    /// <summary>A foot comes down at <paramref name="at"/> with its toes along <paramref name="along"/>, half as long and as wide
    /// as the sizes given.</summary>
    internal static void Step(uint walker, int foot, SpillFoot kind, Vector3 at, Vector2 along, float halfLong, float halfWide)
    {
        if (!Runs || Vector3.Distance(at, AlloyRenderer.PlayerPos) > StepsWithin) return;
        RustHost.SpillStep(new CxSpillStep { Walker = walker, Foot = (uint)foot, Kind = kind, At = at, Along = along, Long = halfLong, Wide = halfWide });
    }

    private static void Show(DbId id, bool shown)
    {
        if (!SceneDb.Objects.Valid(id)) return;
        // that column alone takes only the shadow, the lights and the emitters away: the draw and the pick go by the fade
        DoorFade.StepDb(id, 1f, shown, 0f);
        if (SceneDb.ObjVisible[id.Index] == shown) return;
        SceneDb.ObjVisible[id.Index] = shown;
        SceneDb.Touch(id, Dirty.Visible);
    }

    private static void EnsureTable()
    {
        SpillState s = _s;
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge == s.TableEdge) return;
        s.TableEdge = edge;
        s.Fluids = RustHost.SpillTable(TexRegistry.ReadResourceBytes("cx_fluids", ResTypes.TwoDa, out _));
        if (s.Fluids == 0) return;
        // an area's own objects come up before the module's table can be read
        for (int i = 0; i < SceneDb.MaxObjects; i++)
            if (SceneDb.Objects.LiveAt(i) && (SceneDb.ObjSeamModelName[i] ?? SceneDb.ObjModel[i]?.Name) is { Length: > 0 } model) RustHost.SpillMint(SceneDb.Objects.IdAt(i).Value, model);
    }

    internal static string Describe()
        => !_s.On ? "spills off" : _s.Fluids == 0 ? "spills: the module names no fluid" : $"spills: {_s.Fluids} fluid(s) named";
}
