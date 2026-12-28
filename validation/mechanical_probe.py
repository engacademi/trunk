"""Compare the CAD reader's independently generated measurements before and after the feature."""
from pathlib import Path
from tempfile import TemporaryDirectory
import ctypes, math, os, shutil, subprocess, sys, time

ROOT = Path(__file__).resolve().parents[1]
BASE = "a7fc414"

def wall(rx, ry, dz=0):
    # Open cylindrical wall, 31 points per rim, rotated 34 degrees round X.
    # There is no end cap or unit declaration for the reader to rely on.
    n=31
    tilt=math.radians(34)
    lines=["g Tube"]
    for z in (0,4):
        for i in range(n):
            a=2*math.pi*i/n
            x,y=rx*math.cos(a), ry*math.sin(a)
            lines.append(f"v {x:.7f} {y*math.cos(tilt)-z*math.sin(tilt):.7f} {y*math.sin(tilt)+z*math.cos(tilt)+dz:.7f}")
    for i in range(n):
        j=(i+1)%n
        lines.extend((f"f {1+i} {1+j} {1+n+j}",f"f {1+i} {1+n+j} {1+n+i}"))
    return "\n".join(lines)

def grid(z):
    # 128 * 125 quads expanded to exactly 32,000 triangles, all changed.
    lines=["g Sheet"]
    for y in range(126):
        for x in range(129):
            lines.append(f"v {x} {y} {z}")
    for y in range(125):
        for x in range(128):
            a=1+x+y*129
            lines.append(f"f {a} {a+1} {a+130} {a+129}")
    return "\n".join(lines)

def run(exe, paths):
    proc=subprocess.Popen([exe,*paths],stdout=subprocess.PIPE,encoding="utf-8")
    peak=0
    while proc.poll() is None:
        if os.name=="nt":
            class Memory(ctypes.Structure):
                _fields_=[("cb",ctypes.c_uint32),("faults",ctypes.c_uint32),("peak",ctypes.c_size_t),("rest",ctypes.c_size_t*7)]
            info=Memory()
            if ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(int(proc._handle)),ctypes.byref(info),ctypes.sizeof(info)):
                peak=max(peak,info.peak)
        time.sleep(0.004)
    result=proc.communicate()[0]
    assert proc.returncode==0
    return result,peak

def main():
    rustc = shutil.which("rustc") or str(Path.home()/".cargo/bin/rustc")
    with TemporaryDirectory() as tmp:
        out = Path(tmp)
        shutil.copyfile(ROOT/"validation/mechanical_probe.rs",out/"probe.rs")
        fixtures = ROOT/"examples/compare"
        # Acceptance registered before implementation: these independently known dimensions
        # must be derived from vertices. Every existing identical-revision case must stay empty.
        sample = (fixtures/"main/flange.obj", fixtures/"wide-bore/flange.obj")
        cases=[("flange",sample),("identical",(sample[0],sample[0]))]
        square="g Roof\nv 0 0 0\nv 4 0 0\nv 4 3 0\nv 0 3 0\n"
        for name,a,b in [
            ("tilted cylinder",wall(2,2),wall(3,3)),
            ("ellipse",wall(3,1),wall(4,1)),
            ("translation",wall(2,2),wall(2,2,6)),
            ("retessellation",square+"f 1 2 3\nf 1 3 4",square+"f 1 2 4\nf 2 3 4"),
            ("degenerate",square+"f 1 1 1",square+"f 1 2 3"),
            ("declared units", "# units: mm\n"+square+"f 1 2 3","# units: cm\n"+square+"f 1 2 3"),
            ("added and removed",square+"f 1 2 3",square.replace("Roof","Foot")+"f 1 2 3"),
            ("at limit",grid(0),grid(4)),
        ]:
            paths=tuple(out/f"{name}-{i}.obj" for i in (0,1))
            for p,model in zip(paths,(a,b)): p.write_text(model,encoding="ascii")
            cases.append((name,paths))
        for label in ("baseline","candidate"):
            if label == "candidate" and "--baseline" in sys.argv:
                continue
            def materialize(name):
                if label=="baseline":
                    return subprocess.check_output(["git","show",BASE+":src/bin/desktop/"+name],cwd=ROOT)
                return (ROOT/"crates/viewer/src"/name).read_bytes()
            (out/"scene.rs").write_bytes(materialize("scene.rs"))
            if label=="candidate":
                for name in ["metrology.rs","electrical.rs","circuit-fields.tsv"]:
                    (out/name).write_bytes(materialize(name))
            exe=out/("probe.exe" if os.name=="nt" else "probe")
            subprocess.run([rustc,"--edition=2021","--cfg",label,"-O","-A","dead_code","probe.rs","-o",str(exe)],cwd=out,check=True)
            for name,paths in cases:
                for _ in range(3):
                    result,peak=run(exe,paths)
                    print(label,name,result.strip().replace("\n","; "),f"{peak/1048576:.1f} MiB" if name=="at limit" and peak else "",flush=True)
                    if name=="identical": assert len(result.splitlines())==1
                    if name=="at limit":
                        assert int(result.split()[0]) < 750_000 and peak < 192*1048576
                    if label != "candidate": continue
                    if name=="flange": assert "26" in result and "38 mm" in result and "diameter" in result.lower()
                    if name=="tilted cylinder": assert "diameter 4 → 6 model units" in result
                    if name=="ellipse": assert "diameter" not in result and "X span" in result
                    if name=="translation": assert "Bounds center Z" in result and "diameter" not in result
                    if name=="retessellation": assert len(result.splitlines())==1
                    if name=="degenerate": assert "X span" in result and "NaN" not in result
                    if name=="declared units": assert "mm → cm" in result
                    if name=="added and removed": assert "Added" in result and "Removed" in result
                    if name=="at limit": assert "Bounds center Z 0 → 4 model units" in result

if __name__=="__main__":
    main()
