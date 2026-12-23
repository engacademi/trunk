# Four-edge counter

Copy `counter.v` and `wave.do` into an empty Trunk project. This ModelSim batch captures clock transitions and the counter value in VCD format. Add `work/` and `transcript` to `.gitignore` to keep the compiler cache and console transcript local.

```text
trunk run -- vlib work
trunk run -- vlog counter.v
trunk run -- vsim -c -onfinish stop work.counter_tb -do wave.do
trunk status
trunk commit -m "Save the four-edge counter trace"
```

With ModelSim available on PATH, the run prints `COUNTER PASS` and writes `counter.vcd`. The expected count is four at 42 ns.
