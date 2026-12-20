---
title: 'Install YaoXiang'
description:
  'Dual installation channels—the standard channel is ready to use after extraction (Go/Zig mode),
  while the one-command channel provides version management (Rust/rustup mode)'
---

# Install YaoXiang

YaoXiang's command layer uses a **front-end/engine split** (RFC-037):

- **`yx`** — The front end and everyday entry point. It provides built-in version management
  (`yx toolchain` / `yx self update`), while all other commands are passed through to the engine.
- **`yaoxiang-rs`** — The engine, responsible for compilation, execution, package management,
  formatting, and LSP. It is generally not invoked directly.

Installation has two channels, all of which share the same artifact layout (`bin/` +
`lib/yaoxiang/std/`).

## Standard Channel: Extract and Use (Go/Zig Mode)

Download the archive for your platform from
[GitHub Releases](https://github.com/ChenXu233/YaoXiang/releases), extract it into any directory,
and add `bin/` to PATH:

```sh
tar xzf yaoxiang-<版本>-<平台>.tar.gz
export PATH="$PWD/yaoxiang-<版本>-<平台>/bin:$PATH"
```

Immediately after extraction, you can use `yx --version`. The archive includes all dependencies
(including the Z3 shared library) and readable standard library source code in `lib/yaoxiang/std/`,
with no additional steps required.

## One-Command Channel (Rust/rustup Mode)

### Linux / macOS

```sh
curl -fsSL https://raw.githubusercontent.com/ChenXu233/YaoXiang/main/scripts/install/install.sh | sh
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/ChenXu233/YaoXiang/main/scripts/install/install.ps1 | iex
```

The script installs the toolchain into `~/.yaoxiang/` (`%USERPROFILE%\.yaoxiang` on Windows) and
adds `yx` to PATH.

### Linux: apt Repository

```sh
curl -fsSL <apt 仓库地址>/KEY.gpg | sudo gpg --dearmor -o /usr/share/keyrings/yaoxiang.gpg
echo "deb [signed-by=/usr/share/keyrings/yaoxiang.gpg] <apt 仓库地址> stable main" | sudo tee /etc/apt/sources.list.d/yaoxiang.list
sudo apt update && sudo apt install yaoxiang
```

The apt installation is a system-wide flat installation (`/usr/lib/yaoxiang/`, with the command
entry point at `/usr/bin/yx`), and `apt upgrade` follows the version. Repository metadata is
automatically signed and published by release CI.

### Windows: Inno Setup Wizard

Download `YaoXiang-Setup-<version>.exe` from
[Releases](https://github.com/ChenXu233/YaoXiang/releases) and follow the wizard to install it,
optionally adding it to PATH automatically. Like the apt installation, it is a system-wide flat
installation.

## Version Management (Built into the yx Front End)

```sh
yx toolchain install stable    # Install the latest stable version
yx toolchain install 0.9.0    # Install a specific version
yx toolchain default 0.9.0    # Set the default version
yx toolchain list              # List installed versions
yx toolchain update            # Upgrade to the latest stable version
yx self update                 # Update yx itself
```

Multiple versions coexist under `~/.yaoxiang/versions/<version>/`. Each version is a complete,
self-contained toolchain tree, with the engine, Z3, and standard library locked to the same version.

### Project-Level Version Pinning

Place a `yx-toolchain.toml` in the project root (analogous to `rust-toolchain.toml`):

```toml
toolchain = "0.9.0"
```

Any `yx` command run in that directory uses the version specified by the pin, so different projects
can work with different versions.

## Environment Variables

| Variable           | Description                                                                                |
| ------------------ | ------------------------------------------------------------------------------------------ |
| `YAOXIANG_HOME`    | Overrides the installation root; defaults to `~/.yaoxiang` (CI and container environments) |
| `YAOXIANG_VERSION` | Makes the install script install the specified version instead of the latest version       |

## Networking and Mirrors (Restricted Networks)

When the current network cannot connect directly to GitHub, `yx` supports downloading through a
mirror. Configure a ghproxy-style URL prefix in `<installation root>/settings.toml` (by default,
`~/.yaoxiang/settings.toml`):

```toml
mirror = "https://ghproxy.example.com"
```

Applicable operations (`yx` appends the full GitHub URL to this prefix):

- `yx toolchain install` / `yx toolchain update`—release packages, `.sha256` verification artifacts,
  and the version query API
- `yx self update`—the same as above

Note:

- The one-click installation scripts (`install.sh` / `install.ps1`) do not read mirror configuration
  and connect directly to GitHub.
- If a download fails, `yx` suggests configuring a mirror in the error message. An unreachable
  mirror is likewise reported as a network error.

## Verify the Installation

```sh
yx --version        # Front-end version
yx run main.yx      # Any YaoXiang program
```
