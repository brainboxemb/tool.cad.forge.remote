from forge import Axis, Box, Cylinder, Sphere

size_mm = 50

sphere_radius_mm = size_mm / 1.5
bore_radius_mm = size_mm / 3

body = Sphere(r=sphere_radius_mm, name="CsgCube") & Box(
    size_mm, size_mm, size_mm
)

hole_x = Cylinder(r=bore_radius_mm, h=size_mm, axis=Axis.X)
hole_y = Cylinder(r=bore_radius_mm, h=size_mm, axis=Axis.Y)
hole_z = Cylinder(r=bore_radius_mm, h=size_mm, axis=Axis.Z)

body = body - (hole_x + hole_y + hole_z)
