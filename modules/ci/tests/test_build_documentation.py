"""Keep current documentation navigable and change IDs stable."""

import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CHANGES = ROOT / "docs" / "changes"
INDEX = ROOT / "docs" / "change-index.md"
CHANGE_NAME = re.compile(r"(\d{4})-[a-z0-9][a-z0-9-]*\.md\Z")
INDEX_LINK = re.compile(r"\]\(changes/([^()]+\.md)\)")
MIGRATION_ROW = re.compile(
    r"^\| `([^\x60]+\.md)` \| \[[^]]+\]\(changes/([^()]+\.md)\) \|", re.M
)
LOCAL_LINK = re.compile(r"\]\(([^()\s]+)\)")


class DocumentationTests(unittest.TestCase):
    def test_change_ids_are_unique_numbered_and_indexed(self):
        names = {path.name for path in CHANGES.glob("*.md")}
        matches = [CHANGE_NAME.fullmatch(name) for name in sorted(names)]
        self.assertTrue(
            all(matches),
            sorted(name for name in names if not CHANGE_NAME.fullmatch(name)),
        )
        ids = [match.group(1) for match in matches]
        self.assertEqual(len(ids), len(set(ids)), "duplicate change-document ID")
        indexed = INDEX_LINK.findall(INDEX.read_text(encoding="utf-8"))
        self.assertEqual(len(indexed), len(set(indexed)), "duplicate index entry")
        self.assertEqual(
            set(indexed), names, "change index must list every numbered document"
        )

    def test_legacy_paths_have_an_indexed_replacement_and_no_live_references(self):
        rows = MIGRATION_ROW.findall(INDEX.read_text(encoding="utf-8"))
        self.assertTrue(rows)
        old_names = [old for old, _ in rows]
        self.assertEqual(len(old_names), len(set(old_names)))
        for old, new in rows:
            self.assertFalse((CHANGES / old).exists(), old)
            self.assertTrue((CHANGES / new).is_file(), new)
        # Match standalone legacy filenames, never the suffix of a new numbered
        # filename. Scan tracked text only, not generated builds or dependencies.
        pattern = re.compile(
            r"(?<![\w-])(?:" + "|".join(map(re.escape, old_names)) + r")(?![\w-])"
        )
        tracked = (
            subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT)
            .decode("utf-8")
            .split("\0")
        )
        stale = []
        for name in tracked:
            if not name or name == "docs/change-index.md":
                continue
            path = ROOT / name
            if path.suffix not in {
                ".md",
                ".rs",
                ".py",
                ".yml",
                ".yaml",
                ".toml",
                ".json",
                ".txt",
            }:
                continue
            text = path.read_text(encoding="utf-8")
            for line_no, line in enumerate(text.splitlines(), 1):
                for match in pattern.finditer(line):
                    # An immutable historical GitHub URL is not a live path.
                    prefix = line[: match.start()]
                    if re.search(
                        r"https://github\.com/brainboxemb/tool\.cad\.forge\.remote/blob/[0-9a-f]{40}/docs/changes/$",
                        prefix,
                    ):
                        continue
                    stale.append(f"{name}:{line_no}: {match.group()}")
        self.assertFalse(stale, "\n".join(stale))

    def test_current_documentation_relative_links_exist(self):
        paths = [
            "README.md",
            "AGENTS.md",
            "docs/design.md",
            "docs/plan.md",
            "docs/handoff.md",
            "docs/developer_manual.md",
            "docs/user_manual.md",
            "docs/change-index.md",
            "docs/release.md",
        ]
        missing = []
        for name in paths:
            path = ROOT / name
            for link in LOCAL_LINK.findall(path.read_text(encoding="utf-8")):
                if "://" in link or link.startswith(("#", "mailto:")):
                    continue
                target = link.split("#", 1)[0]
                if target and not (path.parent / target).exists():
                    missing.append(f"{name}: {link}")
        self.assertFalse(missing, "\n".join(missing))

    def test_portable_manual_links_refer_to_packaged_files_or_repository(self):
        # The packager flattens docs/preview and the two manuals into the
        # archive root. Repository-only relative links would break there.
        packaged = {
            "README.md",
            "user_manual.md",
            "developer_manual.md",
            "LICENSE",
            "NOTICE.md",
            "CHANGELOG.md",
            "LICENSES/",
        }
        missing = []
        for name in (
            "docs/preview/README.md",
            "docs/preview/assistant.md",
            "docs/user_manual.md",
            "docs/developer_manual.md",
        ):
            for link in LOCAL_LINK.findall((ROOT / name).read_text(encoding="utf-8")):
                if "://" in link or link.startswith(("#", "mailto:")):
                    continue
                target = link.split("#", 1)[0]
                if target and target not in packaged:
                    missing.append(f"{name}: {link}")
        self.assertFalse(missing, "\n".join(missing))
