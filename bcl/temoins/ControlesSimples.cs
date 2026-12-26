// Témoin des contrôles simples de Windows Forms (#733, lot 3) et de
// System.Decimal : TextBox, CheckBox, RadioButton, ComboBox, ListBox,
// NumericUpDown, TrackBar, SplitContainer, ImageList, Screen, TextRenderer.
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

    static int Main()
    {
        // 1-6 : Decimal.
        decimal a = 1.5m, b = 2.25m;
        if (a + b != 3.75m || (a + b).ToString(System.Globalization.CultureInfo.InvariantCulture) != "3.75") return 1;
        if (a * b != 3.375m || b - a != 0.75m) return 2;
        if (10m / 4m != 2.5m || (1m / 3m).ToString(System.Globalization.CultureInfo.InvariantCulture) != "0.3333333333333333333333333333") return 3;
        if ((int)7.9m != 7 || (long)(-7.9m) != -7 || decimal.Round(2.5m) != 2m || decimal.Round(2.345m, 2) != 2.34m) return 4;
        decimal p;
        if (!decimal.TryParse("123.456", System.Globalization.NumberStyles.Number, System.Globalization.CultureInfo.InvariantCulture, out p) || p != 123.456m) return 5;
        if (decimal.Zero != 0m || 5m <= 4.99m || (double)0.25m != 0.25 || new decimal(0.1) != 0.1m) return 6;

        Form f = new Form();
        f.ClientSize = new Size(400, 300);

        TextBox t = new TextBox();
        t.SetBounds(5, 5, 150, 20);
        int changements = 0;
        t.TextChanged += delegate { changements++; };
        CheckBox c = new CheckBox(); c.Text = "Option"; c.SetBounds(5, 30, 100, 20);
        int coche = 0;
        c.CheckedChanged += delegate { coche++; };
        RadioButton r1 = new RadioButton(), r2 = new RadioButton();
        r1.SetBounds(5, 55, 80, 20); r2.SetBounds(90, 55, 80, 20);
        ComboBox cb = new ComboBox(); cb.SetBounds(5, 80, 150, 21); cb.DropDownStyle = ComboBoxStyle.DropDownList;
        cb.Items.AddRange(new object[] { "un", "deux", "trois" });
        int selection = 0;
        cb.SelectedIndexChanged += delegate { selection++; };
        ListBox lb = new ListBox(); lb.SetBounds(200, 5, 150, 80);
        lb.Items.Add("alpha"); lb.Items.Add("bêta");
        NumericUpDown n = new NumericUpDown(); n.SetBounds(5, 110, 80, 20); n.Maximum = 10;
        int valeurs = 0;
        n.ValueChanged += delegate { valeurs++; };
        TrackBar tb = new TrackBar(); tb.SetBounds(200, 100, 150, 45); tb.Maximum = 20;
        SplitContainer sc = new SplitContainer(); sc.SetBounds(0, 150, 400, 150); sc.SplitterDistance = 100;
        f.Controls.AddRange(new Control[] { t, c, r1, r2, cb, lb, n, tb, sc });
        f.Show();
        Application.DoEvents();

        // 7-9 : TextBox sur EDIT.
        t.Text = "bonjour";
        if (t.Text != "bonjour" || changements != 1) return 7;
        t.Select(1, 3);
        if (t.SelectionStart != 1 || t.SelectionLength != 3 || t.SelectedText != "onj") return 8;
        t.AppendText(" !");
        if (t.Text != "bonjour !" || t.TextLength != 9) return 9;

        // 10-11 : CheckBox, clic natif (BM_CLICK) puis par code.
        SendMessageW(c.Handle, 0x00F5, IntPtr.Zero, IntPtr.Zero);
        Application.DoEvents();
        if (!c.Checked || coche != 1) return 10;
        c.Checked = false;
        if (c.Checked || coche != 2 || c.CheckState != CheckState.Unchecked) return 11;

        // 12 : boutons radio exclusifs.
        r1.Checked = true;
        r2.Checked = true;
        if (r1.Checked || !r2.Checked) return 12;

        // 13-14 : ComboBox.
        cb.SelectedIndex = 1;
        if (cb.SelectedItem as string != "deux" || cb.Text != "deux" || selection != 1) return 13;
        if (cb.FindStringExact("TROIS") != 2 || cb.Items.Count != 3) return 14;

        // 15 : ListBox.
        lb.SelectedIndex = 1;
        if (lb.SelectedItem as string != "bêta" || lb.Items.IndexOf("alpha") != 0) return 15;

        // 16-17 : NumericUpDown.
        n.Value = 3;
        n.UpButton();
        if (n.Value != 4 || valeurs != 2 || n.Text != "4") return 16;
        bool refuse = false;
        try { n.Value = 11; } catch (ArgumentOutOfRangeException) { refuse = true; }
        if (!refuse) return 17;

        // 18 : TrackBar.
        tb.Value = 15;
        if (tb.Value != 15) return 18;

        // 19 : SplitContainer.
        if (sc.Panel1.Width != 100 || sc.Panel2.Left != 104 || sc.Panel2.Width != 296) return 19;

        // 20 : ImageList.
        ImageList il = new ImageList();
        il.Images.Add(new Bitmap(16, 16));
        if (il.Images.Count != 1 || il.Handle == IntPtr.Zero) return 20;

        // 21-22 : Screen et TextRenderer.
        Screen s = Screen.PrimaryScreen;
        if (s.Bounds.Width <= 0 || s.WorkingArea.Height <= 0) return 21;
        Size m = TextRenderer.MeasureText("Winlux", f.Font);
        if (m.Width <= 0 || m.Height <= 0) return 22;

        f.Close();
        Application.DoEvents();
        return 200;
    }
}
