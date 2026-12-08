using System;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Colored lightning support for CX thunderstorms: automatically respects vanilla area/module tricks
/// (<c>SetTextureOverride("gui_lightning", ...)</c>, overridden <c>pnl_lightning.mdl</c>, overridden
/// <c>fx_lightning01.mdl</c>, and <c>weathertypes.2da</c>'s <c>ModelLightning</c> column for the active weather row),
/// plus an explicit <c>weather.stormcolor</c> server-controllable knob.</summary>
internal static unsafe partial class Weather
{
    private const string DefaultLightningModel = "fx_lightning01";
    private const string DefaultLightningPanel = "pnl_lightning";
    private const string DefaultLightningTex = "gui_lightning";
    /// <summary>Minimum saturation (chroma/max) and brightness for a vanilla lightning asset to count as tinted
    /// rather than stock neutral white/grey (stock <c>fx_lightning01</c> and <c>gui_lightning</c> are pure white).</summary>
    private const float MinTintChroma = 0.10f;
    private const float MinTintBright = 0.08f;

    internal static readonly Knob<string> StormColor;

    private sealed class StormColorState
    {
        public IntPtr ColModelLightning;
        public bool TableReady;
        public byte ResolvedType;
        public string ModelLightningName = DefaultLightningModel;
        public string PanelTexName = DefaultLightningTex;
        public string EmitterTexName = "";
        public TexId PanelTexId;
        public TexId EmitterTexId;
        public bool PanelTexPending;
        public bool EmitterTexPending;
        public int LastTexSerial = -1;
        public bool Dirty = true;
        public bool ModelsDirty = true;

        public bool KnobValid;
        public Vector3 KnobLinear;
        public bool ModelTintValid;
        public Vector3 ModelTintLinear;
        public bool PanelMatTintValid;
        public Vector3 PanelMatTintLinear;

        // Published snapshot read by Weather.Storm on the render thread
        public volatile bool EffectiveValid;
        public Vector3 EffectiveLinear;
        public string SourceLabel = "default";
        public string LastLogged = "";
    }

    private static StormColorState _stormColor = new();

    private static void DeclareStormColorKnob(out Knob<string> color)
    {
        color = G.Text("stormcolor", "Lightning colour", "auto", Tier.Advanced,
                       help: "Lightning tint: 'auto' reads vanilla gui_lightning / ModelLightning overrides (or electric blue-white by default), or set a hex (#ff3018), RGB (1,0.2,0.1) or name (red, green, violet, gold, cyan).",
                       changed: OnStormColorKnobChanged).AllowServer();
        ApplyStormColorKnob(color.V);
    }

    private static void OnStormColorKnobChanged() => ApplyStormColorKnob(StormColor?.V);

    private static void ApplyStormColorKnob(string? value)
    {
        StormColorState c = _stormColor;
        c.KnobValid = TryParseStormColor(value, out c.KnobLinear);
        c.Dirty = true;
        if (c.KnobValid)
            PublishStormTint(c, true, c.KnobLinear, "knob");
        else if (!c.ModelsDirty && !c.PanelTexPending && !c.EmitterTexPending)
            RecomputePublishedTint(c);
    }

    private static void InstallStormColor(ExtenderLog log)
    {
        StormColorState c = _stormColor;
        if (!SymbolMap.Require(log, "Weather.StormColor", SymbolMap.C2DAGetCExoStringEntry, SymbolMap.Rules,
                               SymbolMap.ExoStringInit, SymbolMap.ExoStringDtor)
            || !EngineLayout.Require(log, "Weather.StormColor", "CTwoDimArrays")
            || EngineFn.ExoStringInit == null)
            return;
        IntPtr col = (IntPtr)NativeMemory.AllocZeroed(ExoSize);
        ReadOnlySpan<byte> name = "ModelLightning"u8;
        fixed (byte* p = name) EngineFn.ExoStringInit(col, p, uint.MaxValue);
        c.ColModelLightning = col;
        c.TableReady = true;
        c.Dirty = true;
        c.ModelsDirty = true;
    }

