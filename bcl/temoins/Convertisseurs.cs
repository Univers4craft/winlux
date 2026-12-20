// Témoin des convertisseurs de types, de System.Globalization et de
// MemberwiseClone (#733, #744).
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.ComponentModel;
using System.Globalization;
using System.Windows.Forms;

class Fiche
{
    public int Valeur;
    public string Nom;
    public Fiche Copie() { return (Fiche)MemberwiseClone(); }
}

enum Couleur { Rouge = 1, Vert = 2 }

static class Program
{
    static int Main()
    {
        // 1-3 : touches.
        KeysConverter kc = new KeysConverter();
        if (kc.ConvertToString(Keys.Control | Keys.Shift | Keys.A) != "Ctrl+Shift+A") return 1;
        if ((Keys)kc.ConvertFromString("Ctrl+D5") != (Keys.Control | Keys.D5)) return 2;
        if (!(TypeDescriptor.GetConverter(typeof(Keys)) is KeysConverter)) return 3;

        // 4-6 : conversions.
        if (Convert.ToInt32(Couleur.Vert) != 2 || Convert.ToInt64(Keys.Delete) != 46) return 4;
        if ((int)Convert.ChangeType("17", typeof(int), CultureInfo.InvariantCulture) != 17) return 5;
        if ((Couleur)TypeDescriptor.GetConverter(typeof(Couleur)).ConvertFromString("vert") != Couleur.Vert) return 6;

        // 7-10 : globalisation.
        if (NumberFormatInfo.InvariantInfo.NumberDecimalSeparator != "." || NumberFormatInfo.CurrentInfo == null) return 7;
        if (CultureInfo.InvariantCulture.DateTimeFormat.GetMonthName(3) != "March") return 8;
        if (CultureInfo.CreateSpecificCulture("fr").Name != "fr-FR" || new CultureInfo("fr-FR").Parent.Name != "fr") return 9;
        if (new GregorianCalendar().GetDaysInMonth(2024, 2) != 29 || CultureInfo.InvariantCulture.Calendar.ToFourDigitYear(24) != 2024) return 10;
        if (CultureInfo.InvariantCulture.CompareInfo.Compare("abc", "ABD", CompareOptions.IgnoreCase) != -1) return 11;

        // 12-13 : caractères.
        if (char.GetUnicodeCategory('A') != UnicodeCategory.UppercaseLetter || char.GetUnicodeCategory('7') != UnicodeCategory.DecimalDigitNumber) return 12;
        if (char.ConvertToUtf32(char.ConvertFromUtf32(0x1F600), 0) != 0x1F600 || !char.IsSymbol('+')) return 13;

        // 14 : MemberwiseClone copie l'objet (#744).
        Fiche a = new Fiche();
        a.Valeur = 1; a.Nom = "a";
        Fiche b = a.Copie();
        b.Valeur = 2;
        if (object.ReferenceEquals(a, b) || a.Valeur != 1 || b.Nom != "a") return 14;
        return 200;
    }
}
