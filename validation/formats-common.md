# Website file contracts and shared format qualification

[The machine-readable inventory](../research/website-formats.tsv) records 311 space, filename and operation combinations across 183 distinct patterns. Each row identifies the source handler and describes the desktop review. The twelve groups distinguish desktop interchange, simulation runs, editable designs, connected-provider routing and native project uploads. For example, GIF is recognized when supplied by a connected project provider, whereas native project storage specifically lists PNG, JPEG and WebP.

The inventory was checked against Eng Academi website revision `e390874ef6c7e52fb87c7860b51f39c2a9bcdeec`. The verifier reads live file-picker declarations, download handlers, the industry project list, the microcontroller target profiles, native storage MIME policy and the model-export matrix. Direct entries cover named project documents and solver-bundle members generated outside a file picker. The source column identifies the applicable implementation for every row. [Website export chooser](https://github.com/engacademi/engacademi_web/blob/e390874ef6c7e52fb87c7860b51f39c2a9bcdeec/_front/engacademy-fe/lib/community/design-exports.ts) · [Industry import registry](https://github.com/engacademi/engacademi_web/blob/e390874ef6c7e52fb87c7860b51f39c2a9bcdeec/_front/engacademy-fe/lib/simulation/industry-files.ts) · [Project storage](https://github.com/engacademi/engacademi_web/blob/e390874ef6c7e52fb87c7860b51f39c2a9bcdeec/backend/app/services/community_storage.py)

Run `python validation/website_formats.py --site PATH_TO_WEBSITE` to compare the catalog with the source checkout. The Rust catalog test checks each listed filename or suffix against the desktop dispatch functions. The per-family checks establish what those handlers can read. `trunk formats FILENAME` reports the applicable website contracts. A Git revision can also store unlisted file types.

| Family | Desktop review |
| --- | --- |
| Raster | Bounded JPEG, PNG, WebP, PPM, GIF and BMP thumbnails. Animated GIF uses a still image. |
| ZIP and 3MF | Member paths, declared expanded sizes, per-member CRC32 and entry counts. The reader verifies directory offsets and member names without decompressing files. ZIP64 and multi-disk archives are outside this preview. |
| DOCX, PPTX and XLSX | Package parts, embedded media and conventional worksheet or slide part counts. Trunk can identify changed worksheet XML members. CSV and TSV have the separate interactive sheet and chart view. |
| PDF | Declared PDF version and byte size. Page rendering remains available through the exported file. |
| MP4, M4A, MOV, WebM, MKV, Ogg, WAV and MP3 | Available container or header fields. This includes clock rate/duration for supported MP4 movie headers, WAV sample rate/depth/length, and MPEG audio rate/channels. The desktop review has no playback controls. |
| Fonts, binary glTF | TTF/OTF table directory; GLB v2 scene resource counts. |
| JSON and source | JSON Pointer values and structural counts. Source formats and solver companion files have bounded text comparisons. HTML, SVG, HDL, macros and program sources are never executed for preview. |
| Proprietary binary artifacts | File size and bounded header bytes where semantic decoding is unavailable. Identical displayed metadata can accompany differing file contents. |

Each revision retains the existing 8 MiB input limit for previews. Larger files retain their Git revision identity and remain exportable. Shared JSON structural review caps parsed input at 1 MiB and displays at most 1,024 nodes. Archive inspection reads up to 8,192 directory entries and displays 512 member names. Text comparisons report the first 240 lines. The property viewer limits each document to 2,048 fields and approximately 512 KiB of displayed field data.

## Pinned comparison

Run `python validation/common_probe.py` with the release Rust toolchain and Git available. It builds actual baseline `17ffb7f` and current readers against the same profile, writes independent fixtures to an isolated Git object database and invokes the normal desktop blob reader three times for each case. The instrumented test binaries use their own Cargo target directory under `target/format-probe`. The primary metric is whether the reader returns the expected property or native view. CSV and absent revisions are pre-existing controls. The larger archive must report all 1,400 entries and the 512-name display limit.

| Input | Expected candidate result | Baseline |
| --- | --- | --- |
| ZIP | Two members | Binary metadata |
| XLSX | One worksheet XML part | Binary metadata |
| PCM WAV | 16,000 Hz | Binary metadata |
| PDF | Version 1.7 | Binary metadata |
| JSON | Nested amplitude 1.25 | Text excerpt |
| CSV | Interactive sheet | Interactive sheet |
| PPM | 2 × 1 pixel image | Binary metadata |
| Actual Podkova font | TrueType outline format | Binary metadata |
| Opaque WLF | Exact four-byte header | Binary metadata |
| 1,400-member ZIP | Bounded directory summary | Binary metadata |
| Absent Git revision | Absent state | Absent state |

The candidate matched 33/33 outcomes and the baseline matched 6/33. All calls completed. Median nonempty blob-read time on Windows was 88.1 ms baseline and 89.0 ms candidate, including two Git process launches. The observed ranges were 84.8–304.6 ms and 85.6–310.7 ms. The absent revision needed no Git process. These measurements establish preview coverage; they do not include network transfer, end-to-end frame latency or an OS memory profile.

The first inventory replay identified missing LTspice text fallback and a STEP fixture missing its format signature. Both were corrected and the complete registered set was rerun. An initial paired-reader build stopped while the PCB module was still being added. The complete replay used the finished source and collected all 66 observations.

## Extended specialty comparison

The acceptance criteria below were recorded before running the extended probe. It reuses baseline `17ffb7f`, the release profile, the same Git object database for both versions, and three reads per case. Each semantic result must match the exact named field and its expected value on every read. A successful text fallback only counts for completion. Both versions must retain all five working controls. The existing eleven common fixtures remain in the run.

| Additional Git blobs | Required review result |
| --- | --- |
| Two STEP circular sections | Entity #5 has analytical circle radius 13.0 and 19.125, respectively, in model units. Each entity references a defined axis placement and directions. |
| Website AP214 solid and assembly mesh | 350 STEP entities and 60 mesh tetrahedra. |
| Website Materials study | Cooling plate lower service temperature is 293.15 K. |
| Two VCD timing captures | Main records 15 value changes including initial values. In the revised capture, driver.enable changes to 1 at tick 55. |
| KiCad board and revised native PCB project | Pad 1 on footprint r1 measures 1.25 × 2.5 in the board and 1.5 × 3.25 in the wrapped project. |
| Existing OBJ, electrical schematic and CAD checkpoint | A nonempty solid, a nonempty circuit and a populated native CAD document with a drawing. Existing CSV sheet and absent-revision controls also remain mandatory. |

The primary metric is matched outcomes. Completion and nonempty read latency are recorded separately. The suite reads local blobs serially with the normal preview byte cap. It makes no network requests from the reader.

The first extended Windows release run completed all 138 reads. All five controls passed all three repetitions in both builds. Trunk 0.4 returned text for all nine specialty specimens. Trunk 0.5 returned all nine expected fields on every repetition, including the fractional radius and the delayed waveform transition.

| Measured result, three reads per specimen | 0.4 | 0.5 |
| --- | ---: | ---: |
| Completed reads | 69/69 | 69/69 |
| Exact results across all common, specialty and control specimens | 15/69 | 69/69 |
| Exact specialty results | 0/27 | 27/27 |
| Median time across successful nonempty results | 130.4 ms (12 reads) | 124.5 ms (66 reads) |
| Median time on the same four nonempty historical controls | 130.4 ms | 130.4 ms |
| Median time for successful specialty results | No exact results | 104.5 ms |
| All 66 nonempty reads, median (range) | 129.1 ms (87.0–485.3) | 124.5 ms (88.8–732.2) |

Each version read 22 nonempty blobs three times through two local Git commands per read. The largest specimen was the 163,368-byte font. The timings include process startup on a shared Windows workstation. The samples establish a change in review coverage. They do not establish a latency improvement. Peak memory, GPU rendering, network transfers and larger-scale workloads were outside the probe.
