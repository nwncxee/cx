namespace CX.Framework;

/// <summary>The sound-teardown rows of <see cref="EngineLayout"/>: what CX writes to stand the engine's own
/// streaming thread down before its OpenAL context dies.</summary>
public static unsafe partial class EngineLayout
{
    // ================= CExoSoundStreamThread =================
    // Laid out per OS, so each half was read off its own three bodies. Linux (ctor @0x675630, dtor @0x67a440,
    // AsyncSoundStreamThreadProc @0x677730): a pthread_t, a pthread_cond_t and a pthread_mutex_t precede the
    // flag. Windows (name-exported, ctor rva 0x1da9d0, dtor rva 0x1daf10, thread proc rva 0x1db400): a thread
    // handle at +0 and a CRITICAL_SECTION at +0x10 precede it, and the proc reads the global's own +0x18.

    /// <summary>CExoSoundStreamThread -&gt; the int its detached thread loop spins on: zero means keep going.
    /// The constructor zeroes it and only the destructor -- an <c>atexit</c> that never joins the thread --
    /// writes 1, which is why CX writes it first.</summary>
    public static readonly int StreamThreadStop = Field<int>("CExoSoundStreamThread", "stop");

    /// <summary>CExoStreamingSoundSourceInternal -&gt; OpenAL <c>ALuint</c> source handle at +0x0 on both
    /// Linux (<c>SetVolume</c> @0x577790) and Windows (<c>Pause</c> rva 0x1df0e0).</summary>
    public static readonly int StreamInternalSource = Field<uint>("CExoStreamingSoundSourceInternal", "source");

    /// <summary>CExoStreamingSoundSourceInternal -&gt; the 16-byte NUL-padded <c>CResRef</c> of the file it was last told to
    /// play, which <c>GetFilePlaying</c> copies out (Linux @0x574350, Windows rva 0x1d99d0: +0xa0 on both).</summary>
    public static readonly int StreamInternalFile = Field<byte>("CExoStreamingSoundSourceInternal", "file", count: 16);

    /// <summary>CExoSoundSourceInternal -&gt; the 16-byte NUL-padded <c>CResRef</c> of its sound, in the <c>CResHelper</c> base
    /// whose <c>SetResRef</c> writes it (Linux @0x575060, Windows rva 0x1da070: +0x10 on both).</summary>
    public static readonly int SoundSrcResRef = Field<byte>("CExoSoundSourceInternal", "resref", count: 16);
}
