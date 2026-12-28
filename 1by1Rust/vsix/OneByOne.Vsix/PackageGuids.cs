using System;

namespace OneByOne.Vsix
{
    internal static class PackageGuids
    {
        public const string PackageGuidString = "e6f9f199-7b4a-407c-921d-5f9c88962eea";
        public const string CmdSetGuidString = "cad52a9a-02e8-479d-a053-ba89adc23119";
        public const string ToolWindowGuidString = "fab0e0f8-3ccd-4914-93ef-daf5a1f275d3";

        public static readonly Guid CmdSet = new Guid(CmdSetGuidString);

        public const int CmdIdShowPlayer = 0x0100;

        // Custom image moniker (must match onebyone.imagemanifest).
        public const string ImageManifestGuidString = "1fd17c05-10bd-4312-9b71-37719467582d";
        public static readonly Guid ImageManifest = new Guid(ImageManifestGuidString);
        public const int IconPlayer = 1;
    }
}
