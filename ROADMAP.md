# Winlux roadmap and status

_Last full review: 18 December 2026. Maintained with every pull request that moves an item; see [CONTRIBUTING.md](CONTRIBUTING.md)._

This page answers three questions: **where the project stands**, **what is waiting to be merged**, and **what comes next, in which order**. The detailed task log, kept in French by contributors, is [Suivi.md](Suivi.md).

Issue numbers: `#N` alone is a GitHub issue; `F#N` is an issue on the project's self-hosted Forgejo and `F!N` a Forgejo pull request (see [CONTRIBUTING.md](CONTRIBUTING.md#where-work-happens)).

## 1. Where the project stands

| | |
|---|---|
| **Released** | v0.2.22 (23 Nov 2026). `master` (commit `92322a3`) is identical on GitHub and Forgejo. |
| **Next release** | v0.2.23 is prepared (#3462) but not tagged. **v0.3** is the next milestone that matters: every tested application installs and opens its first window. |
| **Open issues** | 73 on Forgejo, 250 on GitHub (after the clean-up below). |
| **Open pull requests** | 41 on Forgejo, 29 on GitHub (4 of them are copies of Forgejo pull requests, 25 predate the move to Forgejo). |
| **CI** | Running on Forgejo since 18 Dec. **No pull request is green yet**, mostly for infrastructure reasons that are now understood (section 2). |

### Clean-up done on 18 December 2026

- **Urgency labels unified** to `urgence:1`, `urgence:2`, `urgence:3` on both forges: 73 GitHub issues had a variant (`urgence 2`, `urgence:3-long-terme`, `urgence:1-bloquant`…) or none at all; the three Forgejo labels were renamed in place.
- **14 GitHub issues closed as delivered**, each with the pull request and commit that fixed it: #3027, #3050, #3091, #3121, #3130, #3189, #3217, #3224, #3266, #3268, #3316, #3328, #3374, #3432. #3290 (a reference note, not a defect) closed as *not planned*. #3205 got a status note: 64-bit fixed by #3442, 32-bit still open.
- **4 Forgejo duplicates closed**: F#33 → F#103, F#35 → F#101, F#52 and F#66 → F#42.
- **Cross-links**: the 13 GitHub issues that have a Forgejo copy (#2163, #3474, #3477, #3480 to #3489) and the 4 GitHub pull requests copied to Forgejo (#3472, #3475, #3478, #3490) carry a status comment pointing to their Forgejo counterpart.

## 2. Verification pipeline: state and fixes needed

The new pipeline is described in [CONTRIBUTING.md](CONTRIBUTING.md#how-changes-are-verified). Its first day surfaced these problems, which explain why no pull request is green:

| Problem | Effect | Fix |
|---|---|---|
| Jobs ran in `node:22-bookworm`, which has no `sudo` | Unit tests, screenshots and runtime tests stop at their first `sudo apt-get` (exit 127) | **Done**: the runner now maps `ubuntu-latest` to `catthehacker/ubuntu:act-24.04`. Every pull request whose last run predates ~19:30 on 18 Dec must be **re-run**. |
| Parallel jobs fetch `actions/checkout` into one shared cache | Random `fatal: shallow file has changed since we read it` before any step runs | Pre-fetch the actions once on the runner, or serialise action fetches. |
| `actions/upload-artifact@v4` is not supported by Forgejo | Screenshot jobs fail at upload even when the comparison passed | Use a Forgejo-compatible upload action (or `@v3`) in `ci.yml`. |
| Full suite (`.forgejo/workflows/tests.yml`) only exists in F!31 | `test-all.sh` does not run on `master` pushes yet | Merge F!31 after its two red checks: F#98 (campaign “Extract all” on a user called `damien`) and #3470 (animated wallpaper check on a loaded machine). |
| Forgejo reads `.forgejo/workflows/` **instead of** `.github/workflows/` as soon as the first exists | Merging F!31 as it is would silently stop `ci.yml`, `release.yml` and `apt-base.yml` on Forgejo (F!31's own head only reports the `Tests` workflow) | Before merging F!31, add the Forgejo copies (or thin wrappers) of the GitHub workflows under `.forgejo/workflows/`. |
| Flaky or environment-bound tests | Random reds that hide real ones | F#30, F#76, F#79, F#80, F#93, #1936, #2225, #3135, #3381, #3467, #3468, #3469, #3470 |
| Two pull requests for the same bug | Wasted review, conflicting changes | Choose one in each pair: F!39 vs F!105 (light-mode title buttons, F#103), F!59 vs F!104 (wallpaper of a new account, F#101). |

## 3. Pull requests waiting to be merged

### On Forgejo (41)

Every one needs a CI re-run on the fixed runner (section 2) before review. Order of merge follows the priorities in section 4.

| Area | Pull requests (issue fixed) |
|---|---|
| **Pipeline** | F!31 Forgejo CI workflow, faster `.exe` window repaints, 5 fixes |
| **Security and session start** (P1) | F!83 X displays protected by a cookie (F#71) · F!84 per-account status file (F#74) · F!78 a finished child no longer closes the installed desktop (F#77) · F!45 no D-Bus `org.xfce.Panel` error box at start (F#42, #2163) · F!72 compositor restarted if it crashes (F#68) · F!65 crash dialog and log for Linux apps (F#57) |
| **Boot and image** (P1) | F!108 32-bit UEFI: `mem=4G`, boot entry created again (F#90, #2747) · F!47 lighter image, calculator added, menu duplicates removed (F#43, F#44); F!94 depends on it · F!4 KVM, RAPL, MSR, UFS, AMD ISP4 webcams and NPU modules (#3487, #3488) · F!17 smart-card readers (#3486) · F!115 live session clock in local time (F#114) |
| **Hardware** | F!2 touchpad vs touch screen from kernel properties (#3485) · F!3 hardware check no longer flags app-served USB devices (#3477) · F!7 plugged-disk messages shown (#3481) · F!9 exFAT volume names (#3482) · F!11 btrfs, XFS, F2FS mounted (#3483) · F!13 two sound cards with the same name (#3484) · F!14 Wi-Fi with two cards (#3489) |
| **Desktop and appearance** | F!112 taskbar at the bottom, top, left or right (F#110) · F!40 taskbar alignment per account (F#32) · F!61 Start menu on the left with a left floating bar (F#54) · F!64 “Small” bar keeps clock and bell whole (F#58) · F!75, F!85 floating bar corners (F#70, F#81) · F!37 Task view icon on a light bar (F#34) · F!39 / F!105 title buttons in light mode (F#103) · F!56 Report-a-problem window fits the screen (F#51; see regression F#107) · F!59 / F!104, F!60, F!62 Settings texts (F#101, F#36, F#55) · F!73 welcome tour link (F#69) · F!91, F!94, F!97 terminal, calculator and image viewer titles and icons (F#87, F#88, F#89) · F!106 no second calculator (F#102) · F!49 offline update check (F#48) |
| **Applications** | F!10 OneDrive installs to the end, XAML layer in progress (F#46) · F!1 open an unknown `.exe` in a throw-away sandbox (F#5, #3474) |

### On GitHub (25 older ones)

These were opened before the move to Forgejo and are all mergeable except three with conflicts. **Plan**: push each branch to Forgejo as a pull request (oldest first, at most three CI runs at a time), close the GitHub copy with a link, and merge on Forgejo.

| Theme | Pull requests |
|---|---|
| Release | #3462 v0.2.23 notes (to redo after the merges below) |
| Paint.NET | #3458 WIC component enumerator (#3456, `urgence:1`), #3460 BMP/JPEG/GIF/TIFF encoders (#3457) |
| Session and boot | #3372 no root console when Xorg fails (#3148), #3403 second account without a working window manager (#3401), #3416 start Xorg as soon as GPUs are ready (#3415), #3334 quieter init (#3312), #3150 private state folder (#3082) |
| Desktop | #3051 screen capture tool, #3055 calculator entry (#3047), #3059 “Tools” category (#3048), #3251 “Extract all” dialog (#3246), #3043 message box line wrapping (#3010), #3370 instant notifications (#3343), #3449 owned windows hidden with their owner (#3430, #3438), #3436 interface language fallback (#3212), #3143 Store self-update (#3133) |
| Runtime | #3379 crashpad keeps its threads (#3320), #3084 x86 bridge index (#3073, conflict), #3120 cached Python bytecode (#3107, conflict) |
| Tests | #3404, #3448, #3354, #3332, #3361 (conflict) |

## 4. Plan, by priority

### P0: a pipeline you can trust (this week)

1. Fix the three runner problems of section 2 and re-run every open pull request.
2. Merge F!31, then make `master` green on the full suite.
3. Quarantine or fix the flaky tests listed in section 2, one issue each.
4. Decide the two duplicate pull request pairs.
5. Move the 25 older GitHub pull requests to Forgejo.

### P1: nothing broken or unsafe on a fresh install (before v0.2.23)

| Topic | Issues |
|---|---|
| Security between accounts | F#71, F#74, #3082, #3387 |
| Desktop must open | F#77, F#42, F#68, F#86, F#107, #3148, #3401, #3402, #3453 |
| 32-bit UEFI tablet | F#90, #2747, #2748, #3199, #3400, #3428 |
| Release reliability | #3317, #3463 |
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

## 5. Housekeeping rules from now on

- New issues and pull requests are written in **English**, one issue per bug, one urgency label each ([CONTRIBUTING.md](CONTRIBUTING.md#issues)).
- A pull request closes its issues with `Fixes #N`; on Forgejo, put it in the description when the pull request is opened, so the issue closes at merge.
- When a Forgejo fix reaches GitHub, close the GitHub copy of the issue with a link to the commit.
- This roadmap is reviewed at each release and whenever a priority changes.
