# Releasing

The owner's checklist for a numbered release (`v0.1.0`). The rolling
`snapshot` pre-release needs none of this: every push to `main` that
passes `scripts/check.sh --fast` remakes it.

Both are made by `.github/workflows/release.yml` with
`scripts/release.sh`. A tag `v*` pushed to GitHub is the only trigger of
a numbered release; nothing is published from a laptop.

## Before the tag

1. **Version.** Set `version` under `[package]` in the root `Cargo.toml`
   (it is what `pcb-maker --version` prints and what the tag is compared
   with), then run `cargo build --release` so that `Cargo.lock` follows:
   the workflow builds with `--locked` and fails on a stale lock file.
   The other crates' versions are not published anywhere and need not
   move.
2. **Notes.** Write `docs/release-notes/<version>.md` (no `v` in the file
   name: `0.1.0.md`). It becomes the release's text on GitHub and ships
   in every archive. Take "draft" out of its first line: the workflow
   refuses a tag whose notes still say draft in the title. Replace the
   numbers by those of the release commit's night, and check the
   download addresses in it name the tag
   (`.../releases/download/v<version>/...`). Relative links are fine:
   the release's text gets them as addresses on GitHub at the tag.
3. **README.** Its install block points at the `snapshot` release.
   Once a numbered release exists, point it at
   `https://github.com/floitsch/pcb-maker/releases/latest/download/<archive>`
   or at the tag.
4. **Gate**, on the commit to be tagged, with KiCad 10 on the `PATH`:

   ```sh
   cargo fmt --check
   bash scripts/check.sh                       # the full set, with the walkthrough
   python3 -I scripts/check_links.py
   bash scripts/release.sh preflight v<version>   # tag, version, notes
   bash scripts/release.sh --dry-run           # builds dist/ for this machine, publishes nothing
   python3 -I scripts/release_docs.py check dist/pcb-maker-linux-x86_64.tar.gz
   ```

   The dry run needs a clean checkout. The last line checks that the
   archive holds what a release promises and that every relative link of
   its documents resolves inside it.
5. **Push `main` and wait** for the `check` and `release` workflows of
   that commit to pass: the snapshot they publish is the same build as
   the release's, and all three platforms must have built (the snapshot
   tolerates a missing macOS or Windows archive, a numbered release does
   not). A night of `scripts/nightly.sh` on the commit is the broad
   judge of the boards.

## The tag

```sh
git tag -a v<version> -m "pcb-maker <version>" <commit>
git push origin v<version>
```

Tag the commit of step 5, not a later one.

## What the workflow does with it

On a pushed tag `v*` (`.github/workflows/release.yml`):

1. Three `build` jobs (linux-x86_64, macos-aarch64, windows-x86_64).
   Each first runs `scripts/release.sh preflight <tag>` and fails there,
   before building, when the tag is not `v` + the version in
   `Cargo.toml`, when `docs/release-notes/<version>.md` is missing or
   when its title still says draft. Linux then runs
   `scripts/check.sh --fast`; all build `--release --locked` and package
   with `scripts/release.sh package`; Linux lists its archive and checks
   its files and links (`scripts/release_docs.py check`). For a tag all
   three must succeed (on `main` only Linux must).
2. The `release` job runs whatever became of the builds. It repeats the
   preflight, downloads the archives, prints `present:` or `MISSING:`
   for each of the three and fails without publishing when one is
   missing or when a build job did not succeed. A build that found no
   runner therefore shows as a failed run that names the archive, never
   as a quiet run with nothing published.
3. `scripts/release.sh publish-tag <tag> dist` checks that the tag on
   GitHub is the commit the archives were built from, writes
   `SHA256SUMS` over the three archives and `VERSION`, and creates the
   release named after the tag with these five files and the notes as
   its text. It is a normal release, not a pre-release, and GitHub marks
   it "Latest". `gh` uploads into a draft and publishes it last, so a
   failed upload leaves a draft at most; a rerun removes that draft and
   tries again.

The `snapshot` release is not touched by a tag.

If it fails: fix the cause and rerun the failed jobs in the Actions tab
("Re-run failed jobs"), or "Run workflow" with the tag selected. A
failure in the preflight means the tag is on the wrong commit: delete
the tag (below), fix, tag again. A release that was published is never
replaced by the workflow.

## Verifying the assets

```sh
gh release view v<version>                 # not a draft, not a pre-release, five assets
mkdir check && cd check
gh release download v<version>
sha256sum -c SHA256SUMS                    # three archives and VERSION: OK
cat VERSION                                # commit: the tag's (git rev-parse v<version>^{commit})
tar xzf pcb-maker-linux-x86_64.tar.gz
pcb-maker-linux-x86_64/pcb-maker --version # pcb-maker <version> (<that commit> <date>)
python3 -I ../scripts/release_docs.py check pcb-maker-linux-x86_64.tar.gz
python3 -I ../scripts/release_docs.py check pcb-maker-macos-aarch64.tar.gz
python3 -I ../scripts/release_docs.py check pcb-maker-windows-x86_64.zip
```

Then run the notes' five commands with the downloaded Linux binary, and
read the release's page once: the links of its text must lead to files
at the tag. `SHA256SUMS` guards against a broken download, not against a
changed release: it sits beside the archives.

## Taking a release back

GitHub has no yank. In the order of how much is undone:

- **Warn**: `gh release edit v<version> --prerelease` takes "Latest"
  from it (`releases/latest/download/...` then serves the release
  before); add a line at the top of its text
  (`gh release edit v<version> --notes-file <file>`).
- **Withdraw the downloads**: `gh release delete v<version> --yes`
  removes the release and its assets and keeps the tag, so the source of
  that version stays reachable.
- **Remove the tag too**: `gh release delete v<version> --yes --cleanup-tag`,
  or `git push origin :refs/tags/v<version>` and `git tag -d v<version>`.
  Do this only within minutes of the push, for a tag on the wrong
  commit. Once anyone may have fetched the tag or an archive, do not
  reuse the number: fix and release the next patch version, and say in
  its notes what was wrong with the one before.
