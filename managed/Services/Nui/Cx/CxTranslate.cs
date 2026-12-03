using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Nui;

internal sealed record CxSet(string Key, string Value, string? Bind);

internal sealed class CxPlan
{
    public readonly List<CxSet> Sets = new();
    public readonly List<PolicyRefusal> Refused = new();
    public bool Headless;
    public string? PayloadBind;
}

/// <summary>
/// Thin facade translating window JSON <c>"cx"</c> and <c>"cx_policy"</c> members through Rust <c>cx_core::nui_cx::translate</c>.
/// </summary>
internal static class CxTranslate
{
    internal const string Member = "cx";
    internal const string PolicyMember = "cx_policy";

    internal static CxPlan Translate(string windowId, string json)
    {
        var plan = new CxPlan();
        nint handle = RustHost.NuiCxPlanTranslate(windowId, json);
        if (handle == 0) return plan;
        try
        {
            plan.Headless = RustHost.NuiCxPlanHeadless(handle);
            plan.PayloadBind = RustHost.NuiCxPlanPayloadBind(handle);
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
        check.Expect(!p.Headless && p.PayloadBind == null, "a visual window is not headless");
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

        CxPlan pol = Translate("", """
            {"cx_policy":{"vfog.haze":0.3,"vfog.enabled":true,"vfog.*":null,"vfog.sun":{"bind":"sun_b"}}}
            """);
        check.Expect(pol.Headless && pol.PayloadBind == null && pol.Refused.Count == 0, "headless policy object refuses nothing");
        check.Expect(pol.Sets.Count == 4 && pol.Sets[0].Key == "vfog.*" && pol.Sets[0].Value == "", "wildcard release orders before sets");
        check.Expect(pol.Sets.Exists(s => s.Key == "vfog.enabled" && s.Value == "1"), "policy bool becomes 1/0");
        check.Expect(pol.Sets.Exists(s => s.Key == "vfog.haze" && s.Value == "0.3"), "policy float maps directly");
        check.Expect(pol.Sets.Exists(s => s.Key == "vfog.sun" && s.Bind == "sun_b"), "policy key accepts per-key bind");

        CxPlan polBind = Translate("", "{\"cx_policy\":{\"bind\":\"pol\"}}");
        check.Expect(polBind.Headless && polBind.PayloadBind == "pol" && polBind.Sets.Count == 0 && polBind.Refused.Count == 0,
                     "whole-payload bind produces headless plan with PayloadBind");

        CxPlan polLines = Translate("", "{\"cx_policy\":\"vfog.*=\\nvfog.enabled=1\\nvfog.haze=0.3\\n\"}");
        check.Expect(polLines.Headless && polLines.Refused.Count == 0 && polLines.Sets.Count == 3
                     && polLines.Sets[0].Key == "vfog.*" && polLines.Sets[1].Key == "vfog.enabled" && polLines.Sets[2].Key == "vfog.haze",
                     "PolicySet text form preserves exact line order");

        CxPlan polBad = Translate("", "{\"cx_policy\":123}");
        check.Expect(polBad.Headless && polBad.Sets.Count == 0 && polBad.Refused.Count == 1, "bad cx_policy is still headless and refused once");

        log.Info(check.Ok ? "CxTranslate.SelfCheck: passed" : "CxTranslate.SelfCheck: FAILED");
    }
}
