// System.Windows.Forms de la mscorlib Winlux, lot 4 (#733) : ListView,
// TreeView, TabControl et RichTextBox sur les contrôles de notre comctl32
// et de notre RichEdit (SysListView32, SysTreeView32, SysTabControl32,
// RICHEDIT50W). Le modèle (éléments, nœuds, onglets) vit ici, la fenêtre
// native l'affiche. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « ListView », « ListViewItem », « ColumnHeader », « ListViewGroup »,
// « TreeView », « TreeNode », « TabControl », « TabPage », « RichTextBox »
// et leurs arguments d'événements) et celle de l'API Win32 (messages LVM_*,
// TVM_*, TCM_*, EM_* de RichEdit, structures LVITEMW, LVCOLUMNW,
// NMLISTVIEW, LVHITTESTINFO, TVINSERTSTRUCTW, TVITEMW, NMTREEVIEWW,
// TVHITTESTINFO, TCITEMW, CHARFORMAT2W, PARAFORMAT, EDITSTREAM, ENLINK,
// FINDTEXTEXW). Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Windows.Forms
{
    public enum View { LargeIcon = 0, Details = 1, SmallIcon = 2, List = 3, Tile = 4 }
    public enum ItemActivation { Standard = 0, OneClick = 1, TwoClick = 2 }
    public enum ColumnHeaderStyle { None = 0, Nonclickable = 1, Clickable = 2 }
    public enum SortOrder { None = 0, Ascending = 1, Descending = 2 }
    public enum ColumnHeaderAutoResizeStyle { None = 0, HeaderSize = 1, ColumnContent = 2 }
    public enum ListViewAlignment { Default = 0, Left = 1, Top = 2, SnapToGrid = 5 }
    public enum ListViewHitTestLocations { None = 1, Image = 2, Label = 4, BelowClientArea = 16, RightOfClientArea = 32, LeftOfClientArea = 64, AboveClientArea = 256, StateImage = 512 }
    public enum TreeViewAction { Unknown = 0, ByKeyboard = 1, ByMouse = 2, Collapse = 3, Expand = 4 }
    [Flags]
    public enum TreeViewHitTestLocations { None = 1, Image = 2, Label = 4, Indent = 8, PlusMinus = 16, RightOfLabel = 32, StateImage = 64, AboveClientArea = 256, BelowClientArea = 512, RightOfClientArea = 1024, LeftOfClientArea = 2048 }
    public enum TabAlignment { Top = 0, Bottom = 1, Left = 2, Right = 3 }
    public enum TabAppearance { Normal = 0, Buttons = 1, FlatButtons = 2 }
    public enum TabSizeMode { Normal = 0, FillToRight = 1, Fixed = 2 }
    public enum TabDrawMode { Normal = 0, OwnerDrawFixed = 1 }
    public enum TabControlAction { Selecting = 0, Selected = 1, Deselecting = 2, Deselected = 3 }
    [Flags]
    public enum RichTextBoxFinds { None = 0, WholeWord = 2, MatchCase = 4, NoHighlight = 8, Reverse = 16 }
    public enum RichTextBoxScrollBars { None = 0, Horizontal = 1, Vertical = 2, Both = 3, ForcedHorizontal = 17, ForcedVertical = 18, ForcedBoth = 19 }
    public enum RichTextBoxStreamType { RichText = 0, PlainText = 1, RichNoOleObjs = 2, TextTextOleObjs = 3, UnicodePlainText = 4 }
    public enum RichTextBoxSelectionTypes { Empty = 0, Text = 1, Object = 2, MultiChar = 4, MultiObject = 8 }

    // ── Arguments d'événements ──

    public class ColumnClickEventArgs : EventArgs
    {
        private readonly int _c;
        public ColumnClickEventArgs(int column) { _c = column; }
        public int Column { get { return _c; } }
    }
    public delegate void ColumnClickEventHandler(object sender, ColumnClickEventArgs e);

    public class ColumnWidthChangedEventArgs : EventArgs
    {
        private readonly int _c;
        public ColumnWidthChangedEventArgs(int columnIndex) { _c = columnIndex; }
        public int ColumnIndex { get { return _c; } }
    }
    public delegate void ColumnWidthChangedEventHandler(object sender, ColumnWidthChangedEventArgs e);

    public class LabelEditEventArgs : EventArgs
    {
        private readonly int _i;
        private readonly string _l;
        public LabelEditEventArgs(int item) { _i = item; }
        public LabelEditEventArgs(int item, string label) { _i = item; _l = label; }
        public int Item { get { return _i; } }
        public string Label { get { return _l; } }
        public bool CancelEdit { get; set; }
    }
    public delegate void LabelEditEventHandler(object sender, LabelEditEventArgs e);

    public class ItemCheckedEventArgs : EventArgs
    {
        private readonly ListViewItem _i;
        public ItemCheckedEventArgs(ListViewItem item) { _i = item; }
        public ListViewItem Item { get { return _i; } }
    }
    public delegate void ItemCheckedEventHandler(object sender, ItemCheckedEventArgs e);

    public class ItemCheckEventArgs : EventArgs
    {
        private readonly int _i;
        private readonly CheckState _avant;
        public ItemCheckEventArgs(int index, CheckState newCheckValue, CheckState currentValue) { _i = index; NewValue = newCheckValue; _avant = currentValue; }
        public int Index { get { return _i; } }
        public CheckState CurrentValue { get { return _avant; } }
        public CheckState NewValue { get; set; }
    }
    public delegate void ItemCheckEventHandler(object sender, ItemCheckEventArgs e);

    public class ItemDragEventArgs : EventArgs
    {
        private readonly MouseButtons _b;
        private readonly object _i;
        public ItemDragEventArgs(MouseButtons button) { _b = button; }
        public ItemDragEventArgs(MouseButtons button, object item) { _b = button; _i = item; }
        public MouseButtons Button { get { return _b; } }
        public object Item { get { return _i; } }
    }
    public delegate void ItemDragEventHandler(object sender, ItemDragEventArgs e);

    public class ListViewItemSelectionChangedEventArgs : EventArgs
    {
        private readonly ListViewItem _item;
        private readonly int _index;
        private readonly bool _choisi;
        public ListViewItemSelectionChangedEventArgs(ListViewItem item, int itemIndex, bool isSelected) { _item = item; _index = itemIndex; _choisi = isSelected; }
        public ListViewItem Item { get { return _item; } }
        public int ItemIndex { get { return _index; } }
        public bool IsSelected { get { return _choisi; } }
    }
    public delegate void ListViewItemSelectionChangedEventHandler(object sender, ListViewItemSelectionChangedEventArgs e);

    public class TreeViewEventArgs : EventArgs
    {
        private readonly TreeNode _n;
        private readonly TreeViewAction _a;
        public TreeViewEventArgs(TreeNode node) { _n = node; }
        public TreeViewEventArgs(TreeNode node, TreeViewAction action) { _n = node; _a = action; }
        public TreeNode Node { get { return _n; } }
        public TreeViewAction Action { get { return _a; } }
    }
    public delegate void TreeViewEventHandler(object sender, TreeViewEventArgs e);

    public class TreeViewCancelEventArgs : CancelEventArgs
    {
        private readonly TreeNode _n;
        private readonly TreeViewAction _a;
        public TreeViewCancelEventArgs(TreeNode node, bool cancel, TreeViewAction action) : base(cancel) { _n = node; _a = action; }
        public TreeNode Node { get { return _n; } }
        public TreeViewAction Action { get { return _a; } }
    }
    public delegate void TreeViewCancelEventHandler(object sender, TreeViewCancelEventArgs e);

    public class TreeNodeMouseClickEventArgs : MouseEventArgs
    {
        private readonly TreeNode _n;
        public TreeNodeMouseClickEventArgs(TreeNode node, MouseButtons button, int clicks, int x, int y) : base(button, clicks, x, y, 0) { _n = node; }
        public TreeNode Node { get { return _n; } }
    }
    public delegate void TreeNodeMouseClickEventHandler(object sender, TreeNodeMouseClickEventArgs e);

    public class NodeLabelEditEventArgs : EventArgs
    {
        private readonly TreeNode _n;
        private readonly string _l;
        public NodeLabelEditEventArgs(TreeNode node) { _n = node; }
        public NodeLabelEditEventArgs(TreeNode node, string label) { _n = node; _l = label; }
        public TreeNode Node { get { return _n; } }
        public string Label { get { return _l; } }
        public bool CancelEdit { get; set; }
    }
    public delegate void NodeLabelEditEventHandler(object sender, NodeLabelEditEventArgs e);

    public class TabControlEventArgs : EventArgs
    {
        private readonly TabPage _p;
        private readonly int _i;
        private readonly TabControlAction _a;
        public TabControlEventArgs(TabPage tabPage, int tabPageIndex, TabControlAction action) { _p = tabPage; _i = tabPageIndex; _a = action; }
        public TabPage TabPage { get { return _p; } }
        public int TabPageIndex { get { return _i; } }
        public TabControlAction Action { get { return _a; } }
    }
    public delegate void TabControlEventHandler(object sender, TabControlEventArgs e);

    public class TabControlCancelEventArgs : CancelEventArgs
    {
        private readonly TabPage _p;
        private readonly int _i;
        private readonly TabControlAction _a;
        public TabControlCancelEventArgs(TabPage tabPage, int tabPageIndex, bool cancel, TabControlAction action) : base(cancel) { _p = tabPage; _i = tabPageIndex; _a = action; }
        public TabPage TabPage { get { return _p; } }
        public int TabPageIndex { get { return _i; } }
        public TabControlAction Action { get { return _a; } }
    }
    public delegate void TabControlCancelEventHandler(object sender, TabControlCancelEventArgs e);

    public class ContentsResizedEventArgs : EventArgs
    {
        private readonly Rectangle _r;
        public ContentsResizedEventArgs(Rectangle newRectangle) { _r = newRectangle; }
        public Rectangle NewRectangle { get { return _r; } }
    }
    public delegate void ContentsResizedEventHandler(object sender, ContentsResizedEventArgs e);

    // Mémoire native de courte durée : une chaîne UTF-16 et des structures.
    internal static class Tampon
    {
        public static IntPtr Zero(int taille)
        {
            IntPtr p = Marshal.AllocHGlobal(taille);
            for (int i = 0; i + 8 <= taille; i += 8) Marshal.WriteInt64(p, i, 0);
            for (int i = taille & ~7; i < taille; i++) Marshal.WriteByte(p, i, 0);
            return p;
        }
    }

    // ── ListView ──

    public class ColumnHeader : Component, ICloneable
    {
        internal ListView _liste;
        private string _texte = "ColumnHeader", _nom = "";
        private int _largeur = 60, _ordre = -1, _image = -1;
        private HorizontalAlignment _alignement;

        public ColumnHeader() { }
        public ColumnHeader(int imageIndex) { _image = imageIndex; }
        public ColumnHeader(string imageKey) { ImageKey = imageKey; }

        public ListView ListView { get { return _liste; } }
        public int Index { get { return _liste != null ? _liste.Columns.IndexOf(this) : -1; } }
        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        internal int LargeurPropre { get { return _largeur; } }
        public object Tag { get; set; }
        public string ImageKey { get; set; }
        public int ImageIndex { get { return _image; } set { _image = value; } }

        public string Text
        {
            get { return _texte; }
            set { _texte = value ?? ""; if (_liste != null) _liste.PousserColonne(this); }
        }

        public int Width
        {
            get
            {
                if (_liste != null && _liste.IsHandleCreated && Index >= 0)
                    _largeur = (int)Natif.Envoyer(_liste.Handle, 0x101D, Index, 0).ToInt64(); // LVM_GETCOLUMNWIDTH
                return _largeur;
            }
            set
            {
                _largeur = value;
                if (_liste != null && _liste.IsHandleCreated && Index >= 0) Natif.Envoyer(_liste.Handle, 0x101E, Index, value); // LVM_SETCOLUMNWIDTH
            }
        }

        public HorizontalAlignment TextAlign
        {
            get { return _alignement; }
            set { _alignement = value; if (_liste != null) _liste.PousserColonne(this); }
        }

        public int DisplayIndex
        {
            get { return _ordre < 0 ? Index : _ordre; }
            set { _ordre = value; if (_liste != null) _liste.PousserColonne(this); }
        }

        public void AutoResize(ColumnHeaderAutoResizeStyle headerAutoResize)
        {
            if (headerAutoResize == ColumnHeaderAutoResizeStyle.None) return;
            Width = headerAutoResize == ColumnHeaderAutoResizeStyle.HeaderSize ? -2 : -1; // LVSCW_AUTOSIZE_USEHEADER / LVSCW_AUTOSIZE
        }

        public object Clone() { ColumnHeader c = new ColumnHeader(); c._texte = _texte; c._largeur = _largeur; c._alignement = _alignement; c.Tag = Tag; return c; }
        public override string ToString() { return "ColumnHeader: Text: " + _texte; }
    }

    public class ListViewGroup
    {
        private string _entete;
        private HorizontalAlignment _alignement;
        internal ListView _liste;
        private readonly List<ListViewItem> _elements = new List<ListViewItem>();

        public ListViewGroup() : this("ListViewGroup") { }
        public ListViewGroup(string header) { _entete = header; }
        public ListViewGroup(string key, string headerText) { Name = key; _entete = headerText; }
        public ListViewGroup(string header, HorizontalAlignment headerAlignment) { _entete = header; _alignement = headerAlignment; }

        public string Header { get { return _entete; } set { _entete = value; } }
        public HorizontalAlignment HeaderAlignment { get { return _alignement; } set { _alignement = value; } }
        public string Name { get; set; }
        public object Tag { get; set; }
        public ListView ListView { get { return _liste; } }
        public ListViewItemCollectionGroupe Items { get { return new ListViewItemCollectionGroupe(this); } }
        internal List<ListViewItem> Elements { get { return _elements; } }

        public override string ToString() { return _entete; }

        // Learn : Items d'un groupe est une ListViewItemCollection ; ici une
        // vue qui range les éléments dans le groupe.
        public sealed class ListViewItemCollectionGroupe : IEnumerable
        {
            private readonly ListViewGroup _g;
            internal ListViewItemCollectionGroupe(ListViewGroup g) { _g = g; }
            public int Count { get { return _g._elements.Count; } }
            public ListViewItem this[int index] { get { return _g._elements[index]; } }
            public ListViewItem Add(ListViewItem value) { value.Group = _g; return value; }
            public void AddRange(ListViewItem[] items) { foreach (ListViewItem i in items) i.Group = _g; }
            public void Remove(ListViewItem item) { if (item.Group == _g) item.Group = null; }
            public void Clear() { foreach (ListViewItem i in _g._elements.ToArray()) i.Group = null; }
            public bool Contains(ListViewItem item) { return _g._elements.Contains(item); }
            public IEnumerator GetEnumerator() { return _g._elements.GetEnumerator(); }
        }
    }

    public class ListViewGroupCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly ListView _liste;
        private readonly List<ListViewGroup> _l = new List<ListViewGroup>();
        internal ListViewGroupCollection(ListView owner) { _liste = owner; }

        public ListViewGroup this[int index] { get { return _l[index]; } set { _l[index] = value; } }
        public ListViewGroup this[string key] { get { foreach (ListViewGroup g in _l) if (g.Name == key) return g; return null; } }
        object IList.this[int index] { get { return _l[index]; } set { _l[index] = (ListViewGroup)value; } }
        public int Count { get { return _l.Count; } }
        public bool IsReadOnly { get { return false; } }
        public bool IsFixedSize { get { return false; } }
        public int Add(ListViewGroup group) { group._liste = _liste; _l.Add(group); return _l.Count - 1; }
        public ListViewGroup Add(string key, string headerText) { ListViewGroup g = new ListViewGroup(key, headerText); Add(g); return g; }
        int IList.Add(object value) { return Add((ListViewGroup)value); }
        public void AddRange(ListViewGroup[] groups) { foreach (ListViewGroup g in groups) Add(g); }
        public void Clear() { foreach (ListViewGroup g in _l) g._liste = null; _l.Clear(); }
        public bool Contains(ListViewGroup value) { return _l.Contains(value); }
        public int IndexOf(ListViewGroup value) { return _l.IndexOf(value); }
        public void Insert(int index, ListViewGroup group) { group._liste = _liste; _l.Insert(index, group); }
        public void Remove(ListViewGroup group) { _l.Remove(group); group._liste = null; }
        public void RemoveAt(int index) { Remove(_l[index]); }
        public void CopyTo(Array array, int index) { for (int i = 0; i < _l.Count; i++) array.SetValue(_l[i], index + i); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
    }

    public class ListViewItem : ICloneable
    {
        public class ListViewSubItem
        {
            internal ListViewItem _proprietaire;
            private string _texte = "";
            private Color _texteCouleur = Color.Empty, _fond = Color.Empty;
            private Font _police;

            public ListViewSubItem() { }
            public ListViewSubItem(ListViewItem owner, string text) { _proprietaire = owner; _texte = text ?? ""; }
            public ListViewSubItem(ListViewItem owner, string text, Color foreColor, Color backColor, Font font) : this(owner, text) { _texteCouleur = foreColor; _fond = backColor; _police = font; }

            public string Text
            {
                get { return _texte; }
                set { _texte = value ?? ""; if (_proprietaire != null) _proprietaire.PousserTextes(); }
            }

            public string Name { get; set; }
            public object Tag { get; set; }
            public Color ForeColor { get { return _texteCouleur.IsEmpty && _proprietaire != null ? _proprietaire.ForeColor : _texteCouleur; } set { _texteCouleur = value; } }
            public Color BackColor { get { return _fond.IsEmpty && _proprietaire != null ? _proprietaire.BackColor : _fond; } set { _fond = value; } }
            public Font Font { get { return _police ?? (_proprietaire != null ? _proprietaire.Font : Control.DefaultFont); } set { _police = value; } }
            public Rectangle Bounds { get { return _proprietaire != null ? _proprietaire.Bounds : Rectangle.Empty; } }
            public void ResetStyle() { _texteCouleur = Color.Empty; _fond = Color.Empty; _police = null; }
            public override string ToString() { return "ListViewSubItem: {" + _texte + "}"; }
        }

        public class ListViewSubItemCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly ListViewItem _p;
            public ListViewSubItemCollection(ListViewItem owner) { _p = owner; }

            public ListViewSubItem this[int index] { get { return _p._sous[index]; } set { value._proprietaire = _p; _p._sous[index] = value; _p.PousserTextes(); } }
            public virtual ListViewSubItem this[string key] { get { foreach (ListViewSubItem s in _p._sous) if (s.Name == key) return s; return null; } }
            object IList.this[int index] { get { return _p._sous[index]; } set { this[index] = (ListViewSubItem)value; } }
            public int Count { get { return _p._sous.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public ListViewSubItem Add(ListViewSubItem item) { item._proprietaire = _p; _p._sous.Add(item); _p.PousserTextes(); return item; }
            public ListViewSubItem Add(string text) { return Add(new ListViewSubItem(_p, text)); }
            public ListViewSubItem Add(string text, Color foreColor, Color backColor, Font font) { return Add(new ListViewSubItem(_p, text, foreColor, backColor, font)); }
            int IList.Add(object item) { Add((ListViewSubItem)item); return _p._sous.Count - 1; }
            public void AddRange(string[] items) { foreach (string s in items) _p._sous.Add(new ListViewSubItem(_p, s)); _p.PousserTextes(); }
            public void AddRange(ListViewSubItem[] items) { foreach (ListViewSubItem s in items) { s._proprietaire = _p; _p._sous.Add(s); } _p.PousserTextes(); }
            public void Clear() { ListViewSubItem premier = _p._sous[0]; _p._sous.Clear(); premier.Text = ""; _p._sous.Add(premier); _p.PousserTextes(); }
            public bool Contains(ListViewSubItem item) { return _p._sous.Contains(item); }
            public bool ContainsKey(string key) { return this[key] != null; }
            public int IndexOf(ListViewSubItem subItem) { return _p._sous.IndexOf(subItem); }
            public void Insert(int index, ListViewSubItem item) { item._proprietaire = _p; _p._sous.Insert(index, item); _p.PousserTextes(); }
            public void Remove(ListViewSubItem item) { _p._sous.Remove(item); _p.PousserTextes(); }
            public void RemoveAt(int index) { _p._sous.RemoveAt(index); _p.PousserTextes(); }
            public void CopyTo(Array dest, int index) { for (int i = 0; i < _p._sous.Count; i++) dest.SetValue(_p._sous[i], index + i); }
            public IEnumerator GetEnumerator() { return _p._sous.GetEnumerator(); }
        }

        internal readonly List<ListViewSubItem> _sous = new List<ListViewSubItem>();
        internal ListView _liste;
        private ListViewGroup _groupe;
        private int _image = -1, _imageEtat = -1, _retrait;
        private string _cleImage = "", _nom = "", _bulle = "";
        private bool _coche, _choisi, _focus, _styleCommun = true;
        private Color _texteCouleur = Color.Empty, _fond = Color.Empty;
        private Font _police;
        private object _tag;

        public ListViewItem() { _sous.Add(new ListViewSubItem(this, "")); }
        public ListViewItem(string text) : this() { _sous[0].Text = text ?? ""; }
        public ListViewItem(string text, int imageIndex) : this(text) { _image = imageIndex; }
        public ListViewItem(string text, string imageKey) : this(text) { _cleImage = imageKey ?? ""; }
        public ListViewItem(string[] items) : this(items, -1) { }
        public ListViewItem(string[] items, int imageIndex)
        {
            if (items == null || items.Length == 0) _sous.Add(new ListViewSubItem(this, ""));
            else foreach (string s in items) _sous.Add(new ListViewSubItem(this, s));
            _image = imageIndex;
        }
        public ListViewItem(string[] items, string imageKey) : this(items, -1) { _cleImage = imageKey ?? ""; }
        public ListViewItem(ListViewGroup group) : this() { Group = group; }
        public ListViewItem(string text, ListViewGroup group) : this(text) { Group = group; }
        public ListViewItem(string[] items, ListViewGroup group) : this(items) { Group = group; }
        public ListViewItem(ListViewSubItem[] subItems, int imageIndex)
        {
            foreach (ListViewSubItem s in subItems) { s._proprietaire = this; _sous.Add(s); }
            if (_sous.Count == 0) _sous.Add(new ListViewSubItem(this, ""));
            _image = imageIndex;
        }
        public ListViewItem(string[] items, int imageIndex, Color foreColor, Color backColor, Font font) : this(items, imageIndex)
        {
            _texteCouleur = foreColor; _fond = backColor; _police = font;
        }

        public ListView ListView { get { return _liste; } }
        public int Index { get { return _liste != null ? _liste.Items.IndexOf(this) : -1; } }

        public string Text { get { return _sous[0].Text; } set { _sous[0].Text = value; } }
        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        public object Tag { get { return _tag; } set { _tag = value; } }
        public string ToolTipText { get { return _bulle; } set { _bulle = value ?? ""; } }
        public int IndentCount { get { return _retrait; } set { _retrait = value; } }
        public int StateImageIndex { get { return _imageEtat; } set { _imageEtat = value; } }

        public ListViewSubItemCollection SubItems { get { return new ListViewSubItemCollection(this); } }

        public int ImageIndex
        {
            get { return _image; }
            set { _image = value; _cleImage = ""; if (_liste != null) _liste.PousserElement(this, Index, false); }
        }

        public string ImageKey
        {
            get { return _cleImage; }
            set
            {
                _cleImage = value ?? "";
                if (_liste != null && _liste.SmallImageList != null) _image = _liste.SmallImageList.Images.IndexOfKey(_cleImage);
                if (_liste != null) _liste.PousserElement(this, Index, false);
            }
        }

        public ListViewGroup Group
        {
            get { return _groupe; }
            set
            {
                if (_groupe == value) return;
                if (_groupe != null) _groupe.Elements.Remove(this);
                _groupe = value;
                if (value != null) value.Elements.Add(this);
            }
        }

        public bool UseItemStyleForSubItems { get { return _styleCommun; } set { _styleCommun = value; } }
        public Color ForeColor { get { return _texteCouleur.IsEmpty ? (_liste != null ? _liste.ForeColor : SystemColors.WindowText) : _texteCouleur; } set { _texteCouleur = value; if (_liste != null) _liste.Invalidate(); } }
        public Color BackColor { get { return _fond.IsEmpty ? (_liste != null ? _liste.BackColor : SystemColors.Window) : _fond; } set { _fond = value; if (_liste != null) _liste.Invalidate(); } }
        public Font Font { get { return _police ?? (_liste != null ? _liste.Font : Control.DefaultFont); } set { _police = value; } }

        // L'état vit dans la fenêtre native une fois créée (LVM_GETITEMSTATE).
        private int Etat(int masque)
        {
            if (_liste == null || !_liste.IsHandleCreated || Index < 0) return -1;
            return (int)Natif.Envoyer(_liste.Handle, 0x102C, Index, masque).ToInt64();
        }

        public bool Checked
        {
            get { int e = Etat(0xF000); return e < 0 ? _coche : ((e >> 12) & 0xF) == 2; }
            set
            {
                if (Checked == value) return;
                _coche = value;
                if (_liste != null && _liste.IsHandleCreated && Index >= 0) _liste.PoserEtat(Index, (value ? 2 : 1) << 12, 0xF000);
                else if (_liste != null) _liste.SignalerCoche(this);
            }
        }

        public bool Selected
        {
            get { int e = Etat(2); return e < 0 ? _choisi : (e & 2) != 0; }
            set
            {
                _choisi = value;
                if (_liste != null && _liste.IsHandleCreated && Index >= 0) _liste.PoserEtat(Index, value ? 2 : 0, 2);
            }
        }

        public bool Focused
        {
            get { int e = Etat(1); return e < 0 ? _focus : (e & 1) != 0; }
            set
            {
                _focus = value;
                if (_liste != null && _liste.IsHandleCreated && Index >= 0) _liste.PoserEtat(Index, value ? 1 : 0, 1);
            }
        }

        internal bool CocheMemoire { get { return _coche; } set { _coche = value; } }
        internal bool ChoisiMemoire { get { return _choisi; } }

        public Rectangle Bounds { get { return GetBounds(ItemBoundsPortion.Entire); } }

        public Rectangle GetBounds(ItemBoundsPortion portion)
        {
            if (_liste == null || !_liste.IsHandleCreated || Index < 0) return Rectangle.Empty;
            IntPtr r = Tampon.Zero(16);
            try
            {
                Marshal.WriteInt32(r, 0, (int)portion);
                Natif.SendMessageW(_liste.Handle, 0x100E, new IntPtr(Index), r); // LVM_GETITEMRECT
                return Natif.LireRect(r, 0);
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        public Point Position
        {
            get { return Bounds.Location; }
            set { }
        }

        public void BeginEdit()
        {
            if (_liste == null || !_liste.LabelEdit) throw new InvalidOperationException("ListView must have LabelEdit set to true to begin editing an item.");
            if (_liste.IsHandleCreated) Natif.Envoyer(_liste.Handle, 0x1076, Index, 0); // LVM_EDITLABELW
        }

        public void EnsureVisible() { if (_liste != null) _liste.EnsureVisible(Index); }
        public virtual void Remove() { if (_liste != null) _liste.Items.Remove(this); }

        internal void PousserTextes() { if (_liste != null) _liste.PousserElement(this, Index, false); }

        public virtual object Clone()
        {
            ListViewItem c = new ListViewItem();
            c._sous.Clear();
            foreach (ListViewSubItem s in _sous) c._sous.Add(new ListViewSubItem(c, s.Text) { Tag = s.Tag, Name = s.Name });
            c._image = _image; c._cleImage = _cleImage; c._tag = _tag; c._coche = Checked; c._bulle = _bulle;
            c._texteCouleur = _texteCouleur; c._fond = _fond; c._police = _police; c._styleCommun = _styleCommun; c._nom = _nom;
            return c;
        }

        public override string ToString() { return "ListViewItem: {" + Text + "}"; }
    }

    public enum ItemBoundsPortion { Entire = 0, Icon = 1, Label = 2, ItemOnly = 3 }

    public class ListViewHitTestInfo
    {
        private readonly ListViewItem _item;
        private readonly ListViewItem.ListViewSubItem _sous;
        private readonly ListViewHitTestLocations _lieu;
        public ListViewHitTestInfo(ListViewItem hitItem, ListViewItem.ListViewSubItem hitSubItem, ListViewHitTestLocations hitLocation) { _item = hitItem; _sous = hitSubItem; _lieu = hitLocation; }
        public ListViewItem Item { get { return _item; } }
        public ListViewItem.ListViewSubItem SubItem { get { return _sous; } }
        public ListViewHitTestLocations Location { get { return _lieu; } }
    }

    public class ListView : Control
    {
        public class ListViewItemCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly ListView _p;
            public ListViewItemCollection(ListView owner) { _p = owner; }

            public virtual ListViewItem this[int index] { get { return _p._elements[index]; } set { RemoveAt(index); Insert(index, value); } }
            public virtual ListViewItem this[string key] { get { int i = IndexOfKey(key); return i >= 0 ? _p._elements[i] : null; } }
            object IList.this[int index] { get { return _p._elements[index]; } set { this[index] = (ListViewItem)value; } }
            public int Count { get { return _p._elements.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }

            public virtual ListViewItem Add(string text) { return Add(new ListViewItem(text)); }
            public virtual ListViewItem Add(string text, int imageIndex) { return Add(new ListViewItem(text, imageIndex)); }
            public virtual ListViewItem Add(string text, string imageKey) { return Add(new ListViewItem(text, imageKey)); }
            public virtual ListViewItem Add(string key, string text, int imageIndex) { ListViewItem i = new ListViewItem(text, imageIndex); i.Name = key; return Add(i); }
            public virtual ListViewItem Add(string key, string text, string imageKey) { ListViewItem i = new ListViewItem(text, imageKey); i.Name = key; return Add(i); }
            public virtual ListViewItem Add(ListViewItem value) { return Insert(_p._elements.Count, value); }
            int IList.Add(object item) { Add((ListViewItem)item); return _p._elements.Count - 1; }
            public void AddRange(ListViewItem[] items) { foreach (ListViewItem i in items) Add(i); }
            public void AddRange(ListViewItemCollection items) { foreach (ListViewItem i in items) Add(i); }

            public ListViewItem Insert(int index, ListViewItem item)
            {
                if (item == null) throw new ArgumentNullException("item");
                if (item._liste != null) throw new ArgumentException("Cannot add or insert the item '" + item.Text + "' in more than one place. You must first remove it from its current location or clone it.", "item");
                _p.InsererElement(index, item);
                return item;
            }

            public ListViewItem Insert(int index, string text) { return Insert(index, new ListViewItem(text)); }
            public ListViewItem Insert(int index, string text, int imageIndex) { return Insert(index, new ListViewItem(text, imageIndex)); }

            public virtual void Clear() { _p.ViderElements(); }
            public bool Contains(ListViewItem item) { return _p._elements.Contains(item); }
            public virtual bool ContainsKey(string key) { return IndexOfKey(key) >= 0; }
            public int IndexOf(ListViewItem item) { return _p._elements.IndexOf(item); }
            public virtual int IndexOfKey(string key)
            {
                if (string.IsNullOrEmpty(key)) return -1;
                for (int i = 0; i < _p._elements.Count; i++) if (string.Equals(_p._elements[i].Name, key, StringComparison.OrdinalIgnoreCase)) return i;
                return -1;
            }
            public virtual void Remove(ListViewItem item) { int i = _p._elements.IndexOf(item); if (i >= 0) RemoveAt(i); }
            public virtual void RemoveAt(int index) { _p.RetirerElement(index); }
            public virtual void RemoveByKey(string key) { int i = IndexOfKey(key); if (i >= 0) RemoveAt(i); }
            public void CopyTo(Array dest, int index) { for (int i = 0; i < _p._elements.Count; i++) dest.SetValue(_p._elements[i], index + i); }
            public ListViewItem[] Find(string key, bool searchAllSubItems)
            {
                List<ListViewItem> r = new List<ListViewItem>();
                foreach (ListViewItem i in _p._elements) if (string.Equals(i.Name, key, StringComparison.OrdinalIgnoreCase)) r.Add(i);
                return r.ToArray();
            }
            public IEnumerator GetEnumerator() { return new List<object>(_p._elements.ToArray()).GetEnumerator(); }
        }

        public class ColumnHeaderCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly ListView _p;
            public ColumnHeaderCollection(ListView owner) { _p = owner; }

            public virtual ColumnHeader this[int index] { get { return _p._colonnes[index]; } }
            public virtual ColumnHeader this[string key] { get { foreach (ColumnHeader c in _p._colonnes) if (string.Equals(c.Name, key, StringComparison.OrdinalIgnoreCase)) return c; return null; } }
            object IList.this[int index] { get { return _p._colonnes[index]; } set { throw new NotSupportedException(); } }
            public int Count { get { return _p._colonnes.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }

            public virtual ColumnHeader Add(string text, int width, HorizontalAlignment textAlign) { ColumnHeader c = new ColumnHeader(); c.Text = text; c.Width = width; c.TextAlign = textAlign; return Insert(_p._colonnes.Count, c); }
            public virtual int Add(ColumnHeader value) { Insert(_p._colonnes.Count, value); return _p._colonnes.Count - 1; }
            public virtual ColumnHeader Add(string text) { return Add(text, 60, HorizontalAlignment.Left); }
            public virtual ColumnHeader Add(string text, int width) { return Add(text, width, HorizontalAlignment.Left); }
            public virtual ColumnHeader Add(string key, string text) { ColumnHeader c = Add(text); c.Name = key; return c; }
            public virtual ColumnHeader Add(string key, string text, int width) { ColumnHeader c = Add(text, width); c.Name = key; return c; }
            public virtual ColumnHeader Add(string key, string text, int width, HorizontalAlignment textAlign, int imageIndex) { ColumnHeader c = Add(text, width, textAlign); c.Name = key; c.ImageIndex = imageIndex; return c; }
            int IList.Add(object value) { return Add((ColumnHeader)value); }
            public virtual void AddRange(ColumnHeader[] values) { foreach (ColumnHeader c in values) Add(c); }
            public ColumnHeader Insert(int index, ColumnHeader value) { _p.InsererColonne(index, value); return value; }
            public void Insert(int index, string text, int width, HorizontalAlignment textAlign) { ColumnHeader c = new ColumnHeader(); c.Text = text; c.Width = width; c.TextAlign = textAlign; Insert(index, c); }
            public virtual void Clear() { while (_p._colonnes.Count > 0) RemoveAt(_p._colonnes.Count - 1); }
            public bool Contains(ColumnHeader value) { return _p._colonnes.Contains(value); }
            public virtual bool ContainsKey(string key) { return this[key] != null; }
            public int IndexOf(ColumnHeader value) { return _p._colonnes.IndexOf(value); }
            public virtual int IndexOfKey(string key) { ColumnHeader c = this[key]; return c == null ? -1 : _p._colonnes.IndexOf(c); }
            public virtual void Remove(ColumnHeader column) { int i = _p._colonnes.IndexOf(column); if (i >= 0) RemoveAt(i); }
            public virtual void RemoveAt(int index) { _p.RetirerColonne(index); }
            public virtual void RemoveByKey(string key) { int i = IndexOfKey(key); if (i >= 0) RemoveAt(i); }
            public void CopyTo(Array dest, int index) { for (int i = 0; i < _p._colonnes.Count; i++) dest.SetValue(_p._colonnes[i], index + i); }
            public IEnumerator GetEnumerator() { return new List<object>(_p._colonnes.ToArray()).GetEnumerator(); }
        }

        public class SelectedListViewItemCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }
            void System.Collections.IList.RemoveAt(int index) { throw new NotSupportedException(); }

            private readonly ListView _p;
            public SelectedListViewItemCollection(ListView owner) { _p = owner; }
            private List<ListViewItem> Liste { get { List<ListViewItem> l = new List<ListViewItem>(); foreach (int i in _p.IndicesChoisis()) l.Add(_p._elements[i]); return l; } }
            public ListViewItem this[int index] { get { return Liste[index]; } }
            public virtual ListViewItem this[string key] { get { foreach (ListViewItem i in Liste) if (string.Equals(i.Name, key, StringComparison.OrdinalIgnoreCase)) return i; return null; } }
            object IList.this[int index] { get { return Liste[index]; } set { throw new NotSupportedException(); } }
            public int Count { get { return _p.IndicesChoisis().Count; } }
            public bool IsReadOnly { get { return true; } }
            public bool IsFixedSize { get { return true; } }
            int IList.Add(object value) { throw new NotSupportedException(); }
            public void Clear() { foreach (ListViewItem i in Liste) i.Selected = false; }
            public bool Contains(ListViewItem item) { return Liste.Contains(item); }
            public int IndexOf(ListViewItem item) { return Liste.IndexOf(item); }
            public void CopyTo(Array dest, int index) { List<ListViewItem> l = Liste; for (int i = 0; i < l.Count; i++) dest.SetValue(l[i], index + i); }
            public IEnumerator GetEnumerator() { return Liste.GetEnumerator(); }
        }

        public class SelectedIndexCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }
            void System.Collections.IList.RemoveAt(int index) { throw new NotSupportedException(); }

            private readonly ListView _p;
            public SelectedIndexCollection(ListView owner) { _p = owner; }
            public int this[int index] { get { return _p.IndicesChoisis()[index]; } }
            object IList.this[int index] { get { return _p.IndicesChoisis()[index]; } set { throw new NotSupportedException(); } }
            public int Count { get { return _p.IndicesChoisis().Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public int Add(int itemIndex) { _p._elements[itemIndex].Selected = true; return Count; }
            int IList.Add(object value) { return Add((int)value); }
            public void Clear() { foreach (int i in _p.IndicesChoisis()) _p._elements[i].Selected = false; }
            public bool Contains(int selectedIndex) { return _p.IndicesChoisis().Contains(selectedIndex); }
            public int IndexOf(int selectedIndex) { return _p.IndicesChoisis().IndexOf(selectedIndex); }
            public void Remove(int itemIndex) { _p._elements[itemIndex].Selected = false; }
            public void CopyTo(Array dest, int index) { List<int> l = _p.IndicesChoisis(); for (int i = 0; i < l.Count; i++) dest.SetValue(l[i], index + i); }
            public IEnumerator GetEnumerator() { return _p.IndicesChoisis().GetEnumerator(); }
        }

        public class CheckedListViewItemCollection : IEnumerable
        {
            private readonly ListView _p;
            public CheckedListViewItemCollection(ListView owner) { _p = owner; }
            private List<ListViewItem> Liste { get { List<ListViewItem> l = new List<ListViewItem>(); foreach (ListViewItem i in _p._elements) if (i.Checked) l.Add(i); return l; } }
            public ListViewItem this[int index] { get { return Liste[index]; } }
            public int Count { get { return Liste.Count; } }
            public bool Contains(ListViewItem item) { return Liste.Contains(item); }
            public IEnumerator GetEnumerator() { return Liste.GetEnumerator(); }
        }

        internal readonly List<ListViewItem> _elements = new List<ListViewItem>();
        internal readonly List<ColumnHeader> _colonnes = new List<ColumnHeader>();
        private readonly ListViewGroupCollection _groupes;
        private View _vue = View.LargeIcon;
        private ItemActivation _activation;
        private ColumnHeaderStyle _entetes = ColumnHeaderStyle.Clickable;
        private SortOrder _tri;
        private IComparer _trieur;
        private ImageList _petites, _grandes, _etats;
        private bool _multi = true, _cacherSel = true, _edition, _cases, _ligneEntiere, _grille, _suivi, _survol, _reordre, _groupesVisibles = true, _bulles, _ecriture, _rtl;
        private BorderStyle _bord = BorderStyle.Fixed3D;
        private int _miseAJour;

        public event ListViewItemSelectionChangedEventHandler ItemSelectionChanged;
        public event EventHandler SelectedIndexChanged, ItemActivate;
        public event ItemCheckedEventHandler ItemChecked;
        public event ItemCheckEventHandler ItemCheck;
        public event ColumnClickEventHandler ColumnClick;
        public event ColumnWidthChangedEventHandler ColumnWidthChanged;
        public event ItemDragEventHandler ItemDrag;
        public event LabelEditEventHandler BeforeLabelEdit, AfterLabelEdit;

        public ListView()
        {
            _groupes = new ListViewGroupCollection(this);
            SetStyle(ControlStyles.UserPaint, false);
        }

        protected override Size DefaultSize { get { return new Size(121, 97); } }

        internal override string ClasseFenetre { get { return "SysListView32"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // LVS_* : vue (0..3), SINGLESEL 4, SHOWSELALWAYS 8, SORTASCENDING
        // 0x10, SORTDESCENDING 0x20, SHAREIMAGELISTS 0x40, AUTOARRANGE 0x100,
        // EDITLABELS 0x200, NOCOLUMNHEADER 0x4000, NOSORTHEADER 0x8000.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre | 0x40 | 0x100;
                s |= _vue == View.Details ? 1 : _vue == View.SmallIcon ? 2 : _vue == View.List ? 3 : 0;
                if (!_multi) s |= 4;
                if (!_cacherSel) s |= 8;
                if (_edition) s |= 0x200;
                if (_entetes == ColumnHeaderStyle.None) s |= 0x4000;
                else if (_entetes == ColumnHeaderStyle.Nonclickable) s |= 0x8000;
                if (_bord == BorderStyle.FixedSingle) s |= 0x00800000;
                return s;
            }
        }

        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        // LVS_EX_* : GRIDLINES 1, CHECKBOXES 4, TRACKSELECT 8, HEADERDRAGDROP
        // 0x10, FULLROWSELECT 0x20, ONECLICKACTIVATE 0x40, TWOCLICKACTIVATE
        // 0x80, INFOTIP 0x400, DOUBLEBUFFER 0x10000.
        private int StyleEtenduListe
        {
            get
            {
                int s = 0x10000;
                if (_grille) s |= 1;
                if (_cases) s |= 4;
                if (_survol) s |= 8;
                if (_reordre) s |= 0x10;
                if (_ligneEntiere) s |= 0x20;
                if (_activation == ItemActivation.OneClick) s |= 0x40;
                else if (_activation == ItemActivation.TwoClick) s |= 0x80;
                if (_bulles) s |= 0x400;
                return s;
            }
        }

        private void PousserStyleEtendu() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x1036, 0x104FF | 0x10000, StyleEtenduListe); }

        private void ModifierStyle() { if (IsHandleCreated) Natif.ModifierStyle(Handle, StyleFenetre & 0xC37F, 0xC37F); }

        public ListViewItemCollection Items { get { return new ListViewItemCollection(this); } }
        public ColumnHeaderCollection Columns { get { return new ColumnHeaderCollection(this); } }
        public ListViewGroupCollection Groups { get { return _groupes; } }
        public SelectedListViewItemCollection SelectedItems { get { return new SelectedListViewItemCollection(this); } }
        public SelectedIndexCollection SelectedIndices { get { return new SelectedIndexCollection(this); } }
        public CheckedListViewItemCollection CheckedItems { get { return new CheckedListViewItemCollection(this); } }

        public View View { get { return _vue; } set { if (_vue == value) return; _vue = value; ModifierStyle(); } }
        public ItemActivation Activation { get { return _activation; } set { _activation = value; PousserStyleEtendu(); } }
        public ColumnHeaderStyle HeaderStyle { get { return _entetes; } set { _entetes = value; ModifierStyle(); } }
        public bool MultiSelect { get { return _multi; } set { _multi = value; ModifierStyle(); } }
        public bool HideSelection { get { return _cacherSel; } set { _cacherSel = value; ModifierStyle(); } }
        public bool LabelEdit { get { return _edition; } set { _edition = value; ModifierStyle(); } }
        public bool CheckBoxes { get { return _cases; } set { _cases = value; PousserStyleEtendu(); if (value) PousserTout(); } }
        public bool FullRowSelect { get { return _ligneEntiere; } set { _ligneEntiere = value; PousserStyleEtendu(); } }
        public bool GridLines { get { return _grille; } set { _grille = value; PousserStyleEtendu(); } }
        public bool HotTracking { get { return _suivi; } set { _suivi = value; if (value) { _survol = true; _activation = ItemActivation.OneClick; } PousserStyleEtendu(); } }
        public bool HoverSelection { get { return _survol; } set { _survol = value; PousserStyleEtendu(); } }
        public bool AllowColumnReorder { get { return _reordre; } set { _reordre = value; PousserStyleEtendu(); } }
        public bool ShowItemToolTips { get { return _bulles; } set { _bulles = value; PousserStyleEtendu(); } }
        public bool ShowGroups { get { return _groupesVisibles; } set { _groupesVisibles = value; } }
        public bool UseCompatibleStateImageBehavior { get; set; }
        public bool VirtualMode { get { return false; } set { } }
        public int VirtualListSize { get; set; }
        public bool Scrollable { get; set; }
        public bool LabelWrap { get; set; }
        public bool AutoArrange { get; set; }
        public ListViewAlignment Alignment { get; set; }
        public Size TileSize { get; set; }
        public virtual bool RightToLeftLayout { get { return _rtl; } set { _rtl = value; } }
        public BorderStyle BorderStyle { get { return _bord; } set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); } }

        // LVM_SETIMAGELIST : LVSIL_NORMAL 0, LVSIL_SMALL 1, LVSIL_STATE 2.
        private void PoserImages(ImageList l, int type)
        {
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x1003, type, l != null ? l.Handle.ToInt64() : 0);
        }

        public ImageList SmallImageList { get { return _petites; } set { _petites = value; PoserImages(value, 1); } }
        public ImageList LargeImageList { get { return _grandes; } set { _grandes = value; PoserImages(value, 0); } }
        public ImageList StateImageList { get { return _etats; } set { _etats = value; PoserImages(value, 2); } }

        public SortOrder Sorting
        {
            get { return _tri; }
            set
            {
                _tri = value;
                if (value != SortOrder.None && _trieur == null) Sort();
            }
        }

        public IComparer ListViewItemSorter
        {
            get { return _trieur; }
            set { _trieur = value; if (value != null) Sort(); }
        }

        public ListViewItem FocusedItem
        {
            get
            {
                if (!IsHandleCreated) { foreach (ListViewItem i in _elements) if (i.Focused) return i; return null; }
                int i2 = (int)Natif.Envoyer(Handle, 0x100C, -1, 1).ToInt64(); // LVM_GETNEXTITEM, LVNI_FOCUSED
                return i2 >= 0 && i2 < _elements.Count ? _elements[i2] : null;
            }
            set { if (value != null) value.Focused = true; }
        }

        public ListViewItem TopItem
        {
            get
            {
                int i = IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x1027, 0, 0).ToInt64() : 0; // LVM_GETTOPINDEX
                return i >= 0 && i < _elements.Count ? _elements[i] : null;
            }
            set { if (value != null) value.EnsureVisible(); }
        }

        internal List<int> IndicesChoisis()
        {
            List<int> l = new List<int>();
            if (!IsHandleCreated)
            {
                for (int i = 0; i < _elements.Count; i++) if (_elements[i].ChoisiMemoire) l.Add(i);
                return l;
            }
            int k = -1;
            while ((k = (int)Natif.Envoyer(Handle, 0x100C, k, 2).ToInt64()) >= 0) // LVNI_SELECTED
            {
                if (l.Contains(k) || k >= _elements.Count) break;
                l.Add(k);
            }
            return l;
        }

        // LVM_SETITEMSTATE (0x102B) : LVITEMW.state / stateMask.
        internal void PoserEtat(int index, int etat, int masque)
        {
            IntPtr it = Tampon.Zero(88);
            try
            {
                Marshal.WriteInt32(it, 12, etat);
                Marshal.WriteInt32(it, 16, masque);
                _ecriture = false;
                Natif.SendMessageW(Handle, 0x102B, new IntPtr(index), it);
            }
            finally { Marshal.FreeHGlobal(it); }
        }

        // ── Colonnes ──

        // LVCOLUMNW (56 octets) : mask 0, fmt 4, cx 8, pszText 16,
        // cchTextMax 24, iSubItem 28, iImage 32, iOrder 36.
        private void EcrireColonne(int index, ColumnHeader c, int message)
        {
            IntPtr col = Tampon.Zero(56);
            IntPtr texte = Marshal.StringToHGlobalUni(c.Text);
            try
            {
                int fmt = c.TextAlign == HorizontalAlignment.Right ? 1 : c.TextAlign == HorizontalAlignment.Center ? 2 : 0;
                Marshal.WriteInt32(col, 0, 0x1 | 0x2 | 0x4 | 0x8);
                Marshal.WriteInt32(col, 4, fmt);
                Marshal.WriteInt32(col, 8, c.LargeurPropre);
                Marshal.WriteIntPtr(col, 16, texte);
                Marshal.WriteInt32(col, 28, index);
                Natif.SendMessageW(Handle, message, new IntPtr(index), col);
            }
            finally { Marshal.FreeHGlobal(texte); Marshal.FreeHGlobal(col); }
        }

        internal void InsererColonne(int index, ColumnHeader c)
        {
            c._liste = this;
            _colonnes.Insert(index, c);
            if (IsHandleCreated) EcrireColonne(index, c, 0x1061); // LVM_INSERTCOLUMNW
        }

        internal void RetirerColonne(int index)
        {
            _colonnes[index]._liste = null;
            _colonnes.RemoveAt(index);
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x101C, index, 0); // LVM_DELETECOLUMN
        }

        internal void PousserColonne(ColumnHeader c)
        {
            int i = _colonnes.IndexOf(c);
            if (i >= 0 && IsHandleCreated) EcrireColonne(i, c, 0x1060); // LVM_SETCOLUMNW
        }

        // ── Éléments ──

        // LVITEMW (88 octets) : mask 0, iItem 4, iSubItem 8, state 12,
        // stateMask 16, pszText 24, cchTextMax 32, iImage 36, lParam 40.
        internal void PousserElement(ListViewItem e, int index, bool inserer)
        {
            if (!IsHandleCreated || index < 0) return;
            IntPtr it = Tampon.Zero(88);
            try
            {
                for (int s = 0; s < e._sous.Count || s == 0; s++)
                {
                    IntPtr texte = Marshal.StringToHGlobalUni(s < e._sous.Count ? e._sous[s].Text : "");
                    try
                    {
                        Marshal.WriteInt32(it, 4, index);
                        Marshal.WriteInt32(it, 8, s);
                        Marshal.WriteIntPtr(it, 24, texte);
                        if (s == 0)
                        {
                            int masque = 0x1 | 0x2;
                            int etat = 0, masqueEtat = 0;
                            if (inserer)
                            {
                                masque |= 0x8;
                                if (_cases) { etat |= (e.CocheMemoire ? 2 : 1) << 12; masqueEtat |= 0xF000; }
                                if (e.ChoisiMemoire) { etat |= 2; masqueEtat |= 2; }
                            }
                            Marshal.WriteInt32(it, 0, masque);
                            Marshal.WriteInt32(it, 12, etat);
                            Marshal.WriteInt32(it, 16, masqueEtat);
                            Marshal.WriteInt32(it, 36, e.ImageIndex);
                            _ecriture = true;
                            try { Natif.SendMessageW(Handle, inserer ? 0x104D : 0x104C, IntPtr.Zero, it); } // LVM_INSERTITEMW / LVM_SETITEMW
                            finally { _ecriture = false; }
                        }
                        else
                        {
                            Marshal.WriteInt32(it, 0, 0x1);
                            Natif.SendMessageW(Handle, 0x1074, new IntPtr(index), it); // LVM_SETITEMTEXTW
                        }
                    }
                    finally { Marshal.FreeHGlobal(texte); }
                }
            }
            finally { Marshal.FreeHGlobal(it); }
        }

        internal void InsererElement(int index, ListViewItem e)
        {
            e._liste = this;
            if (_tri != SortOrder.None && _trieur == null)
            {
                index = 0;
                while (index < _elements.Count && Comparer(_elements[index], e) <= 0) index++;
            }
            _elements.Insert(index, e);
            PousserElement(e, index, true);
        }

        internal void RetirerElement(int index)
        {
            ListViewItem e = _elements[index];
            if (IsHandleCreated) { e.CocheMemoire = e.Checked; Natif.Envoyer(Handle, 0x1008, index, 0); } // LVM_DELETEITEM
            _elements.RemoveAt(index);
            e._liste = null;
        }

        internal void ViderElements()
        {
            foreach (ListViewItem e in _elements) e._liste = null;
            _elements.Clear();
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x1009, 0, 0); // LVM_DELETEALLITEMS
        }

        private void PousserTout()
        {
            if (!IsHandleCreated) return;
            Natif.Envoyer(Handle, 0x1009, 0, 0);
            for (int i = 0; i < _elements.Count; i++) PousserElement(_elements[i], i, true);
        }

        internal void SignalerCoche(ListViewItem e) { }

        private int Comparer(ListViewItem a, ListViewItem b)
        {
            if (_trieur != null) return _trieur.Compare(a, b);
            int c = string.Compare(a.Text, b.Text, StringComparison.CurrentCulture);
            return _tri == SortOrder.Descending ? -c : c;
        }

        public void Sort()
        {
            if (_trieur == null && _tri == SortOrder.None) return;
            // Tri stable (insertion) : l'ordre des égaux est gardé.
            if (IsHandleCreated) foreach (ListViewItem e in _elements) e.CocheMemoire = e.Checked;
            List<int> choisis = IndicesChoisis();
            List<ListViewItem> anciens = new List<ListViewItem>(_elements);
            List<ListViewItem> choix = new List<ListViewItem>();
            foreach (int i in choisis) choix.Add(anciens[i]);
            for (int i = 1; i < _elements.Count; i++)
            {
                ListViewItem x = _elements[i];
                int j = i - 1;
                while (j >= 0 && Comparer(_elements[j], x) > 0) { _elements[j + 1] = _elements[j]; j--; }
                _elements[j + 1] = x;
            }
            PousserTout();
            foreach (ListViewItem e in choix) e.Selected = true;
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            PousserStyleEtendu();
            PoserImages(_petites, 1);
            PoserImages(_grandes, 0);
            PoserImages(_etats, 2);
            for (int i = 0; i < _colonnes.Count; i++) EcrireColonne(i, _colonnes[i], 0x1061);
            for (int i = 0; i < _elements.Count; i++) PousserElement(_elements[i], i, true);
        }

        protected override void OnHandleDestroyed(EventArgs e)
        {
            foreach (ListViewItem i in _elements) i.CocheMemoire = i.Checked;
            base.OnHandleDestroyed(e);
        }

        public void BeginUpdate() { _miseAJour++; if (IsHandleCreated && _miseAJour == 1) Natif.Envoyer(Handle, 0x000B, 0, 0); } // WM_SETREDRAW faux
        public void EndUpdate() { if (_miseAJour > 0 && --_miseAJour == 0 && IsHandleCreated) { Natif.Envoyer(Handle, 0x000B, 1, 0); Invalidate(); } }

        public void Clear() { ViderElements(); Columns.Clear(); }

        public void EnsureVisible(int index)
        {
            if (index < 0 || index >= _elements.Count) throw new ArgumentOutOfRangeException("index");
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x1013, index, 0); // LVM_ENSUREVISIBLE
        }

        public void ArrangeIcons() { }
        public void ArrangeIcons(ListViewAlignment value) { }
        public void AutoResizeColumns(ColumnHeaderAutoResizeStyle headerAutoResize) { foreach (ColumnHeader c in _colonnes) c.AutoResize(headerAutoResize); }
        public void AutoResizeColumn(int columnIndex, ColumnHeaderAutoResizeStyle headerAutoResize) { _colonnes[columnIndex].AutoResize(headerAutoResize); }
        public void RedrawItems(int startIndex, int endIndex, bool invalidateOnly) { Invalidate(); }

        public ListViewItem FindItemWithText(string text) { return FindItemWithText(text, true, 0, true); }
        public ListViewItem FindItemWithText(string text, bool includeSubItemsInSearch, int startIndex) { return FindItemWithText(text, includeSubItemsInSearch, startIndex, true); }

        public ListViewItem FindItemWithText(string text, bool includeSubItemsInSearch, int startIndex, bool isPrefixSearch)
        {
            if (startIndex < 0 || startIndex > _elements.Count) throw new ArgumentOutOfRangeException("startIndex");
            for (int i = startIndex; i < _elements.Count; i++)
            {
                ListViewItem e = _elements[i];
                int n = includeSubItemsInSearch ? e._sous.Count : 1;
                for (int s = 0; s < n; s++)
                {
                    string t = e._sous[s].Text;
                    if (isPrefixSearch ? t.StartsWith(text, StringComparison.CurrentCultureIgnoreCase) : string.Equals(t, text, StringComparison.CurrentCultureIgnoreCase)) return e;
                }
            }
            return null;
        }

        public ListViewItem GetItemAt(int x, int y) { return HitTest(x, y).Item; }
        public Rectangle GetItemRect(int index) { return _elements[index].Bounds; }
        public Rectangle GetItemRect(int index, ItemBoundsPortion portion) { return _elements[index].GetBounds(portion); }

        public ListViewHitTestInfo HitTest(Point point) { return HitTest(point.X, point.Y); }

        // LVHITTESTINFO (24 octets) : pt 0, flags 8, iItem 12, iSubItem 16.
        // LVM_SUBITEMHITTEST (0x1039). LVHT_ONITEMICON 2, LVHT_ONITEMLABEL 4,
        // LVHT_ONITEMSTATEICON 8.
        public ListViewHitTestInfo HitTest(int x, int y)
        {
            if (!IsHandleCreated) return new ListViewHitTestInfo(null, null, ListViewHitTestLocations.None);
            IntPtr h = Tampon.Zero(24);
            try
            {
                Marshal.WriteInt32(h, 0, x);
                Marshal.WriteInt32(h, 4, y);
                Natif.SendMessageW(Handle, 0x1039, IntPtr.Zero, h);
                int i = Marshal.ReadInt32(h, 12), s = Marshal.ReadInt32(h, 16), f = Marshal.ReadInt32(h, 8);
                if (i < 0 || i >= _elements.Count) return new ListViewHitTestInfo(null, null, ListViewHitTestLocations.None);
                ListViewItem e = _elements[i];
                ListViewHitTestLocations lieu = (f & 8) != 0 ? ListViewHitTestLocations.StateImage : (f & 2) != 0 ? ListViewHitTestLocations.Image : ListViewHitTestLocations.Label;
                return new ListViewHitTestInfo(e, s >= 0 && s < e._sous.Count ? e._sous[s] : null, lieu);
            }
            finally { Marshal.FreeHGlobal(h); }
        }

        // ── Notifications (WM_NOTIFY reflété) ──
        // NMHDR : hwndFrom 0, idFrom 8, code 16. NMLISTVIEW : iItem 24,
        // iSubItem 28, uNewState 32, uOldState 36, uChanged 40.
        internal override void NotificationRecue(ref Message m)
        {
            IntPtr p = m.LParam;
            int code = Marshal.ReadInt32(p, 16);
            switch (code)
            {
                case -101: // LVN_ITEMCHANGED
                    {
                        int i = Marshal.ReadInt32(p, 24);
                        int nouveau = Marshal.ReadInt32(p, 32), ancien = Marshal.ReadInt32(p, 36), change = Marshal.ReadInt32(p, 40);
                        if ((change & 0x8) == 0) break;
                        if (i < 0)
                        {
                            for (int k = 0; k < _elements.Count; k++)
                                if (((nouveau ^ ancien) & 2) != 0) OnItemSelectionChanged(new ListViewItemSelectionChangedEventArgs(_elements[k], k, (nouveau & 2) != 0));
                            if (((nouveau ^ ancien) & 2) != 0) OnSelectedIndexChanged(EventArgs.Empty);
                            break;
                        }
                        if (i >= _elements.Count) break;
                        if (((nouveau ^ ancien) & 2) != 0)
                        {
                            OnItemSelectionChanged(new ListViewItemSelectionChangedEventArgs(_elements[i], i, (nouveau & 2) != 0));
                            OnSelectedIndexChanged(EventArgs.Empty);
                        }
                        if (((nouveau ^ ancien) & 0xF000) != 0 && (ancien & 0xF000) != 0 && !_ecriture)
                        {
                            _elements[i].CocheMemoire = ((nouveau >> 12) & 0xF) == 2;
                            OnItemChecked(new ItemCheckedEventArgs(_elements[i]));
                        }
                        break;
                    }
                case -100: // LVN_ITEMCHANGING : ItemCheck peut refuser le changement de case.
                    {
                        int i = Marshal.ReadInt32(p, 24);
                        int nouveau = Marshal.ReadInt32(p, 32), ancien = Marshal.ReadInt32(p, 36), change = Marshal.ReadInt32(p, 40);
                        if ((change & 0x8) == 0 || i < 0 || i >= _elements.Count || _ecriture) break;
                        if (((nouveau ^ ancien) & 0xF000) != 0 && (ancien & 0xF000) != 0)
                        {
                            CheckState avant = ((ancien >> 12) & 0xF) == 2 ? CheckState.Checked : CheckState.Unchecked;
                            CheckState apres = ((nouveau >> 12) & 0xF) == 2 ? CheckState.Checked : CheckState.Unchecked;
                            ItemCheckEventArgs a = new ItemCheckEventArgs(i, apres, avant);
                            OnItemCheck(a);
                            if (a.NewValue != apres) m.Result = new IntPtr(1);
                        }
                        break;
                    }
                case -108: // LVN_COLUMNCLICK
                    OnColumnClick(new ColumnClickEventArgs(Marshal.ReadInt32(p, 28)));
                    break;
                case -109: case -111: // LVN_BEGINDRAG, LVN_BEGINRDRAG
                    {
                        int i = Marshal.ReadInt32(p, 24);
                        if (i >= 0 && i < _elements.Count) OnItemDrag(new ItemDragEventArgs(code == -109 ? MouseButtons.Left : MouseButtons.Right, _elements[i]));
                        break;
                    }
                case -114: // LVN_ITEMACTIVATE
                    OnItemActivate(EventArgs.Empty);
                    break;
                // NMITEMACTIVATE : ptAction (position du clic) à l'octet 44.
                case -3: // NM_DBLCLK
                    if (_activation == ItemActivation.Standard && SelectedIndices.Count > 0) OnItemActivate(EventArgs.Empty);
                    OnDoubleClick(EventArgs.Empty);
                    OnMouseDoubleClick(new MouseEventArgs(MouseButtons.Left, 2, Marshal.ReadInt32(p, 44), Marshal.ReadInt32(p, 48), 0));
                    break;
                case -2: // NM_CLICK
                    OnClick(EventArgs.Empty);
                    OnMouseClick(new MouseEventArgs(MouseButtons.Left, 1, Marshal.ReadInt32(p, 44), Marshal.ReadInt32(p, 48), 0));
                    break;
                case -5: // NM_RCLICK
                    OnMouseClick(new MouseEventArgs(MouseButtons.Right, 1, Marshal.ReadInt32(p, 44), Marshal.ReadInt32(p, 48), 0));
                    break;
                case -175: // LVN_BEGINLABELEDITW : NMLVDISPINFOW, LVITEMW à l'octet 24
                    {
                        int i = Marshal.ReadInt32(p, 28);
                        LabelEditEventArgs a = new LabelEditEventArgs(i);
                        OnBeforeLabelEdit(a);
                        m.Result = new IntPtr(a.CancelEdit ? 1 : 0);
                        break;
                    }
                case -176: // LVN_ENDLABELEDITW
                    {
                        int i = Marshal.ReadInt32(p, 28);
                        IntPtr t = Marshal.ReadIntPtr(p, 48);
                        string texte = t == IntPtr.Zero ? null : Marshal.PtrToStringUni(t);
                        LabelEditEventArgs a = new LabelEditEventArgs(i, texte);
                        OnAfterLabelEdit(a);
                        if (!a.CancelEdit && texte != null && i >= 0 && i < _elements.Count) { _elements[i]._sous[0].Text = texte; m.Result = new IntPtr(1); }
                        else m.Result = IntPtr.Zero;
                        break;
                    }
                case -12: // NM_CUSTOMDRAW : rien de propre, dessin natif
                    m.Result = IntPtr.Zero;
                    break;
            }
        }

        protected virtual void OnItemSelectionChanged(ListViewItemSelectionChangedEventArgs e) { ListViewItemSelectionChangedEventHandler h = ItemSelectionChanged; if (h != null) h(this, e); }
        protected virtual void OnSelectedIndexChanged(EventArgs e) { EventHandler h = SelectedIndexChanged; if (h != null) h(this, e); }
        protected virtual void OnItemChecked(ItemCheckedEventArgs e) { ItemCheckedEventHandler h = ItemChecked; if (h != null) h(this, e); }
        protected virtual void OnItemCheck(ItemCheckEventArgs ice) { ItemCheckEventHandler h = ItemCheck; if (h != null) h(this, ice); }
        protected virtual void OnColumnClick(ColumnClickEventArgs e) { ColumnClickEventHandler h = ColumnClick; if (h != null) h(this, e); }
        protected virtual void OnColumnWidthChanged(ColumnWidthChangedEventArgs e) { ColumnWidthChangedEventHandler h = ColumnWidthChanged; if (h != null) h(this, e); }
        protected virtual void OnItemActivate(EventArgs e) { EventHandler h = ItemActivate; if (h != null) h(this, e); }
        protected virtual void OnItemDrag(ItemDragEventArgs e) { ItemDragEventHandler h = ItemDrag; if (h != null) h(this, e); }
        protected virtual void OnBeforeLabelEdit(LabelEditEventArgs e) { LabelEditEventHandler h = BeforeLabelEdit; if (h != null) h(this, e); }
        protected virtual void OnAfterLabelEdit(LabelEditEventArgs e) { LabelEditEventHandler h = AfterLabelEdit; if (h != null) h(this, e); }

        protected override void WndProc(ref Message m) { base.WndProc(ref m); }

        public override string ToString() { return base.ToString() + ", Items.Count: " + _elements.Count; }
    }

    // ── TreeView ──

    public class TreeNode : ICloneable
    {
        internal TreeView _arbre;
        internal TreeNode _parent;
        internal IntPtr _h;
        internal readonly List<TreeNode> _enfants = new List<TreeNode>();
        private string _texte = "", _nom = "", _bulle = "", _cleImage = "", _cleImageChoisie = "";
        private int _image = -1, _imageChoisie = -1;
        private bool _deplie, _coche;
        private object _tag;
        private Color _texteCouleur = Color.Empty, _fond = Color.Empty;
        private Font _police;

        public TreeNode() { }
        public TreeNode(string text) { _texte = text ?? ""; }
        public TreeNode(string text, TreeNode[] children) : this(text) { foreach (TreeNode n in children) Nodes.Add(n); }
        public TreeNode(string text, int imageIndex, int selectedImageIndex) : this(text) { _image = imageIndex; _imageChoisie = selectedImageIndex; }
        public TreeNode(string text, int imageIndex, int selectedImageIndex, TreeNode[] children) : this(text, children) { _image = imageIndex; _imageChoisie = selectedImageIndex; }

        public TreeView TreeView { get { return _arbre; } }
        public TreeNode Parent { get { return _parent; } }
        public TreeNodeCollection Nodes { get { return new TreeNodeCollection(this, null); } }
        public IntPtr Handle { get { return _h; } }
        public int Index { get { return Freres.IndexOf(this); } }
        public int Level { get { int n = 0; for (TreeNode p = _parent; p != null; p = p._parent) n++; return n; } }
        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        public object Tag { get { return _tag; } set { _tag = value; } }
        public string ToolTipText { get { return _bulle; } set { _bulle = value ?? ""; } }
        public Color ForeColor { get { return _texteCouleur; } set { _texteCouleur = value; } }
        public Color BackColor { get { return _fond; } set { _fond = value; } }
        public Font NodeFont { get { return _police; } set { _police = value; } }
        public string ImageKey { get { return _cleImage; } set { _cleImage = value ?? ""; } }
        public string SelectedImageKey { get { return _cleImageChoisie; } set { _cleImageChoisie = value ?? ""; } }
        public int StateImageIndex { get; set; }
        public ContextMenuStrip ContextMenuStrip { get; set; }

        internal List<TreeNode> Freres
        {
            get
            {
                if (_parent != null) return _parent._enfants;
                if (_arbre != null) return _arbre._racines;
                return new List<TreeNode>();
            }
        }

        public string Text
        {
            get { return _texte; }
            set { _texte = value ?? ""; Pousser(); }
        }

        public int ImageIndex { get { return _image; } set { _image = value; Pousser(); } }
        public int SelectedImageIndex { get { return _imageChoisie; } set { _imageChoisie = value; Pousser(); } }

        public string FullPath
        {
            get
            {
                if (_arbre == null) throw new InvalidOperationException("The path cannot be retrieved because the node is not part of a TreeView.");
                return _parent == null ? _texte : _parent.FullPath + _arbre.PathSeparator + _texte;
            }
        }

        public bool IsExpanded
        {
            get
            {
                if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero)
                    return (Natif.Envoyer(_arbre.Handle, 0x1127, _h.ToInt64(), 0x20).ToInt64() & 0x20) != 0; // TVM_GETITEMSTATE, TVIS_EXPANDED
                return _deplie;
            }
        }

        public bool IsSelected { get { return _arbre != null && _arbre.SelectedNode == this; } }
        public bool IsVisible { get { return _arbre != null && !Bounds.IsEmpty; } }
        public bool IsEditing { get { return false; } }

        public bool Checked
        {
            get
            {
                if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero && _arbre.CheckBoxes)
                    return ((Natif.Envoyer(_arbre.Handle, 0x1127, _h.ToInt64(), 0xF000).ToInt64() >> 12) & 0xF) == 2;
                return _coche;
            }
            set
            {
                _coche = value;
                if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero) _arbre.PoserEtat(this, (value ? 2 : 1) << 12, 0xF000);
                if (_arbre != null) _arbre.SignalerCoche(this);
            }
        }

        public TreeNode FirstNode { get { return _enfants.Count > 0 ? _enfants[0] : null; } }
        public TreeNode LastNode { get { return _enfants.Count > 0 ? _enfants[_enfants.Count - 1] : null; } }
        public TreeNode NextNode { get { List<TreeNode> f = Freres; int i = f.IndexOf(this); return i >= 0 && i + 1 < f.Count ? f[i + 1] : null; } }
        public TreeNode PrevNode { get { List<TreeNode> f = Freres; int i = f.IndexOf(this); return i > 0 ? f[i - 1] : null; } }

        public TreeNode NextVisibleNode
        {
            get
            {
                if (IsExpanded && _enfants.Count > 0) return _enfants[0];
                for (TreeNode n = this; n != null; n = n._parent) if (n.NextNode != null) return n.NextNode;
                return null;
            }
        }

        public TreeNode PrevVisibleNode
        {
            get
            {
                TreeNode p = PrevNode;
                if (p == null) return _parent;
                while (p.IsExpanded && p._enfants.Count > 0) p = p._enfants[p._enfants.Count - 1];
                return p;
            }
        }

        // TVM_GETITEMRECT (0x1104) : le HTREEITEM dans les 8 premiers octets du RECT.
        public Rectangle Bounds
        {
            get
            {
                if (_arbre == null || !_arbre.IsHandleCreated || _h == IntPtr.Zero) return Rectangle.Empty;
                IntPtr r = Tampon.Zero(16);
                try
                {
                    Marshal.WriteIntPtr(r, 0, _h);
                    if (Natif.SendMessageW(_arbre.Handle, 0x1104, new IntPtr(1), r) == IntPtr.Zero) return Rectangle.Empty;
                    return Natif.LireRect(r, 0);
                }
                finally { Marshal.FreeHGlobal(r); }
            }
        }

        internal bool DeplieMemoire { get { return _deplie; } set { _deplie = value; } }

        public void Expand()
        {
            _deplie = true;
            if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero) Natif.Envoyer(_arbre.Handle, 0x1102, 2, _h.ToInt64()); // TVE_EXPAND
        }

        public void ExpandAll()
        {
            Expand();
            foreach (TreeNode n in _enfants) n.ExpandAll();
        }

        public void Collapse() { Collapse(false); }

        public void Collapse(bool ignoreChildren)
        {
            _deplie = false;
            if (!ignoreChildren) foreach (TreeNode n in _enfants) n.Collapse(false);
            if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero) Natif.Envoyer(_arbre.Handle, 0x1102, 1, _h.ToInt64()); // TVE_COLLAPSE
        }

        public void Toggle() { if (IsExpanded) Collapse(); else Expand(); }

        public void EnsureVisible()
        {
            for (TreeNode p = _parent; p != null; p = p._parent) p._deplie = true;
            if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero) Natif.Envoyer(_arbre.Handle, 0x1114, 0, _h.ToInt64()); // TVM_ENSUREVISIBLE
        }

        public void BeginEdit() { if (_arbre != null && _arbre.IsHandleCreated && _h != IntPtr.Zero) Natif.Envoyer(_arbre.Handle, 0x1141, 0, _h.ToInt64()); } // TVM_EDITLABELW
        public void EndEdit(bool cancel) { }
        public void Remove() { if (_parent != null) _parent.Nodes.Remove(this); else if (_arbre != null) _arbre.Nodes.Remove(this); }
        public int GetNodeCount(bool includeSubTrees) { int n = _enfants.Count; if (includeSubTrees) foreach (TreeNode e in _enfants) n += e.GetNodeCount(true); return n; }

        private void Pousser() { if (_arbre != null) _arbre.PousserNoeud(this); }

        public virtual object Clone()
        {
            TreeNode c = new TreeNode(_texte, _image, _imageChoisie);
            c._nom = _nom; c._tag = _tag; c._bulle = _bulle; c._coche = _coche; c._texteCouleur = _texteCouleur; c._fond = _fond; c._police = _police;
            foreach (TreeNode e in _enfants) c.Nodes.Add((TreeNode)e.Clone());
            return c;
        }

        public override string ToString() { return "TreeNode: " + _texte; }
    }

    public class TreeNodeCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly TreeNode _parent;
        private readonly TreeView _arbre;

        internal TreeNodeCollection(TreeNode parent, TreeView arbre) { _parent = parent; _arbre = arbre; }

        private List<TreeNode> L { get { return _parent != null ? _parent._enfants : _arbre._racines; } }
        private TreeView Arbre { get { return _parent != null ? _parent._arbre : _arbre; } }

        public virtual TreeNode this[int index] { get { return L[index]; } set { RemoveAt(index); Insert(index, value); } }
        public virtual TreeNode this[string key] { get { int i = IndexOfKey(key); return i >= 0 ? L[i] : null; } }
        object IList.this[int index] { get { return L[index]; } set { this[index] = (TreeNode)value; } }
        public int Count { get { return L.Count; } }
        public bool IsReadOnly { get { return false; } }
        public bool IsFixedSize { get { return false; } }

        public virtual TreeNode Add(string text) { TreeNode n = new TreeNode(text); Add(n); return n; }
        public virtual TreeNode Add(string key, string text) { TreeNode n = new TreeNode(text); n.Name = key; Add(n); return n; }
        public virtual TreeNode Add(string key, string text, int imageIndex) { TreeNode n = Add(key, text); n.ImageIndex = imageIndex; return n; }
        public virtual TreeNode Add(string key, string text, int imageIndex, int selectedImageIndex) { TreeNode n = Add(key, text, imageIndex); n.SelectedImageIndex = selectedImageIndex; return n; }
        public virtual TreeNode Add(string key, string text, string imageKey) { TreeNode n = Add(key, text); n.ImageKey = imageKey; return n; }
        public virtual int Add(TreeNode node) { Insert(L.Count, node); return L.Count - 1; }
        int IList.Add(object node) { return Add((TreeNode)node); }
        public virtual void AddRange(TreeNode[] nodes) { foreach (TreeNode n in nodes) Add(n); }

        public virtual void Insert(int index, TreeNode node)
        {
            if (node == null) throw new ArgumentNullException("node");
            if (node._arbre != null || node._parent != null) throw new ArgumentException("Cannot add or insert the item '" + node.Text + "' in more than one place. You must first remove it from its current location or clone it.", "node");
            if (index < 0) index = 0;
            if (index > L.Count) index = L.Count;
            node._parent = _parent;
            L.Insert(index, node);
            TreeView a = Arbre;
            if (a != null) a.Attacher(node, index);
        }

        public virtual TreeNode Insert(int index, string text) { TreeNode n = new TreeNode(text); Insert(index, n); return n; }
        public virtual TreeNode Insert(int index, string key, string text) { TreeNode n = new TreeNode(text); n.Name = key; Insert(index, n); return n; }

        public virtual void Clear() { while (L.Count > 0) RemoveAt(L.Count - 1); }
        public bool Contains(TreeNode node) { return L.Contains(node); }
        public virtual bool ContainsKey(string key) { return IndexOfKey(key) >= 0; }
        public int IndexOf(TreeNode node) { return L.IndexOf(node); }
        public virtual int IndexOfKey(string key)
        {
            if (string.IsNullOrEmpty(key)) return -1;
            for (int i = 0; i < L.Count; i++) if (string.Equals(L[i].Name, key, StringComparison.OrdinalIgnoreCase)) return i;
            return -1;
        }

        public void Remove(TreeNode node) { int i = L.IndexOf(node); if (i >= 0) RemoveAt(i); }

        public virtual void RemoveAt(int index)
        {
            TreeNode n = L[index];
            TreeView a = Arbre;
            if (a != null) a.Detacher(n);
            L.RemoveAt(index);
            n._parent = null;
        }

        public virtual void RemoveByKey(string key) { int i = IndexOfKey(key); if (i >= 0) RemoveAt(i); }

        public TreeNode[] Find(string key, bool searchAllChildren)
        {
            List<TreeNode> r = new List<TreeNode>();
            Chercher(L, key, searchAllChildren, r);
            return r.ToArray();
        }

        private static void Chercher(List<TreeNode> l, string key, bool tout, List<TreeNode> r)
        {
            foreach (TreeNode n in l)
            {
                if (string.Equals(n.Name, key, StringComparison.OrdinalIgnoreCase)) r.Add(n);
                if (tout) Chercher(n._enfants, key, true, r);
            }
        }

        public void CopyTo(Array dest, int index) { for (int i = 0; i < L.Count; i++) dest.SetValue(L[i], index + i); }
        public IEnumerator GetEnumerator() { return new List<object>(L.ToArray()).GetEnumerator(); }
    }

    public class TreeViewHitTestInfo
    {
        private readonly TreeNode _n;
        private readonly TreeViewHitTestLocations _l;
        public TreeViewHitTestInfo(TreeNode hitNode, TreeViewHitTestLocations hitLocation) { _n = hitNode; _l = hitLocation; }
        public TreeNode Node { get { return _n; } }
        public TreeViewHitTestLocations Location { get { return _l; } }
    }

    public class TreeView : Control
    {
        internal readonly List<TreeNode> _racines = new List<TreeNode>();
        private readonly Dictionary<IntPtr, TreeNode> _parPoignee = new Dictionary<IntPtr, TreeNode>();
        private ImageList _images, _etats;
        private TreeNode _choisi;
        private bool _lignes = true, _lignesRacine = true, _boutons = true, _cacherSel = true, _cases, _suivi, _ligneEntiere, _bulles, _edition, _rtl;
        private int _hauteur = -1, _retrait = 19, _miseAJour, _image, _imageChoisie;
        private string _separateur = "\\";
        private BorderStyle _bord = BorderStyle.Fixed3D;
        private bool _ecriture;

        public event TreeViewCancelEventHandler BeforeSelect, BeforeExpand, BeforeCollapse, BeforeCheck;
        public event TreeViewEventHandler AfterSelect, AfterExpand, AfterCollapse, AfterCheck;
        public event ItemDragEventHandler ItemDrag;
        public event TreeNodeMouseClickEventHandler NodeMouseClick, NodeMouseDoubleClick;
        public event NodeLabelEditEventHandler BeforeLabelEdit, AfterLabelEdit;

        public TreeView() { SetStyle(ControlStyles.UserPaint, false); }

        protected override Size DefaultSize { get { return new Size(121, 97); } }

        internal override string ClasseFenetre { get { return "SysTreeView32"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // TVS_HASBUTTONS 1, HASLINES 2, LINESATROOT 4, EDITLABELS 8,
        // SHOWSELALWAYS 0x20, CHECKBOXES 0x100, TRACKSELECT 0x200,
        // INFOTIP 0x800, FULLROWSELECT 0x1000, NOTOOLTIPS 0x80.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre;
                if (_boutons) s |= 1;
                if (_lignes) s |= 2;
                if (_lignesRacine) s |= 4;
                if (_edition) s |= 8;
                if (!_cacherSel) s |= 0x20;
                if (_cases) s |= 0x100;
                if (_suivi) s |= 0x200;
                if (_bulles) s |= 0x800; else s |= 0x80;
                if (_ligneEntiere) s |= 0x1000;
                if (_bord == BorderStyle.FixedSingle) s |= 0x00800000;
                return s;
            }
        }

        internal override int StyleEtendu { get { return base.StyleEtendu | (_bord == BorderStyle.Fixed3D ? 0x200 : 0); } }

        private void ModifierStyle() { if (IsHandleCreated) Natif.ModifierStyle(Handle, StyleFenetre & 0x1BBF, 0x1BBF); }

        public TreeNodeCollection Nodes { get { return new TreeNodeCollection(null, this); } }
        public bool ShowLines { get { return _lignes; } set { _lignes = value; ModifierStyle(); } }
        public bool ShowRootLines { get { return _lignesRacine; } set { _lignesRacine = value; ModifierStyle(); } }
        public bool ShowPlusMinus { get { return _boutons; } set { _boutons = value; ModifierStyle(); } }
        public bool HideSelection { get { return _cacherSel; } set { _cacherSel = value; ModifierStyle(); } }
        public bool CheckBoxes { get { return _cases; } set { _cases = value; if (IsHandleCreated) RecreateHandle(); } }
        public bool HotTracking { get { return _suivi; } set { _suivi = value; ModifierStyle(); } }
        public bool FullRowSelect { get { return _ligneEntiere; } set { _ligneEntiere = value; ModifierStyle(); } }
        public bool ShowNodeToolTips { get { return _bulles; } set { _bulles = value; ModifierStyle(); } }
        public bool LabelEdit { get { return _edition; } set { _edition = value; ModifierStyle(); } }
        public bool Scrollable { get; set; }
        public bool Sorted { get; set; }
        public virtual bool RightToLeftLayout { get { return _rtl; } set { _rtl = value; } }
        public int Indent { get { return _retrait; } set { _retrait = value; } }
        public string PathSeparator { get { return _separateur; } set { _separateur = value; } }
        public int ImageIndex { get { return _image; } set { _image = value; } }
        public int SelectedImageIndex { get { return _imageChoisie; } set { _imageChoisie = value; } }
        public string ImageKey { get; set; }
        public string SelectedImageKey { get; set; }
        public BorderStyle BorderStyle { get { return _bord; } set { if (_bord == value) return; _bord = value; if (IsHandleCreated) RecreateHandle(); } }
        public Color LineColor { get; set; }
        public IComparer TreeViewNodeSorter { get; set; }

        // TVM_SETIMAGELIST : TVSIL_NORMAL 0, TVSIL_STATE 2.
        public ImageList ImageList
        {
            get { return _images; }
            set { _images = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x1109, 0, value != null ? value.Handle.ToInt64() : 0); }
        }

        public ImageList StateImageList
        {
            get { return _etats; }
            set { _etats = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x1109, 2, value != null ? value.Handle.ToInt64() : 0); }
        }

        public int ItemHeight
        {
            get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x111C, 0, 0).ToInt64() : (_hauteur > 0 ? _hauteur : Font.Height + 3); }
            set { _hauteur = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x111B, value, 0); }
        }

        public int VisibleCount { get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x1110, 0, 0).ToInt64() : 0; } }

        public TreeNode SelectedNode
        {
            get
            {
                if (IsHandleCreated)
                {
                    IntPtr h = Natif.Envoyer(Handle, 0x110A, 9, 0); // TVM_GETNEXTITEM, TVGN_CARET
                    TreeNode n;
                    _choisi = h != IntPtr.Zero && _parPoignee.TryGetValue(h, out n) ? n : null;
                }
                return _choisi;
            }
            set
            {
                if (value != null && value._arbre != this) throw new ArgumentException("value");
                _choisi = value;
                if (IsHandleCreated)
                {
                    if (value != null) value.EnsureVisible();
                    Natif.Envoyer(Handle, 0x110B, 9, value != null ? value._h.ToInt64() : 0); // TVM_SELECTITEM, TVGN_CARET
                }
            }
        }

        public TreeNode TopNode
        {
            get
            {
                if (!IsHandleCreated) return _racines.Count > 0 ? _racines[0] : null;
                IntPtr h = Natif.Envoyer(Handle, 0x110A, 5, 0); // TVGN_FIRSTVISIBLE
                TreeNode n;
                return h != IntPtr.Zero && _parPoignee.TryGetValue(h, out n) ? n : null;
            }
            set
            {
                if (value != null && IsHandleCreated && value._h != IntPtr.Zero) Natif.Envoyer(Handle, 0x110B, 5, value._h.ToInt64());
            }
        }

        // ── Fenêtre native ──

        // TVINSERTSTRUCTW : hParent 0, hInsertAfter 8, TVITEMW à 16 :
        // mask 16, hItem 24, state 32, stateMask 36, pszText 40,
        // cchTextMax 48, iImage 52, iSelectedImage 56, cChildren 60, lParam 64.
        private void Inserer(TreeNode n, int index)
        {
            if (!IsHandleCreated) return;
            IntPtr parent = n._parent != null ? n._parent._h : new IntPtr(-0x10000); // TVI_ROOT
            if (n._parent != null && parent == IntPtr.Zero) return;
            List<TreeNode> freres = n.Freres;
            IntPtr apres = index <= 0 ? new IntPtr(-0xFFFF) : freres[index - 1]._h; // TVI_FIRST
            if (index > 0 && apres == IntPtr.Zero) apres = new IntPtr(-0xFFFE); // TVI_LAST
            IntPtr s = Tampon.Zero(96);
            IntPtr texte = Marshal.StringToHGlobalUni(n.Text);
            try
            {
                Marshal.WriteIntPtr(s, 0, parent);
                Marshal.WriteIntPtr(s, 8, apres);
                int masque = 0x1 | 0x2 | 0x20 | 0x8;
                Marshal.WriteInt32(s, 16, masque);
                int etat = 0, masqueEtat = 0;
                if (_cases) { etat |= (n.Checked ? 2 : 1) << 12; masqueEtat |= 0xF000; }
                Marshal.WriteInt32(s, 32, etat);
                Marshal.WriteInt32(s, 36, masqueEtat);
                Marshal.WriteIntPtr(s, 40, texte);
                Marshal.WriteInt32(s, 52, n.ImageIndex >= 0 ? n.ImageIndex : _image);
                Marshal.WriteInt32(s, 56, n.SelectedImageIndex >= 0 ? n.SelectedImageIndex : _imageChoisie);
                _ecriture = true;
                try { n._h = Natif.SendMessageW(Handle, 0x1132, IntPtr.Zero, s); } // TVM_INSERTITEMW
                finally { _ecriture = false; }
                if (n._h != IntPtr.Zero) _parPoignee[n._h] = n;
            }
            finally { Marshal.FreeHGlobal(texte); Marshal.FreeHGlobal(s); }
            for (int i = 0; i < n._enfants.Count; i++) Inserer(n._enfants[i], i);
            if (n.DeplieMemoire && n._h != IntPtr.Zero) Natif.Envoyer(Handle, 0x1102, 2, n._h.ToInt64());
        }

        private void Rattacher(TreeNode n)
        {
            n._arbre = this;
            foreach (TreeNode e in n._enfants) Rattacher(e);
        }

        internal void Attacher(TreeNode n, int index)
        {
            Rattacher(n);
            Inserer(n, index);
        }

        private void Oublier(TreeNode n)
        {
            if (n._h != IntPtr.Zero) _parPoignee.Remove(n._h);
            n.DeplieMemoire = n.IsExpanded;
            n._h = IntPtr.Zero;
            n._arbre = null;
            if (_choisi == n) _choisi = null;
            foreach (TreeNode e in n._enfants) Oublier(e);
        }

        internal void Detacher(TreeNode n)
        {
            IntPtr h = n._h;
            Oublier(n);
            if (IsHandleCreated && h != IntPtr.Zero) Natif.Envoyer(Handle, 0x1101, 0, h.ToInt64()); // TVM_DELETEITEM
        }

        internal void PousserNoeud(TreeNode n)
        {
            if (!IsHandleCreated || n._h == IntPtr.Zero) return;
            IntPtr it = Tampon.Zero(56);
            IntPtr texte = Marshal.StringToHGlobalUni(n.Text);
            try
            {
                Marshal.WriteInt32(it, 0, 0x1 | 0x2 | 0x20 | 0x10); // TEXT, IMAGE, SELECTEDIMAGE, HANDLE
                Marshal.WriteIntPtr(it, 8, n._h);
                Marshal.WriteIntPtr(it, 24, texte);
                Marshal.WriteInt32(it, 36, n.ImageIndex >= 0 ? n.ImageIndex : _image);
                Marshal.WriteInt32(it, 40, n.SelectedImageIndex >= 0 ? n.SelectedImageIndex : _imageChoisie);
                Natif.SendMessageW(Handle, 0x113F, IntPtr.Zero, it); // TVM_SETITEMW
            }
            finally { Marshal.FreeHGlobal(texte); Marshal.FreeHGlobal(it); }
        }

        // TVITEMW seul : mask 0, hItem 8, state 16, stateMask 20.
        internal void PoserEtat(TreeNode n, int etat, int masque)
        {
            IntPtr it = Tampon.Zero(56);
            try
            {
                Marshal.WriteInt32(it, 0, 0x8 | 0x10);
                Marshal.WriteIntPtr(it, 8, n._h);
                Marshal.WriteInt32(it, 16, etat);
                Marshal.WriteInt32(it, 20, masque);
                _ecriture = true;
                try { Natif.SendMessageW(Handle, 0x113F, IntPtr.Zero, it); }
                finally { _ecriture = false; }
            }
            finally { Marshal.FreeHGlobal(it); }
        }

        internal void SignalerCoche(TreeNode n) { OnAfterCheck(new TreeViewEventArgs(n, TreeViewAction.Unknown)); }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _parPoignee.Clear();
            if (_images != null) Natif.Envoyer(Handle, 0x1109, 0, _images.Handle.ToInt64());
            if (_etats != null) Natif.Envoyer(Handle, 0x1109, 2, _etats.Handle.ToInt64());
            if (_hauteur > 0) Natif.Envoyer(Handle, 0x111B, _hauteur, 0);
            for (int i = 0; i < _racines.Count; i++) Inserer(_racines[i], i);
            if (_choisi != null && _choisi._h != IntPtr.Zero) Natif.Envoyer(Handle, 0x110B, 9, _choisi._h.ToInt64());
        }

        protected override void OnHandleDestroyed(EventArgs e)
        {
            TreeNode choisi = _choisi;
            foreach (TreeNode n in _racines) Memoriser(n);
            _parPoignee.Clear();
            _choisi = choisi;
            base.OnHandleDestroyed(e);
        }

        private void Memoriser(TreeNode n)
        {
            n.DeplieMemoire = n.IsExpanded;
            n._h = IntPtr.Zero;
            foreach (TreeNode e in n._enfants) Memoriser(e);
        }

        public void BeginUpdate() { _miseAJour++; if (IsHandleCreated && _miseAJour == 1) Natif.Envoyer(Handle, 0x000B, 0, 0); }
        public void EndUpdate() { if (_miseAJour > 0 && --_miseAJour == 0 && IsHandleCreated) { Natif.Envoyer(Handle, 0x000B, 1, 0); Invalidate(); } }

        public void ExpandAll() { foreach (TreeNode n in _racines) n.ExpandAll(); }
        public void CollapseAll() { foreach (TreeNode n in _racines) n.Collapse(false); }
        public int GetNodeCount(bool includeSubTrees) { int n = _racines.Count; if (includeSubTrees) foreach (TreeNode e in _racines) n += e.GetNodeCount(true); return n; }
        public void Sort() { }

        public TreeNode GetNodeAt(Point pt) { return GetNodeAt(pt.X, pt.Y); }
        public TreeNode GetNodeAt(int x, int y) { return HitTest(x, y).Node; }
        public TreeViewHitTestInfo HitTest(Point pt) { return HitTest(pt.X, pt.Y); }

        // TVHITTESTINFO (24 octets) : pt 0, flags 8, hItem 16. TVHT_ONITEMICON
        // 2, ONITEMLABEL 4, ONITEMINDENT 8, ONITEMBUTTON 16, ONITEMRIGHT 32,
        // ONITEMSTATEICON 64.
        public TreeViewHitTestInfo HitTest(int x, int y)
        {
            if (!IsHandleCreated) return new TreeViewHitTestInfo(null, TreeViewHitTestLocations.None);
            IntPtr h = Tampon.Zero(24);
            try
            {
                Marshal.WriteInt32(h, 0, x);
                Marshal.WriteInt32(h, 4, y);
                IntPtr item = Natif.SendMessageW(Handle, 0x1111, IntPtr.Zero, h);
                if (item == IntPtr.Zero) item = Marshal.ReadIntPtr(h, 16);
                int f = Marshal.ReadInt32(h, 8);
                TreeNode n;
                if (item == IntPtr.Zero || !_parPoignee.TryGetValue(item, out n)) return new TreeViewHitTestInfo(null, (TreeViewHitTestLocations)(f == 0 ? 1 : f));
                return new TreeViewHitTestInfo(n, (TreeViewHitTestLocations)(f == 0 ? 4 : f));
            }
            finally { Marshal.FreeHGlobal(h); }
        }

        private TreeNode Noeud(IntPtr h)
        {
            TreeNode n;
            return h != IntPtr.Zero && _parPoignee.TryGetValue(h, out n) ? n : null;
        }

        // NMTREEVIEWW : action 24, itemOld (TVITEMW) à 32, itemNew à 88
        // (hItem à 96). TVE_COLLAPSE 1, TVE_EXPAND 2.
        internal override void NotificationRecue(ref Message m)
        {
            IntPtr p = m.LParam;
            int code = Marshal.ReadInt32(p, 16);
            switch (code)
            {
                case -450: case -401: // TVN_SELCHANGINGW/A
                    {
                        if (_ecriture) break;
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 96));
                        TreeViewCancelEventArgs a = new TreeViewCancelEventArgs(n, false, Action(Marshal.ReadInt32(p, 24)));
                        OnBeforeSelect(a);
                        m.Result = new IntPtr(a.Cancel ? 1 : 0);
                        break;
                    }
                case -451: case -402: // TVN_SELCHANGEDW/A
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 96));
                        _choisi = n;
                        OnAfterSelect(new TreeViewEventArgs(n, Action(Marshal.ReadInt32(p, 24))));
                        break;
                    }
                case -454: case -405: // TVN_ITEMEXPANDINGW/A
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 96));
                        if (n == null) break;
                        bool deplie = (Marshal.ReadInt32(p, 24) & 3) == 2 || ((Marshal.ReadInt32(p, 24) & 3) == 3 && !n.IsExpanded);
                        TreeViewCancelEventArgs a = new TreeViewCancelEventArgs(n, false, deplie ? TreeViewAction.Expand : TreeViewAction.Collapse);
                        if (deplie) OnBeforeExpand(a); else OnBeforeCollapse(a);
                        m.Result = new IntPtr(a.Cancel ? 1 : 0);
                        break;
                    }
                case -455: case -406: // TVN_ITEMEXPANDEDW/A
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 96));
                        if (n == null) break;
                        bool deplie = n.IsExpanded;
                        n.DeplieMemoire = deplie;
                        TreeViewEventArgs a = new TreeViewEventArgs(n, deplie ? TreeViewAction.Expand : TreeViewAction.Collapse);
                        if (deplie) OnAfterExpand(a); else OnAfterCollapse(a);
                        break;
                    }
                case -456: case -457: // TVN_BEGINDRAGW, TVN_BEGINRDRAGW
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 96));
                        if (n != null) OnItemDrag(new ItemDragEventArgs(code == -456 ? MouseButtons.Left : MouseButtons.Right, n));
                        break;
                    }
                case -459: // TVN_BEGINLABELEDITW : NMTVDISPINFOW, TVITEMW à 24 (hItem à 32)
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 32));
                        NodeLabelEditEventArgs a = new NodeLabelEditEventArgs(n);
                        OnBeforeLabelEdit(a);
                        m.Result = new IntPtr(a.CancelEdit ? 1 : 0);
                        break;
                    }
                case -460: // TVN_ENDLABELEDITW : pszText à 24 + 24
                    {
                        TreeNode n = Noeud(Marshal.ReadIntPtr(p, 32));
                        IntPtr t = Marshal.ReadIntPtr(p, 48);
                        string texte = t == IntPtr.Zero ? null : Marshal.PtrToStringUni(t);
                        NodeLabelEditEventArgs a = new NodeLabelEditEventArgs(n, texte);
                        OnAfterLabelEdit(a);
                        if (!a.CancelEdit && texte != null && n != null) n.Text = texte;
                        m.Result = new IntPtr(!a.CancelEdit && texte != null ? 1 : 0);
                        break;
                    }
                case -2: case -5: case -3: // NM_CLICK, NM_RCLICK, NM_DBLCLK
                    {
                        Point pt = PointToClient(Cursor.Position);
                        TreeNode n = GetNodeAt(pt);
                        MouseButtons b = code == -5 ? MouseButtons.Right : MouseButtons.Left;
                        if (n != null)
                        {
                            TreeNodeMouseClickEventArgs a = new TreeNodeMouseClickEventArgs(n, b, code == -3 ? 2 : 1, pt.X, pt.Y);
                            if (code == -3) OnNodeMouseDoubleClick(a); else OnNodeMouseClick(a);
                        }
                        if (code == -3) OnDoubleClick(EventArgs.Empty);
                        else OnClick(EventArgs.Empty);
                        break;
                    }
            }
        }

        private static TreeViewAction Action(int a) { return a == 1 ? TreeViewAction.ByMouse : a == 2 ? TreeViewAction.ByKeyboard : TreeViewAction.Unknown; }

        protected virtual void OnBeforeSelect(TreeViewCancelEventArgs e) { TreeViewCancelEventHandler h = BeforeSelect; if (h != null) h(this, e); }
        protected virtual void OnAfterSelect(TreeViewEventArgs e) { TreeViewEventHandler h = AfterSelect; if (h != null) h(this, e); }
        protected virtual void OnBeforeExpand(TreeViewCancelEventArgs e) { TreeViewCancelEventHandler h = BeforeExpand; if (h != null) h(this, e); }
        protected virtual void OnAfterExpand(TreeViewEventArgs e) { TreeViewEventHandler h = AfterExpand; if (h != null) h(this, e); }
        protected virtual void OnBeforeCollapse(TreeViewCancelEventArgs e) { TreeViewCancelEventHandler h = BeforeCollapse; if (h != null) h(this, e); }
        protected virtual void OnAfterCollapse(TreeViewEventArgs e) { TreeViewEventHandler h = AfterCollapse; if (h != null) h(this, e); }
        protected virtual void OnBeforeCheck(TreeViewCancelEventArgs e) { TreeViewCancelEventHandler h = BeforeCheck; if (h != null) h(this, e); }
        protected virtual void OnAfterCheck(TreeViewEventArgs e) { TreeViewEventHandler h = AfterCheck; if (h != null) h(this, e); }
        protected virtual void OnItemDrag(ItemDragEventArgs e) { ItemDragEventHandler h = ItemDrag; if (h != null) h(this, e); }
        protected virtual void OnNodeMouseClick(TreeNodeMouseClickEventArgs e) { TreeNodeMouseClickEventHandler h = NodeMouseClick; if (h != null) h(this, e); }
        protected virtual void OnNodeMouseDoubleClick(TreeNodeMouseClickEventArgs e) { TreeNodeMouseClickEventHandler h = NodeMouseDoubleClick; if (h != null) h(this, e); }
        protected virtual void OnBeforeLabelEdit(NodeLabelEditEventArgs e) { NodeLabelEditEventHandler h = BeforeLabelEdit; if (h != null) h(this, e); }
        protected virtual void OnAfterLabelEdit(NodeLabelEditEventArgs e) { NodeLabelEditEventHandler h = AfterLabelEdit; if (h != null) h(this, e); }

        protected override void OnKeyDown(KeyEventArgs e) { base.OnKeyDown(e); }
        protected override void OnKeyUp(KeyEventArgs e) { base.OnKeyUp(e); }

        public override string ToString() { return base.ToString() + ", Nodes.Count: " + _racines.Count; }
    }

    // ── TabControl et TabPage ──

    public class TabPage : Panel
    {
        private int _image = -1;
        private string _cleImage = "", _bulle = "";

        public TabPage() { }
        public TabPage(string text) { Text = text; }

        public int ImageIndex { get { return _image; } set { _image = value; TabControl t = Parent as TabControl; if (t != null) t.PousserOnglet(this); } }
        public string ImageKey { get { return _cleImage; } set { _cleImage = value ?? ""; } }
        public string ToolTipText { get { return _bulle; } set { _bulle = value ?? ""; } }
        public bool UseVisualStyleBackColor { get; set; }

        public override string Text
        {
            get { return base.Text; }
            set { base.Text = value; TabControl t = Parent as TabControl; if (t != null) t.PousserOnglet(this); }
        }

        public static TabPage GetTabPageOfComponent(object comp)
        {
            Control c = comp as Control;
            while (c != null && !(c is TabPage)) c = c.Parent;
            return (TabPage)c;
        }

        public override string ToString() { return "TabPage: {" + Text + "}"; }
    }

    public class TabControl : Control
    {
        public class TabPageCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly TabControl _p;
            public TabPageCollection(TabControl owner) { _p = owner; }

            public virtual TabPage this[int index] { get { return _p._pages[index]; } set { RemoveAt(index); Insert(index, value); } }
            public virtual TabPage this[string key] { get { foreach (TabPage t in _p._pages) if (string.Equals(t.Name, key, StringComparison.OrdinalIgnoreCase)) return t; return null; } }
            object IList.this[int index] { get { return _p._pages[index]; } set { this[index] = (TabPage)value; } }
            public int Count { get { return _p._pages.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }
            public void Add(TabPage value) { _p.Controls.Add(value); }
            public void Add(string text) { Add(new TabPage(text)); }
            public void Add(string key, string text) { TabPage t = new TabPage(text); t.Name = key; Add(t); }
            public void Add(string key, string text, int imageIndex) { TabPage t = new TabPage(text); t.Name = key; t.ImageIndex = imageIndex; Add(t); }
            int IList.Add(object value) { Add((TabPage)value); return _p._pages.Count - 1; }
            public void AddRange(TabPage[] pages) { foreach (TabPage t in pages) Add(t); }
            public void Insert(int index, TabPage tabPage) { _p._insertion = index; try { _p.Controls.Add(tabPage); } finally { _p._insertion = -1; } }
            public void Insert(int index, string text) { Insert(index, new TabPage(text)); }
            public virtual void Clear() { foreach (TabPage t in _p._pages.ToArray()) _p.Controls.Remove(t); }
            public bool Contains(TabPage page) { return _p._pages.Contains(page); }
            public virtual bool ContainsKey(string key) { return this[key] != null; }
            public int IndexOf(TabPage page) { return _p._pages.IndexOf(page); }
            public virtual int IndexOfKey(string key) { TabPage t = this[key]; return t == null ? -1 : _p._pages.IndexOf(t); }
            public void Remove(TabPage value) { _p.Controls.Remove(value); }
            public void RemoveAt(int index) { _p.Controls.Remove(_p._pages[index]); }
            public virtual void RemoveByKey(string key) { TabPage t = this[key]; if (t != null) Remove(t); }
            public void CopyTo(Array dest, int index) { for (int i = 0; i < _p._pages.Count; i++) dest.SetValue(_p._pages[i], index + i); }
            public IEnumerator GetEnumerator() { return new List<object>(_p._pages.ToArray()).GetEnumerator(); }
        }

        internal readonly List<TabPage> _pages = new List<TabPage>();
        internal int _insertion = -1;
        private int _choisi = -1;
        private ImageList _images;
        private Size _tailleOnglet = Size.Empty;
        private TabAlignment _alignement;
        private TabAppearance _apparence;
        private TabSizeMode _mode;
        private bool _multiligne, _bulles, _rtl, _ecriture;
        private Point _marge = new Point(6, 3);

        public event EventHandler SelectedIndexChanged;
        public event TabControlCancelEventHandler Selecting, Deselecting;
        public event TabControlEventHandler Selected, Deselected;
        public event DrawItemEventHandler DrawItem;

        public TabControl() { SetStyle(ControlStyles.UserPaint, false); }

        protected override Size DefaultSize { get { return new Size(200, 100); } }

        internal override string ClasseFenetre { get { return "SysTabControl32"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // TCS_BOTTOM 2, TCS_VERTICAL 0x80 (+ TCS_RIGHT 2), TCS_BUTTONS 0x100,
        // TCS_FLATBUTTONS 8, TCS_MULTILINE 0x200, TCS_FIXEDWIDTH 0x400,
        // TCS_RAGGEDRIGHT 0x800, TCS_TOOLTIPS 0x4000.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre;
                if (_alignement == TabAlignment.Bottom) s |= 2;
                else if (_alignement == TabAlignment.Left) s |= 0x80 | 0x200;
                else if (_alignement == TabAlignment.Right) s |= 0x80 | 2 | 0x200;
                if (_apparence == TabAppearance.Buttons) s |= 0x100;
                else if (_apparence == TabAppearance.FlatButtons) s |= 0x100 | 8;
                if (_multiligne) s |= 0x200;
                if (_mode == TabSizeMode.Fixed) s |= 0x400;
                else if (_mode == TabSizeMode.Normal) s |= 0x800;
                if (_bulles) s |= 0x4000;
                return s;
            }
        }

        public TabPageCollection TabPages { get { return new TabPageCollection(this); } }
        public int TabCount { get { return _pages.Count; } }
        public int RowCount { get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x132C, 0, 0).ToInt64() : 1; } }
        public bool Multiline { get { return _multiligne; } set { _multiligne = value; if (IsHandleCreated) RecreateHandle(); } }
        public bool ShowToolTips { get { return _bulles; } set { _bulles = value; } }
        public bool HotTrack { get; set; }
        public virtual bool RightToLeftLayout { get { return _rtl; } set { _rtl = value; } }
        public TabAlignment Alignment { get { return _alignement; } set { _alignement = value; if (IsHandleCreated) RecreateHandle(); } }
        public TabAppearance Appearance { get { return _apparence; } set { _apparence = value; if (IsHandleCreated) RecreateHandle(); } }
        public TabSizeMode SizeMode { get { return _mode; } set { _mode = value; if (IsHandleCreated) RecreateHandle(); } }
        public TabDrawMode DrawMode { get; set; }
        public Point Padding2 { get { return _marge; } set { _marge = value; } }

        public new Point Padding { get { return _marge; } set { _marge = value; } }

        public ImageList ImageList
        {
            get { return _images; }
            set { _images = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x1303, 0, value != null ? value.Handle.ToInt64() : 0); }
        }

        // TCM_SETITEMSIZE (0x1329) : MAKELPARAM(largeur, hauteur).
        public Size ItemSize
        {
            get
            {
                if (!_tailleOnglet.IsEmpty) return _tailleOnglet;
                if (IsHandleCreated && _pages.Count > 0) { Rectangle r = GetTabRect(0); return r.Size; }
                return new Size(0, Font.Height + 7);
            }
            set
            {
                _tailleOnglet = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x1329, 0, (value.Height << 16) | (value.Width & 0xFFFF));
            }
        }

        public int SelectedIndex
        {
            get { return IsHandleCreated ? (int)Natif.Envoyer(Handle, 0x130B, 0, 0).ToInt64() : _choisi; } // TCM_GETCURSEL
            set
            {
                if (value < -1) throw new ArgumentOutOfRangeException("SelectedIndex");
                if (value >= _pages.Count) return;
                int avant = SelectedIndex;
                if (avant == value) return;
                TabPage ancienne = avant >= 0 && avant < _pages.Count ? _pages[avant] : null;
                TabPage nouvelle = value >= 0 ? _pages[value] : null;
                if (ancienne != null)
                {
                    TabControlCancelEventArgs d = new TabControlCancelEventArgs(ancienne, avant, false, TabControlAction.Deselecting);
                    OnDeselecting(d);
                    if (d.Cancel) return;
                }
                if (nouvelle != null)
                {
                    TabControlCancelEventArgs s = new TabControlCancelEventArgs(nouvelle, value, false, TabControlAction.Selecting);
                    OnSelecting(s);
                    if (s.Cancel) return;
                }
                _choisi = value;
                if (IsHandleCreated)
                {
                    _ecriture = true;
                    try { Natif.Envoyer(Handle, 0x130C, value, 0); } // TCM_SETCURSEL
                    finally { _ecriture = false; }
                }
                MontrerPage();
                if (ancienne != null) OnDeselected(new TabControlEventArgs(ancienne, avant, TabControlAction.Deselected));
                if (nouvelle != null) OnSelected(new TabControlEventArgs(nouvelle, value, TabControlAction.Selected));
                OnSelectedIndexChanged(EventArgs.Empty);
            }
        }

        public TabPage SelectedTab
        {
            get { int i = SelectedIndex; return i >= 0 && i < _pages.Count ? _pages[i] : null; }
            set { int i = _pages.IndexOf(value); if (i >= 0) SelectedIndex = i; }
        }

        public void SelectTab(int index) { SelectedIndex = index; }
        public void SelectTab(TabPage tabPage) { SelectedTab = tabPage; }
        public void SelectTab(string tabPageName) { SelectedTab = TabPages[tabPageName]; }
        public void DeselectTab(int index) { if (index + 1 < _pages.Count) SelectedIndex = index + 1; }

        public Control GetControl(int index) { return _pages[index]; }
        public TabPage[] GetTabPagesArray() { return _pages.ToArray(); }

        // TCM_GETITEMRECT (0x130A).
        public Rectangle GetTabRect(int index)
        {
            if (index < 0 || index >= _pages.Count) throw new ArgumentOutOfRangeException("index");
            if (!IsHandleCreated) return Rectangle.Empty;
            IntPtr r = Tampon.Zero(16);
            try
            {
                Natif.SendMessageW(Handle, 0x130A, new IntPtr(index), r);
                return Natif.LireRect(r, 0);
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        // TCM_ADJUSTRECT (0x1328), wParam faux : de la fenêtre à la zone utile.
        public override Rectangle DisplayRectangle
        {
            get
            {
                Size s = ClientSize;
                if (!IsHandleCreated) return new Rectangle(4, Font.Height + 10, Math.Max(0, s.Width - 8), Math.Max(0, s.Height - Font.Height - 14));
                IntPtr r = Tampon.Zero(16);
                try
                {
                    Marshal.WriteInt32(r, 8, s.Width);
                    Marshal.WriteInt32(r, 12, s.Height);
                    Natif.SendMessageW(Handle, 0x1328, IntPtr.Zero, r);
                    Rectangle z = Natif.LireRect(r, 0);
                    return new Rectangle(z.X, z.Y, Math.Max(0, z.Width), Math.Max(0, z.Height));
                }
                finally { Marshal.FreeHGlobal(r); }
            }
        }

        // TCITEMW (40 octets) : mask 0, pszText 16, iImage 28.
        private void EcrireOnglet(int index, TabPage t, int message)
        {
            IntPtr it = Tampon.Zero(40);
            IntPtr texte = Marshal.StringToHGlobalUni(t.Text);
            try
            {
                Marshal.WriteInt32(it, 0, 0x1 | 0x2);
                Marshal.WriteIntPtr(it, 16, texte);
                Marshal.WriteInt32(it, 28, t.ImageIndex);
                Natif.SendMessageW(Handle, message, new IntPtr(index), it);
            }
            finally { Marshal.FreeHGlobal(texte); Marshal.FreeHGlobal(it); }
        }

        internal void PousserOnglet(TabPage t)
        {
            int i = _pages.IndexOf(t);
            if (i >= 0 && IsHandleCreated) EcrireOnglet(i, t, 0x133D); // TCM_SETITEMW
        }

        protected override void OnControlAdded(ControlEventArgs e)
        {
            TabPage t = e.Control as TabPage;
            if (t != null)
            {
                int i = _insertion >= 0 && _insertion <= _pages.Count ? _insertion : _pages.Count;
                _pages.Insert(i, t);
                t.Visible = false;
                if (IsHandleCreated)
                {
                    _ecriture = true;
                    try { EcrireOnglet(i, t, 0x133E); } // TCM_INSERTITEMW
                    finally { _ecriture = false; }
                }
                if (_choisi < 0) _choisi = 0;
                else if (i <= _choisi && _pages.Count > 1) _choisi++;
                MontrerPage();
            }
            base.OnControlAdded(e);
        }

        protected override void OnControlRemoved(ControlEventArgs e)
        {
            TabPage t = e.Control as TabPage;
            int i = t != null ? _pages.IndexOf(t) : -1;
            if (i >= 0)
            {
                _pages.RemoveAt(i);
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x1308, i, 0); // TCM_DELETEITEM
                if (_choisi >= _pages.Count) _choisi = _pages.Count - 1;
                else if (i < _choisi) _choisi--;
                if (IsHandleCreated && _choisi >= 0) Natif.Envoyer(Handle, 0x130C, _choisi, 0);
                MontrerPage();
            }
            base.OnControlRemoved(e);
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            if (_images != null) Natif.Envoyer(Handle, 0x1303, 0, _images.Handle.ToInt64());
            if (!_tailleOnglet.IsEmpty) Natif.Envoyer(Handle, 0x1329, 0, (_tailleOnglet.Height << 16) | (_tailleOnglet.Width & 0xFFFF));
            _ecriture = true;
            try
            {
                for (int i = 0; i < _pages.Count; i++) EcrireOnglet(i, _pages[i], 0x133E);
                if (_choisi >= 0) Natif.Envoyer(Handle, 0x130C, _choisi, 0);
            }
            finally { _ecriture = false; }
            MontrerPage();
        }

        // Seule la page choisie est visible, à la place de la zone utile.
        private bool _placement;

        private void MontrerPage()
        {
            // Poser une page relance la mise en page du parent : une seule
            // passe à la fois.
            if (_placement) return;
            _placement = true;
            try
            {
                int c = _choisi;
                Rectangle zone = DisplayRectangle;
                for (int i = 0; i < _pages.Count; i++)
                {
                    TabPage t = _pages[i];
                    if (i == c)
                    {
                        if (t.Bounds != zone) t.Bounds = zone;
                        if (!t.Visible) { t.Visible = true; t.BringToFront(); }
                    }
                    else if (t.Visible) t.Visible = false;
                }
            }
            finally { _placement = false; }
        }

        protected override void OnResize(EventArgs e) { base.OnResize(e); MontrerPage(); }
        protected override void OnLayout(LayoutEventArgs e) { MontrerPage(); }

        // TCN_SELCHANGE -551, TCN_SELCHANGING -552.
        internal override void NotificationRecue(ref Message m)
        {
            int code = Marshal.ReadInt32(m.LParam, 16);
            if (_ecriture) return;
            if (code == -552)
            {
                int avant = _choisi;
                if (avant >= 0 && avant < _pages.Count)
                {
                    TabControlCancelEventArgs d = new TabControlCancelEventArgs(_pages[avant], avant, false, TabControlAction.Deselecting);
                    OnDeselecting(d);
                    m.Result = new IntPtr(d.Cancel ? 1 : 0);
                }
            }
            else if (code == -551)
            {
                int avant = _choisi;
                int nouveau = (int)Natif.Envoyer(Handle, 0x130B, 0, 0).ToInt64();
                TabPage p = nouveau >= 0 && nouveau < _pages.Count ? _pages[nouveau] : null;
                if (p != null)
                {
                    TabControlCancelEventArgs s = new TabControlCancelEventArgs(p, nouveau, false, TabControlAction.Selecting);
                    OnSelecting(s);
                    if (s.Cancel)
                    {
                        _ecriture = true;
                        try { Natif.Envoyer(Handle, 0x130C, avant, 0); } finally { _ecriture = false; }
                        return;
                    }
                }
                _choisi = nouveau;
                MontrerPage();
                if (avant >= 0 && avant < _pages.Count) OnDeselected(new TabControlEventArgs(_pages[avant], avant, TabControlAction.Deselected));
                if (p != null) OnSelected(new TabControlEventArgs(p, nouveau, TabControlAction.Selected));
                OnSelectedIndexChanged(EventArgs.Empty);
            }
        }

        protected virtual void OnSelectedIndexChanged(EventArgs e) { EventHandler h = SelectedIndexChanged; if (h != null) h(this, e); }
        protected virtual void OnSelecting(TabControlCancelEventArgs e) { TabControlCancelEventHandler h = Selecting; if (h != null) h(this, e); }
        protected virtual void OnDeselecting(TabControlCancelEventArgs e) { TabControlCancelEventHandler h = Deselecting; if (h != null) h(this, e); }
        protected virtual void OnSelected(TabControlEventArgs e) { TabControlEventHandler h = Selected; if (h != null) h(this, e); }
        protected virtual void OnDeselected(TabControlEventArgs e) { TabControlEventHandler h = Deselected; if (h != null) h(this, e); }
        protected virtual void OnDrawItem(DrawItemEventArgs e) { DrawItemEventHandler h = DrawItem; if (h != null) h(this, e); }

        protected override void Dispose(bool disposing) { base.Dispose(disposing); }

        public override string ToString() { return base.ToString() + ", TabPages.Count: " + _pages.Count; }
    }

    // ── RichTextBox : RICHEDIT50W ──

    public class RichTextBox : TextBoxBase
    {
        private bool _detecterUrl = true, _selectionMot, _raccourcisRiches = true;
        private RichTextBoxScrollBars _barres = RichTextBoxScrollBars.Both;
        private float _zoom = 1f;

        public event LinkClickedEventHandler LinkClicked;
        public event EventHandler SelectionChanged, HScroll, VScroll;
        public event ContentsResizedEventHandler ContentsResized;

        public RichTextBox()
        {
            _multiligne = true;
            SetStyle(ControlStyles.FixedHeight, false);
        }

        protected override Size DefaultSize { get { return new Size(100, 96); } }

        internal override string ClasseFenetre { get { return "RICHEDIT50W"; } }

        // ES_MULTILINE 4, ES_AUTOVSCROLL 0x40, ES_AUTOHSCROLL 0x80, ES_WANTRETURN 0x1000 ;
        // ES_DISABLENOSCROLL 0x2000 pour les barres forcées ; WS_VSCROLL / WS_HSCROLL.
        internal override int StyleTexte
        {
            get
            {
                int s = 0x1000;
                if (((int)_barres & 2) != 0) s |= 0x00200000;
                if (((int)_barres & 1) != 0 && !_retourLigne) s |= 0x00100000;
                if (((int)_barres & 16) != 0) s |= 0x2000;
                return s;
            }
        }

        protected override CreateParams CreateParams { get { return base.CreateParams; } }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            // ENM_CHANGE 1, ENM_SCROLL 4, ENM_SELCHANGE 0x80000, ENM_LINK 0x4000000.
            Natif.Envoyer(Handle, 0x0445, 0, 1 | 4 | 0x80000 | 0x4000000);
            Natif.Envoyer(Handle, 0x045B, _detecterUrl ? 1 : 0, 0); // EM_AUTOURLDETECT
            if (TexteCache.StartsWith("{\\rtf", StringComparison.Ordinal)) Rtf = TexteCache;
        }

        public bool DetectUrls
        {
            get { return _detecterUrl; }
            set { _detecterUrl = value; if (IsHandleCreated) Natif.Envoyer(Handle, 0x045B, value ? 1 : 0, 0); }
        }

        public bool AutoWordSelection { get { return _selectionMot; } set { _selectionMot = value; } }
        public bool RichTextShortcutsEnabled { get { return _raccourcisRiches; } set { _raccourcisRiches = value; } }
        public bool EnableAutoDragDrop { get; set; }
        public bool ShowSelectionMargin { get; set; }
        public int BulletIndent { get; set; }
        public int RightMargin { get; set; }

        public RichTextBoxScrollBars ScrollBars
        {
            get { return _barres; }
            set { if (_barres == value) return; _barres = value; Recreer(); }
        }

        public float ZoomFactor
        {
            get { return _zoom; }
            set
            {
                if (value <= 0.015625f || value >= 64f) throw new ArgumentOutOfRangeException("ZoomFactor");
                _zoom = value;
                if (IsHandleCreated) Natif.Envoyer(Handle, 0x04E1, (int)(value * 100), 100); // EM_SETZOOM
            }
        }

        public bool CanRedo { get { return IsHandleCreated && Natif.Envoyer(Handle, 0x0455, 0, 0) != IntPtr.Zero; } }
        public void Redo() { if (IsHandleCreated) Natif.Envoyer(Handle, 0x0454, 0, 0); }

        public new void Paste() { base.Paste(); }

        public override string Text
        {
            get { return base.Text; }
            set
            {
                string v = value ?? "";
                if (v.StartsWith("{\\rtf", StringComparison.Ordinal)) { Rtf = v; return; }
                base.Text = v;
            }
        }

        // ── RTF par EM_STREAMIN / EM_STREAMOUT (SF_RTF 2, SF_TEXT 1,
        // SFF_SELECTION 0x8000). EDITSTREAM : dwCookie 0, dwError 8,
        // pfnCallback 16. Le rappel reçoit (cookie, tampon, taille, *lus).

        private delegate int RappelFlux(IntPtr cookie, IntPtr tampon, int taille, IntPtr lus);

        // EDITSTREAM est déclarée en pack(4) : dwCookie 0, dwError 8,
        // pfnCallback 12 (20 octets en x64).
        [StructLayout(LayoutKind.Sequential, Pack = 4)]
        private struct EditStream
        {
            public IntPtr Cookie;
            public int Erreur;
            public RappelFlux Rappel;
        }

        // Un seul rappel pour toutes les instances : les portes vers le code
        // natif sont comptées, en créer une par transfert les épuiserait.
        // Le transfert en cours est désigné par le cookie.
        private static readonly RappelFlux s_rappel = new RappelFlux(Rappel);
        private static readonly Dictionary<long, Transfert> s_transferts = new Dictionary<long, Transfert>();
        private static long s_prochain;

        private sealed class Transfert
        {
            public byte[] Source;
            public int Position;
            public bool Entree;
            public readonly List<byte> Recus = new List<byte>();
        }

        private static int Rappel(IntPtr cookie, IntPtr tampon, int taille, IntPtr lus)
        {
            Transfert t;
            lock (s_transferts) if (!s_transferts.TryGetValue(cookie.ToInt64(), out t)) return 1;
            if (t.Entree)
            {
                int n = Math.Min(taille, t.Source.Length - t.Position);
                if (n > 0) Marshal.Copy(t.Source, t.Position, tampon, n);
                t.Position += n;
                Marshal.WriteInt32(lus, 0, n);
                return 0;
            }
            byte[] b = new byte[taille];
            Marshal.Copy(tampon, b, 0, taille);
            t.Recus.AddRange(b);
            Marshal.WriteInt32(lus, 0, taille);
            return 0;
        }

        private void Flux(int message, int drapeaux, Transfert t)
        {
            long id;
            lock (s_transferts) { id = ++s_prochain; s_transferts[id] = t; }
            IntPtr es = Tampon.Zero(24);
            try
            {
                EditStream e = new EditStream();
                e.Cookie = new IntPtr(id);
                e.Erreur = 0;
                e.Rappel = s_rappel;
                Marshal.StructureToPtr(e, es, false);
                Natif.SendMessageW(Handle, message, new IntPtr(drapeaux), es);
            }
            finally
            {
                Marshal.FreeHGlobal(es);
                lock (s_transferts) s_transferts.Remove(id);
            }
        }

        private void Entrer(string rtf, int drapeaux)
        {
            if (!IsHandleCreated) { base.Text = rtf; return; }
            Transfert t = new Transfert();
            t.Entree = true;
            t.Source = Encoding.UTF8.GetBytes(rtf);
            Flux(0x0449, drapeaux, t);
            SynchroniserTexte();
            OnTextChanged(EventArgs.Empty);
        }

        private string Sortir(int drapeaux)
        {
            if (!IsHandleCreated) return Rtf0(TexteCache);
            Transfert t = new Transfert();
            Flux(0x044A, drapeaux, t);
            return Encoding.UTF8.GetString(t.Recus.ToArray());
        }

        // RTF minimal d'un texte brut (caractères hors ASCII en \uN?).
        private static string Rtf0(string texte)
        {
            StringBuilder sb = new StringBuilder("{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Sans;}}\\f0\\fs18 ");
            string t = texte ?? "";
            for (int i = 0; i < t.Length; i++)
            {
                char c = t[i];
                if (c == '\\' || c == '{' || c == '}') sb.Append('\\').Append(c);
                else if (c == '\n') sb.Append("\\par\r\n");
                else if (c == '\r') { }
                else if (c == '\t') sb.Append("\\tab ");
                else if (c > 127) sb.Append("\\u").Append((int)(short)c).Append('?');
                else sb.Append(c);
            }
            return sb.Append('}').ToString();
        }

        public string Rtf
        {
            get { string r = Sortir(2); return r.StartsWith("{\\rtf", StringComparison.Ordinal) ? r : Rtf0(Text); }
            set { Entrer(value ?? "", 2); }
        }

        public string SelectedRtf
        {
            get { string r = Sortir(2 | 0x8000); return r.StartsWith("{\\rtf", StringComparison.Ordinal) ? r : Rtf0(SelectedText); }
            set { Entrer(value ?? "", 2 | 0x8000); }
        }

        public void LoadFile(string path) { LoadFile(path, RichTextBoxStreamType.RichText); }

        public void LoadFile(string path, RichTextBoxStreamType fileType)
        {
            string t = System.IO.File.ReadAllText(path);
            if (fileType == RichTextBoxStreamType.RichText || fileType == RichTextBoxStreamType.RichNoOleObjs) Rtf = t; else Text = t;
        }

        public void LoadFile(System.IO.Stream data, RichTextBoxStreamType fileType)
        {
            string t = new System.IO.StreamReader(data).ReadToEnd();
            if (fileType == RichTextBoxStreamType.RichText || fileType == RichTextBoxStreamType.RichNoOleObjs) Rtf = t; else Text = t;
        }

        public void SaveFile(string path) { SaveFile(path, RichTextBoxStreamType.RichText); }

        public void SaveFile(string path, RichTextBoxStreamType fileType)
        {
            System.IO.File.WriteAllText(path, fileType == RichTextBoxStreamType.RichText || fileType == RichTextBoxStreamType.RichNoOleObjs ? Rtf : Text);
        }

        // ── Mise en forme de la sélection : CHARFORMAT2W (116 octets) :
        // cbSize 0, dwMask 4, dwEffects 8, yHeight 12, yOffset 16,
        // crTextColor 20, bCharSet 24, bPitchAndFamily 25, szFaceName 26
        // (32 caractères), wWeight 90, sSpacing 92, crBackColor 96.
        // CFM_BOLD 1, ITALIC 2, UNDERLINE 4, STRIKEOUT 8, COLOR 0x40000000,
        // FACE 0x20000000, SIZE 0x80000000, BACKCOLOR 0x04000000 ;
        // CFE_AUTOCOLOR 0x40000000, CFE_AUTOBACKCOLOR 0x04000000.
        // EM_SETCHARFORMAT (0x444) / EM_GETCHARFORMAT (0x43A), SCF_SELECTION 1.

        private IntPtr LireFormat()
        {
            IntPtr cf = Tampon.Zero(116);
            Marshal.WriteInt32(cf, 0, 116);
            if (IsHandleCreated) Natif.SendMessageW(Handle, 0x043A, new IntPtr(1), cf);
            return cf;
        }

        private IntPtr NouveauFormat(int masque)
        {
            IntPtr cf = Tampon.Zero(116);
            Marshal.WriteInt32(cf, 0, 116);
            Marshal.WriteInt32(cf, 4, masque);
            return cf;
        }

        private void EcrireFormat(IntPtr cf)
        {
            try { if (IsHandleCreated) Natif.SendMessageW(Handle, 0x0444, new IntPtr(1), cf); }
            finally { Marshal.FreeHGlobal(cf); }
        }

        public Color SelectionColor
        {
            get
            {
                IntPtr cf = LireFormat();
                try
                {
                    if ((Marshal.ReadInt32(cf, 8) & 0x40000000) != 0 || !IsHandleCreated) return ForeColor;
                    return ColorTranslator.FromWin32(Marshal.ReadInt32(cf, 20));
                }
                finally { Marshal.FreeHGlobal(cf); }
            }
            set { IntPtr cf = NouveauFormat(0x40000000); Marshal.WriteInt32(cf, 20, ColorTranslator.ToWin32(value)); EcrireFormat(cf); }
        }

        public Color SelectionBackColor
        {
            get
            {
                IntPtr cf = LireFormat();
                try
                {
                    if ((Marshal.ReadInt32(cf, 8) & 0x04000000) != 0 || !IsHandleCreated) return BackColor;
                    return ColorTranslator.FromWin32(Marshal.ReadInt32(cf, 96));
                }
                finally { Marshal.FreeHGlobal(cf); }
            }
            set { IntPtr cf = NouveauFormat(0x04000000); Marshal.WriteInt32(cf, 96, ColorTranslator.ToWin32(value)); EcrireFormat(cf); }
        }

        public Font SelectionFont
        {
            get
            {
                if (!IsHandleCreated) return Font;
                IntPtr cf = LireFormat();
                try
                {
                    int effets = Marshal.ReadInt32(cf, 8);
                    string face = Marshal.PtrToStringUni(cf + 26);
                    int hauteur = Marshal.ReadInt32(cf, 12); // en vingtièmes de point
                    FontStyle style = FontStyle.Regular;
                    if ((effets & 1) != 0) style |= FontStyle.Bold;
                    if ((effets & 2) != 0) style |= FontStyle.Italic;
                    if ((effets & 4) != 0) style |= FontStyle.Underline;
                    if ((effets & 8) != 0) style |= FontStyle.Strikeout;
                    if (string.IsNullOrEmpty(face) || hauteur <= 0) return new Font(Font, style);
                    return new Font(face, hauteur / 20f, style);
                }
                finally { Marshal.FreeHGlobal(cf); }
            }
            set
            {
                if (value == null) return;
                IntPtr cf = NouveauFormat(unchecked((int)0x80000000) | 0x20000000 | 0xF);
                int e = (value.Bold ? 1 : 0) | (value.Italic ? 2 : 0) | (value.Underline ? 4 : 0) | (value.Strikeout ? 8 : 0);
                Marshal.WriteInt32(cf, 8, e);
                Marshal.WriteInt32(cf, 12, (int)(value.SizeInPoints * 20));
                string nom = value.Name.Length > 31 ? value.Name.Substring(0, 31) : value.Name;
                for (int i = 0; i < nom.Length; i++) Marshal.WriteInt16(cf, 26 + 2 * i, nom[i]);
                EcrireFormat(cf);
            }
        }

        // PARAFORMAT (156 octets) : cbSize 0, dwMask 4, wNumbering 8,
        // wEffects 10, dxStartIndent 12, dxRightIndent 16, dxOffset 20,
        // wAlignment 24. PFM_ALIGNMENT 8 ; PFA_LEFT 1, RIGHT 2, CENTER 3.
        public HorizontalAlignment SelectionAlignment
        {
            get
            {
                if (!IsHandleCreated) return HorizontalAlignment.Left;
                IntPtr pf = Tampon.Zero(156);
                try
                {
                    Marshal.WriteInt32(pf, 0, 156);
                    Natif.SendMessageW(Handle, 0x043D, IntPtr.Zero, pf); // EM_GETPARAFORMAT
                    int a = Marshal.ReadInt16(pf, 24);
                    return a == 2 ? HorizontalAlignment.Right : a == 3 ? HorizontalAlignment.Center : HorizontalAlignment.Left;
                }
                finally { Marshal.FreeHGlobal(pf); }
            }
            set
            {
                if (!IsHandleCreated) return;
                IntPtr pf = Tampon.Zero(156);
                try
                {
                    Marshal.WriteInt32(pf, 0, 156);
                    Marshal.WriteInt32(pf, 4, 8);
                    Marshal.WriteInt16(pf, 24, (short)(value == HorizontalAlignment.Right ? 2 : value == HorizontalAlignment.Center ? 3 : 1));
                    Natif.SendMessageW(Handle, 0x0447, IntPtr.Zero, pf); // EM_SETPARAFORMAT
                }
                finally { Marshal.FreeHGlobal(pf); }
            }
        }

        public bool SelectionBullet { get; set; }
        public int SelectionIndent { get; set; }
        public int SelectionHangingIndent { get; set; }
        public int SelectionRightIndent { get; set; }
        public int SelectionCharOffset { get; set; }
        public bool SelectionProtected { get; set; }
        public int[] SelectionTabs { get; set; }
        public RichTextBoxSelectionTypes SelectionType { get { return SelectionLength > 0 ? RichTextBoxSelectionTypes.Text : RichTextBoxSelectionTypes.Empty; } }

        // ── Recherche (dans le texte relu, la sélection posée par EM_SETSEL) ──

        public int Find(string str) { return Find(str, 0, -1, RichTextBoxFinds.None); }
        public int Find(string str, RichTextBoxFinds options) { return Find(str, 0, -1, options); }
        public int Find(string str, int start, RichTextBoxFinds options) { return Find(str, start, -1, options); }

        public int Find(string str, int start, int end, RichTextBoxFinds options)
        {
            if (str == null) throw new ArgumentNullException("str");
            string t = Text.Replace("\r\n", "\r");
            if (end < 0 || end > t.Length) end = t.Length;
            if (start < 0 || start > end) throw new ArgumentOutOfRangeException("start");
            StringComparison cmp = (options & RichTextBoxFinds.MatchCase) != 0 ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
            int i = -1;
            if ((options & RichTextBoxFinds.Reverse) != 0)
            {
                for (int k = end - str.Length; k >= start; k--)
                    if (string.Compare(t, k, str, 0, str.Length, cmp) == 0 && MotEntier(t, k, str.Length, options)) { i = k; break; }
            }
            else
            {
                for (int k = start; k + str.Length <= end; k++)
                    if (string.Compare(t, k, str, 0, str.Length, cmp) == 0 && MotEntier(t, k, str.Length, options)) { i = k; break; }
            }
            if (i >= 0 && (options & RichTextBoxFinds.NoHighlight) == 0) Select(i, str.Length);
            return i;
        }

        public int Find(char[] characterSet) { return Find(characterSet, 0, -1); }
        public int Find(char[] characterSet, int start) { return Find(characterSet, start, -1); }

        public int Find(char[] characterSet, int start, int end)
        {
            string t = Text.Replace("\r\n", "\r");
            if (end < 0 || end > t.Length) end = t.Length;
            for (int k = start; k < end; k++) if (Array.IndexOf(characterSet, t[k]) >= 0) return k;
            return -1;
        }

        private static bool MotEntier(string t, int i, int n, RichTextBoxFinds o)
        {
            if ((o & RichTextBoxFinds.WholeWord) == 0) return true;
            bool avant = i == 0 || !char.IsLetterOrDigit(t[i - 1]);
            bool apres = i + n >= t.Length || !char.IsLetterOrDigit(t[i + n]);
            return avant && apres;
        }

        public Point GetPositionFromCharIndex(int index)
        {
            if (!IsHandleCreated) return Point.Empty;
            IntPtr p = Tampon.Zero(8);
            try
            {
                Natif.SendMessageW(Handle, 0x00D6, p, new IntPtr(index)); // EM_POSFROMCHAR
                return new Point(Marshal.ReadInt32(p, 0), Marshal.ReadInt32(p, 4));
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        // POINTL dans lParam pour RichEdit (EM_CHARFROMPOS).
        public override int GetCharIndexFromPosition(Point pt)
        {
            if (!IsHandleCreated) return 0;
            IntPtr p = Tampon.Zero(8);
            try
            {
                Marshal.WriteInt32(p, 0, pt.X); Marshal.WriteInt32(p, 4, pt.Y);
                return (int)Natif.SendMessageW(Handle, 0x00D7, IntPtr.Zero, p).ToInt64();
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        // ── Notifications : EN_SELCHANGE 0x702, EN_LINK 0x70B (ENLINK :
        // msg 24, wParam 32, lParam 40, chrg 48) ; EN_HSCROLL 0x601,
        // EN_VSCROLL 0x602 par WM_COMMAND.

        internal override void NotificationRecue(ref Message m)
        {
            int code = Marshal.ReadInt32(m.LParam, 16);
            if (code == 0x0702) OnSelectionChanged(EventArgs.Empty);
            else if (code == 0x070B)
            {
                int msg = Marshal.ReadInt32(m.LParam, 24);
                if (msg == 0x0202) // WM_LBUTTONUP : le lien est suivi
                {
                    int debut = Marshal.ReadInt32(m.LParam, 48), fin = Marshal.ReadInt32(m.LParam, 52);
                    string t = Text.Replace("\r\n", "\r");
                    debut = Math.Max(0, Math.Min(debut, t.Length)); fin = Math.Max(debut, Math.Min(fin, t.Length));
                    OnLinkClicked(new LinkClickedEventArgs(t.Substring(debut, fin - debut)));
                }
            }
        }

        internal override void CommandeRecue(int notification)
        {
            if (notification == 0x0601) OnHScroll(EventArgs.Empty);
            else if (notification == 0x0602) OnVScroll(EventArgs.Empty);
            else base.CommandeRecue(notification);
        }

        protected virtual void OnLinkClicked(LinkClickedEventArgs e) { LinkClickedEventHandler h = LinkClicked; if (h != null) h(this, e); }
        protected virtual void OnSelectionChanged(EventArgs e) { EventHandler h = SelectionChanged; if (h != null) h(this, e); }
        protected virtual void OnHScroll(EventArgs e) { EventHandler h = HScroll; if (h != null) h(this, e); }
        protected virtual void OnVScroll(EventArgs e) { EventHandler h = VScroll; if (h != null) h(this, e); }
        protected virtual void OnContentsResized(ContentsResizedEventArgs e) { ContentsResizedEventHandler h = ContentsResized; if (h != null) h(this, e); }

        protected override bool ProcessCmdKey(ref Message m, Keys keyData) { return base.ProcessCmdKey(ref m, keyData); }
    }
}
