# Changelog

Notable changes to ShellCue are recorded here, newest first.

## Unreleased

- ShellCue begins as a fork of Amazon's open-sourced Fig terminal autocomplete, with login, telemetry and AI features removed.
- The version number restarts at 0.1.0.
- `shellcue update` shows the installed version and where releases are found. ShellCue does not update itself.
- Suggestions no longer come from running a project's own code or from contacting a server.
- A suggested name that holds spaces or special characters is inserted escaped or quoted, so the shell reads it as one plain word.
- A spec with several versions always uses the newest one.
- History suggestions are off unless `beta.history.mode` is set to `show` or `history_only`. Only then does ShellCue read your zsh history (the newest 5000 entries, with `fc -R; fc -ln -5000` in a login zsh), and it forgets it when the setting is turned off. ShellCue keeps no command history of its own, and the `beta.history.customCommand` and `autocomplete.history.disableLoading` settings are gone.
- The popup no longer logs what you type, what it inserts, parser results, command lines or command output; logs carry lengths, counts and error kinds instead.
- A suggested name with spaces is now single-quoted (`'my file'`) rather than backslash-escaped.
- A file or folder whose name contains a line break is no longer offered, and no longer shows up as made-up names split at the break.
- The record of which names you insert, used to rank suggestions, keeps at most 100 commands and 100 names per command.
- ShellCue no longer stores the commands you run. The desktop app no longer passes each finished command to the popup. On start it deletes what earlier versions stored: the `history` table in `data.sqlite3` and the `history` file in its data folder.
- While a command runs, ShellCue ignores shell-integration markers in its output. At any time, output can no longer forge a new-command signal or lock or unlock the markers, because those need the terminal's own session id, and it can no longer switch logging (see below). A flood of markers can no longer freeze the terminal.
- A folder or user name containing control characters can no longer end or forge a shell-integration marker: the zsh integration leaves the characters out of what it reports, and does not report a current folder whose name has one.
- The shell integration can no longer set ShellCue's log level.
- A bracketed paste or keystroke with invalid UTF-8 is passed to the shell unchanged instead of stopping the keyboard.
- The popup receives only the `HOME`, `PATH` and `PWD` variables from your shell environment, not the whole environment.
- Logs no longer contain what you type, the edit buffer, pasted, inserted or initial text, command lines, the arguments, environment or folder of a program run for suggestions, window titles or terminal output, at any log level; they carry kinds, counts and lengths instead.
- On Linux, ShellCue listens only for the four IBus input-context messages it uses, and connects to IBus only over a local `unix:` socket.
- The macOS input method logs errors only, no longer logs the bundle ids of other apps, and starts a fresh `imk.log` each launch.
- With `shellcue-term.enabled` set to false, a new terminal starts your normal shell instead of closing.
- ShellCue's sockets are private to your user, and what each socket accepts is restricted. As an extra barrier, the desktop app, `shellcue-term` and `shellcue` check that the program at the other end of a connection is one of ShellCue's own; on the app's socket and each terminal's socket, a client of yours whose program can no longer be read, as when it has already exited, is let in, and on Linux the app's socket also accepts GNOME Shell (`/usr/bin/gnome-shell`) run by you, which runs ShellCue's GNOME extension. This check does not stop a determined program running as you. ShellCue refuses a socket or socket folder that belongs to another user, is a link, or can be changed by others. On Linux without `XDG_RUNTIME_DIR`, the sockets and logs live under `~/.cache/shellcue-run` (or `$XDG_CACHE_HOME/shellcue-run`) instead of a shared `/tmp` folder.
- A terminal's own socket takes only the shell's context update and `shellcue doctor`'s check; typing into the terminal and key interception come only from the desktop app. `shellcue doctor` no longer types a test line into your terminal.
- Diagnostics (`shellcue debug diagnostics`, `shellcue doctor`) no longer include what is typed at the prompt, your shell environment, your aliases or the terminal's session id; `shellcue _ dump-state` no longer includes shell context or a session secret, and the unused handshake secret is gone.
- The desktop app's log level can be set over its socket only to error, warn, info or debug.
- Messages over 16 MiB are refused, a program run for suggestions returns at most 2 MiB of output and 2 MiB of errors, and a client that stops reading can no longer make the app or terminal queue without limit.
- Ctrl+R (toggle history mode) and `autocomplete.navigateToHistory` do nothing while history suggestions are off, instead of emptying the popup. With `beta.history.mode` set to `show`, Ctrl+R switches between the usual list and history suggestions only; with `history_only`, between history suggestions and spec suggestions.
- The app acts on an intercepted key only when it comes from the most recently active terminal and the app is intercepting keys for it, and the popup acts on it only while it is showing suggestions for that terminal; what the key inserts goes to that terminal, never to one remembered earlier. The desktop app no longer relays a terminal's claimed parent session to the other terminals.
- Escape followed by a byte that is not valid UTF-8 reaches the shell in the order typed, and the next key no longer arrives with Alt held.
- A suggestion name or typed text containing characters such as `(` or `+` no longer breaks the highlighting in the popup, and the popup no longer logs the name when highlighting fails.
- A spec's own suggestion that starts with `~/` keeps `~/` outside the quotes, so it still expands to your home folder.
- When ShellCue drops the old `history` table from `data.sqlite3`, it runs `VACUUM` on the database once, so the file keeps no freed pages from that table.
- `shellcue doctor` reports a missing terminal socket as missing before checking its permissions, and its hint no longer says the folder is a temporary one the OS clears.
- The popup's page is served with a Content-Security-Policy header, which also forbids `<base>` tags, form submissions and embedding the page in a frame; the page's own policy tag forbids `<base>` tags and form submissions too. On Linux the popup's web view no longer has clipboard access.
- The app reads only PNG images; icon-theme icons in other formats fall back to ShellCue's own icons, as XPM icons already did.
- Removed unused dependencies (`aws-types`, `convert_case`, `keyboard-types`, `system-configuration`, `semver` in the parser package, `deep-object-diff`, `rand` and `indoc` in the command-line tool, `@types/semver` in the popup), and `rfd` is now built only for macOS. `yaml` in the spec compiler is now 2.9.1.
- Removed the developer setup script, the bug report template that linked to Amazon Q, and other leftover files. The README now says ShellCue is built only inside virtual machines.
- ShellCue changes `.zshrc` and `.zprofile` by writing a new file next to them and renaming it into place, so a crash or full disk can no longer leave them empty or cut short. A symlinked dotfile stays a symlink and the file it points to is changed; its permissions are kept.
- Uninstalling the shell integration backs up a dotfile before changing it, removes only the lines ShellCue added, and leaves a dotfile without ShellCue lines untouched. Install and uninstall also work on a dotfile that is not valid UTF-8, keeping every byte they do not remove. For a dotfile without ShellCue lines, installing and then uninstalling leaves it byte for byte as it was, also when it does not end in a line break.
- A `settings.json` that cannot be read as settings (it is not valid JSON, or it is JSON but not an object) is no longer replaced with an empty one: ShellCue runs with default settings, logs only the file's path and the line and column of the problem (never its content), and refuses to save settings until the file is fixed. The message says to fix the file by hand or to run `shellcue doctor`. A new settings file is created readable only by you, and settings are saved through a new file renamed into place.
- `shellcue doctor`'s fix for a corrupt settings file keeps a copy at `settings.json.broken-<UTC time>` next to it before starting an empty one, and prints both paths.
- Uninstalling on macOS no longer edits `~/.hyper.js` or `~/.config/kitty/kitty.conf`.
- In a JetBrains terminal, the zsh integration no longer finds the IDE through Spotlight and sources its `.zshenv` files.
- Removed `shellcue debug sample`, which wrote to `/tmp/fig-sample`, and the unused hidden commands `shellcue _ callback` and `shellcue _ ipc`.
- The `.deb` and the macOS app include `THIRD-PARTY-NOTICES.txt` with the licences and copyright notices of the third-party code in ShellCue. The build stops if a dependency's licence is not on the allowed list or its licence text cannot be found; a `NOTICE` or `COPYRIGHT` file alone, a blank file or a source file does not count as a licence text. The only exceptions are the exact package versions listed, each with its reason, in `scripts/notices/fallbacks.json`: a package that publishes no licence file is listed with its declared licence, a crate that declares only a licence file is listed with that file, and a build or test tool none of whose files ships is left out.
- Changing a setting starts from what `settings.json` holds at that moment, so a hand edit made while ShellCue runs, including the repair of a file that could not be read, is no longer overwritten with the settings ShellCue loaded earlier.
