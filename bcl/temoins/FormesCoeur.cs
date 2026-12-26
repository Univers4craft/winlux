// Témoin du cœur de Windows Forms et de System.Drawing (#733, lots 1 et 2) :
// couleurs, dessin GDI+ dans un Bitmap, Dock et Anchor, contrôle natif
// sous-classé, messages souris et clavier, Paint, Invoke depuis un autre
// fil, Timer, ShowDialog, OpenForms et filtres de messages.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class Peint : Control
{
    public int Peintures;
    public int Bas, X, Y;
    public Keys Touche;
    public Peint() { SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint, true); }
    protected override void OnPaint(PaintEventArgs e)
    {
        Peintures++;
        e.Graphics.FillRectangle(Brushes.Red, 0, 0, 5, 5);
        base.OnPaint(e);
    }
    protected override void OnMouseDown(MouseEventArgs e) { Bas++; X = e.X; Y = e.Y; base.OnMouseDown(e); }
    protected override void OnKeyDown(KeyEventArgs e) { Touche = e.KeyCode; e.Handled = true; }
}

class BoutonEspion : Button
{
    public int Vus;
    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0400 + 5) { Vus++; m.Result = new IntPtr(42); return; }
        base.WndProc(ref m);
    }
    protected override CreateParams CreateParams
    {
        get { CreateParams cp = base.CreateParams; cp.Style |= 0x0100; return cp; } // BS_LEFT
    }
}

class Filtre : IMessageFilter
{
    public int Vus;
    public bool PreFilterMessage(ref Message m)
    {
        if (m.Msg == 0x0400 + 9) { Vus++; return true; }
        return false;
    }
}

class Dialogue : Form
{
    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        DialogResult = DialogResult.OK;
    }
}

