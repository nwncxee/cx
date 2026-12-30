using System;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The CX sky engine's C# side: the <c>sky</c> group (<c>sky.engine</c> and <c>/sky</c>), the server's <c>sky.*</c>
/// policy lines, <c>cx_cap_sky</c>, and the CxSky block each frame. Every decision is Rust's
/// (<c>cx_core::alloy::sky::SkySession</c>): the lines, which of them win, whether the engine draws, the block's
/// contents. The dome itself is <see cref="SkyStage.EngineProgram"/>. Rules: <c>docs/adr/0068-the-sky-engine-is-one-rust-session.md</c>.
/// </summary>
internal static unsafe class SkyEngine
{
    internal static readonly KnobGroup G;
    /// <summary><c>auto</c> draws the engine while a server drives it (<c>sky.driver=server</c>); <c>on</c> always;
    /// <c>off</c> never. Not a knob a server may hold: the server's switch is <c>sky.driver</c>.</summary>
    internal static readonly Knob<string> Engine;
    /// <summary>How finely the engine's clouds are drawn; photo mode draws them at <c>high</c> at least.</summary>
    internal static readonly Knob<string> Clouds;

    /// <summary>The group's name and the policy prefix it owns, built so the knob-refs gate reads the policy
    /// namespace apart from the knob.</summary>
    private const string Group = "sky";
    internal const string PolicyPrefix = Group + ".";

    /// <summary>The CxSky block, <c>vec4 cxSkyV[]</c>, at <see cref="UboSlots.Sky"/>. The self-check holds Rust's
    /// count and the GLSL's to it.</summary>
    internal const int BlockFloats = 2864, BlockBytes = BlockFloats * sizeof(float);

    /// <summary>The <c>capability</c> name: <c>cx_cap_sky</c>.</summary>
    internal const string CapName = Group;
    internal const int CapVersion = 2;

    private static readonly string[] Modes = ["auto", "on", "off"];
    private static readonly string[] CloudLevels = ["low", "normal", "high", "photo"];

    private sealed class SkyEngineState
    {
        /// <summary>The block, packed in place each frame: the per-frame upload allocates nothing.</summary>
        public readonly float[] Block = new float[BlockFloats];
        public bool Registered;
        /// <summary>Did the engine draw the frame before? The edge is what retires its images.</summary>
        public bool WasOn;
        public ExtenderLog? Log;
        /// <summary>The content edge the looks were read against (<see cref="SyncLooks"/>); MinValue reads them again.</summary>
        public long LooksEdge = long.MinValue;
    }

    /// <summary>The looks' file: <c>cx_skylooks.2da</c>, the one Rust's <c>LOOKS_RESREF</c> names.</summary>
    internal const string LooksResRef = "cx_skylooks";

    private static readonly SkyEngineState _s = new();

    /// <summary>Monotonic seconds: the clock every sky fade and the weather's drift run on.</summary>
    internal static double NowSec => Stopwatch.GetTimestamp() / (double)Stopwatch.Frequency;

    static SkyEngine()
    {
        G = KnobGroup.Declare(Group, "Graphics", "Lighting", order: 626, title: "Sky engine", alloyOnly: true);
        Engine = G.Dropdown("engine", "Sky engine", Modes, "auto", tier: Tier.ChatOnly,
                            help: "The CX sky engine (atmosphere, volumetric clouds, weather). auto draws it while the server "
                                + "drives the sky; on always; off keeps the area's own sky.",
                            changed: PushMode);
        Clouds = G.Dropdown("clouds", "Sky engine clouds", CloudLevels, "normal", tier: Tier.ChatOnly,
                            help: "How finely the CX sky draws its clouds. low costs least; high and photo light them more "
                                + "finely and cost two to four times as much. Photo mode always uses high or better.",
                            changed: PushClouds);
        G.Status = Status;
        G.Extra = Line;
        PushMode();
        PushClouds();
    }

