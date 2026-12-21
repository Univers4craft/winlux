// System.Windows.Forms de la mscorlib Winlux, lot 8b (#733) : DateTimePicker
// sur la classe SysDateTimePick32 de notre comctl32 (runtime/src/dlls/
// controls/datetime.rs). Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « DateTimePicker », « DateTimePickerFormat ») et celle de l'API Win32
// (« Date and Time Picker » : styles DTS_*, messages DTM_*, notifications
// DTN_*, structures SYSTEMTIME et NMDATETIMECHANGE). Aucun code de
// Microsoft, de Mono ou de Wine.
using System;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;

namespace System.Windows.Forms
{
    public enum DateTimePickerFormat
    {
        Long = 1,
        Short = 2,
        Time = 4,
        Custom = 8,
    }

    public class DateTimePicker : Control
    {
        // Bornes de .NET : celles d'un datetime SQL.
        public static readonly DateTime MinDateTime = new DateTime(1753, 1, 1);
        public static readonly DateTime MaxDateTime = new DateTime(9998, 12, 31);

        private DateTime _valeur = DateTime.Now;
        private DateTime _min = MinDateTime, _max = MaxDateTime;
        private bool _coche = true, _caseVisible, _fleches, _rtl;
        private DateTimePickerFormat _format = DateTimePickerFormat.Long;
        private string _formatPerso;
        private LeftRightAlignment _alignement = LeftRightAlignment.Left;
        private Font _policeCalendrier;
        private Color _calFond = SystemColors.Window, _calTexte = SystemColors.ControlText,
            _calTitreFond = SystemColors.ActiveCaption, _calTitreTexte = SystemColors.ActiveCaptionText,
            _calHorsMois = SystemColors.GrayText;

        public event EventHandler ValueChanged, FormatChanged, CloseUp, DropDown, RightToLeftLayoutChanged;

        public DateTimePicker() { TabStop = true; }

        public static DateTime MinimumDateTime { get { return MinDateTime; } }
        public static DateTime MaximumDateTime { get { return MaxDateTime; } }

        protected override Size DefaultSize { get { return new Size(200, PreferredHeight); } }

        internal override string ClasseFenetre { get { return "SysDateTimePick32"; } }
        internal override bool TabStopEffectif { get { return TabStop; } }

        // DTS_UPDOWN 1, DTS_SHOWNONE 2, DTS_LONGDATEFORMAT 4, DTS_TIMEFORMAT 9,
        // DTS_RIGHTALIGN 0x20.
        internal override int StyleFenetre
        {
            get
            {
                int s = base.StyleFenetre;
                if (_fleches) s |= 1;
                if (_caseVisible) s |= 2;
                if (_format == DateTimePickerFormat.Long) s |= 4;
                else if (_format == DateTimePickerFormat.Time) s |= 9;
                if (_alignement == LeftRightAlignment.Right) s |= 0x20;
                return s;
            }
        }

        public int PreferredHeight
        {
            get { return (Font ?? Control.DefaultFont).Height + 9; }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            PousserBornes();
            PousserFormat();
            PousserValeur();
        }

        // ── SYSTEMTIME ──

        private static void EcrireDate(IntPtr p, int decalage, DateTime d)
        {
            Marshal.WriteInt16(p, decalage, (short)d.Year);
            Marshal.WriteInt16(p, decalage + 2, (short)d.Month);
            Marshal.WriteInt16(p, decalage + 4, (short)(int)d.DayOfWeek);
            Marshal.WriteInt16(p, decalage + 6, (short)d.Day);
            Marshal.WriteInt16(p, decalage + 8, (short)d.Hour);
            Marshal.WriteInt16(p, decalage + 10, (short)d.Minute);
            Marshal.WriteInt16(p, decalage + 12, (short)d.Second);
            Marshal.WriteInt16(p, decalage + 14, (short)d.Millisecond);
        }

        private static DateTime LireDate(IntPtr p, int decalage)
        {
            int an = Marshal.ReadInt16(p, decalage), mois = Marshal.ReadInt16(p, decalage + 2), jour = Marshal.ReadInt16(p, decalage + 6);
            int h = Marshal.ReadInt16(p, decalage + 8), mi = Marshal.ReadInt16(p, decalage + 10), s = Marshal.ReadInt16(p, decalage + 12), ms = Marshal.ReadInt16(p, decalage + 14);
            return new DateTime(an, mois, jour, h, mi, s, ms);
        }

