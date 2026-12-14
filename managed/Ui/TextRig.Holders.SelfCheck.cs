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

    /// <summary>Regression: requesting a body/small face pair when the second face overflows and triggers a full sheet
    /// re-bake must return BOTH faces and the epoch from the post-rebake sheet (never pairing a stale pre-rebake body
    /// face with the new epoch), and <see cref="BakedFacePair(float, float, out GlyphAtlas?, out GlyphAtlas?, out int)"/>
    /// must snapshot both faces atomically from one sheet with zero allocations.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void FacePairSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TextRig.FacePairSelfCheck");
        const string owner = "cx-facepair-check";
        const float bodyPx = 89f, smallPx = 87f;
        string effDef = FontRegistry.Effective(FontRegistry.DefaultName);
        AtlasSheet? wasSheet = _sheet;
        int wasEpoch = _atlasEpoch;
        bool hadBody = false, hadSmall = false;
        try
        {
            var v1Default = new GlyphAtlas { LineHeight = 18f, SolidU = 2f / 512f, SolidV = 2f / 512f };
            var v1Body = new GlyphAtlas { LineHeight = bodyPx, SolidU = 2f / 512f, SolidV = 2f / 512f };
            var v2Default = new GlyphAtlas { LineHeight = 18f, SolidU = 2f / 1024f, SolidV = 2f / 1024f };
            var v2Body = new GlyphAtlas { LineHeight = bodyPx, SolidU = 2f / 1024f, SolidV = 2f / 1024f };
            var v2Small = new GlyphAtlas { LineHeight = smallPx, SolidU = 2f / 1024f, SolidV = 2f / 1024f };

            var sheetV1 = new AtlasSheet();
            sheetV1.AddTestFace(effDef, 18f, v1Default);
            var sheetV2 = new AtlasSheet();
            sheetV2.AddTestFace(effDef, 18f, v2Default);
            sheetV2.AddTestFace(effDef, bodyPx, v2Body);
            sheetV2.AddTestFace(effDef, smallPx, v2Small);

            lock (_bakeLock)
            {
                if (_requests.Count == 0) _requests.Add(new FaceRequest(effDef, [], 18f));
                hadBody = _requests.Exists(r => r.Typeface == effDef && r.Px == bodyPx);
                hadSmall = _requests.Exists(r => r.Typeface == effDef && r.Px == smallPx);
                _sheet = sheetV1;
            }

            int rebakes = 0;
            FacePairCore(
                FontRegistry.DefaultName, bodyPx, smallPx, owner,
                tryAppend: (sheet, req) =>
                {
                    if (req.Px == bodyPx)
                    {
                        sheet.AddTestFace(req.Typeface, req.Px, v1Body);
                        return true;
                    }
                    return false; // second face overflows sheetV1
                },
                rebake: () =>
                {
                    rebakes++;
                    System.Threading.Volatile.Write(ref _sheet, sheetV2);
                    System.Threading.Interlocked.Increment(ref _atlasEpoch);
                    return true;
                },
                out GlyphAtlas? gotBody, out GlyphAtlas? gotSmall, out int gotEpoch);

            check.Expect(rebakes == 1, $"overflow on second face executes at most one rebake (got {rebakes})");
            check.Expect(ReferenceEquals(gotBody, v2Body) && ReferenceEquals(gotSmall, v2Small),
                         "both returned faces come from the post-rebake sheet (no stale v1 body face)");
            check.Expect(gotBody != null && gotSmall != null && gotBody.SolidU == 2f / 1024f && gotBody.SolidU == gotSmall.SolidU,
                         "body and small share the new sheet's SolidU/SolidV");
            check.Expect(gotEpoch == wasEpoch + 1 && gotEpoch == AtlasEpoch,
                         $"returned epoch matches post-rebake epoch ({gotEpoch} vs {wasEpoch + 1})");

            // Hot snapshot: zero-alloc, returns both faces + epoch from the live sheet, falls back cleanly on a miss.
            BakedFacePair(bodyPx, smallPx, out GlyphAtlas? snapBody, out GlyphAtlas? snapSmall, out int snapEpoch);
            check.Expect(ReferenceEquals(snapBody, v2Body) && ReferenceEquals(snapSmall, v2Small) && snapEpoch == gotEpoch,
                         "BakedFacePair returns both baked faces and exact epoch");
            BakedFacePair(bodyPx, 79f, out GlyphAtlas? missBody, out GlyphAtlas? missSmall, out _);
            check.Expect(ReferenceEquals(missBody, v2Body) && ReferenceEquals(missSmall, v2Body),
                         "BakedFacePair falls back missing small face to body face");
            BakedFacePair(77f, 79f, out GlyphAtlas? defBody, out GlyphAtlas? defSmall, out _);
            check.Expect(ReferenceEquals(defBody, v2Default) && ReferenceEquals(defSmall, v2Default),
                         "BakedFacePair falls back missing pair to sheet Default");
            AllocMark mark = AllocMark.Start();
            for (int i = 0; i < 100; i++) BakedFacePair(bodyPx, smallPx, out _, out _, out _);
            check.Expect(mark.Delta() == 0, $"100 BakedFacePair calls allocate nothing ({mark.Delta()} B)");

            ReleaseFace(FontRegistry.DefaultName, bodyPx, owner);
            ReleaseFace(FontRegistry.DefaultName, smallPx, owner);

            // Partial append + refused rebake: appended first face stays requested/held, refused second is rolled back.
            var sheetV3 = new AtlasSheet();
            sheetV3.AddTestFace(effDef, 18f, v1Default);
            lock (_bakeLock) _sheet = sheetV3;
            int epochBeforeRefusal = AtlasEpoch;
            FacePairCore(
                FontRegistry.DefaultName, bodyPx, smallPx, owner,
                tryAppend: (sheet, req) =>
                {
                    if (req.Px == bodyPx) { sheet.AddTestFace(req.Typeface, req.Px, v1Body); return true; }
                    return false;
                },
                rebake: () => false,
                out GlyphAtlas? refBody, out GlyphAtlas? refSmall, out int refEpoch);
            bool keptBody, droppedSmall;
            lock (_bakeLock)
            {
                keptBody = _requests.Exists(r => r.Typeface == effDef && r.Px == bodyPx);
                droppedSmall = !_requests.Exists(r => r.Typeface == effDef && r.Px == smallPx);
            }
            check.Expect(ReferenceEquals(refBody, v1Body) && ReferenceEquals(refSmall, v1Body) && refEpoch == epochBeforeRefusal,
                         "refused rebake keeps appended body face, falls back small to body, preserves epoch");
            check.Expect(keptBody && droppedSmall, "refused rebake preserves appended request and rolls back refused request");
            ReleaseFace(FontRegistry.DefaultName, bodyPx, owner);
        }
        finally
        {
            lock (_bakeLock)
            {
                _sheet = wasSheet;
                _atlasEpoch = wasEpoch;
                _holders.Remove((effDef, bodyPx));
                _holders.Remove((effDef, smallPx));
                if (!hadBody) _requests.RemoveAll(r => r.Typeface == effDef && r.Px == bodyPx);
                if (!hadSmall) _requests.RemoveAll(r => r.Typeface == effDef && r.Px == smallPx);
                _requests.RemoveAll(r => r.Typeface == "cx-holders-first");
            }
        }
        log.Info(check.Ok ? "TextRig.FacePairSelfCheck: passed" : "TextRig.FacePairSelfCheck: FAILED");
    }
}
