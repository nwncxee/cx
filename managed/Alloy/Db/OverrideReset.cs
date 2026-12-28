using System;
using System.Collections.Generic;

namespace CX.Alloy.Db;

/// <summary>A server set or cleared an override, so a name resolves to other files. What CX read and built from the
/// name's <c>.mtr</c> and <c>.txi</c> is read and worked out again, as the engine's own material refresh does; the
/// textures themselves are <see cref="TexRegistry"/>'s. A shadow caster's mask follows both. A <c>.mtr</c> that lands
/// after something was built from its name is the same change and takes the same path.</summary>
internal static class OverrideReset
{
    /// <summary>Frames between two reads of a <c>.mtr</c> that exists and could not be read.</summary>
    private const int RetryEvery = 15;
    /// <summary>Reads of one such <c>.mtr</c> before the reset gives up on it and the old material stands.</summary>
    private const int RetryLimit = 240;
    /// <summary>Names read again in one frame, so a burst of unreadable files spends a bounded share of it.</summary>
    private const int RetryPerTick = 8;

    /// <summary>An unread name's read count once it has been read or given up on while its turn is still queued.</summary>
    private const int Settled = -1;

    /// <summary>The reset's working sets and its unread names, one owner.</summary>
    private sealed class ResetState
    {
        /// <summary>The names whose material was there before the reset or is there now.</summary>
        public readonly HashSet<string> Changed = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>The names whose <c>.mtr</c> could not be read, each with the reads it has had, or <see cref="Settled"/>.</summary>
        public readonly Dictionary<string, int> Unread = new(StringComparer.OrdinalIgnoreCase);
        /// <summary><see cref="Unread"/>'s names, each once, in the order they are read again: a name that fails goes to the back.</summary>
        public readonly Queue<string> Turns = new();
        /// <summary>The names whose <c>.mtr</c> landed after something was built from them, for the next tick.</summary>
        public readonly HashSet<string> Late = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Normal streaming textures whose arrival changed a caster's mask routing this tick.</summary>
        public readonly List<TexId> StreamMasks = new(32);
        public int Frame;
    }

    private static ResetState _s = new();

    /// <summary>For a self-check: a reset with nothing waiting, and the session's back again.</summary>
    internal static object TakeForCheck() { ResetState had = _s; _s = new ResetState(); return had; }
    internal static void PutBackForCheck(object had) => _s = (ResetState)had;

    /// <summary>Game thread, from the registry's reset edge once its own slots are reloading, outside its lock.
    /// <paramref name="reloaded"/>: the registry reloaded a live slot, whose image every caster's mask follows.</summary>
    internal static void Apply(HashSet<string> names, bool reloaded)
    {
        ResetState s = _s;
        s.Changed.Clear();
        foreach (string name in names)
        {
            Seam.TexSeam.ForgetTxi(name);
            Settle(s, name, 0);
        }
        Rederive(s, reloaded);
    }

    /// <summary>Game thread, from the material feed: <paramref name="name"/>'s <c>.mtr</c> landed after something built from
    /// the name was told it had not been read, so the next tick works it out again with that frame's other changes.</summary>
    internal static void Landed(string name) => _s.Late.Add(name);

    /// <summary>Once a frame, from the registry's tick: read again the materials whose turn it is, work out again the ones
    /// that landed late, and follow a watched mask that landed or failed. Allocation-free.</summary>
    internal static void Tick()
    {
        MaterialRows.Sync();
        ResetState s = _s;
        bool landed = TexRegistry.TakeMaskLanded();
        bool streamMoved = TexRegistry.TakeStreamMaskChanged(s.StreamMasks);
        s.Changed.Clear();
        if (s.Turns.Count > 0 && ++s.Frame % RetryEvery == 0)
            for (int k = Math.Min(RetryPerTick, s.Turns.Count); k > 0; k--)
            {
                string name = s.Turns.Dequeue();
                s.Unread.Remove(name, out int reads);
                if (reads != Settled) Settle(s, name, reads + 1);
            }
        if (s.Late.Count > 0)
        {
            foreach (string name in s.Late) s.Changed.Add(name);
            s.Late.Clear();
        }
        bool full = landed || s.Changed.Count > 0;
        Rederive(s, landed);
        if (streamMoved && !full) CasterPass.NotifyStreamMasks(s.StreamMasks);
        s.StreamMasks.Clear();
    }

    /// <summary>Game thread: <see cref="MaterialRows"/> reads another table than <paramref name="was"/>, and what is drawn by the rows that
    /// differ takes its material again. A tile keeps the meshes it was merged into until its model is loaded anew.</summary>
    internal static void RowsMoved(MaterialRows.Table? was)
    {
        var which = new HashSet<int>();
        if (DrawRecipe.RowsMoved(was, which) == 0) return;
        PartTree.Rewrite(which);
        CasterPass.ListChanged();
        CasterPass.ShadowInvalidate();
    }

    /// <summary>Read <paramref name="name"/>'s material again: a change goes on <see cref="ResetState.Changed"/>, a
    /// file that could not be read back on the unread list, until <see cref="RetryLimit"/> reads.</summary>
    private static void Settle(ResetState s, string name, int reads)
    {
        if (MtrDef.Reset(name, out bool pending)) { s.Changed.Add(name); Drop(s, name); return; }
        if (!pending) { Drop(s, name); return; }
        if (reads < RetryLimit)
        {
            if (s.Unread.TryAdd(name, reads)) s.Turns.Enqueue(name);
            else s.Unread[name] = reads;
            return;
        }
        Drop(s, name);
        DrawRecipe.Log?.Always($"OverrideReset: '{name}'.mtr still could not be read after {reads} tries -- "
                             + "its parts keep the material they had");
    }

    /// <summary>Take <paramref name="name"/> off the unread list; its queued turn, if it has one, passes without a read.</summary>
    private static void Drop(ResetState s, string name)
    {
        if (s.Unread.ContainsKey(name)) s.Unread[name] = Settled;
    }

    /// <summary>Work out again everything built from the changed materials, and re-stage the shadow masks when
    /// that, or <paramref name="masks"/>, moved one.</summary>
    private static void Rederive(ResetState s, bool masks)
    {
        if (s.Changed.Count > 0)
        {
            int recipes = DrawRecipe.Refresh(s.Changed), parts = PartTree.Refold(s.Changed);
            Particles.MaterialsReset(s.Changed);
            DrawRecipe.Log?.Info($"OverrideReset: {string.Join(", ", s.Changed)} -- {recipes} recipe(s) and {parts} part(s) "
                               + "take the material as it reads now");
            masks = true;
        }
        if (!masks) return;
        // A standing caster staging keeps the mask it resolved, and a cached shadow the mask it baked.
        CasterPass.ListChanged();
        CasterPass.ShadowInvalidate();
    }
}
