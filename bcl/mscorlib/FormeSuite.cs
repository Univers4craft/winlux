// System.Windows.Forms de la mscorlib Winlux, lot 1 suite (#733) : boîtes
// modales (ShowDialog), propriétaire, activation, état de la fenêtre,
// premier plan, ActiveControl, défilement automatique, filtres de messages,
// formulaires ouverts et minuteur. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Form.ShowDialog », « Form.Owner », « Form.Activated », « Form.TopMost »,
// « Form.WindowState », « Form.KeyPreview », « ContainerControl.ActiveControl »,
// « ScrollableControl.AutoScroll », « Application.OpenForms »,
// « Application.AddMessageFilter », « FormCollection »,
// « ReadOnlyCollectionBase », « Timer Class (System.Windows.Forms) ») et
// celle de l'API Win32 (EnableWindow, WM_ACTIVATE, SetTimer, WM_TIMER).
// Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Globalization;
using System.Runtime.InteropServices;

namespace System.Collections
{
    // Learn « ReadOnlyCollectionBase » : base des collections en lecture seule.
    public abstract class ReadOnlyCollectionBase : ICollection, IEnumerable
    {
        private readonly List<object> _liste = new List<object>();

        internal List<object> Liste { get { return _liste; } }

        public virtual int Count { get { return _liste.Count; } }
        public virtual IEnumerator GetEnumerator() { return _liste.GetEnumerator(); }
    }
}

namespace System.Windows.Forms
{
    public enum SizeGripStyle { Auto = 0, Show = 1, Hide = 2 }

    // Learn « FormCollection » : Application.OpenForms.
    public class FormCollection : ReadOnlyCollectionBase
    {
        internal FormCollection(Form[] formes) { foreach (Form f in formes) Liste.Add(f); }

        public virtual Form this[int index] { get { return (Form)Liste[index]; } }

        public virtual Form this[string name]
        {
            get
            {
                foreach (Form f in Liste)
                    if (string.Equals(f.Name, name, StringComparison.OrdinalIgnoreCase)) return f;
                return null;
            }
        }
    }

    public sealed partial class Application
    {
        private static readonly List<IMessageFilter> s_filtres = new List<IMessageFilter>();

        public static event EventHandler Idle;
        public static event EventHandler ApplicationExit;
        public static event System.Threading.ThreadExceptionEventHandler ThreadException;

        public static FormCollection OpenForms { get { return new FormCollection(Form.Ouvertes()); } }

        public static void AddMessageFilter(IMessageFilter value)
        {
            if (value == null) return;
            lock (s_filtres) s_filtres.Add(value);
        }

        public static void RemoveMessageFilter(IMessageFilter value)
        {
            lock (s_filtres) s_filtres.Remove(value);
        }

        // Learn : la culture du fil de l'interface.
        public static CultureInfo CurrentCulture
        {
            get { return CultureInfo.CurrentCulture; }
            set { CultureInfo.DefaultThreadCurrentCulture = value; }
        }

        public static string ExecutablePath
        {
            get
            {
                System.Reflection.Assembly a = System.Reflection.Assembly.GetEntryAssembly();
                return a != null ? a.Location : "";
            }
        }

        public static string StartupPath { get { return System.IO.Path.GetDirectoryName(ExecutablePath); } }

        public static bool MessageLoop { get { return s_boucles > 0; } }
        internal static int s_boucles;

        public static bool UseWaitCursor { get; set; }

        public static void SetUnhandledExceptionMode(UnhandledExceptionMode mode) { }
        public static void SetUnhandledExceptionMode(UnhandledExceptionMode mode, bool threadScope) { }

        public static void RaiseIdle(EventArgs e) { EventHandler h = Idle; if (h != null) h(null, e); }

        internal static void SignalerSortie() { EventHandler h = ApplicationExit; if (h != null) h(null, EventArgs.Empty); }

        internal static bool SignalerException(Exception ex)
        {
            System.Threading.ThreadExceptionEventHandler h = ThreadException;
            if (h == null) return false;
            h(null, new System.Threading.ThreadExceptionEventArgs(ex));
            return true;
        }

