using System;
using System.Collections.Generic;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

/// <summary>Skin bones addressed by NAME, which is every ASCII file. <c>PartSkin::PostProcess</c> @0x583120
/// climbs Part+0x48 to the topmost part, lists that tree (<c>MakeInlinePartList</c> @0x582690) once
/// <c>Gob::Reset</c> has it at REST, and resolves each weight's names against that list with
/// <c>FindPartIndexDFS</c> @0x582750: a graft's bones are the SKELETON's parts, bound to that rest pose.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>The names of bones and nodes as numbers, for Rust has no text. There are as many as the game's models have.</summary>
    private sealed class BoneNameState
    {
        public readonly Dictionary<string, uint> Spelt = new(StringComparer.Ordinal);
        /// <summary>The names that Rust knows by their numbers, from 1 on. "root": <c>FindPartIndexDFS</c> answers the topmost part for it whatever the
        /// tree holds. The others are those of <c>skins::bone</c>, in its order: what a cloak swings by, and the limbs that it and a strand keep out of.</summary>
        private static readonly string[] Known =
        [
            "root", "cloak_g", "cl1_g", "cl2_g", "cl3_g", "cl4_g", "cm1_g", "cm2_g", "cm3_g", "cm4_g", "cr1_g", "cr2_g", "cr3_g", "cr4_g",
            "pelvis_g", "neck_g", "lbicep_g", "lforearm_g", "rbicep_g", "rforearm_g", "lthigh_g", "lshin_g", "lfoot_g", "rthigh_g", "rshin_g", "rfoot_g",
            "lhand_g", "rhand_g", "torso_g", "head_g",
        ];
        public readonly Dictionary<string, uint> Same = new(StringComparer.OrdinalIgnoreCase);
        public BoneNameState() { foreach (string name in Known) Same[name] = (uint)Same.Count + 1; }
        public readonly List<string> Text = [""];
    }

    private static readonly BoneNameState _boneNames = new();

    private static SkinName BoneNameOf(string? name)
    {
        if (string.IsNullOrEmpty(name)) return default;
        BoneNameState st = _boneNames;
        if (!st.Same.TryGetValue(name, out uint same)) st.Same[name] = same = (uint)st.Same.Count + 1;
        if (!st.Spelt.TryGetValue(name, out uint spelt))
        {
            st.Spelt[name] = spelt = (uint)st.Text.Count;
            st.Text.Add(name);
        }
        return new SkinName { Spelt = spelt, Same = same };
    }

    /// <summary>This object's part range has been rebuilt, so every bone table resolved against it -- its own
    /// and every grafted piece's, which hold PART indices into it -- is stale. One counter, compared on the
    /// next solve: a piece is not walked here, because a piece may be seated after this edge.</summary>
    private static void TreeBumped(DbId obj)
    {
        if (SceneDb.Objects.Valid(obj)) cxrs_skins_tree(_skins, obj.Index);
    }

    /// <summary>A bone name no part of the composition carries: that slot deforms nothing, so the vertices
    /// weighted to it stay in their bind pose. Named for the first few, counted always -- this is a property
    /// of the content, which is why it is reported rather than refused.</summary>
    private static void SayLost(int part, uint name)
    {
        ModelDef? m = SceneDb.PartModel[part];
        _log?.Info($"DbAnim: skin bone \"{_boneNames.Text[(int)name]}\" of \"{m?.Name ?? "-"}\" resolves to no part of the "
                 + "composition -- the vertices weighted to it stay in their BIND POSE. Counted on [dbanim] "
                 + "as skin-lostbone.");
    }

    /// <summary>The named-bone layer's half of the skin period line.</summary>
    private static string SkinNamePeriod()
        => (_skinView->Named == 0 ? "" : $", {_skinView->Named} named")
         + (_skinView->Lost == 0 ? "" : $", {_skinView->Lost} skin-lostbone");
}
