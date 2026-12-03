"""Identity, binary hash, and paired qualification guards without compiling Wasmtime."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from buildctl.validation_package import NAME, CASES, digest, verify_worker, verify_pair


class WorkerPackageTests(unittest.TestCase):
    def test_exact_identity_hash_and_pair(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            (root/"build").mkdir()
            binary=root/"remote"
            binary.write_bytes(b"remote")
            worker=root/NAME
            worker.write_bytes(b"worker")
            identity={"runtime":{"revision":"a"*40},"forge":{"revision":"b"*40,"step":"step0077"}}
            expected={"runtime_revision":"a"*40,"forge_revision":"b"*40,"forge_step":"step0077","guest_sha256":"c"*64}
            manifest={"schema":1,"result":"passed","executable":NAME,"executable_sha256":digest(worker),
                      "identity":expected,"lock_sha256":["d"*64]*3}
            self.assertEqual(verify_worker(root,manifest,identity,["d"*64]*3),expected)
            for bad in (dict(manifest,result="failed"),dict(manifest,executable="../worker"),
                        dict(manifest,identity=dict(expected,forge_step="step0000")),dict(manifest,lock_sha256=[])):
                with self.assertRaises(ValueError):
                    verify_worker(root,bad,identity,["d"*64]*3)
            proof={"result":"passed","identity":expected,"build_identity":identity,"binary_sha256":digest(binary),
                   "worker_sha256":digest(worker),"cases":sorted(CASES)}
            (root/"build/validation-worker.json").write_text(json.dumps(manifest),encoding="utf-8")
            evidence=root/"build/validation-acceptance.json"
            evidence.write_text(json.dumps(proof),encoding="utf-8")
            with patch("buildctl.validation_package.embedded_identity",return_value=expected):
                self.assertEqual(verify_pair(root,binary,identity),(manifest,proof))
                for bad in (dict(proof,cases=[]),dict(proof,binary_sha256="wrong"),dict(proof,worker_sha256="wrong")):
                    evidence.write_text(json.dumps(bad),encoding="utf-8")
                    with self.assertRaises(ValueError):verify_pair(root,binary,identity)
                evidence.write_text(json.dumps(proof),encoding="utf-8")
                worker.write_bytes(b"changed")
                with self.assertRaises(ValueError):verify_pair(root,binary,identity)
