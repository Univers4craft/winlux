//! Valeurs limites envoyées aux fonctions Win32 de Winlux.
//!
//! Chaque fonction a un appel de base, sensé, puis des variantes qui
//! changent un argument (ou une paire taille + tampon) : pointeur nul,
//! chaîne vide ou de 70 000 caractères, chaîne non terminée, poignée
//! invalide, taille nulle ou énorme, drapeaux tous levés. Les tampons de
//! sortie sont bordés d'une page interdite : un octet écrit au-delà de la
//! taille annoncée, ou lu au-delà d'une chaîne de longueur explicite, tue le
//! fils par SIGSEGV et le cas est rapporté.
//!
//! On attend un code d'erreur, jamais un plantage. Seuls les cas où la
//! documentation publique de Windows laisse la fonction faire une faute
//! d'accès (le programme a passé un pointeur que la fonction doit
//! utiliser) sont tolérés, dans `TOLERES`, chacun avec sa justification.
//!
//! `WINLUX_BORNES_RAPPORT=<fichier>` écrit le tableau complet (retour et
//! GetLastError de chaque cas), utile pour comparer avec Windows.

use super::isolement::{bac_a_sable, dossier_temporaire, isole, Issue, DELAI_S};
use std::path::Path;

/// Valeur d'un argument, fabriquée dans le fils au moment de l'appel.
#[derive(Clone, Copy, Debug)]
pub enum V {
    /// Pointeur nul.
    Nul,
    /// Entier ou poignée tel quel.
    N(u64),
    /// -1 : INVALID_HANDLE_VALUE, ou GetCurrentProcess().
    Moi,
    /// Chaîne ANSI terminée.
    A(&'static str),
    /// Chaîne UTF-16 terminée.
    W(&'static str),
    /// Chaîne ANSI terminée de `n` caractères « a ».
    LongueA(usize),
    /// Chaîne UTF-16 terminée de `n` caractères « a ».
    LongueW(usize),
    /// `n` octets « A » sans terminateur, collés à une page interdite.
    NonTermA(usize),
    /// `n` caractères UTF-16 « A » sans terminateur, collés à une page interdite.
    NonTermW(usize),
    /// Tampon accessible de `n` octets (au moins un), à zéro.
    Tampon(usize),
    /// Tampon de `n` octets à zéro, suivi d'une page interdite.
    Borde(usize),
    /// Tampon bordé de `n` octets dont le premier DWORD vaut `n`
    /// (OSVERSIONINFO, MEMORYSTATUSEX…).
    Struct(usize),
    /// Pointeur vers un DWORD qui vaut `n`, suivi d'une page interdite.
    Dword(u32),
    /// Poignée d'un fichier ouvert en lecture et écriture (64 octets).
    Fichier,
    /// GetProcessHeap().
    Tas,
    /// Objet de projection de 4 Kio (CreateFileMappingA sur le fichier d'échange).
    Section,
    /// Une page fraîchement allouée, lecture et écriture.
    Page,
    /// HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion ouverte en lecture.
    Cle,
}
use V::*;

/// Une fonction, son appel de base et ses variantes.
pub struct Api {
    pub dll: &'static str,
    pub nom: &'static str,
    pub base: &'static [V],
    /// Un argument remplacé par chacune des valeurs.
    pub seul: &'static [(usize, &'static [V])],
    /// Plusieurs arguments remplacés ensemble (tampon et sa taille).
    pub paires: &'static [&'static [(usize, V)]],
}

const POIGNEES: &[V] = &[
    N(0),
    Moi,
    N(0xdead_beef),
    N(4),
    N(u64::MAX - 1),
    N(0x8000_0000_0000),
];
const TAILLES: &[V] = &[N(0), N(1), N(0x7fff_ffff), N(0xffff_ffff), N(u64::MAX)];
const DRAPEAUX: &[V] = &[N(0), N(0xffff_ffff)];
const CHEMINS_A: &[V] = &[
    Nul,
    A(""),
    LongueA(70_000),
    A("\\\\?\\"),
    A("\\\\.\\"),
    A("::"),
    A("..\\..\\..\\..\\..\\.."),
    A("CON"),
    A("C:"),
    A("*?<>|"),
];
const CHEMINS_W: &[V] = &[
    Nul,
    W(""),
    LongueW(70_000),
    W("\\\\?\\"),
    W("\\\\.\\"),
    W("::"),
    W("NUL"),
];

