// Réseau bas niveau de la mscorlib Winlux (#733) : adresses IP, résolution
// de noms, prises TCP (Socket, TcpClient, TcpListener, NetworkStream) et
// Ping, posés sur le ws2_32 et l'iphlpapi de Winlux.
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « IPAddress », « IPEndPoint », « Dns », « Socket », « SocketError »,
// « SocketException », « NetworkStream », « TcpClient », « TcpListener »,
// « Ping », « PingReply », « PingOptions », « IPStatus ») et la
// documentation Win32 de Winsock (socket, connect, bind, listen, accept,
// send, recv, select, ioctlsocket, setsockopt, GetAddrInfoW, sockaddr_in,
// sockaddr_in6, ADDRINFOW) et d'IcmpSendEcho (ICMP_ECHO_REPLY,
// IP_OPTION_INFORMATION, valeurs IP_STATUS). Aucun code de Microsoft, de
// Mono ou de Wine.
using System;
using System.Collections.Generic;
using System.IO;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;

namespace System.Net.Sockets
{
    public enum AddressFamily
    {
        Unknown = -1, Unspecified = 0, Unix = 1, InterNetwork = 2, ImpLink = 3, Pup = 4, Chaos = 5,
        NS = 6, Ipx = 6, Iso = 7, Osi = 7, Ecma = 8, DataKit = 9, Ccitt = 10, Sna = 11, DecNet = 12,
        DataLink = 13, Lat = 14, HyperChannel = 15, AppleTalk = 16, NetBios = 17, VoiceView = 18,
        FireFox = 19, Banyan = 21, Atm = 22, InterNetworkV6 = 23, Cluster = 24, Ieee12844 = 25,
        Irda = 26, NetworkDesigners = 28, Max = 29
    }

    public enum SocketType { Unknown = -1, Stream = 1, Dgram = 2, Raw = 3, Rdm = 4, Seqpacket = 5 }

    public enum ProtocolType
    {
        Unknown = -1, IP = 0, IPv6HopByHopOptions = 0, Unspecified = 0, Icmp = 1, Igmp = 2, Ggp = 3,
        IPv4 = 4, Tcp = 6, Pup = 12, Udp = 17, Idp = 22, IPv6 = 41, IPv6RoutingHeader = 43,
        IPv6FragmentHeader = 44, IPSecEncapsulatingSecurityPayload = 50, IPSecAuthenticationHeader = 51,
        IcmpV6 = 58, IPv6NoNextHeader = 59, IPv6DestinationOptions = 60, ND = 77, Raw = 255,
        Ipx = 1000, Spx = 1256, SpxII = 1257
    }

    public enum SocketShutdown { Receive = 0, Send = 1, Both = 2 }

    [Flags]
    public enum SocketFlags { None = 0, OutOfBand = 1, Peek = 2, DontRoute = 4, MaxIOVectorLength = 16, Truncated = 0x100, ControlDataTruncated = 0x200, Broadcast = 0x400, Multicast = 0x800, Partial = 0x8000 }

    public enum SelectMode { SelectRead = 0, SelectWrite = 1, SelectError = 2 }

    public enum SocketError
    {
        Success = 0, SocketError = -1, Interrupted = 10004, AccessDenied = 10013, Fault = 10014,
        InvalidArgument = 10022, TooManyOpenSockets = 10024, WouldBlock = 10035, InProgress = 10036,
        AlreadyInProgress = 10037, NotSocket = 10038, DestinationAddressRequired = 10039, MessageSize = 10040,
        ProtocolType = 10041, ProtocolOption = 10042, ProtocolNotSupported = 10043, SocketNotSupported = 10044,
        OperationNotSupported = 10045, ProtocolFamilyNotSupported = 10046, AddressFamilyNotSupported = 10047,
        AddressAlreadyInUse = 10048, AddressNotAvailable = 10049, NetworkDown = 10050, NetworkUnreachable = 10051,
        NetworkReset = 10052, ConnectionAborted = 10053, ConnectionReset = 10054, NoBufferSpaceAvailable = 10055,
        IsConnected = 10056, NotConnected = 10057, Shutdown = 10058, TimedOut = 10060, ConnectionRefused = 10061,
        HostDown = 10064, HostUnreachable = 10065, ProcessLimit = 10067, SystemNotReady = 10091,
        VersionNotSupported = 10092, NotInitialized = 10093, Disconnecting = 10101, TypeNotFound = 10109,
        HostNotFound = 11001, TryAgain = 11002, NoRecovery = 11003, NoData = 11004, IOPending = 997,
        OperationAborted = 995
    }

    public class SocketException : System.ComponentModel.Win32Exception
    {
        public SocketException() : this(Winsock.WSAGetLastError()) { }
        public SocketException(int errorCode) : base(errorCode, Texte(errorCode)) { }

        public override int ErrorCode { get { return NativeErrorCode; } }
        public SocketError SocketErrorCode { get { return (SocketError)NativeErrorCode; } }

        // Textes rédigés par Winlux.
        private static new string Texte(int code)
        {
            switch (code)
            {
                case 10013: return "Access to the socket was refused.";
                case 10035: return "The socket operation would block.";
                case 10048: return "The address is already in use.";
                case 10049: return "The requested address is not valid here.";
                case 10050: case 10051: return "The network cannot be reached.";
                case 10053: return "The connection was aborted by this computer.";
                case 10054: return "The connection was reset by the remote host.";
                case 10057: return "The socket is not connected.";
                case 10060: return "The connection timed out.";
                case 10061: return "The remote host refused the connection.";
                case 10065: return "The remote host cannot be reached.";
                case 11001: return "The host name was not found.";
                case 11002: return "The name server did not answer in time; try again.";
                default: return "Socket error " + code + ".";
            }
        }
    }

    // Appels Winsock du ws2_32 de Winlux.
    internal static class Winsock
    {
        [DllImport("ws2_32.dll")] internal static extern int WSAStartup(ushort version, IntPtr data);
        [DllImport("ws2_32.dll")] internal static extern int WSAGetLastError();
        [DllImport("ws2_32.dll")] internal static extern IntPtr socket(int af, int type, int protocol);
        [DllImport("ws2_32.dll")] internal static extern int closesocket(IntPtr s);
        [DllImport("ws2_32.dll")] internal static extern int connect(IntPtr s, IntPtr name, int namelen);
        [DllImport("ws2_32.dll")] internal static extern int bind(IntPtr s, IntPtr name, int namelen);
        [DllImport("ws2_32.dll")] internal static extern int listen(IntPtr s, int backlog);
        [DllImport("ws2_32.dll")] internal static extern IntPtr accept(IntPtr s, IntPtr addr, IntPtr addrlen);
        [DllImport("ws2_32.dll")] internal static extern int send(IntPtr s, IntPtr buf, int len, int flags);
        [DllImport("ws2_32.dll")] internal static extern int recv(IntPtr s, IntPtr buf, int len, int flags);
        [DllImport("ws2_32.dll")] internal static extern int shutdown(IntPtr s, int how);
        [DllImport("ws2_32.dll")] internal static extern int setsockopt(IntPtr s, int level, int name, IntPtr val, int len);
        [DllImport("ws2_32.dll")] internal static extern int getsockname(IntPtr s, IntPtr name, IntPtr namelen);
        [DllImport("ws2_32.dll")] internal static extern int getpeername(IntPtr s, IntPtr name, IntPtr namelen);
        [DllImport("ws2_32.dll")] internal static extern int ioctlsocket(IntPtr s, int cmd, IntPtr argp);
        [DllImport("ws2_32.dll")] internal static extern int select(int nfds, IntPtr readfds, IntPtr writefds, IntPtr exceptfds, IntPtr timeout);
        [DllImport("ws2_32.dll", CharSet = CharSet.Unicode)] internal static extern int GetAddrInfoW(string node, string service, IntPtr hints, IntPtr result);
        [DllImport("ws2_32.dll")] internal static extern void FreeAddrInfoW(IntPtr info);
        [DllImport("ws2_32.dll")] internal static extern int GetHostNameW(IntPtr name, int len);

