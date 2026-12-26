// System.Drawing.Color, KnownColor, SystemColors et ColorTranslator de la
// mscorlib Winlux (#733, Windows Forms, lot 2). Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Color Struct », « KnownColor Enum », « SystemColors Class »,
// « ColorTranslator Class ») et celle de l'API Win32 (GetSysColor,
// COLORREF) ; les valeurs des couleurs nommées sont celles, publiques, de la
// norme CSS Color. Aucun code de Microsoft, de Mono ou de Wine. Les couleurs
// système viennent de notre user32 (GetSysColor), donc du thème Winlux.
using System;
using System.Globalization;
using System.Runtime.InteropServices;

namespace System.Drawing
{
    public enum KnownColor
    {
        ActiveBorder = 1, ActiveCaption = 2, ActiveCaptionText = 3, AppWorkspace = 4, Control = 5, ControlDark
        = 6, ControlDarkDark = 7, ControlLight = 8, ControlLightLight = 9, ControlText = 10, Desktop = 11,
        GrayText = 12, Highlight = 13, HighlightText = 14, HotTrack = 15, InactiveBorder = 16, InactiveCaption
        = 17, InactiveCaptionText = 18, Info = 19, InfoText = 20, Menu = 21, MenuText = 22, ScrollBar = 23,
        Window = 24, WindowFrame = 25, WindowText = 26, Transparent = 27, AliceBlue = 28, AntiqueWhite = 29,
        Aqua = 30, Aquamarine = 31, Azure = 32, Beige = 33, Bisque = 34, Black = 35, BlanchedAlmond = 36, Blue
        = 37, BlueViolet = 38, Brown = 39, BurlyWood = 40, CadetBlue = 41, Chartreuse = 42, Chocolate = 43,
        Coral = 44, CornflowerBlue = 45, Cornsilk = 46, Crimson = 47, Cyan = 48, DarkBlue = 49, DarkCyan = 50,
        DarkGoldenrod = 51, DarkGray = 52, DarkGreen = 53, DarkKhaki = 54, DarkMagenta = 55, DarkOliveGreen =
        56, DarkOrange = 57, DarkOrchid = 58, DarkRed = 59, DarkSalmon = 60, DarkSeaGreen = 61, DarkSlateBlue
        = 62, DarkSlateGray = 63, DarkTurquoise = 64, DarkViolet = 65, DeepPink = 66, DeepSkyBlue = 67,
        DimGray = 68, DodgerBlue = 69, Firebrick = 70, FloralWhite = 71, ForestGreen = 72, Fuchsia = 73,
        Gainsboro = 74, GhostWhite = 75, Gold = 76, Goldenrod = 77, Gray = 78, Green = 79, GreenYellow = 80,
        Honeydew = 81, HotPink = 82, IndianRed = 83, Indigo = 84, Ivory = 85, Khaki = 86, Lavender = 87,
        LavenderBlush = 88, LawnGreen = 89, LemonChiffon = 90, LightBlue = 91, LightCoral = 92, LightCyan =
        93, LightGoldenrodYellow = 94, LightGray = 95, LightGreen = 96, LightPink = 97, LightSalmon = 98,
        LightSeaGreen = 99, LightSkyBlue = 100, LightSlateGray = 101, LightSteelBlue = 102, LightYellow = 103,
        Lime = 104, LimeGreen = 105, Linen = 106, Magenta = 107, Maroon = 108, MediumAquamarine = 109,
        MediumBlue = 110, MediumOrchid = 111, MediumPurple = 112, MediumSeaGreen = 113, MediumSlateBlue = 114,
        MediumSpringGreen = 115, MediumTurquoise = 116, MediumVioletRed = 117, MidnightBlue = 118, MintCream =
        119, MistyRose = 120, Moccasin = 121, NavajoWhite = 122, Navy = 123, OldLace = 124, Olive = 125,
        OliveDrab = 126, Orange = 127, OrangeRed = 128, Orchid = 129, PaleGoldenrod = 130, PaleGreen = 131,
        PaleTurquoise = 132, PaleVioletRed = 133, PapayaWhip = 134, PeachPuff = 135, Peru = 136, Pink = 137,
        Plum = 138, PowderBlue = 139, Purple = 140, Red = 141, RosyBrown = 142, RoyalBlue = 143, SaddleBrown =
        144, Salmon = 145, SandyBrown = 146, SeaGreen = 147, SeaShell = 148, Sienna = 149, Silver = 150,
        SkyBlue = 151, SlateBlue = 152, SlateGray = 153, Snow = 154, SpringGreen = 155, SteelBlue = 156, Tan =
        157, Teal = 158, Thistle = 159, Tomato = 160, Turquoise = 161, Violet = 162, Wheat = 163, White = 164,
        WhiteSmoke = 165, Yellow = 166, YellowGreen = 167, ButtonFace = 168, ButtonHighlight = 169,
        ButtonShadow = 170, GradientActiveCaption = 171, GradientInactiveCaption = 172, MenuBar = 173,
        MenuHighlight = 174
    }

