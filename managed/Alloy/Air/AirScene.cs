using System;
using System.Numerics;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Services.Sound;

namespace CX.Alloy;

/// <summary>The area's air over the ground mist grid: the layers its look hangs, the fronts a wind change sends and
/// what stirs it. Cold on area load, stepped once a frame on the game thread.</summary>
internal static partial class AirScene
{
    private static AirSceneState _s = new();

    /// <summary>The stage that marches the dust and the mist, one ray a block of the main view.</summary>
    internal const string ShdCs = "cx_airdust_cs";

    /// <summary>The fullscreen fragment stage that lays marched air over the lit frame.</summary>
    internal const string DustUpFs = "cx_airdustup";

    /// <summary>The side of the block of the main view one ray of the dust stage stands for, pixels (both stages' <c>CX_AIR_DIV</c>).</summary>
    internal const int DustDiv = 4;

    /// <summary>Dust a column holds at Dust 1, metres of full density.</summary>
    private const float BaseDust = 0.1f;

    /// <summary>How tall the dust stands at rest, metres: below a standing character's knee.</summary>
    private const float RestHeight = 0.4f;

    /// <summary>Haze a column among the trunks holds, metres of full density, and how tall it stands, metres: over the crowns' undersides.</summary>
    private const float BaseHaze = 0.03f, HazeHeight = 6f;

    /// <summary>How far a trunk's haze reaches, metres, and the span at its edge it thins out over.</summary>
    private const float HazeReach = 4f, HazeFeather = 2f;

    /// <summary>The share of a column's haze a blast clears at its heart, falling to nothing at its edge.</summary>
    private const float BlastClears = 0.9f;

    /// <summary>A change in the wind's speed smaller than this, metres a second, sends no front.</summary>
    private const float Calm = 0.05f;

    /// <summary>How fast a front runs, metres a second, and how far either side of the player it runs.</summary>
    private const float FrontSpeed = 10f, FrontReach = 10f;

    /// <summary>How strong a drop in the wind's speed sends its front, against a rise of the same size.</summary>
    private const float DropShare = 0.5f;

    /// <summary>The share of a column's dust a front tears per metre a second of change.</summary>
    private const float TearPerSpeed = 0.25f;

    /// <summary>How unevenly a front tears across its line, 0 to 1: what lays the dust in streaks.</summary>
    private const float Streak = 0.8f;

    /// <summary>How high a front throws the dust it tears, metres per share torn, and how fast that falls, seconds.</summary>
    private const float LiftPerTear = 1f, LiftTau = 3f;

    /// <summary>How fast dust settles back toward what the floor holds at rest, per second.</summary>
    private const float Refill = 0.05f;

    /// <summary>How fast a steady wind scours dust, per second per metre a second of wind.</summary>
    private const float Scour = 0.029f;

    /// <summary>The share of the wind's speed the air drifts at over the floor.</summary>
    private const float DriftShare = 0.5f;

    /// <summary>How much more dust a column by a wall holds at rest, against one in the open.</summary>
    private const float WallGather = 1f;

    /// <summary>How fast that falls off away from the wall, metres, and the furthest a wall is looked for, whole columns.</summary>
    private const float GatherFall = 1f;
    private const int GatherReach = 3, MaxWallDistSq = 2 * GatherReach * GatherReach;
    private static readonly float[] WallExp = BuildWallExp();

    private static float[] BuildWallExp()
    {
        var t = new float[MaxWallDistSq + 1];
        for (int d2 = 1; d2 <= MaxWallDistSq; d2++)
            t[d2] = MathF.Exp(-(MathF.Sqrt(d2) - 0.5f) / GatherFall);
        return t;
    }

    private static void ClearBox(float[] a, int x0, int x1, int y0, int y1)
    {
        if (x0 > x1 || y0 > y1) return;
        int w = x1 - x0 + 1;
        for (int y = y0; y <= y1; y++)
            Array.Clear(a, y * GroundMist.Side + x0, w);
    }

    private static void ExpandBox(ref int bx0, ref int bx1, ref int by0, ref int by1, int x, int y)
    {
        if (x < bx0) bx0 = x;
        if (x > bx1) bx1 = x;
        if (y < by0) by0 = y;
        if (y > by1) by1 = y;
    }

    /// <summary>Per unit of the area's fog amount: how much more dust lies at rest, how much less a gust or a steady
    /// wind tears, and how much faster it settles back.</summary>
    private const float AmountGain = 0.1f;

    /// <summary>Highest area fog amount the air scales with (the toolset slider's ceiling): NWScript values up to
    /// 255 (e.g. 120 for distant haze) clamp here so they never turn ground dust, haze, or mist into an opaque wall.</summary>
    internal const float MaxFogAmount = 15f;

    /// <summary>Share of the area fog hold applied to ground dust depth (keeps dust atmospheric rather than 2.5x thick
    /// when a module sets high fog amount for distant haze) and upper cap on packed/displayed column dust depth, metres.</summary>
    private const float DustHoldShare = 0.4f;
    internal const float MaxDustDepth = 0.28f;

    /// <summary>How far the slow stir of still air thickens and thins the dust, a share of what lies.</summary>
    private const float StirShare = 0.05f;

    /// <summary>The share of a column's dust a passer clears at its feet, how far its clearing reaches, metres, and how
    /// fast the dust closes back over it, seconds.</summary>
    private const float Parted = 0.7f, PartRadius = 0.6f, PartTau = 3f;

