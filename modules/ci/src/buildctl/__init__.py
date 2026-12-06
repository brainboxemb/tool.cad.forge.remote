"""Repository tooling namespace shared by independently owned modules."""

from pkgutil import extend_path

__path__ = extend_path(__path__, __name__)
