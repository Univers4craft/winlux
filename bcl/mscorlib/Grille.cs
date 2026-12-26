// DataGridView de la mscorlib Winlux (#733) : grille de cellules bâtie
// sur notre liste native SysListView32 en mode détails (colonnes,
// lignes, sélection, défilement, quadrillage), avec un TextBox ou un
// ComboBox de nos contrôles posé sur la cellule pour l'éditer
// (LVM_GETSUBITEMRECT). Les cellules à cocher basculent au clic.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « DataGridView », « DataGridViewCell », « DataGridViewCellStyle »,
// « DataGridViewColumn », « DataGridViewRow », « DataGridViewComboBoxCell »,
// « DataGridViewCheckBoxCell », « DataGridViewEditMode ») et de la
// documentation Win32 de LVM_GETSUBITEMRECT. Aucun code de Microsoft, de
// Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Globalization;

namespace System.ComponentModel
{
    public enum ListSortDirection { Ascending = 0, Descending = 1 }
}

namespace System.Windows.Forms
{
    public enum DataGridViewEditMode { EditOnEnter = 0, EditOnKeystroke = 1, EditOnKeystrokeOrF2 = 2, EditOnF2 = 3, EditProgrammatically = 4 }
    public enum DataGridViewColumnHeadersHeightSizeMode { EnableResizing = 0, DisableResizing = 1, AutoSize = 2 }
    public enum DataGridViewRowHeadersWidthSizeMode { EnableResizing = 0, DisableResizing = 1, AutoSizeToAllHeaders = 2, AutoSizeToDisplayedHeaders = 3, AutoSizeToFirstHeader = 4 }
    public enum DataGridViewComboBoxDisplayStyle { ComboBox = 0, DropDownButton = 1, Nothing = 2 }
    public enum DataGridViewSelectionMode { CellSelect = 0, FullRowSelect = 1, FullColumnSelect = 2, RowHeaderSelect = 3, ColumnHeaderSelect = 4 }
    public enum DataGridViewAutoSizeColumnsMode { None = 1, ColumnHeader = 2, AllCellsExceptHeader = 4, AllCells = 6, DisplayedCellsExceptHeader = 8, DisplayedCells = 10, Fill = 16 }
    public enum DataGridViewAutoSizeColumnMode { NotSet = 0, None = 1, ColumnHeader = 2, AllCellsExceptHeader = 4, AllCells = 6, DisplayedCellsExceptHeader = 8, DisplayedCells = 10, Fill = 16 }
    public enum DataGridViewAutoSizeRowsMode { None = 0, AllHeaders = 5, AllCellsExceptHeaders = 6, AllCells = 7, DisplayedHeaders = 9, DisplayedCellsExceptHeaders = 10, DisplayedCells = 11 }
    public enum DataGridViewTriState { NotSet = 0, True = 1, False = 2 }
    public enum DataGridViewColumnSortMode { NotSortable = 0, Automatic = 1, Programmatic = 2 }
    public enum DataGridViewCellBorderStyle { Custom = 0, Single = 1, Raised = 2, Sunken = 3, None = 4, SingleVertical = 5, RaisedVertical = 6, SunkenVertical = 7, SingleHorizontal = 8, RaisedHorizontal = 9, SunkenHorizontal = 10 }
    public enum DataGridViewHeaderBorderStyle { Custom = 0, Single = 1, Raised = 2, Sunken = 3, None = 4 }
    public enum DataGridViewContentAlignment
    {
        NotSet = 0, TopLeft = 1, TopCenter = 2, TopRight = 4, MiddleLeft = 16, MiddleCenter = 32, MiddleRight = 64,
        BottomLeft = 256, BottomCenter = 512, BottomRight = 1024
    }
    [Flags]
    public enum DataGridViewDataErrorContexts
    {
        Formatting = 1, Display = 2, PreferredSize = 4, RowDeletion = 8, Parsing = 256, Commit = 512,
        InitialValueRestoration = 1024, LeaveControl = 2048, CurrentCellChange = 4096, Scroll = 8192, ClipboardContent = 16384
    }

    public class DataGridViewCellEventArgs : EventArgs
    {
        public DataGridViewCellEventArgs(int columnIndex, int rowIndex) { ColumnIndex = columnIndex; RowIndex = rowIndex; }
        public int ColumnIndex { get; private set; }
        public int RowIndex { get; private set; }
    }
    public delegate void DataGridViewCellEventHandler(object sender, DataGridViewCellEventArgs e);

    public class DataGridViewCellCancelEventArgs : CancelEventArgs
    {
        public DataGridViewCellCancelEventArgs(int columnIndex, int rowIndex) { ColumnIndex = columnIndex; RowIndex = rowIndex; }
        public int ColumnIndex { get; private set; }
        public int RowIndex { get; private set; }
    }
    public delegate void DataGridViewCellCancelEventHandler(object sender, DataGridViewCellCancelEventArgs e);

    public class DataGridViewCellMouseEventArgs : MouseEventArgs
    {
        public DataGridViewCellMouseEventArgs(int columnIndex, int rowIndex, int localX, int localY, MouseEventArgs e)
            : base(e.Button, e.Clicks, localX, localY, e.Delta) { ColumnIndex = columnIndex; RowIndex = rowIndex; }
        public int ColumnIndex { get; private set; }
        public int RowIndex { get; private set; }
    }
    public delegate void DataGridViewCellMouseEventHandler(object sender, DataGridViewCellMouseEventArgs e);

    public class DataGridViewRowEventArgs : EventArgs
    {
        public DataGridViewRowEventArgs(DataGridViewRow dataGridViewRow) { Row = dataGridViewRow; }
        public DataGridViewRow Row { get; private set; }
    }
    public delegate void DataGridViewRowEventHandler(object sender, DataGridViewRowEventArgs e);

    public class DataGridViewDataErrorEventArgs : DataGridViewCellCancelEventArgs
    {
        public DataGridViewDataErrorEventArgs(Exception exception, int columnIndex, int rowIndex, DataGridViewDataErrorContexts context)
            : base(columnIndex, rowIndex) { Exception = exception; Context = context; }
        public Exception Exception { get; private set; }
        public DataGridViewDataErrorContexts Context { get; private set; }
        public bool ThrowException { get; set; }
    }
    public delegate void DataGridViewDataErrorEventHandler(object sender, DataGridViewDataErrorEventArgs e);

    public class ConvertEventArgs : EventArgs
    {
        public ConvertEventArgs(object value, Type desiredType) { Value = value; DesiredType = desiredType; }
        public object Value { get; set; }
        public Type DesiredType { get; private set; }
    }
    public delegate void ConvertEventHandler(object sender, ConvertEventArgs e);

    public class DataGridViewCellFormattingEventArgs : ConvertEventArgs
    {
        public DataGridViewCellFormattingEventArgs(int columnIndex, int rowIndex, object value, Type desiredType, DataGridViewCellStyle cellStyle)
            : base(value, desiredType) { ColumnIndex = columnIndex; RowIndex = rowIndex; CellStyle = cellStyle; }
        public int ColumnIndex { get; private set; }
        public int RowIndex { get; private set; }
        public DataGridViewCellStyle CellStyle { get; set; }
        public bool FormattingApplied { get; set; }
    }
    public delegate void DataGridViewCellFormattingEventHandler(object sender, DataGridViewCellFormattingEventArgs e);

    // ── Style ──

    public class DataGridViewCellStyle : ICloneable
    {
        private Color _fond = Color.Empty, _texte = Color.Empty, _fondSel = Color.Empty, _texteSel = Color.Empty;
        internal DataGridView _grille;

        public DataGridViewCellStyle() { Format = ""; NullValue = ""; Alignment = DataGridViewContentAlignment.NotSet; }
        public DataGridViewCellStyle(DataGridViewCellStyle dataGridViewCellStyle) : this() { ApplyStyle(dataGridViewCellStyle); }

        private void Changer() { if (_grille != null) _grille.Rafraichir(); }

        public Color BackColor { get { return _fond; } set { _fond = value; Changer(); } }
        public Color ForeColor { get { return _texte; } set { _texte = value; Changer(); } }
        public Color SelectionBackColor { get { return _fondSel; } set { _fondSel = value; } }
        public Color SelectionForeColor { get { return _texteSel; } set { _texteSel = value; } }
        public Font Font { get; set; }
        public string Format { get; set; }
        public IFormatProvider FormatProvider { get; set; }
        public object NullValue { get; set; }
        public object DataSourceNullValue { get; set; }
        public DataGridViewContentAlignment Alignment { get; set; }
        public DataGridViewTriState WrapMode { get; set; }
        public Padding Padding { get; set; }
        public object Tag { get; set; }
        public bool IsFormatProviderDefault { get { return FormatProvider == null; } }
        public bool IsNullValueDefault { get { return NullValue == null || (NullValue is string && ((string)NullValue).Length == 0); } }

