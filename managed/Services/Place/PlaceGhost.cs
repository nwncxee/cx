using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Place;

/// <summary>
/// The see-through model <see cref="PlaceService"/> stands in the world: an engine object made by name, a member of the
/// world scene Alloy draws. The scene, its picks and its colours are CX's own only while Alloy is on, so there is no
/// ghost without it. Main thread only; nothing here allocates once the model is up.
/// </summary>
internal static unsafe class PlaceGhost
{
    /// <summary>The bytes of an engine <c>CExoString</c>, the caller-owned value a 2DA cell is written into.</summary>
    private const int ExoSize = 16;   // not-an-offset: sizeof(CExoString)
    private const float Opacity = 0.6f;
    /// <summary>What the model's own colours are multiplied by past the range.</summary>
    private static readonly EVec _white = new() { X = 1f, Y = 1f, Z = 1f }, _red = new() { X = 1f, Y = 0.25f, Z = 0.25f };

    private sealed class GhostState
    {
        public IntPtr Model;
        public DbId Id, World;
        /// <summary>The placement the model was built for.</summary>
        public int Serial;
        public bool Joined, Tinted, Red;
    }
    private static readonly GhostState _g = new();

    internal static bool Resolve(ExtenderLog log)
        => SymbolMap.Require(log, "PlaceGhost", SymbolMap.NewAurObject, SymbolMap.Rules, SymbolMap.C2DAGetCExoStringEntry,
                             SymbolMap.ExoStringInit, SymbolMap.ExoStringDtor);

    /// <summary>The <c>ModelName</c> of a <c>placeables.2da</c> row in lower case, or null when there is none.</summary>
    internal static string? PlaceableModel(int row)
    {
        IntPtr sym = Native.Sym(SymbolMap.Rules);
        IntPtr rules = sym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)sym;
        IntPtr tables = rules == IntPtr.Zero ? IntPtr.Zero : new CNWRules(rules).TwoDimArrays;
        IntPtr table = tables == IntPtr.Zero ? IntPtr.Zero : new CTwoDimArrays(tables).Placeables;
        if (table == IntPtr.Zero || row < 0 || row >= new C2DA(table).Rows) return null;
        byte* col = stackalloc byte[ExoSize];
        byte* cell = stackalloc byte[ExoSize];
        NativeMemory.Clear(col, (nuint)ExoSize);
        NativeMemory.Clear(cell, (nuint)ExoSize);
        fixed (byte* n = "ModelName"u8) EngineFn.ExoStringInit((IntPtr)col, n, uint.MaxValue);
        string? model = null;
        if (EngineFn.C2DAGetCExoStringEntry(table, row, (IntPtr)col, (IntPtr)cell) != 0 && *(byte**)cell != null)
            model = Marshal.PtrToStringAnsi((IntPtr)(*(byte**)cell));
        EngineFn.ExoStringDtor((IntPtr)cell);
        EngineFn.ExoStringDtor((IntPtr)col);
        return string.IsNullOrEmpty(model) ? null : model.ToLowerInvariant();
    }

    /// <summary>The ghost of placement <paramref name="serial"/>, built on its first frame. False when it cannot stand any
    /// more: no model was built, the engine took it, or the world it was built in is gone.</summary>
    internal static bool Stand(string model, int serial, DbId world)
    {
        if (_g.Model != IntPtr.Zero && _g.Serial == serial) return _g.World == world && Alive();
        Drop();
        Span<byte> name = stackalloc byte[ExoSize + 1];
        name.Clear();
        if (world.IsNull || model.Length > ExoSize || !System.Text.Encoding.ASCII.TryGetBytes(model, name[..ExoSize], out _)) return false;
        byte empty = 0;
        fixed (byte* n = name) _g.Model = EngineFn.NewAurObject(n, &empty, IntPtr.Zero);
        if (_g.Model == IntPtr.Zero) return false;
        _g.Id = Facade.ObjectId(_g.Model);
        _g.World = world;
        _g.Serial = serial;
        return Alive();
    }

    private static bool Alive() => SceneDb.Objects.Valid(_g.Id) && Facade.ObjectShell(_g.Id) == _g.Model;

    /// <summary>Stands the ghost where <paramref name="v"/> says. It joins the scene with its first place.</summary>
    internal static void Show(in RustPlaceView v)
    {
        if (!v.Placed || !Alive()) return;
        if (!_g.Joined)
        {
            ObjectSlots.JoinScene(_g.Id, _g.Model, _g.World, SceneDb.SceneFacade[_g.World.Index]);
            ObjectSlots.ApplyScale(_g.Id, _g.Model, v.Scale, 0);
            _g.Joined = true;
        }
        Facade.SetXform(_g.Id, _g.Model, new Vector3(v.X, v.Y, v.Z), Quaternion.CreateFromAxisAngle(Vector3.UnitZ, v.Yaw * MathF.PI / 180f));
        // The game's own picks, the grass and the water pass an effect model by. Written each frame: a model change seeds it again.
        SceneDb.HitObjClass[_g.Id.Index] = HitTest.ClassEffect;
        bool red = !v.InRange;
        if (_g.Tinted && _g.Red == red) return;
        ((delegate* unmanaged<IntPtr, EVec, float, int, void>)new Gob(_g.Model).SetColorShiftingFn)(_g.Model, red ? _red : _white, Opacity, 1);
        _g.Tinted = true;
        _g.Red = red;
    }

    /// <summary>Takes the ghost down. One the engine has already deleted is only forgotten.</summary>
    internal static void Drop()
    {
        IntPtr model = _g.Model;
        if (model == IntPtr.Zero) return;
        bool alive = Alive();
        _g.Model = IntPtr.Zero;
        _g.Id = _g.World = default;
        _g.Joined = _g.Tinted = _g.Red = false;
        if (!alive) return;
        // Itanium's deleting destructor takes only this, MSVC's also the delete flag.
        IntPtr dtor = new Gob(model).DeleteFn;
        if (OperatingSystem.IsWindows()) ((delegate* unmanaged<IntPtr, uint, IntPtr>)dtor)(model, 1);
        else ((delegate* unmanaged<IntPtr, void>)dtor)(model);
    }

    /// <summary>The walkable ground of <paramref name="world"/> under a pointer pixel, through water to its bed; creatures and
    /// placeables are looked past.</summary>
    internal static bool Ground(DbId world, int mx, int my, out Vector3 at)
    {
        at = default;
        DbId cam = SceneInputs.DbWorldCamera;
        if (!SceneDb.Cameras.Valid(cam) || SeamFrame.ScreenW <= 0 || SeamFrame.ScreenH <= 0) return false;
        (int px, int py) = RustHost.UiGuiPointer(mx, my, SeamFrame.ScreenW, SeamFrame.ScreenH);
        SeamFrame.Viewport(out float vx, out float vy, out float vw, out float vh);
        GuiUpscale.Ask(cam, vx, vy, vw, vh, SeamFrame.GuiScale, out DbCamera.ViewUpscale up);
        if (!DbCamera.PickSegment(cam, px, py, vx, vy, vw, vh, in up, out Vector3 from, out Vector3 to)) return false;
        HitQuery q = HitQuery.Ray(world, from, to);
        q.Objects = false;
        q.PassWater = true;
        if (!HitTest.Cast(in q, out HitResult hit)) return false;
        at = hit.Point;
        return true;
    }
}