    private static void PushClouds()
    {
        if (Clouds is { } c) RustHost.cxrs_sky_set_clouds((byte)Math.Max(Array.IndexOf(CloudLevels, c.V), 0));
    }

    /// <summary>Hand the switch to Rust: the index of <see cref="Engine"/>'s value in <see cref="Modes"/>.</summary>
    private static void PushMode()
    {
        // the group may load a saved value before the field is assigned; the constructor pushes once after it
        if (Engine is { } e) RustHost.cxrs_sky_set_mode((byte)ModeOf(e.V));
    }

    internal static int ModeOf(string v)
    {
        int i = Array.IndexOf(Modes, v);
        return i < 0 ? 0 : i;
    }

    /// <summary>Does the engine draw the sky this frame? The switch, the server's driver and the failure latch,
    /// together, in Rust. Hot: once per staged sky; allocates nothing.</summary>
    internal static bool On => RustHost.cxrs_sky_engine_on() != 0;

    /// <summary>Read <c>cx_skylooks.2da</c> again when the resource set has changed (a module entered or left, an NWSync
    /// manifest swapped): the file the game's resource order puts first replaces CX's looks whole, and with none CX's
    /// own come back. Rust parses it and resolves a drawn look again. Game thread; a long compare on a steady frame.
    /// While the engine's resource tables cannot be reached yet, nothing is latched and the next call tries again.</summary>
    internal static void SyncLooks() => SyncLooks(_s.Log);

