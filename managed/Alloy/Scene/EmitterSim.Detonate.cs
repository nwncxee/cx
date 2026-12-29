using CX.Alloy.Db;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary><c>Detonate</c> @0x4aa770, which <c>MdlNodeEmitter::InternalCreateInstance</c> registers for
    /// every Explosion emitter on the Gob it is built with: an event <c>Gob::DoEvent</c>'s <c>strcasecmp</c>
    /// matches sets the burst request of each one, read and cleared by that emitter's next step. An appended piece's
    /// are of the same Gob (<c>Gob::Append</c>); a reference instance is an object with a Gob of its own, and what
    /// <c>ExpandReferenceParts</c> instances has none.</summary>
    internal static void DetonateEvent(DbId obj, byte* name)
    {
        if (name == null || !Seam.CallbackList.NameIs((nint)name, DetonateName)) return;
        var before = SceneDb.PiecesNow;
        cxrs_emitter_sim_detonate(_sim.Handle, obj.Value);
        SceneDb.SayCut(before);
    }

    /// <summary>The name the callback is registered under.</summary>
    private const string DetonateName = "Detonate";
}
