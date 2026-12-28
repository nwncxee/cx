using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy.Db
{
    /// <summary>One holder of a texture by name, for <see cref="TexRegistry.FullHoldersSelfCheck"/>: a frame's ask as the
    /// holder makes it, how it lets the texture go, and whether it took a refusal for a texture that will never come.</summary>
    internal sealed record TexHolderCase(string What, string Resref, Action Ask, Action Drop, Func<bool>? GaveUp = null);

    internal static unsafe partial class TexRegistry
    {
        /// <summary>A texture table with no slot to give, every texture in it held by the check, until disposed.</summary>
        internal sealed class FullTable : IDisposable
        {
            private readonly TexBudgetInputs _had = TexBudget.Inputs;
            private readonly long _hadFull = _h->Full;
            private readonly int _mark = Watermark;
            private readonly Quieted _quiet = Quiet();
            private readonly List<(string Name, TexId Id)> _held = new();
            private int _made;

            internal FullTable()
            {
                TexBudget.BeginPeriod(new TexBudgetInputs(1 << 20, 5169 * ResidencyMiB, 0));
                Fill();
            }

            internal void Fill()
            {
                while (_h->Live < MaxSlots - 1 || _h->IdleHead >= 0)
                {
                    string n = $"cx_tfh_{_made++}";
                    _held.Add((n, TexRegistry.Held(n, 1, 0xF4000000u + (uint)_made)));
                }
            }

            /// <summary>How many of the check's textures the table still has.</summary>
            internal int Held()
            {
                int n = 0;
                foreach ((_, TexId id) in _held) if (Valid(id)) n++;
                return n;
            }

            /// <summary>Lets <paramref name="n"/> of the check's textures go: as many slots open.</summary>
            internal void Open(int n)
            {
                for (; n > 0 && _held.Count > 0; n--)
                {
                    (string name, TexId id) = _held[^1];
                    _held.RemoveAt(_held.Count - 1);
                    Release(id);
                    Forget(name);
                }
            }

            /// <summary>Opens a slot and gives it to <paramref name="name"/>, resident and held once by the caller: what a load
            /// that worked leaves, as the check's host has no archives to load from.</summary>
            internal TexId OpenFor(string name, TexCoverage cov = TexCoverage.Unknown)
            {
                Open(1);
                TexId id = Acquire(name);
                Land(id, 0xF4000000u + (uint)++_made, ResidencyMiB, cov: cov);
                return id;
            }

            /// <summary>Whether every slot the check took went back, which a texture still held by somebody prevents.</summary>
            internal bool GaveBack { get; private set; }

            public void Dispose()
            {
                Open(_held.Count);
                _h->Full = _hadFull;
                TexBudget.BeginPeriod(_had);
                GaveBack = RewindTo(_mark);
                _quiet.Dispose();
            }
        }

        /// <summary>The references held on <paramref name="resref"/>, over the whole table: 0 when it has no slot.</summary>
        internal static int RefsOf(string resref)
        {
            int refs = 0;
            for (int i = 0; i < Watermark; i++)
                if (_state[i] != TexState.Free && string.Equals(_called[i], resref, StringComparison.OrdinalIgnoreCase)) refs += _refs[i];
            return refs;
        }

        /// <summary>Found test: a holder whose texture the full table refuses does not take that for a missing texture, says
        /// nothing, allocates nothing while it waits, and holds the texture once when a slot opens. Oracle: a table the check
        /// fills and opens itself, the references counted over its slots, a tapped log.</summary>
        [SelfCheckSuite(SuitePhase.AfterServices)]
        internal static void FullHoldersSelfCheck(ExtenderLog log)
        {
            var check = new Checker(log, "TexRegistry.FullHoldersSelfCheck");
            TexHolderCase[] cases =
            [
                AlloyRenderer.FlowMapHolder(), DbGui.EnvMapHolder(), Halos.FlareHolder(), TextAtlas.FontHolder(),
                GobGlow.GlowHolder(), FrameSnapshot.NoiseHolder(), EmitterSim.EmitterHolder(log),
                CX.Services.Radial.RadialIconsPlt.IconHolder(), Weather.StormHolder(),
            ];
            var table = new FullTable();
            Action<string>? tap = log.Tap;
            var heard = new List<string>();
            string at = "";
            try
            {
                foreach (TexHolderCase c in cases)
                {
                    at = c.What;
                    var wrong = new List<string>();
                    heard.Clear();
                    log.Tap = heard.Add;
                    try
                    {
                        for (int k = 0; k < 4; k++) c.Ask();
                        AllocMark before = AllocMark.Start();
                        for (int k = 0; k < 16; k++) c.Ask();
                        long bytes = before.Delta();
                        if (RefsOf(c.Resref) != 0) wrong.Add("the full table gave it a slot");
                        if (bytes != 0) wrong.Add($"{bytes} bytes allocated by 16 refused asks");
                        if (c.GaveUp?.Invoke() == true) wrong.Add("a refusal is taken for a texture that will never come");
                        table.Open(1);
                        c.Ask();
                        if (RefsOf(c.Resref) != 1) wrong.Add($"with a slot open it holds {RefsOf(c.Resref)} references, not 1");
                        c.Ask();
                        if (RefsOf(c.Resref) != 1) wrong.Add($"asked once more it holds {RefsOf(c.Resref)} references, not 1");
                    }
                    finally
                    {
                        c.Drop();
                        Forget(c.Resref);
                        table.Fill();
                        log.Tap = tap;
                    }
                    if (heard.Count != 0) wrong.Add($"said \"{heard[0]}\"");
                    check.Expect(wrong.Count == 0, $"{c.What}: {string.Join("; ", wrong)}");
                }
                at = "the area's environment map";
                AlloyEnvMap.FullTableSelfCheck(check, log, table);
                at = "a part's environment map";
                AlloyEnvMap.ReflectedSelfCheck(check, table);
            }
            catch (Exception e) { check.Expect(false, $"{at} threw -- {e}"); }
            finally
            {
                table.Dispose();
                check.Expect(table.GaveBack, "a texture of the check still holds a slot past the session's never-used mark");
            }
            log.Info(check.Ok ? $"TexRegistry.FullHoldersSelfCheck: passed ({cases.Length + 1} holders)" : "TexRegistry.FullHoldersSelfCheck: FAILED");
        }
    }

    internal static unsafe partial class DbGui
    {
        internal static TexHolderCase EnvMapHolder()
        {
            const string name = "cx_tfh_genv";
            const int o = SceneDb.MaxObjects - 1;
            string? had = SceneDb.ObjEnvMap[o];
            return new("a named environment map", name,
                () => { SceneDb.ObjEnvMap[o] = name; EnvTexOf(o, false); },
                () => { SceneDb.ObjEnvMap[o] = had; AlloyEnvMap.DropForCheck(name); });
        }
    }
}

