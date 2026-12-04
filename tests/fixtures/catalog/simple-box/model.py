"""Simple Box — first native Forge DEV catalog model."""

from forge import BOTTOM, Box

length_mm = 40.0
width_mm = 30.0
height_mm = 10.0

Box(length_mm, width_mm, height_mm, anchor=BOTTOM)
