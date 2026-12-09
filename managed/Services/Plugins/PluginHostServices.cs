using System.Reflection;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>One feature service a native plugin asks for by name (sdk/cx_plugin.h <c>service</c>): a C table of its
/// own, described in <c>sdk/services/&lt;name&gt;.h</c>, plus the hook points CX fires for it. A class implementing this
/// is found by itself; adding a service touches no shared list.</summary>
internal interface IPluginHostService
{
    /// <summary>The name a plugin passes, e.g. <c>cx.model</c>.</summary>
    string Name { get; }
    /// <summary>The newest table version this host serves; a plugin asking for a newer one gets null.</summary>
    uint Version { get; }
    /// <summary>Declares the service's hook points (<see cref="HookPoints.DeclareHost"/>) and takes what it needs from
    /// the host. Called once, before the first plugin loads, whether or not any plugin asks for the service.</summary>
    void Prepare(HookService hooks, ExtenderLog log);
    /// <summary>The service's table for the plugin <paramref name="pluginId"/>; must outlive the process.</summary>
    unsafe void* Table(string pluginId);
}

/// <summary>Every <see cref="IPluginHostService"/> in CX, discovered and prepared once.</summary>
internal static class PluginHostServices
{
    private sealed class ServicesState
    {
        public IPluginHostService[] All = [];
        public bool Prepared;
    }

    private static readonly ServicesState _s = new();

    internal static IPluginHostService[] All => _s.All;

    /// <summary>Finds and prepares the services, the first time a plugin is about to load.</summary>
    internal static void Prepare(HookService hooks, ExtenderLog log)
    {
        if (_s.Prepared) return;
        _s.Prepared = true;
        _s.All = Assembly.GetExecutingAssembly().GetTypes()
            .Where(t => typeof(IPluginHostService).IsAssignableFrom(t) && t is { IsAbstract: false, IsInterface: false })
            .OrderBy(t => t.Name, StringComparer.Ordinal)
            .Select(t => (IPluginHostService)Activator.CreateInstance(t)!)
            .ToArray();
        foreach (IPluginHostService s in _s.All)
        {
            try { s.Prepare(hooks, log); }
            catch (Exception e) { log.Info($"plugins: service {s.Name} failed to prepare: {e.Message}"); }
        }
        log.Info($"plugins: services {string.Join(", ", _s.All.Select(s => $"{s.Name} v{s.Version}"))}");
    }
}
