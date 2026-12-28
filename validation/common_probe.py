"""Compare exact properties and native views from two release readers on identical Git blobs."""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
from statistics import median
import struct
import subprocess
import tempfile
import wave
import zipfile

ROOT=Path(__file__).resolve().parents[1]
BASE="17ffb7f"
PROBE_TARGET=ROOT/"target/format-probe"
CONTROLS={"sweep.csv","absent.bin","flange.obj","filter.easim.json","plate.eacad.json"}
DRIVER=r'''
#[test]
fn qualify_common_formats(){
    let root=std::path::PathBuf::from(std::env::var_os("TRUNK_FORMAT_PROBE").unwrap());
    let cfg:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("cases.json")).unwrap()).unwrap();
    for c in cfg.as_array().unwrap(){
        for _ in 0..3{
            let start=std::time::Instant::now();
            let result=blob(&root,c["id"].as_str().unwrap(),c["name"].as_str().unwrap()).unwrap();
            let us=start.elapsed().as_micros();
            let observed=match result{
                /*DOCUMENT*/
                Preview::Cad(ref d) if !d.items.is_empty() && d.drawing.is_some()=>"cad drawing",
                Preview::Objects(ref s) if !s.objects.is_empty()=>match s.kind {
                    super::scene::Kind::Solid=>"solid",super::scene::Kind::Circuit=>"circuit"
                },
                Preview::Note(_)=>"metadata",Preview::Absent=>"absent",Preview::Text(_)=>"text",
                Preview::Pixels(ref p) if p.size==[2,1]=>"image",Preview::Sheet(_)=>"sheet",_=>"other"
            };
            println!("OBS\t{}\t{}\t{us}",c["name"].as_str().unwrap(),observed);
        }
    }
}
'''

def specialty_fixtures():
    exported=ROOT/"validation/engineering-fixtures"
    sample=ROOT/"examples/compare/main"
    def circle(radius):
        return f"""ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Circular section'),'2;1');
FILE_NAME('section.step','2026-01-01T00:00:00',('Trunk'),('Eng Academi'),'Trunk','Trunk','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=DIRECTION('',(0.,0.,1.));
#3=DIRECTION('',(1.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);
#5=CIRCLE('Section',#4,{radius});
ENDSEC;
END-ISO-10303-21;
""".encode()
    board='(kicad_pcb (version 20240108) (generator "pcbnew") (footprint "R_0603" (uuid "r1") (at 12 15 90) (property "Reference" "R1") (pad "1" smd rect (at 0 0) (size 1.25 2.5) (layers "F.Cu" "F.Paste"))))'
    revised_board={"format":"engacademi.pcb.project.v1","document":{
        "format":"engacademi.kicad.document.v1","board":board.replace("1.25 2.5","1.5 3.25"),
        "project":"{}","rules":None},"design":{"id":"regulator"}}
    return [
        ("circle.stp",circle("13.0"),"#5 / CIRCLE radius (model units)","13.0"),
        ("revised-circle.step",circle("19.125"),"#5 / CIRCLE radius (model units)","19.125"),
        ("block.step",(exported/"block.step").read_bytes(),"Entities","350"),
        ("coupon-mesh.json",(exported/"coupon-mesh.json").read_bytes(),"Tetrahedra","60"),
        ("cooling.eamat.json",(exported/"cooling.eamat.json").read_bytes(),"document / items / part / lowK","293.15"),
        ("driver.vcd",(sample/"drive.vcd").read_bytes(),"Recorded changes","15"),
        ("revised-driver.vcd",(sample.parent/"wide-bore/drive.vcd").read_bytes(),"driver.enable @ 55","1"),
        ("regulator.kicad_pcb",board.encode(),"kicad_pcb/footprint r1/pad 1/size","1.25 2.5"),
        ("revised-regulator.eapcb.json",json.dumps(revised_board).encode(),"kicad_pcb/footprint r1/pad 1/size","1.5 3.25"),
        ("flange.obj",(sample/"flange.obj").read_bytes(),"","solid"),
        ("filter.easim.json",(sample/"filter.easim.json").read_bytes(),"","circuit"),
        ("plate.eacad.json",(sample/"plate.eacad.json").read_bytes(),"","cad drawing"),
    ]