    [Serializable]
    public struct Color
    {
        public static readonly Color Empty = new Color();

        // Bits de _etat : couleur connue (KnownColor), couleur nommée hors
        // liste (FromName inconnu), valeur ARGB posée.
        private const short ConnueBit = 1, NomBit = 2, ValeurBit = 4;

        private readonly long _valeur;
        private readonly short _connue;
        private readonly short _etat;
        private readonly string _nom;

        // Valeurs ARGB des couleurs nommées (KnownColor 27 à 167), dans l'ordre.
        private static readonly uint[] s_web = {
            0x00FFFFFF, 0xFFF0F8FF, 0xFFFAEBD7, 0xFF00FFFF, 0xFF7FFFD4, 0xFFF0FFFF, 0xFFF5F5DC, 0xFFFFE4C4,
            0xFF000000, 0xFFFFEBCD, 0xFF0000FF, 0xFF8A2BE2, 0xFFA52A2A, 0xFFDEB887, 0xFF5F9EA0, 0xFF7FFF00,
            0xFFD2691E, 0xFFFF7F50, 0xFF6495ED, 0xFFFFF8DC, 0xFFDC143C, 0xFF00FFFF, 0xFF00008B, 0xFF008B8B,
            0xFFB8860B, 0xFFA9A9A9, 0xFF006400, 0xFFBDB76B, 0xFF8B008B, 0xFF556B2F, 0xFFFF8C00, 0xFF9932CC,
            0xFF8B0000, 0xFFE9967A, 0xFF8FBC8B, 0xFF483D8B, 0xFF2F4F4F, 0xFF00CED1, 0xFF9400D3, 0xFFFF1493,
            0xFF00BFFF, 0xFF696969, 0xFF1E90FF, 0xFFB22222, 0xFFFFFAF0, 0xFF228B22, 0xFFFF00FF, 0xFFDCDCDC,
            0xFFF8F8FF, 0xFFFFD700, 0xFFDAA520, 0xFF808080, 0xFF008000, 0xFFADFF2F, 0xFFF0FFF0, 0xFFFF69B4,
            0xFFCD5C5C, 0xFF4B0082, 0xFFFFFFF0, 0xFFF0E68C, 0xFFE6E6FA, 0xFFFFF0F5, 0xFF7CFC00, 0xFFFFFACD,
            0xFFADD8E6, 0xFFF08080, 0xFFE0FFFF, 0xFFFAFAD2, 0xFFD3D3D3, 0xFF90EE90, 0xFFFFB6C1, 0xFFFFA07A,
            0xFF20B2AA, 0xFF87CEFA, 0xFF778899, 0xFFB0C4DE, 0xFFFFFFE0, 0xFF00FF00, 0xFF32CD32, 0xFFFAF0E6,
            0xFFFF00FF, 0xFF800000, 0xFF66CDAA, 0xFF0000CD, 0xFFBA55D3, 0xFF9370DB, 0xFF3CB371, 0xFF7B68EE,
            0xFF00FA9A, 0xFF48D1CC, 0xFFC71585, 0xFF191970, 0xFFF5FFFA, 0xFFFFE4E1, 0xFFFFE4B5, 0xFFFFDEAD,
            0xFF000080, 0xFFFDF5E6, 0xFF808000, 0xFF6B8E23, 0xFFFFA500, 0xFFFF4500, 0xFFDA70D6, 0xFFEEE8AA,
            0xFF98FB98, 0xFFAFEEEE, 0xFFDB7093, 0xFFFFEFD5, 0xFFFFDAB9, 0xFFCD853F, 0xFFFFC0CB, 0xFFDDA0DD,
            0xFFB0E0E6, 0xFF800080, 0xFFFF0000, 0xFFBC8F8F, 0xFF4169E1, 0xFF8B4513, 0xFFFA8072, 0xFFF4A460,
            0xFF2E8B57, 0xFFFFF5EE, 0xFFA0522D, 0xFFC0C0C0, 0xFF87CEEB, 0xFF6A5ACD, 0xFF708090, 0xFFFFFAFA,
            0xFF00FF7F, 0xFF4682B4, 0xFFD2B48C, 0xFF008080, 0xFFD8BFD8, 0xFFFF6347, 0xFF40E0D0, 0xFFEE82EE,
            0xFFF5DEB3, 0xFFFFFFFF, 0xFFF5F5F5, 0xFFFFFF00, 0xFF9ACD32
        };
        // Index GetSysColor des couleurs système (KnownColor 1 à 26, puis 168 à 174).
        private static readonly int[] s_systeme = { 10, 2, 9, 12, 15, 16, 21, 22, 20, 18, 1, 17, 13, 14, 26, 11, 3, 19, 24, 23, 4, 7, 0, 5, 6, 8 };
        private static readonly int[] s_systeme2 = { 15, 20, 16, 27, 28, 30, 29 };