        private static bool s_pret;

        internal static void Demarrer()
        {
            if (s_pret) return;
            IntPtr d = Marshal.AllocHGlobal(512);
            try { WSAStartup(0x0202, d); }
            finally { Marshal.FreeHGlobal(d); }
            s_pret = true;
        }

        internal static readonly IntPtr Invalide = new IntPtr(-1);

        // sockaddr_in (16 octets) ou sockaddr_in6 (28 octets) d'un point d'accès.
        internal static IntPtr Adresse(IPEndPoint ep, out int longueur)
        {
            byte[] octets = ep.Address.GetAddressBytes();
            longueur = octets.Length == 4 ? 16 : 28;
            IntPtr p = Marshal.AllocHGlobal(28);
            for (int i = 0; i < 28; i++) Marshal.WriteByte(p, i, 0);
            Marshal.WriteInt16(p, 0, (short)(octets.Length == 4 ? 2 : 23));
            Marshal.WriteByte(p, 2, (byte)(ep.Port >> 8));
            Marshal.WriteByte(p, 3, (byte)ep.Port);
            if (octets.Length == 4) Marshal.Copy(octets, 0, p + 4, 4);
            else { Marshal.Copy(octets, 0, p + 8, 16); Marshal.WriteInt32(p, 24, (int)ep.Address.ScopeId); }
            return p;
        }

        internal static IPEndPoint LireAdresse(IntPtr p)
        {
            int famille = Marshal.ReadInt16(p, 0);
            int port = (Marshal.ReadByte(p, 2) << 8) | Marshal.ReadByte(p, 3);
            byte[] octets = new byte[famille == 23 ? 16 : 4];
            Marshal.Copy(p + (famille == 23 ? 8 : 4), octets, 0, octets.Length);
            IPAddress a = famille == 23 ? new IPAddress(octets, (uint)Marshal.ReadInt32(p, 24)) : new IPAddress(octets);
            return new IPEndPoint(a, port);
        }

        internal static IPEndPoint Nom(IntPtr s, bool pair)
        {
            IntPtr p = Marshal.AllocHGlobal(28);
            IntPtr l = Marshal.AllocHGlobal(4);
            try
            {
                Marshal.WriteInt32(l, 28);
                int r = pair ? getpeername(s, p, l) : getsockname(s, p, l);
                return r != 0 ? null : LireAdresse(p);
            }
            finally { Marshal.FreeHGlobal(p); Marshal.FreeHGlobal(l); }
        }
    }

    public class Socket : IDisposable
    {
        private IntPtr _s;
        private readonly AddressFamily _famille;
        private readonly SocketType _type;
        private readonly ProtocolType _protocole;
        private bool _connecte, _bloquant = true, _ecoute;
        private int _delaiReception, _delaiEnvoi;

        public Socket(SocketType socketType, ProtocolType protocolType) : this(socketType, protocolType, true) { }

        public Socket(AddressFamily addressFamily, SocketType socketType, ProtocolType protocolType)
        {
            Winsock.Demarrer();
            _famille = addressFamily;
            _type = socketType;
            _protocole = protocolType;
            _s = Winsock.socket((int)addressFamily, (int)socketType, (int)protocolType);
            if (_s == Winsock.Invalide) throw new SocketException();
        }

        // Learn « Socket(SocketType, ProtocolType) » : une prise IPv6 en
        // double pile.
        private Socket(SocketType socketType, ProtocolType protocolType, bool doublePile)
            : this(AddressFamily.InterNetworkV6, socketType, protocolType)
        {
            try { DualMode = true; } catch (SocketException) { }
        }

        private Socket(IntPtr s, Socket parent)
        {
            _s = s;
            _famille = parent._famille;
            _type = parent._type;
            _protocole = parent._protocole;
            _connecte = true;
        }

        public AddressFamily AddressFamily { get { return _famille; } }
        public SocketType SocketType { get { return _type; } }
        public ProtocolType ProtocolType { get { return _protocole; } }
        public IntPtr Handle { get { return _s; } }
        public bool Connected { get { return _connecte; } }
        public bool IsBound { get { return LocalEndPoint != null && ((IPEndPoint)LocalEndPoint).Port != 0; } }
        public EndPoint LocalEndPoint { get { Verifier(); return Winsock.Nom(_s, false); } }
        public EndPoint RemoteEndPoint { get { Verifier(); return _connecte ? Winsock.Nom(_s, true) : null; } }
        public bool ExclusiveAddressUse { get; set; }
        // IPV6_V6ONLY (niveau IPPROTO_IPV6) : faux pour joindre aussi IPv4.
        public bool DualMode
        {
            get { return _double; }
            set
            {
                if (_famille != AddressFamily.InterNetworkV6) throw new NotSupportedException("This protocol version is not supported.");
                OptionEntiere(41, 27, value ? 0 : 1);
                _double = value;
            }
        }
        private bool _double;
        public int ReceiveBufferSize { get; set; }
        public int SendBufferSize { get; set; }
        public LingerOption LingerState { get; set; }

        public bool NoDelay
        {
            get { return false; }
            set { OptionEntiere(6, 1, value ? 1 : 0); } // IPPROTO_TCP, TCP_NODELAY
        }

        public int ReceiveTimeout
        {
            get { return _delaiReception; }
            set { _delaiReception = value; OptionEntiere(0xFFFF, 0x1006, value < 0 ? 0 : value); } // SO_RCVTIMEO
        }

        public int SendTimeout
        {
            get { return _delaiEnvoi; }
            set { _delaiEnvoi = value; OptionEntiere(0xFFFF, 0x1005, value < 0 ? 0 : value); } // SO_SNDTIMEO
        }

