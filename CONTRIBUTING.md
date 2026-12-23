# Contributing to Winlux

Thank you for helping. This page explains where work happens, how a change is verified before it reaches users, and how issues and pull requests are written.

Read [AGENTS.md](AGENTS.md) too: it holds the **clean-room rules** (no Microsoft code, binary or text, no Wine or ReactOS sources) and the **vocabulary rules** for anything public. They apply to every contribution.

## Where work happens

Since 18 December 2026 the project uses two forges with different roles:

| Forge | Role |
|---|---|
| **Self-hosted Forgejo** (the maintainer's server) | Day-to-day work: branches, issues, pull requests, CI. Every change is reviewed and tested here first. |
| **GitHub** ([Univers4craft/winlux](https://github.com/Univers4craft/winlux)) | Public home: validated `master`, releases and ISO downloads, the website, and public bug reports. GitHub receives the result of the work in batches, once it has passed CI on Forgejo. |

Bugs reported on GitHub stay open on GitHub until the fix reaches GitHub's `master`; when a fix is in review on Forgejo, the GitHub issue says so in a status comment and carries the `en-cours` label.

If you do not have access to the Forgejo, open your issue or pull request on GitHub as usual: the maintainer brings it over.

## How changes are verified

A change goes through five layers. Each one catches something the previous one cannot.

| Layer | Where | What it checks |
|---|---|---|
| **1. Local checks** | Your machine | `cargo fmt --check -p winlux`, `cargo clippy -p winlux -- -D warnings`, the tests of the area you touched (`cargo test -p winlux`, `bash scripts/test-runtime.sh`, the matching `scripts/test-*.py`). |
| **2. Pull request CI** | Forgejo runner | [`ci.yml`](.github/workflows/ci.yml): **Hygiene** (rustfmt, Clippy, no Wine dependency, LF scripts, every test PE listed), **Unit tests**, **Runtime tests** (Rust PEs, MinGW and MSVC C suites), **Screenshots** under Xvfb compared with the last green run, **simulated Wi-Fi** (WPA3, GCMP-256). [`apt-base.yml`](.github/workflows/apt-base.yml) when the Ubuntu base recipe changes. |
| **3. Full suite** | Forgejo runner, in a container | `sh scripts/test-all.sh`: every CI step plus the host-level scripts, read from the workflow files so nothing drifts. It includes the **regression campaign** (`scripts/test-campaign.py`, about 900 checks): every bug ever fixed has its own check in `scripts/campagne.d/NNNN-topic.py`, named after its issue number. |
| **4. ISO validation** | [`release.yml`](.github/workflows/release.yml) | Builds the ISO and boots it in QEMU: live session (BIOS, UEFI, 32-bit UEFI), browsers, native desktop, BIOS/UEFI install, upgrade from the previous version. Nothing is published unless all of them pass. |
| **5. Real hardware** | Project PCs | Each release candidate runs on real machines, including a 32-bit UEFI tablet, before it is announced. |

### Rules for CI

- **Green before merge.** A pull request is merged only when its CI is green on the current runner image. A red job is either fixed in the pull request or filed as its own issue (for example a flaky test), never ignored.
- **Resource guard.** The CI host is shared. The runner runs a limited number of jobs at once, and a full suite starts only when enough memory is free for it plus a safety margin; otherwise it waits, then is postponed. A guard script on the host watches memory and logs pressure, so an overload is visible and can be traced to a job.
- **Re-run after infrastructure changes.** When the runner image or the workflows change, open pull requests are re-run so their status reflects the code, not the old infrastructure.
- **A green CI does not mean every Windows program works.** It means nothing that used to work has broken. Application support is measured separately on the test bench and tracked in issues.

### Adding a test

- A bug fix comes with a check that fails before the fix and passes after it: a unit test, a test PE, a `scripts/test-*.py`, or a campaign check in `scripts/campagne.d/NNNN-topic.py` (model: `0000-dossier-charge.py`). A campaign check tests a name or a behaviour, never a fragment of source code.
- A new step of `scripts/test-all.sh` goes in `scripts/test-all.d/NNNN-topic.sh` (model: `0000-dossier-charge.sh`). One file per topic means two pull requests never edit the same lines.

## Issues

**One issue per bug**, written in **English** (French is accepted). Use this structure:

```
## Steps to reproduce
1. …
## Expected
…
## Actual
…
## Environment
Winlux version (Settings › About), hardware or VM, program and its version, log excerpt.
```

Every issue gets exactly one urgency label:

| Label | Meaning |
|---|---|
| `urgence:1` | Blocks: the system does not boot or install, data loss, a security hole, or a tested application crashes on start. Fixed before anything else. |
| `urgence:2` | A visible defect with a workaround, or a missing piece an important application needs. |
| `urgence:3` | Polish, long-term work, performance gains and nice-to-haves. |

Other labels describe the area (`runtime`, `compatibilité-windows`, `matériel`, `bureau`, `iso`, `installateur`…), the state (`en-cours`, `needs-decision`) or the kind (`bug`, `enhancement`, `duplicate`).

Bugs found while testing in a VM or on a laptop get an issue too, even when they are fixed a minute later: the issue is the record that a check now exists.

## Pull requests

- One branch and one pull request per topic. Title and description in **English**.
- The description says what changed, why, how it was tested, and ends with `Fixes #N` for each issue it closes.
- Keep `Suivi.md` (the detailed task log) up to date in the same pull request. When the change moves a roadmap item, update [ROADMAP.md](ROADMAP.md) as well.
- Any visible string is translated into the four desktop languages (French, English, Spanish, German).
- Binary files (test `.exe`, images, fonts) are made by the project or come from a documented free source, with a note next to them saying how they were produced.
- Work on vendor software for peripherals (lighting, mice, headsets) follows the interoperability rules of AGENTS.md, and the pull request records the provenance and method.

### Opening a pull request on Forgejo from the command line

Forgejo accepts AGit-style pushes, so no web form is needed:

```sh
git push forgejo HEAD:refs/for/master/<topic> \
  -o title="Explorer: keep the selection visible when moving with the keyboard" \
  -o description="Fixes #96"
```

## Releases

1. `master` on Forgejo is green and the roadmap milestone is reached.
2. The maintainer pushes the validated `master` to GitHub and tags `vX.Y.Z`.
3. `release.yml` builds and validates the ISO, then publishes it with the `.deb`, the signed manifest and SHA-256 sums.
4. Release notes go in `docs/releases/`.

## Questions

Open an issue with the `question` label.
