---
status: decided
decide-by: Phase 1
decided: 2026-12-05
choice: Docker Desktop engine + work inside WSL Ubuntu 26.04
---

# Local Docker setup

**Question:** What runs Docker (and therefore k3d) on this Windows 11 machine, and where do I type commands?

There are really **two decisions**:
1. **Engine:** Docker Desktop, or Docker Engine installed directly in WSL Ubuntu.
2. **Workspace:** where the shell, `make`, `k3d`, `kubectl`, `helm`, `terraform` and the repo live. Windows (PowerShell) or WSL Ubuntu (bash).

## What this machine has today (checked 2026-12-05)

| | |
|---|---|
| CPU / RAM / free disk | i7-11800H, 16 threads / 15.7 GB / ~149 GB on C: |
| WSL | WSL 2; distros `docker-desktop` (running) and `Ubuntu-26.04` (stopped) |
| Docker | **Docker Desktop installed, engine 27.1.1 (mid-2024), so it's well behind and needs updating** |
| Memory Docker can use | ~8 GB (WSL default: half of RAM; no `.wslconfig` yet) |
| Windows tools | `k3d` (winget), `kubectl` (bundled with Desktop), `cargo`, `git`. **No `make`, `helm` or `terraform`** |
| Repo path | `C:\Users\night\Desktop\Big Org Revamp\...\payments-resilience-lab`: **contains spaces** (folder-name typo fixed 2026-12-05) |
| Ubuntu-26.04 | systemd on, user `night`; `make`, `git`, `gcc`, `curl` present; no `k3d`, `kubectl`, `helm`, `terraform`, Rust; Docker integration not enabled yet |

## Engine comparison

| | Docker Desktop (WSL 2 backend) | Docker Engine in WSL Ubuntu |
|---|---|---|
| Setup | **Already installed.** Update it and you're done | `apt` install from Docker's repo, enable systemd service, add user to `docker` group (~15 min) |
| Licence / cost | Free for personal use, education, small businesses | Free, Apache 2.0 |
| Where it runs | Its own hidden `docker-desktop` WSL distro, plus a Windows app and tray icon | A normal Linux service (`systemctl status docker`) inside Ubuntu |
| Memory overhead | Engine + Desktop backend/UI (a few hundred MB extra) | Engine only |
| CPU/RAM limits | Set in `.wslconfig` (same for both: they share the WSL 2 VM) | Same |
| Use from PowerShell | Yes | No (only from inside WSL) |
| Use from WSL Ubuntu | Yes, after enabling "WSL integration" for Ubuntu | Yes, natively |
| Ports to Windows browser | Automatic (`https://payments.localhost` works in Edge/Chrome) | Works via WSL localhost forwarding; occasionally flaky after sleep/VPN |
| Updates / patching | Auto-update prompt; one installer updates engine, buildx, compose | `apt upgrade`, same as a server |
| Troubleshooting | GUI, "Troubleshoot → Restart / Reset", diagnostics bundle | `systemctl`, `journalctl -u docker`, `/etc/docker/daemon.json` |
| Kernel tuning (e.g. inotify limits Loki/Prometheus can hit) | Via `.wslconfig` `kernelCommandLine` | Via `.wslconfig`, or `/etc/sysctl.d/` |
| Similarity to CI and servers | Same `docker` CLI; engine hidden behind an app | **Same as GitHub Actions `ubuntu-latest` runners and Linux servers** |
| Linux-ops learning value | Low | Medium: systemd, groups, daemon config |
| Risk of confusion | Built-in Kubernetes toggle (leave **off**; k3d is the cluster) | Two engines if Desktop integration is also on. Pick one |

## Workspace comparison

| | Windows (PowerShell) | **WSL Ubuntu (bash)** |
|---|---|---|
| `Makefile` | `make` not installed; needs extra tooling | Native |
| Bash scripts (DR drill, smoke tests) | Need Git Bash; path quirks | Native, same as CI |
| `helm`, `terraform`, `k3d`, `kubectl` | winget installs; Windows paths in configs | `apt` / official install scripts; same as CI |
| `cargo` build/test speed | Fast (native) | Fast **if the repo is on the Linux filesystem**; slow from `/mnt/c` |
| Path with spaces (`Big Org Revamp`) | Breaks Makefile targets unless every path is quoted | Avoided by moving the repo to `~/code/` |
| Obsidian | Opens the vault directly | **Doesn't work:** `EISDIR ... watch` (WSL's file share has no change notifications). Obsidian dropped for now |
| Interview story | — | "I worked the way the servers and CI do" |

## Recommendation

**Keep Docker Desktop as the engine, and do all project work inside WSL Ubuntu.**

- **Desktop is already installed and working.** Your learning time goes into Kubernetes, not into maintaining a Docker daemon.
- **Working in Ubuntu gives you what matters:** `make`, bash scripts and the same commands as CI, without running a second engine.
- **GitHub Actions gives you the "pure Linux engine" experience anyway.** The pipeline runs Docker Engine on Ubuntu runners.
- **Switching later is cheap:** the `docker` CLI and k3d commands are identical. Only how the daemon is installed changes.

When Docker Engine in WSL would be the better choice: if Desktop's memory use or port forwarding causes trouble, or if you want to practise Linux service administration specifically.

## Setup steps

Step-by-step runbook: [[WSL dev setup]].

**Decision:** Docker Desktop as the engine (updated, WSL integration on, built-in Kubernetes off). All project work happens inside WSL Ubuntu 26.04, with the repo at `~/code/payments-resilience-lab`.

**Why:**
- Desktop is already installed, so no daemon to maintain while learning Kubernetes.
- Working in Ubuntu gives native `make` and bash, the same commands as CI, a fast Linux filesystem, and no spaces in the path.
- Switching to Docker Engine in WSL later only changes how the daemon is installed.
