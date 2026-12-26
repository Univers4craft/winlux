// Témoin de System.Net.ServicePointManager (Greenshot 1.3).
// Façade de compilation : System.
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
// Greenshot pose ServicePointManager.SecurityProtocol dès son démarrage :
// notre mscorlib n'avait pas la classe, le programme s'arrêtait sur
// MissingMethodException avant d'ouvrir la moindre fenêtre.
extern alias Facade;
using System;
using ServicePointManager = Facade::System.Net.ServicePointManager;
using SecurityProtocolType = Facade::System.Net.SecurityProtocolType;

static class ProtocolesReseau
{
    static int Main()
    {
        if (ServicePointManager.SecurityProtocol != SecurityProtocolType.SystemDefault) return 1;
        ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12 | SecurityProtocolType.Tls11 | SecurityProtocolType.Tls;
        if ((int)ServicePointManager.SecurityProtocol != 3072 + 768 + 192) return 2;
        ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls13;
        if ((ServicePointManager.SecurityProtocol & SecurityProtocolType.Tls13) == 0) return 3;
        try
        {
            ServicePointManager.SecurityProtocol = (SecurityProtocolType)1;
            return 4;
        }
        catch (NotSupportedException) { }
        ServicePointManager.DefaultConnectionLimit = 10;
        if (ServicePointManager.DefaultConnectionLimit != 10) return 5;
        try
        {
            ServicePointManager.DefaultConnectionLimit = 0;
            return 6;
        }
        catch (ArgumentOutOfRangeException) { }
        ServicePointManager.Expect100Continue = false;
        if (ServicePointManager.Expect100Continue) return 7;
        return 42;
    }
}