    /// <summary>Take <paramref name="look"/> for the area just laid, by night or by day, <paramref name="indoors"/> or out;
    /// its dust lies whole, gathered along the walls and thicker as the fog amount rises, shown at the dial. A forest's
    /// columns hold haze, which each <see cref="Trunk"/> lays; water outdoors holds night mist, whole by night.</summary>
    internal static void Enter(AirLook look, bool night, bool indoors = false)
    {
        var s = new AirSceneState { Look = look, Night = night, Indoors = indoors, Fresh = true, Gen = _s.Gen + 1, ColumnGen = _s.ColumnGen + 1, Held = Air.Enabled.Enforced, HeldOn = Air.Enabled.V, Dial = Air.Dust.V, GroundMask = GroundMask() };
        _s = s;
        WorldImpulses.ResetIfStandalone();
        if (!GroundMist.Corner(out s.Ox, out s.Oy, out s.Feet)) return;
        s.Laid = true;
        s.Lays = GroundMist.Lays;
        float amount = Math.Clamp(GroundMist.FogAmount, 0f, MaxFogAmount);
        s.Hold = 1f + AmountGain * amount;
        AirLayer layers = look.Layers(night);
        s.Columns = (layers & AirLayer.Dust) != 0 ? AirLayer.Dust : layers & AirLayer.Haze;
        GroundMist.CopyFloors(s.Floor, out s.Fx0, out s.Fx1, out s.Fy0, out s.Fy1);
        LayRest(s);
        if (s.Columns == AirLayer.Dust && s.Dx0 <= s.Dx1)
        {
            int w = s.Dx1 - s.Dx0 + 1;
            for (int y = s.Dy0; y <= s.Dy1; y++)
            {
                int off = y * GroundMist.Side + s.Dx0;
                Array.Copy(s.Rest, off, s.Dust, off, w);
            }
        }
        s.DustAtRest = true;
        s.DustKeep = 1f; s.DustHold = s.Hold;
        s.Wets = (look.Layers(true) & AirLayer.NightMist) != 0;
        s.Dusk = (night || look.Place == AirPlace.Swamp) && s.Wets ? 1f : 0f;
        if (s.Wets) LayMist(s);
        else s.MistAtRest = true;
        s.MistKeep = 1f; s.MistHold = s.Hold;
        SeedPollen(s, s.Feet);
        SeedAmbient(s, s.Feet);
    }

    /// <summary>Per-place ground-layer scaling: dust column density multiplier, wall-gathering weight, and rest height.</summary>
    private static void GroundParams(AirPlace place, out float dustScale, out float wallGather, out float restHeight)
    {
        switch (place)
        {
            case AirPlace.Desert: (dustScale, wallGather, restHeight) = (0.78f, 0.25f, 0.34f); break;
            case AirPlace.Frost: (dustScale, wallGather, restHeight) = (0.85f, 0.35f, 0.36f); break;
            case AirPlace.Ash: (dustScale, wallGather, restHeight) = (0.90f, 0.45f, 0.55f); break;
            case AirPlace.Coastal: (dustScale, wallGather, restHeight) = (0.58f, 0.15f, 0.72f); break;
            default: (dustScale, wallGather, restHeight) = (1f, WallGather, RestHeight); break;
        }
    }

    /// <summary>Lay the dust each column holds at rest at Dust 1: gathered along the walls and thicker as the fog amount
    /// rises, none off the floor or where the columns hold haze, which each trunk lays.</summary>
    private static void LayRest(AirSceneState s)
    {
        ClearBox(s.Rest, s.Dx0, s.Dx1, s.Dy0, s.Dy1);
        int fx0 = s.Fx0, fx1 = s.Fx1, fy0 = s.Fy0, fy1 = s.Fy1;
        if (s.Columns != AirLayer.Dust || fx0 > fx1)
        {
            (s.Dx0, s.Dx1, s.Dy0, s.Dy1) = (GroundMist.Side, -1, GroundMist.Side, -1);
            return;
        }
        (s.Dx0, s.Dx1, s.Dy0, s.Dy1) = (fx0, fx1, fy0, fy1);
        GroundParams(s.Look.Place, out float dustScale, out float wallGather, out _);
        float dustHold = 1f + DustHoldShare * (s.Hold - 1f);
        float lay = BaseDust * dustScale * dustHold;
        const int n = GroundMist.Side;
        Span<byte> ring = stackalloc byte[8 * n];
        int initEnd = Math.Min(fy0 + GatherReach, fy1);
        for (int r = fy0; r <= initEnd; r++) RowWallDist(s.Floor, r, fx0, fx1, ring);
        for (int y = fy0; y <= fy1; y++)
        {
            int nextRow = y + GatherReach;
            if (nextRow > initEnd && nextRow <= fy1) RowWallDist(s.Floor, nextRow, fx0, fx1, ring);
            int row = y * n;
            for (int x = fx0; x <= fx1; x++)
            {
                int c = row + x;
                if (float.IsNaN(s.Floor[c])) continue;
                int best = 100;
                for (int dy = -GatherReach; dy <= GatherReach; dy++)
                {
                    int ny = y + dy;
                    int d2;
                    if ((uint)(ny - fy0) > (uint)(fy1 - fy0))
                        d2 = dy * dy;
                    else
                    {
                        int rRow = (ny & 7) * n;
                        d2 = dy * dy + ring[rRow + x];
                    }
                    if (d2 < best) best = d2;
                }
                s.Rest[c] = best <= MaxWallDistSq ? lay * (1f + wallGather * WallExp[best]) : lay;
            }
        }
    }

    /// <summary>Fill slot <c>(y &amp; 7)</c> in <paramref name="ring"/> with clamped squared horizontal distance to the
    /// nearest unfloored column within <see cref="GatherReach"/> for row <paramref name="y"/>.</summary>
    private static void RowWallDist(float[] floor, int y, int fx0, int fx1, Span<byte> ring)
    {
        const int n = GroundMist.Side;
        int fRow = y * n, rRow = (y & 7) * n;
        int dl = 0;
        for (int x = fx0; x <= fx1; x++)
        {
            dl = float.IsNaN(floor[fRow + x]) ? 0 : dl + 1;
            ring[rRow + x] = (byte)Math.Min(dl, GatherReach + 1);
        }
        int dr = 0;
        for (int x = fx1; x >= fx0; x--)
        {
            dr = float.IsNaN(floor[fRow + x]) ? 0 : dr + 1;
            int d = Math.Min(ring[rRow + x], dr);
            ring[rRow + x] = (byte)(d <= GatherReach ? d * d : 100);
        }
    }

