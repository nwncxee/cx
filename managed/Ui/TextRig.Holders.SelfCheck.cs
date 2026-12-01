using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Ui;

public static unsafe partial class TextRig
{
    /// <summary>A face two owners hold stays on the sheet until both let go. Oracle: the two owners and the
    /// request, planted by hand and taken out after.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void HoldersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TextRig.HoldersSelfCheck");
        string tf = FontRegistry.Effective("cx-holders-selfcheck");
        const float px = 97f;
        bool planted;
        lock (_bakeLock)
        {
            planted = _requests.Count == 0;
            if (planted) _requests.Add(new FaceRequest("cx-holders-first", [], 1f));
            _holders[(tf, px)] = new HashSet<string>(StringComparer.Ordinal) { "a", "b" };
            _requests.Add(new FaceRequest(tf, [], px));
        }
        ReleaseFace(tf, px, "a");
        bool kept;
        lock (_bakeLock) kept = _requests.Exists(r => r.Typeface == tf && r.Px == px);
        check.Expect(kept, "one holder letting go leaves the face its other holder still uses");
        ReleaseFace(tf, px, "b");
        lock (_bakeLock)
        {
            check.Expect(!_requests.Exists(r => r.Typeface == tf && r.Px == px), "the last holder letting go drops the face");
            _holders.Remove((tf, px));
            _requests.RemoveAll(r => r.Typeface == tf && r.Px == px);
            if (planted) _requests.RemoveAll(r => r.Typeface == "cx-holders-first");
        }
        log.Info(check.Ok ? "TextRig.HoldersSelfCheck: passed" : "TextRig.HoldersSelfCheck: FAILED");
    }

    /// <summary>Owned <see cref="Faces(string, float, float, string)"/> drops unshared sizes and style-face
    /// reconciliation reclaims prior GUI scales instead of leaking across scale changes.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void ScaleReclaimSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TextRig.ScaleReclaimSelfCheck");

        // Owned Faces() holds both sizes under its owner and releases both cleanly when dropped.
        const string pairOwner = "cx-pair-owner";
        const float px1 = 91f, px2 = 93f;
        AtlasSheet? wasSheet = _sheet;
        string effDef = FontRegistry.Effective(FontRegistry.DefaultName);
        bool had1 = false, had2 = false;
        try
        {
            lock (_bakeLock)
            {
                if (_requests.Count == 0) _requests.Add(new FaceRequest("cx-holders-first", [], 1f));
                had1 = _requests.Exists(r => r.Typeface == effDef && r.Px == px1);
                had2 = _requests.Exists(r => r.Typeface == effDef && r.Px == px2);
                var sheet = new AtlasSheet();
                sheet.AddTestFace(effDef, px1, new GlyphAtlas { LineHeight = px1 });
                sheet.AddTestFace(effDef, px2, new GlyphAtlas { LineHeight = px2 });
                _sheet = sheet;
                if (!had1) _requests.Add(new FaceRequest(effDef, [], px1));
                if (!had2) _requests.Add(new FaceRequest(effDef, [], px2));
            }
            Faces(FontRegistry.DefaultName, px1, px2, pairOwner);
            bool bothHeld;
            lock (_bakeLock)
                bothHeld = _holders.TryGetValue((effDef, px1), out var h1) && h1.Contains(pairOwner)
                        && _holders.TryGetValue((effDef, px2), out var h2) && h2.Contains(pairOwner);
            check.Expect(bothHeld, "Faces(..., owner) registers owner on both baked sizes");
            ReleaseFace(FontRegistry.DefaultName, px1, pairOwner);
            ReleaseFace(FontRegistry.DefaultName, px2, pairOwner);
            bool bothGone;
            lock (_bakeLock)
                bothGone = !_requests.Exists(r => r.Typeface == effDef && (r.Px == px1 || r.Px == px2));
            check.Expect(bothGone, "releasing owner drops both unshared sizes");
        }
        finally
        {
            lock (_bakeLock)
            {
                _sheet = wasSheet;
                _holders.Remove((effDef, px1));
                _holders.Remove((effDef, px2));
                if (!had1) _requests.RemoveAll(r => r.Typeface == effDef && r.Px == px1);
                if (!had2) _requests.RemoveAll(r => r.Typeface == effDef && r.Px == px2);
                _requests.RemoveAll(r => r.Typeface == "cx-holders-first");
            }
        }

        // AddStyleFaces reclaims previous scale's style faces instead of leaking them across scale changes.
        UiCategory.Declare();
        float savedUi = Metrics.GameUiScale;
        var grp = new KnobGroup("cx-stylereclaim", "Test", "Style reclaim", null, null, true, Effect.Live, null, null, "", register: false);
        var style = new TextStyle(grp, "reclaim-check", size: 29);
        TextStyle.TrackForTest(style, true);
        string effStyle = FontRegistry.Effective(style.FaceName);
        try
        {
            Metrics.GameUiScale = 1f;
            lock (_bakeLock)
            {
                if (_requests.Count == 0) _requests.Add(new FaceRequest("cx-holders-first", [], 1f));
                AddStyleFaces();
                bool has29 = _styleState.Held.Contains((effStyle, 29f)) && _requests.Exists(r => r.Typeface == effStyle && r.Px == 29f);
                check.Expect(has29, "AddStyleFaces requests registered style face at 1x (29px)");
                Metrics.GameUiScale = 3f;
                AddStyleFaces();
                bool reclaimed = !_styleState.Held.Contains((effStyle, 29f)) && !_requests.Exists(r => r.Typeface == effStyle && r.Px == 29f)
                              && _styleState.Held.Contains((effStyle, 87f)) && _requests.Exists(r => r.Typeface == effStyle && r.Px == 87f);
                check.Expect(reclaimed, "AddStyleFaces drops 29px and holds 87px when GameUiScale moves to 3x");
            }
        }
        finally
        {
            Metrics.GameUiScale = savedUi;
            TextStyle.TrackForTest(style, false);
            lock (_bakeLock)
            {
                AddStyleFaces();
                _requests.RemoveAll(r => r.Typeface == "cx-holders-first");
            }
        }
        log.Info(check.Ok ? "TextRig.ScaleReclaimSelfCheck: passed" : "TextRig.ScaleReclaimSelfCheck: FAILED");
    }
}
