// System.Windows.Forms de la mscorlib Winlux, mur 1 (#2764, suivi #2752) :
// Application, Control, ScrollableControl, ContainerControl et Form de base,
// sur de vraies fenêtres Win32 créées par nos user32 (P/Invoke), et les
// structures de System.Drawing qu'elles emploient (Point, Size, SizeF,
// Rectangle). Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Application Class », « Control Class », « Form Class », « Form.Shown »,
// « Form.FormClosing », « FormBorderStyle », « FormStartPosition »,
// « CloseReason », « Message Structure », « System.Drawing.Size »…) et celle
// de l'API Win32 (RegisterClassExW, CreateWindowExW, AdjustWindowRectEx,
// GetMessageW…) ; aucun code de Microsoft, de Mono ou de Wine.
//
// Mur 5a (#2795) : AutoSize, taille préférée, tailles minimale et maximale,
// commandes des contrôles enfants (WM_COMMAND), touches (PreProcessMessage,
// ProcessCmdKey, ProcessDialogKey), AcceptButton et CancelButton ; Label,
// Button et ProgressBar sont dans Controles.cs. Mur 5b (#2801) : Control.Font
// (ambiante, WM_SETFONT), Control.Scale et la mise à l'échelle automatique de
// ContainerControl (AutoScaleMode, AutoScaleDimensions) ; Font est dans
// Dessin.cs. Mur 5c (#2807) : Form.Icon et Application.ProductVersion ;
// Icon et Clipboard sont dans Icones.cs.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Reflection;
using System.Runtime.InteropServices;

namespace System.Drawing
{
    public partial struct Point
    {
        public static readonly Point Empty = new Point();
        private int _x, _y;
        public Point(int x, int y) { _x = x; _y = y; }
        public int X { get { return _x; } set { _x = value; } }
        public int Y { get { return _y; } set { _y = value; } }
        public bool IsEmpty { get { return _x == 0 && _y == 0; } }
        public static bool operator ==(Point a, Point b) { return a._x == b._x && a._y == b._y; }
        public static bool operator !=(Point a, Point b) { return !(a == b); }
        public override bool Equals(object obj) { return obj is Point && this == (Point)obj; }
        public override int GetHashCode() { return _x ^ (_y << 16); }
        public override string ToString() { return "{X=" + _x + ",Y=" + _y + "}"; }
    }

    public partial struct Size
    {
        public static readonly Size Empty = new Size();
        private int _w, _h;
        public Size(int width, int height) { _w = width; _h = height; }
        public Size(Point pt) { _w = pt.X; _h = pt.Y; }
        public int Width { get { return _w; } set { _w = value; } }
        public int Height { get { return _h; } set { _h = value; } }
        public bool IsEmpty { get { return _w == 0 && _h == 0; } }
        public static bool operator ==(Size a, Size b) { return a._w == b._w && a._h == b._h; }
        public static bool operator !=(Size a, Size b) { return !(a == b); }
        public static Size operator +(Size a, Size b) { return new Size(a._w + b._w, a._h + b._h); }
        public static Size operator -(Size a, Size b) { return new Size(a._w - b._w, a._h - b._h); }
        public override bool Equals(object obj) { return obj is Size && this == (Size)obj; }
        public override int GetHashCode() { return _w ^ (_h << 16); }
        public override string ToString() { return "{Width=" + _w + ", Height=" + _h + "}"; }
    }

    public partial struct SizeF
    {
        public static readonly SizeF Empty = new SizeF();
        private float _w, _h;
        public SizeF(float width, float height) { _w = width; _h = height; }
        public float Width { get { return _w; } set { _w = value; } }
        public float Height { get { return _h; } set { _h = value; } }
        public bool IsEmpty { get { return _w == 0 && _h == 0; } }
        public static bool operator ==(SizeF a, SizeF b) { return a._w == b._w && a._h == b._h; }
        public static bool operator !=(SizeF a, SizeF b) { return !(a == b); }
        public override bool Equals(object obj) { return obj is SizeF && this == (SizeF)obj; }
        public override int GetHashCode() { return (int)_w ^ ((int)_h << 16); }
        public Size ToSize() { return new Size((int)_w, (int)_h); }
    }

    public partial struct Rectangle
    {
        public static readonly Rectangle Empty = new Rectangle();
        private int _x, _y, _w, _h;
        public Rectangle(int x, int y, int width, int height) { _x = x; _y = y; _w = width; _h = height; }
        public Rectangle(Point location, Size size) { _x = location.X; _y = location.Y; _w = size.Width; _h = size.Height; }
        public int X { get { return _x; } set { _x = value; } }
        public int Y { get { return _y; } set { _y = value; } }
        public int Width { get { return _w; } set { _w = value; } }
        public int Height { get { return _h; } set { _h = value; } }
        public int Left { get { return _x; } }
        public int Top { get { return _y; } }
        public int Right { get { return _x + _w; } }
        public int Bottom { get { return _y + _h; } }
        public Point Location { get { return new Point(_x, _y); } set { _x = value.X; _y = value.Y; } }
        public Size Size { get { return new Size(_w, _h); } set { _w = value.Width; _h = value.Height; } }
        public bool IsEmpty { get { return _x == 0 && _y == 0 && _w == 0 && _h == 0; } }
        public bool Contains(int x, int y) { return x >= _x && x < _x + _w && y >= _y && y < _y + _h; }
        public static bool operator ==(Rectangle a, Rectangle b) { return a._x == b._x && a._y == b._y && a._w == b._w && a._h == b._h; }
        public static bool operator !=(Rectangle a, Rectangle b) { return !(a == b); }
        public override bool Equals(object obj) { return obj is Rectangle && this == (Rectangle)obj; }
        public override int GetHashCode() { return _x ^ (_y << 8) ^ (_w << 16) ^ (_h << 24); }
        public override string ToString() { return "{X=" + _x + ",Y=" + _y + ",Width=" + _w + ",Height=" + _h + "}"; }
    }
}

namespace System.ComponentModel
{
    public class CancelEventArgs : EventArgs
    {
        private bool _cancel;
        public CancelEventArgs() { }
        public CancelEventArgs(bool cancel) { _cancel = cancel; }
        public bool Cancel { get { return _cancel; } set { _cancel = value; } }
    }

    public delegate void CancelEventHandler(object sender, CancelEventArgs e);
}

namespace System.Windows.Forms
{
    public interface IWin32Window
    {
        IntPtr Handle { get; }
    }

    public enum FormBorderStyle { None = 0, FixedSingle = 1, Fixed3D = 2, FixedDialog = 3, Sizable = 4, FixedToolWindow = 5, SizableToolWindow = 6 }

    public enum FormStartPosition { Manual = 0, CenterScreen = 1, WindowsDefaultLocation = 2, WindowsDefaultBounds = 3, CenterParent = 4 }

    public enum FormWindowState { Normal = 0, Minimized = 1, Maximized = 2 }

    public enum CloseReason
    {
        None = 0, WindowsShutDown = 1, MdiFormClosing = 2, UserClosing = 3, TaskManagerClosing = 4,
        FormOwnerClosing = 5, ApplicationExitCall = 6
    }

    public enum AutoScaleMode { None = 0, Font = 1, Dpi = 2, Inherit = 3 }

    public struct Message
    {
        private IntPtr _hwnd, _wparam, _lparam, _result;
        private int _msg;
        public IntPtr HWnd { get { return _hwnd; } set { _hwnd = value; } }
        public int Msg { get { return _msg; } set { _msg = value; } }
        public IntPtr WParam { get { return _wparam; } set { _wparam = value; } }
        public IntPtr LParam { get { return _lparam; } set { _lparam = value; } }
        public IntPtr Result { get { return _result; } set { _result = value; } }

        // Learn « GetLParam » : la structure pointée par LParam.
        public object GetLParam(Type cls) { return System.Runtime.InteropServices.Marshal.PtrToStructure(_lparam, cls); }

        public static Message Create(IntPtr hWnd, int msg, IntPtr wparam, IntPtr lparam)
        {
            Message m = new Message();
            m._hwnd = hWnd; m._msg = msg; m._wparam = wparam; m._lparam = lparam;
            return m;
        }
    }

    public class LayoutEventArgs : EventArgs
    {
        private readonly Control _affected;
        private readonly string _property;
        public LayoutEventArgs(Control affectedControl, string affectedProperty) { _affected = affectedControl; _property = affectedProperty; }
        public Control AffectedControl { get { return _affected; } }
        public string AffectedProperty { get { return _property; } }
    }

    public delegate void LayoutEventHandler(object sender, LayoutEventArgs e);

