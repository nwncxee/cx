using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What the non-mesh consumers read: lights, emitters, beams, the sky, the highlight set and the
/// lightmap key, each asked of the database here instead of by walking engine objects.
/// <para>Side tables rather than <see cref="SceneDb"/> columns because a light part is one in a thousand, and
/// they are built from the SAME dirty fold the record feed runs, so they cannot drift from it.</para></summary>
internal static partial class DbInputs
{
    /// <summary>Light parts held at once: initial capacity and runaway sanity ceiling; doubles on demand.</summary>
    private const int InitialLights = 256;
    internal const int MaxLights = SceneDb.MaxParts;
    /// <summary>Emitter parts held at once: initial capacity and runaway sanity ceiling; doubles on demand.</summary>
    private const int InitialEmitters = 256;
    internal const int MaxEmitters = SceneDb.MaxParts;

    // ---- lights ----
    private sealed class LightTableState
    {
        public int[] Part = new int[InitialLights];
        public LightDef?[] Def = new LightDef?[InitialLights];
        public readonly int[] IndexPlus1 = new int[SceneDb.MaxParts];
        public int Count;
    }
    private static readonly LightTableState _lights = new();
    /// <summary>What a light node that states no light fields of its own falls back to: the defaults
    /// <c>MdlNodeLight</c>'s constructor leaves when the file sets none. Shared, never written.</summary>
    private static readonly LightDef DefaultLight = new();
    /// <summary>Light parts filed with no light fields of their own, on the period line beside the
    /// emitters': a light node that states none takes <see cref="DefaultLight"/>.</summary>
    private static int _lightNoDef;
    /// <summary>Emitter NODES whose parsed model declared no emitter block, so nothing registered them. An
    /// emitter kind with no block is an emitter that can never spawn; counted so "no particles on that model"
    /// has a line of its own.</summary>
    private static int _emitNoDef;
    // ---- emitters ----
    private sealed class EmitterTableState
    {
        public int[] Part = new int[InitialEmitters];
        public EmitterDef?[] Def = new EmitterDef?[InitialEmitters];
        public readonly int[] IndexPlus1 = new int[SceneDb.MaxParts];
        public int Count;
    }
    private static readonly EmitterTableState _emitters = new();

    /// <summary>Entries a table could not hold. Counted and reported; never a quiet hole.</summary>
    internal static int Spilled { get; private set; }

    internal static int LightCount => System.Threading.Volatile.Read(ref _lights.Count);

    /// <summary>Bumped by every write that can change what <see cref="DbLights.Walk"/> produces -- a light
    /// registered or dropped, a tile light bound to a part, a light column animated, a light's part moving --
    /// so the rig rebuilds on that edge instead of once per frame. A WRITER's counter, not a dirty list: a
    /// list is consumed, and a second consumer taking it first would silently freeze the lighting.</summary>
    internal static uint LightRev => _lightRev;
    private static uint _lightRev = 1;

    /// <summary>Bumped whenever emitter membership changes (create, destroy, reset) so <see cref="EmitterSim"/>
    /// rebuilds its per-scene emitter list only on membership edges.</summary>
    internal static uint EmitterRev => _emitterRev;
    private static uint _emitterRev = 1;

    internal static int EmitterCount => _emitters.Count;

    /// <summary>Dense backing slice of registered emitter part indices (<c>[0, EmitterCount)</c>).</summary>
    internal static ReadOnlySpan<int> EmitterParts => _emitters.Part.AsSpan(0, _emitters.Count);

    /// <summary>Dense backing slice of registered emitter definitions, parallel to <see cref="EmitterParts"/>.</summary>
    internal static ReadOnlySpan<EmitterDef?> EmitterDefs => _emitters.Def.AsSpan(0, _emitters.Count);

    /// <summary>Part index of light entry <paramref name="k"/>, or -1 if out of range.</summary>
    internal static int LightPart(int k)
    {
        LightTableState t = _lights;
        int count = System.Threading.Volatile.Read(ref t.Count);
        if ((uint)k >= (uint)count) return -1;
        int[] parts = System.Threading.Volatile.Read(ref t.Part);
        return (uint)k < (uint)parts.Length ? parts[k] : -1;
    }

