// Client web de la mscorlib Winlux (#733) : WebClient, en-têtes, cookies,
// requêtes file: et ftp:, ServicePointManager. HTTP passe par notre
// HttpWebRequest (WinHTTP de Winlux) ; FTP est un client RFC 959 sur nos
// prises (ws2_32 de Winlux), en mode passif ; file: lit et écrit par nos
// FileStream.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « WebClient », « WebHeaderCollection », « Cookie », « CookieContainer »,
// « FileWebRequest », « FtpWebRequest », « FtpStatusCode »,
// « WebRequestMethods.Ftp », « ServicePointManager »,
// « SecurityProtocolType », « RequestCachePolicy »), les RFC 959 et 3659
// (FTP, SIZE, MDTM), 2428 (EPSV), 6265 (cookies). Aucun code de Microsoft,
// de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.ComponentModel;
using System.Globalization;
using System.IO;
using System.Net.Sockets;
using System.Text;

namespace System.Net
{
    [Flags]
    public enum DecompressionMethods { None = 0, GZip = 1, Deflate = 2 }

    [Flags]
    public enum SecurityProtocolType { SystemDefault = 0, Ssl3 = 48, Tls = 192, Tls11 = 768, Tls12 = 3072, Tls13 = 12288 }

    public class ProtocolViolationException : InvalidOperationException
    {
        public ProtocolViolationException() { }
        public ProtocolViolationException(string message) : base(message) { }
    }

    public class WebHeaderCollection : NameValueCollection
    {
        public WebHeaderCollection() { }

        public void Add(string header)
        {
            if (header == null) throw new ArgumentNullException("header");
            int dp = header.IndexOf(':');
            if (dp <= 0) throw new ArgumentException("Specified value does not have a ':' separator.", "header");
            Add(header.Substring(0, dp).Trim(), header.Substring(dp + 1).Trim());
        }

        public override void Add(string name, string value) { base.Add(Nom(name), Valeur(value)); }
        public override void Set(string name, string value) { base.Set(Nom(name), Valeur(value)); }

        // Nom : un « token » de la RFC 9110 ; valeur : sans CR, LF ni NUL,
        // pour qu'aucun en-tête ne puisse en glisser un autre.
        private static string Nom(string name)
        {
            if (string.IsNullOrEmpty(name)) throw new ArgumentNullException("name");
            name = name.Trim();
            for (int i = 0; i < name.Length; i++)
            {
                char c = name[i];
                if (c <= ' ' || c >= 127 || "()<>@,;:\\\"/[]?={}".IndexOf(c) >= 0)
                    throw new ArgumentException("Specified value has invalid HTTP Header characters.", "name");
            }
            if (name.Length == 0) throw new ArgumentNullException("name");
            return name;
        }

        private static string Valeur(string value)
        {
            value = (value ?? "").Trim();
            if (value.IndexOfAny(new char[] { '\r', '\n', '\0' }) >= 0)
                throw new ArgumentException("Specified value has invalid CRLF characters.", "value");
            return value;
        }

        public static bool IsRestricted(string headerName)
        {
            switch ((headerName ?? "").ToLowerInvariant())
            {
                case "accept": case "connection": case "content-length": case "content-type": case "date":
                case "expect": case "host": case "if-modified-since": case "range": case "referer":
                case "transfer-encoding": case "user-agent": case "proxy-connection":
                    return true;
            }
            return false;
        }

        public override string ToString()
        {
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < Count; i++) sb.Append(GetKey(i)).Append(": ").Append(Get(i)).Append("\r\n");
            return sb.Append("\r\n").ToString();
        }

