using System.Reflection;

namespace CX.Framework;

/// <summary>The one place the product names itself (spec §4.1 About): what <c>/about</c> and the About submenu
/// print, and the address the hotkey handshake advertises (<c>HotkeyProtocol.AbuseContact</c>).</summary>
public static class Product
{
    public const string Name = "NWNCX:EE";
    public const string Authors = "Michał Piasecki and vickydotbat";
    public const string Contact = "mpiasecki720@protonmail.com";
    public const string Url = "https://github.com/nwncxee/cx/releases";
    /// <summary>Where a crash with the extender loaded is reported (<c>CrashReport</c>).</summary>
    public const string Issues = "https://github.com/nwncxee/cx/issues";

    /// <summary><c>AssemblyInformationalVersion</c>: what <c>build.sh</c> stamps from <c>git describe</c>.</summary>
    public static readonly string Version = Assembly.GetExecutingAssembly()
        .GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "unknown";

    private sealed class ProductState
    {
        public Func<string?>? GpuInfo;
    }

    private static readonly ProductState _state = new();

    /// <summary>Optional GPU + driver fingerprint supplied once the Vulkan backend probes a device, shown in About.</summary>
    public static Func<string?>? GpuInfo
    {
        get => _state.GpuInfo;
        set => _state.GpuInfo = value;
    }

    /// <summary>The About status lines: name + version, authors, contact, and (when Vulkan probed) GPU + driver.
    /// The releases URL is the group's link row, which the bare command prints beneath these.</summary>
    public static string About()
    {
        string? gpu = _state.GpuInfo?.Invoke();
        return gpu is { Length: > 0 }
            ? $"{Name} {Version}\nauthors: {Authors}\ncontact: {Contact}\ngpu: {gpu}"
            : $"{Name} {Version}\nauthors: {Authors}\ncontact: {Contact}";
    }
}
