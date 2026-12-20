// System.Windows.Forms de la mscorlib Winlux, lot 1 (#733) : le cœur de
// Control dont tous les contrôles ont besoin. Licence GPL 3.
//
// - CreateParams, et le sous-classement des contrôles natifs de nos
//   user32/comctl32 (SetWindowLongPtr(GWLP_WNDPROC) / CallWindowProc), pour
//   que WndProc voie leurs messages ;
// - les notifications des enfants (WM_COMMAND, WM_NOTIFY, WM_CTLCOLOR*,
//   WM_DRAWITEM, WM_MEASUREITEM, WM_HSCROLL/WM_VSCROLL) renvoyées au contrôle
//   qui les a émises, sous la forme WM_REFLECT + message ;
// - souris, clavier, focus, Paint (WM_PAINT dessiné par Graphics sur notre
//   gdiplus), couleurs, Dock, Anchor et Padding, Invoke/BeginInvoke, styles
//   (ControlStyles), z-ordre et conversions de coordonnées.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Control Class » et ses membres, « CreateParams », « ControlStyles »,
// « MouseEventArgs », « KeyEventArgs », « KeyPressEventArgs »,
// « PaintEventArgs », « DockStyle », « AnchorStyles », « Padding »,
// « Control.Invoke », « Control.BeginInvoke ») et celle de l'API Win32
// (messages WM_*, PAINTSTRUCT, NMHDR, DRAWITEMSTRUCT, TrackMouseEvent).
// Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;

namespace System
{
    // Learn « IAsyncResult » : état d'une opération asynchrone. Les appels
    // BeginInvoke des délégués restent servis par le moteur (threads.rs) ;
    // Control.BeginInvoke rend sa propre implémentation (#733).
    public interface IAsyncResult
    {
        object AsyncState { get; }
        System.Threading.WaitHandle AsyncWaitHandle { get; }
        bool CompletedSynchronously { get; }
        bool IsCompleted { get; }
    }
}

namespace System.Windows.Forms
{
    // ── Types publics du cœur ──

    public class CreateParams
    {
        public string ClassName { get; set; }
        public string Caption { get; set; }
        public int Style { get; set; }
        public int ExStyle { get; set; }
        public int ClassStyle { get; set; }
        public int X { get; set; }
        public int Y { get; set; }
        public int Width { get; set; }
        public int Height { get; set; }
        public IntPtr Parent { get; set; }
        public object Param { get; set; }

        public override string ToString()
        {
            return "CreateParams {'" + ClassName + "', '" + Caption + "', 0x" + Style.ToString("x") + ", 0x"
                + ExStyle.ToString("x") + ", {" + X + ", " + Y + ", " + Width + ", " + Height + "}}";
        }
    }

    [Flags]
    public enum ControlStyles
    {
        ContainerControl = 0x1, UserPaint = 0x2, Opaque = 0x4, ResizeRedraw = 0x10, FixedWidth = 0x20,
        FixedHeight = 0x40, StandardClick = 0x100, Selectable = 0x200, UserMouse = 0x400,
        SupportsTransparentBackColor = 0x800, StandardDoubleClick = 0x1000, AllPaintingInWmPaint = 0x2000,
        CacheText = 0x4000, EnableNotifyMessage = 0x8000, DoubleBuffer = 0x10000, OptimizedDoubleBuffer = 0x20000,
        UseTextForAccessibility = 0x40000
    }

    [Flags]
    public enum MouseButtons
    {
        None = 0, Left = 0x100000, Right = 0x200000, Middle = 0x400000, XButton1 = 0x800000, XButton2 = 0x1000000
    }

    public class MouseEventArgs : EventArgs
    {
        private readonly MouseButtons _boutons;
        private readonly int _clics, _x, _y, _delta;

        public MouseEventArgs(MouseButtons button, int clicks, int x, int y, int delta)
        {
            _boutons = button; _clics = clicks; _x = x; _y = y; _delta = delta;
        }

        public MouseButtons Button { get { return _boutons; } }
        public int Clicks { get { return _clics; } }
        public int X { get { return _x; } }
        public int Y { get { return _y; } }
        public int Delta { get { return _delta; } }
        public Point Location { get { return new Point(_x, _y); } }
    }

    public delegate void MouseEventHandler(object sender, MouseEventArgs e);

    public class KeyEventArgs : EventArgs
    {
        private readonly Keys _donnees;
        private bool _traite, _supprimer;

        public KeyEventArgs(Keys keyData) { _donnees = keyData; }

        public Keys KeyData { get { return _donnees; } }
        public Keys KeyCode { get { Keys k = _donnees & Keys.KeyCode; return Enum.IsDefined(typeof(Keys), (int)k) ? k : Keys.None; } }
        public int KeyValue { get { return (int)(_donnees & Keys.KeyCode); } }
        public Keys Modifiers { get { return _donnees & Keys.Modifiers; } }
        public bool Alt { get { return (_donnees & Keys.Alt) == Keys.Alt; } }
        public bool Control { get { return (_donnees & Keys.Control) == Keys.Control; } }
        public bool Shift { get { return (_donnees & Keys.Shift) == Keys.Shift; } }
        public bool Handled { get { return _traite; } set { _traite = value; } }

        // Learn : supprimer la touche la marque aussi traitée.
        public bool SuppressKeyPress
        {
            get { return _supprimer; }
            set { _supprimer = value; _traite = value; }
        }
    }

    public delegate void KeyEventHandler(object sender, KeyEventArgs e);

    public class KeyPressEventArgs : EventArgs
    {
        private char _car;
        private bool _traite;

        public KeyPressEventArgs(char keyChar) { _car = keyChar; }

        public char KeyChar { get { return _car; } set { _car = value; } }
        public bool Handled { get { return _traite; } set { _traite = value; } }
    }

    public delegate void KeyPressEventHandler(object sender, KeyPressEventArgs e);

    public class PaintEventArgs : EventArgs, IDisposable
    {
        private readonly Graphics _g;
        private readonly Rectangle _decoupe;

        public PaintEventArgs(Graphics graphics, Rectangle clipRect)
        {
            if (graphics == null) throw new ArgumentNullException("graphics");
            _g = graphics; _decoupe = clipRect;
        }

        public Graphics Graphics { get { return _g; } }
        public Rectangle ClipRectangle { get { return _decoupe; } }
        public void Dispose() { }
    }

    public delegate void PaintEventHandler(object sender, PaintEventArgs e);

    public enum DockStyle { None = 0, Top = 1, Bottom = 2, Left = 3, Right = 4, Fill = 5 }

    [Flags]
    public enum AnchorStyles { None = 0, Top = 1, Bottom = 2, Left = 4, Right = 8 }

    public enum RightToLeft { No = 0, Yes = 1, Inherit = 2 }

    public enum ImeMode { Inherit = -1, NoControl = 0, On = 1, Off = 2, Disable = 3 }

    public enum AccessibleRole
    {
        Default = -1, None = 0, TitleBar = 1, MenuBar = 2, ScrollBar = 3, Grip = 4, Sound = 5, Cursor = 6, Caret = 7,
        Alert = 8, Window = 9, Client = 10, MenuPopup = 11, MenuItem = 12, ToolTip = 13, Application = 14, Document = 15,
        Pane = 16, Chart = 17, Dialog = 18, Border = 19, Grouping = 20, Separator = 21, ToolBar = 22, StatusBar = 23,
        Table = 24, ColumnHeader = 25, RowHeader = 26, Column = 27, Row = 28, Cell = 29, Link = 30, HelpBalloon = 31,
        Character = 32, List = 33, ListItem = 34, Outline = 35, OutlineItem = 36, PageTab = 37, PropertyPage = 38,
        Indicator = 39, Graphic = 40, StaticText = 41, Text = 42, PushButton = 43, CheckButton = 44, RadioButton = 45,
        ComboBox = 46, DropList = 47, ProgressBar = 48, Dial = 49, HotkeyField = 50, Slider = 51, SpinButton = 52,
        Diagram = 53, Animation = 54, Equation = 55, ButtonDropDown = 56, ButtonMenu = 57, ButtonDropDownGrid = 58,
        WhiteSpace = 59, PageTabList = 60, Clock = 61, SplitButton = 62, IpAddress = 63, OutlineButton = 64
    }