    /// <summary>Light <paramref name="k"/>: which part carries it, its model-declared parameters, and its
    /// world placement. Colour, radius and multiplier come from the part's animated columns once an animation
    /// has written them and from the node's REST keys until then, so a guttering torch gutters and a light
    /// with no such controller costs exactly what it did.</summary>
    internal static bool Light(int k, out DbLight light)
    {
        light = default;
        LightTableState t = _lights;
        int count = System.Threading.Volatile.Read(ref t.Count);
        if ((uint)k >= (uint)count) return false;
        int[] parts = System.Threading.Volatile.Read(ref t.Part);
        LightDef?[] defs = System.Threading.Volatile.Read(ref t.Def);
        if ((uint)k >= (uint)parts.Length || (uint)k >= (uint)defs.Length) return false;
        int p = parts[k];
        if (!SceneDb.Parts.LiveAt(p)) return false;
        NodeDef? nd = NodeOf(p);
        if (nd == null) return false;
        Matrix4x4 w = SceneDb.PartWorld[p];
        int l = LitOf(p);
        bool tile = l >= 0;
        light = new DbLight
        {
            Part = p,
            Obj = SceneDb.PartObj[p],
            Position = new Vector3(w.M41, w.M42, w.M43),
            // R1-41 closed: the animated column when a controller has written it, else the tile record (the
            // area palette's colour) for a tile light, else this node's rest key.
            Colour = DbAnim.LitColour3(p, tile ? SceneDb.LitColour[l] : Rest3(nd, CtlColor, Vector3.One)),
            Radius = DbAnim.LitRadius1(p, tile ? SceneDb.LitRange[l] : Rest1(nd, CtlRadius, 1f)),
            Multiplier = DbAnim.LitMul1(p, tile ? SceneDb.LitMultiplier[l] : Rest1(nd, CtlMultiplier, 1f)),
            Def = defs[k],
            // NOT PartEnabled: a light part is no geometry, so the engine's own enable gate
            // (TreeSetGeometryFlags @0x43e620) turns it OFF -- and the engine's light walk never reads that
            // byte. Gating on it here would put out every object light in the area.
            Enabled = SceneDb.ObjVisible[SceneDb.PartObj[p].Index],
            Lit = tile ? l : -1,
            Static = tile ? TileLitStatic(l) : ObjLitStatic(p),
            Id = tile ? LitId(l) : (IntPtr)(p + 1),
        };
        Flicker(ref light, p);
        return true;
    }

    /// <summary>The identity a <see cref="SceneDb.Lights"/> record carries into the rig and the bake. Offset
    /// past the part-index space so a tile light and an object light can never collide on one id.</summary>
    internal static IntPtr LitId(int lit) => (IntPtr)(SceneDb.MaxParts + 1L + lit);

    /// <summary>One light straight off the <see cref="SceneDb.Lights"/> table -- the AUTHORITATIVE tile-light
    /// set. A tile's light node is not a part in most tile trees, so the part-registered enumeration saw only
    /// the handful that happened to have one (4 of 22 live); this is where the rest are, kept current by
    /// <c>Scene::SetTileLights</c> from the area palette.</summary>
    internal static bool LitLight(int lit, out DbLight light)
    {
        light = default;
        if (!SceneDb.Lights.LiveAt(lit)) return false;
        DbId obj = SceneDb.LitObj[lit];
        // The tile's own animations (Day/Night, AnimLoop) drive the light through its part, as they drive an
        // object light: the window lights are radius 0 until "Night" plays.
        int lp = SceneDb.LitPart[lit];
        if (lp >= 0 && !SceneDb.Parts.LiveAt(lp)) lp = -1;
        light = new DbLight
        {
            Part = lp,
            Obj = obj,
            Position = SceneDb.LitPos[lit],
            Colour = DbAnim.LitColour3(lp, SceneDb.LitColour[lit]),
            Radius = DbAnim.LitRadius1(lp, SceneDb.LitRange[lit]),
            Multiplier = DbAnim.LitMul1(lp, SceneDb.LitMultiplier[lit]),
            Def = null,
            // A tile light has no object to hide it; one that belongs to a placement follows that object.
            Enabled = !SceneDb.Objects.Valid(obj) || SceneDb.ObjVisible[obj.Index],
            Lit = lit,
            Static = TileLitStatic(lit),
            Id = LitId(lit),
        };
        Flicker(ref light, lp);
        return true;
    }

    /// <summary>The bake's static verdict for a <see cref="SceneDb.Lights"/> record: an actual tile light
    /// (<see cref="SceneDb.LitTile"/> non-null) respects <see cref="SceneDb.LitDynamic"/>; a static placeable's
    /// light (<see cref="SceneDb.LitTile"/> null) ignores Aurora MDL <c>isdynamic</c> (which defaults to true on
    /// almost all candles, sconces and lamps) and matches <see cref="ObjLitStatic"/> — stationary unless carried
    /// by a creature, driven by a multi-key light track, or still blending an animation in.</summary>
    private static bool TileLitStatic(int lit)
    {
        if (!SceneDb.LitTile[lit].IsNull)
        {
            if (SceneDb.LitDynamic[lit]) return false;
            int tlp = SceneDb.LitPart[lit];
            return tlp < 0 || !SceneDb.Parts.LiveAt(tlp) || !HasAnimatedLight(tlp) && DbAnim.Settled(SceneDb.PartObj[tlp]);
        }
        DbId obj = SceneDb.LitObj[lit];
        if (SceneDb.Objects.Valid(obj) && CarriedByDynamicOwner(obj)) return false;
        int lp = SceneDb.LitPart[lit];
        if (lp >= 0 && SceneDb.Parts.LiveAt(lp))
        {
            if (HasAnimatedLight(lp)) return false;
            obj = SceneDb.PartObj[lp];
            if (SceneDb.Objects.Valid(obj) && CarriedByDynamicOwner(obj)) return false;
        }
        if (SceneDb.Objects.Valid(obj) && !DbAnim.Settled(obj))
        {
            if (SceneDb.ObjScene[obj.Index].Value == FrameInputs.LightScene
                && SceneDb.ObjVisible[obj.Index]
                && !SceneDb.LitAmbientOnly[lit]
                && SceneDb.LitRange[lit] > 0f
                && SceneDb.LitRange[lit] < EngineLayout.DirectionalRange)
                LightmapBake.NoteUnsettled();
            return false;
        }
        return true;
    }