        // Un message de la file : filtres, touches du contrôle visé, puis envoi.
        internal static void Distribuer(IntPtr msg)
        {
            if (s_filtres.Count > 0)
            {
                int n = IntPtr.Size;
                Message m = Message.Create(Marshal.ReadIntPtr(msg, 0), Marshal.ReadInt32(msg, n),
                    Marshal.ReadIntPtr(msg, 2 * n), Marshal.ReadIntPtr(msg, 3 * n));
                IMessageFilter[] filtres;
                lock (s_filtres) filtres = s_filtres.ToArray();
                foreach (IMessageFilter f in filtres)
                    if (f.PreFilterMessage(ref m)) return;
            }
            if (Natif.PreTraiter(msg)) return;
            Natif.TranslateMessage(msg);
            Natif.DispatchMessageW(msg);
        }
    }

    public enum UnhandledExceptionMode { Automatic = 0, ThrowException = 1, CatchException = 2 }

    public partial class ScrollableControl
    {
        private bool _defilementAuto;
        private Point _positionDefilement;
        private Size _margeDefilement, _tailleMinDefilement;

        public virtual bool AutoScroll
        {
            get { return _defilementAuto; }
            set { _defilementAuto = value; }
        }

        // Learn : position négative du coin de la zone affichée.
        public Point AutoScrollPosition
        {
            get { return _positionDefilement; }
            set { _positionDefilement = new Point(-Math.Abs(value.X), -Math.Abs(value.Y)); }
        }

        public Size AutoScrollMargin { get { return _margeDefilement; } set { _margeDefilement = value; } }
        public Size AutoScrollMinSize { get { return _tailleMinDefilement; } set { _tailleMinDefilement = value; } }

        public void ScrollControlIntoView(Control activeControl) { }
    }

    public partial class ContainerControl
    {
        private Control _actif;

        // Learn : le contrôle actif du conteneur (celui qui a le focus).
        public Control ActiveControl
        {
            get
            {
                Control f = Control.FromChildHandle(Natif.GetFocus());
                if (f != null && f != this && Contains(f)) return f;
                return _actif;
            }
            set
            {
                if (value != null && !Contains(value)) throw new ArgumentException("Invalid active control.");
                _actif = value;
                if (value != null && value.IsHandleCreated) value.Focus();
            }
        }

        public virtual bool Validate() { return true; }
        public bool ValidateChildren() { return true; }
    }

    public partial class Form
    {
        private bool _modale, _finModale, _premierPlan, _apercuTouches, _montrerIcone = true, _rtlMiroir;
        private Form _proprietaire;
        private readonly List<Form> _possedees = new List<Form>();
        private FormWindowState _etat = FormWindowState.Normal;
        private SizeGripStyle _poignee = SizeGripStyle.Auto;
        private double _opacite = 1.0;
        private static Form s_active;

        public event EventHandler Activated, Deactivate, ResizeBegin, ResizeEnd;

        public bool Modal { get { return _modale; } }

        public static Form ActiveForm { get { return s_active; } }

        // Learn : un formulaire possédé reste au-dessus de son propriétaire,
        // et se ferme avec lui.
        public Form Owner
        {
            get { return _proprietaire; }
            set
            {
                if (_proprietaire != null) _proprietaire._possedees.Remove(this);
                _proprietaire = value;
                if (value != null && !value._possedees.Contains(this)) value._possedees.Add(this);
                if (IsHandleCreated)
                    Natif.SetWindowLongPtrW(Handle, -8, value != null ? value.Handle : IntPtr.Zero); // GWLP_HWNDPARENT
            }
        }

        public Form[] OwnedForms { get { return _possedees.ToArray(); } }

        public void AddOwnedForm(Form ownedForm) { if (ownedForm != null) ownedForm.Owner = this; }
        public void RemoveOwnedForm(Form ownedForm) { if (ownedForm != null && ownedForm._proprietaire == this) ownedForm.Owner = null; }

        public bool TopMost
        {
            get { return _premierPlan; }
            set
            {
                _premierPlan = value;
                if (IsHandleCreated)
                    Natif.SetWindowPos(Handle, new IntPtr(value ? -1 : -2), 0, 0, 0, 0, Natif.SWP_NOMOVE | Natif.SWP_NOSIZE | Natif.SWP_NOACTIVATE);
            }
        }