/// Les fonctions essayées. Signatures : Microsoft Learn.
pub const APIS: &[Api] = &[
    // ── Chaînes ──
    Api {
        dll: "kernel32",
        nom: "lstrlenA",
        base: &[A("abc")],
        seul: &[(0, &[Nul, LongueA(70_000)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "lstrlenW",
        base: &[W("abc")],
        seul: &[(0, &[Nul, LongueW(70_000)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "lstrcpynA",
        base: &[Borde(8), A("abcdefghijkl"), N(8)],
        seul: &[
            (0, &[Nul]),
            (1, &[Nul, A(""), LongueA(70_000)]),
            (2, &[N(0), N(1)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "lstrcmpiA",
        base: &[A("abc"), A("ABD")],
        seul: &[(0, &[Nul]), (1, &[Nul])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "MultiByteToWideChar",
        base: &[N(65001), N(0), NonTermA(5), N(5), Borde(10), N(5)],
        seul: &[
            (0, &[N(0), N(1252), N(932), N(0xffff), N(0xffff_ffff)]),
            (1, &[N(0xffff_ffff), N(8)]),
            (2, &[Nul]),
            (3, &[N(0), N(0x8000_0000)]),
            (4, &[Nul]),
            (5, &[N(0)]),
        ],
        paires: &[
            &[(4, Borde(2)), (5, N(1))],
            &[(4, Borde(8)), (5, N(4))],
            &[(2, A("abc")), (3, N(0xffff_ffff)), (4, Borde(8)), (5, N(4))],
            &[(2, A("abc")), (3, N(0xffff_ffff)), (4, Borde(6)), (5, N(3))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "WideCharToMultiByte",
        base: &[N(65001), N(0), NonTermW(5), N(5), Borde(5), N(5), Nul, Nul],
        seul: &[
            (0, &[N(0), N(1252), N(932), N(0xffff)]),
            (1, &[N(0xffff_ffff)]),
            (2, &[Nul]),
            (3, &[N(0), N(0x8000_0000)]),
            (4, &[Nul]),
            (5, &[N(0)]),
            (6, &[A("?")]),
            (7, &[Borde(4)]),
        ],
        paires: &[
            &[(4, Borde(1)), (5, N(1))],
            &[(4, Borde(4)), (5, N(4))],
            &[(0, N(1252)), (6, A("?")), (7, Borde(4))],
            &[(2, W("abc")), (3, N(0xffff_ffff)), (4, Borde(3)), (5, N(3))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "CompareStringA",
        base: &[N(0x400), N(0), NonTermA(3), N(3), NonTermA(3), N(3)],
        seul: &[
            (0, &[N(0), N(0xffff_ffff)]),
            (1, &[N(0xffff_ffff)]),
            (2, &[Nul]),
            (3, &[N(0)]),
            (4, &[Nul]),
        ],
        paires: &[&[(2, A("abc")), (3, N(0xffff_ffff))]],
    },
    Api {
        dll: "kernel32",
        nom: "CompareStringW",
        base: &[N(0x400), N(0), NonTermW(3), N(3), NonTermW(3), N(3)],
        seul: &[
            (0, &[N(0), N(0xffff_ffff)]),
            (1, &[N(0xffff_ffff)]),
            (2, &[Nul]),
            (3, &[N(0)]),
            (4, &[Nul]),
        ],
        paires: &[&[(2, W("abc")), (3, N(0xffff_ffff))]],
    },
    Api {
        dll: "kernel32",
        nom: "LCMapStringW",
        base: &[N(0x400), N(0x200), NonTermW(3), N(3), Borde(6), N(3)],
        seul: &[
            (0, &[N(0xffff_ffff)]),
            (1, &[N(0), N(0xffff_ffff)]),
            (2, &[Nul]),
            (3, &[N(0)]),
        ],
        paires: &[
            &[(4, Nul), (5, N(0))],
            &[(4, Borde(2)), (5, N(1))],
            &[(1, N(0x400)), (4, Borde(3)), (5, N(3))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetStringTypeW",
        base: &[N(1), NonTermW(3), N(3), Borde(6)],
        seul: &[
            (0, &[N(0), N(0xffff_ffff)]),
            (1, &[Nul]),
            (2, &[N(0)]),
            (3, &[Nul]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetLocaleInfoA",
        base: &[N(0x400), N(2), Borde(4), N(4)],
        seul: &[
            (0, &[N(0), N(0xffff_ffff), N(0xdead)]),
            (1, &[N(0), N(0xffff_ffff), N(0x2000_0001)]),
        ],
        paires: &[&[(2, Nul), (3, N(0))], &[(2, Borde(1)), (3, N(1))]],
    },
    Api {
        dll: "kernel32",
        nom: "FormatMessageA",
        base: &[N(0x1200), Nul, N(2), N(0), Borde(8), N(8), Nul],
        seul: &[
            (0, &[N(0), N(0x1000)]),
            (2, &[N(0), N(0xffff_ffff)]),
            (3, &[N(0xffff)]),
        ],
        paires: &[
            &[(4, Borde(1)), (5, N(1))],
            &[(4, Nul), (5, N(0))],
            &[(0, N(0x600)), (1, LongueA(70_000))],
            &[(0, N(0x600)), (1, A("%"))],
            &[(0, N(0x600)), (1, A("%99999999999"))],
            &[(0, N(0x600)), (1, A("%1!s!%2!d!"))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "OutputDebugStringA",
        base: &[A("x")],
        seul: &[(0, &[Nul, LongueA(70_000)])],
        paires: &[],
    },
    // ── Modules et environnement ──
    Api {
        dll: "kernel32",
        nom: "GetModuleHandleA",
        base: &[Nul],
        seul: &[(0, CHEMINS_A)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetModuleHandleW",
        base: &[Nul],
        seul: &[(0, CHEMINS_W)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetModuleFileNameA",
        base: &[N(0), Borde(260), N(260)],
        seul: &[(0, POIGNEES)],
        paires: &[
            &[(1, Borde(0)), (2, N(0))],
            &[(1, Borde(1)), (2, N(1))],
            &[(1, Borde(5)), (2, N(5))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetModuleFileNameW",
        base: &[N(0), Borde(520), N(260)],
        seul: &[(0, POIGNEES)],
        paires: &[
            &[(1, Borde(0)), (2, N(0))],
            &[(1, Borde(2)), (2, N(1))],
            &[(1, Borde(10)), (2, N(5))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetProcAddress",
        base: &[N(0), A("GetTickCount")],
        seul: &[
            (0, POIGNEES),
            (1, &[Nul, N(1), N(0xffff), A(""), LongueA(70_000)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "LoadLibraryA",
        base: &[A("kernel32.dll")],
        seul: &[(0, CHEMINS_A)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetEnvironmentVariableA",
        base: &[A("PATH"), Borde(4), N(4)],
        seul: &[(0, &[Nul, A(""), A("="), LongueA(70_000)])],
        paires: &[
            &[(1, Nul), (2, N(0))],
            &[(1, Borde(0)), (2, N(0))],
            &[(1, Borde(1)), (2, N(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetEnvironmentVariableW",
        base: &[W("PATH"), Borde(8), N(4)],
        seul: &[(0, &[Nul, W(""), W("="), LongueW(70_000)])],
        paires: &[
            &[(1, Nul), (2, N(0))],
            &[(1, Borde(0)), (2, N(0))],
            &[(1, Borde(2)), (2, N(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "SetEnvironmentVariableA",
        base: &[A("WINLUX_BORNES"), A("1")],
        seul: &[
            (0, &[Nul, A(""), A("="), A("=A"), LongueA(70_000)]),
            (1, &[Nul, A(""), LongueA(70_000)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "ExpandEnvironmentStringsA",
        base: &[A("%PATH%"), Borde(4), N(4)],
        seul: &[(0, &[Nul, A("%"), A("%%%"), A("%PATH"), LongueA(70_000)])],
        paires: &[&[(1, Nul), (2, N(0))], &[(1, Borde(1)), (2, N(1))]],
    },
    Api {
        dll: "kernel32",
        nom: "GetCurrentDirectoryA",
        base: &[N(4), Borde(4)],
        seul: &[],
        paires: &[
            &[(0, N(0)), (1, Nul)],
            &[(0, N(0)), (1, Borde(0))],
            &[(0, N(1)), (1, Borde(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetTempPathA",
        base: &[N(4), Borde(4)],
        seul: &[],
        paires: &[
            &[(0, N(0)), (1, Nul)],
            &[(0, N(0)), (1, Borde(0))],
            &[(0, N(1)), (1, Borde(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetSystemDirectoryA",
        base: &[Borde(4), N(4)],
        seul: &[],
        paires: &[
            &[(0, Nul), (1, N(0))],
            &[(0, Borde(0)), (1, N(0))],
            &[(0, Borde(1)), (1, N(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetWindowsDirectoryA",
        base: &[Borde(4), N(4)],
        seul: &[],
        paires: &[
            &[(0, Nul), (1, N(0))],
            &[(0, Borde(0)), (1, N(0))],
            &[(0, Borde(1)), (1, N(1))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "GetComputerNameA",
        base: &[Borde(2), Dword(2)],
        seul: &[(1, &[Nul])],
        paires: &[
            &[(0, Nul), (1, Dword(0))],
            &[(0, Borde(0)), (1, Dword(0))],
            &[(0, Borde(1)), (1, Dword(1))],
        ],
    },
    // ── Fichiers ──
    Api {
        dll: "kernel32",
        nom: "GetFullPathNameA",
        base: &[A("abc"), N(4), Borde(4), Nul],
        seul: &[(0, CHEMINS_A), (3, &[Tampon(8)])],
        paires: &[&[(1, N(0)), (2, Nul)], &[(1, N(1)), (2, Borde(1))]],
    },
    Api {
        dll: "kernel32",
        nom: "GetFileAttributesA",
        base: &[A("C:\\")],
        seul: &[(0, CHEMINS_A)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetFileAttributesW",
        base: &[W("C:\\")],
        seul: &[(0, CHEMINS_W)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "CreateFileA",
        base: &[
            A("sonde.txt"),
            N(0x8000_0000),
            N(0),
            Nul,
            N(3),
            N(0x80),
            N(0),
        ],
        seul: &[
            (0, CHEMINS_A),
            (1, &[N(0), N(0xffff_ffff)]),
            (2, &[N(0xffff_ffff)]),
            (3, &[Tampon(24)]),
            (4, &[N(0), N(6), N(0xffff_ffff)]),
            (5, &[N(0xffff_ffff)]),
            (6, POIGNEES),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "ReadFile",
        base: &[Fichier, Borde(16), N(16), Tampon(4), Nul],
        seul: &[(0, POIGNEES), (3, &[Nul]), (4, &[Tampon(32)])],
        paires: &[
            &[(1, Nul), (2, N(16))],
            &[(1, Nul), (2, N(0))],
            &[(1, Borde(4)), (2, N(4))],
            &[(1, Borde(16)), (2, N(0xffff_ffff))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "WriteFile",
        base: &[Fichier, NonTermA(4), N(4), Tampon(4), Nul],
        seul: &[(0, POIGNEES), (3, &[Nul])],
        paires: &[&[(1, Nul), (2, N(4))], &[(1, NonTermA(4)), (2, N(0xffff))]],
    },
    Api {
        dll: "kernel32",
        nom: "CloseHandle",
        base: &[Fichier],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetFileSize",
        base: &[Fichier, Nul],
        seul: &[(0, POIGNEES), (1, &[Tampon(4)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "SetFilePointer",
        base: &[Fichier, N(0), Nul, N(0)],
        seul: &[
            (0, POIGNEES),
            (1, &[N(0xffff_ffff), N(0x7fff_ffff)]),
            (2, &[Tampon(4)]),
            (3, &[N(3), N(0xffff_ffff)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "FindFirstFileA",
        base: &[A("*"), Tampon(320)],
        seul: &[(0, CHEMINS_A)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "FindClose",
        base: &[N(0)],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "DeviceIoControl",
        base: &[Fichier, N(0x9_0000), Nul, N(0), Nul, N(0), Tampon(4), Nul],
        seul: &[
            (0, POIGNEES),
            (
                1,
                &[
                    N(0),
                    N(0xffff_ffff),
                    N(0x2d_1400),
                    N(0x7_0000),
                    N(0x56_0000),
                    N(0x9_00a8),
                ],
            ),
        ],
        paires: &[
            &[
                (1, N(0x2d_1400)),
                (2, Borde(12)),
                (3, N(12)),
                (4, Borde(8)),
                (5, N(8)),
            ],
            &[(1, N(0x2d_1400)), (2, Nul), (3, N(12))],
            &[(1, N(0x7_0000)), (4, Borde(4)), (5, N(4))],
            &[(1, N(0x56_0000)), (4, Borde(8)), (5, N(8))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "CreateFileMappingA",
        base: &[Moi, Nul, N(4), N(0), N(4096), Nul],
        seul: &[
            (0, &[Fichier, N(0), N(0xdead_beef)]),
            (2, &[N(0), N(0xffff_ffff), N(1)]),
            (3, &[N(0xffff_ffff)]),
            (4, &[N(0)]),
            (5, &[A(""), LongueA(70_000), A("Local\\x"), A("a\\b\\c")]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "MapViewOfFile",
        base: &[Section, N(4), N(0), N(0), N(0)],
        seul: &[
            (0, POIGNEES),
            (1, &[N(0), N(0xffff_ffff)]),
            (2, &[N(0xffff_ffff)]),
            (3, &[N(1), N(4096), N(0x1_0000)]),
            (4, &[N(4097), N(u64::MAX)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "UnmapViewOfFile",
        base: &[Nul],
        seul: &[(0, &[N(1), N(0xdead_0000), Tampon(4096)])],
        paires: &[],
    },
    // ── Mémoire ──
    Api {
        dll: "kernel32",
        nom: "HeapAlloc",
        base: &[Tas, N(0), N(16)],
        seul: &[
            (0, POIGNEES),
            (1, &[N(8)]),
            (
                2,
                &[
                    N(0),
                    N(0x7fff_ffff_ffff_ffff),
                    N(u64::MAX),
                    N(0xffff_ffff_0000),
                ],
            ),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "HeapFree",
        base: &[Tas, N(0), Nul],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "HeapSize",
        base: &[Tas, N(0), Nul],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "HeapReAlloc",
        base: &[Tas, N(0), Nul, N(16)],
        seul: &[(0, POIGNEES), (3, &[N(u64::MAX)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "VirtualAlloc",
        base: &[Nul, N(4096), N(0x3000), N(4)],
        seul: &[
            (0, &[N(1), N(0x7fff_ffff_0000), N(u64::MAX - 0xfff)]),
            (1, &[N(0), N(u64::MAX), N(0x7fff_ffff_ffff)]),
            (2, DRAPEAUX),
            (3, &[N(0), N(0xffff_ffff), N(0x40)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "VirtualFree",
        base: &[Nul, N(0), N(0x8000)],
        seul: &[
            (0, &[N(1), N(0xdead_0000), Tampon(4096)]),
            (1, &[N(4096)]),
            (2, &[N(0), N(0xffff_ffff), N(0x4000)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "VirtualQuery",
        base: &[Nul, Borde(48), N(48)],
        seul: &[(0, &[N(u64::MAX), N(0x7fff_ffff_ffff_ffff)])],
        paires: &[
            &[(1, Nul), (2, N(48))],
            &[(1, Borde(8)), (2, N(8))],
            &[(1, Borde(0)), (2, N(0))],
        ],
    },
    Api {
        dll: "kernel32",
        nom: "VirtualProtect",
        base: &[Page, N(4096), N(4), Tampon(4)],
        seul: &[
            (0, &[Nul, N(1), N(0xdead_0000)]),
            (1, &[N(0), N(u64::MAX)]),
            (2, &[N(0), N(0xffff_ffff)]),
            (3, &[Nul]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "LocalAlloc",
        base: &[N(0x40), N(16)],
        seul: &[(0, &[N(0xffff_ffff)]), (1, TAILLES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "LocalFree",
        base: &[Nul],
        seul: &[],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GlobalAlloc",
        base: &[N(0x42), N(16)],
        seul: &[(0, &[N(0xffff_ffff)]), (1, TAILLES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GlobalLock",
        base: &[Nul],
        seul: &[(0, &[N(0xdead_beef), N(4)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GlobalFree",
        base: &[Nul],
        seul: &[],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "IsBadReadPtr",
        base: &[Nul, N(1)],
        seul: &[
            (0, &[N(1), N(0xdead_0000), Tampon(16)]),
            (1, &[N(0), N(u64::MAX)]),
        ],
        paires: &[],
    },
    // ── Synchronisation, TLS, processus ──
    Api {
        dll: "kernel32",
        nom: "WaitForSingleObject",
        base: &[N(0), N(0)],
        seul: &[(0, POIGNEES), (1, &[N(1)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "CreateEventA",
        base: &[Nul, N(1), N(0), Nul],
        seul: &[
            (0, &[Tampon(24)]),
            (1, &[N(0xffff_ffff)]),
            (3, &[A(""), LongueA(70_000), A("Global\\x"), A("a\\b\\c")]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "SetEvent",
        base: &[N(0)],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "ReleaseMutex",
        base: &[N(0)],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "TlsGetValue",
        base: &[N(0)],
        seul: &[(0, &[N(63), N(64), N(1087), N(1088), N(0xffff_ffff)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "TlsSetValue",
        base: &[N(0), N(0)],
        seul: &[(0, &[N(64), N(1088), N(0xffff_ffff)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "TlsFree",
        base: &[N(0xffff_ffff)],
        seul: &[(0, &[N(1088), N(64)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetExitCodeProcess",
        base: &[Moi, Tampon(4)],
        seul: &[(0, POIGNEES), (1, &[Nul])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "DuplicateHandle",
        base: &[Moi, Fichier, Moi, Tampon(8), N(0), N(0), N(2)],
        seul: &[
            (0, POIGNEES),
            (1, POIGNEES),
            (2, POIGNEES),
            (3, &[Nul]),
            (6, &[N(0xffff_ffff), N(1)]),
        ],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "QueryPerformanceCounter",
        base: &[Tampon(8)],
        seul: &[],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetStartupInfoA",
        base: &[Tampon(104)],
        seul: &[],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GetVersionExA",
        base: &[Struct(148)],
        seul: &[(0, &[Nul, Tampon(148), Struct(156), Struct(8)])],
        paires: &[],
    },
    Api {
        dll: "kernel32",
        nom: "GlobalMemoryStatusEx",
        base: &[Struct(64)],
        seul: &[(0, &[Nul, Tampon(64), Struct(8)])],
        paires: &[],
    },
    // ── Registre ──
    Api {
        dll: "advapi32",
        nom: "RegOpenKeyExA",
        base: &[N(0x8000_0001), A("Software"), N(0), N(0x2_0019), Tampon(8)],
        seul: &[
            (
                0,
                &[
                    N(0),
                    N(0xdead_beef),
                    N(0x8000_0000),
                    N(0x8000_0002),
                    N(0x8000_00ff),
                ],
            ),
            (
                1,
                &[
                    Nul,
                    A(""),
                    LongueA(70_000),
                    A("\\\\\\"),
                    A("..\\.."),
                    A("a\\\\b"),
                ],
            ),
            (3, &[N(0), N(0xffff_ffff)]),
            (4, &[Nul]),
        ],
        paires: &[],
    },
    Api {
        dll: "advapi32",
        nom: "RegQueryValueExA",
        base: &[Cle, A("ProductName"), Nul, Tampon(4), Borde(4), Dword(4)],
        seul: &[
            (0, POIGNEES),
            (1, &[Nul, A(""), A("absente"), LongueA(70_000)]),
            (2, &[Tampon(4)]),
            (3, &[Nul]),
            (5, &[Nul]),
        ],
        paires: &[
            &[(4, Nul), (5, Dword(0))],
            &[(4, Borde(0)), (5, Dword(0))],
            &[(4, Borde(1)), (5, Dword(1))],
        ],
    },
    Api {
        dll: "advapi32",
        nom: "RegCloseKey",
        base: &[N(0)],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    // ── user32 sans fenêtre ──
    Api {
        dll: "user32",
        nom: "CharUpperA",
        base: &[A("abc")],
        seul: &[(0, &[Nul, N(0x61), N(0xffff), A("")])],
        paires: &[],
    },
    Api {
        dll: "user32",
        nom: "CharNextA",
        base: &[A("abc")],
        seul: &[(0, &[Nul, A("")])],
        paires: &[],
    },
    Api {
        dll: "user32",
        nom: "LoadStringA",
        base: &[N(0), N(1), Borde(8), N(8)],
        seul: &[(0, POIGNEES), (1, &[N(0xffff_ffff), N(0xffff)])],
        paires: &[&[(2, Nul), (3, N(0))], &[(2, Borde(1)), (3, N(1))]],
    },
    Api {
        dll: "user32",
        nom: "LoadStringW",
        base: &[N(0), N(1), Borde(16), N(8)],
        seul: &[(0, POIGNEES), (1, &[N(0xffff_ffff), N(0xffff)])],
        paires: &[&[(2, Borde(8)), (3, N(0))], &[(2, Borde(2)), (3, N(1))]],
    },
    Api {
        dll: "kernel32",
        nom: "FindResourceW",
        base: &[N(0), N(1), N(24)],
        seul: &[
            (0, POIGNEES),
            (
                1,
                &[
                    Nul,
                    W(""),
                    W("#"),
                    W("#99999999999999999999"),
                    LongueW(70_000),
                ],
            ),
            (2, &[Nul, W("#-1")]),
        ],
        paires: &[],
    },
    // ── ntdll ──
    Api {
        dll: "ntdll",
        nom: "RtlInitUnicodeString",
        base: &[Tampon(16), W("abc")],
        seul: &[(1, &[Nul, LongueW(70_000)])],
        paires: &[],
    },
    Api {
        dll: "ntdll",
        nom: "NtClose",
        base: &[N(0)],
        seul: &[(0, POIGNEES)],
        paires: &[],
    },
    Api {
        dll: "ntdll",
        nom: "RtlGetVersion",
        base: &[Struct(284)],
        seul: &[(0, &[Tampon(284), Struct(8)])],
        paires: &[],
    },
];

/// Cas où la documentation de Windows ne promet pas d'erreur : la fonction
/// doit utiliser le pointeur que le programme lui donne, et Windows fait
/// alors lui aussi une faute d'accès. (fonction, description du cas, raison)
pub const TOLERES: &[(&str, &str, &str)] = &[];

// ── Fabrication des arguments, dans le fils ─────────────────────────

const PAGE: usize = 4096;

/// `n` octets accessibles dont le dernier touche une page interdite.
unsafe fn borde(n: usize) -> *mut u8 {
    let pages = n.div_ceil(PAGE).max(1);
    let p = libc::mmap(
        std::ptr::null_mut(),
        (pages + 1) * PAGE,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
        -1,
        0,
    );
    assert!(p != libc::MAP_FAILED);
    let garde = (p as usize) + pages * PAGE;
    libc::mprotect(garde as *mut _, PAGE, libc::PROT_NONE);
    (garde - n) as *mut u8
}

fn fuite<T: Copy>(v: Vec<T>) -> u64 {
    Box::leak(v.into_boxed_slice()).as_mut_ptr() as u64
}

fn ansi(s: &str) -> Vec<u8> {
    s.bytes().chain(Some(0)).collect()
}

fn large(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Appelle une fonction exportée par son nom, pour fabriquer un argument.
unsafe fn appel(dll: &str, nom: &str, a: [u64; 7]) -> u64 {
    let Some(f) = crate::dlls::lookup(dll, nom) else {
        return 0;
    };
    let f: extern "win64" fn(u64, u64, u64, u64, u64, u64, u64) -> u64 = std::mem::transmute(f);
    f(a[0], a[1], a[2], a[3], a[4], a[5], a[6])
}

unsafe fn fabrique(v: V, dossier: &Path) -> u64 {
    match v {
        Nul => 0,
        N(n) => n,
        Moi => u64::MAX,
        A(s) => fuite(ansi(s)),
        W(s) => fuite(large(s)),
        LongueA(n) => fuite(ansi(&"a".repeat(n))),
        LongueW(n) => fuite(large(&"a".repeat(n))),
        NonTermA(n) => {
            let p = borde(n);
            std::ptr::write_bytes(p, b'A', n);
            p as u64
        }
        NonTermW(n) => {
            let p = borde(n * 2) as *mut u16;
            for i in 0..n {
                p.add(i).write_unaligned(u16::from(b'A'));
            }
            p as u64
        }
        Tampon(n) => fuite(vec![0u8; n.max(1)]),
        Borde(n) => borde(n) as u64,
        Struct(n) => {
            let p = borde(n.max(4));
            (p as *mut u32).write_unaligned(n as u32);
            p as u64
        }
        Dword(n) => {
            let p = borde(4) as *mut u32;
            p.write_unaligned(n);
            p as u64
        }
        Fichier => {
            std::fs::write(dossier.join("lecture.bin"), [0x5au8; 64]).unwrap();
            let chemin = format!(
                "Z:{}\\lecture.bin",
                dossier.display().to_string().replace('/', "\\")
            );
            let c = fuite(ansi(&chemin));
            // GENERIC_READ | GENERIC_WRITE, partage lecture et écriture, OPEN_EXISTING.
            appel(
                "kernel32",
                "CreateFileA",
                [c, 0xC000_0000, 3, 0, 3, 0x80, 0],
            )
        }
        Tas => appel("kernel32", "GetProcessHeap", [0; 7]),
        Section => appel(
            "kernel32",
            "CreateFileMappingA",
            [u64::MAX, 0, 4, 0, 4096, 0, 0],
        ),
        Page => {
            let p = libc::mmap(
                std::ptr::null_mut(),
                PAGE,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            p as u64
        }
        Cle => {
            let h = fuite(vec![0u64; 1]);
            let sous = fuite(ansi("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"));
            appel(
                "advapi32",
                "RegOpenKeyExA",
                [0x8000_0002, sous, 0, 0x2_0019, h, 0, 0],
            );
            *(h as *const u64)
        }
    }
}

/// Exécute un cas dans le fils : arguments, appel, puis contrôle que les
/// tampons fournis sont toujours là (une fonction qui démappe la mémoire
/// du programme serait sinon invisible). Rend (retour, GetLastError).
unsafe fn joue(api: &Api, args: &[V], dossier: &Path) -> (u64, u64) {
    if crate::process::teb() == 0 {
        crate::process::init_thread();
    }
    let mut a = [0u64; 10];
    for (i, v) in args.iter().enumerate() {
        a[i] = fabrique(*v, dossier);
    }
    let Some(f) = crate::dlls::lookup(api.dll, api.nom) else {
        return (0, 0);
    };
    let f: extern "win64" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64 =
        std::mem::transmute(f);
    crate::process::set_last_error(0xBADC0DE);
    let r = f(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9]);
    let e = crate::process::last_error() as u64;
    for (i, v) in args.iter().enumerate() {
        if let Tampon(n) = v {
            let p = a[i] as *mut u8;
            for k in 0..(*n).max(1) {
                p.add(k).write_volatile(p.add(k).read_volatile());
            }
        }
    }
    (r, e)
}

/// Tous les cas d'une fonction : la base, puis chaque variante.
fn cas_de(api: &Api) -> Vec<(String, Vec<V>)> {
    let mut v = vec![("base".to_string(), api.base.to_vec())];
    for (i, valeurs) in api.seul {
        for val in *valeurs {
            let mut a = api.base.to_vec();
            a[*i] = *val;
            v.push((format!("arg{i}={val:?}"), a));
        }
    }
    for paire in api.paires {
        let mut a = api.base.to_vec();
        let mut d = Vec::new();
        for (i, val) in *paire {
            a[*i] = *val;
            d.push(format!("arg{i}={val:?}"));
        }
        v.push((d.join(","), a));
    }
    v
}

#[test]
fn les_api_tiennent_aux_valeurs_limites() {
    let racine = dossier_temporaire("bornes-api");
    let mut rapport = String::from("fonction\tcas\tissue\tretour\tGetLastError\n");
    let mut echecs = Vec::new();
    let mut absentes = Vec::new();
    let mut total = 0;
    for api in APIS {
        if crate::dlls::lookup(api.dll, api.nom).is_none() {
            absentes.push(format!("{}!{}", api.dll, api.nom));
            continue;
        }
        for (n, (description, args)) in cas_de(api).into_iter().enumerate() {
            if echecs.len() >= 40 {
                break;
            }
            total += 1;
            let dossier = racine.join(format!("{}-{n}", api.nom));
            let issue = isole(DELAI_S, || {
                bac_a_sable(&dossier);
                unsafe { joue(api, &args, &dossier) }
            });
            let _ = std::fs::remove_dir_all(&dossier);
            let (r, e) = match issue {
                Issue::Fini(r, e) => (format!("0x{r:x}"), e.to_string()),
                _ => (String::new(), String::new()),
            };
            rapport.push_str(&format!("{}\t{description}\t{issue}\t{r}\t{e}\n", api.nom));
            let tolere = TOLERES
                .iter()
                .any(|(f, c, _)| *f == api.nom && *c == description);
            if issue.plantage() && !tolere {
                echecs.push(format!("{}!{} [{description}] : {issue}", api.dll, api.nom));
            }
        }
    }
    if let Some(fichier) = std::env::var_os("WINLUX_BORNES_RAPPORT") {
        std::fs::write(fichier, &rapport).unwrap();
    }
    let _ = std::fs::remove_dir_all(&racine);
    eprintln!(
        "valeurs limites : {total} cas, {} plantages ; fonctions absentes : {}",
        echecs.len(),
        if absentes.is_empty() {
            "aucune".into()
        } else {
            absentes.join(", ")
        }
    );
    assert!(
        echecs.is_empty(),
        "{} appel(s) aux valeurs limites plantent au lieu de rendre une erreur :\n{}",
        echecs.len(),
        echecs.join("\n")
    );
}
