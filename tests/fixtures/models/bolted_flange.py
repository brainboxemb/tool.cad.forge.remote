from forge import Anchor, Axis, Cylinder, Hole, half

flange_diameter_mm = 100
flange_thickness_mm = 10

hub_diameter_mm = 44
hub_height_mm = 16

bore_diameter_mm = 24
bolt_diameter_mm = 9
bolt_circle_mm = 70
bolt_count = 6

flange = Cylinder(d=flange_diameter_mm, h=flange_thickness_mm, anchor=Anchor.BOTTOM)

bolt_hole = Hole(d=bolt_diameter_mm, through_all=True).on(
    flange.top, x=half(bolt_circle_mm)
)
flange = flange + bolt_hole
flange = flange.circular_pattern(bolt_hole, count=bolt_count, axis=Axis.Z)

flange = flange + Cylinder(d=hub_diameter_mm, h=hub_height_mm).on(flange.top)

flange = flange + Hole(d=bore_diameter_mm, through_all=True).on(flange.top)
