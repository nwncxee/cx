using System;
using System.Globalization;
using System.IO;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Framework;

namespace CX.Services.Workshop;

/// <summary>
/// Background metadata fetcher for Steam Workshop titles, descriptions, and tags using Steam's public
/// <c>ISteamRemoteStorage/GetPublishedFileDetails/v1/</c> endpoint. Synchronous blocking HTTP runs strictly
/// on a dedicated background thread with OpenSSL availability guards on Linux.
/// </summary>
internal static class WorkshopSteamApi
{
    public const string DetailsUrl = "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
    public const int BatchSize = 50;
    public const int ResponseMaxBytes = 4 * 1024 * 1024;
    private static readonly TimeSpan RequestTimeout = TimeSpan.FromSeconds(15);

    /// <summary>The OpenSSL libraries .NET's TLS accepts on Linux, newest first (matches <c>UpdateService</c>).</summary>
    internal static readonly string[] SslNames = ["libssl.so.3", "libssl.so.1.1"];

    private sealed class SslProbeState
    {
        public readonly object Gate = new();
        public bool Checked;
        public bool Available;
        public bool? TestOverride;
    }

    private static readonly SslProbeState _ssl = new();

    internal static bool HttpsAvailable => _ssl.TestOverride ?? LiveHttpAvailable(null);

    internal static bool? TestHttpsAvailableOverride
    {
        get => _ssl.TestOverride;
        set => _ssl.TestOverride = value;
    }

    private static bool TryLoadAndFreeSsl(string name)
    {
        if (!NativeLibrary.TryLoad(name, out IntPtr handle)) return false;
        NativeLibrary.Free(handle);
        return true;
    }

    private static bool LiveHttpAvailable(ExtenderLog? log)
    {
        lock (_ssl.Gate)
        {
            if (_ssl.Checked) return _ssl.Available;
            _ssl.Available = IsHttpAvailable(OperatingSystem.IsLinux(), TryLoadAndFreeSsl, log);
            _ssl.Checked = true;
            return _ssl.Available;
        }
    }

    internal static bool IsHttpAvailable(bool linux, Func<string, bool> tryLoad, ExtenderLog? log)
    {
        if (!linux) return true;
        foreach (string name in SslNames)
            if (tryLoad(name)) return true;
        log?.Info("Workshop metadata fetch: off, no libssl.so.3 or libssl.so.1.1 loads on this machine");
        return false;
    }

    internal static string BuildFormBody(ReadOnlySpan<ulong> ids)
    {
        var sb = new StringBuilder(32 + ids.Length * 32);
        sb.Append("itemcount=").Append(ids.Length.ToString(CultureInfo.InvariantCulture));
        for (int i = 0; i < ids.Length; i++)
        {
            sb.Append("&publishedfileids[").Append(i.ToString(CultureInfo.InvariantCulture)).Append("]=")
              .Append(ids[i].ToString(CultureInfo.InvariantCulture));
        }
        return sb.ToString();
    }

    private static HttpClient NewClient()
    {
        var http = new HttpClient { Timeout = RequestTimeout };
        http.DefaultRequestHeaders.UserAgent.TryParseAdd($"NWNCX-EE/{Product.Version}");
        return http;
    }

    internal static byte[]? PostForm(string url, string formBody)
    {
        using HttpClient http = NewClient();
        return PostForm(http, url, formBody);
    }

    internal static byte[]? PostForm(HttpClient http, string url, string formBody)
    {
        try
        {
            using var req = new HttpRequestMessage(HttpMethod.Post, url)
            {
                Content = new StringContent(formBody, Encoding.UTF8, "application/x-www-form-urlencoded"),
            };
            using var cts = new CancellationTokenSource(http.Timeout);
            using HttpResponseMessage res = http.Send(req, HttpCompletionOption.ResponseHeadersRead, cts.Token);
            if (!res.IsSuccessStatusCode || res.Content.Headers.ContentLength > ResponseMaxBytes)
                return null;
            using var reg = cts.Token.Register(static s => ((IDisposable)s!).Dispose(), res);
            using Stream body = res.Content.ReadAsStream(cts.Token);
            using var buf = new MemoryStream();
            byte[] chunk = new byte[8192];
            for (int n; (n = body.Read(chunk)) > 0;)
            {
                if (buf.Length + n > ResponseMaxBytes) return null;
                buf.Write(chunk, 0, n);
            }
            return buf.ToArray();
        }
        catch (HttpRequestException) { return null; }
        catch (IOException) { return null; }
        catch (OperationCanceledException) { return null; }
        catch (InvalidOperationException) { return null; }
    }

