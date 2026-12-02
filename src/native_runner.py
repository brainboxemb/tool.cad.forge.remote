"""Native in-memory Forge entry. The Rust host owns transport and output paths."""
import encodings  # Match the proven plugin's frozen import bootstrap.
import json
import sys


class BuildLog:
    """Bounded text output; never write user print() to the worker JSON pipe."""

    def __init__(self):
        self.text = ""
        self.truncated = False
        self.encoding = "utf-8"

    def write(self, text):
        room = 16384 - len(self.text)
        self.text += text[:room]
        self.truncated |= len(text) > room
        return len(text)

    def flush(self):
        pass


def compile_source(source, execute_model):
    from forge import ForgeError
    from forge.forge import Forge

    forge = Forge()
    try:
        model = forge.load_model(source, filename="document://remote/model.py")
        if not execute_model:
            return {"ok": True, "ir": model.to_dict()}
        from forge.backend.solidcraft import EmbeddedConnector, SolidCraftBackend
        from _forge_host import call
        backend = SolidCraftBackend(connector=EmbeddedConnector(call))
        forge.configure_backend(backend)
        with forge:
            built = forge.execute(model)
            bodies = forge.measure()
        return {
            "ok": True,
            "bodies": list(built.created_bodies),
            "volumes_mm3": [body.volume_mm3 for body in bodies],
            "native_calls": len(backend.last_commands),
        }
    except ForgeError as error:
        return {"ok": False, "diagnostic": error.to_dict()}


log = BuildLog()
original_stdout, original_stderr = sys.stdout, sys.stderr
sys.stdout = sys.stderr = log
try:
    payload = compile_source(source, execute_model)
except Exception as error:
    payload = {"ok": False, "diagnostic": {"message": str(error), "type": type(error).__name__}}
finally:
    sys.stdout, sys.stderr = original_stdout, original_stderr
payload["log"] = {"text": log.text, "truncated": log.truncated}
result = json.dumps(payload)
