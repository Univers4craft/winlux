// Témoin du réseau de KeePass et des programmes WinForms (#733) : adresses
// IP, prises TCP en boucle locale, Dns, en-têtes, cookies, DateTime.ParseExact,
// DriveInfo, WebClient sur file:, puis, avec WINLUX_TEMOIN_HTTP et
// WINLUX_TEMOIN_FTP (scripts/test-clientweb.sh), WebClient en HTTP (corps,
// cookies, authentification) et FtpWebRequest contre un serveur FTP local.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Globalization;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;

static class Program
{
    static int Main()
    {
        // 1-3 : IPAddress.
        if (IPAddress.Parse("192.168.1.78").ToString() != "192.168.1.78") return 1;
        if (IPAddress.Parse("2001:db8:0:0:0:0:0:1").ToString() != "2001:db8::1") return 2;
        IPAddress x;
        if (IPAddress.TryParse("300.1.1.1", out x) || IPAddress.TryParse("1::2::3", out x) || !IPAddress.IsLoopback(IPAddress.Parse("::1"))) return 3;

        // 4-6 : prises TCP en boucle locale, sans second fil : la connexion
        // aboutit dans la file d'attente avant Accept.
        TcpListener l = new TcpListener(IPAddress.Loopback, 0);
        l.Start();
        int port = ((IPEndPoint)l.LocalEndpoint).Port;
        if (port == 0) return 4;
        TcpClient c = new TcpClient();
        c.Connect(IPAddress.Loopback, port);
        if (!l.Pending()) return 5;
        TcpClient s = l.AcceptTcpClient();
        byte[] envoi = Encoding.ASCII.GetBytes("bonjour");
        c.GetStream().Write(envoi, 0, envoi.Length);
        byte[] recu = new byte[16];
        int n = s.GetStream().Read(recu, 0, recu.Length);
        if (Encoding.ASCII.GetString(recu, 0, n) != "bonjour") return 6;
        c.Close(); s.Close(); l.Stop();

        // 7 : Dns.
        if (Array.IndexOf(Dns.GetHostAddresses("127.0.0.1"), IPAddress.Loopback) < 0 || Dns.GetHostName().Length == 0) return 7;

        // 8-9 : en-têtes et cookies.
        WebHeaderCollection h = new WebHeaderCollection();
        h.Add("X-Un: 1");
        h["x-un"] = "2";
        if (h["X-UN"] != "2" || h.Count != 1) return 8;
        CookieContainer cc = new CookieContainer();
        Uri site = new Uri("http://exemple.test/a/b");
        cc.SetCookies(site, "id=42; Path=/; HttpOnly, theme=sombre; Expires=Wed, 01 Jan 2031 00:00:00 GMT");
        cc.SetCookies(site, "vieux=x; Max-Age=0");
        // Portée : un témoin sans Domain reste à son hôte ; un Domain étranger
        // ou réduit à un suffixe est ignoré.
        cc.SetCookies(site, "hote=1");
        cc.SetCookies(site, "large=1; Domain=test");
        cc.SetCookies(site, "autre=1; Domain=ailleurs.test");
        if (cc.GetCookieHeader(new Uri("http://sous.exemple.test/a/b")) != "" ) return 9;
        cc.SetCookies(site, "parent=1; Domain=exemple.test; Path=/");
        if (cc.GetCookieHeader(new Uri("http://sous.exemple.test/")) != "parent=1") return 9;
        if (cc.GetCookieHeader(new Uri("http://exemple.test/c")) != "id=42; parent=1" || cc.GetCookies(site).Count != 4) return 9;

        // Injection d'en-tête refusée.
        try { h.Add("X-Deux", "a\r\nX-Glisse: b"); return 8; } catch (ArgumentException) { }
        try { h.Add("X Mauvais", "a"); return 8; } catch (ArgumentException) { }

        // 10 : DateTime.ParseExact.
        DateTime d = DateTime.ParseExact("20261221 143005", "yyyyMMdd HHmmss", CultureInfo.InvariantCulture);
        if (d != new DateTime(2026, 12, 21, 14, 30, 5)) return 10;
        DateTime e;
        if (DateTime.TryParseExact("21/13/2026", "dd/MM/yyyy", CultureInfo.InvariantCulture, DateTimeStyles.None, out e)) return 10;

        // 11 : DriveInfo sur les lecteurs de Winlux.
        DriveInfo[] lecteurs = DriveInfo.GetDrives();
        DriveInfo cdisque = new DriveInfo("c");
        if (lecteurs.Length == 0 || cdisque.Name != "C:\\" || cdisque.DriveType != DriveType.Fixed || !cdisque.IsReady || cdisque.TotalSize <= 0) return 11;

        // 12 : WebClient sur file:.
        string chemin = Path.Combine(Path.GetTempPath(), "winlux-clientweb.txt");
        WebClient wc = new WebClient();
        wc.UploadData(new Uri(chemin), Encoding.UTF8.GetBytes("contenu"));
        if (wc.DownloadString(new Uri(chemin)) != "contenu") return 12;
        File.Delete(chemin);

        string http = Environment.GetEnvironmentVariable("WINLUX_TEMOIN_HTTP");
        string ftp = Environment.GetEnvironmentVariable("WINLUX_TEMOIN_FTP");
        if (string.IsNullOrEmpty(http) || string.IsNullOrEmpty(ftp))
        {
            Console.WriteLine("ClientWeb : serveurs locaux absents, vérifications HTTP et FTP sautées.");
            return 200;
        }

        // 13-15 : WebClient en HTTP : corps envoyé, cookie rendu, authentification Basic après défi.
        wc = new WebClient();
        wc.Headers.Add("X-Essai", "oui");
        if (wc.UploadString(http + "/echo", "abc") != "POST abc oui") return 13;
        HttpWebRequest q = (HttpWebRequest)WebRequest.Create(http + "/cookie");
        q.CookieContainer = new CookieContainer();
        q.GetResponse().Close();
        if (q.CookieContainer.GetCookieHeader(new Uri(http + "/")) != "session=7") return 14;
        // Redirection suivie par nous : le cookie posé par le saut repart vers la cible.
        q = (HttpWebRequest)WebRequest.Create(http + "/saut");
        q.CookieContainer = new CookieContainer();
        using (HttpWebResponse rr = (HttpWebResponse)q.GetResponse())
        using (StreamReader sr = new StreamReader(rr.GetResponseStream()))
            if (sr.ReadToEnd() != "saut=1" || q.Address.AbsolutePath != "/cible") return 14;
        // Vers une autre origine, Authorization et Cookie posés par l'appelant ne suivent pas.
        q = (HttpWebRequest)WebRequest.Create(http + "/ailleurs");
        q.Headers.Add("Authorization", "Bearer secret");
        q.Headers.Add("Cookie", "x=1");
        using (HttpWebResponse rr = (HttpWebResponse)q.GetResponse())
        using (StreamReader sr = new StreamReader(rr.GetResponseStream()))
            if (sr.ReadToEnd() != "auth= cookie=") return 14;
        wc.Credentials = new NetworkCredential("ana", "s3cret");
        if (wc.DownloadString(http + "/prive") != "bienvenue ana") return 15;

        // 16-20 : FtpWebRequest.
        NetworkCredential id = new NetworkCredential("ana", "s3cret");
        FtpWebRequest f = (FtpWebRequest)WebRequest.Create(ftp + "/depot.kdbx");
        f.Credentials = id;
        f.Method = WebRequestMethods.Ftp.UploadFile;
        f.UsePassive = true;
        using (Stream w = f.GetRequestStream()) w.Write(new byte[] { 1, 2, 3, 4, 5 }, 0, 5);
        if (((FtpWebResponse)f.GetResponse()).StatusCode != FtpStatusCode.ClosingData) return 16;

        f = (FtpWebRequest)WebRequest.Create(ftp + "/depot.kdbx");
        f.Credentials = id;
        f.Method = WebRequestMethods.Ftp.GetFileSize;
        if (f.GetResponse().ContentLength != 5) return 17;

        f = (FtpWebRequest)WebRequest.Create(ftp + "/depot.kdbx");
        f.Credentials = id;
        f.Method = WebRequestMethods.Ftp.Rename;
        f.RenameTo = "nouveau.kdbx";
        f.GetResponse().Close();

        wc = new WebClient();
        wc.Credentials = id;
        byte[] lu = wc.DownloadData(ftp + "/nouveau.kdbx");
        if (lu.Length != 5 || lu[4] != 5) return 18;

        f = (FtpWebRequest)WebRequest.Create(ftp + "/nouveau.kdbx");
        f.Credentials = id;
        f.Method = WebRequestMethods.Ftp.DeleteFile;
        f.GetResponse().Close();
        try
        {
            f = (FtpWebRequest)WebRequest.Create(ftp + "/nouveau.kdbx");
            f.Credentials = id;
            f.Method = WebRequestMethods.Ftp.GetFileSize;
            f.GetResponse();
            return 19;
        }
        catch (WebException ex)
        {
            if (((FtpWebResponse)ex.Response).StatusCode != FtpStatusCode.ActionNotTakenFileUnavailable) return 19;
        }

        try
        {
            f = (FtpWebRequest)WebRequest.Create(ftp + "/x");
            f.Credentials = new NetworkCredential("ana", "faux");
            f.Method = WebRequestMethods.Ftp.GetFileSize;
            f.GetResponse();
            return 20;
        }
        catch (WebException ex)
        {
            if (((FtpWebResponse)ex.Response).StatusCode != FtpStatusCode.NotLoggedIn) return 20;
        }
        return 200;
    }
}
