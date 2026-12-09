// Snow you stand in: lying snow with real depth, drawn as a layer of its own over the walkable ground, carved by the
// footprint field, and ploughed into furrows by wading bodies. Reaches CX through cx.weather, cx.snow and cx.pass.
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.PluginSdk;

namespace CX.Plugins.Snow;

internal static unsafe class Plugin
{
    /// <summary>The pass's vec4 uniforms, in the order handed to cx.pass.</summary>
    private static readonly string[] Uniforms = ["uSnowGrid", "uSnowHole", "uSnowRing", "uSnowGroundXf", "uSnowDepthP", "uSnowRim"];
    private const int UGrid = 0, UHole = 1, URing = 2, UGroundXf = 3, UDepthP = 4, URim = 5;
    /// <summary>The server-slot dropdown: Off, then NWScript's SetShaderUniformInt slots 1..16.</summary>
    internal const int SlotCount = 16, DefaultSlot = 5;

    private sealed class SnowState
    {
        public CxWeatherService* Wx;
        public CxSnowService* Sn;
        public CxPassService* Ps;
        public int StandIn = -1, StandDepth = -1, BuildSec = -1, Slot = -1;
        public int Pass = -1;
        public bool Said;
        public readonly Layer.FillState Fill = new();
        public readonly Ground.GroundState Ground = new();
        public readonly Wade.StrideState Strides = new();
        /// <summary>The stride being ploughed: its clock and focus, for the press callback.</summary>
        public float PressNow;
        public Vector2 PressFocus;
    }

