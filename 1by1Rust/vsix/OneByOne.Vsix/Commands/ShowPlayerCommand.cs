using System;
using System.ComponentModel.Design;
using Microsoft.VisualStudio.Shell;
using OneByOne.Vsix.ToolWindows;
using Task = System.Threading.Tasks.Task;

namespace OneByOne.Vsix.Commands
{
    internal sealed class ShowPlayerCommand
    {
        private readonly AsyncPackage _package;

        private ShowPlayerCommand(AsyncPackage package, OleMenuCommandService commandService)
        {
            _package = package;
            var cmdId = new CommandID(PackageGuids.CmdSet, PackageGuids.CmdIdShowPlayer);
            commandService.AddCommand(new MenuCommand(Execute, cmdId));
        }

        public static async Task InitializeAsync(AsyncPackage package)
        {
            await ThreadHelper.JoinableTaskFactory.SwitchToMainThreadAsync(package.DisposalToken);
            var commandService = (OleMenuCommandService)await package.GetServiceAsync(typeof(IMenuCommandService));
            if (commandService != null)
            {
                _ = new ShowPlayerCommand(package, commandService);
            }
        }

        private void Execute(object sender, EventArgs e)
        {
            _package.JoinableTaskFactory.RunAsync(async () =>
            {
                var window = await _package.ShowToolWindowAsync(
                    typeof(PlayerToolWindow), 0, true, _package.DisposalToken);
                if (window?.Frame == null)
                    throw new NotSupportedException("Cannot create 1by1 tool window.");
            }).FileAndForget("OneByOne.Vsix/ShowPlayer");
        }
    }
}
