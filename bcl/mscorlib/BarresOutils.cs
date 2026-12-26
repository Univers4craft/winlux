// System.Windows.Forms de la mscorlib Winlux, lot 5 (#733) : menus, barres
// d'outils et barres d'état. Le modèle (ToolStripItem et ses dérivés) vit
// ici ; l'affichage est confié à nos contrôles natifs : menus de notre
// user32 (CreateMenu, SetMenu, TrackPopupMenuEx, WM_INITMENUPOPUP),
// ToolbarWindow32 et msctls_statusbar32 de notre comctl32. Les anciens
// Menu, MenuItem, MainMenu et ContextMenu passent par les mêmes menus.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « ToolStrip », « ToolStripItem », « ToolStripMenuItem », « MenuStrip »,
// « ContextMenuStrip », « StatusStrip », « ToolStripControlHost »,
// « ToolStripRenderer », « Menu », « MenuItem », « ContextMenu ») et celle
// de l'API Win32 (menus, TBBUTTON, messages TB_* et SB_*). Aucun code de
// Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Text;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Windows.Forms
{
    public enum ToolStripItemDisplayStyle { None = 0, Text = 1, Image = 2, ImageAndText = 3 }
    public enum ToolStripItemAlignment { Left = 0, Right = 1 }
    public enum ToolStripItemOverflow { Never = 0, Always = 1, AsNeeded = 2 }
    public enum ToolStripItemPlacement { Main = 0, Overflow = 1, None = 2 }
    public enum ToolStripItemImageScaling { None = 0, SizeToFit = 1 }
    public enum ToolStripGripStyle { Hidden = 0, Visible = 1 }
    public enum ToolStripLayoutStyle { StackWithOverflow = 0, HorizontalStackWithOverflow = 1, VerticalStackWithOverflow = 2, Flow = 3, Table = 4 }
    public enum ToolStripRenderMode { Custom = 0, System = 1, Professional = 2, ManagerRenderMode = 3 }
    public enum ToolStripTextDirection { Inherit = 0, Horizontal = 1, Vertical90 = 2, Vertical270 = 3 }
    public enum ToolStripDropDownDirection { AboveLeft = 0, AboveRight = 1, BelowLeft = 2, BelowRight = 3, Left = 4, Right = 5, Default = 7 }
    public enum ToolStripDropDownCloseReason { AppFocusChange = 0, AppClicked = 1, ItemClicked = 2, Keyboard = 3, CloseCalled = 4 }
    public enum ToolStripStatusLabelBorderSides { None = 0, Left = 1, Top = 2, Right = 4, Bottom = 8, All = 15 }
    public enum MenuMerge { Add = 0, Replace = 1, MergeItems = 2, Remove = 3 }
    public enum ArrowDirection { Left = 0, Up = 1, Right = 16, Down = 17 }

    // ── Arguments d'événements ──

    public class ToolStripItemClickedEventArgs : EventArgs
    {
        private readonly ToolStripItem _i;
        public ToolStripItemClickedEventArgs(ToolStripItem clickedItem) { _i = clickedItem; }
        public ToolStripItem ClickedItem { get { return _i; } }
    }
    public delegate void ToolStripItemClickedEventHandler(object sender, ToolStripItemClickedEventArgs e);

    public class ToolStripItemEventArgs : EventArgs
    {
        private readonly ToolStripItem _i;
        public ToolStripItemEventArgs(ToolStripItem item) { _i = item; }
        public ToolStripItem Item { get { return _i; } }
    }
    public delegate void ToolStripItemEventHandler(object sender, ToolStripItemEventArgs e);

    public class ToolStripDropDownClosedEventArgs : EventArgs
    {
        private readonly ToolStripDropDownCloseReason _r;
        public ToolStripDropDownClosedEventArgs(ToolStripDropDownCloseReason reason) { _r = reason; }
        public ToolStripDropDownCloseReason CloseReason { get { return _r; } }
    }
    public delegate void ToolStripDropDownClosedEventHandler(object sender, ToolStripDropDownClosedEventArgs e);

    public class ToolStripDropDownClosingEventArgs : CancelEventArgs
    {
        private readonly ToolStripDropDownCloseReason _r;
        public ToolStripDropDownClosingEventArgs(ToolStripDropDownCloseReason reason) { _r = reason; }
        public ToolStripDropDownCloseReason CloseReason { get { return _r; } }
    }
    public delegate void ToolStripDropDownClosingEventHandler(object sender, ToolStripDropDownClosingEventArgs e);

    public class ToolStripRenderEventArgs : EventArgs
    {
        private readonly Graphics _g;
        private readonly ToolStrip _s;
        public ToolStripRenderEventArgs(Graphics g, ToolStrip toolStrip) { _g = g; _s = toolStrip; }
        public Graphics Graphics { get { return _g; } }
        public ToolStrip ToolStrip { get { return _s; } }
        public Rectangle AffectedBounds { get { return _s != null ? new Rectangle(Point.Empty, _s.Size) : Rectangle.Empty; } }
        public Color BackColor { get { return _s != null ? _s.BackColor : SystemColors.Control; } }
        public Rectangle ConnectedArea { get { return Rectangle.Empty; } }
    }
    public delegate void ToolStripRenderEventHandler(object sender, ToolStripRenderEventArgs e);

    public class ToolStripItemRenderEventArgs : EventArgs
    {
        private readonly Graphics _g;
        private readonly ToolStripItem _i;
        public ToolStripItemRenderEventArgs(Graphics g, ToolStripItem item) { _g = g; _i = item; }
        public Graphics Graphics { get { return _g; } }
        public ToolStripItem Item { get { return _i; } }
        public ToolStrip ToolStrip { get { return _i != null ? _i.Owner : null; } }
    }
    public delegate void ToolStripItemRenderEventHandler(object sender, ToolStripItemRenderEventArgs e);

    public class ToolStripItemTextRenderEventArgs : ToolStripItemRenderEventArgs
    {
        public ToolStripItemTextRenderEventArgs(Graphics g, ToolStripItem item, string text, Rectangle textRectangle, Color textColor, Font textFont, TextFormatFlags format) : base(g, item)
        {
            Text = text; TextRectangle = textRectangle; TextColor = textColor; TextFont = textFont; TextFormat = format;
        }
        public ToolStripItemTextRenderEventArgs(Graphics g, ToolStripItem item, string text, Rectangle textRectangle, Color textColor, Font textFont, ContentAlignment textAlign) : this(g, item, text, textRectangle, textColor, textFont, TextFormatFlags.Default) { }
        public string Text { get; set; }
        public Rectangle TextRectangle { get; set; }
        public Color TextColor { get; set; }
        public Font TextFont { get; set; }
        public TextFormatFlags TextFormat { get; set; }
        public ToolStripTextDirection TextDirection { get; set; }
    }
    public delegate void ToolStripItemTextRenderEventHandler(object sender, ToolStripItemTextRenderEventArgs e);

    public class ToolStripItemImageRenderEventArgs : ToolStripItemRenderEventArgs
    {
        private readonly Image _image;
        private readonly Rectangle _r;
        public ToolStripItemImageRenderEventArgs(Graphics g, ToolStripItem item, Rectangle imageRectangle) : this(g, item, item != null ? item.Image : null, imageRectangle) { }
        public ToolStripItemImageRenderEventArgs(Graphics g, ToolStripItem item, Image image, Rectangle imageRectangle) : base(g, item) { _image = image; _r = imageRectangle; }
        public Image Image { get { return _image; } }
        public Rectangle ImageRectangle { get { return _r; } }
    }
    public delegate void ToolStripItemImageRenderEventHandler(object sender, ToolStripItemImageRenderEventArgs e);

    public class ToolStripArrowRenderEventArgs : EventArgs
    {
        public ToolStripArrowRenderEventArgs(Graphics g, ToolStripItem toolStripItem, Rectangle arrowRectangle, Color arrowColor, ArrowDirection arrowDirection)
        {
            Graphics = g; Item = toolStripItem; ArrowRectangle = arrowRectangle; ArrowColor = arrowColor; Direction = arrowDirection;
        }
        public Graphics Graphics { get; private set; }
        public ToolStripItem Item { get; private set; }
        public Rectangle ArrowRectangle { get; set; }
        public Color ArrowColor { get; set; }
        public ArrowDirection Direction { get; set; }
    }

    public class ToolStripSeparatorRenderEventArgs : ToolStripItemRenderEventArgs
    {
        private readonly bool _v;
        public ToolStripSeparatorRenderEventArgs(Graphics g, ToolStripSeparator separator, bool vertical) : base(g, separator) { _v = vertical; }
        public bool Vertical { get { return _v; } }
    }

    // ── Rendu : nos contrôles natifs dessinent eux-mêmes ; un moteur de rendu
    // propre au programme est gardé et ses méthodes restent appelables. ──

    public abstract class ToolStripRenderer
    {
        public event ToolStripRenderEventHandler RenderToolStripBackground, RenderToolStripBorder;
        public event ToolStripItemRenderEventHandler RenderButtonBackground, RenderMenuItemBackground, RenderItemBackground, RenderDropDownButtonBackground, RenderSplitButtonBackground, RenderLabelBackground;
        public event ToolStripItemTextRenderEventHandler RenderItemText;
        public event ToolStripItemImageRenderEventHandler RenderItemImage, RenderItemCheck;

        protected internal virtual void Initialize(ToolStrip toolStrip) { }
        protected internal virtual void InitializeItem(ToolStripItem item) { }
        protected internal virtual void InitializePanel(Control toolStripPanel) { }

        public void DrawToolStripBackground(ToolStripRenderEventArgs e) { OnRenderToolStripBackground(e); }
        public void DrawToolStripBorder(ToolStripRenderEventArgs e) { OnRenderToolStripBorder(e); }
        public void DrawButtonBackground(ToolStripItemRenderEventArgs e) { OnRenderButtonBackground(e); }
        public void DrawMenuItemBackground(ToolStripItemRenderEventArgs e) { OnRenderMenuItemBackground(e); }
        public void DrawItemBackground(ToolStripItemRenderEventArgs e) { OnRenderItemBackground(e); }
        public void DrawItemText(ToolStripItemTextRenderEventArgs e) { OnRenderItemText(e); }
        public void DrawItemImage(ToolStripItemImageRenderEventArgs e) { OnRenderItemImage(e); }
        public void DrawItemCheck(ToolStripItemImageRenderEventArgs e) { OnRenderItemCheck(e); }

        protected virtual void OnRenderToolStripBackground(ToolStripRenderEventArgs e) { ToolStripRenderEventHandler h = RenderToolStripBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderToolStripBorder(ToolStripRenderEventArgs e) { ToolStripRenderEventHandler h = RenderToolStripBorder; if (h != null) h(this, e); }
        protected virtual void OnRenderButtonBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderButtonBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderMenuItemBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderItemBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderItemBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderDropDownButtonBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderDropDownButtonBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderSplitButtonBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderSplitButtonBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderLabelBackground(ToolStripItemRenderEventArgs e) { ToolStripItemRenderEventHandler h = RenderLabelBackground; if (h != null) h(this, e); }
        protected virtual void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
        {
            ToolStripItemTextRenderEventHandler h = RenderItemText;
            if (h != null) h(this, e);
            else if (e.Graphics != null && !string.IsNullOrEmpty(e.Text)) TextRenderer.DrawText(e.Graphics, e.Text, e.TextFont, e.TextRectangle, e.TextColor, e.TextFormat);
        }
        protected virtual void OnRenderItemImage(ToolStripItemImageRenderEventArgs e)
        {
            ToolStripItemImageRenderEventHandler h = RenderItemImage;
            if (h != null) h(this, e);
            else if (e.Graphics != null && e.Image != null) e.Graphics.DrawImage(e.Image, e.ImageRectangle);
        }
        protected virtual void OnRenderItemCheck(ToolStripItemImageRenderEventArgs e) { ToolStripItemImageRenderEventHandler h = RenderItemCheck; if (h != null) h(this, e); }
        protected virtual void OnRenderArrow(ToolStripArrowRenderEventArgs e) { }
        protected virtual void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e) { }
        protected virtual void OnRenderImageMargin(ToolStripRenderEventArgs e) { }
        protected virtual void OnRenderGrip(ToolStripRenderEventArgs e) { }
        protected virtual void OnRenderOverflowButtonBackground(ToolStripItemRenderEventArgs e) { }
        protected virtual void OnRenderStatusStripSizingGrip(ToolStripRenderEventArgs e) { }
        protected virtual void OnRenderToolStripContentPanelBackground(ToolStripRenderEventArgs e) { }
        protected virtual void OnRenderToolStripStatusLabelBackground(ToolStripItemRenderEventArgs e) { }

        public static Image CreateDisabledImage(Image normalImage) { return normalImage; }
    }

    public class ToolStripSystemRenderer : ToolStripRenderer
    {
        public ToolStripSystemRenderer() { }
    }

    public class ProfessionalColorTable
    {
        public ProfessionalColorTable() { }
        public bool UseSystemColors { get; set; }
        public virtual Color ButtonCheckedGradientBegin { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonCheckedGradientEnd { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonCheckedGradientMiddle { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonCheckedHighlight { get { return SystemColors.Highlight; } }
        public virtual Color ButtonCheckedHighlightBorder { get { return SystemColors.Highlight; } }
        public virtual Color ButtonPressedBorder { get { return SystemColors.Highlight; } }
        public virtual Color ButtonPressedGradientBegin { get { return SystemColors.ControlDark; } }
        public virtual Color ButtonPressedGradientEnd { get { return SystemColors.ControlDark; } }
        public virtual Color ButtonPressedGradientMiddle { get { return SystemColors.ControlDark; } }
        public virtual Color ButtonPressedHighlight { get { return SystemColors.Highlight; } }
        public virtual Color ButtonPressedHighlightBorder { get { return SystemColors.Highlight; } }
        public virtual Color ButtonSelectedBorder { get { return SystemColors.Highlight; } }
        public virtual Color ButtonSelectedGradientBegin { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonSelectedGradientEnd { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonSelectedGradientMiddle { get { return SystemColors.ControlLight; } }
        public virtual Color ButtonSelectedHighlight { get { return SystemColors.Highlight; } }
        public virtual Color ButtonSelectedHighlightBorder { get { return SystemColors.Highlight; } }
        public virtual Color CheckBackground { get { return SystemColors.ControlLight; } }
        public virtual Color CheckPressedBackground { get { return SystemColors.ControlDark; } }
        public virtual Color CheckSelectedBackground { get { return SystemColors.ControlLight; } }
        public virtual Color GripDark { get { return SystemColors.ControlDark; } }
        public virtual Color GripLight { get { return SystemColors.ControlLightLight; } }
        public virtual Color ImageMarginGradientBegin { get { return SystemColors.Control; } }
        public virtual Color ImageMarginGradientEnd { get { return SystemColors.Control; } }
        public virtual Color ImageMarginGradientMiddle { get { return SystemColors.Control; } }
        public virtual Color MenuBorder { get { return SystemColors.ControlDark; } }
        public virtual Color MenuItemBorder { get { return SystemColors.Highlight; } }
        public virtual Color MenuItemPressedGradientBegin { get { return SystemColors.Control; } }
        public virtual Color MenuItemPressedGradientEnd { get { return SystemColors.Control; } }
        public virtual Color MenuItemPressedGradientMiddle { get { return SystemColors.Control; } }
        public virtual Color MenuItemSelected { get { return SystemColors.Highlight; } }
        public virtual Color MenuItemSelectedGradientBegin { get { return SystemColors.Highlight; } }
        public virtual Color MenuItemSelectedGradientEnd { get { return SystemColors.Highlight; } }
        public virtual Color MenuStripGradientBegin { get { return SystemColors.MenuBar; } }
        public virtual Color MenuStripGradientEnd { get { return SystemColors.MenuBar; } }
        public virtual Color OverflowButtonGradientBegin { get { return SystemColors.Control; } }
        public virtual Color OverflowButtonGradientEnd { get { return SystemColors.Control; } }
        public virtual Color OverflowButtonGradientMiddle { get { return SystemColors.Control; } }
        public virtual Color RaftingContainerGradientBegin { get { return SystemColors.Control; } }
        public virtual Color RaftingContainerGradientEnd { get { return SystemColors.Control; } }
        public virtual Color SeparatorDark { get { return SystemColors.ControlDark; } }
        public virtual Color SeparatorLight { get { return SystemColors.ControlLightLight; } }
        public virtual Color StatusStripGradientBegin { get { return SystemColors.Control; } }
        public virtual Color StatusStripGradientEnd { get { return SystemColors.Control; } }
        public virtual Color ToolStripBorder { get { return SystemColors.ControlDark; } }
        public virtual Color ToolStripContentPanelGradientBegin { get { return SystemColors.Control; } }
        public virtual Color ToolStripContentPanelGradientEnd { get { return SystemColors.Control; } }
        public virtual Color ToolStripDropDownBackground { get { return SystemColors.Menu; } }
        public virtual Color ToolStripGradientBegin { get { return SystemColors.Control; } }
        public virtual Color ToolStripGradientEnd { get { return SystemColors.Control; } }
        public virtual Color ToolStripGradientMiddle { get { return SystemColors.Control; } }
        public virtual Color ToolStripPanelGradientBegin { get { return SystemColors.Control; } }
        public virtual Color ToolStripPanelGradientEnd { get { return SystemColors.Control; } }
    }

    public class ToolStripProfessionalRenderer : ToolStripRenderer
    {
        private readonly ProfessionalColorTable _table;
        public ToolStripProfessionalRenderer() : this(new ProfessionalColorTable()) { }
        public ToolStripProfessionalRenderer(ProfessionalColorTable professionalColorTable) { _table = professionalColorTable ?? new ProfessionalColorTable(); }
        public ProfessionalColorTable ColorTable { get { return _table; } }
        public bool RoundedEdges { get; set; }
    }

    public sealed class ToolStripManager
    {
        private static ToolStripRenderer s_rendu;
        private static ToolStripManagerRenderMode s_mode = ToolStripManagerRenderMode.Professional;
        private ToolStripManager() { }
        public static ToolStripRenderer Renderer
        {
            get { if (s_rendu == null) s_rendu = new ToolStripProfessionalRenderer(); return s_rendu; }
            set { s_rendu = value; s_mode = ToolStripManagerRenderMode.Custom; }
        }
        public static ToolStripManagerRenderMode RenderMode { get { return s_mode; } set { s_mode = value; s_rendu = null; } }
        public static bool VisualStylesEnabled { get; set; }
        public static bool IsValidShortcut(Keys shortcut)
        {
            Keys k = shortcut & Keys.KeyCode;
            if (k == Keys.None) return false;
            if ((shortcut & (Keys.Control | Keys.Alt)) != 0) return true;
            return k >= Keys.F1 && k <= Keys.F24 || k == Keys.Delete || k == Keys.Insert;
        }
        public static ToolStrip FindToolStrip(string toolStripName) { return null; }
        public static bool Merge(ToolStrip sourceToolStrip, ToolStrip targetToolStrip) { return false; }
        public static bool RevertMerge(ToolStrip targetToolStrip) { return false; }
    }

    public enum ToolStripManagerRenderMode { Custom = 0, System = 1, Professional = 2 }

    // ── Éléments ──

    public abstract class ToolStripItem : Component
    {
        private string _texte = "", _nom = "", _bulle;
        private Image _image;
        private int _imageIndex = -1;
        private bool _actif = true, _visible = true, _autoTaille = true, _bulleAuto = true;
        private object _tag;
        private Font _police;
        private Color _texteCouleur = Color.Empty, _fond = Color.Empty;
        private Size _taille;
        private ToolStripItemDisplayStyle _style = ToolStripItemDisplayStyle.ImageAndText;
        private ToolStripItemAlignment _alignement;
        internal ToolStrip _proprietaire;
        internal ToolStripItem _parentElement;
        internal int _commande;

        public event EventHandler Click, DoubleClick, TextChanged, EnabledChanged, AvailableChanged, VisibleChanged, OwnerChanged, BackColorChanged, ForeColorChanged;
        public event MouseEventHandler MouseDown, MouseUp, MouseMove;
        public event EventHandler MouseEnter, MouseLeave, MouseHover;

        protected ToolStripItem() { _taille = DefaultSize; }
        protected ToolStripItem(string text, Image image, EventHandler onClick) : this(text, image, onClick, null) { }
        protected ToolStripItem(string text, Image image, EventHandler onClick, string name) : this()
        {
            _texte = text ?? "";
            _image = image;
            if (onClick != null) Click += onClick;
            _nom = name ?? "";
        }

        protected virtual Size DefaultSize { get { return new Size(23, 23); } }
        protected internal virtual Padding DefaultMargin { get { return new Padding(0, 1, 0, 2); } }

        // Identifiant de commande donné au menu ou au bouton natif.
        internal int Commande
        {
            get
            {
                if (_commande == 0) _commande = MenusNatifs.Inscrire(this);
                return _commande;
            }
        }

        public ToolStrip Owner
        {
            get { return _proprietaire ?? (_parentElement != null ? _parentElement.Owner : null); }
            set { if (value != null) value.Items.Add(this); else if (_proprietaire != null) _proprietaire.Items.Remove(this); }
        }

        public ToolStripItem OwnerItem { get { return _parentElement; } }
        public ToolStrip Parent { get { return Owner; } }
        public ToolStrip GetCurrentParent() { return Owner; }

        public virtual string Text
        {
            get { return _texte; }
            set { value = value ?? ""; if (_texte == value) return; _texte = value; Changer(); OnTextChanged(EventArgs.Empty); }
        }

        public string Name { get { return _nom; } set { _nom = value ?? ""; } }
        public object Tag { get { return _tag; } set { _tag = value; } }
        public string AccessibleName { get; set; }
        public string AccessibleDescription { get; set; }
        public AccessibleRole AccessibleRole { get; set; }

        public virtual Image Image
        {
            get
            {
                if (_image == null && _imageIndex >= 0 && Owner != null && Owner.ImageList != null && _imageIndex < Owner.ImageList.Images.Count) return Owner.ImageList.Images[_imageIndex];
                return _image;
            }
            set { _image = value; Changer(); }
        }

        public int ImageIndex { get { return _imageIndex; } set { _imageIndex = value; Changer(); } }
        public string ImageKey { get; set; }
        public Color ImageTransparentColor { get; set; }
        public ContentAlignment ImageAlign { get; set; }
        public ToolStripItemImageScaling ImageScaling { get; set; }
        public virtual ContentAlignment TextAlign { get; set; }
        public ToolStripTextDirection TextDirection { get; set; }
        public TextImageRelation TextImageRelation { get; set; }
        public bool RightToLeftAutoMirrorImage { get; set; }
        public virtual RightToLeft RightToLeft { get; set; }
        public ToolStripItemOverflow Overflow { get; set; }
        public ToolStripItemPlacement Placement { get { return Owner != null ? ToolStripItemPlacement.Main : ToolStripItemPlacement.None; } }
        public Padding Margin { get; set; }
        public virtual Padding Padding { get; set; }
        public bool DoubleClickEnabled { get; set; }
        public bool AllowDrop { get; set; }
        public MergeAction MergeAction { get; set; }
        public int MergeIndex { get; set; }

        public virtual ToolStripItemDisplayStyle DisplayStyle { get { return _style; } set { _style = value; Changer(); } }
        public ToolStripItemAlignment Alignment { get { return _alignement; } set { _alignement = value; Changer(); } }
        public bool AutoSize { get { return _autoTaille; } set { _autoTaille = value; } }
        public bool AutoToolTip { get { return _bulleAuto; } set { _bulleAuto = value; } }
        public string ToolTipText { get { return _bulle ?? (_bulleAuto ? _texte.Replace("&", "") : null); } set { _bulle = value; } }

        public virtual Font Font { get { return _police ?? (Owner != null ? Owner.Font : Control.DefaultFont); } set { _police = value; } }
        public virtual Color ForeColor { get { return _texteCouleur.IsEmpty ? (Owner != null ? Owner.ForeColor : SystemColors.ControlText) : _texteCouleur; } set { _texteCouleur = value; OnForeColorChanged(EventArgs.Empty); } }
        public virtual Color BackColor { get { return _fond.IsEmpty ? (Owner != null ? Owner.BackColor : SystemColors.Control) : _fond; } set { _fond = value; OnBackColorChanged(EventArgs.Empty); } }

        public virtual bool Enabled
        {
            get { return _actif && (Owner == null || Owner.Enabled || Owner is ToolStripDropDown); }
            set { if (_actif == value) return; _actif = value; Changer(); OnEnabledChanged(EventArgs.Empty); }
        }

        internal bool ActifPropre { get { return _actif; } }

        public bool Visible
        {
            get { return _visible && (Owner == null || Owner.Visible || Owner is ToolStripDropDown); }
            set { Available = value; }
        }

        public bool Available
        {
            get { return _visible; }
            set
            {
                if (_visible == value) return;
                _visible = value;
                Changer();
                OnAvailableChanged(EventArgs.Empty);
                OnVisibleChanged(EventArgs.Empty);
            }
        }

        public virtual bool Selected { get { return false; } }
        public virtual bool Pressed { get { return false; } }
        public virtual bool CanSelect { get { return Enabled; } }
        public bool IsOnDropDown { get { return Owner is ToolStripDropDown; } }
        public bool IsOnOverflow { get { return false; } }

        public virtual Size Size
        {
            get
            {
                Rectangle r = Bounds;
                return r.IsEmpty ? _taille : r.Size;
            }
            set { _taille = value; Changer(); }
        }

        internal Size TaillePropre { get { return _taille; } }
        public int Width { get { return Size.Width; } set { Size = new Size(value, _taille.Height); } }
        public int Height { get { return Size.Height; } set { Size = new Size(_taille.Width, value); } }

        public virtual Rectangle Bounds { get { return Owner != null ? Owner.BornesElement(this) : Rectangle.Empty; } }
        public Rectangle ContentRectangle { get { Rectangle r = Bounds; return r.IsEmpty ? r : new Rectangle(2, 2, Math.Max(0, r.Width - 4), Math.Max(0, r.Height - 4)); } }

        public virtual Size GetPreferredSize(Size constrainingSize)
        {
            Size t = TextRenderer.MeasureText(_texte.Replace("&", ""), Font);
            return new Size(t.Width + 8 + (Image != null ? 20 : 0), Math.Max(t.Height + 6, 22));
        }

        public void PerformClick()
        {
            if (!Enabled || !Available) return;
            OnClick(EventArgs.Empty);
        }

        public void Select() { }
        public void Invalidate() { Changer(); }
        public void Invalidate(Rectangle r) { Changer(); }
        public void ResetBackColor() { _fond = Color.Empty; }
        public void ResetForeColor() { _texteCouleur = Color.Empty; }
        public void ResetFont() { _police = null; }
        public DragDropEffects DoDragDrop(object data, DragDropEffects allowedEffects) { return DragDropEffects.None; }

        // Le contrôle natif qui montre l'élément se met à jour.
        internal virtual void Changer()
        {
            ToolStrip o = Owner;
            if (o != null) o.ElementChange(this);
        }

        // Clic venu du natif (commande de menu ou de bouton).
        internal virtual void ClicNatif()
        {
            PerformClick();
            ToolStrip o = Owner;
            if (o != null) o.SignalerClic(this);
        }

        protected virtual void OnClick(EventArgs e) { EventHandler h = Click; if (h != null) h(this, e); }
        protected virtual void OnDoubleClick(EventArgs e) { EventHandler h = DoubleClick; if (h != null) h(this, e); }
        protected virtual void OnTextChanged(EventArgs e) { EventHandler h = TextChanged; if (h != null) h(this, e); }
        protected virtual void OnEnabledChanged(EventArgs e) { EventHandler h = EnabledChanged; if (h != null) h(this, e); }
        protected virtual void OnAvailableChanged(EventArgs e) { EventHandler h = AvailableChanged; if (h != null) h(this, e); }
        protected virtual void OnVisibleChanged(EventArgs e) { EventHandler h = VisibleChanged; if (h != null) h(this, e); }
        protected virtual void OnOwnerChanged(EventArgs e) { EventHandler h = OwnerChanged; if (h != null) h(this, e); }
        protected virtual void OnBackColorChanged(EventArgs e) { EventHandler h = BackColorChanged; if (h != null) h(this, e); }
        protected virtual void OnForeColorChanged(EventArgs e) { EventHandler h = ForeColorChanged; if (h != null) h(this, e); }
        protected virtual void OnMouseDown(MouseEventArgs e) { MouseEventHandler h = MouseDown; if (h != null) h(this, e); }
        protected virtual void OnMouseUp(MouseEventArgs e) { MouseEventHandler h = MouseUp; if (h != null) h(this, e); }
        protected virtual void OnMouseMove(MouseEventArgs mea) { MouseEventHandler h = MouseMove; if (h != null) h(this, mea); }
        protected virtual void OnMouseEnter(EventArgs e) { EventHandler h = MouseEnter; if (h != null) h(this, e); }
        protected virtual void OnMouseLeave(EventArgs e) { EventHandler h = MouseLeave; if (h != null) h(this, e); }
        protected virtual void OnMouseHover(EventArgs e) { EventHandler h = MouseHover; if (h != null) h(this, e); }
        protected virtual void OnPaint(PaintEventArgs e) { }
        protected internal virtual void OnOwnerFontChanged(EventArgs e) { }
        protected virtual void OnParentChanged(ToolStrip oldParent, ToolStrip newParent) { }

        internal void Rattacher(ToolStrip proprietaire, ToolStripItem parent)
        {
            ToolStrip avant = Owner;
            _proprietaire = proprietaire;
            _parentElement = parent;
            if (avant != Owner) { OnParentChanged(avant, Owner); OnOwnerChanged(EventArgs.Empty); }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                if (_proprietaire != null) _proprietaire.Items.Remove(this);
                MenusNatifs.Desinscrire(this);
            }
            base.Dispose(disposing);
        }

        public override string ToString() { return string.IsNullOrEmpty(_texte) ? base.ToString() : _texte; }
    }

    public enum MergeAction { Append = 0, Insert = 1, Replace = 2, Remove = 3, MatchOnly = 4 }
    public enum TextImageRelation { Overlay = 0, ImageAboveText = 1, TextAboveImage = 2, ImageBeforeText = 4, TextBeforeImage = 8 }

    public class ToolStripItemCollection : IList, ICollection, IEnumerable
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }
        bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
        int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
        void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
        void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

        private readonly ToolStrip _proprietaire;
        private readonly ToolStripDropDownItem _parent;
        private readonly List<ToolStripItem> _l = new List<ToolStripItem>();
        private readonly bool _lectureSeule;

        public ToolStripItemCollection(ToolStrip owner, ToolStripItem[] value) { _proprietaire = owner; if (value != null) AddRange(value); }
        internal ToolStripItemCollection(ToolStrip owner, ToolStripDropDownItem parent) { _proprietaire = owner; _parent = parent; }
        internal ToolStripItemCollection(List<ToolStripItem> copie) { _l.AddRange(copie); _lectureSeule = true; }

        internal List<ToolStripItem> Liste { get { return _l; } }

        public virtual ToolStripItem this[int index] { get { return _l[index]; } }
        public virtual ToolStripItem this[string key] { get { int i = IndexOfKey(key); return i >= 0 ? _l[i] : null; } }
        object IList.this[int index] { get { return _l[index]; } set { throw new NotSupportedException(); } }
        public int Count { get { return _l.Count; } }
        public virtual bool IsReadOnly { get { return _lectureSeule; } }
        public bool IsFixedSize { get { return false; } }

        private void Verifier() { if (_lectureSeule) throw new NotSupportedException("The collection is read-only."); }

        public ToolStripItem Add(string text) { return Add(text, null, null); }
        public ToolStripItem Add(Image image) { return Add(null, image, null); }
        public ToolStripItem Add(string text, Image image) { return Add(text, image, null); }
        public ToolStripItem Add(string text, Image image, EventHandler onClick)
        {
            ToolStripItem i = _proprietaire != null ? _proprietaire.CreerElementDefaut(text, image, onClick) : new ToolStripMenuItem(text, image, onClick);
            Add(i);
            return i;
        }

        public int Add(ToolStripItem value) { Insert(_l.Count, value); return _l.Count - 1; }
        int IList.Add(object value) { return Add((ToolStripItem)value); }
        public void AddRange(ToolStripItem[] toolStripItems) { foreach (ToolStripItem i in toolStripItems) Add(i); }
        public void AddRange(ToolStripItemCollection toolStripItems) { foreach (ToolStripItem i in toolStripItems.Liste.ToArray()) Add(i); }

        public void Insert(int index, ToolStripItem value)
        {
            Verifier();
            if (value == null) throw new ArgumentNullException("value");
            // Learn : un élément n'appartient qu'à une collection ; l'ajouter
            // ailleurs le retire de la précédente.
            if (value._proprietaire != null && value._proprietaire != _proprietaire) value._proprietaire.Items.Remove(value);
            else if (value._parentElement is ToolStripDropDownItem && value._parentElement != _parent) ((ToolStripDropDownItem)value._parentElement).DropDownItems.Remove(value);
            if (_l.Contains(value)) _l.Remove(value);
            if (index > _l.Count) index = _l.Count;
            _l.Insert(index, value);
            value.Rattacher(_parent == null ? _proprietaire : null, _parent);
            Changer();
            if (_proprietaire != null && _parent == null) _proprietaire.SignalerAjout(value);
        }

        public virtual void Clear()
        {
            Verifier();
            foreach (ToolStripItem i in _l) i.Rattacher(null, null);
            _l.Clear();
            Changer();
        }

        public bool Contains(ToolStripItem value) { return _l.Contains(value); }
        public virtual bool ContainsKey(string key) { return IndexOfKey(key) >= 0; }
        public int IndexOf(ToolStripItem value) { return _l.IndexOf(value); }
        public virtual int IndexOfKey(string key)
        {
            if (string.IsNullOrEmpty(key)) return -1;
            for (int i = 0; i < _l.Count; i++) if (string.Equals(_l[i].Name, key, StringComparison.OrdinalIgnoreCase)) return i;
            return -1;
        }

        public void Remove(ToolStripItem value)
        {
            Verifier();
            if (!_l.Remove(value)) return;
            value.Rattacher(null, null);
            Changer();
        }

        public void RemoveAt(int index) { Remove(_l[index]); }
        public virtual void RemoveByKey(string key) { int i = IndexOfKey(key); if (i >= 0) RemoveAt(i); }

        public ToolStripItem[] Find(string key, bool searchAllChildren)
        {
            List<ToolStripItem> r = new List<ToolStripItem>();
            Chercher(_l, key, searchAllChildren, r);
            return r.ToArray();
        }

        private static void Chercher(List<ToolStripItem> l, string key, bool tout, List<ToolStripItem> r)
        {
            foreach (ToolStripItem i in l)
            {
                if (string.Equals(i.Name, key, StringComparison.OrdinalIgnoreCase)) r.Add(i);
                ToolStripDropDownItem d = i as ToolStripDropDownItem;
                if (tout && d != null && d.ADesElements) Chercher(d.DropDownItems.Liste, key, true, r);
            }
        }

        private void Changer()
        {
            if (_parent != null) _parent.SousElementsChanges();
            else if (_proprietaire != null) _proprietaire.ElementsChanges();
        }

        public void CopyTo(ToolStripItem[] array, int index) { _l.CopyTo(array, index); }
        public void CopyTo(Array array, int index) { for (int i = 0; i < _l.Count; i++) array.SetValue(_l[i], index + i); }
        public IEnumerator GetEnumerator() { return new List<ToolStripItem>(_l).GetEnumerator(); }
    }

    public class ToolStripSeparator : ToolStripItem
    {
        public ToolStripSeparator() { }
        protected override Size DefaultSize { get { return new Size(6, 6); } }
        public override bool CanSelect { get { return false; } }
        public override bool Enabled { get { return false; } set { } }
    }

    public class ToolStripLabel : ToolStripItem
    {
        public ToolStripLabel() { }
        public ToolStripLabel(string text) : base(text, null, null) { }
        public ToolStripLabel(Image image) : base(null, image, null) { }
        public ToolStripLabel(string text, Image image) : base(text, image, null) { }
        public ToolStripLabel(string text, Image image, bool isLink) : base(text, image, null) { IsLink = isLink; }
        public ToolStripLabel(string text, Image image, bool isLink, EventHandler onClick) : base(text, image, onClick) { IsLink = isLink; }
        public ToolStripLabel(string text, Image image, bool isLink, EventHandler onClick, string name) : base(text, image, onClick, name) { IsLink = isLink; }
        public bool IsLink { get; set; }
        public bool LinkVisited { get; set; }
        public LinkBehavior LinkBehavior { get; set; }
        public Color LinkColor { get; set; }
        public Color ActiveLinkColor { get; set; }
        public Color VisitedLinkColor { get; set; }
        public override bool CanSelect { get { return IsLink; } }
    }

    public class ToolStripStatusLabel : ToolStripLabel
    {
        private bool _ressort;
        public ToolStripStatusLabel() { }
        public ToolStripStatusLabel(string text) : base(text) { }
        public ToolStripStatusLabel(Image image) : base(image) { }
        public ToolStripStatusLabel(string text, Image image) : base(text, image) { }
        public ToolStripStatusLabel(string text, Image image, EventHandler onClick) : base(text, image, false, onClick) { }
        public bool Spring { get { return _ressort; } set { _ressort = value; Changer(); } }
        public ToolStripStatusLabelBorderSides BorderSides { get; set; }
        public Border3DStyle BorderStyle { get; set; }
        public new ToolStripItemAlignment Alignment { get { return base.Alignment; } set { base.Alignment = value; } }
    }

    public class ToolStripButton : ToolStripItem
    {
        private CheckState _etat;
        public event EventHandler CheckedChanged, CheckStateChanged;

        public ToolStripButton() { }
        public ToolStripButton(string text) : base(text, null, null) { }
        public ToolStripButton(Image image) : base(null, image, null) { }
        public ToolStripButton(string text, Image image) : base(text, image, null) { }
        public ToolStripButton(string text, Image image, EventHandler onClick) : base(text, image, onClick) { }
        public ToolStripButton(string text, Image image, EventHandler onClick, string name) : base(text, image, onClick, name) { }

        public bool CheckOnClick { get; set; }
        public bool Checked { get { return _etat != CheckState.Unchecked; } set { CheckState = value ? CheckState.Checked : CheckState.Unchecked; } }

        public CheckState CheckState
        {
            get { return _etat; }
            set
            {
                if (_etat == value) return;
                bool avant = Checked;
                _etat = value;
                Changer();
                if (avant != Checked) OnCheckedChanged(EventArgs.Empty);
                OnCheckStateChanged(EventArgs.Empty);
            }
        }

        protected override void OnClick(EventArgs e)
        {
            if (CheckOnClick) Checked = !Checked;
            base.OnClick(e);
        }

        protected virtual void OnCheckedChanged(EventArgs e) { EventHandler h = CheckedChanged; if (h != null) h(this, e); }
        protected virtual void OnCheckStateChanged(EventArgs e) { EventHandler h = CheckStateChanged; if (h != null) h(this, e); }
    }

    // ── Éléments à liste déroulante ──

    public abstract class ToolStripDropDownItem : ToolStripItem
    {
        private ToolStripDropDown _liste;
        internal IntPtr _menuNatif;

        public event EventHandler DropDownOpening, DropDownOpened, DropDownClosed;
        public event ToolStripItemClickedEventHandler DropDownItemClicked;

        protected ToolStripDropDownItem() { }
        protected ToolStripDropDownItem(string text, Image image, EventHandler onClick) : base(text, image, onClick) { }
        protected ToolStripDropDownItem(string text, Image image, EventHandler onClick, string name) : base(text, image, onClick, name) { }
        protected ToolStripDropDownItem(string text, Image image, params ToolStripItem[] dropDownItems) : base(text, image, null)
        {
            if (dropDownItems != null) DropDownItems.AddRange(dropDownItems);
        }

        public ToolStripDropDown DropDown
        {
            get
            {
                if (_liste == null) { _liste = CreateDefaultDropDown(); _liste.ElementProprietaire = this; }
                return _liste;
            }
            set
            {
                if (_liste != null && _liste != value) _liste.ElementProprietaire = null;
                _liste = value;
                if (value != null) value.ElementProprietaire = this;
                SousElementsChanges();
            }
        }

        internal bool ADesElements { get { return _liste != null && _liste.Items.Count > 0; } }
        public virtual bool HasDropDownItems { get { return ADesElements; } }
        public bool HasDropDown { get { return _liste != null; } }
        public ToolStripItemCollection DropDownItems { get { return DropDown.Items; } }
        public bool DropDownDirection2 { get { return false; } }
        public ToolStripDropDownDirection DropDownDirection { get; set; }
        public override bool Pressed { get { return false; } }
        public bool IsDropDownVisible { get { return _liste != null && _liste.Ouvert; } }

        protected virtual ToolStripDropDown CreateDefaultDropDown() { return new ToolStripDropDownMenu(); }

        internal virtual void SousElementsChanges()
        {
            ToolStrip o = Owner;
            if (o != null) o.ElementChange(this);
        }

        public void ShowDropDown()
        {
            ToolStrip o = Owner;
            Point p = Point.Empty;
            if (o != null && o.IsHandleCreated)
            {
                Rectangle r = Bounds;
                p = o.PointToScreen(new Point(r.Left, r.Bottom));
            }
            else p = Cursor.Position;
            DropDown.Show(p);
        }

        public void HideDropDown() { if (_liste != null) _liste.Close(); }

        // Ouverture d'un sous-menu natif : le programme peut le remplir
        // (DropDownOpening) ; le menu natif est refait ensuite.
        internal void AvantOuverture()
        {
            OnDropDownShow(EventArgs.Empty);
            OnDropDownOpening(EventArgs.Empty);
            if (_liste != null) _liste.AvantOuvertureListe();
        }

        internal void ApresOuverture() { OnDropDownOpened(EventArgs.Empty); }
        internal void ApresFermeture() { OnDropDownClosed(EventArgs.Empty); if (_liste != null) _liste.SignalerFermeture(ToolStripDropDownCloseReason.ItemClicked); }

        protected virtual void OnDropDownShow(EventArgs e) { }
        protected virtual void OnDropDownHide(EventArgs e) { }
        protected internal virtual void OnDropDownOpening(EventArgs e) { EventHandler h = DropDownOpening; if (h != null) h(this, e); }
        protected internal virtual void OnDropDownOpened(EventArgs e) { EventHandler h = DropDownOpened; if (h != null) h(this, e); }
        protected internal virtual void OnDropDownClosed(EventArgs e) { EventHandler h = DropDownClosed; if (h != null) h(this, e); }
        protected internal virtual void OnDropDownItemClicked(ToolStripItemClickedEventArgs e) { ToolStripItemClickedEventHandler h = DropDownItemClicked; if (h != null) h(this, e); }

        internal override void ClicNatif()
        {
            PerformClick();
            ToolStripDropDownItem p = OwnerItem as ToolStripDropDownItem;
            if (p != null) p.OnDropDownItemClicked(new ToolStripItemClickedEventArgs(this));
            ToolStrip o = Owner;
            if (o != null) o.SignalerClic(this);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && _liste != null) _liste.Dispose();
            base.Dispose(disposing);
        }
    }

    public class ToolStripMenuItem : ToolStripDropDownItem
    {
        private CheckState _etat;
        private Keys _raccourci;
        private string _texteRaccourci;
        private bool _montrerRaccourci = true;

        public event EventHandler CheckedChanged, CheckStateChanged;

        public ToolStripMenuItem() { }
        public ToolStripMenuItem(string text) : base(text, null, (EventHandler)null) { }
        public ToolStripMenuItem(Image image) : base(null, image, (EventHandler)null) { }
        public ToolStripMenuItem(string text, Image image) : base(text, image, (EventHandler)null) { }
        public ToolStripMenuItem(string text, Image image, EventHandler onClick) : base(text, image, onClick) { }
        public ToolStripMenuItem(string text, Image image, EventHandler onClick, string name) : base(text, image, onClick, name) { }
        public ToolStripMenuItem(string text, Image image, params ToolStripItem[] dropDownItems) : base(text, image, dropDownItems) { }
        public ToolStripMenuItem(string text, Image image, EventHandler onClick, Keys shortcutKeys) : base(text, image, onClick) { _raccourci = shortcutKeys; }

        public bool CheckOnClick { get; set; }
        public bool Checked { get { return _etat != CheckState.Unchecked; } set { CheckState = value ? CheckState.Checked : CheckState.Unchecked; } }

        public CheckState CheckState
        {
            get { return _etat; }
            set
            {
                if (_etat == value) return;
                bool avant = Checked;
                _etat = value;
                Changer();
                if (avant != Checked) OnCheckedChanged(EventArgs.Empty);
                OnCheckStateChanged(EventArgs.Empty);
            }
        }

        public Keys ShortcutKeys
        {
            get { return _raccourci; }
            set
            {
                if (value != Keys.None && !ToolStripManager.IsValidShortcut(value)) throw new System.ComponentModel.InvalidEnumArgumentException("value", (int)value, typeof(Keys));
                _raccourci = value;
                Changer();
            }
        }

        public string ShortcutKeyDisplayString { get { return _texteRaccourci; } set { _texteRaccourci = value; Changer(); } }
        public bool ShowShortcutKeys { get { return _montrerRaccourci; } set { _montrerRaccourci = value; Changer(); } }
        public bool IsMdiWindowListEntry { get { return false; } }
        public override bool Enabled { get { return ActifPropre; } set { base.Enabled = value; } }

        // Texte du raccourci affiché à droite de l'élément de menu.
        internal string TexteRaccourci
        {
            get
            {
                if (!_montrerRaccourci) return null;
                if (_texteRaccourci != null) return _texteRaccourci;
                return _raccourci == Keys.None ? null : MenusNatifs.NomRaccourci(_raccourci);
            }
        }

        protected override void OnClick(EventArgs e)
        {
            if (CheckOnClick) Checked = !Checked;
            base.OnClick(e);
        }

        protected virtual void OnCheckedChanged(EventArgs e) { EventHandler h = CheckedChanged; if (h != null) h(this, e); }
        protected virtual void OnCheckStateChanged(EventArgs e) { EventHandler h = CheckStateChanged; if (h != null) h(this, e); }

        protected internal virtual bool ProcessCmdKey(ref Message m, Keys keyData) { return false; }
    }

    public class ToolStripDropDownButton : ToolStripDropDownItem
    {
        public ToolStripDropDownButton() { }
        public ToolStripDropDownButton(string text) : base(text, null, (EventHandler)null) { }
        public ToolStripDropDownButton(Image image) : base(null, image, (EventHandler)null) { }
        public ToolStripDropDownButton(string text, Image image) : base(text, image, (EventHandler)null) { }
        public ToolStripDropDownButton(string text, Image image, EventHandler onClick) : base(text, image, onClick) { }
        public ToolStripDropDownButton(string text, Image image, EventHandler onClick, string name) : base(text, image, onClick, name) { }
        public ToolStripDropDownButton(string text, Image image, params ToolStripItem[] dropDownItems) : base(text, image, dropDownItems) { }
        public bool ShowDropDownArrow { get; set; }

        // Le bouton entier ouvre la liste.
        internal override void ClicNatif()
        {
            PerformClick();
            ShowDropDown();
        }
    }

    public class ToolStripSplitButton : ToolStripDropDownItem
    {
        private ToolStripItem _defaut;
        public event EventHandler ButtonClick, ButtonDoubleClick, DefaultItemChanged;

        public ToolStripSplitButton() { }
        public ToolStripSplitButton(string text) : base(text, null, (EventHandler)null) { }
        public ToolStripSplitButton(Image image) : base(null, image, (EventHandler)null) { }
        public ToolStripSplitButton(string text, Image image) : base(text, image, (EventHandler)null) { }
        public ToolStripSplitButton(string text, Image image, EventHandler onClick) : base(text, image, onClick) { }
        public ToolStripSplitButton(string text, Image image, EventHandler onClick, string name) : base(text, image, onClick, name) { }
        public ToolStripSplitButton(string text, Image image, params ToolStripItem[] dropDownItems) : base(text, image, dropDownItems) { }

        public ToolStripItem DefaultItem { get { return _defaut; } set { _defaut = value; EventHandler h = DefaultItemChanged; if (h != null) h(this, EventArgs.Empty); } }
        public bool AutoToolTip2 { get { return AutoToolTip; } }
        public int DropDownButtonWidth { get; set; }
        public bool ButtonPressed { get { return false; } }
        public bool ButtonSelected { get { return false; } }

        public void PerformButtonClick()
        {
            if (!Enabled || !Available) return;
            if (_defaut != null && _defaut != this) _defaut.PerformClick();
            OnButtonClick(EventArgs.Empty);
        }

        internal override void ClicNatif() { PerformClick(); PerformButtonClick(); }

        protected virtual void OnButtonClick(EventArgs e) { EventHandler h = ButtonClick; if (h != null) h(this, e); }
        protected virtual void OnButtonDoubleClick(EventArgs e) { EventHandler h = ButtonDoubleClick; if (h != null) h(this, e); }
    }

    // ── Contrôles hébergés ──

    public class ToolStripControlHost : ToolStripItem
    {
        private readonly Control _controle;

        public event EventHandler Enter, Leave, GotFocus, LostFocus, Validated;
        public event CancelEventHandler Validating;
        public event KeyEventHandler KeyDown, KeyUp;
        public event KeyPressEventHandler KeyPress;

        public ToolStripControlHost(Control c)
        {
            if (c == null) throw new ArgumentNullException("c");
            _controle = c;
            c.KeyDown += delegate (object s, KeyEventArgs e) { OnKeyDown(e); };
            c.KeyUp += delegate (object s, KeyEventArgs e) { OnKeyUp(e); };
            c.KeyPress += delegate (object s, KeyPressEventArgs e) { OnKeyPress(e); };
            c.GotFocus += delegate (object s, EventArgs e) { OnGotFocus(e); OnEnter(e); };
            c.LostFocus += delegate (object s, EventArgs e) { OnLostFocus(e); OnLeave(e); };
            c.TextChanged += delegate (object s, EventArgs e) { OnTextChanged(e); };
        }

        public ToolStripControlHost(Control c, string name) : this(c) { Name = name; }

        public Control Control { get { return _controle; } }
        public Control ControlControl { get { return _controle; } }
        public bool Focused { get { return _controle.Focused; } }
        public override bool CanSelect { get { return _controle.CanSelect; } }
        public ContentAlignment ControlAlign { get; set; }

        public override string Text { get { return _controle.Text; } set { _controle.Text = value; } }
        public override Font Font { get { return _controle.Font; } set { _controle.Font = value; } }
        public override Color ForeColor { get { return _controle.ForeColor; } set { _controle.ForeColor = value; } }
        public override Color BackColor { get { return _controle.BackColor; } set { _controle.BackColor = value; } }
        public override bool Enabled { get { return _controle.Enabled; } set { _controle.Enabled = value; } }

        public override Size Size
        {
            get { return _controle.Size; }
            set { _controle.Size = value; Changer(); }
        }

        public void Focus() { _controle.Focus(); }

        public override Size GetPreferredSize(Size constrainingSize) { return _controle.Size; }

        protected virtual void OnEnter(EventArgs e) { EventHandler h = Enter; if (h != null) h(this, e); }
        protected virtual void OnLeave(EventArgs e) { EventHandler h = Leave; if (h != null) h(this, e); }
        protected virtual void OnGotFocus(EventArgs e) { EventHandler h = GotFocus; if (h != null) h(this, e); }
        protected virtual void OnLostFocus(EventArgs e) { EventHandler h = LostFocus; if (h != null) h(this, e); }
        protected virtual void OnValidated(EventArgs e) { EventHandler h = Validated; if (h != null) h(this, e); }
        protected virtual void OnValidating(CancelEventArgs e) { CancelEventHandler h = Validating; if (h != null) h(this, e); }
        protected virtual void OnKeyDown(KeyEventArgs e) { KeyEventHandler h = KeyDown; if (h != null) h(this, e); }
        protected virtual void OnKeyUp(KeyEventArgs e) { KeyEventHandler h = KeyUp; if (h != null) h(this, e); }
        protected virtual void OnKeyPress(KeyPressEventArgs e) { KeyPressEventHandler h = KeyPress; if (h != null) h(this, e); }
        protected virtual void OnSubscribeControlEvents(Control control) { }
        protected virtual void OnUnsubscribeControlEvents(Control control) { }
        protected virtual void OnHostedControlResize(EventArgs e) { }

        protected override void Dispose(bool disposing)
        {
            if (disposing) _controle.Dispose();
            base.Dispose(disposing);
        }
    }

    public class ToolStripTextBox : ToolStripControlHost
    {
        public ToolStripTextBox() : base(new TextBox()) { Control.Width = 100; }
        public ToolStripTextBox(string name) : this() { Name = name; }
        public ToolStripTextBox(Control c) : base(c) { }

        public TextBox TextBox { get { return (TextBox)Control; } }
        public bool AcceptsReturn { get { return TextBox.AcceptsReturn; } set { TextBox.AcceptsReturn = value; } }
        public bool AcceptsTab { get { return TextBox.AcceptsTab; } set { TextBox.AcceptsTab = value; } }
        public bool ReadOnly { get { return TextBox.ReadOnly; } set { TextBox.ReadOnly = value; } }
        public int MaxLength { get { return TextBox.MaxLength; } set { TextBox.MaxLength = value; } }
        public bool Modified { get { return TextBox.Modified; } set { TextBox.Modified = value; } }
        public bool Multiline { get { return TextBox.Multiline; } set { TextBox.Multiline = value; } }
        public HorizontalAlignment TextBoxTextAlign { get { return TextBox.TextAlign; } set { TextBox.TextAlign = value; } }
        public CharacterCasing CharacterCasing { get { return TextBox.CharacterCasing; } set { TextBox.CharacterCasing = value; } }
        public BorderStyle BorderStyle { get { return TextBox.BorderStyle; } set { TextBox.BorderStyle = value; } }
        public AutoCompleteMode AutoCompleteMode { get { return TextBox.AutoCompleteMode; } set { TextBox.AutoCompleteMode = value; } }
        public AutoCompleteSource AutoCompleteSource { get { return TextBox.AutoCompleteSource; } set { TextBox.AutoCompleteSource = value; } }
        public AutoCompleteStringCollection AutoCompleteCustomSource { get { return TextBox.AutoCompleteCustomSource; } set { TextBox.AutoCompleteCustomSource = value; } }
        public string SelectedText { get { return TextBox.SelectedText; } set { TextBox.SelectedText = value; } }
        public int SelectionStart { get { return TextBox.SelectionStart; } set { TextBox.SelectionStart = value; } }
        public int SelectionLength { get { return TextBox.SelectionLength; } set { TextBox.SelectionLength = value; } }
        public int TextLength { get { return TextBox.TextLength; } }
        public string[] Lines { get { return TextBox.Lines; } set { TextBox.Lines = value; } }

        public void AppendText(string text) { TextBox.AppendText(text); }
        public void Clear() { TextBox.Clear(); }
        public void Copy() { TextBox.Copy(); }
        public void Cut() { TextBox.Cut(); }
        public void Paste() { TextBox.Paste(); }
        public void Undo() { TextBox.Undo(); }
        public void SelectAll() { TextBox.SelectAll(); }
        public void Select(int start, int length) { TextBox.Select(start, length); }
        public void ScrollToCaret() { TextBox.ScrollToCaret(); }
        public void ClearUndo() { TextBox.ClearUndo(); }
    }

    public class ToolStripComboBox : ToolStripControlHost
    {
        public event EventHandler SelectedIndexChanged, DropDown, DropDownClosed;

        public ToolStripComboBox() : base(new ComboBox())
        {
            Control.Width = 121;
            ComboBox.SelectedIndexChanged += delegate (object s, EventArgs e) { OnSelectedIndexChanged(e); };
        }

        public ToolStripComboBox(string name) : this() { Name = name; }
        public ToolStripComboBox(Control c) : base(c) { }

        public ComboBox ComboBox { get { return (ComboBox)Control; } }
        public ComboBox.ObjectCollection Items { get { return ComboBox.Items; } }
        public ComboBoxStyle DropDownStyle { get { return ComboBox.DropDownStyle; } set { ComboBox.DropDownStyle = value; } }
        public int DropDownWidth { get { return ComboBox.DropDownWidth; } set { ComboBox.DropDownWidth = value; } }
        public int DropDownHeight { get { return ComboBox.DropDownHeight; } set { ComboBox.DropDownHeight = value; } }
        public bool DroppedDown { get { return ComboBox.DroppedDown; } set { ComboBox.DroppedDown = value; } }
        public int MaxDropDownItems { get { return ComboBox.MaxDropDownItems; } set { ComboBox.MaxDropDownItems = value; } }
        public int MaxLength { get { return ComboBox.MaxLength; } set { ComboBox.MaxLength = value; } }
        public int SelectedIndex { get { return ComboBox.SelectedIndex; } set { ComboBox.SelectedIndex = value; } }
        public object SelectedItem { get { return ComboBox.SelectedItem; } set { ComboBox.SelectedItem = value; } }
        public string SelectedText { get { return ComboBox.SelectedText; } set { ComboBox.SelectedText = value; } }
        public int SelectionStart { get { return ComboBox.SelectionStart; } set { ComboBox.SelectionStart = value; } }
        public int SelectionLength { get { return ComboBox.SelectionLength; } set { ComboBox.SelectionLength = value; } }
        public bool Sorted { get { return ComboBox.Sorted; } set { ComboBox.Sorted = value; } }
        public FlatStyle FlatStyle { get { return ComboBox.FlatStyle; } set { ComboBox.FlatStyle = value; } }
        public AutoCompleteMode AutoCompleteMode { get { return ComboBox.AutoCompleteMode; } set { ComboBox.AutoCompleteMode = value; } }
        public AutoCompleteSource AutoCompleteSource { get { return ComboBox.AutoCompleteSource; } set { ComboBox.AutoCompleteSource = value; } }
        public AutoCompleteStringCollection AutoCompleteCustomSource { get { return ComboBox.AutoCompleteCustomSource; } set { ComboBox.AutoCompleteCustomSource = value; } }
        public bool IntegralHeight { get { return ComboBox.IntegralHeight; } set { ComboBox.IntegralHeight = value; } }

        public void BeginUpdate() { ComboBox.BeginUpdate(); }
        public void EndUpdate() { ComboBox.EndUpdate(); }
        public int FindString(string s) { return ComboBox.FindString(s); }
        public int FindString(string s, int startIndex) { return ComboBox.FindString(s, startIndex); }
        public int FindStringExact(string s) { return ComboBox.FindStringExact(s); }
        public int FindStringExact(string s, int startIndex) { return ComboBox.FindStringExact(s, startIndex); }
        public int GetItemHeight(int index) { return ComboBox.GetItemHeight(index); }
        public void Select(int start, int length) { ComboBox.Select(start, length); }
        public void SelectAll() { ComboBox.SelectAll(); }

        protected virtual void OnSelectedIndexChanged(EventArgs e) { EventHandler h = SelectedIndexChanged; if (h != null) h(this, e); }
        protected virtual void OnDropDown(EventArgs e) { EventHandler h = DropDown; if (h != null) h(this, e); }
        protected virtual void OnDropDownClosed(EventArgs e) { EventHandler h = DropDownClosed; if (h != null) h(this, e); }
    }

    public class ToolStripProgressBar : ToolStripControlHost
    {
        public ToolStripProgressBar() : base(new ProgressBar()) { Control.Size = new Size(100, 15); }
        public ToolStripProgressBar(string name) : this() { Name = name; }

        public ProgressBar ProgressBar { get { return (ProgressBar)Control; } }
        public int Value { get { return ProgressBar.Value; } set { ProgressBar.Value = value; } }
        public int Minimum { get { return ProgressBar.Minimum; } set { ProgressBar.Minimum = value; } }
        public int Maximum { get { return ProgressBar.Maximum; } set { ProgressBar.Maximum = value; } }
        public int Step { get { return ProgressBar.Step; } set { ProgressBar.Step = value; } }
        public ProgressBarStyle Style { get { return ProgressBar.Style; } set { ProgressBar.Style = value; } }
        public int MarqueeAnimationSpeed { get { return ProgressBar.MarqueeAnimationSpeed; } set { ProgressBar.MarqueeAnimationSpeed = value; } }
        public bool RightToLeftLayout { get; set; }

        public void Increment(int value) { ProgressBar.Increment(value); }
        public void PerformStep() { ProgressBar.PerformStep(); }
    }

    // ── Barres ──

    // ToolStrip : ToolbarWindow32 de notre comctl32. Les éléments sont des
    // boutons ; un contrôle hébergé prend la place d'un séparateur de sa
    // largeur et se pose sur lui.
    public class ToolStrip : ScrollableControl
    {
        private readonly ToolStripItemCollection _elements;
        private ImageList _images;
        private ToolStripRenderer _rendu;
        private ToolStripRenderMode _modeRendu = ToolStripRenderMode.ManagerRenderMode;
        private Size _tailleImages = new Size(16, 16);
        private ImageList _imagesNatives;
        private bool _reconstruire;

        public event ToolStripItemClickedEventHandler ItemClicked;
        public event ToolStripItemEventHandler ItemAdded, ItemRemoved;
        public event EventHandler RendererChanged, BeginDrag, EndDrag;
        public event PaintEventHandler PaintGrip;

        public ToolStrip()
        {
            _elements = new ToolStripItemCollection(this, (ToolStripDropDownItem)null);
            Dock = DockStyle.Top;
            TabStop = false;
            SetStyle(ControlStyles.UserPaint, false);
        }

        public ToolStrip(params ToolStripItem[] items) : this() { _elements.AddRange(items); }

        protected override Size DefaultSize { get { return new Size(100, 25); } }
        protected override Padding DefaultPadding { get { return new Padding(0, 0, 1, 0); } }
        protected virtual Padding DefaultGripMargin { get { return new Padding(2); } }
        protected virtual DockStyle DefaultDock { get { return DockStyle.Top; } }
        protected virtual bool DefaultShowItemToolTips { get { return true; } }

        public virtual ToolStripItemCollection Items { get { return _elements; } }
        public virtual ToolStripItemCollection DisplayedItems { get { return _elements; } }
        public ImageList ImageList { get { return _images; } set { _images = value; ElementsChanges(); } }
        public Size ImageScalingSize { get { return _tailleImages; } set { _tailleImages = value; ElementsChanges(); } }
        public ToolStripGripStyle GripStyle { get; set; }
        public ToolStripLayoutStyle LayoutStyle { get; set; }
        public Orientation Orientation { get { return Orientation.Horizontal; } }
        public bool ShowItemToolTips { get; set; }
        public bool Stretch { get; set; }
        public bool CanOverflow { get; set; }
        public bool AllowItemReorder { get; set; }
        public bool AllowMerge { get; set; }
        public bool IsDropDown { get { return this is ToolStripDropDown; } }
        public ToolStripTextDirection TextDirection { get; set; }
        public Rectangle GripRectangle { get { return Rectangle.Empty; } }
        public ToolStripDropDownDirection DefaultDropDownDirection { get; set; }
        public ToolStripItem OverflowButton { get { return null; } }
        public bool IsCurrentlyDragging { get { return false; } }
        public new Point AutoScrollPosition { get { return Point.Empty; } set { } }

        public ToolStripRenderer Renderer
        {
            get { return _rendu ?? ToolStripManager.Renderer; }
            set
            {
                _rendu = value;
                _modeRendu = value == null ? ToolStripRenderMode.ManagerRenderMode : ToolStripRenderMode.Custom;
                if (value != null) value.Initialize(this);
                OnRendererChanged(EventArgs.Empty);
            }
        }

        public ToolStripRenderMode RenderMode
        {
            get { return _modeRendu; }
            set
            {
                _modeRendu = value;
                if (value == ToolStripRenderMode.System) _rendu = new ToolStripSystemRenderer();
                else if (value == ToolStripRenderMode.Professional) _rendu = new ToolStripProfessionalRenderer();
                else if (value == ToolStripRenderMode.ManagerRenderMode) _rendu = null;
                OnRendererChanged(EventArgs.Empty);
            }
        }

        internal virtual ToolStripItem CreerElementDefaut(string text, Image image, EventHandler onClick)
        {
            if (text == "-") return new ToolStripSeparator();
            return CreateDefaultItem(text, image, onClick);
        }

        protected internal virtual ToolStripItem CreateDefaultItem(string text, Image image, EventHandler onClick) { return new ToolStripButton(text, image, onClick); }

        public ToolStripItem GetItemAt(Point point) { return GetItemAt(point.X, point.Y); }
        public ToolStripItem GetItemAt(int x, int y)
        {
            foreach (ToolStripItem i in _elements.Liste) if (i.Available && i.Bounds.Contains(x, y)) return i;
            return null;
        }

        public virtual ToolStripItem GetNextItem(ToolStripItem start, ArrowDirection direction)
        {
            List<ToolStripItem> l = _elements.Liste;
            if (l.Count == 0) return null;
            int i = start == null ? -1 : l.IndexOf(start);
            int pas = direction == ArrowDirection.Left || direction == ArrowDirection.Up ? -1 : 1;
            for (int n = 0; n < l.Count; n++)
            {
                i = (i + pas + l.Count) % l.Count;
                if (l[i].CanSelect && l[i].Available) return l[i];
            }
            return null;
        }

        public void ResetMinimumSize() { }

        internal void SignalerAjout(ToolStripItem i) { OnItemAdded(new ToolStripItemEventArgs(i)); }

        internal virtual void SignalerClic(ToolStripItem i)
        {
            OnItemClicked(new ToolStripItemClickedEventArgs(i));
        }

        // ── Natif ──

        internal override string ClasseFenetre { get { return "ToolbarWindow32"; } }

        // TBSTYLE_FLAT 0x800, TBSTYLE_LIST 0x1000, TBSTYLE_TOOLTIPS 0x100,
        // CCS_NOPARENTALIGN 8, CCS_NORESIZE 4, CCS_NODIVIDER 0x40.
        internal override int StyleFenetre { get { return base.StyleFenetre | 0x800 | 0x1000 | 0x100 | 0x8 | 0x4 | 0x40; } }

        internal void HandleCreatedBase(EventArgs e) { base.OnHandleCreated(e); }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Natif.Envoyer(Handle, 0x041E, 32, 0); // TB_BUTTONSTRUCTSIZE
            Natif.Envoyer(Handle, 0x0454, 0, 0x8 | 0x1); // TB_SETEXTENDEDSTYLE : MIXEDBUTTONS, DRAWDDARROWS
            Reconstruire();
        }

        internal virtual void ElementsChanges()
        {
            if (!IsHandleCreated) return;
            if (_reconstruire) return;
            _reconstruire = true;
            try { Reconstruire(); } finally { _reconstruire = false; }
        }

        internal virtual void ElementChange(ToolStripItem i) { ElementsChanges(); }

        internal virtual Rectangle BornesElement(ToolStripItem i)
        {
            if (!IsHandleCreated || !i.Available) return Rectangle.Empty;
            IntPtr r = Tampon.Zero(16);
            try
            {
                if (Natif.SendMessageW(Handle, 0x0433, new IntPtr(i.Commande), r) == IntPtr.Zero) return Rectangle.Empty; // TB_GETRECT
                return Natif.LireRect(r, 0);
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        // Liste d'images native : une image par élément qui en a une.
        private int IndexImage(ToolStripItem i, List<Image> images)
        {
            if (i.DisplayStyle == ToolStripItemDisplayStyle.None || i.DisplayStyle == ToolStripItemDisplayStyle.Text) return -2; // I_IMAGENONE
            Image im = i.Image;
            if (im == null) return -2;
            images.Add(im);
            return images.Count - 1;
        }

        // TBBUTTON (32 octets) : iBitmap 0, idCommand 4, fsState 8,
        // fsStyle 9, dwData 16, iString 24. TBSTATE_ENABLED 4, CHECKED 1 ;
        // BTNS_SEP 1, BTNS_DROPDOWN 8, BTNS_AUTOSIZE 0x10, BTNS_SHOWTEXT
        // 0x40, BTNS_WHOLEDROPDOWN 0x80.
        internal virtual void Reconstruire()
        {
            IntPtr h = Handle;
            while (Natif.Envoyer(h, 0x0418, 0, 0).ToInt64() > 0) Natif.Envoyer(h, 0x0416, 0, 0); // TB_BUTTONCOUNT, TB_DELETEBUTTON
            List<Image> images = new List<Image>();
            List<ToolStripItem> l = new List<ToolStripItem>();
            foreach (ToolStripItem i in _elements.Liste) if (i.Alignment == ToolStripItemAlignment.Left) l.Add(i);
            foreach (ToolStripItem i in _elements.Liste) if (i.Alignment == ToolStripItemAlignment.Right) l.Add(i);
            int[] indices = new int[l.Count];
            for (int k = 0; k < l.Count; k++) indices[k] = IndexImage(l[k], images);
            PoserImages(images);
            IntPtr b = Tampon.Zero(32);
            try
            {
                for (int k = 0; k < l.Count; k++)
                {
                    ToolStripItem i = l[k];
                    ToolStripControlHost hote = i as ToolStripControlHost;
                    IntPtr texte = IntPtr.Zero;
                    for (int o = 0; o < 32; o += 8) Marshal.WriteInt64(b, o, 0);
                    int etat = (i.ActifPropre ? 4 : 0) | (i.Available ? 0 : 8); // TBSTATE_HIDDEN 8
                    int style;
                    if (i is ToolStripSeparator) { style = 1; Marshal.WriteInt32(b, 0, 6); }
                    else if (hote != null) { style = 1; Marshal.WriteInt32(b, 0, hote.Control.Width + 2); }
                    else
                    {
                        style = 0x10;
                        Marshal.WriteInt32(b, 0, indices[k]);
                        ToolStripButton bouton = i as ToolStripButton;
                        if (bouton != null && bouton.Checked) etat |= 1;
                        if (i is ToolStripSplitButton) style |= 0x8;
                        else if (i is ToolStripDropDownButton) style |= 0x80;
                        bool montrerTexte = i.DisplayStyle == ToolStripItemDisplayStyle.Text || i.DisplayStyle == ToolStripItemDisplayStyle.ImageAndText || indices[k] < 0;
                        if (montrerTexte && i.Text.Length > 0)
                        {
                            style |= 0x40;
                            texte = Marshal.StringToHGlobalUni(i.Text);
                        }
                    }
                    Marshal.WriteInt32(b, 4, i.Commande);
                    Marshal.WriteByte(b, 8, (byte)etat);
                    Marshal.WriteByte(b, 9, (byte)style);
                    Marshal.WriteIntPtr(b, 24, texte);
                    try { Natif.SendMessageW(h, 0x0443, new IntPtr(k), b); } // TB_INSERTBUTTONW
                    finally { if (texte != IntPtr.Zero) Marshal.FreeHGlobal(texte); }
                }
            }
            finally { Marshal.FreeHGlobal(b); }
            PlacerHotes();
            Invalidate();
        }

        private void PoserImages(List<Image> images)
        {
            if (_imagesNatives != null) { _imagesNatives.Dispose(); _imagesNatives = null; }
            if (images.Count == 0) { Natif.Envoyer(Handle, 0x0430, 0, 0); return; } // TB_SETIMAGELIST
            _imagesNatives = new ImageList();
            _imagesNatives.ColorDepth = ColorDepth.Depth32Bit;
            _imagesNatives.ImageSize = _tailleImages;
            foreach (Image im in images) _imagesNatives.Images.Add(im);
            Natif.Envoyer(Handle, 0x0430, 0, _imagesNatives.Handle.ToInt64());
        }

        // Les contrôles hébergés se posent sur leur séparateur.
        internal void PlacerHotes()
        {
            foreach (ToolStripItem i in _elements.Liste)
            {
                ToolStripControlHost hote = i as ToolStripControlHost;
                if (hote == null) continue;
                Control c = hote.Control;
                if (c.Parent != this) Controls.Add(c);
                Rectangle r = BornesElement(i);
                c.Visible = i.Available && !r.IsEmpty;
                if (!r.IsEmpty) c.SetBounds(r.X + 1, r.Y + Math.Max(0, (r.Height - c.Height) / 2), c.Width, c.Height);
            }
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (IsHandleCreated) PlacerHotes();
        }

        // Clic d'un bouton : WM_COMMAND reflété, identifiant au mot bas ;
        // flèche d'un bouton divisé : TBN_DROPDOWN (NMTOOLBAR.iItem à 24).
        protected override void WndProc(ref Message m)
        {
            if (m.Msg == WM_REFLECT + 0x0111)
            {
                int id = (int)(m.WParam.ToInt64() & 0xFFFF);
                ToolStripItem i = MenusNatifs.Element(id);
                if (i != null && i.Owner == this) i.ClicNatif();
                m.Result = IntPtr.Zero;
                return;
            }
            if (m.Msg == WM_REFLECT + 0x004E && Marshal.ReadInt32(m.LParam, 16) == -710)
            {
                ToolStripDropDownItem d = MenusNatifs.Element(Marshal.ReadInt32(m.LParam, 24)) as ToolStripDropDownItem;
                if (d != null) d.ShowDropDown();
                m.Result = IntPtr.Zero; // TBDDRET_DEFAULT
                return;
            }
            base.WndProc(ref m);
        }

        protected virtual void OnItemClicked(ToolStripItemClickedEventArgs e) { ToolStripItemClickedEventHandler h = ItemClicked; if (h != null) h(this, e); }
        protected virtual void OnItemAdded(ToolStripItemEventArgs e) { ToolStripItemEventHandler h = ItemAdded; if (h != null) h(this, e); }
        protected virtual void OnItemRemoved(ToolStripItemEventArgs e) { ToolStripItemEventHandler h = ItemRemoved; if (h != null) h(this, e); }
        protected virtual void OnRendererChanged(EventArgs e) { EventHandler h = RendererChanged; if (h != null) h(this, e); }
        protected virtual void OnBeginDrag(EventArgs e) { EventHandler h = BeginDrag; if (h != null) h(this, e); }
        protected virtual void OnEndDrag(EventArgs e) { EventHandler h = EndDrag; if (h != null) h(this, e); }
        protected virtual void OnPaintGrip(PaintEventArgs e) { PaintEventHandler h = PaintGrip; if (h != null) h(this, e); }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                foreach (ToolStripItem i in _elements.Liste.ToArray()) i.Dispose();
                if (_imagesNatives != null) { _imagesNatives.Dispose(); _imagesNatives = null; }
            }
            base.Dispose(disposing);
        }

        public override string ToString() { return base.ToString() + ", Name: " + Name + ", Items: " + _elements.Count; }
    }

    // MenuStrip : la barre de menus native de la fenêtre (SetMenu). Le
    // contrôle lui-même ne prend aucune place dans la fenêtre.
    public class MenuStrip : ToolStrip
    {
        private IntPtr _barre;
        private Form _forme;

        public event EventHandler MenuActivate, MenuDeactivate;

        public MenuStrip() { }

        protected override Size DefaultSize { get { return new Size(200, 24); } }
        protected internal override ToolStripItem CreateDefaultItem(string text, Image image, EventHandler onClick) { return new ToolStripMenuItem(text, image, onClick); }
        public ToolStripMenuItem MdiWindowListItem { get; set; }
        internal override string ClasseFenetre { get { return "WinluxWindowsForms"; } }
        internal override int StyleFenetre { get { return 0x40000000 | 0x04000000 | 0x02000000; } } // WS_CHILD, CLIPSIBLINGS, CLIPCHILDREN

        protected override void OnHandleCreated(EventArgs e)
        {
            HandleCreatedBase(e);
            Height = 0;
            Attacher();
        }

        protected override void OnParentChanged(EventArgs e)
        {
            base.OnParentChanged(e);
            if (IsHandleCreated) Attacher();
        }

        internal void Attacher()
        {
            Form f = FindForm();
            if (f == null || !f.IsHandleCreated) return;
            if (_forme != null && _forme != f && _forme.IsHandleCreated && _barre != IntPtr.Zero) MenusNatifs.SetMenu(_forme.Handle, IntPtr.Zero);
            _forme = f;
            Reconstruire();
        }

        internal override void Reconstruire()
        {
            if (_forme == null || !_forme.IsHandleCreated) return;
            IntPtr ancienne = _barre;
            _barre = MenusNatifs.CreateMenu();
            MenusNatifs.Remplir(_barre, Items.Liste);
            MenusNatifs.SetMenu(_forme.Handle, _barre);
            MenusNatifs.DrawMenuBar(_forme.Handle);
            if (ancienne != IntPtr.Zero) MenusNatifs.Detruire(ancienne);
        }

        internal override void ElementChange(ToolStripItem i)
        {
            if (!MenusNatifs.MettreAJour(_barre, i)) ElementsChanges();
            else if (_forme != null && _forme.IsHandleCreated) MenusNatifs.DrawMenuBar(_forme.Handle);
        }

        internal override void ElementsChanges() { if (IsHandleCreated) Reconstruire(); }

        internal override Rectangle BornesElement(ToolStripItem i) { return Rectangle.Empty; }

        protected override void Dispose(bool disposing)
        {
            if (disposing && _barre != IntPtr.Zero)
            {
                if (_forme != null && _forme.IsHandleCreated) MenusNatifs.SetMenu(_forme.Handle, IntPtr.Zero);
                MenusNatifs.Detruire(_barre);
                _barre = IntPtr.Zero;
            }
            base.Dispose(disposing);
        }

        protected virtual void OnMenuActivate(EventArgs e) { EventHandler h = MenuActivate; if (h != null) h(this, e); }
        protected virtual void OnMenuDeactivate(EventArgs e) { EventHandler h = MenuDeactivate; if (h != null) h(this, e); }
    }

    // StatusStrip : msctls_statusbar32. Une partie par élément visible ;
    // les étiquettes « Spring » se partagent la place qui reste.
    public class StatusStrip : ToolStrip
    {
        private bool _poignee = true;

        public StatusStrip() { Dock = DockStyle.Bottom; }

        protected override Size DefaultSize { get { return new Size(200, 22); } }
        protected override DockStyle DefaultDock { get { return DockStyle.Bottom; } }
        protected internal override ToolStripItem CreateDefaultItem(string text, Image image, EventHandler onClick) { return new ToolStripStatusLabel(text, image, onClick); }
        public bool SizingGrip { get { return _poignee; } set { _poignee = value; if (IsHandleCreated) RecreateHandle(); } }
        public Rectangle SizeGripBounds { get { return _poignee ? new Rectangle(Width - 12, 0, 12, Height) : Rectangle.Empty; } }

        internal override string ClasseFenetre { get { return "msctls_statusbar32"; } }

        // SBARS_SIZEGRIP 0x100, CCS_NOPARENTALIGN 8, CCS_NORESIZE 4.
        internal override int StyleFenetre { get { return 0x40000000 | 0x10000000 | 0x04000000 | 0x8 | 0x4 | (_poignee ? 0x100 : 0); } }

        protected override void OnHandleCreated(EventArgs e)
        {
            HandleCreatedBase(e);
            Reconstruire();
        }

        private List<ToolStripItem> Visibles()
        {
            List<ToolStripItem> l = new List<ToolStripItem>();
            foreach (ToolStripItem i in Items.Liste) if (i.Available) l.Add(i);
            return l;
        }

        private int[] Largeurs(List<ToolStripItem> l)
        {
            int[] w = new int[l.Count];
            int fixe = 0, ressorts = 0;
            for (int k = 0; k < l.Count; k++)
            {
                ToolStripStatusLabel s = l[k] as ToolStripStatusLabel;
                if (s != null && s.Spring) { ressorts++; continue; }
                ToolStripControlHost h = l[k] as ToolStripControlHost;
                w[k] = h != null ? h.Control.Width + 4 : (l[k].AutoSize ? l[k].GetPreferredSize(Size.Empty).Width : l[k].TaillePropre.Width);
                fixe += w[k];
            }
            int reste = Math.Max(0, ClientSize.Width - fixe - (_poignee ? 16 : 0));
            for (int k = 0; k < l.Count; k++)
            {
                ToolStripStatusLabel s = l[k] as ToolStripStatusLabel;
                if (s != null && s.Spring) w[k] = ressorts > 0 ? reste / ressorts : 0;
            }
            return w;
        }

        // SB_SETPARTS 0x404 (bords droits), SB_SETTEXTW 0x40B (partie | style).
        internal override void Reconstruire()
        {
            if (!IsHandleCreated) return;
            List<ToolStripItem> l = Visibles();
            int[] w = Largeurs(l);
            int n = Math.Max(1, l.Count);
            IntPtr parts = Tampon.Zero(4 * n);
            try
            {
                int x = 0;
                for (int k = 0; k < l.Count; k++) { x += w[k]; Marshal.WriteInt32(parts, 4 * k, k == l.Count - 1 ? -1 : x); }
                if (l.Count == 0) Marshal.WriteInt32(parts, 0, -1);
                Natif.SendMessageW(Handle, 0x0404, new IntPtr(n), parts);
            }
            finally { Marshal.FreeHGlobal(parts); }
            for (int k = 0; k < l.Count; k++) PoserTexte(k, l[k]);
            PlacerHotes();
        }

        private void PoserTexte(int partie, ToolStripItem i)
        {
            string t = i is ToolStripControlHost ? "" : i.Text;
            IntPtr p = Marshal.StringToHGlobalUni(t);
            try { Natif.SendMessageW(Handle, 0x040B, new IntPtr(partie), p); }
            finally { Marshal.FreeHGlobal(p); }
        }

        internal override void ElementChange(ToolStripItem i)
        {
            if (!IsHandleCreated) return;
            List<ToolStripItem> l = Visibles();
            int k = l.IndexOf(i);
            ToolStripStatusLabel s = i as ToolStripStatusLabel;
            // Un texte qui change sans toucher aux largeurs : seule sa partie.
            if (k >= 0 && (s == null || s.Spring || !s.AutoSize) && !(i is ToolStripControlHost)) PoserTexte(k, i);
            else Reconstruire();
        }

        internal override Rectangle BornesElement(ToolStripItem i)
        {
            if (!IsHandleCreated) return Rectangle.Empty;
            int k = Visibles().IndexOf(i);
            if (k < 0) return Rectangle.Empty;
            IntPtr r = Tampon.Zero(16);
            try
            {
                Natif.SendMessageW(Handle, 0x040A, new IntPtr(k), r); // SB_GETRECT
                return Natif.LireRect(r, 0);
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (IsHandleCreated) Reconstruire();
        }

        protected override void WndProc(ref Message m)
        {
            // Clic dans une partie : l'élément qui s'y trouve.
            if (m.Msg == WM_REFLECT + 0x004E && Marshal.ReadInt32(m.LParam, 16) == -2) // NM_CLICK
            {
                Point p = PointToClient(Cursor.Position);
                ToolStripItem i = GetItemAt(p);
                if (i != null) i.ClicNatif();
                m.Result = IntPtr.Zero;
                return;
            }
            base.WndProc(ref m);
        }
    }

    // ToolStripDropDown : un menu surgissant natif (TrackPopupMenuEx).
    public class ToolStripDropDown : ToolStrip
    {
        internal ToolStripDropDownItem ElementProprietaire;
        internal bool Ouvert;
        private bool _fermetureAuto = true;

        public event CancelEventHandler Opening;
        public event EventHandler Opened;
        public event ToolStripDropDownClosingEventHandler Closing;
        public event ToolStripDropDownClosedEventHandler Closed;

        public ToolStripDropDown() { Visible = false; }

        public bool AutoClose { get { return _fermetureAuto; } set { _fermetureAuto = value; } }
        public bool DropShadowEnabled { get; set; }
        public double Opacity { get; set; }
        public ToolStripItem OwnerItem { get { return ElementProprietaire; } set { ElementProprietaire = value as ToolStripDropDownItem; } }
        public bool TopLevel { get { return true; } set { } }

        protected internal override ToolStripItem CreateDefaultItem(string text, Image image, EventHandler onClick) { return new ToolStripMenuItem(text, image, onClick); }

        // Pas de fenêtre propre : le menu natif est construit à l'ouverture.
        internal override void ElementsChanges() { }
        internal override void ElementChange(ToolStripItem i) { }
        internal override Rectangle BornesElement(ToolStripItem i) { return Rectangle.Empty; }
        internal override void Reconstruire() { }

        internal override void SignalerClic(ToolStripItem i)
        {
            base.SignalerClic(i);
            if (ElementProprietaire != null) ElementProprietaire.OnDropDownItemClicked(new ToolStripItemClickedEventArgs(i));
        }

        internal void AvantOuvertureListe()
        {
            CancelEventArgs a = new CancelEventArgs();
            OnOpening(a);
        }

        internal void SignalerFermeture(ToolStripDropDownCloseReason r)
        {
            Ouvert = false;
            OnClosing(new ToolStripDropDownClosingEventArgs(r));
            OnClosed(new ToolStripDropDownClosedEventArgs(r));
        }

        public new void Show() { Show(Cursor.Position); }
        public void Show(int x, int y) { Show(new Point(x, y)); }
        public void Show(Point screenLocation) { Ouvrir(null, screenLocation); }
        public void Show(Control control, Point position) { Show(control, position, ToolStripDropDownDirection.Default); }
        public void Show(Control control, int x, int y) { Show(control, new Point(x, y)); }
        public void Show(Point position, ToolStripDropDownDirection direction) { Show(position); }

        public void Show(Control control, Point position, ToolStripDropDownDirection direction)
        {
            if (control == null) throw new ArgumentNullException("control");
            Ouvrir(control, control.IsHandleCreated ? control.PointToScreen(position) : position);
        }

        internal Control SourceOuverture;

        // Ouverture modale : TrackPopupMenuEx avec TPM_RETURNCMD rend la
        // commande choisie, ou 0.
        private void Ouvrir(Control source, Point ecran)
        {
            if (Ouvert) return;
            CancelEventArgs a = new CancelEventArgs();
            OnOpening(a);
            if (a.Cancel) return;
            if (ElementProprietaire != null) { ElementProprietaire.OnDropDownOpening(EventArgs.Empty); }
            SourceOuverture = source;
            Control hote = source ?? (ElementProprietaire != null ? ElementProprietaire.Owner : null);
            Form f = hote != null ? (hote as Form ?? hote.FindForm()) : Form.ActiveForm;
            IntPtr fenetre = f != null && f.IsHandleCreated ? f.Handle : (hote != null && hote.IsHandleCreated ? hote.Handle : MenusNatifs.FenetreCachee());
            IntPtr menu = MenusNatifs.CreatePopupMenu();
            MenusNatifs.Remplir(menu, Items.Liste);
            Ouvert = true;
            OnOpened(EventArgs.Empty);
            if (ElementProprietaire != null) ElementProprietaire.OnDropDownOpened(EventArgs.Empty);
            int id = MenusNatifs.Suivre(menu, fenetre, ecran);
            MenusNatifs.Detruire(menu);
            ToolStripDropDownCloseReason raison = id != 0 ? ToolStripDropDownCloseReason.ItemClicked : ToolStripDropDownCloseReason.AppClicked;
            SignalerFermeture(raison);
            if (ElementProprietaire != null) ElementProprietaire.OnDropDownClosed(EventArgs.Empty);
            if (id != 0)
            {
                ToolStripItem i = MenusNatifs.Element(id);
                if (i != null) i.ClicNatif();
            }
            SourceOuverture = null;
        }

        public void Close() { Close(ToolStripDropDownCloseReason.CloseCalled); }

        public void Close(ToolStripDropDownCloseReason reason)
        {
            if (!Ouvert) return;
            MenusNatifs.FinirMenu();
        }

        protected virtual void OnOpening(CancelEventArgs e) { CancelEventHandler h = Opening; if (h != null) h(this, e); }
        protected virtual void OnOpened(EventArgs e) { EventHandler h = Opened; if (h != null) h(this, e); }
        protected virtual void OnClosing(ToolStripDropDownClosingEventArgs e) { ToolStripDropDownClosingEventHandler h = Closing; if (h != null) h(this, e); }
        protected virtual void OnClosed(ToolStripDropDownClosedEventArgs e) { ToolStripDropDownClosedEventHandler h = Closed; if (h != null) h(this, e); }
    }

    public class ToolStripDropDownMenu : ToolStripDropDown
    {
        public ToolStripDropDownMenu() { }
        public bool ShowImageMargin { get; set; }
        public bool ShowCheckMargin { get; set; }
    }

    public class ContextMenuStrip : ToolStripDropDownMenu
    {
        public ContextMenuStrip() { }
        public ContextMenuStrip(IContainer container) : this() { if (container != null) container.Add(this); }
        public Control SourceControl { get { return SourceOuverture; } }
    }

    // ── Menus natifs : identifiants de commande, construction, raccourcis ──

    internal static class MenusNatifs
    {
        [DllImport("user32.dll")] public static extern IntPtr CreateMenu();
        [DllImport("user32.dll")] public static extern IntPtr CreatePopupMenu();
        [DllImport("user32.dll")] private static extern bool DestroyMenu(IntPtr menu);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool AppendMenuW(IntPtr menu, int flags, IntPtr id, string texte);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool ModifyMenuW(IntPtr menu, int position, int flags, IntPtr id, string texte);
        [DllImport("user32.dll")] private static extern bool RemoveMenu(IntPtr menu, int position, int flags);
        [DllImport("user32.dll")] private static extern int GetMenuItemCount(IntPtr menu);
        [DllImport("user32.dll")] public static extern bool SetMenu(IntPtr hwnd, IntPtr menu);
        [DllImport("user32.dll")] public static extern bool DrawMenuBar(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern int TrackPopupMenuEx(IntPtr menu, int flags, int x, int y, IntPtr hwnd, IntPtr tpm);
        [DllImport("user32.dll")] private static extern bool EndMenu();

        private const int MF_STRING = 0, MF_GRAYED = 1, MF_DISABLED = 2, MF_CHECKED = 8, MF_POPUP = 0x10, MF_MENUBARBREAK = 0x20, MF_MENUBREAK = 0x40, MF_SEPARATOR = 0x800, MF_BYCOMMAND = 0, MF_BYPOSITION = 0x400;

        private static readonly Dictionary<int, object> s_parId = new Dictionary<int, object>();
        private static readonly Dictionary<IntPtr, object> s_parMenu = new Dictionary<IntPtr, object>();
        private static int s_suivant = 0x1000;

        public static int Inscrire(object element)
        {
            lock (s_parId)
            {
                for (int n = 0; n < 0xE000; n++)
                {
                    int id = s_suivant;
                    s_suivant = s_suivant >= 0xEFFF ? 0x1000 : s_suivant + 1;
                    if (!s_parId.ContainsKey(id)) { s_parId[id] = element; return id; }
                }
                return 0;
            }
        }

        public static void Desinscrire(ToolStripItem element)
        {
            lock (s_parId) if (element._commande != 0) s_parId.Remove(element._commande);
        }

        public static void Desinscrire(int id) { lock (s_parId) s_parId.Remove(id); }

        public static ToolStripItem Element(int id) { return Objet(id) as ToolStripItem; }

        public static object Objet(int id)
        {
            object o;
            lock (s_parId) return s_parId.TryGetValue(id, out o) ? o : null;
        }

        // Construction d'un menu à partir des éléments ; les sous-menus sont
        // remplis à leur ouverture (WM_INITMENUPOPUP), pour DropDownOpening.
        public static void Remplir(IntPtr menu, List<ToolStripItem> elements)
        {
            foreach (ToolStripItem i in elements)
            {
                if (!i.Available) continue;
                if (i is ToolStripSeparator) { AppendMenuW(menu, MF_SEPARATOR, IntPtr.Zero, null); continue; }
                ToolStripDropDownItem d = i as ToolStripDropDownItem;
                if (d != null && d.HasDropDownItems)
                {
                    IntPtr sous = CreatePopupMenu();
                    lock (s_parMenu) s_parMenu[sous] = d;
                    d._menuNatif = sous;
                    // Un élément muet garde le sous-menu ouvrable par le système.
                    AppendMenuW(sous, MF_SEPARATOR, IntPtr.Zero, null);
                    AppendMenuW(menu, MF_POPUP | Drapeaux(i), sous, Libelle(i));
                }
                else AppendMenuW(menu, MF_STRING | Drapeaux(i), new IntPtr(i.Commande), Libelle(i));
            }
        }

        private static int Drapeaux(ToolStripItem i)
        {
            int f = 0;
            if (!i.Enabled) f |= MF_GRAYED;
            ToolStripMenuItem m = i as ToolStripMenuItem;
            if (m != null && m.Checked) f |= MF_CHECKED;
            return f;
        }

        private static string Libelle(ToolStripItem i)
        {
            ToolStripMenuItem m = i as ToolStripMenuItem;
            string r = m != null ? m.TexteRaccourci : null;
            return string.IsNullOrEmpty(r) ? i.Text : i.Text + "\t" + r;
        }

        // Mise à jour d'un seul élément d'un menu déjà construit ; faux si
        // le menu doit être refait.
        public static bool MettreAJour(IntPtr menu, ToolStripItem i)
        {
            if (menu == IntPtr.Zero || i is ToolStripDropDownItem && ((ToolStripDropDownItem)i).HasDropDownItems || !i.Available) return false;
            if (i is ToolStripSeparator) return false;
            return ModifyMenuW(menu, i.Commande, MF_BYCOMMAND | MF_STRING | Drapeaux(i), new IntPtr(i.Commande), Libelle(i));
        }

        public static void Detruire(IntPtr menu)
        {
            Oublier(menu);
            DestroyMenu(menu);
        }

        private static void Oublier(IntPtr menu)
        {
            List<IntPtr> sous = new List<IntPtr>();
            lock (s_parMenu)
            {
                s_parMenu.Remove(menu);
            }
        }

        // WM_INITMENUPOPUP : le sous-menu d'un élément s'ouvre.
        public static bool Ouverture(IntPtr menu)
        {
            object o;
            lock (s_parMenu) if (!s_parMenu.TryGetValue(menu, out o)) return false;
            ToolStripDropDownItem d = o as ToolStripDropDownItem;
            if (d != null)
            {
                d.AvantOuverture();
                Vider(menu);
                Remplir(menu, d.DropDownItems.Liste);
                if (GetMenuItemCount(menu) == 0) AppendMenuW(menu, MF_GRAYED, IntPtr.Zero, "");
                d.ApresOuverture();
                return true;
            }
            MenuItem mi = o as MenuItem;
            if (mi != null)
            {
                mi.AvantOuverture();
                Vider(menu);
                RemplirAncien(menu, mi.MenuItems.Liste);
                return true;
            }
            return false;
        }

        private static void Vider(IntPtr menu)
        {
            int n = GetMenuItemCount(menu);
            for (int k = n - 1; k >= 0; k--) RemoveMenu(menu, k, MF_BYPOSITION);
        }

        // WM_COMMAND d'un menu (lParam nul).
        public static bool Commande(int id)
        {
            object o = Objet(id);
            ToolStripItem i = o as ToolStripItem;
            if (i != null) { i.ClicNatif(); return true; }
            MenuItem mi = o as MenuItem;
            if (mi != null) { mi.PerformClick(); return true; }
            return false;
        }

        // Menu surgissant suivi jusqu'au choix : TPM_RETURNCMD 0x100,
        // TPM_RIGHTBUTTON 2.
        public static int Suivre(IntPtr menu, IntPtr fenetre, Point ecran)
        {
            Natif.SetForegroundWindow(fenetre);
            return TrackPopupMenuEx(menu, 0x100 | 0x2, ecran.X, ecran.Y, fenetre, IntPtr.Zero);
        }

        public static void FinirMenu() { EndMenu(); }

        private static Form s_cachee;
        public static IntPtr FenetreCachee()
        {
            if (s_cachee == null) { s_cachee = new Form(); s_cachee.ShowInTaskbar = false; }
            return s_cachee.Handle;
        }

        // ── Raccourcis clavier des menus d'une fenêtre ──

        public static bool Raccourci(Form f, Keys touches)
        {
            if ((touches & Keys.KeyCode) == Keys.None) return false;
            List<ToolStrip> barres = new List<ToolStrip>();
            Barres(f, barres);
            foreach (ToolStrip b in barres)
                if (ChercherRaccourci(b.Items.Liste, touches)) return true;
            if (f.Menu != null && ChercherRaccourciAncien(f.Menu.MenuItems.Liste, touches)) return true;
            return false;
        }

        private static void Barres(Control c, List<ToolStrip> l)
        {
            foreach (Control e in c.Controls)
            {
                ToolStrip t = e as ToolStrip;
                if (t != null) l.Add(t);
                if (e.Controls.Count > 0 && !(e is Form)) Barres(e, l);
            }
            if (c.ContextMenuStrip != null) l.Add(c.ContextMenuStrip);
        }

        private static bool ChercherRaccourci(List<ToolStripItem> l, Keys touches)
        {
            foreach (ToolStripItem i in l)
            {
                ToolStripMenuItem m = i as ToolStripMenuItem;
                if (m != null && m.ShortcutKeys == touches && m.Enabled && m.Available)
                {
                    ToolStripDropDownItem p = m.OwnerItem as ToolStripDropDownItem;
                    m.ClicNatif();
                    return true;
                }
                ToolStripDropDownItem d = i as ToolStripDropDownItem;
                if (d != null && d.ADesElements && d.Enabled)
                {
                    if (ChercherRaccourci(d.DropDownItems.Liste, touches)) return true;
                }
            }
            return false;
        }

        private static bool ChercherRaccourciAncien(List<MenuItem> l, Keys touches)
        {
            foreach (MenuItem i in l)
            {
                if (i.Shortcut != Shortcut.None && (Keys)i.Shortcut == touches && i.Enabled && i.Visible) { i.PerformClick(); return true; }
                if (i.MenuItems.Count > 0 && ChercherRaccourciAncien(i.MenuItems.Liste, touches)) return true;
            }
            return false;
        }

        // Nom d'un raccourci, écrit par Winlux (« Ctrl+Maj+S »).
        public static string NomRaccourci(Keys k)
        {
            StringBuilder sb = new StringBuilder();
            if ((k & Keys.Control) != 0) sb.Append("Ctrl+");
            if ((k & Keys.Shift) != 0) sb.Append("Shift+");
            if ((k & Keys.Alt) != 0) sb.Append("Alt+");
            Keys c = k & Keys.KeyCode;
            if (c >= Keys.D0 && c <= Keys.D9) sb.Append((char)('0' + (c - Keys.D0)));
            else if (c == Keys.Delete) sb.Append("Del");
            else if (c == Keys.Insert) sb.Append("Ins");
            else if (c == Keys.Return) sb.Append("Enter");
            else if (c == Keys.Escape) sb.Append("Esc");
            else if (c == Keys.Next) sb.Append("PgDn");
            else if (c == Keys.Prior) sb.Append("PgUp");
            else if (c == Keys.Oemplus) sb.Append("+");
            else if (c == Keys.OemMinus) sb.Append("-");
            else sb.Append(c.ToString());
            return sb.ToString();
        }

        // ── Menus de l'ancienne API (Menu, MenuItem) ──

        public static void RemplirAncien(IntPtr menu, List<MenuItem> elements)
        {
            foreach (MenuItem i in elements)
            {
                if (!i.Visible) continue;
                if (i.Text == "-") { AppendMenuW(menu, MF_SEPARATOR, IntPtr.Zero, null); continue; }
                int f = (i.Enabled ? 0 : MF_GRAYED) | (i.Checked ? MF_CHECKED : 0) | (i.Break ? MF_MENUBREAK : 0) | (i.BarBreak ? MF_MENUBARBREAK : 0);
                string t = i.Text;
                if (i.ShowShortcut && i.Shortcut != Shortcut.None) t += "\t" + NomRaccourci((Keys)i.Shortcut);
                if (i.MenuItems.Count > 0)
                {
                    IntPtr sous = CreatePopupMenu();
                    lock (s_parMenu) s_parMenu[sous] = i;
                    AppendMenuW(sous, MF_SEPARATOR, IntPtr.Zero, null);
                    AppendMenuW(menu, MF_POPUP | f, sous, t);
                }
                else AppendMenuW(menu, MF_STRING | f, new IntPtr(i.Commande), t);
            }
        }
    }

    // ── Ancienne API : Menu, MenuItem, MainMenu, ContextMenu ──

    public enum Shortcut
    {
        None = 0,
        Ins = 0x2D, Del = 0x2E,
        F1 = 0x70, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
        ShiftIns = 0x1002D, ShiftDel = 0x1002E,
        ShiftF1 = 0x10070, ShiftF2, ShiftF3, ShiftF4, ShiftF5, ShiftF6, ShiftF7, ShiftF8, ShiftF9, ShiftF10, ShiftF11, ShiftF12,
        CtrlIns = 0x2002D, CtrlDel = 0x2002E,
        Ctrl0 = 0x20030, Ctrl1, Ctrl2, Ctrl3, Ctrl4, Ctrl5, Ctrl6, Ctrl7, Ctrl8, Ctrl9,
        CtrlA = 0x20041, CtrlB, CtrlC, CtrlD, CtrlE, CtrlF, CtrlG, CtrlH, CtrlI, CtrlJ, CtrlK, CtrlL, CtrlM, CtrlN, CtrlO, CtrlP, CtrlQ, CtrlR, CtrlS, CtrlT, CtrlU, CtrlV, CtrlW, CtrlX, CtrlY, CtrlZ,
        CtrlF1 = 0x20070, CtrlF2, CtrlF3, CtrlF4, CtrlF5, CtrlF6, CtrlF7, CtrlF8, CtrlF9, CtrlF10, CtrlF11, CtrlF12,
        CtrlShift0 = 0x30030, CtrlShift1, CtrlShift2, CtrlShift3, CtrlShift4, CtrlShift5, CtrlShift6, CtrlShift7, CtrlShift8, CtrlShift9,
        CtrlShiftA = 0x30041, CtrlShiftB, CtrlShiftC, CtrlShiftD, CtrlShiftE, CtrlShiftF, CtrlShiftG, CtrlShiftH, CtrlShiftI, CtrlShiftJ, CtrlShiftK, CtrlShiftL, CtrlShiftM, CtrlShiftN, CtrlShiftO, CtrlShiftP, CtrlShiftQ, CtrlShiftR, CtrlShiftS, CtrlShiftT, CtrlShiftU, CtrlShiftV, CtrlShiftW, CtrlShiftX, CtrlShiftY, CtrlShiftZ,
        CtrlShiftF1 = 0x30070, CtrlShiftF2, CtrlShiftF3, CtrlShiftF4, CtrlShiftF5, CtrlShiftF6, CtrlShiftF7, CtrlShiftF8, CtrlShiftF9, CtrlShiftF10, CtrlShiftF11, CtrlShiftF12,
        AltBksp = 0x40008, AltLeftArrow = 0x40025, AltUpArrow = 0x40026, AltRightArrow = 0x40027, AltDownArrow = 0x40028,
        Alt0 = 0x40030, Alt1, Alt2, Alt3, Alt4, Alt5, Alt6, Alt7, Alt8, Alt9,
        AltF1 = 0x40070, AltF2, AltF3, AltF4, AltF5, AltF6, AltF7, AltF8, AltF9, AltF10, AltF11, AltF12
    }

    public abstract class Menu : Component
    {
        public const int FindHandle = 0, FindShortcut = 1;

        public class MenuItemCollection : IList, ICollection, IEnumerable
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }
            bool System.Collections.IList.Contains(object value) { return ((System.Collections.IList)this).IndexOf(value) >= 0; }
            int System.Collections.IList.IndexOf(object value) { System.Collections.IList l = this; for (int i = 0; i < ((System.Collections.ICollection)l).Count; i++) if (object.Equals(l[i], value)) return i; return -1; }
            void System.Collections.IList.Insert(int index, object value) { throw new NotSupportedException(); }
            void System.Collections.IList.Remove(object value) { System.Collections.IList l = this; int i = l.IndexOf(value); if (i >= 0) l.RemoveAt(i); }

            private readonly Menu _p;
            internal readonly List<MenuItem> Liste = new List<MenuItem>();
            public MenuItemCollection(Menu owner) { _p = owner; }

            public virtual MenuItem this[int index] { get { return Liste[index]; } }
            public virtual MenuItem this[string key] { get { foreach (MenuItem m in Liste) if (string.Equals(m.Name, key, StringComparison.OrdinalIgnoreCase)) return m; return null; } }
            object IList.this[int index] { get { return Liste[index]; } set { throw new NotSupportedException(); } }
            public int Count { get { return Liste.Count; } }
            public bool IsReadOnly { get { return false; } }
            public bool IsFixedSize { get { return false; } }

            public virtual MenuItem Add(string caption) { MenuItem m = new MenuItem(caption); Add(m); return m; }
            public virtual MenuItem Add(string caption, EventHandler onClick) { MenuItem m = new MenuItem(caption, onClick); Add(m); return m; }
            public virtual MenuItem Add(string caption, MenuItem[] items) { MenuItem m = new MenuItem(caption, items); Add(m); return m; }
            public virtual int Add(MenuItem item) { return Add(Liste.Count, item); }
            public virtual int Add(int index, MenuItem item)
            {
                if (item.Parent != null) item.Parent.MenuItems.Remove(item);
                if (index > Liste.Count) index = Liste.Count;
                Liste.Insert(index, item);
                item._parent = _p;
                _p.Changer();
                return index;
            }
            int IList.Add(object value) { return Add((MenuItem)value); }
            public virtual void AddRange(MenuItem[] items) { foreach (MenuItem m in items) Add(m); }
            public virtual void Clear() { foreach (MenuItem m in Liste) m._parent = null; Liste.Clear(); _p.Changer(); }
            public bool Contains(MenuItem value) { return Liste.Contains(value); }
            public virtual bool ContainsKey(string key) { return this[key] != null; }
            public int IndexOf(MenuItem value) { return Liste.IndexOf(value); }
            public virtual void Remove(MenuItem item) { if (Liste.Remove(item)) { item._parent = null; _p.Changer(); } }
            public virtual void RemoveAt(int index) { Remove(Liste[index]); }
            public virtual void RemoveByKey(string key) { MenuItem m = this[key]; if (m != null) Remove(m); }
            public MenuItem[] Find(string key, bool searchAllChildren) { List<MenuItem> r = new List<MenuItem>(); foreach (MenuItem m in Liste) if (string.Equals(m.Name, key, StringComparison.OrdinalIgnoreCase)) r.Add(m); return r.ToArray(); }
            public void CopyTo(Array dest, int index) { for (int i = 0; i < Liste.Count; i++) dest.SetValue(Liste[i], index + i); }
            public IEnumerator GetEnumerator() { return new List<MenuItem>(Liste).GetEnumerator(); }
        }

        private readonly MenuItemCollection _elements;
        protected Menu(MenuItem[] items) { _elements = new MenuItemCollection(this); if (items != null) _elements.AddRange(items); }

        public MenuItemCollection MenuItems { get { return _elements; } }
        public virtual bool IsParent { get { return _elements.Count > 0; } }
        public string Name { get; set; }
        public object Tag { get; set; }
        public virtual IntPtr Handle { get { return IntPtr.Zero; } }
        public MenuItem MdiListItem { get { return null; } }

        public ContextMenu GetContextMenu() { Menu m = this; while (m is MenuItem && ((MenuItem)m).Parent != null) m = ((MenuItem)m).Parent; return m as ContextMenu; }
        public MainMenu GetMainMenu() { Menu m = this; while (m is MenuItem && ((MenuItem)m).Parent != null) m = ((MenuItem)m).Parent; return m as MainMenu; }
        public virtual void MergeMenu(Menu menuSrc) { foreach (MenuItem m in menuSrc.MenuItems.Liste.ToArray()) _elements.Add(m.CloneMenu()); }

        internal virtual void Changer() { }
    }

    public class MenuItem : Menu
    {
        internal Menu _parent;
        private string _texte = "";
        private bool _actif = true, _visible = true, _coche, _radio, _cassure, _cassureBarre, _montrerRaccourci = true, _dessinPropre, _defaut;
        private Shortcut _raccourci;
        private int _commande;

        public event EventHandler Click, Popup, Select;
        public event DrawItemEventHandler DrawItem;
        public event MeasureItemEventHandler MeasureItem;

        public MenuItem() : this(MenuMerge.Add, 0, Shortcut.None, null, null, null, null, null) { }
        public MenuItem(string text) : this(MenuMerge.Add, 0, Shortcut.None, text, null, null, null, null) { }
        public MenuItem(string text, EventHandler onClick) : this(MenuMerge.Add, 0, Shortcut.None, text, onClick, null, null, null) { }
        public MenuItem(string text, EventHandler onClick, Shortcut shortcut) : this(MenuMerge.Add, 0, shortcut, text, onClick, null, null, null) { }
        public MenuItem(string text, MenuItem[] items) : this(MenuMerge.Add, 0, Shortcut.None, text, null, null, null, items) { }
        public MenuItem(MenuMerge mergeType, int mergeOrder, Shortcut shortcut, string text, EventHandler onClick, EventHandler onPopup, EventHandler onSelect, MenuItem[] items) : base(items)
        {
            _texte = text ?? "";
            _raccourci = shortcut;
            if (onClick != null) Click += onClick;
            if (onPopup != null) Popup += onPopup;
            if (onSelect != null) Select += onSelect;
            MergeType = mergeType;
            MergeOrder = mergeOrder;
        }

        internal int Commande { get { if (_commande == 0) _commande = MenusNatifs.Inscrire(this); return _commande; } }

        public Menu Parent { get { return _parent; } }
        public int Index { get { return _parent != null ? _parent.MenuItems.IndexOf(this) : -1; } set { if (_parent != null) { Menu p = _parent; p.MenuItems.Remove(this); p.MenuItems.Add(value, this); } } }
        public string Text { get { return _texte; } set { _texte = value ?? ""; Changer(); } }
        public bool Enabled { get { return _actif; } set { _actif = value; Changer(); } }
        public bool Visible { get { return _visible; } set { _visible = value; Changer(); } }
        public bool Checked { get { return _coche; } set { _coche = value; Changer(); } }
        public bool RadioCheck { get { return _radio; } set { _radio = value; Changer(); } }
        public bool Break { get { return _cassure; } set { _cassure = value; Changer(); } }
        public bool BarBreak { get { return _cassureBarre; } set { _cassureBarre = value; Changer(); } }
        public bool ShowShortcut { get { return _montrerRaccourci; } set { _montrerRaccourci = value; Changer(); } }
        public bool OwnerDraw { get { return _dessinPropre; } set { _dessinPropre = value; } }
        public bool DefaultItem { get { return _defaut; } set { _defaut = value; Changer(); } }
        public Shortcut Shortcut { get { return _raccourci; } set { _raccourci = value; Changer(); } }
        public bool MdiList { get; set; }
        public MenuMerge MergeType { get; set; }
        public int MergeOrder { get; set; }
        public int MenuID { get { return Commande; } }
        public override bool IsParent { get { return MenuItems.Count > 0; } }

        public void PerformClick() { if (_actif) OnClick(EventArgs.Empty); }
        public virtual void PerformSelect() { OnSelect(EventArgs.Empty); }

        internal void AvantOuverture() { OnPopup(EventArgs.Empty); }

        internal override void Changer() { if (_parent != null) _parent.Changer(); }

        public virtual MenuItem CloneMenu()
        {
            MenuItem m = new MenuItem(MergeType, MergeOrder, _raccourci, _texte, null, null, null, null);
            m.Click = Click; m.Popup = Popup; m.Select = Select;
            m._actif = _actif; m._visible = _visible; m._coche = _coche; m._radio = _radio; m.Tag = Tag; m.Name = Name;
            foreach (MenuItem e in MenuItems.Liste) m.MenuItems.Add(e.CloneMenu());
            return m;
        }

        public virtual MenuItem MergeMenu() { return CloneMenu(); }

        protected virtual void OnClick(EventArgs e) { EventHandler h = Click; if (h != null) h(this, e); }
        protected virtual void OnPopup(EventArgs e) { EventHandler h = Popup; if (h != null) h(this, e); }
        protected virtual void OnSelect(EventArgs e) { EventHandler h = Select; if (h != null) h(this, e); }
        protected virtual void OnDrawItem(DrawItemEventArgs e) { DrawItemEventHandler h = DrawItem; if (h != null) h(this, e); }
        protected virtual void OnMeasureItem(MeasureItemEventArgs e) { MeasureItemEventHandler h = MeasureItem; if (h != null) h(this, e); }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                if (_parent != null) _parent.MenuItems.Remove(this);
                if (_commande != 0) MenusNatifs.Desinscrire(_commande);
            }
            base.Dispose(disposing);
        }

        public override string ToString() { return base.ToString() + ", Items.Count: " + MenuItems.Count + ", Text: " + _texte; }
    }

    public class MainMenu : Menu
    {
        internal Form _forme;
        private IntPtr _barre;

        public event EventHandler Collapse;

        public MainMenu() : base(null) { }
        public MainMenu(IContainer container) : this() { if (container != null) container.Add(this); }
        public MainMenu(MenuItem[] items) : base(items) { }

        public RightToLeft RightToLeft { get; set; }
        public Form GetForm() { return _forme; }
        public virtual MainMenu CloneMenu() { MainMenu m = new MainMenu(); foreach (MenuItem e in MenuItems.Liste) m.MenuItems.Add(e.CloneMenu()); return m; }

        internal void Attacher(Form f)
        {
            _forme = f;
            Changer();
        }

        internal override void Changer()
        {
            if (_forme == null || !_forme.IsHandleCreated) return;
            IntPtr ancienne = _barre;
            _barre = MenusNatifs.CreateMenu();
            MenusNatifs.RemplirAncien(_barre, MenuItems.Liste);
            MenusNatifs.SetMenu(_forme.Handle, _barre);
            MenusNatifs.DrawMenuBar(_forme.Handle);
            if (ancienne != IntPtr.Zero) MenusNatifs.Detruire(ancienne);
        }

        protected internal virtual void OnCollapse(EventArgs e) { EventHandler h = Collapse; if (h != null) h(this, e); }
    }

    public class ContextMenu : Menu
    {
        private Control _source;
        public event EventHandler Popup, Collapse;

        public ContextMenu() : base(null) { }
        public ContextMenu(MenuItem[] menuItems) : base(menuItems) { }

        public Control SourceControl { get { return _source; } }
        public RightToLeft RightToLeft { get; set; }

        public void Show(Control control, Point pos) { Show(control, pos, LeftRightAlignment.Right); }

        public void Show(Control control, Point pos, LeftRightAlignment alignment)
        {
            if (control == null) throw new ArgumentNullException("control");
            _source = control;
            OnPopup(EventArgs.Empty);
            IntPtr menu = MenusNatifs.CreatePopupMenu();
            MenusNatifs.RemplirAncien(menu, MenuItems.Liste);
            Form f = control.FindForm();
            IntPtr fenetre = f != null && f.IsHandleCreated ? f.Handle : control.Handle;
            Point ecran = control.IsHandleCreated ? control.PointToScreen(pos) : pos;
            int id = MenusNatifs.Suivre(menu, fenetre, ecran);
            MenusNatifs.Detruire(menu);
            OnCollapse(EventArgs.Empty);
            if (id != 0) MenusNatifs.Commande(id);
        }

        protected internal virtual void OnPopup(EventArgs e) { EventHandler h = Popup; if (h != null) h(this, e); }
        protected internal virtual void OnCollapse(EventArgs e) { EventHandler h = Collapse; if (h != null) h(this, e); }
        protected internal virtual bool ProcessCmdKey(ref Message msg, Keys keyData, Control control) { return false; }
    }

    // ── Control et Form : menus contextuels, barre de menus, raccourcis ──

    public partial class Control
    {
        private ContextMenuStrip _menuContextuel;
        private ContextMenu _ancienMenu;

        public event EventHandler ContextMenuStripChanged, ContextMenuChanged;

        public virtual ContextMenuStrip ContextMenuStrip
        {
            get { return _menuContextuel; }
            set
            {
                if (_menuContextuel == value) return;
                _menuContextuel = value;
                EventHandler h = ContextMenuStripChanged;
                if (h != null) h(this, EventArgs.Empty);
            }
        }

        public virtual ContextMenu ContextMenu
        {
            get { return _ancienMenu; }
            set
            {
                if (_ancienMenu == value) return;
                _ancienMenu = value;
                EventHandler h = ContextMenuChanged;
                if (h != null) h(this, EventArgs.Empty);
            }
        }

        // WM_CONTEXTMENU : lParam = position à l'écran, ou -1 au clavier.
        internal bool MenuContextuel(ref Message m)
        {
            if (_menuContextuel == null && _ancienMenu == null) return false;
            long lp = m.LParam.ToInt64();
            Point p;
            if ((int)lp == -1) p = new Point(Width / 2, Height / 2);
            else p = PointToClient(new Point((short)(lp & 0xFFFF), (short)((lp >> 16) & 0xFFFF)));
            if (_ancienMenu != null) _ancienMenu.Show(this, p);
            else _menuContextuel.Show(this, p);
            m.Result = IntPtr.Zero;
            return true;
        }
    }

    public partial class Form
    {
        private MenuStrip _menuPrincipal;
        private MainMenu _ancienMenuPrincipal;

        public MenuStrip MainMenuStrip
        {
            get { return _menuPrincipal; }
            set { _menuPrincipal = value; if (value != null && value.IsHandleCreated) value.Attacher(); }
        }

        public MainMenu Menu
        {
            get { return _ancienMenuPrincipal; }
            set
            {
                if (_ancienMenuPrincipal != null) _ancienMenuPrincipal._forme = null;
                _ancienMenuPrincipal = value;
                if (value != null) value.Attacher(this);
                else if (IsHandleCreated) MenusNatifs.SetMenu(Handle, IntPtr.Zero);
            }
        }

        // Menus de l'ancienne API posés à la création de la fenêtre.
        internal void PoserMenus()
        {
            if (_ancienMenuPrincipal != null) _ancienMenuPrincipal.Attacher(this);
            foreach (Control c in Controls)
            {
                MenuStrip ms = c as MenuStrip;
                if (ms != null && ms.IsHandleCreated) ms.Attacher();
            }
        }

        internal bool RaccourciMenus(Keys touches) { return MenusNatifs.Raccourci(this, touches); }
    }
}