    /// <summary>Notifies storm color resolution when <c>TexStream.OnResetTexture</c> observes a runtime
    /// <c>SetTextureOverride</c> reset on the game thread.</summary>
    internal static void NotifyStormTextureReset(string resref)
    {
        StormColorState c = _stormColor;
        if (string.Equals(resref, DefaultLightningTex, StringComparison.OrdinalIgnoreCase)
            || string.Equals(resref, c.PanelTexName, StringComparison.OrdinalIgnoreCase)
            || (c.EmitterTexName.Length > 0 && string.Equals(resref, c.EmitterTexName, StringComparison.OrdinalIgnoreCase)))
        {
            c.Dirty = true;
        }
    }

    /// <summary>Marks storm color resolution dirty on area load or weather-row change.</summary>
    private static void MarkStormColorDirty(bool modelsToo)
    {
        StormColorState c = _stormColor;
        c.Dirty = true;
        if (modelsToo) c.ModelsDirty = true;
    }

    /// <summary>Game-thread refresh (called from <c>OnStormAreaUpdate</c>, cold — does nothing unless dirty,
    /// <see cref="TexRegistry.InvalidateSerial"/> moved, or a watched lightning texture just landed).</summary>
    private static void RefreshStormColorGameThread()
    {
        StormColorState c = _stormColor;
        int texSerial = TexRegistry.InvalidateSerial;
        byte wType = Type;
        bool typeChanged = wType != 0 && wType != c.ResolvedType;
        if (!c.Dirty && !typeChanged && texSerial == c.LastTexSerial && !c.PanelTexPending && !c.EmitterTexPending)
            return;

        c.LastTexSerial = texSerial;
        if (typeChanged) { c.ResolvedType = wType; c.ModelsDirty = true; }
        c.Dirty = false;

        if (c.ModelsDirty)
        {
            c.ModelsDirty = false;
            InspectLightningModels(c, wType);
        }

        // Ensure watched textures are acquired so TexRegistry decodes their mean color (and reloads them on SetTextureOverride).
        if (c.PanelTexName.Length > 0 && (c.PanelTexId.IsNull || !string.Equals(TexRegistry.ResrefOf(c.PanelTexId), c.PanelTexName, StringComparison.OrdinalIgnoreCase)))
            c.PanelTexId = TexRegistry.Acquire(c.PanelTexName, TexKind.Auto, priority: false);
        if (c.EmitterTexName.Length > 0 && (c.EmitterTexId.IsNull || !string.Equals(TexRegistry.ResrefOf(c.EmitterTexId), c.EmitterTexName, StringComparison.OrdinalIgnoreCase)))
            c.EmitterTexId = TexRegistry.Acquire(c.EmitterTexName, TexKind.Auto, priority: false);

        RecomputePublishedTint(c);
    }

    private static void InspectLightningModels(StormColorState c, byte weatherType)
    {
        // 1. Inspect pnl_lightning.mdl for custom bitmap or material diffuse/selfillum tint.
        c.PanelMatTintValid = false;
        c.PanelTexName = DefaultLightningTex;
        ModelDef? panel = ModelCache.Acquire(DefaultLightningPanel);
        if (panel != null)
        {
            try
            {
                c.PanelMatTintValid = TryExtractModelColor(panel, out c.PanelMatTintLinear, out string? panelBmp);
                if (!string.IsNullOrEmpty(panelBmp)) c.PanelTexName = panelBmp;
            }
            finally { ModelCache.Release(panel); }
        }

        // 2. Read weathertypes.2da ModelLightning column for the active weather row (fallback: fx_lightning01).
        string modelName = ReadWeatherLightningModel(c, weatherType);
        if (string.IsNullOrEmpty(modelName)) modelName = DefaultLightningModel;
        c.ModelLightningName = modelName;

        // 3. Inspect ModelLightning MDL light/emitter/mesh colors (and emitter texture resref).
        c.ModelTintValid = false;
        c.EmitterTexName = "";
        ModelDef? bolt = ModelCache.Acquire(modelName);
        if (bolt != null)
        {
            try
            {
                c.ModelTintValid = TryExtractModelColor(bolt, out c.ModelTintLinear, out string? emTex);
                if (!string.IsNullOrEmpty(emTex)) c.EmitterTexName = emTex;
            }
            finally { ModelCache.Release(bolt); }
        }
    }

