using System;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.VisualStudio.Shell;
using OneByOne.Vsix.ToolWindows;
using Task = System.Threading.Tasks.Task;

namespace OneByOne.Vsix
{
    [PackageRegistration(UseManagedResourcesOnly = true, AllowsBackgroundLoading = true)]
    [InstalledProductRegistration("1by1", "1by1 audio player (Rust + GPUI) as a dockable VS tool window.", "0.1.0")]
    [ProvideMenuResource("Menus.ctmenu", 1)]
    [ProvideToolWindow(typeof(PlayerToolWindow))]
    [Guid(PackageGuids.PackageGuidString)]
    public sealed class OneByOnePackage : AsyncPackage
    {
        protected override async Task InitializeAsync(CancellationToken cancellationToken, IProgress<ServiceProgressData> progress)
        {
            await base.InitializeAsync(cancellationToken, progress);
            await Commands.ShowPlayerCommand.InitializeAsync(this);
        }
    }
}
