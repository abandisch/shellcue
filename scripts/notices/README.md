# Third-party notices

`generate.mjs` writes `THIRD-PARTY-NOTICES.txt`: ShellCue's own licence texts, a summary table, and for every third-party Rust crate and npm package its licence, source and every licence text file it ships. It uses only Node built-ins.

## Inputs

Run from the repository root, in the build VM:

```
cargo metadata --format-version 1 --locked --offline --filter-platform <target triple> > cargo-metadata.json
pnpm licenses list --json --filter "@shellcue/autocomplete-app..." --filter "@shellcue/spec-compiler" > pnpm-licenses.json
node scripts/notices/generate.mjs --cargo-metadata cargo-metadata.json --pnpm-licenses pnpm-licenses.json --out THIRD-PARTY-NOTICES.txt
```

- Rust: the crates reachable from the shipped crates (`fig_desktop`, `fig_input_method`, `figterm`, `q_cli`) through normal dependencies. Crates reached only through build or dev dependencies are left out.
- npm: the pnpm listing has no `--prod`, because Vite and esbuild bundle packages imported from `devDependencies` (the popup's workspace packages, and `yaml`, `semver`, `strip-json-comments` and the `@fig` helpers inlined into the compiled specs). Build and test tools are listed as well, except those in the `not-shipped` table of `fallbacks.json`; the file's header says so.

## Fails closed

Nothing is written, and every offender is named, when:

- a package declares no licence expression (a licence file alone is not enough: the allow-list cannot be checked), unless it is a crate named in the `licence-file-only` table;
- a licence expression cannot be satisfied from the allow-list in `ALLOWED_LICENSES` (the list is fixed; adding an id is the owner's decision; `OR` needs one allowed side, `AND` needs all);
- a package has no licence text file and its licence needs one (all but `0BSD`, `CC-PDDC`, `CC0-1.0`, `Unlicense`), unless it is named in the `no-licence-text` table;
- `fallbacks.json` is malformed (see below);
- a vendored licence file is missing or blank, or a vendored entry names a crate that is not a workspace member;
- a path dependency outside the workspace is compiled in;
- the npm listing lacks `yaml` or `semver`, which the compiled specs inline (a sign that it was made without the spec compiler's `devDependencies`);
- an input file is missing, is not JSON, or has an unexpected shape.

Licence files are read only from the top level of the package directory plus cargo's `license_file`. Only a file whose name starts with `LICENSE`, `LICENCE`, `COPYING` or `UNLICENSE`, or cargo's `license_file`, counts as the licence text; files whose names start with `NOTICE` or `COPYRIGHT` are printed as well but are not enough on their own. Files ending in `.js`, `.mjs`, `.cjs`, `.ts`, `.json`, `.rs`, `.py`, `.sh`, `.toml`, `.yml` or `.yaml` are never read, and blank files are skipped. Symbolic links are never followed, files outside the package directory are refused, files over 1 MiB fail, and control characters are replaced.

A package named in `OWN_NPM_PACKAGES` is left out only when its folder is inside the repository and not under any `node_modules` folder; a package of the same name anywhere else is listed as third-party code.

## Exceptions: `fallbacks.json`

Each entry is the owner's checked decision about one exact version, with the reason in plain words. The file holds at most three tables, and nothing else:

- `no-licence-text`: keys `cargo:<name>@<version>` or `npm:<name>@<version>`. The package is listed with its declared licence, authors, source, any `NOTICE` or `COPYRIGHT` texts, the reason, and the sentence that it publishes no licence file.
- `licence-file-only`: keys `cargo:<name>@<version>`, for a crate with a `license_file` and no licence expression. The crate is listed with the licence `see licence file` and that file's text; the file must exist and not be blank.
- `not-shipped`: npm keys `<name>@<version>`, never applied to crates. The package is left out of the notices and named on standard output. The name may end in `*` directly after a `/` or `-` (for example `@esbuild/*@0.25.3`), which matches names that start with the text before the `*`; there is no other wildcard. An entry that would match `yaml`, `semver` or a name in `OWN_NPM_PACKAGES` is refused. Only build and test tools whose files are never copied into the shipped files belong here.

Versions are always exact. An entry that matches no package in a run is not an error, because the packages differ per platform; such entries are named on standard error.

## Vendored code

Third-party code kept in this repository is listed in the `VENDORED` table in `generate.mjs`. To add an entry, give the ecosystem (`cargo` or `npm`), name, version, the workspace crate whose presence in the build includes it (`includedWith`; `null` for npm), the upstream URL, the SPDX licence, and the repository-relative paths of its licence files. Commit the upstream licence files next to the code.

`crates/alacritty_terminal/LICENSE-APACHE`, `crates/macos-utils/accessibility-master/LICENSE-MIT` and `crates/figterm/src/input/LICENSE.termwiz` were written from facts looked up second-hand rather than copied from upstream, so the owner compares them with the upstream files before the first release.

## Tests

`node --test scripts/notices/generate.test.mjs`
