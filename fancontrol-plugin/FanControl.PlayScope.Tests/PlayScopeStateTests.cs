using System;
using System.IO;
using FanControl.PlayScope;

internal static class PlayScopeStateTests
{
    private static int _passed;
    private static int _failed;

    public static int Main()
    {
        Run(nameof(ParsesActiveOnlineMatch), ParsesActiveOnlineMatch);
        Run(nameof(ParsesSinglePlayerSession), ParsesSinglePlayerSession);
        Run(nameof(StaleStateResetsToIdle), StaleStateResetsToIdle);
        Run(nameof(MalformedOrWrongVersionResetsToIdle), MalformedOrWrongVersionResetsToIdle);
        Run(nameof(ReaderTracksFileChangesAndMissingFile), ReaderTracksFileChangesAndMissingFile);

        Console.WriteLine($"PlayScopeStateTests: {_passed} passed, {_failed} failed");
        return _failed == 0 ? 0 : 1;
    }

    private static void Run(string name, Action test)
    {
        try
        {
            test();
            _passed++;
            Console.WriteLine($"  ok  {name}");
        }
        catch (Exception ex)
        {
            _failed++;
            Console.Error.WriteLine($"  FAIL {name}: {ex.Message}");
        }
    }

    private static void Assert(bool condition, string message)
    {
        if (!condition) throw new Exception(message);
    }

    private static void ParsesActiveOnlineMatch()
    {
        const string json = "{\"version\":1,\"updated_unix\":1700000000,\"game_active\":true,\"in_match\":true,\"in_session\":true,\"session_kind\":\"match\",\"game\":\"Counter-Strike \\\"2\\\" \\\\ Beta\"}\n";
        var s = PlayScopeState.Parse(json, nowUnix: 1700000003);
        Assert(s.IsFresh, "expected fresh state");
        Assert(s.GameActive, "expected game_active");
        Assert(s.InMatch, "expected in_match");
        Assert(s.InSession, "expected in_session");
        Assert(s.SessionKind == "match", $"unexpected session_kind: {s.SessionKind}");
        Assert(s.Game == "Counter-Strike \"2\" \\ Beta", $"unexpected game: {s.Game}");
    }

    private static void ParsesSinglePlayerSession()
    {
        const string json = "{\"version\":1,\"updated_unix\":1700000000,\"game_active\":true,\"in_match\":false,\"in_session\":true,\"session_kind\":\"play\",\"game\":\"Elden Ring\"}\n";
        var s = PlayScopeState.Parse(json, nowUnix: 1700000005);
        Assert(s.IsFresh, "expected fresh state");
        Assert(s.GameActive, "expected game_active");
        Assert(!s.InMatch, "expected in_match=false");
        Assert(s.InSession, "expected in_session=true");
        Assert(s.SessionKind == "play", $"unexpected session_kind: {s.SessionKind}");
    }

    private static void StaleStateResetsToIdle()
    {
        const string json = "{\"version\":1,\"updated_unix\":1700000000,\"game_active\":true,\"in_match\":true,\"in_session\":true,\"session_kind\":\"match\",\"game\":\"The Finals\"}\n";
        var s = PlayScopeState.Parse(json, nowUnix: 1700000020, maxAgeSeconds: 15);
        Assert(!s.IsFresh, "expected stale state");
        Assert(!s.GameActive && !s.InMatch && !s.InSession, "expected all flags false when stale");
    }

    private static void MalformedOrWrongVersionResetsToIdle()
    {
        Assert(!PlayScopeState.Parse("", 100).IsFresh, "empty string should be idle");
        Assert(!PlayScopeState.Parse("{not json", 100).IsFresh, "bad json should be idle");
        Assert(!PlayScopeState.Parse("{\"version\":2,\"updated_unix\":100,\"in_match\":true}", 100).IsFresh, "version 2 should be ignored");
    }

    private static void ReaderTracksFileChangesAndMissingFile()
    {
        string dir = Path.Combine(Path.GetTempPath(), "playscope-fc-dotnet-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string file = Path.Combine(dir, "fancontrol-state.json");
            var reader = new PlayScopeStateReader(file, maxAgeSeconds: 15);

            var missing = reader.Read(nowUnixOverride: 1000);
            Assert(!missing.IsFresh && !missing.InMatch, "missing file should be idle");

            File.WriteAllText(file, "{\"version\":1,\"updated_unix\":1000,\"game_active\":true,\"in_match\":true,\"in_session\":true,\"session_kind\":\"match\",\"game\":\"The Finals\"}\n");
            var active = reader.Read(nowUnixOverride: 1002);
            Assert(active.IsFresh && active.InMatch && active.Game == "The Finals", "expected active match");

            // Even if file wasn't modified, staleness clock should reset it once past maxAgeSeconds
            var expired = reader.Read(nowUnixOverride: 1020);
            Assert(!expired.IsFresh && !expired.InMatch, "cached file should expire once stale");
        }
        finally
        {
            try { Directory.Delete(dir, true); } catch { }
        }
    }
}