    /// <summary>An area's corners and edges, none: before any area load is seen the look reads its place from the frame's
    /// interior flag alone.</summary>
    private static readonly List<string[]> NoTiles = [];

    /// <summary>The features of the area just loaded, or, when no load was seen, an indoor crypt fallback from <paramref name="interior"/>.</summary>
    private static AreaFeatures Loaded(bool interior)
    {
        AreaFeatures f = AirArea.Features;
        return AirArea.HasLoaded || f.Tileset.Length > 0 || f.Corners.Count > 0
            ? f
            : AreaFeatures.Of(string.Empty, interior ? SoundScene.FlagInterior | SoundScene.FlagUnderground : 0u, NoTiles, NoTiles);
    }

    /// <summary>Frame <paramref name="frame"/> of <paramref name="scene"/>: a new area drops the last one's dust and takes
    /// its own look once its floor is laid, then the air steps. Once a frame; allocates only on a new area.</summary>
    internal static void Frame(DbId scene, int frame, bool interior, bool night, float dt, Vector2 wind)
    {
        AirSceneState s = _s;
        bool fresh = s.Scene != scene.Value;
        if (!fresh && s.Seq == frame) return;
        if (fresh && s.Laid) { Reset(); s = _s; }
        if (!s.Laid && GroundMist.Corner(out _, out _, out _))
        {
            Enter(AirPlaces.Resolve(Loaded(interior)), night, interior);
            foreach (Vector2 t in AirArea.Trunks) Trunk(t);
            ExtendHaze(_s, true);
            if (_s.Columns == AirLayer.Haze) { _s.Gen++; _s.ColumnGen++; }
            s = _s;
        }
        if (night != s.Night) Night(night);
        UpdateDarkTiles(s, scene);
        s.Scene = scene.Value;
        s.Seq = frame;
        Step(dt, wind);
    }

    /// <summary>Carry forest haze from open perimeter ground outward across floored border columns beyond the area grid.</summary>
    private static void ExtendHaze(AirSceneState s, bool now)
    {
        s.HazeBorderDirty = false;
        if (s.Columns != AirLayer.Haze || !GroundMist.AreaBounds(out int aw, out int ah) || s.Fx0 > s.Fx1) return;
        const int n = GroundMist.Side;
        for (int y = s.Fy0; y <= s.Fy1; y++)
        {
            int row = y * n;
            for (int x = s.Fx0; x <= s.Fx1; x++)
            {
                int wx = s.Ox + x, wy = s.Oy + y;
                if ((uint)wx < (uint)aw && (uint)wy < (uint)ah) continue;
                int c = row + x;
                if (float.IsNaN(s.Floor[c])) continue;
                int cx = Math.Clamp(wx, 0, aw - 1), cy = Math.Clamp(wy, 0, ah - 1);
                int lx = cx - s.Ox, ly = cy - s.Oy;
                if ((uint)lx >= n || (uint)ly >= n) continue;
                int src = ly * n + lx;
                float edge = s.Rest[src];
                if (edge <= s.Rest[c]) continue;
                float was = s.Rest[c];
                s.Rest[c] = edge;
                if (now)
                {
                    if (s.DustAtRest) s.Dust[c] = edge;
                    else s.Dust[c] += edge - was;
                }
                else s.DustAtRest = false;
                ExpandBox(ref s.Dx0, ref s.Dx1, ref s.Dy0, ref s.Dy1, x, y);
            }
        }
    }

    /// <summary>A tree trunk standing at <paramref name="at"/>: in a forest it hazes the columns about it, whole within
    /// <see cref="HazeReach"/> less <see cref="HazeFeather"/>, and sheds leaves while the player is near it.</summary>
    internal static void Trunk(Vector2 at)
    {
        AirSceneState s = _s;
        if (!s.Laid || s.Columns != AirLayer.Haze) return;
        AddTrunk(s.Leaves, at);
        Haze(s, at, true);
        if (GroundMist.AreaBounds(out int aw, out int ah)
            && (at.X <= HazeReach || at.X >= aw - HazeReach || at.Y <= HazeReach || at.Y >= ah - HazeReach))
            s.HazeBorderDirty = true;
        s.Gen++;
        s.ColumnGen++;
    }

    /// <summary>Lay the haze a trunk at <paramref name="at"/> holds at rest over its columns, and into what they hold
    /// <paramref name="now"/> as well.</summary>
    private static void Haze(AirSceneState s, Vector2 at, bool now)
    {
        if (s.Fx0 > s.Fx1) return;
        float lay = BaseHaze * s.Hold;
        int r = (int)MathF.Ceiling(HazeReach);
        int cx = (int)MathF.Floor(at.X) - s.Ox, cy = (int)MathF.Floor(at.Y) - s.Oy;
        for (int y = Math.Max(cy - r, s.Fy0); y <= Math.Min(cy + r, s.Fy1); y++)
            for (int x = Math.Max(cx - r, s.Fx0); x <= Math.Min(cx + r, s.Fx1); x++)
            {
                int c = y * GroundMist.Side + x;
                float d = Vector2.Distance(new Vector2(s.Ox + x + 0.5f, s.Oy + y + 0.5f), at);
                float w = Math.Clamp((HazeReach - d) / HazeFeather, 0f, 1f);
                if (w <= 0f || float.IsNaN(s.Floor[c])) continue;
                float was = s.Rest[c];
                float next = MathF.Min(was + lay * w, lay);
                s.Rest[c] = next;
                if (now)
                {
                    if (s.DustAtRest) s.Dust[c] = next;
                    else s.Dust[c] += next - was;
                }
                else s.DustAtRest = false;
                ExpandBox(ref s.Dx0, ref s.Dx1, ref s.Dy0, ref s.Dy1, x, y);
            }
    }

