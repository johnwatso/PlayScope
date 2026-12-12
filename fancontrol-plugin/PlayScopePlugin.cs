using FanControl.Plugins;

namespace FanControl.PlayScope
{
    public sealed class PlayScopePlugin : IPlugin2
    {
        private readonly IPluginLogger _logger;
        private PlayScopeStateReader _reader;
        private PlayScopeSensor _inMatch;
        private PlayScopeSensor _inSession;
        private PlayScopeSensor _gameActive;
        private bool _wasConnected;

        public string Name => "PlayScope";

        public PlayScopePlugin(IPluginLogger logger)
        {
            _logger = logger;
        }

        public void Initialize()
        {
            _reader = new PlayScopeStateReader();
            _wasConnected = false;
        }

        public void Load(IPluginSensorsContainer container)
        {
            _inMatch = new PlayScopeSensor("playscope/in_match", "PlayScope - In Match");
            _inSession = new PlayScopeSensor("playscope/in_session", "PlayScope - In Session");
            _gameActive = new PlayScopeSensor("playscope/game_active", "PlayScope - Game Active");

            container.TempSensors.Add(_inMatch);
            container.TempSensors.Add(_inSession);
            container.TempSensors.Add(_gameActive);

            Update();
        }

        public void Update()
        {
            if (_reader == null || _inMatch == null || _inSession == null || _gameActive == null)
            {
                return;
            }

            PlayScopeState state = _reader.Read();
            if (state.IsFresh != _wasConnected)
            {
                _wasConnected = state.IsFresh;
                _logger?.Log(state.IsFresh
                    ? $"PlayScope connected ({_reader.Path})."
                    : "PlayScope state is idle or unavailable; sensors reset to 0.");
            }

            _inMatch.Value = state.InMatch ? 100f : 0f;
            _inSession.Value = state.InSession ? 100f : 0f;
            _gameActive.Value = state.GameActive ? 100f : 0f;
        }

        public void Close()
        {
            if (_inMatch != null) _inMatch.Value = null;
            if (_inSession != null) _inSession.Value = null;
            if (_gameActive != null) _gameActive.Value = null;

            _inMatch = null;
            _inSession = null;
            _gameActive = null;
            _reader = null;
            _wasConnected = false;
        }
    }
}
