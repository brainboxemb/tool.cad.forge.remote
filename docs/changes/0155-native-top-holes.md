# Independent native four-countersink plate qualification (#155)

Shared runtime #72 actual Forge source gate 47288895188 passed using
synthetic geometry. Remote #154 actual parameter integration gate
47287878998 passed. This native-only fixture is independent of the
new hole callback mode and uses the existing bounded Session, not a
second worker. Stack on #154 until the preceding milestones integrate.

Create 80 x 40 x 10 mm Box, four top-down 6 mm through holes with
12 mm 90-degree countersinks at (+/-30,+/-10), verify unique actual
feature acknowledgements and analytic volume 32000 - 504*pi.
Use actual SolidCraft 0.54.1 model.faces (reference describes cylinder
origin/axis/radius and cone apex/axis/half-angle). Verify all four
centers, actual cylindrical area 42*pi per hole and conical frustum area
9*pi*sqrt(18), 45-degree half-angle, expected cone apex at z=-1.
Save, terminate, independently reopen, repeat measurement/topology,
verify original file bytes unchanged and both children cleaned up.
No publication, desktop access or new guest command authority.
No new runtime pin beyond qualified #154 candidate. Targeted
staging-host-adapter profile retains prior actual Box and parameter tests.