    private static void RecomputePublishedTint(StormColorState c)
    {
        // Priority 1: explicit weather.stormcolor knob (server policy or user setting)
        if (c.KnobValid)
        {
            c.PanelTexPending = false;
            c.EmitterTexPending = false;
            PublishStormTint(c, true, c.KnobLinear, "knob");
            return;
        }

        // Priority 2: gui_lightning (or overridden pnl_lightning bitmap) mean color — honours per-area SetTextureOverride!
        c.PanelTexPending = false;
        if (!c.PanelTexId.IsNull)
        {
            if (TexRegistry.TryMean(c.PanelTexId, out Vector3 panelMean))
            {
                if (IsChromatic(panelMean))
                {
                    PublishStormTint(c, true, ToLinear(panelMean), c.PanelTexName);
                    return;
                }
            }
            else if (TexRegistry.StateOf(c.PanelTexId) == TexState.Loading)
            {
                c.PanelTexPending = true;
            }
        }

        // Priority 3: pnl_lightning.mdl material diffuse/selfillum override
        if (c.PanelMatTintValid)
        {
            PublishStormTint(c, true, c.PanelMatTintLinear, DefaultLightningPanel);
            return;
        }

        // Priority 4: ModelLightning MDL light/emitter color controller
        if (c.ModelTintValid)
        {
            PublishStormTint(c, true, c.ModelTintLinear, c.ModelLightningName);
            return;
        }

        // Priority 5: ModelLightning emitter texture mean color (if custom emitter uses a colored texture)
        c.EmitterTexPending = false;
        if (!c.EmitterTexId.IsNull)
        {
            if (TexRegistry.TryMean(c.EmitterTexId, out Vector3 emMean))
            {
                if (IsChromatic(emMean))
                {
                    PublishStormTint(c, true, ToLinear(emMean), c.EmitterTexName);
                    return;
                }
            }
            else if (TexRegistry.StateOf(c.EmitterTexId) == TexState.Loading)
            {
                c.EmitterTexPending = true;
            }
        }

        // Fallback: CX default electric blue-white storm palette
        PublishStormTint(c, false, default, "default");
    }

    private static void PublishStormTint(StormColorState c, bool valid, Vector3 linear, string source)
    {
        c.EffectiveLinear = linear;
        c.SourceLabel = source;
        c.EffectiveValid = valid;
        string summary = valid
            ? $"{source} ({linear.X:F2},{linear.Y:F2},{linear.Z:F2})"
            : "default";
        if (!string.Equals(summary, c.LastLogged, StringComparison.Ordinal))
        {
            c.LastLogged = summary;
            if (valid || _storm.StrikesTotal > 0 || Storming)
                _log?.Info($"Weather.Storm: lightning colour -> {summary}");
        }
    }

