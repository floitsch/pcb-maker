#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The Markdown files of a release archive and of a release's body.

An archive ships a few of the repository's documents (scripts/release.sh,
`package`), and they link to files it does not ship. Three commands:

    python3 -I scripts/release_docs.py rewrite <stage-dir> <repository-url> <ref>
        in every Markdown file under <stage-dir> (the archive's content,
        laid out as in the repository), a relative link whose target is
        not in <stage-dir> becomes the absolute address of that file in
        the repository at <ref>; a link that resolves inside stays

    python3 -I scripts/release_docs.py check <archive or directory>
        every relative link of the archive's Markdown files resolves
        inside the archive (file and heading anchor), and the files a
        release promises are there; exit 1 otherwise

    python3 -I scripts/release_docs.py body <notes.md> <repository-url> <ref>
        prints the release notes with every relative link made absolute:
        the text of a GitHub release, where relative links lead nowhere

Links are found as scripts/check_links.py finds them (not in code).
"""

import shutil
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

# Said explicitly: -I leaves the script's directory off the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_links  # noqa: E402

ROOT = check_links.ROOT

# What every archive holds beside the binary (scripts/release.sh, `package`).
REQUIRED = [
    "LICENSE",
    "README.md",
    "VERSION",
    "docs/agents.md",
    "docs/agents/contract.md",
    "docs/config-reference.md",
    "docs/constraints.md",
    "skills/pcb-maker/SKILL.md",
]
BINARIES = ["pcb-maker", "pcb-maker.exe"]


def has_scheme(link):
    return check_links.re.match(r"^[a-z][a-z0-9+.-]*:", link, check_links.re.IGNORECASE) is not None


def link_spans(text):
    """(line index, start, end, is image) of every link target in prose."""
    prose = {number for number, _ in check_links.prose_lines(text)}
    for index, line in enumerate(text.split("\n")):
        if index + 1 not in prose:
            continue
        reference = check_links.REFERENCE.match(line)
        if reference:
            yield index, reference.start(1), reference.end(1), False
            continue
        for match in check_links.LINK.finditer(check_links.without_code_spans(line)):
            yield index, match.start(1), match.end(1), match.group(0).startswith("!")


def inside(path, directory):
    try:
        path.relative_to(directory)
        return True
    except ValueError:
        return False


def absolute(repository, ref, target, fragment, image):
    """The address of a repository file at a ref."""
    relative = target.relative_to(ROOT).as_posix()
    kind = "tree" if target.is_dir() else ("raw" if image else "blob")
    address = f"{repository.rstrip('/')}/{kind}/{ref}/{relative}"
    return f"{address}#{fragment}" if fragment else address


def rewritten(text, source, repository, ref, stage=None, staged=None):
    """The text of the repository file `source` with its relative links
    made absolute, but for those that resolve under `stage` from `staged`
    (the file's copy there). Returns the text, the number of links
    changed and the problems."""
    lines = text.split("\n")
    changed = 0
    problems = []
    # From the right, so that the earlier spans of a line stay valid.
    for index, start, end, image in sorted(link_spans(text), reverse=True):
        link = lines[index][start:end]
        if has_scheme(link):
            continue
        target, _, fragment = link.partition("#")
        if target == "":
            continue
        if stage is not None:
            shipped = (staged.parent / target).resolve()
            if inside(shipped, stage) and shipped.exists():
                continue
        in_repository = (source.parent / target).resolve()
        if not inside(in_repository, ROOT) or not in_repository.exists():
            problems.append(f"{source.relative_to(ROOT)}:{index + 1}: {link}: no such file in the repository")
            continue
        lines[index] = (lines[index][:start] + absolute(repository, ref, in_repository, fragment, image)
                        + lines[index][end:])
        changed += 1
    return "\n".join(lines), changed, problems


def markdown_files(directory):
    return sorted(path for path in directory.rglob("*.md") if path.is_file())


def rewrite(stage, repository, ref):
    stage = stage.resolve()
    total = 0
    failed = False
    for staged in markdown_files(stage):
        source = ROOT / staged.relative_to(stage)
        if not source.is_file():
            print(f"{staged.relative_to(stage)}: not a file of the repository", file=sys.stderr)
            failed = True
            continue
        text, changed, problems = rewritten(staged.read_text(encoding="utf-8"), source, repository, ref,
                                            stage, staged)
        for problem in problems:
            print(problem, file=sys.stderr)
            failed = True
        if changed:
            # Bytes: no newline translation on Windows.
            staged.write_bytes(text.encode("utf-8"))
            total += changed
    print(f"{total} links to files outside the archive made absolute ({repository} at {ref})", file=sys.stderr)
    return 1 if failed else 0


def body(notes, repository, ref):
    notes = notes.resolve()
    text, _, problems = rewritten(notes.read_text(encoding="utf-8"), notes, repository, ref)
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        return 1
    sys.stdout.write(text)
    return 0


def check_directory(top):
    """The problems of an archive's content, unpacked at `top`."""
    top = top.resolve()
    problems = []
    for name in REQUIRED:
        if not (top / name).is_file():
            problems.append(f"{name}: missing")
    if not any((top / name).is_file() for name in BINARIES):
        problems.append("pcb-maker: the binary is missing")
    notes = top / "docs/release-notes"
    if not notes.is_dir() or not any(notes.glob("*.md")):
        problems.append("docs/release-notes/: no release notes")
    files = markdown_files(top)
    count = 0
    for path in files:
        for number, link in check_links.links(path):
            if has_scheme(link):
                continue
            count += 1
            where = f"{path.relative_to(top)}:{number}: {link}"
            target, _, fragment = link.partition("#")
            target_path = path if target == "" else (path.parent / target).resolve()
            if not inside(target_path, top):
                problems.append(f"{where}: leaves the archive")
            elif not target_path.exists():
                problems.append(f"{where}: not in the archive")
            elif fragment and target_path.is_file() and target_path.suffix.lower() == ".md":
                if fragment not in check_links.anchors(target_path):
                    problems.append(f"{where}: no such anchor")
    return problems, count, len(files)


def unpack(archive, directory):
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(directory)
    else:
        with tarfile.open(archive) as bundle:
            # Python 3.12's filter where there is one: no member leaves the directory.
            if hasattr(tarfile, "data_filter"):
                bundle.extractall(directory, filter="data")
            else:
                bundle.extractall(directory)
    tops = list(directory.iterdir())
    if len(tops) != 1 or not tops[0].is_dir():
        raise SystemExit(f"{archive}: expected one top directory, found {sorted(p.name for p in tops)}")
    return tops[0]


def check(target):
    if target.is_dir():
        problems, count, files = check_directory(target)
    else:
        scratch = Path(tempfile.mkdtemp(prefix="pcb-maker-archive-"))
        try:
            problems, count, files = check_directory(unpack(target, scratch))
        finally:
            shutil.rmtree(scratch, ignore_errors=True)
    for problem in problems:
        print(problem)
    print(f"{target.name}: {count} relative links checked in {files} Markdown files, {len(problems)} problems")
    return 1 if problems else 0


def main(arguments):
    if len(arguments) == 4 and arguments[0] == "rewrite":
        return rewrite(Path(arguments[1]), arguments[2], arguments[3])
    if len(arguments) == 2 and arguments[0] == "check":
        return check(Path(arguments[1]))
    if len(arguments) == 4 and arguments[0] == "body":
        return body(Path(arguments[1]), arguments[2], arguments[3])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
