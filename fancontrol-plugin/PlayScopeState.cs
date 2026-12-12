using System;
using System.Globalization;
using System.IO;
using System.Text;

namespace FanControl.PlayScope
{
    public sealed class PlayScopeState
    {
        public bool IsFresh { get; }
        public long UpdatedUnix { get; }
        public bool GameActive { get; }
        public bool InMatch { get; }
        public bool InSession { get; }
        public string SessionKind { get; }
        public string Game { get; }

        public static PlayScopeState Idle { get; } = new PlayScopeState(false, 0, false, false, false, "idle", string.Empty);

        public PlayScopeState(
            bool isFresh,
            long updatedUnix,
            bool gameActive,
            bool inMatch,
            bool inSession,
            string sessionKind,
            string game)
        {
            IsFresh = isFresh;
            UpdatedUnix = updatedUnix;
            GameActive = gameActive;
            InMatch = inMatch;
            InSession = inSession;
            SessionKind = sessionKind ?? "idle";
            Game = game ?? string.Empty;
        }

        /// <summary>
        /// Parses the flat JSON written by PlayScope's fancontrol.rs without external JSON libraries
        /// so the plugin remains a zero-dependency netstandard2.0 DLL.
        /// </summary>
        public static PlayScopeState Parse(string json, long nowUnix, long maxAgeSeconds = 15)
        {
            if (string.IsNullOrWhiteSpace(json))
            {
                return Idle;
            }

            if (!TryGetLong(json, "version", out long version) || version != 1)
            {
                return Idle;
            }

            if (!TryGetLong(json, "updated_unix", out long updatedUnix))
            {
                return Idle;
            }

            // Treat stale timestamps (e.g. PlayScope exited unexpectedly) as idle so fans never get stuck high.
            long age = nowUnix - updatedUnix;
            if (age > maxAgeSeconds || age < -60)
            {
                return Idle;
            }

            TryGetBool(json, "game_active", out bool gameActive);
            TryGetBool(json, "in_match", out bool inMatch);
            TryGetBool(json, "in_session", out bool inSession);
            TryGetString(json, "session_kind", out string sessionKind);
            TryGetString(json, "game", out string game);

            return new PlayScopeState(
                isFresh: true,
                updatedUnix: updatedUnix,
                gameActive: gameActive || inMatch || inSession,
                inMatch: inMatch,
                inSession: inSession || inMatch,
                sessionKind: string.IsNullOrEmpty(sessionKind) ? "idle" : sessionKind,
                game: game ?? string.Empty);
        }

        private static bool TryFindValueStart(string json, string key, out int index)
        {
            index = -1;
            string needle = "\"" + key + "\"";
            int pos = 0;
            while (pos < json.Length)
            {
                int found = json.IndexOf(needle, pos, StringComparison.Ordinal);
                if (found < 0)
                {
                    return false;
                }

                int i = found + needle.Length;
                while (i < json.Length && char.IsWhiteSpace(json[i])) i++;
                if (i < json.Length && json[i] == ':')
                {
                    i++;
                    while (i < json.Length && char.IsWhiteSpace(json[i])) i++;
                    if (i < json.Length)
                    {
                        index = i;
                        return true;
                    }
                }
                pos = found + needle.Length;
            }
            return false;
        }

        private static bool TryGetBool(string json, string key, out bool value)
        {
            value = false;
            if (!TryFindValueStart(json, key, out int i))
            {
                return false;
            }
            if (string.Compare(json, i, "true", 0, 4, StringComparison.Ordinal) == 0)
            {
                value = true;
                return true;
            }
            if (string.Compare(json, i, "false", 0, 5, StringComparison.Ordinal) == 0)
            {
                value = false;
                return true;
            }
            return false;
        }

        private static bool TryGetLong(string json, string key, out long value)
        {
            value = 0;
            if (!TryFindValueStart(json, key, out int i))
            {
                return false;
            }
            int start = i;
            if (i < json.Length && json[i] == '-') i++;
            while (i < json.Length && char.IsDigit(json[i])) i++;
            if (i == start)
            {
                return false;
            }
            return long.TryParse(
                json.Substring(start, i - start),
                NumberStyles.Integer,
                CultureInfo.InvariantCulture,
                out value);
        }

        private static bool TryGetString(string json, string key, out string value)
        {
            value = string.Empty;
            if (!TryFindValueStart(json, key, out int i) || json[i] != '"')
            {
                return false;
            }
            i++;
            var sb = new StringBuilder();
            while (i < json.Length)
            {
                char c = json[i++];
                if (c == '"')
                {
                    value = sb.ToString();
                    return true;
                }
                if (c == '\\' && i < json.Length)
                {
                    char esc = json[i++];
                    switch (esc)
                    {
                        case '"': sb.Append('"'); break;
                        case '\\': sb.Append('\\'); break;
                        case '/': sb.Append('/'); break;
                        case 'n': sb.Append('\n'); break;
                        case 'r': sb.Append('\r'); break;
                        case 't': sb.Append('\t'); break;
                        default: sb.Append(esc); break;
                    }
                }
                else
                {
                    sb.Append(c);
                }
            }
            return false;
        }
    }

    public sealed class PlayScopeStateReader
    {
        private readonly string _path;
        private readonly long _maxAgeSeconds;
        private DateTime _lastWriteUtc = DateTime.MinValue;
        private string _lastRaw = string.Empty;

        public string Path => _path;

        public PlayScopeStateReader(string path = null, long maxAgeSeconds = 15)
        {
            _path = !string.IsNullOrWhiteSpace(path) ? path : ResolveDefaultPath();
            _maxAgeSeconds = maxAgeSeconds;
        }

        public static string ResolveDefaultPath()
        {
            string overridePath = Environment.GetEnvironmentVariable("PLAYSCOPE_STATE_FILE");
            if (!string.IsNullOrWhiteSpace(overridePath))
            {
                return overridePath.Trim();
            }

            string programData = Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData);
            if (string.IsNullOrWhiteSpace(programData))
            {
                programData = @"C:\ProgramData";
            }
            return System.IO.Path.Combine(programData, "Hopwatch", "fancontrol-state.json");
        }

        public PlayScopeState Read(long? nowUnixOverride = null)
        {
            long nowUnix = nowUnixOverride ?? DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            try
            {
                if (!File.Exists(_path))
                {
                    _lastWriteUtc = DateTime.MinValue;
                    _lastRaw = string.Empty;
                    return PlayScopeState.Idle;
                }

                DateTime writeUtc = File.GetLastWriteTimeUtc(_path);
                if (writeUtc != _lastWriteUtc || string.IsNullOrEmpty(_lastRaw))
                {
                    using (var fs = new FileStream(_path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                    using (var sr = new StreamReader(fs, Encoding.UTF8))
                    {
                        _lastRaw = sr.ReadToEnd();
                    }
                    _lastWriteUtc = writeUtc;
                }

                return PlayScopeState.Parse(_lastRaw, nowUnix, _maxAgeSeconds);
            }
            catch (IOException)
            {
                // Transient sharing violation while PlayScope replaces the file: fall back to last snapshot until stale.
                return string.IsNullOrEmpty(_lastRaw)
                    ? PlayScopeState.Idle
                    : PlayScopeState.Parse(_lastRaw, nowUnix, _maxAgeSeconds);
            }
            catch (UnauthorizedAccessException)
            {
                return PlayScopeState.Idle;
            }
        }
    }
}
