"""Native in-memory Forge entry. The Rust host owns transport and output paths."""
import json
from forge import ForgeError
from forge.forge import Forge

forge = Forge()
try:
    model = forge.load_model(source, filename="document://remote/model.py")
    if execute_model:
        from forge.backend.solidcraft import EmbeddedConnector, SolidCraftBackend
        from _forge_host import call
        backend = SolidCraftBackend(connector=EmbeddedConnector(call))
        forge.configure_backend(backend)
        with forge:
            built = forge.execute(model)
            bodies = forge.measure()
        result = json.dumps({
            "ok": True,
            "bodies": list(built.created_bodies),
            "volumes_mm3": [body.volume_mm3 for body in bodies],
            "native_calls": len(backend.last_commands),
        })
    else:
        result = json.dumps({"ok": True, "ir": model.to_dict()})
except ForgeError as error:
    result = json.dumps({"ok": False, "diagnostic": error.to_dict()})
except Exception as error:
    result = json.dumps({"ok": False, "diagnostic": {"message": str(error), "type": type(error).__name__}})
