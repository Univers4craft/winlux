// System.Windows.Forms.Cursor et Cursors de la mscorlib Winlux (#733) : les
// curseurs du système chargés par notre user32 (LoadCursorW), et le curseur
// d'un contrôle posé à WM_SETCURSOR. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Cursor Class », « Cursors Class ») et celle de l'API Win32
// (LoadCursorW, SetCursor, GetCursorPos, SetCursorPos, identifiants IDC_*).
// Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Drawing;
using System.Runtime.InteropServices;

namespace System.Windows.Forms
{
    public sealed class Cursor : IDisposable
    {
        [DllImport("user32.dll")] private static extern IntPtr LoadCursorW(IntPtr instance, IntPtr name);
        [DllImport("user32.dll")] private static extern IntPtr SetCursor(IntPtr cursor);
        [DllImport("user32.dll")] private static extern IntPtr GetCursor();
        [DllImport("user32.dll")] private static extern bool GetCursorPos(IntPtr point);
        [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] private static extern int ShowCursor(bool show);

        private readonly IntPtr _handle;
        private readonly int _id;

        internal Cursor(int id)
        {
            _id = id;
            _handle = LoadCursorW(IntPtr.Zero, new IntPtr(id));
        }

        public Cursor(IntPtr handle)
        {
            if (handle == IntPtr.Zero) throw new ArgumentException("Win32 handle that was passed to Cursor is not valid or is the wrong type.", "handle");
            _handle = handle;
        }

        public IntPtr Handle { get { return _handle; } }
        public Size Size { get { return new Size(32, 32); } }
        public Point HotSpot { get { return Point.Empty; } }
        public object Tag { get; set; }

        public static Cursor Current
        {
            get
            {
                IntPtr h = GetCursor();
                return h == IntPtr.Zero ? null : new Cursor(h);
            }
            set { SetCursor(value != null ? value._handle : IntPtr.Zero); }
        }

        public static Point Position
        {
            get
            {
                IntPtr p = Marshal.AllocHGlobal(8);
                GetCursorPos(p);
                Point r = new Point(Marshal.ReadInt32(p, 0), Marshal.ReadInt32(p, 4));
                Marshal.FreeHGlobal(p);
                return r;
            }
            set { SetCursorPos(value.X, value.Y); }
        }

        public static void Show() { ShowCursor(true); }
        public static void Hide() { ShowCursor(false); }

        internal void Poser() { SetCursor(_handle); }

        public void Dispose() { }

        public override bool Equals(object obj) { Cursor c = obj as Cursor; return c != null && c._handle == _handle; }
        public override int GetHashCode() { return _handle.GetHashCode(); }
        public override string ToString() { return "[Cursor: " + (_id != 0 ? Cursors.Nom(_id) : "Handle") + "]"; }
    }

    public sealed class Cursors
    {
        private static readonly System.Collections.Generic.Dictionary<int, Cursor> s_cache =
            new System.Collections.Generic.Dictionary<int, Cursor>();

        private Cursors() { }

        private static Cursor De(int id)
        {
            lock (s_cache)
            {
                Cursor c;
                if (!s_cache.TryGetValue(id, out c)) { c = new Cursor(id); s_cache[id] = c; }
                return c;
            }
        }

        internal static string Nom(int id)
        {
            switch (id)
            {
                case 32512: return "Default"; case 32513: return "IBeam"; case 32514: return "WaitCursor";
                case 32515: return "Cross"; case 32516: return "UpArrow"; case 32642: return "SizeNWSE";
                case 32643: return "SizeNESW"; case 32644: return "SizeWE"; case 32645: return "SizeNS";
                case 32646: return "SizeAll"; case 32648: return "No"; case 32649: return "Hand";
                case 32650: return "AppStarting"; case 32651: return "Help";
                default: return id.ToString();
            }
        }

        public static Cursor Default { get { return De(32512); } }
        public static Cursor Arrow { get { return De(32512); } }
        public static Cursor IBeam { get { return De(32513); } }
        public static Cursor WaitCursor { get { return De(32514); } }
        public static Cursor Cross { get { return De(32515); } }
        public static Cursor UpArrow { get { return De(32516); } }
        public static Cursor SizeNWSE { get { return De(32642); } }
        public static Cursor SizeNESW { get { return De(32643); } }
        public static Cursor SizeWE { get { return De(32644); } }
        public static Cursor SizeNS { get { return De(32645); } }
        public static Cursor SizeAll { get { return De(32646); } }
        public static Cursor VSplit { get { return De(32645); } }
        public static Cursor HSplit { get { return De(32644); } }
        public static Cursor No { get { return De(32648); } }
        public static Cursor Hand { get { return De(32649); } }
        public static Cursor AppStarting { get { return De(32650); } }
        public static Cursor Help { get { return De(32651); } }
    }
}