        public bool Blocking
        {
            get { return _bloquant; }
            set
            {
                IntPtr v = Marshal.AllocHGlobal(4);
                try
                {
                    Marshal.WriteInt32(v, value ? 0 : 1);
                    if (Winsock.ioctlsocket(_s, unchecked((int)0x8004667E), v) != 0) throw new SocketException(); // FIONBIO
                    _bloquant = value;
                }
                finally { Marshal.FreeHGlobal(v); }
            }
        }

        public int Available
        {
            get
            {
                Verifier();
                IntPtr v = Marshal.AllocHGlobal(4);
                try
                {
                    Marshal.WriteInt32(v, 0);
                    if (Winsock.ioctlsocket(_s, 0x4004667F, v) != 0) throw new SocketException(); // FIONREAD
                    return Marshal.ReadInt32(v);
                }
                finally { Marshal.FreeHGlobal(v); }
            }
        }

        private void Verifier() { if (_s == IntPtr.Zero) throw new ObjectDisposedException(GetType().FullName); }

        private void OptionEntiere(int niveau, int nom, int valeur)
        {
            Verifier();
            IntPtr v = Marshal.AllocHGlobal(4);
            try
            {
                Marshal.WriteInt32(v, valeur);
                if (Winsock.setsockopt(_s, niveau, nom, v, 4) != 0) throw new SocketException();
            }
            finally { Marshal.FreeHGlobal(v); }
        }

        public void SetSocketOption(SocketOptionLevel optionLevel, SocketOptionName optionName, int optionValue) { OptionEntiere((int)optionLevel, (int)optionName, optionValue); }
        public void SetSocketOption(SocketOptionLevel optionLevel, SocketOptionName optionName, bool optionValue) { OptionEntiere((int)optionLevel, (int)optionName, optionValue ? 1 : 0); }

        private IPEndPoint Point(EndPoint ep)
        {
            IPEndPoint ip = ep as IPEndPoint;
            if (ip == null) throw new ArgumentException("Only IP end points are supported.", "remoteEP");
            // Une prise IPv6 joint une adresse IPv4 sous sa forme ::ffff:a.b.c.d.
            if (_famille == AddressFamily.InterNetworkV6 && ip.AddressFamily == AddressFamily.InterNetwork)
                return new IPEndPoint(ip.Address.MapToIPv6(), ip.Port);
            return ip;
        }

        public void Bind(EndPoint localEP)
        {
            Verifier();
            if (localEP == null) throw new ArgumentNullException("localEP");
            if (ExclusiveAddressUse) { try { OptionEntiere(0xFFFF, ~4, 1); } catch (SocketException) { } } // SO_EXCLUSIVEADDRUSE
            int l;
            IntPtr a = Winsock.Adresse(Point(localEP), out l);
            try { if (Winsock.bind(_s, a, l) != 0) throw new SocketException(); }
            finally { Marshal.FreeHGlobal(a); }
        }

        public void Listen(int backlog)
        {
            Verifier();
            if (Winsock.listen(_s, backlog) != 0) throw new SocketException();
            _ecoute = true;
        }

        public Socket Accept()
        {
            Verifier();
            if (!_ecoute) throw new InvalidOperationException("You must call the Listen method before performing this operation.");
            IntPtr s = Winsock.accept(_s, IntPtr.Zero, IntPtr.Zero);
            if (s == Winsock.Invalide) throw new SocketException();
            return new Socket(s, this);
        }

        public void Connect(EndPoint remoteEP)
        {
            Verifier();
            if (remoteEP == null) throw new ArgumentNullException("remoteEP");
            if (_ecoute) throw new InvalidOperationException("You may not perform this operation after calling the Listen method.");
            int l;
            IntPtr a = Winsock.Adresse(Point(remoteEP), out l);
            try { if (Winsock.connect(_s, a, l) != 0) throw new SocketException(); }
            finally { Marshal.FreeHGlobal(a); }
            _connecte = true;
        }

        public void Connect(IPAddress address, int port) { Connect(new IPEndPoint(address, port)); }

        public void Connect(string host, int port)
        {
            if (host == null) throw new ArgumentNullException("host");
            Connect(Dns.GetHostAddresses(host), port);
        }

        public void Connect(IPAddress[] addresses, int port)
        {
            if (addresses == null) throw new ArgumentNullException("addresses");
            SocketException derniere = null;
            foreach (IPAddress a in addresses)
            {
                if (_famille == AddressFamily.InterNetwork && a.AddressFamily != AddressFamily.InterNetwork) continue;
                try { Connect(new IPEndPoint(a, port)); return; }
                catch (SocketException e) { derniere = e; }
            }
            throw derniere ?? new SocketException(10049);
        }

        public int Send(byte[] buffer) { return Send(buffer, 0, buffer == null ? 0 : buffer.Length, SocketFlags.None); }
        public int Send(byte[] buffer, SocketFlags socketFlags) { return Send(buffer, 0, buffer == null ? 0 : buffer.Length, socketFlags); }
        public int Send(byte[] buffer, int size, SocketFlags socketFlags) { return Send(buffer, 0, size, socketFlags); }

        public int Send(byte[] buffer, int offset, int size, SocketFlags socketFlags)
        {
            Verifier();
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || size < 0 || offset + size > buffer.Length) throw new ArgumentOutOfRangeException("offset");
            if (size == 0) return 0;
            IntPtr t = Marshal.AllocHGlobal(size);
            try
            {
                Marshal.Copy(buffer, offset, t, size);
                int total = 0;
                while (total < size)
                {
                    int n = Winsock.send(_s, t + total, size - total, (int)socketFlags);
                    if (n < 0) throw new SocketException();
                    total += n;
                }
                return total;
            }
            finally { Marshal.FreeHGlobal(t); }
        }

        public int Receive(byte[] buffer) { return Receive(buffer, 0, buffer == null ? 0 : buffer.Length, SocketFlags.None); }
        public int Receive(byte[] buffer, SocketFlags socketFlags) { return Receive(buffer, 0, buffer == null ? 0 : buffer.Length, socketFlags); }
        public int Receive(byte[] buffer, int size, SocketFlags socketFlags) { return Receive(buffer, 0, size, socketFlags); }

        public int Receive(byte[] buffer, int offset, int size, SocketFlags socketFlags)
        {
            Verifier();
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (offset < 0 || size < 0 || offset + size > buffer.Length) throw new ArgumentOutOfRangeException("offset");
            if (size == 0) return 0;
            IntPtr t = Marshal.AllocHGlobal(size);
            try
            {
                int n = Winsock.recv(_s, t, size, (int)socketFlags);
                if (n < 0) throw new SocketException();
                if (n > 0) Marshal.Copy(t, buffer, offset, n);
                return n;
            }
            finally { Marshal.FreeHGlobal(t); }
        }