        public byte[] ToByteArray() { return Encoding.ASCII.GetBytes(ToString()); }
    }

    public sealed class Cookie
    {
        private string _nom = "";

        public Cookie() { Path = ""; Domain = ""; Value = ""; }
        public Cookie(string name, string value) : this() { Name = name; Value = value ?? ""; }
        public Cookie(string name, string value, string path) : this(name, value) { Path = path ?? ""; }
        public Cookie(string name, string value, string path, string domain) : this(name, value, path) { Domain = domain ?? ""; }

        public string Name
        {
            get { return _nom; }
            set
            {
                if (string.IsNullOrEmpty(value) || value[0] == '$' || value.IndexOfAny(new char[] { '=', ';', ',', ' ', '\t', '\r', '\n' }) >= 0)
                    throw new CookieException();
                _nom = value;
            }
        }

        public string Value { get; set; }
        public string Path { get; set; }
        public string Domain { get; set; }
        public DateTime Expires { get; set; }
        public bool Expired { get { return Expires != DateTime.MinValue && Expires <= DateTime.Now; } set { if (value) Expires = DateTime.Now.AddSeconds(-1); } }
        public bool Secure { get; set; }
        public bool HttpOnly { get; set; }
        public bool Discard { get; set; }
        public string Comment { get; set; }
        public Uri CommentUri { get; set; }
        public string Port { get; set; }
        public int Version { get; set; }
        public DateTime TimeStamp { get; private set; }

        public override string ToString() { return _nom + "=" + Value; }
        public override bool Equals(object comparand)
        {
            Cookie c = comparand as Cookie;
            return c != null && string.Equals(c._nom, _nom, StringComparison.OrdinalIgnoreCase) && c.Value == Value
                && string.Equals(c.Domain, Domain, StringComparison.OrdinalIgnoreCase) && c.Path == Path;
        }
        public override int GetHashCode() { return (_nom + "=" + Value + ";" + Domain + ";" + Path).ToLowerInvariant().GetHashCode(); }
    }

    public class CookieException : FormatException
    {
        public CookieException() : base("The cookie is not valid.") { }
    }

    public class CookieCollection : ICollection, IEnumerable
    {
        private readonly List<Cookie> _l = new List<Cookie>();
        public int Count { get { return _l.Count; } }
        public bool IsReadOnly { get { return false; } }
        public Cookie this[int index] { get { return _l[index]; } }
        public Cookie this[string name] { get { foreach (Cookie c in _l) if (string.Equals(c.Name, name, StringComparison.OrdinalIgnoreCase)) return c; return null; } }

        public void Add(Cookie cookie)
        {
            if (cookie == null) throw new ArgumentNullException("cookie");
            for (int i = 0; i < _l.Count; i++)
                if (string.Equals(_l[i].Name, cookie.Name, StringComparison.OrdinalIgnoreCase)
                    && string.Equals(_l[i].Domain, cookie.Domain, StringComparison.OrdinalIgnoreCase) && _l[i].Path == cookie.Path)
                { _l[i] = cookie; return; }
            _l.Add(cookie);
        }

        public void Add(CookieCollection cookies) { foreach (Cookie c in cookies._l) Add(c); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    // Témoins de connexion (RFC 6265) : domaine, chemin, Secure, expiration.
    public class CookieContainer
    {
        public const int DefaultCookieLimit = 300;
        public const int DefaultPerDomainCookieLimit = 20;
        public const int DefaultCookieLengthLimit = 4096;
        private readonly List<Cookie> _l = new List<Cookie>();

        public CookieContainer() { Capacity = DefaultCookieLimit; PerDomainCapacity = DefaultPerDomainCookieLimit; MaxCookieSize = DefaultCookieLengthLimit; }
        public CookieContainer(int capacity) : this() { Capacity = capacity; }

        public int Capacity { get; set; }
        public int PerDomainCapacity { get; set; }
        public int MaxCookieSize { get; set; }
        public int Count { get { Purger(); return _l.Count; } }

        private void Purger() { _l.RemoveAll(c => c.Expired); }

        public void Add(Cookie cookie)
        {
            if (cookie == null) throw new ArgumentNullException("cookie");
            if (string.IsNullOrEmpty(cookie.Domain)) throw new ArgumentException("The parameter 'cookie.Domain' must not be empty.", "cookie");
            Ranger(cookie);
        }

        public void Add(CookieCollection cookies) { foreach (Cookie c in cookies) Add(c); }

        public void Add(Uri uri, Cookie cookie)
        {
            if (uri == null) throw new ArgumentNullException("uri");
            if (cookie == null) throw new ArgumentNullException("cookie");
            if (string.IsNullOrEmpty(cookie.Domain)) cookie.Domain = uri.Host;
            if (string.IsNullOrEmpty(cookie.Path)) cookie.Path = CheminParDefaut(uri);
            Ranger(cookie);
        }

        public void Add(Uri uri, CookieCollection cookies) { foreach (Cookie c in cookies) Add(uri, c); }

        private void Ranger(Cookie cookie)
        {
            if (cookie.Value != null && cookie.Name.Length + cookie.Value.Length > MaxCookieSize) throw new CookieException();
            for (int i = 0; i < _l.Count; i++)
                if (string.Equals(_l[i].Name, cookie.Name, StringComparison.OrdinalIgnoreCase)
                    && string.Equals(_l[i].Domain, cookie.Domain, StringComparison.OrdinalIgnoreCase) && _l[i].Path == cookie.Path)
                { _l.RemoveAt(i); break; }
            if (cookie.Expired) return;
            _l.Add(cookie);
            while (_l.Count > Capacity) _l.RemoveAt(0);
        }

        private static string CheminParDefaut(Uri uri)
        {
            string p = uri.AbsolutePath;
            int i = p.LastIndexOf('/');
            return i <= 0 ? "/" : p.Substring(0, i);
        }

        // Un témoin sans attribut Domain (domaine sans point de tête) ne
        // vaut que pour son hôte exact ; « .exemple.test » vaut aussi pour
        // les sous-domaines (RFC 6265 §5.1.3, §5.3).
        private static bool DomaineConvient(string hote, string domaine)
        {
            string d = domaine.TrimStart('.');
            if (string.Equals(hote, d, StringComparison.OrdinalIgnoreCase)) return true;
            return domaine.StartsWith(".", StringComparison.Ordinal) && hote.EndsWith("." + d, StringComparison.OrdinalIgnoreCase);
        }

        // Attribut Domain accepté : le serveur ou un domaine parent d'au
        // moins deux étiquettes, jamais pour une adresse IP. Sans liste des
        // suffixes publics, un domaine de premier niveau seul est refusé.
        private static bool DomaineAutorise(string hote, string valeur)
        {
            string d = valeur.TrimStart('.');
            if (d.Length == 0 || d.IndexOf('.') <= 0 || d.EndsWith(".", StringComparison.Ordinal)) return false;
            IPAddress ip;
            if (IPAddress.TryParse(hote, out ip)) return false;
            return string.Equals(hote, d, StringComparison.OrdinalIgnoreCase) || hote.EndsWith("." + d, StringComparison.OrdinalIgnoreCase);
        }

        private static bool CheminConvient(string chemin, string c)
        {
            if (string.IsNullOrEmpty(c) || c == "/") return true;
            return chemin == c || (chemin.StartsWith(c, StringComparison.Ordinal) && (c.EndsWith("/", StringComparison.Ordinal) || chemin[c.Length] == '/'));
        }

        public CookieCollection GetCookies(Uri uri)
        {
            if (uri == null) throw new ArgumentNullException("uri");
            Purger();
            CookieCollection r = new CookieCollection();
            foreach (Cookie c in _l)
                if (DomaineConvient(uri.Host, c.Domain) && CheminConvient(uri.AbsolutePath, c.Path) && (!c.Secure || uri.Scheme == "https"))
                    r.Add(c);
            return r;
        }

        public string GetCookieHeader(Uri uri)
        {
            StringBuilder sb = new StringBuilder();
            foreach (Cookie c in GetCookies(uri))
            {
                if (sb.Length > 0) sb.Append("; ");
                sb.Append(c.Name).Append('=').Append(c.Value);
            }
            return sb.ToString();
        }

        // En-tête Set-Cookie : « nom=valeur; attributs », plusieurs témoins
        // séparés par des virgules hors des dates Expires.
        public void SetCookies(Uri uri, string cookieHeader)
        {
            if (uri == null) throw new ArgumentNullException("uri");
            if (cookieHeader == null) throw new ArgumentNullException("cookieHeader");
            foreach (string un in Decouper(cookieHeader))
            {
                string[] parts = un.Split(';');
                int eq = parts[0].IndexOf('=');
                if (eq <= 0) throw new CookieException();
                Cookie c = new Cookie(parts[0].Substring(0, eq).Trim(), parts[0].Substring(eq + 1).Trim());
                c.Domain = uri.Host;
                c.Path = CheminParDefaut(uri);
                for (int i = 1; i < parts.Length && c != null; i++)
                {
                    string a = parts[i].Trim();
                    int e = a.IndexOf('=');
                    string n = (e < 0 ? a : a.Substring(0, e)).Trim().ToLowerInvariant();
                    string v = e < 0 ? "" : a.Substring(e + 1).Trim();
                    switch (n)
                    {
                        case "domain":
                            // Un serveur ne pose de témoin que pour son domaine (RFC 6265 §5.3).
                            if (v.Length > 0)
                            {
                                if (!DomaineAutorise(uri.Host, v)) { c = null; break; }
                                c.Domain = "." + v.TrimStart('.');
                            }
                            break;
                        case "path": if (v.StartsWith("/", StringComparison.Ordinal)) c.Path = v; break;
                        case "secure": c.Secure = true; break;
                        case "httponly": c.HttpOnly = true; break;
                        case "expires":
                            DateTime d;
                            if (DateTime.TryParse(v, CultureInfo.InvariantCulture, DateTimeStyles.AdjustToUniversal, out d)) c.Expires = d.ToLocalTime();
                            break;
                        case "max-age":
                            int s;
                            if (int.TryParse(v, out s)) c.Expires = DateTime.Now.AddSeconds(s);
                            break;
                    }
                }
                // Domaine étranger : le témoin est ignoré, comme le demande la RFC.
                if (c != null) Ranger(c);
            }
        }

        private static List<string> Decouper(string h)
        {
            List<string> l = new List<string>();
            int debut = 0;
            for (int i = 0; i < h.Length; i++)
            {
                if (h[i] != ',') continue;
                // « Expires=Wed, 21 Oct… » : la virgule suit un jour de la semaine.
                string avant = h.Substring(debut, i - debut);
                int ex = avant.LastIndexOf("expires=", StringComparison.OrdinalIgnoreCase);
                if (ex >= 0 && avant.IndexOf(';', ex) < 0 && avant.Length - ex - 8 <= 4) continue;
                l.Add(avant.Trim());
                debut = i + 1;
            }
            if (debut < h.Length && h.Substring(debut).Trim().Length > 0) l.Add(h.Substring(debut).Trim());
            return l;
        }
    }

    public static class ServicePointManager
    {
        public const int DefaultNonPersistentConnectionLimit = 4;
        public const int DefaultPersistentConnectionLimit = 2;

        // Notre WinHTTP négocie TLS 1.2 et 1.3 ; la valeur est gardée telle quelle.
        public static SecurityProtocolType SecurityProtocol { get; set; }
        public static bool Expect100Continue { get; set; }
        public static bool UseNagleAlgorithm { get; set; }
        public static int DefaultConnectionLimit { get; set; }
        public static int MaxServicePointIdleTime { get; set; }
        public static int DnsRefreshTimeout { get; set; }
        public static bool CheckCertificateRevocationList { get; set; }
        public static bool EnableDnsRoundRobin { get; set; }

        // Rappel de validation de certificat : gardé ; notre WinHTTP vérifie
        // la chaîne lui-même et refuse un certificat non valide.
        public static System.Net.Security.RemoteCertificateValidationCallback ServerCertificateValidationCallback { get; set; }

        static ServicePointManager()
        {
            SecurityProtocol = SecurityProtocolType.SystemDefault;
            Expect100Continue = true;
            UseNagleAlgorithm = true;
            DefaultConnectionLimit = DefaultPersistentConnectionLimit;
            MaxServicePointIdleTime = 100000;
            DnsRefreshTimeout = 120000;
        }
    }

    public static class WebRequestMethods
    {
        public static class Http
        {
            public const string Get = "GET", Connect = "CONNECT", Head = "HEAD", Put = "PUT", Post = "POST", MkCol = "MKCOL";
        }

        public static class Ftp
        {
            public const string DownloadFile = "RETR", ListDirectory = "NLST", UploadFile = "STOR", DeleteFile = "DELE",
                AppendFile = "APPE", GetFileSize = "SIZE", UploadFileWithUniqueName = "STOU", MakeDirectory = "MKD",
                RemoveDirectory = "RMD", ListDirectoryDetails = "LIST", GetDateTimestamp = "MDTM",
                PrintWorkingDirectory = "PWD", Rename = "RENAME";
        }

        public static class File
        {
            public const string DownloadFile = "GET", UploadFile = "PUT";
        }
    }

    // ── file: ──

    public class FileWebRequest : WebRequest
    {
        private readonly Uri _uri;
        private string _methode = "GET";
        private WebHeaderCollection _enTetes = new WebHeaderCollection();
        private FileStream _ecriture;

        internal FileWebRequest(Uri uri) { _uri = uri; Timeout = 100000; ContentLength = -1; }

        private string Chemin { get { return _uri.LocalPath; } }
        public override Uri RequestUri { get { return _uri; } }
        public override string Method { get { return _methode; } set { if (string.IsNullOrEmpty(value)) throw new ArgumentException("Method must be set.", "value"); _methode = value; } }
        public override WebHeaderCollection Headers { get { return _enTetes; } set { _enTetes = value; } }
        public override long ContentLength { get; set; }
        public override string ContentType { get; set; }
        public override ICredentials Credentials { get; set; }
        public override bool UseDefaultCredentials { get; set; }
        public override IWebProxy Proxy { get; set; }
        public override int Timeout { get; set; }
        public override bool PreAuthenticate { get; set; }

        private bool Lecture { get { return _methode == "GET" || _methode == "HEAD"; } }

        public override Stream GetRequestStream()
        {
            if (Lecture) throw new ProtocolViolationException("Cannot send a content-body with this verb-type.");
            if (_ecriture != null) throw new InvalidOperationException("The request stream has already been obtained.");
            try { _ecriture = new FileStream(Chemin, FileMode.Create, FileAccess.Write, FileShare.Read); }
            catch (IOException e) { throw new WebException(e.Message, e); }
            catch (UnauthorizedAccessException e) { throw new WebException(e.Message, e); }
            return _ecriture;
        }

        public override WebResponse GetResponse()
        {
            if (!Lecture)
            {
                if (_ecriture != null) _ecriture.Dispose();
                return new FileWebResponse(_uri, null, File.Exists(Chemin) ? new FileInfo(Chemin).Length : 0);
            }
            try
            {
                FileStream f = new FileStream(Chemin, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
                return new FileWebResponse(_uri, f, f.Length);
            }
            catch (FileNotFoundException e) { throw new WebException("Could not find file '" + Chemin + "'.", e, WebExceptionStatus.ProtocolError, null); }
            catch (DirectoryNotFoundException e) { throw new WebException("Could not find a part of the path '" + Chemin + "'.", e, WebExceptionStatus.ProtocolError, null); }
            catch (IOException e) { throw new WebException(e.Message, e); }
            catch (UnauthorizedAccessException e) { throw new WebException(e.Message, e); }
        }

        public override void Abort() { if (_ecriture != null) _ecriture.Dispose(); }
    }

    public class FileWebResponse : WebResponse
    {
        private readonly Uri _uri;
        private readonly Stream _flux;
        private readonly long _longueur;
        private readonly WebHeaderCollection _enTetes = new WebHeaderCollection();

        internal FileWebResponse(Uri uri, Stream flux, long longueur)
        {
            _uri = uri;
            _flux = flux;
            _longueur = longueur;
            _enTetes.Add("Content-Length", longueur.ToString(CultureInfo.InvariantCulture));
            _enTetes.Add("Content-Type", "application/octet-stream");
        }

        public override long ContentLength { get { return _longueur; } set { throw new NotSupportedException(); } }
        public override string ContentType { get { return "application/octet-stream"; } set { throw new NotSupportedException(); } }
        public override Uri ResponseUri { get { return _uri; } }
        public override WebHeaderCollection Headers { get { return _enTetes; } }
        public override Stream GetResponseStream() { return _flux ?? new MemoryStream(new byte[0], false); }
        public override void Close() { if (_flux != null) _flux.Dispose(); }
    }

    // ── ftp: ──

    public enum FtpStatusCode
    {
        Undefined = 0, RestartMarker = 110, ServiceTemporarilyNotAvailable = 120, DataAlreadyOpen = 125,
        OpeningData = 150, CommandOK = 200, CommandExtraneous = 202, DirectoryStatus = 212, FileStatus = 213,
        SystemType = 215, SendUserCommand = 220, ClosingControl = 221, ClosingData = 226, EnteringPassive = 227,
        LoggedInProceed = 230, ServerWantsSecureSession = 234, FileActionOK = 250, PathnameCreated = 257,
        SendPasswordCommand = 331, NeedLoginAccount = 332, FileCommandPending = 350, ServiceNotAvailable = 421,
        CantOpenData = 425, ConnectionClosed = 426, ActionNotTakenFileUnavailableOrBusy = 450,
        ActionAbortedLocalProcessingError = 451, ActionNotTakenInsufficientSpace = 452,
        CommandSyntaxError = 500, ArgumentSyntaxError = 501, CommandNotImplemented = 502, BadCommandSequence = 503,
        NotLoggedIn = 530, AccountNeeded = 532, ActionNotTakenFileUnavailable = 550, ActionAbortedUnknownPageType = 551,
        FileActionAborted = 552, ActionNotTakenFilenameNotAllowed = 553
    }

    // Connexion de contrôle FTP : réponses « code texte », lignes « code- »
    // pour une réponse sur plusieurs lignes (RFC 959 §4.2).
    internal sealed class ControleFtp : IDisposable
    {
        private readonly TcpClient _client;
        private readonly NetworkStream _flux;
        private readonly byte[] _un = new byte[1];

        internal ControleFtp(string hote, int port, int delai)
        {
            SocketException derniere = null;
            foreach (IPAddress a in Dns.GetHostAddresses(hote))
            {
                TcpClient c = new TcpClient(a.AddressFamily);
                if (delai > 0) { c.ReceiveTimeout = delai; c.SendTimeout = delai; }
                try { c.Connect(a, port); _client = c; break; }
                catch (SocketException e) { derniere = e; c.Close(); }
            }
            if (_client == null) throw derniere ?? new SocketException(11001);
            _flux = _client.GetStream();
        }

        internal IPAddress Pair { get { return ((IPEndPoint)_client.Client.RemoteEndPoint).Address; } }

        private string Ligne()
        {
            List<byte> l = new List<byte>();
            while (true)
            {
                int n = _flux.Read(_un, 0, 1);
                if (n == 0) { if (l.Count == 0) throw new WebException("The underlying connection was closed: The server closed the connection.", WebExceptionStatus.ConnectionClosed); break; }
                if (_un[0] == '\n') break;
                if (_un[0] != '\r') l.Add(_un[0]);
                if (l.Count > 8192) throw new WebException("The server returned a reply line that is too long.", WebExceptionStatus.ServerProtocolViolation);
            }
            return Encoding.UTF8.GetString(l.ToArray());
        }

        internal int Reponse(out string texte)
        {
            string l = Ligne();
            int code;
            if (l.Length < 3 || !int.TryParse(l.Substring(0, 3), out code))
                throw new WebException("The server returned an invalid FTP reply.", WebExceptionStatus.ServerProtocolViolation);
            StringBuilder sb = new StringBuilder(l);
            if (l.Length > 3 && l[3] == '-')
            {
                string fin = l.Substring(0, 3) + " ";
                int lignes = 0;
                do
                {
                    l = Ligne();
                    sb.Append("\r\n").Append(l);
                    if (++lignes > 1000) throw new WebException("The server returned a reply that is too long.", WebExceptionStatus.ServerProtocolViolation);
                } while (!l.StartsWith(fin, StringComparison.Ordinal));
            }
            texte = sb.ToString();
            return code;
        }

        internal int Commande(string ligne, out string texte)
        {
            if (ligne.IndexOf('\r') >= 0 || ligne.IndexOf('\n') >= 0) throw new ArgumentException("A line break is not allowed in an FTP command.");
            byte[] b = Encoding.UTF8.GetBytes(ligne + "\r\n");
            _flux.Write(b, 0, b.Length);
            return Reponse(out texte);
        }

        public void Dispose() { _client.Close(); }
    }

    public sealed class FtpWebRequest : WebRequest
    {
        private readonly Uri _uri;
        private string _methode = WebRequestMethods.Ftp.DownloadFile;
        private WebHeaderCollection _enTetes = new WebHeaderCollection();
        private ControleFtp _controle;
        private TcpClient _donnees;
        private FtpWebResponse _reponse;
        private string _accueil = "", _banniere = "";
        private int _delai = 100000;

        internal FtpWebRequest(Uri uri)
        {
            _uri = uri;
            UsePassive = true;
            UseBinary = true;
            KeepAlive = true;
            ContentLength = 0;
            ReadWriteTimeout = 300000;
        }

        public override Uri RequestUri { get { return _uri; } }
        public override string Method
        {
            get { return _methode; }
            set
            {
                if (string.IsNullOrEmpty(value)) throw new ArgumentException("Method must be set.", "value");
                if (_controle != null) throw new InvalidOperationException("This operation cannot be performed after the request has been submitted.");
                _methode = value.ToUpperInvariant();
            }
        }
        public override WebHeaderCollection Headers { get { return _enTetes; } set { _enTetes = value; } }
        public override long ContentLength { get; set; }
        public override string ContentType { get { throw new NotSupportedException(); } set { throw new NotSupportedException(); } }
        public override ICredentials Credentials { get; set; }
        public override bool UseDefaultCredentials { get { return false; } set { throw new NotSupportedException(); } }
        public override IWebProxy Proxy { get; set; }
        public override bool PreAuthenticate { get { throw new NotSupportedException(); } set { throw new NotSupportedException(); } }
        public override int Timeout { get { return _delai; } set { if (value < 0 && value != -1) throw new ArgumentOutOfRangeException("value"); _delai = value; } }
        public int ReadWriteTimeout { get; set; }
        public string RenameTo { get; set; }
        public bool UsePassive { get; set; }
        public bool UseBinary { get; set; }
        public bool KeepAlive { get; set; }
        public bool EnableSsl { get; set; }
        public long ContentOffset { get; set; }
        public System.Security.Cryptography.X509Certificates.X509CertificateCollection ClientCertificates { get; set; }

        // Chemin envoyé au serveur : relatif au dossier d'accueil, comme le
        // fait .NET ; « %2F » en tête le rend absolu.
        private string Chemin
        {
            get
            {
                string p = _uri.AbsolutePath;
                if (p.StartsWith("/%2F", StringComparison.OrdinalIgnoreCase)) return "/" + Uri.UnescapeDataString(p.Substring(4)).TrimStart('/');
                return Uri.UnescapeDataString(p.TrimStart('/'));
            }
        }

        private static WebException Erreur(int code, string texte)
        {
            return new WebException("The remote server returned an error: " + texte.Split('\r')[0], null, WebExceptionStatus.ProtocolError, new FtpWebResponse((FtpStatusCode)code, texte, null, -1, DateTime.MinValue, "", "", ""));
        }

        private void Attendre(int code, string texte, params int[] attendus)
        {
            if (Array.IndexOf(attendus, code) < 0) { Fermer(); throw Erreur(code, texte); }
        }

        private void Ouvrir()
        {
            if (_controle != null) return;
            if (EnableSsl) throw new WebException("FTP over TLS is not available yet in Winlux.", WebExceptionStatus.SecureChannelFailure);
            try { _controle = new ControleFtp(_uri.DnsSafeHost, _uri.Port == -1 ? 21 : _uri.Port, _delai); }
            catch (SocketException e)
            {
                throw new WebException("Unable to connect to the remote server", e,
                    e.SocketErrorCode == SocketError.HostNotFound ? WebExceptionStatus.NameResolutionFailure : WebExceptionStatus.ConnectFailure, null);
            }
            string t;
            int c = _controle.Reponse(out _banniere);
            Attendre(c, _banniere, 220);
            NetworkCredential nc = Credentials == null ? null : Credentials.GetCredential(_uri, "basic");
            string utilisateur = nc != null && nc.UserName.Length > 0 ? nc.UserName : (_uri.UserInfo.Length > 0 ? Uri.UnescapeDataString(_uri.UserInfo.Split(':')[0]) : "anonymous");
            string mdp = nc != null && nc.UserName.Length > 0 ? nc.Password : (_uri.UserInfo.IndexOf(':') >= 0 ? Uri.UnescapeDataString(_uri.UserInfo.Substring(_uri.UserInfo.IndexOf(':') + 1)) : "anonymous@");
            c = _controle.Commande("USER " + utilisateur, out t);
            if (c == 331) c = _controle.Commande("PASS " + mdp, out t);
            Attendre(c, t, 230, 202);
            _accueil = t;
            c = _controle.Commande(UseBinary ? "TYPE I" : "TYPE A", out t);
            Attendre(c, t, 200);
        }

        // Connexion de données passive (PASV, ou EPSV en IPv6) vers
        // l'adresse du serveur de contrôle, jamais vers une autre adresse.
        private void Donnees()
        {
            string t;
            IPAddress pair = _controle.Pair;
            int port;
            int c = _controle.Commande(pair.AddressFamily == AddressFamily.InterNetworkV6 && !pair.IsIPv4MappedToIPv6 ? "EPSV" : "PASV", out t);
            if (c == 229)
            {
                int a = t.IndexOf("|||", StringComparison.Ordinal), b = a < 0 ? -1 : t.IndexOf('|', a + 3);
                if (b < 0 || !int.TryParse(t.Substring(a + 3, b - a - 3), out port)) { Fermer(); throw Erreur(c, t); }
            }
            else
            {
                Attendre(c, t, 227);
                int o = t.IndexOf('('), f = o < 0 ? -1 : t.IndexOf(')', o);
                string[] n = f < 0 ? new string[0] : t.Substring(o + 1, f - o - 1).Split(',');
                int p1, p2;
                if (n.Length != 6 || !int.TryParse(n[4].Trim(), out p1) || !int.TryParse(n[5].Trim(), out p2)) { Fermer(); throw Erreur(c, t); }
                port = p1 * 256 + p2;
            }
            _donnees = new TcpClient(pair.AddressFamily);
            if (ReadWriteTimeout > 0) { _donnees.ReceiveTimeout = ReadWriteTimeout; _donnees.SendTimeout = ReadWriteTimeout; }
            _donnees.Connect(pair, port);
        }

        public override Stream GetRequestStream()
        {
            if (_methode != WebRequestMethods.Ftp.UploadFile && _methode != WebRequestMethods.Ftp.AppendFile && _methode != WebRequestMethods.Ftp.UploadFileWithUniqueName)
                throw new ProtocolViolationException("The requested FTP command is not supported when using HTTP proxy.");
            Ouvrir();
            Donnees();
            string t;
            int c = _controle.Commande(_methode == WebRequestMethods.Ftp.UploadFileWithUniqueName ? "STOU" : _methode + " " + Chemin, out t);
            Attendre(c, t, 125, 150);
            return new FluxFtp(_donnees.GetStream(), this);
        }

        internal void FinEnvoi()
        {
            if (_donnees != null) { _donnees.Close(); _donnees = null; }
            string t;
            int c = _controle.Reponse(out t);
            Attendre(c, t, 226, 250);
            _reponse = new FtpWebResponse((FtpStatusCode)c, t, null, -1, DateTime.MinValue, _banniere, _accueil, "");
        }

        public override WebResponse GetResponse()
        {
            if (_reponse != null) { FermerControle(); return _reponse; }
            Ouvrir();
            string t;
            int c;
            string chemin = Chemin;
            switch (_methode)
            {
                case "RETR":
                case "NLST":
                case "LIST":
                    {
                        long taille = -1;
                        if (_methode == "RETR")
                        {
                            c = _controle.Commande("SIZE " + chemin, out t);
                            long l;
                            if (c == 213 && long.TryParse(t.Substring(4).Trim(), out l)) taille = l;
                            if (ContentOffset > 0) { c = _controle.Commande("REST " + ContentOffset.ToString(CultureInfo.InvariantCulture), out t); Attendre(c, t, 350); }
                        }
                        Donnees();
                        c = _controle.Commande(chemin.Length > 0 || _methode == "RETR" ? _methode + " " + chemin : _methode, out t);
                        Attendre(c, t, 125, 150);
                        MemoryStream m = new MemoryStream();
                        NetworkStream d = _donnees.GetStream();
                        byte[] b = new byte[16384];
                        int n;
                        while ((n = d.Read(b, 0, b.Length)) > 0) m.Write(b, 0, n);
                        _donnees.Close();
                        _donnees = null;
                        c = _controle.Reponse(out t);
                        Attendre(c, t, 226, 250);
                        m.Position = 0;
                        FtpWebResponse r = new FtpWebResponse((FtpStatusCode)c, t, m, taille >= 0 ? taille : m.Length, DateTime.MinValue, _banniere, _accueil, "");
                        FermerControle();
                        return r;
                    }
                case "SIZE":
                    {
                        c = _controle.Commande("SIZE " + chemin, out t);
                        Attendre(c, t, 213);
                        long l;
                        long.TryParse(t.Substring(4).Trim(), out l);
                        return Finir(c, t, l, DateTime.MinValue);
                    }
                case "MDTM":
                    {
                        c = _controle.Commande("MDTM " + chemin, out t);
                        Attendre(c, t, 213);
                        DateTime d;
                        DateTime.TryParseExact(t.Substring(4).Trim().Split('.')[0], "yyyyMMddHHmmss", CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out d);
                        return Finir(c, t, -1, d);
                    }
                case "RENAME":
                    {
                        if (string.IsNullOrEmpty(RenameTo)) throw new WebException("The RenameTo filename cannot be null or empty.");
                        c = _controle.Commande("RNFR " + chemin, out t);
                        Attendre(c, t, 350);
                        c = _controle.Commande("RNTO " + RenameTo, out t);
                        Attendre(c, t, 250);
                        return Finir(c, t, -1, DateTime.MinValue);
                    }
                case "DELE":
                case "MKD":
                case "RMD":
                case "PWD":
                    c = _controle.Commande(_methode == "PWD" ? "PWD" : _methode + " " + chemin, out t);
                    Attendre(c, t, 250, 257);
                    return Finir(c, t, -1, DateTime.MinValue);
                case "STOR":
                case "APPE":
                case "STOU":
                    // Sans flux demandé : un fichier vide.
                    GetRequestStream().Close();
                    FermerControle();
                    return _reponse;
                default:
                    Fermer();
                    throw new ArgumentException("This method is not supported: " + _methode);
            }
        }

        private FtpWebResponse Finir(int c, string t, long longueur, DateTime date)
        {
            FtpWebResponse r = new FtpWebResponse((FtpStatusCode)c, t, null, longueur, date, _banniere, _accueil, "");
            FermerControle();
            return r;
        }

        private void FermerControle()
        {
            if (_controle == null) return;
            try { string t; _controle.Commande("QUIT", out t); } catch (Exception) { }
            Fermer();
        }

        private void Fermer()
        {
            if (_donnees != null) { _donnees.Close(); _donnees = null; }
            if (_controle != null) { _controle.Dispose(); _controle = null; }
        }

        public override void Abort() { Fermer(); }
    }

    internal sealed class FluxFtp : Stream
    {
        private readonly NetworkStream _d;
        private readonly FtpWebRequest _demande;
        private bool _ferme;

        public FluxFtp(NetworkStream d, FtpWebRequest demande) { _d = d; _demande = demande; }
        public override bool CanRead { get { return false; } }
        public override bool CanSeek { get { return false; } }
        public override bool CanWrite { get { return !_ferme; } }
        public override long Length { get { throw new NotSupportedException(); } }
        public override long Position { get { throw new NotSupportedException(); } set { throw new NotSupportedException(); } }
        public override void Flush() { }
        public override int Read(byte[] buffer, int offset, int count) { throw new NotSupportedException(); }
        public override long Seek(long offset, SeekOrigin origin) { throw new NotSupportedException(); }
        public override void SetLength(long value) { throw new NotSupportedException(); }
        public override void Write(byte[] buffer, int offset, int count) { _d.Write(buffer, offset, count); }

        protected override void Dispose(bool disposing)
        {
            if (_ferme) return;
            _ferme = true;
            _demande.FinEnvoi();
        }
    }

    public class FtpWebResponse : WebResponse
    {
        private readonly Stream _flux;
        private readonly long _longueur;
        private readonly WebHeaderCollection _enTetes = new WebHeaderCollection();

        internal FtpWebResponse(FtpStatusCode code, string texte, Stream flux, long longueur, DateTime date, string banniere, string accueil, string sortie)
        {
            StatusCode = code;
            StatusDescription = texte;
            _flux = flux;
            _longueur = longueur;
            LastModified = date;
            BannerMessage = banniere;
            WelcomeMessage = accueil;
            ExitMessage = sortie;
        }

        public FtpStatusCode StatusCode { get; private set; }
        public string StatusDescription { get; private set; }
        public DateTime LastModified { get; private set; }
        public string BannerMessage { get; private set; }
        public string WelcomeMessage { get; private set; }
        public string ExitMessage { get; private set; }
        public override long ContentLength { get { return _longueur; } set { throw new NotSupportedException(); } }
        public override WebHeaderCollection Headers { get { return _enTetes; } }
        public override Stream GetResponseStream() { return _flux ?? new MemoryStream(new byte[0], false); }
        public override void Close() { if (_flux != null) _flux.Dispose(); }
    }

    // ── WebClient ──

    public class WebClient : Component
    {
        private WebHeaderCollection _enTetes;
        private Encoding _codage = Encoding.Default;
        private IWebProxy _mandataire;
        private bool _mandatairePose;
        private WebResponse _derniere;

        public WebClient() { BaseAddress = ""; }

        public string BaseAddress { get; set; }
        public ICredentials Credentials { get; set; }
        public bool UseDefaultCredentials { get { return Credentials == CredentialCache.DefaultCredentials; } set { Credentials = value ? CredentialCache.DefaultCredentials : null; } }
        public Encoding Encoding { get { return _codage; } set { if (value == null) throw new ArgumentNullException("value"); _codage = value; } }
        public WebHeaderCollection Headers { get { return _enTetes ?? (_enTetes = new WebHeaderCollection()); } set { _enTetes = value; } }
        public NameValueCollection QueryString { get; set; }
        public WebHeaderCollection ResponseHeaders { get { return _derniere == null ? null : SansErreur(() => _derniere.Headers); } }
        public System.Net.Cache.RequestCachePolicy CachePolicy { get; set; }
        public bool AllowReadStreamBuffering { get; set; }
        public bool AllowWriteStreamBuffering { get; set; }
        public bool IsBusy { get { return false; } }

        public IWebProxy Proxy
        {
            get { return _mandatairePose ? _mandataire : WebRequest.DefaultWebProxy; }
            set { _mandataire = value; _mandatairePose = true; }
        }

        private static WebHeaderCollection SansErreur(Func<WebHeaderCollection> f)
        {
            try { return f(); } catch (NotImplementedException) { return null; }
        }

        private Uri Adresse(string adresse)
        {
            if (adresse == null) throw new ArgumentNullException("address");
            Uri u;
            if (!string.IsNullOrEmpty(BaseAddress) && !Uri.TryCreate(adresse, UriKind.Absolute, out u)) return new Uri(new Uri(BaseAddress), adresse);
            return new Uri(adresse);
        }

        // Learn « WebClient.GetWebRequest » : la requête, avec les en-têtes,
        // les identifiants, le mandataire et la politique de cache du client.
        protected virtual WebRequest GetWebRequest(Uri address)
        {
            WebRequest r = WebRequest.Create(address);
            if (Credentials != null) r.Credentials = Credentials;
            if (_mandatairePose) r.Proxy = _mandataire;
            if (CachePolicy != null) r.CachePolicy = CachePolicy;
            HttpWebRequest h = r as HttpWebRequest;
            if (_enTetes != null)
            {
                for (int i = 0; i < _enTetes.Count; i++)
                {
                    string k = _enTetes.GetKey(i), v = _enTetes.Get(i);
                    if (h != null)
                    {
                        switch (k.ToLowerInvariant())
                        {
                            case "user-agent": h.UserAgent = v; continue;
                            case "accept": h.Accept = v; continue;
                            case "referer": h.Referer = v; continue;
                            case "content-type": h.ContentType = v; continue;
                            case "connection": case "content-length": case "host": case "expect": case "transfer-encoding": continue;
                        }
                        r.Headers.Add(k, v);
                    }
                }
            }
            return r;
        }

        protected virtual WebResponse GetWebResponse(WebRequest request)
        {
            WebResponse r = request.GetResponse();
            _derniere = r;
            return r;
        }

        private string Methode(Uri u, string methode)
        {
            if (methode != null) return methode;
            return u.Scheme == "ftp" ? WebRequestMethods.Ftp.UploadFile : (u.Scheme == "file" ? "PUT" : "POST");
        }

        private WebException Enveloppe(Exception e)
        {
            WebException w = e as WebException;
            return w ?? new WebException("An exception occurred during a WebClient request.", e);
        }

        public Stream OpenRead(string address) { return OpenRead(Adresse(address)); }

        public Stream OpenRead(Uri address)
        {
            try
            {
                WebRequest q = GetWebRequest(address);
                return GetWebResponse(q).GetResponseStream();
            }
            catch (Exception e) when (!(e is WebException)) { throw Enveloppe(e); }
        }

        public Stream OpenWrite(string address) { return OpenWrite(Adresse(address), null); }
        public Stream OpenWrite(Uri address) { return OpenWrite(address, null); }
        public Stream OpenWrite(string address, string method) { return OpenWrite(Adresse(address), method); }

        // Le flux rendu écrit le corps ; sa fermeture envoie la requête et lit
        // la réponse (Learn « WebClient.OpenWrite »).
        public Stream OpenWrite(Uri address, string method)
        {
            try
            {
                WebRequest q = GetWebRequest(address);
                q.Method = Methode(address, method);
                return new FluxEnvoi(this, q, q.GetRequestStream());
            }
            catch (Exception e) when (!(e is WebException)) { throw Enveloppe(e); }
        }

        private sealed class FluxEnvoi : Stream
        {
            private readonly WebClient _client;
            private readonly WebRequest _q;
            private readonly Stream _s;
            private bool _ferme;

            public FluxEnvoi(WebClient c, WebRequest q, Stream s) { _client = c; _q = q; _s = s; }
            public override bool CanRead { get { return false; } }
            public override bool CanSeek { get { return false; } }
            public override bool CanWrite { get { return !_ferme; } }
            public override long Length { get { return _s.Length; } }
            public override long Position { get { return _s.Position; } set { throw new NotSupportedException(); } }
            public override void Flush() { _s.Flush(); }
            public override int Read(byte[] buffer, int offset, int count) { throw new NotSupportedException(); }
            public override long Seek(long offset, SeekOrigin origin) { throw new NotSupportedException(); }
            public override void SetLength(long value) { throw new NotSupportedException(); }
            public override void Write(byte[] buffer, int offset, int count) { _s.Write(buffer, offset, count); }

            protected override void Dispose(bool disposing)
            {
                if (_ferme) return;
                _ferme = true;
                _s.Dispose();
                _client.GetWebResponse(_q).Close();
            }
        }

        public byte[] DownloadData(string address) { return DownloadData(Adresse(address)); }

        public byte[] DownloadData(Uri address)
        {
            using (Stream s = OpenRead(address))
            {
                MemoryStream m = new MemoryStream();
                s.CopyTo(m);
                return m.ToArray();
            }
        }

        public string DownloadString(string address) { return DownloadString(Adresse(address)); }

        public string DownloadString(Uri address)
        {
            byte[] b = DownloadData(address);
            return Decoder(b);
        }

        // Codage : celui de l'en-tête Content-Type s'il en donne un, sinon
        // une marque d'ordre des octets, sinon Encoding.
        private string Decoder(byte[] b)
        {
            Encoding e = _codage;
            WebHeaderCollection h = ResponseHeaders;
            string ct = h == null ? null : h["Content-Type"];
            if (ct != null)
            {
                int i = ct.IndexOf("charset=", StringComparison.OrdinalIgnoreCase);
                if (i >= 0)
                {
                    string cs = ct.Substring(i + 8).Trim().Trim('"');
                    int f = cs.IndexOf(';');
                    if (f >= 0) cs = cs.Substring(0, f);
                    try { e = Encoding.GetEncoding(cs); } catch (ArgumentException) { }
                }
            }
            int debut = 0;
            if (b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF) { e = Encoding.UTF8; debut = 3; }
            else if (b.Length >= 2 && b[0] == 0xFF && b[1] == 0xFE) { e = Encoding.Unicode; debut = 2; }
            else if (b.Length >= 2 && b[0] == 0xFE && b[1] == 0xFF) { e = Encoding.BigEndianUnicode; debut = 2; }
            return e.GetString(b, debut, b.Length - debut);
        }

        public void DownloadFile(string address, string fileName) { DownloadFile(Adresse(address), fileName); }

        public void DownloadFile(Uri address, string fileName)
        {
            if (fileName == null) throw new ArgumentNullException("fileName");
            using (Stream s = OpenRead(address))
            using (FileStream f = new FileStream(fileName, FileMode.Create, FileAccess.Write))
                s.CopyTo(f);
        }

        public byte[] UploadData(string address, byte[] data) { return UploadData(Adresse(address), null, data); }
        public byte[] UploadData(Uri address, byte[] data) { return UploadData(address, null, data); }
        public byte[] UploadData(string address, string method, byte[] data) { return UploadData(Adresse(address), method, data); }

        public byte[] UploadData(Uri address, string method, byte[] data)
        {
            if (data == null) throw new ArgumentNullException("data");
            try
            {
                WebRequest q = GetWebRequest(address);
                q.Method = Methode(address, method);
                if (!(q is FtpWebRequest)) q.ContentLength = data.Length;
                using (Stream s = q.GetRequestStream()) s.Write(data, 0, data.Length);
                using (WebResponse r = GetWebResponse(q))
                using (Stream s = r.GetResponseStream())
                {
                    MemoryStream m = new MemoryStream();
                    s.CopyTo(m);
                    return m.ToArray();
                }
            }
            catch (Exception e) when (!(e is WebException)) { throw Enveloppe(e); }
        }

        public string UploadString(string address, string data) { return UploadString(Adresse(address), null, data); }
        public string UploadString(Uri address, string data) { return UploadString(address, null, data); }
        public string UploadString(string address, string method, string data) { return UploadString(Adresse(address), method, data); }

        public string UploadString(Uri address, string method, string data)
        {
            if (data == null) throw new ArgumentNullException("data");
            return Decoder(UploadData(address, method, _codage.GetBytes(data)));
        }

        public byte[] UploadFile(string address, string fileName) { return UploadFile(Adresse(address), null, fileName); }
        public byte[] UploadFile(Uri address, string fileName) { return UploadFile(address, null, fileName); }
        public byte[] UploadFile(string address, string method, string fileName) { return UploadFile(Adresse(address), method, fileName); }

        public byte[] UploadFile(Uri address, string method, string fileName)
        {
            if (fileName == null) throw new ArgumentNullException("fileName");
            return UploadData(address, method, File.ReadAllBytes(fileName));
        }

        public void CancelAsync() { }
    }
}

namespace System.Net.Cache
{
    public enum RequestCacheLevel { Default = 0, BypassCache = 1, CacheOnly = 2, CacheIfAvailable = 3, Revalidate = 4, Reload = 5, NoCacheNoStore = 6 }

    public class RequestCachePolicy
    {
        public RequestCachePolicy() : this(RequestCacheLevel.Default) { }
        public RequestCachePolicy(RequestCacheLevel level) { Level = level; }
        public RequestCacheLevel Level { get; private set; }
        public override string ToString() { return "Level:" + Level; }
    }
}

namespace System.Net.Security
{
    [Flags]
    public enum SslPolicyErrors { None = 0, RemoteCertificateNotAvailable = 1, RemoteCertificateNameMismatch = 2, RemoteCertificateChainErrors = 4 }

    public enum AuthenticationLevel { None = 0, MutualAuthRequested = 1, MutualAuthRequired = 2 }

    public delegate bool RemoteCertificateValidationCallback(object sender, System.Security.Cryptography.X509Certificates.X509Certificate certificate,
        System.Security.Cryptography.X509Certificates.X509Chain chain, SslPolicyErrors sslPolicyErrors);
}

namespace System.Security.Cryptography.X509Certificates
{
    // Certificat tel que le transmettent les rappels de validation : les
    // octets DER, que .NET expose sans les interpréter ici.
    public class X509Certificate : IDisposable
    {
        private byte[] _der;

        public X509Certificate() { _der = new byte[0]; }
        public X509Certificate(byte[] data) { if (data == null) throw new ArgumentNullException("data"); _der = (byte[])data.Clone(); }
        public X509Certificate(string fileName) : this(File.ReadAllBytes(fileName)) { }
        public X509Certificate(X509Certificate cert) : this(cert == null ? null : cert._der) { }

        public virtual byte[] GetRawCertData() { return (byte[])_der.Clone(); }
        public virtual string GetRawCertDataString() { return BitConverter.ToString(_der).Replace("-", ""); }

        public virtual byte[] GetCertHash()
        {
            using (SHA1 h = SHA1.Create()) return h.ComputeHash(_der);
        }

        public virtual string GetCertHashString() { return BitConverter.ToString(GetCertHash()).Replace("-", ""); }
        public virtual void Import(byte[] rawData) { _der = (byte[])rawData.Clone(); }
        public void Dispose() { }
        public virtual void Reset() { _der = new byte[0]; }

        public override bool Equals(object obj)
        {
            X509Certificate c = obj as X509Certificate;
            if (c == null || c._der.Length != _der.Length) return false;
            for (int i = 0; i < _der.Length; i++) if (c._der[i] != _der[i]) return false;
            return true;
        }

        public override int GetHashCode() { int h = 0; for (int i = 0; i < _der.Length && i < 64; i++) h = h * 31 + _der[i]; return h; }
    }

    public class X509CertificateCollection : IEnumerable
    {
        private readonly List<X509Certificate> _l = new List<X509Certificate>();
        public X509CertificateCollection() { }
        public int Count { get { return _l.Count; } }
        public X509Certificate this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        public int Add(X509Certificate value) { _l.Add(value); return _l.Count - 1; }
        public void Clear() { _l.Clear(); }
        public bool Contains(X509Certificate value) { return _l.Contains(value); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    public class X509Chain : IDisposable
    {
        public X509Chain() { }
        public bool Build(X509Certificate certificate) { return false; }
        public void Reset() { }
        public void Dispose() { }
    }
}
