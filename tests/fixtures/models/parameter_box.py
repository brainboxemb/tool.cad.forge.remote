from forge import Box, Parameter, half, midpoint, num

width_mm = 60
wall_mm = 3
inner_mm = width_mm - 2 * wall_mm
height_mm = Parameter("height_mm", 10)
scale_ratio = 2
unused_mm = 99
_count = num(scale_ratio)

Box(inner_mm, midpoint(width_mm, inner_mm), half(height_mm) * scale_ratio)