    public enum BorderStyle { None = 0, FixedSingle = 1, Fixed3D = 2 }

    public enum ImageLayout { None = 0, Tile = 1, Center = 2, Stretch = 3, Zoom = 4 }

    public struct Padding
    {
        public static readonly Padding Empty = new Padding(0);
        private int _l, _t, _r, _b;

        public Padding(int all) { _l = _t = _r = _b = all; }
        public Padding(int left, int top, int right, int bottom) { _l = left; _t = top; _r = right; _b = bottom; }

        public int All
        {
            get { return _l == _t && _t == _r && _r == _b ? _l : -1; }
            set { _l = _t = _r = _b = value; }
        }

        public int Left { get { return _l; } set { _l = value; } }
        public int Top { get { return _t; } set { _t = value; } }
        public int Right { get { return _r; } set { _r = value; } }
        public int Bottom { get { return _b; } set { _b = value; } }
        public int Horizontal { get { return _l + _r; } }
        public int Vertical { get { return _t + _b; } }
        public Size Size { get { return new Size(Horizontal, Vertical); } }

        public static Padding operator +(Padding a, Padding b) { return new Padding(a._l + b._l, a._t + b._t, a._r + b._r, a._b + b._b); }
        public static Padding operator -(Padding a, Padding b) { return new Padding(a._l - b._l, a._t - b._t, a._r - b._r, a._b - b._b); }
        public static bool operator ==(Padding a, Padding b) { return a._l == b._l && a._t == b._t && a._r == b._r && a._b == b._b; }
        public static bool operator !=(Padding a, Padding b) { return !(a == b); }
        public override bool Equals(object obj) { return obj is Padding && this == (Padding)obj; }
        public override int GetHashCode() { return _l ^ (_t << 8) ^ (_r << 16) ^ (_b << 24); }
        public override string ToString() { return "{Left=" + _l + ",Top=" + _t + ",Right=" + _r + ",Bottom=" + _b + "}"; }
    }

    // Learn « IMessageFilter » : voit chaque message de la file avant son envoi.
    public interface IMessageFilter
    {
        bool PreFilterMessage(ref Message m);
    }

    // Glisser-déposer : les types que les événements portent (le dépôt OLE
    // vient avec le lot 6).
    [Flags]
    public enum DragDropEffects { None = 0, Copy = 1, Move = 2, Link = 4, Scroll = unchecked((int)0x80000000), All = unchecked((int)0x80000007) }

    public interface IDataObject
    {
        object GetData(string format, bool autoConvert);
        object GetData(string format);
        object GetData(Type format);
        void SetData(string format, bool autoConvert, object data);
        void SetData(string format, object data);
        void SetData(Type format, object data);
        void SetData(object data);
        bool GetDataPresent(string format, bool autoConvert);
        bool GetDataPresent(string format);
        bool GetDataPresent(Type format);
        string[] GetFormats(bool autoConvert);
        string[] GetFormats();
    }

    public class DragEventArgs : EventArgs
    {
        private readonly IDataObject _donnees;
        private readonly int _touches, _x, _y;
        private readonly DragDropEffects _permis;
        private DragDropEffects _effet;

        public DragEventArgs(IDataObject data, int keyState, int x, int y, DragDropEffects allowedEffect, DragDropEffects effect)
        {
            _donnees = data; _touches = keyState; _x = x; _y = y; _permis = allowedEffect; _effet = effect;
        }

        public IDataObject Data { get { return _donnees; } }
        public int KeyState { get { return _touches; } }
        public int X { get { return _x; } }
        public int Y { get { return _y; } }
        public DragDropEffects AllowedEffect { get { return _permis; } }
        public DragDropEffects Effect { get { return _effet; } set { _effet = value; } }
    }

    public delegate void DragEventHandler(object sender, DragEventArgs e);

    // ── Control : le cœur ──

    public partial class Control
    {
        // Message que nous postons pour exécuter les délégués de BeginInvoke.
        private static int s_messageInvoke;
        private static int s_prochainId = 1000;
        private int _id;
        internal IntPtr _procNative;

        private ControlStyles _styles = ControlStyles.UserPaint | ControlStyles.StandardClick | ControlStyles.StandardDoubleClick
            | ControlStyles.Selectable | ControlStyles.AllPaintingInWmPaint | ControlStyles.UseTextForAccessibility;
        private Color _fond = Color.Empty, _texteCouleur = Color.Empty;
        private Image _imageFond;
        private ImageLayout _dispositionFond = ImageLayout.Tile;
        private DockStyle _dock;
        private AnchorStyles _ancre = AnchorStyles.Top | AnchorStyles.Left;
        private Padding _remplissage, _marge = new Padding(3);
        private int _distDroite = -1, _distBas = -1;
        private bool _tabStop = true;
        private int _tabIndex = -1;
        private RightToLeft _droiteAGauche = RightToLeft.Inherit;
        private bool _doubleTampon, _accepteDepot, _attente;
        private string _nomAccessible, _descriptionAccessible;
        private AccessibleRole _roleAccessible = AccessibleRole.Default;
        private bool _sourisDedans, _miseEnPageEnCours;
        private readonly Queue<EntreeInvoke> _invocations = new Queue<EntreeInvoke>();
        private int _filInterface;

        public event MouseEventHandler MouseDown, MouseUp, MouseMove, MouseClick, MouseDoubleClick, MouseWheel;
        public event EventHandler MouseEnter, MouseLeave, MouseHover, DoubleClick;
        public event KeyEventHandler KeyDown, KeyUp;
        public event KeyPressEventHandler KeyPress;
        public event EventHandler GotFocus, LostFocus, Enter, Leave, Validated;
        public event CancelEventHandler Validating;
        public event PaintEventHandler Paint;
        public event EventHandler BackColorChanged, ForeColorChanged, EnabledChanged, DockChanged, TabStopChanged,
            TabIndexChanged, ParentChanged, LocationChanged, Move, BackgroundImageChanged, RightToLeftChanged,
            PaddingChanged, MarginChanged;
        public event ControlEventHandler ControlAdded, ControlRemoved;
        public event DragEventHandler DragDrop, DragEnter, DragOver;
        public event EventHandler DragLeave;

        // ── Identité de fenêtre ──

        internal int Identifiant
        {
            get { if (_id == 0) _id = Interlocked.Increment(ref s_prochainId); return _id; }
        }

        // Learn « Control.CreateParams » : la description de la fenêtre que
        // CreateHandle crée ; une classe dérivée la modifie et la rend.
        protected virtual CreateParams CreateParams
        {
            get
            {
                CreateParams cp = new CreateParams();
                string classe = ClasseFenetre;
                cp.ClassName = string.Equals(classe, Natif.Classe, StringComparison.OrdinalIgnoreCase) ? null : classe;
                cp.Caption = _texte;
                cp.Style = StyleFenetre;
                cp.ExStyle = StyleEtendu;
                Rectangle b = BornesCreation;
                cp.X = b.X; cp.Y = b.Y; cp.Width = b.Width; cp.Height = b.Height;
                cp.Parent = _parent != null ? _parent.Handle : NiveauSuperieur ? IntPtr.Zero : Stationnement;
                return cp;
            }
        }