    /// <summary>Hops walked up <see cref="SceneDb.ObjAttachTo"/> to test creature ownership, matching the engine's chain bound.</summary>
    private const int MaxAttachHops = 8;
    private const int MaxAnimChain = 16;

    /// <summary>Per-model cache of animations that carry multi-key light tracks, split by animation name so
    /// dormant toggle animations (<c>on2off</c>, <c>off2on</c>, <c>activate</c>, <c>deactivate</c>, etc.) do not
    /// disqualify stationary lamps from static lightmap baking while idle.</summary>
    private sealed class AnimLitInfo
    {
        public readonly bool[] AnyKeyed;
        public readonly bool[]? DefaultKeyed;
        public readonly bool[]? UnnamedKeyed;
        public readonly (string Name, bool[] Nodes)[] Entries;

        public AnimLitInfo(bool[] anyKeyed, bool[]? defaultKeyed, bool[]? unnamedKeyed, (string Name, bool[] Nodes)[] entries)
        {
            AnyKeyed = anyKeyed;
            DefaultKeyed = defaultKeyed;
            UnnamedKeyed = unnamedKeyed;
            Entries = entries;
        }
    }

    private static readonly ConditionalWeakTable<ModelDef, AnimLitInfo> _animLitKeyed = new();

    /// <summary>True when <paramref name="p"/> is driven by a multi-key light track either already posed onto
    /// <see cref="SceneDb.PartLitAnim"/>, on its rest node, or on an actively playing (or default-idle)
    /// <see cref="AnimDef"/> in its model's supermodel chain (catching off-view looping animations before
    /// <c>DbAnim</c> first poses them without disqualifying lamps for dormant toggle animations).</summary>
    private static bool HasAnimatedLight(int p)
    {
        if (DbAnim.LitMoving(p)) return true;
        if ((uint)p >= (uint)SceneDb.MaxParts) return false;
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (m == null || (uint)node >= (uint)m.Nodes.Length) return false;
        AnimLitInfo info = _animLitKeyed.GetValue(m, ComputeAnimLitKeyed);
        if ((uint)node >= (uint)info.AnyKeyed.Length || !info.AnyKeyed[node]) return false;
        if (info.UnnamedKeyed != null && info.UnnamedKeyed[node]) return true;
        DbId obj = SceneDb.PartObj[p];
        if (!SceneDb.Objects.Valid(obj)) return false;
        string? curAnim = DbAnim.CurrentAnimation(obj);
        if (curAnim == null && info.DefaultKeyed != null && info.DefaultKeyed[node]) return true;
        foreach (var (name, nodes) in info.Entries)
        {
            if (!nodes[node]) continue;
            if ((curAnim != null && string.Equals(name, curAnim, StringComparison.OrdinalIgnoreCase))
                || DbAnim.GetAnimation(obj, name, out _, out _) != 0)
                return true;
        }
        return false;
    }

    private static AnimLitInfo ComputeAnimLitKeyed(ModelDef model)
    {
        int nodeCount = model.Nodes.Length;
        bool[] anyKeyed = new bool[nodeCount];
        if (nodeCount == 0) return new AnimLitInfo(anyKeyed, null, null, []);
        bool[]? defaultKeyed = null;
        bool[]? unnamedKeyed = null;
        var entries = new List<(string Name, bool[] Nodes)>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        ModelDef? cur = model;
        for (int hop = 0; hop < MaxAnimChain && cur != null; hop++, cur = cur.Super)
        {
            foreach (AnimDef anim in cur.Anims)
            {
                if (anim.Name.Length > 0 && !seen.Add(anim.Name)) continue;
                AnimNode[] anodes = anim.Nodes;
                bool any = false;
                for (int a = 0; a < anodes.Length && !any; a++)
                    any = HasMultiKeyLightTrack(anodes[a].Controllers);
                if (!any) continue;
                int[] map = ModelCache.Bind(model, anim).Node;
                bool[]? animNodes = null;
                for (int a = 0; a < map.Length && a < anodes.Length; a++)
                {
                    int mn = map[a];
                    if ((uint)mn >= (uint)nodeCount || !HasMultiKeyLightTrack(anodes[a].Controllers)) continue;
                    anyKeyed[mn] = true;
                    if (anim.Name.Length == 0)
                    {
                        unnamedKeyed ??= new bool[nodeCount];
                        unnamedKeyed[mn] = true;
                    }
                    else
                    {
                        animNodes ??= new bool[nodeCount];
                        animNodes[mn] = true;
                    }
                }
                if (animNodes != null)
                {
                    entries.Add((anim.Name, animNodes));
                    if (string.Equals(anim.Name, "default", StringComparison.OrdinalIgnoreCase))
                        defaultKeyed = animNodes;
                }
            }
        }
        return new AnimLitInfo(anyKeyed, defaultKeyed, unnamedKeyed, entries.ToArray());
    }