        public virtual void ApplyStyle(DataGridViewCellStyle dataGridViewCellStyle)
        {
            if (dataGridViewCellStyle == null) throw new ArgumentNullException("dataGridViewCellStyle");
            DataGridViewCellStyle s = dataGridViewCellStyle;
            if (!s._fond.IsEmpty) _fond = s._fond;
            if (!s._texte.IsEmpty) _texte = s._texte;
            if (!s._fondSel.IsEmpty) _fondSel = s._fondSel;
            if (!s._texteSel.IsEmpty) _texteSel = s._texteSel;
            if (s.Font != null) Font = s.Font;
            if (!string.IsNullOrEmpty(s.Format)) Format = s.Format;
            if (s.FormatProvider != null) FormatProvider = s.FormatProvider;
            if (!s.IsNullValueDefault) NullValue = s.NullValue;
            if (s.Alignment != DataGridViewContentAlignment.NotSet) Alignment = s.Alignment;
            if (s.WrapMode != DataGridViewTriState.NotSet) WrapMode = s.WrapMode;
        }

        public virtual DataGridViewCellStyle Clone() { return new DataGridViewCellStyle(this); }
        object ICloneable.Clone() { return Clone(); }
    }

    // ── Éléments ──

    public class DataGridViewElement
    {
        internal DataGridView _grille;
        public DataGridView DataGridView { get { return _grille; } }
    }

    public abstract class DataGridViewCell : DataGridViewElement, ICloneable, IDisposable
    {
        private object _valeur;
        private DataGridViewCellStyle _style;
        private bool _lectureSeule;
        internal DataGridViewRow _ligne;
        internal int _colonne = -1;

        protected DataGridViewCell() { }

        public virtual object Value
        {
            get { return _valeur; }
            set
            {
                if (object.Equals(_valeur, value)) return;
                _valeur = value;
                DataGridView g = Grille;
                if (g != null) { g.AfficherCellule(this); g.SignalerValeur(ColumnIndex, RowIndex); }
            }
        }

        internal DataGridView Grille { get { return _ligne != null ? _ligne._grille : _grille; } }

        public DataGridViewCellStyle Style
        {
            get { if (_style == null) { _style = new DataGridViewCellStyle(); _style._grille = Grille; } return _style; }
            set { _style = value; }
        }
        public bool HasStyle { get { return _style != null; } }
        public DataGridViewCellStyle InheritedStyle
        {
            get
            {
                DataGridViewCellStyle s = new DataGridViewCellStyle();
                DataGridView g = Grille;
                if (g != null) s.ApplyStyle(g.DefaultCellStyle);
                DataGridViewColumn c = OwningColumn;
                if (c != null && c.HasDefaultCellStyle) s.ApplyStyle(c.DefaultCellStyle);
                if (_ligne != null && _ligne.HasDefaultCellStyle) s.ApplyStyle(_ligne.DefaultCellStyle);
                if (_style != null) s.ApplyStyle(_style);
                return s;
            }
        }

        public virtual bool ReadOnly
        {
            get
            {
                if (_lectureSeule) return true;
                DataGridView g = Grille;
                DataGridViewColumn c = OwningColumn;
                return (g != null && g.ReadOnly) || (c != null && c.ReadOnly) || (_ligne != null && _ligne.ReadOnly);
            }
            set { _lectureSeule = value; }
        }

        public DataGridViewRow OwningRow { get { return _ligne; } }
        public DataGridViewColumn OwningColumn { get { DataGridView g = Grille; return g != null && _colonne >= 0 && _colonne < g.Columns.Count ? g.Columns[_colonne] : null; } }
        public int ColumnIndex { get { return _colonne; } }
        public int RowIndex { get { return _ligne != null ? _ligne.Index : -1; } }
        public object Tag { get; set; }
        public string ToolTipText { get; set; }
        public string ErrorText { get; set; }
        public virtual Type ValueType { get; set; }
        public virtual Type FormattedValueType { get { return typeof(string); } }
        public virtual Type EditType { get { return typeof(TextBox); } }
        public bool Selected { get; set; }
        public bool Visible { get { DataGridViewColumn c = OwningColumn; return (c == null || c.Visible) && (_ligne == null || _ligne.Visible); } }
        public bool IsInEditMode { get { DataGridView g = Grille; return g != null && g.CelluleEditee == this; } }
        public bool Displayed { get { return Visible && Grille != null; } }
        public bool Frozen { get { return false; } }
        public virtual object DefaultNewRowValue { get { return null; } }
        public object EditedFormattedValue { get { return FormattedValue; } }

        public object FormattedValue { get { return TexteAffiche(); } }

        // Texte montré dans la cellule (MS Learn, « DataGridViewCell.GetFormattedValue »).
        internal virtual string TexteAffiche()
        {
            DataGridViewCellStyle s = InheritedStyle;
            object v = _valeur;
            if (v == null || v is DBNull) return s.NullValue != null ? s.NullValue.ToString() : "";
            IFormattable f = v as IFormattable;
            if (f != null && !string.IsNullOrEmpty(s.Format)) return f.ToString(s.Format, s.FormatProvider ?? CultureInfo.CurrentCulture);
            return v.ToString();
        }

        // Texte saisi → valeur, d'après le type de la valeur ou de la colonne.
        internal virtual object ValeurDeTexte(string texte)
        {
            Type t = ValueType;
            if (t == null && OwningColumn != null) t = OwningColumn.ValueType;
            if (t == null && _valeur != null) t = _valeur.GetType();
            if (t == null || t == typeof(string) || t == typeof(object)) return texte;
            if (texte.Length == 0 && !t.IsValueType) return null;
            return Convert.ChangeType(texte, t, CultureInfo.CurrentCulture);
        }

        public virtual object Clone()
        {
            DataGridViewCell c = (DataGridViewCell)MemberwiseClone();
            c._ligne = null; c._grille = null; c._colonne = -1;
            if (_style != null) c._style = _style.Clone();
            return c;
        }

        public override string ToString() { return GetType().Name + " { ColumnIndex=" + ColumnIndex + ", RowIndex=" + RowIndex + " }"; }
        public void Dispose() { }
    }

    public class DataGridViewTextBoxCell : DataGridViewCell
    {
        public virtual int MaxInputLength { get; set; }
        public DataGridViewTextBoxCell() { MaxInputLength = 32767; }
    }

    public class DataGridViewCheckBoxCell : DataGridViewCell
    {
        public DataGridViewCheckBoxCell() : this(false) { }
        public DataGridViewCheckBoxCell(bool threeState) { ThreeState = threeState; FalseValue = false; TrueValue = true; }
        public bool ThreeState { get; set; }
        public object TrueValue { get; set; }
        public object FalseValue { get; set; }
        public object IndeterminateValue { get; set; }
        public override Type EditType { get { return null; } }
        public override Type FormattedValueType { get { return typeof(bool); } }

        internal bool Coche
        {
            get
            {
                object v = Value;
                if (v == null) return false;
                if (v is bool) return (bool)v;
                if (v is CheckState) return (CheckState)v == CheckState.Checked;
                return object.Equals(v, TrueValue);
            }
        }

        // Case cochée ou non, dessinée par deux caractères de la police.
        internal override string TexteAffiche() { return Coche ? "☑" : "☐"; }

        internal void Basculer()
        {
            object v = Value;
            if (v is CheckState) Value = (CheckState)v == CheckState.Checked ? CheckState.Unchecked : CheckState.Checked;
            else if (v == null || v is bool) Value = !Coche;
            else Value = Coche ? FalseValue : TrueValue;
        }
    }

    public class DataGridViewButtonCell : DataGridViewCell
    {
        public bool UseColumnTextForButtonValue { get; set; }
        public FlatStyle FlatStyle { get; set; }
        public override Type EditType { get { return null; } }
    }

    public class DataGridViewComboBoxCell : DataGridViewCell
    {
        public class ObjectCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.IsFixedSize { get { return false; } }

            private readonly List<object> _l = new List<object>();
            private readonly DataGridViewComboBoxCell _c;
            public ObjectCollection(DataGridViewComboBoxCell owner) { _c = owner; }
            public object this[int index] { get { return _l[index]; } set { _l[index] = value; } }
            public int Count { get { return _l.Count; } }
            public bool IsReadOnly { get { return false; } }
            public int Add(object item)
            {
                if (item == null) throw new ArgumentNullException("item");
                if (_c != null && _c.Sorted)
                {
                    int i = 0;
                    while (i < _l.Count && string.Compare(_l[i].ToString(), item.ToString(), StringComparison.CurrentCulture) <= 0) i++;
                    _l.Insert(i, item);
                    return i;
                }
                _l.Add(item);
                return _l.Count - 1;
            }
            public void AddRange(params object[] items) { foreach (object o in items) Add(o); }
            public void AddRange(ObjectCollection value) { foreach (object o in value) Add(o); }
            public void Clear() { _l.Clear(); }
            public bool Contains(object value) { return _l.Contains(value); }
            public int IndexOf(object value) { return _l.IndexOf(value); }
            public void Insert(int index, object item) { _l.Insert(index, item); }
            public void Remove(object value) { _l.Remove(value); }
            public void RemoveAt(int index) { _l.RemoveAt(index); }
            public void CopyTo(object[] destination, int arrayIndex) { _l.CopyTo(destination, arrayIndex); }
            public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
            internal void Trier() { _l.Sort((a, b) => string.Compare(a.ToString(), b.ToString(), StringComparison.CurrentCulture)); }
        }

