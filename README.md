# ShellCue

Terminal autocomplete: a sprig cut free.

ShellCue adds IDE-style completions to your terminal for hundreds of command-line tools such as `git`, `npm` and `docker`. It runs locally: no account, no telemetry, no AI.

It works in zsh only, not in bash or other shells. It supports macOS; Linux support is experimental: see "Linux status" below.

## ⚡️ Installation

No release has been published yet. When one is, its one-line install command will stand here and on the [releases page](https://github.com/abandisch/shellcue/releases). ShellCue for macOS needs a Mac with Apple Silicon.

## 🐧 Linux status

Linux support is experimental. It is offered as it is, in the hope that it is useful, with no promise that it will work on your computer or keep working. ShellCue has only been tried inside two virtual machines, Ubuntu 24.04 (GNOME 46) and Ubuntu 26.04 (GNOME 50), both on arm64, and never on a physical computer. What follows is a report of what was seen there, not a guarantee.

- **Shell.** ShellCue needs zsh, as on macOS. It does not work in bash or in any other shell. Ubuntu starts bash in new terminals unless you change that, and stock Ubuntu does not include zsh. ShellCue does not install zsh or change your login shell; to do it yourself, run `sudo apt install zsh`, then `chsh -s /usr/bin/zsh`, then log out and log in again, then run `shellcue setup`. `shellcue setup` and `shellcue doctor` say when zsh is missing or is not your login shell.
- **Terminals.** ShellCue shows completions only in terminals it knows. Tried: GNOME Terminal on Ubuntu 24.04; Ptyxis (the default terminal) and GNOME Terminal on Ubuntu 26.04. No other Linux terminal has been tried.
- **Xorg sessions** have been tried on Ubuntu 24.04 and do not need the GNOME Shell extension described next. Ubuntu 26.04 has no Xorg session.
- **Wayland sessions** have been tried only under GNOME. There ShellCue learns where the terminal window is from its own GNOME Shell extension, which declares GNOME 45, 46, 47 and 50; only 46 and 50 have been tried. The extension comes with the package and stays switched off until you say yes in `shellcue setup` or run `shellcue integrations install gnome-shell-extension`. After the package is installed, one log-out and log-in is needed before the extension can load. To switch the extension off again, run `shellcue integrations uninstall gnome-shell-extension`. No other Wayland desktop is handled.
- **GNOME 48 and 49, and anything newer than 50, are not supported yet.**

Known problems:

- **The desktop shell sometimes failed at log-out.** In the Ubuntu 26.04 test virtual machine GNOME Shell did not stop cleanly at 2 of 13 log-outs with ShellCue's app and extension set up: once it hung and was stopped after five seconds, once it crashed. It stopped cleanly at all 19 log-outs without the extension. These are few log-outs, so it is not known whether ShellCue plays a part. The cause has not been found.
- **GNOME may then switch off all your extensions.** When the desktop shell fails shortly after log-in, as it did once in that virtual machine when a session was ended 16 seconds after it began, GNOME itself switches off every user extension, not only ShellCue's, and completions stop appearing on Wayland. `shellcue doctor` says when GNOME has user extensions switched off and shows the command that switches them back on. ShellCue does not run that command for you.
- **Black or frozen screen in the Ubuntu 24.04 test virtual machine.** The screen sometimes went black, or froze on an old picture, at log-out or log-in. The session itself kept running, and resizing the virtual machine's window brought the picture back. It was first noticed with the app running and the extension switched on, and later also seen in that virtual machine before ShellCue was installed, so it may come from the virtual machine and not from ShellCue. The cause has not been found.
- After the ShellCue app is restarted, completions come back only once you switch to another window and back.

## 🚀 Start Contributing

### Prerequisites

- MacOS
  - Xcode 13 or later
  - Brew

### 1. Clone repo

```shell
git clone https://github.com/abandisch/shellcue.git
```

### 2. Setup
Hassle-free setup:
```shell
npm run setup
```

Or if you'd like to DIY:

<details>
<summary>Manual Setup</summary>
<div>

### 1. Install platform dependencies

For Debian/Ubuntu:

```shell
sudo apt update
sudo apt install build-essential pkg-config jq dpkg curl wget cmake clang libssl-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev valac libibus-1.0-dev libglib2.0-dev sqlite3 libxdo-dev protobuf-compiler
```
### 2. Install Rust toolchain using [Rustup](https://rustup.rs):

```shell
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup default stable
```

To format Rust files with `cargo +nightly fmt`, as below, install the nightly toolchain:

```shell
rustup toolchain install nightly
```

For MacOS development make sure the right targets are installed:

```shell
rustup target add aarch64-apple-darwin
```

### 3. Setup the pinned toolchain using [`mise`](https://mise.jdx.dev)

Add mise integrations to your shell:

For zsh:
```shell
echo 'eval "$(mise activate zsh)"' >> "${ZDOTDIR-$HOME}/.zshrc"
```

For bash:
```shell
echo 'eval "$(mise activate bash)"' >> ~/.bashrc
```

For fish:
```shell
echo 'mise activate fish | source' >> ~/.config/fish/config.fish
```

Do not install pnpm separately: the repo refuses to run with any pnpm version other than the one pinned in `package.json`.

Install the pinned Node, pnpm and protoc versions (Rust is pinned by `rust-toolchain.toml` and installed by rustup) using:

```shell
mise trust
mise install
```

### 4. Install the JavaScript dependencies

Run `pnpm` in the root directory:

```shell
pnpm install --ignore-scripts
```

</div>
</details>


### 3. Start Local Development
To compile and run the `shellcue` CLI:
```shell
cargo run --bin q_cli
```

> To run a specific subcommand, append `-- <command name>`. For example, to run `shellcue doctor`, you can run `cargo run --bin q_cli -- doctor`

To run tests for the CLI crate:
```shell
cargo test -p q_cli
```

To format Rust files:
```shell
cargo +nightly fmt
```

To run clippy:
```shell
cargo clippy --locked --workspace --color always -- -D warnings
```



## 🏗️ Project Layout

Several projects live here:

- [`autocomplete`](packages/autocomplete-app/) - The autocomplete react app
- [`figterm`](crates/figterm/) - figterm, our headless terminal/pseudoterminal that
  intercepts the user’s terminal edit buffer.
- [`q_cli`](crates/q_cli/) - the `shellcue` CLI
- [`fig_desktop`](crates/fig_desktop/) - the Rust desktop app, uses
  [`tao`](https://docs.rs/tao/latest/tao/)/[`wry`](https://docs.rs/wry/latest/wry/)
  for windowing/webviews
- [`fig_input_method`](crates/fig_input_method/) - The input method used to get cursor
  position on macOS

Other folder to be aware of

- [`scripts/vm/`](scripts/vm/) - Build steps that run inside virtual machines: the
  macOS app bundle is assembled in the macOS build VM, driven by
  `scripts/vm/mac-host.sh`, and the Linux package in the Ubuntu desktop VM,
  driven by `scripts/vm/linux-host.sh`
- [`scripts/release/`](scripts/release/) - Release tooling: the signing key
  script, the install script template and the release notes, used by
  `.github/workflows/release.yml`
- [`crates/`](crates/) - Contains all internal rust crates
- [`packages/`](packages/) - Contains all internal npm packages
- [`proto/`](proto/) -
  [protocol buffer](https://developers.google.com/protocol-buffers/) message
  specification for inter-process communication
- [`tests/`](tests/) - Contain integration tests for the projects




## 🛡️ Security

See [SECURITY.md](SECURITY.md) for more information.

## 📜 Licensing

This repo is dual licensed under MIT and Apache 2.0 licenses.

ShellCue is a fork of [Amazon Q Developer CLI autocomplete](https://github.com/aws/amazon-q-developer-cli-autocomplete), which grew out of [Fig](https://github.com/withfig/autocomplete). It is an independent project and is not affiliated with, endorsed by or supported by Amazon or AWS.
