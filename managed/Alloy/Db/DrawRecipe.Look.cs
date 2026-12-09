using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Services.Plugins.Host;

namespace CX.Alloy.Db;

/// <summary>Each recipe's two look lanes, as the cx.look classifier (<see cref="LookHost"/>) answered them when the
/// recipe's class settled. CX reads nothing in them: the record carries them (<c>CxDraw.leaf.xy</c>) to the cx.shader
/// slots of the plugin that wrote them. Kept out of <c>DrawRecipe.cs</c> so upstream merges meet one call per hook.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>Each recipe's lanes, written where its record's <c>leaf.x</c> and <c>leaf.y</c> go.</summary>
    private static readonly uint[] _lookX = new uint[Max], _lookY = new uint[Max];

    /// <summary>Recipe <paramref name="r"/>'s first look lane (record <c>leaf.x</c>), 0 for none.</summary>
    internal static uint LookX(int r) => (uint)r < Max ? _lookX[r] : 0u;
    /// <summary>Recipe <paramref name="r"/>'s second look lane (record <c>leaf.y</c>), 0 for none.</summary>
    internal static uint LookY(int r) => (uint)r < Max ? _lookY[r] : 0u;

    /// <summary>A freshly allocated recipe carries no look.</summary>
    private static void ResetLook(int r)
    {
        _lookX[r] = 0;
        _lookY[r] = 0;
    }

    /// <summary>The look lanes packed, so a reclassify can tell whether either moved.</summary>
    private static ulong LookKey(int r) => _lookX[r] | (ulong)_lookY[r] << 32;

    /// <summary>Re-ask recipe <paramref name="r"/>'s look lanes after its class settled. Game thread, cold.</summary>
    private static void ClassifyLook(int r)
    {
        MeshDef? mesh = _mesh[r];
        ModelDef? model = _model[r];
        if (!LookHost.Active || mesh == null || model == null || (uint)_node[r] >= (uint)model.Nodes.Length)
        {
            ResetLook(r);
            return;
        }
        RecipeFlag f = _flags[r];
        TexId diffuse = Tex(r, 0);
        TexCoverage cov = TexRegistry.Coverage(diffuse);
        uint flags = ((f & RecipeFlag.Lit) != 0 ? LookHost.FlagLit : 0)
                   | ((f & RecipeFlag.Wash) != 0 ? LookHost.FlagWash : 0)
                   | ((f & RecipeFlag.AnimMesh) != 0 ? LookHost.FlagAnimMesh : 0)
                   | ((f & RecipeFlag.Skinned) != 0 ? LookHost.FlagSkinned : 0)
                   | ((f & RecipeFlag.Dangly) != 0 ? LookHost.FlagDangly : 0)
                   | (ShaderFeatures.IsContent(_feat[r]) ? LookHost.FlagContent : 0)
                   | ((model.Classification & HitTest.ClassEffect) != 0 ? LookHost.FlagEffect : 0)
                   | (_cls[r] == (byte)AlloyClass.Cutout ? LookHost.FlagCutout : 0)
                   | (_cls[r] == (byte)AlloyClass.Water ? LookHost.FlagWater : 0)
                   | (cov == TexCoverage.Cutout ? LookHost.FlagCovCutout : 0)
                   | (cov == TexCoverage.Blended ? LookHost.FlagCovBlended : 0)
                   | (TexRegistry.TxiRipple(diffuse) ? LookHost.FlagRippleTxi : 0);
        var rec = new CxLookRecipe { Recipe = r };
        if (TexRegistry.TryMean(diffuse, out Vector3 mean))
        {
            flags |= LookHost.FlagMean;
            rec.MeanR = mean.X; rec.MeanG = mean.Y; rec.MeanB = mean.Z;
        }
        Vector3 c = _centre[r];
        rec.Flags = flags;
        rec.CentreX = c.X; rec.CentreY = c.Y; rec.CentreZ = c.Z;
        rec.Radius = _radius[r];
        rec.Rise = mesh.BMax.Z - mesh.BMin.Z;
        LookHost.Classify(ref rec, TexName(r, 0), model.Nodes[_node[r]].Name ?? "", model.Name ?? "", out uint x, out uint y);
        _lookX[r] = x;
        _lookY[r] = y;
    }

    /// <summary>cx.look's <c>reclassify</c>: every live recipe's lanes asked again (a setting the classifier reads moved),
    /// and the records rewritten. Game thread, cold.</summary>
    internal static void ReclassifyLooks()
    {
        int high = High;
        for (int r = 0; r < high; r++) ClassifyLook(r);
        AlloyRenderer.InvalidateRecords();
    }

    /// <summary>cx.look's <c>up_share</c>: the share of recipe <paramref name="r"/>'s normals within
    /// <paramref name="cosMin"/> of +Z, 0 for a recipe with no mesh or no normals.</summary>
    internal static float LookUpShare(int r, float cosMin)
    {
        if ((uint)r >= Max || _mesh[r] is not { } mesh || mesh.Normals.Length == 0) return 0f;
        int up = 0;
        foreach (Vector3 n in mesh.Normals) if (n.Z >= cosMin * n.Length()) up++;
        return (float)up / mesh.Normals.Length;
    }

    /// <summary>cx.look's <c>surface_share</c>: the share of recipe <paramref name="r"/>'s faces whose surfacemat.2da row
    /// is a set bit of <paramref name="rows"/> (rows 0..63), 0 for a recipe with no mesh or no faces.</summary>
    internal static float LookSurfaceShare(int r, ulong rows)
    {
        if ((uint)r >= Max || _mesh[r] is not { } mesh || mesh.Faces.Length == 0) return 0f;
        int hit = 0;
        foreach (FaceDef f in mesh.Faces)
            if ((uint)f.Surface < 64 && ((rows >> f.Surface) & 1UL) != 0) hit++;
        return (float)hit / mesh.Faces.Length;
    }
}
