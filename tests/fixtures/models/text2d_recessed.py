from cbpf import Box, Faces, Parameter, Sketch, Text2D

plate = Box(60, 40, 10, name="Plate")
with Sketch("Label", plane=plate.face(Faces.TOP)) as sketch:
    Text2D("IO", height=Parameter("letter_height_mm", 6)).move(
        x=Parameter("letter_x_mm", -10), y=-3
    )
model = plate - sketch.extrude(-1)
