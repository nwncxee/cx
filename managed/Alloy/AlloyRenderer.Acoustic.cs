using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The static world as Steam Audio's scene. The acoustic geometry is the geometry Alloy already owns --
/// tile parts and Static placeables, read off the pools' host shadows -- so sound hits exactly the walls the
/// player sees.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Owned slots in the static set right now: the settle signal the acoustic scene waits on. A linear
    /// scan of the slot table -- called a few times a second, render thread.</summary>
    internal static int StaticSlotCount()
    {
        int n = 0;
        int limit = Math.Min(_ownCount, Math.Min(_oDbPart.Length, _oDbRecipe.Length));
        for (int i = 0; i < limit; i++)
            if (DbAcoustic(i)) n++;
        _ = RustHost.P19RendererAcousticNoteSlots(unchecked((int)AreaClock.Epoch), n);
        return n;
    }

    /// <summary>Is slot <paramref name="i"/> acoustic geometry? Every DB draw is TRIANGLES, so all that is left is "does
    /// this part hold still": a tile part always does, an object part when its record says Static. Reads no
    /// engine scene memory.</summary>
    private static bool DbAcoustic(int i)
    {
        int part = _oDbPart[i];
        if (part < 0 || _oDbRecipe[i] < 0) return false;
        if (_oTileGob[i]) return true;
        DbId obj = SceneDb.PartObj[part];
        return SceneDb.Objects.Valid(obj) && (SceneDb.ObjFlags[obj.Index] & ObjFlag.Static) != 0;
    }

    /// <summary>Reusable storage for a single acoustic instance.
    /// Keep range-local indices until the world area test has decided which triangles reach Steam Audio.</summary>
    internal sealed class AcousticScratch
    {
        internal readonly List<Vector3> Positions = new();
        internal readonly List<ushort> Indices = new();
        private readonly List<int> _map = new();
        private Vector3 _lo, _hi;
        private bool _dropped;
        internal long SourceVertices { get; private set; }

        internal void Begin()
        {
            _lo = new Vector3(float.PositiveInfinity);
            _hi = new Vector3(float.NegativeInfinity);
            _dropped = false;
            SourceVertices = 0;
        }

        internal void Append(List<float> verts, List<int> tris, in Matrix4x4 world, float minArea)
        {
            Span<Vector3> points = CollectionsMarshal.AsSpan(Positions);
            ReadOnlySpan<ushort> indices = CollectionsMarshal.AsSpan(Indices);
            CollectionsMarshal.SetCount(_map, points.Length);
            Span<int> remap = CollectionsMarshal.AsSpan(_map);
            remap.Clear();
            SourceVertices += points.Length;
            int first = verts.Count;
            Vector3 lo = _lo, hi = _hi;
            for (int i = 0; i < points.Length; i++)
            {
                Vector3 p = Vector3.Transform(points[i], world);
                points[i] = p;
                // scene_install scans even the unreferenced vertices to place the acoustic probes.
                if (Vector3.EqualsAll(p, p))
                {
                    lo = Vector3.MinNative(lo, p);
                    hi = Vector3.MaxNative(hi, p);
                }
                else
                {
                    lo = Vector3.MinNumber(lo, p);
                    hi = Vector3.MaxNumber(hi, p);
                }
            }
            _lo = lo;
            _hi = hi;

            for (int k = 0; k + 2 < indices.Length; k += 3)
            {
                int a = indices[k], b = indices[k + 1], c = indices[k + 2];
                if ((uint)a >= (uint)points.Length || (uint)b >= (uint)points.Length || (uint)c >= (uint)points.Length) continue;
                if (!RustHost.P19RendererAcousticTriPasses(TriArea(in points[a], in points[b], in points[c]), minArea)) continue;
                tris.Add(Index(verts, ref remap[a], in points[a]));
                tris.Add(Index(verts, ref remap[b], in points[b]));
                tris.Add(Index(verts, ref remap[c], in points[c]));
            }
            _dropped |= (verts.Count - first) / 3 < points.Length;
        }

        // A one-based index keeps zero as the unvisited value. Never merge coincident vertices
        // or share indices between separate instances of a rotated or scaled mesh.
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        private static int Index(List<float> verts, ref int index, in Vector3 p)
        {
            if (index == 0)
            {
                verts.Add(p.X); verts.Add(p.Y); verts.Add(p.Z);
                index = verts.Count / 3;
            }
            return index - 1;
        }

        internal void Finish(List<float> verts)
        {
            if (!_dropped) return;
            // ipl_of permutes axes and negates Y. Two unindexed corners preserve all six extrema.
            // If an entire axis was NaN, keep it ignored by the native fminf/fmaxf scan.
            if (_lo.X > _hi.X) _lo.X = _hi.X = float.NaN;
            if (_lo.Y > _hi.Y) _lo.Y = _hi.Y = float.NaN;
            if (_lo.Z > _hi.Z) _lo.Z = _hi.Z = float.NaN;
            verts.Add(_lo.X); verts.Add(_lo.Y); verts.Add(_lo.Z);
            verts.Add(_hi.X); verts.Add(_hi.Y); verts.Add(_hi.Z);
        }

        private static float TriArea(in Vector3 a, in Vector3 b, in Vector3 c)
        {
            float ux = b.X - a.X, uy = b.Y - a.Y, uz = b.Z - a.Z;
            float wx = c.X - a.X, wy = c.Y - a.Y, wz = c.Z - a.Z;
            float x = uy * wz - uz * wy, y = uz * wx - ux * wz, z = ux * wy - uy * wx;
            return 0.5f * MathF.Sqrt(x * x + y * y + z * z);
        }
    }

    /// <summary>Preserve the fine triangle order and winding of each static instance.
    /// Copy the arena mirrors under their lock, then transform and compact outside it.</summary>
    internal static int GatherStatic(List<float> verts, List<int> tris, float minArea, AcousticScratch scratch)
    {
        int count0 = tris.Count;
        scratch.Begin();
        int limit = Math.Min(_ownCount, Math.Min(_oDbPart.Length, _oDbRecipe.Length));
        for (int i = 0; i < limit; i++)
        {
            if (!DbAcoustic(i)) continue;
            if (!MeshArena.HostTriangles(DrawRecipe.Range(_oDbRecipe[i]), scratch.Positions, scratch.Indices)) continue;
            scratch.Append(verts, tris, SceneDb.PartWorld[_oDbPart[i]], minArea);
        }
        if (tris.Count != count0) scratch.Finish(verts);
        int gathered = (tris.Count - count0) / 3;
        RustHost.P19RendererAcousticNoteGather(unchecked((int)AreaClock.Epoch), gathered);
        return gathered;
    }
}
