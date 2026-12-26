// System.Windows.Forms de la mscorlib Winlux, lot 6 (#733) : boîtes de
// dialogue communes, icône de la zone de notification, objets de données
// du presse-papiers. Tout passe par les fonctions de Winlux : notre
// comdlg32 (GetOpenFileNameW, GetSaveFileNameW, ChooseColorW, ChooseFontW),
// notre shell32 (SHBrowseForFolderW, Shell_NotifyIconW) et notre user32.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « CommonDialog », « FileDialog », « OpenFileDialog », « SaveFileDialog »,
// « FolderBrowserDialog », « ColorDialog », « FontDialog », « NotifyIcon »,
// « DataObject », « DataFormats », « Clipboard ») et celle de l'API Win32
// (OPENFILENAMEW, CHOOSECOLORW, CHOOSEFONTW, LOGFONTW, BROWSEINFOW,
// NOTIFYICONDATAW). Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.ComponentModel;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Windows.Forms
{
    // ── Boîtes de dialogue communes ──

    public abstract class CommonDialog : Component
    {
        public event EventHandler HelpRequest;

        protected CommonDialog() { }

        public object Tag { get; set; }

        public abstract void Reset();
        protected abstract bool RunDialog(IntPtr hwndOwner);

        public DialogResult ShowDialog() { return ShowDialog(null); }

        public DialogResult ShowDialog(IWin32Window owner)
        {
            IntPtr h = owner != null ? owner.Handle : IntPtr.Zero;
            if (h == IntPtr.Zero && Form.ActiveForm != null && Form.ActiveForm.IsHandleCreated) h = Form.ActiveForm.Handle;
            return RunDialog(h) ? DialogResult.OK : DialogResult.Cancel;
        }

        protected virtual IntPtr HookProc(IntPtr hWnd, int msg, IntPtr wparam, IntPtr lparam) { return IntPtr.Zero; }
        protected virtual IntPtr OwnerWndProc(IntPtr hWnd, int msg, IntPtr wparam, IntPtr lparam) { return IntPtr.Zero; }
        protected virtual void OnHelpRequest(EventArgs e) { EventHandler h = HelpRequest; if (h != null) h(this, e); }

        internal static void Ecrire(IntPtr p, int decalage, string s, int maxCaracteres)
        {
            int n = Math.Min(s.Length, maxCaracteres - 1);
            for (int i = 0; i < n; i++) Marshal.WriteInt16(p, decalage + 2 * i, s[i]);
            Marshal.WriteInt16(p, decalage + 2 * n, 0);
        }
    }

    public abstract class FileDialog : CommonDialog
    {
        [DllImport("comdlg32.dll")] private static extern bool GetOpenFileNameW(IntPtr ofn);
        [DllImport("comdlg32.dll")] private static extern bool GetSaveFileNameW(IntPtr ofn);
        [DllImport("comdlg32.dll")] private static extern int CommDlgExtendedError();

        private string[] _fichiers = new string[0];
        private string _filtre = "", _extension = "", _titre = "", _dossier = "";
        private int _indexFiltre = 1;

        public event CancelEventHandler FileOk;

        protected FileDialog() { Reset(); }

        public bool AddExtension { get; set; }
        public virtual bool CheckFileExists { get; set; }
        public bool CheckPathExists { get; set; }
        public bool DereferenceLinks { get; set; }
        public bool RestoreDirectory { get; set; }
        public bool ShowHelp { get; set; }
        public bool SupportMultiDottedExtensions { get; set; }
        public bool ValidateNames { get; set; }
        public bool AutoUpgradeEnabled { get; set; }
        public FileDialogCustomPlacesCollection CustomPlaces { get { return new FileDialogCustomPlacesCollection(); } }

        public string DefaultExt
        {
            get { return _extension; }
            set { string v = value ?? ""; if (v.StartsWith(".")) v = v.Substring(1); _extension = v; }
        }

        public string FileName
        {
            get { return _fichiers.Length > 0 ? _fichiers[0] : ""; }
            set { _fichiers = string.IsNullOrEmpty(value) ? new string[0] : new string[] { value }; }
        }

        public string[] FileNames { get { return (string[])_fichiers.Clone(); } }

        // Learn : « Texte|*.txt|Tous|*.* », un nombre pair de morceaux.
        public string Filter
        {
            get { return _filtre; }
            set
            {
                string v = value ?? "";
                if (v.Length > 0 && v.Split('|').Length % 2 != 0) throw new ArgumentException("Filter string you provided is not valid. The filter string must contain a description of the filter, followed by the vertical bar (|) and the filter pattern. The strings for different filtering options must also be separated by the vertical bar. Example: \"Text files (*.txt)|*.txt|All files (*.*)|*.*\"");
                _filtre = v;
            }
        }

        public int FilterIndex { get { return _indexFiltre; } set { _indexFiltre = value; } }
        public string InitialDirectory { get { return _dossier; } set { _dossier = value ?? ""; } }
        public string Title { get { return _titre; } set { _titre = value ?? ""; } }

        public override void Reset()
        {
            AddExtension = true; CheckPathExists = true; DereferenceLinks = true; ValidateNames = true; AutoUpgradeEnabled = true;
            CheckFileExists = false; RestoreDirectory = false; ShowHelp = false;
            _fichiers = new string[0]; _filtre = ""; _extension = ""; _titre = ""; _dossier = ""; _indexFiltre = 1;
        }

        internal abstract bool Enregistrement { get; }
        internal virtual int Drapeaux
        {
            get
            {
                int f = 0x80000 | 0x8; // OFN_EXPLORER, OFN_NOCHANGEDIR
                if (CheckPathExists) f |= 0x800;
                if (CheckFileExists) f |= 0x1000;
                if (!DereferenceLinks) f |= 0x100000;
                if (!ValidateNames) f |= 0x100;
                if (ShowHelp) f |= 0x10;
                return f;
            }
        }

        // OPENFILENAMEW (152 octets en x64) : lStructSize 0, hwndOwner 8,
        // lpstrFilter 24, nFilterIndex 44, lpstrFile 48, nMaxFile 56,
        // lpstrInitialDir 80, lpstrTitle 88, Flags 96, nFileOffset 100,
        // nFileExtension 102, lpstrDefExt 104.
        protected override bool RunDialog(IntPtr hwndOwner)
        {
            const int max = 32768;
            IntPtr ofn = Tampon.Zero(152);
            IntPtr fichier = Tampon.Zero(max * 2);
            IntPtr filtre = IntPtr.Zero, dossier = IntPtr.Zero, titre = IntPtr.Zero, ext = IntPtr.Zero;
            string dossierAvant = Directory.GetCurrentDirectory();
            try
            {
                if (_fichiers.Length > 0) Ecrire(fichier, 0, _fichiers[0], max);
                if (_filtre.Length > 0) filtre = Marshal.StringToHGlobalUni(_filtre.Replace('|', '\0') + "\0\0");
                if (_dossier.Length > 0) dossier = Marshal.StringToHGlobalUni(_dossier);
                if (_titre.Length > 0) titre = Marshal.StringToHGlobalUni(_titre);
                if (_extension.Length > 0) ext = Marshal.StringToHGlobalUni(_extension);
                Marshal.WriteInt32(ofn, 0, 152);
                Marshal.WriteIntPtr(ofn, 8, hwndOwner);
                Marshal.WriteIntPtr(ofn, 24, filtre);
                Marshal.WriteInt32(ofn, 44, _indexFiltre);
                Marshal.WriteIntPtr(ofn, 48, fichier);
                Marshal.WriteInt32(ofn, 56, max);
                Marshal.WriteIntPtr(ofn, 80, dossier);
                Marshal.WriteIntPtr(ofn, 88, titre);
                Marshal.WriteInt32(ofn, 96, Drapeaux);
                Marshal.WriteIntPtr(ofn, 104, ext);
                bool ok = Enregistrement ? GetSaveFileNameW(ofn) : GetOpenFileNameW(ofn);
                if (!ok) return false;
                _indexFiltre = Marshal.ReadInt32(ofn, 44);
                string[] noms = LireNoms(fichier, max, Marshal.ReadInt16(ofn, 100));
                if (AddExtension && _extension.Length > 0)
                    for (int i = 0; i < noms.Length; i++)
                        if (Path.GetExtension(noms[i]).Length == 0) noms[i] += "." + ExtensionDuFiltre();
                string[] avant = _fichiers;
                _fichiers = noms;
                CancelEventArgs a = new CancelEventArgs();
                OnFileOk(a);
                if (a.Cancel) { _fichiers = avant; return false; }
                return true;
            }
            finally
            {
                if (RestoreDirectory) { try { Directory.SetCurrentDirectory(dossierAvant); } catch (Exception) { } }
                Marshal.FreeHGlobal(ofn); Marshal.FreeHGlobal(fichier);
                if (filtre != IntPtr.Zero) Marshal.FreeHGlobal(filtre);
                if (dossier != IntPtr.Zero) Marshal.FreeHGlobal(dossier);
                if (titre != IntPtr.Zero) Marshal.FreeHGlobal(titre);
                if (ext != IntPtr.Zero) Marshal.FreeHGlobal(ext);
            }
        }

        // Extension du filtre choisi quand elle est simple (« *.kdbx »),
        // sinon l'extension par défaut.
        private string ExtensionDuFiltre()
        {
            string[] m = _filtre.Split('|');
            int i = 2 * (_indexFiltre - 1) + 1;
            if (i > 0 && i < m.Length)
            {
                string motif = m[i].Split(';')[0].Trim();
                if (motif.StartsWith("*.") && motif.IndexOf('*', 1) < 0 && motif.IndexOf('?') < 0) return motif.Substring(2);
            }
            return _extension;
        }

        // Plusieurs fichiers (OFN_ALLOWMULTISELECT | OFN_EXPLORER) : le
        // dossier, puis chaque nom, séparés par des nuls.
        private static string[] LireNoms(IntPtr p, int max, int decalageNom)
        {
            List<string> parts = new List<string>();
            int pos = 0;
            while (pos < max)
            {
                string s = Marshal.PtrToStringUni(p + 2 * pos);
                if (s.Length == 0) break;
                parts.Add(s);
                pos += s.Length + 1;
            }
            if (parts.Count <= 1) return parts.ToArray();
            string[] r = new string[parts.Count - 1];
            for (int i = 1; i < parts.Count; i++) r[i - 1] = Path.Combine(parts[0], parts[i]);
            return r;
        }

        protected virtual void OnFileOk(CancelEventArgs e) { CancelEventHandler h = FileOk; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ": Title: " + Title + ", FileName: " + FileName; }
    }

    public class FileDialogCustomPlacesCollection : System.Collections.ObjectModel.Collection<FileDialogCustomPlace>
    {
        public void Add(string path) { Add(new FileDialogCustomPlace(path)); }
        public void Add(Guid knownFolderGuid) { Add(new FileDialogCustomPlace(knownFolderGuid)); }
    }

    public class FileDialogCustomPlace
    {
        public FileDialogCustomPlace(string path) { Path = path; }
        public FileDialogCustomPlace(Guid knownFolderGuid) { KnownFolderGuid = knownFolderGuid; }
        public string Path { get; set; }
        public Guid KnownFolderGuid { get; set; }
    }

    public sealed class OpenFileDialog : FileDialog
    {
        public OpenFileDialog() { CheckFileExists = true; }

        public bool Multiselect { get; set; }
        public bool ReadOnlyChecked { get; set; }
        public bool ShowReadOnly { get; set; }
        public string SafeFileName { get { return Path.GetFileName(FileName); } }
        public string[] SafeFileNames { get { string[] n = FileNames; for (int i = 0; i < n.Length; i++) n[i] = Path.GetFileName(n[i]); return n; } }

        public override void Reset() { base.Reset(); CheckFileExists = true; Multiselect = false; ReadOnlyChecked = false; ShowReadOnly = false; }

        internal override bool Enregistrement { get { return false; } }

        internal override int Drapeaux
        {
            get
            {
                int f = base.Drapeaux;
                if (Multiselect) f |= 0x200;
                if (!ShowReadOnly) f |= 0x4;
                if (ReadOnlyChecked) f |= 0x1;
                return f;
            }
        }

        public Stream OpenFile()
        {
            string f = FileName;
            if (f.Length == 0) throw new ArgumentNullException("FileName");
            return new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.Read);
        }
    }

    public sealed class SaveFileDialog : FileDialog
    {
        public SaveFileDialog() { OverwritePrompt = true; }

        public bool CreatePrompt { get; set; }
        public bool OverwritePrompt { get; set; }

        public override void Reset() { base.Reset(); OverwritePrompt = true; CreatePrompt = false; }

        internal override bool Enregistrement { get { return true; } }

        internal override int Drapeaux
        {
            get
            {
                int f = base.Drapeaux;
                if (OverwritePrompt) f |= 0x2;
                if (CreatePrompt) f |= 0x2000;
                return f;
            }
        }

        public Stream OpenFile()
        {
            string f = FileName;
            if (f.Length == 0) throw new ArgumentNullException("FileName");
            return new FileStream(f, FileMode.Create, FileAccess.ReadWrite);
        }
    }

    public sealed class FolderBrowserDialog : CommonDialog
    {
        [DllImport("shell32.dll")] private static extern IntPtr SHBrowseForFolderW(IntPtr bi);
        [DllImport("shell32.dll")] private static extern bool SHGetPathFromIDListW(IntPtr pidl, IntPtr chemin);
        [DllImport("ole32.dll")] private static extern void CoTaskMemFree(IntPtr p);

        public FolderBrowserDialog() { Reset(); }

        public string Description { get; set; }
        public string SelectedPath { get; set; }
        public bool ShowNewFolderButton { get; set; }
        public Environment.SpecialFolder RootFolder { get; set; }
        public bool UseDescriptionForTitle { get; set; }

        public override void Reset() { Description = ""; SelectedPath = ""; ShowNewFolderButton = true; RootFolder = Environment.SpecialFolder.Desktop; }

        // BROWSEINFOW (64 octets) : hwndOwner 0, pidlRoot 8, pszDisplayName
        // 16, lpszTitle 24, ulFlags 32. BIF_RETURNONLYFSDIRS 1,
        // BIF_NEWDIALOGSTYLE 0x40, BIF_NONEWFOLDERBUTTON 0x200.
        protected override bool RunDialog(IntPtr hwndOwner)
        {
            IntPtr bi = Tampon.Zero(64);
            IntPtr nom = Tampon.Zero(520);
            IntPtr chemin = Tampon.Zero(65536);
            IntPtr titre = Marshal.StringToHGlobalUni(Description ?? "");
            try
            {
                Marshal.WriteIntPtr(bi, 0, hwndOwner);
                Marshal.WriteIntPtr(bi, 16, nom);
                Marshal.WriteIntPtr(bi, 24, titre);
                Marshal.WriteInt32(bi, 32, 0x1 | 0x40 | (ShowNewFolderButton ? 0 : 0x200));
                IntPtr pidl = SHBrowseForFolderW(bi);
                if (pidl == IntPtr.Zero) return false;
                try
                {
                    if (!SHGetPathFromIDListW(pidl, chemin)) return false;
                    SelectedPath = Marshal.PtrToStringUni(chemin);
                    return true;
                }
                finally { CoTaskMemFree(pidl); }
            }
            finally
            {
                Marshal.FreeHGlobal(bi); Marshal.FreeHGlobal(nom); Marshal.FreeHGlobal(chemin); Marshal.FreeHGlobal(titre);
            }
        }
    }

    public class ColorDialog : CommonDialog
    {
        [DllImport("comdlg32.dll")] private static extern bool ChooseColorW(IntPtr cc);

        private Color _couleur = Color.Black;
        private int[] _perso = new int[16];

        public ColorDialog() { Reset(); }

        public virtual bool AllowFullOpen { get; set; }
        public virtual bool AnyColor { get; set; }
        public virtual bool FullOpen { get; set; }
        public virtual bool ShowHelp { get; set; }
        public virtual bool SolidColorOnly { get; set; }
        public Color Color { get { return _couleur; } set { _couleur = value.IsEmpty ? Color.Black : value; } }

        public int[] CustomColors
        {
            get { return (int[])_perso.Clone(); }
            set
            {
                _perso = new int[16];
                for (int i = 0; i < 16; i++) _perso[i] = value != null && i < value.Length ? value[i] : 0xFFFFFF;
            }
        }

        public override void Reset()
        {
            AllowFullOpen = true; AnyColor = false; FullOpen = false; ShowHelp = false; SolidColorOnly = false;
            _couleur = Color.Black;
            for (int i = 0; i < 16; i++) _perso[i] = 0xFFFFFF;
        }

        // CHOOSECOLORW (72 octets) : lStructSize 0, hwndOwner 8,
        // rgbResult 24, lpCustColors 32, Flags 40. CC_RGBINIT 1,
        // CC_FULLOPEN 2, CC_PREVENTFULLOPEN 4, CC_SHOWHELP 8,
        // CC_SOLIDCOLOR 0x80, CC_ANYCOLOR 0x100.
        protected override bool RunDialog(IntPtr hwndOwner)
        {
            IntPtr cc = Tampon.Zero(72);
            IntPtr perso = Tampon.Zero(64);
            try
            {
                for (int i = 0; i < 16; i++) Marshal.WriteInt32(perso, 4 * i, _perso[i]);
                int f = 1;
                if (FullOpen) f |= 2;
                if (!AllowFullOpen) f |= 4;
                if (ShowHelp) f |= 8;
                if (SolidColorOnly) f |= 0x80;
                if (AnyColor) f |= 0x100;
                Marshal.WriteInt32(cc, 0, 72);
                Marshal.WriteIntPtr(cc, 8, hwndOwner);
                Marshal.WriteInt32(cc, 24, ColorTranslator.ToWin32(_couleur));
                Marshal.WriteIntPtr(cc, 32, perso);
                Marshal.WriteInt32(cc, 40, f);
                if (!ChooseColorW(cc)) return false;
                _couleur = ColorTranslator.FromWin32(Marshal.ReadInt32(cc, 24));
                for (int i = 0; i < 16; i++) _perso[i] = Marshal.ReadInt32(perso, 4 * i);
                return true;
            }
            finally { Marshal.FreeHGlobal(cc); Marshal.FreeHGlobal(perso); }
        }

        public override string ToString() { return base.ToString() + ",  Color: " + Color.ToString(); }
    }

    public class FontDialog : CommonDialog
    {
        [DllImport("comdlg32.dll")] private static extern bool ChooseFontW(IntPtr cf);

        private Font _police;
        private Color _couleur = Color.Black;

        public event EventHandler Apply;

        public FontDialog() { Reset(); }

        public bool AllowScriptChange { get; set; }
        public bool AllowSimulations { get; set; }
        public bool AllowVectorFonts { get; set; }
        public bool AllowVerticalFonts { get; set; }
        public bool FixedPitchOnly { get; set; }
        public bool FontMustExist { get; set; }
        public int MaxSize { get; set; }
        public int MinSize { get; set; }
        public bool ScriptsOnly { get; set; }
        public bool ShowApply { get; set; }
        public bool ShowColor { get; set; }
        public bool ShowEffects { get; set; }
        public bool ShowHelp { get; set; }
        public Font Font { get { return _police ?? Control.DefaultFont; } set { _police = value; } }
        public Color Color { get { return _couleur; } set { _couleur = value.IsEmpty ? Color.Black : value; } }

        public override void Reset()
        {
            AllowScriptChange = true; AllowSimulations = true; AllowVectorFonts = true; AllowVerticalFonts = true;
            FixedPitchOnly = false; FontMustExist = false; MaxSize = 0; MinSize = 0; ScriptsOnly = false;
            ShowApply = false; ShowColor = false; ShowEffects = true; ShowHelp = false;
            _police = null; _couleur = Color.Black;
        }

        // CHOOSEFONTW (104 octets) : lStructSize 0, hwndOwner 8, lpLogFont
        // 24, iPointSize 32, Flags 36, rgbColors 40, nSizeMin 92, nSizeMax 96.
        // LOGFONTW (92 octets) : lfHeight 0, lfWeight 16, lfItalic 20,
        // lfUnderline 21, lfStrikeOut 22, lfCharSet 23, lfFaceName 28.
        protected override bool RunDialog(IntPtr hwndOwner)
        {
            IntPtr cf = Tampon.Zero(104);
            IntPtr lf = Tampon.Zero(92);
            try
            {
                Font p = Font;
                Marshal.WriteInt32(lf, 0, -(int)Math.Round(p.SizeInPoints * 96 / 72));
                Marshal.WriteInt32(lf, 16, p.Bold ? 700 : 400);
                Marshal.WriteByte(lf, 20, (byte)(p.Italic ? 1 : 0));
                Marshal.WriteByte(lf, 21, (byte)(p.Underline ? 1 : 0));
                Marshal.WriteByte(lf, 22, (byte)(p.Strikeout ? 1 : 0));
                Marshal.WriteByte(lf, 23, 1); // DEFAULT_CHARSET
                Ecrire(lf, 28, p.Name, 32);
                int f = 0x1 | 0x40; // CF_SCREENFONTS, CF_INITTOLOGFONTSTRUCT
                if (ShowEffects || ShowColor) f |= 0x100;
                if (FontMustExist) f |= 0x10000;
                if (FixedPitchOnly) f |= 0x4000;
                if (!AllowVerticalFonts) f |= 0x1000000;
                if (!AllowScriptChange) f |= 0x800000;
                if (ShowHelp) f |= 0x4;
                if (MinSize > 0 || MaxSize > 0) f |= 0x2000;
                Marshal.WriteInt32(cf, 0, 104);
                Marshal.WriteIntPtr(cf, 8, hwndOwner);
                Marshal.WriteIntPtr(cf, 24, lf);
                Marshal.WriteInt32(cf, 32, (int)(p.SizeInPoints * 10));
                Marshal.WriteInt32(cf, 36, f);
                Marshal.WriteInt32(cf, 40, ColorTranslator.ToWin32(_couleur));
                Marshal.WriteInt32(cf, 92, MinSize);
                Marshal.WriteInt32(cf, 96, MaxSize);
                if (!ChooseFontW(cf)) return false;
                string nom = Marshal.PtrToStringUni(lf + 28);
                float taille = Marshal.ReadInt32(cf, 32) / 10f;
                if (taille <= 0) taille = Math.Abs(Marshal.ReadInt32(lf, 0)) * 72f / 96f;
                FontStyle st = FontStyle.Regular;
                if (Marshal.ReadInt32(lf, 16) >= 600) st |= FontStyle.Bold;
                if (Marshal.ReadByte(lf, 20) != 0) st |= FontStyle.Italic;
                if (Marshal.ReadByte(lf, 21) != 0) st |= FontStyle.Underline;
                if (Marshal.ReadByte(lf, 22) != 0) st |= FontStyle.Strikeout;
                _police = new Font(string.IsNullOrEmpty(nom) ? p.Name : nom, taille > 0 ? taille : p.SizeInPoints, st);
                if (ShowColor) _couleur = ColorTranslator.FromWin32(Marshal.ReadInt32(cf, 40));
                return true;
            }
            finally { Marshal.FreeHGlobal(cf); Marshal.FreeHGlobal(lf); }
        }

        protected virtual void OnApply(EventArgs e) { EventHandler h = Apply; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ",  Font: " + Font.ToString(); }
    }

    // ── Icône de la zone de notification : Shell_NotifyIconW ──

    public sealed class NotifyIcon : Component
    {
        [DllImport("shell32.dll")] private static extern bool Shell_NotifyIconW(int message, IntPtr data);

        private const int TailleDonnees = 976, MessageRappel = 0x8000 + 0x5A1; // WM_APP + n
        private static int s_prochainId = 1;

        private readonly int _id;
        private Icon _icone;
        private string _texte = "";
        private bool _visible, _ajoutee;
        private FenetreIcone _fenetre;

        public event EventHandler Click, DoubleClick, BalloonTipClicked, BalloonTipClosed, BalloonTipShown;
        public event MouseEventHandler MouseClick, MouseDoubleClick, MouseDown, MouseUp, MouseMove;

        public NotifyIcon() { _id = s_prochainId++; BalloonTipText = ""; BalloonTipTitle = ""; }
        public NotifyIcon(IContainer container) : this() { if (container != null) container.Add(this); }

        public Icon Icon { get { return _icone; } set { _icone = value; Mettre(); } }
        public object Tag { get; set; }
        public ContextMenuStrip ContextMenuStrip { get; set; }
        public ContextMenu ContextMenu { get; set; }
        public string BalloonTipText { get; set; }
        public string BalloonTipTitle { get; set; }
        public ToolTipIcon BalloonTipIcon { get; set; }

        // Learn : 63 caractères au plus.
        public string Text
        {
            get { return _texte; }
            set
            {
                string v = value ?? "";
                if (v.Length > 63) throw new ArgumentOutOfRangeException("Text", "Text length must be less than 64 characters long.");
                _texte = v;
                Mettre();
            }
        }

        public bool Visible
        {
            get { return _visible; }
            set { if (_visible == value) return; _visible = value; Mettre(); }
        }

        // NOTIFYICONDATAW (976 octets en x64) : cbSize 0, hWnd 8, uID 16,
        // uFlags 20, uCallbackMessage 24, hIcon 32, szTip 40, szInfo 304,
        // uTimeout 816, szInfoTitle 820, dwInfoFlags 948. NIF_MESSAGE 1,
        // NIF_ICON 2, NIF_TIP 4, NIF_INFO 0x10.
        private IntPtr Donnees(int drapeaux)
        {
            if (_fenetre == null) { _fenetre = new FenetreIcone(this); _fenetre.CreateControl(); }
            IntPtr d = Tampon.Zero(TailleDonnees);
            Marshal.WriteInt32(d, 0, TailleDonnees);
            Marshal.WriteIntPtr(d, 8, _fenetre.Handle);
            Marshal.WriteInt32(d, 16, _id);
            Marshal.WriteInt32(d, 20, drapeaux);
            Marshal.WriteInt32(d, 24, MessageRappel);
            if (_icone != null) Marshal.WriteIntPtr(d, 32, _icone.Handle);
            CommonDialog.Ecrire(d, 40, _texte, 128);
            return d;
        }

        private void Mettre()
        {
            if (DesignMode) return;
            if (!_visible)
            {
                if (_ajoutee) Envoyer(2, 0); // NIM_DELETE
                _ajoutee = false;
                return;
            }
            if (_icone == null) return;
            Envoyer(_ajoutee ? 1 : 0, 0x1 | 0x2 | 0x4); // NIM_MODIFY / NIM_ADD
            _ajoutee = true;
        }

        private void Envoyer(int message, int drapeaux)
        {
            IntPtr d = Donnees(drapeaux);
            try { Shell_NotifyIconW(message, d); }
            finally { Marshal.FreeHGlobal(d); }
        }

        public void ShowBalloonTip(int timeout) { ShowBalloonTip(timeout, BalloonTipTitle, BalloonTipText, BalloonTipIcon); }

        public void ShowBalloonTip(int timeout, string tipTitle, string tipText, ToolTipIcon tipIcon)
        {
            if (timeout < 0) throw new ArgumentOutOfRangeException("timeout");
            if (string.IsNullOrEmpty(tipText)) throw new ArgumentException("NotifyIcon balloon tip text must be non-empty.");
            if (!_ajoutee) return;
            IntPtr d = Donnees(0x10);
            try
            {
                CommonDialog.Ecrire(d, 304, tipText, 256);
                Marshal.WriteInt32(d, 816, timeout);
                CommonDialog.Ecrire(d, 820, tipTitle ?? "", 64);
                Marshal.WriteInt32(d, 948, (int)tipIcon);
                Shell_NotifyIconW(1, d);
            }
            finally { Marshal.FreeHGlobal(d); }
        }

        // Message de rappel : lParam porte le message de souris ou de bulle.
        internal void Rappel(int evenement)
        {
            Point p = Cursor.Position;
            switch (evenement)
            {
                case 0x0201: Lever(MouseDown, new MouseEventArgs(MouseButtons.Left, 1, p.X, p.Y, 0)); break;
                case 0x0204: Lever(MouseDown, new MouseEventArgs(MouseButtons.Right, 1, p.X, p.Y, 0)); break;
                case 0x0200: Lever(MouseMove, new MouseEventArgs(MouseButtons.None, 0, p.X, p.Y, 0)); break;
                case 0x0202:
                    Lever(MouseUp, new MouseEventArgs(MouseButtons.Left, 1, p.X, p.Y, 0));
                    Lever(Click, EventArgs.Empty);
                    Lever(MouseClick, new MouseEventArgs(MouseButtons.Left, 1, p.X, p.Y, 0));
                    break;
                case 0x0205:
                    Lever(MouseUp, new MouseEventArgs(MouseButtons.Right, 1, p.X, p.Y, 0));
                    Lever(Click, EventArgs.Empty);
                    Lever(MouseClick, new MouseEventArgs(MouseButtons.Right, 1, p.X, p.Y, 0));
                    MontrerMenu(p);
                    break;
                case 0x0203:
                    Lever(DoubleClick, EventArgs.Empty);
                    Lever(MouseDoubleClick, new MouseEventArgs(MouseButtons.Left, 2, p.X, p.Y, 0));
                    break;
                case 0x0402: Lever(BalloonTipShown, EventArgs.Empty); break;
                case 0x0403: case 0x0404: Lever(BalloonTipClosed, EventArgs.Empty); break;
                case 0x0405: Lever(BalloonTipClicked, EventArgs.Empty); break;
            }
        }

        private void MontrerMenu(Point ecran)
        {
            if (ContextMenu != null) ContextMenu.Show(_fenetre, _fenetre.PointToClient(ecran));
            else if (ContextMenuStrip != null) ContextMenuStrip.Show(ecran);
        }

        private void Lever(EventHandler h, EventArgs e) { if (h != null) h(this, e); }
        private void Lever(MouseEventHandler h, MouseEventArgs e) { if (h != null) h(this, e); }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                if (_ajoutee) Envoyer(2, 0);
                _ajoutee = false;
                _visible = false;
                if (_fenetre != null) { _fenetre.Dispose(); _fenetre = null; }
            }
            base.Dispose(disposing);
        }

        // Fenêtre cachée qui reçoit les messages de l'icône.
        private sealed class FenetreIcone : Control
        {
        // Fenêtre de premier niveau, jamais garée sous la fenêtre de stationnement.
        internal override bool NiveauSuperieur { get { return true; } }

            private readonly NotifyIcon _icone;
            public FenetreIcone(NotifyIcon icone) { _icone = icone; }

            protected override void WndProc(ref Message m)
            {
                if (m.Msg == MessageRappel)
                {
                    _icone.Rappel((int)(m.LParam.ToInt64() & 0xFFFF));
                    m.Result = IntPtr.Zero;
                    return;
                }
                base.WndProc(ref m);
            }
        }
    }

    // ── Objets de données ──

    public class DataFormats
    {
        public static readonly string Text = "Text";
        public static readonly string UnicodeText = "UnicodeText";
        public static readonly string Dib = "DeviceIndependentBitmap";
        public static readonly string Bitmap = "Bitmap";
        public static readonly string EnhancedMetafile = "EnhancedMetafile";
        public static readonly string MetafilePict = "MetaFilePict";
        public static readonly string SymbolicLink = "SymbolicLink";
        public static readonly string Dif = "DataInterchangeFormat";
        public static readonly string Tiff = "TaggedImageFileFormat";
        public static readonly string OemText = "OEMText";
        public static readonly string Palette = "Palette";
        public static readonly string PenData = "PenData";
        public static readonly string Riff = "RiffAudio";
        public static readonly string WaveAudio = "WaveAudio";
        public static readonly string FileDrop = "FileDrop";
        public static readonly string Locale = "Locale";
        public static readonly string Html = "HTML Format";
        public static readonly string Rtf = "Rich Text Format";
        public static readonly string CommaSeparatedValue = "Csv";
        public static readonly string StringFormat = typeof(string).FullName;
        public static readonly string Serializable = "WindowsForms10PersistentObject";

        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int RegisterClipboardFormatW(string name);

        public class Format
        {
            private readonly string _nom;
            private readonly int _id;
            public Format(string name, int id) { _nom = name; _id = id; }
            public string Name { get { return _nom; } }
            public int Id { get { return _id; } }
        }

        private static readonly List<Format> s_formats = new List<Format>();

        private DataFormats() { }

        // Identifiants des formats standard (CF_*), les autres sont inscrits.
        public static Format GetFormat(string format)
        {
            if (format == null) throw new ArgumentNullException("format");
            lock (s_formats)
            {
                foreach (Format f in s_formats) if (string.Equals(f.Name, format, StringComparison.OrdinalIgnoreCase)) return f;
                int id = Standard(format);
                if (id == 0) id = RegisterClipboardFormatW(format);
                Format n = new Format(format, id);
                s_formats.Add(n);
                return n;
            }
        }

        public static Format GetFormat(int id)
        {
            lock (s_formats)
            {
                foreach (Format f in s_formats) if (f.Id == id) return f;
            }
            return new Format("Format" + id, id);
        }

        private static int Standard(string nom)
        {
            switch (nom)
            {
                case "Text": return 1;
                case "Bitmap": return 2;
                case "MetaFilePict": return 3;
                case "SymbolicLink": return 4;
                case "DataInterchangeFormat": return 5;
                case "TaggedImageFileFormat": return 6;
                case "OEMText": return 7;
                case "DeviceIndependentBitmap": return 8;
                case "Palette": return 9;
                case "PenData": return 10;
                case "RiffAudio": return 11;
                case "WaveAudio": return 12;
                case "UnicodeText": return 13;
                case "EnhancedMetafile": return 14;
                case "FileDrop": return 15;
                case "Locale": return 16;
                default: return 0;
            }
        }
    }

    public class DataObject : IDataObject
    {
        private readonly Dictionary<string, object> _donnees = new Dictionary<string, object>(StringComparer.OrdinalIgnoreCase);
        private readonly List<string> _ordre = new List<string>();

        public DataObject() { }
        public DataObject(object data) { if (data != null) SetData(data); }
        public DataObject(string format, object data) { SetData(format, data); }

        private static string Normaliser(string format)
        {
            if (format == DataFormats.StringFormat) return DataFormats.UnicodeText;
            return format;
        }

        public virtual object GetData(string format, bool autoConvert)
        {
            object o;
            string f = Normaliser(format);
            if (_donnees.TryGetValue(f, out o)) return o;
            if (autoConvert)
            {
                // Les trois formats de texte se valent.
                if (f == DataFormats.Text || f == DataFormats.UnicodeText || f == DataFormats.OemText)
                {
                    if (_donnees.TryGetValue(DataFormats.UnicodeText, out o)) return o;
                    if (_donnees.TryGetValue(DataFormats.Text, out o)) return o;
                }
            }
            return null;
        }

        public virtual object GetData(string format) { return GetData(format, true); }
        public virtual object GetData(Type format) { return format == null ? null : GetData(format.FullName); }

        public virtual void SetData(string format, bool autoConvert, object data)
        {
            if (format == null) throw new ArgumentNullException("format");
            string f = Normaliser(format);
            if (!_donnees.ContainsKey(f)) _ordre.Add(f);
            _donnees[f] = data;
        }

        public virtual void SetData(string format, object data) { SetData(format, true, data); }
        public virtual void SetData(Type format, object data) { SetData(format.FullName, data); }

        public virtual void SetData(object data)
        {
            if (data == null) throw new ArgumentNullException("data");
            if (data is string) SetData(DataFormats.UnicodeText, data);
            else if (data is Bitmap) SetData(DataFormats.Bitmap, data);
            else SetData(data.GetType().FullName, data);
        }

        public virtual bool GetDataPresent(string format, bool autoConvert) { return GetData(format, autoConvert) != null; }
        public virtual bool GetDataPresent(string format) { return GetDataPresent(format, true); }
        public virtual bool GetDataPresent(Type format) { return format != null && GetDataPresent(format.FullName); }

        public virtual string[] GetFormats(bool autoConvert)
        {
            List<string> l = new List<string>(_ordre);
            if (autoConvert && (l.Contains(DataFormats.UnicodeText) || l.Contains(DataFormats.Text)))
            {
                if (!l.Contains(DataFormats.UnicodeText)) l.Add(DataFormats.UnicodeText);
                if (!l.Contains(DataFormats.Text)) l.Add(DataFormats.Text);
                if (!l.Contains(DataFormats.StringFormat)) l.Add(DataFormats.StringFormat);
            }
            return l.ToArray();
        }

        public virtual string[] GetFormats() { return GetFormats(true); }

        public virtual bool ContainsText() { return GetDataPresent(DataFormats.UnicodeText); }
        public virtual bool ContainsText(TextDataFormat format) { return GetDataPresent(NomTexte(format)); }
        public virtual bool ContainsImage() { return GetDataPresent(DataFormats.Bitmap); }
        public virtual bool ContainsFileDropList() { return GetDataPresent(DataFormats.FileDrop); }
        public virtual string GetText() { return GetText(TextDataFormat.UnicodeText); }
        public virtual string GetText(TextDataFormat format) { return GetData(NomTexte(format)) as string ?? ""; }
        public virtual Image GetImage() { return GetData(DataFormats.Bitmap) as Image; }
        public virtual void SetText(string textData) { SetText(textData, TextDataFormat.UnicodeText); }
        public virtual void SetText(string textData, TextDataFormat format) { SetData(NomTexte(format), textData); }
        public virtual void SetImage(Image image) { SetData(DataFormats.Bitmap, image); }

        public virtual StringCollection GetFileDropList()
        {
            StringCollection r = new StringCollection();
            string[] l = GetData(DataFormats.FileDrop) as string[];
            if (l != null) foreach (string s in l) r.Add(s);
            return r;
        }

        public virtual void SetFileDropList(StringCollection filePaths)
        {
            string[] l = new string[filePaths.Count];
            for (int i = 0; i < l.Length; i++) l[i] = filePaths[i];
            SetData(DataFormats.FileDrop, l);
        }

        internal static string NomTexte(TextDataFormat f)
        {
            switch (f)
            {
                case TextDataFormat.Text: return DataFormats.Text;
                case TextDataFormat.Rtf: return DataFormats.Rtf;
                case TextDataFormat.Html: return DataFormats.Html;
                case TextDataFormat.CommaSeparatedValue: return DataFormats.CommaSeparatedValue;
                default: return DataFormats.UnicodeText;
            }
        }
    }

    // Presse-papiers : objets de données sur les formats de texte que
    // connaît notre user32 ; un objet du programme reste aussi en mémoire
    // pour être rendu tel quel au même programme.
    public sealed partial class Clipboard
    {
        private static DataObject s_dernier;
        private static string s_texteDernier;

        public static void SetDataObject(object data) { SetDataObject(data, false); }
        public static void SetDataObject(object data, bool copy) { SetDataObject(data, copy, 10, 100); }

        public static void SetDataObject(object data, bool copy, int retryTimes, int retryDelay)
        {
            if (data == null) throw new ArgumentNullException("data");
            IDataObject d = data as IDataObject;
            DataObject o = d as DataObject ?? new DataObject();
            if (d == null) o.SetData(data);
            else if (!(d is DataObject)) foreach (string f in d.GetFormats(false)) o.SetData(f, d.GetData(f, false));
            string texte = o.GetData(DataFormats.UnicodeText, true) as string;
            if (!string.IsNullOrEmpty(texte)) SetText(texte);
            else Clear();
            s_dernier = o;
            s_texteDernier = texte;
        }

        public static IDataObject GetDataObject()
        {
            string texte = ContainsText() ? GetText() : null;
            // Le même contenu que le dernier objet posé ici : rendu tel quel.
            if (s_dernier != null && texte == s_texteDernier) return s_dernier;
            DataObject o = new DataObject();
            if (texte != null) o.SetData(DataFormats.UnicodeText, texte);
            return o;
        }

        public static void SetData(string format, object data)
        {
            DataObject o = new DataObject();
            o.SetData(format, data);
            SetDataObject(o);
        }

        public static object GetData(string format) { IDataObject d = GetDataObject(); return d != null ? d.GetData(format) : null; }
        public static bool ContainsData(string format) { IDataObject d = GetDataObject(); return d != null && d.GetDataPresent(format); }
    }
}

