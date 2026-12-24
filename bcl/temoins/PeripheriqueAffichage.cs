// Témoin de EnumDisplayDevicesW avec une structure plus courte (#393).
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
// Un appelant qui annonce cb = 424 (sans DeviceID ni DeviceKey) ne doit voir
// aucun octet écrit après ces 424 octets ; un cb trop petit est refusé.
using System;
using System.Runtime.InteropServices;

static class PeripheriqueAffichage
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool EnumDisplayDevicesW(string device, uint index, byte[] info, uint flags);

    static int Main()
    {
        byte[] dd = new byte[840];
        for (int i = 0; i < dd.Length; i++) dd[i] = 0xAA;
        dd[0] = 0xA8; dd[1] = 0x01; dd[2] = 0; dd[3] = 0; // cb = 424
        if (!EnumDisplayDevicesW(null, 0, dd, 0)) return 1;
        if (dd[4] == 0 && dd[5] == 0) return 2; // DeviceName rempli
        for (int i = 424; i < dd.Length; i++) if (dd[i] != 0xAA) return 3;
        byte[] court = new byte[16];
        court[0] = 16;
        if (EnumDisplayDevicesW(null, 0, court, 0)) return 4;
        return 42;
    }
}
