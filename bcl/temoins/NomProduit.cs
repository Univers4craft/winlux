// Témoin de Application.ProductName, CompanyName, ExecutablePath et StartupPath (Greenshot 1.3).
// Façade de compilation : System.Windows.Forms.
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
// Greenshot lit Application.ProductName au démarrage : notre mscorlib ne
// l'avait pas, le programme s'arrêtait sur MissingMethodException.
extern alias Facade;
using System;
using System.Reflection;
using Application = Facade::System.Windows.Forms.Application;

[assembly: AssemblyProduct("Produit témoin")]
[assembly: AssemblyCompany("Éditeur témoin")]
[assembly: AssemblyInformationalVersion("1.2-temoin")]

static class NomProduit
{
    static int Main()
    {
        if (Application.ProductName != "Produit témoin") return 1;
        if (Application.CompanyName != "Éditeur témoin") return 2;
        if (Application.ProductVersion != "1.2-temoin") return 3;
        // Chemin de l'exécutable et son dossier, sans barre finale.
        string exe = Application.ExecutablePath;
        if (!exe.EndsWith("NomProduit.exe", StringComparison.OrdinalIgnoreCase)) return 4;
        string dossier = Application.StartupPath;
        if (dossier.EndsWith("\\") || !exe.StartsWith(dossier)) return 5;
        return 42;
    }
}