        // Learn « Socket.Poll » : microSeconds, -1 pour une attente sans fin.
        public bool Poll(int microSeconds, SelectMode mode)
        {
            Verifier();
            IntPtr ens = Marshal.AllocHGlobal(16); // fd_set : fd_count puis un SOCKET
            IntPtr delai = Marshal.AllocHGlobal(8);
            try
            {
                Marshal.WriteInt64(ens, 0, 1);
                Marshal.WriteIntPtr(ens, 8, _s);
                if (microSeconds >= 0)
                {
                    Marshal.WriteInt32(delai, 0, microSeconds / 1000000);
                    Marshal.WriteInt32(delai, 4, microSeconds % 1000000);
                }
                int r = Winsock.select(0, mode == SelectMode.SelectRead ? ens : IntPtr.Zero, mode == SelectMode.SelectWrite ? ens : IntPtr.Zero,
                    mode == SelectMode.SelectError ? ens : IntPtr.Zero, microSeconds >= 0 ? delai : IntPtr.Zero);
                if (r < 0) throw new SocketException();
                return r > 0;
            }
            finally { Marshal.FreeHGlobal(ens); Marshal.FreeHGlobal(delai); }
        }

        public void Shutdown(SocketShutdown how)
        {
            Verifier();
            if (Winsock.shutdown(_s, (int)how) != 0) throw new SocketException();
        }

        public void Close() { Dispose(); }
        public void Close(int timeout) { Dispose(); }

        public void Dispose()
        {
            Dispose(true);
            GC.SuppressFinalize(this);
        }

        protected virtual void Dispose(bool disposing)
        {
            if (_s == IntPtr.Zero) return;
            Winsock.closesocket(_s);
            _s = IntPtr.Zero;
            _connecte = false;
        }

        ~Socket() { Dispose(false); }
    }

    public enum SocketOptionLevel { IP = 0, Tcp = 6, Udp = 17, IPv6 = 41, Socket = 0xFFFF }

    public enum SocketOptionName
    {
        Debug = 1, AcceptConnection = 2, ReuseAddress = 4, KeepAlive = 8, DontRoute = 16, Broadcast = 32,
        UseLoopback = 64, Linger = 128, OutOfBandInline = 256, DontLinger = -129, ExclusiveAddressUse = -5,
        SendBuffer = 0x1001, ReceiveBuffer = 0x1002, SendLowWater = 0x1003, ReceiveLowWater = 0x1004,
        SendTimeout = 0x1005, ReceiveTimeout = 0x1006, Error = 0x1007, Type = 0x1008, NoDelay = 1
    }

    public class LingerOption
    {
        public LingerOption(bool enable, int seconds) { Enabled = enable; LingerTime = seconds; }
        public bool Enabled { get; set; }
        public int LingerTime { get; set; }
    }

    public class NetworkStream : Stream
    {
        private readonly Socket _prise;
        private readonly bool _proprietaire;
        private bool _ferme;

        public NetworkStream(Socket socket) : this(socket, FileAccess.ReadWrite, false) { }
        public NetworkStream(Socket socket, bool ownsSocket) : this(socket, FileAccess.ReadWrite, ownsSocket) { }
        public NetworkStream(Socket socket, FileAccess access) : this(socket, access, false) { }

        public NetworkStream(Socket socket, FileAccess access, bool ownsSocket)
        {
            if (socket == null) throw new ArgumentNullException("socket");
            if (!socket.Connected) throw new IOException("The operation is not allowed on non-connected sockets.");
            _prise = socket;
            _proprietaire = ownsSocket;
            Readable = (access & FileAccess.Read) != 0;
            Writeable = (access & FileAccess.Write) != 0;
        }

        protected bool Readable { get; set; }
        protected bool Writeable { get; set; }
        protected Socket Socket { get { return _prise; } }
        public override bool CanRead { get { return !_ferme && Readable; } }
        public override bool CanWrite { get { return !_ferme && Writeable; } }
        public override bool CanSeek { get { return false; } }
        public override bool CanTimeout { get { return true; } }
        public virtual bool DataAvailable { get { return _prise.Available > 0; } }
        public override int ReadTimeout { get { int t = _prise.ReceiveTimeout; return t == 0 ? -1 : t; } set { _prise.ReceiveTimeout = value < 0 ? 0 : value; } }
        public override int WriteTimeout { get { int t = _prise.SendTimeout; return t == 0 ? -1 : t; } set { _prise.SendTimeout = value < 0 ? 0 : value; } }
        public override long Length { get { throw new NotSupportedException(); } }
        public override long Position { get { throw new NotSupportedException(); } set { throw new NotSupportedException(); } }
        public override long Seek(long offset, SeekOrigin origin) { throw new NotSupportedException(); }
        public override void SetLength(long value) { throw new NotSupportedException(); }
        public override void Flush() { }

        public override int Read(byte[] buffer, int offset, int size)
        {
            if (_ferme) throw new ObjectDisposedException(GetType().FullName);
            try { return _prise.Receive(buffer, offset, size, SocketFlags.None); }
            catch (SocketException e) { throw new IOException("Unable to read data from the transport connection: " + e.Message, e); }
        }

        public override void Write(byte[] buffer, int offset, int size)
        {
            if (_ferme) throw new ObjectDisposedException(GetType().FullName);
            try { _prise.Send(buffer, offset, size, SocketFlags.None); }
            catch (SocketException e) { throw new IOException("Unable to write data to the transport connection: " + e.Message, e); }
        }

        protected override void Dispose(bool disposing)
        {
            if (_ferme) return;
            _ferme = true;
            if (_proprietaire) _prise.Dispose();
            base.Dispose(disposing);
        }
    }

    public class TcpClient : IDisposable
    {
        private Socket _prise;
        private NetworkStream _flux;
        private readonly AddressFamily _famille;

        public TcpClient() : this(AddressFamily.InterNetwork) { }

        public TcpClient(AddressFamily family)
        {
            _famille = family;
            _prise = new Socket(family, SocketType.Stream, ProtocolType.Tcp);
        }

        public TcpClient(IPEndPoint localEP) : this(localEP == null ? AddressFamily.InterNetwork : localEP.AddressFamily)
        {
            if (localEP == null) throw new ArgumentNullException("localEP");
            _prise.Bind(localEP);
        }

        public TcpClient(string hostname, int port) : this(AddressFamily.InterNetwork) { Connect(hostname, port); }

        internal TcpClient(Socket accepte) { _prise = accepte; _famille = accepte.AddressFamily; }

        public Socket Client { get { return _prise; } set { _prise = value; } }
        public bool Connected { get { return _prise != null && _prise.Connected; } }
        public int Available { get { return _prise.Available; } }
        protected bool Active { get; set; }
        public bool ExclusiveAddressUse { get { return _prise.ExclusiveAddressUse; } set { _prise.ExclusiveAddressUse = value; } }
        public bool NoDelay { get { return _prise.NoDelay; } set { _prise.NoDelay = value; } }
        public int ReceiveTimeout { get { return _prise.ReceiveTimeout; } set { _prise.ReceiveTimeout = value; } }
        public int SendTimeout { get { return _prise.SendTimeout; } set { _prise.SendTimeout = value; } }
        public int ReceiveBufferSize { get { return _prise.ReceiveBufferSize; } set { _prise.ReceiveBufferSize = value; } }
        public int SendBufferSize { get { return _prise.SendBufferSize; } set { _prise.SendBufferSize = value; } }
        public LingerOption LingerState { get { return _prise.LingerState; } set { _prise.LingerState = value; } }

        public void Connect(string hostname, int port)
        {
            if (hostname == null) throw new ArgumentNullException("hostname");
            _prise.Connect(Dns.GetHostAddresses(hostname), port);
            Active = true;
        }

        public void Connect(IPAddress address, int port) { _prise.Connect(address, port); Active = true; }
        public void Connect(IPEndPoint remoteEP) { _prise.Connect(remoteEP); Active = true; }
        public void Connect(IPAddress[] ipAddresses, int port) { _prise.Connect(ipAddresses, port); Active = true; }

        public NetworkStream GetStream()
        {
            if (_prise == null) throw new ObjectDisposedException(GetType().FullName);
            if (!_prise.Connected) throw new InvalidOperationException("The operation is not allowed on non-connected sockets.");
            return _flux ?? (_flux = new NetworkStream(_prise, true));
        }

        public void Close() { Dispose(); }

        public void Dispose() { Dispose(true); }

        protected virtual void Dispose(bool disposing)
        {
            if (_flux != null) { _flux.Dispose(); _flux = null; }
            if (_prise != null) { _prise.Dispose(); _prise = null; }
        }
    }

    public class TcpListener
    {
        private readonly IPEndPoint _point;
        private Socket _prise;
        private bool _actif;
        private bool _exclusif;

        public TcpListener(IPEndPoint localEP)
        {
            if (localEP == null) throw new ArgumentNullException("localEP");
            _point = localEP;
        }

        public TcpListener(IPAddress localaddr, int port) : this(new IPEndPoint(localaddr, port)) { }
        public TcpListener(int port) : this(IPAddress.Any, port) { }

        public static TcpListener Create(int port) { return new TcpListener(IPAddress.IPv6Any, port) { }; }

        public Socket Server { get { if (_prise == null) _prise = new Socket(_point.AddressFamily, SocketType.Stream, ProtocolType.Tcp); return _prise; } }
        protected bool Active { get { return _actif; } }
        public EndPoint LocalEndpoint { get { return _actif ? _prise.LocalEndPoint : _point; } }

        public bool ExclusiveAddressUse
        {
            get { return _exclusif; }
            set
            {
                if (_actif) throw new InvalidOperationException("The TcpListener must not be listening before performing this operation.");
                _exclusif = value;
            }
        }

        public void Start() { Start(int.MaxValue); }

        public void Start(int backlog)
        {
            if (_actif) return;
            Socket s = Server;
            s.ExclusiveAddressUse = _exclusif;
            s.Bind(_point);
            s.Listen(backlog == int.MaxValue ? 128 : backlog);
            _actif = true;
        }

        public void Stop()
        {
            if (_prise != null) _prise.Dispose();
            _prise = null;
            _actif = false;
        }

        private void Actif() { if (!_actif) throw new InvalidOperationException("Not listening. You must call the Start() method before calling this method."); }

        public bool Pending() { Actif(); return _prise.Poll(0, SelectMode.SelectRead); }
        public Socket AcceptSocket() { Actif(); return _prise.Accept(); }
        public TcpClient AcceptTcpClient() { Actif(); return new TcpClient(_prise.Accept()); }
    }
}

