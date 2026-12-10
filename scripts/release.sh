#!/usr/bin/env bash
# Copyright (C) 2026 Toit contributors.
#
# The releases, as .github/workflows/release.yml makes them: the rolling
# `snapshot` pre-release
# (https://github.com/floitsch/pcb-maker/releases/tag/snapshot) on every
# push to main, and a release per version tag (v0.1.0; docs/releasing.md).
# By hand, for a maintainer with `gh` installed and logged in, the
# snapshot:
#
#   bash scripts/release.sh             # build, check, package and publish HEAD
#   bash scripts/release.sh --dry-run   # the same without publishing (dist/ only)
#
# The steps, also called one by one by the workflow:
#
#   bash scripts/release.sh package <platform> <binary> <dist>
#       writes <dist>/pcb-maker-<platform>.tar.gz (the binary, README.md,
#       LICENSE, VERSION, docs/agents.md, docs/agents/, docs/constraints.md,
#       docs/config-reference.md, docs/release-notes/,
#       skills/pcb-maker/SKILL.md) and <dist>/VERSION (the commit, its
#       date, the build date); for a windows-* platform
#       <dist>/pcb-maker-<platform>.zip, the binary in it named
#       pcb-maker.exe. A link of these documents to a file the archive
#       does not hold becomes that file's address on GitHub at the commit
#       (scripts/release_docs.py; needs python3)
#   bash scripts/release.sh publish <dist>
#       updates the `snapshot` release in place (it is created where there
#       is none, never deleted first): the tag moves to HEAD, every archive
#       in <dist>, VERSION and SHA256SUMS are uploaded over the old ones,
#       and an asset <dist> does not have is removed
#
# The tagged release's steps (the workflow's on a pushed tag v*):
#
#   bash scripts/release.sh preflight <tag>
#       fails unless <tag> is v<the version of Cargo.toml> and
#       docs/release-notes/<version>.md exists and its title no longer
#       says "draft"
#   bash scripts/release.sh archives <dist>
#       says which of the three platforms' archives <dist> has and fails
#       when one is missing
#   bash scripts/release.sh publish-tag <tag> <dist>
#       the two checks above, then creates the release <tag> (not a
#       pre-release) with the three archives, VERSION and SHA256SUMS, its
#       text docs/release-notes/<version>.md with the links made absolute.
#       The tag must be on GitHub at HEAD. A published release is never
#       replaced; a draft a failed try left is.
#
# Publishing replaces the whole release's content: a local run on Linux
# publishes linux-x86_64 only (the next push to main brings macos-aarch64
# and windows-x86_64 back).
# HEAD must be clean and on origin (the tag is made on GitHub's copy).

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
tag=snapshot
repository=https://github.com/floitsch/pcb-maker
# What a tagged release must hold.
platforms=(linux-x86_64 macos-aarch64 windows-x86_64)

usage() {
  echo "usage: $0 [--dry-run] | package <platform> <binary> <dist> | publish <dist>" >&2
  echo "       $0 preflight <tag> | archives <dist> | publish-tag <tag> <dist>" >&2
  exit 2
}

# Writes <dist>/VERSION for HEAD.
version_file() {
  local dist="$1"
  mkdir -p "$dist"
  {
    echo "commit $(git rev-parse HEAD)"
    echo "committed $(git log -1 --format=%cI HEAD)"
    echo "built $(date -u +%Y-%m-%d)"
  } > "$dist/VERSION"
}

# A Python 3 of this machine (GitHub's Windows runners call it python).
python_command() {
  local candidate
  for candidate in python3 python; do
    if "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 8))' > /dev/null 2>&1; then
      echo "$candidate"
      return 0
    fi
  done
  echo "no Python 3.8 or newer (python3, python) for scripts/release_docs.py" >&2
  return 1
}

archive_name() {
  case "$1" in
    windows-*) echo "pcb-maker-$1.zip" ;;
    *) echo "pcb-maker-$1.tar.gz" ;;
  esac
}