    /// <summary>Reads <c>weathertypes.2da</c>'s <c>ModelLightning</c> column for <paramref name="row"/> on the game thread.</summary>
    private static string ReadWeatherLightningModel(StormColorState c, byte row)
    {
        if (!c.TableReady || row == 0 || c.ColModelLightning == IntPtr.Zero || _rulesSym2 == IntPtr.Zero
            || EngineFn.C2DAGetCExoStringEntry == null || EngineFn.ExoStringInit == null || EngineFn.ExoStringDtor == null)
            return DefaultLightningModel;
        IntPtr rules = *(IntPtr*)_rulesSym2;
        if (rules == IntPtr.Zero) return DefaultLightningModel;
        IntPtr twoPtr = new CNWRules(rules).TwoDimArrays;
        if (twoPtr == IntPtr.Zero) return DefaultLightningModel;
        IntPtr table = new CTwoDimArrays(twoPtr).WeatherTypes;
        if (table == IntPtr.Zero) return DefaultLightningModel;

        byte* str = stackalloc byte[ExoSize];
        for (int i = 0; i < ExoSize; i++) str[i] = 0;
        EngineFn.ExoStringInit((IntPtr)str, null, uint.MaxValue);
        try
        {
            if (EngineFn.C2DAGetCExoStringEntry(table, row, c.ColModelLightning, (IntPtr)str) == 0)
                return DefaultLightningModel;
            byte* buf = *(byte**)str;
            if (buf == null || buf[0] == 0) return DefaultLightningModel;
            int n = 0;
            while (n < 32 && buf[n] != 0) n++;
            string s = Encoding.ASCII.GetString(buf, n).Trim();
            return s.Length == 0 || s == "****" ? DefaultLightningModel : s;
        }
        finally
        {
            EngineFn.ExoStringDtor((IntPtr)str);
        }
    }

    /// <summary>Derives incandescent peak/sheath and rich saturated halo/cloud colors from an optional linear tint
    /// (or CX's natural electric blue-white -> indigo default when untinted).</summary>
    internal static void DeriveLightningPalette(bool hasTint, Vector3 tintLinear, bool snow, out Vector3 peakCol, out Vector3 tailCol)
    {
        if (!hasTint)
        {
            peakCol = snow ? new Vector3(0.84f, 0.94f, 1.0f) : new Vector3(0.88f, 0.93f, 1.0f);
            tailCol = snow ? new Vector3(0.42f, 0.68f, 1.0f) : new Vector3(0.40f, 0.56f, 1.0f);
            return;
        }
        Vector3 clamped = Vector3.Max(tintLinear, Vector3.Zero);
        float maxC = MathF.Max(clamped.X, MathF.Max(clamped.Y, clamped.Z));
        if (maxC <= 1e-4f)
        {
            peakCol = new Vector3(0.88f, 0.93f, 1.0f);
            tailCol = new Vector3(0.40f, 0.56f, 1.0f);
            return;
        }
        Vector3 pure = clamped / maxC;
        // Peak: incandescent hot-shifted toward white while clearly expressing the authored hue.
        peakCol = Vector3.Lerp(pure, Vector3.One, 0.38f);
        // Tail & halo: deeply saturated pure hue for rich colored backlit clouds and plasma corona.
        Vector3 deep = new(MathF.Pow(pure.X, 1.35f), MathF.Pow(pure.Y, 1.35f), MathF.Pow(pure.Z, 1.35f));
        float dMax = MathF.Max(deep.X, MathF.Max(deep.Y, deep.Z));
        tailCol = dMax > 1e-4f ? deep / dMax : pure;
    }

