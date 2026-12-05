using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>The air's columns follow the mist grid as it re-centres on the player or lays its floors for a climb: what
/// they held moves with the ground under it, and a column new to the grid lies as an area entered there would.</summary>
internal static partial class AirScene
{
    /// <summary>Lay the columns over the mist grid's floors as they now stand. A column that keeps its floor keeps its
    /// dust, mist, lift and gap; every other one lies at rest. Once a re-centre; allocates nothing.</summary>
    private static void Recentre(AirSceneState s)
    {
        s.Lays = GroundMist.Lays;
        if (!GroundMist.Corner(out int ox, out int oy, out Vector2 feet)) return;
        int dx = ox - s.Ox, dy = oy - s.Oy;
        bool dust = s.Columns != AirLayer.None, wets = s.Wets;
        Shift(s.Floor, dx, dy, float.NaN);
        if (dust) Shift(s.Dust, dx, dy, float.NaN);
        if (wets) Shift(s.Mist, dx, dy, float.NaN);
        if (s.HasLift) Shift(s.Lift, dx, dy, 0f);
        if (s.HasGap) Shift(s.Gap, dx, dy, 0f);
        (s.Ox, s.Oy, s.Feet) = (ox, oy, feet);
        GroundMist.CopyFloors(s.Spare, out s.Fx0, out s.Fx1, out s.Fy0, out s.Fy1);
        for (int c = 0; c < s.Floor.Length; c++)
        {
            float floor = s.Spare[c];
            if (!(s.Floor[c] == floor))
            {
                float clear = float.IsNaN(floor) ? 0f : float.NaN;
                if (dust) s.Dust[c] = clear;
                if (wets) s.Mist[c] = clear;
                s.Lift[c] = 0f;
                s.Gap[c] = 0f;
            }
            s.Floor[c] = floor;
        }
        Array.Clear(s.Spare);
        LayRest(s);
        if (s.Columns == AirLayer.Haze)
            for (int t = 0; t < s.Leaves.Trunks; t++) Haze(s, s.Leaves.TrunkAt[t], false);
        ExtendHaze(s, false);
        if (wets) LayMistRest(s);
        if (s.Fx0 <= s.Fx1)
        {
            int dx0 = s.Dx0, dx1 = s.Dx1, dy0 = s.Dy0, dy1 = s.Dy1;
            int mx0 = s.Mx0, mx1 = s.Mx1, my0 = s.My0, my1 = s.My1;
            for (int y = s.Fy0; y <= s.Fy1; y++)
            {
                int row = y * GroundMist.Side;
                for (int x = s.Fx0; x <= s.Fx1; x++)
                {
                    int c = row + x;
                    if (dust)
                    {
                        if (float.IsNaN(s.Dust[c])) s.Dust[c] = s.Rest[c];
                        if (s.Dust[c] > 0f || s.Rest[c] > 0f) ExpandBox(ref dx0, ref dx1, ref dy0, ref dy1, x, y);
                    }
                    if (wets)
                    {
                        if (float.IsNaN(s.Mist[c])) s.Mist[c] = s.MistRest[c];
                        if (s.Mist[c] > 0f || s.MistRest[c] > 0f) ExpandBox(ref mx0, ref mx1, ref my0, ref my1, x, y);
                    }
                }
            }
            (s.Dx0, s.Dx1, s.Dy0, s.Dy1) = (dx0, dx1, dy0, dy1);
            (s.Mx0, s.Mx1, s.My0, s.My1) = (mx0, mx1, my0, my1);
        }
        s.DustAtRest = !dust;
        s.MistAtRest = !wets;
        s.Gen++;
        s.ColumnGen++;
    }

    /// <summary>Move a column set in place by the corner's change (<paramref name="dx"/>, <paramref name="dy"/>): each
    /// column takes what lay at its world place, <paramref name="none"/> where that was off the old grid.</summary>
    private static void Shift(float[] a, int dx, int dy, float none)
    {
        const int n = GroundMist.Side;
        if (dx == 0 && dy == 0) return;
        for (int j = 0; j < n; j++)
        {
            int y = dy >= 0 ? j : n - 1 - j, py = y + dy, row = y * n, from = py * n;
            for (int i = 0; i < n; i++)
            {
                int x = dx >= 0 ? i : n - 1 - i, px = x + dx;
                a[row + x] = (uint)px < n && (uint)py < n ? a[from + px] : none;
            }
        }
    }
}