        public bool KeyPreview { get { return _apercuTouches; } set { _apercuTouches = value; } }
        public bool ShowIcon { get { return _montrerIcone; } set { _montrerIcone = value; } }
        public SizeGripStyle SizeGripStyle { get { return _poignee; } set { _poignee = value; } }
        public virtual bool RightToLeftLayout { get { return _rtlMiroir; } set { _rtlMiroir = value; } }
        public double Opacity { get { return _opacite; } set { _opacite = Math.Max(0, Math.Min(1, value)); } }
        public bool IsMdiContainer { get; set; }
        public bool HelpButton { get; set; }
        public Size AutoScaleBaseSize { get; set; }

        // Learn : Form redéclare Location.
        public new Point Location { get { return base.Location; } set { base.Location = value; } }

        public FormWindowState WindowState
        {
            get
            {
                if (IsHandleCreated)
                {
                    if (Natif.IsIconic(Handle)) return FormWindowState.Minimized;
                    if (Natif.IsZoomed(Handle)) return FormWindowState.Maximized;
                    return FormWindowState.Normal;
                }
                return _etat;
            }
            set
            {
                _etat = value;
                if (IsHandleCreated && Visible) AppliquerEtat();
            }
        }

        // SW_SHOWMINIMIZED 2, SW_MAXIMIZE 3, SW_RESTORE 9.
        private void AppliquerEtat()
        {
            int cmd = _etat == FormWindowState.Maximized ? 3 : _etat == FormWindowState.Minimized ? 2 : 9;
            Natif.ShowWindow(Handle, cmd);
        }

        internal void EtatAuPremierAffichage()
        {
            if (_etat != FormWindowState.Normal) AppliquerEtat();
        }

        public void Activate()
        {
            if (!IsHandleCreated || !Visible) return;
            Natif.SetForegroundWindow(Handle);
            Natif.SetActiveWindow(Handle);
        }

        public void Show(IWin32Window owner)
        {
            Form f = owner as Form;
            if (f == this) throw new InvalidOperationException("Form that is already displayed modally cannot be displayed as a modal dialog box.");
            if (f != null) Owner = f;
            Show();
        }

        protected virtual void OnActivated(EventArgs e) { EventHandler h = Activated; if (h != null) h(this, e); }
        protected virtual void OnDeactivate(EventArgs e) { EventHandler h = Deactivate; if (h != null) h(this, e); }
        protected virtual void OnResizeBegin(EventArgs e) { EventHandler h = ResizeBegin; if (h != null) h(this, e); }
        protected virtual void OnResizeEnd(EventArgs e) { EventHandler h = ResizeEnd; if (h != null) h(this, e); }

        // WM_ACTIVATE (LOWORD de wParam : 0 = désactivée), WM_ENTERSIZEMOVE,
        // WM_EXITSIZEMOVE.
        private bool MessageForme(ref Message m)
        {
            switch (m.Msg)
            {
                case 0x0006:
                    bool actif = (m.WParam.ToInt64() & 0xFFFF) != 0;
                    if (actif) { s_active = this; OnActivated(EventArgs.Empty); }
                    else { if (s_active == this) s_active = null; OnDeactivate(EventArgs.Empty); }
                    return false;
                case 0x0231: OnResizeBegin(EventArgs.Empty); return false;
                case 0x0232: OnResizeEnd(EventArgs.Empty); return false;
            }
            return false;
        }

        // ── Boîte modale ──

        public DialogResult ShowDialog() { return ShowDialog(null); }

        public DialogResult ShowDialog(IWin32Window owner)
        {
            if (_modale) throw new InvalidOperationException("Form that is already displayed modally cannot be displayed as a modal dialog box.");
            if (Visible) throw new InvalidOperationException("Form that is already visible cannot be displayed as a modal dialog box. Set the form's visible property to false before calling showDialog.");
            if (owner == this) throw new ArgumentException("Forms cannot own themselves or their owners.", "owner");
            IntPtr hProprio = owner != null ? owner.Handle : Natif.GetActiveWindow();
            if (hProprio == IntPtr.Zero && s_active != null && s_active != this && s_active.IsHandleCreated) hProprio = s_active.Handle;
            Form proprio = Control.FromHandle(hProprio) as Form;
            if (proprio != null && _proprietaire == null) _proprietaireModal = proprio;
            _modale = true;
            _finModale = false;
            _resultat = DialogResult.None;
            Application.s_boucles++;
            try
            {
                if (hProprio != IntPtr.Zero) Natif.EnableWindow(hProprio, false);
                Visible = true;
                if (IsHandleCreated && hProprio != IntPtr.Zero) Natif.SetWindowLongPtrW(Handle, -8, hProprio);
                Activate();
                IntPtr msg = Marshal.AllocHGlobal(48);
                try
                {
                    while (!_finModale && !IsDisposed && Natif.GetMessageW(msg, IntPtr.Zero, 0, 0) > 0)
                        Application.Distribuer(msg);
                }
                finally { Marshal.FreeHGlobal(msg); }
            }
            finally
            {
                Application.s_boucles--;
                if (hProprio != IntPtr.Zero)
                {
                    Natif.EnableWindow(hProprio, true);
                    Natif.SetActiveWindow(hProprio);
                }
                _modale = false;
                _proprietaireModal = null;
                if (!IsDisposed) Visible = false;
            }
            if (_resultat == DialogResult.None) _resultat = DialogResult.Cancel;
            return _resultat;
        }