    /// <summary>Extracts a chromatic lightning tint (in linear space) and primary texture resref from a parsed
    /// <see cref="ModelDef"/> (<c>ModelLightning</c> or <c>pnl_lightning</c>). Returns false for stock neutral white models.</summary>
    internal static bool TryExtractModelColor(ModelDef model, out Vector3 linearRgb, out string? primaryTex)
    {
        linearRgb = default;
        primaryTex = null;
        float bestScore = 0f;
        Vector3 bestDisplay = default;

        void Consider(Vector3 disp, float weight)
        {
            float max = MathF.Max(disp.X, MathF.Max(disp.Y, disp.Z));
            if (max <= MinTintBright) return;
            float min = MathF.Min(disp.X, MathF.Min(disp.Y, disp.Z));
            float chroma = (max - min) / max;
            if (chroma <= MinTintChroma) return;
            float score = chroma * max * weight;
            if (score > bestScore) { bestScore = score; bestDisplay = disp; }
        }

        void ScanTracks(ControllerTrack[] tracks, float weight)
        {
            foreach (ControllerTrack tr in tracks)
            {
                if (tr.Columns < 3 || tr.Values.Length < 3) continue;
                float w = tr.Type switch
                {
                    Ctl.LightColor => weight * 2.0f,
                    Ctl.EmColorStart or Ctl.EmColorMid => weight * 1.6f,
                    Ctl.EmColorEnd => weight * 1.2f,
                    Ctl.SelfIllumColor => weight * 1.0f,
                    _ => 0f,
                };
                if (w <= 0f) continue;
                int stride = tr.Bezier ? tr.Columns * 3 : tr.Columns;
                if (stride < 3) continue;
                for (int off = 0; off + 2 < tr.Values.Length; off += stride)
                    Consider(new Vector3(tr.Values[off], tr.Values[off + 1], tr.Values[off + 2]), w);
            }
        }

        foreach (NodeDef n in model.Nodes)
        {
            ScanTracks(n.Controllers, 1.0f);
            if (n.Emitter is { } em && primaryTex == null && !string.IsNullOrEmpty(em.Texture) && em.Texture != "NULL")
                primaryTex = em.Texture;
            if (n.Mesh is { } mesh)
            {
                if (primaryTex == null && mesh.Textures.Length > 0 && !string.IsNullOrEmpty(mesh.Textures[0]) && mesh.Textures[0] != "NULL")
                    primaryTex = mesh.Textures[0];
                Consider(mesh.Diffuse, 0.9f);
            }
        }

        foreach (AnimDef anim in model.Anims)
        {
            float animW = anim.Name.StartsWith("flash", StringComparison.OrdinalIgnoreCase) ? 1.5f : 1.0f;
            foreach (AnimNode an in anim.Nodes)
                ScanTracks(an.Controllers, animW);
        }

        if (bestScore <= 0f) return false;
        linearRgb = ToLinear(bestDisplay);
        return true;
    }

