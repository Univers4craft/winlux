// System.Globalization de la mscorlib Winlux (#733) : informations de
// format des nombres et des dates, comparaison de chaînes, calendrier
// grégorien, catégories Unicode, et le reste de CultureInfo. La culture
// invariante a ses données ici ; les autres cultures lisent les leurs dans
// les locales de Winlux par GetLocaleInfoEx (runtime/src/intl), les mêmes
// que celles des programmes natifs (#849). Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « NumberFormatInfo », « DateTimeFormatInfo », « CompareInfo »,
// « Calendar », « GregorianCalendar », « CharUnicodeInfo »,
// « UnicodeCategory », « CultureInfo », « Standard date and time format
// strings ») et de la documentation Win32 de GetLocaleInfoEx et des
// constantes LOCALE_*. Aucun code de Microsoft, de Mono
// ou de Wine.
using System;
using System.Collections.Generic;
using System.Text;

namespace System.Globalization
{
    public enum UnicodeCategory
    {
        UppercaseLetter = 0, LowercaseLetter = 1, TitlecaseLetter = 2, ModifierLetter = 3, OtherLetter = 4,
        NonSpacingMark = 5, SpacingCombiningMark = 6, EnclosingMark = 7, DecimalDigitNumber = 8, LetterNumber = 9,
        OtherNumber = 10, SpaceSeparator = 11, LineSeparator = 12, ParagraphSeparator = 13, Control = 14,
        Format = 15, Surrogate = 16, PrivateUse = 17, ConnectorPunctuation = 18, DashPunctuation = 19,
        OpenPunctuation = 20, ClosePunctuation = 21, InitialQuotePunctuation = 22, FinalQuotePunctuation = 23,
        OtherPunctuation = 24, MathSymbol = 25, CurrencySymbol = 26, ModifierSymbol = 27, OtherSymbol = 28,
        OtherNotAssigned = 29
    }

    [Flags]
    public enum CompareOptions
    {
        None = 0, IgnoreCase = 1, IgnoreNonSpace = 2, IgnoreSymbols = 4, IgnoreKanaType = 8, IgnoreWidth = 16,
        OrdinalIgnoreCase = 0x10000000, StringSort = 0x20000000, Ordinal = 0x40000000
    }

    [Flags]
    public enum DateTimeStyles
    {
        None = 0, AllowLeadingWhite = 1, AllowTrailingWhite = 2, AllowInnerWhite = 4, AllowWhiteSpaces = 7,
        NoCurrentDateDefault = 8, AdjustToUniversal = 16, AssumeLocal = 32, AssumeUniversal = 64, RoundtripKind = 128
    }

    public enum CalendarWeekRule { FirstDay = 0, FirstFullWeek = 1, FirstFourDayWeek = 2 }
    public enum CalendarAlgorithmType { Unknown = 0, SolarCalendar = 1, LunarCalendar = 2, LunisolarCalendar = 3 }
    public enum GregorianCalendarTypes { Localized = 1, USEnglish = 2, MiddleEastFrench = 9, Arabic = 10, TransliteratedEnglish = 11, TransliteratedFrench = 12 }

    [Flags]
    public enum CultureTypes
    {
        NeutralCultures = 1, SpecificCultures = 2, InstalledWin32Cultures = 4, AllCultures = 7,
        UserCustomCulture = 8, ReplacementCultures = 16, WindowsOnlyCultures = 32, FrameworkCultures = 64
    }

    public static class CharUnicodeInfo
    {
        // Approximation à partir des propriétés que connaît le moteur.
        public static UnicodeCategory GetUnicodeCategory(char ch)
        {
            if (char.IsSurrogate(ch)) return UnicodeCategory.Surrogate;
            if (ch >= 0xE000 && ch <= 0xF8FF) return UnicodeCategory.PrivateUse;
            if (char.IsUpper(ch)) return UnicodeCategory.UppercaseLetter;
            if (char.IsLower(ch)) return UnicodeCategory.LowercaseLetter;
            if (char.IsLetter(ch)) return UnicodeCategory.OtherLetter;
            if (char.IsDigit(ch)) return UnicodeCategory.DecimalDigitNumber;
            if (char.IsNumber(ch)) return UnicodeCategory.OtherNumber;
            if (ch == (char)0x2028) return UnicodeCategory.LineSeparator;
            if (ch == (char)0x2029) return UnicodeCategory.ParagraphSeparator;
            if (char.IsControl(ch)) return UnicodeCategory.Control;
            if (char.IsWhiteSpace(ch)) return UnicodeCategory.SpaceSeparator;
            if (ch >= 0x0300 && ch <= 0x036F) return UnicodeCategory.NonSpacingMark;
            if (ch == '​' || ch == '‌' || ch == '‍' || ch == '﻿' || ch == '­') return UnicodeCategory.Format;
            switch (ch)
            {
                case '_': case '‿': case '⁀': return UnicodeCategory.ConnectorPunctuation;
                case '-': case '‐': case '‑': case '‒': case '–': case '—': return UnicodeCategory.DashPunctuation;
                case '(': case '[': case '{': return UnicodeCategory.OpenPunctuation;
                case ')': case ']': case '}': return UnicodeCategory.ClosePunctuation;
                case '«': case '‘': case '“': return UnicodeCategory.InitialQuotePunctuation;
                case '»': case '’': case '”': return UnicodeCategory.FinalQuotePunctuation;
                case '+': case '<': case '=': case '>': case '|': case '~': case '¬': case '±': case '×': case '÷':
                    return UnicodeCategory.MathSymbol;
                case '$': case '¢': case '£': case '¤': case '¥': case '€': return UnicodeCategory.CurrencySymbol;
                case '^': case '`': case '¨': case '¯': case '´': case '¸': return UnicodeCategory.ModifierSymbol;
                case '¦': case '©': case '®': case '°': return UnicodeCategory.OtherSymbol;
            }
            if (ch >= 0x2190 && ch <= 0x22FF) return UnicodeCategory.MathSymbol;
            if (ch >= 0x2300 && ch <= 0x2BFF) return UnicodeCategory.OtherSymbol;
            if (char.IsPunctuation(ch)) return UnicodeCategory.OtherPunctuation;
            return UnicodeCategory.OtherSymbol;
        }