        [DllImport("user32.dll")]
        private static extern int GetSysColor(int index);

        internal Color(KnownColor connue)
        {
            _valeur = 0;
            _connue = (short)connue;
            _etat = ConnueBit;
            _nom = null;
        }

        private Color(long valeur, short etat, string nom, KnownColor connue)
        {
            _valeur = valeur;
            _etat = etat;
            _nom = nom;
            _connue = (short)connue;
        }

        // ARGB d'une couleur connue : table pour les couleurs nommées,
        // GetSysColor (COLORREF 0x00BBGGRR) pour les couleurs système.
        internal static int ArgbConnue(KnownColor k)
        {
            int i = (int)k;
            if (i >= 27 && i <= 167) return unchecked((int)s_web[i - 27]);
            int index = -1;
            if (i >= 1 && i <= 26) index = s_systeme[i - 1];
            else if (i >= 168 && i <= 174) index = s_systeme2[i - 168];
            if (index < 0) return 0;
            int cr = GetSysColor(index);
            return unchecked((int)0xFF000000) | ((cr & 0xFF) << 16) | (cr & 0xFF00) | ((cr >> 16) & 0xFF);
        }

        private long Valeur
        {
            get
            {
                if ((_etat & ValeurBit) != 0) return _valeur;
                if ((_etat & ConnueBit) != 0) return (uint)ArgbConnue((KnownColor)_connue);
                return 0;
            }
        }

        public byte R { get { return (byte)(Valeur >> 16); } }
        public byte G { get { return (byte)(Valeur >> 8); } }
        public byte B { get { return (byte)Valeur; } }
        public byte A { get { return (byte)(Valeur >> 24); } }

        public bool IsEmpty { get { return _etat == 0; } }
        public bool IsKnownColor { get { return (_etat & ConnueBit) != 0; } }
        public bool IsNamedColor { get { return (_etat & (ConnueBit | NomBit)) != 0; } }

        public bool IsSystemColor
        {
            get
            {
                if (!IsKnownColor) return false;
                int k = _connue;
                return k <= 26 || k > 167;
            }
        }

        public string Name
        {
            get
            {
                if ((_etat & NomBit) != 0) return _nom;
                if ((_etat & ConnueBit) != 0) return ((KnownColor)_connue).ToString();
                // Learn : sinon la valeur ARGB en hexadécimal.
                return Convert.ToString(Valeur, 16);
            }
        }

        public int ToArgb() { return unchecked((int)Valeur); }

        public KnownColor ToKnownColor() { return (KnownColor)_connue; }

        public static Color FromArgb(int argb)
        {
            return new Color((long)(uint)argb, ValeurBit, null, 0);
        }

        public static Color FromArgb(int alpha, int red, int green, int blue)
        {
            Verifier(alpha, "alpha"); Verifier(red, "red"); Verifier(green, "green"); Verifier(blue, "blue");
            return FromArgb(unchecked((int)((uint)alpha << 24 | (uint)red << 16 | (uint)green << 8 | (uint)blue)));
        }

        public static Color FromArgb(int alpha, Color baseColor)
        {
            Verifier(alpha, "alpha");
            return FromArgb(alpha, baseColor.R, baseColor.G, baseColor.B);
        }

        public static Color FromArgb(int red, int green, int blue) { return FromArgb(255, red, green, blue); }

        private static void Verifier(int v, string nom)
        {
            if (v < 0 || v > 255)
                throw new ArgumentException("Value of '" + v + "' is not valid for '" + nom + "'. '" + nom + "' should be greater than or equal to 0 and less than or equal to 255.");
        }

        public static Color FromKnownColor(KnownColor color)
        {
            if ((int)color < 1 || (int)color > 174) return FromName(color.ToString());
            return new Color(color);
        }

        // Learn : un nom inconnu donne une couleur nommée de valeur nulle.
        public static Color FromName(string name)
        {
            KnownColor k;
            if (TrouverNom(name, out k)) return new Color(k);
            return new Color(0, NomBit, name, 0);
        }

        internal static bool TrouverNom(string name, out KnownColor k)
        {
            k = 0;
            if (string.IsNullOrEmpty(name)) return false;
            for (int i = 1; i <= 174; i++)
            {
                if (string.Equals(((KnownColor)i).ToString(), name, StringComparison.OrdinalIgnoreCase))
                {
                    k = (KnownColor)i;
                    return true;
                }
            }
            return false;
        }

