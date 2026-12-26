// System.Windows.Forms.VisualStyles de la mscorlib Winlux (#733) : rendu de
// parties de thème, posé sur le uxtheme de Winlux (IsAppThemed,
// OpenThemeData, IsThemePartDefined, DrawThemeBackground…). Winlux dessine
// lui-même ses contrôles : uxtheme ne rend aucun thème aux programmes, donc
// VisualStyleRenderer.IsSupported est faux et les programmes prennent leur
// dessin de repli, comme la documentation le prévoit. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « VisualStyleRenderer », « VisualStyleElement », « VisualStyleInformation »)
// et celle de l'API Win32 (« Visual Styles Reference » : OpenThemeData,
// IsThemePartDefined, DrawThemeBackground, DrawThemeParentBackground,
// GetThemeBackgroundContentRect, « Parts and States »). Aucun code de
// Microsoft, de Mono ou de Wine.
using System;
using System.Drawing;
using System.Runtime.InteropServices;

namespace System.Windows.Forms.VisualStyles
{
    internal static class Theme
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct RECT { public int Left, Top, Right, Bottom; }

        [DllImport("uxtheme.dll")] public static extern int IsAppThemed();
        [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)] public static extern IntPtr OpenThemeData(IntPtr hwnd, string classList);
        [DllImport("uxtheme.dll")] public static extern int CloseThemeData(IntPtr theme);
        [DllImport("uxtheme.dll")] public static extern int IsThemePartDefined(IntPtr theme, int part, int state);
        [DllImport("uxtheme.dll")] public static extern int DrawThemeBackground(IntPtr theme, IntPtr hdc, int part, int state, ref RECT rect, IntPtr clip);
        [DllImport("uxtheme.dll")] public static extern int DrawThemeParentBackground(IntPtr hwnd, IntPtr hdc, IntPtr rect);
        [DllImport("uxtheme.dll")] public static extern int GetThemeBackgroundContentRect(IntPtr theme, IntPtr hdc, int part, int state, ref RECT bounds, out RECT content);
        [DllImport("uxtheme.dll")] public static extern int IsThemeBackgroundPartiallyTransparent(IntPtr theme, int part, int state);

        public static RECT Vers(Rectangle r) { RECT x; x.Left = r.Left; x.Top = r.Top; x.Right = r.Right; x.Bottom = r.Bottom; return x; }
        public static Rectangle De(RECT r) { return Rectangle.FromLTRB(r.Left, r.Top, r.Right, r.Bottom); }
    }

    public static class VisualStyleInformation
    {
        public static bool IsSupportedByOS { get { return true; } }
        public static bool IsEnabledByUser { get { return Theme.IsAppThemed() != 0; } }
    }

    public class VisualStyleElement
    {
        private readonly string _classe;
        private readonly int _partie, _etat;

        private VisualStyleElement(string className, int part, int state) { _classe = className; _partie = part; _etat = state; }

        public static VisualStyleElement CreateElement(string className, int part, int state)
        {
            if (className == null) throw new ArgumentNullException("className");
            return new VisualStyleElement(className, part, state);
        }

        public string ClassName { get { return _classe; } }
        public int Part { get { return _partie; } }
        public int State { get { return _etat; } }

        // Classe « PROGRESS » : PP_BAR 1, PP_BARVERT 2, PP_CHUNK 3,
        // PP_CHUNKVERT 4.
        public static class ProgressBar
        {
            public static class Bar { public static VisualStyleElement Normal { get { return CreateElement("PROGRESS", 1, 0); } } }
            public static class BarVertical { public static VisualStyleElement Normal { get { return CreateElement("PROGRESS", 2, 0); } } }
            public static class Chunk { public static VisualStyleElement Normal { get { return CreateElement("PROGRESS", 3, 0); } } }
            public static class ChunkVertical { public static VisualStyleElement Normal { get { return CreateElement("PROGRESS", 4, 0); } } }
        }

        // Classe « BUTTON » : BP_PUSHBUTTON 1 (PBS_NORMAL 1, HOT 2, PRESSED 3,
        // DISABLED 4, DEFAULTED 5), BP_RADIOBUTTON 2, BP_CHECKBOX 3.
        public static class Button
        {
            public static class PushButton
            {
                public static VisualStyleElement Normal { get { return CreateElement("BUTTON", 1, 1); } }
                public static VisualStyleElement Hot { get { return CreateElement("BUTTON", 1, 2); } }
                public static VisualStyleElement Pressed { get { return CreateElement("BUTTON", 1, 3); } }
                public static VisualStyleElement Disabled { get { return CreateElement("BUTTON", 1, 4); } }
                public static VisualStyleElement Default { get { return CreateElement("BUTTON", 1, 5); } }
            }
        }
    }

    public sealed class VisualStyleRenderer
    {
        private string _classe;
        private int _partie, _etat;
        private IntPtr _theme;

        public static bool IsSupported
        {
            get { return Application.RenderWithVisualStyles && Theme.IsAppThemed() != 0; }
        }

        public static bool IsElementDefined(VisualStyleElement element)
        {
            if (element == null) throw new ArgumentNullException("element");
            if (!IsSupported) return false;
            IntPtr t = Theme.OpenThemeData(IntPtr.Zero, element.ClassName);
            if (t == IntPtr.Zero) return false;
            try { return Theme.IsThemePartDefined(t, element.Part, 0) != 0; }
            finally { Theme.CloseThemeData(t); }
        }

        public VisualStyleRenderer(VisualStyleElement element) : this(element.ClassName, element.Part, element.State) { }

        public VisualStyleRenderer(string className, int part, int state)
        {
            if (!IsSupported) throw new InvalidOperationException("Visual styles are not enabled.");
            SetParameters(className, part, state);
        }

        public string Class { get { return _classe; } }
        public int Part { get { return _partie; } }
        public int State { get { return _etat; } }
        public IntPtr Handle { get { return _theme; } }
        public int LastHResult { get; private set; }

        public void SetParameters(VisualStyleElement element) { SetParameters(element.ClassName, element.Part, element.State); }

        public void SetParameters(string className, int part, int state)
        {
            IntPtr t = Theme.OpenThemeData(IntPtr.Zero, className);
            if (t == IntPtr.Zero || Theme.IsThemePartDefined(t, part, 0) == 0)
            {
                if (t != IntPtr.Zero) Theme.CloseThemeData(t);
                throw new ArgumentException("The visual style element is not defined.");
            }
            if (_theme != IntPtr.Zero) Theme.CloseThemeData(_theme);
            _theme = t; _classe = className; _partie = part; _etat = state;
        }

        public void DrawBackground(IDeviceContext dc, Rectangle bounds)
        {
            if (dc == null) throw new ArgumentNullException("dc");
            IntPtr hdc = dc.GetHdc();
            try { Theme.RECT r = Theme.Vers(bounds); LastHResult = Theme.DrawThemeBackground(_theme, hdc, _partie, _etat, ref r, IntPtr.Zero); }
            finally { dc.ReleaseHdc(); }
        }

        public void DrawBackground(IDeviceContext dc, Rectangle bounds, Rectangle clipRectangle) { DrawBackground(dc, bounds); }

        public void DrawParentBackground(IDeviceContext dc, Rectangle bounds, Control childControl)
        {
            if (dc == null) throw new ArgumentNullException("dc");
            if (childControl == null) throw new ArgumentNullException("childControl");
            IntPtr hdc = dc.GetHdc();
            try { LastHResult = Theme.DrawThemeParentBackground(childControl.Handle, hdc, IntPtr.Zero); }
            finally { dc.ReleaseHdc(); }
        }

        public Rectangle GetBackgroundContentRectangle(IDeviceContext dc, Rectangle bounds)
        {
            if (dc == null) throw new ArgumentNullException("dc");
            IntPtr hdc = dc.GetHdc();
            try
            {
                Theme.RECT r = Theme.Vers(bounds), c;
                LastHResult = Theme.GetThemeBackgroundContentRect(_theme, hdc, _partie, _etat, ref r, out c);
                return LastHResult == 0 ? Theme.De(c) : bounds;
            }
            finally { dc.ReleaseHdc(); }
        }

        public bool IsBackgroundPartiallyTransparent()
        {
            return Theme.IsThemeBackgroundPartiallyTransparent(_theme, _partie, _etat) != 0;
        }
    }
}