namespace System.Windows.Forms
{
    // Sélection dans le champ d'une liste modifiable : CB_GETEDITSEL (0x140),
    // CB_SETEDITSEL (0x142, début et fin dans lParam).
    public partial class ComboBox
    {
        private int[] LireSelectionChamp()
        {
            if (!IsHandleCreated) return new int[] { 0, 0 };
            IntPtr d = Tampon.Zero(8);
            try
            {
                Natif.SendMessageW(Handle, 0x0140, d, d + 4);
                return new int[] { Marshal.ReadInt32(d, 0), Marshal.ReadInt32(d, 4) };
            }
            finally { Marshal.FreeHGlobal(d); }
        }

        public int SelectionStart
        {
            get { return LireSelectionChamp()[0]; }
            set { Select(value, SelectionLength); }
        }

        public int SelectionLength
        {
            get { int[] s = LireSelectionChamp(); return s[1] - s[0]; }
            set { Select(SelectionStart, value); }
        }

        public void Select(int start, int length)
        {
            if (start < 0) throw new ArgumentOutOfRangeException("start");
            if (length < 0) throw new ArgumentOutOfRangeException("length");
            if (IsHandleCreated) Natif.Envoyer(Handle, 0x0142, 0, ((long)(start + length) << 16) | (uint)(start & 0xFFFF));
        }
    }
}