        // Teinte, luminosité et saturation (modèle TSL de Learn).
        public float GetBrightness()
        {
            float r = R / 255f, g = G / 255f, b = B / 255f;
            float max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b));
            return (max + min) / 2f;
        }

        public float GetSaturation()
        {
            float r = R / 255f, g = G / 255f, b = B / 255f;
            float max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b));
            if (max == min) return 0f;
            float l = (max + min) / 2f;
            return l <= 0.5f ? (max - min) / (max + min) : (max - min) / (2f - max - min);
        }

        public float GetHue()
        {
            if (R == G && G == B) return 0f;
            float r = R / 255f, g = G / 255f, b = B / 255f;
            float max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b));
            float d = max - min, h;
            if (r == max) h = (g - b) / d;
            else if (g == max) h = 2f + (b - r) / d;
            else h = 4f + (r - g) / d;
            h *= 60f;
            if (h < 0f) h += 360f;
            return h;
        }

        // Learn : deux couleurs sont égales si valeur, état et nom le sont
        // (Red et FromArgb(255, 255, 0, 0) diffèrent).
        public static bool operator ==(Color left, Color right)
        {
            return left._valeur == right._valeur && left._etat == right._etat && left._connue == right._connue
                && string.Equals(left._nom, right._nom);
        }

        public static bool operator !=(Color left, Color right) { return !(left == right); }

        public override bool Equals(object obj) { return obj is Color && this == (Color)obj; }

        public override int GetHashCode() { return unchecked((int)_valeur) ^ _etat ^ _connue; }

        public override string ToString()
        {
            if (IsNamedColor) return "Color [" + Name + "]";
            if ((_etat & ValeurBit) != 0)
                return "Color [A=" + A + ", R=" + R + ", G=" + G + ", B=" + B + "]";
            return "Color [Empty]";
        }

        public static Color Transparent { get { return new Color(KnownColor.Transparent); } }
        public static Color AliceBlue { get { return new Color(KnownColor.AliceBlue); } }
        public static Color AntiqueWhite { get { return new Color(KnownColor.AntiqueWhite); } }
        public static Color Aqua { get { return new Color(KnownColor.Aqua); } }
        public static Color Aquamarine { get { return new Color(KnownColor.Aquamarine); } }
        public static Color Azure { get { return new Color(KnownColor.Azure); } }
        public static Color Beige { get { return new Color(KnownColor.Beige); } }
        public static Color Bisque { get { return new Color(KnownColor.Bisque); } }
        public static Color Black { get { return new Color(KnownColor.Black); } }
        public static Color BlanchedAlmond { get { return new Color(KnownColor.BlanchedAlmond); } }
        public static Color Blue { get { return new Color(KnownColor.Blue); } }
        public static Color BlueViolet { get { return new Color(KnownColor.BlueViolet); } }
        public static Color Brown { get { return new Color(KnownColor.Brown); } }
        public static Color BurlyWood { get { return new Color(KnownColor.BurlyWood); } }
        public static Color CadetBlue { get { return new Color(KnownColor.CadetBlue); } }
        public static Color Chartreuse { get { return new Color(KnownColor.Chartreuse); } }
        public static Color Chocolate { get { return new Color(KnownColor.Chocolate); } }
        public static Color Coral { get { return new Color(KnownColor.Coral); } }
        public static Color CornflowerBlue { get { return new Color(KnownColor.CornflowerBlue); } }
        public static Color Cornsilk { get { return new Color(KnownColor.Cornsilk); } }
        public static Color Crimson { get { return new Color(KnownColor.Crimson); } }
        public static Color Cyan { get { return new Color(KnownColor.Cyan); } }
        public static Color DarkBlue { get { return new Color(KnownColor.DarkBlue); } }
        public static Color DarkCyan { get { return new Color(KnownColor.DarkCyan); } }
        public static Color DarkGoldenrod { get { return new Color(KnownColor.DarkGoldenrod); } }
        public static Color DarkGray { get { return new Color(KnownColor.DarkGray); } }
        public static Color DarkGreen { get { return new Color(KnownColor.DarkGreen); } }
        public static Color DarkKhaki { get { return new Color(KnownColor.DarkKhaki); } }
        public static Color DarkMagenta { get { return new Color(KnownColor.DarkMagenta); } }
        public static Color DarkOliveGreen { get { return new Color(KnownColor.DarkOliveGreen); } }
        public static Color DarkOrange { get { return new Color(KnownColor.DarkOrange); } }
        public static Color DarkOrchid { get { return new Color(KnownColor.DarkOrchid); } }
        public static Color DarkRed { get { return new Color(KnownColor.DarkRed); } }
        public static Color DarkSalmon { get { return new Color(KnownColor.DarkSalmon); } }
        public static Color DarkSeaGreen { get { return new Color(KnownColor.DarkSeaGreen); } }
        public static Color DarkSlateBlue { get { return new Color(KnownColor.DarkSlateBlue); } }
        public static Color DarkSlateGray { get { return new Color(KnownColor.DarkSlateGray); } }
        public static Color DarkTurquoise { get { return new Color(KnownColor.DarkTurquoise); } }
        public static Color DarkViolet { get { return new Color(KnownColor.DarkViolet); } }
        public static Color DeepPink { get { return new Color(KnownColor.DeepPink); } }
        public static Color DeepSkyBlue { get { return new Color(KnownColor.DeepSkyBlue); } }
        public static Color DimGray { get { return new Color(KnownColor.DimGray); } }
        public static Color DodgerBlue { get { return new Color(KnownColor.DodgerBlue); } }
        public static Color Firebrick { get { return new Color(KnownColor.Firebrick); } }
        public static Color FloralWhite { get { return new Color(KnownColor.FloralWhite); } }
        public static Color ForestGreen { get { return new Color(KnownColor.ForestGreen); } }
        public static Color Fuchsia { get { return new Color(KnownColor.Fuchsia); } }
        public static Color Gainsboro { get { return new Color(KnownColor.Gainsboro); } }
        public static Color GhostWhite { get { return new Color(KnownColor.GhostWhite); } }
        public static Color Gold { get { return new Color(KnownColor.Gold); } }
        public static Color Goldenrod { get { return new Color(KnownColor.Goldenrod); } }
        public static Color Gray { get { return new Color(KnownColor.Gray); } }
        public static Color Green { get { return new Color(KnownColor.Green); } }
        public static Color GreenYellow { get { return new Color(KnownColor.GreenYellow); } }
        public static Color Honeydew { get { return new Color(KnownColor.Honeydew); } }
        public static Color HotPink { get { return new Color(KnownColor.HotPink); } }
        public static Color IndianRed { get { return new Color(KnownColor.IndianRed); } }
        public static Color Indigo { get { return new Color(KnownColor.Indigo); } }
        public static Color Ivory { get { return new Color(KnownColor.Ivory); } }
        public static Color Khaki { get { return new Color(KnownColor.Khaki); } }
        public static Color Lavender { get { return new Color(KnownColor.Lavender); } }
        public static Color LavenderBlush { get { return new Color(KnownColor.LavenderBlush); } }
        public static Color LawnGreen { get { return new Color(KnownColor.LawnGreen); } }
        public static Color LemonChiffon { get { return new Color(KnownColor.LemonChiffon); } }
        public static Color LightBlue { get { return new Color(KnownColor.LightBlue); } }
        public static Color LightCoral { get { return new Color(KnownColor.LightCoral); } }
        public static Color LightCyan { get { return new Color(KnownColor.LightCyan); } }
        public static Color LightGoldenrodYellow { get { return new Color(KnownColor.LightGoldenrodYellow); } }
        public static Color LightGray { get { return new Color(KnownColor.LightGray); } }
        public static Color LightGreen { get { return new Color(KnownColor.LightGreen); } }
        public static Color LightPink { get { return new Color(KnownColor.LightPink); } }
        public static Color LightSalmon { get { return new Color(KnownColor.LightSalmon); } }
        public static Color LightSeaGreen { get { return new Color(KnownColor.LightSeaGreen); } }
        public static Color LightSkyBlue { get { return new Color(KnownColor.LightSkyBlue); } }
        public static Color LightSlateGray { get { return new Color(KnownColor.LightSlateGray); } }
        public static Color LightSteelBlue { get { return new Color(KnownColor.LightSteelBlue); } }
        public static Color LightYellow { get { return new Color(KnownColor.LightYellow); } }
        public static Color Lime { get { return new Color(KnownColor.Lime); } }
        public static Color LimeGreen { get { return new Color(KnownColor.LimeGreen); } }
        public static Color Linen { get { return new Color(KnownColor.Linen); } }
        public static Color Magenta { get { return new Color(KnownColor.Magenta); } }
        public static Color Maroon { get { return new Color(KnownColor.Maroon); } }
        public static Color MediumAquamarine { get { return new Color(KnownColor.MediumAquamarine); } }
        public static Color MediumBlue { get { return new Color(KnownColor.MediumBlue); } }
        public static Color MediumOrchid { get { return new Color(KnownColor.MediumOrchid); } }
        public static Color MediumPurple { get { return new Color(KnownColor.MediumPurple); } }
        public static Color MediumSeaGreen { get { return new Color(KnownColor.MediumSeaGreen); } }
        public static Color MediumSlateBlue { get { return new Color(KnownColor.MediumSlateBlue); } }
        public static Color MediumSpringGreen { get { return new Color(KnownColor.MediumSpringGreen); } }
        public static Color MediumTurquoise { get { return new Color(KnownColor.MediumTurquoise); } }
        public static Color MediumVioletRed { get { return new Color(KnownColor.MediumVioletRed); } }
        public static Color MidnightBlue { get { return new Color(KnownColor.MidnightBlue); } }
        public static Color MintCream { get { return new Color(KnownColor.MintCream); } }
        public static Color MistyRose { get { return new Color(KnownColor.MistyRose); } }
        public static Color Moccasin { get { return new Color(KnownColor.Moccasin); } }
        public static Color NavajoWhite { get { return new Color(KnownColor.NavajoWhite); } }
        public static Color Navy { get { return new Color(KnownColor.Navy); } }
        public static Color OldLace { get { return new Color(KnownColor.OldLace); } }
        public static Color Olive { get { return new Color(KnownColor.Olive); } }
        public static Color OliveDrab { get { return new Color(KnownColor.OliveDrab); } }
        public static Color Orange { get { return new Color(KnownColor.Orange); } }
        public static Color OrangeRed { get { return new Color(KnownColor.OrangeRed); } }
        public static Color Orchid { get { return new Color(KnownColor.Orchid); } }
        public static Color PaleGoldenrod { get { return new Color(KnownColor.PaleGoldenrod); } }
        public static Color PaleGreen { get { return new Color(KnownColor.PaleGreen); } }
        public static Color PaleTurquoise { get { return new Color(KnownColor.PaleTurquoise); } }
        public static Color PaleVioletRed { get { return new Color(KnownColor.PaleVioletRed); } }
        public static Color PapayaWhip { get { return new Color(KnownColor.PapayaWhip); } }
        public static Color PeachPuff { get { return new Color(KnownColor.PeachPuff); } }
        public static Color Peru { get { return new Color(KnownColor.Peru); } }
        public static Color Pink { get { return new Color(KnownColor.Pink); } }
        public static Color Plum { get { return new Color(KnownColor.Plum); } }
        public static Color PowderBlue { get { return new Color(KnownColor.PowderBlue); } }
        public static Color Purple { get { return new Color(KnownColor.Purple); } }
        public static Color Red { get { return new Color(KnownColor.Red); } }
        public static Color RosyBrown { get { return new Color(KnownColor.RosyBrown); } }
        public static Color RoyalBlue { get { return new Color(KnownColor.RoyalBlue); } }
        public static Color SaddleBrown { get { return new Color(KnownColor.SaddleBrown); } }
        public static Color Salmon { get { return new Color(KnownColor.Salmon); } }
        public static Color SandyBrown { get { return new Color(KnownColor.SandyBrown); } }
        public static Color SeaGreen { get { return new Color(KnownColor.SeaGreen); } }
        public static Color SeaShell { get { return new Color(KnownColor.SeaShell); } }
        public static Color Sienna { get { return new Color(KnownColor.Sienna); } }
        public static Color Silver { get { return new Color(KnownColor.Silver); } }
        public static Color SkyBlue { get { return new Color(KnownColor.SkyBlue); } }
        public static Color SlateBlue { get { return new Color(KnownColor.SlateBlue); } }
        public static Color SlateGray { get { return new Color(KnownColor.SlateGray); } }
        public static Color Snow { get { return new Color(KnownColor.Snow); } }
        public static Color SpringGreen { get { return new Color(KnownColor.SpringGreen); } }
        public static Color SteelBlue { get { return new Color(KnownColor.SteelBlue); } }
        public static Color Tan { get { return new Color(KnownColor.Tan); } }
        public static Color Teal { get { return new Color(KnownColor.Teal); } }
        public static Color Thistle { get { return new Color(KnownColor.Thistle); } }
        public static Color Tomato { get { return new Color(KnownColor.Tomato); } }
        public static Color Turquoise { get { return new Color(KnownColor.Turquoise); } }
        public static Color Violet { get { return new Color(KnownColor.Violet); } }
        public static Color Wheat { get { return new Color(KnownColor.Wheat); } }
        public static Color White { get { return new Color(KnownColor.White); } }
        public static Color WhiteSmoke { get { return new Color(KnownColor.WhiteSmoke); } }
        public static Color Yellow { get { return new Color(KnownColor.Yellow); } }
        public static Color YellowGreen { get { return new Color(KnownColor.YellowGreen); } }
    }

    public sealed class SystemColors
    {
        private SystemColors() { }

        public static Color ActiveBorder { get { return new Color(KnownColor.ActiveBorder); } }
        public static Color ActiveCaption { get { return new Color(KnownColor.ActiveCaption); } }
        public static Color ActiveCaptionText { get { return new Color(KnownColor.ActiveCaptionText); } }
        public static Color AppWorkspace { get { return new Color(KnownColor.AppWorkspace); } }
        public static Color Control { get { return new Color(KnownColor.Control); } }
        public static Color ControlDark { get { return new Color(KnownColor.ControlDark); } }
        public static Color ControlDarkDark { get { return new Color(KnownColor.ControlDarkDark); } }
        public static Color ControlLight { get { return new Color(KnownColor.ControlLight); } }
        public static Color ControlLightLight { get { return new Color(KnownColor.ControlLightLight); } }
        public static Color ControlText { get { return new Color(KnownColor.ControlText); } }
        public static Color Desktop { get { return new Color(KnownColor.Desktop); } }
        public static Color GrayText { get { return new Color(KnownColor.GrayText); } }
        public static Color Highlight { get { return new Color(KnownColor.Highlight); } }
        public static Color HighlightText { get { return new Color(KnownColor.HighlightText); } }
        public static Color HotTrack { get { return new Color(KnownColor.HotTrack); } }
        public static Color InactiveBorder { get { return new Color(KnownColor.InactiveBorder); } }
        public static Color InactiveCaption { get { return new Color(KnownColor.InactiveCaption); } }
        public static Color InactiveCaptionText { get { return new Color(KnownColor.InactiveCaptionText); } }
        public static Color Info { get { return new Color(KnownColor.Info); } }
        public static Color InfoText { get { return new Color(KnownColor.InfoText); } }
        public static Color Menu { get { return new Color(KnownColor.Menu); } }
        public static Color MenuText { get { return new Color(KnownColor.MenuText); } }
        public static Color ScrollBar { get { return new Color(KnownColor.ScrollBar); } }
        public static Color Window { get { return new Color(KnownColor.Window); } }
        public static Color WindowFrame { get { return new Color(KnownColor.WindowFrame); } }
        public static Color WindowText { get { return new Color(KnownColor.WindowText); } }
        public static Color ButtonFace { get { return new Color(KnownColor.ButtonFace); } }
        public static Color ButtonHighlight { get { return new Color(KnownColor.ButtonHighlight); } }
        public static Color ButtonShadow { get { return new Color(KnownColor.ButtonShadow); } }
        public static Color GradientActiveCaption { get { return new Color(KnownColor.GradientActiveCaption); } }
        public static Color GradientInactiveCaption { get { return new Color(KnownColor.GradientInactiveCaption); } }
        public static Color MenuBar { get { return new Color(KnownColor.MenuBar); } }
        public static Color MenuHighlight { get { return new Color(KnownColor.MenuHighlight); } }
    }

    // Learn « ColorTranslator Class » : HTML, Win32 (COLORREF) et OLE.
    public sealed class ColorTranslator
    {
        private ColorTranslator() { }

        public static int ToWin32(Color c) { return c.R | (c.G << 8) | (c.B << 16); }
        public static int ToOle(Color c) { return ToWin32(c); }

        public static Color FromWin32(int win32Color) { return FromOle(win32Color); }

        // Learn : un OLE_COLOR dont l'octet haut vaut 0x80 désigne une
        // couleur système par son index GetSysColor.
        public static Color FromOle(int oleColor)
        {
            if ((oleColor & unchecked((int)0xFF000000)) == unchecked((int)0x80000000))
            {
                int index = oleColor & 0xFF;
                for (int k = 1; k <= 174; k++)
                {
                    Color c = Color.FromKnownColor((KnownColor)k);
                    if (c.IsSystemColor && IndexSysteme((KnownColor)k) == index) return c;
                }
            }
            return Color.FromArgb(oleColor & 0xFF, (oleColor >> 8) & 0xFF, (oleColor >> 16) & 0xFF);
        }

        private static int IndexSysteme(KnownColor k)
        {
            switch (k)
            {
                case KnownColor.ActiveBorder: return 10; case KnownColor.ActiveCaption: return 2;
                case KnownColor.ActiveCaptionText: return 9; case KnownColor.AppWorkspace: return 12;
                case KnownColor.Control: return 15; case KnownColor.ControlDark: return 16;
                case KnownColor.ControlDarkDark: return 21; case KnownColor.ControlLight: return 22;
                case KnownColor.ControlLightLight: return 20; case KnownColor.ControlText: return 18;
                case KnownColor.Desktop: return 1; case KnownColor.GrayText: return 17;
                case KnownColor.Highlight: return 13; case KnownColor.HighlightText: return 14;
                case KnownColor.HotTrack: return 26; case KnownColor.InactiveBorder: return 11;
                case KnownColor.InactiveCaption: return 3; case KnownColor.InactiveCaptionText: return 19;
                case KnownColor.Info: return 24; case KnownColor.InfoText: return 23;
                case KnownColor.Menu: return 4; case KnownColor.MenuText: return 7;
                case KnownColor.ScrollBar: return 0; case KnownColor.Window: return 5;
                case KnownColor.WindowFrame: return 6; case KnownColor.WindowText: return 8;
                case KnownColor.GradientActiveCaption: return 27; case KnownColor.GradientInactiveCaption: return 28;
                case KnownColor.MenuBar: return 30; case KnownColor.MenuHighlight: return 29;
                default: return -1;
            }
        }

        // Learn : « #RRGGBB », « #RGB », un nom de couleur, ou un des noms
        // de couleurs système du HTML ; chaîne vide = Color.Empty.
        public static Color FromHtml(string htmlColor)
        {
            if (string.IsNullOrEmpty(htmlColor)) return Color.Empty;
            string s = htmlColor.Trim();
            if (s.Length > 0 && s[0] == '#')
            {
                if (s.Length == 7)
                    return Color.FromArgb(Hex(s, 1), Hex(s, 3), Hex(s, 5));
                if (s.Length == 4)
                {
                    int r = Chiffre(s[1]), g = Chiffre(s[2]), b = Chiffre(s[3]);
                    return Color.FromArgb(r * 17, g * 17, b * 17);
                }
                throw new Exception(htmlColor + " is not a valid value for Int32.");
            }
            switch (s.ToLowerInvariant())
            {
                case "buttonface": case "threedface": return SystemColors.Control;
                case "buttonhighlight": case "threedlightshadow": return SystemColors.ControlLightLight;
                case "buttonshadow": return SystemColors.ControlDark;
                case "captiontext": return SystemColors.ActiveCaptionText;
                case "threeddarkshadow": return SystemColors.ControlDarkDark;
                case "threedhighlight": return SystemColors.ControlLight;
                case "background": return SystemColors.Desktop;
                case "buttontext": return SystemColors.ControlText;
                case "infobackground": return SystemColors.Info;
                case "lightgrey": return Color.LightGray;
            }
            KnownColor k;
            if (Color.TrouverNom(s, out k)) return Color.FromKnownColor(k);
            throw new Exception(htmlColor + " is not a valid value for Int32.");
        }

        private static int Chiffre(char c)
        {
            if (c >= '0' && c <= '9') return c - '0';
            if (c >= 'a' && c <= 'f') return c - 'a' + 10;
            if (c >= 'A' && c <= 'F') return c - 'A' + 10;
            throw new FormatException("Could not find any recognizable digits.");
        }

        private static int Hex(string s, int i) { return Chiffre(s[i]) * 16 + Chiffre(s[i + 1]); }

        public static string ToHtml(Color c)
        {
            if (c.IsEmpty) return "";
            if (c.IsSystemColor)
            {
                switch (c.ToKnownColor())
                {
                    case KnownColor.ActiveBorder: return "activeborder";
                    case KnownColor.ActiveCaption: case KnownColor.GradientActiveCaption: return "activecaption";
                    case KnownColor.AppWorkspace: return "appworkspace";
                    case KnownColor.Desktop: return "background";
                    case KnownColor.Control: case KnownColor.ButtonFace: return "buttonface";
                    case KnownColor.ControlLight: return "buttonface";
                    case KnownColor.ControlDark: case KnownColor.ButtonShadow: return "buttonshadow";
                    case KnownColor.ControlText: return "buttontext";
                    case KnownColor.ActiveCaptionText: return "captiontext";
                    case KnownColor.GrayText: return "graytext";
                    case KnownColor.HotTrack: case KnownColor.Highlight: return "highlight";
                    case KnownColor.MenuHighlight: case KnownColor.HighlightText: return "highlighttext";
                    case KnownColor.InactiveBorder: return "inactiveborder";
                    case KnownColor.InactiveCaption: case KnownColor.GradientInactiveCaption: return "inactivecaption";
                    case KnownColor.InactiveCaptionText: return "inactivecaptiontext";
                    case KnownColor.Info: return "infobackground";
                    case KnownColor.InfoText: return "infotext";
                    case KnownColor.MenuBar: case KnownColor.Menu: return "menu";
                    case KnownColor.MenuText: return "menutext";
                    case KnownColor.ScrollBar: return "scrollbar";
                    case KnownColor.ControlDarkDark: return "threeddarkshadow";
                    case KnownColor.ControlLightLight: case KnownColor.ButtonHighlight: return "buttonhighlight";
                    case KnownColor.Window: return "window";
                    case KnownColor.WindowFrame: return "windowframe";
                    case KnownColor.WindowText: return "windowtext";
                }
            }
            if (c.IsNamedColor)
            {
                if (c == Color.LightGray) return "LightGrey";
                return c.Name;
            }
            return "#" + c.R.ToString("X2") + c.G.ToString("X2") + c.B.ToString("X2");
        }
    }
}
