# RC filter sweep

The source excites a single resistor and capacitor with a 1 V AC source. A frequency sweep records the response between 10 Hz and 100 kHz. At approximately 1.59 kHz the expected output magnitude is 0.707 V.

Copy `lowpass.cir` to a fresh folder, open a terminal there and initialize a project.

```text
trunk init
trunk identity "Your Name" "you@example.org"
trunk run -- ngspice -b -r sweep.raw lowpass.cir
trunk status
trunk commit -m "Record 100 nF filter sweep"
trunk branch larger-capacitor
trunk switch larger-capacitor
```

On Windows with LTspice installed, substitute `trunk run -- "C:\path\to\LTspice.exe" -b lowpass.cir`. The batch command writes `lowpass.raw` and a simulator log. Open the raw file with the originating simulator to inspect the trace.

Change the capacitor to 220 nF and repeat the simulator command. Commit the input and result together, then review the branch.

```text
trunk commit -m "Sweep the 220 nF alternative"
trunk compare main larger-capacitor
trunk switch main
trunk merge larger-capacitor
```
