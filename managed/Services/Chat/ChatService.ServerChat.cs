using CX.Framework;

namespace CX.Services.Chat;

public sealed unsafe partial class ChatService
{
    /// <summary>Current server chat minor latched by <c>cx_host::services::chat</c>'s
    /// <c>HandleServerToPlayerChat</c> chain hook (priority 10), or <see cref="Core.InboundChannel.NoMinor"/>.</summary>
    internal static int ServerChatMinor => RustHost.ChatServerMinor();
}