namespace CX.Alloy
{
    using CX.Alloy.Db;
    using CX.Alloy.Mdl;

    public sealed unsafe partial class AlloyRenderer
    {
        internal static TexHolderCase FlowMapHolder()
        {
            const string name = "cx_tfh_flow";
            var s = new VkFluidWaterState();
            return new("the fluid flow map", name, () => VkFluidResolveFlowMapTex(s, name),
                       () => { if (s.FlowMapCache.Remove(name, out TexId id)) TexRegistry.Release(id); });
        }
    }

    internal static unsafe partial class Halos
    {
        internal static TexHolderCase FlareHolder()
        {
            const string name = "cx_tfh_flare";
            return new("the flares", name, () => TexName(name),
                       () => { if (_st.Textures.Remove(name, out TexId id)) TexRegistry.Release(id); });
        }
    }

    internal static partial class TextAtlas
    {
        internal static TexHolderCase FontHolder()
        {
            const string name = "cx_tfh_font";
            var p = new TextFontBake.PendingAtlas { Font = new TextFont(), Resref = name };
            TextFontBake.PendingAtlas[] others = [.. TextFontBake.Pending];
            TextFontBake.Pending.Clear();
            int refusedWait = 0;
            return new("the bitmap fonts", name,
                () =>
                {
                    if (TextFontBake.Pending.Count == 0) TextFontBake.Pending.Add(p);
                    Pump();
                    if (_tex[name].IsNull) refusedWait = p.Waited;
                },
                () =>
                {
                    TextFontBake.Pending.Clear();
                    TextFontBake.Pending.AddRange(others);
                    if (_tex.Remove(name, out TexId id)) TexRegistry.Release(id);
                },
                () => refusedWait != 0);
        }
    }

