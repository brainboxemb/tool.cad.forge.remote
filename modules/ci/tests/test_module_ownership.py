"""Keep physical Python ownership, dependency direction and relocated tests explicit."""

import ast
import importlib.util
import json
import tomllib
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
MODULES = ROOT / "modules"
DEPENDENCIES = {
    "build": set(),
    "verification": {"build"},
    "release": {"build", "verification"},
    "ci": {"build", "verification", "release"},
}


class ModuleOwnershipTests(unittest.TestCase):
    def test_metadata_and_unique_source_ownership(self):
        actual = {p.name for p in MODULES.iterdir() if p.is_dir()}
        self.assertEqual(actual, set(DEPENDENCIES))
        sources = _sources()
        for owner, required in DEPENDENCIES.items():
            directory = MODULES / owner
            for path in ("README.md", "ci.yml", "pyproject.toml", "src", "tests"):
                self.assertTrue((directory / path).exists(), (owner, path))
            manifest = tomllib.loads(
                (directory / "pyproject.toml").read_text(encoding="utf-8")
            )
            project = manifest["project"]
            self.assertEqual(project["name"], f"forge-remote-{owner}")
            local = {
                name.split("==")[0].removeprefix("forge-remote-")
                for name in project["dependencies"]
                if name.startswith("forge-remote-")
            }
            self.assertEqual(local, required)
            policy = yaml.safe_load((directory / "ci.yml").read_text(encoding="utf-8"))
            self.assertEqual((policy["id"], policy["kind"]), (owner, "python"))
            self.assertTrue(list((directory / "tests").glob("test_*.py")), owner)
        for name, (_, path) in sources.items():
            spec = importlib.util.find_spec(name)
            self.assertIsNotNone(spec, name)
            self.assertEqual(Path(spec.origin).resolve(), path.resolve(), name)

    def test_internal_imports_have_declared_owners(self):
        sources = _sources()
        for name, (owner, path) in sources.items():
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                for imported in _local_imports(name, node):
                    if imported in sources:
                        target = sources[imported][0]
                        self.assertIn(
                            target, {owner, *DEPENDENCIES[owner]}, (name, imported)
                        )

    def test_relocated_test_identities_and_harness_paths(self):
        manifest = json.loads(
            (MODULES / "test-relocation.json").read_text(encoding="utf-8")
        )
        self.assertEqual(set(manifest["tests"]), set(manifest["test_ids"]))
        self.assertEqual(len(set(manifest["tests"].values())), len(manifest["tests"]))
        for old, new in manifest["tests"].items():
            self.assertFalse((ROOT / old).exists(), old)
            tree = ast.parse((ROOT / new).read_text(encoding="utf-8"))
            actual = {
                f"{cls.name}.{method.name}"
                for cls in tree.body
                if isinstance(cls, ast.ClassDef)
                for method in cls.body
                if isinstance(method, ast.FunctionDef)
                and method.name.startswith("test_")
            }
            self.assertTrue(set(manifest["test_ids"][old]) <= actual, new)
        for old, new in manifest["harnesses"].items():
            self.assertFalse((ROOT / old).exists(), old)
            self.assertTrue((ROOT / new).is_file(), new)
        stray = [
            str(p.relative_to(ROOT))
            for p in (ROOT / "tests").rglob("*.py")
            if not p.is_relative_to(ROOT / "tests" / "fixtures")
        ]
        self.assertFalse(stray, stray)

    def test_active_sources_do_not_invoke_relocated_harness_paths(self):
        manifest = json.loads(
            (MODULES / "test-relocation.json").read_text(encoding="utf-8")
        )
        old_paths = tuple(manifest["harnesses"])
        stale = []
        for directory in ("src", "modules", "tests", ".github"):
            for path in (ROOT / directory).rglob("*"):
                if (
                    path.suffix not in {".py", ".rs", ".yml", ".toml"}
                    or not path.is_file()
                ):
                    continue
                text = path.read_text(encoding="utf-8")
                for old in old_paths:
                    if old in text:
                        stale.append((str(path.relative_to(ROOT)), old))
        self.assertFalse(stale, stale)


    def test_public_tooling_annotations_and_definition_order(self):
        for name, (_, path) in _sources().items():
            tree = ast.parse(path.read_text(encoding="utf-8"))
            scopes = [tree, *(n for n in tree.body if isinstance(n, ast.ClassDef))]
            for scope in scopes:
                private_seen = False
                for node in scope.body:
                    if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                        continue
                    if node.name.startswith("_") and node.name != "__init__":
                        private_seen = True
                        continue
                    self.assertFalse(private_seen, (name, node.name))
                    self.assertIsNotNone(node.returns, (name, node.name))
                    arguments = [
                        *node.args.posonlyargs,
                        *node.args.args,
                        *node.args.kwonlyargs,
                    ]
                    if node.args.vararg:
                        arguments.append(node.args.vararg)
                    if node.args.kwarg:
                        arguments.append(node.args.kwarg)
                    for argument in arguments:
                        if argument.arg not in {"self", "cls"}:
                            self.assertIsNotNone(
                                argument.annotation, (name, node.name, argument.arg)
                            )


def _sources():
    result = {}
    for owner in DEPENDENCIES:
        for path in (MODULES / owner / "src").rglob("*.py"):
            if path.name in {"__init__.py", "__main__.py"}:
                continue
            name = ".".join(
                path.relative_to(MODULES / owner / "src").with_suffix("").parts
            )
            if name in result:
                raise AssertionError(f"Duplicate owner for {name}")
            result[name] = (owner, path)
    return result


def _local_imports(name, node):
    if isinstance(node, ast.Import):
        return [alias.name for alias in node.names]
    if not isinstance(node, ast.ImportFrom):
        return []
    if node.level:
        prefix = name.rsplit(".", 1)[0]
        if node.module:
            return [f"{prefix}.{node.module}"]
        return [f"{prefix}.{alias.name}" for alias in node.names]
    if node.module in {"buildctl", "remote_qualification"}:
        return [f"{node.module}.{alias.name}" for alias in node.names]
    return [node.module]