        // Learn : RecreateHandle détruit la fenêtre et la refait avec les
        // CreateParams du moment (et ses enfants avec elle).
        protected void RecreateHandle()
        {
            if (_handle == IntPtr.Zero) return;
            bool visible = _visible;
            IntPtr vieux = _handle;
            if (_enfants != null)
                foreach (Control c in _enfants) c.Detacher();
            lock (s_fenetres) s_fenetres.Remove(vieux);
            _handle = IntPtr.Zero;
            _procNative = IntPtr.Zero;
            Natif.DestroyWindow(vieux);
            CreateHandle();
            if (visible) Natif.ShowWindow(_handle, Natif.SW_SHOW);
        }

        // Fenêtre détruite avec son parent : on oublie la poignée.
        private void Detacher()
        {
            if (_enfants != null)
                foreach (Control c in _enfants) c.Detacher();
            if (_handle != IntPtr.Zero) lock (s_fenetres) s_fenetres.Remove(_handle);
            _handle = IntPtr.Zero;
            _procNative = IntPtr.Zero;
        }

        private void SousClasser(IntPtr h)
        {
            Natif.Inscrire();
            IntPtr avant = Natif.SetWindowLongPtrW(h, -4, Natif.Procedure);
            if (avant != IntPtr.Zero) _procNative = avant;
            // Les contrôles natifs gèrent eux-mêmes clic et dessin.
            _styles &= ~(ControlStyles.UserPaint | ControlStyles.StandardClick | ControlStyles.StandardDoubleClick);
        }

        internal bool EstNatif { get { return _procNative != IntPtr.Zero; } }

        // ── Styles (Learn « GetStyle », « SetStyle ») ──

        protected bool GetStyle(ControlStyles flag) { return (_styles & flag) == flag; }

        protected void SetStyle(ControlStyles flag, bool value)
        {
            if (value) _styles |= flag; else _styles &= ~flag;
        }

        protected virtual void UpdateStyles() { if (IsHandleCreated) Invalidate(); }

        protected virtual bool DoubleBuffered
        {
            get { return _doubleTampon; }
            set { _doubleTampon = value; SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint, value); }
        }

        // ── Messages étendus : souris, clavier, focus, dessin, reflets ──

        internal const int WM_REFLECT = 0x2000;

        // Notification d'un enfant renvoyée à lui ; vrai s'il l'a traitée.
        internal bool Refleter(IntPtr enfantHwnd, ref Message m)
        {
            if (enfantHwnd == IntPtr.Zero) return false;
            Control enfant = FromHandle(enfantHwnd);
            if (enfant == null || enfant == this) return false;
            Message r = Message.Create(enfantHwnd, WM_REFLECT + m.Msg, m.WParam, m.LParam);
            enfant.WndProc(ref r);
            m.Result = r.Result;
            return true;
        }

        private Control EnfantParId(int id)
        {
            if (_enfants == null) return null;
            foreach (Control c in _enfants) if (c._id == id) return c;
            return null;
        }

        private static int MotBas(IntPtr p) { return (short)(p.ToInt64() & 0xFFFF); }
        private static int MotHaut(IntPtr p) { return (short)((p.ToInt64() >> 16) & 0xFFFF); }

        private static MouseButtons BoutonsDe(IntPtr wparam)
        {
            long w = wparam.ToInt64();
            MouseButtons b = MouseButtons.None;
            if ((w & 0x1) != 0) b |= MouseButtons.Left;
            if ((w & 0x2) != 0) b |= MouseButtons.Right;
            if ((w & 0x10) != 0) b |= MouseButtons.Middle;
            if ((w & 0x20) != 0) b |= MouseButtons.XButton1;
            if ((w & 0x40) != 0) b |= MouseButtons.XButton2;
            return b;
        }