    private static bool HasMultiKeyLightTrack(ControllerTrack[] tracks)
    {
        foreach (ControllerTrack c in tracks)
            if (c.Times.Length > 1
                && (c.Type == CtlColor || c.Type == CtlRadius || c.Type == CtlMultiplier
                    || (c.Type == Ctl.Position && TrackVaries(c))))
                return true;
        return false;
    }

    /// <summary>True when a multi-key controller track actually changes value across its keyframes rather than
    /// repeating a constant rest value (common on exported tile and placeable <c>default</c> animations).</summary>
    private static bool TrackVaries(ControllerTrack c)
    {
        int cols = c.Columns, n = c.Times.Length;
        if (n <= 1 || cols <= 0) return false;
        int total = n * cols;
        ReadOnlySpan<float> values = c.Values;
        if (values.Length < total) return false;
        ReadOnlySpan<float> first = values[..cols];
        for (int off = cols; off < total; off += cols)
        {
            ReadOnlySpan<float> key = values.Slice(off, cols);
            for (int j = 0; j < cols; j++)
                if (MathF.Abs(key[j] - first[j]) > 1e-4f)
                    return true;
        }
        return false;
    }

    /// <summary>The bake's static verdict for an object light: any light present at the close that is not carried by
    /// a creature, VFX (<see cref="HitTest.ClassEffect"/>), or door (<see cref="HitTest.ClassDoor"/>) and that no
    /// multi-key light or varying position track drives, once its object's runs have settled -- a placeable's lamp
    /// included, Static flag or not.</summary>
    private static bool ObjLitStatic(int p)
    {
        DbId o = SceneDb.PartObj[p];
        if (!SceneDb.Objects.Valid(o) || CarriedByDynamicOwner(o) || HasAnimatedLight(p)) return false;
        if (!DbAnim.Settled(o))
        {
            NodeDef? nd = NodeOf(p);
            if (nd != null
                && SceneDb.ObjScene[o.Index].Value == FrameInputs.LightScene
                && SceneDb.ObjVisible[o.Index]
                && nd.Light is not { AmbientOnly: true })
            {
                float r = DbAnim.LitRadius1(p, Rest1(nd, CtlRadius, 1f));
                if (r > 0f && r < EngineLayout.DirectionalRange)
                    LightmapBake.NoteUnsettled();
            }
            return false;
        }
        return true;
    }