    internal static int FetchBatches(
        ulong[] ids,
        Func<string, byte[]?> post,
        Func<byte[], int> ingest,
        ExtenderLog? log,
        out string statusMsg)
    {
        if (ids.Length == 0)
        {
            statusMsg = "All mod names are already cached";
            return 0;
        }

        int totalUpdated = 0;
        int failedBatches = 0;
        int consecutiveFails = 0;
        bool aborted = false;
        int batches = (ids.Length + BatchSize - 1) / BatchSize;
        for (int b = 0; b < batches; b++)
        {
            int offset = b * BatchSize;
            int len = Math.Min(BatchSize, ids.Length - offset);
            string form = BuildFormBody(ids.AsSpan(offset, len));
            byte[]? json = post(form);
            if (json == null || json.Length == 0)
            {
                failedBatches++;
                if (++consecutiveFails >= 2) { aborted = true; break; }
                continue;
            }
            consecutiveFails = 0;
            totalUpdated += ingest(json);
        }

        if (totalUpdated > 0)
        {
            statusMsg = aborted
                ? $"Fetched {totalUpdated} mod(s); aborted after {failedBatches} failed batch(es)"
                : failedBatches == 0
                    ? $"Fetched Steam metadata for {totalUpdated} mod(s)"
                    : $"Fetched {totalUpdated} mod(s); {failedBatches} batch(es) failed";
        }
        else if (failedBatches > 0)
        {
            statusMsg = "Steam Web API request failed or offline";
        }
        else
        {
            statusMsg = "No Workshop metadata returned by Steam";
        }
        log?.Info($"Workshop: {statusMsg}");
        return totalUpdated;
    }

    internal static int FetchLiveBatches(ulong[] ids, ExtenderLog? log, out string statusMsg)
    {
        if (!LiveHttpAvailable(log))
        {
            statusMsg = "HTTPS unavailable (missing libssl)";
            return 0;
        }
        using HttpClient http = NewClient();
        return FetchBatches(
            ids,
            form => PostForm(http, DetailsUrl, form),
            static bytes => RustHost.WorkshopIngestSteamJson(bytes),
            log,
            out statusMsg);
    }
}

/// <summary>Per-service coordinator owning the single in-flight background metadata fetch thread.</summary>
internal sealed class WorkshopMetadataFetcher
{
    private readonly object _gate = new();
    private volatile bool _inFlight;
    private volatile string _statusText = "";

    public bool InFlight => _inFlight;
    public string StatusText => _statusText;

    public (bool InFlight, string Message) SnapshotStatus() => (_inFlight, _statusText);

    public bool Start(bool includeCached, ExtenderLog? log, Action<int, string>? onFinished)
    {
        bool notifyEmpty = false;
        lock (_gate)
        {
            if (_inFlight) return false;
            ulong[] ids = RustHost.WorkshopMissingMetaIds(includeCached);
            if (ids.Length == 0)
            {
                _statusText = "All mod names are cached";
                notifyEmpty = true;
            }
            else
            {
                _inFlight = true;
                _statusText = $"Fetching {ids.Length} mod(s) from Steam...";
                var thread = new Thread(() =>
                {
                    int updated = 0;
                    string msg = "";
                    try
                    {
                        updated = WorkshopSteamApi.FetchLiveBatches(ids, log, out msg);
                    }
                    catch (Exception ex)
                    {
                        try { log?.Info($"Workshop metadata fetch faulted: {ex.Message}"); } catch { }
                        msg = "Steam Web API request failed";
                    }
                    finally
                    {
                        lock (_gate)
                        {
                            _statusText = msg;
                            _inFlight = false;
                        }
                        if (onFinished != null)
                        {
                            try { onFinished(updated, msg); }
                            catch (Exception ex)
                            {
                                try { log?.Info($"Workshop metadata completion callback faulted: {ex.Message}"); } catch { }
                            }
                        }
                    }
                })
                {
                    IsBackground = true,
                    Name = "cx-workshop-meta",
                };
                try
                {
                    thread.Start();
                    return true;
                }
                catch (Exception ex)
                {
                    lock (_gate)
                    {
                        _inFlight = false;
                        _statusText = "Steam Web API worker unavailable";
                    }
                    try { log?.Info($"Workshop metadata worker start failed: {ex.Message}"); } catch { }
                    return false;
                }
            }
        }
        if (notifyEmpty) onFinished?.Invoke(0, "All mod names are cached");
        return false;
    }
}
