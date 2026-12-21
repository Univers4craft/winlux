// DriveInfo de la mscorlib Winlux (#733) : lecteurs lus dans le kernel32 de
// Winlux (GetLogicalDrives, GetDriveTypeW, GetVolumeInformationW,
// GetDiskFreeSpaceExW), donc les mêmes lettres que voient les programmes
// natifs, lecteurs réseau de winlux-drives compris.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « DriveInfo », « DriveType ») et la documentation Win32 de ces quatre
// fonctions (valeurs DRIVE_*). Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace System.IO
{
    public enum DriveType { Unknown = 0, NoRootDirectory = 1, Removable = 2, Fixed = 3, Network = 4, CDRom = 5, Ram = 6 }

    public sealed class DriveInfo
    {
        [DllImport("kernel32.dll")] private static extern int GetLogicalDrives();
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern int GetDriveTypeW(string root);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool GetVolumeInformationW(string root, StringBuilder name, int nameSize, IntPtr serial,
            IntPtr maxComponent, IntPtr flags, StringBuilder fsName, int fsNameSize);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool GetDiskFreeSpaceExW(string root, out long freeForCaller, out long total, out long free);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool SetVolumeLabelW(string root, string label);

        private readonly string _nom;

        // Learn : une lettre de « a » à « z », éventuellement suivie de « : »
        // ou « :\ ».
        public DriveInfo(string driveName)
        {
            if (driveName == null) throw new ArgumentNullException("driveName");
            string d = driveName.Trim();
            if (d.Length < 1 || !(char.IsLetter(d[0]) && d[0] < 128) || (d.Length > 1 && d[1] != ':') || (d.Length > 2 && d.Substring(2) != "\\" && d.Substring(2) != "/"))
                throw new ArgumentException("Drive name must be a root directory (\"C:\\\\\") or a drive letter (\"C\").", "driveName");
            _nom = char.ToUpperInvariant(d[0]) + ":\\";
        }

        public static DriveInfo[] GetDrives()
        {
            int masque = GetLogicalDrives();
            List<DriveInfo> l = new List<DriveInfo>();
            for (int i = 0; i < 26; i++)
                if ((masque & (1 << i)) != 0) l.Add(new DriveInfo(((char)('A' + i)).ToString()));
            return l.ToArray();
        }

        public string Name { get { return _nom; } }
        public DirectoryInfo RootDirectory { get { return new DirectoryInfo(_nom); } }
        public DriveType DriveType { get { return (DriveType)GetDriveTypeW(_nom); } }
        public bool IsReady { get { return Volume(null, null); } }

        public string VolumeLabel
        {
            get
            {
                StringBuilder n = new StringBuilder(261);
                if (!Volume(n, null)) throw Absent();
                return n.ToString();
            }
            set
            {
                if (!SetVolumeLabelW(_nom, value)) throw new UnauthorizedAccessException("The volume label of " + _nom + " cannot be changed.");
            }
        }

        public string DriveFormat
        {
            get
            {
                StringBuilder f = new StringBuilder(261);
                if (!Volume(null, f)) throw Absent();
                return f.ToString();
            }
        }

        public long AvailableFreeSpace { get { long a, t, f; Espace(out a, out t, out f); return a; } }
        public long TotalFreeSpace { get { long a, t, f; Espace(out a, out t, out f); return f; } }
        public long TotalSize { get { long a, t, f; Espace(out a, out t, out f); return t; } }

        private bool Volume(StringBuilder nom, StringBuilder format)
        {
            StringBuilder n = nom ?? new StringBuilder(261);
            StringBuilder f = format ?? new StringBuilder(261);
            return GetVolumeInformationW(_nom, n, n.Capacity, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, f, f.Capacity);
        }

        private void Espace(out long disponible, out long total, out long libre)
        {
            if (!GetDiskFreeSpaceExW(_nom, out disponible, out total, out libre)) throw Absent();
        }

        private IOException Absent() { return new IOException("The device " + _nom + " is not ready."); }

        public override string ToString() { return _nom; }
    }
}