        // Traite les messages du cœur ; vrai s'ils sont complètement traités.
        private bool MessageEtendu(ref Message m)
        {
            int msg = m.Msg;
            if (msg == s_messageInvoke && s_messageInvoke != 0)
            {
                ExecuterInvocations();
                m.Result = IntPtr.Zero;
                return true;
            }
            switch (msg)
            {
                // Notifications des enfants, reflétées.
                case 0x004E: // WM_NOTIFY
                    if (m.LParam != IntPtr.Zero && Refleter(Marshal.ReadIntPtr(m.LParam, 0), ref m)) return true;
                    return false;
                case 0x0133: case 0x0134: case 0x0135: case 0x0136: case 0x0137: case 0x0138: // WM_CTLCOLOR*
                    if (Refleter(m.LParam, ref m) && m.Result != IntPtr.Zero) return true;
                    return false;
                case 0x0114: case 0x0115: // WM_HSCROLL, WM_VSCROLL
                    if (m.LParam != IntPtr.Zero && Refleter(m.LParam, ref m)) return true;
                    return false;
                case 0x002B: // WM_DRAWITEM : DRAWITEMSTRUCT.hwndItem à l'octet 24
                    if (m.LParam != IntPtr.Zero && m.WParam != IntPtr.Zero && Refleter(Marshal.ReadIntPtr(m.LParam, 24), ref m)) return true;
                    return false;
                case 0x002C: // WM_MEASUREITEM : l'enfant désigné par son identifiant
                    {
                        Control e = m.WParam != IntPtr.Zero ? EnfantParId((int)m.WParam.ToInt64()) : null;
                        if (e != null && e._handle != IntPtr.Zero) return Refleter(e._handle, ref m);
                        return false;
                    }

                // Menus natifs (#733, lot 5) : commande d'un menu (lParam
                // nul, mot haut 0), ouverture d'un sous-menu, menu contextuel.
                case 0x0111:
                    if (m.LParam == IntPtr.Zero && ((m.WParam.ToInt64() >> 16) & 0xFFFF) == 0 && MenusNatifs.Commande((int)(m.WParam.ToInt64() & 0xFFFF)))
                    {
                        m.Result = IntPtr.Zero;
                        return true;
                    }
                    return false;
                case 0x0117: // WM_INITMENUPOPUP
                    if (MenusNatifs.Ouverture(m.WParam)) { m.Result = IntPtr.Zero; return true; }
                    return false;
                case 0x007B: // WM_CONTEXTMENU : le contrôle le plus profond d'abord
                    if (MenuContextuel(ref m)) return true;
                    return false;

                // Reflets reçus : la base les confie aux contrôles.
                case WM_REFLECT + 0x0111: // WM_COMMAND
                    CommandeRecue((int)((m.WParam.ToInt64() >> 16) & 0xFFFF));
                    return true;
                case WM_REFLECT + 0x004E: // WM_NOTIFY
                    m.Result = IntPtr.Zero;
                    NotificationRecue(ref m);
                    return true;
                case WM_REFLECT + 0x0133: case WM_REFLECT + 0x0134: case WM_REFLECT + 0x0135:
                case WM_REFLECT + 0x0136: case WM_REFLECT + 0x0137: case WM_REFLECT + 0x0138:
                    m.Result = CouleurReflet(m.WParam);
                    return true;
                case WM_REFLECT + 0x0114: case WM_REFLECT + 0x0115:
                    DefilementRecu(ref m);
                    return true;
                case WM_REFLECT + 0x002B:
                    DessinElementRecu(ref m);
                    return true;
                case WM_REFLECT + 0x002C:
                    MesureElementRecue(ref m);
                    return true;

                // Souris.
                case 0x0200: // WM_MOUSEMOVE
                    if (!_sourisDedans)
                    {
                        _sourisDedans = true;
                        SuivreSortie();
                        OnMouseEnter(EventArgs.Empty);
                    }
                    OnMouseMove(new MouseEventArgs(BoutonsDe(m.WParam), 0, MotBas(m.LParam), MotHaut(m.LParam), 0));
                    return false;
                case 0x02A3: // WM_MOUSELEAVE
                    _sourisDedans = false;
                    OnMouseLeave(EventArgs.Empty);
                    return false;
                case 0x0201: return Bouton(ref m, MouseButtons.Left, true, false);
                case 0x0202: return Bouton(ref m, MouseButtons.Left, false, false);
                case 0x0203: return Bouton(ref m, MouseButtons.Left, true, true);
                case 0x0204: return Bouton(ref m, MouseButtons.Right, true, false);
                case 0x0205: return Bouton(ref m, MouseButtons.Right, false, false);
                case 0x0206: return Bouton(ref m, MouseButtons.Right, true, true);
                case 0x0207: return Bouton(ref m, MouseButtons.Middle, true, false);
                case 0x0208: return Bouton(ref m, MouseButtons.Middle, false, false);
                case 0x0209: return Bouton(ref m, MouseButtons.Middle, true, true);
                case 0x020A: // WM_MOUSEWHEEL : position à l'écran
                    {
                        Point p = PointToClient(new Point(MotBas(m.LParam), MotHaut(m.LParam)));
                        OnMouseWheel(new MouseEventArgs(MouseButtons.None, 0, p.X, p.Y, MotHaut(m.WParam)));
                        return false;
                    }

                // Clavier : KeyDown / KeyPress / KeyUp, et touche avalée si traitée.
                case 0x0100: case 0x0104: // WM_KEYDOWN, WM_SYSKEYDOWN
                    {
                        KeyEventArgs e = new KeyEventArgs((Keys)(int)(m.WParam.ToInt64() & 0xFFFF) | ModifierKeys);
                        // Learn « KeyPreview » : le formulaire voit la touche d'abord.
                        Form apercu = FindForm();
                        if (apercu != null && apercu != this && apercu.KeyPreview)
                        {
                            apercu.ApercuToucheBas(e);
                            if (e.Handled) { _avalerCaractere = e.SuppressKeyPress; m.Result = IntPtr.Zero; return true; }
                        }
                        OnKeyDown(e);
                        _avalerCaractere = e.SuppressKeyPress;
                        if (e.Handled) { m.Result = IntPtr.Zero; return true; }
                        return false;
                    }
                case 0x0102: case 0x0106: // WM_CHAR, WM_SYSCHAR
                    {
                        if (_avalerCaractere) { _avalerCaractere = false; m.Result = IntPtr.Zero; return true; }
                        KeyPressEventArgs e = new KeyPressEventArgs((char)(m.WParam.ToInt64() & 0xFFFF));
                        Form apercu = FindForm();
                        if (apercu != null && apercu != this && apercu.KeyPreview)
                        {
                            apercu.ApercuCaractere(e);
                            if (e.Handled) { m.Result = IntPtr.Zero; return true; }
                        }
                        OnKeyPress(e);
                        if (e.Handled) { m.Result = IntPtr.Zero; return true; }
                        if (e.KeyChar != (char)(m.WParam.ToInt64() & 0xFFFF)) m.WParam = new IntPtr(e.KeyChar);
                        return false;
                    }
                case 0x0101: case 0x0105: // WM_KEYUP, WM_SYSKEYUP
                    {
                        KeyEventArgs e = new KeyEventArgs((Keys)(int)(m.WParam.ToInt64() & 0xFFFF) | ModifierKeys);
                        Form apercu = FindForm();
                        if (apercu != null && apercu != this && apercu.KeyPreview)
                        {
                            apercu.ApercuToucheHaut(e);
                            if (e.Handled) { m.Result = IntPtr.Zero; return true; }
                        }
                        OnKeyUp(e);
                        if (e.Handled) { m.Result = IntPtr.Zero; return true; }
                        return false;
                    }

                // Focus.
                case 0x0007: // WM_SETFOCUS
                    DefWndProc(ref m);
                    OnGotFocus(EventArgs.Empty);
                    OnEnter(EventArgs.Empty);
                    return true;
                case 0x0008: // WM_KILLFOCUS
                    DefWndProc(ref m);
                    OnLostFocus(EventArgs.Empty);
                    OnLeave(EventArgs.Empty);
                    return true;

                // Curseur du contrôle (Cursor, UseWaitCursor) sur sa zone cliente.
                case 0x0020: // WM_SETCURSOR
                    if (m.WParam == _handle && (m.LParam.ToInt64() & 0xFFFF) == 1 && (_curseur != null || _attente))
                    {
                        (_attente ? Cursors.WaitCursor : _curseur).Poser();
                        m.Result = new IntPtr(1);
                        return true;
                    }
                    return false;

                // Déplacement.
                case 0x0003: // WM_MOVE
                    LireBornes2();
                    OnLocationChanged(EventArgs.Empty);
                    return false;

                // Dessin de nos propres fenêtres.
                case 0x0014: // WM_ERASEBKGND
                    if (EstNatif) return false;
                    if (GetStyle(ControlStyles.AllPaintingInWmPaint) && GetStyle(ControlStyles.UserPaint))
                    {
                        m.Result = new IntPtr(1);
                        return true;
                    }
                    PeindreFondGdi(m.WParam);
                    m.Result = new IntPtr(1);
                    return true;
                case 0x000F: // WM_PAINT
                    if (EstNatif || !GetStyle(ControlStyles.UserPaint)) return false;
                    Peindre();
                    m.Result = IntPtr.Zero;
                    return true;
            }
            return false;
        }

        private bool _avalerCaractere;

        private bool Bouton(ref Message m, MouseButtons b, bool bas, bool double_)
        {
            int x = MotBas(m.LParam), y = MotHaut(m.LParam);
            if (bas)
            {
                if (double_)
                {
                    if (GetStyle(ControlStyles.StandardDoubleClick))
                    {
                        OnDoubleClick(EventArgs.Empty);
                        OnMouseDoubleClick(new MouseEventArgs(b, 2, x, y, 0));
                    }
                }
                if (!EstNatif && GetStyle(ControlStyles.Selectable) && CanSelect && b == MouseButtons.Left) Focus();
                OnMouseDown(new MouseEventArgs(b, double_ ? 2 : 1, x, y, 0));
                if (!EstNatif) Natif.SetCapture(_handle);
            }
            else
            {
                if (!EstNatif) Natif.ReleaseCapture();
                bool dedans = x >= 0 && y >= 0 && x < Width && y < Height;
                if (dedans && GetStyle(ControlStyles.StandardClick))
                {
                    OnClick(new MouseEventArgs(b, 1, x, y, 0));
                    OnMouseClick(new MouseEventArgs(b, 1, x, y, 0));
                }
                OnMouseUp(new MouseEventArgs(b, 1, x, y, 0));
            }
            return false;
        }

        // TRACKMOUSEEVENT : cbSize, dwFlags (TME_LEAVE 2), hwndTrack, dwHoverTime.
        private void SuivreSortie()
        {
            IntPtr t = Marshal.AllocHGlobal(24);
            Marshal.WriteInt32(t, 0, 24);
            Marshal.WriteInt32(t, 4, 2);
            Marshal.WriteIntPtr(t, 8, _handle);
            Marshal.WriteInt32(t, 16, 0);
            Natif.TrackMouseEvent(t);
            Marshal.FreeHGlobal(t);
        }

        private void LireBornes2()
        {
            if (_handle == IntPtr.Zero || _parent == null) return;
            Rectangle r = Natif.Rect(_handle, false);
            Point p = _parent.PointToClient(r.Location);
            _x = p.X; _y = p.Y;
        }

        // Fond plein de BackColor, par GDI (WM_ERASEBKGND).
        private void PeindreFondGdi(IntPtr hdc)
        {
            Color c = BackColor;
            IntPtr r = Marshal.AllocHGlobal(16);
            Size s = ClientSize;
            Marshal.WriteInt32(r, 0, 0); Marshal.WriteInt32(r, 4, 0);
            Marshal.WriteInt32(r, 8, s.Width); Marshal.WriteInt32(r, 12, s.Height);
            IntPtr pinceau = Natif.CreateSolidBrush(ColorTranslator.ToWin32(c));
            Natif.FillRect(hdc, r, pinceau);
            Natif.DeleteObject(pinceau);
            Marshal.FreeHGlobal(r);
        }

