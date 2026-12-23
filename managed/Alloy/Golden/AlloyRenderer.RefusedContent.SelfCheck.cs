using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A content pair whose fragment half the compiler refuses is asked for by every batch that wants it, and is said
    /// once. Oracle: the lines this class logs, counted. Turns red when the refusal is not remembered for the pair's
    /// build.</summary>
    internal static void RefusedContentSelfCheck(VkBackend vk, Checker check)
    {
        const string Vs = "cx_sc_refused_vs", Fs = "cx_sc_refused_fs";
        var heard = new List<string>();
        (ExtenderLog? log, VkColourState colour) = (_log, _vkc);
        try
        {
            _log = new ExtenderLog { Tap = heard.Add };
            _vkc = new VkColourState { Dev = vk };
            (bool settled, int asks) = HostedFixture.Over(
                n => n switch
                {
                    Vs => ContentStage.Stock.Vs,
                    Fs => ContentStage.FixtureText("cx_fixcutpre")!.Replace("discard;", "discard; FragmentColor.r = cxNoSuchName;"),
                    _ => ContentStage.FixtureText(n),
                },
                () =>
                {
                    int feat = ContentPrograms.Register(Db.MtrDef.Parse(Encoding.ASCII.GetBytes($"customshadervs {Vs}\ncustomshaderfs {Fs}\n"), "selfcheck"));
                    ContentPrograms.Want(feat);
                    ContentPrograms.EnsureWanted();
                    if (!ContentPrograms.AskReady(feat)) return (false, 0);
                    bool compiling = true;
                    for (int i = 0; compiling && i < 3000; i++)
                    {
                        if (VkContent(feat, ContentVariant.Forward, out compiling) != null) return (false, i);
                        if (compiling) BlockingWait.Sleep(10, "a self-check, before any frame");
                    }
                    int more = 0;
                    for (; more < 3; more++) VkContent(feat, ContentVariant.Forward, out _);
                    return (!compiling, more);
                });
            check.Expect(settled, "the pair with a name of its own making was not refused");
            int said = heard.Count(l => l.Contains("NOT RUN", StringComparison.Ordinal));
            check.Expect(said == 1, $"a refused content program was said {said} times over {asks + 1} asks");
        }
        finally { (_log, _vkc) = (log, colour); }
    }
}
