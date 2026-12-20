// A 40 mm by 24 mm plate with an 8 mm diameter through-hole.
SetFactory("OpenCASCADE");
Rectangle(1) = {0, 0, 0, 40, 24};
Disk(2) = {20, 12, 0, 4, 4};
BooleanDifference(3) = { Surface{1}; Delete; }{ Surface{2}; Delete; };
Mesh.MeshSizeMin = 2;
Mesh.MeshSizeMax = 2;