        // PAINTSTRUCT (72 octets en 64 bits) : hdc, fErase, rcPaint à l'octet 12.
        private void Peindre()
        {
            IntPtr ps = Marshal.AllocHGlobal(72);
            try
            {
                IntPtr hdc = Natif.BeginPaint(_handle, ps);
                Rectangle zone = new Rectangle(Marshal.ReadInt32(ps, 12), Marshal.ReadInt32(ps, 16),
                    Marshal.ReadInt32(ps, 20) - Marshal.ReadInt32(ps, 12), Marshal.ReadInt32(ps, 24) - Marshal.ReadInt32(ps, 16));
                if (hdc != IntPtr.Zero)
                {
                    using (Graphics g = Graphics.FromHdc(hdc))
                    {
                        PaintEventArgs e = new PaintEventArgs(g, zone);
                        if (GetStyle(ControlStyles.AllPaintingInWmPaint) && !GetStyle(ControlStyles.Opaque)) OnPaintBackground(e);
                        OnPaint(e);
                    }
                }
                Natif.EndPaint(_handle, ps);
            }
            finally { Marshal.FreeHGlobal(ps); }
        }

        // Points d'accroche des contrôles pour les reflets.
        internal virtual void NotificationRecue(ref Message m) { }
        internal virtual void DefilementRecu(ref Message m) { }
        internal virtual void DessinElementRecu(ref Message m) { }
        internal virtual void MesureElementRecue(ref Message m) { }

        // WM_CTLCOLOR* : couleurs du contrôle quand le programme les a posées.
        private IntPtr _pinceauFond;
        private Color _couleurPinceau;

        internal virtual IntPtr CouleurReflet(IntPtr hdc)
        {
            if (_fond.IsEmpty && _texteCouleur.IsEmpty) return IntPtr.Zero;
            Color fond = BackColor;
            Natif.SetTextColor(hdc, ColorTranslator.ToWin32(ForeColor));
            Natif.SetBkColor(hdc, ColorTranslator.ToWin32(fond));
            if (_pinceauFond == IntPtr.Zero || _couleurPinceau != fond)
            {
                if (_pinceauFond != IntPtr.Zero) Natif.DeleteObject(_pinceauFond);
                _pinceauFond = Natif.CreateSolidBrush(ColorTranslator.ToWin32(fond));
                _couleurPinceau = fond;
            }
            return _pinceauFond;
        }

        // ── Méthodes « On… » (Learn) ──

        protected virtual void OnMouseDown(MouseEventArgs e) { MouseEventHandler h = MouseDown; if (h != null) h(this, e); }
        protected virtual void OnMouseUp(MouseEventArgs e) { MouseEventHandler h = MouseUp; if (h != null) h(this, e); }
        protected virtual void OnMouseMove(MouseEventArgs e) { MouseEventHandler h = MouseMove; if (h != null) h(this, e); }
        protected virtual void OnMouseClick(MouseEventArgs e) { MouseEventHandler h = MouseClick; if (h != null) h(this, e); }
        protected virtual void OnMouseDoubleClick(MouseEventArgs e) { MouseEventHandler h = MouseDoubleClick; if (h != null) h(this, e); }
        protected virtual void OnMouseWheel(MouseEventArgs e) { MouseEventHandler h = MouseWheel; if (h != null) h(this, e); }
        protected virtual void OnMouseEnter(EventArgs e) { EventHandler h = MouseEnter; if (h != null) h(this, e); }
        protected virtual void OnMouseLeave(EventArgs e) { EventHandler h = MouseLeave; if (h != null) h(this, e); }
        protected virtual void OnMouseHover(EventArgs e) { EventHandler h = MouseHover; if (h != null) h(this, e); }
        protected virtual void OnDoubleClick(EventArgs e) { EventHandler h = DoubleClick; if (h != null) h(this, e); }
        protected virtual void OnKeyDown(KeyEventArgs e) { KeyEventHandler h = KeyDown; if (h != null) h(this, e); }
        protected virtual void OnKeyUp(KeyEventArgs e) { KeyEventHandler h = KeyUp; if (h != null) h(this, e); }
        protected virtual void OnKeyPress(KeyPressEventArgs e) { KeyPressEventHandler h = KeyPress; if (h != null) h(this, e); }
        protected virtual void OnGotFocus(EventArgs e) { EventHandler h = GotFocus; if (h != null) h(this, e); }
        protected virtual void OnLostFocus(EventArgs e) { EventHandler h = LostFocus; if (h != null) h(this, e); }
        protected virtual void OnEnter(EventArgs e) { EventHandler h = Enter; if (h != null) h(this, e); }
        protected virtual void OnLeave(EventArgs e) { EventHandler h = Leave; if (h != null) h(this, e); }
        protected virtual void OnValidating(CancelEventArgs e) { CancelEventHandler h = Validating; if (h != null) h(this, e); }
        protected virtual void OnValidated(EventArgs e) { EventHandler h = Validated; if (h != null) h(this, e); }
        protected virtual void OnPaint(PaintEventArgs e) { PaintEventHandler h = Paint; if (h != null) h(this, e); }
        protected virtual void OnEnabledChanged(EventArgs e) { EventHandler h = EnabledChanged; if (h != null) h(this, e); }
        protected virtual void OnTabStopChanged(EventArgs e) { EventHandler h = TabStopChanged; if (h != null) h(this, e); }
        protected virtual void OnTabIndexChanged(EventArgs e) { EventHandler h = TabIndexChanged; if (h != null) h(this, e); }
        protected virtual void OnDockChanged(EventArgs e) { EventHandler h = DockChanged; if (h != null) h(this, e); }
        protected virtual void OnLocationChanged(EventArgs e)
        {
            EventHandler h = LocationChanged; if (h != null) h(this, e);
            EventHandler mv = Move; if (mv != null) mv(this, e);
        }
        protected virtual void OnParentChanged(EventArgs e) { EventHandler h = ParentChanged; if (h != null) h(this, e); }
        protected virtual void OnRightToLeftChanged(EventArgs e) { EventHandler h = RightToLeftChanged; if (h != null) h(this, e); }
        protected virtual void OnPaddingChanged(EventArgs e) { EventHandler h = PaddingChanged; if (h != null) h(this, e); }
        protected virtual void OnBackgroundImageChanged(EventArgs e) { EventHandler h = BackgroundImageChanged; if (h != null) h(this, e); }
        protected virtual void OnControlAdded(ControlEventArgs e) { ControlEventHandler h = ControlAdded; if (h != null) h(this, e); }
        protected virtual void OnControlRemoved(ControlEventArgs e) { ControlEventHandler h = ControlRemoved; if (h != null) h(this, e); }
        protected virtual void OnDragDrop(DragEventArgs drgevent) { DragEventHandler h = DragDrop; if (h != null) h(this, drgevent); }
        protected virtual void OnDragEnter(DragEventArgs drgevent) { DragEventHandler h = DragEnter; if (h != null) h(this, drgevent); }
        protected virtual void OnDragOver(DragEventArgs drgevent) { DragEventHandler h = DragOver; if (h != null) h(this, drgevent); }
        protected virtual void OnDragLeave(EventArgs e) { EventHandler h = DragLeave; if (h != null) h(this, e); }

