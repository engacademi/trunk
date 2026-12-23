"""Check the website format catalog against source contracts. Run with --write to regenerate."""
import argparse
import ast
import csv
import json
import re
from pathlib import Path

TRUNK = Path(__file__).resolve().parents[1]
CATALOG = TRUNK / "research/website-formats.tsv"
FRONT = "_front/engacademy-fe/"
HEADINGS = ("space", "pattern", "operation", "review", "source")

def review(pattern,area):
    suffix = pattern.rsplit(".",1)[-1]
    if pattern==".stl" and area=="Industry project interchange": return "LTspice stimulus or STL mesh, identified by contents"
    if pattern==".dat": return "Solver output or measurement text" if area=="Mechanical" else "Vendor results, text or binary metadata"
    if pattern==".hex": return "Intel HEX firmware records" if area=="Microcontrollers" else "Simulation memory or Intel HEX firmware"
    if pattern==".eawave.json": return "Saved waveform and recording metadata"
    families = {
        "Raster preview": "png jpeg jpg webp ppm gif bmp",
        "Revision sheets and chart": "csv tsv",
        "Archive member inventory": "zip 3mf",
        "Office package structure": "xlsx pptx docx",
        "Document metadata": "pdf ttf otf",
        "Media metadata": "mp4 webm mp3 wav ogg mov mkv m4a",
        "CAD model or drawing": "sc solidcraft dxf obj stl",
        "CAD exchange inspection": "stp step dwg wrl vrml glb",
        "Native KiCad design": "kicad_pcb kicad_sch kicad_sym kicad_mod kicad_pro kicad_dru",
        "Engineering document fields": "json",
        "Circuit model source": "cir spc sp inc net lib sub mod asc asy stm sch",
        "HDL and testbench source": "v sv vh svh vhd vhdl vo vho",
        "Logic waveform transitions": "vcd",
        "Memory or firmware inspection": "mif mem coe elf uf2 hex bin",
        "Manufacturing artwork or drills": "gbr ger gerber drl xln xnc gtl gbl gts gbs gto gbo gtp gbp gko gm1 gm2 gm<number> g<number>",
        "Source or structured text": "txt log md out py xml tcl do c cpp h f qpf qsf qip sdc sdf sdo plt opj gcode inp geo msh sif html svg",
        "Stored vendor artifact": "dsn olb dat raw fft fst wlf",
    }
    return next((k for k,vs in families.items() if suffix in vs.split()),"File contents and metadata")

def space(path):
    name=path.name
    if "/materials/" in path.as_posix(): return "Materials"
    if "/mechanical/" in path.as_posix(): return "Mechanical"
    if re.search("PCB|KiCad|Gerber|Footprint|NativeProject|NativeAsset|PhysicalPackage",name,re.I): return "PCB"
    if re.search("Digital|HDL|RTL|FPGA|Testbench|Verilog",name,re.I): return "Digital and FPGA"
    if re.search("Analog|Spice|Circuit|Phasor",name,re.I): return "Analog and circuits"
    if re.search("System|Control|Signal",name,re.I): return "Systems and signals"
    if re.search("Calculator|WorkbenchUI|Fundamental|Collections",name,re.I): return "Calculators"
    return "ECE workspace"

