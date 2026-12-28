using System;
using System.Runtime.InteropServices;
using Microsoft.VisualStudio.Imaging.Interop;
using Microsoft.VisualStudio.Shell;
using Microsoft.VisualStudio.Shell.Interop;

namespace OneByOne.Vsix.ToolWindows
{
    [Guid(PackageGuids.ToolWindowGuidString)]
    public class PlayerToolWindow : ToolWindowPane
    {
        private readonly PlayerHostControl _panel;

        public PlayerToolWindow() : base(null)
        {
            Caption = "1by1";
            BitmapImageMoniker = new ImageMoniker
            {
                Guid = PackageGuids.ImageManifest,
                Id = PackageGuids.IconPlayer,
            };
            _panel = new PlayerHostControl();
            _panel.TitleChanged += OnPlayerTitleChanged;
            _panel.ActivateFrameRequested += OnActivateFrameRequested;
            Content = _panel;
        }

        private void OnPlayerTitleChanged(string trackTitle)
        {
            var trimmed = (trackTitle ?? "").Trim();
            Caption = string.IsNullOrEmpty(trimmed) || string.Equals(trimmed, "1by1", StringComparison.OrdinalIgnoreCase)
                ? "1by1"
                : "1by1  -  " + trimmed;
        }

        private void OnActivateFrameRequested()
        {
            ThreadHelper.ThrowIfNotOnUIThread();
            if (Frame is IVsWindowFrame f)
            {
                try { f.Show(); } catch { }
            }
        }
    }
}