    /// <summary>True when <paramref name="o"/> or any attachment ancestor up to <see cref="MaxAttachHops"/> hops is a
    /// creature (<see cref="ObjFlag.Creature"/> / <see cref="SeamFlag.Character"/>), spell/duration VFX
    /// (<see cref="HitTest.ClassEffect"/> or NWN's <c>progfx.2da</c> Type-4 light model <c>fx_light_clr</c>, whose
    /// stock MDL carries <c>Classification == 0</c>), or door (<see cref="HitTest.ClassDoor"/>). Note:
    /// <see cref="HitTest.ClassCharacter"/> is intentionally NOT checked because ~93% of stock/custom NWN
    /// <c>plc_*</c> placeables carry MDL <c>classification character</c>.</summary>
    private static bool CarriedByDynamicOwner(DbId o)
    {
        const byte DynamicClasses = HitTest.ClassEffect | HitTest.ClassDoor;
        DbId cur = o;
        for (int hop = 0; hop <= MaxAttachHops && SceneDb.Objects.Valid(cur); hop++)
        {
            int i = cur.Index;
            ModelDef? m = SceneDb.ObjModel[i];
            if ((SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0
                || (SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Character) != 0
                || ((m?.Classification ?? SceneDb.HitObjClass[i]) & DynamicClasses) != 0
                || (m != null && string.Equals(m.Name, "fx_light_clr", StringComparison.OrdinalIgnoreCase)))
                return true;
            DbId next = SceneDb.ObjAttachTo[i];
            if (next.IsNull || next.Value == cur.Value) break;
            cur = next;
        }
        return false;
    }

    /// <summary>Is this light's record ambient-only? The <see cref="SceneDb.Lights"/> table states it; a
    /// part-registered light says so through its <c>LightDef</c>.</summary>
    internal static bool AmbientOnly(in DbLight l)
        => l.Lit >= 0 ? SceneDb.LitAmbientOnly[l.Lit] : l.Def is { AmbientOnly: true };

    /// <summary>Is this one of a tile model's own lights (its main lights, its night windows)? Those light
    /// their surroundings as a local ambient, never as a source: no direction, no shadow, no highlight.</summary>
    internal static bool TileLight(in DbLight l) => l.Lit >= 0 && !SceneDb.LitTile[l.Lit].IsNull;

    /// <summary>Lightweight emitter header read avoiding the 64-byte world matrix copy on the simulation walk.</summary>
    internal static bool EmitterHead(int k, out DbEmitterHead head)
    {
        head = default;
        EmitterTableState em = _emitters;
        if ((uint)k >= (uint)em.Count) return false;
        int p = em.Part[k];
        if (!SceneDb.Parts.LiveAt(p)) return false;
        DbId obj = SceneDb.PartObj[p];
        ref Matrix4x4 pw = ref SceneDb.PartWorld[p];
        head = new DbEmitterHead
        {
            Part = p,
            Obj = obj,
            Pos = new Vector3(pw.M41, pw.M42, pw.M43),
            Def = em.Def[k],
            Enabled = SceneDb.ObjVisible[obj.Index],
        };
        return true;
    }

    /// <summary>Emitter <paramref name="k"/>: its part, its model-declared parameters and its world placement.
    /// A CHUNK emitter spawns objects rather than particles, which is why its spawn goes back through the
    /// object seam (<see cref="ChunkSpawn"/>) instead of into the particle arrays.</summary>
    internal static bool Emitter(int k, out DbEmitter emitter)
    {
        emitter = default;
        EmitterTableState em = _emitters;
        if ((uint)k >= (uint)em.Count) return false;
        int p = em.Part[k];
        if (!SceneDb.Parts.LiveAt(p)) return false;
        Matrix4x4 w = SceneDb.PartWorld[p];
        emitter = new DbEmitter
        {
            Part = p,
            Obj = SceneDb.PartObj[p],
            World = w,
            Def = em.Def[k],
            // NOT PartEnabled, for the same reason as a light: an emitter part is no geometry, so the gate
            // turns it off and the engine's emitter walk does not care.
            Enabled = SceneDb.ObjVisible[SceneDb.PartObj[p].Index],
        };
        return true;
    }

    /// <summary>The light controller ids come from <see cref="Ctl"/>, the parser's own table, not a private
    /// copy. <c>ControllerTrack.Type</c> carries the BINARY FILE's numbering, which is not what the engine's
    /// ASCII parser registers the same controllers under (colour 100, radius 0x70, multiplier 0xa4 there) and
    /// cannot be derived from it. One table, so the two cannot drift.</summary>
    private const int CtlColor = Ctl.LightColor, CtlRadius = Ctl.LightRadius,
                      CtlMultiplier = Ctl.LightMultiplier;

    /// <summary>The light node's file fields: an object light's own <see cref="DbLight.Def"/>, else the node
    /// behind a tile light's part, else the tile light's record. Null when the light has none.</summary>
    internal static LightDef? LightDefOf(in DbLight l)
        => l.Def ?? (l.Part >= 0 ? NodeOf(l.Part)?.Light : null) ?? (l.Lit >= 0 ? SceneDb.LitDef[l.Lit] : null);

    private static NodeDef? NodeOf(int p)
    {
        ModelDef? m = SceneDb.PartModel[p];
        int n = SceneDb.PartNode[p];
        return m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n] : null;
    }

    private static float Rest1(NodeDef nd, int type, float def)
    {
        ControllerTrack? c = nd.Controller(type);
        return c != null && c.Values.Length > 0 ? c.Values[0] : def;
    }

    private static Vector3 Rest3(NodeDef nd, int type, Vector3 def)
    {
        ControllerTrack? c = nd.Controller(type);
        return c != null && c.Values.Length >= 3 ? new Vector3(c.Values[0], c.Values[1], c.Values[2]) : def;
    }

