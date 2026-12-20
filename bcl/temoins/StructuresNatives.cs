// Témoin du passage de structures non blittables aux fonctions natives
// (#749) : chaîne en tableau fixe (ByValTStr) écrite par le code natif,
// par référence sur une structure et par valeur sur une classe formatée.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Runtime.InteropServices;

[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
struct VersionS
{
    public int Taille, Majeure, Mineure, Construction, Plateforme;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Service;
    public short PackMajeur, PackMineur, Suite;
    public byte Produit, Reserve;
}

[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
class VersionC
{
    public int Taille = Marshal.SizeOf(typeof(VersionC)), Majeure, Mineure, Construction, Plateforme;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Service = "avant";
    public short PackMajeur, PackMineur, Suite;
    public byte Produit, Reserve;
}

static class Program
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetVersionExW")]
    static extern bool VersionParRef(ref VersionS v);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetVersionExW")]
    static extern bool VersionParClasse([In, Out] VersionC v);

    static int Main()
    {
        VersionS s = new VersionS();
        s.Taille = Marshal.SizeOf(typeof(VersionS));
        if (s.Taille != 284) return 1;
        if (!VersionParRef(ref s)) return 2;
        if (s.Majeure < 5 || s.Plateforme != 2 || s.Service == null) return 3;
        VersionC c = new VersionC();
        if (!VersionParClasse(c)) return 4;
        if (c.Majeure != s.Majeure || c.Construction != s.Construction || c.Service != s.Service) return 5;
        return 200;
    }
}
