using System;
using System.IO;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy;

internal static unsafe partial class ModelFeed
{
    /// <summary>Which refusals stand: that of a file the parser read, while the file is the one it read.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ModelFeed.SelfCheck");
        string path = Path.Combine(Path.GetTempPath(), $"cx-modelfeed-{Environment.ProcessId}.mdl");
        // no engine here, so the tokens are made by hand as Locate makes them
        Token Now(uint r0 = 3) => new()
        {
            Name = "sc", Type = MdlResType, R0 = r0,
            Loc = new TexLocation(KindLoose, 0, path, 0, -1, -1, false, MdlResType), Stamp = TexRegistry.LooseStamp(path),
        };
        var source = new Source();
        var hint = MdlParser.MaterialHint;
        try
        {
            File.WriteAllText(path, "newmodel sc\nbeginmodelgeom sc\nendmodelgeom sc\n");
            Token refused = Now();
            check.Expect(source.Parse(refused, out string? why) == null && why != null, "a file with no node was taken for a model");
            check.Expect(source.StillRefused(refused, Now()), "the same file is asked for again and its refusal does not stand");
            check.Expect(!source.StillRefused(refused, Now(r0: 4)), "the refusal stands for a resource of another id");
            File.WriteAllText(path, "newmodel sc\nbeginmodelgeom sc\nnode dummy sc\nparent NULL\nendnode\nendmodelgeom sc\n");
            check.Expect(!source.StillRefused(refused, Now()), "the refusal stands for a file that was saved since");
            check.Expect(source.Parse(Now(), out _) != null, "the mended file is refused");
            File.WriteAllText(path, "newmodel sc\nbeginmodelgeom sc\nnode trimesh sc\nparent NULL\nbitmap sc\nverts 3\n0 0 0\n1 0 0\n0 1 0\n"
                                  + "tverts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 1 0 1 2 1\nendnode\nendmodelgeom sc\n");
            Token asked = Now();
            MdlParser.MaterialHint = static _ => throw new InvalidOperationException("self-check: no answer");
            check.Expect(source.Parse(asked, out why) == null && why != null, "a question without an answer made a model");
            check.Expect(!source.StillRefused(asked, Now()), "a file is refused for good for what the host could not answer");
            File.Delete(path);
            Token gone = Now();
            check.Expect(source.Parse(gone, out _) == null && !source.StillRefused(gone, Now()), "a file nobody could read is refused for good");
        }
        finally { MdlParser.MaterialHint = hint; File.Delete(path); }
        return check.Ok;
    }
}
