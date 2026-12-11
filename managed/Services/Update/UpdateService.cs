using System.Net.Http;
using System.Reflection;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Update;

/// <summary>Declares the release notice on General » About and checks the releases page once a session, on a
/// background thread: a blocking request with a size cap and a timeout, judged against the built-in keys.</summary>
public sealed class UpdateService : IExtenderService
{
    /// <summary>The most a notice or its signature may weigh; a longer answer is dropped unread.</summary>
    private const int MaxBytes = 64 * 1024;
    /// <summary>Maximum HTTPS redirects followed when fetching a release notice or signature.</summary>
    private const int MaxRedirects = 5;
    /// <summary>How long one request may take before the session gives up on it.</summary>
    private static readonly TimeSpan RequestTimeout = TimeSpan.FromSeconds(15);

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        bool isWin = OperatingSystem.IsWindows();
        RustHost.UpdateServiceInit(hooks, isWin);
        Func<string, byte[]?> source = Source(OperatingSystem.IsLinux(), name => NativeLibrary.TryLoad(name, out _), Fetch, log);
        UpdateAbout a = Declare(General.About, Product.Version, OsName(isWin), AllowedSigners(), log,
                                source, SelectableText.Copy, GearAttention.Menu);
        new Thread(a.Notice.Check) { IsBackground = true, Name = "cx-update" }.Start();
    }

    /// <summary>The OS a release zip is named for: <c>windows</c> on Windows, else <c>linux</c>.</summary>
    internal static string OsName(bool windows) => RustHost.UpdateOsChannelName(windows);

    /// <summary>Declare the notice's knobs and the release key row on <paramref name="about"/>, over the build's
    /// <paramref name="allowedSigners"/> text, for an install of <paramref name="os"/>'s zip.</summary>
    internal static UpdateAbout Declare(KnobGroup about, string running, string os, string allowedSigners, ExtenderLog log,
                                        Func<string, byte[]?> fetch, Func<string, bool> copy, GearAttention gear)
    {
        UpdateKnobs k = UpdateKnobs.Declare(about);
        var notice = new UpdateNotice(k, running, os, ReleaseKeys.Parse(allowedSigners), log, fetch, copy, gear);
        return new UpdateAbout(k, notice, ReleaseKeyRow.Declare(about, allowedSigners, copy));
    }

    /// <summary>The OpenSSL libraries .NET's TLS accepts on Linux, newest first.</summary>
    internal static readonly string[] SslNames = ["libssl.so.3", "libssl.so.1.1"];

    /// <summary>The fetch the notice asks through: <paramref name="fetch"/>, or on a Linux machine where no
    /// <see cref="SslNames"/> library loads, one that answers nothing, since .NET aborts the process there.</summary>
    internal static Func<string, byte[]?> Source(bool linux, Func<string, bool> tryLoad, Func<string, byte[]?> fetch, ExtenderLog log)
    {
        bool anyLoaded = linux && SslNames.Any(tryLoad);
        if (RustHost.UpdateTlsSourceAllowed(linux, anyLoaded)) return fetch;
        log.Info("update check: off, no libssl.so.3 or libssl.so.1.1 loads on this machine");
        return _ => null;
    }

    /// <summary>The release keys built into this extender: <c>packaging/allowed_signers</c>, embedded.</summary>
    private static string AllowedSigners()
    {
        using Stream? s = Assembly.GetExecutingAssembly().GetManifestResourceStream("allowed_signers");
        if (s == null) return "";
        using var r = new StreamReader(s);
        return r.ReadToEnd();
    }

    /// <summary>GET <paramref name="url"/> over HTTPS only, following up to <see cref="MaxRedirects"/> HTTPS
    /// redirects; null on any failure, scheme downgrade, or payload past <see cref="MaxBytes"/>.</summary>
    private static byte[]? Fetch(string url)
    {
        try
        {
            if (!Uri.TryCreate(url, UriKind.Absolute, out Uri? current) || current.Scheme != Uri.UriSchemeHttps)
                return null;
            using var handler = new HttpClientHandler { AllowAutoRedirect = false };
            using var http = new HttpClient(handler) { Timeout = RequestTimeout };
            for (int hop = 0; hop <= MaxRedirects; hop++)
            {
                using var req = new HttpRequestMessage(HttpMethod.Get, current);
                using HttpResponseMessage res = http.Send(req, HttpCompletionOption.ResponseHeadersRead);
                int status = (int)res.StatusCode;
                Uri? next = res.Headers.Location is { } loc ? (loc.IsAbsoluteUri ? loc : new Uri(current, loc)) : null;
                byte decision = RustHost.UpdateHttpRedirectDecision(
                    status, hop, next != null && next.Scheme == Uri.UriSchemeHttps, next != null);
                if (decision == RustHost.UpdateHttpRedirect)
                {
                    current = next!;
                    continue;
                }
                if (decision != RustHost.UpdateHttpAccept
                    || (res.Content.Headers.ContentLength is { } cl && !RustHost.UpdatePayloadSizeOk(cl, 0)))
                    return null;
                using Stream body = res.Content.ReadAsStream();
                using var buf = new MemoryStream();
                byte[] chunk = new byte[8192];
                for (int n; (n = body.Read(chunk)) > 0;)
                {
                    if (!RustHost.UpdatePayloadSizeOk(buf.Length, n)) return null;
                    buf.Write(chunk, 0, n);
                }
                return buf.ToArray();
            }
            return null;
        }
        catch (HttpRequestException) { return null; }
        catch (IOException) { return null; }
        catch (OperationCanceledException) { return null; }
        catch (UriFormatException) { return null; }
    }
}

/// <summary>What About holds for the release notice: its knobs, the notice they act on, and the release key row.</summary>
internal sealed record UpdateAbout(UpdateKnobs Knobs, UpdateNotice Notice, ReleaseKeyRow Key);