        private void PousserValeur()
        {
            if (!IsHandleCreated) return;
            IntPtr p = Marshal.AllocHGlobal(16);
            try
            {
                EcrireDate(p, 0, _valeur);
                Natif.SendMessageW(Handle, 0x1002, new IntPtr(0), p); // DTM_SETSYSTEMTIME, GDT_VALID
                if (_caseVisible && !_coche) Natif.SendMessageW(Handle, 0x1002, new IntPtr(1), IntPtr.Zero); // GDT_NONE
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        private void PousserBornes()
        {
            if (!IsHandleCreated) return;
            IntPtr p = Marshal.AllocHGlobal(32);
            try
            {
                EcrireDate(p, 0, _min);
                EcrireDate(p, 16, _max);
                Natif.SendMessageW(Handle, 0x1004, new IntPtr(3), p); // DTM_SETRANGE, GDTR_MIN | GDTR_MAX
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        private void PousserFormat()
        {
            if (!IsHandleCreated) return;
            string f = _format == DateTimePickerFormat.Custom ? _formatPerso : null;
            if (f == null) Natif.SendMessageW(Handle, 0x1032, IntPtr.Zero, IntPtr.Zero); // DTM_SETFORMATW
            else Natif.SendMessageW(Handle, 0x1032, IntPtr.Zero, f);
        }

        internal override void NotificationRecue(ref Message m)
        {
            int code = Marshal.ReadInt32(m.LParam, 16);
            if (code == -759) // DTN_DATETIMECHANGE
            {
                bool aucune = Marshal.ReadInt32(m.LParam, 24) == 1; // GDT_NONE
                bool change = false;
                if (_caseVisible && _coche == aucune) { _coche = !aucune; change = true; }
                if (!aucune)
                {
                    DateTime d = LireDate(m.LParam, 28);
                    if (d != _valeur) { _valeur = d; change = true; }
                }
                if (change) OnValueChanged(EventArgs.Empty);
            }
            else if (code == -754) OnDropDown(EventArgs.Empty);   // DTN_DROPDOWN
            else if (code == -753) OnCloseUp(EventArgs.Empty);    // DTN_CLOSEUP
        }

        // ── Propriétés ──

        public DateTime Value
        {
            get { return _valeur; }
            set
            {
                if (value < _min || value > _max)
                    throw new ArgumentOutOfRangeException("Value", "'" + value + "' is not a valid value for 'Value'. 'Value' should be between 'MinDate' and 'MaxDate'.");
                bool change = value != _valeur || (_caseVisible && !_coche);
                _valeur = value;
                if (_caseVisible) _coche = true;
                PousserValeur();
                if (change) OnValueChanged(EventArgs.Empty);
            }
        }

        public bool Checked
        {
            get { return _coche; }
            set
            {
                if (_coche == value) return;
                _coche = value;
                PousserValeur();
                OnValueChanged(EventArgs.Empty);
            }
        }

        public bool ShowCheckBox
        {
            get { return _caseVisible; }
            set { if (_caseVisible == value) return; _caseVisible = value; if (IsHandleCreated) RecreateHandle(); }
        }

        public bool ShowUpDown
        {
            get { return _fleches; }
            set { if (_fleches == value) return; _fleches = value; if (IsHandleCreated) RecreateHandle(); }
        }

        public DateTimePickerFormat Format
        {
            get { return _format; }
            set
            {
                if (value != DateTimePickerFormat.Long && value != DateTimePickerFormat.Short && value != DateTimePickerFormat.Time && value != DateTimePickerFormat.Custom)
                    throw new InvalidEnumArgumentException("value", (int)value, typeof(DateTimePickerFormat));
                if (_format == value) return;
                _format = value;
                if (IsHandleCreated) RecreateHandle();
                OnFormatChanged(EventArgs.Empty);
            }
        }

        public string CustomFormat
        {
            get { return _formatPerso; }
            set { if (_formatPerso == value) return; _formatPerso = value; PousserFormat(); }
        }

        public DateTime MinDate
        {
            get { return _min; }
            set
            {
                if (value < MinDateTime) throw new ArgumentOutOfRangeException("MinDate");
                if (value > _max) throw new ArgumentOutOfRangeException("MinDate");
                _min = value;
                if (_valeur < _min) Value = _min;
                PousserBornes();
            }
        }

        public DateTime MaxDate
        {
            get { return _max; }
            set
            {
                if (value > MaxDateTime) throw new ArgumentOutOfRangeException("MaxDate");
                if (value < _min) throw new ArgumentOutOfRangeException("MaxDate");
                _max = value;
                if (_valeur > _max) Value = _max;
                PousserBornes();
            }
        }

        public LeftRightAlignment DropDownAlign
        {
            get { return _alignement; }
            set { if (_alignement == value) return; _alignement = value; if (IsHandleCreated) RecreateHandle(); }
        }

        public virtual bool RightToLeftLayout
        {
            get { return _rtl; }
            set { if (_rtl == value) return; _rtl = value; OnRightToLeftLayoutChanged(EventArgs.Empty); }
        }

        // Le calendrier se dessine aux couleurs de Winlux : ces propriétés
        // sont gardées, sans changer son apparence.
        public Font CalendarFont { get { return _policeCalendrier ?? Font; } set { _policeCalendrier = value; } }
        public Color CalendarForeColor { get { return _calTexte; } set { _calTexte = value; } }
        public Color CalendarMonthBackground { get { return _calFond; } set { _calFond = value; } }
        public Color CalendarTitleBackColor { get { return _calTitreFond; } set { _calTitreFond = value; } }
        public Color CalendarTitleForeColor { get { return _calTitreTexte; } set { _calTitreTexte = value; } }
        public Color CalendarTrailingForeColor { get { return _calHorsMois; } set { _calHorsMois = value; } }

        // Le texte est la date affichée ; l'affecter la change.
        public override string Text
        {
            get { return IsHandleCreated ? Natif.LireTexte(Handle) : _valeur.ToString(); }
            set
            {
                if (string.IsNullOrEmpty(value)) return;
                Value = DateTime.Parse(value);
            }
        }

        public override string ToString()
        {
            return base.ToString() + ", Value: " + _valeur.ToString();
        }

        protected virtual void OnValueChanged(EventArgs eventargs) { EventHandler h = ValueChanged; if (h != null) h(this, eventargs); }
        protected virtual void OnFormatChanged(EventArgs e) { EventHandler h = FormatChanged; if (h != null) h(this, e); }
        protected virtual void OnCloseUp(EventArgs eventargs) { EventHandler h = CloseUp; if (h != null) h(this, eventargs); }
        protected virtual void OnDropDown(EventArgs eventargs) { EventHandler h = DropDown; if (h != null) h(this, eventargs); }
        protected virtual void OnRightToLeftLayoutChanged(EventArgs e) { EventHandler h = RightToLeftLayoutChanged; if (h != null) h(this, e); }
    }
}
