// Microsoft.Win32.SystemEvents de la mscorlib Winlux (#733) : les
// programmes s'abonnent aux changements de session, d'alimentation,
// d'affichage et de préférences. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « SystemEvents » et ses arguments d'événements). Aucun code de Microsoft,
// de Mono ou de Wine.
//
// Les abonnements sont tenus ; une fenêtre cachée de Winlux reçoit les
// messages de diffusion (WM_POWERBROADCAST, WM_QUERYENDSESSION,
// WM_ENDSESSION, WM_WTSSESSION_CHANGE, WM_DISPLAYCHANGE,
// WM_SETTINGCHANGE, WM_TIMECHANGE, WM_FONTCHANGE) et lève les événements.
using System;
using System.Windows.Forms;

namespace Microsoft.Win32
{
    public enum PowerModes { Resume = 1, StatusChange = 2, Suspend = 3 }
    public enum SessionEndReasons { Logoff = 1, SystemShutdown = 2 }
    public enum SessionSwitchReason
    {
        ConsoleConnect = 1, ConsoleDisconnect = 2, RemoteConnect = 3, RemoteDisconnect = 4, SessionLogon = 5,
        SessionLogoff = 6, SessionLock = 7, SessionUnlock = 8, SessionRemoteControl = 9
    }
    public enum UserPreferenceCategory
    {
        Accessibility = 1, Color = 2, Desktop = 3, General = 4, Icon = 5, Keyboard = 6, Menu = 7, Mouse = 8,
        Policy = 9, Power = 10, Screensaver = 11, Window = 12, Locale = 13, VisualStyle = 14
    }

    public class PowerModeChangedEventArgs : EventArgs
    {
        private readonly PowerModes _mode;
        public PowerModeChangedEventArgs(PowerModes mode) { _mode = mode; }
        public PowerModes Mode { get { return _mode; } }
    }

    public class SessionEndingEventArgs : EventArgs
    {
        private readonly SessionEndReasons _raison;
        public SessionEndingEventArgs(SessionEndReasons reason) { _raison = reason; }
        public SessionEndReasons Reason { get { return _raison; } }
        public bool Cancel { get; set; }
    }

    public class SessionEndedEventArgs : EventArgs
    {
        private readonly SessionEndReasons _raison;
        public SessionEndedEventArgs(SessionEndReasons reason) { _raison = reason; }
        public SessionEndReasons Reason { get { return _raison; } }
    }

    public class SessionSwitchEventArgs : EventArgs
    {
        private readonly SessionSwitchReason _raison;
        public SessionSwitchEventArgs(SessionSwitchReason reason) { _raison = reason; }
        public SessionSwitchReason Reason { get { return _raison; } }
    }

    public class UserPreferenceChangedEventArgs : EventArgs
    {
        private readonly UserPreferenceCategory _cat;
        public UserPreferenceChangedEventArgs(UserPreferenceCategory category) { _cat = category; }
        public UserPreferenceCategory Category { get { return _cat; } }
    }

    public class UserPreferenceChangingEventArgs : EventArgs
    {
        private readonly UserPreferenceCategory _cat;
        public UserPreferenceChangingEventArgs(UserPreferenceCategory category) { _cat = category; }
        public UserPreferenceCategory Category { get { return _cat; } }
    }

    public delegate void PowerModeChangedEventHandler(object sender, PowerModeChangedEventArgs e);
    public delegate void SessionEndingEventHandler(object sender, SessionEndingEventArgs e);
    public delegate void SessionEndedEventHandler(object sender, SessionEndedEventArgs e);
    public delegate void SessionSwitchEventHandler(object sender, SessionSwitchEventArgs e);
    public delegate void UserPreferenceChangedEventHandler(object sender, UserPreferenceChangedEventArgs e);
    public delegate void UserPreferenceChangingEventHandler(object sender, UserPreferenceChangingEventArgs e);

    public sealed class SystemEvents
    {
        private static PowerModeChangedEventHandler s_alim;
        private static SessionEndingEventHandler s_finSession;
        private static SessionEndedEventHandler s_sessionFinie;
        private static SessionSwitchEventHandler s_bascule;
        private static UserPreferenceChangedEventHandler s_pref;
        private static UserPreferenceChangingEventHandler s_prefAvant;
        private static EventHandler s_affichage, s_affichageAvant, s_heure, s_polices, s_palette, s_sortie;
        private static FenetreSysteme s_fenetre;

        private SystemEvents() { }

        // La fenêtre est créée au premier abonnement, sur le fil qui
        // s'abonne (le fil d'interface dans un programme Windows Forms).
        private static void Ecouter()
        {
            if (s_fenetre != null) return;
            try
            {
                s_fenetre = new FenetreSysteme();
                s_fenetre.CreateControl();
            }
            catch (Exception) { s_fenetre = null; }
        }