    /// <summary>A part was created: file it under whichever non-mesh kind it is. Called from the record feed's
    /// own fold, so the side tables move on the same edge the records do.</summary>
    internal static void PartCreated(int p)
    {
        NodeDef? nd = NodeOf(p);
        if (nd == null) return;
        // R1-22: idempotent. RegisterTileLight routes through here too, so a tile whose light the tiles
        // stream registers AND whose part the record fold creates would otherwise be two lights at one place
        // -- which reads as "that torch is twice as bright" and is the hardest kind of lighting bug to see.
        // CX-116: the KIND files it, not the presence of parsed light FIELDS. A light node whose file states
        // none still shades -- its colour, radius and multiplier are controllers, which is exactly
        // fx_placeable01's "auroralight01", the node every placeable lamp's colour goes through
        // (CNWCArea::AddPlaceableObjectLight -> Gob::ControlPartLightColor @0x4436d0, which is also what
        // Part::AsPartLight answers for). Requiring NodeDef.Light left every one of those dark.
        if (nd.Kind == NodeKind.Light)
        {
            LightTableState t = _lights;
            if ((uint)p < (uint)t.IndexPlus1.Length && t.IndexPlus1[p] != 0) return;
            if (t.Count >= t.Part.Length)
            {
                if (t.Part.Length >= MaxLights) { Spilled++; return; }
                int next = Math.Min(MaxLights, t.Part.Length * 2);
                var nextParts = new int[next];
                var nextDefs = new LightDef?[next];
                Array.Copy(t.Part, nextParts, t.Count);
                Array.Copy(t.Def, nextDefs, t.Count);
                System.Threading.Volatile.Write(ref t.Part, nextParts);
                System.Threading.Volatile.Write(ref t.Def, nextDefs);
            }
            if (nd.Light == null) _lightNoDef++;
            int idx = t.Count;
            t.Part[idx] = p;
            t.Def[idx] = nd.Light ?? DefaultLight;
            if ((uint)p < (uint)t.IndexPlus1.Length) t.IndexPlus1[p] = idx + 1;
            System.Threading.Volatile.Write(ref t.Count, idx + 1);
            _lightRev++;
        }
        else if (nd.Kind == NodeKind.Emitter)
        {
            if (nd.Emitter == null) { _emitNoDef++; return; }
            EmitterTableState em = _emitters;
            if ((uint)p < (uint)em.IndexPlus1.Length && em.IndexPlus1[p] != 0) return;
            if (em.Count >= em.Part.Length)
            {
                if (em.Part.Length >= MaxEmitters) { Spilled++; return; }
                int next = Math.Min(MaxEmitters, em.Part.Length * 2);
                var nextParts = new int[next];
                var nextDefs = new EmitterDef?[next];
                Array.Copy(em.Part, nextParts, em.Count);
                Array.Copy(em.Def, nextDefs, em.Count);
                em.Part = nextParts;
                em.Def = nextDefs;
            }
            int idx = em.Count++;
            em.Part[idx] = p;
            em.Def[idx] = nd.Emitter;
            if ((uint)p < (uint)em.IndexPlus1.Length) em.IndexPlus1[p] = idx + 1;
            _emitterRev++;
        }
    }

    /// <summary>A part died: drop it from whichever table holds it. Swap-with-last, so the tables stay dense
    /// and a walk of them is a walk of what is live.</summary>
    internal static void PartDestroyed(int p)
    {
        if ((uint)p >= SceneDb.MaxParts) return;
        LightTableState t = _lights;
        int lk = t.IndexPlus1[p] - 1;
        if (lk >= 0 && lk < t.Count && t.Part[lk] == p)
        {
            t.IndexPlus1[p] = 0;
            int last = t.Count - 1;
            if (lk != last)
            {
                int moved = t.Part[last];
                t.Part[lk] = moved;
                t.Def[lk] = t.Def[last];
                if ((uint)moved < (uint)t.IndexPlus1.Length) t.IndexPlus1[moved] = lk + 1;
            }
            t.Def[last] = null;
            System.Threading.Volatile.Write(ref t.Count, last);
            _lightRev++;
        }
        EmitterTableState em = _emitters;
        int ek = em.IndexPlus1[p] - 1;
        if (ek >= 0 && ek < em.Count && em.Part[ek] == p)
        {
            em.IndexPlus1[p] = 0;
            int last = --em.Count;
            if (ek != last)
            {
                int moved = em.Part[last];
                em.Part[ek] = moved;
                em.Def[ek] = em.Def[last];
                if ((uint)moved < (uint)em.IndexPlus1.Length) em.IndexPlus1[moved] = ek + 1;
            }
            em.Def[last] = null;
            _emitterRev++;
            // CX-120: the emitter's two pieces of per-part state -- its animated channel block and the
            // simulation's own slot (its particles AND its texture reference) -- are keyed by this index,
            // and the database will re-tenant it. Released on the edge, not by a stale sweep.
            DbEmitterChannels.Forget(p);
            EmitterSim.ForgetDbPart(p);
        }
    }

    /// <summary>Is part <paramref name="p"/> a LIGHT part, the way <c>Part::AsPartLight()</c> answers it --
    /// the node's kind, not this table's membership. The two differ: a part is filed here only when its node
    /// also carries parsed light FIELDS (<see cref="NodeDef.Light"/>), while the engine's cast succeeds for
    /// any light node, and <c>fx_placeable01</c>'s <c>auroralight01</c> is exactly such a node.</summary>
    internal static bool IsLight(int p) => NodeOf(p)?.Kind == NodeKind.Light;