        // Learn « OnPaintBackground » : le fond (couleur puis image).
        protected virtual void OnPaintBackground(PaintEventArgs pevent)
        {
            Color c = BackColor;
            Rectangle r = ClientRectangle;
            if (c.A == 255 || c.IsSystemColor)
            {
                using (SolidBrush b = new SolidBrush(c)) pevent.Graphics.FillRectangle(b, r);
            }
            if (_imageFond != null)
            {
                if (_dispositionFond == ImageLayout.Stretch) pevent.Graphics.DrawImage(_imageFond, r);
                else if (_dispositionFond == ImageLayout.Center)
                    pevent.Graphics.DrawImage(_imageFond, (r.Width - _imageFond.Width) / 2, (r.Height - _imageFond.Height) / 2);
                else if (_dispositionFond == ImageLayout.Tile)
                {
                    for (int y = 0; y < r.Height; y += Math.Max(1, _imageFond.Height))
                        for (int x = 0; x < r.Width; x += Math.Max(1, _imageFond.Width))
                            pevent.Graphics.DrawImage(_imageFond, x, y, _imageFond.Width, _imageFond.Height);
                }
                else pevent.Graphics.DrawImage(_imageFond, 0, 0, _imageFond.Width, _imageFond.Height);
            }
        }

        // Clic avec position (StandardClick) : Learn passe un MouseEventArgs.
        // ── Couleurs (ambiantes, Learn) ──

        internal void ApercuToucheBas(KeyEventArgs e) { OnKeyDown(e); }
        internal void ApercuToucheHaut(KeyEventArgs e) { OnKeyUp(e); }
        internal void ApercuCaractere(KeyPressEventArgs e) { OnKeyPress(e); }

        internal bool FondPose { get { return !_fond.IsEmpty; } }
        internal bool TextePose { get { return !_texteCouleur.IsEmpty; } }

        public static Color DefaultBackColor { get { return SystemColors.Control; } }
        public static Color DefaultForeColor { get { return SystemColors.ControlText; } }

        public virtual Color BackColor
        {
            get
            {
                if (!_fond.IsEmpty) return _fond;
                if (_parent != null && !(this is Form)) return _parent.BackColor;
                return DefaultBackColor;
            }
            set
            {
                if (value == _fond) return;
                _fond = value;
                OnBackColorChanged(EventArgs.Empty);
            }
        }

        public virtual Color ForeColor
        {
            get
            {
                if (!_texteCouleur.IsEmpty) return _texteCouleur;
                if (_parent != null) return _parent.ForeColor;
                return DefaultForeColor;
            }
            set
            {
                if (value == _texteCouleur) return;
                _texteCouleur = value;
                OnForeColorChanged(EventArgs.Empty);
            }
        }

        protected virtual void OnBackColorChanged(EventArgs e)
        {
            if (IsHandleCreated) Invalidate(true);
            EventHandler h = BackColorChanged; if (h != null) h(this, e);
            if (_enfants != null)
                foreach (Control c in _enfants) if (!c.FondPose) c.OnParentBackColorChanged(e);
        }

        protected virtual void OnForeColorChanged(EventArgs e)
        {
            if (IsHandleCreated) Invalidate(true);
            EventHandler h = ForeColorChanged; if (h != null) h(this, e);
            if (_enfants != null)
                foreach (Control c in _enfants) if (!c.TextePose) c.OnParentForeColorChanged(e);
        }

        protected virtual void OnParentBackColorChanged(EventArgs e) { OnBackColorChanged(e); }
        protected virtual void OnParentForeColorChanged(EventArgs e) { OnForeColorChanged(e); }

        public virtual void ResetBackColor() { BackColor = Color.Empty; }
        public virtual void ResetForeColor() { ForeColor = Color.Empty; }
        public virtual void ResetFont() { Font = null; }
        public virtual void ResetText() { Text = ""; }

        public virtual Image BackgroundImage
        {
            get { return _imageFond; }
            set { if (_imageFond == value) return; _imageFond = value; if (IsHandleCreated) Invalidate(); OnBackgroundImageChanged(EventArgs.Empty); }
        }

        public virtual ImageLayout BackgroundImageLayout
        {
            get { return _dispositionFond; }
            set { _dispositionFond = value; if (IsHandleCreated) Invalidate(); }
        }

        // ── Dessin ──

        public void Invalidate() { Invalidate(false); }

        public void Invalidate(bool invalidateChildren)
        {
            if (_handle == IntPtr.Zero) return;
            Natif.InvalidateRect(_handle, IntPtr.Zero, true);
            if (invalidateChildren && _enfants != null)
                foreach (Control c in _enfants) c.Invalidate(true);
        }

        public void Invalidate(Rectangle rc) { Invalidate(rc, false); }

        public void Invalidate(Rectangle rc, bool invalidateChildren)
        {
            if (_handle == IntPtr.Zero) return;
            IntPtr r = Marshal.AllocHGlobal(16);
            Marshal.WriteInt32(r, 0, rc.X); Marshal.WriteInt32(r, 4, rc.Y);
            Marshal.WriteInt32(r, 8, rc.Right); Marshal.WriteInt32(r, 12, rc.Bottom);
            Natif.InvalidateRect(_handle, r, true);
            Marshal.FreeHGlobal(r);
            if (invalidateChildren && _enfants != null)
                foreach (Control c in _enfants) c.Invalidate(true);
        }

        public void Invalidate(Region region) { Invalidate(); }
        public void Update() { if (_handle != IntPtr.Zero) Natif.UpdateWindow(_handle); }
        public virtual void Refresh() { Invalidate(true); Update(); }

        public Graphics CreateGraphics() { return Graphics.FromHwnd(Handle); }

        // ── Focus et sélection ──

        public bool CanFocus { get { return IsHandleCreated && Natif.IsWindowVisible(_handle) && Natif.IsWindowEnabled(_handle); } }
        public bool CanSelect { get { return GetStyle(ControlStyles.Selectable) && Enabled && Visible; } }

        public bool ContainsFocus
        {
            get
            {
                if (_handle == IntPtr.Zero) return false;
                IntPtr f = Natif.GetFocus();
                return f != IntPtr.Zero && (f == _handle || Natif.IsChild(_handle, f));
            }
        }

        public bool Focus()
        {
            if (!CanFocus) return false;
            Natif.SetFocus(_handle);
            return Focused;
        }

        public void Select() { if (CanSelect) Focus(); }

        protected virtual void Select(bool directed, bool forward) { Select(); }

        public bool SelectNextControl(Control ctl, bool forward, bool tabStopOnly, bool nested, bool wrap)
        {
            List<Control> liste = new List<Control>();
            Collecter(this, liste, tabStopOnly, nested);
            if (liste.Count == 0) return false;
            int i = ctl != null ? liste.IndexOf(ctl) : -1;
            for (int n = 0; n < liste.Count; n++)
            {
                i += forward ? 1 : -1;
                if (i >= liste.Count) { if (!wrap) return false; i = 0; }
                if (i < 0) { if (!wrap) return false; i = liste.Count - 1; }
                if (liste[i].CanSelect) { liste[i].Select(); return true; }
            }
            return false;
        }

        private static void Collecter(Control c, List<Control> liste, bool tabStopOnly, bool nested)
        {
            if (c._enfants == null) return;
            List<Control> enfants = new List<Control>();
            foreach (Control e in c._enfants) enfants.Add(e);
            enfants.Sort(delegate (Control a, Control b) { return a.TabIndex.CompareTo(b.TabIndex); });
            foreach (Control e in enfants)
            {
                if (!tabStopOnly || e.TabStop) liste.Add(e);
                if (nested) Collecter(e, liste, tabStopOnly, true);
            }
        }

        internal virtual bool TabStopEffectif { get { return false; } }

        public bool TabStop
        {
            get { return _tabStop; }
            set
            {
                if (value == _tabStop) return;
                _tabStop = value;
                if (_handle != IntPtr.Zero)
                {
                    int s = Natif.GetWindowLongW(_handle, Natif.GWL_STYLE);
                    Natif.SetWindowLongW(_handle, Natif.GWL_STYLE, value ? s | 0x00010000 : s & ~0x00010000);
                }
                OnTabStopChanged(EventArgs.Empty);
            }
        }

