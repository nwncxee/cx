using System;
using CX.Framework;
using CX.Graphics.Rhi;

using static CX.Alloy.AlloyRenderer;

namespace CX.Alloy;

/// <summary>PROGRAM BUILD: link the Alloy stages -- fullbright, depth, lit and water -- from the embedded
/// text or a content override, and rebuild from the embedded text whenever an override fails a
/// <see cref="ShaderContract"/> predicate. Cold: once per program per context. An ADR 0014 module, not a
/// partial: it owns the program handles and uniform locations, reaching renderer state through static use.</summary>
internal static unsafe class Programs
{
    /// <summary>What the program build holds for the resource chain now loaded. The module edge replaces it, so
    /// no name or latch from the chain that is gone survives as a field nobody remembered to clear.</summary>
    internal sealed class ProgramsState
    {
        /// <summary>The spliced programs were built against a resource chain that is gone. Every program carrying
        /// a <c>// $VANILLA</c> region compiles ONCE from whatever the chain held then, so without this a session
        /// keeps the first server's display hooks (or main-menu stock stand-ins) running on the next one. Set on
        /// module unload/entry and NWSync content edges, acted on by <see cref="DropSpliced"/> inside the bracket.</summary>
        public bool SpliceStale;

        /// <summary>When <see cref="SpliceStale"/> fires on a content edge or <c>alloy.native</c> toggle while
        /// recipes are still live (not a module unload), keep <c>Wanted</c>/<c>WaterWanted</c>/<c>BlendWanted</c>
        /// so already-interned content materials rebuild immediately.</summary>
        public bool SpliceKeepWanted;

        /// <summary>Dev hot-reload modified a <c>.shd</c> file: rebuild Vulkan scene/content/post programs inside the next
        /// frame's record bracket.</summary>
        public volatile bool ShaderReloadWanted;
    }

    /// <summary>The program build's one lifetime owner.</summary>
    internal static ProgramsState State = new();

    /// <summary>Flag spliced programs stale for the next bracket. A module unload (<paramref name="keepWanted"/> =
    /// false) dominates an earlier content-edge flag so retired recipes do not stay marked wanted.</summary>
    internal static void MarkSpliceStale(bool keepWanted)
    {
        if (!keepWanted)
        {
            State.SpliceStale = true;
            State.SpliceKeepWanted = false;
        }
        else if (!State.SpliceStale)
        {
            State.SpliceStale = true;
            State.SpliceKeepWanted = true;
        }
    }

    /// <summary>Delete every program that splices content and clear its failure latch, so each rebuilds
    /// on its next use from the module now loaded. Inside the bracket, which is why the edge only sets the
    /// flag. The fullbright and depth programs splice nothing and stay.</summary>
    internal static void DropSpliced(bool keepWanted = false, bool dropVk = true)
    {
        bool reload = State.ShaderReloadWanted;
        State = new ProgramsState { ShaderReloadWanted = reload };
        RustHost.ShdStub = false;
        Unseen.Undress();
        ResLocate.ClearPaths();
        // grass splices content too; its stages rebuild from the module now loaded
        // the native stages' images and passes first: the hosts below re-attach their programs to them as they rebuild
        StageResources.DropAll();
        PostStack.DropSpliced();
        SkyStage.DropPrograms();
        ContentPrograms.DropSpliced(keepWanted);
        ShaderResource.ClearCache();
        GuiPassVk.RequestReload();
        if (dropVk) AlloyRenderer.VkDropSpliced();
        _log?.Info("AlloyRenderer: module/content chain changed (or alloy.native was edited) -- the spliced programs "
                 + "(lit, content pairs, water, grass, post, sky) and the native stages' images and passes are dropped "
                 + "and rebuild from this module's resource chain");
    }

    /// <summary>What the owned stages ask of the driver beyond its guaranteed floor: three vertex-stage SSBO
    /// blocks (draw, draw index, bones; floor 0) and the fragment sampler budget the lit stage declares. The
    /// bind sites spend units 0..15; past them the lit stage claims by <c>layout(binding)</c> up to the
    /// fluid ground-wetness clipmap, so the honest need is that plus one.</summary>
    internal static readonly int LitUnitsNeed = (int)TextureSlots.FluidGroundWet + 1;
    /// <summary>...and what the SOFT SUN filter asks on top: two more, for the raw cascade views, the highest
    /// units Alloy binds. A program built without the define
    /// (<c>cx_core::alloy::shader::edits</c>) never declares the two samplers, and its sun falls back to the fixed cross.</summary>
    internal static readonly int SunSoftUnitsNeed = (int)TextureSlots.SunShadowDynRaw + 1;

    /// <summary>The define that compiles the sun's blocker search and disc into a stage. It lives in
    /// <c>cx_ownlit_head.glsl</c>, so a dumped stage and any override built from one carry it.</summary>
    internal const string SunSoftDefine = "#define CX_SUN_SOFT 1";

    /// <summary>...and what the SKY-VISIBILITY term asks: one more, the highest unit Alloy binds. A driver
    /// short of it keeps the lit program -- <see cref="WithoutSkyView"/> takes the define out so the map is
    /// never declared -- and the area ambient fills an alley as vanilla does.</summary>
    internal static readonly int SkyViewUnitsNeed = (int)TextureSlots.SkyMap + 1;

    /// <summary>The define that compiles the sky-visibility term into a stage. It lives in
    /// <c>cx_ownlit_head.glsl</c>, so a dumped stage and any override built from one carry it.</summary>
    internal const string SkyViewDefine = "#define CX_SKY_VIEW 1";

    /// <summary><paramref name="fs"/> with <see cref="SkyViewDefine"/> commented out: <c>CxSkyView</c>
    /// compiles to a constant 1 and <c>uSkyMap</c> is not declared, which is what a driver short of
    /// <see cref="SkyViewUnitsNeed"/> units needs in order to link the lit program at all.</summary>
    internal static string WithoutSkyView(string fs)
        => fs.Replace(SkyViewDefine, "// the sky-visibility term is OFF -- too few fragment texture units for its map");
}
