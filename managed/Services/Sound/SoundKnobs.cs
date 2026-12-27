using CX.Framework;

namespace CX.Services.Sound;

/// <summary>The <c>sound</c> group. Every row changes playback only -- no audio file is touched, and a vanilla player
/// hears what they always did. The panel carries the output, the speaker test, walls, reverb and the per-kind faders;
/// the repetition and loudness repairs of the stock data, and every simulation internal, are Chat-only keys (ADR 0030).
/// Touched from <see cref="SoundService.Initialize"/>, so the group declares whether or not the service arms.</summary>
internal static class SoundKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Crossfade, Pathing, PitchVariance, RandomStart, Fix3d, Compressor, Limiter, PlaceLoops;
    internal static readonly Knob<int> Output, Layout, Occlusion, Reverb, Curve, Rays, Bounces, Order, DupCap, Voices3d, Voices2d, MuteBackground;
    internal static readonly Knob<float> ReverbDb, RainDb, Duration, Rolloff, Taper, Air, Detune, DriftDb, Normalize, ShelfDb, DuckDb, Master, Ui;
    internal static readonly Knob<float> Ambient, Footsteps, Combat, Spells, Voices, Other;
    internal static readonly Knob<string> Resampler;

    /// <summary>Output: what the first bus fixes (Restart).</summary>
    internal const int OutAuto = 0, OutHeadphones = 1, OutSpeakers = 2;

    /// <summary>MuteBackground: when to mute all game audio automatically.</summary>
    internal const int MuteBgOff = 0, MuteBgUnfocused = 1, MuteBgMinimized = 2;

    /// <summary>Each category's loudness target (gated RMS, dBFS) for <see cref="Normalize"/>: ambient beds sit well
    /// under the one-shots that happen in front of them. In category order (ambient, footsteps, combat, spells, voices, other).
    /// ponytail: constants, not knobs -- the per-category volume rows are what a player moves.</summary>
    internal static readonly float[] Targets = { -30f, -26f, -20f, -22f, -20f, -22f };

    static SoundKnobs()
    {
        G = KnobGroup.Declare("sound", "Audio", "Sound", master: "Enable CX audio (Steam Audio)",
            masterHelp: "Upgrades 3D positional audio with directional hearing, wall muffling, room reverb, and per-category volume sliders. Off uses stock game audio.",
            masterChanged: SoundService.Master, order: 500, title: "Sound");
        Enabled = G.Master!;

        G.Section("Volume mix");
        Master = G.Slider("master", "Master volume", 0f, 1.5f, 0.05f, 1f, changed: SoundService.PushDevice,
            help: "Overall volume for all game audio, including music and UI.");
        Ui = G.Slider("ui", "UI sounds", 0f, 1.5f, 0.05f, 1f, changed: SoundService.PushUi,
            help: "Volume for interface and inventory sounds (button clicks, panels, item pickup and drop). Set to 0 to mute.");
        MuteBackground = G.Dropdown("mutebg", "Mute in background",
            new[] { MuteBgOff, MuteBgUnfocused, MuteBgMinimized }, MuteBgOff,
            new[] { "Off", "When unfocused", "When minimized" }, changed: SoundService.PushDevice,
            help: "Automatically mutes all game audio when the window loses focus or is minimized. Pairs well with desktop chat notifications.");
        Ambient = G.Slider("ambient", "Ambience", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for environmental loops like fires, water, and crowds.");
        Combat = G.Slider("combat", "Combat", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for weapon swings, hits, and projectiles.");
        Spells = G.Slider("spells", "Spells", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for spellcasting and magic effects in the world.");
        Voices = G.Slider("voices", "Creature voices", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for creature cries, battle calls, and 3D speech.");
        Footsteps = G.Slider("footsteps", "Footsteps", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for character and creature footsteps.");
        Other = G.Slider("other", "Other world sounds", -24f, 12f, 1f, 0f, "dB", changed: SoundService.Push,
            help: "Volume adjustment for doors, placeables, and other scripted world sounds.");

        G.Section("Mix polish");
        DupCap = G.Slider("copies", "Max identical sounds", 0, 8, 1, 2, tier: Tier.Advanced, changed: SoundService.Push,
            help: "Limits how many copies of the same sound can play at once, keeping the nearest ones (0 = unlimited).");
        Normalize = G.Slider("normalize", "Balance sound loudness", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced, changed: SoundService.Push,
            help: "Gently evens out overly loud or quiet recordings so ambience stays under combat and speech. Set to 0 to leave original volumes.");
        Crossfade = G.Toggle("crossfade", "Crossfade music & ambience", true, Tier.Advanced,
            help: "Smoothly blends new music and area ambience in while the previous track fades out, also from one area to the "
                + "next: rain that falls in both plays on through the load.");

        G.Section("Output device");
        Output = G.Dropdown("output", "Audio output", new[] { OutAuto, OutHeadphones, OutSpeakers }, OutAuto,
            new[] { "Automatic", "Headphones (HRTF)", "Speakers" }, effect: Effect.Restart,
            help: "Headphones uses 3D binaural audio (HRTF) for pinpoint direction. Speakers pans across your speaker setup. Automatic detects headphones.");
        Layout = G.Dropdown("layout", "Speaker layout", new[] { 0, 2, 4, 6, 8 }, 0,
            new[] { "Automatic", "Stereo", "Quad", "5.1", "7.1" }, effect: Effect.Restart,
            help: "Speaker channel setup used in Speakers mode. Leave on Automatic unless your system reports the wrong layout.");
        G.Button("test", "Play speaker test", SoundService.TestTone,
            help: "Plays a short test sound ahead, right, behind, and left of your character so you can verify your output setup.");

        G.Section("3D acoustics");
        Occlusion = G.Dropdown("occlusion", "Wall muffling", new[] { 0, 1, 2 }, 2,
            new[] { "No effect", "Block sound", "Muffle sound" }, changed: SoundService.Push,
            help: "Controls how walls between you and a sound affect it. Muffle dampens treble realistically; Block silences it completely.").NeedsAlloy();
        Reverb = G.Dropdown("reverb", "Environmental reverb", new[] { 0, 1, 2, 3, 4 }, 1,
            new[] { "Off", "Room", "Every sound", "Area preset", "Room (smooth)" }, changed: SoundService.Push,
            help: "Adds echoes off walls and ceilings. Room models the space around you; Every sound adds per-source echoes (higher CPU); Area preset uses classic zone presets; Room (smooth) measures how long the space around you rings and plays a smoother, cleaner reverb of that length.").PartialAlloy();
        ReverbDb = G.Slider("reverblevel", "Reverb level", -24f, 6f, 1f, -6f, "dB", Tier.Advanced, changed: SoundService.Push,
            help: "Adjusts how loud echoes are compared to the dry sound.");
        Pathing = G.Toggle("pathing", "Sound around corners", false, Tier.Advanced, changed: SoundService.Push,
            help: "Routes sounds around walls through nearby doorways and corridors. Analyses each area in the background on entry (uses extra CPU on large areas).").NeedsAlloy();

        RainDb = G.Slider("rainreverb", "Reverb in rain", -24f, 0f, 1f, -9f, "dB", Tier.ChatOnly,
            help: "Rain soaks up echoes: the reverb drops by this much in a full downpour, less in light rain.");
        G.Section("Distance");
        Curve = G.Dropdown("curve", "Distance falloff", new[] { 1, 0 }, 1,
            new[] { "Natural", "Stock" }, tier: Tier.ChatOnly, changed: SoundService.Push,
            help: "Natural keeps a sound at full volume inside the radius its author set, then halves it with every "
                + "doubling of distance. Stock fades everything in a straight line from one metre.");
        Air = G.Slider("air", "Distance dulling", 0f, 4f, 0.25f, 2f, "x", Tier.ChatOnly, changed: SoundService.Push,
            help: "Far sounds lose their treble, as they do through air. 0 turns it off.");
        // ponytail: off by default -- nothing tells a deliberate area-wide bed (e.g. rain: non-positional, volume 127,
        // the toolset's default 1/10 m) from a misplaced one; a per-area or per-resref list is the upgrade
        PlaceLoops = G.Toggle("placeloops", "Place area-wide loops", false, Tier.ChatOnly,
            help: "A looping placed sound its builder left non-positional plays everywhere in the area at one volume. "
                + "On, it plays from where it was placed instead, fading over the distances the builder set. That fixes a "
                + "misplaced loop that is heard through walls, and silences a deliberate area-wide one (rain) past a few metres.");
        Fix3d = G.Toggle("level3d", "Positional level fix", true, Tier.ChatOnly, changed: SoundService.Push,
            help: "The stock game plays positional sounds 6 dB quieter than interface sounds. This evens them out.");
        G.Section("Repetition");
        PitchVariance = G.Toggle("pitchvariance", "Pitch variation", true, Tier.ChatOnly, changed: SoundService.Push,
            help: "Footsteps, hits and creature sounds vary in pitch from play to play, as the game's data asks. The stock "
                + "game computes the variation and never applies it.");
        RandomStart = G.Toggle("randomstart", "Stagger loops", true, Tier.ChatOnly, changed: SoundService.Push,
            help: "Looping sounds start at a random point, so two copies of the same loop do not play in lockstep.");
        Detune = G.Slider("detune", "Loop detune", 0f, 0.05f, 0.005f, 0.03f, tier: Tier.ChatOnly, changed: SoundService.Push,
            help: "Each looping sound plays slightly sharp or flat, so copies of one loop do not reinforce each other.");
        DriftDb = G.Slider("drift", "Loop drift", 0f, 3f, 0.25f, 1.5f, "dB", Tier.ChatOnly, changed: SoundService.Push,
            help: "Looping sounds drift slowly in level and brightness instead of repeating exactly.");
        G.Section("Mix");
        ShelfDb = G.Slider("ambienttreble", "Ambient treble", -12f, 0f, 1f, -3f, "dB", Tier.ChatOnly, changed: SoundService.Push,
            help: "Takes the hiss and crackle off looping ambient sounds, fires especially.");
        DuckDb = G.Slider("duck", "Ambience ducking", -12f, 0f, 1f, -4f, "dB", Tier.ChatOnly, changed: SoundService.Push,
            help: "Positional ambient loops step back while fighting or speech is audible, and with the area music as "
                + "loud as it plays.");
        G.Section("Simulation");
        Compressor = G.Toggle("compressor", "Soften peaks", true, Tier.ChatOnly, changed: SoundService.Push,
            help: "Gently compresses the positional mix so a loud moment does not jump out.");
        Limiter = G.Toggle("limiter", "Output limiter", true, Tier.ChatOnly, changed: SoundService.PushDevice,
            help: "OpenAL's final limiter, which keeps the whole mix from clipping.");
        Resampler = G.Dropdown("resampler", "Resampler", new[] { "", "23rd order Sinc", "47th order Sinc" }, "23rd order Sinc",
            new[] { "OpenAL default", "Sinc, 24 point", "Sinc, 48 point" }, tier: Tier.ChatOnly, changed: SoundService.PushResampler,
            help: "How music, interface and other non-positional sounds are converted to your output rate.");
        Rays = G.Slider("rays", "Reverb rays", 512, 8192, 512, 1024, tier: Tier.ChatOnly, changed: SoundService.Push,
            help: "Rays traced to find echoes. More is smoother and costs CPU.");
        Bounces = G.Slider("bounces", "Reverb bounces", 1, 32, 1, 16, tier: Tier.ChatOnly, changed: SoundService.Push,
            help: "How many times each ray reflects: the echo lasts only as long as its bounces carry it, so few sound like a small room anywhere. A cave triples it and a dungeon doubles it. More costs CPU on the sound simulation thread.");
        Duration = G.Slider("duration", "Reverb length", 0.5f, 2f, 0.1f, 1f, "s", Tier.ChatOnly, changed: SoundService.Push,
            help: "The longest echo tail simulated.");
        Order = G.Slider("order", "Reverb directionality", 1, 2, 1, 1, tier: Tier.ChatOnly, effect: Effect.Restart,
            help: "Ambisonic order of the echoes: 2 places them more precisely and costs more CPU.");
        Rolloff = G.Slider("rolloff", "Falloff strength", 0.25f, 2f, 0.05f, 1f, "x", Tier.ChatOnly, changed: SoundService.Push,
            help: "How fast Natural falloff loses level past a sound's full-volume radius.");
        Taper = G.Slider("fade", "Fade-out start", 0.5f, 1f, 0.05f, 0.75f, "x far", Tier.ChatOnly, changed: SoundService.Push,
            help: "Where, as a fraction of a sound's audible range, it starts fading to silence so it never cuts off.");
        Voices3d = G.Slider("voices3d", "Positional voices", 16, 64, 8, 32, tier: Tier.ChatOnly, effect: Effect.Restart,
            help: "How many positional sounds may play at once. The stock game allows 16.");
        Voices2d = G.Slider("voices2d", "Interface voices", 16, 64, 8, 24, tier: Tier.ChatOnly, effect: Effect.Restart,
            help: "How many non-positional sounds may play at once. The stock game allows 16.");
    }
}