        private Form _proprietaireModal;

        // Propriétaire servant à centrer (CenterParent) : celui de la boîte
        // modale, sinon Owner.
        internal Form ParentDeCentrage { get { return _proprietaireModal ?? _proprietaire; } }

        private void FinModale()
        {
            _finModale = true;
            if (IsHandleCreated) Natif.PostMessageW(Handle, 0, IntPtr.Zero, IntPtr.Zero); // WM_NULL réveille la boucle
        }

        // Learn : une boîte modale fermée est cachée, pas détruite ; son
        // résultat vaut Cancel si personne ne l'a posé.
        private void FermerModale(CloseReason raison)
        {
            FormClosingEventArgs e = new FormClosingEventArgs(raison, false);
            OnFormClosing(e);
            if (e.Cancel) { _resultat = DialogResult.None; return; }
            OnFormClosed(new FormClosedEventArgs(raison));
            if (_resultat == DialogResult.None) _resultat = DialogResult.Cancel;
            FinModale();
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                foreach (Form f in _possedees.ToArray()) f.Dispose();
                if (_proprietaire != null) _proprietaire._possedees.Remove(this);
                lock (s_ouvertes) s_ouvertes.Remove(this);
                if (s_active == this) s_active = null;
            }
            base.Dispose(disposing);
        }

        // Fenêtre possédée : créée avec son propriétaire (au-dessus de lui).
        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams cp = base.CreateParams;
                Form p = ParentDeCentrage;
                if (Parent == null && p != null && p.IsHandleCreated) cp.Parent = p.Handle;
                return cp;
            }
        }

        public void CenterToScreen()
        {
            int sw = Natif.GetSystemMetrics(0), sh = Natif.GetSystemMetrics(1);
            Location = new Point(Math.Max(0, (sw - Width) / 2), Math.Max(0, (sh - Height) / 2));
        }

        protected void CenterToParent()
        {
            Form p = ParentDeCentrage;
            if (p == null) { CenterToScreen(); return; }
            Rectangle r = p.Bounds;
            Location = new Point(r.X + (r.Width - Width) / 2, r.Y + (r.Height - Height) / 2);
        }
    }

    // ── Minuteur (Learn « Timer Class », espace System.Windows.Forms) ──

    public class Timer : Component
    {
        private static Control s_fenetre;
        private static readonly Dictionary<int, Timer> s_actifs = new Dictionary<int, Timer>();
        private static int s_prochain = 1;

        private int _intervalle = 100;
        private bool _actif;
        private int _id;
        private object _tag;

        public event EventHandler Tick;

        public Timer() { }
        public Timer(IContainer container) : this() { if (container != null) container.Add(this); }

        public object Tag { get { return _tag; } set { _tag = value; } }

        public int Interval
        {
            get { return _intervalle; }
            set
            {
                if (value < 1) throw new ArgumentOutOfRangeException("Interval", "Interval '" + value + "' is not a valid value. Interval must be greater than 0.");
                _intervalle = value;
                if (_actif) { Arreter(); Demarrer(); }
            }
        }

        public virtual bool Enabled
        {
            get { return _actif; }
            set
            {
                if (value == _actif) return;
                if (value) Demarrer(); else Arreter();
            }
        }

        public void Start() { Enabled = true; }
        public void Stop() { Enabled = false; }

        protected virtual void OnTick(EventArgs e) { EventHandler h = Tick; if (h != null) h(this, e); }

        // Une fenêtre cachée du fil de l'interface reçoit les WM_TIMER.
        private static Control Fenetre
        {
            get
            {
                if (s_fenetre == null || !s_fenetre.IsHandleCreated)
                {
                    s_fenetre = new FenetreMinuteur();
                    s_fenetre.CreateControl();
                }
                return s_fenetre;
            }
        }

        private void Demarrer()
        {
            _actif = true;
            lock (s_actifs)
            {
                _id = s_prochain++;
                s_actifs[_id] = this;
            }
            Natif.SetTimer(Fenetre.Handle, new IntPtr(_id), _intervalle, IntPtr.Zero);
        }

        private void Arreter()
        {
            _actif = false;
            if (_id != 0 && s_fenetre != null && s_fenetre.IsHandleCreated) Natif.KillTimer(s_fenetre.Handle, new IntPtr(_id));
            lock (s_actifs) s_actifs.Remove(_id);
            _id = 0;
        }

        internal static void Declencher(int id)
        {
            Timer t;
            lock (s_actifs) s_actifs.TryGetValue(id, out t);
            if (t != null && t._actif) t.OnTick(EventArgs.Empty);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && _actif) Arreter();
            base.Dispose(disposing);
        }

        public override string ToString() { return base.ToString() + ", Interval: " + _intervalle; }

        private sealed class FenetreMinuteur : Control
        {
        // Fenêtre de premier niveau, jamais garée sous la fenêtre de stationnement.
        internal override bool NiveauSuperieur { get { return true; } }

            protected override void WndProc(ref Message m)
            {
                if (m.Msg == 0x0113) // WM_TIMER
                {
                    Declencher((int)m.WParam.ToInt64());
                    m.Result = IntPtr.Zero;
                    return;
                }
                base.WndProc(ref m);
            }
        }
    }
}

