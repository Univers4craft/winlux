// Témoin des menus et barres de Windows Forms (#733, lot 5) : MenuStrip
// posé en barre de menus native, sous-menu rempli à son ouverture
// (DropDownOpening), commande, raccourci clavier, ToolStrip sur
// ToolbarWindow32, StatusStrip sur msctls_statusbar32, ancien MainMenu.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] static extern IntPtr GetMenu(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetSubMenu(IntPtr menu, int pos);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] static extern int GetMenuItemID(IntPtr menu, int pos);
    [DllImport("user32.dll")] static extern int GetMenuState(IntPtr menu, int id, int flags);

    static int Main()
    {
        Form f = new Form();
        f.ClientSize = new Size(400, 300);
        MenuStrip ms = new MenuStrip();
        ToolStripMenuItem fichier = new ToolStripMenuItem("&Fichier");
        ToolStripMenuItem ouvrir = new ToolStripMenuItem("&Ouvrir");
        ouvrir.ShortcutKeys = Keys.F5;
        int ouvertures = 0, clics = 0, remplissages = 0;
        ouvrir.Click += delegate { clics++; };
        fichier.DropDownItems.Add(ouvrir);
        fichier.DropDownItems.Add(new ToolStripSeparator());
        ToolStripMenuItem recents = new ToolStripMenuItem("Récents");
        fichier.DropDownItems.Add(recents);
        fichier.DropDownOpening += delegate
        {
            ouvertures++;
            recents.Checked = true;
        };
        // Sous-menu rempli au dernier moment, comme le font beaucoup de programmes.
        recents.DropDownItems.Add("(vide)");
        recents.DropDownOpening += delegate
        {
            remplissages++;
            recents.DropDownItems.Clear();
            recents.DropDownItems.Add("a.kdbx");
            recents.DropDownItems.Add("b.kdbx");
        };
        ms.Items.Add(fichier);
        ms.Items.Add(new ToolStripMenuItem("&Aide"));
        f.MainMenuStrip = ms;

        ToolStrip ts = new ToolStrip();
        ToolStripButton b1 = new ToolStripButton("Nouveau");
        int boutons = 0;
        b1.Click += delegate { boutons++; };
        ToolStripTextBox recherche = new ToolStripTextBox();
        ts.Items.AddRange(new ToolStripItem[] { b1, new ToolStripSeparator(), recherche, new ToolStripButton("Fin") });

        StatusStrip ss = new StatusStrip();
        ToolStripStatusLabel etat = new ToolStripStatusLabel("Prêt");
        etat.Spring = true;
        ToolStripProgressBar progres = new ToolStripProgressBar();
        ss.Items.Add(etat);
        ss.Items.Add(progres);

        TextBox champ = new TextBox();
        champ.Dock = DockStyle.Fill;
        f.Controls.Add(champ);
        f.Controls.Add(ts);
        f.Controls.Add(ss);
        f.Controls.Add(ms);
        f.Show();
        Application.DoEvents();

        // 1-6 : barre de menus native.
        IntPtr barre = GetMenu(f.Handle);
        if (barre == IntPtr.Zero || GetMenuItemCount(barre) != 2) return 1;
        IntPtr sous = GetSubMenu(barre, 0);
        if (sous == IntPtr.Zero) return 2;
        SendMessageW(f.Handle, 0x0117, sous, IntPtr.Zero); // WM_INITMENUPOPUP
        if (ouvertures != 1 || GetMenuItemCount(sous) != 3) return 3;
        int idOuvrir = GetMenuItemID(sous, 0);
        if (idOuvrir <= 0 || (GetMenuState(sous, 2, 0x400) & 0x8) == 0) return 4; // MF_BYPOSITION, MF_CHECKED
        IntPtr sousRecents = GetSubMenu(sous, 2);
        SendMessageW(f.Handle, 0x0117, sousRecents, new IntPtr(2));
        if (remplissages != 1 || GetMenuItemCount(sousRecents) != 2) return 5;
        SendMessageW(f.Handle, 0x0111, new IntPtr(idOuvrir), IntPtr.Zero); // WM_COMMAND
        if (clics != 1) return 6;

        // 7 : raccourci clavier du menu.
        champ.Focus();
        PostMessageW(champ.Handle, 0x0100, new IntPtr(0x74), new IntPtr(1)); // WM_KEYDOWN F5
        Application.DoEvents();
        if (clics != 2) return 7;

        // 8-10 : barre d'outils.
        if (SendMessageW(ts.Handle, 0x0418, IntPtr.Zero, IntPtr.Zero).ToInt64() != 4) return 8; // TB_BUTTONCOUNT
        if (b1.Bounds.Width <= 0 || recherche.Control.Parent != ts || !recherche.Control.Visible) return 9;
        SendMessageW(f.Handle, 0x0111, new IntPtr(b1.Owner == ts ? GetCommande(ts, 0) : 0), ts.Handle);
        if (boutons != 1) return 10;

        // 11-12 : barre d'état.
        if (ss.Height <= 0 || ss.Dock != DockStyle.Bottom) return 11;
        etat.Text = "Enregistré";
        IntPtr tampon = Marshal.AllocHGlobal(512);
        SendMessageW(ss.Handle, 0x040D, IntPtr.Zero, tampon); // SB_GETTEXTW
        string lu = Marshal.PtrToStringUni(tampon);
        Marshal.FreeHGlobal(tampon);
        if (lu != "Enregistré" || progres.ProgressBar.Parent != ss) return 12;

        // 13-14 : ancien MainMenu.
        Form g = new Form();
        MenuItem quitter = new MenuItem("Quitter");
        int anciens = 0;
        quitter.Click += delegate { anciens++; };
        g.Menu = new MainMenu(new MenuItem[] { new MenuItem("Fichier", new MenuItem[] { quitter }) });
        g.Show();
        Application.DoEvents();
        IntPtr barreG = GetMenu(g.Handle);
        if (barreG == IntPtr.Zero || GetMenuItemCount(barreG) != 1) return 13;
        IntPtr sousG = GetSubMenu(barreG, 0);
        SendMessageW(g.Handle, 0x0117, sousG, IntPtr.Zero);
        SendMessageW(g.Handle, 0x0111, new IntPtr(GetMenuItemID(sousG, 0)), IntPtr.Zero);
        if (anciens != 1) return 14;

        g.Close();
        f.Close();
        return 200;
    }

    // Identifiant de commande d'un bouton : TBBUTTON.idCommand (TB_GETBUTTON).
    static int GetCommande(ToolStrip ts, int index)
    {
        IntPtr b = Marshal.AllocHGlobal(32);
        SendMessageW(ts.Handle, 0x0417, new IntPtr(index), b);
        int id = Marshal.ReadInt32(b, 4);
        Marshal.FreeHGlobal(b);
        return id;
    }
}