namespace System.Net
{
    public abstract class EndPoint
    {
        public virtual AddressFamily AddressFamily { get { throw new NotImplementedException(); } }
    }

    public class IPAddress
    {
        private readonly byte[] _octets;
        private uint _portee;

        public static readonly IPAddress Any = new IPAddress(new byte[] { 0, 0, 0, 0 });
        public static readonly IPAddress Loopback = new IPAddress(new byte[] { 127, 0, 0, 1 });
        public static readonly IPAddress Broadcast = new IPAddress(new byte[] { 255, 255, 255, 255 });
        public static readonly IPAddress None = Broadcast;
        public static readonly IPAddress IPv6Any = new IPAddress(new byte[16]);
        public static readonly IPAddress IPv6Loopback = new IPAddress(new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1 });
        public static readonly IPAddress IPv6None = IPv6Any;

        // Learn : l'entier est en ordre réseau lu comme un entier machine
        // (petit-boutiste) : 0x0100007F est 127.0.0.1.
        public IPAddress(long newAddress)
        {
            if (newAddress < 0 || newAddress > 0xFFFFFFFFL) throw new ArgumentOutOfRangeException("newAddress");
            _octets = new byte[] { (byte)newAddress, (byte)(newAddress >> 8), (byte)(newAddress >> 16), (byte)(newAddress >> 24) };
        }

        public IPAddress(byte[] address)
        {
            if (address == null) throw new ArgumentNullException("address");
            if (address.Length != 4 && address.Length != 16) throw new ArgumentException("An invalid IP address was specified.", "address");
            _octets = (byte[])address.Clone();
        }

        public IPAddress(byte[] address, long scopeid) : this(address)
        {
            if (address.Length != 16) throw new ArgumentException("An invalid IP address was specified.", "address");
            _portee = (uint)scopeid;
        }

        public AddressFamily AddressFamily { get { return _octets.Length == 4 ? AddressFamily.InterNetwork : AddressFamily.InterNetworkV6; } }
        public long ScopeId { get { return _portee; } set { _portee = (uint)value; } }
        public byte[] GetAddressBytes() { return (byte[])_octets.Clone(); }

        [Obsolete("This property has been deprecated. Use IPAddress.Equals or GetAddressBytes instead.")]
        public long Address { get { return _octets.Length == 4 ? (long)(uint)(_octets[0] | (_octets[1] << 8) | (_octets[2] << 16) | (_octets[3] << 24)) : 0; } set { } }

        public bool IsIPv4MappedToIPv6
        {
            get
            {
                if (_octets.Length != 16) return false;
                for (int i = 0; i < 10; i++) if (_octets[i] != 0) return false;
                return _octets[10] == 0xFF && _octets[11] == 0xFF;
            }
        }

        public bool IsIPv6LinkLocal { get { return _octets.Length == 16 && _octets[0] == 0xFE && (_octets[1] & 0xC0) == 0x80; } }
        public bool IsIPv6Multicast { get { return _octets.Length == 16 && _octets[0] == 0xFF; } }

        public IPAddress MapToIPv6()
        {
            if (_octets.Length == 16) return this;
            byte[] b = new byte[16];
            b[10] = b[11] = 0xFF;
            Array.Copy(_octets, 0, b, 12, 4);
            return new IPAddress(b);
        }

        public IPAddress MapToIPv4()
        {
            if (_octets.Length == 4) return this;
            byte[] b = new byte[4];
            Array.Copy(_octets, 12, b, 0, 4);
            return new IPAddress(b);
        }