    /// <summary>Advance the air <paramref name="dt"/> seconds under the area's <paramref name="wind"/>; at Low no front starts, with the air off nothing moves.</summary>
    internal static void Step(float dt, Vector2 wind)
    {
        AirSceneState s = _s;
        if (!s.Laid) return;
        int genAtStart = s.Gen, colGenAtStart = s.ColumnGen;
        bool moved = false;
        if (s.Lays != GroundMist.Lays) { Recentre(s); moved = true; }
        if (s.HazeBorderDirty) { ExtendHaze(s, true); moved = true; }
        if (GroundMist.Corner(out _, out _, out Vector2 liveFeet)) s.Feet = liveFeet;
        Dial(s);
        if (s.Held && !Air.Enabled.Enforced) s.Held = false;
        if (!On(s))
        {
            s.Stepped = s.Fresh = false;
            s.Front = default;
            s.Wave.Reset();
            s.Spindrift.Reset();
            s.Ribbons.Reset();
            return;
        }
        float speed = wind.Length();
        bool still = Air.Still;
        if (!s.Stepped && !s.Fresh) { Settle(s, speed); moved = true; }
        else if (s.Stepped && !still && MathF.Abs(speed - s.Speed) > Calm) Launch(s, speed - s.Speed, speed > 0f ? wind / speed : s.Dir);
        else if (s.Front.Live && speed > 0f) s.Front = s.Front with { Dir = wind / speed };
        s.Stepped = true;
        s.Fresh = false;
        s.Speed = speed;
        if (speed > 0f) s.Dir = wind / speed;
        s.Drift = wind * DriftShare;
        StepWindWave(s, dt, wind);
        WorldImpulses.StepIfStandalone(dt);
        StepMotes(s, dt);
        StepPollen(s, dt);
        StepLeaves(s, dt);
        StepAmbient(s, dt);
        StepDrift(s, dt, wind);
        StepRibbons(s, dt, wind);
        Dusk(s, dt);
        if (still) { if (moved && s.Gen == genAtStart) s.Gen++; if (moved && s.ColumnGen == colGenAtStart) s.ColumnGen++; return; }
        s.Clock += dt;
        s.Travel = Turn(s.Travel + s.Drift * dt, TravelWrap);
        s.Evolve = Turn(s.Evolve + dt / EvolveSeconds, 1f);
        moved |= Sweep(s, dt);
        if (s.Fx0 <= s.Fx1)
        {
            float fall = MathF.Exp(-dt / LiftTau), back = Refill * s.Hold * dt, off = Scour * speed * dt / s.Hold, close = MathF.Exp(-dt / PartTau);
            if (s.HasLift)
            {
                bool anyLift = false;
                for (int y = s.Fy0; y <= s.Fy1; y++)
                {
                    int row = y * GroundMist.Side;
                    for (int x = s.Fx0; x <= s.Fx1; x++)
                    {
                        float was = s.Lift[row + x];
                        if (was == 0f) continue;
                        float v = was * fall;
                        if (v < 1e-7f) v = 0f;
                        else anyLift = true;
                        if (v != was) moved = true;
                        s.Lift[row + x] = v;
                    }
                }
                s.HasLift = anyLift;
            }
            if (s.HasGap)
            {
                bool anyGap = false;
                for (int y = s.Fy0; y <= s.Fy1; y++)
                {
                    int row = y * GroundMist.Side;
                    for (int x = s.Fx0; x <= s.Fx1; x++)
                    {
                        float was = s.Gap[row + x];
                        if (was == 0f) continue;
                        float v = was * close;
                        if (v < 1e-7f) v = 0f;
                        else anyGap = true;
                        if (v != was) moved = true;
                        s.Gap[row + x] = v;
                    }
                }
                s.HasGap = anyGap;
            }
            float rate = back + off;
            float keep = rate > 0f ? back / rate : 1f;
            if (MathF.Abs(keep - s.DustKeep) > 5e-3f || s.Hold != s.DustHold)
            {
                s.DustKeep = keep;
                s.DustHold = s.Hold;
                s.DustAtRest = false;
            }
            if (MathF.Abs(keep - s.MistKeep) > 5e-3f || s.Hold != s.MistHold)
            {
                s.MistKeep = keep;
                s.MistHold = s.Hold;
                s.MistAtRest = false;
            }
            bool colOn = ColumnEnabled(s.Columns), mistOn = Air.Mist.V;
            if (colOn && s.Dx0 <= s.Dx1 && !s.DustAtRest)
            {
                s.DustAtRest = RelaxLayer(s.Dust, s.Rest, s.Dx0, s.Dx1, s.Dy0, s.Dy1, rate, keep, out bool dustMoved);
                moved |= dustMoved;
            }
            if (mistOn && s.Wets && s.Mx0 <= s.Mx1 && !s.MistAtRest)
            {
                s.MistAtRest = RelaxLayer(s.Mist, s.MistRest, s.Mx0, s.Mx1, s.My0, s.My1, rate, keep, out bool mistMoved);
                moved |= mistMoved;
            }
            if (mistOn && s.Wets && s.Dusk > 0f && s.Drift != Vector2.Zero && s.Mx0 <= s.Mx1)
            {
                Carry(s, dt);
                moved = true;
            }
        }
        if (s.Gen == genAtStart) s.Gen++;
        if (moved && s.ColumnGen == colGenAtStart) s.ColumnGen++;
    }

