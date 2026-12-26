using System;
using System.Numerics;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Ui;

namespace CX.Services.Place;

/// <summary>
/// A model the player places on the ground for the server (<c>place.open</c>): its ghost follows the pointer, the wheel
/// turns it, shift and the wheel lift it, a left click answers <c>place;x;y;z;yaw</c>, and Escape or a right click
/// <c>place;</c>. <c>cx_core::services::place</c> holds the rules, <see cref="PlaceGhost"/> the model; this feeds them the
/// input and the frame. Form: <c>docs/ui-policy-contract.md</c>.
/// </summary>
public sealed partial class PlaceService : IExtenderService
{
    private const string Prefix = "place.", OpenKey = "open", PlaceEvent = "place";
    private const int ButtonLeft = 1, ButtonRight = 3;
    private const int ShiftMods = 0x3;   // not-an-offset: SDL KMOD_SHIFT, either shift key

    private sealed class PlaceState
    {
        public ExtenderLog? Log;
        public bool Ready;
        /// <summary>The placement in hand, a <c>cx_core::services::place::Placement</c>, 0 for none.</summary>
        public nint Placement;
        public string Model = "";
        public int Serial;
        /// <summary>The buttons whose press was taken, by bit: their release is taken too.</summary>
        public int Held;
    }
    private static readonly PlaceState _s = new();

    private static bool Live => _s.Ready && Renderer.OnVulkan;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _s.Ready = PlaceGhost.Resolve(log);
        ServerPolicy.Handle(Prefix, Set, static prefix =>
        {
            if ((Prefix + OpenKey).StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) End();
        }, static () => _s.Placement == 0 ? "placing: nothing" : $"placing: {_s.Model}");
        // Under every other window: a press on a window, a NUI or a game panel stays theirs, and Escape closes them first.
        UiHost.SendToBack(new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.UnderGui,
            Focusable = false,
            OnMouseButton = OnButton,
            OnMouseWheel = OnWheel,
            OnEscape = OnEscape,
            OnFocusLost = static () => _s.Held = 0,
        });
        FrameRegistry.Global.Register(FramePhase.Start, 54, Tick, "Place.tick", log);
        Capabilities.Register("place", 1, static () => Live);
        SelfCheckGuard.Run("PlaceService", log, () => SelfCheck(log));
    }

    private static bool Set(string rest, string value)
    {
        string key = rest.Trim();
        bool open = key.Equals(OpenKey, StringComparison.OrdinalIgnoreCase);
        if (string.IsNullOrWhiteSpace(value))
        {
            if (open) End();
            return true;
        }
        if (!open) return Refuse(key, value, "the only key is place.open");
        if (!Live) return Refuse(key, value, "Alloy is not drawing on this client, and it draws the ghost", localOnly: true);
        nint placement = RustHost.PlaceOpen(value, out string why);
        if (placement == 0) return Refuse(key, value, why);
        int row = RustHost.PlaceModel(placement, out string named);
        string? model = row < 0 ? named : PlaceGhost.PlaceableModel(row);
        if (model == null || !ModelFeed.Present(model))
        {
            RustHost.PlaceFree(placement);
            return Refuse(key, value, model == null ? $"placeables.2da has no model in row {row}" : $"the client has no model '{model}'");
        }
        End();
        _s.Placement = placement;
        _s.Model = model;
        _s.Serial++;
        return true;
    }

    private static bool Refuse(string key, string value, string why, bool localOnly = false)
    {
        PolicyRefusals.Add(RefusalKind.Property, Prefix + key, value, why, localOnly);
        return false;
    }

    /// <summary>Ends the placement and says nothing. The next frame takes the ghost down.</summary>
    private static void End()
    {
        RustHost.PlaceFree(_s.Placement);
        _s.Placement = 0;
    }

    /// <summary>Ends the placement with no place chosen, and tells the server.</summary>
    private static void Cancel()
    {
        End();
        ServerPolicy.Emit(PlaceEvent, "");
    }

    /// <summary>Per frame: where the player and the pointer are, and the ghost to match. Allocation-free once it stands.</summary>
    private static void Tick()
    {
        if (_s.Placement == 0) { PlaceGhost.Drop(); return; }
        DbId world = DbScene.World();
        if (!PlaceGhost.Stand(_s.Model, _s.Serial, world))
        {
            _s.Log?.Always($"PlaceService: the ghost of '{_s.Model}' cannot stand -- its area is gone or no model was built; the placement is cancelled");
            Cancel();
            PlaceGhost.Drop();
            return;
        }
        IntPtr me = CameraService.PlayerCreature();
        if (me != IntPtr.Zero) RustHost.PlacePlayer(_s.Placement, new CNWCObject(me).Position);
        if (RustHost.UiMouseState(out int mx, out int my) && RustHost.PlaceFollows(_s.Placement, mx, my)
            && PlaceGhost.Ground(world, mx, my, out Vector3 at))
            RustHost.PlaceGround(_s.Placement, at);
        PlaceGhost.Show(RustHost.PlaceRead(_s.Placement));
    }

    private static bool Placing => _s.Placement != 0 && GameGate.InWorld;

    private static bool OnButton(bool down, int button, int x, int y)
    {
        if (button is not (ButtonLeft or ButtonRight)) return false;
        if (!Takes(ref _s.Held, 1 << button, down, Placing)) return false;
        if (!down) return true;
        if (button == ButtonRight) Cancel();
        else if (RustHost.PlaceClick(_s.Placement) is string place)
        {
            End();
            ServerPolicy.Emit(PlaceEvent, place.Split(';'));
        }
        return true;
    }

    /// <summary>Is a press taken, which it is while <paramref name="placing"/>, or a release, which goes with its press? A press
    /// forgets the one before it, whose release may never have come.</summary>
    private static bool Takes(ref int held, int bit, bool down, bool placing)
    {
        bool had = (held & bit) != 0;
        held &= ~bit;
        if (!down) return had;
        if (placing) held |= bit;
        return placing;
    }

    private static bool OnWheel(int dy)
    {
        if (!Placing) return false;
        RustHost.PlaceWheel(_s.Placement, dy, Shift());
        return true;
    }

    private static unsafe bool Shift() => EngineFn.SdlGetModState != null && (EngineFn.SdlGetModState() & ShiftMods) != 0;

    private static bool OnEscape()
    {
        if (!Placing) return false;
        Cancel();
        return true;
    }
}
