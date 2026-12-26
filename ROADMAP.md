# Winlux roadmap and status

_Last full review: 22 December 2026. Maintained with every pull request that moves an item; see [CONTRIBUTING.md](CONTRIBUTING.md)._

This page answers three questions: **where the project stands**, **what is waiting to be merged**, and **what comes next, in which order**. The detailed task log, kept in French by contributors, is [Suivi.md](Suivi.md).

Issue numbers: `#N` alone is a GitHub issue; `F#N` is an issue on the project's self-hosted Forgejo and `F!N` a Forgejo pull request (see [CONTRIBUTING.md](CONTRIBUTING.md#where-work-happens)).

## 1. Where the project stands

| | |
|---|---|
| **Released** | **v0.2.21** (17 Nov 2026) is the latest published release. The `v0.2.22` tag exists but its build failed and it was never published. |
| **Next release** | **v0.2.23**, from `master` once the urgency-1 fixes below have landed (#3462). **v0.3** is the next milestone that matters: every tested application installs and opens its first window. |
| **Where work happens** | Branches, pull requests, CI and issues on the Forgejo since 18 Dec 2026. GitHub `master` is synchronised with Forgejo `master` after each merge (at most one pull request behind), and heavy jobs (Release, ISO) also run on GitHub Actions. |
| **Open issues** | **478 on Forgejo** (65 urgency 1, 267 urgency 2, 146 urgency 3) and **212 on GitHub**, the older ones, kept as public record. |
| **Open pull requests** | **316 on Forgejo**, merged in batches of 8 to 10 independent pull requests that do not touch the same files; urgency 1 first. |
| **CI** | Merging again on both forges since 21–22 Dec: the Release chain was unblocked (KVM inside the runner containers, F#951, F#979, F#982) and the first batches merged (F!31, F!108, F!285 to F!289, F!294, F!344, F!640, F!658, F!659, F!663, F!702, F!779, F!827, F!856, F!865, F!885, F!920, F!932, F!946, F!948, F!952). The GitHub test queue ran in full on 22 Dec; its reds were hygiene defects (rustfmt, Clippy) and two real test defects, tracked as F#1001 to F#1011 and fixed on the pull requests concerned. |
| **Own kernel** | An experimental Winlux kernel of its own lives on the `core/main` branch. Its first builds are under way; the ISO keeps using the Ubuntu kernel. |

### Clean-up done on 22 December 2026

- **Forgejo**: every open issue read again against `master` (`cc3b54e35`). 13 duplicates closed with `Duplicate of #N`, their new details copied to the older issue (F#720, F#804, F#232, F#623, F#739, F#538, F#358, F#624, F#527, F#424, F#425, F#440, F#439). No issue closed as fixed: every fix confirmed on a test bench is still in an open pull request (F!730, F!681, F!682, F!686, F!97, F!56, F!863…), so the defect is still on `master`. Every issue now carries exactly one urgency label; F#436 raised to urgency 1. The 65 oldest titles were translated to English.
- **GitHub**: the 212 open issues read again. All titles are now in English (bodies unchanged). #3148 (root console without a password when Xorg fails) raised to urgency 1. None closed: the fixes found are still waiting on Forgejo pull requests, listed in each issue's “Status 2026-12-21” comment.
- **Duplicate pull requests to settle**: F!642 and F!740 change the same function (`RtlNtStatusToDosError`); only one should land. When F!807, F!364 and F!536 land, close F#715, F#120 and F#436 by hand (their `Fixes` point to the closed duplicates).

## 2. Plan, by priority

### P0: keep the pipeline moving

1. Keep at most three batches in CI on the 302 runner at a time (more fills its disk, F#958); volume goes to GitHub Actions.
2. Settle the CI noise still open: F#981 (console test under load), F#984 (shallow checkout race), F#958 (disk space during mkfs), plus the flaky tests #1936, #2225, #3135, #3381, #3469.
3. Close each “to verify” issue as soon as its pull request lands: F#718, F#545, F#676, F#677, F#685, F#320, F#430, F#89, F#107, F#823, then check F#544, F#481, F#262, F#167.

### P1: nothing broken or unsafe (before v0.2.23)

| Topic | Issues (urgency 1 first) |
|---|---|
| Security between accounts | F#71, F#230, F#336, F#343, #3148, #3082, #3387 |
| Desktop and system must work | F#77, F#191 (no sound device), F#182 (kernel security updates), F#202, F#839, F#759, F#107 |
| Printers and network | F#162 (USB printer), F#174 (mobile hotspot) |
| 32-bit programs (wow32 layouts) | F#161, F#210, F#211, F#212, F#213, F#214, F#216, F#218, F#219, F#221, F#471, F#495, #2428 |
| Runtime defects that crash common apps | F#207, F#208, F#268, F#418, F#524, F#525, F#542, F#548, F#550, F#573, F#575, F#576, F#583, F#587, F#597, F#611, F#648, F#718, F#748, F#749, F#751 |
| Applications from the December campaign | Paint.NET (F#117, F#119, F#194), GIMP (F#676), Firefox and Thunderbird (F#545), Minecraft Launcher (F#198), Luanti (F#201), SuperTux (F#204), SumatraPDF (F#385, F#386), ShareX (F#387), Greenshot (F#389), PhotoCraft and PdfCraft (F#390), Transmission (F#391), PeaZip (F#392), ImageGlass (F#436), WinMerge (F#525), LocalSend (F#542, F#548, F#550) |
| 32-bit UEFI tablet | #2747 (fix landed with F!108, still to check on the tablet), #2748, #3199, #3400, #3428 |
| Release reliability | F#481, #3317, #3463 |
| Then | tag **v0.2.23** with the merged fixes and fresh release notes (#3462). |

### P2: v0.3, applications open their first window

The v0.3 promise is measured application by application on the test bench. Each line is a workstream with its issues; `urgence:1` items go first.

| Application | Blocking issues |
|---|---|
| **Paint.NET 5.2** | F#117 (crash on first start), #3456, #3457, #3459, F#118, #2557, #2938, #2939, #2985, #3007, #3034, #3466, #1521, #1591, #2752 |
| **OneDrive** | F#46 (XAML layer), F#109, F#111, F#28, F#38, F#41, F#8, F#12, F#15, F#16, #2986, #3464, #3465, #3471, #3473, #3476, #3479 |
| **Office** | #2740, #3176, #3185, #3193 |
| **Acrobat Reader** | #3423 (`urgence:1`), #2584, #2600, #3093 |
| **Creative Cloud** | #2784 (`urgence:1`), F#116 |
| **Teams** | #2511, #2726 |
| **Chromium, Electron, WebView2** | #236, F#50, #1733, #3194, #3212, #3292, #3430, #3438 |
| **Discord** | #1734, #2021, #2022, #3218 |
| **Spotify** | #3421 |
| **Steam** | #285, #1638, #2032, #2033, #2034, #2035, #2064 |
| **Cross-cutting runtime** | #2428 (32-bit COM proxies), #2025, #2067, #3256, #3320, #2575, #1410, #2308, #3301, F#82 |

### P2: hardware and desktop quality

| Topic | Issues |
|---|---|
| Touch screens and tablets | #1528, #1929, #1930, #1931, #1934, #2749 |
| Desktop polish (Forgejo backlog) | F#53, F#54, F#58, F#63, F#67, F#92, F#95, F#96, F#99, F#100, F#113 |
| Sound, keyboard layouts | #1525, #1535, F#6 |
| Peripheral vendor software (interoperability rules in AGENTS.md) | #1531, #1534, #1536 to #1540, #1655, #1659 |

### P3: long term

| Topic | Issues |
|---|---|
| .NET, WPF, WinForms | #22, #138, #268, #1964 |
| Direct3D 12 and media | #1178, #1194, #1180, #1181, #1529 |
| Fonts | #1772, #1773, #1774, #1781, #1807 |
| Store packages that miss dependencies or translations | #2081 to #2103 (to be fixed in one pass on the package list) |
| Performance gains | #3040, #3049, #3073, #3107, #3142, #3271, #3344, #3352 |
| Developer experience | #1986 (Clippy on tests), #2349 (campaign checks that read source), #3392 |
| First stable release | #34 (v0.3 after the full pipeline is validated) |
| OS sandbox (later, not now) | #345 (GitHub #3492): Start menu entry, .exe and Linux programs run closed off, nothing gets out without permission |

## 3. Housekeeping rules from now on

- New issues and pull requests are written in **English**, one issue per bug, one urgency label each ([CONTRIBUTING.md](CONTRIBUTING.md#issues)).
- A pull request closes its issues with `Fixes #N`; on Forgejo, put it in the description when the pull request is opened, so the issue closes at merge.
- When a Forgejo fix reaches GitHub `master`, close the GitHub copy of the issue with a link to the commit.
- This roadmap is reviewed at each release and whenever a priority changes.