    internal static unsafe partial class GobGlow
    {
        internal static TexHolderCase GlowHolder()
        {
            const string name = "cx_tfh_glow";
            var s = new GobGlowState();
            return new("the highlight glow", name, () => HoldTexture(s, name), () => HoldTexture(s, ""), () => NeverDraws(s));
        }
    }

    internal static unsafe partial class FrameSnapshot
    {
        internal static TexHolderCase NoiseHolder()
        {
            if (!_ownNoise.IsNull) TexRegistry.Release(_ownNoise);
            _ownNoise = default;
            TexRegistry.Forget(NoiseResref);
            int fixedNoise = HeldInputs.S.Noise;
            HeldInputs.S.Noise = 0;
            return new("the water's noise", NoiseResref, () => OwnNoise(),
                       () => { TexRegistry.Release(_ownNoise); _ownNoise = default; HeldInputs.S.Noise = fixedNoise; });
        }
    }

    internal static unsafe partial class EmitterSim
    {
        internal static TexHolderCase EmitterHolder(ExtenderLog log)
        {
            const string name = "cx_tfh_emit";
            const int part = SceneDb.MaxParts - 1;
            ModelDef? hadModel = SceneDb.PartModel[part];
            int hadNode = SceneDb.PartNode[part];
            var said = _noTexSaid;
            ExtenderLog? hadLog = _log;
            _log = log;
            _noTexSaid = new NoTexSaidState();
            var model = new ModelDef { Name = "cx_tfh_model", Nodes = [new NodeDef { Emitter = new EmitterDef { Texture = name } }] };
            var slot = new Slot { Part = part };
            return new("the emitters", name,
                () =>
                {
                    SceneDb.PartModel[part] = model;
                    SceneDb.PartNode[part] = 0;
                    TexOf(ref slot, part);
                    if (slot.Tex == 0) NoteNoTexture(ref slot);
                },
                () =>
                {
                    SceneDb.PartModel[part] = hadModel;
                    SceneDb.PartNode[part] = hadNode;
                    TexRegistry.Release(new TexId(slot.Tex));
                    _noTexSaid = said;
                    _log = hadLog;
                });
        }
    }

    internal static unsafe partial class Weather
    {
        internal static TexHolderCase StormHolder()
        {
            const string name = "cx_tfh_storm";
            var c = new StormColorState { PanelTexName = name, PanelTexPending = true };
            return new("the lightning's colour", name,
                () =>
                {
                    if (!c.PanelTexPending) return;
                    SwapWatchedTex(ref c.PanelTexId, c.PanelTexName, false);
                    RecomputePublishedTint(c, NoKnobColor);
                },
                () => TexRegistry.Release(c.PanelTexId), () => !c.PanelTexPending);
        }
    }

    internal static unsafe partial class AlloyEnvMap
    {
        internal static void DropForCheck(string name)
        {
            if (_named.Held.Remove(name, out TexId id)) TexRegistry.Release(id);
        }

