# Changelog

Notable changes to ShellCue are recorded here, newest first.

## Unreleased

- ShellCue begins as a fork of Amazon's open-sourced Fig terminal autocomplete, with login, telemetry and AI features removed.
- The version number restarts at 0.1.0.
- `shellcue update` shows the installed version and where releases are found. ShellCue does not update itself.
- Suggestions no longer come from running a project's own code or from contacting a server.
- A suggested name that holds spaces or special characters is inserted escaped or quoted, so the shell reads it as one plain word.
- A spec with several versions always uses the newest one.