        public static UnicodeCategory GetUnicodeCategory(string s, int index)
        {
            if (s == null) throw new ArgumentNullException("s");
            return GetUnicodeCategory(s[index]);
        }

        public static int GetDecimalDigitValue(char ch) { return ch >= '0' && ch <= '9' ? ch - '0' : -1; }
        public static double GetNumericValue(char ch) { return ch >= '0' && ch <= '9' ? ch - '0' : -1; }
    }

    // Lecture des données d'une locale de Winlux (kernel32, GetLocaleInfoEx).
    internal static class DonneesLocale
    {
        [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern int GetLocaleInfoEx(string lpLocaleName, uint LCType, StringBuilder lpLCData, int cchData);
        [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern int GetUserDefaultLocaleName(StringBuilder lpLocaleName, int cchLocaleName);
        [System.Runtime.InteropServices.DllImport("kernel32.dll")]
        private static extern ushort GetUserDefaultUILanguage();
        [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern int LCIDToLocaleName(uint Locale, StringBuilder lpName, int cchName, uint dwFlags);
        [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private static extern uint LocaleNameToLCID(string lpName, uint dwFlags);

        // Texte de la donnée `type` de la locale `nom`, ou null si Winlux ne
        // la connaît pas.
        internal static string Texte(string nom, uint type)
        {
            try
            {
                StringBuilder sb = new StringBuilder(128);
                return GetLocaleInfoEx(nom, type, sb, sb.Capacity) > 0 ? sb.ToString() : null;
            }
            catch (Exception) { return null; }
        }

        internal static int Nombre(string nom, uint type, int defaut)
        {
            string t = Texte(nom, type);
            int n;
            return t != null && int.TryParse(t, NumberStyles.Integer, CultureInfo.InvariantCulture, out n) ? n : defaut;
        }

        internal static bool Connue(string nom) { return nom.Length > 0 && Texte(nom, 0x5C) != null; }

        internal static string NomCanonique(string nom) { return Texte(nom, 0x5C) ?? nom; } // LOCALE_SNAME

        internal static string NomUtilisateur()
        {
            try
            {
                StringBuilder sb = new StringBuilder(85);
                return GetUserDefaultLocaleName(sb, sb.Capacity) > 0 ? sb.ToString() : "";
            }
            catch (Exception) { return ""; }
        }

        internal static string NomInterface()
        {
            try { return NomDeLcid(GetUserDefaultUILanguage()) ?? NomUtilisateur(); }
            catch (Exception) { return NomUtilisateur(); }
        }

        internal static string NomDeLcid(int lcid)
        {
            if (lcid == 0x7F) return "";
            try
            {
                StringBuilder sb = new StringBuilder(85);
                return LCIDToLocaleName((uint)lcid, sb, sb.Capacity, 0) > 0 ? sb.ToString() : null;
            }
            catch (Exception) { return null; }
        }

        internal static int Lcid(string nom)
        {
            if (nom.Length == 0) return 0x7F;
            try { uint l = LocaleNameToLCID(nom, 0); return l == 0 ? 0x1000 : (int)l; }
            catch (Exception) { return 0x1000; }
        }

        // Groupes « 3;0 » ou « 3;2;0 » de LOCALE_SGROUPING en tailles .NET.
        internal static int[] Groupes(string t)
        {
            if (t == null) return new int[] { 3 };
            string[] parts = t.Split(';');
            List<int> l = new List<int>();
            foreach (string p in parts)
            {
                int n;
                if (int.TryParse(p, NumberStyles.Integer, CultureInfo.InvariantCulture, out n)) l.Add(n);
            }
            if (l.Count > 1 && l[l.Count - 1] == 0) l.RemoveAt(l.Count - 1);
            else if (l.Count > 0) l.Add(0);
            return l.Count == 0 ? new int[] { 3 } : l.ToArray();
        }
    }

    public sealed class NumberFormatInfo : IFormatProvider, ICloneable
    {
        private static readonly NumberFormatInfo s_invariante = Lecture(new NumberFormatInfo());
        private bool _lectureSeule;

        public NumberFormatInfo()
        {
            NumberDecimalSeparator = "."; NumberGroupSeparator = ","; NumberDecimalDigits = 2; NumberGroupSizes = new int[] { 3 };
            CurrencyDecimalSeparator = "."; CurrencyGroupSeparator = ","; CurrencyDecimalDigits = 2; CurrencyGroupSizes = new int[] { 3 };
            CurrencySymbol = "¤"; CurrencyPositivePattern = 0; CurrencyNegativePattern = 0;
            PercentDecimalSeparator = "."; PercentGroupSeparator = ","; PercentDecimalDigits = 2; PercentGroupSizes = new int[] { 3 };
            PercentSymbol = "%"; PerMilleSymbol = "‰"; NegativeSign = "-"; PositiveSign = "+";
            NaNSymbol = "NaN"; PositiveInfinitySymbol = "Infinity"; NegativeInfinitySymbol = "-Infinity";
            NumberNegativePattern = 1; NativeDigits = new string[] { "0", "1", "2", "3", "4", "5", "6", "7", "8", "9" };
        }

        private static NumberFormatInfo Lecture(NumberFormatInfo n) { n._lectureSeule = true; return n; }

        // Données de la locale `nom` de Winlux (LOCALE_SDECIMAL, STHOUSAND…).
        internal static NumberFormatInfo DeLocale(string nom)
        {
            NumberFormatInfo n = new NumberFormatInfo();
            if (!DonneesLocale.Connue(nom)) return n;
            string dec = DonneesLocale.Texte(nom, 0x0E), grp = DonneesLocale.Texte(nom, 0x0F);
            if (!string.IsNullOrEmpty(dec)) n.NumberDecimalSeparator = n.PercentDecimalSeparator = dec;
            if (grp != null) n.NumberGroupSeparator = n.PercentGroupSeparator = grp;
            n.NumberGroupSizes = n.PercentGroupSizes = DonneesLocale.Groupes(DonneesLocale.Texte(nom, 0x10));
            n.NumberDecimalDigits = n.PercentDecimalDigits = DonneesLocale.Nombre(nom, 0x11, 2);
            string mdec = DonneesLocale.Texte(nom, 0x16), mgrp = DonneesLocale.Texte(nom, 0x17);
            n.CurrencyDecimalSeparator = string.IsNullOrEmpty(mdec) ? n.NumberDecimalSeparator : mdec;
            n.CurrencyGroupSeparator = mgrp ?? n.NumberGroupSeparator;
            n.CurrencyGroupSizes = DonneesLocale.Groupes(DonneesLocale.Texte(nom, 0x18));
            n.CurrencyDecimalDigits = DonneesLocale.Nombre(nom, 0x19, 2);
            n.CurrencySymbol = DonneesLocale.Texte(nom, 0x14) ?? n.CurrencySymbol;
            n.CurrencyPositivePattern = DonneesLocale.Nombre(nom, 0x1B, 0);
            n.CurrencyNegativePattern = DonneesLocale.Nombre(nom, 0x1C, 0);
            n.NumberNegativePattern = DonneesLocale.Nombre(nom, 0x1010, 1);
            n.PercentPositivePattern = DonneesLocale.Nombre(nom, 0x75, 0);
            n.PercentNegativePattern = DonneesLocale.Nombre(nom, 0x74, 0);
            n.PercentSymbol = DonneesLocale.Texte(nom, 0x76) ?? "%";
            n.PerMilleSymbol = DonneesLocale.Texte(nom, 0x77) ?? n.PerMilleSymbol;
            string neg = DonneesLocale.Texte(nom, 0x51), pos = DonneesLocale.Texte(nom, 0x50);
            if (!string.IsNullOrEmpty(neg)) n.NegativeSign = neg;
            if (!string.IsNullOrEmpty(pos)) n.PositiveSign = pos;
            n.NaNSymbol = DonneesLocale.Texte(nom, 0x69) ?? n.NaNSymbol;
            n.PositiveInfinitySymbol = DonneesLocale.Texte(nom, 0x6A) ?? n.PositiveInfinitySymbol;
            n.NegativeInfinitySymbol = DonneesLocale.Texte(nom, 0x6B) ?? n.NegativeInfinitySymbol;
            return n;
        }

        // Vrai quand les nombres s'écrivent comme dans la culture invariante :
        // le moteur les écrit alors sans retouche.
        internal bool CommeInvariante
        {
            get
            {
                return NumberDecimalSeparator == "." && NumberGroupSeparator == "," && NegativeSign == "-"
                    && CurrencySymbol == "\u00A4" && CurrencyPositivePattern == 0 && CurrencyNegativePattern == 0
                    && PercentSymbol == "%" && PercentPositivePattern == 0 && PercentNegativePattern == 0
                    && NaNSymbol == "NaN" && PositiveInfinitySymbol == "Infinity" && NegativeInfinitySymbol == "-Infinity";
            }
        }

        public static NumberFormatInfo InvariantInfo { get { return s_invariante; } }
        public static NumberFormatInfo CurrentInfo { get { return CultureInfo.CurrentCulture.NumberFormat; } }

        public static NumberFormatInfo GetInstance(IFormatProvider formatProvider)
        {
            if (formatProvider == null) return CurrentInfo;
            NumberFormatInfo n = formatProvider as NumberFormatInfo;
            if (n != null) return n;
            n = formatProvider.GetFormat(typeof(NumberFormatInfo)) as NumberFormatInfo;
            return n ?? CurrentInfo;
        }

        public static NumberFormatInfo ReadOnly(NumberFormatInfo nfi)
        {
            if (nfi == null) throw new ArgumentNullException("nfi");
            if (nfi._lectureSeule) return nfi;
            return Lecture((NumberFormatInfo)nfi.Clone());
        }

        public bool IsReadOnly { get { return _lectureSeule; } }
        public string NumberDecimalSeparator { get; set; }
        public string NumberGroupSeparator { get; set; }
        public int NumberDecimalDigits { get; set; }
        public int[] NumberGroupSizes { get; set; }
        public int NumberNegativePattern { get; set; }
        public string CurrencyDecimalSeparator { get; set; }
        public string CurrencyGroupSeparator { get; set; }
        public int CurrencyDecimalDigits { get; set; }
        public int[] CurrencyGroupSizes { get; set; }
        public string CurrencySymbol { get; set; }
        public int CurrencyPositivePattern { get; set; }
        public int CurrencyNegativePattern { get; set; }
        public string PercentDecimalSeparator { get; set; }
        public string PercentGroupSeparator { get; set; }
        public int PercentDecimalDigits { get; set; }
        public int[] PercentGroupSizes { get; set; }
        public int PercentPositivePattern { get; set; }
        public int PercentNegativePattern { get; set; }
        public string PercentSymbol { get; set; }
        public string PerMilleSymbol { get; set; }
        public string NegativeSign { get; set; }
        public string PositiveSign { get; set; }
        public string NaNSymbol { get; set; }
        public string PositiveInfinitySymbol { get; set; }
        public string NegativeInfinitySymbol { get; set; }
        public string[] NativeDigits { get; set; }
        public DigitShapes DigitSubstitution { get; set; }

        public object GetFormat(Type formatType) { return formatType == typeof(NumberFormatInfo) ? this : null; }

        public object Clone()
        {
            NumberFormatInfo n = (NumberFormatInfo)MemberwiseClone();
            n._lectureSeule = false;
            return n;
        }
    }

    public enum DigitShapes { Context = 0, None = 1, NativeNational = 2 }

    public sealed class DateTimeFormatInfo : IFormatProvider, ICloneable
    {
        private static readonly DateTimeFormatInfo s_invariante = Lecture(new DateTimeFormatInfo());
        private bool _lectureSeule;

        public DateTimeFormatInfo()
        {
            AMDesignator = "AM"; PMDesignator = "PM"; DateSeparator = "/"; TimeSeparator = ":";
            ShortDatePattern = "MM/dd/yyyy"; LongDatePattern = "dddd, dd MMMM yyyy";
            ShortTimePattern = "HH:mm"; LongTimePattern = "HH:mm:ss";
            FullDateTimePattern = "dddd, dd MMMM yyyy HH:mm:ss"; MonthDayPattern = "MMMM dd"; YearMonthPattern = "yyyy MMMM";
            FirstDayOfWeek = DayOfWeek.Sunday; CalendarWeekRule = CalendarWeekRule.FirstDay;
            DayNames = new string[] { "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday" };
            AbbreviatedDayNames = new string[] { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" };
            ShortestDayNames = new string[] { "Su", "Mo", "Tu", "We", "Th", "Fr", "Sa" };
            MonthNames = new string[] { "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December", "" };
            AbbreviatedMonthNames = new string[] { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "" };
            MonthGenitiveNames = MonthNames; AbbreviatedMonthGenitiveNames = AbbreviatedMonthNames;
            Calendar = new GregorianCalendar();
        }

        private static DateTimeFormatInfo Lecture(DateTimeFormatInfo d) { d._lectureSeule = true; return d; }

        // Données de la locale `nom` de Winlux : motifs (LOCALE_SSHORTDATE,
        // SLONGDATE, STIMEFORMAT, SSHORTTIME, SYEARMONTH, SMONTHDAY), noms
        // des jours et des mois, AM/PM et premier jour de la semaine.
        internal static DateTimeFormatInfo DeLocale(string nom)
        {
            DateTimeFormatInfo d = new DateTimeFormatInfo();
            if (!DonneesLocale.Connue(nom)) return d;
            d.ShortDatePattern = DonneesLocale.Texte(nom, 0x1F) ?? d.ShortDatePattern;
            d.LongDatePattern = DonneesLocale.Texte(nom, 0x20) ?? d.LongDatePattern;
            d.LongTimePattern = DonneesLocale.Texte(nom, 0x1003) ?? d.LongTimePattern;
            d.ShortTimePattern = DonneesLocale.Texte(nom, 0x79) ?? d.ShortTimePattern;
            d.YearMonthPattern = DonneesLocale.Texte(nom, 0x1006) ?? d.YearMonthPattern;
            d.MonthDayPattern = DonneesLocale.Texte(nom, 0x78) ?? d.MonthDayPattern;
            d.FullDateTimePattern = d.LongDatePattern + " " + d.LongTimePattern;
            d.DateSeparator = DonneesLocale.Texte(nom, 0x1D) ?? d.DateSeparator;
            d.TimeSeparator = DonneesLocale.Texte(nom, 0x1E) ?? d.TimeSeparator;
            string am = DonneesLocale.Texte(nom, 0x28), pm = DonneesLocale.Texte(nom, 0x29);
            d.AMDesignator = am ?? d.AMDesignator;
            d.PMDesignator = pm ?? d.PMDesignator;
            // LOCALE_SDAYNAME1..7 et SABBREVDAYNAME1..7 commencent au lundi ;
            // .NET range les jours à partir du dimanche.
            string[] jours = new string[7], abr = new string[7], courts = new string[7];
            for (int i = 0; i < 7; i++)
            {
                int w = (i + 6) % 7;
                jours[i] = DonneesLocale.Texte(nom, (uint)(0x2A + w)) ?? d.DayNames[i];
                abr[i] = DonneesLocale.Texte(nom, (uint)(0x31 + w)) ?? d.AbbreviatedDayNames[i];
                courts[i] = DonneesLocale.Texte(nom, (uint)(0x60 + w)) ?? d.ShortestDayNames[i];
            }
            d.DayNames = jours; d.AbbreviatedDayNames = abr; d.ShortestDayNames = courts;
            string[] mois = new string[13], mabr = new string[13];
            for (int i = 0; i < 12; i++)
            {
                mois[i] = DonneesLocale.Texte(nom, (uint)(0x38 + i)) ?? d.MonthNames[i];
                mabr[i] = DonneesLocale.Texte(nom, (uint)(0x44 + i)) ?? d.AbbreviatedMonthNames[i];
            }
            mois[12] = ""; mabr[12] = "";
            d.MonthNames = mois; d.AbbreviatedMonthNames = mabr;
            d.MonthGenitiveNames = mois; d.AbbreviatedMonthGenitiveNames = mabr;
            // LOCALE_IFIRSTDAYOFWEEK : 0 = lundi … 6 = dimanche.
            d.FirstDayOfWeek = (DayOfWeek)((DonneesLocale.Nombre(nom, 0x100C, 6) + 1) % 7);
            int semaine = DonneesLocale.Nombre(nom, 0x100D, 0);
            d.CalendarWeekRule = semaine == 2 ? CalendarWeekRule.FirstFourDayWeek : semaine == 1 ? CalendarWeekRule.FirstFullWeek : CalendarWeekRule.FirstDay;
            return d;
        }

        public static DateTimeFormatInfo InvariantInfo { get { return s_invariante; } }
        public static DateTimeFormatInfo CurrentInfo { get { return CultureInfo.CurrentCulture.DateTimeFormat; } }

        public static DateTimeFormatInfo GetInstance(IFormatProvider provider)
        {
            if (provider == null) return CurrentInfo;
            DateTimeFormatInfo d = provider as DateTimeFormatInfo;
            if (d != null) return d;
            d = provider.GetFormat(typeof(DateTimeFormatInfo)) as DateTimeFormatInfo;
            return d ?? CurrentInfo;
        }

        public static DateTimeFormatInfo ReadOnly(DateTimeFormatInfo dtfi)
        {
            if (dtfi == null) throw new ArgumentNullException("dtfi");
            return dtfi._lectureSeule ? dtfi : Lecture((DateTimeFormatInfo)dtfi.Clone());
        }

        public bool IsReadOnly { get { return _lectureSeule; } }
        public string AMDesignator { get; set; }
        public string PMDesignator { get; set; }
        public string DateSeparator { get; set; }
        public string TimeSeparator { get; set; }
        public string ShortDatePattern { get; set; }
        public string LongDatePattern { get; set; }
        public string ShortTimePattern { get; set; }
        public string LongTimePattern { get; set; }
        public string FullDateTimePattern { get; set; }
        public string MonthDayPattern { get; set; }
        public string YearMonthPattern { get; set; }
        public string RFC1123Pattern { get { return "ddd, dd MMM yyyy HH':'mm':'ss 'GMT'"; } }
        public string SortableDateTimePattern { get { return "yyyy'-'MM'-'dd'T'HH':'mm':'ss"; } }
        public string UniversalSortableDateTimePattern { get { return "yyyy'-'MM'-'dd HH':'mm':'ss'Z'"; } }
        public DayOfWeek FirstDayOfWeek { get; set; }
        public CalendarWeekRule CalendarWeekRule { get; set; }
        public string[] DayNames { get; set; }
        public string[] AbbreviatedDayNames { get; set; }
        public string[] ShortestDayNames { get; set; }
        public string[] MonthNames { get; set; }
        public string[] AbbreviatedMonthNames { get; set; }
        public string[] MonthGenitiveNames { get; set; }
        public string[] AbbreviatedMonthGenitiveNames { get; set; }
        public Calendar Calendar { get; set; }
        public string NativeCalendarName { get { return "Gregorian Calendar"; } }

        public string GetDayName(DayOfWeek dayofweek) { return DayNames[(int)dayofweek]; }
        public string GetAbbreviatedDayName(DayOfWeek dayofweek) { return AbbreviatedDayNames[(int)dayofweek]; }
        public string GetShortestDayName(DayOfWeek dayOfWeek) { return ShortestDayNames[(int)dayOfWeek]; }
        public string GetMonthName(int month) { return MonthNames[month - 1]; }
        public string GetAbbreviatedMonthName(int month) { return AbbreviatedMonthNames[month - 1]; }
        public string GetEraName(int era) { return "A.D."; }
        public string GetAbbreviatedEraName(int era) { return "AD"; }
        public int GetEra(string eraName) { return eraName == "A.D." || eraName == "AD" ? 1 : -1; }

        public string[] GetAllDateTimePatterns()
        {
            return new string[] { ShortDatePattern, LongDatePattern, FullDateTimePattern, MonthDayPattern, YearMonthPattern, ShortTimePattern, LongTimePattern };
        }

        public string[] GetAllDateTimePatterns(char format)
        {
            switch (format)
            {
                case 'd': return new string[] { ShortDatePattern };
                case 'D': return new string[] { LongDatePattern };
                case 't': return new string[] { ShortTimePattern };
                case 'T': return new string[] { LongTimePattern };
                case 'f': return new string[] { LongDatePattern + " " + ShortTimePattern };
                case 'F': return new string[] { FullDateTimePattern };
                case 'g': return new string[] { ShortDatePattern + " " + ShortTimePattern };
                case 'G': return new string[] { ShortDatePattern + " " + LongTimePattern };
                case 'm': case 'M': return new string[] { MonthDayPattern };
                case 'y': case 'Y': return new string[] { YearMonthPattern };
                case 'r': case 'R': return new string[] { RFC1123Pattern };
                case 's': return new string[] { SortableDateTimePattern };
                case 'u': return new string[] { UniversalSortableDateTimePattern };
            }
            throw new ArgumentException("Format specifier was invalid.", "format");
        }

        public object GetFormat(Type formatType) { return formatType == typeof(DateTimeFormatInfo) ? this : null; }

        public object Clone()
        {
            DateTimeFormatInfo d = (DateTimeFormatInfo)MemberwiseClone();
            d._lectureSeule = false;
            return d;
        }
    }

    public abstract class Calendar : ICloneable
    {
        public const int CurrentEra = 0;
        private int _anDeuxChiffres = 2029;

        protected Calendar() { }

        public virtual int TwoDigitYearMax { get { return _anDeuxChiffres; } set { _anDeuxChiffres = value; } }
        public abstract int[] Eras { get; }
        public virtual DateTime MinSupportedDateTime { get { return DateTime.MinValue; } }
        public virtual DateTime MaxSupportedDateTime { get { return DateTime.MaxValue; } }
        public virtual CalendarAlgorithmType AlgorithmType { get { return CalendarAlgorithmType.Unknown; } }
        public bool IsReadOnly { get { return false; } }

        public virtual DateTime AddDays(DateTime time, int days) { return time.AddDays(days); }
        public virtual DateTime AddHours(DateTime time, int hours) { return time.AddHours(hours); }
        public virtual DateTime AddMinutes(DateTime time, int minutes) { return time.AddMinutes(minutes); }
        public virtual DateTime AddSeconds(DateTime time, int seconds) { return time.AddSeconds(seconds); }
        public virtual DateTime AddMilliseconds(DateTime time, double milliseconds) { return time.AddMilliseconds(milliseconds); }
        public virtual DateTime AddWeeks(DateTime time, int weeks) { return AddDays(time, weeks * 7); }
        public abstract DateTime AddMonths(DateTime time, int months);
        public abstract DateTime AddYears(DateTime time, int years);
        public abstract int GetDayOfMonth(DateTime time);
        public abstract DayOfWeek GetDayOfWeek(DateTime time);
        public abstract int GetDayOfYear(DateTime time);
        public int GetDaysInMonth(int year, int month) { return GetDaysInMonth(year, month, CurrentEra); }
        public abstract int GetDaysInMonth(int year, int month, int era);
        public int GetDaysInYear(int year) { return GetDaysInYear(year, CurrentEra); }
        public abstract int GetDaysInYear(int year, int era);
        public abstract int GetEra(DateTime time);
        public virtual int GetHour(DateTime time) { return time.Hour; }
        public virtual int GetMinute(DateTime time) { return time.Minute; }
        public virtual int GetSecond(DateTime time) { return time.Second; }
        public virtual double GetMilliseconds(DateTime time) { return time.Millisecond; }
        public abstract int GetMonth(DateTime time);
        public int GetMonthsInYear(int year) { return GetMonthsInYear(year, CurrentEra); }
        public abstract int GetMonthsInYear(int year, int era);
        public abstract int GetYear(DateTime time);
        public bool IsLeapYear(int year) { return IsLeapYear(year, CurrentEra); }
        public abstract bool IsLeapYear(int year, int era);
        public bool IsLeapDay(int year, int month, int day) { return IsLeapDay(year, month, day, CurrentEra); }
        public abstract bool IsLeapDay(int year, int month, int day, int era);
        public bool IsLeapMonth(int year, int month) { return IsLeapMonth(year, month, CurrentEra); }
        public abstract bool IsLeapMonth(int year, int month, int era);
        public DateTime ToDateTime(int year, int month, int day, int hour, int minute, int second, int millisecond) { return ToDateTime(year, month, day, hour, minute, second, millisecond, CurrentEra); }
        public abstract DateTime ToDateTime(int year, int month, int day, int hour, int minute, int second, int millisecond, int era);

        public virtual int GetWeekOfYear(DateTime time, CalendarWeekRule rule, DayOfWeek firstDayOfWeek)
        {
            int jour = GetDayOfYear(time) - 1;
            int premier = ((int)GetDayOfWeek(time) - jour % 7 + 14) % 7; // jour de la semaine du 1er janvier
            int decalage = (premier - (int)firstDayOfWeek + 7) % 7;
            switch (rule)
            {
                case CalendarWeekRule.FirstDay: return (jour + decalage) / 7 + 1;
                case CalendarWeekRule.FirstFullWeek:
                case CalendarWeekRule.FirstFourDayWeek:
                    {
                        int seuil = rule == CalendarWeekRule.FirstFullWeek ? 7 : 4;
                        int debut = decalage == 0 ? 0 : 7 - decalage; // premier jour de la première semaine
                        if (7 - decalage < seuil && decalage != 0) { }
                        else debut = -decalage;
                        if (jour < debut) return GetWeekOfYear(time.AddDays(-(jour + 1)), rule, firstDayOfWeek);
                        return (jour - debut) / 7 + 1;
                    }
            }
            throw new ArgumentOutOfRangeException("rule");
        }

        public virtual int ToFourDigitYear(int year)
        {
            if (year < 0) throw new ArgumentOutOfRangeException("year");
            if (year >= 100) return year;
            int siecle = TwoDigitYearMax / 100;
            int r = siecle * 100 + year;
            return r > TwoDigitYearMax ? r - 100 : r;
        }

        public virtual object Clone() { return MemberwiseClone(); }
    }

    public class GregorianCalendar : Calendar
    {
        public const int ADEra = 1;
        private static readonly int[] s_jours = { 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 };

        public GregorianCalendar() : this(GregorianCalendarTypes.Localized) { }
        public GregorianCalendar(GregorianCalendarTypes type) { CalendarType = type; }

        public virtual GregorianCalendarTypes CalendarType { get; set; }
        public override int[] Eras { get { return new int[] { ADEra }; } }
        public override CalendarAlgorithmType AlgorithmType { get { return CalendarAlgorithmType.SolarCalendar; } }

        public override DateTime AddMonths(DateTime time, int months) { return time.AddMonths(months); }
        public override DateTime AddYears(DateTime time, int years) { return time.AddYears(years); }
        public override int GetDayOfMonth(DateTime time) { return time.Day; }
        public override DayOfWeek GetDayOfWeek(DateTime time) { return time.DayOfWeek; }
        public override int GetDayOfYear(DateTime time) { return time.DayOfYear; }
        public override int GetDaysInMonth(int year, int month, int era) { return month == 2 && IsLeapYear(year, era) ? 29 : s_jours[month - 1]; }
        public override int GetDaysInYear(int year, int era) { return IsLeapYear(year, era) ? 366 : 365; }
        public override int GetEra(DateTime time) { return ADEra; }
        public override int GetMonth(DateTime time) { return time.Month; }
        public override int GetMonthsInYear(int year, int era) { return 12; }
        public override int GetYear(DateTime time) { return time.Year; }
        public override bool IsLeapYear(int year, int era) { return year % 4 == 0 && (year % 100 != 0 || year % 400 == 0); }
        public override bool IsLeapDay(int year, int month, int day, int era) { return month == 2 && day == 29 && IsLeapYear(year, era); }
        public override bool IsLeapMonth(int year, int month, int era) { return false; }
        public override DateTime ToDateTime(int year, int month, int day, int hour, int minute, int second, int millisecond, int era) { return new DateTime(year, month, day, hour, minute, second, millisecond); }
    }

    public class CompareInfo
    {
        private readonly string _nom;
        internal CompareInfo(string nom) { _nom = nom; }

        public static CompareInfo GetCompareInfo(string name) { return new CompareInfo(name ?? ""); }
        public static CompareInfo GetCompareInfo(int culture) { return new CompareInfo(""); }

        public virtual string Name { get { return _nom; } }
        public int LCID { get { return 0x7F; } }

        private static StringComparison Mode(CompareOptions options)
        {
            if ((options & CompareOptions.Ordinal) != 0) return StringComparison.Ordinal;
            if ((options & (CompareOptions.OrdinalIgnoreCase | CompareOptions.IgnoreCase)) != 0) return StringComparison.OrdinalIgnoreCase;
            return StringComparison.InvariantCulture;
        }

        public virtual int Compare(string string1, string string2) { return Compare(string1, string2, CompareOptions.None); }

        public virtual int Compare(string string1, string string2, CompareOptions options)
        {
            int r = string.Compare(string1, string2, Mode(options));
            return r < 0 ? -1 : r > 0 ? 1 : 0;
        }

        public virtual int Compare(string string1, int offset1, int length1, string string2, int offset2, int length2, CompareOptions options)
        {
            return Compare(string1.Substring(offset1, length1), string2.Substring(offset2, length2), options);
        }

        public virtual int Compare(string string1, int offset1, string string2, int offset2, CompareOptions options)
        {
            return Compare(string1.Substring(offset1), string2.Substring(offset2), options);
        }

        public virtual int IndexOf(string source, string value) { return IndexOf(source, value, CompareOptions.None); }
        public virtual int IndexOf(string source, string value, CompareOptions options) { return source.IndexOf(value, Mode(options)); }
        public virtual int IndexOf(string source, string value, int startIndex, CompareOptions options) { return source.IndexOf(value, startIndex, Mode(options)); }
        public virtual int IndexOf(string source, string value, int startIndex, int count, CompareOptions options) { return source.IndexOf(value, startIndex, count, Mode(options)); }
        public virtual int IndexOf(string source, char value) { return source.IndexOf(value); }
        public virtual int IndexOf(string source, char value, CompareOptions options) { return IndexOf(source, value.ToString(), options); }
        public virtual int LastIndexOf(string source, string value) { return source.LastIndexOf(value, StringComparison.InvariantCulture); }
        public virtual int LastIndexOf(string source, string value, CompareOptions options) { return source.LastIndexOf(value, Mode(options)); }
        public virtual bool IsPrefix(string source, string prefix) { return source.StartsWith(prefix, StringComparison.InvariantCulture); }
        public virtual bool IsPrefix(string source, string prefix, CompareOptions options) { return source.StartsWith(prefix, Mode(options)); }
        public virtual bool IsSuffix(string source, string suffix) { return source.EndsWith(suffix, StringComparison.InvariantCulture); }
        public virtual bool IsSuffix(string source, string suffix, CompareOptions options) { return source.EndsWith(suffix, Mode(options)); }
        public virtual int GetHashCode(string source, CompareOptions options)
        {
            return Mode(options) == StringComparison.OrdinalIgnoreCase ? source.ToUpperInvariant().GetHashCode() : source.GetHashCode();
        }

        public override string ToString() { return "CompareInfo - " + _nom; }
    }

    public partial class CultureInfo
    {
        private NumberFormatInfo _nombres;
        private DateTimeFormatInfo _dates;
        private CompareInfo _comparaison;

        private object Format(Type formatType)
        {
            if (formatType == typeof(NumberFormatInfo)) return NumberFormat;
            if (formatType == typeof(DateTimeFormatInfo)) return DateTimeFormat;
            return null;
        }

        public virtual NumberFormatInfo NumberFormat
        {
            get
            {
                if (_nombres == null) _nombres = Name.Length == 0 ? NumberFormatInfo.InvariantInfo : NumberFormatInfo.DeLocale(Name);
                return _nombres;
            }
            set { if (value == null) throw new ArgumentNullException("value"); _nombres = value; }
        }

        public virtual DateTimeFormatInfo DateTimeFormat
        {
            get
            {
                if (_dates == null) _dates = Name.Length == 0 ? DateTimeFormatInfo.InvariantInfo : DateTimeFormatInfo.DeLocale(Name);
                return _dates;
            }
            set { if (value == null) throw new ArgumentNullException("value"); _dates = value; }
        }

        public virtual CompareInfo CompareInfo { get { return _comparaison ?? (_comparaison = new CompareInfo(Name)); } }
        public virtual Calendar Calendar { get { return DateTimeFormat.Calendar; } }
        public virtual Calendar[] OptionalCalendars { get { return new Calendar[] { Calendar }; } }
        public virtual bool IsNeutralCulture { get { return Name.Length > 0 && Name.IndexOf('-') < 0; } }
        public bool IsReadOnly { get { return false; } }
        public bool UseUserOverride { get { return true; } }
        public virtual int LCID { get { return DonneesLocale.Lcid(Name); } }
        public virtual string DisplayName { get { return Name.Length == 0 ? EnglishName : DonneesLocale.Texte(Name, 0x02) ?? EnglishName; } }
        public virtual string NativeName { get { return Name.Length == 0 ? EnglishName : DonneesLocale.Texte(Name, IsNeutralCulture ? 0x04u : 0x73u) ?? EnglishName; } }
        public virtual string EnglishName
        {
            get
            {
                if (Name.Length == 0) return "Invariant Language (Invariant Country)";
                return DonneesLocale.Texte(Name, IsNeutralCulture ? 0x1001u : 0x72u) ?? Name;
            }
        }
        public virtual string ThreeLetterISOLanguageName { get { return Name.Length == 0 ? "ivl" : DonneesLocale.Texte(Name, 0x67) ?? TwoLetterISOLanguageName; } }
        public virtual string ThreeLetterWindowsLanguageName { get { return Name.Length == 0 ? "IVL" : DonneesLocale.Texte(Name, 0x03) ?? TwoLetterISOLanguageName.ToUpperInvariant(); } }
        public virtual string IetfLanguageTag { get { return Name; } }
        public CultureTypes CultureTypes { get { return IsNeutralCulture ? CultureTypes.NeutralCultures : CultureTypes.SpecificCultures; } }
        public virtual TextInfo TextInfo { get { return new TextInfo(Name); } }

        public virtual CultureInfo Parent
        {
            get
            {
                if (Name.Length == 0) return InvariantCulture;
                int i = Name.IndexOf('-');
                return i < 0 ? InvariantCulture : new CultureInfo(Name.Substring(0, i));
            }
        }

        public static CultureInfo InstalledUICulture { get { return CurrentUICulture; } }

        public static CultureInfo CreateSpecificCulture(string name)
        {
            if (name == null) throw new ArgumentNullException("name");
            if (name.Length > 0 && name.IndexOf('-') < 0)
            {
                switch (name.ToLowerInvariant())
                {
                    case "en": return new CultureInfo("en-US");
                    case "fr": return new CultureInfo("fr-FR");
                    case "de": return new CultureInfo("de-DE");
                    case "es": return new CultureInfo("es-ES");
                    case "it": return new CultureInfo("it-IT");
                }
            }
            return new CultureInfo(name);
        }

        public static CultureInfo GetCultureInfo(string name) { return new CultureInfo(name); }
        public static CultureInfo GetCultureInfo(int culture) { return new CultureInfo(culture); }
        public static CultureInfo ReadOnly(CultureInfo ci) { return ci; }

        public static CultureInfo[] GetCultures(CultureTypes types)
        {
            List<CultureInfo> l = new List<CultureInfo>();
            string[] noms = { "", "en", "en-US", "en-GB", "fr", "fr-FR", "fr-BE", "fr-CH", "fr-CA", "de", "de-DE", "de-AT", "de-CH", "es", "es-ES", "es-MX", "it", "it-IT", "pt", "pt-PT", "pt-BR" };
            foreach (string n in noms)
            {
                bool neutre = n.Length > 0 && n.IndexOf('-') < 0;
                if (n.Length == 0 ? (types & (CultureTypes.NeutralCultures | CultureTypes.InstalledWin32Cultures)) == 0 : !DonneesLocale.Connue(n)) continue;
                if (n.Length > 0 && neutre && (types & CultureTypes.NeutralCultures) == 0) continue;
                if (n.Length > 0 && !neutre && (types & CultureTypes.SpecificCultures) == 0) continue;
                l.Add(new CultureInfo(n));
            }
            return l.ToArray();
        }

        public virtual object Clone() { return new CultureInfo(Name); }
        public void ClearCachedData() { }

        public override bool Equals(object value)
        {
            CultureInfo c = value as CultureInfo;
            return c != null && c.Name == Name;
        }

        public override int GetHashCode() { return Name.GetHashCode(); }
    }

    public class TextInfo : ICloneable
    {
        private readonly string _nom;
        internal TextInfo(string nom) { _nom = nom; }
        public string CultureName { get { return _nom; } }
        public string ListSeparator { get { return ","; } set { } }
        public bool IsRightToLeft { get { return false; } }
        public int ANSICodePage { get { return 1252; } }
        public int OEMCodePage { get { return 437; } }
        public char ToLower(char c) { return char.ToLowerInvariant(c); }
        public string ToLower(string str) { return str.ToLowerInvariant(); }
        public char ToUpper(char c) { return char.ToUpperInvariant(c); }
        public string ToUpper(string str) { return str.ToUpperInvariant(); }

        public string ToTitleCase(string str)
        {
            if (str == null) throw new ArgumentNullException("str");
            StringBuilder sb = new StringBuilder(str.Length);
            bool debut = true;
            for (int i = 0; i < str.Length; i++)
            {
                char c = str[i];
                if (char.IsLetter(c))
                {
                    sb.Append(debut ? char.ToUpperInvariant(c) : char.ToLowerInvariant(c));
                    debut = false;
                }
                else
                {
                    sb.Append(c);
                    debut = !char.IsDigit(c) && c != '\'';
                }
            }
            return sb.ToString();
        }

        public object Clone() { return new TextInfo(_nom); }
    }
}

namespace System
{
    public partial struct Char
    {
        public static System.Globalization.UnicodeCategory GetUnicodeCategory(char c) { return System.Globalization.CharUnicodeInfo.GetUnicodeCategory(c); }
        public static System.Globalization.UnicodeCategory GetUnicodeCategory(string s, int index) { return System.Globalization.CharUnicodeInfo.GetUnicodeCategory(s, index); }
        public static bool IsSurrogatePair(char highSurrogate, char lowSurrogate) { return IsHighSurrogate(highSurrogate) && IsLowSurrogate(lowSurrogate); }
        public static bool IsSurrogatePair(string s, int index) { return index + 1 < s.Length && IsSurrogatePair(s[index], s[index + 1]); }

        public static bool IsSymbol(char c)
        {
            System.Globalization.UnicodeCategory u = GetUnicodeCategory(c);
            return u == System.Globalization.UnicodeCategory.MathSymbol || u == System.Globalization.UnicodeCategory.CurrencySymbol
                || u == System.Globalization.UnicodeCategory.ModifierSymbol || u == System.Globalization.UnicodeCategory.OtherSymbol;
        }

        public static string ConvertFromUtf32(int utf32)
        {
            if (utf32 < 0 || utf32 > 0x10FFFF || (utf32 >= 0xD800 && utf32 <= 0xDFFF))
                throw new ArgumentOutOfRangeException("utf32", "A valid UTF32 value is between 0x000000 and 0x10ffff, inclusive, and should not include surrogate codepoint values (0x00d800 ~ 0x00dfff).");
            if (utf32 < 0x10000) return new string((char)utf32, 1);
            utf32 -= 0x10000;
            return new string(new char[] { (char)(0xD800 + (utf32 >> 10)), (char)(0xDC00 + (utf32 & 0x3FF)) });
        }

        public static int ConvertToUtf32(char highSurrogate, char lowSurrogate)
        {
            if (!IsHighSurrogate(highSurrogate)) throw new ArgumentOutOfRangeException("highSurrogate", "A valid high surrogate character is between 0xd800 and 0xdbff, inclusive.");
            if (!IsLowSurrogate(lowSurrogate)) throw new ArgumentOutOfRangeException("lowSurrogate", "A valid low surrogate character is between 0xdc00 and 0xdfff, inclusive.");
            return ((highSurrogate - 0xD800) << 10) + (lowSurrogate - 0xDC00) + 0x10000;
        }

        public static int ConvertToUtf32(string s, int index)
        {
            if (s == null) throw new ArgumentNullException("s");
            char c = s[index];
            if (IsHighSurrogate(c) && index + 1 < s.Length && IsLowSurrogate(s[index + 1])) return ConvertToUtf32(c, s[index + 1]);
            if (IsSurrogate(c)) throw new ArgumentException("Found a high surrogate char without a following low surrogate at index: " + index + ".", "s");
            return c;
        }
    }
}