        /// <summary>The area's environment map on a full table: neither given up for the fallback nor called missing. Oracle:
        /// names no archive holds, failed by the check, and the engine's rule (the fallback for a name that does not load).</summary>
        internal static void FullTableSelfCheck(Checker check, ExtenderLog log, TexRegistry.FullTable table)
        {
            const string own = "cx_tfh_sky", next = "cx_tfh_sky2";
            Attach(log);
            (bool armed, bool missing, bool onFallback) = (_armed, _missing, _onFallback);
            (long adopts, long fallbacks, long failures) = (_adopts, _fallbacks, _failures);
            byte* hadWanted = stackalloc byte[ResRefBytes];
            RustHost.P19SceneEnvMapCopyResref(_wanted, ResRefBytes, hadWanted);
            TexRegistry.Release(_held.Tex);
            _held.Tex = default;
            table.Fill();
            var heard = new List<string>();
            Action<string>? tap = log.Tap;
            try
            {
                _armed = true;
                log.Tap = heard.Add;
                Ask(own);
                for (int k = 0; k < 4; k++) Step();
                AllocMark before = AllocMark.Start();
                for (int k = 0; k < 16; k++) Step();
                long bytes = before.Delta();
                bool kept = _held.Name == own && !_onFallback && !_missing;
                bool quiet = heard.Count == 0;
                TexId loaded = table.OpenFor(own);
                Step();
                Step();
                TexRegistry.Release(loaded);
                int refs = TexRegistry.RefsOf(own);
                bool given = refs == 1 && _held.Name == own && !_onFallback;

                // the area's own map does not load, and the table refuses the fallback at first
                TexRegistry.Fail(_held.Tex.Index, "the check failed it");
                table.Fill();
                Step();
                table.Fill();
                Step();
                bool waits = _held.Tex.IsNull && _onFallback && !_missing && _held.Name == FallbackResref;
                loaded = table.OpenFor(FallbackResref);
                Step();
                TexRegistry.Release(loaded);
                bool fallback = TexRegistry.RefsOf(FallbackResref) == 1 && _onFallback && !_missing;
                TexRegistry.Fail(_held.Tex.Index, "the check failed it");
                bool quietStill = heard.Count == 0;
                Step();
                Step();
                bool saidOnce = heard.Count == 1 && _missing;

                // the next area's map, refused again, lets go of the last one's
                table.Fill();
                Ask(next);
                Step();
                bool nextWaits = _held.Name == next && !_onFallback && !_missing;

                log.Tap = tap;
                check.Expect(kept, "a full table: the area's own environment map is given up, or called missing");
                check.Expect(quiet, $"a full table: said \"{(heard.Count > 0 ? heard[0] : "")}\"");
                check.Expect(bytes == 0, $"a full table: {bytes} bytes allocated by 16 frames that wait for the environment map");
                check.Expect(given, $"a slot opened, and the area's own environment map holds {refs} references, name \"{_held.Name}\"");
                check.Expect(waits, "the area's map failed to load, and the refused fallback is not waited for");
                check.Expect(fallback, "the refused fallback is not taken once a slot opens");
                check.Expect(quietStill && saidOnce, $"with neither map loading, {heard.Count} lines said, not one");
                check.Expect(nextWaits, "the next area's refused environment map is given up, or called missing");
            }
            finally
            {
                log.Tap = tap;
                TexRegistry.Release(_held.Tex);
                _held.Tex = default;
                TexRegistry.Forget(own);
                TexRegistry.Forget(next);
                TexRegistry.Forget(FallbackResref);
                RustHost.P19SceneEnvMapCopyResref(hadWanted, ResRefBytes, _wanted);
                (_armed, _missing, _onFallback) = (armed, missing, onFallback);
                (_adopts, _fallbacks, _failures) = (adopts, fallbacks, failures);
                _dirty = true;
            }
        }

        /// <summary>Which map a part reflects by the name it gives, and when that is settled. Oracle: the engine's rule
        /// (<c>RenderEnvironmentMapped</c> @0x551040), over textures the check lands and fails itself.</summary>
        internal static void ReflectedSelfCheck(Checker check, TexRegistry.FullTable table)
        {
            const string area = "cx_tfh_area", own = "cx_tfh_own", none = "cx_tfh_none";
            (bool armed, bool missing, TexId had) = (_armed, _missing, _held.Tex);
            bool Is(string? name, bool main, TexId want, bool settled)
                => Reflected(name, main, out TexId map, out bool final) && map == want && final == settled;
            try
            {
                TexId sky = table.OpenFor(area);
                (_armed, _missing, _held.Tex) = (true, false, sky);
                check.Expect(Is(null, false, sky, true) && Is("Default", false, sky, true), "a part that names no map does not reflect the area's");
                table.Open(2);
                check.Expect(!Reflected(own, false, out _, out _) && TexRegistry.RefsOf(own) == 0, "a worker acquired a map");
                _named.Held[own] = TexRegistry.AllocForCheck(own);   // nothing loads here: an acquire would fail at once
                check.Expect(Is(own, true, sky, false) && Is(own, false, sky, false), "the area's map does not stand in for one that loads");
                TexRegistry.Land(Named(own), 0xF4F00001u, 1, 0xF4F00002u);
                check.Expect(Is(own, false, Named(own), true) && Is(own.ToUpperInvariant(), true, Named(own), true) && TexRegistry.RefsOf(own) == 1,
                             "a map that landed is not what the parts that name it reflect");
                check.Expect(Reflected(none, true, out _, out _) && TexRegistry.RefsOf(none) == 1, "the game thread did not acquire a map");
                TexRegistry.Fail(Named(none).Index, "the check failed it");
                check.Expect(Is(none, false, sky, true), "the area's map does not stand in for good for one that does not load");
            }
            finally
            {
                DropForCheck(own);
                DropForCheck(none);
                TexRegistry.Release(_held.Tex);
                (_armed, _missing, _held.Tex) = (armed, missing, had);
                foreach (string name in (string[])[area, own, none]) TexRegistry.Forget(name);
            }
        }

