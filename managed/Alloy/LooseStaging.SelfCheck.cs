using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Two binds of a depth program inside one frame: one view's block, then another's; and
/// one whose pass was given up. Oracle: the hand-written views and arena offsets, and the block's own bytes read back out of
/// the arena.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A depth program as <c>VkProgOf</c> leaves one that declares the view alone: its block as Rust
    /// fills it.</summary>
    private static VkProg LooseStagingProg()
        => new() { Label = "Depth", BlockBytes = 64, LooseDev = _vkc.ArenaKey, Loose = RustHost.LooseAdd(_vkc.ArenaKey, "Depth", [new LooseMember("uVP", 0, 64, 0)], 64) };

    /// <summary>One bind of <paramref name="p"/> under view <paramref name="vp"/>: the arena offset it got.</summary>
    private static int LooseStagingBind(VkProg p, in Matrix4x4 vp)
    {
        int[] viewport = [0, 0, 640, 480];
        fixed (int* v = viewport) return VkStageLoose(p, in vp, v, 1f, 100f);
    }

    internal static bool LooseStagingSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.LooseStaging.SelfCheck");
        int frameWas = _frameSeq;
        // an arena of the check's own: the goldens' device closed the one it had when it went
        VkColourState keep = _vkc;
        _vkc = new VkColourState();
        _frameSeq = 11;
        VkArenaRewind();
        VkProg p = LooseStagingProg();
        Matrix4x4 a = Matrix4x4.CreateTranslation(1f, 2f, 3f), b = Matrix4x4.CreateTranslation(9f, 8f, 7f);

        int first = LooseStagingBind(p, in a);
        int again = LooseStagingBind(p, in a);
        int other = LooseStagingBind(p, in b);
        check.Expect(first >= 0 && again == first, $"a second bind of the same view took a second slice ({first}, {again})");
        check.Expect(other >= 0 && other != first, $"a second view inside one frame shared the first view's slice at {other}");
        ReadOnlySpan<float> mine = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, float>(_vkc.ArenaBytes.Slice(other, 64));
        check.Expect(mine[12] == 9f && mine[13] == 8f && mine[14] == 7f,
                     $"the second view's slice holds the second view ({mine[12]}, {mine[13]}, {mine[14]})");
        ReadOnlySpan<float> held = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, float>(_vkc.ArenaBytes.Slice(first, 64));
        check.Expect(held[12] == 1f && held[13] == 2f && held[14] == 3f,
                     $"the first view's slice was written over by the second ({held[12]}, {held[13]}, {held[14]})");
        check.Expect(_vkc.LooseChanges == 1 && _vkc.LooseChangeNote.Contains("Depth uVP at byte 50"),
                     $"the change inside the frame was counted and named: {_vkc.LooseChanges}, {_vkc.LooseChangeNote}");

        // a new frame is a new arena: the program's memo of an offset in the old one must not answer for it
        _frameSeq = 12;
        VkArenaRewind();
        int next = LooseStagingBind(p, in b);
        check.Expect(next == 0, $"the first bind of a new frame did not start the arena over ({next})");

        // a pass given up uploads nothing it staged: the next one's upload starts where the arena ends, and its bind is inside it
        VkWorldAbandon(next);
        int upload = _vkc.ArenaUsed, retaken = LooseStagingBind(p, in b);
        check.Expect(retaken >= upload, $"a block of a pass given up, at {next}, was bound at {retaken} by a pass that uploads from {upload} on");
        // one given up with nothing staged takes no block an earlier pass uploaded
        VkWorldAbandon(_vkc.ArenaUsed);
        int kept = LooseStagingBind(p, in b);
        check.Expect(kept == retaken, $"a pass given up empty cost the block of the pass before it ({retaken}, then {kept})");

        RustHost.cxrs_alloy_loose_remove(p.LooseDev, p.Loose);
        _frameSeq = frameWas;
        _vkc = keep;
        log.Info(check.Ok ? "AlloyRenderer.LooseStaging.SelfCheck: passed" : "AlloyRenderer.LooseStaging.SelfCheck: FAILED -- see above");
        return check.Ok;
    }
}