        public static bool IsLoopback(IPAddress address)
        {
            if (address == null) throw new ArgumentNullException("address");
            if (address._octets.Length == 4) return address._octets[0] == 127;
            if (address.IsIPv4MappedToIPv6) return address._octets[12] == 127;
            return address.Equals(IPv6Loopback);
        }

        public static short HostToNetworkOrder(short host) { return (short)(((host & 0xFF) << 8) | ((host >> 8) & 0xFF)); }
        public static int HostToNetworkOrder(int host) { return (int)(((uint)HostToNetworkOrder((short)host) & 0xFFFF) << 16 | ((uint)HostToNetworkOrder((short)(host >> 16)) & 0xFFFF)); }
        public static long HostToNetworkOrder(long host) { return (long)(((ulong)(uint)HostToNetworkOrder((int)host) << 32) | (uint)HostToNetworkOrder((int)(host >> 32))); }
        public static short NetworkToHostOrder(short network) { return HostToNetworkOrder(network); }
        public static int NetworkToHostOrder(int network) { return HostToNetworkOrder(network); }
        public static long NetworkToHostOrder(long network) { return HostToNetworkOrder(network); }

        public static IPAddress Parse(string ipString)
        {
            if (ipString == null) throw new ArgumentNullException("ipString");
            IPAddress a;
            if (!TryParse(ipString, out a)) throw new FormatException("An invalid IP address was specified.");
            return a;
        }

        public static bool TryParse(string ipString, out IPAddress address)
        {
            address = null;
            if (ipString == null) return false;
            string s = ipString.Trim();
            if (s.StartsWith("[", StringComparison.Ordinal))
            {
                int f = s.IndexOf(']');
                if (f < 0) return false;
                s = s.Substring(1, f - 1);
            }
            if (s.IndexOf(':') >= 0) return LireV6(s, out address);
            return LireV4(s, out address);
        }

        // Forme pointée a.b.c.d ; comme le documente Learn, a.b.c et a.b
        // (dernier nombre sur les octets restants) et les entiers seuls.
        private static bool LireV4(string s, out IPAddress address)
        {
            address = null;
            string[] p = s.Split('.');
            if (p.Length < 1 || p.Length > 4) return false;
            long[] v = new long[p.Length];
            for (int i = 0; i < p.Length; i++)
            {
                string t = p[i];
                if (t.Length == 0) return false;
                long n = 0;
                int b = 10, d = 0;
                if (t.Length > 1 && t[0] == '0' && (t[1] == 'x' || t[1] == 'X')) { b = 16; d = 2; }
                else if (t.Length > 1 && t[0] == '0') { b = 8; d = 1; }
                if (d >= t.Length && b == 16) return false;
                for (int j = d; j < t.Length; j++)
                {
                    int c = Uri.FromHex(t[j]);
                    if (!Uri.IsHexDigit(t[j]) || c >= b) return false;
                    n = n * b + c;
                    if (n > 0xFFFFFFFFL) return false;
                }
                v[i] = n;
            }
            long r;
            switch (p.Length)
            {
                case 1: r = v[0]; break;
                case 2: if (v[0] > 255 || v[1] > 0xFFFFFF) return false; r = (v[0] << 24) | v[1]; break;
                case 3: if (v[0] > 255 || v[1] > 255 || v[2] > 0xFFFF) return false; r = (v[0] << 24) | (v[1] << 16) | v[2]; break;
                default:
                    for (int i = 0; i < 4; i++) if (v[i] > 255) return false;
                    r = (v[0] << 24) | (v[1] << 16) | (v[2] << 8) | v[3];
                    break;
            }
            address = new IPAddress(new byte[] { (byte)(r >> 24), (byte)(r >> 16), (byte)(r >> 8), (byte)r });
            return true;
        }

        // RFC 4291 §2.2 : groupes hexadécimaux, « :: », IPv4 final, %portée.
        private static bool LireV6(string s, out IPAddress address)
        {
            address = null;
            long portee = 0;
            int pc = s.IndexOf('%');
            if (pc >= 0)
            {
                if (!long.TryParse(s.Substring(pc + 1), out portee)) portee = 0;
                s = s.Substring(0, pc);
            }
            int dd = s.IndexOf("::", StringComparison.Ordinal);
            if (dd >= 0 && s.IndexOf("::", dd + 1, StringComparison.Ordinal) >= 0) return false;
            List<int> avant = new List<int>(), apres = new List<int>();
            string gauche = dd >= 0 ? s.Substring(0, dd) : s;
            string droite = dd >= 0 ? s.Substring(dd + 2) : "";
            if (!Groupes(gauche, avant, dd < 0 || droite.Length == 0)) return false;
            if (dd >= 0 && !Groupes(droite, apres, true)) return false;
            int total = avant.Count + apres.Count;
            if (dd < 0 ? total != 8 : total > 7) return false;
            byte[] b = new byte[16];
            for (int i = 0; i < avant.Count; i++) { b[2 * i] = (byte)(avant[i] >> 8); b[2 * i + 1] = (byte)avant[i]; }
            for (int i = 0; i < apres.Count; i++) { int k = 8 - apres.Count + i; b[2 * k] = (byte)(apres[i] >> 8); b[2 * k + 1] = (byte)apres[i]; }
            address = new IPAddress(b, portee);
            return true;
        }

        private static bool Groupes(string s, List<int> l, bool v4Permis)
        {
            if (s.Length == 0) return true;
            string[] p = s.Split(':');
            for (int i = 0; i < p.Length; i++)
            {
                string t = p[i];
                if (i == p.Length - 1 && v4Permis && t.IndexOf('.') >= 0)
                {
                    IPAddress v4;
                    if (!LireV4(t, out v4) || t.Split('.').Length != 4) return false;
                    byte[] o = v4._octets;
                    l.Add((o[0] << 8) | o[1]);
                    l.Add((o[2] << 8) | o[3]);
                    continue;
                }
                if (t.Length == 0 || t.Length > 4) return false;
                int n = 0;
                for (int j = 0; j < t.Length; j++)
                {
                    if (!Uri.IsHexDigit(t[j])) return false;
                    n = n * 16 + Uri.FromHex(t[j]);
                }
                l.Add(n);
            }
            return true;
        }

