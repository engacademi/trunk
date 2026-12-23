# Mounting plate mesh

Copy `plate.geo` into an empty Trunk project. The input defines a 40 × 24 mm plate with a central 8 mm hole. Use Gmsh with its OpenCASCADE geometry kernel to generate triangular elements and check the saved mesh.

```text
trunk run -- gmsh plate.geo -2 -format msh2 -o plate.msh -nopopup
trunk run -- gmsh plate.msh -check -nopopup
trunk commit -m "Mesh the 8 mm mounting hole"
```

The first command records the discretized geometry. The check validates mesh consistency. A structural stress result would additionally require material properties, loads, constraints and a structural solver.