def inventory(site):
    rows={}
    def record(area,pattern,operation,path):
        rows.setdefault((area,pattern.lower(),operation),str(path).replace("\\","/"))
    def add(area,patterns,operation,rel):
        assert (site/rel).is_file(),rel
        for pattern in patterns.split(): record(area,pattern,operation,rel)
    for discipline in ["simulation","mechanical","materials"]:
        for path in sorted((site/FRONT/"app/components"/discipline).rglob("*.tsx")):
            src=path.read_text(encoding="utf-8")
            for item in re.findall(r'''\baccept\s*=\s*(?:"([^"]+)"|'([^']+)'|\{([^}]{1,450})\})''',src):
                value=next(x for x in item if x)
                for ext in re.findall(r'''\.[a-zA-Z0-9][\w.-]*(?=[,'"\s?:|]|$)''',value):
                    record(space(path),ext,"import",path.relative_to(site))
            for match in re.finditer(r'''(?:\.download\s*=|\b(?:download|exportFile|saveFile|downloadFile|save|downloadText|downloadJSON|downloadBlob|exportText)\w*\(\s*)[\s(]*['"`]([^'"`\n]{1,180})['"`]''',src):
                ext=re.search(r'(\.[a-zA-Z][\w-]{0,14}(?:\.json)?)$',match[1].strip())
                if ext and ext[1].lower() not in (".dark-mode",".terminal-shell",".rerun-on-switch"):
                    record(space(path),ext[1],"export",path.relative_to(site))
    lib=FRONT+"lib/simulation/"
    industry=lib+"industry-files.ts"
    accepted=re.search(r"export const INDUSTRY_ACCEPT='([^']+)'", (site/industry).read_text(encoding="utf-8"))[1]
    for ext in accepted.split(","): record("Industry project interchange",ext,"import",industry)
    firmware=lib+"mcu-firmware-profiles.json"
    for profile in json.loads((site/firmware).read_text(encoding="utf-8")).values():
        for ext in profile["formats"]: record("Microcontrollers","."+ext,"firmware input",firmware)
    storage="backend/app/services/community_storage.py"
    limits=next(node.value for node in ast.parse((site/storage).read_text(encoding="utf-8")).body if isinstance(node,ast.Assign) and any(getattr(t,"id","")=="LIMITS" for t in node.targets))
    media={"application/pdf":".pdf","image/png":".png","image/jpeg":".jpg .jpeg","image/webp":".webp","video/mp4":".mp4","video/webm":".webm","audio/mpeg":".mp3","audio/wav":".wav","text/plain":".txt","text/csv":".csv"}
    for ext,mime in [("pptx","presentationml.presentation"),("xlsx","spreadsheetml.sheet"),("docx","wordprocessingml.document")]:
        media["application/vnd.openxmlformats-officedocument."+mime]="."+ext
    for k in limits.keys: add("Project files",media[ast.literal_eval(k)],"project upload",storage)
    shared=FRONT+"lib/community/design-exports.ts"
    source=(site/shared).read_text(encoding="utf-8")
    solid=source.split("export function modelChoices",1)[1].split("export async function",1)[0]
    formats=solid.split("const formats = [",1)[1].split("];",1)[0]
    for extension in re.findall(r'\["[^"]+","([^"]+)","[^"]+"\]',formats):
        record("Mechanical","."+extension,"solid export",shared)
    for extension in ("sc","json"): record("Mechanical","."+extension,"solid export",shared)
    # Selectors and native exports whose filenames are computed outside the file input.
    entries = [
        ("Mechanical",".dwg .dxf .svg .pdf .png","drawing export",FRONT+"lib/community/design-exports.ts"),
        ("Analog and circuits",".easim.json .kicad_sch .cir .sp .net .spc","project export",FRONT+"lib/community/design-exports.ts"),
        ("ECE workspace",".eawave.json","saved waveform",FRONT+"lib/community/saved-waveform.ts"),
        ("Connected project files",".png .jpg .jpeg .webp .gif .bmp .mp4 .webm .mov .mkv .mp3 .wav .ogg .m4a .docx .pptx .xlsx .pdf","provider media route",FRONT+"lib/community/file-classification.ts"),
        ("Connected project files",".js .jsx .ts .tsx .cjs .cjsx .cts .ctsx .mjs .mjsx .mts .mtsx .py .c .cpp .cc .h .hpp .rs .go .java .kt .rb .sh .sql .json .yml .yaml .htm .html .css .scss .md .toml .ini .sv .v .vhd .vhdl .xml .ipynb Makefile Dockerfile CMakeLists.txt .gitignore .env .env.*","provider source route",FRONT+"lib/community/file-classification.ts"),
        ("Connected project files",".txt .csv .tsv .log","provider text route",FRONT+"lib/community/file-classification.ts"),
        ("PCB",".eapcb.json .kicad_pcb .kicad_pro .kicad_dru","project document",lib+"space/pcb-project-files.ts"),
        ("PCB",".gm<number> .g<number>","fabrication import",lib+"space/gerber-archive.ts"),
        ("PCB","eng-academi-pcb-link.json","project companion",lib+"space/pcb-archive-files.ts"),
        ("ECE workspace",".json","retained run output","backend/app/services/space_artifacts.py"),
        ("Systems and signals",".json","pinned model package","backend/app/services/space_catalog.py"),
        ("Mechanical",".step .stl","export",FRONT+"app/components/mechanical/CADWorkspace.tsx"),
        ("Mechanical",".glb .step","export",FRONT+"app/components/mechanical/LeafEnclosure.tsx"),
        ("Mechanical","manufacture.json","export",FRONT+"app/components/mechanical/studies/Manufacture.tsx"),
        ("Mechanical","pose.json trajectory.json","export",FRONT+"app/components/mechanical/studies/Animation.tsx"),
        ("Mechanical","solid-study.json","project document",FRONT+"app/components/mechanical/studies/SolidWorkbench.tsx"),
        ("Mechanical","mechanical-run.json","export",FRONT+"app/components/mechanical/studies/Simulation.tsx"),
        ("Mechanical","native-inspection.json","export",FRONT+"app/components/mechanical/studies/NativeInspection.tsx"),
        ("Mechanical",".inp","solver input",FRONT+"app/components/mechanical/studies/ContactDeck.tsx"),
        ("Mechanical",".sif mesh.header mesh.nodes mesh.elements mesh.boundary case.json","solver input in archive",FRONT+"app/components/mechanical/studies/coupledDeckData.ts"),
        ("Mechanical",".gcode.txt","export",FRONT+"app/components/mechanical/studies/Manufacture.tsx"),
        ("PCB","manifest.json","fabrication archive manifest",lib+"space/gerber-archive.ts"),
        ("Materials",".eamat.json","project document",FRONT+"app/components/materials/OpenStudy.tsx"),
        ("Materials",".decision.json .xlsx .html .svg .csv","export",FRONT+"app/components/materials/DecisionReport.tsx"),
        ("Materials","material-decision.json material-assignment.json","export",FRONT+"app/components/materials/MaterialsWorkspace.tsx"),
        ("Calculators",".html .csv","export",FRONT+"app/components/simulation/FundamentalCalculator.tsx"),
    ]
    for row in entries: add(*row)
    return [(*key,("Source or structured text" if key[2]=="provider source route" else review(key[1],key[0])),src) for key,src in sorted(rows.items())]

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--site",type=Path,default=TRUNK.parent/"source")
    parser.add_argument("--write",action="store_true")
    args=parser.parse_args()
    records=[HEADINGS,*inventory(args.site)]
    if args.write:
        with CATALOG.open("w",newline="",encoding="utf-8") as handle:
            csv.writer(handle,delimiter="\t",lineterminator="\n").writerows(records)
    else:
        with CATALOG.open(encoding="utf-8") as handle:
            assert list(map(tuple,csv.reader(handle,delimiter="\t")))==records,"Website format contracts differ from the checked-in inventory"
    print(f"{len(records)-1} space/format/operation contracts from verified website handlers")
