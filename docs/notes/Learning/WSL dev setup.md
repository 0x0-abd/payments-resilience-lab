---
tags: [learning, setup, wsl]
related: "[[Local Docker setup]]"
---

# WSL dev setup

One-time setup so all project work runs inside **Ubuntu 26.04 on WSL 2**, with **Docker Desktop** as the engine. Why this setup: [[Local Docker setup]].

**Mental model:**
- **WSL 2** runs a real Linux kernel in a lightweight VM.
- **Distros** (`Ubuntu-26.04`, Docker Desktop's own `docker-desktop`) are separate Linux environments that share that one VM: the same kernel, memory limit and network.
- **Docker Desktop** runs the engine in its distro and exposes it inside Ubuntu through "WSL integration". The `docker` command in Ubuntu talks to it.
- **k3d** creates a Kubernetes cluster as Docker containers. So: Ubuntu shell → `docker`/`k3d` → Desktop's engine → k3s containers.

Run **PowerShell** steps in Windows and **bash** steps in the Ubuntu terminal (Start menu → "Ubuntu 26.04", or `wsl -d Ubuntu-26.04`).

---

## A. Docker Desktop

- [x] Update Docker Desktop: tray icon → **Check for updates**. The engine was 27.1.1, about two years old. It was also returning errors on 2026-12-05, so restart it if needed.
- [x] **Settings → General:** "Use the WSL 2 based engine" is on.
- [x] **Settings → Resources → WSL integration:** enable **Ubuntu-26.04** → Apply & restart.
- [x] **Settings → Kubernetes:** leave **disabled**. k3d is our cluster, and two clusters would compete for `kubectl`.

## B. WSL resource limits (`.wslconfig`)

All distros share one VM, so these limits apply to Docker as well.

- [x] Create `C:\Users\night\.wslconfig` (Notepad is fine):
  ```ini
  [wsl2]
  memory=10GB
  processors=8
  swap=4GB
  kernelCommandLine = sysctl.fs.inotify.max_user_instances=8192 sysctl.fs.inotify.max_user_watches=524288
  ```
  - `memory=10GB` leaves ~6 GB for Windows, the browser and Obsidian. The full stack needs ~4–5 GB.
  - The inotify settings matter because Prometheus, Loki and Alloy watch many files. The defaults (128 instances) cause "too many open files" errors in k3d.
- [x] Apply: PowerShell `wsl --shutdown`, then start Docker Desktop again.
- [x] Verify in Ubuntu:
  ```bash
  free -h                                    # total ≈ 10 GB
  cat /proc/sys/fs/inotify/max_user_instances  # 8192
  docker info --format '{{.MemTotal}}'       # ≈ 10 GB in bytes
  ```

## C. Ubuntu basics

- [x] Update packages and install build prerequisites:
  ```bash
  sudo apt update && sudo apt upgrade -y
  sudo apt install -y build-essential pkg-config libssl-dev unzip jq gh
  ```
- [x] Git identity and line endings (the Ubuntu Git config is separate from Windows Git):
  ```bash
  git config --global user.name "Your Name"
  git config --global user.email "you@example.com"
  git config --global init.defaultBranch main
  git config --global core.autocrlf input
  ```
- [x] GitHub login (browser flow) and make Git use it:
  ```bash
  gh auth login        # GitHub.com → HTTPS → login with browser
  gh auth setup-git
  ```

## D. Project tools

These are official install scripts piped into bash. Fine for a lab, but they're a supply-chain risk, which is the same theme as the project. Open the URL to read a script before running it if you want to be thorough.

- [x] **Rust:**
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  source "$HOME/.cargo/env"
  rustup component add clippy rustfmt
  ```
- [x] **kubectl:**
  ```bash
  curl -LO "https://dl.k8s.io/release/$(curl -Ls https://dl.k8s.io/release/stable.txt)/bin/linux/amd64/kubectl"
  sudo install -m 0755 kubectl /usr/local/bin/kubectl && rm kubectl
  ```
- [x] **k3d:**
  ```bash
  curl -s https://raw.githubusercontent.com/k3d-io/k3d/main/install.sh | bash
  ```
- [x] **Helm:** copy the install command from https://helm.sh/docs/intro/install/ (script or apt).
- [x] **Terraform** (HashiCorp apt repo):
  ```bash
  wget -O- https://apt.releases.hashicorp.com/gpg | sudo gpg --dearmor -o /usr/share/keyrings/hashicorp-archive-keyring.gpg
  echo "deb [signed-by=/usr/share/keyrings/hashicorp-archive-keyring.gpg] https://apt.releases.hashicorp.com $(lsb_release -cs) main" \
    | sudo tee /etc/apt/sources.list.d/hashicorp.list
  sudo apt update && sudo apt install -y terraform
  ```
  If `apt update` complains about the release name, HashiCorp may not publish for 26.04 yet. Replace `$(lsb_release -cs)` with `noble` (24.04).
- [x] **Verify:** every tool resolves to a Linux path, not `/mnt/c/...` (Windows PATH is appended at the end, so Linux binaries win once installed):
  ```bash
  for t in docker k3d kubectl helm terraform cargo make; do which -a $t | head -1; done
  docker version && k3d version && kubectl version --client && helm version && terraform version && cargo --version
  ```

## E. Move the repo into Ubuntu

**Why:** the Linux filesystem is much faster for `cargo` and Docker builds than `/mnt/c`, and `~/code/...` has no spaces.

- [x] Close Claude Code, Obsidian and editors that have the repo open.
- [x] Copy:
  ```bash
  mkdir -p ~/code
  cp -a "/mnt/c/Users/night/Desktop/Big Org Revamp/Code/GitHub/payments-resilience-lab" ~/code/
  cd ~/code/payments-resilience-lab
  ```
- [x] Fix permissions. Files copied from Windows arrive as executable (`rwxrwxrwx`), and Git would record that:
  ```bash
  find . -path ./.git -prune -o -type d -exec chmod 755 {} +
  find . -path ./.git -prune -o -type f -exec chmod 644 {} +
  ```
- [x] Check for Windows line endings (should print nothing; `.gitattributes` keeps it that way from now on):
  ```bash
  grep -rlI $'\r' --exclude-dir=.git .
  # if files are listed:  sed -i 's/\r$//' <file>
  ```
- [x] `git status` shows the files. `ls docs/claude` shows the local-only docs, which were copied too.

## F. Claude Code, editor

**Obsidian: dropped for now (2026-12-05).** Windows Obsidian can't open a vault stored inside WSL. It fails with `EISDIR ... watch`, because the Plan 9 file share WSL uses doesn't support Windows folder-change notifications. That's true for both `\\wsl.localhost\...` and a mapped drive letter. The notes stay plain Markdown, readable in any editor and on GitHub. To bring Obsidian back later, keep the vault files on Windows and bind-mount them into the repo from Ubuntu. That fix was worked out but not applied.

- [x] **Claude Code** in Ubuntu, so it runs Linux commands directly:
  ```bash
  curl -fsSL https://claude.ai/install.sh | bash
  cd ~/code/payments-resilience-lab && claude
  ```
  You'll need to log in again. The new session starts fresh: `CLAUDE.md` → `HANDOFF.md` carries the context.
- [x] **Editor (optional):** VS Code with the **WSL** extension, then run `code .` from the repo in Ubuntu. VS Code then runs its tools, including rust-analyzer, inside Linux.

## G. Smoke test

- [x] ```bash
  docker run --rm hello-world
  k3d cluster create smoke --agents 1
  kubectl get nodes          # 2 nodes Ready
  kubectl get pods -A        # coredns, traefik, metrics-server Running
  k3d cluster delete smoke
  ```

## H. Clean up the Windows copy

- [ ] After a day or two of working from `~/code`, delete `C:\Users\night\Desktop\Big Org Revamp\Code\GitHub\payments-resilience-lab`. Until then, **don't edit it**, or the two copies will drift apart.
- [ ] Optional: uninstall the Windows `k3d` (`winget uninstall k3d.k3d`). It's unused now.
- [x] Remove the `W:` drive mapping left from the Obsidian attempt: PowerShell `net use W: /delete`
- [x] Optional: in Obsidian, remove the `W:\...` and `\\wsl.localhost\...` vault entries (or uninstall Obsidian)

## Gotchas

- **`wsl --shutdown` stops Docker too.** Restart Docker Desktop afterwards.
- **Disk space:** each distro's disk (`ext4.vhdx`) grows and doesn't shrink on its own. Prune Docker images (`docker system prune`) now and then. The k3d registry and images live in Docker Desktop's disk.
- **Clock drift after sleep:** if TLS or `apt` complains about time, run `sudo hwclock -s`, or `wsl --shutdown`.
- **VPN:** corporate VPNs can break WSL networking. Try with the VPN off before debugging.
