"""Use real Git trees for the cheap narrative gate, never mock a successful diff."""

import subprocess
import tempfile
import unittest
from pathlib import Path

from buildctl.change_scope import is_narrative_only, select_profile


class ChangeScopeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.git("init", "-q")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "user.name", "Fixture")
        self.write("README.md", "initial")
        self.write("src/lib.rs", "// initial")
        self.write("docs/plan.md", "initial")
        self.base = self.commit()

    def git(self, *args):
        return subprocess.check_output(
            ["git", *args], cwd=self.root, text=True, stderr=subprocess.DEVNULL
        ).strip()

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "fixture", "--allow-empty")
        return self.git("rev-parse", "HEAD")

    def test_existing_narrative_and_new_numbered_change(self):
        self.write("docs/plan.md", "new")
        self.write("docs/changes/0001-fixture.md", "new")
        self.commit()
        self.assertTrue(is_narrative_only(self.root, self.base))
        config = {"default_profile": "fast", "extended_profile": "assistant-preview"}
        for profile in config.values():
            self.assertEqual(
                select_profile(config, profile, "", "", None, self.root, self.base),
                "plan",
            )
        self.assertEqual(
            select_profile(config, "fast", "fast", "", None, self.root, self.base),
            "fast",
        )
        self.assertEqual(
            select_profile(config, "mcp-ui", "", "", None, self.root, self.base),
            "mcp-ui",
        )
        self.assertEqual(
            select_profile(
                config, "fast", "", "ubuntu-latest", None, self.root, self.base
            ),
            "fast",
        )

    def test_mixed_code_or_package_inputs_require_normal_gate(self):
        for name in (
            "src/lib.rs",
            "ci.yml",
            "build.yml",
            "Cargo.lock",
            "docs/user_manual.md",
            "docs/preview/assistant.md",
            "docs/release.md",
            "NOTICE.md",
            "LICENSES/example.md",
            "docs/changes/generated.json",
            ".github/workflows/ci.yml",
        ):
            with self.subTest(name=name):
                self.git("reset", "--hard", self.base)
                self.write("README.md", "changed")
                self.write(name, "new")
                self.commit()
                self.assertFalse(is_narrative_only(self.root, self.base))

    def test_unknown_stale_empty_deleted_or_mode_changed_refused(self):
        for base in ("", "0" * 40, "a" * 40, "HEAD"):
            self.assertFalse(is_narrative_only(self.root, base))
        self.commit()
        self.assertFalse(is_narrative_only(self.root, self.base))
        recent = self.git("rev-parse", "HEAD")
        self.write("README.md", "new")
        self.commit()
        self.assertFalse(is_narrative_only(self.root, self.base))
        self.assertTrue(is_narrative_only(self.root, recent))
        self.git("reset", "--hard", self.base)
        (self.root / "README.md").unlink()
        self.commit()
        self.assertFalse(is_narrative_only(self.root, self.base))
        self.git("reset", "--hard", self.base)
        self.git("update-index", "--chmod=+x", "README.md")
        self.git("commit", "-qm", "mode change")
        self.assertFalse(is_narrative_only(self.root, self.base))