def fixture(root):
    def packed(names):
        stream=io.BytesIO()
        with zipfile.ZipFile(stream,"w",zipfile.ZIP_DEFLATED) as f:
            for name in names: f.writestr(name,b"<content/>")
        return stream.getvalue()
    stream=io.BytesIO()
    with wave.open(stream,"wb") as w:
        w.setnchannels(1);w.setframerate(16000);w.setsampwidth(2);w.writeframes(b"\0\0"*160)
    fixtures=[
        ("evidence.zip",packed(["mesh.obj","report.pdf"]),"Archive members","2"),
        ("design.xlsx",packed(["xl/workbook.xml","xl/worksheets/sheet1.xml"]),"Worksheet parts","1"),
        ("signal.wav",stream.getvalue(),"Sample rate (Hz)","16000"),
        ("report.pdf",b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n%%EOF","PDF version","1.7"),
        ("manifest.json",b'{"circuit":{"amp":1.25}}',"$/circuit/amp","1.25"),
        ("sweep.csv",b"X,Y\n0,1\n3,4\n","","sheet"),
        ("board.ppm",b"P6\n2 1\n255\n\x01\x23\x45\x67\x89\xab","","image"),
        ("attachment.ttf",(ROOT/"assets/brand/Podkova.ttf").read_bytes(),"Outline format","TrueType"),
        ("vendor.wlf",b"\0\xfc\x22\x92","Header bytes","00 FC 22 92"),
        ("large.zip",packed([f"report/{i}.txt" for i in range(1400)]),"Directory coverage","First 512 of 1400 member names")
    ]+specialty_fixtures()
    result=[]
    for name,data,key,value in fixtures:
        ident=subprocess.check_output(["git","hash-object","-w","--stdin"],input=data,cwd=root).decode().strip()
        result.append(dict(id=ident,name=name,key=key,value=value,expected="field" if key else value))
    result.append(dict(id="0"*40,name="absent.bin",key="",value="absent",expected="absent"))
    (root/"cases.json").write_text(json.dumps(result),encoding="utf-8")
    return {c["name"]:c["expected"] for c in result}

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--baseline-only",action="store_true")
    args=parser.parse_args()
    cargo=shutil.which("cargo") or str(Path.home()/".cargo/bin/cargo")
    with tempfile.TemporaryDirectory() as tmp:
        temp=Path(tmp)
        fixture_repo=temp/"objects";fixture_repo.mkdir()
        subprocess.run(["git","init","-q"],cwd=fixture_repo,check=True)
        expected=fixture(fixture_repo)
        for mode in ("baseline","candidate"):
            if mode=="candidate" and args.baseline_only:break
            src=temp/mode;src.mkdir()
            paths=["src","assets","examples","validation","research","Cargo.toml","Cargo.lock","build.rs"]
            if mode=="baseline":
                archive=subprocess.check_output(["git","archive","--format=zip",BASE,*paths],cwd=ROOT)
                with zipfile.ZipFile(io.BytesIO(archive)) as z:z.extractall(src)
            else:
                for name in [*paths,"crates"]:
                    path=ROOT/name
                    if path.is_dir():shutil.copytree(path,src/name,ignore=shutil.ignore_patterns("__pycache__","*.png") if name=="validation" else None)
                    else:shutil.copyfile(path,src/name)
            doc='Preview::Document(ref d) if d.value(c["key"].as_str().unwrap())==c["value"].as_str()=>"field",Preview::Document(_)=>"wrong field",'
            with (src/"src/bin/desktop/preview.rs").open("a",encoding="utf-8") as f:f.write(DRIVER.replace("/*DOCUMENT*/",doc if mode=="candidate" else ""))
            env=dict(os.environ,TRUNK_FORMAT_PROBE=str(fixture_repo))
            out=subprocess.check_output([cargo,"test","--locked","--release","--features","desktop,development-api","--bin","trunk-gui","--target-dir",str(PROBE_TARGET),"qualify_common_formats","--","--nocapture"],cwd=src,env=env,text=True)
            rows=[l.split("\t")[1:] for l in out.splitlines() if l.startswith("OBS\t")]
            assert len(rows)==len(expected)*3
            failed=[]
            successful=[]
            nonempty_hits=[]
            controls=0
            for name,wanted in expected.items():
                cases=[(found,int(us)) for file,found,us in rows if file==name]
                print(mode,name,cases,flush=True)
                hits=[us for found,us in cases if found==wanted]
                assert len(cases)==3
                successful.extend(hits)
                if name!="absent.bin":
                    nonempty_hits.extend(hits)
                if name in CONTROLS:
                    controls+=len(hits)
                if (mode=="candidate" or name in CONTROLS) and len(hits)!=len(cases):
                    failed.append(name)
            elapsed=[int(us) for name,_,us in rows if name!="absent.bin"]
            print(f"{mode}: completed {len(rows)}; matched {len(successful)}/{len(rows)}; "
                  f"previous controls {controls}/{len(CONTROLS)*3}; "
                  f"nonempty read median {median(elapsed)/1000:.1f} ms, "
                  f"range {min(elapsed)/1000:.1f}-{max(elapsed)/1000:.1f} ms; "
                  f"matched nonempty read median {median(nonempty_hits)/1000:.1f} ms",flush=True)
            assert not failed, f"{mode} unmet expectations: {', '.join(failed)}"

if __name__=="__main__":main()
