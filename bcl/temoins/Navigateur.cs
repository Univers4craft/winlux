// Témoin du contrôle WebBrowser (#733) : hôte du contrôle navigateur natif
// de Winlux, appelé par sa table COM (calli non managé), document HTML lu
// dans la source, navigation, historique et événements.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")]
    static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int max);

    static int Main()
    {
        Form f = new Form();
        f.ClientSize = new Size(400, 300);
        WebBrowser w = new WebBrowser();
        w.Dock = DockStyle.Fill;
        f.Controls.Add(w);
        int navigating = 0, completed = 0;
        string dernier = null;
        w.Navigating += (s, e) => { navigating++; if (e.Url.ToString().Contains("interdit")) e.Cancel = true; };
        w.DocumentCompleted += (s, e) => { completed++; dernier = e.Url.ToString(); };
        IntPtr h = f.Handle;

        // 1-2 : le contrôle natif est créé et activé dans la fenêtre du WebBrowser.
        IntPtr fille = GetWindow(w.Handle, 5); // GW_CHILD
        if (fille == IntPtr.Zero) return 1;
        StringBuilder cls = new StringBuilder(64);
        GetClassNameW(fille, cls, 64);
        if (cls.Length == 0) return 2;

        // 3-8 : DocumentText, titre lu par le document natif, éléments.
        w.DocumentText = "<html><head><title>Notes &amp; mots</title></head><body>"
            + "<h1 id=\"t\">Bonjour</h1><p>Un <b>texte</b><p>Deux<a href=\"x.html\" name=\"lien\">lien</a>"
            + "<img src=\"a.png\"><ul><li>un<li>deux</ul></body></html>";
        if (completed != 1 || navigating != 1) return 3;
        if (w.DocumentTitle != "Notes & mots") return 4;
        HtmlDocument d = w.Document;
        if (d.GetElementById("t") == null || d.GetElementById("t").InnerText != "Bonjour") return 5;
        if (d.GetElementsByTagName("p").Count != 2) return 6;
        if (d.Links.Count != 1 || d.Links[0].GetAttribute("href") != "x.html" || d.Images.Count != 1) return 7;
        if (d.GetElementsByTagName("li").Count != 2 || d.Body.Children.Count != 4) return 8;

        // 9-12 : navigation vers un fichier, historique, annulation.
        string p1 = Path.Combine(Path.GetTempPath(), "winlux-temoin-nav1.html");
        string p2 = Path.Combine(Path.GetTempPath(), "winlux-temoin-nav2.html");
        File.WriteAllText(p1, "<title>Un</title><p>Page un");
        File.WriteAllText(p2, "<title>Deux</title><p>Page deux");
        w.Navigate(p1);
        if (w.DocumentTitle != "Un" || !w.DocumentText.Contains("Page un")) return 9;
        w.Navigate(new Uri(p2));
        if (w.DocumentTitle != "Deux" || !w.CanGoBack || w.CanGoForward) return 10;
        if (!w.GoBack() || w.DocumentTitle != "Un" || !w.CanGoForward) return 11;
        int avant = completed;
        w.Navigate("file:///interdit.html");
        if (completed != avant || w.DocumentTitle != "Un") return 12;

        // 13 : redimensionnement transmis au contrôle natif.
        f.ClientSize = new Size(300, 200);
        if (w.Width != 300) return 13;
        File.Delete(p1);
        File.Delete(p2);
        f.Dispose();
        return 200;
    }
}