    /// <summary>Parses a user/server <c>weather.stormcolor</c> string (<c>auto</c>, named preset, <c>#RRGGBB</c>,
    /// <c>#RGB</c>, or <c>r,g,b</c>) into linear RGB. Returns false for <c>auto</c>/empty/invalid.</summary>
    internal static bool TryParseStormColor(string? text, out Vector3 linearRgb)
    {
        linearRgb = default;
        if (string.IsNullOrWhiteSpace(text)) return false;
        string s = text.Trim();
        if (s.Equals("auto", StringComparison.OrdinalIgnoreCase) || s.Equals("default", StringComparison.OrdinalIgnoreCase))
            return false;

        // Named atmospheric presets (display sRGB)
        Vector3? named = s.ToLowerInvariant() switch
        {
            "blue" => new Vector3(0.45f, 0.68f, 1.0f),
            "cyan" or "ice" or "teal" => new Vector3(0.30f, 0.92f, 1.0f),
            "red" or "crimson" or "blood" => new Vector3(1.0f, 0.18f, 0.12f),
            "orange" or "fire" => new Vector3(1.0f, 0.48f, 0.12f),
            "gold" or "amber" or "yellow" => new Vector3(1.0f, 0.80f, 0.22f),
            "green" or "fel" or "emerald" or "acid" => new Vector3(0.22f, 1.0f, 0.34f),
            "purple" or "violet" or "shadow" => new Vector3(0.68f, 0.28f, 1.0f),
            "magenta" or "pink" => new Vector3(1.0f, 0.25f, 0.82f),
            "white" => new Vector3(1.0f, 1.0f, 1.0f),
            _ => null,
        };
        if (named is { } nc) { linearRgb = ToLinear(nc); return true; }

        // Hex (#RRGGBB, RRGGBB, #RGB)
        string hex = s.StartsWith('#') ? s[1..] : s;
        if (hex.Length == 6 && uint.TryParse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out uint rgb24))
        {
            Vector3 disp = new(((rgb24 >> 16) & 0xFF) / 255f, ((rgb24 >> 8) & 0xFF) / 255f, (rgb24 & 0xFF) / 255f);
            if (MathF.Max(disp.X, MathF.Max(disp.Y, disp.Z)) <= 0.01f) return false;
            linearRgb = ToLinear(disp);
            return true;
        }
        if (hex.Length == 3 && uint.TryParse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out uint rgb12))
        {
            Vector3 disp = new(((rgb12 >> 8) & 0xF) / 15f, ((rgb12 >> 4) & 0xF) / 15f, (rgb12 & 0xF) / 15f);
            if (MathF.Max(disp.X, MathF.Max(disp.Y, disp.Z)) <= 0.01f) return false;
            linearRgb = ToLinear(disp);
            return true;
        }

        // Comma-separated RGB (0..1 or 0..255)
        string[] parts = s.Split(',', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 3
            && float.TryParse(parts[0], NumberStyles.Float, CultureInfo.InvariantCulture, out float r)
            && float.TryParse(parts[1], NumberStyles.Float, CultureInfo.InvariantCulture, out float g)
            && float.TryParse(parts[2], NumberStyles.Float, CultureInfo.InvariantCulture, out float b)
            && float.IsFinite(r) && float.IsFinite(g) && float.IsFinite(b))
        {
            if (r > 1f || g > 1f || b > 1f) { r /= 255f; g /= 255f; b /= 255f; }
            Vector3 disp = Vector3.Clamp(new Vector3(r, g, b), Vector3.Zero, Vector3.One);
            if (MathF.Max(disp.X, MathF.Max(disp.Y, disp.Z)) <= 0.01f) return false;
            linearRgb = ToLinear(disp);
            return true;
        }

        return false;
    }

    private static bool IsChromatic(Vector3 disp)
    {
        float max = MathF.Max(disp.X, MathF.Max(disp.Y, disp.Z));
        if (max <= MinTintBright) return false;
        float min = MathF.Min(disp.X, MathF.Min(disp.Y, disp.Z));
        return (max - min) / max > MinTintChroma;
    }

    private static Vector3 ToLinear(Vector3 disp) => new(
        MathF.Pow(MathF.Max(disp.X, 0f), AlloyLights.SrgbGamma),
        MathF.Pow(MathF.Max(disp.Y, 0f), AlloyLights.SrgbGamma),
        MathF.Pow(MathF.Max(disp.Z, 0f), AlloyLights.SrgbGamma));

    /// <summary>Off-device self-check for colored lightning parsing, vanilla MDL extraction, and palette derivation.
    /// Oracle: hand-written synthetic ModelDefs, hex/name/RGB literals, and shader contract text.</summary>
    private static void StormColorSelfCheck(Checker check)
    {
        check.Expect(!TryParseStormColor("", out _) && !TryParseStormColor("auto", out _),
            "empty and 'auto' leave storm colour on automatic vanilla detection");
        check.Expect(TryParseStormColor("#ff2010", out Vector3 hexRed) && hexRed.X > 0.9f && hexRed.Y < 0.05f && hexRed.Z < 0.02f,
            "hex #ff2010 parses to linear red");
        check.Expect(TryParseStormColor("#3f6", out Vector3 hexGreen) && hexGreen.Y > 0.9f && hexGreen.Y > hexGreen.X,
            "short hex #3f6 parses to linear green");
        check.Expect(TryParseStormColor("violet", out Vector3 namedViolet) && namedViolet.Z > namedViolet.Y && namedViolet.X > namedViolet.Y,
            "named preset 'violet' parses cleanly");
        check.Expect(TryParseStormColor("1.0, 0.8, 0.1", out Vector3 rgbGold) && rgbGold.X > rgbGold.Z && rgbGold.Y > rgbGold.Z,
            "comma-separated RGB parses to linear gold");

        // Stock fx_lightning01 shape: white LightColor in flash01 must NOT trigger a custom tint
        var stockMdl = new ModelDef
        {
            Name = "fx_lightning01",
            Anims = [new AnimDef
            {
                Name = "flash01",
                Nodes = [new AnimNode
                {
                    Name = "Lightingl",
                    Controllers = [new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Values = [0f, 0f, 0f, 1f, 1f, 1f, 0f, 0f, 0f] }],
                }],
            }],
        };
        check.Expect(!TryExtractModelColor(stockMdl, out _, out _),
            "stock neutral-white fx_lightning01 does not override CX's default blue-white storm palette");

        // Custom red lightning MDL (LightColor tinted crimson in flash01)
        var redMdl = new ModelDef
        {
            Name = "fx_lightning_red",
            Anims = [new AnimDef
            {
                Name = "flash01",
                Nodes = [new AnimNode
                {
                    Name = "Lightingl",
                    Controllers = [new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Values = [0f, 0f, 0f, 1f, 0.12f, 0.08f, 0f, 0f, 0f] }],
                }],
            }],
        };
        check.Expect(TryExtractModelColor(redMdl, out Vector3 redLin, out _) && redLin.X > 0.9f && redLin.Y < 0.05f,
            "red-tinted ModelLightning LightColor extracts crimson");

        // Custom green emitter lightning MDL (EmColorStart tinted fel green)
        var greenMdl = new ModelDef
        {
            Name = "fx_lightning_fel",
            Nodes = [new NodeDef
            {
                Name = "bolt_emit",
                Kind = NodeKind.Emitter,
                Emitter = new EmitterDef { Texture = "fx_fel_bolt" },
                Controllers = [new ControllerTrack { Type = Ctl.EmColorStart, Columns = 3, Values = [0.15f, 1f, 0.25f] }],
            }],
        };
        check.Expect(TryExtractModelColor(greenMdl, out Vector3 greenLin, out string? emTex)
                     && greenLin.Y > greenLin.X * 5f && emTex == "fx_fel_bolt",
            "emitter-based ModelLightning extracts EmColorStart and emitter texture resref");

        // Overridden pnl_lightning mesh with custom bitmap and violet diffuse
        var panelMdl = new ModelDef
        {
            Name = "pnl_lightning",
            Nodes = [new NodeDef
            {
                Name = "plane33",
                Kind = NodeKind.TriMesh,
                Mesh = new MeshDef { Textures = ["gui_light_shadow", "", "", ""], Diffuse = new Vector3(0.75f, 0.2f, 1.0f) },
            }],
        };
        check.Expect(TryExtractModelColor(panelMdl, out Vector3 panelLin, out string? panelBmp)
                     && panelLin.Z > panelLin.Y * 5f && panelBmp == "gui_light_shadow",
            "overridden pnl_lightning extracts custom bitmap and chromatic diffuse");

        // Palette derivation keeps rich hue in tail/halo without blue contamination
        DeriveLightningPalette(true, redLin, false, out Vector3 rPeak, out Vector3 rTail);
        check.Expect(rPeak.X > rPeak.Z && rTail.X > 0.95f && rTail.Z < 0.05f,
            "red lightning palette produces red-hot peak and deep crimson halo/cloud tail without blue bleed");

        // Shader contract: both storm shaders consume uFlashTail rather than hardcoding blue halo/cloud tints
        string bf = ShaderSource.Get(ShdStormFs + ".glsl");
        string sf = ShaderSource.Get(ShdStormSkyFs + ".glsl");
        check.Expect(bf.Contains("uniform vec3 uFlashTail;") && sf.Contains("uniform vec3 uFlashTail;"),
            "storm bolt and storm sky shaders take uFlashTail for colored atmospheric halos and backlit clouds");
    }
}
