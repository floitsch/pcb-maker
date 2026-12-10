# Copyright (C) 2026 Florian Loitsch.
"""Tests of scripts/release_docs.py: the links of a release archive."""

import shutil
import sys
import tarfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import release_docs  # noqa: E402

ROOT = release_docs.ROOT
REPOSITORY = "https://example.org/owner/project"


def stage(tmp_path):
    """An archive's content as scripts/release.sh lays it out, the binary a stub."""
    top = tmp_path / "pcb-maker-test"
    (top / "docs").mkdir(parents=True)
    (top / "skills/pcb-maker").mkdir(parents=True)
    for name in ("README.md", "LICENSE", "docs/agents.md", "docs/constraints.md", "docs/config-reference.md",
                 "skills/pcb-maker/SKILL.md"):
        shutil.copy(ROOT / name, top / name)
    shutil.copytree(ROOT / "docs/agents", top / "docs/agents")
    shutil.copytree(ROOT / "docs/release-notes", top / "docs/release-notes")
    (top / "VERSION").write_text("commit 0\n")
    (top / "pcb-maker").write_text("")
    return top


def test_links_in_code_and_absolute_links_stay(tmp_path):
    text = "\n".join([
        "[shipped](docs/agents.md#x) [gone](docs/handover.md#state) ![picture](docs/images/placement-interf-u.gif)",
        "`[code](docs/handover.md)` <https://example.org> [site](https://example.org/a) [here](#limits)",
        "```",
        "[fenced](docs/handover.md)",
        "```",
        "[folder](benchmarks/)",
        "[ref]: docs/handover.md",
    ])
    top = tmp_path / "top"
    (top / "docs").mkdir(parents=True)
    (top / "docs/agents.md").write_text("")
    out, changed, problems = release_docs.rewritten(text, ROOT / "README.md", REPOSITORY, "abc", top, top / "README.md")
    assert problems == []
    assert changed == 4
    lines = out.split("\n")
    assert lines[0] == (f"[shipped](docs/agents.md#x) [gone]({REPOSITORY}/blob/abc/docs/handover.md#state) "
                        f"![picture]({REPOSITORY}/raw/abc/docs/images/placement-interf-u.gif)")
    assert lines[1:5] == text.split("\n")[1:5]
    assert lines[5] == f"[folder]({REPOSITORY}/tree/abc/benchmarks)"
    assert lines[6] == f"[ref]: {REPOSITORY}/blob/abc/docs/handover.md"


def test_a_link_to_no_file_is_a_problem():
    _, changed, problems = release_docs.rewritten("[x](docs/no-such-file.md)", ROOT / "README.md", REPOSITORY, "abc")
    assert changed == 0
    assert len(problems) == 1 and "no such file" in problems[0]


def test_the_body_has_no_relative_link():
    for notes in sorted((ROOT / "docs/release-notes").glob("*.md")):
        text, _, problems = release_docs.rewritten(notes.read_text(encoding="utf-8"), notes, REPOSITORY, "v0")
        assert problems == []
        for index, start, end, _ in release_docs.link_spans(text):
            link = text.split("\n")[index][start:end]
            assert release_docs.has_scheme(link) or link.startswith("#"), link


def test_the_shipped_documents_resolve_after_the_rewrite(tmp_path):
    top = stage(tmp_path)
    # As shipped, the README points at files the archive lacks.
    problems, _, _ = release_docs.check_directory(top)
    assert any("not in the archive" in problem or "leaves the archive" in problem for problem in problems)
    assert release_docs.rewrite(top, REPOSITORY, "abc") == 0
    problems, count, files = release_docs.check_directory(top)
    assert problems == []
    assert count > 0 and files > 10


def test_a_missing_file_and_a_broken_link_fail_the_check(tmp_path):
    top = stage(tmp_path)
    assert release_docs.rewrite(top, REPOSITORY, "abc") == 0
    (top / "docs/agents/contract.md").unlink()
    (top / "LICENSE").unlink()
    problems, _, _ = release_docs.check_directory(top)
    assert "LICENSE: missing" in problems
    assert "docs/agents/contract.md: missing" in problems
    assert any(problem.endswith("not in the archive") and "contract.md" in problem for problem in problems)


def test_an_archive_is_checked_unpacked(tmp_path, capsys):
    top = stage(tmp_path)
    assert release_docs.rewrite(top, REPOSITORY, "abc") == 0
    archive = tmp_path / "pcb-maker-test.tar.gz"
    with tarfile.open(archive, "w:gz") as bundle:
        bundle.add(top, arcname=top.name)
    assert release_docs.check(archive) == 0
    assert "0 problems" in capsys.readouterr().out