    private static readonly SnowState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Wx = Cx.Service<CxWeatherService>("cx.weather", 1);
        _s.Sn = Cx.Service<CxSnowService>("cx.snow", 1);
        _s.Ps = Cx.Service<CxPassService>("cx.pass", 1);
        if (_s.Wx == null || _s.Sn == null || _s.Ps == null) { Cx.Log("this CX lacks cx.weather, cx.snow or cx.pass -- not loaded"); return 1; }
        DeclareKnobs();
        if (Cx.On("cx.weather.surface", CxAbi.After, &OnSurface) < 0 || Cx.On("cx.weather.edge", CxAbi.After, &OnEdge) < 0
            || Cx.On("cx.snow.stride", CxAbi.After, &OnStride) < 0)
        { Cx.Log("the weather points refused a callback -- not loaded"); return 1; }
        _s.Sn->Provide(self, &DepthAt, null);
        _s.Pass = DeclarePass(self);
        if (_s.Pass < 0) { Cx.Log($"cx.pass refused the layer ({_s.Pass}) -- not loaded"); return 1; }
        Cx.Command("snow", "Says how deep the snow you stand in lies, and what the server holds.", &OnStats);
        Cx.Command("snowcheck", "Runs the snow layer's own checks.", &OnCheck);
        Cx.Log("loaded");
        return 0;
    }

    private static void DeclareKnobs()
    {
        _s.StandIn = Cx.Toggle("standin", "Snow you stand in", true,
            "Lying snow has real depth: feet sink into it, prints and paths are dug through it, and it piles up beside them. "
            + "It thins out toward walls, water and shelter. Off, snow is a coating on the ground.", CxAbi.TierAdvanced);
        _s.StandDepth = Cx.Slider("depth", "Snow depth you stand in (cm)", 0f, Layer.MaxDepthCm, 1f, 15f,
            "How deep the snow lies once it has settled; it builds up to this as it falls. Small props and the foot of a wall "
            + "go under it at the same depth.", CxAbi.TierAdvanced);
        _s.BuildSec = Cx.Slider("buildtime", "Snow depth build-up time (s)", 60f, 7200f, 60f, 1200f,
            "Seconds of full snowfall for the snow to reach its settled depth. Snow already falling when you enter an area "
            + "is there at full depth.", CxAbi.TierAdvanced);
        var values = new int[SlotCount + 1];
        var labels = new string[SlotCount + 1];
        labels[0] = "Off";
        for (int i = 1; i <= SlotCount; i++) { values[i] = i; labels[i] = i.ToString(System.Globalization.CultureInfo.InvariantCulture); }
        _s.Slot = Cx.Choice("slot", "Server snow depth slot", values, labels, DefaultSlot,
            "The SetShaderUniformInt slot this server sends the area's snow depth on, in cm; remembered per server. Off keeps "
            + "the depth local. A server may hold it with cx_policy; the depth rows above then stand aside.",
            CxAbi.TierUser | CxAbi.PerServer | CxAbi.ServerHold);
    }

    /// <summary>The layer's pass at after.deferred_lights: the GLSL with its snow_* includes spliced, the ground map's
    /// sampler and the uniforms the rings set.</summary>
    private static int DeclarePass(int self)
    {
        byte* name = Utf8("snowlayer"), point = Utf8(CxPassAbi.AfterDeferredLights);
        byte* vs = Utf8(Glsl.Stage("snow_vs.glsl")), fs = Utf8(Glsl.Stage("snow_fs.glsl")), sampler = Utf8("uSnowGround");
        byte** names = (byte**)NativeMemory.Alloc((nuint)(Uniforms.Length * sizeof(byte*)));
        for (int i = 0; i < Uniforms.Length; i++) names[i] = Utf8(Uniforms[i]);
        var d = new CxPassDesc
        {
            Size = (uint)sizeof(CxPassDesc), Name = name, Point = point, Vs = vs, Fs = fs, Inputs = CxPassAbi.Lit,
            ImageSampler = sampler, Uniforms = names, UniformCount = Uniforms.Length, Record = &OnRecord, User = null,
        };
        return _s.Ps->Declare(self, &d);
    }

    /// <summary>A NUL-terminated UTF-8 copy kept for the process: only for strings handed over at init.</summary>
    private static byte* Utf8(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s + "\0");
        byte* p = (byte*)NativeMemory.Alloc((nuint)b.Length);
        b.CopyTo(new Span<byte>(p, b.Length));
        return p;
    }

    /// <summary>The server's depth here, cm, capped at <see cref="Layer.MaxDepthCm"/>; -1 when the slot is off or the
    /// table is not resolved.</summary>
    private static float ServerDepthCm()
    {
        int slot = Cx.GetInt(_s.Slot), cm = 0;
        return slot > 0 && _s.Wx->ScriptableInt(slot, &cm) != 0 ? Math.Clamp(cm, 0, (int)Layer.MaxDepthCm) : -1f;
    }

    /// <summary>The depth the layer draws at now, under <paramref name="shown"/> cover (the cover times its knob).</summary>
    private static float DepthNow(float shown, float strength)
        => Layer.Depth(_s.Fill, Cx.GetBool(_s.StandIn), ServerDepthCm(), shown, Cx.GetFloat(_s.StandDepth), strength);

    private static CxWeatherState Weather()
    {
        CxWeatherState w;
        _s.Wx->State(&w);
        return w;
    }

    /// <summary>Hands the depth and the grass it buries to cx.snow, for the grass and anyone else reading them.</summary>
    private static void Publish(float depth)
    {
        _s.Sn->SetDepth(depth);
        _s.Sn->SetGrassBuried(Layer.GrassBuried(depth));
    }

    /// <summary>cx.weather.surface: the layer builds, melts and follows the server with the cover, once a frame.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnSurface(void* user, void* ctx)
    {
        var c = (CxWeatherSurfaceCtx*)ctx;
        long now = Stopwatch.GetTimestamp();
        if ((c->Flags & CxWeatherAbi.SurfaceCleared) != 0) { Layer.Clear(_s.Fill, now); Publish(0f); return CxAbi.Continue; }
        Layer.Accumulate(_s.Fill, c->Dt, (c->Flags & CxWeatherAbi.SurfaceSnowing) != 0, c->Density, c->MeltPerSec,
                         (c->Flags & CxWeatherAbi.SurfaceSettled) != 0, Cx.GetFloat(_s.BuildSec));
        // a server that keeps the snow depth keeps the ground white while it says snow lies, snowing or not
        float cm = ServerDepthCm();
        if (cm >= 0f)
        {
            Layer.FollowServer(_s.Fill, c->Dt, cm, now);
            c->Snow = MathF.Max(c->Snow, Math.Clamp(cm / Layer.ServerCoverFullCm, 0f, 1f));
        }
        CxWeatherState w = Weather();
        Publish(DepthNow(c->Snow * w.SnowStrength, w.SnowStrength));
        return CxAbi.Continue;
    }

    /// <summary>cx.weather.edge: an area edge clears the layer; an arrival starts the server depth's snap window.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnEdge(void* user, void* ctx)
    {
        long now = Stopwatch.GetTimestamp();
        if (((CxWeatherEdgeCtx*)ctx)->What == CxWeatherAbi.EdgeCleared) { Layer.Clear(_s.Fill, now); Publish(0f); }
        else _s.Fill.SnapTicks = now;
        return CxAbi.Continue;
    }

    /// <summary>cx.snow.stride: a furrow from the creature's last footfall to this one, while the snow is deep enough to
    /// wade and the footfall is in the footprint field's range.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnStride(void* user, void* ctx)
    {
        var c = (CxSnowStrideCtx*)ctx;
        var body = new Vector2(c->X, c->Y);
        if (!Wade.Step(_s.Strides, c->Id, body, c->Now, c->Open != 0, out Vector2 from) || c->Printable == 0) return CxAbi.Continue;
        float depth = Wade.DepthIn(_s.Sn->Depth());
        if (depth <= 0f) return CxAbi.Continue;
        float half = Wade.HalfWidth(c->Wide, c->Span);
        _s.PressNow = c->Now;
        _s.PressFocus = new Vector2(c->FocusX, c->FocusY);
        Wade.Furrow(from, body, half, depth, c->TexelsPerM, &PressLive);
        _s.Sn->TrackBounds(from.X, from.Y, body.X, body.Y, half + Wade.BoundsPadM, c->Now);
        return CxAbi.Continue;
    }

    private static void PressLive(int gx, int gy, float d) => _s.Sn->TrackPress(gx, gy, d, _s.PressNow, _s.PressFocus.X, _s.PressFocus.Y);

    /// <summary>cx.snow depth_at: the layer's depth over a world point, by the ground map's share there.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float DepthAt(void* user, float x, float y)
    {
        Ground.GroundState g = _s.Ground;
        if (g.W == 0 || g.Scene != _s.Sn->GroundScene()) return 0f;
        return _s.Sn->Depth() * Layer.ShareAt(g.Map, g.W, g.H, g.OriginX, g.OriginY, x, y);
    }

    /// <summary>cx.pass record: the ground map when it changed, then the three rings, finest first. Render thread; the
    /// ground raster allocates only on the frame the walkmesh settles.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnRecord(void* user, CxPassRec* rec)
    {
        if (!Cx.GetBool(_s.StandIn)) return;
        Ground.GroundState g = _s.Ground;
        Ground.Tick(g, _s.Sn);
        CxWeatherState w = Weather();
        float depth = DepthNow(w.Snow, w.SnowStrength);
        if (depth < Layer.MinLayerM || g.W == 0 || g.Scene != _s.Sn->GroundScene() || (w.Flags & CxWeatherAbi.Interior) != 0) return;
        CxPassService* ps = _s.Ps;
        fixed (GroundTexel* map = g.Map) ps->Image(_s.Pass, g.W, g.H, CxPassAbi.Rg32F, map, g.Gen);
        Vector2 focus;
        _s.Sn->Focus((float*)&focus);
        ps->Set(rec, UGroundXf, g.OriginX, g.OriginY, Layer.GroundTexelsPerM, 1f);
        ps->Set(rec, UDepthP, depth, Layer.CarveShare, Layer.RimShare, Layer.MinLayerM);
        ps->Set(rec, URim, Layer.RimM, Layer.BankM, 0f, 0f);
        for (int ring = 0; ring < Layer.Rings; ring++)
        {
            (Vector4 grid, Vector4 hole) = Layer.Ring(focus, ring);
            int next = Math.Min(ring + 1, Layer.Rings - 1);
            ps->Set(rec, UGrid, grid.X, grid.Y, grid.Z, grid.W);
            ps->Set(rec, UHole, hole.X, hole.Y, hole.Z, hole.W);
            ps->Set(rec, URing, Layer.Carves(ring) ? 1f : 0f, Layer.CellOf(next), Layer.Carves(next) ? 1f : 0f, 0f);
            if (ps->Draw(rec, Layer.RingVertices(ring)) < 0) return;
        }
        if (!_s.Said) SayLive(depth);
    }

    /// <summary>The live line, once a session.</summary>
    private static void SayLive(float depth)
    {
        _s.Said = true;
        Ground.GroundState g = _s.Ground;
        Cx.Log($"LIVE -- {Layer.InnerCells}x{Layer.InnerCells} cells at {Layer.InnerCell * 100f:F0} cm and {Layer.MidCells}x{Layer.MidCells} "
             + $"at {Layer.MidCell * 100f:F0} cm carved by the prints, {Layer.OuterCells}x{Layer.OuterCells} at {Layer.OuterCell * 100f:F0} cm "
             + $"beyond, over a {g.W}x{g.H} ground map; depth {depth * 100f:F0} cm of {Cx.GetFloat(_s.StandDepth):F0}");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnStats(void* user, byte* args, byte* reply, int cap) => Cx.Reply(reply, cap, Stats());

    /// <summary>The layer, its ground map, and what the server holds: its slot, the raw value there and the depth drawn
    /// from it, so a stale value shows.</summary>
    private static string Stats()
    {
        Ground.GroundState g = _s.Ground;
        CxWeatherState w = Weather();
        float depth = DepthNow(w.Snow, w.SnowStrength);
        string layer = !Cx.GetBool(_s.StandIn) ? "snow layer off" : g.W == 0 ? "snow layer: no ground map"
            : $"snow layer {(depth >= Layer.MinLayerM ? $"{depth * 100f:F0} cm" : "idle")} over a {g.W}x{g.H} ground map ({g.Snowable} texels hold snow)";
        int slot = Cx.GetInt(_s.Slot), cm = 0;
        string server = slot <= 0 ? "server depth: off (local snow)"
            : $"server slot {slot} = {(_s.Wx->ScriptableInt(slot, &cm) != 0 ? $"{cm} cm" : "unresolved")}, drawn {_s.Fill.ServerM * 100f:F1} cm, "
              + $"{(Stopwatch.GetTimestamp() - _s.Fill.SnapTicks) / (float)Stopwatch.Frequency:F0} s since arrival";
        return $"{layer}; {server}";
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap) => Cx.Reply(reply, cap, Checks.Run());
}