        /// <summary>The area's environment map refused by the device: the fallback stands in, the area's own takes its place
        /// back by itself, and a file that is not there is given up. Oracle: the engine's rule, as above.</summary>
        internal static void RefusedSelfCheck(Checker check, ExtenderLog log, Action<string> file, Action<int> refuse, Action frame)
        {
            const string own = "cx_tag_sky", none = "cx_tag_none";
            Attach(log);
            (bool armed, bool missing, bool onFallback, TexId had, string name) = (_armed, _missing, _onFallback, _held.Tex, _held.Name);
            (long adopts, long fallbacks, long failures) = (_adopts, _fallbacks, _failures);
            byte* hadWanted = stackalloc byte[ResRefBytes];
            RustHost.P19SceneEnvMapCopyResref(_wanted, ResRefBytes, hadWanted);
            (_held.Tex, _held.Own) = (default, default);
            try
            {
                _armed = true;
                file(own); file(FallbackResref);
                Ask(own);
                Step();
                refuse(1); frame(); Step(); frame(); Step();
                check.Expect(_onFallback && _held.Name == FallbackResref && TexRegistry.Resident(_held.Tex) && TexRegistry.RefsOf(own) == 1,
                             $"the area's environment map was refused: {_held.Name} stands in, {TexRegistry.StateOf(_held.Tex)}, and the area's is held {TexRegistry.RefsOf(own)} times");
                for (int k = 0; k < 40 && _onFallback; k++) { frame(); Step(); }
                check.Expect(!_onFallback && _held.Name == own && TexRegistry.Resident(_held.Tex) && TexRegistry.RefsOf(own) == 1 && TexRegistry.RefsOf(FallbackResref) == 0,
                             $"the area's environment map came back, and {_held.Name} is drawn: held {TexRegistry.RefsOf(own)} times, the fallback {TexRegistry.RefsOf(FallbackResref)}");
                Ask(none);
                Step(); frame(); Step(); frame(); Step();
                check.Expect(_onFallback && !_missing && _held.Own.IsNull && TexRegistry.RefsOf(own) == 0, "an environment map no archive holds is waited for");

                // an area is left while its map is still away
                Ask(own);
                Step(); TexRegistry.QueueReset(own); frame(); refuse(1); frame(); Step();
                bool away = !_held.Own.IsNull;
                Ask(none);
                Step();
                check.Expect(away && _held.Own.IsNull && TexRegistry.RefsOf(own) == 0, $"the last area's map, still away {away}, is held on to");
            }
            finally
            {
                TexRegistry.Release(_held.Tex); TexRegistry.Release(_held.Own);
                (_held.Tex, _held.Own, _held.Name) = (had, default, name);
                RustHost.P19SceneEnvMapCopyResref(hadWanted, ResRefBytes, _wanted);
                (_armed, _missing, _onFallback) = (armed, missing, onFallback);
                (_adopts, _fallbacks, _failures) = (adopts, fallbacks, failures);
                _dirty = true;
            }
        }

        private static void Ask(string name)
        {
            byte* n = stackalloc byte[ResRefBytes];
            for (int i = 0; i < ResRefBytes; i++) n[i] = i < name.Length ? (byte)name[i] : (byte)0;
            Want(n);
        }
    }
}

namespace CX.Services.Radial
{
    using CX.Alloy.Db;

    internal static partial class RadialIconsPlt
    {
        internal static TexHolderCase IconHolder()
        {
            const string name = "cx_tfh_icon";
            bool gaveUp = false;
            return new("the radial icons", name,
                () => { Pair(name, out bool absent); if (!_byResref.ContainsKey(name)) gaveUp |= absent; },
                () => { if (_byResref.Remove(name, out TexId id)) TexRegistry.Release(id); }, () => gaveUp);
        }
    }
}
