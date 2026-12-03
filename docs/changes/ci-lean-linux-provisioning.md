# Avoid unused GTK/D-Bus development dependency trees in Linux CI

Remote Cargo.lock pins rfd 0.17.2 with default XDG portal/Wayland backend,
without gtk-sys/glib-sys/gobject-sys or libdbus-sys. The rfd 0.17.2
documentation confirms the GTK development headers are only needed for
the opt-in GTK backend, while the portal backend uses the D-Bus runtime.
Do not install GTK/D-Bus development headers for the current build.
Keep the actual GTK and D-Bus runtime libraries for GUI/host tests, and
keep the existing Wayland, XKB, Xvfb, Vulkan and clipboard packages.
A lock/feature regression test explicitly checks this assumption.

First qualify the relevant Linux MCP GUI profile (build and actual GUI).
Compare APT package count/download/provisioning duration to #138 baseline
104 new packages, 23 upgrades and 82.6s. Full combined dev qualification
still exercises actual SolidCraft GUI and native geometry. Manual file
dialog acceptance is not implied. If an actual build or GUI dependency
fails, restore the necessary package, never skip the gate.
No application or lock changes.