package() {
  local platform="$1" binary="$2" dist="$3"
  local stage="pcb-maker-$platform"
  local work
  version_file "$dist"
  work="$(mktemp -d)"
  mkdir -p "$work/$stage/docs" "$work/$stage/skills/pcb-maker"
  local archive program=pcb-maker python
  archive="$(archive_name "$platform")"
  case "$platform" in
    windows-*) program=pcb-maker.exe ;;
  esac
  python="$(python_command)"
  cp "$binary" "$work/$stage/$program"
  cp README.md LICENSE "$dist/VERSION" "$work/$stage/"
  cp docs/agents.md docs/constraints.md docs/config-reference.md "$work/$stage/docs/"
  cp -r docs/agents docs/release-notes "$work/$stage/docs/"
  cp skills/pcb-maker/SKILL.md "$work/$stage/skills/pcb-maker/"
  # The documents link to files that stay behind (the README to most of
  # docs/): those links become addresses on GitHub at this commit.
  "$python" -I scripts/release_docs.py rewrite "$work/$stage" "$repository" "$(git rev-parse HEAD)"
  case "$archive" in
    *.zip)
      # An absolute path for the archive: the tools run inside $work.
      # GitHub's Windows runners have 7z and no zip.
      local target
      target="$(cd "$dist" && pwd)/$archive"
      rm -f "$target"
      if command -v zip > /dev/null; then
        (cd "$work" && zip -q -r "$target" "$stage")
      else
        (cd "$work" && 7z a -tzip -bso0 -bsp0 "$target" "$stage")
      fi
      ;;
    *) tar czf "$dist/$archive" -C "$work" "$stage" ;;
  esac
  rm -r "$work"
  echo "$dist/$archive"
}

# One try of the publish: creates the release where there is none, else
# updates it in place (see publish).
publish_once() {
  local sha="$1" short="$2" notes="$3"
  shift 3
  if ! gh release view "$tag" > /dev/null 2>&1; then
    gh release create "$tag" --prerelease --target "$sha" --title "Snapshot $short" --notes "$notes" "$@"
    return
  fi
  gh api -X PATCH "repos/{owner}/{repo}/git/refs/tags/$tag" -f sha="$sha" -F force=true > /dev/null || return 1
  gh release upload "$tag" --clobber "$@" || return 1
  local have name keep file
  have="$(gh release view "$tag" --json assets -q '.assets[].name')" || return 1
  for name in $have; do
    keep=0
    for file in "$@"; do
      [ "$(basename "$file")" = "$name" ] && keep=1
    done
    if [ "$keep" = 0 ]; then
      gh release delete-asset "$tag" "$name" --yes || return 1
    fi
  done
  gh release edit "$tag" --prerelease --draft=false --target "$sha" --title "Snapshot $short" --notes "$notes" > /dev/null
}

