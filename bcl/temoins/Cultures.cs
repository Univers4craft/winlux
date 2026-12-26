// Témoin de CultureInfo.DefaultThreadCurrentCulture et
// DefaultThreadCurrentUICulture dans la mscorlib Winlux (#2279), et des
// cultures lues dans les locales de Winlux (#849).
// Code de sortie attendu : 200.
// Sinon : le numéro (1 à 20) de la première vérification qui échoue.
// lghub_setup.exe (installeur de Logitech G HUB) écrivait
// CultureInfo::set_DefaultThreadCurrentCulture dès son démarrage.
using System;
using System.Globalization;

namespace Temoins
{
    static class Cultures
    {
        static int Main()
        {
            // 1. Rien d'écrit : null.
            if (CultureInfo.DefaultThreadCurrentCulture != null || CultureInfo.DefaultThreadCurrentUICulture != null) return 1;

            // 2. La valeur écrite se relit et devient la culture courante.
            CultureInfo us = new CultureInfo("en-US");
            CultureInfo fr = new CultureInfo("fr-FR");
            CultureInfo.DefaultThreadCurrentCulture = us;
            CultureInfo.DefaultThreadCurrentUICulture = fr;
            if (!object.ReferenceEquals(CultureInfo.DefaultThreadCurrentCulture, us) || !object.ReferenceEquals(CultureInfo.DefaultThreadCurrentUICulture, fr)) return 2;
            if (CultureInfo.CurrentCulture.Name != "en-US" || CultureInfo.CurrentUICulture.Name != "fr-FR") return 2;

            // 3. null rétablit le comportement d'avant.
            CultureInfo.DefaultThreadCurrentCulture = null;
            CultureInfo.DefaultThreadCurrentUICulture = null;
            if (CultureInfo.DefaultThreadCurrentCulture != null || CultureInfo.DefaultThreadCurrentUICulture != null) return 3;
            // La culture de la session revient (jamais l'invariante : Winlux
            // a toujours une locale).
            if (CultureInfo.CurrentCulture.Name.Length == 0 || CultureInfo.CurrentUICulture.Name.Length == 0) return 3;

            // 4. Données de fr-FR lues dans la locale de Winlux.
            DateTimeFormatInfo dfr = fr.DateTimeFormat;
            NumberFormatInfo nfr = fr.NumberFormat;
            if (dfr.ShortDatePattern != "dd/MM/yyyy" || dfr.LongTimePattern != "HH:mm:ss") return 4;
            if (dfr.GetMonthName(12) != "décembre" || dfr.GetDayName(DayOfWeek.Monday) != "lundi") return 5;
            if (dfr.FirstDayOfWeek != DayOfWeek.Monday) return 6;
            if (nfr.NumberDecimalSeparator != "," || nfr.CurrencySymbol != "€") return 7;
            if (fr.LCID != 0x040C || us.LCID != 0x0409 || CultureInfo.InvariantCulture.LCID != 0x7F) return 8;
            if (new CultureInfo(0x040C).Name != "fr-FR" || new CultureInfo("fr_fr").Name != "fr-FR") return 9;

            // 5. Dates écrites selon la culture.
            DateTime d = new DateTime(2026, 12, 21, 14, 5, 9);
            if (d.ToString(fr) != "21/12/2026 14:05:09") return 10;
            if (d.ToString("D", fr) != "lundi 21 décembre 2026") return 11;
            if (d.ToString(us) != "12/21/2026 2:05:09 PM") return 12;
            if (d.ToString(CultureInfo.InvariantCulture) != "12/21/2026 14:05:09") return 13;
            if (d.ToString("s", fr) != "2026-12-21T14:05:09") return 14;
            if (d.ToString("dd/MM/yyyy", new CultureInfo("de-DE")) != "21.12.2026") return 15;

            // 6. Nombres écrits selon la culture.
            if ((1234.5).ToString("N2", fr) != "1\u202F234,50" || (1234.5).ToString(fr) != "1234,5") return 16;
            if ((-1234.5).ToString("C", fr) != "-1\u202F234,50 €" || (1234.5).ToString("C", us) != "$1,234.50") return 17;
            if ((1.5).ToString(CultureInfo.InvariantCulture) != "1.5" || (1.5m).ToString(fr) != "1,5") return 18;

            // 7. Lecture selon la culture.
            if (double.Parse("1 234,5", fr) != 1234.5 || double.Parse("1.5", CultureInfo.InvariantCulture) != 1.5) return 19;
            if (DateTime.Parse("21/12/2026 14:05", fr) != new DateTime(2026, 12, 21, 14, 5, 0)
                || DateTime.Parse("12/21/2026 2:05 PM", us) != new DateTime(2026, 12, 21, 14, 5, 0)) return 20;
            return 200;
        }
    }
}
