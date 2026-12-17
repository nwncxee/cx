namespace CX.Services.Chat.Core;

/// <summary>Resolves between player names and live connection-scoped PlayerIds. The client implementation
/// walks the engine's player roster; tests inject a fake. A roster entry has two names, as it does in the
/// engine: the PLAYER (account) name, which <c>/tp</c> takes and every Tell pin is keyed by, and the CHARACTER
/// name, which <c>/t</c> takes and which several players can share.</summary>
public interface IPlayerResolver
{
    /// <summary>A CHARACTER name somebody typed or clicked → live PlayerId: the first roster entry with that
    /// character name, as vanilla's <c>/t</c> finds it; never a player name. Null when nobody bears it.</summary>
    uint? Resolve(string name);

    /// <summary>PLAYER (account) name → live PlayerId, as vanilla's <c>/tp</c> finds it; never a character name.
    /// Null when the player is offline / unknown.</summary>
    uint? ResolvePlayer(string playerName) => Resolve(playerName);

    /// <summary>PlayerId → CHARACTER name, or null when the id is stale / unknown. What a Tell tab is labelled
    /// with; never a key, because character names are not unique.</summary>
    string? NameOf(uint playerId) => null;

    /// <summary>PlayerId → PLAYER (account) name, or null when the id is stale / unknown. The one name space
    /// every Tell pin lives in: a line's sender, incoming-tell routing and the outbound echo all use it.</summary>
    string? PlayerNameOf(uint playerId) => NameOf(playerId);

    /// <summary>Creature object id → live PlayerId of the player playing that creature, or null when no player
    /// does. Exact where a name is not: several players can share one character name.</summary>
    uint? PlayerOfCreature(uint creatureId) => null;

    /// <summary>A CHARACTER name → the object id a party invitation to that player names, as vanilla's
    /// <c>/invite</c> finds it. Null when nobody bears the name.</summary>
    uint? PartyObjectOf(string characterName) => null;

    /// <summary>PlayerId → the creature object id that player plays, or null when the id is stale / unknown.</summary>
    uint? CreatureOf(uint playerId) => null;

    /// <summary>The local player's ingest-space playerId, or null off-module / pre-load. Used to
    /// distinguish outbound Tell echoes (which carry your own id) from genuine incoming Tells.</summary>
    uint? LocalIngestId() => null;

    /// <summary>Every CHARACTER name on the roster, in roster order; Tab completion's fallback after the area.</summary>
    IReadOnlyList<string> OnlineNames() => Array.Empty<string>();
}
