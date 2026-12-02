using CX.Ui;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Action feedback overlay for the action-camera crosshair, backed by <c>cx_host::services::mouse_look</c>.</summary>
internal static class ActionFeedback
{
    private const byte MinorAttack = 0x02, MinorUseFeat = 0x06, MinorUseSkill = 0x07,  // not-an-offset: NWN protocol minor opcode
                       MinorDialog = 0x0d, MinorUseItem = 0x10, MinorUseObject = 0x11, MinorCastSpell = 0x17, MinorTargetSelected = 0x1c;  // not-an-offset: NWN protocol minor opcode

    private const long PulseMs = 350;
    private const float PulseFrom = 6f, PulseTo = 22f, PulseTick = 7f;
    private const float AttackRing = 17f, DotHalf = 1.6f, DotDrop = 15f;
    private const float AttackR = 1f, AttackG = 0.28f, AttackB = 0.22f;

    internal static void Draw(VertexBatch b, float cx, float cy, float s, float t)
    {
        RustActionFeedbackSample smp = RustHost.ActionFeedbackSample();
        if (smp.Ready == 0 || smp.Enabled == 0) return;

        long age = smp.NowMs - smp.AtMs;
        if (smp.AtMs != 0 && (ulong)age < PulseMs)
        {
            float p = age / (float)PulseMs;
            float d = (PulseFrom + (PulseTo - PulseFrom) * p) * s, half = PulseTick * s * 0.5f, al = (1f - p) * 0.85f;
            b.Rect(cx - half, cy - d - t, cx + half, cy - d + t, 1f, 1f, 1f, al);
            b.Rect(cx - half, cy + d - t, cx + half, cy + d + t, 1f, 1f, 1f, al);
            b.Rect(cx - d - t, cy - half, cx - d + t, cy + half, 1f, 1f, 1f, al);
            b.Rect(cx + d - t, cy - half, cx + d + t, cy + half, 1f, 1f, 1f, al);
        }
        if (smp.Attacking != 0) Ring(b, cx, cy, AttackRing * s, t, AttackR, AttackG, AttackB, 0.55f);
        if (smp.Queued > 0)
        {
            float k = DotHalf * s, y = cy + DotDrop * s;
            b.Rect(cx - k, y - k, cx + k, y + k, 1f, 1f, 1f, 0.8f);
        }
    }

    private static void Ring(VertexBatch b, float cx, float cy, float k, float t, float r, float g, float bl, float a)
    {
        b.Rect(cx - k, cy - k - t, cx + k, cy - k + t, r, g, bl, a);
        b.Rect(cx - k, cy + k - t, cx + k, cy + k + t, r, g, bl, a);
        b.Rect(cx - k - t, cy - k, cx - k + t, cy + k, r, g, bl, a);
        b.Rect(cx + k - t, cy - k, cx + k + t, cy + k, r, g, bl, a);
    }

    internal static string Name(byte minor) => minor switch
    {
        MinorAttack => "attack",
        MinorUseFeat => "feat",
        MinorUseSkill => "skill",
        MinorDialog => "talk",
        MinorUseItem => "item",
        MinorUseObject => "use",
        MinorCastSpell => "cast",
        MinorTargetSelected => "target",
        _ => "-",
    };
}
