from forge import Box, Faces, Sketch, SlotArcThreePoint2D

plate = Box(80, 80, 5)
with Sketch("Slots", plane=plate.face(Faces.TOP)) as sketch:
    SlotArcThreePoint2D((20, 0), (0, 20), (-20, 0), 6)

model = plate - sketch.extrude(through_all=True)
