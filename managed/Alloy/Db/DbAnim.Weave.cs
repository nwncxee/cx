using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>One creature's boundary stitch, start to finish: every skinned vertex of every collected part
    /// in the shared REST pose, the coincident ones grouped, each group made one, and the parts that changed
    /// published as per-instance geometry. Built, used and dropped inside one <see cref="Stitch"/>.</summary>
    private sealed class Weave
    {
        private const float Degree = MathF.PI / 180f;
        /// <summary>Cosine of the sharpest dihedral angle (60 deg) whose normals are averaged across a seam.
        /// Partners further apart than this sit on a deliberate crease (collar, armour lip, hair card) and
        /// keep their authored normals.</summary>
        private const float SmoothCreaseCos = 0.5f;
        /// <summary>Dot-product floor below which a smoothed normal differs enough from the authored one to
        /// rewrite the normal and re-orthogonalize the vertex's tangent (about 0.08 deg).</summary>
        private const float NormalSameCos = 1f - 1e-6f;

        private readonly uint[] _partObj;
        private readonly Matrix4x4[] _rest, _restInv;
        private readonly MeshDef[] _mesh;
        private readonly SkinDef[] _skin;
        private readonly int[][] _bone;
        private readonly List<string>[] _names;
        /// <summary>Per part, per slot, the bind its FILE stated, or null where the palette derives one.</summary>
        private readonly List<Matrix4x4?>[] _bind;
        private readonly bool[] _changed;
        private readonly Vector3[]?[] _newNrm;
        private readonly Vector4[]?[] _newTan;
        private readonly ushort[]?[] _newIdx;
        private readonly Vector4[]?[] _newWeight;
        private readonly Vector3[] _pMin, _pMax;
        private readonly bool[] _pHas;
        private readonly string[] _repNames = new string[4], _mineNames = new string[4];
        private readonly float[] _repWeights = new float[4], _mineWeights = new float[4];
        private readonly Matrix4x4?[] _repBinds = new Matrix4x4?[4], _mineBinds = new Matrix4x4?[4];

        private int[] _vPart = new int[64], _vIdx = new int[64], _uf = new int[64];
        private Vector3[] _vPos = new Vector3[64], _vNrm = new Vector3[64];

        internal int Count;
        internal int Healed, Pairs, Gaps, Lines, Creases;
        internal float MaxAngle;
        private bool _anyUnion;

        internal Weave(int parts)
        {
            _partObj = new uint[parts];
            _rest = new Matrix4x4[parts];
            _restInv = new Matrix4x4[parts];
            _mesh = new MeshDef[parts];
            _skin = new SkinDef[parts];
            _bone = new int[parts][];
            _names = new List<string>[parts];
            _bind = new List<Matrix4x4?>[parts];
            _changed = new bool[parts];
            _newNrm = new Vector3[parts][];
            _newTan = new Vector4[parts][];
            _newIdx = new ushort[parts][];
            _newWeight = new Vector4[parts][];
            _pMin = new Vector3[parts];
            _pMax = new Vector3[parts];
            _pHas = new bool[parts];
        }

        /// <summary>Read part <paramref name="part"/> into the weave: its owner object, rest transform, bone
        /// table in name form, and every vertex's rest position and normal. False leaves the part out of the
        /// weave rather than half in it. ponytail: a frame arriving after a stitch misses the copy.</summary>
        internal bool Add(int k, int part)
        {
            MeshDef? mesh = ModelMesh(part);
            SkinDef? skin = ModelSkin(part);
            if (mesh == null || skin == null) return false;
            if (!RestWorldOfPart(part, out Matrix4x4 rest)
                || !Matrix4x4.Invert(rest, out Matrix4x4 inv)
                || !SlotBones(part, skin, out int[] bone, out string[] names, out Matrix4x4?[] stated))
                return false;
            int nv = mesh.Positions.Length;
            if (skin.Weights.Length < nv || skin.BoneIndices.Length < nv * 4) return false;
            _partObj[k] = SceneDb.PartObj[part].Value;
            _rest[k] = rest;
            _restInv[k] = inv;
            _mesh[k] = mesh;
            _skin[k] = skin;
            _bone[k] = bone;
            _names[k] = new List<string>(names);
            _bind[k] = new List<Matrix4x4?>(stated);
            Grow(Count + nv);
            bool haveN = mesh.Normals.Length >= nv;
            Vector3 lo = new(float.MaxValue), hi = new(float.MinValue);
            for (int i = 0; i < nv; i++)
            {
                int v = Count++;
                _vPart[v] = k;
                _vIdx[v] = i;
                _uf[v] = v;
                Vector3 wp = Vector3.Transform(mesh.Positions[i], rest);
                _vPos[v] = wp;
                lo = Vector3.Min(lo, wp);
                hi = Vector3.Max(hi, wp);
                _vNrm[v] = haveN ? Norm(Vector3.TransformNormal(mesh.Normals[i], rest)) : Vector3.Zero;
            }
            if (nv > 0)
            {
                // Inflate slightly past StitchEps so every vertex within StitchEps of another part sits inside that part's box.
                var pad = new Vector3(StitchEps * 1.5f);
                _pMin[k] = lo - pad;
                _pMax[k] = hi + pad;
                _pHas[k] = true;
            }
            return true;
        }

        private void Grow(int need)
        {
            if (need <= _vPart.Length) return;
            int n = _vPart.Length;
            while (n < need) n *= 2;
            Array.Resize(ref _vPart, n); Array.Resize(ref _vIdx, n); Array.Resize(ref _uf, n);
            Array.Resize(ref _vPos, n); Array.Resize(ref _vNrm, n);
        }

        /// <summary>Hash only vertices lying inside another part's inflated rest-pose AABB into the
        /// <see cref="StitchCell"/> grid and union pairs really within <see cref="StitchEps"/>. Exact pruning skips
        /// 90%+ of interior creature vertices while guaranteeing identical boundary groups.</summary>
        internal void Group()
        {
            int np = _pHas.Length;
            Span<uint> overlap = stackalloc uint[np];
            bool anyOverlap = false;
            for (int a = 0; a < np; a++)
            {
                if (!_pHas[a]) continue;
                Vector3 aMin = _pMin[a], aMax = _pMax[a];
                for (int b = a + 1; b < np; b++)
                {
                    if (!_pHas[b] || _partObj[a] == _partObj[b]) continue;
                    Vector3 bMin = _pMin[b], bMax = _pMax[b];
                    if (aMin.X <= bMax.X && aMax.X >= bMin.X
                        && aMin.Y <= bMax.Y && aMax.Y >= bMin.Y
                        && aMin.Z <= bMax.Z && aMax.Z >= bMin.Z)
                    {
                        overlap[a] |= 1u << b;
                        overlap[b] |= 1u << a;
                        anyOverlap = true;
                    }
                }
            }
            if (!anyOverlap) return;

            var cand = new List<int>(Math.Min(Count, 256));
            for (int v = 0; v < Count; v++)
            {
                int pk = _vPart[v];
                uint mask = overlap[pk];
                if (mask == 0) continue;
                Vector3 p = _vPos[v];
                while (mask != 0)
                {
                    int other = System.Numerics.BitOperations.TrailingZeroCount(mask);
                    mask &= mask - 1;
                    Vector3 oMin = _pMin[other], oMax = _pMax[other];
                    if (p.X >= oMin.X && p.X <= oMax.X
                        && p.Y >= oMin.Y && p.Y <= oMax.Y
                        && p.Z >= oMin.Z && p.Z <= oMax.Z)
                    {
                        cand.Add(v);
                        break;
                    }
                }
            }
            int nc = cand.Count;
            if (nc < 2) return;

            var grid = new Dictionary<long, int>(nc);
            var next = new int[nc];
            for (int ci = 0; ci < nc; ci++)
            {
                int v = cand[ci];
                long key = Cell(_vPos[v], 0f, 0f, 0f);
                next[ci] = grid.TryGetValue(key, out int had) ? had : -1;
                grid[key] = ci;
            }
            const float h = StitchEps;
            const float epsSq = StitchEps * StitchEps;
            Span<long> seen = stackalloc long[8];
            for (int ci = 0; ci < nc; ci++)
            {
                int v = cand[ci];
                int vp = _vPart[v];
                Vector3 pos = _vPos[v];
                int ns = 0;
                for (int c = 0; c < 8; c++)
                {
                    long key = Cell(pos, (c & 1) == 0 ? -h : h, (c & 2) == 0 ? -h : h, (c & 4) == 0 ? -h : h);
                    bool dup = false;
                    for (int s = 0; s < ns; s++) if (seen[s] == key) { dup = true; break; }
                    if (dup) continue;
                    seen[ns++] = key;
                    for (int ui = grid.TryGetValue(key, out int at) ? at : -1; ui >= 0; ui = next[ui])
                    {
                        int u = cand[ui];
                        if (u != v && _partObj[_vPart[u]] != _partObj[vp]
                            && (_vPos[u] - pos).LengthSquared() <= epsSq) Union(u, v);
                    }
                }
            }
        }

        /// <summary>The cell of a point offset by one tolerance, packed into one key. 21 bits per axis covers
        /// a rest pose two thousand units across at this cell size.</summary>
        private static long Cell(Vector3 p, float dx, float dy, float dz)
        {
            const long mask = (1L << 21) - 1;   // not-an-offset: 21 bits per axis of the cell key
            long x = (long)MathF.Floor((p.X + dx) / StitchCell) & mask;
            long y = (long)MathF.Floor((p.Y + dy) / StitchCell) & mask;
            long z = (long)MathF.Floor((p.Z + dz) / StitchCell) & mask;
            return (x << 42) | (y << 21) | z;
        }

        private int Find(int v)
        {
            while (_uf[v] != v) { _uf[v] = _uf[_uf[v]]; v = _uf[v]; }
            return v;
        }

        private void Union(int a, int b)
        {
            int ra = Find(a), rb = Find(b);
            if (ra != rb) { _uf[ra < rb ? rb : ra] = ra < rb ? ra : rb; _anyUnion = true; }
        }

        /// <summary>Make every group of coincident cross-object vertices one: the fullest influence set wins,
        /// normals within <see cref="SmoothCreaseCos"/> are averaged in the rest pose, and each vertex keeps
        /// its own UV-chart tangent orientation (re-orthogonalized only if its normal moved).</summary>
        internal void Heal()
        {
            if (!_anyUnion) return;
            var head = new int[Count];
            var link = new int[Count];
            for (int v = 0; v < Count; v++) head[v] = -1;
            for (int v = Count - 1; v >= 0; v--)
            {
                int r = Find(v);
                link[v] = head[r];
                head[r] = v;
            }
            var pairs = new HashSet<int>();
            for (int r = 0; r < Count; r++)
            {
                if (head[r] < 0 || link[head[r]] < 0) continue;
                HealGroup(head[r], link, pairs);
            }
            Pairs = pairs.Count;
        }

        /// <summary>One group, given as a chain through <paramref name="link"/>. Only partners within
        /// <see cref="SmoothCreaseCos"/> of a vertex's own normal enter its average, so hard creases keep
        /// their sharp break. Tangents are never averaged across parts because each part's normal map is
        /// baked against its own UV chart's orientation.</summary>
        private void HealGroup(int first, int[] link, HashSet<int> pairs)
        {
            int rep = -1, repN = -1, parts = 0, partMask = 0;
            uint firstObj = _partObj[_vPart[first]];
            bool crossObj = false;
            for (int v = first; v >= 0; v = link[v])
            {
                int n = Influences(v, default, default);
                if (n > repN) { repN = n; rep = v; }
                if ((partMask & (1 << _vPart[v])) == 0) { partMask |= 1 << _vPart[v]; parts++; }
                if (_partObj[_vPart[v]] != firstObj) crossObj = true;
            }
            if (!crossObj || parts < 2 || rep < 0 || repN <= 0) return;
            string[] nm = _repNames;
            float[] wt = _repWeights;
            Matrix4x4?[] bd = _repBinds;
            int inf = Influences(rep, nm, wt, bd);
            if (inf <= 0) return;
            int repPart = _vPart[rep];

            for (int v = first; v >= 0; v = link[v])
            {
                int k = _vPart[v];
                uint objK = _partObj[k];
                Vector3 nv = _vNrm[v];
                Vector3 nSum = Vector3.Zero;
                bool hasCrease = false;
                if (nv != Vector3.Zero)
                {
                    for (int u = first; u >= 0; u = link[u])
                    {
                        Vector3 nu = _vNrm[u];
                        if (nu == Vector3.Zero) continue;
                        if (Vector3.Dot(nv, nu) >= SmoothCreaseCos) nSum += nu;
                        else if (_partObj[_vPart[u]] != objK) hasCrease = true;
                    }
                }
                Vector3 nAvg = nSum != Vector3.Zero ? Norm(nSum) : Vector3.Zero;
                bool nChanged = nv != Vector3.Zero && nAvg != Vector3.Zero
                             && Vector3.Dot(nv, nAvg) < NormalSameCos;
                if (hasCrease && !nChanged) Creases++;
                if (nChanged)
                {
                    float ang = MathF.Acos(Math.Clamp(Vector3.Dot(nv, nAvg), -1f, 1f));
                    if (ang > Degree) { Lines++; MaxAngle = MathF.Max(MaxAngle, ang / Degree); }
                }
                bool sameInf = SameInfluences(v, repPart, nm, wt, bd, inf);
                if (!sameInf) Gaps++;
                if (sameInf && !nChanged) continue;
                if (!Write(v, repPart, nm, wt, bd, inf, sameInf, nChanged, nAvg)) continue;
                for (int u = first; u >= 0; u = link[u])
                    if (_partObj[_vPart[u]] != objK)
                        pairs.Add(_vPart[u] < k ? (_vPart[u] << 8) | k : (k << 8) | _vPart[u]);
                Healed++;
            }
        }

        /// <summary>Vertex <paramref name="v"/>'s live influences, as (name, weight, stated bind) in its own
        /// part's table; the count alone when the arrays are null. An influence whose slot named no part is
        /// dropped and the rest renormalized, since that slot deforms nothing.</summary>
        private int Influences(int v, string[]? names, float[]? weights, Matrix4x4?[]? binds = null)
        {
            int k = _vPart[v], i = _vIdx[v];
            SkinDef s = _skin[k];
            int[] bone = _bone[k];
            Vector4 w = s.Weights[i];
            int n = 0;
            float sum = 0f;
            for (int c = 0; c < 4; c++)
            {
                float wc = c == 0 ? w.X : c == 1 ? w.Y : c == 2 ? w.Z : w.W;
                if (wc <= 0f) continue;
                int slot = s.BoneIndices[i * 4 + c];
                if ((uint)slot >= (uint)bone.Length || bone[slot] < 0) continue;
                string nm = _names[k][slot];
                if (nm.Length == 0) continue;
                if (names != null && weights != null) { names[n] = nm; weights[n] = wc; }
                if (binds != null) binds[n] = _bind[k][slot];
                sum += wc;
                n++;
            }
            if (weights != null && n > 0 && sum > 0f)
                for (int c = 0; c < n; c++) weights[c] /= sum;
            return n;
        }

        /// <summary>Does this vertex already deform identically to the group's representative (same bone names,
        /// weights, and binds carried into this part's space)? If not, it would move away from its partner
        /// under a pose -- which is the GAP half of the diagnosis.</summary>
        private bool SameInfluences(int v, int repPart, string[] names, float[] weights, Matrix4x4?[] binds, int n)
        {
            int k = _vPart[v];
            string[] mine = _mineNames;
            float[] wt = _mineWeights;
            Matrix4x4?[] mb = _mineBinds;
            if (Influences(v, mine, wt, mb) != n) return false;
            for (int a = 0; a < n; a++)
            {
                bool hit = false;
                for (int b = 0; b < n && !hit; b++)
                    hit = string.Equals(mine[a], names[b], StringComparison.OrdinalIgnoreCase)
                          && MathF.Abs(wt[a] - weights[b]) < 1e-4f
                          && SameBind(mb[a], Rebind(k, repPart, binds[b]));
                if (!hit) return false;
            }
            return true;
        }

        private static bool SameBind(Matrix4x4? a, Matrix4x4? b)
            => a is { } ma ? b is { } mb && Near(ma, mb) : b == null;

        /// <summary>Write the unified influences and/or smoothed normal into one vertex's own part. Each
        /// influence takes the slot that already holds exactly that (bone, bind) pair and a new one otherwise,
        /// so the slots the part's other vertices use are never rewritten. When the normal moves, the vertex's
        /// own authored tangent is re-orthogonalized onto the new tangent plane without averaging across UV
        /// charts. False when the table is full (64 slots is what a palette holds), leaving the vertex as authored.</summary>
        private bool Write(int v, int repPart, string[] names, float[] weights, Matrix4x4?[] binds, int n,
                           bool sameInf, bool nChanged, Vector3 nAvg)
        {
            int k = _vPart[v], i = _vIdx[v];
            MeshDef mesh = _mesh[k];
            SkinDef skin = _skin[k];
            int nv = mesh.Positions.Length;
            if (!sameInf)
            {
                Span<int> slot = stackalloc int[4];
                for (int c = 0; c < n; c++)
                {
                    int at = SlotFor(k, names[c], Rebind(k, repPart, binds[c]));
                    if (at < 0) return false;
                    slot[c] = at;
                }
                _newIdx[k] ??= (ushort[])skin.BoneIndices.Clone();
                _newWeight[k] ??= (Vector4[])skin.Weights.Clone();
                ushort[] idx = _newIdx[k]!;
                Vector4[] wgt = _newWeight[k]!;
                Span<float> four = stackalloc float[4];
                for (int c = 0; c < 4; c++)
                {
                    idx[i * 4 + c] = (ushort)(c < n ? slot[c] : 0);
                    four[c] = c < n ? weights[c] : 0f;
                }
                wgt[i] = new Vector4(four[0], four[1], four[2], four[3]);
            }
            bool wroteN = false;
            if (nChanged && mesh.Normals.Length >= nv)
            {
                Vector3 nLocal = Norm(Vector3.TransformNormal(nAvg, _restInv[k]));
                if (nLocal != Vector3.Zero)
                {
                    _newNrm[k] ??= (Vector3[])mesh.Normals.Clone();
                    _newNrm[k]![i] = nLocal;
                    wroteN = true;
                    if (mesh.Tangents.Length >= nv && mesh.Tangents[i].W != 0f)
                    {
                        // Re-orthogonalize this vertex's own tangent against nLocal while keeping its UV
                        // orientation and handedness intact (averaging tangents across independent UV charts
                        // twists the TBN frame relative to each part's normal map and creates a shading seam).
                        Vector4 tAuth = mesh.Tangents[i];
                        Vector3 tRaw = AsV3(tAuth);
                        Vector3 tOrtho = Norm(tRaw - nLocal * Vector3.Dot(nLocal, tRaw));
                        if (tOrtho != Vector3.Zero)
                        {
                            _newTan[k] ??= (Vector4[])mesh.Tangents.Clone();
                            _newTan[k]![i] = new Vector4(tOrtho, tAuth.W < 0f ? -1f : 1f);
                        }
                    }
                }
            }
            if (sameInf && !wroteN) return false;
            _changed[k] = true;
            return true;
        }

        /// <summary>The bind part <paramref name="k"/> needs for an influence the REPRESENTATIVE holds with
        /// bind <paramref name="rep"/>: null stays null (the palette derives the same matrix on both sides),
        /// and a STATED bind is carried across the two rest poses, which is what makes the two vertices land
        /// on the same point under every bone pose.</summary>
        private Matrix4x4? Rebind(int k, int repPart, Matrix4x4? rep)
            => rep is not { } m ? null : k == repPart ? m : _rest[k] * _restInv[repPart] * m;

        /// <summary>The slot of part <paramref name="k"/> that holds exactly this (bone name, bind) pair,
        /// taking a new one if none does. -1 when the table is already as big as a palette can hold.</summary>
        private int SlotFor(int k, string name, Matrix4x4? bind)
        {
            List<string> names = _names[k];
            List<Matrix4x4?> binds = _bind[k];
            for (int b = 0; b < names.Count; b++)
            {
                if (!string.Equals(names[b], name, StringComparison.OrdinalIgnoreCase)) continue;
                Matrix4x4? had = b < binds.Count ? binds[b] : null;
                if (had is { } a ? bind is { } c && Near(a, c) : bind == null) return b;
            }
            if (names.Count >= BoneCount) return -1;
            names.Add(name);
            while (binds.Count < names.Count - 1) binds.Add(null);
            binds.Add(bind);
            return names.Count - 1;
        }

        /// <summary>Are two binds the same matrix, inside the slack a rest-pose product carries?</summary>
        private static bool Near(in Matrix4x4 a, in Matrix4x4 b)
        {
            Matrix4x4 d = a - b;
            return MathF.Abs(d.M11) + MathF.Abs(d.M12) + MathF.Abs(d.M13) + MathF.Abs(d.M21) + MathF.Abs(d.M22)
                 + MathF.Abs(d.M23) + MathF.Abs(d.M31) + MathF.Abs(d.M32) + MathF.Abs(d.M33) + MathF.Abs(d.M41)
                 + MathF.Abs(d.M42) + MathF.Abs(d.M43) < 1e-5f;
        }

        /// <summary>Publish one part's healed geometry: a copy of its mesh and skin, an arena range of its own
        /// (content-keyed, so two creatures assembled the same way share it) and a private draw recipe. A part
        /// nothing stitched is left exactly as it was, holding its model's own mesh and recipe.</summary>
        internal void Publish(int k, int part)
        {
            if (!_changed[k]) return;
            MeshDef mesh = _mesh[k].Copy();
            if (_newNrm[k] != null) mesh.Normals = _newNrm[k]!;
            if (_newTan[k] != null) mesh.Tangents = _newTan[k]!;
            SkinDef skin = _skin[k].Copy();
            skin.BoneNames = _names[k].ToArray();
            skin.BoneNodes = new int[skin.BoneNames.Length];
            for (int b = 0; b < skin.BoneNodes.Length; b++) skin.BoneNodes[b] = -1;
            skin.BoneNodesAreMap = false;
            // The per-slot binds carry what the two per-NODE arrays stated, so a slot this part's other
            // vertices use keeps the matrix its file authored and only a stitch slot is derived.
            while (_bind[k].Count < _names[k].Count) _bind[k].Add(null);
            skin.SlotBind = _bind[k].ToArray();
            skin.BindRotation = Array.Empty<Quaternion>();
            skin.BindTranslation = Array.Empty<Vector3>();
            skin.BoneIndices = _newIdx[k] ?? skin.BoneIndices;
            skin.Weights = _newWeight[k] ?? skin.Weights;
            skin.Bones = Packed(skin);
            int range = MeshArena.Acquire(mesh, skin);
            if (range < 0) { StitchRefuse($"the arena would not hold the stitched \"{PartTree.NameOf(part)}\""); return; }
            ModelDef? model = SceneDb.PartModel[part];
            int node = SceneDb.PartNode[part];
            int recipe = model == null ? -1 : DrawRecipe.InternDynamic(model, node, range, SceneDb.PartMtrOverride[part], SceneDb.PartMtr[part]);
            if (recipe < 0)
            {
                MeshArena.Release(range);
                StitchRefuse($"the recipe table would not hold the stitched \"{PartTree.NameOf(part)}\"");
                return;
            }
            _stitch.Skin[part] = skin;
            _stitch.Held[part] = (recipe, DrawRecipe.Gen(recipe));
            DrawRecipe.Assign(part, recipe);
            // the palette is solved against the skin, and this part's is now the stitched one
            _named.Bind[part] = null;
            SceneDb.TouchPart(part, Dirty.Anim);
        }

        /// <summary>The byte-packed per-vertex slot word the skinned vertex format carries, rebuilt from the
        /// faithful <see cref="SkinDef.BoneIndices"/> the stitch wrote.</summary>
        private static uint[] Packed(SkinDef s)
        {
            int nv = s.BoneIndices.Length / 4;
            var o = new uint[nv];
            for (int i = 0; i < nv; i++)
                o[i] = (uint)((s.BoneIndices[i * 4] & 0xFF) | ((s.BoneIndices[i * 4 + 1] & 0xFF) << 8)
                            | ((s.BoneIndices[i * 4 + 2] & 0xFF) << 16) | ((s.BoneIndices[i * 4 + 3] & 0xFF) << 24));
            return o;
        }

        private static Vector3 AsV3(Vector4 v) => new(v.X, v.Y, v.Z);

        private static Vector3 Norm(Vector3 v)
        {
            float l = v.Length();
            return l > 1e-12f ? v / l : Vector3.Zero;
        }
    }
}
