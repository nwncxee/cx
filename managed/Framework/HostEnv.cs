using System;
using System.IO;

namespace CX.Framework;

/// <summary>The only environment variables the extender reads, all the host's own. A setting is a knob, never a
/// variable (ADR 0025); <c>CX_MANAGED</c> is the bootstrap's, set before any managed code runs.</summary>
public static class HostEnv
{
    private sealed class FallbackState { public string? Dir; }
    private static readonly FallbackState _fallback = new();

    /// <summary>The user's home directory, falling back to the OS user profile or a private per-UID <c>0700</c>
    /// temp directory when <c>HOME</c> is unset (never bare world-writable <c>/tmp</c>).</summary>
#pragma warning disable RS0030 // HostEnv is the one reader of the environment
    public static string Home
    {
        get
        {
            if (Environment.GetEnvironmentVariable("HOME") is { Length: > 0 } h) return h;
            if (Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) is { Length: > 0 } prof) return prof;
            return FallbackHome();
        }
    }

    private static string FallbackHome()
    {
        if (_fallback.Dir is { } cached) return cached;
        try
        {
            // Directory.CreateTempSubdirectory uses atomic mkdtemp with mode 0700 on Unix (owner-only,
            // never follows symlinks or trusts a pre-existing predictable /tmp/cx-home-<uid> path).
            string created = Directory.CreateTempSubdirectory("cx-home-").FullName;
            _fallback.Dir = created;
            return created;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return AppContext.BaseDirectory;
        }
    }

    /// <summary>The XDG data directory: <c>XDG_DATA_HOME</c> when set, else <c>~/.local/share</c>.</summary>
    public static string DataHome => Environment.GetEnvironmentVariable("XDG_DATA_HOME") is { Length: > 0 } x
        ? x : Path.Combine(Home, ".local", "share");

    /// <summary>The path the native bootstrap loaded <c>cx_managed</c> from, or null outside the launcher.</summary>
    public static string? ManagedLibrary => Environment.GetEnvironmentVariable("CX_MANAGED");

    /// <summary>True when the launch opted into running self-checks inside a real game client (<c>CX_SELFCHECK=1</c>).</summary>
    public static bool SelfChecksRequested => Environment.GetEnvironmentVariable("CX_SELFCHECK") == "1";
#pragma warning restore RS0030
}