        public int TabIndex
        {
            get
            {
                if (_tabIndex >= 0) return _tabIndex;
                return _parent != null ? _parent.Controls.IndexOf(this) : 0;
            }
            set
            {
                if (value < 0) throw new ArgumentOutOfRangeException("TabIndex");
                if (value == _tabIndex) return;
                _tabIndex = value;
                OnTabIndexChanged(EventArgs.Empty);
            }
        }

        // ── Coordonnées et z-ordre ──

        public Point PointToClient(Point p)
        {
            IntPtr pt = Marshal.AllocHGlobal(8);
            Marshal.WriteInt32(pt, 0, p.X); Marshal.WriteInt32(pt, 4, p.Y);
            Natif.ScreenToClient(Handle, pt);
            Point r = new Point(Marshal.ReadInt32(pt, 0), Marshal.ReadInt32(pt, 4));
            Marshal.FreeHGlobal(pt);
            return r;
        }

        public Point PointToScreen(Point p)
        {
            IntPtr pt = Marshal.AllocHGlobal(8);
            Marshal.WriteInt32(pt, 0, p.X); Marshal.WriteInt32(pt, 4, p.Y);
            Natif.ClientToScreen(Handle, pt);
            Point r = new Point(Marshal.ReadInt32(pt, 0), Marshal.ReadInt32(pt, 4));
            Marshal.FreeHGlobal(pt);
            return r;
        }

        public Rectangle RectangleToScreen(Rectangle r) { return new Rectangle(PointToScreen(r.Location), r.Size); }
        public Rectangle RectangleToClient(Rectangle r) { return new Rectangle(PointToClient(r.Location), r.Size); }

        public static Point MousePosition
        {
            get
            {
                IntPtr pt = Marshal.AllocHGlobal(8);
                Natif.GetCursorPos(pt);
                Point r = new Point(Marshal.ReadInt32(pt, 0), Marshal.ReadInt32(pt, 4));
                Marshal.FreeHGlobal(pt);
                return r;
            }
        }

        public static MouseButtons MouseButtons
        {
            get
            {
                MouseButtons b = MouseButtons.None;
                if (Natif.GetKeyState(1) < 0) b |= MouseButtons.Left;
                if (Natif.GetKeyState(2) < 0) b |= MouseButtons.Right;
                if (Natif.GetKeyState(4) < 0) b |= MouseButtons.Middle;
                return b;
            }
        }

        // Learn : en haut du z-ordre = au début de la collection du parent.
        public void BringToFront()
        {
            if (_parent != null) _parent.Controls.SetChildIndex(this, 0);
            else if (_handle != IntPtr.Zero) Natif.SetWindowPos(_handle, IntPtr.Zero, 0, 0, 0, 0, Natif.SWP_NOMOVE | Natif.SWP_NOSIZE);
        }

        public void SendToBack()
        {
            if (_parent != null) _parent.Controls.SetChildIndex(this, -1);
            else if (_handle != IntPtr.Zero) Natif.SetWindowPos(_handle, new IntPtr(1), 0, 0, 0, 0, Natif.SWP_NOMOVE | Natif.SWP_NOSIZE | Natif.SWP_NOACTIVATE);
        }

        internal void PlacerDansZOrdre(Control avant)
        {
            if (_handle == IntPtr.Zero) return;
            IntPtr apres = avant != null && avant._handle != IntPtr.Zero ? avant._handle : IntPtr.Zero;
            Natif.SetWindowPos(_handle, apres, 0, 0, 0, 0, Natif.SWP_NOMOVE | Natif.SWP_NOSIZE | Natif.SWP_NOACTIVATE);
        }

        public Control TopLevelControl
        {
            get
            {
                Control c = this;
                while (c._parent != null) c = c._parent;
                return c is Form || c._parent == null && c.IsHandleCreated ? c : null;
            }
        }

        public Control GetChildAtPoint(Point pt)
        {
            if (_enfants == null) return null;
            foreach (Control c in _enfants)
                if (c.Visible && c.Bounds.Contains(pt.X, pt.Y)) return c;
            return null;
        }

        public Control GetNextControl(Control ctl, bool forward)
        {
            List<Control> liste = new List<Control>();
            Collecter(this, liste, false, true);
            int i = ctl != null ? liste.IndexOf(ctl) : -1;
            i += forward ? 1 : -1;
            return i >= 0 && i < liste.Count ? liste[i] : null;
        }

        public bool Contains(Control ctl)
        {
            for (Control c = ctl; c != null; c = c._parent)
                if (c._parent == this) return true;
            return false;
        }

        // ── Divers (Learn) ──

        public virtual RightToLeft RightToLeft
        {
            get
            {
                if (_droiteAGauche != RightToLeft.Inherit) return _droiteAGauche;
                return _parent != null ? _parent.RightToLeft : RightToLeft.No;
            }
            set
            {
                if (value == _droiteAGauche) return;
                _droiteAGauche = value;
                OnRightToLeftChanged(EventArgs.Empty);
            }
        }

        public virtual bool AllowDrop { get { return _accepteDepot; } set { _accepteDepot = value; } }
        public bool UseWaitCursor { get { return _attente; } set { _attente = value; } }
        public string AccessibleName { get { return _nomAccessible; } set { _nomAccessible = value; } }
        public string AccessibleDescription { get { return _descriptionAccessible; } set { _descriptionAccessible = value; } }
        public AccessibleRole AccessibleRole { get { return _roleAccessible; } set { _roleAccessible = value; } }
        public virtual ImeMode ImeMode { get { return ImeMode.NoControl; } set { } }
        public bool CausesValidation { get; set; }
        public virtual bool Capture
        {
            get { return _handle != IntPtr.Zero && Natif.GetCapture() == _handle; }
            set { if (value) Natif.SetCapture(Handle); else if (Capture) Natif.ReleaseCapture(); }
        }

        public virtual Cursor Cursor { get { return _curseur ?? Cursors.Default; } set { _curseur = value; } }
        private Cursor _curseur;

        public bool InvokeRequired
        {
            get
            {
                Control c = this;
                while (c != null && c._handle == IntPtr.Zero) c = c._parent;
                if (c == null) return false;
                return Natif.GetWindowThreadProcessId(c._handle, IntPtr.Zero) != Natif.GetCurrentThreadId();
            }
        }

        public bool IsMirrored { get { return false; } }

        // Learn « DoDragDrop » : le dépôt OLE arrive avec le lot 6 ; sans
        // lui, rien n'est déposé.
        public DragDropEffects DoDragDrop(object data, DragDropEffects allowedEffects) { return DragDropEffects.None; }

        // ── Dock, Anchor, Padding, Margin (mise en page par défaut, Learn) ──

        public virtual DockStyle Dock
        {
            get { return _dock; }
            set
            {
                if (value == _dock) return;
                _dock = value;
                if (value != DockStyle.None) _ancre = AnchorStyles.Top | AnchorStyles.Left;
                if (_parent != null) _parent.PerformLayout(this, "Dock");
                OnDockChanged(EventArgs.Empty);
            }
        }

        public virtual AnchorStyles Anchor
        {
            get { return _ancre; }
            set
            {
                _ancre = value;
                if (value != (AnchorStyles.Top | AnchorStyles.Left)) _dock = DockStyle.None;
                NoterAncre();
            }
        }

        public Padding Padding
        {
            get { return _remplissage; }
            set
            {
                if (value == _remplissage) return;
                _remplissage = value;
                PerformLayout(this, "Padding");
                OnPaddingChanged(EventArgs.Empty);
            }
        }

