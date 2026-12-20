# Windows simulator evidence

The Trunk 0.1.0 CLI invoked installed tools with explicit arguments in separate, newly initialized projects. The source fixtures and reproduction commands are under [examples](../examples/README.md). These are functional controls for the client. They measure neither solver speed nor general simulator compatibility.

| Fixture | Tool | First run and independent check |
| --- | --- | --- |
| RC filter | LTspice 26.1.1 on Windows | Both batch runs exited successfully. Each binary AC result contained 81 points. At 1584.893192 Hz, the stored output magnitude changed from 0.708586968 V for 100 nF to 0.415241697 V for 220 nF. Both match the one-pole response at the sampled frequency. |
| Digital counter | ModelSim Intel FPGA Edition 10.5b | Compilation and simulation reported zero errors and warnings. The testbench reached count 4 at 42 ns. The independent VCD read showed `b100` after the fourth rising edge at 35 ns. |
| Mounting plate | Gmsh 4.15.2 using its OpenCASCADE kernel | A 2 mm mesh on the plate with the 8 mm hole produced 326 nodes and 657 elements including boundary and point entities. A second invocation loaded the saved MSH2 file and passed Gmsh's duplicate-node, duplicate-element and isolated-node checks. |

The RC comparison used full Git objects to read each committed LTspice RAW file. A separate reader split at the UTF-16LE `Binary:\n` marker, identified the `V(out)` column, decoded the complex float64 rows and selected the sample nearest 1584.89 Hz. The analytic control was `1 / sqrt(1 + (2π f R C)²)`. Switching back to `main` restored the original RAW file's SHA-256 digest, `78920e3ecc5ed4854a180de9a8825b57f0280c8c067121b0234e20678cbb7286`. The alternative RAW digest was `cc5e0bc8ba73be15ceafa9ac9c9aea4204bae5ce2cfad87ca0bf6384f96e5caf`. New runs record different dates and local paths in their headers, so compare a restored file against the original generated in the same trial.

Gmsh's Python wheel supplies a script entry point. The Windows run invoked the environment's `python.exe` and that entry point explicitly. The example also documents the equivalent standalone `gmsh` executable. The mounting-plate test covers geometry and meshing. It did not solve a structural load case. ngspice, macOS and Linux simulator executions were not exercised in this trial.
