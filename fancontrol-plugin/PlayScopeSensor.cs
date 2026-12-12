using FanControl.Plugins;

namespace FanControl.PlayScope
{
    internal sealed class PlayScopeSensor : IPluginSensor
    {
        public string Id { get; }
        public string Name { get; }
        public float? Value { get; set; }

        public PlayScopeSensor(string id, string name)
        {
            Id = id;
            Name = name;
            Value = 0f;
        }

        public void Update()
        {
            // Updated centrally by PlayScopePlugin.Update() (IPlugin2).
        }
    }
}
