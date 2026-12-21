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
- npm: the pnpm listing has no `--prod`, because Vite and esbuild bundle packages imported from `devDependencies` (the popup's workspace packages, and `yaml`, `semver`, `strip-json-comments` and the `@fig` helpers inlined into the compiled specs). Build and test tools are listed as well; the file's header says so.

## Fails closed

Nothing is written, and every offender is named, when:

- a package declares no licence expression (a licence file alone is not enough: the allow-list cannot be checked);
- a licence expression cannot be satisfied from the allow-list in `ALLOWED_LICENSES` (the list is fixed; adding an id is the owner's decision; `OR` needs one allowed side, `AND` needs all);
- a package has no licence text file and its licence needs one (all but `0BSD`, `CC-PDDC`, `CC0-1.0`, `Unlicense`), unless `fallbacks.json` maps its `name@version` to a reason the owner has checked;
- a vendored licence file is missing or blank, or a vendored entry names a crate that is not a workspace member;
- a path dependency outside the workspace is compiled in;
- the npm listing lacks `yaml` or `semver`, which the compiled specs inline (a sign that it was made without the spec compiler's `devDependencies`);
- an input file is missing, is not JSON, or has an unexpected shape.

Licence files are read only from the top level of the package directory plus cargo's `license_file`. Only a file whose name starts with `LICENSE`, `LICENCE`, `COPYING` or `UNLICENSE`, or cargo's `license_file`, counts as the licence text; files whose names start with `NOTICE` or `COPYRIGHT` are printed as well but are not enough on their own. Files ending in `.js`, `.mjs`, `.cjs`, `.ts`, `.json`, `.rs`, `.py`, `.sh`, `.toml`, `.yml` or `.yaml` are never read, and blank files are skipped. Symbolic links are never followed, files outside the package directory are refused, files over 1 MiB fail, and control characters are replaced.

A package named in `OWN_NPM_PACKAGES` is left out only when its folder is inside the repository and not under any `node_modules` folder; a package of the same name anywhere else is listed as third-party code.

## Vendored code

Third-party code kept in this repository is listed in the `VENDORED` table in `generate.mjs`. To add an entry, give the ecosystem (`cargo` or `npm`), name, version, the workspace crate whose presence in the build includes it (`includedWith`; `null` for npm), the upstream URL, the SPDX licence, and the repository-relative paths of its licence files. Commit the upstream licence files next to the code.

`crates/alacritty_terminal/LICENSE-APACHE`, `crates/macos-utils/accessibility-master/LICENSE-MIT` and `crates/figterm/src/input/LICENSE.termwiz` were written from facts looked up second-hand rather than copied from upstream, so the owner compares them with the upstream files before the first release.

## Tests

`node --test scripts/notices/generate.test.mjs`