        // RFC 5952 : minuscules, zéros de tête retirés, la plus longue suite
        // de groupes nuls (au moins deux) remplacée par « :: ».
        public override string ToString()
        {
            if (_octets.Length == 4) return _octets[0] + "." + _octets[1] + "." + _octets[2] + "." + _octets[3];
            int[] g = new int[8];
            for (int i = 0; i < 8; i++) g[i] = (_octets[2 * i] << 8) | _octets[2 * i + 1];
            int meilleur = -1, longueur = 0;
            for (int i = 0; i < 8;)
            {
                if (g[i] != 0) { i++; continue; }
                int j = i;
                while (j < 8 && g[j] == 0) j++;
                if (j - i > longueur && j - i >= 2) { meilleur = i; longueur = j - i; }
                i = j;
            }
            StringBuilder sb = new StringBuilder();
            bool v4 = IsIPv4MappedToIPv6;
            int fin = v4 ? 6 : 8;
            for (int i = 0; i < fin; i++)
            {
                if (i == meilleur) { sb.Append("::"); i += longueur - 1; continue; }
                if (sb.Length > 0 && sb[sb.Length - 1] != ':') sb.Append(':');
                sb.Append(g[i].ToString("x"));
            }
            if (v4)
            {
                if (sb[sb.Length - 1] != ':') sb.Append(':');
                sb.Append(_octets[12]).Append('.').Append(_octets[13]).Append('.').Append(_octets[14]).Append('.').Append(_octets[15]);
            }
            if (_portee != 0) sb.Append('%').Append(_portee);
            return sb.ToString();
        }

        public override bool Equals(object comparand)
        {
            IPAddress a = comparand as IPAddress;
            if (a == null || a._octets.Length != _octets.Length) return false;
            for (int i = 0; i < _octets.Length; i++) if (a._octets[i] != _octets[i]) return false;
            return a._portee == _portee;
        }

        public override int GetHashCode()
        {
            int h = 17;
            for (int i = 0; i < _octets.Length; i++) h = h * 31 + _octets[i];
            return h;
        }
    }

    public class IPEndPoint : EndPoint
    {
        public const int MinPort = 0;
        public const int MaxPort = 65535;
        private IPAddress _adresse;
        private int _port;

        public IPEndPoint(long address, int port) : this(new IPAddress(address), port) { }

        public IPEndPoint(IPAddress address, int port)
        {
            if (address == null) throw new ArgumentNullException("address");
            if (port < MinPort || port > MaxPort) throw new ArgumentOutOfRangeException("port");
            _adresse = address;
            _port = port;
        }

        public IPAddress Address { get { return _adresse; } set { _adresse = value; } }
        public int Port { get { return _port; } set { if (value < MinPort || value > MaxPort) throw new ArgumentOutOfRangeException("value"); _port = value; } }
        public override AddressFamily AddressFamily { get { return _adresse.AddressFamily; } }

        public override string ToString()
        {
            return _adresse.AddressFamily == AddressFamily.InterNetworkV6 ? "[" + _adresse + "]:" + _port : _adresse + ":" + _port;
        }

        public override bool Equals(object comparand)
        {
            IPEndPoint e = comparand as IPEndPoint;
            return e != null && e._port == _port && e._adresse.Equals(_adresse);
        }

        public override int GetHashCode() { return _adresse.GetHashCode() ^ _port; }
    }

    public class IPHostEntry
    {
        public string HostName { get; set; }
        public string[] Aliases { get; set; }
        public IPAddress[] AddressList { get; set; }
    }

    // Résolution par GetAddrInfoW de notre ws2_32.
    public static class Dns
    {
        public static string GetHostName()
        {
            Winsock.Demarrer();
            IntPtr t = Marshal.AllocHGlobal(512);
            try
            {
                if (Winsock.GetHostNameW(t, 256) != 0) throw new SocketException();
                return Marshal.PtrToStringUni(t);
            }
            finally { Marshal.FreeHGlobal(t); }
        }

        public static IPAddress[] GetHostAddresses(string hostNameOrAddress)
        {
            if (hostNameOrAddress == null) throw new ArgumentNullException("hostNameOrAddress");
            IPAddress a;
            if (IPAddress.TryParse(hostNameOrAddress, out a)) return new IPAddress[] { a };
            return Resoudre(hostNameOrAddress);
        }

        public static IPHostEntry GetHostEntry(string hostNameOrAddress)
        {
            if (hostNameOrAddress == null) throw new ArgumentNullException("hostNameOrAddress");
            IPAddress a;
            if (IPAddress.TryParse(hostNameOrAddress, out a)) return GetHostEntry(a);
            IPHostEntry e = new IPHostEntry();
            e.HostName = hostNameOrAddress;
            e.Aliases = new string[0];
            e.AddressList = Resoudre(hostNameOrAddress);
            return e;
        }

        public static IPHostEntry GetHostEntry(IPAddress address)
        {
            if (address == null) throw new ArgumentNullException("address");
            IPHostEntry e = new IPHostEntry();
            e.HostName = address.ToString();
            e.Aliases = new string[0];
            e.AddressList = new IPAddress[] { address };
            return e;
        }

        [Obsolete("Use GetHostEntry instead.")]
        public static IPHostEntry GetHostByName(string hostName) { return GetHostEntry(hostName); }
        [Obsolete("Use GetHostEntry instead.")]
        public static IPHostEntry Resolve(string hostName) { return GetHostEntry(hostName); }

        private static IPAddress[] Resoudre(string nom)
        {
            Winsock.Demarrer();
            IntPtr indices = Marshal.AllocHGlobal(48);
            IntPtr sortie = Marshal.AllocHGlobal(IntPtr.Size);
            try
            {
                for (int i = 0; i < 48; i++) Marshal.WriteByte(indices, i, 0);
                Marshal.WriteInt32(indices, 8, 1); // ai_socktype SOCK_STREAM : une entrée par adresse
                Marshal.WriteIntPtr(sortie, IntPtr.Zero);
                int r = Winsock.GetAddrInfoW(nom, null, indices, sortie);
                if (r != 0) throw new SocketException(r);
                IntPtr tete = Marshal.ReadIntPtr(sortie);
                List<IPAddress> l = new List<IPAddress>();
                for (IntPtr p = tete; p != IntPtr.Zero; p = Marshal.ReadIntPtr(p, 40))
                {
                    IntPtr adr = Marshal.ReadIntPtr(p, 32);
                    if (adr == IntPtr.Zero) continue;
                    IPAddress a = Winsock.LireAdresse(adr).Address;
                    if (!l.Contains(a)) l.Add(a);
                }
                Winsock.FreeAddrInfoW(tete);
                return l.ToArray();
            }
            finally { Marshal.FreeHGlobal(indices); Marshal.FreeHGlobal(sortie); }
        }
    }
}

namespace System.Net.NetworkInformation
{
    public enum IPStatus
    {
        Unknown = -1, Success = 0, DestinationNetworkUnreachable = 11002, DestinationHostUnreachable = 11003,
        DestinationProhibited = 11004, DestinationProtocolUnreachable = 11004, DestinationPortUnreachable = 11005,
        NoResources = 11006, BadOption = 11007, HardwareError = 11008, PacketTooBig = 11009, TimedOut = 11010,
        BadRoute = 11012, TtlExpired = 11013, TtlReassemblyTimeExceeded = 11014, ParameterProblem = 11015,
        SourceQuench = 11016, BadDestination = 11018, DestinationUnreachable = 11040, TimeExceeded = 11041,
        BadHeader = 11042, UnrecognizedNextHeader = 11043, IcmpError = 11044, DestinationScopeMismatch = 11045
    }

