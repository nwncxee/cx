using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Nui;

internal sealed record CxSet(string Key, string Value, string? Bind);

internal sealed class CxPlan
{
    public readonly List<CxSet> Sets = new();
    public readonly List<PolicyRefusal> Refused = new();
}

/// <summary>
/// Thin facade translating window JSON <c>"cx"</c> members through Rust <c>cx_core::nui_cx::translate</c>.
/// </summary>
internal static class CxTranslate
{
    internal const string Member = "cx";

    internal static CxPlan Translate(string windowId, string json)
    {
        var plan = new CxPlan();
        nint handle = RustHost.NuiCxPlanTranslate(windowId, json);
        if (handle == 0) return plan;
        try
        {
            RustHost.NuiCxPlanCounts(handle, out nuint sets, out nuint refused);
            for (nuint i = 0; i < sets; i++)
            {
                var (key, val, bind) = RustHost.NuiCxPlanSetAt(handle, i);
                plan.Sets.Add(new CxSet(key, val, bind));
            }
            for (nuint i = 0; i < refused; i++)
            {
                var (kind, key, val, reason) = RustHost.NuiCxPlanRefusalAt(handle, i);
                plan.Refused.Add(new PolicyRefusal(0, (RefusalKind)kind, key, val, reason));
            }
        }
        finally { RustHost.NuiCxPlanFree(handle); }
        return plan;
    }

    /// <summary>Oracle: hand-written window JSON in the shape NWScript's <c>NuiWindow</c> builds, and the keys the contract documents for it.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        CxPlan p = Translate("w1", """
            {"type":"window","root":{"type":"col","children":[
              {"type":"image","value":"@model:doll","cx":{"model":{"target":"player","drag":1,"yaw":{"bind":"doll_yaw"},"rot":[0,90,0],"anim":true}}},
              {"type":"label","id":"tip","cx":{"card":[{"width":300}],"pick":"@item:1f"}}]},
              "cx":{"background":0,"fadein":150,"cardstyle":{"pad":4},"held":{"size":40}}}
            """);
        string Get(string k) => p.Sets.Find(s => s.Key == k)?.Value ?? "<none>";
        check.Expect(p.Refused.Count == 0, "a valid window refuses nothing: " + string.Join("|", p.Refused.ConvertAll(r => r.Key + ":" + r.Reason)));
        check.Expect(Get("nui" + ".w1.background") == "0" && Get("nui" + ".w1.fadein") == "150", "window members become nui.<id>.<member>");
        check.Expect(Get("cardstyle") == "{\"pad\":4}" && Get("held.size") == "40", "cardstyle and held members map to their documented keys");
        check.Expect(Get("model.doll.target") == "player" && Get("model.doll.drag") == "1" && Get("model.doll.rot") == "0,90,0" && Get("model.doll.anim") == "1",
                     "model members become model.<key>.<member> with the key from the image resref");
        check.Expect(p.Sets.Exists(s => s.Key == "model.doll.yaw" && s.Bind == "doll_yaw"), "a {bind} value is a bound setting");
        check.Expect(Get("card.tip") == "[{\"width\":300}]" && Get("held.pick.tip") == "@item:1f", "card and pick key by the element id");

        CxPlan bad = Translate("w2", """
            {"root":{"type":"label","cx":{"card":{},"model":{"yaw":1},"bogus":1,"pick":"x"}},"cx":{"opacity":{"x":1}}}
            """);
        check.Expect(bad.Sets.Count == 0 && bad.Refused.Count == 5, "no id, no image, an unknown member and an unusable value are all refused, none set: " + bad.Refused.Count);
        check.Expect(bad.Refused.Exists(r => r.Key == "nui" + ".w2.opacity" && r.Kind == RefusalKind.Window), "a refused window member is a window refusal");
        check.Expect(Translate("w3", "{not json").Refused.Count == 1, "unreadable JSON is one refusal");
        check.Expect(Translate("w4", "{\"root\":{\"type\":\"spacer\"}}").Sets.Count == 0, "a window with no cx member sets nothing");
        log.Info(check.Ok ? "CxTranslate.SelfCheck: passed" : "CxTranslate.SelfCheck: FAILED");
    }
}