publish() {
  local dist="$1"
  local sha short notes
  sha="$(git rev-parse HEAD)"
  short="$(git rev-parse --short HEAD)"
  shopt -s nullglob
  local archives=("$dist"/pcb-maker-*.tar.gz "$dist"/pcb-maker-*.zip)
  shopt -u nullglob
  if [ ${#archives[@]} -eq 0 ]; then
    echo "no archives in $dist" >&2
    exit 1
  fi
  [ -f "$dist/VERSION" ] || version_file "$dist"
  local sum=(sha256sum)
  command -v sha256sum > /dev/null || sum=(shasum -a 256)
  local names=()
  local archive
  for archive in "${archives[@]}"; do
    names+=("$(basename "$archive")")
  done
  (cd "$dist" && "${sum[@]}" "${names[@]}" VERSION > SHA256SUMS)
  notes="Automatic build of \`$sha\` ($(git log -1 --format=%cs HEAD)), the latest commit on \`main\` that passed \`scripts/check.sh --fast\`.

Archives: $(printf '%s\n' "${names[@]}" | sed 's/^/`/; s/$/`/' | paste -sd, - | sed 's/,/, /g'). Each holds the \`pcb-maker\` binary (\`pcb-maker.exe\` in the Windows archive), README.md, LICENSE, VERSION, docs/agents.md with docs/agents/, docs/constraints.md, docs/config-reference.md, docs/release-notes/ and skills/pcb-maker/SKILL.md. KiCad 10 (\`kicad-cli\`) must be on the PATH, or \`PCB_KICAD_CLI\` must name it; on Windows KiCad's install directory is found without either. The Windows build is tested without KiCad only (README.md, \"Windows\").

This is a moving pre-release: every push to \`main\` replaces it. To pin a version, keep the archive and record the commit in \`VERSION\` (\`pcb-maker --version\` prints it), or build that commit from source (\`git checkout <commit> && cargo build --release\`)."
  # The release is updated in place and never deleted first: a failing
  # GitHub call must not leave no release at all (on 2026-11-25 the delete
  # went through and the create did not). The tag moves to this commit, the
  # archives are replaced, VERSION and SHA256SUMS last, and an asset this
  # build does not have (a platform whose build failed) is removed, so no
  # asset of an older commit survives a successful publish. GitHub's API
  # fails now and then, so the whole update is tried a few times.
  local attempt files=("${archives[@]}" "$dist/VERSION" "$dist/SHA256SUMS")
  for attempt in 1 2 3 4 5; do
    if publish_once "$sha" "$short" "$notes" "${files[@]}"; then
      return 0
    fi
    echo "publish: attempt $attempt failed" >&2
    sleep 30
  done
  echo "publish: the release was not updated" >&2
  exit 1
}

# The version of the root package in Cargo.toml.
cargo_version() {
  sed -n '/^\[package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1
}

# An error, also as an annotation where GitHub runs this.
problem() {
  echo "$*" >&2
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    echo "::error::$*"
  fi
}

# The tag is this tree's version and its notes are written.
preflight() {
  local release_tag="$1" version notes
  version="$(cargo_version)"
  if [ -z "$version" ]; then
    problem "no version in Cargo.toml's [package]"
    exit 1
  fi
  if [ "$release_tag" != "v$version" ]; then
    problem "the tag $release_tag is not v$version, the version in Cargo.toml"
    exit 1
  fi
  notes="docs/release-notes/$version.md"
  if [ ! -f "$notes" ]; then
    problem "$notes is missing: the release's text"
    exit 1
  fi
  if head -n 1 "$notes" | grep -qi draft; then
    problem "$notes still says draft in its title: $(head -n 1 "$notes")"
    exit 1
  fi
  echo "$release_tag: version $version, notes $notes"
}

# Which of the platforms' archives <dist> has; fails when one is missing.
archives() {
  local dist="$1" platform name missing=()
  for platform in "${platforms[@]}"; do
    name="$(archive_name "$platform")"
    if [ -s "$dist/$name" ]; then
      echo "present: $name"
    else
      echo "MISSING: $name"
      missing+=("$name")
    fi
  done
  if [ ${#missing[@]} -gt 0 ]; then
    problem "not published: ${#missing[@]} of ${#platforms[@]} archives missing (${missing[*]}); that platform's build failed, was cancelled or found no runner"
    exit 1
  fi
}

publish_tag() {
  local release_tag="$1" dist="$2"
  preflight "$release_tag"
  archives "$dist"
  local version sha remote python
  version="$(cargo_version)"
  sha="$(git rev-parse HEAD)"
  python="$(python_command)"
  if ! remote="$(gh api "repos/{owner}/{repo}/commits/$release_tag" -q .sha)"; then
    problem "the tag $release_tag is not on GitHub; push it first"
    exit 1
  fi
  if [ "$remote" != "$sha" ]; then
    problem "the tag $release_tag is at $remote on GitHub and HEAD is $sha: the archives are not the tag's"
    exit 1
  fi
  [ -f "$dist/VERSION" ] || version_file "$dist"
  if ! grep -q "^commit $sha\$" "$dist/VERSION"; then
    problem "$dist/VERSION is not of $sha: the archives are another commit's"
    exit 1
  fi
  local sum=(sha256sum)
  command -v sha256sum > /dev/null || sum=(shasum -a 256)
  local names=() platform
  for platform in "${platforms[@]}"; do
    names+=("$(archive_name "$platform")")
  done
  (cd "$dist" && "${sum[@]}" "${names[@]}" VERSION > SHA256SUMS)
  local body
  body="$(mktemp)"
  "$python" -I scripts/release_docs.py body "docs/release-notes/$version.md" "$repository" "$release_tag" > "$body"
  local files=() name
  for name in "${names[@]}" VERSION SHA256SUMS; do
    files+=("$dist/$name")
  done
  # gh creates a draft, uploads and then publishes it, so a failing call
  # leaves a draft at most, which the next try removes. A published
  # release is never touched: its archives may already be in use.
  local attempt draft
  for attempt in 1 2 3; do
    if draft="$(gh release view "$release_tag" --json isDraft -q .isDraft 2> /dev/null)"; then
      if [ "$draft" != true ]; then
        problem "the release $release_tag is already published and is not replaced (docs/releasing.md, \"Taking a release back\")"
        exit 1
      fi
      echo "removing the draft $release_tag an earlier try left" >&2
      gh release delete "$release_tag" --yes || true
    fi
    if gh release create "$release_tag" --verify-tag --title "$release_tag" --notes-file "$body" "${files[@]}"; then
      rm -f "$body"
      echo "published $repository/releases/tag/$release_tag"
      return 0
    fi
    echo "publish-tag: attempt $attempt failed" >&2
    sleep 30
  done
  rm -f "$body"
  problem "the release $release_tag was not published"
  exit 1
}

# The host's platform name, as the archives call it.
host_platform() {
  local os arch
  case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) echo "unsupported system $(uname -s)" >&2; exit 1 ;;
  esac
  case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    arm64 | aarch64) arch=aarch64 ;;
    *) echo "unsupported machine $(uname -m)" >&2; exit 1 ;;
  esac
  echo "$os-$arch"
}

case "${1:-}" in
  package) [ $# -eq 4 ] || usage; package "$2" "$3" "$4"; exit 0 ;;
  publish) [ $# -eq 2 ] || usage; publish "$2"; exit 0 ;;
  preflight) [ $# -eq 2 ] || usage; preflight "$2"; exit 0 ;;
  archives) [ $# -eq 2 ] || usage; archives "$2"; exit 0 ;;
  publish-tag) [ $# -eq 3 ] || usage; publish_tag "$2" "$3"; exit 0 ;;
  --dry-run) [ $# -eq 1 ] || usage; dry_run=1 ;;
  "") dry_run=0 ;;
  *) usage ;;
esac

if ! git diff --quiet HEAD --; then
  echo "the checkout has uncommitted changes; a release is built from a commit" >&2
  exit 1
fi
if [ "$dry_run" = 0 ]; then
  command -v gh > /dev/null || { echo "gh (the GitHub CLI) is not installed" >&2; exit 1; }
  git fetch --quiet origin
  if [ -z "$(git branch -r --contains HEAD)" ]; then
    echo "HEAD $(git rev-parse --short HEAD) is not on origin; push it first" >&2
    exit 1
  fi
fi

bash scripts/check.sh --fast
cargo build --release --locked --bin pcb-maker
dist="$root/dist"
rm -rf "$dist"
package "$(host_platform)" target/release/pcb-maker "$dist"
if [ "$dry_run" = 1 ]; then
  echo "dry run: $dist is what would be published"
  exit 0
fi
publish "$dist"
