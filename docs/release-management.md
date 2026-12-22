# Release Management

This repository uses automated semantic releases from the `master` branch.

## What is automated

- Semantic versioning from Conventional Commits
- `CHANGELOG.md` updates on each release
- Git tag creation in `vX.Y.Z` format
- GitHub Release creation with generated notes
- Contract artifact publishing (`.wasm`, checksums, release notes)

## Commit conventions

Use Conventional Commits in merged PRs:

- `feat:` creates a **minor** release
- `fix:` creates a **patch** release
- `perf:` creates a **patch** release
- `!` or `BREAKING CHANGE:` creates a **major** release
- `docs:`, `chore:`, `test:` do not create a release by default

Examples:

- `feat: add exam history pagination`
- `fix: prevent duplicate patient registration`
- `feat!: change record schema for normalized diagnostics`

## Workflow behavior

The release workflow is defined in `.github/workflows/release.yml`.

On each push to `master`, it:

1. Builds optimized contract `.wasm` artifacts.
2. Produces `dist/SHA256SUMS.txt`.
3. Calculates the next semantic version from commit history.
4. Updates `CHANGELOG.md`.
5. Updates `Cargo.toml` workspace version.
6. Creates/pushes a `vX.Y.Z` tag.
7. Publishes a GitHub Release and uploads artifacts:
   - `dist/*.wasm`
   - `dist/SHA256SUMS.txt`
   - `dist/RELEASE_NOTES.md`

## Scripts used by release automation

- `scripts/build_release_artifacts.sh`: builds contract wasm files and checksums.
- `scripts/prepare_release_version.sh`: updates workspace version in `Cargo.toml`.
- `scripts/generate_release_notes.sh`: creates artifact-focused release notes.

## Manual release run

You can run the workflow manually from GitHub Actions using `workflow_dispatch`.

To dry-run semantic release logic locally:

```bash
GITHUB_TOKEN=dummy npx -y \
  -p semantic-release \
  -p @semantic-release/changelog \
  -p @semantic-release/commit-analyzer \
  -p @semantic-release/exec \
  -p @semantic-release/git \
  -p @semantic-release/github \
  -p @semantic-release/release-notes-generator \
  -p conventional-changelog-conventionalcommits \
  semantic-release --dry-run
```

## Reproducible WASM builds (#652)

Release tags (`v*.*.*`) build all deployable `cdylib` contracts inside a pinned container image so any two machines produce byte-for-byte identical `.wasm` files and SHA-256 checksums:

- **Pinned image:** `docker.io/library/rust:1.85.1-bookworm@sha256:e51d0265072d2d9d5d320f6a44dde6b9ef13653b035098febd68cce8fa7c0bc4` (`--platform linux/amd64`)
- **Target:** `wasm32v1-none` (WebAssembly 1.0 MVP; required by Soroban on Rust 1.82+ because `wasm32-unknown-unknown` enables `reference-types` and `multi-value`)
- **Determinism controls:** `--locked`, `CARGO_INCREMENTAL=0`, `TZ=UTC`, `LC_ALL=C`, `SOURCE_DATE_EPOCH` pinned to the tag's `HEAD` commit timestamp, and `RUSTFLAGS` path remapping (`--remap-path-prefix=<repo>=/build --remap-path-prefix=<cargo>=/cargo`)
- **Published release assets:** `dist/*.wasm`, `dist/SHA256SUMS.txt` (sorted deterministically), and `dist/BUILD_INFO.txt` (image digest, `rustc` version, target, `SOURCE_DATE_EPOCH`, and git commit). The checksum table is also appended to the GitHub Release body.

### Reproduce a release locally

```bash
git checkout vX.Y.Z
./scripts/build_release_artifacts.sh
sha256sum -c dist/SHA256SUMS.txt
```

To verify against the published checksum file from the GitHub Release:

```bash
diff -u <(curl -fsSL https://github.com/RetinaX-Org/RetinaX/releases/download/vX.Y.Z/SHA256SUMS.txt) dist/SHA256SUMS.txt
```

### Compare with an on-chain contract hash

On Stellar/Soroban, each deployed contract instance references its uploaded executable by its SHA-256 WASM hash. Using the [Stellar CLI](https://developers.stellar.org/docs/tools/cli):

1. Read the on-chain WASM hash of the deployed contract:

   ```bash
   stellar contract info hash --id <CONTRACT_ID> --network <NETWORK>
   ```

2. Compare it against the locally built or release-downloaded `.wasm`:

   ```bash
   stellar contract info hash --wasm dist/<contract>.wasm
   ```

   Or extract the hash for `<contract>.wasm` directly from `SHA256SUMS.txt`:

   ```bash
   grep " ./<contract>.wasm$" dist/SHA256SUMS.txt
   ```

3. Optionally fetch the exact bytecode stored on-chain and verify it against `SHA256SUMS.txt`:

   ```bash
   stellar contract fetch --id <CONTRACT_ID> --network <NETWORK> --out-file onchain.wasm
   sha256sum onchain.wasm
   ```

The hex digest returned by `stellar contract info hash --id` and `sha256sum onchain.wasm` must match the entry in `dist/SHA256SUMS.txt` byte-for-byte.