static class Program
{
    [DllImport("user32.dll")]
    static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")]
    static extern bool PostMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);

    static int Main()
    {
        // 1-5 : couleurs.
        if (Color.Red.ToArgb() != unchecked((int)0xFFFF0000) || Color.Red.Name != "Red") return 1;
        Color c = Color.FromArgb(10, 20, 30);
        if (c.R != 10 || c.G != 20 || c.B != 30 || c.A != 255 || c.IsNamedColor) return 2;
        if (Color.FromArgb(255, 255, 0, 0) == Color.Red || Color.FromArgb(255, 255, 0, 0).ToArgb() != Color.Red.ToArgb()) return 3;
        if (ColorTranslator.FromHtml("#0A141E").ToArgb() != c.ToArgb() || ColorTranslator.ToHtml(c) != "#0A141E") return 4;
        if (!SystemColors.Control.IsSystemColor || SystemColors.Control.A != 255 || Color.Empty.IsEmpty == false) return 5;

        // 6-7 : dessin GDI+ dans un Bitmap.
        using (Bitmap b = new Bitmap(16, 16))
        {
            using (Graphics g = Graphics.FromImage(b))
            {
                g.Clear(Color.White);
                g.FillRectangle(Brushes.Blue, 4, 4, 8, 8);
            }
            if (b.Width != 16 || b.GetPixel(0, 0).ToArgb() != Color.White.ToArgb()) return 6;
            if (b.GetPixel(8, 8).ToArgb() != Color.Blue.ToArgb()) return 7;
        }

        Form f = new Form();
        f.ClientSize = new Size(300, 200);
        Control haut = new Control(); haut.Height = 30; haut.Dock = DockStyle.Top;
        Control gauche = new Control(); gauche.Width = 50; gauche.Dock = DockStyle.Left;
        Peint reste = new Peint(); reste.Dock = DockStyle.Fill;
        f.Controls.Add(reste);
        f.Controls.Add(gauche);
        f.Controls.Add(haut);
        BoutonEspion bouton = new BoutonEspion();
        bouton.Text = "OK";
        bouton.SetBounds(200, 150, 80, 30);
        f.Controls.Add(bouton);
        bouton.Anchor = AnchorStyles.Right | AnchorStyles.Bottom;
        f.Show();
        Application.DoEvents();

        // 8-9 : Dock (dernier ajouté amarré d'abord).
        if (haut.Bounds != new Rectangle(0, 0, 300, 30)) return 8;
        if (gauche.Bounds != new Rectangle(0, 30, 50, 170) || reste.Bounds != new Rectangle(50, 30, 250, 170)) return 9;

        // 10 : Anchor droite-bas suit l'agrandissement.
        f.ClientSize = new Size(400, 260);
        Application.DoEvents();
        if (bouton.Left != 300 || bouton.Top != 210 || reste.Width != 350) return 10;

        // 11-12 : contrôle natif sous-classé, CreateParams modifiés.
        if (SendMessageW(bouton.Handle, 0x0400 + 5, IntPtr.Zero, IntPtr.Zero) != new IntPtr(42) || bouton.Vus != 1) return 11;
        if ((GetWindowLong(bouton.Handle) & 0x0100) == 0) return 12;

        // 13-14 : souris et clavier sur notre contrôle.
        SendMessageW(reste.Handle, 0x0201, new IntPtr(1), new IntPtr((7 << 16) | 5));
        SendMessageW(reste.Handle, 0x0202, IntPtr.Zero, new IntPtr((7 << 16) | 5));
        if (reste.Bas != 1 || reste.X != 5 || reste.Y != 7) return 13;
        SendMessageW(reste.Handle, 0x0100, new IntPtr((int)Keys.F5), IntPtr.Zero);
        if (reste.Touche != Keys.F5) return 14;

        // 15 : Paint par Invalidate + Update.
        int avant = reste.Peintures;
        reste.Invalidate();
        reste.Update();
        if (reste.Peintures <= avant) return 15;

        // 16-17 : Invoke depuis un autre fil, BeginInvoke avec arguments.
        uint filUi = GetCurrentThreadId(), filAppel = 0;
        bool requis = false, fini = false;
        ThreadPool.QueueUserWorkItem(delegate
        {
            requis = f.InvokeRequired;
            f.Invoke(new MethodInvoker(delegate { filAppel = GetCurrentThreadId(); }));
            fini = true;
        });
        for (int i = 0; i < 400 && !fini; i++) { Application.DoEvents(); Sleep(5); }
        if (!requis || filAppel != filUi) return 16;
        int somme = 0;
        IAsyncResult ar = f.BeginInvoke(new Action<int, int>(delegate (int a, int b2) { somme = a + b2; }), 2, 3);
        f.EndInvoke(ar);
        if (somme != 5) return 17;

        // 18 : Timer.
        int tops = 0;
        System.Windows.Forms.Timer minuteur = new System.Windows.Forms.Timer();
        minuteur.Interval = 10;
        minuteur.Tick += delegate { tops++; };
        minuteur.Start();
        for (int i = 0; i < 300 && tops < 2; i++) { Application.DoEvents(); Sleep(5); }
        minuteur.Stop();
        if (tops < 2) return 18;

        // 19 : boîte modale qui se ferme seule.
        Dialogue d = new Dialogue();
        if (d.ShowDialog(f) != DialogResult.OK || d.Visible) return 19;

        // 20-21 : formulaires ouverts et filtre de messages.
        bool trouve = false;
        foreach (Form o in Application.OpenForms) if (o == f) trouve = true;
        if (!trouve) return 20;
        Filtre filtre = new Filtre();
        Application.AddMessageFilter(filtre);
        PostMessageW(f.Handle, 0x0400 + 9, IntPtr.Zero, IntPtr.Zero);
        Application.DoEvents();
        Application.RemoveMessageFilter(filtre);
        if (filtre.Vus != 1) return 21;

        f.Close();
        Application.DoEvents();
        return 200;
    }

    [DllImport("kernel32.dll")]
    static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")]
    static extern void Sleep(int ms);
    [DllImport("user32.dll")]
    static extern int GetWindowLongW(IntPtr hwnd, int index);
    static int GetWindowLong(IntPtr h) { return GetWindowLongW(h, -16); }
}
