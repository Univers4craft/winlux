// Témoin du DateTimePicker de Windows Forms (#733, lot 8b) sur la classe
// SysDateTimePick32 de notre comctl32 : valeur, format personnalisé, texte
// affiché, flèches du clavier, saisie de chiffres, case à cocher, bornes.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")]
    static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);

    static void Touche(Control c, int vk)
    {
        SendMessageW(c.Handle, 0x0100, new IntPtr(vk), IntPtr.Zero); // WM_KEYDOWN
        Application.DoEvents();
    }

    static void Chiffre(Control c, char ch)
    {
        SendMessageW(c.Handle, 0x0102, new IntPtr(ch), IntPtr.Zero); // WM_CHAR
        Application.DoEvents();
    }

    static int Main()
    {
        Form f = new Form();
        f.ClientSize = new Size(300, 120);
        DateTimePicker d = new DateTimePicker();
        d.SetBounds(5, 5, 220, 23);
        d.Format = DateTimePickerFormat.Custom;
        d.CustomFormat = "dd/MM/yyyy HH:mm";
        d.Value = new DateTime(2024, 1, 31, 23, 59, 0);
        int changements = 0;
        d.ValueChanged += delegate { changements++; };
        f.Controls.Add(d);
        f.Show();
        Application.DoEvents();

        if (!d.IsHandleCreated) return 1;
        if (d.Text != "31/01/2024 23:59") return 2;

        // Premier champ choisi : le jour. Flèche haut : 1er (en boucle).
        Touche(d, 0x26);
        if (d.Value != new DateTime(2024, 1, 1, 23, 59, 0) || changements != 1) return 3;
        if (d.Text != "01/01/2024 23:59") return 4;

        // Champ suivant (mois) puis flèche bas : décembre.
        Touche(d, 0x27);
        Touche(d, 0x28);
        if (d.Value.Month != 12 || d.Value.Year != 2024) return 5;

        // Saisie : « 0 », « 3 » pour mars, puis l'année passe à « 2027 ».
        Chiffre(d, '0'); Chiffre(d, '3');
        if (d.Value.Month != 3) return 6;
        Chiffre(d, '2'); Chiffre(d, '0'); Chiffre(d, '2'); Chiffre(d, '7');
        if (d.Value.Year != 2027) return 7;

        // Valeur posée par le programme : affichée, un seul ValueChanged.
        int avant = changements;
        d.Value = new DateTime(2030, 6, 15, 8, 5, 0);
        if (d.Text != "15/06/2030 08:05" || changements != avant + 1) return 8;

        // Bornes : la date reste dans [MinDate, MaxDate].
        d.MaxDate = new DateTime(2030, 6, 20);
        Touche(d, 0x24); // Début : le jour
        for (int i = 0; i < 10; i++) Touche(d, 0x26);
        if (d.Value > d.MaxDate) return 9;
        try { d.Value = new DateTime(2031, 1, 1); return 10; } catch (ArgumentOutOfRangeException) { }

        // Case à cocher : Checked suit l'espace.
        d.ShowCheckBox = true;
        Application.DoEvents();
        if (!d.Checked) return 11;
        Touche(d, 0x20);
        if (d.Checked) return 12;
        Touche(d, 0x20);
        if (!d.Checked) return 13;
        d.Checked = false;
        if (d.Checked) return 14;

        // Format court : le texte suit la langue, l'année y figure.
        d.Format = DateTimePickerFormat.Short;
        Application.DoEvents();
        if (d.Text.IndexOf(d.Value.Year.ToString()) < 0 && d.Text.IndexOf((d.Value.Year % 100).ToString("00")) < 0) return 15;

        f.Close();
        return 200;
    }
}
