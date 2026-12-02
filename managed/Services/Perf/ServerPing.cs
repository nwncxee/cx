using System;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Threading;
using CX.Framework;

namespace CX.Services.Perf;

/// <summary>
/// Round-trip time to the connected server, shown by the <c>/fps</c> overlay. The client keeps no live latency figure
/// (<c>CNetLayerInternal::StartPing</c> drives the server-browser list, indexed by enumerate slot), so this measures it
/// with the engine's own connectionless probe -- an 11-byte <c>BNLM</c> datagram every server echoes as <c>BNLR</c>
/// whatever the connection state -- on its own UDP socket and thread. ponytail: through the relay it times the relay hop.
/// </summary>
internal static class ServerPing
{
    private const int PeriodMs = 1000, TimeoutMs = 2000;
    /// <summary>"BNLM" + our UDP port (u16, the receiver ignores it) + a tag byte + a tag u32, echoed back.</summary>
    private const int ProbeLen = 11;

    /// <summary>Server address packed as <c>(ipv4 &lt;&lt; 16) | port</c> -- one atomic long. 0 = no server.</summary>
    private static long _endpoint;
    private static Thread? _thread;

    /// <summary>Last measured round trip in ms, or -1 for "no number" (not connected, or no reply).</summary>
    internal static int LastMs = -1;

    /// <summary>Re-read the server address and start the prober on first call. Render thread, on the overlay's
    /// re-bake cadence -- the engine call heap-allocates a CExoString, so it must NOT run per frame.</summary>
    internal static void Refresh()
    {
        Interlocked.Exchange(ref _endpoint, ReadEndpoint());
        if (_thread != null) return;
        _thread = new Thread(Loop) { IsBackground = true, Name = "cx-ping" };
        _thread.Start();
    }

    /// <summary><see cref="PlayerIdentity.ServerAddress"/>, parsed; the address call is the one allocation.</summary>
    private static long ReadEndpoint() => Parse(PlayerIdentity.ServerAddress());

    /// <summary>Parse "a.b.c.d:port" via <c>cx_core::server_ping</c>. 0 = unparseable (main menu returns an empty string).</summary>
    private static long Parse(string s) => checked((long)RustHost.ServerPingParseEndpoint(s));

    /// <summary>Probe once a second for as long as the client is in a game. Background thread.</summary>
    private static void Loop()
    {
        Affinity.ClearThis();
        using var sock = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp)
        { ReceiveTimeout = TimeoutMs };
        byte[] tx = new byte[ProbeLen], rx = new byte[64];
        EndPoint any = new IPEndPoint(IPAddress.Any, 0);
        var sw = new Stopwatch();
        long known = 0; IPEndPoint? server = null; uint tag = 0;

        while (true)
        {
            long ep = Interlocked.Read(ref _endpoint);
            if (ep == 0 || !GameGate.InGame)
            {
                LastMs = -1; known = 0; server = null;
                BlockingWait.Sleep(PeriodMs, "the ping thread"); continue;
            }
            if (ep != known)
            {
                known = ep;
                uint ip = (uint)(ep >> 16);
                server = new IPEndPoint(
                    new IPAddress(new[] { (byte)(ip >> 24), (byte)(ip >> 16), (byte)(ip >> 8), (byte)ip }),
                    (int)(ep & 0xffff));
            }

            tag++;
            RustHost.ServerPingBuildProbe(tag, tx);
            sw.Restart();
            try
            {
                sock.SendTo(tx, server!);
                while (true)
                {
                    int n = sock.ReceiveFrom(rx, ref any);
                    if (RustHost.ServerPingMatchReply(rx, n, tag)) { LastMs = (int)sw.ElapsedMilliseconds; break; }
                }
            }
            catch (SocketException) { LastMs = -1; }
            BlockingWait.Sleep(PeriodMs, "the ping thread");
        }
    }

    /// <summary>Off-device check for the one piece of real logic here: the address parse.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        long want = (10L << 40 | 1L << 32 | 2L << 24 | 3L << 16) | 5121;
        bool ok = Parse("10.1.2.3:5121") == want && Parse("5121:10.1.2.3") == want
               && Parse("") == 0 && Parse("nope") == 0 && Parse("10.1.2:5121") == 0
               && Parse("10.1.2.300:5121") == 0 && Parse("10.1.2.3:99999") == 0;
        if (!ok) log.Info("ServerPing.SelfCheck FAIL: address parse");
    }
}