    /// <summary>The <see cref="SceneDb.Lights"/> row part <paramref name="p"/> reads as a TILE light, or -1: a
    /// tileset's main lights take the area palette's colour, not their rest keys. The feed walks that table
    /// directly for tile lights, so a setter has to write there too.</summary>
    internal static int LitOf(int p)
    {
        int l = SceneDb.PartLit[p];
        return l >= 0 && SceneDb.Lights.LiveAt(l) && SceneDb.LitPart[l] == p && SceneDb.LitObj[l] == SceneDb.PartObj[p] ? l : -1;
    }

    /// <summary>A TILE light: link record <paramref name="lit"/> (-1 unlinks) and part both ways, and file the
    /// part, because the renderer must see ONE light list however a light arrived. Idempotent; the link is
    /// linked before the part is live, so a part the record fold files later reads its record too.</summary>
    internal static void RegisterTileLight(int part, int lit)
    {
        _lightRev++;
        SceneDb.PartLit[part] = lit;
        if (lit >= 0) SceneDb.LitPart[lit] = part;
        if (!SceneDb.Parts.LiveAt(part)) return;
        PartCreated(part);
        TileLights++;
    }

    /// <summary>Tile lights registered by the tiles stream this session.</summary>
    internal static int TileLights { get; private set; }

    private sealed class ChunkSeamState
    {
        public Func<DbId, string, Matrix4x4, DbId>? Spawn;
        public Action<DbId, DbId, float>? Init;
        public Action<DbId, Vector3, Quaternion, bool>? Place;
        public Action<DbId, DbId>? Scene;
        public Action<DbId>? Destroy;
        public int SpawnsRefused;
    }
    private static readonly ChunkSeamState _chunks = new();

    /// <summary>CHUNK emitters spawn OBJECTS, not particles (a shattering crate is gobs). SEAM: seam-obj owns
    /// object creation, so the emitter simulation asks for a spawn through this delegate rather than minting a
    /// record itself. Unset means a chunk emitter spawns nothing, which is counted below.</summary>
    internal static Func<DbId, string, Matrix4x4, DbId>? ChunkSpawn { get => _chunks.Spawn; set => _chunks.Spawn = value; }
    /// <summary>Initialize a chunk object on Fountain/Explosion birth (<c>ChunkyParticle::initialize</c>,
    /// Linux @0x5abed0, Windows RVA 0x663d0): attach to scene, apply channel-0 scale, and play <c>"impact"</c>.</summary>
    internal static Action<DbId, DbId, float>? ChunkInit { get => _chunks.Init; set => _chunks.Init = value; }
    /// <summary>A live chunk's per-frame placement: always sets position, and sets orientation only when
    /// <c>setRot</c> is true (<c>PartEmitter::RenderNothing</c>, Linux @0x5ad200, Windows RVA 0x64190).</summary>
    internal static Action<DbId, Vector3, Quaternion, bool>? ChunkPlace { get => _chunks.Place; set => _chunks.Place = value; }
    /// <summary>Put a chunk in <paramref name="scene"/>, or take it out with a null scene -- the engine's
    /// <c>AttachToScene</c> on a birth and <c>AttachToScene(0)</c> on a death (<c>chkParticleLife</c>,
    /// Linux @0x5b1b50, Windows RVA 0x65f10), which pools the gob rather than freeing it.</summary>
    internal static Action<DbId, DbId>? ChunkScene { get => _chunks.Scene; set => _chunks.Scene = value; }
    /// <summary>Free a pooled chunk whose particle record is going away (the engine's <c>~ChunkyParticle</c>).</summary>
    internal static Action<DbId>? ChunkDestroy { get => _chunks.Destroy; set => _chunks.Destroy = value; }
    /// <summary>Chunk spawns asked for with no spawner registered.</summary>
    internal static int ChunkSpawnsRefused { get => _chunks.SpawnsRefused; private set => _chunks.SpawnsRefused = value; }

    /// <summary>Spawn one chunk object of <paramref name="model"/> at <paramref name="world"/> in
    /// <paramref name="scene"/>; null when nothing can spawn it.</summary>
    internal static DbId SpawnChunk(DbId scene, string model, in Matrix4x4 world)
    {
        if (_chunks.Spawn == null) { _chunks.SpawnsRefused++; return default; }
        return _chunks.Spawn(scene, model, world);
    }

    /// <summary>Initialize a newly born or recycled chunk object in <paramref name="scene"/> with
    /// <paramref name="scale"/>; falls back to scene attach when no initializer is registered.</summary>
    internal static void InitChunk(DbId id, DbId scene, float scale)
    {
        if (_chunks.Init != null) { _chunks.Init(id, scene, scale); return; }
        _chunks.Scene?.Invoke(id, scene);
    }

    /// <summary>Is this part a BEAM (the mesh's <c>beaming</c> keyword)? The engine answered it by looking in
    /// draw bucket 15, which is a per-frame classification; the model says so once.</summary>
    internal static bool IsBeam(int p)
    {
        int r = SceneDb.PartRecipe[p];
        return r >= 0 && (DrawRecipe.Flags(r) & RecipeFlag.Beaming) != 0;
    }