        public static event PowerModeChangedEventHandler PowerModeChanged { add { Ecouter(); s_alim += value; } remove { s_alim -= value; } }
        public static event SessionEndingEventHandler SessionEnding { add { Ecouter(); s_finSession += value; } remove { s_finSession -= value; } }
        public static event SessionEndedEventHandler SessionEnded { add { Ecouter(); s_sessionFinie += value; } remove { s_sessionFinie -= value; } }
        public static event SessionSwitchEventHandler SessionSwitch { add { Ecouter(); s_bascule += value; } remove { s_bascule -= value; } }
        public static event UserPreferenceChangedEventHandler UserPreferenceChanged { add { Ecouter(); s_pref += value; } remove { s_pref -= value; } }
        public static event UserPreferenceChangingEventHandler UserPreferenceChanging { add { Ecouter(); s_prefAvant += value; } remove { s_prefAvant -= value; } }
        public static event EventHandler DisplaySettingsChanged { add { Ecouter(); s_affichage += value; } remove { s_affichage -= value; } }
        public static event EventHandler DisplaySettingsChanging { add { Ecouter(); s_affichageAvant += value; } remove { s_affichageAvant -= value; } }
        public static event EventHandler TimeChanged { add { Ecouter(); s_heure += value; } remove { s_heure -= value; } }
        public static event EventHandler InstalledFontsChanged { add { Ecouter(); s_polices += value; } remove { s_polices -= value; } }
        public static event EventHandler PaletteChanged { add { Ecouter(); s_palette += value; } remove { s_palette -= value; } }
        public static event EventHandler EventsThreadShutdown { add { s_sortie += value; } remove { s_sortie -= value; } }

        public static IntPtr CreateTimer(int interval) { throw new NotSupportedException(); }
        public static void KillTimer(IntPtr timerId) { }

        private sealed class FenetreSysteme : Control
        {
        // Fenêtre de premier niveau, jamais garée sous la fenêtre de stationnement.
        internal override bool NiveauSuperieur { get { return true; } }

            protected override void WndProc(ref Message m)
            {
                switch (m.Msg)
                {
                    case 0x0218: // WM_POWERBROADCAST
                        {
                            int ev = (int)m.WParam.ToInt64();
                            PowerModes mode = ev == 4 ? PowerModes.Suspend : (ev == 7 || ev == 18) ? PowerModes.Resume : PowerModes.StatusChange;
                            if (s_alim != null) s_alim(null, new PowerModeChangedEventArgs(mode));
                            break;
                        }
                    case 0x0011: // WM_QUERYENDSESSION
                        {
                            SessionEndingEventArgs a = new SessionEndingEventArgs((m.LParam.ToInt64() & 0x80000000L) != 0 ? SessionEndReasons.Logoff : SessionEndReasons.SystemShutdown);
                            if (s_finSession != null) s_finSession(null, a);
                            m.Result = new IntPtr(a.Cancel ? 0 : 1);
                            return;
                        }
                    case 0x0016: // WM_ENDSESSION
                        if (m.WParam != IntPtr.Zero && s_sessionFinie != null)
                            s_sessionFinie(null, new SessionEndedEventArgs((m.LParam.ToInt64() & 0x80000000L) != 0 ? SessionEndReasons.Logoff : SessionEndReasons.SystemShutdown));
                        break;
                    case 0x02B1: // WM_WTSSESSION_CHANGE
                        if (s_bascule != null) s_bascule(null, new SessionSwitchEventArgs((SessionSwitchReason)(int)m.WParam.ToInt64()));
                        break;
                    case 0x007E: // WM_DISPLAYCHANGE
                        if (s_affichageAvant != null) s_affichageAvant(null, EventArgs.Empty);
                        if (s_affichage != null) s_affichage(null, EventArgs.Empty);
                        break;
                    case 0x001A: // WM_SETTINGCHANGE
                        if (s_prefAvant != null) s_prefAvant(null, new UserPreferenceChangingEventArgs(UserPreferenceCategory.General));
                        if (s_pref != null) s_pref(null, new UserPreferenceChangedEventArgs(UserPreferenceCategory.General));
                        break;
                    case 0x001E: // WM_TIMECHANGE
                        if (s_heure != null) s_heure(null, EventArgs.Empty);
                        break;
                    case 0x001D: // WM_FONTCHANGE
                        if (s_polices != null) s_polices(null, EventArgs.Empty);
                        break;
                    case 0x0311: // WM_PALETTECHANGED
                        if (s_palette != null) s_palette(null, EventArgs.Empty);
                        break;
                }
                base.WndProc(ref m);
            }
        }
    }
}
