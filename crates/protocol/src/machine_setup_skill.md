---
name: machine-image-setup
description: Rules and checks for writing or changing this account's machine image setup script. Use before editing, testing or proposing the script.
---

# Machine image setup

## How an image is built
- Runs once per build as `zuse` (passwordless `sudo -n`), umask 022, no terminal, clean environment (no profile files; PATH has `~/.local/bin`, `/usr/local/bin`, `/usr/bin`).
- Then the machine is cleaned and snapshotted: no process or service survives.
- Repositories are checked out later, per chat: don't depend on them.
- Credentials arrive per chat: never bake secrets, tokens or logins.

## Script rules
- Start with `set -euo pipefail`. Keep the existing steps unless the user asks.
- Idempotent: guard each step (`command -v x >/dev/null ||`, version checks).
- `export DEBIAN_FRONTEND=noninteractive`; `sudo -n apt-get update` then `sudo -n apt-get install -y ...`.
- Retry downloads (`curl -fsSL --retry 5 --retry-all-errors`); verify checksums when offered.
- Install user tools under `/home/zuse`; put them on PATH with a file in `/etc/profile.d/`. Use absolute paths.

## Agent folders
`~/.codex ~/.claude ~/.agents ~/.grok ~/.cursor ~/.gemini ~/.config/grok`
- Never chmod, chown, symlink, move or replace them; never write auth or config files there.
- Adding skill or instruction files inside is fine. They must stay real folders owned by `zuse` with no group/other write, or agents refuse to start.
- Never touch `/usr/local/bin/zuse-cloud-runtime`, `/usr/local/lib/zuse` or the `zuse-runtime-supervisor` service.

## Before proposing
1. test_setup_script with the full script; fix every failure and warning.
2. Run it a second time to prove it is idempotent.
3. `stat -c '%A %U %n' ~/.codex ~/.claude ~/.agents` (those present): `drwx------`/`drwxr-xr-x`, owner `zuse`.
4. Run each installed tool's `--version`, and each agent CLI present (`codex --version`, `claude --version`).
5. Stay well inside the timeout, then update the draft.

## Repositories
`github.com/owner/name`, only what the user asks for, and the full list every time.

## Common failures
- bun installer needs `unzip`: install it first.
- apt lock busy: `sudo -n apt-get -o DPkg::Lock::Timeout=120 ...`.
- Tool missing in a new shell: add its bin folder in `/etc/profile.d/`, not `~/.bashrc`.
- rustup: `sh -s -- -y --no-modify-path`, then a profile.d line for `~/.cargo/bin`.