namespace System.Threading
{
    public class ThreadExceptionEventArgs : EventArgs
    {
        private readonly Exception _e;
        public ThreadExceptionEventArgs(Exception t) { _e = t; }
        public Exception Exception { get { return _e; } }
    }

    public delegate void ThreadExceptionEventHandler(object sender, ThreadExceptionEventArgs e);
}

namespace System.Windows.Forms
{
    // FeatureSupport / OSFeature : Learn décrit des objets de fonction
    // (LayeredWindows, Themes) qu'on interroge par IsPresent. Winlux dessine
    // ses contrôles lui-même : les fenêtres en couches sont là, les thèmes
    // visuels (contextes d'activation de comctl32 v6) ne le sont pas.
    public abstract class FeatureSupport : IFeatureSupport
    {
        protected FeatureSupport() { }

        public abstract Version GetVersionPresent(object feature);
        public virtual bool IsPresent(object feature) { return GetVersionPresent(feature) != null; }
        public virtual bool IsPresent(object feature, Version minimumVersion)
        {
            Version v = GetVersionPresent(feature);
            return v != null && (minimumVersion == null || v >= minimumVersion);
        }

        public static bool IsPresent(string featureClassName, string featureConstName) { return false; }
        public static bool IsPresent(string featureClassName, string featureConstName, Version minimumVersion) { return false; }
        public static Version GetVersionPresent(string featureClassName, string featureConstName) { return null; }
    }

    public interface IFeatureSupport
    {
        Version GetVersionPresent(object feature);
        bool IsPresent(object feature);
        bool IsPresent(object feature, Version minimumVersion);
    }

    public enum SystemParameter
    {
        DropShadow = 0, FlatMenu = 1, FontSmoothingContrastMetric = 2, FontSmoothingTypeMetric = 3,
        MenuFadeEnabled = 4, SelectionFade = 5, ToolTipAnimationMetric = 6, UIEffects = 7,
        CaretWidthMetric = 8, VerticalFocusThicknessMetric = 9, HorizontalFocusThicknessMetric = 10,
    }

    public class OSFeature : FeatureSupport
    {
        public static readonly object LayeredWindows = new object();
        public static readonly object Themes = new object();
        private static OSFeature _instance;

        protected OSFeature() { }

        public static OSFeature Feature
        {
            get
            {
                if (_instance == null) _instance = new OSFeature();
                return _instance;
            }
        }

        public override Version GetVersionPresent(object feature)
        {
            if (feature == LayeredWindows) return new Version(5, 0, 0, 0);
            return null;
        }

        public static bool IsPresent(SystemParameter enumVal) { return true; }
    }
}
