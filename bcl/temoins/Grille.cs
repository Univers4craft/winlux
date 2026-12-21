// Témoin de DataGridView (#733) : grille sur notre liste native
// SysListView32, cellules texte, à cocher et liste déroulante, édition en
// place par un TextBox ou un ComboBox posé sur la cellule.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Drawing;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")]
    static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);

    // LVM_GETITEMTEXTW : texte affiché par la liste native.
    static string TexteNatif(IntPtr lv, int ligne, int col)
    {
        IntPtr tampon = Marshal.AllocHGlobal(512);
        IntPtr it = Marshal.AllocHGlobal(88);
        try
        {
            for (int i = 0; i < 88; i += 4) Marshal.WriteInt32(it, i, 0);
            Marshal.WriteInt32(it, 0, 1);       // mask LVIF_TEXT
            Marshal.WriteInt32(it, 8, col);     // iSubItem
            Marshal.WriteIntPtr(it, 24, tampon);// pszText
            Marshal.WriteInt32(it, 32, 256);    // cchTextMax
            int n = (int)SendMessageW(lv, 0x1073, new IntPtr(ligne), it).ToInt64();
            return Marshal.PtrToStringUni(tampon, n);
        }
        finally { Marshal.FreeHGlobal(it); Marshal.FreeHGlobal(tampon); }
    }

    static int Main()
    {
        CultureInfo.DefaultThreadCurrentCulture = CultureInfo.InvariantCulture;
        Form f = new Form();
        f.ClientSize = new Size(500, 300);
        DataGridView g = new DataGridView();
        g.SetBounds(5, 5, 480, 250);
        g.AllowUserToAddRows = false;
        g.RowHeadersVisible = false;
        g.EditMode = DataGridViewEditMode.EditOnEnter;
        g.Columns.Add("nom", "Nom");
        DataGridViewTextBoxColumn age = new DataGridViewTextBoxColumn();
        age.Name = "age"; age.HeaderText = "Âge"; age.ValueType = typeof(int); age.Width = 60;
        g.Columns.Add(age);
        g.Columns.Add(new DataGridViewCheckBoxColumn());
        DataGridViewComboBoxColumn choix = new DataGridViewComboBoxColumn();
        choix.Items.Add("rouge"); choix.Items.Add("vert"); choix.Items.Add("bleu");
        g.Columns.Add(choix);
        int changes = 0, finEdition = 0;
        g.CellValueChanged += delegate { changes++; };
        g.CellEndEdit += delegate { finEdition++; };
        f.Controls.Add(g);
        f.Show();
        Application.DoEvents();

        // 1-4 : colonnes et lignes.
        if (g.Columns.Count != 4 || g.Columns["age"] != age || age.Index != 1 || g.Columns[0].HeaderText != "Nom") return 1;
        int i0 = g.Rows.Add("Alice", 31, true, "vert");
        int i1 = g.Rows.Add();
        g.Rows[i1].Cells[0].Value = "Bob";
        g.Rows[i1].Cells["age"].Value = 7;
        if (i0 != 0 || i1 != 1 || g.RowCount != 2 || g[0, 1].Value as string != "Bob" || (int)g[1, 0].Value != 31) return 2;
        if (!(g.Rows[0].Cells[2] is DataGridViewCheckBoxCell) || !(g.Rows[1].Cells[3] is DataGridViewComboBoxCell)) return 3;
        IntPtr lv = g.Controls[0].Handle;
        if (SendMessageW(lv, 0x1004, IntPtr.Zero, IntPtr.Zero).ToInt64() != 2) return 4; // LVM_GETITEMCOUNT

        // 5-6 : texte affiché par la liste native, et sa mise à jour.
        if (TexteNatif(lv, 0, 0) != "Alice" || TexteNatif(lv, 1, 1) != "7" || TexteNatif(lv, 0, 3) != "vert") return 5;
        g[0, 0].Value = "Alicia";
        g.Columns[1].DefaultCellStyle.Format = "D3";
        g.InvalidateColumn(1);
        if (TexteNatif(lv, 0, 0) != "Alicia" || TexteNatif(lv, 1, 1) != "007" || changes < 3) return 6;

        // 7-8 : édition d'une cellule texte typée.
        g.CurrentCell = g[1, 1];
        if (!g.BeginEdit(true) || !(g.EditingControl is TextBox) || !g.IsCurrentCellInEditMode) return 7;
        g.EditingControl.Text = "42";
        g.EndEdit();
        if (!(g[1, 1].Value is int) || (int)g[1, 1].Value != 42 || g.EditingControl != null || finEdition != 1) return 8;

        // 9 : cellule en lecture seule : pas d'édition.
        g[0, 1].ReadOnly = true;
        g.CurrentCell = g[0, 1];
        if (g.BeginEdit(true)) return 9;

        // 10 : liste déroulante posée sur la cellule.
        g.CurrentCell = g[3, 1];
        if (!g.BeginEdit(true)) return 10;
        ComboBox cb = g.EditingControl as ComboBox;
        if (cb == null || cb.Items.Count != 3 || cb.Parent != g.Controls[0]) return 10;
        cb.SelectedIndex = 2;
        g.EndEdit();
        if (g[3, 1].Value as string != "bleu" || TexteNatif(lv, 1, 3) != "bleu") return 10;

        // 11 : case à cocher basculée par un clic sur la cellule.
        Rectangle r = g.GetCellDisplayRectangle(2, 0, false);
        if (r.Width <= 0 || r.Height <= 0) return 11;
        IntPtr pos = new IntPtr(((r.Top + r.Height / 2) << 16) | (r.Left + r.Width / 2));
        SendMessageW(lv, 0x0201, new IntPtr(1), pos); // WM_LBUTTONDOWN
        SendMessageW(lv, 0x0202, IntPtr.Zero, pos);   // WM_LBUTTONUP
        Application.DoEvents();
        if (!(g[2, 0].Value is bool) || (bool)g[2, 0].Value) return 11;

        // 12-13 : suppression, tri et vidage.
        g.Rows.Add("Chloé", 18, false, "rouge");
        g.Sort(g.Columns[1], System.ComponentModel.ListSortDirection.Ascending);
        if ((string)g[0, 0].Value != "Chloé" || (string)g[0, 2].Value != "Bob" || TexteNatif(lv, 0, 0) != "Chloé") return 12;
        g.Rows.RemoveAt(0);
        if (g.RowCount != 2 || g.Rows[0].Index != 0 || SendMessageW(lv, 0x1004, IntPtr.Zero, IntPtr.Zero).ToInt64() != 2) return 13;
        g.Rows.Clear();
        if (g.RowCount != 0 || SendMessageW(lv, 0x1004, IntPtr.Zero, IntPtr.Zero).ToInt64() != 0) return 13;

        f.Close();
        return 200;
    }
}
