from forge import Close, Down, Edges, Hole, Left, Path2D, Plane, Right, Sketch, Start

length_mm = 40
height_mm = 30
width_mm = 60
thickness_mm = 6
fillet_mm = 2
hole_diameter_mm = 8

with Sketch("Profile", plane=Plane.XZ) as sketch:
    Path2D(
        [
            Start(0, 0),
            Right(length_mm, name="bottom"),
            Down(thickness_mm, name="outer"),
            Left(length_mm - thickness_mm, name="shoulder"),
            Down(height_mm - thickness_mm, name="inner"),
            Left(thickness_mm, name="top"),
            Close(name="back"),
        ]
    )

body = sketch.extrude(width_mm)
body = body.fillet(fillet_mm, edges=Edges.between("outer", "shoulder"))
body = body + Hole(d=hole_diameter_mm, through_all=True).at(25, -15, 0)
model = body + Hole(d=hole_diameter_mm, through_all=True).at(25, -45, 0)