    /// <summary>Advance <paramref name="cur"/> toward equilibrium <paramref name="rest"/> * <paramref name="keep"/> inside
    /// [<paramref name="x0"/>..<paramref name="x1"/>, <paramref name="y0"/>..<paramref name="y1"/>]; returns true when every
    /// column has converged within tolerance. Sets <paramref name="changed"/> when any column value changed.</summary>
    private static bool RelaxLayer(float[] cur, float[] rest, int x0, int x1, int y0, int y1, float rate, float keep, out bool changed)
    {
        changed = false;
        if (rate <= 0f) return false;
        bool settled = true;
        for (int y = y0; y <= y1; y++)
        {
            int row = y * GroundMist.Side;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                float d = cur[c], target = rest[c] * keep;
                float diff = target - d;
                if (MathF.Abs(diff) < 1e-4f)
                {
                    if (d != target) { cur[c] = target; changed = true; }
                    continue;
                }
                float n = d + rate * diff;
                if (MathF.Abs(target - n) < 1e-4f) n = target;
                else settled = false;
                if (n != d) { cur[c] = n; changed = true; }
            }
        }
        return settled;
    }

    private static bool ColumnEnabled(AirLayer col)
        => col == AirLayer.Dust ? Air.FloorDust.V : col == AirLayer.Haze && Air.Haze.V;

    private static byte GroundMask()
        => (byte)((Air.FloorDust.V ? 1 : 0) | (Air.Haze.V ? 2 : 0) | (Air.Mist.V ? 4 : 0));

    /// <summary>Mark the ground volume field dirty after a live ground toggle or dial change so the next pack uploads.</summary>
    internal static void MarkGroundDirty()
    {
        AirSceneState s = _s;
        s.Dial = Air.Dust.V;
        s.GroundMask = GroundMask();
        s.Gen++;
        s.ColumnGen++;
    }

    /// <summary>Take the Dust dial and ground-layer toggles as they stand; a change shows at the next upload.</summary>
    private static void Dial(AirSceneState s)
    {
        float dial = Air.Dust.V;
        byte mask = GroundMask();
        if (dial == s.Dial && mask == s.GroundMask) return;
        s.Dial = dial;
        s.GroundMask = mask;
        s.Gen++;
        s.ColumnGen++;
    }

    /// <summary>Lay each column's dust and mist as a steady <paramref name="speed"/> leaves it, where scour and refill balance.</summary>
    private static void Settle(AirSceneState s, float speed)
    {
        float keep = Refill * s.Hold / (Refill * s.Hold + Scour * speed / s.Hold);
        if (s.Columns != AirLayer.None && s.Dx0 <= s.Dx1)
        {
            for (int y = s.Dy0; y <= s.Dy1; y++)
            {
                int row = y * GroundMist.Side;
                for (int x = s.Dx0; x <= s.Dx1; x++)
                    s.Dust[row + x] = s.Rest[row + x] * keep;
            }
            s.DustAtRest = true;
            s.DustKeep = keep; s.DustHold = s.Hold;
        }
        if (s.Wets && s.Fx0 <= s.Fx1)
        {
            (s.Mx0, s.Mx1, s.My0, s.My1) = (s.Fx0, s.Fx1, s.Fy0, s.Fy1);
            for (int y = s.Fy0; y <= s.Fy1; y++)
            {
                int row = y * GroundMist.Side;
                for (int x = s.Fx0; x <= s.Fx1; x++)
                    s.Mist[row + x] = s.MistRest[row + x] * keep;
            }
            s.MistAtRest = true;
            s.MistKeep = keep; s.MistHold = s.Hold;
        }
    }

    /// <summary>Air-local response to a walker stepping from <paramref name="was"/> to <paramref name="now"/>: clears
    /// dust columns at its feet and swirls nearby grains and ribbons when Air is live.</summary>
    internal static void OnPart(Vector3 was, Vector3 now)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || Air.Still) return;
        if (Vector2.Distance(new Vector2(was.X, was.Y), new Vector2(now.X, now.Y)) > GroundMist.MaxPartStep) return;
        if ((ColumnEnabled(s.Columns) || Air.Mist.V) && s.Fx0 <= s.Fx1)
        {
            int x0 = (int)MathF.Floor(now.X - PartRadius) - s.Ox, x1 = (int)MathF.Floor(now.X + PartRadius) - s.Ox;
            int y0 = (int)MathF.Floor(now.Y - PartRadius) - s.Oy, y1 = (int)MathF.Floor(now.Y + PartRadius) - s.Oy;
            for (int y = Math.Max(y0, s.Fy0); y <= Math.Min(y1, s.Fy1); y++)
                for (int x = Math.Max(x0, s.Fx0); x <= Math.Min(x1, s.Fx1); x++)
                {
                    int c = y * GroundMist.Side + x;
                    if (float.IsNaN(s.Floor[c])) continue;
                    float nx = Math.Clamp(now.X, s.Ox + x, s.Ox + x + 1f) - now.X, ny = Math.Clamp(now.Y, s.Oy + y, s.Oy + y + 1f) - now.Y;
                    float reach = 1f - MathF.Sqrt(nx * nx + ny * ny) / PartRadius;
                    if (reach <= 0f) continue;
                    s.Gap[c] = MathF.Max(s.Gap[c], Parted * reach);
                    s.HasGap = true;
                }
            s.Gen++;
            s.ColumnGen++;
        }
        Stir(s, was, now);
        DeflectRibbonsWalker(s, now);
    }

    /// <summary>A creature that stepped from <paramref name="was"/> to <paramref name="now"/> clears the dust at its feet,
    /// records a global walker wake, and swirls the motes it passes through. Hot: allocates nothing.</summary>
    internal static void Part(Vector3 was, Vector3 now)
    {
        WorldImpulses.WalkerWake(was, now);
        OnPart(was, now);
    }

    /// <summary>Send a front along <paramref name="dir"/> for a change of <paramref name="change"/> metres a second.</summary>
    private static void Launch(AirSceneState s, float change, Vector2 dir)
    {
        s.Front = new AirFront(true, change > 0f ? change : -change * DropShare, dir);
        s.Line = -FrontReach;
    }

    /// <summary>Run the live front on by <paramref name="dt"/>, tearing the dust and mist of each column it crosses and
    /// lifting the dust. Returns true if any column was modified.</summary>
    private static bool Sweep(AirSceneState s, float dt)
    {
        AirFront f = s.Front;
        if (!f.Live) return false;
        float from = s.Line, to = from + FrontSpeed * dt;
        s.Line = to;
        if (to > FrontReach) s.Front = f with { Live = false };
        if (s.Fx0 > s.Fx1) return false;
        bool colOn = ColumnEnabled(s.Columns), mistOn = Air.Mist.V;
        if (!colOn && !mistOn) return false;
        bool tore = false;
        float tear = TearPerSpeed * f.Strength;
        tear /= s.Hold;
        Vector2 across = new(-f.Dir.Y, f.Dir.X);
        for (int y = s.Fy0; y <= s.Fy1; y++)
        {
            int row = y * GroundMist.Side;
            for (int x = s.Fx0; x <= s.Fx1; x++)
            {
                int c = row + x;
                bool dust = colOn && s.Dust[c] > 0f, mist = mistOn && s.Mist[c] > 0f;
                if (!dust && !mist) continue;
                Vector2 world = new(s.Ox + x + 0.5f, s.Oy + y + 0.5f);
                Vector2 at = world - s.Feet;
                float along = Vector2.Dot(at, f.Dir);
                if (along <= from || along > to) continue;
                float gustMask = WorldImpulses.GustMaskAt(world);
                if (gustMask <= 0.05f) continue;
                float torn = MathF.Min(tear * (1f + Streak * Uneven(Vector2.Dot(at, across))), 1f) * gustMask;
                if (dust)
                {
                    s.Dust[c] *= 1f - torn;
                    s.Lift[c] += LiftPerTear * torn;
                    s.DustAtRest = false;
                    s.HasLift = true;
                    tore = true;
                }
                if (mist)
                {
                    s.Mist[c] *= 1f - torn;
                    s.MistAtRest = false;
                    tore = true;
                }
            }
        }
        return tore;
    }

    /// <summary>How unevenly a front tears at <paramref name="across"/> metres along its line, from -1 to 1.</summary>
    private static float Uneven(float across)
        => (MathF.Sin(2.1f * across + 0.7f) + 0.7f * MathF.Sin(3.7f * across + 2.3f) + 0.5f * MathF.Sin(1.3f * across + 4.1f)) / 2.2f;

    /// <summary>How much of <paramref name="layer"/> hangs at <paramref name="at"/>: the dust, a forest's haze or the
    /// mist thickest on the floor and thinning to nothing at its top, the dust stirred slowly where it lies. None
    /// with the air off.</summary>
    internal static float Density(AirLayer layer, Vector3 at)
    {
        AirSceneState s = _s;
        int c = Column(s, at.X, at.Y);
        if (c < 0 || !On(s)) return 0f;
        if (layer == AirLayer.NightMist) return Profile(MistShown(s, c, at.X, at.Y), at.Z - s.Floor[c], MistTop);
        if (layer == AirLayer.None || layer != s.Columns || !ColumnEnabled(s.Columns)) return 0f;
        (float depth, float h) = Shown(s, c, at.X, at.Y);
        return Profile(depth, at.Z - s.Floor[c], h);
    }

    /// <summary>The density <paramref name="z"/> metres over its floor of a layer <paramref name="depth"/> metres deep
    /// standing <paramref name="h"/> tall: thickest on the floor, nothing at its top, integrating to its depth.</summary>
    private static float Profile(float depth, float z, float h) => z < 0f || z >= h ? 0f : 2f * depth * (1f - z / h) / h;

    /// <summary>Does the area's dust, haze or mist lie, to be drawn? False with the air off or in a place with none.</summary>
    internal static bool Lies => _s.Laid && On(_s) && (ColumnEnabled(_s.Columns) || Misty(_s));

    /// <summary>Is the area the air lies in an interior, its air lit by the room and not the sky?</summary>
    internal static bool Indoors => _s.Indoors;

    /// <summary>Interior dark-tile bitmask rows, dimensions, and out-of-bounds flag for volumetric dust masking.</summary>
    internal static ReadOnlySpan<int> DarkRows => _s.DarkRows;
    internal static int DarkW => _s.DarkW;
    internal static int DarkH => _s.DarkH;
    internal static bool DarkOutside => _s.DarkOutside;

    private static void UpdateDarkTiles(AirSceneState s, DbId scene)
    {
        if (!s.Indoors || scene.IsNull)
        {
            s.DarkW = s.DarkH = 0;
            s.DarkOutside = false;
            return;
        }
        (s.DarkW, s.DarkH) = FogVolume.DarkTiles(scene, s.DarkRows);
        s.DarkOutside = FogVolume.OutsideDark(scene, true, out int gw, out int gh);
        if (s.DarkOutside) (s.DarkW, s.DarkH) = (gw, gh);
    }

    /// <summary>True when (<paramref name="x"/>, <paramref name="y"/>) lies in a blank wall tile, an unexplored tile, or past an interior area's edge.</summary>
    internal static bool IsDarkTile(AirSceneState s, float x, float y)
    {
        if (s.DarkW <= 0) return false;
        int gx = (int)MathF.Floor(x / TileBuild.TileSize), gy = (int)MathF.Floor(y / TileBuild.TileSize);
        if ((uint)gx >= (uint)s.DarkW || (uint)gy >= (uint)s.DarkH) return s.DarkOutside;
        return ((s.DarkRows[gy] >> gx) & 1) != 0;
    }

    /// <summary>How far the air has drifted since the area began and how far its noise has turned in place: where the
    /// dust stage reads its patches from.</summary>
    internal static Vector2 Travel => _s.Travel;
    internal static float Evolve => _s.Evolve;
    /// <summary>Continuous stir clock passed to <c>cx_airdust_cs</c> via <c>uAirWind.w</c>.</summary>
    internal static float Clock => _s.Clock;

    /// <summary>The drift the air's travel wraps at, metres: a whole number of both the dust stage's noise tiles
    /// (cx_airdust_cs CX_AIR_BROAD and CX_AIR_FINE), so the wrap never shows.</summary>
    internal const float TravelWrap = 72f;

    /// <summary>The seconds the air's noise takes to turn once through itself, wind or none.</summary>
    private const float EvolveSeconds = 240f;

    /// <summary><paramref name="v"/> wrapped into 0 up to <paramref name="span"/>.</summary>
    private static float Turn(float v, float span) => v - span * MathF.Floor(v / span);

    /// <summary>Each part of <paramref name="v"/> wrapped into 0 up to <paramref name="span"/>.</summary>
    private static Vector2 Turn(Vector2 v, float span) => new(Turn(v.X, span), Turn(v.Y, span));

    /// <summary>Is the air on in this area? A hold active on entry stands until released or the next entry (a hold
    /// added mid-area waits for the next entry); once released or absent, the player's own switch reads live.</summary>
    internal static bool On() => On(_s);

    private static bool On(AirSceneState s) => s.Held && Air.Enabled.Enforced ? s.HeldOn : Air.Enabled.Own;

    /// <summary>Runs on each time the air steps, across areas, so legacy callers know a frame ran.</summary>
    internal static int Gen => _s.Gen;

    /// <summary>Runs on only when column depths, haze, dial, night mist, or area changes, letting Vulkan skip full-field re-packs when only wind stir advances.</summary>
    internal static int ColumnGen => _s.ColumnGen;

    /// <summary>The dust or haze shown on the column holding world (<paramref name="x"/>, <paramref name="y"/>), metres
    /// of full density, and the height it reaches over its floor; both 0 off the air's floor.</summary>
    internal static (float Depth, float Top) Shown(float x, float y)
    {
        AirSceneState s = _s;
        if (!On(s) || !ColumnEnabled(s.Columns)) return (0f, 0f);
        int c = Column(s, x, y);
        return c < 0 ? (0f, 0f) : Shown(s, c, MathF.Floor(x) + 0.5f, MathF.Floor(y) + 0.5f);
    }

    /// <summary>Column <paramref name="c"/>'s depth stirred at (<paramref name="x"/>, <paramref name="y"/>) and its top: the
    /// dust at the Dust dial below the knee, the haze whole up past the crowns' undersides.</summary>
    private static (float Depth, float Top) Shown(AirSceneState s, int c, float x, float y)
    {
        bool haze = s.Columns == AirLayer.Haze;
        GroundParams(s.Look.Place, out _, out _, out float restHeight);
        float depth = MathF.Min((haze ? 1f : s.Dial) * s.Dust[c] * (1f - s.Gap[c]) * (1f + StirShare * Stir(x, y, s.Clock)), MaxDustDepth);
        return (depth, (haze ? HazeHeight : restHeight) + s.Lift[c]);
    }

    /// <summary>Snapshot <see cref="AirSceneState"/> parameters once before <see cref="GroundMist.Pack"/> iterates columns.</summary>
    internal static void BeginPack(int gmOx, int gmOy, out AirSceneState state, out bool sameGrid, out float restHeight)
    {
        state = _s;
        sameGrid = state.Ox == gmOx && state.Oy == gmOy;
        GroundParams(state.Look.Place, out _, out _, out restHeight);
    }

    /// <summary>Read dust and night-mist display values for one floored grid column during <see cref="GroundMist.Pack"/>.</summary>
    internal static void PackColumn(AirSceneState s, bool sameGrid, int c, float wx, float wy, float restHeight, float laidMist,
                                    out float dust, out float top, out float mist)
    {
        int ac = sameGrid ? (s.Laid ? c : -1) : Column(s, wx, wy);
        if (ac < 0 || float.IsNaN(s.Floor[ac]))
        {
            dust = top = mist = 0f;
            return;
        }
        if (!ColumnEnabled(s.Columns))
        {
            dust = top = 0f;
        }
        else
        {
            bool haze = s.Columns == AirLayer.Haze;
            // Continuous Stir(wx, wy, Clock) is applied in cx_airdust_cs via uAirWind.w so idle/converged columns stay constant.
            dust = MathF.Min((haze ? 1f : s.Dial) * s.Dust[ac] * (1f - s.Gap[ac]), MaxDustDepth);
            top = (haze ? HazeHeight : restHeight) + s.Lift[ac];
        }
        mist = !Air.Mist.V ? 0f : MathF.Min((s.Wets && s.Dusk > 0f ? s.Dusk * s.Mist[ac] * (1f - s.Gap[ac]) : 0f)
                       + PlacedShare * MathF.Min(laidMist, GroundMist.SourceDepth), MaxMistDepth);
    }

    /// <summary>Linear scatter tint and warm ash glow (<c>w</c>) for the active place's marched ground layer.</summary>
    internal static Vector4 GroundTint => _s.Look.Place switch
    {
        AirPlace.Desert => new(1.16f, 0.96f, 0.72f, 0f),
        AirPlace.Frost => new(0.88f, 0.96f, 1.12f, 0f),
        AirPlace.Ash => new(1.06f, 0.78f, 0.62f, 0.08f),
        AirPlace.Swamp => new(0.80f, 0.96f, 0.76f, 0f),
        AirPlace.Coastal => new(0.88f, 0.96f, 1.06f, 0f),
        _ => new(1f, 1f, 1f, 0f),
    };

    /// <summary>Linear tint multiplier for outdoor curling wind ribbons under the active place.</summary>
    internal static Vector3 RibbonTint => _s.Look.Place switch
    {
        AirPlace.Desert => new(1.12f, 0.94f, 0.70f),
        AirPlace.Frost => new(0.90f, 0.97f, 1.10f),
        AirPlace.Ash => new(0.95f, 0.78f, 0.65f),
        AirPlace.Swamp => new(0.82f, 0.96f, 0.78f),
        AirPlace.Coastal => new(0.90f, 0.97f, 1.06f),
        _ => Vector3.One,
    };

    /// <summary>The still air's slow stir at world (<paramref name="x"/>, <paramref name="y"/>) after <paramref name="t"/>
    /// seconds, from -1 to 1: two crossing waves, fixed in the world, that creep across it.</summary>
    private static float Stir(float x, float y, float t)
        => 0.5f * (MathF.Sin(1.1f * x + 0.5f * y - 0.31f * t) + MathF.Sin(-0.4f * x + 1.2f * y - 0.23f * t + 1.3f));

    /// <summary>The air's column for world (<paramref name="x"/>, <paramref name="y"/>), or -1 outside it or off the floor.</summary>
    private static int Column(AirSceneState s, float x, float y)
    {
        if (!s.Laid) return -1;
        int cx = (int)MathF.Floor(x) - s.Ox, cy = (int)MathF.Floor(y) - s.Oy;
        int c = (uint)cx < GroundMist.Side && (uint)cy < GroundMist.Side ? cy * GroundMist.Side + cx : -1;
        return c < 0 || float.IsNaN(s.Floor[c]) ? -1 : c;
    }

    /// <summary>The gust front crossing the air now.</summary>
    internal static AirFront Front => _s.Front;

    /// <summary>The air's own motion at a ground point, in metres a second.</summary>
    internal static Vector2 Motion(float x, float y) => _s.Drift;

    /// <summary>Drop the area's air.</summary>
    internal static void Reset()
    {
        _s = new AirSceneState { Gen = _s.Gen + 1, ColumnGen = _s.ColumnGen + 1 };
        WorldImpulses.ResetIfStandalone();
    }
}

