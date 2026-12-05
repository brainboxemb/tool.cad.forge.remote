from forge import BOTTOM, Box, Boss, Faces, Lip, Rest, SnapFit
size_mm = 8
model = Box(50, 40, 8, anchor=BOTTOM, name='Plate') + Boss(d=10, h=size_mm, hole_d=3).at(0, 0, 8)