namespace System.Collections.Specialized
{
    // Learn « StringCollection » : liste de chaînes, nulls permis.
    [Serializable]
    public class StringCollection : IList
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        bool System.Collections.IList.IsFixedSize { get { return false; } }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly List<string> _l = new List<string>();

        public string this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        object IList.this[int index] { get { return _l[index]; } set { _l[index] = (string)value; } }
        public int Count { get { return _l.Count; } }
        public bool IsReadOnly { get { return false; } }
        public bool IsSynchronized { get { return false; } }
        public object SyncRoot { get { return this; } }

        public int Add(string value) { _l.Add(value); return _l.Count - 1; }
        int IList.Add(object value) { return Add((string)value); }
        public void AddRange(string[] value) { if (value == null) throw new ArgumentNullException("value"); _l.AddRange(value); }
        public void Clear() { _l.Clear(); }
        public bool Contains(string value) { return _l.Contains(value); }
        public void CopyTo(string[] array, int index) { _l.CopyTo(array, index); }
        public int IndexOf(string value) { return _l.IndexOf(value); }
        public void Insert(int index, string value) { _l.Insert(index, value); }
        public void Remove(string value) { _l.Remove(value); }
        public void RemoveAt(int index) { _l.RemoveAt(index); }
        public StringEnumerator GetEnumerator() { return new StringEnumerator(this); }
        IEnumerator IEnumerable.GetEnumerator() { return _l.GetEnumerator(); }
    }

    public class StringEnumerator
    {
        private readonly StringCollection _c;
        private int _i = -1;
        internal StringEnumerator(StringCollection c) { _c = c; }
        public string Current { get { return _c[_i]; } }
        public bool MoveNext() { return ++_i < _c.Count; }
        public void Reset() { _i = -1; }
    }
}