/// <summary>Everything the air holds for one area: its look, its columns over the mist grid and the front crossing it.</summary>
internal sealed class AirSceneState
{
    /// <summary>The look the area took, by night or by day, and the motes in its lamps' light.</summary>
    public AirLook Look;
    public bool Night;
    public readonly AirWindWave Wave = new();
    public readonly AirMotes Motes = new();
    public readonly AirSpindrift Spindrift = new();
    public readonly AirRibbons Ribbons = new();

    /// <summary>Whether the area is an interior, which no sky lights.</summary>
    public bool Indoors;

    /// <summary>Interior dark-tile mask (blank wall tiles, fog-of-war tiles, and outside-area flag), refreshed per frame.</summary>
    public readonly int[] DarkRows = new int[FogVolume.MaskEdge];
    public int DarkW, DarkH;
    public bool DarkOutside;

    /// <summary>The pollen about the player.</summary>
    public readonly AirPollen Pollen = new();

    /// <summary>A forest's trunks and the leaves they shed.</summary>
    public readonly AirLeaves Leaves = new();

    /// <summary>Ambient grains shared across the desert, frost, ash, swamp, and coastal presets.</summary>
    public readonly AirAmbient Ambient = new();

    /// <summary>The grid's corner in whole metres and the player's feet across the ground, and whether a floor is laid.</summary>
    public int Ox, Oy;
    public Vector2 Feet;
    public bool Laid;

