from enum import Enum

from forge import Box, Edges, component


class CornerType(Enum):
    SHARP = "sharp"
    FILLET = "fillet"
    CHAMFER = "chamfer"


@component
class CornerBracket:
    inner_corner_type = CornerType.FILLET
    inner_corner_size_mm = 4

    def build(self):
        body = Box(60, 40, 12)
        match self.inner_corner_type:
            case CornerType.FILLET:
                body = body.fillet(self.inner_corner_size_mm, edges=Edges.VERTICAL)
            case CornerType.CHAMFER:
                body = body.chamfer(self.inner_corner_size_mm, edges=Edges.VERTICAL)
            case CornerType.SHARP:
                pass
            case _:
                raise ValueError("Invalid inner corner type")
        return body


model = CornerBracket(inner_corner_type=CornerType.CHAMFER)
