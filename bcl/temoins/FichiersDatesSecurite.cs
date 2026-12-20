// Témoin des dates de fichier et du descripteur de sécurité (#733) :
// SetCreationTimeUtc, SetLastAccessTimeUtc, GetAccessControl et
// SetAccessControl, tels que les utilise l'enregistrement de KeePass.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.IO;
using System.Security.AccessControl;

static class Program
{
    static int Main()
    {
        string f = Path.Combine(Path.GetTempPath(), "winlux-temoin-dates.txt");
        File.WriteAllText(f, "x");
        try
        {
            DateTime d = new DateTime(2020, 5, 17, 10, 30, 0, DateTimeKind.Utc);
            File.SetLastAccessTimeUtc(f, d);
            if (File.GetLastAccessTimeUtc(f) != d) return 1;
            File.SetLastWriteTimeUtc(f, d.AddDays(1));
            if (File.GetLastWriteTimeUtc(f) != d.AddDays(1)) return 2;
            // La date de création n'existe pas toujours sous Linux : l'appel
            // doit seulement réussir.
            File.SetCreationTimeUtc(f, d);

            FileSecurity s = File.GetAccessControl(f);
            byte[] sd = s.GetSecurityDescriptorBinaryForm();
            if (sd.Length < 20) return 3;
            // Révision 1 d'un descripteur auto-relatif.
            if (sd[0] != 1) return 4;
            File.SetAccessControl(f, s);

            FileSecurity t = new FileSecurity();
            t.SetSecurityDescriptorBinaryForm(sd);
            if (t.GetSecurityDescriptorBinaryForm().Length != sd.Length) return 5;

            try { File.GetAccessControl(f + ".absent"); return 6; }
            catch (FileNotFoundException) { }
            catch (UnauthorizedAccessException) { }
        }
        finally { File.Delete(f); }
        return 200;
    }
}
