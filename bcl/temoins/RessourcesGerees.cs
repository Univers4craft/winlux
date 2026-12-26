// Témoin de ResourceManager (#733) : un fichier .resources incorporé, lu
// par notre ResourceReader (chaîne, entier, octets, image sérialisée).
// Ressource incorporée : temoin.resources,Temoins.Gerees.resources.
// Le fichier est produit par bcl/temoins/ressources/genere-resources.py.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Collections;
using System.Drawing;
using System.Globalization;
using System.Resources;

static class Program
{
    static int Main()
    {
        ResourceManager rm = new ResourceManager("Temoins.Gerees", typeof(Program).Assembly);
        if (rm.GetString("Texte") != "Bonjour de Winlux") return 1;
        if (!(rm.GetObject("Nombre") is int) || (int)rm.GetObject("Nombre") != 42) return 2;
        byte[] o = rm.GetObject("Octets") as byte[];
        if (o == null || o.Length != 3 || o[2] != 3) return 3;
        Bitmap b = rm.GetObject("Image", CultureInfo.InvariantCulture) as Bitmap;
        if (b == null || b.Width != 2 || b.Height != 3) return 4;
        if (b.GetPixel(1, 2).R != 255 || b.GetPixel(1, 2).G != 0) return 5;
        if (rm.GetString("Absent") != null) return 6;
        try { rm.GetString("Nombre"); return 7; } catch (InvalidOperationException) { }
        rm.IgnoreCase = true;
        if (rm.GetString("TEXTE") != "Bonjour de Winlux") return 8;
        int n = 0;
        IDictionaryEnumerator e = rm.GetResourceSet(CultureInfo.CurrentUICulture, true, true).GetEnumerator();
        while (e.MoveNext()) n++;
        if (n != 4) return 9;
        ResourceManager absent = new ResourceManager("Temoins.Absent", typeof(Program).Assembly);
        try { absent.GetString("x"); return 10; } catch (MissingManifestResourceException) { }
        return 200;
    }
}