    public class FormClosingEventArgs : CancelEventArgs
    {
        private readonly CloseReason _reason;
        public FormClosingEventArgs(CloseReason closeReason, bool cancel) : base(cancel) { _reason = closeReason; }
        public CloseReason CloseReason { get { return _reason; } }
    }

    public delegate void FormClosingEventHandler(object sender, FormClosingEventArgs e);

    public class FormClosedEventArgs : EventArgs
    {
        private readonly CloseReason _reason;
        public FormClosedEventArgs(CloseReason closeReason) { _reason = closeReason; }
        public CloseReason CloseReason { get { return _reason; } }
    }

    public delegate void FormClosedEventHandler(object sender, FormClosedEventArgs e);

    // ── Appels Win32 (nos user32 et kernel32) ──

    internal delegate IntPtr ProcFenetre(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    internal struct ClasseFenetre
    {
        public int cbSize;
        public int style;
        public ProcFenetre lpfnWndProc;
        public int cbClsExtra;
        public int cbWndExtra;
        public IntPtr hInstance;
        public IntPtr hIcon;
        public IntPtr hCursor;
        public IntPtr hbrBackground;
        public IntPtr lpszMenuName;
        public string lpszClassName;
        public IntPtr hIconSm;
    }

    internal static partial class Natif
    {
        public const int WM_DESTROY = 0x0002, WM_SIZE = 0x0005, WM_SETTEXT = 0x000C, WM_CLOSE = 0x0010,
            WM_SHOWWINDOW = 0x0018, WM_NCDESTROY = 0x0082, WM_USER = 0x0400, WM_KEYDOWN = 0x0100,
            WM_SYSKEYDOWN = 0x0104, WM_COMMAND = 0x0111;
        public const int WS_OVERLAPPED = 0, WS_POPUP = unchecked((int)0x80000000), WS_CHILD = 0x40000000,
            WS_VISIBLE = 0x10000000, WS_CLIPSIBLINGS = 0x04000000, WS_CLIPCHILDREN = 0x02000000,
            WS_CAPTION = 0x00C00000, WS_BORDER = 0x00800000, WS_DLGFRAME = 0x00400000, WS_SYSMENU = 0x00080000,
            WS_THICKFRAME = 0x00040000, WS_MINIMIZEBOX = 0x00020000, WS_MAXIMIZEBOX = 0x00010000;
        public const int WS_EX_DLGMODALFRAME = 0x1, WS_EX_TOOLWINDOW = 0x80, WS_EX_WINDOWEDGE = 0x100,
            WS_EX_CLIENTEDGE = 0x200, WS_EX_CONTROLPARENT = 0x10000;
        public const int CW_USEDEFAULT = unchecked((int)0x80000000);
        public const int SW_HIDE = 0, SW_SHOWNORMAL = 1, SW_SHOW = 5;
        public const int SWP_NOSIZE = 0x1, SWP_NOMOVE = 0x2, SWP_NOZORDER = 0x4, SWP_NOACTIVATE = 0x10;

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern ushort RegisterClassExW(IntPtr wndclass);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr CreateWindowExW(int exStyle, string className, string windowName, int style,
            int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);
        [DllImport("user32.dll")]
        public static extern IntPtr DefWindowProcW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
        [DllImport("user32.dll")]
        public static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool ShowWindow(IntPtr hwnd, int cmd);
        [DllImport("user32.dll")]
        public static extern bool UpdateWindow(IntPtr hwnd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern bool SetWindowTextW(IntPtr hwnd, string text);
        [DllImport("user32.dll")]
        public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, int flags);
        [DllImport("user32.dll")]
        public static extern bool AdjustWindowRectEx(IntPtr rect, int style, bool menu, int exStyle);
        [DllImport("user32.dll")]
        public static extern int GetSystemMetrics(int index);
        [DllImport("user32.dll")]
        public static extern int GetMessageW(IntPtr msg, IntPtr hwnd, int min, int max);
        [DllImport("user32.dll")]
        public static extern bool PeekMessageW(IntPtr msg, IntPtr hwnd, int min, int max, int remove);
        [DllImport("user32.dll")]
        public static extern bool TranslateMessage(IntPtr msg);
        [DllImport("user32.dll")]
        public static extern IntPtr DispatchMessageW(IntPtr msg);
        [DllImport("user32.dll")]
        public static extern void PostQuitMessage(int code);
        [DllImport("user32.dll")]
        public static extern bool PostMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
        [DllImport("user32.dll")]
        public static extern bool GetWindowRect(IntPtr hwnd, IntPtr rect);
        [DllImport("user32.dll")]
        public static extern bool GetClientRect(IntPtr hwnd, IntPtr rect);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr GetModuleHandleW(string name);
        [DllImport("user32.dll")]
        public static extern IntPtr GetParent(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, string lparam);
        [DllImport("user32.dll")]
        public static extern IntPtr SetWindowLongPtrW(IntPtr hwnd, int index, ProcFenetre proc);
        [DllImport("user32.dll")]
        public static extern IntPtr SetWindowLongPtrW(IntPtr hwnd, int index, IntPtr value);
        [DllImport("user32.dll")]
        public static extern IntPtr GetWindowLongPtrW(IntPtr hwnd, int index);
        [DllImport("user32.dll")]
        public static extern IntPtr CallWindowProcW(IntPtr proc, IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
        [DllImport("user32.dll")]
        public static extern bool InvalidateRect(IntPtr hwnd, IntPtr rect, bool erase);
        [DllImport("user32.dll")]
        public static extern IntPtr BeginPaint(IntPtr hwnd, IntPtr paint);
        [DllImport("user32.dll")]
        public static extern bool EndPaint(IntPtr hwnd, IntPtr paint);
        [DllImport("user32.dll")]
        public static extern IntPtr SetFocus(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool EnableWindow(IntPtr hwnd, bool enable);
        [DllImport("user32.dll")]
        public static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool SetForegroundWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool ScreenToClient(IntPtr hwnd, IntPtr point);
        [DllImport("user32.dll")]
        public static extern bool ClientToScreen(IntPtr hwnd, IntPtr point);
        [DllImport("user32.dll")]
        public static extern int GetWindowThreadProcessId(IntPtr hwnd, IntPtr pid);
        [DllImport("kernel32.dll")]
        public static extern int GetCurrentThreadId();
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern int RegisterWindowMessageW(string name);
        [DllImport("user32.dll")]
        public static extern bool IsChild(IntPtr parent, IntPtr child);
        [DllImport("user32.dll")]
        public static extern IntPtr SetParent(IntPtr child, IntPtr parent);
        [DllImport("user32.dll")]
        public static extern bool TrackMouseEvent(IntPtr tme);
        [DllImport("user32.dll")]
        public static extern IntPtr SetCapture(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool ReleaseCapture();
        [DllImport("user32.dll")]
        public static extern int GetMessagePos();
        [DllImport("user32.dll")]
        public static extern bool GetCursorPos(IntPtr point);
        [DllImport("user32.dll")]
        public static extern int SetTimer(IntPtr hwnd, IntPtr id, int elapse, IntPtr proc);
        [DllImport("user32.dll")]
        public static extern bool KillTimer(IntPtr hwnd, IntPtr id);
        [DllImport("user32.dll")]
        public static extern IntPtr GetActiveWindow();
        [DllImport("user32.dll")]
        public static extern IntPtr SetActiveWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern bool IsZoomed(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern int FillRect(IntPtr hdc, IntPtr rect, IntPtr brush);
        [DllImport("gdi32.dll")]
        public static extern IntPtr CreateSolidBrush(int color);
        [DllImport("gdi32.dll")]
        public static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")]
        public static extern int SetTextColor(IntPtr hdc, int color);
        [DllImport("gdi32.dll")]
        public static extern int SetBkColor(IntPtr hdc, int color);
        [DllImport("gdi32.dll")]
        public static extern int SetBkMode(IntPtr hdc, int mode);
        [DllImport("user32.dll")]
        public static extern short GetKeyState(int key);
        [DllImport("user32.dll")]
        public static extern int GetWindowLongW(IntPtr hwnd, int index);
        [DllImport("user32.dll")]
        public static extern int SetWindowLongW(IntPtr hwnd, int index, int value);
        [DllImport("user32.dll")]
        public static extern IntPtr GetFocus();
        [DllImport("user32.dll")]
        public static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")]
        public static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern int DrawTextW(IntPtr hdc, string text, int count, IntPtr rect, int format);
        [DllImport("gdi32.dll")]
        public static extern IntPtr GetStockObject(int index);
        [DllImport("gdi32.dll")]
        public static extern IntPtr SelectObject(IntPtr hdc, IntPtr obj);

        public const int GWL_STYLE = -16;
        public const int DT_CALCRECT = 0x400, DT_WORDBREAK = 0x10, DT_NOPREFIX = 0x800, DT_EXPANDTABS = 0x40;

        // Taille du texte dans la police donnée (la police d'interface par
        // défaut sans elle) ; largeur limitée et coupure aux mots quand
        // `largeurMax` > 0.
        public static Size MesurerTexte(Font font, string texte, int largeurMax)
        {
            if (string.IsNullOrEmpty(texte)) texte = " ";
            IntPtr hdc = GetDC(IntPtr.Zero);
            IntPtr police = font != null ? font.Hfont : IntPtr.Zero;
            if (police == IntPtr.Zero) police = GetStockObject(17); // DEFAULT_GUI_FONT
            IntPtr avant = SelectObject(hdc, police);
            IntPtr r = Marshal.AllocHGlobal(16);
            Marshal.WriteInt32(r, 0, 0); Marshal.WriteInt32(r, 4, 0);
            Marshal.WriteInt32(r, 8, largeurMax > 0 ? largeurMax : 0x7FFF); Marshal.WriteInt32(r, 12, 0);
            int format = DT_CALCRECT | DT_EXPANDTABS | (largeurMax > 0 ? DT_WORDBREAK : 0);
            DrawTextW(hdc, texte, -1, r, format);
            Size s = new Size(Marshal.ReadInt32(r, 8) - Marshal.ReadInt32(r, 0), Marshal.ReadInt32(r, 12) - Marshal.ReadInt32(r, 4));
            Marshal.FreeHGlobal(r);
            SelectObject(hdc, avant);
            ReleaseDC(IntPtr.Zero, hdc);
            return s;
        }

        // Message de la file : le Control qui doit le voir passer avant
        // l'envoi (touches), sinon faux.
        public static bool PreTraiter(IntPtr msg)
        {
            int n = IntPtr.Size;
            int code = Marshal.ReadInt32(msg, n);
            if (code != WM_KEYDOWN && code != WM_SYSKEYDOWN) return false;
            IntPtr hwnd = Marshal.ReadIntPtr(msg, 0);
            Control c = Control.FromChildHandle(hwnd);
            if (c == null) return false;
            Message m = Message.Create(hwnd, code, Marshal.ReadIntPtr(msg, 2 * n), Marshal.ReadIntPtr(msg, 3 * n));
            return c.PreProcessMessage(ref m);
        }

        public const string Classe = "WinluxWindowsForms";
        private static ProcFenetre s_proc;
        private static bool s_inscrite;

        // Procédure commune, aussi posée sur les contrôles natifs sous-classés.
        public static ProcFenetre Procedure { get { Inscrire(); return s_proc; } }

        [DllImport("user32.dll")]
        public static extern IntPtr GetCapture();

        // Une seule classe de fenêtre, une seule procédure : elle retrouve le
        // Control par sa poignée (le délégué reste vivant : champ statique).
        public static void Inscrire()
        {
            if (s_inscrite) return;
            s_proc = new ProcFenetre(Control.ProcedureCommune);
            ClasseFenetre c = new ClasseFenetre();
            c.cbSize = Marshal.SizeOf(typeof(ClasseFenetre));
            c.style = 0x3; // CS_HREDRAW | CS_VREDRAW
            c.lpfnWndProc = s_proc;
            c.hInstance = GetModuleHandleW(null);
            c.hbrBackground = new IntPtr(16); // COLOR_BTNFACE + 1
            c.lpszClassName = Classe;
            IntPtr p = Marshal.AllocHGlobal(c.cbSize);
            Marshal.StructureToPtr(c, p, false);
            RegisterClassExW(p);
            Marshal.FreeHGlobal(p);
            s_inscrite = true;
        }

        public static Rectangle Rect(IntPtr hwnd, bool client)
        {
            IntPtr r = Marshal.AllocHGlobal(16);
            if (client) GetClientRect(hwnd, r); else GetWindowRect(hwnd, r);
            int l = Marshal.ReadInt32(r, 0), t = Marshal.ReadInt32(r, 4);
            int rr = Marshal.ReadInt32(r, 8), b = Marshal.ReadInt32(r, 12);
            Marshal.FreeHGlobal(r);
            return new Rectangle(l, t, rr - l, b - t);
        }

        // Taille de fenêtre pour une zone cliente donnée (cadre et titre compris).
        public static Size FenetrePourClient(Size client, int style, int exStyle)
        {
            IntPtr r = Marshal.AllocHGlobal(16);
            Marshal.WriteInt32(r, 0, 0); Marshal.WriteInt32(r, 4, 0);
            Marshal.WriteInt32(r, 8, client.Width); Marshal.WriteInt32(r, 12, client.Height);
            AdjustWindowRectEx(r, style, false, exStyle);
            int l = Marshal.ReadInt32(r, 0), t = Marshal.ReadInt32(r, 4);
            int rr = Marshal.ReadInt32(r, 8), b = Marshal.ReadInt32(r, 12);
            Marshal.FreeHGlobal(r);
            return new Size(rr - l, b - t);
        }
    }

    // ── Application ──

    public sealed partial class Application
    {
        private static bool s_styles;
        private static bool s_texteCompatible;
        private static bool s_quitter;
        internal static bool s_fenetreCreee;

        private Application() { }

        public static bool RenderWithVisualStyles { get { return s_styles; } }

        // Styles visuels : nos contrôles sont toujours dessinés par le thème
        // de Winlux ; l'appel ne fait que le noter (Learn : à appeler avant
        // toute fenêtre).
        public static void EnableVisualStyles() { s_styles = true; }

        public static void SetCompatibleTextRenderingDefault(bool defaultValue)
        {
            // Learn : InvalidOperationException si une fenêtre existe déjà.
            if (s_fenetreCreee)
                throw new InvalidOperationException("SetCompatibleTextRenderingDefault must be called before the first IWin32Window object is created in the application.");
            s_texteCompatible = defaultValue;
        }

        internal static bool CompatibleTextRendering { get { return s_texteCompatible; } }

        // Learn : la version d'information de l'assembly d'entrée, sinon sa
        // version de fichier, sinon sa version (#2807).
        public static string ProductVersion
        {
            get
            {
                Assembly a = Assembly.GetEntryAssembly();
                if (a == null) return "";
                object[] info = a.GetCustomAttributes(typeof(AssemblyInformationalVersionAttribute), false);
                if (info.Length > 0 && !string.IsNullOrEmpty(((AssemblyInformationalVersionAttribute)info[0]).InformationalVersion))
                    return ((AssemblyInformationalVersionAttribute)info[0]).InformationalVersion;
                object[] fichier = a.GetCustomAttributes(typeof(AssemblyFileVersionAttribute), false);
                if (fichier.Length > 0 && !string.IsNullOrEmpty(((AssemblyFileVersionAttribute)fichier[0]).Version))
                    return ((AssemblyFileVersionAttribute)fichier[0]).Version;
                Version v = a.GetName().Version;
                return v == null ? "" : v.ToString();
            }
        }

        // Learn : le produit (AssemblyProductAttribute) et l'éditeur
        // (AssemblyCompanyAttribute) de l'assembly d'entrée. Greenshot lit
        // ProductName au démarrage pour nommer ses dossiers. Sans attribut,
        // choix non documenté : le nom de l'assembly pour le produit, une
        // chaîne vide pour l'éditeur.
        public static string ProductName
        {
            get
            {
                Assembly a = Assembly.GetEntryAssembly();
                if (a == null) return "";
                object[] attr = a.GetCustomAttributes(typeof(AssemblyProductAttribute), false);
                if (attr.Length > 0 && !string.IsNullOrEmpty(((AssemblyProductAttribute)attr[0]).Product))
                    return ((AssemblyProductAttribute)attr[0]).Product;
                string nom = a.GetName().Name;
                return nom == null ? "" : nom;
            }
        }

        public static string CompanyName
        {
            get
            {
                Assembly a = Assembly.GetEntryAssembly();
                if (a == null) return "";
                object[] attr = a.GetCustomAttributes(typeof(AssemblyCompanyAttribute), false);
                if (attr.Length > 0 && ((AssemblyCompanyAttribute)attr[0]).Company != null)
                    return ((AssemblyCompanyAttribute)attr[0]).Company;
                return "";
            }
        }

        // Learn : chemin de l'exécutable qui a lancé l'application, et son
        // dossier sans barre finale. Greenshot y cherche ses greffons.
        public static string ExecutablePath
        {
            get
            {
                Assembly a = Assembly.GetEntryAssembly();
                return a == null ? "" : a.Location;
            }
        }

        public static string StartupPath
        {
            get
            {
                string chemin = ExecutablePath;
                if (chemin.Length == 0) return System.IO.Directory.GetCurrentDirectory();
                string dossier = System.IO.Path.GetDirectoryName(chemin);
                return dossier == null ? "" : dossier;
            }
        }

        public static void Run() { Boucle(null); }

        public static void Run(Form mainForm)
        {
            if (mainForm == null) throw new ArgumentNullException("mainForm");
            Boucle(mainForm);
        }

        private static void Boucle(Form principale)
        {
            s_quitter = false;
            s_boucles++;
            if (principale != null)
            {
                principale.FormClosed += delegate { ExitThread(); };
                principale.Visible = true;
            }
            IntPtr msg = Marshal.AllocHGlobal(48);
            try
            {
                while (!s_quitter && Natif.GetMessageW(msg, IntPtr.Zero, 0, 0) > 0)
                    Distribuer(msg);
            }
            finally
            {
                Marshal.FreeHGlobal(msg);
                s_boucles--;
                if (s_boucles == 0) SignalerSortie();
            }
        }

        // Traite les messages en attente puis rend la main (Learn : DoEvents).
        public static void DoEvents()
        {
            IntPtr msg = Marshal.AllocHGlobal(48);
            try
            {
                while (Natif.PeekMessageW(msg, IntPtr.Zero, 0, 0, 1))
                    Distribuer(msg);
            }
            finally
            {
                Marshal.FreeHGlobal(msg);
            }
        }

        // Learn : Exit ferme toutes les fenêtres (FormClosing avec
        // ApplicationExitCall, annulable) puis arrête les boucles.
        public static void Exit()
        {
            foreach (Form f in Form.Ouvertes())
            {
                if (!f.FermerPour(CloseReason.ApplicationExitCall)) return;
            }
            ExitThread();
        }

        public static void ExitThread()
        {
            s_quitter = true;
            Natif.PostQuitMessage(0);
        }
    }

    // ── Control ──

    public partial class Control : Component, IWin32Window
    {
        private static readonly Dictionary<IntPtr, Control> s_fenetres = new Dictionary<IntPtr, Control>();
        private static Control s_enCreation;

        private IntPtr _handle;
        private string _texte = "";
        private int _x, _y, _l, _h;
        private bool _visible = true;
        private bool _actif = true;
        private bool _detruit;
        private int _gelMiseEnPage;
        private Control _parent;
        private ControlCollection _enfants;
        private string _nom = "";
        private object _tag;
        private bool _autoSize;
        private Size _min, _max;
        private Font _police;

        public Control() { Size d = DefaultSize; _l = d.Width; _h = d.Height; }

        public Control(string text) : this() { Text = text; }

        protected virtual Size DefaultSize { get { return Size.Empty; } }

        public event EventHandler Click;
        public event EventHandler TextChanged;
        public event EventHandler VisibleChanged;
        public event EventHandler SizeChanged;
        public event EventHandler Resize;
        public event LayoutEventHandler Layout;
        public event EventHandler HandleCreated;
        public event EventHandler HandleDestroyed;
        public event EventHandler AutoSizeChanged;
        public event EventHandler FontChanged;

        // ── Poignée ──

        public IntPtr Handle { get { if (_handle == IntPtr.Zero) CreateHandle(); return _handle; } }
        public bool IsHandleCreated { get { return _handle != IntPtr.Zero; } }
        public bool IsDisposed { get { return _detruit; } }
        public bool Created { get { return _handle != IntPtr.Zero; } }

        internal virtual int StyleFenetre
        {
            get
            {
                int s = Natif.WS_CLIPCHILDREN | Natif.WS_CLIPSIBLINGS;
                // Un enfant visible naît visible : personne ne l'affichera après.
                // Sans parent, un contrôle qui n'est pas une fenêtre de premier
                // niveau naît aussi enfant, sous la fenêtre de stationnement.
                if (_parent != null || !NiveauSuperieur) s |= Natif.WS_CHILD | (_visible ? Natif.WS_VISIBLE : 0);
                if (!_actif) s |= 0x08000000; // WS_DISABLED
                if (TabStopEffectif) s |= 0x00010000; // WS_TABSTOP
                return s;
            }
        }

        internal virtual int StyleEtendu { get { return 0; } }
        internal virtual string ClasseFenetre { get { return Natif.Classe; } }

        // Fenêtre de premier niveau (Form) ou contrôle qui vit dans un parent.
        internal virtual bool NiveauSuperieur { get { return false; } }

        // Learn (« Control.CreateControl », remarques sur les handles) : un
        // contrôle dont la fenêtre est créée avant qu'il ait un parent attend
        // sous une fenêtre de stationnement cachée, puis est rattaché par
        // SetParent quand on l'ajoute à un parent. La fenêtre de stationnement
        // est une fenêtre « message seulement » de notre user32 : ses enfants
        // n'ont pas de fenêtre X tant qu'ils n'ont pas de vrai parent.
        private static IntPtr s_stationnement;

        internal static IntPtr Stationnement
        {
            get
            {
                if (s_stationnement == IntPtr.Zero)
                    s_stationnement = Natif.CreateWindowExW(0, "Static", "WinluxFormsParking", 0, 0, 0, 0, 0,
                        new IntPtr(-3), IntPtr.Zero, Natif.GetModuleHandleW(null), IntPtr.Zero);
                return s_stationnement;
            }
        }

        // Place la fenêtre déjà créée sous celle de son parent (ou la cache
        // quand elle n'en a plus).
        internal void Rattacher()
        {
            if (_handle == IntPtr.Zero) return;
            if (_parent == null)
            {
                if (!NiveauSuperieur) Natif.ShowWindow(_handle, Natif.SW_HIDE);
                return;
            }
            if (!_parent.IsHandleCreated) return;
            IntPtr p = _parent.Handle;
            if (Natif.GetParent(_handle) == p) return;
            int style = Natif.GetWindowLongW(_handle, Natif.GWL_STYLE);
            style = (style | Natif.WS_CHILD) & ~Natif.WS_POPUP;
            Natif.SetWindowLongW(_handle, Natif.GWL_STYLE, style);
            Natif.SetWindowLongPtrW(_handle, -12, new IntPtr(Identifiant)); // GWLP_ID
            Natif.SetParent(_handle, p);
            Natif.SetWindowPos(_handle, IntPtr.Zero, _x, _y, _l, _h, Natif.SWP_NOZORDER | Natif.SWP_NOACTIVATE);
            Natif.ShowWindow(_handle, _visible ? Natif.SW_SHOW : Natif.SW_HIDE);
        }

        // Position à la création (CW_USEDEFAULT pour une Form sans position).
        internal virtual Rectangle BornesCreation { get { return new Rectangle(_x, _y, _l, _h); } }

        public void CreateControl() { if (_handle == IntPtr.Zero) CreateHandle(); }

        protected virtual void CreateHandle()
        {
            if (_detruit) throw new ObjectDisposedException(GetType().Name);
            if (_handle != IntPtr.Zero) return;
            Natif.Inscrire();
            Application.s_fenetreCreee = true;
            // Learn : CreateHandle crée la fenêtre décrite par CreateParams,
            // que les classes dérivées peuvent modifier (#733).
            CreateParams cp = CreateParams;
            string classe = string.IsNullOrEmpty(cp.ClassName) ? Natif.Classe : cp.ClassName;
            IntPtr parent = cp.Parent;
            // Un enfant reçoit un identifiant (WM_MEASUREITEM le désigne ainsi).
            IntPtr id = (cp.Style & Natif.WS_CHILD) != 0 ? new IntPtr(Identifiant) : IntPtr.Zero;
            s_enCreation = this;
            IntPtr h = Natif.CreateWindowExW(cp.ExStyle, classe, cp.Caption, cp.Style,
                cp.X, cp.Y, cp.Width, cp.Height, parent, id, Natif.GetModuleHandleW(null), IntPtr.Zero);
            s_enCreation = null;
            if (h == IntPtr.Zero) throw new InvalidOperationException("CreateWindowEx failed");
            if (_handle == IntPtr.Zero) Associer(h);
            // Contrôle natif (EDIT, SysListView32…) : sous-classé, pour que
            // WndProc voie ses messages et que DefWndProc lui rende la main.
            if (!string.Equals(classe, Natif.Classe, StringComparison.OrdinalIgnoreCase)) SousClasser(h);
            // La police de la fenêtre est celle du Control (WM_SETFONT).
            Natif.SendMessageW(h, 0x0030, Font.Hfont, IntPtr.Zero);
            // Bornes réelles (CW_USEDEFAULT, cadre ajusté par le système).
            LireBornes();
            if (_enfants != null)
                foreach (Control c in _enfants)
                {
                    if (c.IsHandleCreated) c.Rattacher();
                    else c.CreateControl();
                }
            OnHandleCreated(EventArgs.Empty);
        }

        // Learn : Control.FromHandle / FromChildHandle.
        public static Control FromHandle(IntPtr handle)
        {
            Control c;
            lock (s_fenetres) return s_fenetres.TryGetValue(handle, out c) ? c : null;
        }

        public static Control FromChildHandle(IntPtr handle)
        {
            for (IntPtr h = handle; h != IntPtr.Zero; h = Natif.GetParent(h))
            {
                Control c = FromHandle(h);
                if (c != null) return c;
            }
            return null;
        }

        private void Associer(IntPtr h)
        {
            _handle = h;
            lock (s_fenetres) s_fenetres[h] = this;
        }

        protected virtual void DestroyHandle()
        {
            if (_handle != IntPtr.Zero) Natif.DestroyWindow(_handle);
        }

        internal void LireBornes()
        {
            if (_handle == IntPtr.Zero) return;
            Rectangle r = Natif.Rect(_handle, false);
            if (_parent == null && NiveauSuperieur) { _x = r.X; _y = r.Y; }
            _l = r.Width; _h = r.Height;
        }

        // Procédure de fenêtre commune : retrouve le Control et lui passe le message.
        internal static IntPtr ProcedureCommune(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam)
        {
            Control c;
            bool connu;
            lock (s_fenetres) connu = s_fenetres.TryGetValue(hwnd, out c);
            if (!connu && s_enCreation != null)
            {
                c = s_enCreation;
                c.Associer(hwnd);
                connu = true;
            }
            if (!connu) return Natif.DefWindowProcW(hwnd, msg, wparam, lparam);
            Message m = Message.Create(hwnd, msg, wparam, lparam);
            c.WndProc(ref m);
            return m.Result;
        }

        protected virtual void WndProc(ref Message m)
        {
            if (MessageEtendu(ref m)) return;
            switch (m.Msg)
            {
                case Natif.WM_SIZE:
                    LireBornes();
                    OnSizeChanged(EventArgs.Empty);
                    OnResize(EventArgs.Empty);
                    DefWndProc(ref m);
                    break;
                case Natif.WM_COMMAND:
                    // Notification d'un contrôle enfant (BN_CLICKED…) : elle
                    // lui revient, reflétée (WM_REFLECT + WM_COMMAND, #733).
                    if (!Refleter(m.LParam, ref m)) DefWndProc(ref m);
                    break;
                case Natif.WM_DESTROY:
                    DefWndProc(ref m);
                    OnHandleDestroyed(EventArgs.Empty);
                    break;
                case Natif.WM_NCDESTROY:
                    DefWndProc(ref m);
                    lock (s_fenetres) s_fenetres.Remove(_handle);
                    _handle = IntPtr.Zero;
                    _procNative = IntPtr.Zero;
                    break;
                default:
                    DefWndProc(ref m);
                    break;
            }
        }

        internal virtual void CommandeRecue(int notification) { }

        protected void DefWndProc(ref Message m)
        {
            m.Result = _procNative != IntPtr.Zero
                ? Natif.CallWindowProcW(_procNative, m.HWnd, m.Msg, m.WParam, m.LParam)
                : Natif.DefWindowProcW(m.HWnd, m.Msg, m.WParam, m.LParam);
        }

        protected virtual void OnHandleCreated(EventArgs e) { EventHandler h = HandleCreated; if (h != null) h(this, e); }
        protected virtual void OnHandleDestroyed(EventArgs e) { EventHandler h = HandleDestroyed; if (h != null) h(this, e); }

        // ── Texte, nom, visibilité ──

        public virtual string Text
        {
            get { return _texte; }
            set
            {
                string v = value ?? "";
                if (v == _texte) return;
                _texte = v;
                if (_handle != IntPtr.Zero) Natif.SetWindowTextW(_handle, v);
                AjusterTaille();
                OnTextChanged(EventArgs.Empty);
            }
        }

        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        public object Tag { get { return _tag; } set { _tag = value; } }

        protected virtual void OnTextChanged(EventArgs e) { EventHandler h = TextChanged; if (h != null) h(this, e); }

        public bool Visible
        {
            get { return _visible && (_handle != IntPtr.Zero || _parent != null) && (_parent == null || _parent.Visible); }
            set { SetVisibleCore(value); }
        }

        protected virtual void SetVisibleCore(bool value)
        {
            bool avant = _visible && _handle != IntPtr.Zero;
            _visible = value;
            if (value && _handle == IntPtr.Zero && (_parent == null || _parent.IsHandleCreated)) CreateHandle();
            if (_handle != IntPtr.Zero) Natif.ShowWindow(_handle, value ? Natif.SW_SHOW : Natif.SW_HIDE);
            if (avant != (value && _handle != IntPtr.Zero)) OnVisibleChanged(EventArgs.Empty);
        }

        protected virtual void OnVisibleChanged(EventArgs e) { EventHandler h = VisibleChanged; if (h != null) h(this, e); }

        public void Show() { Visible = true; }
        public void Hide() { Visible = false; }

        public bool Enabled
        {
            get { return _actif && (_parent == null || _parent.Enabled); }
            set
            {
                if (value == _actif) return;
                _actif = value;
                if (_handle != IntPtr.Zero) Natif.EnableWindow(_handle, value);
                OnEnabledChanged(EventArgs.Empty);
            }
        }

        // ── Géométrie ──

        public int Left { get { return _x; } set { SetBounds(value, _y, _l, _h); } }
        public int Top { get { return _y; } set { SetBounds(_x, value, _l, _h); } }
        public int Width { get { return _l; } set { SetBounds(_x, _y, value, _h); } }
        public int Height { get { return _h; } set { SetBounds(_x, _y, _l, value); } }
        public int Right { get { return _x + _l; } }
        public int Bottom { get { return _y + _h; } }
        public Point Location { get { return new Point(_x, _y); } set { SetBounds(value.X, value.Y, _l, _h); } }
        public Size Size { get { return new Size(_l, _h); } set { SetBounds(_x, _y, value.Width, value.Height); } }
        public Rectangle Bounds { get { return new Rectangle(_x, _y, _l, _h); } set { SetBounds(value.X, value.Y, value.Width, value.Height); } }

        public Size ClientSize
        {
            get
            {
                if (_handle != IntPtr.Zero) return Natif.Rect(_handle, true).Size;
                Size cadre = Natif.FenetrePourClient(Size.Empty, StyleFenetre, StyleEtendu);
                return new Size(Math.Max(0, _l - cadre.Width), Math.Max(0, _h - cadre.Height));
            }
            set { SetClientSizeCore(value.Width, value.Height); }
        }

        public Rectangle ClientRectangle { get { return new Rectangle(Point.Empty, ClientSize); } }

        protected virtual void SetClientSizeCore(int x, int y)
        {
            Size s = Natif.FenetrePourClient(new Size(x, y), StyleFenetre, StyleEtendu);
            Size = s;
        }

        // ── Taille automatique, préférée, minimale et maximale (Learn) ──

        public virtual bool AutoSize
        {
            get { return _autoSize; }
            set
            {
                if (value == _autoSize) return;
                _autoSize = value;
                if (value) AjusterTaille();
                OnAutoSizeChanged(EventArgs.Empty);
            }
        }

        protected virtual void OnAutoSizeChanged(EventArgs e) { EventHandler h = AutoSizeChanged; if (h != null) h(this, e); }

        public virtual Size MinimumSize
        {
            get { return _min; }
            set
            {
                _min = value;
                if (_max.Width > 0 && _max.Width < _min.Width) _max.Width = _min.Width;
                if (_max.Height > 0 && _max.Height < _min.Height) _max.Height = _min.Height;
                SetBounds(_x, _y, _l, _h);
            }
        }

        public virtual Size MaximumSize
        {
            get { return _max; }
            set
            {
                _max = value;
                if (_min.Width > 0 && value.Width > 0 && _min.Width > value.Width) _min.Width = value.Width;
                if (_min.Height > 0 && value.Height > 0 && _min.Height > value.Height) _min.Height = value.Height;
                SetBounds(_x, _y, _l, _h);
            }
        }

        public Size PreferredSize { get { return GetPreferredSize(Size.Empty); } }

        // Learn : un contrôle sans contenu propre préfère sa taille actuelle.
        public virtual Size GetPreferredSize(Size proposedSize) { return Size; }

        // Taille préférée imposée quand AutoSize est vrai.
        internal void AjusterTaille()
        {
            if (!_autoSize) return;
            Size p = GetPreferredSize(Size.Empty);
            SetBounds(_x, _y, p.Width, p.Height);
        }

        private int Borner(int v, int min, int max)
        {
            if (max > 0 && v > max) v = max;
            if (min > 0 && v < min) v = min;
            return v;
        }

        public void SetBounds(int x, int y, int width, int height)
        {
            width = Borner(width, _min.Width, _max.Width);
            height = Borner(height, _min.Height, _max.Height);
            bool taille = width != _l || height != _h;
            _x = x; _y = y; _l = width; _h = height;
            if (_handle != IntPtr.Zero)
                Natif.SetWindowPos(_handle, IntPtr.Zero, x, y, width, height, Natif.SWP_NOZORDER | Natif.SWP_NOACTIVATE);
            if (taille && _handle == IntPtr.Zero)
            {
                OnSizeChanged(EventArgs.Empty);
                OnResize(EventArgs.Empty);
            }
            // Bornes posées par le programme : nouvelles distances d'ancrage,
            // et le parent replace ses enfants ancrés ou amarrés.
            if (!MiseEnPageEnCours)
            {
                NoterAncre();
                if (_parent != null && (Dock != DockStyle.None)) _parent.PerformLayout(this, "Bounds");
            }
        }

        protected virtual void OnSizeChanged(EventArgs e) { EventHandler h = SizeChanged; if (h != null) h(this, e); }

        protected virtual void OnResize(EventArgs e)
        {
            EventHandler h = Resize;
            if (h != null) h(this, e);
            PerformLayout(this, "Bounds");
        }

        // ── Mise en page ──

        public void SuspendLayout() { _gelMiseEnPage++; }
        public void ResumeLayout() { ResumeLayout(true); }

        public void ResumeLayout(bool performLayout)
        {
            if (_gelMiseEnPage > 0) _gelMiseEnPage--;
            if (_gelMiseEnPage == 0) MiseEnPageReprise();
            if (_gelMiseEnPage == 0 && performLayout) PerformLayout();
        }

        internal virtual void MiseEnPageReprise() { }

        // ── Police (Learn : Control.Font est ambiante) ──

        public static Font DefaultFont { get { return SystemFonts.DefaultFont; } }

        public virtual Font Font
        {
            get
            {
                if (_police != null) return _police;
                return _parent != null ? _parent.Font : DefaultFont;
            }
            set
            {
                Font avant = Font;
                _police = value;
                if (!Font.Equals(avant)) PoliceChangee();
            }
        }

        internal bool PoliceAmbiante { get { return _police == null; } }

        // La nouvelle police va à la fenêtre et aux enfants qui l'héritent.
        internal void PoliceChangee()
        {
            if (_handle != IntPtr.Zero) Natif.SendMessageW(_handle, 0x0030, Font.Hfont, new IntPtr(1));
            AjusterTaille();
            OnFontChanged(EventArgs.Empty);
            if (_enfants != null)
                foreach (Control c in _enfants) if (c.PoliceAmbiante) c.PoliceChangee();
        }

        protected virtual void OnFontChanged(EventArgs e) { EventHandler h = FontChanged; if (h != null) h(this, e); }

        // ── Mise à l'échelle (Learn : Control.Scale, ScaleControl) ──

        public void Scale(SizeF factor)
        {
            SuspendLayout();
            ScaleControl(factor, BoundsSpecified.All);
            if (_enfants != null)
                foreach (Control c in _enfants) c.Scale(factor);
            ResumeLayout(false);
        }

        internal static int Fois(int v, float f) { return (int)Math.Round(v * f); }

        protected virtual void ScaleControl(SizeF factor, BoundsSpecified specified)
        {
            if (_min.Width > 0 || _min.Height > 0) _min = new Size(Fois(_min.Width, factor.Width), Fois(_min.Height, factor.Height));
            if (_max.Width > 0 || _max.Height > 0) _max = new Size(Fois(_max.Width, factor.Width), Fois(_max.Height, factor.Height));
            SetBounds(Fois(_x, factor.Width), Fois(_y, factor.Height), Fois(_l, factor.Width), Fois(_h, factor.Height));
        }

        public void PerformLayout() { PerformLayout(null, null); }

        public void PerformLayout(Control affectedControl, string affectedProperty)
        {
            if (_gelMiseEnPage > 0) return;
            OnLayout(new LayoutEventArgs(affectedControl, affectedProperty));
        }

        protected virtual void OnLayout(LayoutEventArgs levent)
        {
            LayoutEventHandler h = Layout;
            if (h != null) h(this, levent);
            // Learn : la mise en page par défaut place les enfants (Dock, Anchor).
            MiseEnPageParDefaut();
        }

        // ── Enfants ──

        public Control Parent
        {
            get { return _parent; }
            set
            {
                if (value == _parent) return;
                if (_parent != null) _parent.Controls.Remove(this);
                if (value != null) value.Controls.Add(this);
            }
        }

        internal void PoserParent(Control p)
        {
            Font avant = _police == null && _parent != null ? _parent.Font : null;
            _parent = p;
            if (_police == null && p != null && avant != null && !p.Font.Equals(avant)) PoliceChangee();
        }

        public ControlCollection Controls
        {
            get { if (_enfants == null) _enfants = CreateControlsInstance(); return _enfants; }
        }

        protected virtual ControlCollection CreateControlsInstance() { return new ControlCollection(this); }

        public bool HasChildren { get { return _enfants != null && _enfants.Count > 0; } }

        // ── Touches (Learn : PreProcessMessage, ProcessCmdKey,
        // ProcessDialogKey) ──

        public static Keys ModifierKeys
        {
            get
            {
                Keys k = Keys.None;
                if (Natif.GetKeyState(0x10) < 0) k |= Keys.Shift;
                if (Natif.GetKeyState(0x11) < 0) k |= Keys.Control;
                if (Natif.GetKeyState(0x12) < 0) k |= Keys.Alt;
                return k;
            }
        }

        public virtual bool PreProcessMessage(ref Message msg)
        {
            if (msg.Msg != Natif.WM_KEYDOWN && msg.Msg != Natif.WM_SYSKEYDOWN) return false;
            Keys touche = (Keys)(int)(msg.WParam.ToInt64() & 0xFFFF) | ModifierKeys;
            if (ProcessCmdKey(ref msg, touche)) return true;
            return ProcessDialogKey(touche);
        }

        // Raccourcis : le contrôle, puis ses parents.
        protected virtual bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            return _parent != null && _parent.ProcessCmdKey(ref msg, keyData);
        }

        protected virtual bool ProcessDialogKey(Keys keyData)
        {
            return _parent != null && _parent.ProcessDialogKey(keyData);
        }

        public Form FindForm()
        {
            for (Control c = this; c != null; c = c._parent)
            {
                Form f = c as Form;
                if (f != null) return f;
            }
            return null;
        }

        public bool Focused { get { return _handle != IntPtr.Zero && Natif.GetFocus() == _handle; } }

        // ── Clic ──

        protected virtual void OnClick(EventArgs e) { EventHandler h = Click; if (h != null) h(this, e); }

        // ── Fin de vie ──

        protected override void Dispose(bool disposing)
        {
            if (!_detruit && disposing)
            {
                if (_enfants != null)
                {
                    Control[] copie = new Control[_enfants.Count];
                    _enfants.CopyTo(copie, 0);
                    foreach (Control c in copie) c.Dispose();
                }
                DestroyHandle();
                if (_parent != null) _parent.Controls.Remove(this);
            }
            _detruit = true;
            base.Dispose(disposing);
        }

        public class ControlCollection : IList, ICollection, IEnumerable
        {
            object ICollection.SyncRoot { get { return this; } }
            bool ICollection.IsSynchronized { get { return false; } }
            bool IList.Contains(object value) { return value is Control || value == null ? Contains((Control)value) : false; }
            int IList.IndexOf(object value) { return value is Control || value == null ? IndexOf((Control)value) : -1; }
            void IList.Insert(int index, object value) { Add((Control)value); _liste.Remove((Control)value); _liste.Insert(index, (Control)value); }
            void IList.Remove(object value) { if (value is Control || value == null) Remove((Control)value); }
            bool IList.IsReadOnly { get { return false; } }
            bool IList.IsFixedSize { get { return false; } }
            private readonly Control _proprietaire;
            private readonly List<Control> _liste = new List<Control>();

            public ControlCollection(Control owner) { _proprietaire = owner; }

            public Control Owner { get { return _proprietaire; } }
            public int Count { get { return _liste.Count; } }
            public virtual Control this[int index] { get { return _liste[index]; } }

            public virtual Control this[string key]
            {
                get
                {
                    foreach (Control c in _liste)
                        if (string.Equals(c.Name, key, StringComparison.OrdinalIgnoreCase)) return c;
                    return null;
                }
            }

            public virtual void Add(Control value)
            {
                if (value == null) return;
                if (value._parent != null && value._parent != _proprietaire) value._parent.Controls.Remove(value);
                if (_liste.Contains(value)) return;
                _liste.Add(value);
                value.PoserParent(_proprietaire);
                if (value.IsHandleCreated) value.Rattacher();
                else if (_proprietaire.IsHandleCreated) value.CreateControl();
                value.NoterAncre();
                _proprietaire.SignalerAjout(value);
                _proprietaire.PerformLayout(value, "Parent");
            }

            public virtual void AddRange(Control[] controls)
            {
                if (controls == null) throw new ArgumentNullException("controls");
                _proprietaire.SuspendLayout();
                foreach (Control c in controls) Add(c);
                _proprietaire.ResumeLayout(true);
            }

            public virtual void Remove(Control value)
            {
                if (value == null || !_liste.Remove(value)) return;
                value.PoserParent(null);
                value.Rattacher();
                _proprietaire.SignalerRetrait(value);
                _proprietaire.PerformLayout(value, "Parent");
            }

            public void RemoveAt(int index) { Remove(_liste[index]); }

            // Learn : place dans le z-ordre (0 = au-dessus) ; -1 = à la fin.
            public virtual void SetChildIndex(Control child, int newIndex)
            {
                int i = _liste.IndexOf(child);
                if (i < 0) throw new ArgumentException("child");
                _liste.RemoveAt(i);
                if (newIndex < 0 || newIndex > _liste.Count) newIndex = _liste.Count;
                _liste.Insert(newIndex, child);
                child.PlacerDansZOrdre(newIndex > 0 ? _liste[newIndex - 1] : null);
                _proprietaire.PerformLayout(child, "ChildIndex");
            }

            public int GetChildIndex(Control child) { return GetChildIndex(child, true); }

            public virtual int GetChildIndex(Control child, bool throwException)
            {
                int i = _liste.IndexOf(child);
                if (i < 0 && throwException) throw new ArgumentException("Child is not a child control.");
                return i;
            }

            public bool ContainsKey(string key) { return this[key] != null; }

            public Control[] Find(string key, bool searchAllChildren)
            {
                List<Control> r = new List<Control>();
                Chercher(this, key, searchAllChildren, r);
                return r.ToArray();
            }

            private static void Chercher(ControlCollection c, string key, bool tous, List<Control> r)
            {
                foreach (Control e in c._liste)
                {
                    if (string.Equals(e.Name, key, StringComparison.OrdinalIgnoreCase)) r.Add(e);
                    if (tous && e.HasChildren) Chercher(e.Controls, key, true, r);
                }
            }
            public virtual void Clear() { while (_liste.Count > 0) Remove(_liste[_liste.Count - 1]); }
            public bool Contains(Control control) { return _liste.Contains(control); }
            public int IndexOf(Control control) { return _liste.IndexOf(control); }
            public IEnumerator GetEnumerator() { return _liste.GetEnumerator(); }
            public void CopyTo(Array array, int index) { object[] dest = (object[])array; foreach (Control c in _liste) dest[index++] = c; }

            object IList.this[int index] { get { return _liste[index]; } set { throw new NotSupportedException(); } }
            int IList.Add(object value) { Add((Control)value); return IndexOf((Control)value); }
        }
    }

    public partial class ScrollableControl : Control
    {
        public ScrollableControl() { }
    }

    public partial class ContainerControl : ScrollableControl
    {
        private AutoScaleMode _mode = AutoScaleMode.Inherit;
        private SizeF _dimensions = SizeF.Empty;
        private bool _aEchelonner;

        public ContainerControl() { }

        public AutoScaleMode AutoScaleMode
        {
            get { return _mode; }
            set { _mode = value; _aEchelonner = true; }
        }

        public SizeF AutoScaleDimensions
        {
            get { return _dimensions; }
            set
            {
                if (value.Width < 0 || value.Height < 0) throw new ArgumentOutOfRangeException("value");
                _dimensions = value;
                _aEchelonner = true;
            }
        }

        // Inherit : le mode du conteneur parent, None tout en haut.
        private AutoScaleMode ModeEffectif
        {
            get
            {
                if (_mode != AutoScaleMode.Inherit) return _mode;
                for (Control p = Parent; p != null; p = p.Parent)
                {
                    ContainerControl c = p as ContainerControl;
                    if (c != null && c._mode != AutoScaleMode.Inherit) return c._mode;
                }
                return AutoScaleMode.None;
            }
        }

        // Learn : Font = mesures de la police du conteneur (inférence : la
        // largeur moyenne des 52 lettres latines et la hauteur de la police,
        // comme les valeurs 6x13 / 7x15 que le concepteur écrit), Dpi = les
        // points par pouce de l'écran, None = les dimensions de conception.
        public SizeF CurrentAutoScaleDimensions
        {
            get
            {
                switch (ModeEffectif)
                {
                    case AutoScaleMode.Font:
                        int h, interligne; float l;
                        Gdi.Mesures(Font.Hfont, out h, out interligne, out l);
                        return new SizeF((float)Math.Round(l), h);
                    case AutoScaleMode.Dpi:
                        return new SizeF(Gdi.Dpi(false), Gdi.Dpi(true));
                    default:
                        return _dimensions;
                }
            }
        }

        public SizeF AutoScaleFactor
        {
            get
            {
                SizeF actuel = CurrentAutoScaleDimensions;
                if (_dimensions.Width <= 0 || _dimensions.Height <= 0 || actuel.Width <= 0 || actuel.Height <= 0)
                    return new SizeF(1f, 1f);
                return new SizeF(actuel.Width / _dimensions.Width, actuel.Height / _dimensions.Height);
            }
        }

        // Une fois les dimensions de conception posées et la mise en page
        // reprise : contrôles mis à l'échelle, et les dimensions deviennent
        // celles de l'écran (pas de seconde mise à l'échelle).
        public void PerformAutoScale()
        {
            _aEchelonner = false;
            if (ModeEffectif == AutoScaleMode.None || _dimensions.Width <= 0 || _dimensions.Height <= 0) return;
            SizeF f = AutoScaleFactor;
            if (f.Width != 1f || f.Height != 1f) Scale(f);
            _dimensions = CurrentAutoScaleDimensions;
        }

        internal override void MiseEnPageReprise()
        {
            if (_aEchelonner) PerformAutoScale();
        }

        internal void EchelonnerSiAttendu()
        {
            if (_aEchelonner) PerformAutoScale();
        }
    }

    // ── Form ──

    public partial class Form : ContainerControl
    {
        // Fenêtre de premier niveau, jamais garée sous la fenêtre de stationnement.
        internal override bool NiveauSuperieur { get { return true; } }

        private static readonly List<Form> s_ouvertes = new List<Form>();

        private FormBorderStyle _bordure = FormBorderStyle.Sizable;
        private FormStartPosition _depart = FormStartPosition.WindowsDefaultLocation;
        private bool _maximiser = true, _minimiser = true, _controlBox = true, _barreDesTaches = true;
        private bool _montree, _chargee, _fermeture;
        private CloseReason _raison = CloseReason.None;
        private IButtonControl _accepter, _annuler;
        private Icon _icone;
        private static Icon s_iconeParDefaut;
        private DialogResult _resultat;

        public Form() { }

        // Learn : Form redéclare ClientSize et Size.
        public new Size ClientSize { get { return base.ClientSize; } set { base.ClientSize = value; } }
        public new Size Size { get { return base.Size; } set { base.Size = value; } }

        public DialogResult DialogResult
        {
            get { return _resultat; }
            set
            {
                _resultat = value;
                // Learn : poser un résultat ferme la boîte modale.
                if (Modal && value != DialogResult.None) FinModale();
            }
        }

        [DllImport("user32.dll")]
        private static extern IntPtr LoadIconW(IntPtr instance, IntPtr name);

        // Learn : sans icône posée, l'icône par défaut (ici celle
        // d'application du système, IDI_APPLICATION).
        public Icon Icon
        {
            get
            {
                if (_icone != null) return _icone;
                if (s_iconeParDefaut == null) s_iconeParDefaut = Icon.FromHandle(LoadIconW(IntPtr.Zero, new IntPtr(32512)));
                return s_iconeParDefaut;
            }
            set
            {
                _icone = value;
                PoserIcone();
            }
        }

        // WM_SETICON, grande (1) et petite (0) icône de la fenêtre.
        private void PoserIcone()
        {
            if (!IsHandleCreated) return;
            IntPtr h = _icone != null ? _icone.Handle : IntPtr.Zero;
            Natif.SendMessageW(Handle, 0x0080, new IntPtr(1), h);
            Natif.SendMessageW(Handle, 0x0080, IntPtr.Zero, h);
        }

        // Learn : le bouton cliqué par Entrée ; il devient le bouton par défaut.
        public IButtonControl AcceptButton
        {
            get { return _accepter; }
            set
            {
                if (_accepter == value) return;
                if (_accepter != null) _accepter.NotifyDefault(false);
                _accepter = value;
                if (value != null) value.NotifyDefault(true);
            }
        }

        // Learn : le bouton cliqué par Échap.
        public IButtonControl CancelButton { get { return _annuler; } set { _annuler = value; } }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            // Raccourcis des menus de la fenêtre (#733, lot 5).
            if (RaccourciMenus(keyData)) return true;
            return base.ProcessCmdKey(ref msg, keyData);
        }

        protected override bool ProcessDialogKey(Keys keyData)
        {
            Keys sans = keyData & ~(Keys.Shift | Keys.Control | Keys.Alt);
            if (keyData == Keys.Enter || (sans == Keys.Enter && (keyData & (Keys.Control | Keys.Alt)) == 0))
            {
                // Un bouton qui a le focus se clique lui-même.
                Control focus = Control.FromHandle(Natif.GetFocus());
                IButtonControl b = focus as IButtonControl;
                if (b == null) b = _accepter;
                if (b != null) { b.PerformClick(); return true; }
            }
            else if (keyData == Keys.Escape && _annuler != null)
            {
                _annuler.PerformClick();
                return true;
            }
            return base.ProcessDialogKey(keyData);
        }

        protected override void OnLayout(LayoutEventArgs levent) { base.OnLayout(levent); }

        // Une Form garde sa place ; sa zone cliente est mise à l'échelle.
        protected override void ScaleControl(SizeF factor, BoundsSpecified specified)
        {
            Size c = ClientSize;
            ClientSize = new Size(Fois(c.Width, factor.Width), Fois(c.Height, factor.Height));
        }

        protected override Size DefaultSize { get { return new Size(300, 300); } }

        public event EventHandler Load;
        public event EventHandler Shown;
        public event FormClosingEventHandler FormClosing;
        public event FormClosedEventHandler FormClosed;

        internal static Form[] Ouvertes() { lock (s_ouvertes) return s_ouvertes.ToArray(); }

        public FormBorderStyle FormBorderStyle
        {
            get { return _bordure; }
            set { _bordure = value; MettreStyle(); }
        }

        public FormStartPosition StartPosition { get { return _depart; } set { _depart = value; } }
        public bool MaximizeBox { get { return _maximiser; } set { _maximiser = value; MettreStyle(); } }
        public bool MinimizeBox { get { return _minimiser; } set { _minimiser = value; MettreStyle(); } }
        public bool ControlBox { get { return _controlBox; } set { _controlBox = value; MettreStyle(); } }
        public bool ShowInTaskbar { get { return _barreDesTaches; } set { _barreDesTaches = value; } }

        private void MettreStyle()
        {
            // Changer de bordure après création demanderait de refaire la
            // fenêtre ; l'appli la règle dans InitializeComponent, avant.
        }

        internal override int StyleFenetre
        {
            get
            {
                int s = Natif.WS_CLIPCHILDREN | Natif.WS_CLIPSIBLINGS;
                switch (_bordure)
                {
                    case FormBorderStyle.None: s |= Natif.WS_POPUP; break;
                    case FormBorderStyle.Sizable:
                    case FormBorderStyle.SizableToolWindow:
                        s |= Natif.WS_CAPTION | Natif.WS_THICKFRAME; break;
                    default: s |= Natif.WS_CAPTION; break;
                }
                if (_bordure != FormBorderStyle.None && _controlBox)
                {
                    s |= Natif.WS_SYSMENU;
                    if (_bordure != FormBorderStyle.FixedToolWindow && _bordure != FormBorderStyle.SizableToolWindow)
                    {
                        if (_maximiser) s |= Natif.WS_MAXIMIZEBOX;
                        if (_minimiser) s |= Natif.WS_MINIMIZEBOX;
                    }
                }
                return s;
            }
        }

        internal override int StyleEtendu
        {
            get
            {
                int e = Natif.WS_EX_CONTROLPARENT | Natif.WS_EX_WINDOWEDGE;
                if (_bordure == FormBorderStyle.FixedDialog) e |= Natif.WS_EX_DLGMODALFRAME;
                if (_bordure == FormBorderStyle.Fixed3D) e |= Natif.WS_EX_CLIENTEDGE;
                if (_bordure == FormBorderStyle.FixedToolWindow || _bordure == FormBorderStyle.SizableToolWindow)
                    e |= Natif.WS_EX_TOOLWINDOW;
                if (TopMost) e |= 0x8; // WS_EX_TOPMOST
                if (!ShowInTaskbar) e |= Natif.WS_EX_TOOLWINDOW;
                return e;
            }
        }

        internal override Rectangle BornesCreation
        {
            get
            {
                Rectangle b = Bounds;
                switch (_depart)
                {
                    case FormStartPosition.CenterParent:
                        Form centre = ParentDeCentrage;
                        if (centre != null && centre.IsHandleCreated)
                        {
                            Rectangle pr = Natif.Rect(centre.Handle, false);
                            return new Rectangle(pr.X + (pr.Width - b.Width) / 2, pr.Y + (pr.Height - b.Height) / 2, b.Width, b.Height);
                        }
                        goto case FormStartPosition.CenterScreen;
                    case FormStartPosition.CenterScreen:
                        int sw = Natif.GetSystemMetrics(0), sh = Natif.GetSystemMetrics(1);
                        return new Rectangle(Math.Max(0, (sw - b.Width) / 2), Math.Max(0, (sh - b.Height) / 2), b.Width, b.Height);
                    case FormStartPosition.WindowsDefaultLocation:
                        return new Rectangle(Natif.CW_USEDEFAULT, Natif.CW_USEDEFAULT, b.Width, b.Height);
                    case FormStartPosition.WindowsDefaultBounds:
                        return new Rectangle(Natif.CW_USEDEFAULT, Natif.CW_USEDEFAULT, Natif.CW_USEDEFAULT, Natif.CW_USEDEFAULT);
                    default:
                        return b;
                }
            }
        }

        protected override void CreateHandle()
        {
            base.CreateHandle();
            if (_icone != null) PoserIcone();
            PoserMenus();
            lock (s_ouvertes) if (!s_ouvertes.Contains(this)) s_ouvertes.Add(this);
        }

        protected override void SetVisibleCore(bool value)
        {
            if (value && !_chargee)
            {
                // Learn : Load avant le premier affichage, Shown juste après.
                EchelonnerSiAttendu();
                CreateControl();
                _chargee = true;
                OnLoad(EventArgs.Empty);
                if (IsDisposed) return;
                PerformLayout();
            }
            base.SetVisibleCore(value);
            if (value && !_montree && IsHandleCreated)
            {
                _montree = true;
                EtatAuPremierAffichage();
                Natif.UpdateWindow(Handle);
                OnShown(EventArgs.Empty);
            }
        }

        protected virtual void OnLoad(EventArgs e) { EventHandler h = Load; if (h != null) h(this, e); }
        protected virtual void OnShown(EventArgs e) { EventHandler h = Shown; if (h != null) h(this, e); }
        protected virtual void OnFormClosing(FormClosingEventArgs e) { FormClosingEventHandler h = FormClosing; if (h != null) h(this, e); }
        protected virtual void OnFormClosed(FormClosedEventArgs e) { FormClosedEventHandler h = FormClosed; if (h != null) h(this, e); }

        // Learn : Close envoie la fermeture (FormClosing annulable, raison
        // UserClosing), puis FormClosed et la fenêtre est détruite.
        public void Close()
        {
            if (Modal && DialogResult == DialogResult.None) DialogResult = DialogResult.Cancel;
            if (!IsHandleCreated) { Dispose(); return; }
            Natif.PostMessageW(Handle, Natif.WM_CLOSE, IntPtr.Zero, IntPtr.Zero);
            _raison = CloseReason.UserClosing;
        }

        internal bool FermerPour(CloseReason raison)
        {
            if (_fermeture || IsDisposed) return true;
            FormClosingEventArgs e = new FormClosingEventArgs(raison, false);
            OnFormClosing(e);
            if (e.Cancel) return false;
            _fermeture = true;
            OnFormClosed(new FormClosedEventArgs(raison));
            lock (s_ouvertes) s_ouvertes.Remove(this);
            Dispose();
            return true;
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == Natif.WM_CLOSE)
            {
                CloseReason r = _raison == CloseReason.None ? CloseReason.UserClosing : _raison;
                _raison = CloseReason.None;
                if (Modal) FermerModale(r); else FermerPour(r);
                m.Result = IntPtr.Zero;
                return;
            }
            if (MessageForme(ref m)) return;
            base.WndProc(ref m);
        }
    }
}