    /// <summary>The mist field's floor lay the columns were laid over: when it runs on, they follow it.</summary>
    public int Lays;

    /// <summary>Per column, row-major from the corner: its floor (NaN for none), the dust it holds at rest and its dust
    /// now, both at Dust 1, and how high a front threw it.</summary>
    public readonly float[] Floor = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Rest = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Dust = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Lift = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Per column, the night mist it holds at rest and now, before the night's share; and a scratch column set.</summary>
    public readonly float[] MistRest = new float[GroundMist.Side * GroundMist.Side];
    public float[] Mist = new float[GroundMist.Side * GroundMist.Side];
    public float[] Spare = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Whether the area's water can gather night mist, and the night's share of it shown now, 0 to 1.</summary>
    public bool Wets;
    public float Dusk;

    /// <summary>Per column, how much of its dust a passer has cleared, 0 to 1.</summary>
    public readonly float[] Gap = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Inclusive column bounds of floored columns, active dust/haze columns, and active night-mist columns.</summary>
    public int Fx0 = GroundMist.Side, Fx1 = -1, Fy0 = GroundMist.Side, Fy1 = -1;
    public int Dx0 = GroundMist.Side, Dx1 = -1, Dy0 = GroundMist.Side, Dy1 = -1;
    public int Mx0 = GroundMist.Side, Mx1 = -1, My0 = GroundMist.Side, My1 = -1;