    public class PingOptions
    {
        public PingOptions() { Ttl = 128; }
        public PingOptions(int ttl, bool dontFragment)
        {
            if (ttl <= 0) throw new ArgumentOutOfRangeException("ttl");
            Ttl = ttl;
            DontFragment = dontFragment;
        }
        public int Ttl { get; set; }
        public bool DontFragment { get; set; }
    }

    public class PingReply
    {
        internal PingReply(IPStatus status, IPAddress address, long rtt, PingOptions options, byte[] buffer)
        {
            Status = status; Address = address; RoundtripTime = rtt; Options = options; Buffer = buffer;
        }
        public IPStatus Status { get; private set; }
        public IPAddress Address { get; private set; }
        public long RoundtripTime { get; private set; }
        public PingOptions Options { get; private set; }
        public byte[] Buffer { get; private set; }
    }

    public class PingException : InvalidOperationException
    {
        public PingException(string message) : base(message) { }
        public PingException(string message, Exception innerException) : base(message, innerException) { }
    }

    // Écho ICMP par IcmpSendEcho de notre iphlpapi (IPv4).
    public class Ping : System.ComponentModel.Component
    {
        [DllImport("iphlpapi.dll", SetLastError = true)] private static extern IntPtr IcmpCreateFile();
        [DllImport("iphlpapi.dll")] private static extern bool IcmpCloseHandle(IntPtr h);
        [DllImport("iphlpapi.dll", SetLastError = true)]
        private static extern int IcmpSendEcho(IntPtr h, int dest, IntPtr data, short size, IntPtr options, IntPtr reply, int replySize, int timeout);

        private static readonly byte[] s_donnees = Encoding.ASCII.GetBytes("abcdefghijklmnopqrstuvwabcdefghi");

        public PingReply Send(string hostNameOrAddress) { return Send(hostNameOrAddress, 5000); }
        public PingReply Send(string hostNameOrAddress, int timeout) { return Send(hostNameOrAddress, timeout, s_donnees, null); }
        public PingReply Send(string hostNameOrAddress, int timeout, byte[] buffer) { return Send(hostNameOrAddress, timeout, buffer, null); }

        public PingReply Send(string hostNameOrAddress, int timeout, byte[] buffer, PingOptions options)
        {
            if (string.IsNullOrEmpty(hostNameOrAddress)) throw new ArgumentNullException("hostNameOrAddress");
            IPAddress[] l;
            try { l = Dns.GetHostAddresses(hostNameOrAddress); }
            catch (SocketException e) { throw new PingException("An exception occurred during a Ping request.", e); }
            IPAddress cible = null;
            foreach (IPAddress a in l) if (a.AddressFamily == AddressFamily.InterNetwork) { cible = a; break; }
            if (cible == null && l.Length > 0 && l[0].IsIPv4MappedToIPv6) cible = l[0].MapToIPv4();
            if (cible == null) throw new PingException("An exception occurred during a Ping request.", new SocketException(11001));
            return Send(cible, timeout, buffer, options);
        }

        public PingReply Send(IPAddress address) { return Send(address, 5000); }
        public PingReply Send(IPAddress address, int timeout) { return Send(address, timeout, s_donnees, null); }
        public PingReply Send(IPAddress address, int timeout, byte[] buffer) { return Send(address, timeout, buffer, null); }

        public PingReply Send(IPAddress address, int timeout, byte[] buffer, PingOptions options)
        {
            if (address == null) throw new ArgumentNullException("address");
            if (buffer == null) throw new ArgumentNullException("buffer");
            if (buffer.Length > 65500) throw new ArgumentException("The buffer size must be 65500 bytes or less.", "buffer");
            if (timeout < 0) throw new ArgumentOutOfRangeException("timeout");
            if (address.AddressFamily != AddressFamily.InterNetwork)
            {
                if (!address.IsIPv4MappedToIPv6) throw new PingException("An exception occurred during a Ping request.", new NotSupportedException("Only IPv4 echo is available."));
                address = address.MapToIPv4();
            }
            IntPtr h = IcmpCreateFile();
            if (h == new IntPtr(-1) || h == IntPtr.Zero) throw new PingException("An exception occurred during a Ping request.", new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()));
            int taille = 40 + buffer.Length + 8 + 8;
            IntPtr donnees = Marshal.AllocHGlobal(Math.Max(1, buffer.Length));
            IntPtr opt = Marshal.AllocHGlobal(16);
            IntPtr reponse = Marshal.AllocHGlobal(taille);
            try
            {
                Marshal.Copy(buffer, 0, donnees, buffer.Length);
                // IP_OPTION_INFORMATION : Ttl, Tos, Flags (IP_FLAG_DF = 2), OptionsSize, OptionsData.
                for (int i = 0; i < 16; i++) Marshal.WriteByte(opt, i, 0);
                PingOptions o = options ?? new PingOptions();
                Marshal.WriteByte(opt, 0, (byte)Math.Min(255, o.Ttl));
                Marshal.WriteByte(opt, 2, (byte)(o.DontFragment ? 2 : 0));
                byte[] b = address.GetAddressBytes();
                int dest = b[0] | (b[1] << 8) | (b[2] << 16) | (b[3] << 24);
                int n = IcmpSendEcho(h, dest, donnees, (short)buffer.Length, opt, reponse, taille, timeout);
                if (n == 0)
                {
                    int e = Marshal.GetLastWin32Error();
                    IPStatus st = e >= 11000 && e < 11100 ? (IPStatus)e : IPStatus.TimedOut;
                    return new PingReply(st, address, 0, null, new byte[0]);
                }
                // ICMP_ECHO_REPLY : Address, Status, RoundTripTime, DataSize, Reserved, Data, Options.
                byte[] de = BitConverter.GetBytes(Marshal.ReadInt32(reponse, 0));
                IPStatus statut = (IPStatus)Marshal.ReadInt32(reponse, 4);
                long rtt = (uint)Marshal.ReadInt32(reponse, 8);
                int recu = (ushort)Marshal.ReadInt16(reponse, 12);
                IntPtr pd = Marshal.ReadIntPtr(reponse, 16);
                byte[] retour = new byte[statut == IPStatus.Success ? recu : 0];
                if (retour.Length > 0 && pd != IntPtr.Zero) Marshal.Copy(pd, retour, 0, retour.Length);
                PingOptions ro = statut == IPStatus.Success ? new PingOptions(Math.Max(1, (int)Marshal.ReadByte(reponse, 24)), (Marshal.ReadByte(reponse, 26) & 2) != 0) : null;
                return new PingReply(statut, new IPAddress(de), rtt, ro, retour);
            }
            finally
            {
                Marshal.FreeHGlobal(donnees);
                Marshal.FreeHGlobal(opt);
                Marshal.FreeHGlobal(reponse);
                IcmpCloseHandle(h);
            }
        }
    }
}
