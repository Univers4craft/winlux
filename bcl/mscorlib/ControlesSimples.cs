// System.Windows.Forms de la mscorlib Winlux, lot 3 (#733) : contrôles
// simples bâtis sur les classes de fenêtres de nos user32/comctl32 (EDIT,
// BUTTON, COMBOBOX, LISTBOX, msctls_updown32, msctls_trackbar32,
// tooltips_class32, listes d'images), et ceux qui se dessinent eux-mêmes
// (Panel, PictureBox, LinkLabel, SplitContainer). Plus Screen,
// SystemInformation, TextRenderer et ControlPaint. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « TextBoxBase », « TextBox », « CheckBox », « RadioButton », « ComboBox »,
// « ListBox », « ListControl », « GroupBox », « Panel », « PictureBox »,
// « LinkLabel », « NumericUpDown », « TrackBar », « SplitContainer »,
// « ToolTip », « ImageList », « Screen », « SystemInformation »,
// « TextRenderer », « ControlPaint », « DrawItemEventArgs »,
// « MeasureItemEventArgs ») et celle de l'API Win32 (styles ES_*, BS_*,
// CBS_*, LBS_*, TBS_*, messages EM_*, BM_*, CB_*, LB_*, TBM_*, UDM_*,
// TTM_*, structures DRAWITEMSTRUCT, MEASUREITEMSTRUCT, NMUPDOWN, TOOLINFOW,
// MONITORINFO). Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Windows.Forms
{
    internal static partial class Natif
    {
        [DllImport("user32.dll", EntryPoint = "SendMessageW", CharSet = CharSet.Unicode)]
        public static extern IntPtr SendMessageTexte(IntPtr hwnd, int msg, IntPtr wparam, string lparam);
        [DllImport("user32.dll")]
        public static extern int GetWindowTextLengthW(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern IntPtr MonitorFromWindow(IntPtr hwnd, int flags);
        [DllImport("user32.dll")]
        public static extern IntPtr MonitorFromPoint(long pt, int flags);
        [DllImport("user32.dll")]
        public static extern bool GetMonitorInfoW(IntPtr monitor, IntPtr info);
        [DllImport("user32.dll")]
        public static extern bool SystemParametersInfoW(int action, int param, IntPtr pv, int winIni);
        [DllImport("user32.dll")]
        public static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr clip, RappelEcran rappel, IntPtr data);
        [DllImport("user32.dll")]
        public static extern int GetDoubleClickTime();
        [DllImport("comctl32.dll")]
        public static extern IntPtr ImageList_Create(int cx, int cy, int flags, int initial, int grow);
        [DllImport("comctl32.dll")]
        public static extern int ImageList_Add(IntPtr himl, IntPtr image, IntPtr mask);
        [DllImport("comctl32.dll")]
        public static extern bool ImageList_Destroy(IntPtr himl);

        public delegate bool RappelEcran(IntPtr monitor, IntPtr hdc, IntPtr rect, IntPtr data);

        // Texte d'une fenêtre (WM_GETTEXT), tel qu'il est à l'écran.
        public static string LireTexte(IntPtr hwnd)
        {
            int n = GetWindowTextLengthW(hwnd);
            if (n <= 0) return "";
            IntPtr tampon = Marshal.AllocHGlobal((n + 1) * 2);
            try
            {
                int lus = (int)SendMessageW(hwnd, 0x000D, new IntPtr(n + 1), tampon).ToInt64();
                return Marshal.PtrToStringUni(tampon, Math.Max(0, Math.Min(lus, n)));
            }
            finally { Marshal.FreeHGlobal(tampon); }
        }

        public static IntPtr Envoyer(IntPtr h, int msg, long w, long l) { return SendMessageW(h, msg, new IntPtr(w), new IntPtr(l)); }

        public static void ModifierStyle(IntPtr h, int ajout, int retrait)
        {
            int s = GetWindowLongW(h, GWL_STYLE);
            SetWindowLongW(h, GWL_STYLE, (s & ~retrait) | ajout);
            InvalidateRect(h, IntPtr.Zero, true);
        }

        public static Rectangle LireRect(IntPtr p, int decalage)
        {
            int g = Marshal.ReadInt32(p, decalage), h = Marshal.ReadInt32(p, decalage + 4);
            return Rectangle.FromLTRB(g, h, Marshal.ReadInt32(p, decalage + 8), Marshal.ReadInt32(p, decalage + 12));
        }
    }

    public partial class Control
    {
        // Learn : touches et caractères que le contrôle veut voir passer
        // (flèches, Tab, Entrée) au lieu de la navigation du dialogue.
        protected virtual bool IsInputKey(Keys keyData) { return false; }
        protected virtual bool IsInputChar(char charCode) { return false; }

        // Texte natif relu dans le cache (contrôles que l'utilisateur édite).
        internal void SynchroniserTexte() { if (_handle != IntPtr.Zero) _texte = Natif.LireTexte(_handle); }
        internal string TexteCache { get { return _texte; } }
    }

    // ── Énumérations et arguments communs ──

    public enum HorizontalAlignment { Left = 0, Right = 1, Center = 2 }
    public enum LeftRightAlignment { Left = 0, Right = 1 }
    public enum ScrollBars { None = 0, Horizontal = 1, Vertical = 2, Both = 3 }
    public enum CharacterCasing { Normal = 0, Upper = 1, Lower = 2 }
    public enum AutoCompleteMode { None = 0, Suggest = 1, Append = 2, SuggestAppend = 3 }
    public enum AutoCompleteSource { FileSystem = 1, HistoryList = 2, RecentlyUsedList = 4, AllUrl = 6, AllSystemSources = 7, FileSystemDirectories = 32, CustomSource = 64, None = 128, ListItems = 256 }
    public enum Appearance { Normal = 0, Button = 1 }
    public enum CheckState { Unchecked = 0, Checked = 1, Indeterminate = 2 }
    public enum FlatStyle { Flat = 0, Popup = 1, Standard = 2, System = 3 }
    public enum ComboBoxStyle { Simple = 0, DropDown = 1, DropDownList = 2 }
    public enum DrawMode { Normal = 0, OwnerDrawFixed = 1, OwnerDrawVariable = 2 }
    public enum SelectionMode { None = 0, One = 1, MultiSimple = 2, MultiExtended = 3 }
    public enum PictureBoxSizeMode { Normal = 0, StretchImage = 1, AutoSize = 2, CenterImage = 3, Zoom = 4 }
    public enum Orientation { Horizontal = 0, Vertical = 1 }
    public enum FixedPanel { None = 0, Panel1 = 1, Panel2 = 2 }
    public enum TickStyle { None = 0, TopLeft = 1, BottomRight = 2, Both = 3 }
    public enum ToolTipIcon { None = 0, Info = 1, Warning = 2, Error = 3 }
    public enum ColorDepth { Depth4Bit = 4, Depth8Bit = 8, Depth16Bit = 16, Depth24Bit = 24, Depth32Bit = 32 }
    public enum LinkBehavior { SystemDefault = 0, AlwaysUnderline = 1, HoverUnderline = 2, NeverUnderline = 3 }
    public enum MenuGlyph { Arrow = 0, Checkmark = 1, Bullet = 2, Min = 0, Max = 2 }
    public enum ButtonState { Normal = 0, Inactive = 0x100, Pushed = 0x200, Checked = 0x400, Flat = 0x4000, All = 0x4700 }
    public enum Border3DStyle { RaisedOuter = 1, SunkenOuter = 2, RaisedInner = 4, Raised = 5, Etched = 6, SunkenInner = 8, Bump = 9, Sunken = 10, Adjust = 0x2000, Flat = 0x400A }
    public enum ButtonBorderStyle { None = 0, Dotted = 1, Dashed = 2, Solid = 3, Inset = 4, Outset = 5 }

    // Valeurs de Learn « DrawItemState » (celles de ODS_*).
    [Flags]
    public enum DrawItemState
    {
        None = 0, Selected = 1, Grayed = 2, Disabled = 4, Checked = 8, Focus = 16, Default = 32, HotLight = 64,
        Inactive = 128, NoAccelerator = 256, NoFocusRect = 512, ComboBoxEdit = 4096
    }

    public class DrawItemEventArgs : EventArgs
    {
        private readonly Graphics _g;
        private readonly Font _police;
        private readonly Rectangle _bornes;
        private readonly int _index;
        private readonly DrawItemState _etat;
        private readonly Color _texte, _fond;

        public DrawItemEventArgs(Graphics graphics, Font font, Rectangle rect, int index, DrawItemState state)
            : this(graphics, font, rect, index, state, SystemColors.WindowText, SystemColors.Window) { }

        public DrawItemEventArgs(Graphics graphics, Font font, Rectangle rect, int index, DrawItemState state, Color foreColor, Color backColor)
        {
            _g = graphics; _police = font; _bornes = rect; _index = index; _etat = state; _texte = foreColor; _fond = backColor;
        }

        public Graphics Graphics { get { return _g; } }
        public Font Font { get { return _police; } }
        public Rectangle Bounds { get { return _bornes; } }
        public int Index { get { return _index; } }
        public DrawItemState State { get { return _etat; } }

        public Color ForeColor { get { return (_etat & DrawItemState.Selected) != 0 ? SystemColors.HighlightText : _texte; } }
        public Color BackColor { get { return (_etat & DrawItemState.Selected) != 0 ? SystemColors.Highlight : _fond; } }

        public virtual void DrawBackground()
        {
            using (SolidBrush b = new SolidBrush(BackColor)) _g.FillRectangle(b, _bornes);
        }

        public virtual void DrawFocusRectangle()
        {
            if ((_etat & DrawItemState.Focus) != 0 && (_etat & DrawItemState.NoFocusRect) == 0)
                ControlPaint.DrawFocusRectangle(_g, _bornes, ForeColor, BackColor);
        }
    }

    public delegate void DrawItemEventHandler(object sender, DrawItemEventArgs e);

    public class MeasureItemEventArgs : EventArgs
    {
        private readonly Graphics _g;
        private readonly int _index;
        private int _hauteur, _largeur;

        public MeasureItemEventArgs(Graphics graphics, int index) : this(graphics, index, 0) { }
        public MeasureItemEventArgs(Graphics graphics, int index, int itemHeight) { _g = graphics; _index = index; _hauteur = itemHeight; }

        public Graphics Graphics { get { return _g; } }
        public int Index { get { return _index; } }
        public int ItemHeight { get { return _hauteur; } set { _hauteur = value; } }
        public int ItemWidth { get { return _largeur; } set { _largeur = value; } }
    }

    public delegate void MeasureItemEventHandler(object sender, MeasureItemEventArgs e);

    // Lecture des structures DRAWITEMSTRUCT et MEASUREITEMSTRUCT (64 bits).
    internal static class ElementsDessines
    {
        // DRAWITEMSTRUCT : CtlType 0, CtlID 4, itemID 8, itemAction 12,
        // itemState 16, hwndItem 24, hDC 32, rcItem 40.
        public static void Dessiner(IntPtr dis, Font police, Color texte, Color fond, Action<DrawItemEventArgs> rappel)
        {
            int index = Marshal.ReadInt32(dis, 8);
            int etat = Marshal.ReadInt32(dis, 16);
            IntPtr hdc = Marshal.ReadIntPtr(dis, 32);
            Rectangle r = Natif.LireRect(dis, 40);
            using (Graphics g = Graphics.FromHdc(hdc))
                rappel(new DrawItemEventArgs(g, police, r, index, (DrawItemState)etat, texte, fond));
        }

        // MEASUREITEMSTRUCT : CtlType 0, CtlID 4, itemID 8, itemWidth 12, itemHeight 16.
        public static void Mesurer(IntPtr mis, IntPtr hwnd, Action<MeasureItemEventArgs> rappel)
        {
            int index = Marshal.ReadInt32(mis, 8);
            using (Graphics g = Graphics.FromHwnd(hwnd))
            {
                MeasureItemEventArgs e = new MeasureItemEventArgs(g, index, Marshal.ReadInt32(mis, 16));
                e.ItemWidth = Marshal.ReadInt32(mis, 12);
                rappel(e);
                Marshal.WriteInt32(mis, 12, e.ItemWidth);
                Marshal.WriteInt32(mis, 16, e.ItemHeight);
            }
        }
    }

    // Learn « AutoCompleteStringCollection ».
    public class AutoCompleteStringCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly List<string> _l = new List<string>();
        public string this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        object IList.this[int index] { get { return _l[index]; } set { _l[index] = (string)value; } }
        public int Count { get { return _l.Count; } }
        public bool IsReadOnly { get { return false; } }
        public bool IsFixedSize { get { return false; } }
        public int Add(string value) { _l.Add(value); return _l.Count - 1; }
        int IList.Add(object value) { return Add((string)value); }
        public void AddRange(string[] value) { if (value != null) _l.AddRange(value); }
        public void Clear() { _l.Clear(); }
        public bool Contains(string value) { return _l.Contains(value); }
        public int IndexOf(string value) { return _l.IndexOf(value); }
        public void Insert(int index, string value) { _l.Insert(index, value); }
        public void Remove(string value) { _l.Remove(value); }
        public void RemoveAt(int index) { _l.RemoveAt(index); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    // ── Zones de texte : fenêtre EDIT ──

    public abstract partial class TextBoxBase : Control
    {
        internal bool _multiligne, _lectureSeule, _retourLigne = true, _cacherSelection = true, _accepteTab, _raccourcis = true;
        private int _longueurMax = 32767;
        private BorderStyle _bord = BorderStyle.Fixed3D;
        private bool _ecriture;

        public event EventHandler ReadOnlyChanged, MultilineChanged, BorderStyleChanged, AcceptsTabChanged, ModifiedChanged;

        internal TextBoxBase() { SetStyle(ControlStyles.FixedHeight, true); }

        protected override Size DefaultSize { get { return new Size(100, 20); } }

        internal override string ClasseFenetre { get { return "EDIT"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // ES_MULTILINE 4, ES_AUTOVSCROLL 0x40, ES_AUTOHSCROLL 0x80,
        // ES_NOHIDESEL 0x100, ES_READONLY 0x800 ; WS_BORDER pour FixedSingle.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre;
                if (_multiligne) s |= 0x4 | 0x40 | (_retourLigne ? 0 : 0x80);
                else s |= 0x80;
                if (!_cacherSelection) s |= 0x100;
                if (_lectureSeule) s |= 0x800;
                if (_bord == BorderStyle.FixedSingle) s |= 0x00800000;
                return s | StyleTexte;
            }
        }

        internal virtual int StyleTexte { get { return 0; } }

        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        internal void Recreer()
        {
            if (!IsHandleCreated) return;
            SynchroniserTexte();
            int debut = SelectionStart, longueur = SelectionLength;
            RecreateHandle();
            Select(debut, longueur);
        }

        public override string Text
        {
            get
            {
                if (IsHandleCreated) SynchroniserTexte();
                return TexteCache;
            }
            set
            {
                if (IsHandleCreated) SynchroniserTexte();
                _ecriture = true;
                try { base.Text = value; }
                finally { _ecriture = false; }
            }
        }

        public int TextLength { get { return IsHandleCreated ? Natif.GetWindowTextLengthW(Handle) : TexteCache.Length; } }

        internal override void CommandeRecue(int notification)
        {
            if (notification == 0x0300 && !_ecriture) // EN_CHANGE
            {
                SynchroniserTexte();
                OnTextChanged(EventArgs.Empty);
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Natif.Envoyer(Handle, 0x00C5, _longueurMax, 0); // EM_LIMITTEXT
        }

        public virtual bool Multiline
        {
            get { return _multiligne; }
            set
            {
                if (_multiligne == value) return;
                _multiligne = value;
                SetStyle(ControlStyles.FixedHeight, !value);
                Recreer();
                EventHandler h = MultilineChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public bool ReadOnly
        {
            get { return _lectureSeule; }
            set
            {
                if (_lectureSeule == value) return;
                _lectureSeule = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x00CF, value ? 1 : 0, 0); // EM_SETREADONLY
                EventHandler h = ReadOnlyChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public bool WordWrap
        {
            get { return _retourLigne; }
            set { if (_retourLigne == value) return; _retourLigne = value; if (_multiligne) Recreer(); }
        }

        public bool HideSelection
        {
            get { return _cacherSelection; }
            set { if (_cacherSelection == value) return; _cacherSelection = value; Recreer(); }
        }

        public BorderStyle BorderStyle
        {
            get { return _bord; }
            set
            {
                if (_bord == value) return;
                _bord = value;
                Recreer();
                EventHandler h = BorderStyleChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public bool AcceptsTab
        {
            get { return _accepteTab; }
            set { if (_accepteTab == value) return; _accepteTab = value; EventHandler h = AcceptsTabChanged; if (h != null) h(this, EventArgs.Empty); }
        }

        public virtual bool ShortcutsEnabled { get { return _raccourcis; } set { _raccourcis = value; } }

        public virtual int MaxLength
        {
            get { return _longueurMax; }
            set
            {
                if (value < 0) throw new ArgumentOutOfRangeException("MaxLength");
                _longueurMax = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x00C5, value, 0);
            }
        }

        public bool Modified
        {
            get { return IsHandleCreated && Natif.Envoyer(Handle, 0x00B8, 0, 0) != IntPtr.Zero; }
            set
            {
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x00B9, value ? 1 : 0, 0);
                EventHandler h = ModifiedChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public bool CanUndo { get { return IsHandleCreated && Natif.Envoyer(Handle, 0x00C6, 0, 0) != IntPtr.Zero; } }

        public string[] Lines
        {
            get { return Text.Replace("\r\n", "\n").Split('\n'); }
            set { Text = value == null ? "" : string.Join("\r\n", value); }
        }

        // EM_GETSEL (0xB0) : début et fin dans deux DWORD.
        private void LireSelection(out int debut, out int fin)
        {
            debut = fin = 0;
            if (!IsHandleCreated) return;
            IntPtr p = Marshal.AllocHGlobal(8);
            try
            {
                Marshal.WriteInt32(p, 0, 0); Marshal.WriteInt32(p, 4, 0);
                Natif.SendMessageW(Handle, 0x00B0, p, p + 4);
                debut = Marshal.ReadInt32(p, 0); fin = Marshal.ReadInt32(p, 4);
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        public virtual int SelectionStart
        {
            get { int d, f; LireSelection(out d, out f); return d; }
            set { if (value < 0) throw new ArgumentOutOfRangeException("SelectionStart"); Select(value, 0); }
        }

        public virtual int SelectionLength
        {
            get { int d, f; LireSelection(out d, out f); return f - d; }
            set { if (value < 0) throw new ArgumentOutOfRangeException("SelectionLength"); Select(SelectionStart, value); }
        }

        public virtual string SelectedText
        {
            get
            {
                int d, f; LireSelection(out d, out f);
                string t = Text;
                d = Math.Min(d, t.Length); f = Math.Min(Math.Max(f, d), t.Length);
                return t.Substring(d, f - d);
            }
            set
            {
                if (!IsHandleCreated) return;
                Natif.SendMessageTexte(Handle, 0x00C2, new IntPtr(1), value ?? ""); // EM_REPLACESEL
                SynchroniserTexte();
            }
        }

        public void Select(int start, int length)
        {
            if (start < 0) throw new ArgumentOutOfRangeException("start");
            if (!IsHandleCreated) return;
            Natif.Envoyer(Handle, 0x00B1, start, start + length); // EM_SETSEL
        }

        public void SelectAll() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x00B1, 0, -1); }
        public void DeselectAll() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x00B1, -1, 0); }

        public void AppendText(string text)
        {
            if (string.IsNullOrEmpty(text)) return;
            if (!IsHandleCreated) { Text = Text + text; return; }
            int n = TextLength;
            Select(n, 0);
            SelectedText = text;
        }

        public void Clear() { Text = ""; }
        public void ClearUndo() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x00CD, 0, 0); }
        public void Copy() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x0301, 0, 0); }
        public void Cut() { if (IsHandleCreated) { Natif.Envoyer(Handle, 0x0300, 0, 0); SynchroniserTexte(); } }
        public void Paste() { if (IsHandleCreated) { Natif.Envoyer(Handle, 0x0302, 0, 0); SynchroniserTexte(); } }
        public void Undo() { if (IsHandleCreated) { Natif.Envoyer(Handle, 0x00C7, 0, 0); SynchroniserTexte(); } }
        public void ScrollToCaret() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x00B7, 0, 0); }

        public virtual int GetCharIndexFromPosition(Point pt)
        {
            if (!IsHandleCreated) return 0;
            long r = Natif.Envoyer(Handle, 0x00D7, 0, (pt.Y << 16) | (pt.X & 0xFFFF)).ToInt64(); // EM_CHARFROMPOS
            return (int)(r & 0xFFFF);
        }

        public int GetLineFromCharIndex(int index)
        {
            return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x00C9, index, 0).ToInt64() : 0;
        }

        public int GetFirstCharIndexFromLine(int lineNumber)
        {
            return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x00BB, lineNumber, 0).ToInt64() : 0;
        }

        // Learn : Tab est une touche de saisie si AcceptsTab ; les flèches
        // et Origine/Fin le sont toujours.
        protected override bool IsInputKey(Keys keyData)
        {
            Keys k = keyData & Keys.KeyCode;
            if (k == Keys.Tab) return _accepteTab && _multiligne && (keyData & Keys.Control) == 0;
            if (k == Keys.Left || k == Keys.Right || k == Keys.Up || k == Keys.Down || k == Keys.Home || k == Keys.End || k == Keys.PageUp || k == Keys.PageDown) return true;
            return base.IsInputKey(keyData);
        }

        protected override bool ProcessDialogKey(Keys keyData) { return base.ProcessDialogKey(keyData); }

        protected override void OnTextChanged(EventArgs e) { base.OnTextChanged(e); }

        public override string ToString() { return base.ToString() + ", Text: " + (Text.Length > 40 ? Text.Substring(0, 40) + "..." : Text); }
    }

    public class TextBox : TextBoxBase
    {
        private bool _accepteRetour, _motDePasseSysteme;
        private char _carMotDePasse;
        private ScrollBars _barres;
        private HorizontalAlignment _alignement;
        private CharacterCasing _casse;
        private AutoCompleteStringCollection _source = new AutoCompleteStringCollection();

        public event EventHandler TextAlignChanged;

        public TextBox() { }

        // ES_CENTER 1, ES_RIGHT 2, ES_UPPERCASE 8, ES_LOWERCASE 0x10,
        // ES_PASSWORD 0x20 ; WS_VSCROLL / WS_HSCROLL.
        internal override int StyleTexte
        {
            get
            {
                int s = _alignement == HorizontalAlignment.Center ? 1 : _alignement == HorizontalAlignment.Right ? 2 : 0;
                if (_casse == CharacterCasing.Upper) s |= 8; else if (_casse == CharacterCasing.Lower) s |= 0x10;
                if (_motDePasseSysteme || _carMotDePasse != '\0') s |= 0x20;
                if (_multiligne)
                {
                    if ((_barres & ScrollBars.Vertical) != 0) s |= 0x00200000;
                    if ((_barres & ScrollBars.Horizontal) != 0 && !_retourLigne) s |= 0x00100000;
                }
                return s;
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            AppliquerMotDePasse();
        }

        // EM_SETPASSWORDCHAR (0xCC) : le rond du thème pour le mode système.
        private void AppliquerMotDePasse()
        {
            if (!IsHandleCreated) return;
            char c = _motDePasseSysteme ? '●' : _carMotDePasse;
            Natif.Envoyer(Handle, 0x00CC, c, 0);
            Invalidate();
        }

        public bool AcceptsReturn { get { return _accepteRetour; } set { _accepteRetour = value; } }

        public bool UseSystemPasswordChar
        {
            get { return _motDePasseSysteme; }
            set { if (_motDePasseSysteme == value) return; _motDePasseSysteme = value; AppliquerMotDePasse(); }
        }

        public char PasswordChar
        {
            get { return _motDePasseSysteme ? '●' : _carMotDePasse; }
            set { if (_carMotDePasse == value) return; _carMotDePasse = value; AppliquerMotDePasse(); }
        }

        public ScrollBars ScrollBars
        {
            get { return _barres; }
            set { if (_barres == value) return; _barres = value; Recreer(); }
        }

        public HorizontalAlignment TextAlign
        {
            get { return _alignement; }
            set
            {
                if (_alignement == value) return;
                _alignement = value;
                Recreer();
                EventHandler h = TextAlignChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public CharacterCasing CharacterCasing
        {
            get { return _casse; }
            set { if (_casse == value) return; _casse = value; Recreer(); }
        }

        // Complétion automatique : retenue, pas encore proposée à l'écran.
        public AutoCompleteMode AutoCompleteMode { get; set; }
        public AutoCompleteSource AutoCompleteSource { get; set; }
        public AutoCompleteStringCollection AutoCompleteCustomSource
        {
            get { return _source; }
            set { _source = value ?? new AutoCompleteStringCollection(); }
        }

        public void Paste(string text) { SelectedText = text; }

        protected override bool IsInputKey(Keys keyData)
        {
            if (_multiligne && (keyData & Keys.KeyCode) == Keys.Return && _accepteRetour) return true;
            return base.IsInputKey(keyData);
        }

        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); }

        protected override void WndProc(ref Message m) { base.WndProc(ref m); }
    }

    // ── Cases à cocher et boutons radio : fenêtre BUTTON ──

    public partial class ButtonBase
    {
        private FlatStyle _plat = FlatStyle.Standard;
        private ContentAlignment _alignTexte = ContentAlignment.MiddleCenter;
        private Image _image;

        public FlatStyle FlatStyle { get { return _plat; } set { _plat = value; } }
        public virtual ContentAlignment TextAlign { get { return _alignTexte; } set { _alignTexte = value; } }
        // L'image va au BUTTON natif par BM_SETIMAGE, en icône (HICON) pour
        // garder sa transparence (#848).
        public Image Image { get { return _image; } set { _image = value; PousserImage(); } }
        public ImageList ImageList { get; set; }
        private int _indexImage = -1;
        public int ImageIndex { get { return _indexImage; } set { _indexImage = value; PousserImage(); } }
        private IntPtr _hicon;

        [DllImport("user32.dll")] private static extern bool DestroyIcon(IntPtr icon);

        private Image ImageEffective
        {
            get
            {
                if (_image != null) return _image;
                if (ImageList != null && _indexImage >= 0 && _indexImage < ImageList.Images.Count) return ImageList.Images[_indexImage];
                return null;
            }
        }

        internal void PousserImage()
        {
            if (!IsHandleCreated) return;
            IntPtr ancien = _hicon;
            Bitmap b = ImageEffective as Bitmap;
            _hicon = b != null ? b.GetHicon() : IntPtr.Zero;
            Natif.SendMessageW(Handle, 0x00F7, new IntPtr(1), _hicon); // BM_SETIMAGE, IMAGE_ICON
            if (ancien != IntPtr.Zero) DestroyIcon(ancien);
        }

        protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); PousserImage(); }

        protected override void OnHandleDestroyed(EventArgs e)
        {
            if (_hicon != IntPtr.Zero) { DestroyIcon(_hicon); _hicon = IntPtr.Zero; }
            base.OnHandleDestroyed(e);
        }
        public ContentAlignment ImageAlign { get; set; }
        public bool UseVisualStyleBackColor { get; set; }
        public bool UseMnemonic { get; set; }
        public bool AutoEllipsis { get; set; }
        public TextImageRelation TextImageRelation { get; set; }
        internal override bool TabStopEffectif { get { return TabStop; } }
    }

    public class CheckBox : ButtonBase
    {
        private CheckState _etat;
        private bool _troisEtats, _autoCoche = true;
        private Appearance _apparence;
        private ContentAlignment _alignCase = ContentAlignment.MiddleLeft;

        public event EventHandler CheckedChanged, CheckStateChanged, AppearanceChanged;

        public CheckBox() { TextAlign = ContentAlignment.MiddleLeft; }

        protected override Size DefaultSize { get { return new Size(104, 24); } }

        // BS_AUTOCHECKBOX 3 / BS_AUTO3STATE 6 (BS_CHECKBOX 2 / BS_3STATE 5
        // sans AutoCheck), BS_PUSHLIKE 0x1000, BS_LEFTTEXT 0x20.
        internal override int StyleFenetre
        {
            get
            {
                int s = (base.StyleFenetre & ~0xF) | (_troisEtats ? (_autoCoche ? 6 : 5) : (_autoCoche ? 3 : 2));
                if (_apparence == Appearance.Button) s |= 0x1000;
                if (_alignCase == ContentAlignment.MiddleRight || _alignCase == ContentAlignment.TopRight || _alignCase == ContentAlignment.BottomRight) s |= 0x20;
                return s;
            }
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            Size t = Natif.MesurerTexte(Font, Text, 0);
            return new Size(t.Width + 24, Math.Max(17, t.Height + 4));
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Natif.Envoyer(Handle, 0x00F1, (int)_etat, 0); // BM_SETCHECK
        }

        public bool Checked
        {
            get { return CheckState != CheckState.Unchecked; }
            set { CheckState = value ? CheckState.Checked : CheckState.Unchecked; }
        }

        public CheckState CheckState
        {
            get { return _etat; }
            set
            {
                if (_etat == value) return;
                bool avant = _etat != CheckState.Unchecked;
                _etat = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x00F1, (int)value, 0);
                if (avant != (value != CheckState.Unchecked)) OnCheckedChanged(EventArgs.Empty);
                OnCheckStateChanged(EventArgs.Empty);
            }
        }

        public bool ThreeState { get { return _troisEtats; } set { _troisEtats = value; if (IsHandleCreated) RecreateHandle(); } }
        public bool AutoCheck { get { return _autoCoche; } set { _autoCoche = value; if (IsHandleCreated) RecreateHandle(); } }

        public Appearance Appearance
        {
            get { return _apparence; }
            set
            {
                if (_apparence == value) return;
                _apparence = value;
                if (IsHandleCreated) Natif.ModifierStyle(Handle, value == Appearance.Button ? 0x1000 : 0, value == Appearance.Button ? 0 : 0x1000);
                EventHandler h = AppearanceChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public ContentAlignment CheckAlign
        {
            get { return _alignCase; }
            set { _alignCase = value; if (IsHandleCreated) RecreateHandle(); }
        }

        // BN_CLICKED : la case native a déjà changé d'état ; on le relit.
        internal override void CommandeRecue(int notification)
        {
            if (notification == 0 && IsHandleCreated)
            {
                CheckState lu = (CheckState)(int)Natif.Envoyer(Handle, 0x00F0, 0, 0).ToInt64();
                if (lu != _etat)
                {
                    bool avant = _etat != CheckState.Unchecked;
                    _etat = lu;
                    if (avant != (lu != CheckState.Unchecked)) OnCheckedChanged(EventArgs.Empty);
                    OnCheckStateChanged(EventArgs.Empty);
                }
            }
            base.CommandeRecue(notification);
        }

        protected virtual void OnCheckedChanged(EventArgs e) { EventHandler h = CheckedChanged; if (h != null) h(this, e); }
        protected virtual void OnCheckStateChanged(EventArgs e) { EventHandler h = CheckStateChanged; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", CheckState: " + (int)_etat; }
    }

    public class RadioButton : ButtonBase
    {
        private bool _coche, _autoCoche = true;
        private Appearance _apparence;
        private ContentAlignment _alignCase = ContentAlignment.MiddleLeft;

        public event EventHandler CheckedChanged, AppearanceChanged;

        public RadioButton() { TextAlign = ContentAlignment.MiddleLeft; }

        protected override Size DefaultSize { get { return new Size(104, 24); } }

        // BS_RADIOBUTTON 4 : le groupe (les frères du même parent) est géré ici.
        internal override int StyleFenetre
        {
            get
            {
                int s = (base.StyleFenetre & ~0xF) | 4;
                if (_apparence == Appearance.Button) s |= 0x1000;
                if (_alignCase == ContentAlignment.MiddleRight) s |= 0x20;
                return s;
            }
        }

        // Learn : seul le bouton coché du groupe est un arrêt de tabulation.
        internal override bool TabStopEffectif { get { return TabStop && (_coche || !AutreCoche()); } }

        private bool AutreCoche()
        {
            if (Parent == null) return false;
            foreach (Control c in Parent.Controls)
            {
                RadioButton r = c as RadioButton;
                if (r != null && r != this && r._coche) return true;
            }
            return false;
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            Size t = Natif.MesurerTexte(Font, Text, 0);
            return new Size(t.Width + 24, Math.Max(17, t.Height + 4));
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Natif.Envoyer(Handle, 0x00F1, _coche ? 1 : 0, 0);
        }

        public bool Checked
        {
            get { return _coche; }
            set
            {
                if (_coche == value) return;
                _coche = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x00F1, value ? 1 : 0, 0);
                if (value && _autoCoche && Parent != null)
                {
                    foreach (Control c in Parent.Controls)
                    {
                        RadioButton r = c as RadioButton;
                        if (r != null && r != this && r._autoCoche) r.Checked = false;
                    }
                }
                OnCheckedChanged(EventArgs.Empty);
            }
        }

        public bool AutoCheck { get { return _autoCoche; } set { _autoCoche = value; } }

        public Appearance Appearance
        {
            get { return _apparence; }
            set
            {
                if (_apparence == value) return;
                _apparence = value;
                if (IsHandleCreated) Natif.ModifierStyle(Handle, value == Appearance.Button ? 0x1000 : 0, value == Appearance.Button ? 0 : 0x1000);
                EventHandler h = AppearanceChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public ContentAlignment CheckAlign
        {
            get { return _alignCase; }
            set { _alignCase = value; if (IsHandleCreated) RecreateHandle(); }
        }

        internal override void CommandeRecue(int notification)
        {
            if (notification == 0 && _autoCoche) Checked = true;
            base.CommandeRecue(notification);
        }

        public void PerformClick() { if (CanSelect) { if (_autoCoche) Checked = true; OnClick(EventArgs.Empty); } }

        protected virtual void OnCheckedChanged(EventArgs e) { EventHandler h = CheckedChanged; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", Checked: " + _coche; }
    }

    // ── GroupBox : BUTTON de style BS_GROUPBOX ──

    public class GroupBox : Control
    {
        private FlatStyle _plat = FlatStyle.Standard;

        public GroupBox()
        {
            SetStyle(ControlStyles.ContainerControl, true);
            SetStyle(ControlStyles.Selectable, false);
        }

        protected override Size DefaultSize { get { return new Size(200, 100); } }

        internal override string ClasseFenetre { get { return "BUTTON"; } }

        internal override int StyleFenetre { get { return (base.StyleFenetre & ~0x00010000) | 7; } }

        public FlatStyle FlatStyle { get { return _plat; } set { _plat = value; } }

        // Learn : la zone utile laisse la place du titre et du cadre.
        public override Rectangle DisplayRectangle
        {
            get
            {
                Size s = ClientSize;
                int haut = Math.Max(Font.Height, 13);
                Padding p = Padding;
                return new Rectangle(3 + p.Left, haut + p.Top, Math.Max(0, s.Width - 6 - p.Horizontal), Math.Max(0, s.Height - haut - 3 - p.Vertical));
            }
        }
    }

    // ── Panel : notre propre fenêtre, avec ou sans bord ──

    public class Panel : ScrollableControl
    {
        private BorderStyle _bord;

        public event EventHandler BorderStyleChanged;

        public Panel()
        {
            SetStyle(ControlStyles.Selectable, false);
            SetStyle(ControlStyles.SupportsTransparentBackColor, true);
        }

        protected override Size DefaultSize { get { return new Size(200, 100); } }

        internal override int StyleFenetre { get { return base.StyleFenetre | (_bord == BorderStyle.FixedSingle ? 0x00800000 : 0); } }
        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        public BorderStyle BorderStyle
        {
            get { return _bord; }
            set
            {
                if (_bord == value) return;
                _bord = value;
                if (IsHandleCreated) RecreateHandle();
                EventHandler h = BorderStyleChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public override string ToString() { return base.ToString() + ", BorderStyle: " + _bord; }
    }

    // ── PictureBox : notre fenêtre, l'image dessinée par Graphics ──

    public class PictureBox : Control, ISupportInitialize
    {
        void ISupportInitialize.BeginInit() { }
        void ISupportInitialize.EndInit() { }

        private Image _image, _imageErreur, _imageAttente;
        private PictureBoxSizeMode _mode;
        private BorderStyle _bord;

        public event EventHandler SizeModeChanged;

        public PictureBox()
        {
            SetStyle(ControlStyles.Opaque | ControlStyles.Selectable, false);
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.SupportsTransparentBackColor, true);
            TabStop = false;
        }

        protected override Size DefaultSize { get { return new Size(100, 50); } }

        internal override int StyleFenetre { get { return base.StyleFenetre | (_bord == BorderStyle.FixedSingle ? 0x00800000 : 0); } }
        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        public Image Image
        {
            get { return _image; }
            set
            {
                _image = value;
                if (_mode == PictureBoxSizeMode.AutoSize && value != null) Size = value.Size;
                Invalidate();
            }
        }

        public Image ErrorImage { get { return _imageErreur; } set { _imageErreur = value; } }
        public Image InitialImage { get { return _imageAttente; } set { _imageAttente = value; } }
        public string ImageLocation { get; set; }

        public void Load(string url)
        {
            ImageLocation = url;
            Image = Image.FromFile(url);
        }

        public PictureBoxSizeMode SizeMode
        {
            get { return _mode; }
            set
            {
                if (_mode == value) return;
                _mode = value;
                if (value == PictureBoxSizeMode.AutoSize && _image != null) Size = _image.Size;
                Invalidate();
                EventHandler h = SizeModeChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public BorderStyle BorderStyle
        {
            get { return _bord; }
            set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); }
        }

        // Learn « PictureBoxSizeMode » : où l'image se pose dans la zone cliente.
        private Rectangle ZoneImage(Rectangle client)
        {
            Size t = _image.Size;
            switch (_mode)
            {
                case PictureBoxSizeMode.StretchImage: return client;
                case PictureBoxSizeMode.CenterImage:
                    return new Rectangle(client.X + (client.Width - t.Width) / 2, client.Y + (client.Height - t.Height) / 2, t.Width, t.Height);
                case PictureBoxSizeMode.Zoom:
                    if (t.Width <= 0 || t.Height <= 0) return client;
                    float r = Math.Min((float)client.Width / t.Width, (float)client.Height / t.Height);
                    int l = (int)(t.Width * r), h = (int)(t.Height * r);
                    return new Rectangle(client.X + (client.Width - l) / 2, client.Y + (client.Height - h) / 2, l, h);
                default: return new Rectangle(client.Location, t);
            }
        }

        protected override void OnPaint(PaintEventArgs pe)
        {
            if (_image != null) pe.Graphics.DrawImage(_image, ZoneImage(ClientRectangle));
            base.OnPaint(pe);
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (_mode == PictureBoxSizeMode.Zoom || _mode == PictureBoxSizeMode.StretchImage || _mode == PictureBoxSizeMode.CenterImage) Invalidate();
        }
    }

    // ── LinkLabel : notre fenêtre, texte de lien dessiné ──

    public class LinkLabel : Label
    {
        public class Link
        {
            private int _debut, _longueur;
            private object _donnee;
            private bool _actif = true, _visite;
            private string _nom = "";
            internal LinkLabel _proprietaire;

            public Link() { }
            public Link(int start, int length) { _debut = start; _longueur = length; }
            public Link(int start, int length, object linkData) { _debut = start; _longueur = length; _donnee = linkData; }

            public int Start { get { return _debut; } set { _debut = value; } }
            public int Length { get { return _longueur; } set { _longueur = value; } }
            public object LinkData { get { return _donnee; } set { _donnee = value; } }
            public bool Enabled { get { return _actif; } set { _actif = value; } }
            public bool Visited { get { return _visite; } set { _visite = value; if (_proprietaire != null) _proprietaire.Invalidate(); } }
            public string Name { get { return _nom; } set { _nom = value ?? ""; } }
            public object Tag { get; set; }
            public string Description { get; set; }
        }

        public class LinkCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly LinkLabel _proprietaire;
            private readonly List<Link> _l = new List<Link>();

            public LinkCollection(LinkLabel owner) { _proprietaire = owner; }

            public virtual Link this[int index] { get { return _l[index]; } set { _l[index] = value; } }
            object IList.this[int index] { get { return _l[index]; } set { _l[index] = (Link)value; } }
            public int Count { get { return _l.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public bool LinksAdded { get; private set; }

            public Link Add(int start, int length) { Link l = new Link(start, length); Add(l); return l; }
            public Link Add(int start, int length, object linkData) { Link l = new Link(start, length, linkData); Add(l); return l; }
            public int Add(Link value) { value._proprietaire = _proprietaire; _l.Add(value); LinksAdded = true; _proprietaire.Invalidate(); return _l.Count - 1; }
            int IList.Add(object value) { return Add((Link)value); }
            public virtual void Clear() { _l.Clear(); _proprietaire.Invalidate(); }
            public bool Contains(Link link) { return _l.Contains(link); }
            public int IndexOf(Link link) { return _l.IndexOf(link); }
            public void Remove(Link value) { _l.Remove(value); _proprietaire.Invalidate(); }
            public void RemoveAt(int index) { _l.RemoveAt(index); _proprietaire.Invalidate(); }
            public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
            internal List<Link> Liste { get { return _l; } }
        }

        private readonly LinkCollection _liens;
        private Color _couleurLien = Color.FromArgb(0, 102, 204), _couleurVisite = Color.FromArgb(128, 0, 128), _couleurActif = Color.Red;
        private LinkBehavior _comportement;
        private bool _zoneAuto = true;

        public event LinkLabelLinkClickedEventHandler LinkClicked;

        public LinkLabel()
        {
            _liens = new LinkCollection(this);
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.StandardClick, true);
            Cursor = Cursors.Hand;
            TabStop = true;
        }

        // Notre propre classe : le texte et le soulignement sont dessinés ici.
        internal override string ClasseFenetre { get { return Natif.Classe; } }
        internal override int StyleFenetre { get { return base.StyleFenetre & ~0x80; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        public LinkCollection Links { get { return _liens; } }
        public Color LinkColor { get { return _couleurLien; } set { _couleurLien = value; Invalidate(); } }
        public Color VisitedLinkColor { get { return _couleurVisite; } set { _couleurVisite = value; Invalidate(); } }
        public Color ActiveLinkColor { get { return _couleurActif; } set { _couleurActif = value; } }
        public Color DisabledLinkColor { get; set; }
        public LinkBehavior LinkBehavior { get { return _comportement; } set { _comportement = value; Invalidate(); } }
        public bool LinkVisited
        {
            get { return _liens.Count > 0 && _liens[0].Visited; }
            set { if (_liens.Count == 0) _liens.Add(0, Text.Length); _liens[0].Visited = value; }
        }

        public LinkArea LinkArea
        {
            get { return _liens.Count == 0 ? new LinkArea(0, Text.Length) : new LinkArea(_liens[0].Start, _liens[0].Length); }
            set
            {
                _zoneAuto = false;
                _liens.Clear();
                _liens.Add(value.Start, value.Length);
            }
        }

        // Sans lien posé, tout le texte en est un (Learn).
        private Link[] LiensEffectifs()
        {
            if (_liens.Count > 0) return _liens.Liste.ToArray();
            if (!_zoneAuto) return new Link[0];
            Link l = new Link(0, Text.Length);
            l._proprietaire = this;
            _liens.Liste.Add(l);
            return new[] { l };
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            string t = Text ?? "";
            Link[] liens = LiensEffectifs();
            Color c = liens.Length > 0 && liens[0].Visited ? _couleurVisite : _couleurLien;
            if (!Enabled) c = SystemColors.GrayText;
            FontStyle style = Font.Style | (_comportement == LinkBehavior.NeverUnderline ? FontStyle.Regular : FontStyle.Underline);
            using (Font p = new Font(Font, style))
                TextRenderer.DrawText(e.Graphics, t, p, ClientRectangle, c, TextFormatFlags.Left | TextFormatFlags.Top | TextFormatFlags.WordBreak);
            base.OnPaint(e);
        }

        protected override void OnClick(EventArgs e)
        {
            base.OnClick(e);
            Link[] liens = LiensEffectifs();
            MouseEventArgs me = e as MouseEventArgs;
            if (liens.Length > 0 && liens[0].Enabled)
                OnLinkClicked(new LinkLabelLinkClickedEventArgs(liens[0], me != null ? me.Button : MouseButtons.Left));
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (e.KeyCode == Keys.Return || e.KeyCode == Keys.Space)
            {
                Link[] liens = LiensEffectifs();
                if (liens.Length > 0) OnLinkClicked(new LinkLabelLinkClickedEventArgs(liens[0], MouseButtons.Left));
                e.Handled = true;
            }
        }

        protected virtual void OnLinkClicked(LinkLabelLinkClickedEventArgs e)
        {
            LinkLabelLinkClickedEventHandler h = LinkClicked;
            if (h != null) h(this, e);
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            Size t = Natif.MesurerTexte(Font, Text, MaximumSize.Width);
            return new Size(t.Width + Padding.Horizontal, t.Height + Padding.Vertical);
        }
    }

    public struct LinkArea
    {
        private int _debut, _longueur;
        public LinkArea(int start, int length) { _debut = start; _longueur = length; }
        public int Start { get { return _debut; } set { _debut = value; } }
        public int Length { get { return _longueur; } set { _longueur = value; } }
        public bool IsEmpty { get { return _longueur == 0 && _debut == 0; } }
        public override bool Equals(object o) { return o is LinkArea && ((LinkArea)o)._debut == _debut && ((LinkArea)o)._longueur == _longueur; }
        public override int GetHashCode() { return _debut ^ (_longueur << 16); }
        public static bool operator ==(LinkArea a, LinkArea b) { return a.Equals(b); }
        public static bool operator !=(LinkArea a, LinkArea b) { return !a.Equals(b); }
    }

    public class LinkLabelLinkClickedEventArgs : EventArgs
    {
        private readonly LinkLabel.Link _lien;
        private readonly MouseButtons _bouton;
        public LinkLabelLinkClickedEventArgs(LinkLabel.Link link) : this(link, MouseButtons.Left) { }
        public LinkLabelLinkClickedEventArgs(LinkLabel.Link link, MouseButtons button) { _lien = link; _bouton = button; }
        public LinkLabel.Link Link { get { return _lien; } }
        public MouseButtons Button { get { return _bouton; } }
    }

    public delegate void LinkLabelLinkClickedEventHandler(object sender, LinkLabelLinkClickedEventArgs e);

    // RichTextBox.LinkClicked (Learn « LinkClickedEventArgs »).
    public class LinkClickedEventArgs : EventArgs
    {
        private readonly string _texte;
        public LinkClickedEventArgs(string linkText) { _texte = linkText; }
        public string LinkText { get { return _texte; } }
    }

    public delegate void LinkClickedEventHandler(object sender, LinkClickedEventArgs e);

    // ── Listes : ListControl, ComboBox (COMBOBOX), ListBox (LISTBOX) ──

    public abstract class ListControl : Control
    {
        private string _membreAffiche = "", _membreValeur = "";
        private object _source;

        public event EventHandler SelectedIndexChanged, SelectedValueChanged, DataSourceChanged, DisplayMemberChanged, ValueMemberChanged;

        public bool FormattingEnabled { get; set; }
        public string FormatString { get; set; }
        public string DisplayMember { get { return _membreAffiche; } set { _membreAffiche = value ?? ""; Raffraichir(); EventHandler h = DisplayMemberChanged; if (h != null) h(this, EventArgs.Empty); } }
        public string ValueMember { get { return _membreValeur; } set { _membreValeur = value ?? ""; EventHandler h = ValueMemberChanged; if (h != null) h(this, EventArgs.Empty); } }

        // Learn : une source de données remplit la liste.
        public object DataSource
        {
            get { return _source; }
            set
            {
                _source = value;
                RemplirDepuisSource();
                EventHandler h = DataSourceChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        internal virtual void RemplirDepuisSource() { }
        internal virtual void Raffraichir() { }

        public abstract int SelectedIndex { get; set; }

        public object SelectedValue
        {
            get
            {
                object o = ElementChoisi;
                return o == null ? null : LireMembre(o, _membreValeur);
            }
            set
            {
                for (int i = 0; i < NombreElements; i++)
                    if (Egaux(LireMembre(Element(i), _membreValeur), value)) { SelectedIndex = i; return; }
            }
        }

        private static bool Egaux(object a, object b) { return a == null ? b == null : a.Equals(b); }

        internal abstract int NombreElements { get; }
        internal abstract object Element(int index);
        internal object ElementChoisi { get { int i = SelectedIndex; return i >= 0 && i < NombreElements ? Element(i) : null; } }

        internal static object LireMembre(object o, string membre)
        {
            if (o == null || string.IsNullOrEmpty(membre)) return o;
            System.Reflection.PropertyInfo p = o.GetType().GetProperty(membre);
            return p != null ? p.GetValue(o, null) : o;
        }

        public string GetItemText(object item)
        {
            object v = LireMembre(item, _membreAffiche);
            return v == null ? "" : Convert.ToString(v);
        }

        protected virtual void OnSelectedIndexChanged(EventArgs e)
        {
            EventHandler h = SelectedIndexChanged; if (h != null) h(this, e);
            OnSelectedValueChanged(e);
        }

        protected virtual void OnSelectedValueChanged(EventArgs e) { EventHandler h = SelectedValueChanged; if (h != null) h(this, e); }
    }

    // Collection d'éléments partagée par ComboBox et ListBox : elle tient
    // les objets et pousse leur texte dans la liste native.
    internal sealed class ElementsNatifs
    {
        private readonly List<object> _l = new List<object>();
        private readonly ListControl _proprietaire;
        private readonly int _ajouter, _inserer, _supprimer, _vider;

        public ElementsNatifs(ListControl proprietaire, int ajouter, int inserer, int supprimer, int vider)
        {
            _proprietaire = proprietaire; _ajouter = ajouter; _inserer = inserer; _supprimer = supprimer; _vider = vider;
        }

        public List<object> Liste { get { return _l; } }

        private string Texte(object o) { return _proprietaire.GetItemText(o); }

        public int Ajouter(object o)
        {
            if (o == null) throw new ArgumentNullException("item");
            _l.Add(o);
            if (_proprietaire.IsHandleCreated) Natif.SendMessageTexte(_proprietaire.Handle, _inserer, new IntPtr(_l.Count - 1), Texte(o));
            return _l.Count - 1;
        }

        public void Inserer(int i, object o)
        {
            if (o == null) throw new ArgumentNullException("item");
            _l.Insert(i, o);
            if (_proprietaire.IsHandleCreated) Natif.SendMessageTexte(_proprietaire.Handle, _inserer, new IntPtr(i), Texte(o));
        }

        public void Retirer(int i)
        {
            _l.RemoveAt(i);
            if (_proprietaire.IsHandleCreated) Natif.Envoyer(_proprietaire.Handle, _supprimer, i, 0);
        }

        public void Remplacer(int i, object o)
        {
            _l[i] = o;
            if (!_proprietaire.IsHandleCreated) return;
            int choisi = _proprietaire.SelectedIndex;
            Natif.Envoyer(_proprietaire.Handle, _supprimer, i, 0);
            Natif.SendMessageTexte(_proprietaire.Handle, _inserer, new IntPtr(i), Texte(o));
            if (choisi == i) _proprietaire.SelectedIndex = i;
        }

        public void Vider()
        {
            _l.Clear();
            if (_proprietaire.IsHandleCreated) Natif.Envoyer(_proprietaire.Handle, _vider, 0, 0);
        }

        public void Pousser()
        {
            if (!_proprietaire.IsHandleCreated) return;
            IntPtr h = _proprietaire.Handle;
            Natif.Envoyer(h, _vider, 0, 0);
            for (int i = 0; i < _l.Count; i++) Natif.SendMessageTexte(h, _inserer, new IntPtr(i), Texte(_l[i]));
        }
    }

    public partial class ComboBox : ListControl
    {
        public class ObjectCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }

            internal readonly ElementsNatifs _e;
            public ObjectCollection(ComboBox owner) { _e = new ElementsNatifs(owner, 0x0143, 0x014A, 0x0144, 0x014B); }

            public virtual object this[int index] { get { return _e.Liste[index]; } set { _e.Remplacer(index, value); } }
            public int Count { get { return _e.Liste.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public int Add(object item) { return _e.Ajouter(item); }
            public void AddRange(object[] items) { foreach (object o in items) _e.Ajouter(o); }
            public void Clear() { _e.Vider(); }
            public bool Contains(object value) { return _e.Liste.Contains(value); }
            public int IndexOf(object value) { return _e.Liste.IndexOf(value); }
            public void Insert(int index, object item) { _e.Inserer(index, item); }
            public void Remove(object value) { int i = _e.Liste.IndexOf(value); if (i >= 0) _e.Retirer(i); }
            public void RemoveAt(int index) { _e.Retirer(index); }
            public void CopyTo(object[] destination, int arrayIndex) { _e.Liste.CopyTo(destination, arrayIndex); }
            public IEnumerator GetEnumerator() { return _e.Liste.GetEnumerator(); }
        }

        private readonly ObjectCollection _elements;
        private ComboBoxStyle _style = ComboBoxStyle.DropDown;
        private DrawMode _dessin;
        private int _index = -1, _hauteurListe = 106, _largeurListe = -1, _maxElements = 8, _hauteurElement = -1, _longueurMax;
        private bool _ecriture, _hauteurIntegrale = true, _trie;
        private FlatStyle _plat = FlatStyle.Standard;
        private AutoCompleteStringCollection _source = new AutoCompleteStringCollection();

        public event EventHandler SelectionChangeCommitted, TextUpdate, DropDown, DropDownClosed, DropDownStyleChanged;
        public event DrawItemEventHandler DrawItem;
        public event MeasureItemEventHandler MeasureItem;

        public ComboBox() { _elements = new ObjectCollection(this); }

        protected override Size DefaultSize { get { return new Size(121, 21); } }

        internal override string ClasseFenetre { get { return "COMBOBOX"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // CBS_SIMPLE 1, CBS_DROPDOWN 2, CBS_DROPDOWNLIST 3, CBS_OWNERDRAWFIXED
        // 0x10, CBS_OWNERDRAWVARIABLE 0x20, CBS_AUTOHSCROLL 0x40,
        // CBS_SORT 0x100, CBS_HASSTRINGS 0x200, CBS_NOINTEGRALHEIGHT 0x400 ; WS_VSCROLL.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre | 0x00200000 | 0x40 | 0x200;
                s |= _style == ComboBoxStyle.Simple ? 1 : _style == ComboBoxStyle.DropDownList ? 3 : 2;
                if (_dessin == DrawMode.OwnerDrawFixed) s |= 0x10; else if (_dessin == DrawMode.OwnerDrawVariable) s |= 0x20;
                if (!_hauteurIntegrale) s |= 0x400;
                return s;
            }
        }

        // La fenêtre COMBOBOX naît avec la hauteur de sa liste déroulée.
        internal override Rectangle BornesCreation
        {
            get
            {
                Rectangle r = base.BornesCreation;
                if (_style != ComboBoxStyle.Simple) r.Height += _hauteurListe;
                return r;
            }
        }

        public ObjectCollection Items { get { return _elements; } }
        internal override int NombreElements { get { return _elements.Count; } }
        internal override object Element(int index) { return _elements[index]; }

        internal override void Raffraichir() { _elements._e.Pousser(); if (_index >= 0) PoserIndex(_index); }

        internal override void RemplirDepuisSource()
        {
            IEnumerable src = DataSource as IEnumerable;
            _elements._e.Liste.Clear();
            if (src != null) foreach (object o in src) _elements._e.Liste.Add(o);
            _index = _elements.Count > 0 ? 0 : -1;
            Raffraichir();
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _elements._e.Pousser();
            if (_largeurListe > 0) Natif.Envoyer(Handle, 0x0160, _largeurListe, 0); // CB_SETDROPPEDWIDTH
            if (_hauteurElement > 0) Natif.Envoyer(Handle, 0x0153, 0, _hauteurElement); // CB_SETITEMHEIGHT
            if (_longueurMax > 0) Natif.Envoyer(Handle, 0x0141, _longueurMax, 0); // CB_LIMITTEXT
            if (_index >= 0) PoserIndex(_index);
            else if (_style != ComboBoxStyle.DropDownList && TexteCache.Length > 0) Natif.SetWindowTextW(Handle, TexteCache);
        }

        public ComboBoxStyle DropDownStyle
        {
            get { return _style; }
            set
            {
                if (_style == value) return;
                _style = value;
                if (IsHandleCreated) RecreateHandle();
                EventHandler h = DropDownStyleChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        public DrawMode DrawMode { get { return _dessin; } set { if (_dessin == value) return; _dessin = value; if (IsHandleCreated) RecreateHandle(); } }
        public FlatStyle FlatStyle { get { return _plat; } set { _plat = value; } }
        public bool IntegralHeight { get { return _hauteurIntegrale; } set { _hauteurIntegrale = value; } }
        public bool Sorted { get { return _trie; } set { _trie = value; if (value) { _elements._e.Liste.Sort((a, b) => string.Compare(GetItemText(a), GetItemText(b), StringComparison.CurrentCulture)); Raffraichir(); } } }
        public int MaxDropDownItems { get { return _maxElements; } set { if (value < 1 || value > 100) throw new ArgumentOutOfRangeException("MaxDropDownItems"); _maxElements = value; } }
        public int MaxLength { get { return _longueurMax; } set { _longueurMax = Math.Max(0, value); if (IsHandleCreated) Natif.Envoyer(Handle, 0x0141, _longueurMax, 0); } }

        public int DropDownHeight
        {
            get { return _hauteurListe; }
            set
            {
                if (value < 1) throw new ArgumentOutOfRangeException("DropDownHeight");
                _hauteurListe = value;
                if (IsHandleCreated && _style != ComboBoxStyle.Simple) Natif.SetWindowPos(Handle, IntPtr.Zero, 0, 0, Width, Height + value, Natif.SWP_NOMOVE | Natif.SWP_NOACTIVATE | 0x4);
            }
        }

        public int DropDownWidth
        {
            get { return _largeurListe > 0 ? _largeurListe : Width; }
            set
            {
                if (value < 1) throw new ArgumentOutOfRangeException("DropDownWidth");
                _largeurListe = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x0160, value, 0);
            }
        }

        public int ItemHeight
        {
            get { return _hauteurElement > 0 ? _hauteurElement : (IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x0154, 0, 0).ToInt64() : Font.Height + 2); }
            set { _hauteurElement = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x0153, 0, value); }
        }

        public bool DroppedDown
        {
            get { return IsHandleCreated && Natif.Envoyer(Handle, 0x0157, 0, 0) != IntPtr.Zero; } // CB_GETDROPPEDSTATE
            set { if (IsHandleCreated) Natif.Envoyer(Handle, 0x014F, value ? 1 : 0, 0); } // CB_SHOWDROPDOWN
        }

        public AutoCompleteMode AutoCompleteMode { get; set; }
        public AutoCompleteSource AutoCompleteSource { get; set; }
        public AutoCompleteStringCollection AutoCompleteCustomSource { get { return _source; } set { _source = value ?? new AutoCompleteStringCollection(); } }

        private void PoserIndex(int i)
        {
            if (!IsHandleCreated) return;
            _ecriture = true;
            try { Natif.Envoyer(Handle, 0x014E, i, 0); } // CB_SETCURSEL
            finally { _ecriture = false; }
            SynchroniserTexte();
        }

        public override int SelectedIndex
        {
            get
            {
                if (IsHandleCreated) _index = (int)Natif.Envoyer(Handle, 0x0147, 0, 0).ToInt64(); // CB_GETCURSEL
                return _index;
            }
            set
            {
                if (value < -1 || value >= _elements.Count) throw new ArgumentOutOfRangeException("SelectedIndex");
                if (value == SelectedIndex) return;
                _index = value;
                PoserIndex(value);
                if (!IsHandleCreated && value >= 0) base.Text = GetItemText(_elements[value]);
                OnSelectedIndexChanged(EventArgs.Empty);
                OnTextChanged(EventArgs.Empty);
            }
        }

        public object SelectedItem
        {
            get { int i = SelectedIndex; return i >= 0 && i < _elements.Count ? _elements[i] : null; }
            set { SelectedIndex = value == null ? -1 : _elements.IndexOf(value); }
        }

        public override string Text
        {
            get
            {
                if (IsHandleCreated) SynchroniserTexte();
                else if (_style == ComboBoxStyle.DropDownList && _index >= 0 && _index < _elements.Count) return GetItemText(_elements[_index]);
                return TexteCache;
            }
            set
            {
                string v = value ?? "";
                for (int i = 0; i < _elements.Count; i++)
                    if (string.Equals(GetItemText(_elements[i]), v, StringComparison.Ordinal)) { SelectedIndex = i; return; }
                if (_style == ComboBoxStyle.DropDownList) { if (v.Length == 0) SelectedIndex = -1; return; }
                _ecriture = true;
                try { base.Text = v; }
                finally { _ecriture = false; }
            }
        }

        public string SelectedText { get { return _style == ComboBoxStyle.DropDownList ? "" : Text; } set { if (_style != ComboBoxStyle.DropDownList) Text = value; } }

        public void BeginUpdate() { }
        public void EndUpdate() { }
        public void SelectAll() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x0142, 0, 0xFFFF0000L); } // CB_SETEDITSEL

        public int FindString(string s) { return FindString(s, -1); }

        public int FindString(string s, int startIndex)
        {
            if (s == null) return -1;
            for (int k = 1; k <= _elements.Count; k++)
            {
                int i = (startIndex + k) % _elements.Count;
                if (GetItemText(_elements[i]).StartsWith(s, StringComparison.CurrentCultureIgnoreCase)) return i;
            }
            return -1;
        }

        public int FindStringExact(string s) { return FindStringExact(s, -1, true); }
        public int FindStringExact(string s, int startIndex) { return FindStringExact(s, startIndex, true); }

        public int FindStringExact(string s, int startIndex, bool ignoreCase)
        {
            if (s == null || _elements.Count == 0) return -1;
            for (int k = 1; k <= _elements.Count; k++)
            {
                int i = (startIndex + k) % _elements.Count;
                if (string.Compare(GetItemText(_elements[i]), s, ignoreCase ? StringComparison.CurrentCultureIgnoreCase : StringComparison.CurrentCulture) == 0) return i;
            }
            return -1;
        }

        public int GetItemHeight(int index) { return ItemHeight; }

        // CBN_SELCHANGE 1, CBN_EDITCHANGE 5, CBN_DROPDOWN 7, CBN_CLOSEUP 8,
        // CBN_EDITUPDATE 6, CBN_SELENDOK 9.
        internal override void CommandeRecue(int notification)
        {
            switch (notification)
            {
                case 1:
                    if (_ecriture) break;
                    _index = (int)Natif.Envoyer(Handle, 0x0147, 0, 0).ToInt64();
                    SynchroniserTexte();
                    OnSelectionChangeCommitted(EventArgs.Empty);
                    OnSelectedIndexChanged(EventArgs.Empty);
                    OnTextChanged(EventArgs.Empty);
                    break;
                case 5:
                    if (_ecriture) break;
                    SynchroniserTexte();
                    OnTextChanged(EventArgs.Empty);
                    break;
                case 6: OnTextUpdate(EventArgs.Empty); break;
                case 7: OnDropDown(EventArgs.Empty); break;
                case 8: OnDropDownClosed(EventArgs.Empty); break;
            }
        }

        internal override void DessinElementRecu(ref Message m)
        {
            ElementsDessines.Dessiner(m.LParam, Font, ForeColor, BackColor, OnDrawItem);
            m.Result = new IntPtr(1);
        }

        internal override void MesureElementRecue(ref Message m)
        {
            ElementsDessines.Mesurer(m.LParam, Handle, OnMeasureItem);
            m.Result = new IntPtr(1);
        }

        protected virtual void OnDrawItem(DrawItemEventArgs e) { DrawItemEventHandler h = DrawItem; if (h != null) h(this, e); }
        protected virtual void OnMeasureItem(MeasureItemEventArgs e) { MeasureItemEventHandler h = MeasureItem; if (h != null) h(this, e); }
        protected virtual void OnSelectionChangeCommitted(EventArgs e) { EventHandler h = SelectionChangeCommitted; if (h != null) h(this, e); }
        protected virtual void OnTextUpdate(EventArgs e) { EventHandler h = TextUpdate; if (h != null) h(this, e); }
        protected virtual void OnDropDown(EventArgs e) { EventHandler h = DropDown; if (h != null) h(this, e); }
        protected virtual void OnDropDownClosed(EventArgs e) { EventHandler h = DropDownClosed; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", Items.Count: " + _elements.Count; }
    }

    public class ListBox : ListControl
    {
        public class ObjectCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }

            internal readonly ElementsNatifs _e;
            public ObjectCollection(ListBox owner) { _e = new ElementsNatifs(owner, 0x0180, 0x0181, 0x0182, 0x0184); }

            public virtual object this[int index] { get { return _e.Liste[index]; } set { _e.Remplacer(index, value); } }
            public int Count { get { return _e.Liste.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public int Add(object item) { return _e.Ajouter(item); }
            public void AddRange(object[] items) { foreach (object o in items) _e.Ajouter(o); }
            public void Clear() { _e.Vider(); }
            public bool Contains(object value) { return _e.Liste.Contains(value); }
            public int IndexOf(object value) { return _e.Liste.IndexOf(value); }
            public void Insert(int index, object item) { _e.Inserer(index, item); }
            public void Remove(object value) { int i = _e.Liste.IndexOf(value); if (i >= 0) _e.Retirer(i); }
            public void RemoveAt(int index) { _e.Retirer(index); }
            public void CopyTo(object[] destination, int arrayIndex) { _e.Liste.CopyTo(destination, arrayIndex); }
            public IEnumerator GetEnumerator() { return _e.Liste.GetEnumerator(); }
        }

        private readonly ObjectCollection _elements;
        private SelectionMode _mode = SelectionMode.One;
        private DrawMode _dessin;
        private int _index = -1, _hauteurElement = 13;
        private bool _ecriture, _hauteurIntegrale = true, _trie, _barreToujours;
        private BorderStyle _bord = BorderStyle.Fixed3D;

        public event DrawItemEventHandler DrawItem;
        public event MeasureItemEventHandler MeasureItem;

        public ListBox() { _elements = new ObjectCollection(this); }

        protected override Size DefaultSize { get { return new Size(120, 96); } }

        internal override string ClasseFenetre { get { return "LISTBOX"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // LBS_NOTIFY 1, LBS_MULTIPLESEL 8, LBS_OWNERDRAWFIXED 0x10,
        // LBS_OWNERDRAWVARIABLE 0x20, LBS_HASSTRINGS 0x40,
        // LBS_NOINTEGRALHEIGHT 0x100, LBS_EXTENDEDSEL 0x800,
        // LBS_DISABLENOSCROLL 0x1000, LBS_NOSEL 0x4000 ; WS_VSCROLL.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre | 0x00200000 | 1 | 0x40;
                if (_mode == SelectionMode.MultiSimple) s |= 8;
                else if (_mode == SelectionMode.MultiExtended) s |= 0x800;
                else if (_mode == SelectionMode.None) s |= 0x4000;
                if (_dessin == DrawMode.OwnerDrawFixed) s |= 0x10; else if (_dessin == DrawMode.OwnerDrawVariable) s |= 0x20;
                if (!_hauteurIntegrale) s |= 0x100;
                if (_barreToujours) s |= 0x1000;
                if (_bord == BorderStyle.FixedSingle) s |= 0x00800000;
                return s;
            }
        }

        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        public ObjectCollection Items { get { return _elements; } }
        internal override int NombreElements { get { return _elements.Count; } }
        internal override object Element(int index) { return _elements[index]; }
        internal override void Raffraichir() { _elements._e.Pousser(); if (_index >= 0) PoserIndex(_index); }

        internal override void RemplirDepuisSource()
        {
            IEnumerable src = DataSource as IEnumerable;
            _elements._e.Liste.Clear();
            if (src != null) foreach (object o in src) _elements._e.Liste.Add(o);
            _index = _elements.Count > 0 ? 0 : -1;
            Raffraichir();
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _elements._e.Pousser();
            if (_dessin != DrawMode.Normal) Natif.Envoyer(Handle, 0x01A0, 0, _hauteurElement); // LB_SETITEMHEIGHT
            if (_index >= 0) PoserIndex(_index);
        }

        public SelectionMode SelectionMode { get { return _mode; } set { if (_mode == value) return; _mode = value; if (IsHandleCreated) RecreateHandle(); } }
        public DrawMode DrawMode { get { return _dessin; } set { if (_dessin == value) return; _dessin = value; if (IsHandleCreated) RecreateHandle(); } }
        public bool IntegralHeight { get { return _hauteurIntegrale; } set { _hauteurIntegrale = value; } }
        public bool ScrollAlwaysVisible { get { return _barreToujours; } set { _barreToujours = value; if (IsHandleCreated) RecreateHandle(); } }
        public BorderStyle BorderStyle { get { return _bord; } set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); } }
        public bool Sorted { get { return _trie; } set { _trie = value; if (value) { _elements._e.Liste.Sort((a, b) => string.Compare(GetItemText(a), GetItemText(b), StringComparison.CurrentCulture)); Raffraichir(); } } }
        public bool HorizontalScrollbar { get; set; }
        public bool MultiColumn { get; set; }

        public virtual int ItemHeight
        {
            get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x01A1, 0, 0).ToInt64() : _hauteurElement; }
            set { _hauteurElement = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x01A0, 0, value); }
        }

        public int TopIndex
        {
            get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x018E, 0, 0).ToInt64() : 0; }
            set { if (IsHandleCreated) Natif.Envoyer(Handle, 0x0197, value, 0); }
        }

        private bool Multiple { get { return _mode == SelectionMode.MultiSimple || _mode == SelectionMode.MultiExtended; } }

        private void PoserIndex(int i)
        {
            if (!IsHandleCreated) return;
            _ecriture = true;
            try
            {
                if (Multiple)
                {
                    Natif.Envoyer(Handle, 0x0185, 0, -1); // LB_SETSEL faux pour tous
                    if (i >= 0) Natif.Envoyer(Handle, 0x0185, 1, i);
                }
                else Natif.Envoyer(Handle, 0x0186, i, 0); // LB_SETCURSEL
            }
            finally { _ecriture = false; }
        }

        public override int SelectedIndex
        {
            get
            {
                if (!IsHandleCreated) return _index;
                if (Multiple)
                {
                    for (int i = 0; i < _elements.Count; i++) if (GetSelected(i)) return i;
                    return -1;
                }
                return (int)Natif.Envoyer(Handle, 0x0188, 0, 0).ToInt64(); // LB_GETCURSEL
            }
            set
            {
                if (value < -1 || value >= _elements.Count) throw new ArgumentOutOfRangeException("SelectedIndex");
                if (_mode == SelectionMode.None) throw new ArgumentException("Cannot call this method if SelectionMode is SelectionMode.None.");
                if (value == SelectedIndex) return;
                _index = value;
                PoserIndex(value);
                OnSelectedIndexChanged(EventArgs.Empty);
            }
        }

        public object SelectedItem
        {
            get { int i = SelectedIndex; return i >= 0 && i < _elements.Count ? _elements[i] : null; }
            set { SelectedIndex = value == null ? -1 : _elements.IndexOf(value); }
        }

        public bool GetSelected(int index)
        {
            if (index < 0 || index >= _elements.Count) throw new ArgumentOutOfRangeException("index");
            if (!IsHandleCreated) return index == _index;
            return Natif.Envoyer(Handle, 0x0187, index, 0).ToInt64() > 0; // LB_GETSEL
        }

        public void SetSelected(int index, bool value)
        {
            if (index < 0 || index >= _elements.Count) throw new ArgumentOutOfRangeException("index");
            if (!Multiple) { SelectedIndex = value ? index : -1; return; }
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x0185, value ? 1 : 0, index);
            OnSelectedIndexChanged(EventArgs.Empty);
        }

        public void ClearSelected()
        {
            if (Multiple) { if (IsHandleCreated) Natif.Envoyer(Handle, 0x0185, 0, -1); OnSelectedIndexChanged(EventArgs.Empty); }
            else SelectedIndex = -1;
        }

        // Liste des positions choisies (lecture seule).
        public int[] SelectedIndicesArray
        {
            get
            {
                List<int> l = new List<int>();
                for (int i = 0; i < _elements.Count; i++) if (GetSelected(i)) l.Add(i);
                return l.ToArray();
            }
        }

        public int IndexFromPoint(Point p) { return IndexFromPoint(p.X, p.Y); }

        public int IndexFromPoint(int x, int y)
        {
            if (!IsHandleCreated) return -1;
            long r = Natif.Envoyer(Handle, 0x01A9, 0, (y << 16) | (x & 0xFFFF)).ToInt64(); // LB_ITEMFROMPOINT
            return (r >> 16) != 0 ? -1 : (int)(r & 0xFFFF);
        }

        public Rectangle GetItemRectangle(int index)
        {
            if (!IsHandleCreated) return Rectangle.Empty;
            IntPtr p = Marshal.AllocHGlobal(16);
            try { Natif.SendMessageW(Handle, 0x0198, new IntPtr(index), p); return Natif.LireRect(p, 0); } // LB_GETITEMRECT
            finally { Marshal.FreeHGlobal(p); }
        }

        public int FindString(string s) { for (int i = 0; i < _elements.Count; i++) if (GetItemText(_elements[i]).StartsWith(s ?? "", StringComparison.CurrentCultureIgnoreCase)) return i; return -1; }
        public int FindStringExact(string s) { for (int i = 0; i < _elements.Count; i++) if (string.Compare(GetItemText(_elements[i]), s, StringComparison.CurrentCultureIgnoreCase) == 0) return i; return -1; }

        public void BeginUpdate() { }
        public void EndUpdate() { }

        // LBN_SELCHANGE 1, LBN_DBLCLK 2.
        internal override void CommandeRecue(int notification)
        {
            if (notification == 1 && !_ecriture)
            {
                _index = SelectedIndex;
                OnSelectedIndexChanged(EventArgs.Empty);
            }
            else if (notification == 2) OnDoubleClick(EventArgs.Empty);
        }

        internal override void DessinElementRecu(ref Message m)
        {
            ElementsDessines.Dessiner(m.LParam, Font, ForeColor, BackColor, OnDrawItem);
            m.Result = new IntPtr(1);
        }

        internal override void MesureElementRecue(ref Message m)
        {
            ElementsDessines.Mesurer(m.LParam, Handle, OnMeasureItem);
            m.Result = new IntPtr(1);
        }

        protected virtual void OnDrawItem(DrawItemEventArgs e) { DrawItemEventHandler h = DrawItem; if (h != null) h(this, e); }
        protected virtual void OnMeasureItem(MeasureItemEventArgs e) { MeasureItemEventHandler h = MeasureItem; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", Items.Count: " + _elements.Count; }
    }

    // ── NumericUpDown : un EDIT et un msctls_updown32 dans notre conteneur ──

    public abstract class UpDownBase : ContainerControl
    {
        internal readonly TextBox _champ;
        internal IntPtr _fleches;
        private HorizontalAlignment _alignement;
        private BorderStyle _bord = BorderStyle.Fixed3D;
        private LeftRightAlignment _alignFleches = LeftRightAlignment.Right;
        private bool _lectureSeule, _interceptionFleches = true;
        internal bool _changeParCode;

        protected UpDownBase()
        {
            _champ = new TextBox();
            _champ.BorderStyle = BorderStyle.None;
            _champ.TextChanged += delegate (object s, EventArgs e) { if (!_changeParCode) { UserEdit = true; OnTextBoxTextChanged(s, e); } };
            _champ.KeyDown += delegate (object s, KeyEventArgs e) { OnTextBoxKeyDown(s, e); };
            _champ.LostFocus += delegate (object s, EventArgs e) { OnTextBoxLostFocus(s, e); };
            Controls.Add(_champ);
        }

        protected override Size DefaultSize { get { return new Size(120, 20); } }

        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }
        internal override int StyleFenetre { get { return base.StyleFenetre | (_bord == BorderStyle.FixedSingle ? 0x00800000 : 0); } }

        protected bool UserEdit { get; set; }
        protected bool ChangingText { get { return _changeParCode; } set { _changeParCode = value; } }

        public override string Text
        {
            get { return _champ.Text; }
            set
            {
                _changeParCode = true;
                try { _champ.Text = value; }
                finally { _changeParCode = false; }
                UserEdit = false;
                OnChanged(this, EventArgs.Empty);
            }
        }

        public HorizontalAlignment TextAlign { get { return _alignement; } set { _alignement = value; _champ.TextAlign = value; } }
        public LeftRightAlignment UpDownAlign { get { return _alignFleches; } set { _alignFleches = value; Placer(); } }
        public bool ReadOnly { get { return _lectureSeule; } set { _lectureSeule = value; _champ.ReadOnly = value; } }
        public bool InterceptArrowKeys { get { return _interceptionFleches; } set { _interceptionFleches = value; } }
        public BorderStyle BorderStyle { get { return _bord; } set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); } }

        public abstract void UpButton();
        public abstract void DownButton();
        protected abstract void UpdateEditText();
        protected virtual void ValidateEditText() { }

        public void Select(int start, int length) { _champ.Select(start, length); }

        protected virtual void OnChanged(object source, EventArgs e) { }
        protected virtual void OnTextBoxTextChanged(object source, EventArgs e) { OnTextChanged(e); }

        protected virtual void OnTextBoxKeyDown(object source, KeyEventArgs e)
        {
            OnKeyDown(e);
            if (!_interceptionFleches || e.Handled) return;
            if (e.KeyCode == Keys.Up) { UpButton(); e.Handled = true; }
            else if (e.KeyCode == Keys.Down) { DownButton(); e.Handled = true; }
            else if (e.KeyCode == Keys.Return) { ValidateEditText(); }
        }

        protected virtual void OnTextBoxLostFocus(object source, EventArgs e) { if (UserEdit) ValidateEditText(); }

        // UDS_ALIGNRIGHT 4 / UDS_ALIGNLEFT 8 non employés : on place les
        // flèches nous-mêmes. UDS_ARROWKEYS 0x20, WS_CHILD | WS_VISIBLE.
        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _fleches = Natif.CreateWindowExW(0, "msctls_updown32", "", 0x40000000 | 0x10000000 | 0x20,
                0, 0, 16, Height, Handle, new IntPtr(1), Natif.GetModuleHandleW(null), IntPtr.Zero);
            if (_fleches != IntPtr.Zero) Natif.Envoyer(_fleches, 0x046F, 0, 2); // UDM_SETRANGE32 0..2
            Placer();
        }

        protected override void OnLayout(LayoutEventArgs e) { base.OnLayout(e); Placer(); }
        protected override void OnResize(EventArgs e) { base.OnResize(e); Placer(); }

        private void Placer()
        {
            Size s = ClientSize;
            int l = Math.Min(16, s.Width);
            int xFleches = _alignFleches == LeftRightAlignment.Right ? s.Width - l : 0;
            int hChamp = _champ.PreferredHeight();
            _champ.SetBounds(_alignFleches == LeftRightAlignment.Right ? 1 : l + 1, Math.Max(0, (s.Height - hChamp) / 2), Math.Max(0, s.Width - l - 2), hChamp);
            if (_fleches != IntPtr.Zero) Natif.SetWindowPos(_fleches, IntPtr.Zero, xFleches, 0, l, s.Height, Natif.SWP_NOACTIVATE | 0x4);
        }

        // UDN_DELTAPOS (-722) : NMUPDOWN = NMHDR (24 octets), iPos, iDelta.
        // On fait le pas nous-mêmes et on refuse celui du contrôle natif.
        protected override void WndProc(ref Message m)
        {
            if (m.Msg == 0x004E && _fleches != IntPtr.Zero && Marshal.ReadIntPtr(m.LParam, 0) == _fleches)
            {
                if (Marshal.ReadInt32(m.LParam, 16) == -722)
                {
                    int delta = Marshal.ReadInt32(m.LParam, 28);
                    if (!_lectureSeule || true)
                    {
                        if (UserEdit) ValidateEditText();
                        if (delta > 0) UpButton(); else if (delta < 0) DownButton();
                    }
                    m.Result = new IntPtr(1);
                    return;
                }
            }
            base.WndProc(ref m);
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            if (e.Delta > 0) UpButton(); else if (e.Delta < 0) DownButton();
        }
    }

    public partial class TextBoxBase
    {
        // Hauteur d'une ligne de texte avec ses marges.
        internal int PreferredHeight() { return Font.Height + (BorderStyle == BorderStyle.None ? 0 : 6); }
    }

    public class NumericUpDown : UpDownBase, ISupportInitialize
    {

        private decimal _valeur, _min, _max = 100, _pas = 1;
        private int _decimales;
        private bool _milliers, _hexa, _initialisation;

        public event EventHandler ValueChanged;

        public NumericUpDown() { MettreAJourTexte(); }

        public decimal Value
        {
            get { if (UserEdit) ValidateEditText(); return _valeur; }
            set
            {
                if (!_initialisation && (value < _min || value > _max))
                    throw new ArgumentOutOfRangeException("Value", "Value of '" + value + "' is not valid for 'Value'. 'Value' should be between 'Minimum' and 'Maximum'.");
                PoserValeur(value);
            }
        }

        private void PoserValeur(decimal v)
        {
            bool change = v != _valeur;
            _valeur = v;
            UserEdit = false;
            MettreAJourTexte();
            if (change) OnValueChanged(EventArgs.Empty);
        }

        public decimal Minimum
        {
            get { return _min; }
            set { _min = value; if (_initialisation) return; if (_max < value) _max = value; if (_valeur < value) PoserValeur(value); }
        }

        public decimal Maximum
        {
            get { return _max; }
            set { _max = value; if (_initialisation) return; if (_min > value) _min = value; if (_valeur > value) PoserValeur(value); }
        }

        public decimal Increment
        {
            get { return _pas; }
            set { if (value < 0) throw new ArgumentOutOfRangeException("Increment"); _pas = value; }
        }

        public int DecimalPlaces { get { return _decimales; } set { if (value < 0 || value > 99) throw new ArgumentOutOfRangeException("DecimalPlaces"); _decimales = value; MettreAJourTexte(); } }
        public bool ThousandsSeparator { get { return _milliers; } set { _milliers = value; MettreAJourTexte(); } }
        public bool Hexadecimal { get { return _hexa; } set { _hexa = value; MettreAJourTexte(); } }

        // Entre BeginInit et EndInit, les bornes ne sont pas vérifiées : le
        // code du concepteur peut poser Value avant Minimum et Maximum.
        public void BeginInit() { _initialisation = true; }
        public void EndInit() { _initialisation = false; PoserValeur(decimal.Max(_min, decimal.Min(_max, _valeur))); }

        public override void UpButton()
        {
            decimal v = _valeur + _pas;
            PoserValeur(v > _max ? _max : v);
        }

        public override void DownButton()
        {
            decimal v = _valeur - _pas;
            PoserValeur(v < _min ? _min : v);
        }

        protected override void UpdateEditText() { MettreAJourTexte(); }

        private void MettreAJourTexte()
        {
            if (_initialisation) return;
            string t = _hexa ? ((long)_valeur).ToString("X") : _valeur.ToString((_milliers ? "N" : "F") + _decimales);
            ChangingText = true;
            try { _champ.Text = t; }
            finally { ChangingText = false; }
        }

        protected override void ValidateEditText()
        {
            string t = _champ.Text.Trim();
            decimal v;
            bool ok = _hexa
                ? TryHexa(t, out v)
                : decimal.TryParse(t, out v);
            if (ok) PoserValeur(decimal.Max(_min, decimal.Min(_max, v)));
            else MettreAJourTexte();
            UserEdit = false;
        }

        private static bool TryHexa(string t, out decimal v)
        {
            long l;
            bool ok = long.TryParse(t, System.Globalization.NumberStyles.HexNumber, null, out l);
            v = l;
            return ok;
        }

        protected virtual void OnValueChanged(EventArgs e) { EventHandler h = ValueChanged; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", Minimum = " + _min + ", Maximum = " + _max; }
    }

    // ── TrackBar : msctls_trackbar32 ──

    public class TrackBar : Control, ISupportInitialize
    {
        public void BeginInit() { }
        public void EndInit() { }

        private int _min, _max = 10, _valeur, _petitPas = 1, _grandPas = 5, _frequence = 1;
        private Orientation _orientation = Orientation.Horizontal;
        private TickStyle _graduations = TickStyle.BottomRight;
        private bool _rtl;

        public event EventHandler Scroll, ValueChanged;

        public TrackBar() { }

        protected override Size DefaultSize { get { return new Size(104, 45); } }

        internal override string ClasseFenetre { get { return "msctls_trackbar32"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // TBS_AUTOTICKS 1, TBS_VERT 2, TBS_TOP/LEFT 4, TBS_BOTH 8, TBS_NOTICKS 0x10.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre | 1;
                if (_orientation == Orientation.Vertical) s |= 2;
                if (_graduations == TickStyle.None) s |= 0x10;
                else if (_graduations == TickStyle.TopLeft) s |= 4;
                else if (_graduations == TickStyle.Both) s |= 8;
                return s;
            }
        }

        protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); Pousser(); }

        private void Pousser()
        {
            if (!IsHandleCreated) return;
            Natif.Envoyer(Handle, 0x0407, 0, _min);  // TBM_SETRANGEMIN
            Natif.Envoyer(Handle, 0x0408, 1, _max);  // TBM_SETRANGEMAX
            Natif.Envoyer(Handle, 0x0417, 0, _petitPas); // TBM_SETLINESIZE
            Natif.Envoyer(Handle, 0x0415, 0, _grandPas); // TBM_SETPAGESIZE
            Natif.Envoyer(Handle, 0x0414, _frequence, 0); // TBM_SETTICFREQ
            Natif.Envoyer(Handle, 0x0405, 1, _valeur); // TBM_SETPOS
        }

        public int Minimum { get { return _min; } set { _min = value; if (_max < value) _max = value; if (_valeur < value) _valeur = value; Pousser(); } }
        public int Maximum { get { return _max; } set { _max = value; if (_min > value) _min = value; if (_valeur > value) _valeur = value; Pousser(); } }
        public int SmallChange { get { return _petitPas; } set { _petitPas = value; Pousser(); } }
        public int LargeChange { get { return _grandPas; } set { _grandPas = value; Pousser(); } }
        public int TickFrequency { get { return _frequence; } set { _frequence = value; Pousser(); } }
        public virtual bool RightToLeftLayout { get { return _rtl; } set { _rtl = value; } }
        public bool AutoSize2 { get; set; }

        public Orientation Orientation
        {
            get { return _orientation; }
            set
            {
                if (_orientation == value) return;
                _orientation = value;
                SetBounds(Left, Top, Height, Width);
                if (IsHandleCreated) RecreateHandle();
            }
        }

        public TickStyle TickStyle { get { return _graduations; } set { _graduations = value; if (IsHandleCreated) RecreateHandle(); } }

        public int Value
        {
            get
            {
                if (IsHandleCreated) _valeur = (int)Natif.Envoyer(Handle, 0x0400, 0, 0).ToInt64(); // TBM_GETPOS
                return _valeur;
            }
            set
            {
                if (value < _min || value > _max) throw new ArgumentOutOfRangeException("Value");
                if (value == Value) return;
                _valeur = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x0405, 1, value);
                OnValueChanged(EventArgs.Empty);
            }
        }

        public void SetRange(int minValue, int maxValue) { _min = minValue; _max = Math.Max(minValue, maxValue); _valeur = Math.Max(_min, Math.Min(_max, _valeur)); Pousser(); }

        internal override void DefilementRecu(ref Message m)
        {
            int avant = _valeur;
            int v = Value;
            OnScroll(EventArgs.Empty);
            if (v != avant) OnValueChanged(EventArgs.Empty);
        }

        protected virtual void OnScroll(EventArgs e) { EventHandler h = Scroll; if (h != null) h(this, e); }
        protected virtual void OnValueChanged(EventArgs e) { EventHandler h = ValueChanged; if (h != null) h(this, e); }

        public override string ToString() { return base.ToString() + ", Minimum: " + _min + ", Maximum: " + _max + ", Value: " + _valeur; }
    }

    // ── SplitContainer : deux panneaux et une barre qu'on tire ──

    public sealed class SplitterPanel : Panel
    {
        private readonly SplitContainer _proprietaire;
        public SplitterPanel(SplitContainer owner) { _proprietaire = owner; }
        public new bool Visible { get { return base.Visible; } set { base.Visible = value; } }
    }

    public class SplitterEventArgs : EventArgs
    {
        private readonly int _x, _y;
        private int _sx, _sy;
        public SplitterEventArgs(int x, int y, int splitX, int splitY) { _x = x; _y = y; _sx = splitX; _sy = splitY; }
        public int X { get { return _x; } }
        public int Y { get { return _y; } }
        public int SplitX { get { return _sx; } set { _sx = value; } }
        public int SplitY { get { return _sy; } set { _sy = value; } }
    }

    public delegate void SplitterEventHandler(object sender, SplitterEventArgs e);
    public delegate void SplitterCancelEventHandler(object sender, SplitterCancelEventArgs e);

    public class SplitterCancelEventArgs : CancelEventArgs
    {
        private readonly int _mx, _my;
        private int _sx, _sy;
        public SplitterCancelEventArgs(int mouseCursorX, int mouseCursorY, int splitX, int splitY) { _mx = mouseCursorX; _my = mouseCursorY; _sx = splitX; _sy = splitY; }
        public int MouseCursorX { get { return _mx; } }
        public int MouseCursorY { get { return _my; } }
        public int SplitX { get { return _sx; } set { _sx = value; } }
        public int SplitY { get { return _sy; } set { _sy = value; } }
    }

    public class SplitContainer : ContainerControl, ISupportInitialize
    {
        public void BeginInit() { }
        public void EndInit() { }

        private readonly SplitterPanel _p1, _p2;
        private Orientation _orientation = Orientation.Vertical;
        private int _distance = 50, _largeurBarre = 4, _min1 = 25, _min2 = 25, _pas = 1;
        private bool _fixe, _replie1, _replie2, _tire;
        private FixedPanel _panneauFixe;
        private int _origine, _distanceDepart;
        private BorderStyle _bord;

        public event SplitterEventHandler SplitterMoved, SplitterMoving;

        public SplitContainer()
        {
            _p1 = new SplitterPanel(this);
            _p2 = new SplitterPanel(this);
            Controls.Add(_p1);
            Controls.Add(_p2);
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
            Placer();
        }

        protected override Size DefaultSize { get { return new Size(150, 100); } }

        internal override int StyleFenetre { get { return base.StyleFenetre | (_bord == BorderStyle.FixedSingle ? 0x00800000 : 0); } }
        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        public SplitterPanel Panel1 { get { return _p1; } }
        public SplitterPanel Panel2 { get { return _p2; } }

        public BorderStyle BorderStyle { get { return _bord; } set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); } }

        public Orientation Orientation
        {
            get { return _orientation; }
            set { if (_orientation == value) return; _orientation = value; Placer(); Invalidate(); }
        }

        private int Etendue { get { Size s = ClientSize; return _orientation == Orientation.Vertical ? s.Width : s.Height; } }

        public int SplitterDistance
        {
            get { return _distance; }
            set
            {
                if (value < 0) throw new ArgumentOutOfRangeException("SplitterDistance");
                int max = Etendue - _largeurBarre - _min2;
                int v = Math.Max(_min1, value);
                if (max >= _min1) v = Math.Min(v, max);
                if (v == _distance) return;
                _distance = v;
                Placer();
                OnSplitterMoved(new SplitterEventArgs(0, 0, _orientation == Orientation.Vertical ? v : 0, _orientation == Orientation.Horizontal ? v : 0));
            }
        }

        public int SplitterWidth { get { return _largeurBarre; } set { if (value < 1) throw new ArgumentOutOfRangeException("SplitterWidth"); _largeurBarre = value; Placer(); } }
        public int SplitterIncrement { get { return _pas; } set { _pas = Math.Max(1, value); } }
        public int Panel1MinSize { get { return _min1; } set { if (value < 0) throw new ArgumentOutOfRangeException("Panel1MinSize"); _min1 = value; } }
        public int Panel2MinSize { get { return _min2; } set { if (value < 0) throw new ArgumentOutOfRangeException("Panel2MinSize"); _min2 = value; } }
        public bool IsSplitterFixed { get { return _fixe; } set { _fixe = value; } }
        public FixedPanel FixedPanel { get { return _panneauFixe; } set { _panneauFixe = value; } }

        public Rectangle SplitterRectangle
        {
            get
            {
                Size s = ClientSize;
                return _orientation == Orientation.Vertical
                    ? new Rectangle(_distance, 0, _largeurBarre, s.Height)
                    : new Rectangle(0, _distance, s.Width, _largeurBarre);
            }
        }

        public bool Panel1Collapsed
        {
            get { return _replie1; }
            set { if (_replie1 == value) return; _replie1 = value; if (value) _replie2 = false; Placer(); }
        }

        public bool Panel2Collapsed
        {
            get { return _replie2; }
            set { if (_replie2 == value) return; _replie2 = value; if (value) _replie1 = false; Placer(); }
        }

        private Size _tailleAvant;

        protected override void OnResize(EventArgs e)
        {
            // Learn « FixedPanel » : le panneau fixe garde sa taille.
            Size s = ClientSize;
            if (_panneauFixe == FixedPanel.Panel2 && _tailleAvant.Width > 0)
            {
                int avant = _orientation == Orientation.Vertical ? _tailleAvant.Width : _tailleAvant.Height;
                int maintenant = _orientation == Orientation.Vertical ? s.Width : s.Height;
                _distance = Math.Max(_min1, _distance + (maintenant - avant));
            }
            _tailleAvant = s;
            Placer();
            base.OnResize(e);
        }

        private void Placer()
        {
            Size s = ClientSize;
            if (s.Width <= 0 && s.Height <= 0) return;
            _p1.Visible = !_replie2 || !_replie1;
            if (_replie1) { _p1.Visible = false; _p2.Visible = true; _p2.SetBounds(0, 0, s.Width, s.Height); return; }
            if (_replie2) { _p2.Visible = false; _p1.Visible = true; _p1.SetBounds(0, 0, s.Width, s.Height); return; }
            _p1.Visible = true; _p2.Visible = true;
            if (_orientation == Orientation.Vertical)
            {
                _p1.SetBounds(0, 0, _distance, s.Height);
                _p2.SetBounds(_distance + _largeurBarre, 0, Math.Max(0, s.Width - _distance - _largeurBarre), s.Height);
            }
            else
            {
                _p1.SetBounds(0, 0, s.Width, _distance);
                _p2.SetBounds(0, _distance + _largeurBarre, s.Width, Math.Max(0, s.Height - _distance - _largeurBarre));
            }
        }

        protected override void OnLayout(LayoutEventArgs e) { Placer(); }

        private bool SurBarre(int x, int y) { return !_fixe && !_replie1 && !_replie2 && SplitterRectangle.Contains(x, y); }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (e.Button == MouseButtons.Left && SurBarre(e.X, e.Y))
            {
                _tire = true;
                _origine = _orientation == Orientation.Vertical ? e.X : e.Y;
                _distanceDepart = _distance;
                Capture = true;
            }
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            if (_tire)
            {
                int pos = _orientation == Orientation.Vertical ? e.X : e.Y;
                int v = _distanceDepart + (pos - _origine) / _pas * _pas;
                SplitterEventArgs a = new SplitterEventArgs(e.X, e.Y, _orientation == Orientation.Vertical ? v : 0, _orientation == Orientation.Horizontal ? v : 0);
                OnSplitterMoving(a);
                SplitterDistance = Math.Max(0, v);
            }
            Cursor.Current = _tire || SurBarre(e.X, e.Y) ? (_orientation == Orientation.Vertical ? Cursors.VSplit : Cursors.HSplit) : Cursors.Default;
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if (_tire) { _tire = false; Capture = false; }
        }

        protected virtual void OnSplitterMoved(SplitterEventArgs e) { SplitterEventHandler h = SplitterMoved; if (h != null) h(this, e); }
        protected virtual void OnSplitterMoving(SplitterEventArgs e) { SplitterEventHandler h = SplitterMoving; if (h != null) h(this, e); }

        public override DockStyle Dock { get { return base.Dock; } set { base.Dock = value; } }
        public new bool TabStop { get { return base.TabStop; } set { base.TabStop = value; } }
    }

    // ── ToolTip : tooltips_class32 ──

    public class ToolTip : Component
    {
        private readonly Dictionary<Control, string> _textes = new Dictionary<Control, string>();
        private readonly Dictionary<Control, IntPtr> _memoire = new Dictionary<Control, IntPtr>();
        private readonly Dictionary<IntPtr, IntPtr> _fenetres = new Dictionary<IntPtr, IntPtr>();
        private int _initial = 500, _disparition = 5000, _reaffichage = 100;
        private bool _actif = true, _bulle, _toujours, _sansEsperluettes;
        private string _titre = "";
        private ToolTipIcon _icone;

        public ToolTip() { }
        public ToolTip(IContainer cont) : this() { if (cont != null) cont.Add(this); }

        public bool Active { get { return _actif; } set { _actif = value; foreach (IntPtr h in _fenetres.Values) Natif.Envoyer(h, 0x0401, value ? 1 : 0, 0); } } // TTM_ACTIVATE
        public bool IsBalloon { get { return _bulle; } set { _bulle = value; } }
        public bool ShowAlways { get { return _toujours; } set { _toujours = value; } }
        public bool StripAmpersands { get { return _sansEsperluettes; } set { _sansEsperluettes = value; } }
        public bool UseAnimation { get; set; }
        public bool UseFading { get; set; }
        public string ToolTipTitle { get { return _titre; } set { _titre = value ?? ""; } }
        public ToolTipIcon ToolTipIcon { get { return _icone; } set { _icone = value; } }
        public object Tag { get; set; }
        public Color BackColor { get; set; }
        public Color ForeColor { get; set; }

        public int AutomaticDelay
        {
            get { return _initial; }
            set { _initial = value; _disparition = value * 10; _reaffichage = value / 5; Delais(); }
        }

        public int InitialDelay { get { return _initial; } set { _initial = value; Delais(); } }
        public int AutoPopDelay { get { return _disparition; } set { _disparition = value; Delais(); } }
        public int ReshowDelay { get { return _reaffichage; } set { _reaffichage = value; Delais(); } }

        // TTM_SETDELAYTIME (0x403) : TTDT_RESHOW 1, TTDT_AUTOPOP 2, TTDT_INITIAL 3.
        private void Delais()
        {
            foreach (IntPtr h in _fenetres.Values)
            {
                Natif.Envoyer(h, 0x0403, 1, _reaffichage & 0xFFFF);
                Natif.Envoyer(h, 0x0403, 2, _disparition & 0xFFFF);
                Natif.Envoyer(h, 0x0403, 3, _initial & 0xFFFF);
            }
        }

        public string GetToolTip(Control control)
        {
            string t;
            return control != null && _textes.TryGetValue(control, out t) ? t : "";
        }

        public void SetToolTip(Control control, string caption)
        {
            if (control == null) throw new ArgumentNullException("control");
            bool connu = _textes.ContainsKey(control);
            if (string.IsNullOrEmpty(caption))
            {
                if (connu) { Retirer(control); _textes.Remove(control); }
                return;
            }
            _textes[control] = _sansEsperluettes ? caption.Replace("&", "") : caption;
            if (!connu)
            {
                control.HandleCreated += delegate { Ajouter(control); };
                control.HandleDestroyed += delegate { Oublier(control); };
            }
            if (control.IsHandleCreated) { Retirer(control); Ajouter(control); }
        }

        // Une fenêtre d'infobulles par fenêtre de premier niveau.
        private IntPtr FenetreDe(Control c)
        {
            IntPtr haut = c.Handle;
            for (IntPtr p = Natif.GetParent(haut); p != IntPtr.Zero; p = Natif.GetParent(p)) haut = p;
            IntPtr t;
            if (_fenetres.TryGetValue(haut, out t)) return t;
            // WS_POPUP, TTS_ALWAYSTIP 1, TTS_NOPREFIX 2, TTS_BALLOON 0x40.
            int style = unchecked((int)0x80000000) | 1 | 2 | (_bulle ? 0x40 : 0);
            t = Natif.CreateWindowExW(0x8, "tooltips_class32", "", style, 0, 0, 0, 0, haut, IntPtr.Zero, Natif.GetModuleHandleW(null), IntPtr.Zero);
            if (t != IntPtr.Zero)
            {
                _fenetres[haut] = t;
                Natif.Envoyer(t, 0x0418, 0, 600); // TTM_SETMAXTIPWIDTH
                Delais();
            }
            return t;
        }

        // TOOLINFOW (72 octets) : cbSize 0, uFlags 4, hwnd 8, uId 16,
        // rect 24, hinst 40, lpszText 48, lParam 56, lpReserved 64.
        // TTF_IDISHWND 1 | TTF_SUBCLASS 0x10.
        private IntPtr Info(Control c, IntPtr texte)
        {
            IntPtr ti = Marshal.AllocHGlobal(72);
            for (int i = 0; i < 72; i += 8) Marshal.WriteInt64(ti, i, 0);
            Marshal.WriteInt32(ti, 0, 72);
            Marshal.WriteInt32(ti, 4, 0x11);
            IntPtr parent = Natif.GetParent(c.Handle);
            Marshal.WriteIntPtr(ti, 8, parent != IntPtr.Zero ? parent : c.Handle);
            Marshal.WriteIntPtr(ti, 16, c.Handle);
            Marshal.WriteIntPtr(ti, 48, texte);
            return ti;
        }

        private void Ajouter(Control c)
        {
            string t;
            if (!_textes.TryGetValue(c, out t) || !c.IsHandleCreated) return;
            IntPtr fen = FenetreDe(c);
            if (fen == IntPtr.Zero) return;
            IntPtr texte = Marshal.StringToHGlobalUni(t);
            IntPtr ti = Info(c, texte);
            Natif.SendMessageW(fen, 0x0432, IntPtr.Zero, ti); // TTM_ADDTOOLW
            Marshal.FreeHGlobal(ti);
            IntPtr ancien;
            if (_memoire.TryGetValue(c, out ancien)) Marshal.FreeHGlobal(ancien);
            _memoire[c] = texte;
        }

        private void Retirer(Control c)
        {
            if (!c.IsHandleCreated) return;
            IntPtr fen = FenetreDe(c);
            if (fen == IntPtr.Zero) return;
            IntPtr ti = Info(c, IntPtr.Zero);
            Natif.SendMessageW(fen, 0x0433, IntPtr.Zero, ti); // TTM_DELTOOLW
            Marshal.FreeHGlobal(ti);
            Oublier(c);
        }

        private void Oublier(Control c)
        {
            IntPtr ancien;
            if (_memoire.TryGetValue(c, out ancien)) { Marshal.FreeHGlobal(ancien); _memoire.Remove(c); }
        }

        public void RemoveAll()
        {
            foreach (Control c in new List<Control>(_textes.Keys)) Retirer(c);
            _textes.Clear();
        }

        public void Show(string text, IWin32Window window) { }
        public void Show(string text, IWin32Window window, int duration) { }
        public void Show(string text, IWin32Window window, Point point) { }
        public void Show(string text, IWin32Window window, Point point, int duration) { }
        public void Show(string text, IWin32Window window, int x, int y) { }
        public void Show(string text, IWin32Window window, int x, int y, int duration) { }
        public void Hide(IWin32Window win) { }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                RemoveAll();
                foreach (IntPtr h in _fenetres.Values) Natif.DestroyWindow(h);
                _fenetres.Clear();
            }
            base.Dispose(disposing);
        }

        public override string ToString() { return base.ToString() + " InitialDelay: " + _initial + ", ShowAlways: " + _toujours; }
    }

    // ── ImageList : une liste d'images de comctl32 ──

    public sealed class ImageList : Component
    {
        public sealed class ImageCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly ImageList _proprietaire;
            private readonly List<Image> _l = new List<Image>();
            private readonly List<string> _cles = new List<string>();

            internal ImageCollection(ImageList owner) { _proprietaire = owner; }

            public Image this[int index] { get { return _l[index]; } set { _l[index] = value; _proprietaire.Invalider(); } }
            public Image this[string key] { get { int i = IndexOfKey(key); return i >= 0 ? _l[i] : null; } }
            object IList.this[int index] { get { return _l[index]; } set { this[index] = (Image)value; } }
            public int Count { get { return _l.Count; } }
            public bool Empty { get { return _l.Count == 0; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public StringCollectionCles Keys { get { return new StringCollectionCles(_cles); } }

            public void Add(Image value) { Add(null, value); }
            public void Add(string key, Image image)
            {
                if (image == null) throw new ArgumentNullException("value");
                _l.Add(image); _cles.Add(key ?? "");
                _proprietaire.AjouterNatif(image);
            }
            public void Add(string key, Icon icon) { Add(key, icon.ToBitmap()); }
            public void Add(Icon value) { Add(null, value.ToBitmap()); }
            public int Add(Image value, Color transparentColor) { Add(value); return _l.Count - 1; }
            int IList.Add(object value) { Add((Image)value); return _l.Count - 1; }
            public void AddRange(Image[] images) { foreach (Image i in images) Add(i); }
            public int AddStrip(Image value)
            {
                Size t = _proprietaire.ImageSize;
                int n = t.Width > 0 ? value.Width / t.Width : 0;
                Bitmap b = value as Bitmap;
                for (int i = 0; i < n && b != null; i++) Add(b.Clone(new Rectangle(i * t.Width, 0, t.Width, t.Height), b.PixelFormat));
                return n;
            }
            public void Clear() { _l.Clear(); _cles.Clear(); _proprietaire.Invalider(); }
            public bool Contains(Image image) { return _l.Contains(image); }
            public bool ContainsKey(string key) { return IndexOfKey(key) >= 0; }
            public int IndexOf(Image image) { return _l.IndexOf(image); }
            public int IndexOfKey(string key)
            {
                if (string.IsNullOrEmpty(key)) return -1;
                for (int i = 0; i < _cles.Count; i++) if (string.Equals(_cles[i], key, StringComparison.OrdinalIgnoreCase)) return i;
                return -1;
            }
            public void Remove(Image image) { int i = _l.IndexOf(image); if (i >= 0) RemoveAt(i); }
            public void RemoveAt(int index) { _l.RemoveAt(index); _cles.RemoveAt(index); _proprietaire.Invalider(); }
            public void RemoveByKey(string key) { int i = IndexOfKey(key); if (i >= 0) RemoveAt(i); }
            public void SetKeyName(int index, string name) { _cles[index] = name ?? ""; }
            public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
            internal List<Image> Liste { get { return _l; } }
        }

        // Learn : Images.Keys est une StringCollection ; ici une vue en lecture.
        public sealed class StringCollectionCles : IEnumerable
        {
            private readonly List<string> _l;
            internal StringCollectionCles(List<string> l) { _l = l; }
            public int Count { get { return _l.Count; } }
            public string this[int index] { get { return _l[index]; } }
            public bool Contains(string value) { return _l.Contains(value); }
            public int IndexOf(string value) { return _l.IndexOf(value); }
            public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
        }

        private readonly ImageCollection _images;
        private Size _taille = new Size(16, 16);
        private ColorDepth _profondeur = ColorDepth.Depth8Bit;
        private Color _transparente = Color.Transparent;
        private IntPtr _himl;

        public event EventHandler RecreateHandle;

        public ImageList() { _images = new ImageCollection(this); }
        public ImageList(IContainer container) : this() { if (container != null) container.Add(this); }

        public ImageCollection Images { get { return _images; } }
        public object Tag { get; set; }
        public Color TransparentColor { get { return _transparente; } set { _transparente = value; } }
        public ImageListStreamer ImageStream { get { return null; } set { } }

        public Size ImageSize
        {
            get { return _taille; }
            set
            {
                if (value.Width <= 0 || value.Width > 256 || value.Height <= 0 || value.Height > 256) throw new ArgumentException("ImageSize");
                _taille = value;
                Invalider();
            }
        }

        public ColorDepth ColorDepth { get { return _profondeur; } set { _profondeur = value; Invalider(); } }

        public bool HandleCreated { get { return _himl != IntPtr.Zero; } }

        // Liste comctl32 en 32 bits avec alpha (ILC_COLOR32 0x20).
        public IntPtr Handle
        {
            get
            {
                if (_himl == IntPtr.Zero)
                {
                    _himl = Natif.ImageList_Create(_taille.Width, _taille.Height, 0x20, Math.Max(4, _images.Count), 4);
                    foreach (Image i in _images.Liste) AjouterNatif(i);
                }
                return _himl;
            }
        }

        internal void AjouterNatif(Image image)
        {
            if (_himl == IntPtr.Zero) return;
            using (Bitmap b = new Bitmap(_taille.Width, _taille.Height))
            {
                using (Graphics g = Graphics.FromImage(b))
                {
                    g.Clear(Color.Transparent);
                    g.DrawImage(image, new Rectangle(0, 0, _taille.Width, _taille.Height));
                }
                IntPtr hbm = b.GetHbitmap(Color.FromArgb(0, 0, 0, 0));
                Natif.ImageList_Add(_himl, hbm, IntPtr.Zero);
                Natif.DeleteObject(hbm);
            }
        }

        internal void Invalider()
        {
            if (_himl == IntPtr.Zero) return;
            Natif.ImageList_Destroy(_himl);
            _himl = IntPtr.Zero;
            EventHandler h = RecreateHandle; if (h != null) h(this, EventArgs.Empty);
        }

        public void Draw(Graphics g, Point pt, int index) { Draw(g, pt.X, pt.Y, index); }
        public void Draw(Graphics g, int x, int y, int index) { Draw(g, x, y, _taille.Width, _taille.Height, index); }
        public void Draw(Graphics g, int x, int y, int width, int height, int index) { g.DrawImage(_images[index], new Rectangle(x, y, width, height)); }

        protected override void Dispose(bool disposing)
        {
            if (_himl != IntPtr.Zero) { Natif.ImageList_Destroy(_himl); _himl = IntPtr.Zero; }
            base.Dispose(disposing);
        }

        public override string ToString() { return base.ToString() + " Images.Count: " + _images.Count + ", ImageSize: " + _taille; }
    }

    public sealed class ImageListStreamer
    {
        private readonly byte[] _donnees;
        internal ImageListStreamer(byte[] donnees) { _donnees = donnees; }
        internal byte[] Donnees { get { return _donnees; } }
    }

    // ── Écrans (MONITORINFO : cbSize, rcMonitor 4, rcWork 20, dwFlags 36) ──

    public class Screen
    {
        private readonly IntPtr _moniteur;
        private readonly Rectangle _bornes, _travail;
        private readonly bool _principal;
        private readonly string _nom;

        private Screen(IntPtr moniteur)
        {
            _moniteur = moniteur;
            IntPtr mi = Marshal.AllocHGlobal(104);
            try
            {
                Marshal.WriteInt32(mi, 0, 104); // MONITORINFOEXW
                if (moniteur != IntPtr.Zero && Natif.GetMonitorInfoW(moniteur, mi))
                {
                    _bornes = Natif.LireRect(mi, 4);
                    _travail = Natif.LireRect(mi, 20);
                    _principal = (Marshal.ReadInt32(mi, 36) & 1) != 0;
                    _nom = Marshal.PtrToStringUni(mi + 40);
                }
                else
                {
                    _bornes = new Rectangle(0, 0, Natif.GetSystemMetrics(0), Natif.GetSystemMetrics(1));
                    _travail = SystemInformation.WorkingArea;
                    _principal = true;
                }
            }
            finally { Marshal.FreeHGlobal(mi); }
            if (string.IsNullOrEmpty(_nom)) _nom = "\\\\.\\DISPLAY1";
        }

        public static Screen PrimaryScreen
        {
            get
            {
                foreach (Screen s in AllScreens) if (s._principal) return s;
                return new Screen(Natif.MonitorFromPoint(0, 1));
            }
        }

        public static Screen[] AllScreens
        {
            get
            {
                List<Screen> l = new List<Screen>();
                Natif.RappelEcran r = delegate (IntPtr m, IntPtr hdc, IntPtr rect, IntPtr data) { l.Add(new Screen(m)); return true; };
                Natif.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, r, IntPtr.Zero);
                GC.KeepAlive(r);
                if (l.Count == 0) l.Add(new Screen(Natif.MonitorFromPoint(0, 1)));
                return l.ToArray();
            }
        }

        public static Screen FromControl(Control control) { return FromHandle(control.Handle); }
        public static Screen FromHandle(IntPtr hwnd) { return new Screen(Natif.MonitorFromWindow(hwnd, 2)); }
        public static Screen FromPoint(Point point) { return new Screen(Natif.MonitorFromPoint(((long)point.Y << 32) | (uint)point.X, 2)); }
        public static Screen FromRectangle(Rectangle rect) { return FromPoint(new Point(rect.X + rect.Width / 2, rect.Y + rect.Height / 2)); }
        public static Rectangle GetBounds(Control ctl) { return FromControl(ctl).Bounds; }
        public static Rectangle GetBounds(Point pt) { return FromPoint(pt).Bounds; }
        public static Rectangle GetWorkingArea(Control ctl) { return FromControl(ctl).WorkingArea; }
        public static Rectangle GetWorkingArea(Point pt) { return FromPoint(pt).WorkingArea; }

        public Rectangle Bounds { get { return _bornes; } }
        public Rectangle WorkingArea { get { return _travail; } }
        public bool Primary { get { return _principal; } }
        public string DeviceName { get { return _nom; } }
        public int BitsPerPixel { get { return 32; } }

        public override bool Equals(object obj) { Screen s = obj as Screen; return s != null && s._moniteur == _moniteur; }
        public override int GetHashCode() { return _moniteur.GetHashCode(); }
        public override string ToString() { return GetType().Name + "[Bounds=" + _bornes + " WorkingArea=" + _travail + " Primary=" + _principal + " DeviceName=" + _nom; }
    }

    // ── SystemInformation : GetSystemMetrics et SystemParametersInfo ──

    public static class SystemInformation
    {
        private static int M(int i) { return Natif.GetSystemMetrics(i); }

        public static Size PrimaryMonitorSize { get { return new Size(M(0), M(1)); } }
        public static int VerticalScrollBarWidth { get { return M(2); } }
        public static int HorizontalScrollBarHeight { get { return M(3); } }
        public static int CaptionHeight { get { return M(4); } }
        public static Size BorderSize { get { return new Size(M(5), M(6)); } }
        public static Size FixedFrameBorderSize { get { return new Size(M(7), M(8)); } }
        public static int VerticalScrollBarThumbHeight { get { return M(9); } }
        public static int HorizontalScrollBarThumbWidth { get { return M(10); } }
        public static Size IconSize { get { return new Size(M(11), M(12)); } }
        public static Size CursorSize { get { return new Size(M(13), M(14)); } }
        public static int MenuHeight { get { return M(15); } }
        public static int VerticalScrollBarArrowHeight { get { return M(20); } }
        public static int HorizontalScrollBarArrowWidth { get { return M(21); } }
        public static bool MouseButtonsSwapped { get { return M(23) != 0; } }
        public static Size MinimumWindowSize { get { return new Size(M(28), M(29)); } }
        public static Size FrameBorderSize { get { return new Size(M(32), M(33)); } }
        public static Size DoubleClickSize { get { return new Size(M(36), M(37)); } }
        public static Size IconSpacingSize { get { return new Size(M(38), M(39)); } }
        public static int MouseButtons { get { return M(43); } }
        public static Size Border3DSize { get { return new Size(M(45), M(46)); } }
        public static Size SmallIconSize { get { return new Size(M(49), M(50)); } }
        public static Size ToolWindowCaptionButtonSize { get { return new Size(M(53), M(54)); } }
        public static Size MenuButtonSize { get { return new Size(M(54), M(55)); } }
        public static Size MaxWindowTrackSize { get { return new Size(M(59), M(60)); } }
        public static Size MenuCheckSize { get { return new Size(M(71), M(72)); } }
        public static bool Network { get { return (M(63) & 1) != 0; } }
        public static bool MousePresent { get { return M(19) != 0; } }
        public static bool MouseWheelPresent { get { return M(75) != 0; } }
        public static int MonitorCount { get { return Math.Max(1, M(80)); } }
        public static bool TerminalServerSession { get { return (M(0x1000) & 1) != 0; } }
        public static Rectangle VirtualScreen { get { return new Rectangle(M(76), M(77), M(78), M(79)); } }
        public static int DoubleClickTime { get { return Natif.GetDoubleClickTime(); } }
        public static Size DragSize { get { return new Size(M(68), M(69)); } }
        public static string ComputerName { get { return Environment.MachineName; } }
        public static string UserName { get { return Environment.UserName; } }
        public static string UserDomainName { get { return Environment.UserDomainName; } }
        public static bool DragFullWindows { get { return true; } }
        public static bool IsFlatMenuEnabled { get { return true; } }
        public static int MouseWheelScrollLines { get { return Spi(0x0068, 3); } }
        public static int KeyboardDelay { get { return Spi(0x0016, 1); } }
        public static int KeyboardSpeed { get { return Spi(0x000A, 31); } }
        public static int CaretBlinkTime { get { return 530; } }
        public static Size SmallCaptionButtonSize { get { return new Size(M(52), M(51)); } }
        public static int SizingBorderWidth { get { return M(32); } }
        public static PowerStatus PowerStatus { get { return new PowerStatus(); } }

        // SPI_GETWORKAREA (0x30) : RECT de la zone de travail.
        public static Rectangle WorkingArea
        {
            get
            {
                IntPtr r = Marshal.AllocHGlobal(16);
                try
                {
                    if (Natif.SystemParametersInfoW(0x0030, 0, r, 0)) return Natif.LireRect(r, 0);
                    return new Rectangle(0, 0, M(0), M(1));
                }
                finally { Marshal.FreeHGlobal(r); }
            }
        }

        // SPI_GETHIGHCONTRAST (0x42) : HIGHCONTRASTW, dwFlags à l'octet 4 (HCF_HIGHCONTRASTON 1).
        public static bool HighContrast
        {
            get
            {
                IntPtr p = Marshal.AllocHGlobal(16);
                try
                {
                    Marshal.WriteInt32(p, 0, 16); Marshal.WriteInt32(p, 4, 0); Marshal.WriteInt64(p, 8, 0);
                    return Natif.SystemParametersInfoW(0x0042, 16, p, 0) && (Marshal.ReadInt32(p, 4) & 1) != 0;
                }
                finally { Marshal.FreeHGlobal(p); }
            }
        }

        private static int Spi(int action, int defaut)
        {
            IntPtr p = Marshal.AllocHGlobal(4);
            try
            {
                Marshal.WriteInt32(p, 0, defaut);
                return Natif.SystemParametersInfoW(action, 0, p, 0) ? Marshal.ReadInt32(p, 0) : defaut;
            }
            finally { Marshal.FreeHGlobal(p); }
        }
    }

    public enum PowerLineStatus { Offline = 0, Online = 1, Unknown = 255 }

    public class PowerStatus
    {
        internal PowerStatus() { }
        public PowerLineStatus PowerLineStatus { get { return PowerLineStatus.Online; } }
        public float BatteryLifePercent { get { return 1f; } }
        public int BatteryLifeRemaining { get { return -1; } }
    }

    // ── TextRenderer : DrawTextW de notre user32 ──

    // Valeurs de Learn « TextFormatFlags » (celles des DT_* de DrawText,
    // plus quelques drapeaux propres).
    [Flags]
    public enum TextFormatFlags
    {
        Default = 0, Left = 0, Top = 0, HorizontalCenter = 1, Right = 2, VerticalCenter = 4, Bottom = 8,
        WordBreak = 16, SingleLine = 32, ExpandTabs = 64, NoClipping = 256, ExternalLeading = 512,
        NoPrefix = 2048, Internal = 4096, TextBoxControl = 8192, PathEllipsis = 16384, EndEllipsis = 32768,
        ModifyString = 65536, RightToLeft = 131072, WordEllipsis = 262144, NoFullWidthCharacterBreak = 524288,
        HidePrefix = 1048576, PrefixOnly = 2097152, PreserveGraphicsClipping = 16777216,
        PreserveGraphicsTranslateTransform = 33554432, NoPadding = 268435456, LeftAndRightPadding = 536870912, GlyphOverhangPadding = 0
    }

    public static class TextRenderer
    {
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int DrawTextW(IntPtr hdc, string text, int count, IntPtr rect, int format);
        [DllImport("gdi32.dll")]
        private static extern int SetBkMode(IntPtr hdc, int mode);
        [DllImport("gdi32.dll")]
        private static extern int SetTextColor(IntPtr hdc, int color);
        [DllImport("gdi32.dll")]
        private static extern int SetBkColor(IntPtr hdc, int color);
        [DllImport("gdi32.dll")]
        private static extern IntPtr SelectObject(IntPtr hdc, IntPtr obj);

        private const int MasqueDt = 0x00FFFFFF & ~(16777216 | 33554432 | 268435456 | 536870912);

        public static void DrawText(IDeviceContext dc, string text, Font font, Point pt, Color foreColor) { DrawText(dc, text, font, pt, foreColor, Color.Empty, TextFormatFlags.Default); }
        public static void DrawText(IDeviceContext dc, string text, Font font, Point pt, Color foreColor, Color backColor) { DrawText(dc, text, font, pt, foreColor, backColor, TextFormatFlags.Default); }
        public static void DrawText(IDeviceContext dc, string text, Font font, Point pt, Color foreColor, TextFormatFlags flags) { DrawText(dc, text, font, pt, foreColor, Color.Empty, flags); }

        public static void DrawText(IDeviceContext dc, string text, Font font, Point pt, Color foreColor, Color backColor, TextFormatFlags flags)
        {
            Size s = MeasureText(dc, text, font, new Size(int.MaxValue, int.MaxValue), flags);
            DrawText(dc, text, font, new Rectangle(pt, s), foreColor, backColor, flags | TextFormatFlags.NoClipping);
        }

        public static void DrawText(IDeviceContext dc, string text, Font font, Rectangle bounds, Color foreColor) { DrawText(dc, text, font, bounds, foreColor, Color.Empty, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter); }
        public static void DrawText(IDeviceContext dc, string text, Font font, Rectangle bounds, Color foreColor, Color backColor) { DrawText(dc, text, font, bounds, foreColor, backColor, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter); }
        public static void DrawText(IDeviceContext dc, string text, Font font, Rectangle bounds, Color foreColor, TextFormatFlags flags) { DrawText(dc, text, font, bounds, foreColor, Color.Empty, flags); }

        public static void DrawText(IDeviceContext dc, string text, Font font, Rectangle bounds, Color foreColor, Color backColor, TextFormatFlags flags)
        {
            if (dc == null) throw new ArgumentNullException("dc");
            if (string.IsNullOrEmpty(text)) return;
            if ((flags & (TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl)) == 0 && (flags & (TextFormatFlags.VerticalCenter | TextFormatFlags.Bottom)) != 0) flags |= TextFormatFlags.SingleLine;
            IntPtr hdc = dc.GetHdc();
            try
            {
                IntPtr avant = SelectObject(hdc, (font ?? Control.DefaultFont).Hfont);
                SetTextColor(hdc, ColorTranslator.ToWin32(foreColor));
                if (backColor.IsEmpty || backColor.A == 0) SetBkMode(hdc, 1);
                else { SetBkMode(hdc, 2); SetBkColor(hdc, ColorTranslator.ToWin32(backColor)); }
                if ((flags & TextFormatFlags.NoPadding) == 0 && (flags & TextFormatFlags.LeftAndRightPadding) != 0) bounds.Inflate(-2, 0);
                IntPtr r = Marshal.AllocHGlobal(16);
                Marshal.WriteInt32(r, 0, bounds.Left); Marshal.WriteInt32(r, 4, bounds.Top);
                Marshal.WriteInt32(r, 8, bounds.Right); Marshal.WriteInt32(r, 12, bounds.Bottom);
                DrawTextW(hdc, text, -1, r, (int)flags & MasqueDt);
                Marshal.FreeHGlobal(r);
                SelectObject(hdc, avant);
            }
            finally { dc.ReleaseHdc(); }
        }

        public static Size MeasureText(string text, Font font) { return MeasureText(null, text, font, new Size(int.MaxValue, int.MaxValue), TextFormatFlags.Default); }
        public static Size MeasureText(string text, Font font, Size proposedSize) { return MeasureText(null, text, font, proposedSize, TextFormatFlags.Default); }
        public static Size MeasureText(string text, Font font, Size proposedSize, TextFormatFlags flags) { return MeasureText(null, text, font, proposedSize, flags); }
        public static Size MeasureText(IDeviceContext dc, string text, Font font) { return MeasureText(dc, text, font, new Size(int.MaxValue, int.MaxValue), TextFormatFlags.Default); }
        public static Size MeasureText(IDeviceContext dc, string text, Font font, Size proposedSize) { return MeasureText(dc, text, font, proposedSize, TextFormatFlags.Default); }

        // DT_CALCRECT (0x400) ; une ligne vide mesure la hauteur de la police.
        public static Size MeasureText(IDeviceContext dc, string text, Font font, Size proposedSize, TextFormatFlags flags)
        {
            Font f = font ?? Control.DefaultFont;
            if (string.IsNullOrEmpty(text)) return Size.Empty;
            IntPtr hdc = dc != null ? dc.GetHdc() : Natif.GetDC(IntPtr.Zero);
            try
            {
                IntPtr avant = SelectObject(hdc, f.Hfont);
                int largeur = proposedSize.Width <= 0 || proposedSize.Width == int.MaxValue ? 0x7FFFFFF : proposedSize.Width;
                IntPtr r = Marshal.AllocHGlobal(16);
                Marshal.WriteInt32(r, 0, 0); Marshal.WriteInt32(r, 4, 0);
                Marshal.WriteInt32(r, 8, largeur); Marshal.WriteInt32(r, 12, 0);
                int format = ((int)flags & MasqueDt & ~(1 | 2 | 4 | 8)) | 0x400;
                if ((flags & TextFormatFlags.WordBreak) == 0) format &= ~16;
                DrawTextW(hdc, text, -1, r, format);
                Size s = new Size(Marshal.ReadInt32(r, 8) - Marshal.ReadInt32(r, 0), Marshal.ReadInt32(r, 12) - Marshal.ReadInt32(r, 4));
                Marshal.FreeHGlobal(r);
                SelectObject(hdc, avant);
                if ((flags & TextFormatFlags.NoPadding) == 0) s.Width += (flags & TextFormatFlags.LeftAndRightPadding) != 0 ? 4 + f.Height / 3 : f.Height / 3;
                return s;
            }
            finally
            {
                if (dc != null) dc.ReleaseHdc(); else Natif.ReleaseDC(IntPtr.Zero, hdc);
            }
        }
    }

    // ── ControlPaint : petits dessins d'interface sur Graphics ──

    public static class ControlPaint
    {
        public static Color ContrastControlDark { get { return SystemColors.ControlDark; } }

        private static Color Melange(Color a, Color b, float t)
        {
            return Color.FromArgb(a.A, (int)(a.R + (b.R - a.R) * t), (int)(a.G + (b.G - a.G) * t), (int)(a.B + (b.B - a.B) * t));
        }

        public static Color Dark(Color baseColor) { return Melange(baseColor, Color.Black, 0.33f); }
        public static Color Dark(Color baseColor, float percOfDarkDark) { return Melange(baseColor, Color.Black, 0.33f + 0.34f * percOfDarkDark); }
        public static Color DarkDark(Color baseColor) { return Melange(baseColor, Color.Black, 0.67f); }
        public static Color Light(Color baseColor) { return Melange(baseColor, Color.White, 0.33f); }
        public static Color Light(Color baseColor, float percOfLightLight) { return Melange(baseColor, Color.White, 0.33f + 0.34f * percOfLightLight); }
        public static Color LightLight(Color baseColor) { return Melange(baseColor, Color.White, 0.67f); }

        public static void DrawFocusRectangle(Graphics graphics, Rectangle rectangle) { DrawFocusRectangle(graphics, rectangle, SystemColors.ControlText, SystemColors.Control); }

        public static void DrawFocusRectangle(Graphics graphics, Rectangle rectangle, Color foreColor, Color backColor)
        {
            if (rectangle.Width <= 1 || rectangle.Height <= 1) return;
            using (Pen p = new Pen(foreColor))
            {
                p.DashStyle = System.Drawing.Drawing2D.DashStyle.Dot;
                graphics.DrawRectangle(p, rectangle.X, rectangle.Y, rectangle.Width - 1, rectangle.Height - 1);
            }
        }

        public static void DrawBorder(Graphics graphics, Rectangle bounds, Color color, ButtonBorderStyle style)
        {
            if (style == ButtonBorderStyle.None) return;
            using (Pen p = new Pen(color))
            {
                if (style == ButtonBorderStyle.Dotted) p.DashStyle = System.Drawing.Drawing2D.DashStyle.Dot;
                else if (style == ButtonBorderStyle.Dashed) p.DashStyle = System.Drawing.Drawing2D.DashStyle.Dash;
                graphics.DrawRectangle(p, bounds.X, bounds.Y, bounds.Width - 1, bounds.Height - 1);
            }
        }

        public static void DrawBorder3D(Graphics graphics, Rectangle rectangle) { DrawBorder3D(graphics, rectangle, Border3DStyle.Etched); }

        public static void DrawBorder3D(Graphics graphics, Rectangle rectangle, Border3DStyle style)
        {
            bool enfonce = style == Border3DStyle.Sunken || style == Border3DStyle.SunkenOuter || style == Border3DStyle.SunkenInner || style == Border3DStyle.Etched;
            Color haut = enfonce ? SystemColors.ControlDark : SystemColors.ControlLightLight;
            Color bas = enfonce ? SystemColors.ControlLightLight : SystemColors.ControlDark;
            Rectangle r = new Rectangle(rectangle.X, rectangle.Y, rectangle.Width - 1, rectangle.Height - 1);
            using (Pen ph = new Pen(haut))
            using (Pen pb = new Pen(bas))
            {
                graphics.DrawLine(ph, r.Left, r.Top, r.Right, r.Top);
                graphics.DrawLine(ph, r.Left, r.Top, r.Left, r.Bottom);
                graphics.DrawLine(pb, r.Left, r.Bottom, r.Right, r.Bottom);
                graphics.DrawLine(pb, r.Right, r.Top, r.Right, r.Bottom);
            }
        }

        // Learn « MenuGlyph » : flèche, coche ou puce, dessinées au trait.
        public static void DrawMenuGlyph(Graphics graphics, Rectangle rectangle, MenuGlyph glyph) { DrawMenuGlyph(graphics, rectangle, glyph, SystemColors.MenuText, Color.Transparent); }
        public static void DrawMenuGlyph(Graphics graphics, int x, int y, int width, int height, MenuGlyph glyph) { DrawMenuGlyph(graphics, new Rectangle(x, y, width, height), glyph); }
        public static void DrawMenuGlyph(Graphics graphics, int x, int y, int width, int height, MenuGlyph glyph, Color foreColor, Color backColor) { DrawMenuGlyph(graphics, new Rectangle(x, y, width, height), glyph, foreColor, backColor); }

        public static void DrawMenuGlyph(Graphics graphics, Rectangle r, MenuGlyph glyph, Color foreColor, Color backColor)
        {
            if (!backColor.IsEmpty && backColor.A > 0)
                using (SolidBrush b = new SolidBrush(backColor)) graphics.FillRectangle(b, r);
            float cx = r.X + r.Width / 2f, cy = r.Y + r.Height / 2f, u = Math.Min(r.Width, r.Height) / 8f;
            switch (glyph)
            {
                case MenuGlyph.Checkmark:
                    using (Pen p = new Pen(foreColor, Math.Max(1.5f, u)))
                        graphics.DrawLines(p, new[] { new PointF(cx - 2.5f * u, cy), new PointF(cx - 0.8f * u, cy + 1.8f * u), new PointF(cx + 2.5f * u, cy - 1.8f * u) });
                    break;
                case MenuGlyph.Bullet:
                    using (SolidBrush b = new SolidBrush(foreColor)) graphics.FillEllipse(b, cx - 1.3f * u, cy - 1.3f * u, 2.6f * u, 2.6f * u);
                    break;
                default:
                    using (SolidBrush b = new SolidBrush(foreColor))
                        graphics.FillPolygon(b, new[] { new PointF(cx - u, cy - 2 * u), new PointF(cx + u, cy), new PointF(cx - u, cy + 2 * u) });
                    break;
            }
        }

        public static void DrawCheckBox(Graphics graphics, Rectangle rectangle, ButtonState state)
        {
            using (SolidBrush fond = new SolidBrush((state & ButtonState.Inactive) != 0 ? SystemColors.Control : SystemColors.Window))
                graphics.FillRectangle(fond, rectangle);
            DrawBorder(graphics, rectangle, SystemColors.ControlDark, ButtonBorderStyle.Solid);
            if ((state & ButtonState.Checked) != 0) DrawMenuGlyph(graphics, rectangle, MenuGlyph.Checkmark, SystemColors.ControlText, Color.Empty);
        }

        public static void DrawCheckBox(Graphics graphics, int x, int y, int width, int height, ButtonState state) { DrawCheckBox(graphics, new Rectangle(x, y, width, height), state); }

        public static void DrawButton(Graphics graphics, Rectangle rectangle, ButtonState state)
        {
            using (SolidBrush fond = new SolidBrush((state & ButtonState.Pushed) != 0 ? SystemColors.ControlDark : SystemColors.Control))
                graphics.FillRectangle(fond, rectangle);
            DrawBorder(graphics, rectangle, SystemColors.ControlDark, ButtonBorderStyle.Solid);
        }

        public static void DrawImageDisabled(Graphics graphics, Image image, int x, int y, Color background)
        {
            System.Drawing.Imaging.ColorMatrix cm = new System.Drawing.Imaging.ColorMatrix(new float[][]
            {
                new float[] { 0.2125f, 0.2125f, 0.2125f, 0, 0 },
                new float[] { 0.2577f, 0.2577f, 0.2577f, 0, 0 },
                new float[] { 0.0361f, 0.0361f, 0.0361f, 0, 0 },
                new float[] { 0, 0, 0, 0.5f, 0 },
                new float[] { 0.38f, 0.38f, 0.38f, 0, 1 }
            });
            using (System.Drawing.Imaging.ImageAttributes a = new System.Drawing.Imaging.ImageAttributes())
            {
                a.SetColorMatrix(cm);
                graphics.DrawImage(image, new Rectangle(x, y, image.Width, image.Height), 0, 0, image.Width, image.Height, GraphicsUnit.Pixel, a);
            }
        }
    }
}
