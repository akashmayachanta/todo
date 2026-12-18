# Plan: release builds on GitHub

## Decisions so far
- Build on my own PC as now; no GitHub Actions (`release.yml` was dropped).
- Upload with the `gh` CLI from a local script; nothing is built by the script.
- Parts can be uploaded separately to the same release (`gh release upload --clobber`).
- Repo is public, so release files download without a token.

## Step 1: Set up gh (5 min, once)
- `winget install GitHub.cli`, then `gh auth login`.
- Revoke the old `ghp_OmPp…` token on github.com/settings/tokens if not done yet.

## Step 2: Script `scripts/release-github.bat <part>` (about 1 hour)
- Parts: `windows` (tasks-app.exe), `server` (Windows server + web UI, zipped), `linux` (Linux server + web UI, tar.gz), `android` (tasks.apk).
- Version comes from the part's `.version` file; tag is `v<version>`.
- Creates the release if missing, else adds or replaces the part's file.
- Warns if HEAD has moved past the tag, or a part's version differs from the tag.
- Skips a part with a message when its build output is missing.
- Open question: Linux binary location (WSL copy `~/GIT/todo/target/release`?).

## Step 3: Version handling
- Default: later uploads come from the same code as the tag.
- Alternative: separate `server-v…` releases for the server. Decide later.

## Step 4: Updates from GitHub (option A, about 1–2 hours)
- `server/src/releases.rs` checks the latest GitHub release about hourly.
- Downloads a newer `tasks.apk` / `tasks-app.exe` into its folder, then serves them as now.
- Phones and the Windows app stay unchanged; today's installs get it with no extra update.
- Option B (rejected for now): apps ask GitHub directly; needs one more update per device first.

## Later
- Encrypt data at rest (SQLCipher), about 1 day; server first.