        public Padding Margin
        {
            get { return _marge; }
            set
            {
                if (value == _marge) return;
                _marge = value;
                EventHandler h = MarginChanged; if (h != null) h(this, EventArgs.Empty);
            }
        }

        protected virtual Padding DefaultPadding { get { return Padding.Empty; } }
        protected virtual Padding DefaultMargin { get { return new Padding(3); } }

        // Learn : la zone cliente moins le Padding.
        public virtual Rectangle DisplayRectangle
        {
            get
            {
                Size s = ClientSize;
                return new Rectangle(_remplissage.Left, _remplissage.Top,
                    Math.Max(0, s.Width - _remplissage.Horizontal), Math.Max(0, s.Height - _remplissage.Vertical));
            }
        }

        // Distances aux bords droit et bas du parent, retenues pour Anchor.
        internal void NoterAncre()
        {
            if (_parent == null || _miseEnPageEnCours) return;
            Rectangle d = _parent.DisplayRectangle;
            _distDroite = d.Right - (_x + _l);
            _distBas = d.Bottom - (_y + _h);
        }

        // Mise en page par défaut, appelée par OnLayout : Dock dans l'ordre
        // inverse du z-ordre (le dernier de la collection d'abord), puis
        // Anchor par les distances retenues.
        internal void MiseEnPageParDefaut()
        {
            if (_enfants == null || _enfants.Count == 0) return;
            Rectangle reste = DisplayRectangle;
            for (int i = _enfants.Count - 1; i >= 0; i--)
            {
                Control c = _enfants[i];
                if (!c._visible || c._dock == DockStyle.None) continue;
                c._miseEnPageEnCours = true;
                try
                {
                    switch (c._dock)
                    {
                        case DockStyle.Top:
                            c.SetBounds(reste.X, reste.Y, reste.Width, c._h);
                            reste = new Rectangle(reste.X, reste.Y + c._h, reste.Width, Math.Max(0, reste.Height - c._h));
                            break;
                        case DockStyle.Bottom:
                            c.SetBounds(reste.X, reste.Bottom - c._h, reste.Width, c._h);
                            reste = new Rectangle(reste.X, reste.Y, reste.Width, Math.Max(0, reste.Height - c._h));
                            break;
                        case DockStyle.Left:
                            c.SetBounds(reste.X, reste.Y, c._l, reste.Height);
                            reste = new Rectangle(reste.X + c._l, reste.Y, Math.Max(0, reste.Width - c._l), reste.Height);
                            break;
                        case DockStyle.Right:
                            c.SetBounds(reste.Right - c._l, reste.Y, c._l, reste.Height);
                            reste = new Rectangle(reste.X, reste.Y, Math.Max(0, reste.Width - c._l), reste.Height);
                            break;
                        case DockStyle.Fill:
                            c.SetBounds(reste.X, reste.Y, reste.Width, reste.Height);
                            break;
                    }
                }
                finally { c._miseEnPageEnCours = false; }
            }
            Rectangle d = DisplayRectangle;
            foreach (Control c in _enfants)
            {
                if (c._dock != DockStyle.None || c._distDroite < 0 && c._distBas < 0) continue;
                AnchorStyles a = c._ancre;
                if ((a & (AnchorStyles.Right | AnchorStyles.Bottom)) == 0) continue;
                int x = c._x, y = c._y, l = c._l, h = c._h;
                if ((a & AnchorStyles.Right) != 0)
                {
                    if ((a & AnchorStyles.Left) != 0) l = Math.Max(0, d.Right - c._distDroite - x);
                    else x = d.Right - c._distDroite - l;
                }
                if ((a & AnchorStyles.Bottom) != 0)
                {
                    if ((a & AnchorStyles.Top) != 0) h = Math.Max(0, d.Bottom - c._distBas - y);
                    else y = d.Bottom - c._distBas - h;
                }
                c._miseEnPageEnCours = true;
                try { c.SetBounds(x, y, l, h); }
                finally { c._miseEnPageEnCours = false; }
            }
        }

        internal bool MiseEnPageEnCours { get { return _miseEnPageEnCours; } }

        internal void SignalerAjout(Control c) { c.OnParentChanged(EventArgs.Empty); OnControlAdded(new ControlEventArgs(c)); }
        internal void SignalerRetrait(Control c) { c.OnParentChanged(EventArgs.Empty); OnControlRemoved(new ControlEventArgs(c)); }

        // ── Invoke / BeginInvoke (Learn) ──

        private sealed class EntreeInvoke : IAsyncResult
        {
            public Delegate Methode;
            public object[] Arguments;
            public object Resultat;
            public Exception Erreur;
            public readonly ManualResetEvent Fini = new ManualResetEvent(false);
            public bool Termine;

            public object AsyncState { get { return null; } }
            public WaitHandle AsyncWaitHandle { get { return Fini; } }
            public bool CompletedSynchronously { get { return false; } }
            public bool IsCompleted { get { return Termine; } }
        }

        private Control FenetreInvoke
        {
            get
            {
                Control c = this;
                while (c != null && c._handle == IntPtr.Zero) c = c._parent;
                if (c == null) throw new InvalidOperationException("Invoke or BeginInvoke cannot be called on a control until the window handle has been created.");
                return c;
            }
        }

        public IAsyncResult BeginInvoke(Delegate method) { return BeginInvoke(method, null); }

        public IAsyncResult BeginInvoke(Delegate method, params object[] args)
        {
            if (method == null) throw new ArgumentNullException("method");
            Control c = FenetreInvoke;
            if (s_messageInvoke == 0) s_messageInvoke = Natif.RegisterWindowMessageW("WinluxWindowsFormsInvoke");
            EntreeInvoke e = new EntreeInvoke();
            e.Methode = method;
            e.Arguments = args;
            lock (c._invocations) c._invocations.Enqueue(e);
            Natif.PostMessageW(c._handle, s_messageInvoke, IntPtr.Zero, IntPtr.Zero);
            return e;
        }

        public object EndInvoke(IAsyncResult asyncResult)
        {
            EntreeInvoke e = asyncResult as EntreeInvoke;
            if (e == null) throw new ArgumentException("asyncResult");
            if (!e.Termine)
            {
                // Sur le fil de l'interface, attendre bloquerait : on exécute.
                if (!InvokeRequired) FenetreInvoke.ExecuterInvocations();
                else e.Fini.WaitOne();
            }
            if (e.Erreur != null) throw e.Erreur;
            return e.Resultat;
        }

        public object Invoke(Delegate method) { return Invoke(method, null); }

        public object Invoke(Delegate method, params object[] args)
        {
            if (method == null) throw new ArgumentNullException("method");
            if (!InvokeRequired) return Appeler(method, args);
            return EndInvoke(BeginInvoke(method, args));
        }

        private static object Appeler(Delegate method, object[] args)
        {
            EventHandler eh = method as EventHandler;
            if (eh != null && (args == null || args.Length == 0)) { eh(null, EventArgs.Empty); return null; }
            MethodInvoker mi = method as MethodInvoker;
            if (mi != null) { mi(); return null; }
            return method.DynamicInvoke(args);
        }

        private void ExecuterInvocations()
        {
            while (true)
            {
                EntreeInvoke e;
                lock (_invocations)
                {
                    if (_invocations.Count == 0) return;
                    e = _invocations.Dequeue();
                }
                try { e.Resultat = Appeler(e.Methode, e.Arguments); }
                catch (Exception ex) { e.Erreur = ex; }
                e.Termine = true;
                e.Fini.Set();
            }
        }
    }

    public delegate void MethodInvoker();

    public class ControlEventArgs : EventArgs
    {
        private readonly Control _c;
        public ControlEventArgs(Control control) { _c = control; }
        public Control Control { get { return _c; } }
    }

    public delegate void ControlEventHandler(object sender, ControlEventArgs e);
}
