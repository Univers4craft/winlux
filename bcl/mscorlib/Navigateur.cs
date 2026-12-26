// WebBrowser de la mscorlib Winlux (#733) : hôte du contrôle navigateur
// natif de Winlux (CLSID_WebBrowser, runtime/src/dlls/webbrowser.rs),
// créé par CoCreateInstance et activé sur place dans la fenêtre du
// contrôle, comme le fait WinForms avec le contrôle ActiveX. Les méthodes
// COM sont appelées par leur table (pointeurs de fonction non managés).
// HtmlDocument et HtmlElement lisent la source HTML de la page.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « WebBrowser », « HtmlDocument », « HtmlElement »,
// « WebBrowserNavigatingEventArgs ») et la documentation Win32 de
// CoCreateInstance, IOleObject::DoVerb, IOleInPlaceObject::SetObjectRects,
// IWebBrowser2 et IHTMLDocument2. Aucun code de Microsoft, de Mono ou de
// Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Windows.Forms
{
    public enum WebBrowserReadyState { Uninitialized = 0, Loading = 1, Loaded = 2, Interactive = 3, Complete = 4 }
    public enum WebBrowserRefreshOption { Normal = 0, IfExpired = 1, Continue = 2, Completely = 3 }
    public enum WebBrowserEncryptionLevel { Insecure = 0, Mixed = 1, Unknown = 2, Bit40 = 3, Bit56 = 4, Fortezza = 5, Bit128 = 6 }

    public class WebBrowserNavigatingEventArgs : CancelEventArgs
    {
        public WebBrowserNavigatingEventArgs(Uri url, string targetFrameName) { Url = url; TargetFrameName = targetFrameName; }
        public Uri Url { get; private set; }
        public string TargetFrameName { get; private set; }
    }
    public delegate void WebBrowserNavigatingEventHandler(object sender, WebBrowserNavigatingEventArgs e);

    public class WebBrowserNavigatedEventArgs : EventArgs
    {
        public WebBrowserNavigatedEventArgs(Uri url) { Url = url; }
        public Uri Url { get; private set; }
    }
    public delegate void WebBrowserNavigatedEventHandler(object sender, WebBrowserNavigatedEventArgs e);

    public class WebBrowserDocumentCompletedEventArgs : EventArgs
    {
        public WebBrowserDocumentCompletedEventArgs(Uri url) { Url = url; }
        public Uri Url { get; private set; }
    }
    public delegate void WebBrowserDocumentCompletedEventHandler(object sender, WebBrowserDocumentCompletedEventArgs e);

    public class HtmlElementEventArgs : EventArgs
    {
        public bool ReturnValue { get; set; }
    }
    public delegate void HtmlElementEventHandler(object sender, HtmlElementEventArgs e);

    // Appels COM par la table de méthodes d'un objet natif.
    internal static unsafe class ObjetCom
    {
        [DllImport("ole32.dll")]
        private static extern int CoCreateInstance(ref Guid rclsid, IntPtr pUnkOuter, uint dwClsContext, ref Guid riid, out IntPtr ppv);
        [DllImport("oleaut32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr SysAllocString(string psz);
        [DllImport("oleaut32.dll")]
        internal static extern void SysFreeString(IntPtr bstr);

        internal static IntPtr Creer(Guid clsid, Guid iid)
        {
            IntPtr p;
            int hr = CoCreateInstance(ref clsid, IntPtr.Zero, 1, ref iid, out p); // CLSCTX_INPROC_SERVER
            return hr < 0 ? IntPtr.Zero : p;
        }

        internal static IntPtr Methode(IntPtr obj, int rang) { return Marshal.ReadIntPtr(Marshal.ReadIntPtr(obj), rang * IntPtr.Size); }

        internal static IntPtr Interface(IntPtr obj, Guid iid)
        {
            if (obj == IntPtr.Zero) return IntPtr.Zero;
            IntPtr g = Marshal.AllocHGlobal(16);
            IntPtr sortie = Marshal.AllocHGlobal(IntPtr.Size);
            try
            {
                Marshal.StructureToPtr(iid, g, false);
                Marshal.WriteIntPtr(sortie, IntPtr.Zero);
                var qi = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, IntPtr, int>)Methode(obj, 0);
                return qi(obj, g, sortie) < 0 ? IntPtr.Zero : Marshal.ReadIntPtr(sortie);
            }
            finally { Marshal.FreeHGlobal(g); Marshal.FreeHGlobal(sortie); }
        }

        internal static void Liberer(IntPtr obj)
        {
            if (obj == IntPtr.Zero) return;
            var rel = (delegate* unmanaged[Stdcall]<IntPtr, uint>)Methode(obj, 2);
            rel(obj);
        }

        internal static int Appeler(IntPtr obj, int rang)
        {
            var f = (delegate* unmanaged[Stdcall]<IntPtr, int>)Methode(obj, rang);
            return f(obj);
        }

        internal static int Appeler(IntPtr obj, int rang, IntPtr a)
        {
            var f = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, int>)Methode(obj, rang);
            return f(obj, a);
        }

        internal static int Appeler(IntPtr obj, int rang, IntPtr a, IntPtr b)
        {
            var f = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, IntPtr, int>)Methode(obj, rang);
            return f(obj, a, b);
        }

        internal static int Appeler(IntPtr obj, int rang, IntPtr a, IntPtr b, IntPtr c, IntPtr d, IntPtr e)
        {
            var f = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, IntPtr, IntPtr, IntPtr, IntPtr, int>)Methode(obj, rang);
            return f(obj, a, b, c, d, e);
        }

        // IOleObject::DoVerb(verb, msg, site, lindex, hwndParent, rect).
        internal static int FaireVerbe(IntPtr obj, int verbe, IntPtr parent, IntPtr rect)
        {
            var f = (delegate* unmanaged[Stdcall]<IntPtr, int, IntPtr, IntPtr, int, IntPtr, IntPtr, int>)Methode(obj, 11);
            return f(obj, verbe, IntPtr.Zero, IntPtr.Zero, 0, parent, rect);
        }

        // Méthode qui rend une BSTR : (this, BSTR*).
        internal static string LireBstr(IntPtr obj, int rang)
        {
            IntPtr sortie = Marshal.AllocHGlobal(IntPtr.Size);
            try
            {
                Marshal.WriteIntPtr(sortie, IntPtr.Zero);
                if (Appeler(obj, rang, sortie) < 0) return null;
                IntPtr b = Marshal.ReadIntPtr(sortie);
                if (b == IntPtr.Zero) return "";
                string s = Marshal.PtrToStringUni(b);
                SysFreeString(b);
                return s;
            }
            finally { Marshal.FreeHGlobal(sortie); }
        }
    }

    public class WebBrowser : Control
    {
        private static readonly Guid CLSID_WebBrowser = new Guid("8856F961-340A-11D0-A96B-00C04FD705A2");
        private static readonly Guid IID_IOleObject = new Guid("00000112-0000-0000-C000-000000000046");
        private static readonly Guid IID_IOleInPlaceObject = new Guid("00000113-0000-0000-C000-000000000046");
        private static readonly Guid IID_IWebBrowser2 = new Guid("D30C1661-CDAF-11D0-8A3E-00C04FC9E26E");
        private static readonly Guid IID_IHTMLDocument2 = new Guid("332C4425-26CB-11D0-B483-00C04FD90119");

        private IntPtr _ole, _surPlace, _navigateur;
        private string _url = "about:blank", _source = "", _texteDocument;
        private readonly List<string> _historique = new List<string>();
        private int _position = -1;
        private bool _naviguer = true, _enNavigation;
        private HtmlDocument _document;

        public WebBrowser()
        {
            SetStyle(ControlStyles.UserPaint, false);
            IsWebBrowserContextMenuEnabled = true;
            WebBrowserShortcutsEnabled = true;
            AllowWebBrowserDrop = true;
            ScrollBarsEnabled = true;
        }

        protected override Size DefaultSize { get { return new Size(250, 250); } }

        // ── Contrôle natif ──

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _ole = ObjetCom.Creer(CLSID_WebBrowser, IID_IOleObject);
            if (_ole == IntPtr.Zero) return;
            _navigateur = ObjetCom.Interface(_ole, IID_IWebBrowser2);
            Activer();
            _surPlace = ObjetCom.Interface(_ole, IID_IOleInPlaceObject);
            if (_url != "about:blank" || _texteDocument != null) Charger(false);
        }

        protected override void OnHandleDestroyed(EventArgs e)
        {
            ObjetCom.Liberer(_surPlace);
            ObjetCom.Liberer(_navigateur);
            if (_ole != IntPtr.Zero) ObjetCom.Appeler(_ole, 6, IntPtr.Zero); // IOleObject::Close(OLECLOSE_SAVEIFDIRTY)
            ObjetCom.Liberer(_ole);
            _ole = _surPlace = _navigateur = IntPtr.Zero;
            base.OnHandleDestroyed(e);
        }

        private IntPtr Rectangle()
        {
            IntPtr r = Marshal.AllocHGlobal(16);
            Marshal.WriteInt32(r, 0, 0);
            Marshal.WriteInt32(r, 4, 0);
            Marshal.WriteInt32(r, 8, ClientSize.Width);
            Marshal.WriteInt32(r, 12, ClientSize.Height);
            return r;
        }

        // OLEIVERB_INPLACEACTIVATE (-5) dans la fenêtre du contrôle.
        private void Activer()
        {
            IntPtr r = Rectangle();
            try { ObjetCom.FaireVerbe(_ole, -5, Handle, r); }
            finally { Marshal.FreeHGlobal(r); }
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (_surPlace == IntPtr.Zero) return;
            IntPtr r = Rectangle();
            try { ObjetCom.Appeler(_surPlace, 7, r, r); } // IOleInPlaceObject::SetObjectRects
            finally { Marshal.FreeHGlobal(r); }
        }

        // IWebBrowser2::Navigate (rang 11) : BSTR, puis quatre VARIANT*.
        private void NavigationNative(string adresse)
        {
            if (_navigateur == IntPtr.Zero) return;
            IntPtr b = ObjetCom.SysAllocString(adresse);
            try { ObjetCom.Appeler(_navigateur, 11, b, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero); }
            finally { ObjetCom.SysFreeString(b); }
        }

        // Page courante : le texte posé par DocumentText passe par un fichier
        // temporaire que le contrôle natif charge comme une page.
        private string _fichierTemporaire;

        private void Charger(bool evenements)
        {
            string adresse = _url;
            if (_texteDocument != null)
            {
                if (_fichierTemporaire == null) _fichierTemporaire = Path.Combine(Path.GetTempPath(), "winlux-webbrowser-" + Guid.NewGuid().ToString("N") + ".html");
                File.WriteAllText(_fichierTemporaire, _texteDocument, Encoding.UTF8);
                adresse = _fichierTemporaire;
                _source = _texteDocument;
            }
            else _source = LireSource(_url);
            _document = null;
            if (IsHandleCreated) NavigationNative(adresse);
            if (evenements)
            {
                Uri u = UrlDe(_url);
                OnNavigated(new WebBrowserNavigatedEventArgs(u));
                OnDocumentTitleChanged(EventArgs.Empty);
                OnDocumentCompleted(new WebBrowserDocumentCompletedEventArgs(u));
            }
        }

        private static string LireSource(string url)
        {
            try
            {
                string chemin = null;
                if (url.StartsWith("file:", StringComparison.OrdinalIgnoreCase)) chemin = new Uri(url).LocalPath;
                else if (url.Length > 2 && url[1] == ':') chemin = url;
                return chemin != null && File.Exists(chemin) ? File.ReadAllText(chemin) : "";
            }
            catch (Exception) { return ""; }
        }

        private static Uri UrlDe(string url)
        {
            Uri u;
            return Uri.TryCreate(url, UriKind.Absolute, out u) ? u : new Uri("about:blank");
        }

        private bool Aller(string url, bool historique)
        {
            if (_enNavigation) return false;
            WebBrowserNavigatingEventArgs a = new WebBrowserNavigatingEventArgs(UrlDe(url), "");
            OnNavigating(a);
            if (a.Cancel) return false;
            _enNavigation = true;
            try
            {
                _url = url;
                _texteDocument = null;
                if (historique)
                {
                    if (_position + 1 < _historique.Count) _historique.RemoveRange(_position + 1, _historique.Count - _position - 1);
                    _historique.Add(url);
                    _position = _historique.Count - 1;
                    OnCanGoBackChanged(EventArgs.Empty);
                }
                Charger(true);
            }
            finally { _enNavigation = false; }
            return true;
        }

        // ── API publique ──

        public Uri Url
        {
            get { return UrlDe(_url); }
            set { Navigate(value); }
        }

        public void Navigate(string urlString) { Aller(string.IsNullOrEmpty(urlString) ? "about:blank" : urlString, true); }
        public void Navigate(Uri url) { Navigate(url == null ? null : url.IsFile ? url.LocalPath : url.ToString()); }
        public void Navigate(string urlString, bool newWindow) { Navigate(urlString); }
        public void Navigate(string urlString, string targetFrameName) { Navigate(urlString); }
        public void Navigate(Uri url, bool newWindow) { Navigate(url); }
        public void Navigate(Uri url, string targetFrameName) { Navigate(url); }
        public void Navigate(string urlString, string targetFrameName, byte[] postData, string additionalHeaders) { Navigate(urlString); }

        public string DocumentText
        {
            get { return _source; }
            set
            {
                if (!_naviguer && _texteDocument != null) return;
                WebBrowserNavigatingEventArgs a = new WebBrowserNavigatingEventArgs(new Uri("about:blank"), "");
                OnNavigating(a);
                if (a.Cancel) return;
                _url = "about:blank";
                _texteDocument = value ?? "";
                Charger(true);
            }
        }

        public Stream DocumentStream
        {
            get { return new MemoryStream(Encoding.UTF8.GetBytes(_source)); }
            set { using (StreamReader r = new StreamReader(value)) DocumentText = r.ReadToEnd(); }
        }

        // Titre : élément <title> lu par le document natif (IHTMLDocument2::get_title).
        public string DocumentTitle
        {
            get
            {
                if (_navigateur != IntPtr.Zero)
                {
                    IntPtr d = DocumentNatif();
                    if (d != IntPtr.Zero)
                    {
                        string t = ObjetCom.LireBstr(d, 17); // IHTMLDocument2::get_title
                        ObjetCom.Liberer(d);
                        if (t != null) return t;
                    }
                }
                return Document != null ? Document.Title : "";
            }
        }

        private IntPtr DocumentNatif()
        {
            IntPtr sortie = Marshal.AllocHGlobal(IntPtr.Size);
            try
            {
                Marshal.WriteIntPtr(sortie, IntPtr.Zero);
                if (ObjetCom.Appeler(_navigateur, 18, sortie) < 0) return IntPtr.Zero; // IWebBrowser2::get_Document
                IntPtr disp = Marshal.ReadIntPtr(sortie);
                if (disp == IntPtr.Zero) return IntPtr.Zero;
                IntPtr doc = ObjetCom.Interface(disp, IID_IHTMLDocument2);
                ObjetCom.Liberer(disp);
                return doc;
            }
            finally { Marshal.FreeHGlobal(sortie); }
        }

        public string DocumentType { get { return "HTML Document"; } }
        public HtmlDocument Document { get { return _document ?? (_document = new HtmlDocument(this, _source)); } }
        public bool AllowNavigation { get { return _naviguer; } set { _naviguer = value; } }
        public bool AllowWebBrowserDrop { get; set; }
        public bool IsWebBrowserContextMenuEnabled { get; set; }
        public bool WebBrowserShortcutsEnabled { get; set; }
        public bool ScriptErrorsSuppressed { get; set; }
        public bool ScrollBarsEnabled { get; set; }
        public object ObjectForScripting { get; set; }
        public bool IsBusy { get { return false; } }
        public bool IsOffline { get { return false; } }
        public WebBrowserReadyState ReadyState { get { return WebBrowserReadyState.Complete; } }
        public WebBrowserEncryptionLevel EncryptionLevel { get { return WebBrowserEncryptionLevel.Insecure; } }
        public string StatusText { get { return ""; } }
        public Version Version { get { return new Version(11, 0); } }
        public bool CanGoBack { get { return _position > 0; } }
        public bool CanGoForward { get { return _position >= 0 && _position + 1 < _historique.Count; } }

        public bool GoBack()
        {
            if (!CanGoBack) return false;
            _position--;
            OnCanGoBackChanged(EventArgs.Empty);
            return Aller(_historique[_position], false);
        }

        public bool GoForward()
        {
            if (!CanGoForward) return false;
            _position++;
            OnCanGoForwardChanged(EventArgs.Empty);
            return Aller(_historique[_position], false);
        }

        public void GoHome() { Navigate("about:blank"); }
        public void GoSearch() { }
        public void Stop() { }
        public override void Refresh() { Charger(true); }
        public void Refresh(WebBrowserRefreshOption opt) { Charger(true); }

        // Impression et boîtes de propriétés : le contrôle natif n'imprime
        // pas encore ; l'appel est noté et sans effet.
        public void Print() { }
        public void ShowPrintDialog() { Print(); }
        public void ShowPrintPreviewDialog() { Print(); }
        public void ShowPageSetupDialog() { }
        public void ShowPropertiesDialog() { }
        public void ShowSaveAsDialog() { }

        // ── Événements ──

        public event WebBrowserNavigatingEventHandler Navigating;
        public event WebBrowserNavigatedEventHandler Navigated;
        public event WebBrowserDocumentCompletedEventHandler DocumentCompleted;
        public event EventHandler DocumentTitleChanged, CanGoBackChanged, CanGoForwardChanged, StatusTextChanged, EncryptionLevelChanged, FileDownload;
        public event CancelEventHandler NewWindow;

        protected virtual void OnNavigating(WebBrowserNavigatingEventArgs e) { WebBrowserNavigatingEventHandler h = Navigating; if (h != null) h(this, e); }
        protected virtual void OnNavigated(WebBrowserNavigatedEventArgs e) { WebBrowserNavigatedEventHandler h = Navigated; if (h != null) h(this, e); }
        protected virtual void OnDocumentCompleted(WebBrowserDocumentCompletedEventArgs e) { WebBrowserDocumentCompletedEventHandler h = DocumentCompleted; if (h != null) h(this, e); }
        protected virtual void OnDocumentTitleChanged(EventArgs e) { EventHandler h = DocumentTitleChanged; if (h != null) h(this, e); }
        protected virtual void OnCanGoBackChanged(EventArgs e) { EventHandler h = CanGoBackChanged; if (h != null) h(this, e); }
        protected virtual void OnCanGoForwardChanged(EventArgs e) { EventHandler h = CanGoForwardChanged; if (h != null) h(this, e); }
        protected virtual void OnStatusTextChanged(EventArgs e) { EventHandler h = StatusTextChanged; if (h != null) h(this, e); }
        protected virtual void OnEncryptionLevelChanged(EventArgs e) { EventHandler h = EncryptionLevelChanged; if (h != null) h(this, e); }
        protected virtual void OnFileDownload(EventArgs e) { EventHandler h = FileDownload; if (h != null) h(this, e); }
        protected virtual void OnNewWindow(CancelEventArgs e) { CancelEventHandler h = NewWindow; if (h != null) h(this, e); }

        protected override void Dispose(bool disposing)
        {
            base.Dispose(disposing);
            if (_fichierTemporaire != null) { try { File.Delete(_fichierTemporaire); } catch (Exception) { } _fichierTemporaire = null; }
        }
    }

    // ── Document : arbre d'éléments lu dans la source HTML ──

    public sealed class HtmlDocument
    {
        private readonly WebBrowser _navigateur;
        private readonly HtmlElement _racine;

        internal HtmlDocument(WebBrowser navigateur, string source)
        {
            _navigateur = navigateur;
            _racine = AnalyseHtml.Lire(source ?? "", this);
        }

        public HtmlElement Body { get { return Premier("body") ?? _racine; } }
        public HtmlElementCollection All { get { List<HtmlElement> l = new List<HtmlElement>(); _racine.Descendants(l, null); return new HtmlElementCollection(l); } }
        public HtmlElementCollection Images { get { return GetElementsByTagName("img"); } }
        public HtmlElementCollection Links { get { return GetElementsByTagName("a"); } }
        public HtmlElementCollection Forms { get { return GetElementsByTagName("form"); } }
        public string Title { get { HtmlElement t = Premier("title"); return t != null ? t.InnerText : ""; } set { } }
        public Uri Url { get { return _navigateur.Url; } }
        public string Encoding { get { return "utf-8"; } }
        public string DefaultEncoding { get { return "utf-8"; } }
        public HtmlElement ActiveElement { get { return Body; } }
        public object DomDocument { get { return null; } }
        public string Cookie { get; set; }
        public Color BackColor { get; set; }
        public Color ForeColor { get; set; }

        public HtmlElementCollection GetElementsByTagName(string tagName) { return _racine.GetElementsByTagName(tagName); }

        public HtmlElement GetElementById(string id)
        {
            List<HtmlElement> l = new List<HtmlElement>();
            _racine.Descendants(l, null);
            foreach (HtmlElement e in l) if (string.Equals(e.Id, id, StringComparison.OrdinalIgnoreCase)) return e;
            return null;
        }

        public HtmlElement CreateElement(string elementTag) { return new HtmlElement(this, elementTag.ToUpperInvariant()); }
        public object InvokeScript(string scriptName) { return null; }
        public object InvokeScript(string scriptName, object[] args) { return null; }
        public void Write(string text) { _navigateur.DocumentText = _navigateur.DocumentText + text; }
        public HtmlDocument OpenNew(bool replaceInHistory) { _navigateur.DocumentText = ""; return _navigateur.Document; }
        public void ExecCommand(string command, bool showUI, object value) { }
        public void Focus() { _navigateur.Focus(); }

        private HtmlElement Premier(string tag)
        {
            HtmlElementCollection c = _racine.GetElementsByTagName(tag);
            return c.Count > 0 ? c[0] : null;
        }

        public static bool operator ==(HtmlDocument left, HtmlDocument right) { return object.ReferenceEquals(left, right); }
        public static bool operator !=(HtmlDocument left, HtmlDocument right) { return !object.ReferenceEquals(left, right); }
        public override bool Equals(object obj) { return object.ReferenceEquals(this, obj); }
        public override int GetHashCode() { return base.GetHashCode(); }
    }

    public sealed class HtmlElement
    {
        private readonly HtmlDocument _document;
        internal readonly Dictionary<string, string> _attributs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        internal readonly List<object> _contenu = new List<object>(); // HtmlElement ou texte
        internal HtmlElement _parent;

        internal HtmlElement(HtmlDocument document, string tag) { _document = document; TagName = tag; }

        public string TagName { get; private set; }
        public string Id { get { return GetAttribute("id"); } set { SetAttribute("id", value); } }
        public string Name { get { return GetAttribute("name"); } set { SetAttribute("name", value); } }
        public HtmlElement Parent { get { return _parent; } }
        public HtmlDocument Document { get { return _document; } }
        public bool Enabled { get { return GetAttribute("disabled").Length == 0; } set { } }
        public bool CanHaveChildren { get { return !AnalyseHtml.Vide(TagName); } }
        public Rectangle OffsetRectangle { get { return System.Drawing.Rectangle.Empty; } }
        public string Style { get { return GetAttribute("style"); } set { SetAttribute("style", value); } }
        public object DomElement { get { return null; } }

        public HtmlElementCollection Children
        {
            get
            {
                List<HtmlElement> l = new List<HtmlElement>();
                foreach (object o in _contenu) { HtmlElement e = o as HtmlElement; if (e != null) l.Add(e); }
                return new HtmlElementCollection(l);
            }
        }

        public HtmlElementCollection All { get { List<HtmlElement> l = new List<HtmlElement>(); Descendants(l, null); return new HtmlElementCollection(l); } }
        public HtmlElement FirstChild { get { HtmlElementCollection c = Children; return c.Count > 0 ? c[0] : null; } }

        public HtmlElement NextSibling
        {
            get
            {
                if (_parent == null) return null;
                bool vu = false;
                foreach (object o in _parent._contenu)
                {
                    HtmlElement e = o as HtmlElement;
                    if (e == null) continue;
                    if (vu) return e;
                    if (e == this) vu = true;
                }
                return null;
            }
        }

        public string GetAttribute(string attributeName)
        {
            string v;
            if (string.Equals(attributeName, "className", StringComparison.Ordinal)) attributeName = "class";
            return attributeName != null && _attributs.TryGetValue(attributeName, out v) ? v : "";
        }

        public void SetAttribute(string attributeName, string value) { _attributs[attributeName] = value ?? ""; }

        public string InnerText
        {
            get
            {
                StringBuilder sb = new StringBuilder();
                Texte(sb);
                return sb.ToString();
            }
            set { _contenu.Clear(); if (value != null) _contenu.Add(value); }
        }

        public string OuterText { get { return InnerText; } set { InnerText = value; } }

        public string InnerHtml
        {
            get { StringBuilder sb = new StringBuilder(); foreach (object o in _contenu) Html(o, sb); return sb.ToString(); }
            set
            {
                _contenu.Clear();
                HtmlElement r = AnalyseHtml.Lire(value ?? "", _document);
                foreach (object o in r._contenu) { HtmlElement e = o as HtmlElement; if (e != null) e._parent = this; _contenu.Add(o); }
            }
        }

        public string OuterHtml { get { StringBuilder sb = new StringBuilder(); Html(this, sb); return sb.ToString(); } }

        private void Texte(StringBuilder sb)
        {
            foreach (object o in _contenu)
            {
                HtmlElement e = o as HtmlElement;
                if (e == null) { sb.Append((string)o); continue; }
                if (e.TagName == "SCRIPT" || e.TagName == "STYLE") continue;
                if (e.TagName == "BR") { sb.Append("\r\n"); continue; }
                e.Texte(sb);
                if (AnalyseHtml.Bloc(e.TagName) && sb.Length > 0 && sb[sb.Length - 1] != '\n') sb.Append("\r\n");
            }
        }

        private static void Html(object o, StringBuilder sb)
        {
            HtmlElement e = o as HtmlElement;
            if (e == null) { sb.Append(AnalyseHtml.Echapper((string)o)); return; }
            sb.Append('<').Append(e.TagName);
            foreach (KeyValuePair<string, string> a in e._attributs) sb.Append(' ').Append(a.Key).Append("=\"").Append(AnalyseHtml.Echapper(a.Value).Replace("\"", "&quot;")).Append('"');
            sb.Append('>');
            if (AnalyseHtml.Vide(e.TagName)) return;
            foreach (object c in e._contenu) Html(c, sb);
            sb.Append("</").Append(e.TagName).Append('>');
        }

        internal void Descendants(List<HtmlElement> l, string tag)
        {
            foreach (object o in _contenu)
            {
                HtmlElement e = o as HtmlElement;
                if (e == null) continue;
                if (tag == null || string.Equals(e.TagName, tag, StringComparison.OrdinalIgnoreCase)) l.Add(e);
                e.Descendants(l, tag);
            }
        }

        public HtmlElementCollection GetElementsByTagName(string tagName)
        {
            List<HtmlElement> l = new List<HtmlElement>();
            Descendants(l, tagName);
            return new HtmlElementCollection(l);
        }

        public HtmlElement AppendChild(HtmlElement newElement) { newElement._parent = this; _contenu.Add(newElement); return newElement; }
        public object InvokeMember(string methodName) { return null; }
        public object InvokeMember(string methodName, params object[] parameter) { return null; }
        public void Focus() { }
        public void ScrollIntoView(bool alignWithTop) { }
        public void RaiseEvent(string eventName) { }

        public event HtmlElementEventHandler Click;
        internal void SignalerClic() { HtmlElementEventHandler h = Click; if (h != null) h(this, new HtmlElementEventArgs()); }

        public static bool operator ==(HtmlElement left, HtmlElement right) { return object.ReferenceEquals(left, right); }
        public static bool operator !=(HtmlElement left, HtmlElement right) { return !object.ReferenceEquals(left, right); }
        public override bool Equals(object obj) { return object.ReferenceEquals(this, obj); }
        public override int GetHashCode() { return base.GetHashCode(); }
    }

    public sealed class HtmlElementCollection : ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }

        private readonly List<HtmlElement> _l;
        internal HtmlElementCollection(List<HtmlElement> l) { _l = l; }
        public int Count { get { return _l.Count; } }
        public HtmlElement this[int index] { get { return _l[index]; } }
        public HtmlElement this[string elementId]
        {
            get { foreach (HtmlElement e in _l) if (string.Equals(e.Id, elementId, StringComparison.OrdinalIgnoreCase) || string.Equals(e.Name, elementId, StringComparison.OrdinalIgnoreCase)) return e; return null; }
        }
        public HtmlElementCollection GetElementsByName(string name)
        {
            List<HtmlElement> l = new List<HtmlElement>();
            foreach (HtmlElement e in _l) if (string.Equals(e.Name, name, StringComparison.OrdinalIgnoreCase)) l.Add(e);
            return new HtmlElementCollection(l);
        }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    // Lecture tolérante du HTML : balises, attributs, texte et entités
    // courantes ; les balises vides et les fins implicites (p, li, td…)
    // suivent la recommandation HTML.
    internal static class AnalyseHtml
    {
        private static readonly string[] s_vides = { "AREA", "BASE", "BR", "COL", "EMBED", "HR", "IMG", "INPUT", "LINK", "META", "PARAM", "SOURCE", "TRACK", "WBR" };
        private static readonly string[] s_blocs = { "P", "DIV", "LI", "TR", "H1", "H2", "H3", "H4", "H5", "H6", "TABLE", "UL", "OL", "PRE", "BLOCKQUOTE", "TITLE" };

        internal static bool Vide(string tag) { return Array.IndexOf(s_vides, tag) >= 0; }
        internal static bool Bloc(string tag) { return Array.IndexOf(s_blocs, tag) >= 0; }

        internal static string Echapper(string s) { return s.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;"); }

        internal static string Entites(string s)
        {
            if (s.IndexOf('&') < 0) return s;
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                if (s[i] != '&') { sb.Append(s[i]); continue; }
                int fin = s.IndexOf(';', i);
                if (fin < 0 || fin - i > 10) { sb.Append('&'); continue; }
                string nom = s.Substring(i + 1, fin - i - 1);
                string r = null;
                if (nom.StartsWith("#x", StringComparison.OrdinalIgnoreCase)) { int n; if (int.TryParse(nom.Substring(2), System.Globalization.NumberStyles.HexNumber, System.Globalization.CultureInfo.InvariantCulture, out n)) r = char.ConvertFromUtf32(n); }
                else if (nom.StartsWith("#", StringComparison.Ordinal)) { int n; if (int.TryParse(nom.Substring(1), System.Globalization.NumberStyles.Integer, System.Globalization.CultureInfo.InvariantCulture, out n)) r = char.ConvertFromUtf32(n); }
                else switch (nom)
                    {
                        case "amp": r = "&"; break;
                        case "lt": r = "<"; break;
                        case "gt": r = ">"; break;
                        case "quot": r = "\""; break;
                        case "apos": r = "'"; break;
                        case "nbsp": r = " "; break;
                    }
                if (r == null) { sb.Append('&'); continue; }
                sb.Append(r);
                i = fin;
            }
            return sb.ToString();
        }

        private static bool FinImplicite(string ouvert, string nouveau)
        {
            switch (ouvert)
            {
                case "P": return Bloc(nouveau) || nouveau == "P";
                case "LI": return nouveau == "LI";
                case "TD": case "TH": return nouveau == "TD" || nouveau == "TH" || nouveau == "TR";
                case "TR": return nouveau == "TR";
                case "OPTION": return nouveau == "OPTION";
                case "DT": case "DD": return nouveau == "DT" || nouveau == "DD";
            }
            return false;
        }

        internal static HtmlElement Lire(string s, HtmlDocument doc)
        {
            HtmlElement racine = new HtmlElement(doc, "#document");
            HtmlElement courant = racine;
            int i = 0;
            StringBuilder texte = new StringBuilder();
            while (i < s.Length)
            {
                char c = s[i];
                if (c != '<' || i + 1 >= s.Length || !(char.IsLetter(s[i + 1]) || s[i + 1] == '/' || s[i + 1] == '!' || s[i + 1] == '?'))
                {
                    texte.Append(c); i++; continue;
                }
                if (texte.Length > 0) { courant._contenu.Add(Entites(texte.ToString())); texte.Length = 0; }
                if (string.CompareOrdinal(s, i, "<!--", 0, 4) == 0)
                {
                    int f = s.IndexOf("-->", i + 4, StringComparison.Ordinal);
                    i = f < 0 ? s.Length : f + 3;
                    continue;
                }
                if (s[i + 1] == '!' || s[i + 1] == '?')
                {
                    int f = s.IndexOf('>', i);
                    i = f < 0 ? s.Length : f + 1;
                    continue;
                }
                bool fermeture = s[i + 1] == '/';
                int j = i + (fermeture ? 2 : 1);
                int debut = j;
                while (j < s.Length && (char.IsLetterOrDigit(s[j]) || s[j] == '-' || s[j] == ':')) j++;
                string tag = s.Substring(debut, j - debut).ToUpperInvariant();
                HtmlElement e = fermeture ? null : new HtmlElement(doc, tag);
                bool autoFerme = false;
                // Attributs.
                while (j < s.Length && s[j] != '>')
                {
                    if (char.IsWhiteSpace(s[j])) { j++; continue; }
                    if (s[j] == '/') { autoFerme = true; j++; continue; }
                    int dn = j;
                    while (j < s.Length && !char.IsWhiteSpace(s[j]) && s[j] != '=' && s[j] != '>' && s[j] != '/') j++;
                    string nom = s.Substring(dn, j - dn);
                    while (j < s.Length && char.IsWhiteSpace(s[j])) j++;
                    string valeur = "";
                    if (j < s.Length && s[j] == '=')
                    {
                        j++;
                        while (j < s.Length && char.IsWhiteSpace(s[j])) j++;
                        if (j < s.Length && (s[j] == '"' || s[j] == '\''))
                        {
                            char q = s[j];
                            int f = s.IndexOf(q, j + 1);
                            if (f < 0) f = s.Length;
                            valeur = s.Substring(j + 1, f - j - 1);
                            j = Math.Min(s.Length, f + 1);
                        }
                        else
                        {
                            int dv = j;
                            while (j < s.Length && !char.IsWhiteSpace(s[j]) && s[j] != '>') j++;
                            valeur = s.Substring(dv, j - dv);
                        }
                    }
                    if (e != null && nom.Length > 0 && !e._attributs.ContainsKey(nom)) e._attributs[nom] = Entites(valeur);
                }
                i = Math.Min(s.Length, j + 1);
                if (fermeture)
                {
                    for (HtmlElement p = courant; p != racine; p = p._parent)
                        if (p.TagName == tag) { courant = p._parent; break; }
                    continue;
                }
                while (courant != racine && FinImplicite(courant.TagName, tag)) courant = courant._parent;
                e._parent = courant;
                courant._contenu.Add(e);
                if (tag == "SCRIPT" || tag == "STYLE")
                {
                    int f = s.IndexOf("</" + tag, i, StringComparison.OrdinalIgnoreCase);
                    if (f < 0) f = s.Length;
                    if (f > i) e._contenu.Add(s.Substring(i, f - i));
                    int g = s.IndexOf('>', f);
                    i = g < 0 ? s.Length : g + 1;
                    continue;
                }
                if (!autoFerme && !Vide(tag)) courant = e;
            }
            if (texte.Length > 0) courant._contenu.Add(Entites(texte.ToString()));
            return racine;
        }
    }
}