    /// <summary>The lightmap bake's instance key, keyed on CONTENT rather than an address pair: two instances
    /// of one mesh at one placement share a bake across areas and across sessions, where a <c>(vao, item)</c>
    /// pair is invalidated by an area change. The placement is rounded to the record's own move step so a
    /// matrix rebuilt from a quaternion does not key as a different placement.</summary>
    internal static ulong LightmapKey(int p)
    {
        int r = SceneDb.PartRecipe[p];
        MeshDef? mesh = r >= 0 ? DrawRecipe.Mesh(r) : null;
        if (mesh == null) return 0;
        ModelDef? m = SceneDb.PartModel[p];
        ulong h = m != null ? m.ContentHash : 0;
        h = Mix(h, (ulong)(uint)SceneDb.PartNode[p]);
        Matrix4x4 w = SceneDb.PartWorld[p];
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M11);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M12);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M13);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M21);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M22);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M23);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M31);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M32);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M33);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M41);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M42);
        h = RustHost.P18DbSceneInputsQuantiseMix(h, w.M43);
        return h;
    }

    private static ulong Mix(ulong h, ulong v)
    {
        h ^= v + 0x9E3779B97F4A7C15UL + (h << 6) + (h >> 2);
        return h;
    }

    /// <summary>Forget everything (a session edge or a self-check).</summary>
    internal static void Reset()
    {
        LightTableState t = _lights;
        for (int k = 0; k < t.Count; k++)
        {
            int lp = t.Part[k];
            if ((uint)lp < (uint)t.IndexPlus1.Length) t.IndexPlus1[lp] = 0;
            t.Def[k] = null;
        }
        EmitterTableState em = _emitters;
        int emitN = em.Count;
        for (int k = 0; k < emitN; k++)
        {
            int ep = em.Part[k];
            if ((uint)ep < (uint)em.IndexPlus1.Length) em.IndexPlus1[ep] = 0;
        }
        em.Count = 0;
        _emitterRev++;
        // Release per-part emitter state after latching Count to 0 so re-entrant PartDestroyed calls from
        // chunk cleanup do not re-walk or mutate a shrinking array mid-loop.
        for (int k = 0; k < emitN; k++)
        {
            int part = em.Part[k];
            em.Def[k] = null;
            EmitterSim.ForgetDbPart(part);
        }
        DbEmitterChannels.ForgetAll();
        System.Threading.Volatile.Write(ref t.Count, 0);
        _lightRev++;
        Spilled = 0; TileLights = 0; ChunkSpawnsRefused = 0;
    }

    internal static string Stats()
        => $"dbinputs: lights {LightCount} (tile {TileLights}, nodef {_lightNoDef}) emitters {_emitters.Count} (nodef {_emitNoDef})"
         + (Spilled > 0 ? $" SPILLED {Spilled}" : "")
         + (ChunkSpawnsRefused > 0 ? $" CHUNK SPAWNS REFUSED {ChunkSpawnsRefused}" : "");
}

/// <summary>One light the renderer's light registry takes in DB mode: where it is, what it is, and whose.</summary>
internal struct DbLight
{
    internal int Part;
    internal DbId Obj;
    internal Vector3 Position, Colour;
    internal float Radius, Multiplier;
    internal LightDef? Def;
    internal bool Enabled;
    /// <summary>The <see cref="SceneDb.Lights"/> record behind this light, -1 for one that has only a part.
    /// The tile walk dedupes on it: a tile light whose node also became a part is in BOTH enumerations, and
    /// counting it twice is a torch at double brightness -- the hardest lighting bug there is to see.</summary>
    internal int Lit;
    /// <summary>Is this light part of the area's STATIC set -- the one the lightmap bakes? An actual tile light
    /// checks <c>!LitDynamic</c>; a static placeable or object light is static unless carried by a creature,
    /// driven by a multi-key light track, or still blending an animation in.</summary>
    internal bool Static;
    /// <summary>A stable identity for the bake and the flicker table: the Lit record for a tile light, the
    /// part index for an object light. Never dereferenced -- stored and compared -- and unlike the engine's
    /// <c>PartLight*</c> it is not recycled by an allocator.</summary>
    internal IntPtr Id;
}

/// <summary>Lightweight emitter descriptor avoiding copying the 64-byte world transform on hot walks.</summary>
internal struct DbEmitterHead
{
    internal int Part;
    internal DbId Obj;
    internal Vector3 Pos;
    internal EmitterDef? Def;
    internal bool Enabled;
}

/// <summary>One emitter the particle simulation takes in DB mode.</summary>
internal struct DbEmitter
{
    internal int Part;
    internal DbId Obj;
    internal Matrix4x4 World;
    internal EmitterDef? Def;
    internal bool Enabled;
}