    /// <summary><see cref="SyncLooks()"/>, saying what came of a read to <paramref name="log"/> (null: to nobody, as the
    /// self-check reads its stand-in files).</summary>
    private static void SyncLooks(ExtenderLog? log)
    {
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge == _s.LooksEdge) return;
        byte[]? raw = TexRegistry.ReadResourceBytes(LooksResRef, ResTypes.TwoDa, out string? why);
        if (raw == null && why != null && TexRegistry.ResourceStandIn == null && !ResLocate.Ready) return;
        _s.LooksEdge = edge;
        LoadLooks(raw, why, log);
    }

    /// <summary>Hand one read of the file to Rust and say what came of it: one <c>SkyEngine: looks</c> line, then each
    /// refusal. <paramref name="raw"/> null with <paramref name="why"/> null is no file; with a reason, a file that would
    /// not read, which leaves only <c>default</c>.</summary>
    private static void LoadLooks(byte[]? raw, string? why, ExtenderLog? log)
    {
        bool found = raw != null || why != null;
        byte[] bytes = raw ?? [];
        fixed (byte* p = bytes) RustHost.cxrs_sky_load_looks(p, (nuint)bytes.Length, found ? (byte)1 : (byte)0);
        if (log == null) return;
        if (raw == null && why != null) log.Info($"SkyEngine: {LooksResRef}.2da would not read ({why}): only the default look draws");
        string[] report = LooksReport().Split('\n', StringSplitOptions.RemoveEmptyEntries);
        for (int i = 0; i < report.Length; i++)
            log.Info(ExtenderLog.SanitizeLine(i == 0 ? "SkyEngine: looks " + report[i] : "SkyEngine: looks refused: " + report[i]));
    }

    /// <summary>Where the looks came from and how many rows were refused, then each refusal, from Rust.</summary>
    internal static string LooksReport()
    {
        int need = (int)RustHost.cxrs_sky_looks_report(null, 0);
        byte[] buf = new byte[need];
        int wrote;
        fixed (byte* p = buf) wrote = (int)RustHost.cxrs_sky_looks_report(p, (nuint)buf.Length);
        return Encoding.UTF8.GetString(buf, 0, Math.Min(wrote, buf.Length));
    }

    /// <summary>The frame's edge: the engine went from drawing to not drawing, so its images go back.</summary>
    internal static bool Edge(bool on, out bool wentOff)
    {
        wentOff = _s.WasOn && !on;
        bool moved = _s.WasOn != on;
        _s.WasOn = on;
        return moved;
    }

    /// <summary>The engine's program would not build: the old sky draws for the rest of the session (a new device or a
    /// new module lifts it). Said by the caller.</summary>
    internal static void Latch() => RustHost.cxrs_sky_set_failed(1);

    /// <summary>Module change: the engine is built again from the new module's chain, so a latch taken against the old one goes.</summary>
    internal static void Unlatch() => RustHost.cxrs_sky_set_failed(0);

    internal static bool Failed => RustHost.cxrs_sky_failed() != 0;

    /// <summary>Device loss: a latch taken against the old device is not evidence about the new one.</summary>
    internal static void DeviceLost()
    {
        RustHost.cxrs_sky_set_failed(0);
        _s.WasOn = false;
    }

    /// <summary>The block for this frame, packed in place; null when Rust refused (never, with this length).</summary>
    internal static float[]? Pack()
    {
        float[] b = _s.Block;
        fixed (float* p = b)
            return RustHost.cxrs_sky_pack(NowSec, p, (nuint)b.Length) != 0 ? b : null;
    }

    /// <summary>Policy and the capability, once: from the sky pass's attach.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _s.Log = log;
        if (_s.Registered) return;
        _s.Registered = true;
        Capabilities.Register(CapName, CapVersion, static () => AlloyGate.Capable && !AlloyGate.OptedOut && ScreenOwner.Owned && !Failed);
        ServerPolicy.Handle(PolicyPrefix, SetLine, Release, Report);
        ServerPolicy.Quiet(PolicyPrefix);
        ServerPolicy.OnClear(RustHost.cxrs_sky_clear);
        log.Info("SkyEngine: armed -- sky.* policy lines, cx_cap_sky, /sky");
    }

    /// <summary>One server line, the prefix stripped by <see cref="ServerPolicy"/>. A refusal goes to
    /// <c>/policy</c> through <see cref="PolicyRefusals"/>, never to the log: a weather script may send a line a minute.</summary>
    internal static bool SetLine(string rest, string value)
    {
        // the channel matches prefixes ignoring case; Rust's keys are lowercase, as /sky's arguments arrive
        string key = (PolicyPrefix + rest).ToLowerInvariant();
        SyncLooks();
        string? why = Apply(key, value, local: false);
        if (why == null)
        {
            Answer();
            return true;
        }
        PolicyRefusals.Add(RefusalKind.Property, key, value, why);
        return false;
    }

    /// <summary>The device properties a <c>sky.report</c> is answered with. The question's own number goes last, so a
    /// server that sees it has the rest.</summary>
    internal const string StateProperty = "cx_sky_state", RefusedProperty = "cx_sky_refused", HeldProperty = "cx_sky_held",
                          ReportProperty = "cx_sky_report";

    /// <summary>Answer the server's last <c>sky.report</c>, if it has asked. Cold: after a policy line.</summary>
    private static void Answer()
    {
        RustSkyReport r;
        if (RustHost.cxrs_sky_report(&r) == 0) return;
        Capabilities.Tell(StateProperty, r.State);
        Capabilities.Tell(RefusedProperty, r.Refused);
        Capabilities.Tell(HeldProperty, r.Held);
        Capabilities.Tell(ReportProperty, r.Asked);
    }

    /// <summary>What the last drawn sky does to the world: light for the area's ambient, and how far one sees in its bank of
    /// fog (0: none). Nothing before the engine has taken the sky over. Game thread, once per fold; allocates nothing.</summary>
    internal static void World(out System.Numerics.Vector3 light, out float see)
    {
        light = default;
        see = 0f;
        if (!SkyStage.EngineDraws) return;
        RustSkyWorld w;
        RustHost.cxrs_sky_world(&w);
        light = w.Light;
        see = w.See;
    }

    /// <summary>The bank over an area's fog: the range closed in, never opened.</summary>
    internal static void CloseFog(float see, ref FrameHoist.ViewFog fog)
    {
        float* f = stackalloc float[3] { fog.Start, fog.End, fog.Amount };
        RustHost.cxrs_sky_close_fog(see, f);
        fog.Start = f[0]; fog.End = f[1]; fog.Amount = f[2];
    }

    internal static void Release(string prefix)
    {
        byte[] p = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* pp = p) RustHost.cxrs_sky_release(pp, (nuint)p.Length);
    }

    private static string Report() => "sky: " + Status();

    /// <summary>One line to Rust: null when taken, else the reason. Cold: a policy message or a chat line.</summary>
    internal static string? Apply(string key, string value, bool local)
    {
        byte[] k = Encoding.UTF8.GetBytes(key), v = Encoding.UTF8.GetBytes(value);
        byte* err = stackalloc byte[512];
        nuint n;
        fixed (byte* pk = k)
        fixed (byte* pv = v)
            n = local ? RustHost.cxrs_sky_local(pk, (nuint)k.Length, pv, (nuint)v.Length, NowSec, err, 512)
                      : RustHost.cxrs_sky_apply(pk, (nuint)k.Length, pv, (nuint)v.Length, NowSec, err, 512);
        return Why(err, n);
    }

    /// <summary>The player's scene fields (a JSON object) merged into the local <c>sky.scene</c> line by Rust: null when
    /// taken, else the reason.</summary>
    private static string? MergeScene(string fields)
    {
        byte[] v = Encoding.UTF8.GetBytes(fields);
        byte* err = stackalloc byte[512];
        nuint n;
        fixed (byte* pv = v) n = RustHost.cxrs_sky_local_scene(pv, (nuint)v.Length, NowSec, err, 512);
        return Why(err, n);
    }

    /// <summary>A refusal of <paramref name="n"/> bytes, as much as the 512-byte buffer holds; null for 0 (taken).</summary>
    private static string? Why(byte* err, nuint n)
    {
        if (n == 0) return null;
        int len = (int)Math.Min(n, 512u);
        string why = Encoding.UTF8.GetString(err, len);
        return n > 512 ? why + "..." : why;
    }

    /// <summary>The <c>/sky</c> line: the session's state, whether the engine draws and why, and the player's own keys.</summary>
    internal static string Status()
    {
        SyncLooks();
        double now = NowSec;
        int need = (int)RustHost.cxrs_sky_status(now, null, 0);
        byte[] buf = new byte[need + 256];
        int wrote;
        fixed (byte* p = buf) wrote = (int)RustHost.cxrs_sky_status(now, p, (nuint)buf.Length);
        return Encoding.UTF8.GetString(buf, 0, Math.Min(wrote, buf.Length));
    }

    /// <summary>The forms the generated <c>/sky</c> handler does not know: <c>/sky clear</c> drops the player's own
    /// lines, <c>/sky &lt;key&gt;=&lt;value&gt;</c> sets one (the <c>sky.</c> prefix optional; an empty value drops it),
    /// <c>/sky look &lt;id&gt;</c> draws a look locally, <c>/sky look</c> or <c>/sky looks</c> says where the looks came
    /// from and lists them, and
    /// the word forms (<see cref="Word"/>). A local line overrides the server's key until it is dropped. Null for any
    /// other form.</summary>
    internal static string? Line(string args)
    {
        if (args == "clear")
        {
            RustHost.cxrs_sky_local_clear();
            return "local lines dropped -- " + Status();
        }
        if (args is "look" or "looks")
        {
            SyncLooks();
            return LooksReport().TrimEnd('\n') + "\nlooks (/sky look <id>; /sky clear drops it):\n" + Looks();
        }
        if (args.StartsWith("look ", StringComparison.Ordinal))
        {
            string id = args[5..].Trim();
            if (id.Contains(' ')) return "usage: /sky look <id> (/sky looks lists them)";
            SyncLooks();
            return Apply("sky.look", id, local: true) is { } refused ? $"sky.look refused: {refused}" : $"sky.look={id} set locally -- {Status()}";
        }
        int eq = args.IndexOf('=');
        if (eq < 0) return Word(args.Split(' ', StringSplitOptions.RemoveEmptyEntries));
        if (eq == 0) return null;
        string key = args[..eq].Trim();
        if (!key.StartsWith(PolicyPrefix, StringComparison.OrdinalIgnoreCase)) key = PolicyPrefix + key;
        string value = args[(eq + 1)..].Trim();
        string? why = Apply(key, value, local: true);
        return why == null ? $"{key} {(value.Length == 0 ? "dropped" : "set locally")} -- {Status()}" : $"{key} refused: {why}";
    }

    /// <summary>The looks, one <c>id: description</c> line each, from Rust's set.</summary>
    internal static string Looks()
    {
        int need = (int)RustHost.cxrs_sky_looks(null, 0);
        byte[] buf = new byte[need];
        int wrote;
        fixed (byte* p = buf) wrote = (int)RustHost.cxrs_sky_looks(p, (nuint)buf.Length);
        return Encoding.UTF8.GetString(buf, 0, Math.Min(wrote, buf.Length));
    }

    /// <summary>What each word form takes; null for a word that is not one.</summary>
    private static string? Usage(string word) => word switch
    {
        "sun" => "/sky sun <azimuth> <elevation> (degrees: azimuth clockwise from north, elevation above the horizon)",
        "moon" => "/sky moon <azimuth> <elevation> [phase 0..1], /sky moon <phase 0..1> or /sky moon off (Selune rides full on her own path until told otherwise)",
        "stars" => "/sky stars <degrees> (the star field's turn)",
        "weather" => "/sky weather <cover 0..1> [storm 0..1]",
        "hour" => "/sky hour <hour> [game hours per real second]",
        "flash" => "/sky flash [bolt|sheet] [power] (a real strike from the storm: in the clouds in view, heat lightning on the horizon with none)",
        "comet" => "/sky comet [seconds]",
        "tears" => "/sky tears [seed], /sky tears on or /sky tears off (on with seed 0 until told otherwise; they show with the moon, by night)",
        _ => null,
    };

    /// <summary>The word forms, arguments already lowercased: <c>sun</c>, <c>moon</c>, <c>stars</c> and <c>weather</c>
    /// set fields of the player's local <c>sky.scene</c> line, merged with the fields it already holds; <c>hour</c>
    /// sets the local <c>sky.clock</c>; <c>flash</c>, <c>comet</c> and <c>tears</c> send their keys locally. <c>moon off</c>
    /// is a phase of -1 (no moon, no Tears); <c>tears on</c> and <c>tears off</c> switch the Tears. The JSON is built here
    /// and every check is Rust's. Null for a word that is not a form.</summary>
    private static string? Word(string[] a)
    {
        if (a.Length == 0 || Usage(a[0]) is not { } usage) return null;
        if (a.Length == 2 && a[1] is "on" or "off" && a[0] is "moon" or "tears")
        {
            if (a[0] == "moon")
            {
                if (a[1] == "on") return "usage: " + usage;
                return MergeScene("{\"phase\":-1}") is { } off ? $"sky.scene refused: {off}" : $"sky.scene moon off merged locally -- {Status()}";
            }
            string tears = a[1] == "on" ? "{\"on\":true}" : "{\"on\":false}";
            return Apply("sky.tears", tears, local: true) is { } why ? $"sky.tears refused: {why}" : $"sky.tears={tears} set locally -- {Status()}";
        }
        // /sky flash bolt|sheet [power]: the kind goes in the line, the rest parses as numbers
        string kind = "";
        if (a[0] == "flash" && a.Length >= 2 && a[1] is "bolt" or "sheet")
        {
            kind = $",\"kind\":\"{a[1]}\"";
            a = [a[0], .. a[2..]];
        }
        var n = new string[a.Length - 1];
        for (int i = 0; i < n.Length; i++)
        {
            if (!double.TryParse(a[i + 1], NumberStyles.Float, CultureInfo.InvariantCulture, out double d) || !double.IsFinite(d))
                return $"{a[0]}: \"{a[i + 1]}\" is not a number -- {usage}";
            n[i] = d.ToString("R", CultureInfo.InvariantCulture);
        }
        (string? Scene, string? Key, string? Value) form = (a[0], n.Length) switch
        {
            ("sun", 2) => ($"{{\"sun\":[{n[0]},{n[1]}]}}", null, null),
            ("moon", 2) => ($"{{\"moon\":[{n[0]},{n[1]}]}}", null, null),
            ("moon", 3) => ($"{{\"moon\":[{n[0]},{n[1]}],\"phase\":{n[2]}}}", null, null),
            ("moon", 1) => ($"{{\"phase\":{n[0]}}}", null, null),
            ("stars", 1) => ($"{{\"stars\":{n[0]}}}", null, null),
            ("weather", 1) => ($"{{\"cover\":{n[0]}}}", null, null),
            ("weather", 2) => ($"{{\"cover\":{n[0]},\"storm\":{n[1]}}}", null, null),
            ("hour", 1) => (null, "sky.clock", $"{{\"hour\":{n[0]}}}"),
            ("hour", 2) => (null, "sky.clock", $"{{\"hour\":{n[0]},\"rate\":{n[1]}}}"),
            ("flash", 0 or 1) => (null, "sky.flash", $"{{\"power\":{(n.Length > 0 ? n[0] : "1")}{kind}}}"),
            ("comet", 0 or 1) => (null, "sky.comet", $"{{\"seed\":1,\"seconds\":{(n.Length > 0 ? n[0] : "30")}}}"),
            ("tears", 0 or 1) => (null, "sky.tears", $"{{\"on\":true,\"seed\":{(n.Length > 0 ? n[0] : "0")}}}"),
            _ => (null, null, null),
        };
        (string? scene, string? key, string? value) = form;
        if (scene != null)
            return MergeScene(scene) is { } why ? $"sky.scene refused: {why}" : $"sky.scene {scene} merged locally -- {Status()}";
        if (key == null || value == null) return "usage: " + usage;
        return Apply(key, value, local: true) is { } refused ? $"{key} refused: {refused}" : $"{key}={value} set locally -- {Status()}";
    }

    /// <summary>Off-device: the block's size agrees across C#, Rust and the GLSL; the switch's words map to Rust's
    /// modes; a local line round-trips and <c>/sky clear</c> drops it; the knob is not one a server may hold.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SkyEngine.SelfCheck");
        check.Expect(RustHost.cxrs_sky_block_floats() == BlockFloats, $"Rust packs the CxSky block C# uploads ({BlockFloats} floats)");
        check.Expect(GlslVec4s() * 16 == BlockBytes, $"cx_se_block.glsl declares the CxSky block C# uploads ({BlockFloats / 4} vec4, {BlockBytes} bytes)");
        check.Expect(ModeOf("auto") == 0 && ModeOf("on") == 1 && ModeOf("off") == 2 && ModeOf("bogus") == 0,
                     "sky.engine's words are Rust's modes (0 auto, 1 on, 2 off)");
        check.Expect(!ServerPolicy.Holdable(Clouds) && Array.IndexOf(CloudLevels, Clouds.Default) == 1, "sky.clouds is the player's, normal by default");
        check.Expect(!ServerPolicy.Holdable(Engine), "a server cannot hold sky.engine (its switch is sky.driver)");
        check.Expect(Engine.Tier == Tier.ChatOnly && Engine.V is "auto" or "on" or "off", "sky.engine is chat-only and holds one of its words");
        // a local line, then /sky clear: the round trip through the same path the server's lines take
        bool hadLocal = !Status().EndsWith("local: none", StringComparison.Ordinal);
        if (!hadLocal)
        {
            string? why = Apply("sky.sun", "{\"dir\":[1,0,1]}", local: true);
            bool took = why == null && Status().EndsWith("local: sky.sun", StringComparison.Ordinal);
            string? bad = Apply("sky.nosuchkey", "1", local: true);
            RustHost.cxrs_sky_local_clear();
            check.Expect(took, $"a local line is taken and listed as the player's ({why ?? "taken"})");
            check.Expect(bad != null && Status().EndsWith("local: none", StringComparison.Ordinal),
                         "an unknown key is refused with a reason, and /sky clear leaves no local line");
            // the word forms: two scene forms merge into one local line; a bad value is Rust's refusal
            Line("sun 180 30");
            Line("moon 90 40.5 0.5");
            string merged = Status();
            string? high = Line("sun 0 95");
            RustHost.cxrs_sky_local_clear();
            check.Expect(merged.Contains("scene sun 180/30 moon 90/40.5 phase 0.50;", StringComparison.Ordinal)
                         && merged.EndsWith("local: sky.scene", StringComparison.Ordinal),
                         $"/sky sun then /sky moon merge into one local sky.scene line ({merged})");
            check.Expect(high != null && high.Contains("outside -90..90", StringComparison.Ordinal), $"/sky sun 0 95 is refused ({high})");
            // Selune and her Tears by default; the word forms switch each off, and /sky clear brings them back
            string before = Status();
            Line("moon off");
            Line("tears off");
            string off = Status();
            RustHost.cxrs_sky_local_clear();
            string back = Status();
            check.Expect(off.Contains("scene moon off", StringComparison.Ordinal) && off.Contains("; tears off;", StringComparison.Ordinal),
                         $"/sky moon off and /sky tears off switch them off ({off})");
            check.Expect(Part(back, "; moon ") == Part(before, "; moon ") && Part(back, "; tears ") == Part(before, "; tears ")
                         && !back.Contains("scene moon off", StringComparison.Ordinal),
                         $"/sky clear puts Selune and her Tears back as they were ({back})");
            // a look, locally; an unknown one is refused with the ids it could have been
            string? look = Line("look default");
            string drawn = Status();
            string? nope = Line("look nosuchlook");
            RustHost.cxrs_sky_local_clear();
            check.Expect(look != null && drawn.Contains("drawn look default (built-in);", StringComparison.Ordinal)
                         && drawn.EndsWith("local: sky.look", StringComparison.Ordinal),
                         $"/sky look default draws the look locally ({drawn})");
            check.Expect(nope != null && nope.Contains("unknown look 'nosuchlook'", StringComparison.Ordinal)
                         && nope.Contains("default", StringComparison.Ordinal), $"/sky look with an unknown id names the known ones ({nope})");
        }
        check.Expect(Line("looks") is { } list && list.Contains("\ndefault: ", StringComparison.Ordinal) && Line("look") == list,
                     "/sky looks and /sky look list the looks");
        check.Expect(Line("weather") is { } u && u.StartsWith("usage: /sky weather", StringComparison.Ordinal)
                     && Line("sun 1 x") is { } nan && nan.Contains("not a number", StringComparison.Ordinal),
                     "a word form with the wrong arguments says what it takes and sets nothing");
        check.Expect(Line("engine") == null && Line("engine on") == null && Line("bogus") == null && Line("=1") == null,
                     "/sky with no key=value or word form is left to the generated handler");
        CheckLooksFile(check);
        log.Info(check.Ok ? "SkyEngine.SelfCheck: passed" : "SkyEngine.SelfCheck: FAILED");
    }

    /// <summary>The part of a status line from <paramref name="head"/> to the next ';', or empty.</summary>
    private static string Part(string status, string head)
    {
        int at = status.IndexOf(head, StringComparison.Ordinal);
        if (at < 0) return "";
        int end = status.IndexOf(';', at + head.Length);
        return end < 0 ? status[at..] : status[at..end];
    }

    /// <summary>The looks' file through a stand-in for the game's resources: a module's file replaces CX's looks whole
    /// and a bad row in it is refused while the rest loads, a file that will not read leaves only <c>default</c>, and no
    /// file puts CX's own back. The real file is read again after.</summary>
    private static void CheckLooksFile(Checker check)
    {
        TexRegistry.StandInRead? saved = TexRegistry.ResourceStandIn;
        byte[]? file = null;
        string? unreadable = null;
        try
        {
            TexRegistry.ResourceStandIn = (string resref, ushort resType, out string? why) =>
            {
                bool ours = resref == LooksResRef && resType == ResTypes.TwoDa;
                why = ours ? unreadable : null;
                return ours ? file : null;
            };
            file = Encoding.ASCII.GetBytes("2DA V2.0\r\n\r\nLabel Description SKY_RAY_SCAT STARS\r\n"
                                           + "0 storm \"A storm.\" 0.004,0.006,0.02 ****\r\n1 Bad \"Bad id.\" **** 0\r\n");
            _s.LooksEdge = long.MinValue;
            SyncLooks(null);
            string report = LooksReport(), list = Looks();
            string? gone = Apply("sky.look", "avernus", local: true);
            if (gone == null) RustHost.cxrs_sky_local_clear();
            check.Expect(report.StartsWith("2 look(s) from the module's cx_skylooks.2da, 1 refused\n", StringComparison.Ordinal)
                         && report.Contains("row 1 (Bad)", StringComparison.Ordinal)
                         && list.StartsWith("default: ", StringComparison.Ordinal) && list.Contains("\nstorm: A storm.", StringComparison.Ordinal),
                         $"a module's cx_skylooks.2da replaces CX's looks, its bad row refused and named ({report.Replace('\n', '|')})");
            check.Expect(gone != null && gone.Contains("unknown look 'avernus'", StringComparison.Ordinal)
                         && gone.Contains("storm", StringComparison.Ordinal),
                         $"a look the module's file does not carry is refused, and the reason names the file's ({gone})");
            file = null;
            unreadable = "stand-in: cannot read";
            _s.LooksEdge = long.MinValue;
            SyncLooks(null);
            check.Expect(Looks().TrimEnd('\n').Split('\n').Length == 1 && LooksReport().StartsWith("1 look(s) ", StringComparison.Ordinal),
                         $"a cx_skylooks.2da that will not read leaves only default ({LooksReport().Replace('\n', '|')})");
            unreadable = null;
            _s.LooksEdge = long.MinValue;
            SyncLooks(null);
            check.Expect(LooksReport().Contains("from CX's cx_skylooks.2da, 0 refused", StringComparison.Ordinal)
                         && Looks().Contains("\navernus: ", StringComparison.Ordinal),
                         $"with no cx_skylooks.2da CX's own looks draw ({LooksReport().Replace('\n', '|')})");
        }
        finally
        {
            TexRegistry.ResourceStandIn = saved;
            _s.LooksEdge = long.MinValue;
            SyncLooks();
        }
    }

    /// <summary>The GLSL's <c>CX_SKY_VEC4S</c>, read off the embedded block; -1 when it is not there.</summary>
    private static int GlslVec4s()
    {
        const string def = "#define CX_SKY_VEC4S ";
        string src = ShaderSource.Get("cx_se_block.glsl");
        int at = src.IndexOf(def, StringComparison.Ordinal);
        if (at < 0) return -1;
        int end = src.IndexOf('\n', at);
        return int.TryParse(src.AsSpan(at + def.Length, (end < 0 ? src.Length : end) - at - def.Length).Trim(), out int n) ? n : -1;
    }
}