// Témoin des contrôles de listes de Windows Forms (#733, lot 4) :
// ListView sur SysListView32, TreeView sur SysTreeView32, TabControl sur
// SysTabControl32 et RichTextBox sur RICHEDIT50W.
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
        Form f = new Form();
        f.ClientSize = new Size(600, 400);

        ListView lv = new ListView();
        lv.SetBounds(5, 5, 280, 150);
        lv.View = View.Details;
        lv.FullRowSelect = true;
        lv.CheckBoxes = true;
        lv.Columns.Add("Titre", 120);
        lv.Columns.Add("Nom", 100, HorizontalAlignment.Right);
        ListViewItem i1 = new ListViewItem(new string[] { "Banque", "moi" });
        i1.Tag = 42;
        lv.Items.Add(i1);
        lv.Items.Add("Courriel").SubItems.Add("toi");
        int selections = 0, coches = 0;
        lv.SelectedIndexChanged += delegate { selections++; };
        lv.ItemChecked += delegate { coches++; };

        TreeView tv = new TreeView();
        tv.SetBounds(300, 5, 280, 150);
        TreeNode racine = tv.Nodes.Add("Racine");
        TreeNode enfant = racine.Nodes.Add("cle", "Enfant");
        racine.Nodes.Add("Autre");
        int apresChoix = 0;
        tv.AfterSelect += delegate { apresChoix++; };

        TabControl tc = new TabControl();
        tc.SetBounds(5, 160, 280, 120);
        TabPage p1 = new TabPage("Général"), p2 = new TabPage("Avancé");
        tc.TabPages.Add(p1);
        tc.TabPages.Add(p2);
        Button dansP2 = new Button();
        dansP2.Text = "OK";
        p2.Controls.Add(dansP2);
        int onglets = 0;
        tc.SelectedIndexChanged += delegate { onglets++; };

        RichTextBox rt = new RichTextBox();
        rt.SetBounds(300, 160, 280, 120);

        f.Controls.AddRange(new Control[] { lv, tv, tc, rt });
        f.Show();
        Application.DoEvents();

        // 1-8 : ListView.
        if (lv.Items.Count != 2 || lv.Columns.Count != 2 || lv.Items[1].SubItems[1].Text != "toi") return 1;
        if (SendMessageW(lv.Handle, 0x1004, IntPtr.Zero, IntPtr.Zero).ToInt64() != 2) return 2; // LVM_GETITEMCOUNT
        if (lv.Columns[0].Width != 120 || lv.Columns[1].TextAlign != HorizontalAlignment.Right) return 3;
        lv.Items[1].Selected = true;
        Application.DoEvents();
        if (lv.SelectedItems.Count != 1 || lv.SelectedItems[0] != lv.Items[1] || lv.SelectedIndices[0] != 1 || selections == 0) return 4;
        i1.Checked = true;
        Application.DoEvents();
        if (!i1.Checked || lv.CheckedItems.Count != 1 || coches != 1) return 5;
        i1.Text = "Banque 2";
        if (i1.Text != "Banque 2" || (int)lv.Items[0].Tag != 42 || lv.FindItemWithText("Cour") != lv.Items[1]) return 6;
        lv.Items.RemoveAt(0);
        if (lv.Items.Count != 1 || i1.ListView != null || SendMessageW(lv.Handle, 0x1004, IntPtr.Zero, IntPtr.Zero).ToInt64() != 1) return 7;
        lv.Items.Insert(0, i1);
        lv.Sorting = SortOrder.Descending;
        if (lv.Items[0].Text != "Courriel" || lv.Items[1] != i1 || !i1.Checked) return 8;

        // 9-13 : TreeView.
        if (tv.Nodes.Count != 1 || racine.Nodes.Count != 2 || enfant.Parent != racine || enfant.Level != 1) return 9;
        if (enfant.FullPath != "Racine\\Enfant" || racine.Nodes["cle"] != enfant || tv.GetNodeCount(true) != 3) return 10;
        if (SendMessageW(tv.Handle, 0x1105, IntPtr.Zero, IntPtr.Zero).ToInt64() != 3) return 11; // TVM_GETCOUNT
        racine.Expand();
        tv.SelectedNode = enfant;
        Application.DoEvents();
        if (!racine.IsExpanded || tv.SelectedNode != enfant || apresChoix == 0) return 12;
        enfant.Remove();
        if (racine.Nodes.Count != 1 || enfant.TreeView != null || SendMessageW(tv.Handle, 0x1105, IntPtr.Zero, IntPtr.Zero).ToInt64() != 2) return 13;

        // 14-16 : TabControl.
        if (tc.TabCount != 2 || tc.SelectedIndex != 0 || tc.SelectedTab != p1 || !p1.Visible || p2.Visible) return 14;
        tc.SelectedIndex = 1;
        Application.DoEvents();
        if (tc.SelectedTab != p2 || !p2.Visible || p1.Visible || onglets != 1 || dansP2.Parent != p2) return 15;
        if (p2.Bounds.Width <= 0 || p2.Bounds.Width >= tc.Width + 1 || tc.GetTabRect(0).Width <= 0) return 16;

        // 17-20 : RichTextBox.
        rt.Text = "Bonjour le monde";
        if (rt.Text != "Bonjour le monde") return 17;
        if (rt.Find("le") != 8 || rt.SelectionStart != 8 || rt.SelectionLength != 2) return 18;
        string rtf = rt.Rtf;
        if (!rtf.StartsWith("{\\rtf")) return 19;
        rt.Rtf = "{\\rtf1\\ansi Salut \\b gras\\b0 !}";
        if (!rt.Text.StartsWith("Salut")) return 20;

        f.Close();
        return 200;
    }
}