        private ObjectCollection _elements;
        private bool _trie;

        public DataGridViewComboBoxCell() { DisplayStyle = DataGridViewComboBoxDisplayStyle.DropDownButton; MaxDropDownItems = 8; DropDownWidth = 1; }

        public virtual ObjectCollection Items { get { return _elements ?? (_elements = new ObjectCollection(this)); } }
        public virtual bool Sorted { get { return _trie; } set { _trie = value; if (value && _elements != null) _elements.Trier(); } }
        public DataGridViewComboBoxDisplayStyle DisplayStyle { get; set; }
        public bool DisplayStyleForCurrentCellOnly { get; set; }
        public virtual object DataSource { get; set; }
        public virtual string DisplayMember { get; set; }
        public virtual string ValueMember { get; set; }
        public virtual int MaxDropDownItems { get; set; }
        public virtual int DropDownWidth { get; set; }
        public FlatStyle FlatStyle { get; set; }
        public virtual bool AutoComplete { get; set; }
        public override Type EditType { get { return typeof(ComboBox); } }

        public override object Clone()
        {
            DataGridViewComboBoxCell c = (DataGridViewComboBoxCell)base.Clone();
            c._elements = null;
            if (_elements != null) foreach (object o in _elements) c.Items.Add(o);
            return c;
        }
    }

    public class DataGridViewLinkCell : DataGridViewCell
    {
        public override Type EditType { get { return null; } }
    }

    // ── Bandes (lignes et colonnes) ──

    public class DataGridViewBand : DataGridViewElement, ICloneable, IDisposable
    {
        private DataGridViewCellStyle _style;
        private bool _visible = true;
        internal int _index = -1;

        public int Index { get { return _index; } }
        public virtual bool ReadOnly { get; set; }
        public virtual bool Visible { get { return _visible; } set { _visible = value; } }
        public virtual bool Frozen { get; set; }
        public virtual bool Resizable { get; set; }
        public object Tag { get; set; }
        public virtual DataGridViewCellStyle DefaultCellStyle
        {
            get { if (_style == null) { _style = new DataGridViewCellStyle(); _style._grille = _grille; } return _style; }
            set { _style = value; if (_grille != null) _grille.Rafraichir(); }
        }
        public bool HasDefaultCellStyle { get { return _style != null; } }
        public virtual DataGridViewCellStyle InheritedStyle { get { DataGridViewCellStyle s = new DataGridViewCellStyle(); if (_grille != null) s.ApplyStyle(_grille.DefaultCellStyle); if (_style != null) s.ApplyStyle(_style); return s; } }
        public virtual object Clone() { DataGridViewBand b = (DataGridViewBand)MemberwiseClone(); b._grille = null; b._index = -1; return b; }
        public void Dispose() { }
    }

    public class DataGridViewColumn : DataGridViewBand, IComponent
    {
        private string _nom = "", _entete = "";
        private int _largeur = 100;
        private DataGridViewAutoSizeColumnMode _taille = DataGridViewAutoSizeColumnMode.NotSet;

        public DataGridViewColumn() : this(null) { }
        public DataGridViewColumn(DataGridViewCell cellTemplate) { CellTemplate = cellTemplate; MinimumWidth = 5; FillWeight = 100; SortMode = DataGridViewColumnSortMode.NotSortable; DataPropertyName = ""; ToolTipText = ""; }

        public virtual DataGridViewCell CellTemplate { get; set; }
        public Type CellType { get { return CellTemplate != null ? CellTemplate.GetType() : null; } }
        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        public string HeaderText
        {
            get { return _entete; }
            set { _entete = value ?? ""; if (_grille != null) _grille.PousserColonne(this); }
        }
        public int Width
        {
            get { return _largeur; }
            set { _largeur = Math.Max(MinimumWidth, value); if (_grille != null) _grille.PousserColonne(this); }
        }
        public int MinimumWidth { get; set; }
        public float FillWeight { get; set; }
        public int DisplayIndex { get { return Index; } set { } }
        public string DataPropertyName { get; set; }
        public string ToolTipText { get; set; }
        public Type ValueType { get; set; }
        public DataGridViewColumnSortMode SortMode { get; set; }
        public DataGridViewAutoSizeColumnMode AutoSizeMode { get { return _taille; } set { _taille = value; if (_grille != null) _grille.AjusterColonnes(); } }
        public DataGridViewAutoSizeColumnMode InheritedAutoSizeMode { get { return _taille == DataGridViewAutoSizeColumnMode.NotSet && _grille != null ? (DataGridViewAutoSizeColumnMode)(int)_grille.AutoSizeColumnsMode : _taille; } }
        public int DividerWidth { get; set; }
        public bool IsDataBound { get { return false; } }
        public ISite Site { get; set; }
        public event EventHandler Disposed;
        public override string ToString() { return "DataGridViewColumn { Name=" + _nom + ", Index=" + Index + " }"; }
        public override object Clone() { DataGridViewColumn c = (DataGridViewColumn)base.Clone(); if (CellTemplate != null) c.CellTemplate = (DataGridViewCell)CellTemplate.Clone(); return c; }
        internal void LargeurLue(int largeur) { _largeur = largeur; }
        internal void SignalerFin() { EventHandler h = Disposed; if (h != null) h(this, EventArgs.Empty); }
    }

    public class DataGridViewTextBoxColumn : DataGridViewColumn
    {
        public DataGridViewTextBoxColumn() : base(new DataGridViewTextBoxCell()) { SortMode = DataGridViewColumnSortMode.Automatic; MaxInputLength = 32767; }
        public int MaxInputLength { get; set; }
    }

    public class DataGridViewCheckBoxColumn : DataGridViewColumn
    {
        public DataGridViewCheckBoxColumn() : this(false) { }
        public DataGridViewCheckBoxColumn(bool threeState) : base(new DataGridViewCheckBoxCell(threeState)) { ValueType = typeof(bool); }
        public bool ThreeState { get; set; }
        public object TrueValue { get; set; }
        public object FalseValue { get; set; }
    }

    public class DataGridViewComboBoxColumn : DataGridViewColumn
    {
        public DataGridViewComboBoxColumn() : base(new DataGridViewComboBoxCell()) { }
        private DataGridViewComboBoxCell Modele { get { return (DataGridViewComboBoxCell)CellTemplate; } }
        public DataGridViewComboBoxCell.ObjectCollection Items { get { return Modele.Items; } }
        public bool Sorted { get { return Modele.Sorted; } set { Modele.Sorted = value; } }
        public DataGridViewComboBoxDisplayStyle DisplayStyle { get { return Modele.DisplayStyle; } set { Modele.DisplayStyle = value; } }
        public object DataSource { get { return Modele.DataSource; } set { Modele.DataSource = value; } }
        public string DisplayMember { get { return Modele.DisplayMember; } set { Modele.DisplayMember = value; } }
        public string ValueMember { get { return Modele.ValueMember; } set { Modele.ValueMember = value; } }
        public FlatStyle FlatStyle { get; set; }
    }

    public class DataGridViewButtonColumn : DataGridViewColumn
    {
        public DataGridViewButtonColumn() : base(new DataGridViewButtonCell()) { }
        public string Text { get; set; }
        public bool UseColumnTextForButtonValue { get; set; }
        public FlatStyle FlatStyle { get; set; }
    }

    public class DataGridViewLinkColumn : DataGridViewColumn
    {
        public DataGridViewLinkColumn() : base(new DataGridViewLinkCell()) { }
    }

    public class DataGridViewCellCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        bool System.Collections.IList.IsFixedSize { get { return false; } }
        bool System.Collections.IList.IsReadOnly { get { return false; } }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly DataGridViewRow _ligne;
        internal readonly List<DataGridViewCell> _l = new List<DataGridViewCell>();

        public DataGridViewCellCollection(DataGridViewRow dataGridViewRow) { _ligne = dataGridViewRow; }

        public DataGridViewCell this[int index]
        {
            get { return _l[index]; }
            set
            {
                if (value == null) throw new ArgumentNullException("value");
                if (value._ligne != null && value._ligne != _ligne) throw new InvalidOperationException("The cell already belongs to a row.");
                DataGridViewCell ancien = _l[index];
                ancien._ligne = null; ancien._colonne = -1;
                value._ligne = _ligne; value._colonne = index;
                _l[index] = value;
                if (_ligne._grille != null) _ligne._grille.AfficherCellule(value);
            }
        }

        public DataGridViewCell this[string columnName]
        {
            get
            {
                DataGridView g = _ligne._grille;
                if (g == null) throw new ArgumentException("No DataGridView.", "columnName");
                DataGridViewColumn c = g.Columns[columnName];
                if (c == null) throw new ArgumentException("Column named " + columnName + " cannot be found.", "columnName");
                return _l[c.Index];
            }
            set { this[_ligne._grille.Columns[columnName].Index] = value; }
        }

        object IList.this[int index] { get { return _l[index]; } set { this[index] = (DataGridViewCell)value; } }
        public int Count { get { return _l.Count; } }

        internal void Placer(DataGridViewCell c)
        {
            c._ligne = _ligne; c._colonne = _l.Count;
            _l.Add(c);
        }

        public virtual int Add(DataGridViewCell dataGridViewCell) { Placer(dataGridViewCell); return _l.Count - 1; }
        public virtual void AddRange(params DataGridViewCell[] dataGridViewCells) { foreach (DataGridViewCell c in dataGridViewCells) Placer(c); }
        int IList.Add(object value) { return Add((DataGridViewCell)value); }
        public virtual void Clear() { _l.Clear(); }
        public virtual bool Contains(DataGridViewCell dataGridViewCell) { return _l.Contains(dataGridViewCell); }
        public int IndexOf(DataGridViewCell dataGridViewCell) { return _l.IndexOf(dataGridViewCell); }
        public virtual void Insert(int index, DataGridViewCell dataGridViewCell) { _l.Insert(index, dataGridViewCell); Renumeroter(); }
        public virtual void Remove(DataGridViewCell cell) { _l.Remove(cell); Renumeroter(); }
        public virtual void RemoveAt(int index) { _l.RemoveAt(index); Renumeroter(); }
        public void CopyTo(DataGridViewCell[] array, int index) { _l.CopyTo(array, index); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
        private void Renumeroter() { for (int i = 0; i < _l.Count; i++) { _l[i]._ligne = _ligne; _l[i]._colonne = i; } }
    }

    public class DataGridViewRow : DataGridViewBand
    {
        private readonly DataGridViewCellCollection _cellules;
        private int _hauteur = 22;

        public DataGridViewRow() { _cellules = new DataGridViewCellCollection(this); ErrorText = ""; }

        public DataGridViewCellCollection Cells { get { return _cellules; } }
        public int Height { get { return _hauteur; } set { _hauteur = value; } }
        public int MinimumHeight { get; set; }
        public string ErrorText { get; set; }
        public object DataBoundItem { get { return null; } }
        public bool IsNewRow { get { return false; } }
        public string HeaderText { get; set; }
        public DataGridViewCell HeaderCell { get; set; }

        public bool Selected
        {
            get { return _grille != null && _index >= 0 && _grille.LigneChoisie(_index); }
            set { if (_grille != null && _index >= 0) _grille.ChoisirLigne(_index, value); }
        }

        public void CreateCells(DataGridView dataGridView)
        {
            if (dataGridView == null) throw new ArgumentNullException("dataGridView");
            _cellules.Clear();
            foreach (DataGridViewColumn c in dataGridView.Columns)
                _cellules.Placer(c.CellTemplate != null ? (DataGridViewCell)c.CellTemplate.Clone() : new DataGridViewTextBoxCell());
        }

        public void CreateCells(DataGridView dataGridView, params object[] values)
        {
            CreateCells(dataGridView);
            SetValues(values);
        }

        public bool SetValues(params object[] values)
        {
            if (values == null) throw new ArgumentNullException("values");
            int n = Math.Min(values.Length, _cellules.Count);
            for (int i = 0; i < n; i++) _cellules[i].Value = values[i];
            return values.Length <= _cellules.Count;
        }

        public override object Clone()
        {
            DataGridViewRow r = new DataGridViewRow();
            r._hauteur = _hauteur; r.ReadOnly = ReadOnly; r.Tag = Tag;
            foreach (DataGridViewCell c in _cellules) r._cellules.Placer((DataGridViewCell)c.Clone());
            return r;
        }

        public override string ToString() { return "DataGridViewRow { Index=" + Index + " }"; }
    }

    public class DataGridViewColumnCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        bool System.Collections.IList.IsFixedSize { get { return false; } }
        bool System.Collections.IList.IsReadOnly { get { return false; } }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly DataGridView _g;
        internal readonly List<DataGridViewColumn> _l = new List<DataGridViewColumn>();

        public DataGridViewColumnCollection(DataGridView dataGridView) { _g = dataGridView; }

        public DataGridViewColumn this[int index] { get { return _l[index]; } }
        public DataGridViewColumn this[string columnName]
        {
            get { foreach (DataGridViewColumn c in _l) if (string.Equals(c.Name, columnName, StringComparison.OrdinalIgnoreCase)) return c; return null; }
        }
        object IList.this[int index] { get { return _l[index]; } set { throw new NotSupportedException(); } }
        public int Count { get { return _l.Count; } }

        public virtual int Add(DataGridViewColumn dataGridViewColumn) { Insert(_l.Count, dataGridViewColumn); return _l.Count - 1; }
        public virtual int Add(string columnName, string headerText)
        {
            DataGridViewTextBoxColumn c = new DataGridViewTextBoxColumn();
            c.Name = columnName; c.HeaderText = headerText;
            return Add(c);
        }
        int IList.Add(object value) { return Add((DataGridViewColumn)value); }
        public virtual void AddRange(params DataGridViewColumn[] dataGridViewColumns) { foreach (DataGridViewColumn c in dataGridViewColumns) Add(c); }

        public virtual void Insert(int columnIndex, DataGridViewColumn dataGridViewColumn)
        {
            if (dataGridViewColumn == null) throw new ArgumentNullException("dataGridViewColumn");
            if (dataGridViewColumn._grille != null) throw new InvalidOperationException("The column already belongs to a DataGridView control.");
            if (dataGridViewColumn.CellTemplate == null) throw new InvalidOperationException("Column cannot be added because its CellType property is null.");
            dataGridViewColumn._grille = _g;
            _l.Insert(columnIndex, dataGridViewColumn);
            Renumeroter();
            _g.ColonneAjoutee(columnIndex);
        }

        public virtual void Remove(DataGridViewColumn dataGridViewColumn) { int i = _l.IndexOf(dataGridViewColumn); if (i >= 0) RemoveAt(i); }
        public virtual void Remove(string columnName) { DataGridViewColumn c = this[columnName]; if (c != null) Remove(c); }
        public virtual void RemoveAt(int index)
        {
            DataGridViewColumn c = _l[index];
            _l.RemoveAt(index);
            c._grille = null; c._index = -1;
            Renumeroter();
            _g.ColonneRetiree(index);
        }
        public virtual void Clear() { while (_l.Count > 0) RemoveAt(_l.Count - 1); }
        public virtual bool Contains(DataGridViewColumn dataGridViewColumn) { return _l.Contains(dataGridViewColumn); }
        public virtual bool Contains(string columnName) { return this[columnName] != null; }
        public int IndexOf(DataGridViewColumn dataGridViewColumn) { return _l.IndexOf(dataGridViewColumn); }
        public int GetColumnCount(DataGridViewElementStates includeFilter) { return _l.Count; }
        public void CopyTo(DataGridViewColumn[] array, int index) { _l.CopyTo(array, index); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
        private void Renumeroter() { for (int i = 0; i < _l.Count; i++) _l[i]._index = i; }
    }

    [Flags]
    public enum DataGridViewElementStates { None = 0, Displayed = 1, Frozen = 2, ReadOnly = 4, Resizable = 8, ResizableSet = 16, Selected = 32, Visible = 64 }

    public class DataGridViewRowCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        bool System.Collections.IList.IsFixedSize { get { return false; } }
        bool System.Collections.IList.IsReadOnly { get { return false; } }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly DataGridView _g;
        internal readonly List<DataGridViewRow> _l = new List<DataGridViewRow>();

        public DataGridViewRowCollection(DataGridView dataGridView) { _g = dataGridView; }

        public DataGridViewRow this[int index] { get { return _l[index]; } }
        object IList.this[int index] { get { return _l[index]; } set { throw new NotSupportedException(); } }
        public int Count { get { return _l.Count; } }
        protected DataGridView DataGridView { get { return _g; } }

        private DataGridViewRow Nouvelle()
        {
            DataGridViewRow r = _g.RowTemplate != null && _g.RowTemplate.Cells.Count > 0 ? (DataGridViewRow)_g.RowTemplate.Clone() : new DataGridViewRow();
            if (r.Cells.Count == 0) r.CreateCells(_g);
            return r;
        }

        public virtual int Add() { return Add(Nouvelle()); }
        public virtual int Add(int count) { int i = -1; for (int k = 0; k < count; k++) i = Add(); return i; }
        public virtual int Add(params object[] values)
        {
            if (values == null) throw new ArgumentNullException("values");
            DataGridViewRow r = Nouvelle();
            r.SetValues(values);
            return Add(r);
        }
        public virtual int Add(DataGridViewRow dataGridViewRow) { Insert(_l.Count, dataGridViewRow); return _l.Count - 1; }
        int IList.Add(object value) { return Add((DataGridViewRow)value); }
        public virtual void AddRange(params DataGridViewRow[] dataGridViewRows) { foreach (DataGridViewRow r in dataGridViewRows) Add(r); }

        public virtual void Insert(int rowIndex, DataGridViewRow dataGridViewRow)
        {
            if (dataGridViewRow == null) throw new ArgumentNullException("dataGridViewRow");
            if (dataGridViewRow._grille != null) throw new InvalidOperationException("The row already belongs to a DataGridView control.");
            if (_g.Columns.Count == 0) throw new InvalidOperationException("No row can be added to a DataGridView control that does not have columns. Columns must be added first.");
            while (dataGridViewRow.Cells.Count < _g.Columns.Count)
            {
                DataGridViewColumn c = _g.Columns[dataGridViewRow.Cells.Count];
                dataGridViewRow.Cells.Placer(c.CellTemplate != null ? (DataGridViewCell)c.CellTemplate.Clone() : new DataGridViewTextBoxCell());
            }
            dataGridViewRow._grille = _g;
            _l.Insert(rowIndex, dataGridViewRow);
            Renumeroter();
            _g.LigneAjoutee(rowIndex);
        }
        public virtual void Insert(int rowIndex, params object[] values) { DataGridViewRow r = Nouvelle(); r.SetValues(values); Insert(rowIndex, r); }

        public virtual void Remove(DataGridViewRow dataGridViewRow) { int i = _l.IndexOf(dataGridViewRow); if (i >= 0) RemoveAt(i); }
        public virtual void RemoveAt(int index)
        {
            DataGridViewRow r = _l[index];
            _g.TerminerEdition(false);
            _l.RemoveAt(index);
            r._grille = null; r._index = -1;
            Renumeroter();
            _g.LigneRetiree(index, r);
        }
        public virtual void Clear() { _g.TerminerEdition(false); foreach (DataGridViewRow r in _l) { r._grille = null; r._index = -1; } _l.Clear(); _g.LignesVidees(); }
        public virtual bool Contains(DataGridViewRow dataGridViewRow) { return _l.Contains(dataGridViewRow); }
        public int IndexOf(DataGridViewRow dataGridViewRow) { return _l.IndexOf(dataGridViewRow); }
        public DataGridViewRow SharedRow(int rowIndex) { return _l[rowIndex]; }
        public int GetRowCount(DataGridViewElementStates includeFilter) { return _l.Count; }
        public int GetFirstRow(DataGridViewElementStates includeFilter) { return _l.Count > 0 ? 0 : -1; }
        public int GetLastRow(DataGridViewElementStates includeFilter) { return _l.Count - 1; }
        public void CopyTo(DataGridViewRow[] array, int index) { _l.CopyTo(array, index); }
        public IEnumerator GetEnumerator() { return _l.GetEnumerator(); }
        private void Renumeroter() { for (int i = 0; i < _l.Count; i++) _l[i]._index = i; }
    }

    public class DataGridViewSelectedRowCollection : ReadOnlyCollectionBase
    {
        internal DataGridViewSelectedRowCollection(List<DataGridViewRow> l) { foreach (DataGridViewRow r in l) InnerList.Add(r); }
        public DataGridViewRow this[int index] { get { return (DataGridViewRow)InnerList[index]; } }
        public bool Contains(DataGridViewRow dataGridViewRow) { return InnerList.Contains(dataGridViewRow); }
    }

    public class DataGridViewSelectedCellCollection : ReadOnlyCollectionBase
    {
        internal DataGridViewSelectedCellCollection(List<DataGridViewCell> l) { foreach (DataGridViewCell c in l) InnerList.Add(c); }
        public DataGridViewCell this[int index] { get { return (DataGridViewCell)InnerList[index]; } }
        public bool Contains(DataGridViewCell dataGridViewCell) { return InnerList.Contains(dataGridViewCell); }
    }

    // ── La grille ──

    public class DataGridView : Control, ISupportInitialize
    {
        private readonly DataGridViewColumnCollection _colonnes;
        private readonly DataGridViewRowCollection _lignes;
        private readonly ListView _liste;
        private DataGridViewCellStyle _style;
        private Control _editeur;
        private DataGridViewCell _celluleEditee, _courante;
        private bool _enEdition, _lectureSeule, _entetesColonnes = true;
        private DataGridViewEditMode _modeEdition = DataGridViewEditMode.EditOnKeystrokeOrF2;
        private DataGridViewSelectionMode _selection = DataGridViewSelectionMode.RowHeaderSelect;
        private DataGridViewAutoSizeColumnsMode _taille = DataGridViewAutoSizeColumnsMode.None;
        private Color _fond = SystemColors.AppWorkspace, _grilleCouleur = SystemColors.ControlDark;
        private BorderStyle _bord = BorderStyle.FixedSingle;

        public DataGridView()
        {
            _colonnes = new DataGridViewColumnCollection(this);
            _lignes = new DataGridViewRowCollection(this);
            _style = new DataGridViewCellStyle();
            _style.BackColor = SystemColors.Window;
            _style.ForeColor = SystemColors.ControlText;
            _style.SelectionBackColor = SystemColors.Highlight;
            _style.SelectionForeColor = SystemColors.HighlightText;
            _style._grille = this;
            RowTemplate = new DataGridViewRow();
            AllowUserToAddRows = true; AllowUserToDeleteRows = true; AllowUserToResizeColumns = true; AllowUserToResizeRows = true;
            RowHeadersVisible = true; MultiSelect = true; StandardTab = false;
            _liste = new ListView();
            _liste.View = View.Details;
            _liste.FullRowSelect = true;
            _liste.GridLines = true;
            _liste.HideSelection = false;
            _liste.BorderStyle = BorderStyle.None;
            _liste.HeaderStyle = ColumnHeaderStyle.Nonclickable;
            _liste.Dock = DockStyle.Fill;
            _liste.MouseClick += ClicListe;
            _liste.MouseDoubleClick += DoubleClicListe;
            _liste.KeyDown += ToucheListe;
            _liste.SelectedIndexChanged += delegate { ChangerCourante(); OnSelectionChanged(EventArgs.Empty); };
            _liste.ColumnWidthChanged += delegate (object s, ColumnWidthChangedEventArgs e) { if (e.ColumnIndex < _colonnes.Count) _colonnes._l[e.ColumnIndex].LargeurLue(_liste.Columns[e.ColumnIndex].Width); };
            Controls.Add(_liste);
        }

        protected override Size DefaultSize { get { return new Size(240, 150); } }

        // ── Propriétés ──

        public DataGridViewColumnCollection Columns { get { return _colonnes; } }
        public DataGridViewRowCollection Rows { get { return _lignes; } }
        public DataGridViewRow RowTemplate { get; set; }
        public DataGridViewCellStyle DefaultCellStyle
        {
            get { return _style; }
            set { _style = value ?? new DataGridViewCellStyle(); _style._grille = this; Rafraichir(); }
        }
        public DataGridViewCellStyle AlternatingRowsDefaultCellStyle { get; set; }
        public DataGridViewCellStyle ColumnHeadersDefaultCellStyle { get; set; }
        public DataGridViewCellStyle RowHeadersDefaultCellStyle { get; set; }
        public DataGridViewCellStyle RowsDefaultCellStyle { get; set; }

        public int ColumnCount
        {
            get { return _colonnes.Count; }
            set
            {
                while (_colonnes.Count < value) { DataGridViewTextBoxColumn c = new DataGridViewTextBoxColumn(); _colonnes.Add(c); }
                while (_colonnes.Count > value) _colonnes.RemoveAt(_colonnes.Count - 1);
            }
        }

        public int RowCount
        {
            get { return _lignes.Count; }
            set
            {
                if (value < 0) throw new ArgumentOutOfRangeException("value");
                if (value > 0 && _colonnes.Count == 0) ColumnCount = 1;
                while (_lignes.Count < value) _lignes.Add();
                while (_lignes.Count > value) _lignes.RemoveAt(_lignes.Count - 1);
            }
        }

        public bool AllowUserToAddRows { get; set; }
        public bool AllowUserToDeleteRows { get; set; }
        public bool AllowUserToOrderColumns { get; set; }
        public bool AllowUserToResizeColumns { get; set; }
        public bool AllowUserToResizeRows { get; set; }
        public bool RowHeadersVisible { get; set; }
        public int RowHeadersWidth { get; set; }
        public DataGridViewRowHeadersWidthSizeMode RowHeadersWidthSizeMode { get; set; }
        public DataGridViewColumnHeadersHeightSizeMode ColumnHeadersHeightSizeMode { get; set; }
        public int ColumnHeadersHeight { get; set; }
        public DataGridViewAutoSizeRowsMode AutoSizeRowsMode { get; set; }
        public DataGridViewCellBorderStyle CellBorderStyle { get; set; }
        public DataGridViewHeaderBorderStyle ColumnHeadersBorderStyle { get; set; }
        public DataGridViewHeaderBorderStyle RowHeadersBorderStyle { get; set; }
        public bool EnableHeadersVisualStyles { get; set; }
        public bool StandardTab { get; set; }
        public bool ShowCellToolTips { get; set; }
        public bool ShowCellErrors { get; set; }
        public bool ShowRowErrors { get; set; }
        public bool ShowEditingIcon { get; set; }
        public bool VirtualMode { get; set; }
        public bool AutoGenerateColumns { get; set; }
        public object DataSource { get; set; }
        public string DataMember { get; set; }
        public ScrollBars ScrollBars { get; set; }
        public DataGridViewClipboardCopyMode ClipboardCopyMode { get; set; }

        public bool ColumnHeadersVisible
        {
            get { return _entetesColonnes; }
            set { _entetesColonnes = value; _liste.HeaderStyle = value ? ColumnHeaderStyle.Nonclickable : ColumnHeaderStyle.None; }
        }

        public DataGridViewEditMode EditMode { get { return _modeEdition; } set { _modeEdition = value; } }
        public bool ReadOnly { get { return _lectureSeule; } set { _lectureSeule = value; if (value) TerminerEdition(true); } }
        public bool MultiSelect { get { return _liste == null || _liste.MultiSelect; } set { if (_liste != null) _liste.MultiSelect = value; } }
        public DataGridViewSelectionMode SelectionMode { get { return _selection; } set { _selection = value; } }
        public DataGridViewAutoSizeColumnsMode AutoSizeColumnsMode { get { return _taille; } set { _taille = value; AjusterColonnes(); } }
        public Color BackgroundColor { get { return _fond; } set { _fond = value; } }
        public Color GridColor { get { return _grilleCouleur; } set { _grilleCouleur = value; } }
        public BorderStyle BorderStyle { get { return _bord; } set { _bord = value; if (_liste != null) _liste.BorderStyle = value; } }
        public bool IsCurrentCellInEditMode { get { return _celluleEditee != null; } }
        public bool IsCurrentCellDirty { get { return _celluleEditee != null; } }
        public Control EditingControl { get { return _editeur; } }
        internal DataGridViewCell CelluleEditee { get { return _celluleEditee; } }

        public DataGridViewCell CurrentCell
        {
            get { return _courante; }
            set
            {
                if (value != null && value.Grille != this) throw new ArgumentException("The cell does not belong to this DataGridView.");
                TerminerEdition(true);
                _courante = value;
                if (value != null && value.RowIndex >= 0)
                {
                    _liste.SelectedIndices.Clear();
                    _liste.Items[value.RowIndex].Selected = true;
                    _liste.Items[value.RowIndex].Focused = true;
                    _liste.EnsureVisible(value.RowIndex);
                }
            }
        }

        public DataGridViewRow CurrentRow { get { return _courante != null ? _courante.OwningRow : null; } }
        public Point CurrentCellAddress { get { return _courante != null ? new Point(_courante.ColumnIndex, _courante.RowIndex) : new Point(-1, -1); } }
        public DataGridViewCell this[int columnIndex, int rowIndex] { get { return _lignes[rowIndex].Cells[columnIndex]; } set { _lignes[rowIndex].Cells[columnIndex] = value; } }
        public DataGridViewCell this[string columnName, int rowIndex] { get { return _lignes[rowIndex].Cells[columnName]; } set { _lignes[rowIndex].Cells[columnName] = value; } }

        public DataGridViewSelectedRowCollection SelectedRows
        {
            get
            {
                List<DataGridViewRow> l = new List<DataGridViewRow>();
                foreach (int i in _liste.SelectedIndices) l.Add(_lignes[i]);
                return new DataGridViewSelectedRowCollection(l);
            }
        }

        public DataGridViewSelectedCellCollection SelectedCells
        {
            get
            {
                List<DataGridViewCell> l = new List<DataGridViewCell>();
                foreach (int i in _liste.SelectedIndices)
                {
                    if (_selection == DataGridViewSelectionMode.FullRowSelect) foreach (DataGridViewCell c in _lignes[i].Cells) l.Add(c);
                    else if (_courante != null && _courante.RowIndex == i) l.Add(_courante);
                    else if (_lignes[i].Cells.Count > 0) l.Add(_lignes[i].Cells[0]);
                }
                return new DataGridViewSelectedCellCollection(l);
            }
        }

        public int FirstDisplayedScrollingRowIndex { get { return _liste.TopItem != null ? _liste.TopItem.Index : -1; } set { if (value >= 0 && value < _lignes.Count) _liste.EnsureVisible(value); } }

        // ── Événements ──

        public event DataGridViewCellEventHandler CellValueChanged, CellEndEdit, CellClick, CellDoubleClick, CellContentClick, CellContentDoubleClick, CellEnter, CellLeave;
        public event DataGridViewCellCancelEventHandler CellBeginEdit;
        public event DataGridViewCellMouseEventHandler CellMouseClick, CellMouseDoubleClick;
        public event DataGridViewDataErrorEventHandler DataError;
        public event DataGridViewCellFormattingEventHandler CellFormatting;
        public event EventHandler SelectionChanged, CurrentCellChanged, CurrentCellDirtyStateChanged;

        protected virtual void OnCellValueChanged(DataGridViewCellEventArgs e) { DataGridViewCellEventHandler h = CellValueChanged; if (h != null) h(this, e); }
        protected virtual void OnCellEndEdit(DataGridViewCellEventArgs e) { DataGridViewCellEventHandler h = CellEndEdit; if (h != null) h(this, e); }
        protected virtual void OnCellBeginEdit(DataGridViewCellCancelEventArgs e) { DataGridViewCellCancelEventHandler h = CellBeginEdit; if (h != null) h(this, e); }
        protected virtual void OnCellClick(DataGridViewCellEventArgs e) { DataGridViewCellEventHandler h = CellClick; if (h != null) h(this, e); }
        protected virtual void OnCellDoubleClick(DataGridViewCellEventArgs e) { DataGridViewCellEventHandler h = CellDoubleClick; if (h != null) h(this, e); }
        protected virtual void OnCellContentClick(DataGridViewCellEventArgs e) { DataGridViewCellEventHandler h = CellContentClick; if (h != null) h(this, e); }
        protected virtual void OnCellMouseClick(DataGridViewCellMouseEventArgs e) { DataGridViewCellMouseEventHandler h = CellMouseClick; if (h != null) h(this, e); }
        protected virtual void OnSelectionChanged(EventArgs e) { EventHandler h = SelectionChanged; if (h != null) h(this, e); }
        protected virtual void OnCurrentCellChanged(EventArgs e) { EventHandler h = CurrentCellChanged; if (h != null) h(this, e); }
        protected virtual void OnCurrentCellDirtyStateChanged(EventArgs e) { EventHandler h = CurrentCellDirtyStateChanged; if (h != null) h(this, e); }
        protected virtual void OnDataError(bool displayErrorDialogIfNoHandler, DataGridViewDataErrorEventArgs e)
        {
            DataGridViewDataErrorEventHandler h = DataError;
            if (h != null) h(this, e);
            else if (displayErrorDialogIfNoHandler) MessageBoxW(IsHandleCreated ? Handle : IntPtr.Zero, e.Exception != null ? e.Exception.Message : "", "DataGridView", 0x10); // MB_ICONERROR
        }

        [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern int MessageBoxW(IntPtr hWnd, string lpText, string lpCaption, uint uType);

        // ── Méthodes publiques ──

        public void BeginInit() { }
        public void EndInit() { }
        public void ClearSelection() { _liste.SelectedIndices.Clear(); }
        public bool BeginEdit(bool selectAll) { return _courante != null && Editer(_courante, selectAll); }
        public bool EndEdit() { return TerminerEdition(true); }
        public bool EndEdit(DataGridViewDataErrorContexts context) { return TerminerEdition(true); }
        public bool CancelEdit() { return TerminerEdition(false); }
        public bool CommitEdit(DataGridViewDataErrorContexts context) { return Valider(); }
        public void NotifyCurrentCellDirty(bool dirty) { if (dirty) OnCurrentCellDirtyStateChanged(EventArgs.Empty); }
        public void AutoResizeColumns() { AutoResizeColumns(DataGridViewAutoSizeColumnsMode.AllCells); }
        public void AutoResizeColumns(DataGridViewAutoSizeColumnsMode autoSizeColumnsMode) { for (int i = 0; i < _colonnes.Count; i++) AutoResizeColumn(i); }
        public void AutoResizeColumn(int columnIndex) { AutoResizeColumn(columnIndex, DataGridViewAutoSizeColumnMode.AllCells); }
        public void AutoResizeColumn(int columnIndex, DataGridViewAutoSizeColumnMode autoSizeColumnMode)
        {
            DataGridViewColumn c = _colonnes[columnIndex];
            int l = TextRenderer.MeasureText(c.HeaderText, Font).Width;
            foreach (DataGridViewRow r in _lignes._l) l = Math.Max(l, TextRenderer.MeasureText(r.Cells[columnIndex].TexteAffiche(), Font).Width);
            c.Width = l + 12;
        }
        public void AutoResizeRows() { }
        public void AutoResizeColumnHeadersHeight() { }
        public void InvalidateCell(int columnIndex, int rowIndex) { AfficherCellule(_lignes[rowIndex].Cells[columnIndex]); }
        public void InvalidateRow(int rowIndex) { foreach (DataGridViewCell c in _lignes[rowIndex].Cells) AfficherCellule(c); }
        public void InvalidateColumn(int columnIndex) { foreach (DataGridViewRow r in _lignes._l) AfficherCellule(r.Cells[columnIndex]); }
        public void UpdateCellValue(int columnIndex, int rowIndex) { InvalidateCell(columnIndex, rowIndex); }
        public void Sort(DataGridViewColumn dataGridViewColumn, ListSortDirection direction)
        {
            int i = dataGridViewColumn.Index;
            List<DataGridViewRow> l = new List<DataGridViewRow>(_lignes._l);
            l.Sort((a, b) =>
            {
                object va = a.Cells[i].Value, vb = b.Cells[i].Value;
                int r = va is IComparable && vb != null && va.GetType() == vb.GetType() ? ((IComparable)va).CompareTo(vb) : string.Compare(a.Cells[i].TexteAffiche(), b.Cells[i].TexteAffiche(), StringComparison.CurrentCulture);
                return direction == ListSortDirection.Ascending ? r : -r;
            });
            _lignes._l.Clear();
            _lignes._l.AddRange(l);
            for (int k = 0; k < l.Count; k++) l[k]._index = k;
            Reconstruire();
        }

        public HitTestInfo HitTest(int x, int y)
        {
            Point p = _liste.PointToClient(PointToScreen(new Point(x, y)));
            ListViewHitTestInfo h = _liste.HitTest(p.X, p.Y);
            if (h.Item == null) return HitTestInfo.Nowhere;
            int col = h.SubItem != null ? h.Item.SubItems.IndexOf(h.SubItem) : 0;
            return new HitTestInfo(h.Item.Index, col, DataGridViewHitTestType.Cell);
        }

        public Rectangle GetCellDisplayRectangle(int columnIndex, int rowIndex, bool cutOverflow)
        {
            Rectangle r = RectangleCellule(columnIndex, rowIndex);
            if (r.IsEmpty) return r;
            Point p = PointToClient(_liste.PointToScreen(r.Location));
            return new Rectangle(p, r.Size);
        }

        public sealed class HitTestInfo
        {
            public static readonly HitTestInfo Nowhere = new HitTestInfo(-1, -1, DataGridViewHitTestType.None);
            internal HitTestInfo(int row, int column, DataGridViewHitTestType type) { RowIndex = row; ColumnIndex = column; Type = type; }
            public int RowIndex { get; private set; }
            public int ColumnIndex { get; private set; }
            public DataGridViewHitTestType Type { get; private set; }
            public int ColumnX { get { return 0; } }
            public int RowY { get { return 0; } }
        }

        // ── Liste native ──

        // Une colonne de la grille = une colonne de la liste.
        internal void ColonneAjoutee(int index)
        {
            DataGridViewColumn c = _colonnes[index];
            ColumnHeader h = new ColumnHeader();
            h.Text = c.HeaderText; h.Width = c.Width;
            _liste.Columns.Insert(index, h);
            foreach (DataGridViewRow r in _lignes._l)
            {
                DataGridViewCell cel = c.CellTemplate != null ? (DataGridViewCell)c.CellTemplate.Clone() : new DataGridViewTextBoxCell();
                r.Cells.Insert(index, cel);
            }
            Reconstruire();
            AjusterColonnes();
        }

        internal void ColonneRetiree(int index)
        {
            TerminerEdition(false);
            if (index < _liste.Columns.Count) _liste.Columns.RemoveAt(index);
            foreach (DataGridViewRow r in _lignes._l) if (index < r.Cells.Count) r.Cells.RemoveAt(index);
            Reconstruire();
        }

        internal void PousserColonne(DataGridViewColumn c)
        {
            if (c.Index < 0 || c.Index >= _liste.Columns.Count) return;
            ColumnHeader h = _liste.Columns[c.Index];
            if (h.Text != c.HeaderText) h.Text = c.HeaderText;
            if (h.Width != c.Width) h.Width = c.Width;
        }

        private ListViewItem Element(DataGridViewRow r)
        {
            string[] t = new string[Math.Max(1, _colonnes.Count)];
            for (int i = 0; i < t.Length; i++) t[i] = i < r.Cells.Count ? Texte(r.Cells[i]) : "";
            ListViewItem e = new ListViewItem(t);
            e.UseItemStyleForSubItems = false;
            Colorer(e, r);
            return e;
        }

        private void Colorer(ListViewItem e, DataGridViewRow r)
        {
            for (int i = 0; i < r.Cells.Count && i < e.SubItems.Count; i++)
            {
                DataGridViewCellStyle s = r.Cells[i].InheritedStyle;
                if (!s.BackColor.IsEmpty) e.SubItems[i].BackColor = s.BackColor;
                if (!s.ForeColor.IsEmpty) e.SubItems[i].ForeColor = s.ForeColor;
            }
        }

        private string Texte(DataGridViewCell c)
        {
            string t;
            try { t = c.TexteAffiche(); }
            catch (Exception ex) { OnDataError(false, new DataGridViewDataErrorEventArgs(ex, c.ColumnIndex, c.RowIndex, DataGridViewDataErrorContexts.Formatting | DataGridViewDataErrorContexts.Display)); t = ""; }
            DataGridViewCellFormattingEventHandler h = CellFormatting;
            if (h != null && c.RowIndex >= 0)
            {
                DataGridViewCellFormattingEventArgs a = new DataGridViewCellFormattingEventArgs(c.ColumnIndex, c.RowIndex, c.Value, typeof(string), c.InheritedStyle);
                h(this, a);
                if (a.FormattingApplied && a.Value != null) t = a.Value.ToString();
            }
            return t;
        }

        internal void LigneAjoutee(int index) { _liste.Items.Insert(index, Element(_lignes[index])); }

        internal void LigneRetiree(int index, DataGridViewRow r)
        {
            if (_courante != null && _courante.OwningRow == r) _courante = null;
            if (index < _liste.Items.Count) _liste.Items.RemoveAt(index);
        }

        internal void LignesVidees() { _courante = null; _liste.Items.Clear(); }

        private void Reconstruire()
        {
            _liste.BeginUpdate();
            _liste.Items.Clear();
            foreach (DataGridViewRow r in _lignes._l) _liste.Items.Add(Element(r));
            _liste.EndUpdate();
        }

        internal void Rafraichir()
        {
            if (_liste == null) return;
            _liste.BackColor = _style.BackColor.IsEmpty ? SystemColors.Window : _style.BackColor;
            _liste.ForeColor = _style.ForeColor.IsEmpty ? SystemColors.WindowText : _style.ForeColor;
            for (int i = 0; i < _lignes.Count && i < _liste.Items.Count; i++) Colorer(_liste.Items[i], _lignes[i]);
            _liste.Invalidate();
        }

        internal void AfficherCellule(DataGridViewCell c)
        {
            int r = c.RowIndex, col = c.ColumnIndex;
            if (r < 0 || r >= _liste.Items.Count || col < 0) return;
            ListViewItem e = _liste.Items[r];
            while (e.SubItems.Count <= col) e.SubItems.Add("");
            string t = Texte(c);
            if (e.SubItems[col].Text != t) e.SubItems[col].Text = t;
        }

        internal void SignalerValeur(int col, int ligne) { if (col >= 0 && ligne >= 0) OnCellValueChanged(new DataGridViewCellEventArgs(col, ligne)); }

        internal bool LigneChoisie(int i) { return i < _liste.Items.Count && _liste.Items[i].Selected; }
        internal void ChoisirLigne(int i, bool oui) { if (i < _liste.Items.Count) _liste.Items[i].Selected = oui; }

        // Colonnes en mode Fill : se partagent la largeur restante.
        internal void AjusterColonnes()
        {
            if (_liste == null || _colonnes.Count == 0) return;
            int fixe = 0; float poids = 0;
            foreach (DataGridViewColumn c in _colonnes._l)
            {
                if (c.InheritedAutoSizeMode == DataGridViewAutoSizeColumnMode.Fill) poids += c.FillWeight;
                else fixe += c.Width;
            }
            if (poids <= 0) return;
            int reste = Math.Max(0, _liste.ClientSize.Width - fixe - 4);
            foreach (DataGridViewColumn c in _colonnes._l)
                if (c.InheritedAutoSizeMode == DataGridViewAutoSizeColumnMode.Fill)
                    c.Width = Math.Max(c.MinimumWidth, (int)(reste * c.FillWeight / poids));
        }

        protected override void OnResize(EventArgs e) { base.OnResize(e); AjusterColonnes(); }

        private void Courante(DataGridViewCell c)
        {
            if (c == _courante) return;
            DataGridViewCell avant = _courante;
            if (avant != null && avant.RowIndex >= 0) { DataGridViewCellEventHandler h = CellLeave; if (h != null) h(this, new DataGridViewCellEventArgs(avant.ColumnIndex, avant.RowIndex)); }
            _courante = c;
            if (c != null) { DataGridViewCellEventHandler h = CellEnter; if (h != null) h(this, new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex)); }
            OnCurrentCellChanged(EventArgs.Empty);
        }

        private void ChangerCourante()
        {
            if (_liste.SelectedIndices.Count == 0) return;
            int i = _liste.SelectedIndices[0];
            int col = _courante != null && _courante.ColumnIndex >= 0 ? _courante.ColumnIndex : 0;
            if (i < _lignes.Count && col < _lignes[i].Cells.Count)
            {
                DataGridViewCell c = _lignes[i].Cells[col];
                Courante(c);
            }
        }

        private DataGridViewCell CelluleEn(Point p)
        {
            ListViewHitTestInfo h = _liste.HitTest(p.X, p.Y);
            if (h.Item == null) return null;
            int i = h.Item.Index;
            int col = h.SubItem != null ? h.Item.SubItems.IndexOf(h.SubItem) : 0;
            if (i < 0 || i >= _lignes.Count || col < 0 || col >= _lignes[i].Cells.Count) return null;
            return _lignes[i].Cells[col];
        }

        private void ClicListe(object sender, MouseEventArgs e)
        {
            DataGridViewCell c = CelluleEn(e.Location);
            if (c == null) return;
            TerminerEdition(true);
            bool changee = c != _courante;
            Courante(c);
            OnCellMouseClick(new DataGridViewCellMouseEventArgs(c.ColumnIndex, c.RowIndex, e.X, e.Y, e));
            OnCellClick(new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex));
            DataGridViewCheckBoxCell cc = c as DataGridViewCheckBoxCell;
            if (cc != null && !cc.ReadOnly) { cc.Basculer(); OnCellContentClick(new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex)); return; }
            if (c is DataGridViewButtonCell || c is DataGridViewLinkCell) { OnCellContentClick(new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex)); return; }
            if (_modeEdition == DataGridViewEditMode.EditOnEnter || c is DataGridViewComboBoxCell && !changee) Editer(c, true);
        }

        private void DoubleClicListe(object sender, MouseEventArgs e)
        {
            DataGridViewCell c = CelluleEn(e.Location);
            if (c == null) return;
            DataGridViewCellMouseEventHandler hm = CellMouseDoubleClick;
            if (hm != null) hm(this, new DataGridViewCellMouseEventArgs(c.ColumnIndex, c.RowIndex, e.X, e.Y, e));
            OnCellDoubleClick(new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex));
            DataGridViewCellEventHandler hc = CellContentDoubleClick;
            if (hc != null) hc(this, new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex));
            if (_modeEdition != DataGridViewEditMode.EditProgrammatically && !(c is DataGridViewCheckBoxCell)) Editer(c, true);
        }

        private void ToucheListe(object sender, KeyEventArgs e)
        {
            if (_courante == null) ChangerCourante();
            if (_courante == null) return;
            int col = _courante.ColumnIndex, ligne = _courante.RowIndex;
            switch (e.KeyCode)
            {
                case Keys.F2:
                    if (_modeEdition != DataGridViewEditMode.EditProgrammatically && _modeEdition != DataGridViewEditMode.EditOnKeystroke) { Editer(_courante, true); e.Handled = true; }
                    break;
                case Keys.Space:
                    DataGridViewCheckBoxCell cc = _courante as DataGridViewCheckBoxCell;
                    if (cc != null && !cc.ReadOnly) { cc.Basculer(); e.Handled = true; }
                    break;
                case Keys.Left:
                    if (col > 0) { Courante(_lignes[ligne].Cells[col - 1]); e.Handled = true; }
                    break;
                case Keys.Right:
                    if (col + 1 < _lignes[ligne].Cells.Count) { Courante(_lignes[ligne].Cells[col + 1]); e.Handled = true; }
                    break;
                case Keys.Delete:
                    if (AllowUserToDeleteRows && !_lectureSeule && _selection == DataGridViewSelectionMode.FullRowSelect)
                    {
                        List<DataGridViewRow> l = new List<DataGridViewRow>();
                        foreach (int i in _liste.SelectedIndices) l.Add(_lignes[i]);
                        foreach (DataGridViewRow r in l) _lignes.Remove(r);
                        e.Handled = true;
                    }
                    break;
            }
        }

        // ── Édition en place ──

        // Rectangle de la cellule dans la liste (LVM_GETSUBITEMRECT).
        private Rectangle RectangleCellule(int col, int ligne)
        {
            if (!_liste.IsHandleCreated || ligne < 0 || ligne >= _liste.Items.Count) return Rectangle.Empty;
            IntPtr h = Tampon.Zero(16);
            try
            {
                System.Runtime.InteropServices.Marshal.WriteInt32(h, 4, col);
                if (Natif.SendMessageW(_liste.Handle, 0x1038, new IntPtr(ligne), h) == IntPtr.Zero) return Rectangle.Empty;
                int l = System.Runtime.InteropServices.Marshal.ReadInt32(h, 0), t = System.Runtime.InteropServices.Marshal.ReadInt32(h, 4);
                int r = System.Runtime.InteropServices.Marshal.ReadInt32(h, 8), b = System.Runtime.InteropServices.Marshal.ReadInt32(h, 12);
                if (col == 0 && _colonnes.Count > 0) r = l + _liste.Columns[0].Width;
                return Rectangle.FromLTRB(l, t, r, b);
            }
            finally { System.Runtime.InteropServices.Marshal.FreeHGlobal(h); }
        }

        private bool Editer(DataGridViewCell c, bool toutChoisir)
        {
            if (c == null || c.ReadOnly || c.EditType == null || _celluleEditee == c) return false;
            TerminerEdition(true);
            DataGridViewCellCancelEventArgs a = new DataGridViewCellCancelEventArgs(c.ColumnIndex, c.RowIndex);
            OnCellBeginEdit(a);
            if (a.Cancel) return false;
            Rectangle r = RectangleCellule(c.ColumnIndex, c.RowIndex);
            if (r.IsEmpty) return false;
            _courante = c;
            _celluleEditee = c;
            DataGridViewComboBoxCell cb = c as DataGridViewComboBoxCell;
            if (cb != null)
            {
                ComboBox box = new ComboBox();
                box.DropDownStyle = ComboBoxStyle.DropDownList;
                foreach (object o in cb.Items) box.Items.Add(o);
                int i = c.Value != null ? IndexDans(cb, c.Value) : -1;
                box.SelectedIndex = i;
                box.SelectionChangeCommitted += delegate { OnCurrentCellDirtyStateChanged(EventArgs.Empty); };
                _editeur = box;
            }
            else
            {
                TextBox t = new TextBox();
                t.BorderStyle = BorderStyle.None;
                t.Text = c.Value == null ? "" : c.TexteAffiche();
                DataGridViewTextBoxCell tc = c as DataGridViewTextBoxCell;
                if (tc != null) t.MaxLength = tc.MaxInputLength;
                t.TextChanged += delegate { OnCurrentCellDirtyStateChanged(EventArgs.Empty); };
                _editeur = t;
            }
            _editeur.Bounds = new Rectangle(r.X + 1, r.Y + 1, Math.Max(10, r.Width - 1), Math.Max(10, r.Height - 1));
            _editeur.KeyDown += ToucheEditeur;
            _editeur.Leave += delegate { TerminerEdition(true); };
            _liste.Controls.Add(_editeur);
            _editeur.BringToFront();
            _editeur.Focus();
            TextBox tb = _editeur as TextBox;
            if (tb != null) { if (toutChoisir) tb.SelectAll(); else tb.SelectionStart = tb.TextLength; }
            return true;
        }

        private static int IndexDans(DataGridViewComboBoxCell cb, object v)
        {
            int i = cb.Items.IndexOf(v);
            if (i >= 0) return i;
            string t = v.ToString();
            for (int k = 0; k < cb.Items.Count; k++) if (cb.Items[k].ToString() == t) return k;
            return -1;
        }

        private void ToucheEditeur(object sender, KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Return) { TerminerEdition(true); _liste.Focus(); e.Handled = true; }
            else if (e.KeyCode == Keys.Escape) { TerminerEdition(false); _liste.Focus(); e.Handled = true; }
        }

        // Valeur de l'éditeur → cellule.
        private bool Valider()
        {
            if (_celluleEditee == null || _editeur == null) return true;
            DataGridViewCell c = _celluleEditee;
            try
            {
                ComboBox box = _editeur as ComboBox;
                if (box != null) { if (box.SelectedIndex >= 0) c.Value = box.SelectedItem; }
                else c.Value = c.ValeurDeTexte(_editeur.Text);
                return true;
            }
            catch (Exception ex)
            {
                DataGridViewDataErrorEventArgs a = new DataGridViewDataErrorEventArgs(ex, c.ColumnIndex, c.RowIndex, DataGridViewDataErrorContexts.Parsing | DataGridViewDataErrorContexts.Commit);
                OnDataError(true, a);
                return false;
            }
        }

        internal bool TerminerEdition(bool garder)
        {
            if (_enEdition || _celluleEditee == null) return true;
            _enEdition = true;
            try
            {
                DataGridViewCell c = _celluleEditee;
                bool ok = !garder || Valider();
                Control ed = _editeur;
                _celluleEditee = null;
                _editeur = null;
                if (ed != null) { _liste.Controls.Remove(ed); ed.Dispose(); }
                if (c.RowIndex >= 0) OnCellEndEdit(new DataGridViewCellEventArgs(c.ColumnIndex, c.RowIndex));
                return ok;
            }
            finally { _enEdition = false; }
        }
    }

    public enum DataGridViewHitTestType { None = 0, Cell = 1, ColumnHeader = 2, RowHeader = 3, TopLeftHeader = 4, HorizontalScrollBar = 5, VerticalScrollBar = 6 }
    public enum DataGridViewClipboardCopyMode { Disable = 0, EnableWithAutoHeaderText = 1, EnableWithoutHeaderText = 2, EnableAlwaysIncludeHeaderText = 3 }
}
