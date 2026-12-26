// Témoin des boîtes de dialogue communes et des objets de données de
// Windows Forms (#733, lot 6) : ColorDialog, FontDialog, OpenFileDialog et
// SaveFileDialog sur notre comdlg32 (une minuterie valide chaque boîte),
// DataObject, DataFormats, presse-papiers, StringCollection, NotifyIcon.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Collections.Specialized;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")] static extern IntPtr GetActiveWindow();
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, int m, IntPtr w, IntPtr l);

    static int Main()
    {
        Form f = new Form();
        f.Show();
        Application.DoEvents();
        // Pendant chaque boîte modale, la minuterie appuie sur OK (IDOK).
        Timer t = new Timer();
        t.Interval = 200;
        t.Tick += delegate
        {
            IntPtr a = GetActiveWindow();
            if (a != f.Handle && a != IntPtr.Zero) PostMessageW(a, 0x0111, new IntPtr(1), IntPtr.Zero);
        };
        t.Start();

        // 1-2 : couleur.
        ColorDialog cd = new ColorDialog();
        cd.Color = Color.FromArgb(10, 20, 30);
        if (cd.ShowDialog(f) != DialogResult.OK) return 1;
        if (cd.Color.R != 10 || cd.Color.G != 20 || cd.Color.B != 30 || cd.CustomColors.Length != 16) return 2;

        // 3-4 : police.
        FontDialog fd = new FontDialog();
        fd.Font = new Font("DejaVu Sans", 12f, FontStyle.Bold);
        if (fd.ShowDialog(f) != DialogResult.OK) return 3;
        if (fd.Font.Name != "DejaVu Sans" || Math.Abs(fd.Font.SizeInPoints - 12f) > 0.6f || !fd.Font.Bold) return 4;

        // 5-7 : fichiers.
        string fichier = Path.Combine(Path.GetTempPath(), "wlx-temoin-dialogues.txt");
        File.WriteAllText(fichier, "x");
        OpenFileDialog od = new OpenFileDialog();
        od.Filter = "Texte|*.txt|Tout|*.*";
        od.FileName = fichier;
        if (od.ShowDialog(f) != DialogResult.OK) return 5;
        if (!string.Equals(Path.GetFileName(od.FileName), "wlx-temoin-dialogues.txt", StringComparison.OrdinalIgnoreCase) || od.FilterIndex != 1 || od.FileNames.Length != 1) return 6;
        SaveFileDialog sd = new SaveFileDialog();
        sd.Filter = "Base|*.kdbx";
        sd.DefaultExt = ".kdbx";
        sd.FileName = Path.Combine(Path.GetTempPath(), "wlx-temoin-nouvelle");
        if (sd.ShowDialog(f) != DialogResult.OK || !sd.FileName.EndsWith(".kdbx") || sd.DefaultExt != "kdbx") return 7;
        t.Stop();
        File.Delete(fichier);

        // 8 : un filtre impair est refusé.
        try { od.Filter = "Texte|*.txt|Tout"; return 8; } catch (ArgumentException) { }

        // 9-11 : objets de données.
        DataObject d = new DataObject();
        d.SetText("bonjour");
        d.SetData("Mon.Format", 42);
        if (!d.GetDataPresent(DataFormats.Text) || (string)d.GetData(typeof(string)) != "bonjour") return 9;
        if ((int)d.GetData("mon.format") != 42 || d.GetFormats(false).Length != 2) return 10;
        StringCollection sc = new StringCollection();
        sc.Add("/a"); sc.AddRange(new string[] { "/b", null });
        d.SetFileDropList(sc);
        if (!d.ContainsFileDropList() || d.GetFileDropList().Count != 3 || d.GetFileDropList()[1] != "/b") return 11;

        // 12-13 : formats inscrits et presse-papiers.
        DataFormats.Format tx = DataFormats.GetFormat(DataFormats.UnicodeText);
        DataFormats.Format perso = DataFormats.GetFormat("Winlux.Temoin");
        if (tx.Id != 13 || perso.Id < 0xC000 || DataFormats.GetFormat("winlux.temoin").Id != perso.Id) return 12;
        Clipboard.SetDataObject(d, true);
        IDataObject lu = Clipboard.GetDataObject();
        if (lu == null || (string)lu.GetData(DataFormats.UnicodeText) != "bonjour" || Clipboard.GetText() != "bonjour") return 13;

        // 14-15 : icône de la zone de notification.
        NotifyIcon ni = new NotifyIcon();
        ni.Icon = SystemIcons.Application;
        ni.Text = "Témoin";
        ni.Visible = true;
        try { ni.Text = new string('x', 64); return 14; } catch (ArgumentOutOfRangeException) { }
        ni.ShowBalloonTip(1000, "Titre", "Texte", ToolTipIcon.Info);
        ni.Visible = false;
        ni.Dispose();
        if (ni.Visible) return 15;

        f.Close();
        return 200;
    }
}
