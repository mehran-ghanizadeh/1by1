using System;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using OneByOne.Vsix.Ipc;

namespace OneByOne.Vsix.ToolWindows
{
    public partial class PlayerHostControl : UserControl
    {
        private readonly EmbeddedAppHost _host;

        public event Action<string> TitleChanged;
        public event Action ActivateFrameRequested;

        public PlayerHostControl()
        {
            InitializeComponent();
            _host = new EmbeddedAppHost();
            _host.Connected += OnIpcConnected;
            _host.ChildExited += OnChildExited;
            _host.PayloadMissing += OnPayloadMissing;
            HostSlot.Content = _host;
        }

        private void OnIpcConnected(IpcConnection ipc)
        {
            StatusOverlay.Visibility = Visibility.Collapsed;
            ipc.MessageReceived += OnIpcMessage;
        }

        private void OnIpcMessage(string type, JsonElement payload)
        {
            try
            {
                if (Dispatcher.HasShutdownStarted || Dispatcher.HasShutdownFinished) return;
                Dispatcher.BeginInvoke(new Action(() =>
                {
                    if (type == "titleChanged" && payload.TryGetProperty("title", out var t))
                    {
                        TitleChanged?.Invoke(t.GetString() ?? "");
                    }
                    else if (type == "focusChanged" && payload.TryGetProperty("focused", out var f) && f.GetBoolean())
                    {
                        ActivateFrameRequested?.Invoke();
                    }
                }));
            }
            catch { }
        }

        private void OnChildExited()
        {
            StatusText.Text = "1by1 exited unexpectedly.";
            StatusOverlay.Visibility = Visibility.Visible;
        }

        private void OnPayloadMissing()
        {
            StatusText.Text = "1by1.exe payload was not found inside the extension.";
            RelaunchButton.Visibility = Visibility.Collapsed;
            StatusOverlay.Visibility = Visibility.Visible;
        }

        private void OnRelaunchClick(object sender, RoutedEventArgs e)
        {
            StatusOverlay.Visibility = Visibility.Collapsed;
            _host.Relaunch();
        }
    }
}