    /// <summary>Dirty/settled flags and last relaxed equilibrium ratios so wind-converged frames skip relaxation.</summary>
    public bool HasLift, HasGap, DustAtRest, MistAtRest, HazeBorderDirty;
    public float DustKeep = 1f, MistKeep = 1f, DustHold = 1f, MistHold = 1f;

    /// <summary>The Dust dial and ground-layer toggle mask the columns show at, as the last step read them.</summary>
    public float Dial = 1f;
    public byte GroundMask = 7;

    /// <summary>How strongly the area's fog amount holds its dust: more at rest, torn less, back sooner. 1 at amount 0.</summary>
    public float Hold = 1f;

    /// <summary>The wind's speed and heading the last step, and whether there was one; and whether the area is just
    /// entered, its dust lying whole until it steps.</summary>
    public float Speed;
    public Vector2 Dir = Vector2.UnitX;
    public bool Stepped, Fresh;

    /// <summary>How long the air has stirred, seconds.</summary>
    public float Clock;

    /// <summary>Whether a hold set the Air switch when the area was entered, and what it held it at.</summary>
    public bool Held, HeldOn;

    /// <summary>The layer the columns hold, dust or a forest's haze, none in a place with neither; and the upload
    /// generations its steps and columns are at.</summary>
    public AirLayer Columns;
    public int Gen;
    public int ColumnGen;

    /// <summary>How the air drifts over the floor, metres a second.</summary>
    public Vector2 Drift;

    /// <summary>How far the air has drifted since the area began, metres, wrapped at <see cref="AirScene.TravelWrap"/>; and
    /// how far its noise has turned in place, wrapped at 1.</summary>
    public Vector2 Travel;
    public float Evolve;

    /// <summary>The front crossing the air, and where its line stands along it from the player's feet, metres.</summary>
    public AirFront Front;
    public float Line;

    /// <summary>The scene the live air was framed in and the frame it last stepped.</summary>
    public uint Scene;
    public int Seq = int.MinValue;
}
