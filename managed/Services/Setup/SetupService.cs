using System;
using CX.Alloy;
using CX.Engine;
using CX.Framework;
using CX.Services.Anim;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Services.Workshop;
using CX.Ui;

namespace CX.Services.Setup;

/// <summary>
/// The setup window of the main menu: when it comes up, its faces, its input, and what a choice does. It asks once,
/// a new player and one who had CX before it existed, and again from <b>Set up CX again</b> in the settings.
/// </summary>
public sealed class SetupService : IExtenderService
{
    private sealed class SetupState
    {
        public ExtenderLog? Log;
        public Window? Host;
        public readonly SetupWindow View = new();
        public readonly ThemedSkin Skin = new(), RowSkin = new();
        public VertexBatch? Back, Front, Rows;
        /// <summary>A client somebody plays: not a model compile and not a self-check.</summary>
        public bool Playing;
        /// <summary>Frames the main menu has stood, for <see cref="RustHost.SetupOpens"/>.</summary>
        public uint Steady;
        /// <summary>The suggested quality level for a new player, or -1.</summary>
        public int Quality = -1;
        public float BodyPx, SmallPx, TitlePx;
        public int Epoch = -1;
    }

    private static readonly SetupState _s = new();
    private const string FaceOwner = "setup";
    /// <summary>The setup a choice in this window replaced, beside <c>cx.cfg</c>.</summary>
    internal const string BackupName = "cx-before-setup.cfg";

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _s.Playing = EngineLink.InClient() && !ModelCompile.HeadlessActive;
        if (_s.Playing)
        {
            SetupKnobs.MarkFirstRun(Settings.Existed);
            AnimKnobs.Migrate(Settings.Existed);
        }
        // Not focusable, as every window that keeps its own keyboard: a framework focus change would drop it unseen.
        _s.Host = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.AboveNui,
            Focusable = false,
            CapturesPointer = true,
            AboveScreenFade = true,
            HitTestOverride = static (_, _) => _s.View.Open,
            OnMouseButton = OnMouseButton,
            OnMouseMotion = static (x, y) => _s.View.Open && Do(_s.View.Pointer(null, x, y)),
            OnMouseWheel = static dy => { if (_s.View.Open) _s.View.Wheel(dy); return _s.View.Open; },
            OnKey = static (key, mods) => _s.View.Open && Do(_s.View.Key(key, (mods & SdlKeymod.Shift) != 0)),
            DrawContent = Draw,
        };
    }

    /// <summary>The settings' <b>Set up CX again</b>: the window over the main menu, with nothing picked.</summary>
    internal static void OpenAgain()
    {
        if (!GameGate.AtMainMenu || _s.View.Open) return;
        KnobPanelService.Close();
        Show(SetupReason.Again);
    }

    /// <summary>The settings' undo: the setup a choice in this window replaced, and the present one kept in its place.</summary>
    internal static string BringBack() => SettingsShare.SwapBack(BackupName, "Your earlier setup is back");

    private static void Show(SetupReason reason)
    {
        if (_s.Host == null || _s.Log == null) return;
        string? refused = VkBackend.Refusal(_s.Log);
        _s.Quality = -1;
        if (reason == SetupReason.FirstRun && refused == null)
        {
            (byte kind, ulong bytes) = VkBackend.ProbedClass;
            _s.Quality = RustHost.SetupSuggestPreset(kind, bytes);
            _s.Log.Info($"SetupService: card kind {kind} with {bytes >> 20} MiB of its own: quality {Quality.Preset.Values[_s.Quality]} suggested");
        }
        _s.View.Begin(reason, refused);
        _s.Log.Info($"SetupService: opened ({reason})");
        UiHost.BringToFront(_s.Host);
        _s.Host.SuppressChords = true;
        UiHost.RequestKeyboard(_s.Host, true);
        UiSound.PlayOpen();
    }

    private static void Hide()
    {
        if (!_s.View.Open) return;
        _s.View.Open = false;
        if (_s.Host is { } w)
        {
            w.SuppressChords = false;
            if (w.WantsKeyboard) UiHost.RequestKeyboard(w, false);
        }
        foreach (float px in new[] { _s.BodyPx, _s.SmallPx, _s.TitlePx })
            if (px > 0f) TextRig.ReleaseFace(px, FaceOwner);
        (_s.BodyPx, _s.SmallPx, _s.TitlePx, _s.Epoch) = (0f, 0f, 0f, -1);
        _s.Log?.Info("SetupService: closed");
        UiSound.PlayClose();
    }

    private static bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (!_s.View.Open) return false;
        return button != 1 || Do(_s.View.Pointer(down, x, y));
    }

    /// <summary>Carry out what the pointer or a key answered. Always true: the window lets nothing through to the menu
    /// behind it.</summary>
    private static bool Do(byte action)
    {
        SetupWindow v = _s.View;
        switch (action)
        {
            case RustHost.SetupNone:
                return true;
            case RustHost.SetupMoved:
                UiSound.PlayCheck();
                return true;
            case RustHost.SetupToAdjust:
                Adjust();
                break;
            case RustHost.SetupBack:
                v.Failed = null;
                v.Go(RustHost.SetupChoose);
                break;
            case RustHost.SetupUse:
                Use(Picked(v), v.Model.Page == RustHost.SetupAdjust ? v.Draft : null);
                break;
            case RustHost.SetupSkip when v.Reason == SetupReason.FirstRun:
                Use(SetupPages.Cards[SetupPages.Fixes], null);
                break;
            case RustHost.SetupSkip:
                SetupKnobs.Stage.Set(SetupKnobs.Done);
                Leave("Your setup is just as you left it");
                break;
            case RustHost.SetupLater:
                Leave("Your setup is saved");
                break;
            case RustHost.SetupQuit:
                KnobFile.Flush();
                if (!RustHost.ClientQuit()) HudToast.Push("CX couldn't close the game", "Please close it with Exit in the main menu.", ToastKind.Warn);
                Hide();
                return true;
        }
        UiSound.PlayButton();
        return true;
    }

    private static SetupCard? Picked(SetupWindow v) => v.Model.Card < SetupPages.Cards.Length ? SetupPages.Cards[v.Model.Card] : null;

    /// <summary>Turn to the second page, its rows as the picked card would set them, or as they are now without one.</summary>
    private static void Adjust()
    {
        SetupWindow v = _s.View;
        SetupCard? card = Picked(v);
        v.Failed = null;
        v.Rows = SetupPages.Rows(_s.Quality);
        v.Draft = Array.ConvertAll(v.Rows, r => new RustSetupRow { Choices = (byte)r.Choices.Length, Value = (byte)(card != null ? r.Under(card) : r.Now()) });
        v.Go(RustHost.SetupAdjust);
    }

    /// <summary>Set the choice, and say what waits for a restart. A player who had a setup gets it saved first; when that
    /// fails nothing is set.</summary>
    private static void Use(SetupCard? card, RustSetupRow[]? draft)
    {
        SetupWindow v = _s.View;
        v.Failed = v.Reason != SetupReason.FirstRun && SettingsShare.Save(BackupName) is string error
            ? $"Nothing has changed. CX couldn't save your current setup, so it left everything alone ({error})." : null;
        if (v.Failed != null) { v.Changed(); return; }
        SetupPageRow[] rows = draft != null ? v.Rows : SetupPages.Rows(_s.Quality);
        SetupPages.Apply(card, rows, draft, _s.Quality);
        v.Waits = SetupPages.WaitsForRestart(rows, v.NoGraphics != null);
        _s.Log?.Info($"SetupService: set {card?.Title ?? "the present setup"}{(draft != null ? ", adjusted" : "")}; after a restart: {(v.Waits.Count > 0 ? string.Join(", ", v.Waits) : "nothing")}");
        if (v.Waits.Count > 0) v.Go(RustHost.SetupRestart);
        else Leave("All set. Have fun!");
    }

    private static void Leave(string said)
    {
        Hide();
        HudToast.Push(said, "Want to change something? Click the gear at the lower left.", ToastKind.Success, 8.0);
    }

    /// <summary>The faces for this screen, fetched again when the size or the sheet they are on changes.</summary>
    private static void Faces(float vw, float vh)
    {
        SetupWindow v = _s.View;
        (float scale, float body, float small, float title) = SetupWindow.Fit(vw, vh, Metrics.GameUiScale);
        if (body == _s.BodyPx && small == _s.SmallPx && title == _s.TitlePx && scale == v.FitScale && _s.Epoch == TextRig.AtlasEpoch) return;
        foreach (float px in new[] { _s.BodyPx, _s.SmallPx, _s.TitlePx })
            if (px > 0f && px != body && px != small && px != title) TextRig.ReleaseFace(px, FaceOwner);
        (_s.BodyPx, _s.SmallPx, _s.TitlePx, v.FitScale) = (body, small, title, scale);
        TextRig.Face(title, FaceOwner);   // first: baking it may move the sheet the other two are read from
        TextRig.FacePair(body, small, FaceOwner, out v.Body, out v.Small, out _s.Epoch);
        v.Title = TextRig.Face(title, FaceOwner);
        v.Changed();
    }

    /// <summary>Every frame, also while closed: watches for the main menu, then draws the window until it is answered or the
    /// menu goes away.</summary>
    private static void Draw()
    {
        if (!_s.Playing || _s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        bool menu = GameGate.AtMainMenu;
        if (!_s.View.Open)
        {
            int stage = SetupKnobs.Stage.V;
            if (!RustHost.SetupOpens(ref _s.Steady, menu, stage != SetupKnobs.Done && FontContent.Scanned && !KnobPanelService.IsOpen)) return;
            Show(stage == SetupKnobs.FirstRun ? SetupReason.FirstRun : SetupReason.Existing);
        }
        else if (!menu) { Hide(); return; }

        float vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0f || vh <= 0f) return;
        Faces(vw, vh);
        SetupWindow v = _s.View;
        if (!v.Place(vw, vh, _s.Log)) return;
        VertexBatch back = Fresh(ref _s.Back, v.Body!), front = Fresh(ref _s.Front, v.Body!), rows = Fresh(ref _s.Rows, v.Body!);
        Skin? skin = _s.Skin.Begin(_s.Log, "setup"), rowSkin = _s.RowSkin.Begin(_s.Log, "setup rows");
        v.Emit(back, front, rows, skin, rowSkin);
        v.Draw(back, front, rows, skin, rowSkin);
    }

    private static VertexBatch Fresh(ref VertexBatch? b, GlyphAtlas face)
    {
        b ??= new VertexBatch(face.SolidU, face.SolidV);
        b.Reset(face.SolidU, face.SolidV);
        return b;
    }
}
