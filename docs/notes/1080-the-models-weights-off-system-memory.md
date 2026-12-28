# §1080. The models' weights off system memory (2026-12-26)

The learned remove took minutes on a discrete AMD card without Resizable
BAR, some eight times what the card should need. The card was not full, and
nothing ran on the CPU: the models' weights were in system RAM, read over
PCIe at every step.

## Why

Where Dawn lets storage buffers be mapped (`BufferMapExtendedUsages`), ONNX
Runtime makes a model's weights in memory both on the card and visible to
the CPU, and writes them in place. Elsewhere it uploads them to the card's
own. Dawn's Vulkan backend allows it on every vendor's adapter but NVIDIA's
that has one memory type of that kind, however little there is of it.
Without Resizable BAR there is 256 MiB. The remove's UNet has 4.8 GiB of
weights, and the driver puts what does not fit in system RAM.

## What we do

We put a model's weights on the card where they are known to fit, and
change nothing anywhere else. Putting them there always would not do: a card
with 5.4 GiB free then took 286 s over 24 UNet calls where it had taken 89.
What a run works in spilled instead of what it reads.

They go on the card when all of these hold, and stay ONNX Runtime's choice
when any does not or is not known:

- the adapter is a card of its own;
- the kernel says what the card has, what is used, and what the CPU sees
  (`mem_info_*` under `/sys/class/drm`, which amdgpu makes);
- the CPU does not see all of it;
- what is free covers the model's peak and the 0.5 GiB margin.

The peaks are the ones the checks before a run already use, measured per
model with the weights on the card, and are now in one place
(`greycard-ai`'s `peaks`). The remove asks 7.1 GiB. The denoisers and the
remove's encoder and decoder are left alone: theirs fit the 256 MiB.

NVIDIA has no such files, and its weights go on the card anyway.

## How ONNX Runtime is told

We link `libonnxruntime.so` ourselves. ONNX Runtime asks itself which way to
go in one function, once for each session, as the session is made. The link
wraps it (`--wrap`), and `crates/ort-dylib/src/withhold.rs` answers no in
its place when one atomic says so. The deciding is all in
`greycard-ai/src/runtime/weights.rs`.

We first wrapped Dawn's answer about the adapter's feature. ONNX Runtime
asks that once a process, so the first model opened would have decided for
every later one.

The atomic is the process's, and two sessions can be asked for at once. All
work on the WebGPU device already takes its turn, building a session too.
Within one turn we read the card, set the atomic, build, and take it back,
also when the build fails or panics. No other session is built between.

The function is Rust that uses `core` alone, compiled to one object by the
`rustc` that built the tool: no C, no CMake, and no new dependency.

## What it can cost

We look at one model at a time. A mask's model put on the card and kept open
leaves a later removal less room than when its weights lay in system RAM. In
one run each with 5.4 GiB for us, 24 UNet calls after a People mask took 83 s
against 75, and after a Depth mask 78 against 83. The masks themselves ran 3
to 6 times quicker. Memory another program takes after we have decided is not
seen either.

## Not for the checks before a run

wgpu leaves RADV's memory budget out, for a Mesa bug, so on AMD under Mesa
those checks have no free figure and let every run begin. The kernel's
count could give them one. It does not: without Resizable BAR part of what
they ask for lies in system RAM, and an 8 GB card would be refused fills it
does today.

## The log

Each model's load on WebGPU says the card's memory before it, and where its
weights went and why. Each removal says every UNet call's seconds, and the
memory after the first. On Linux the line has the kernel's figures, among
them:

- the system memory in the card's use (GTT): in the GiBs during a removal,
  the model is read over the bus;
- the part of the card the CPU sees: 256 MiB is Resizable BAR off;
- how much is ours, from `/proc/self/fdinfo`. A file there names its card by
  PCI address. We go by that and not the node's name, which a container can
  change.

## The numbers

An RTX 5070 Ti, one removal at 1024, 24 UNet calls. The AMD rows are the
same card behind a stand-in Vulkan library that gives it an AMD id and
RADV's memory types, serves the CPU-visible one from system RAM past 256
MiB, and in the last two rows gives out no more of the card than the row
says. The kernel's files are a stand-in too. No Radeon has run it yet.

| The card says it is | Weights go | In system RAM | Before | After |
|---|---|---|---|---|
| NVIDIA | on the card, as ever | 0 | 10.7 s | 10.7 s |
| AMD, whole card visible | as before | 0 | 10.4, 10.3, 10.8 s | 10.3, 10.4, 10.4 s |
| AMD, 11 GiB free | on the card | 0 | 80.1 s | 10.4, 10.3 s |
| AMD, 7.2 GiB free | on the card | 0 | 88.0 s | 10.5 s |
| AMD, 5.4 GiB free | as before | 4.5 GiB | 91.5 s | 92.6 s |

With 11 GiB free the old library held 4.5 GiB in system RAM. The picture
is the same to the byte in every run of one seed.

## What it rests on

- The archive's hash must be the one the function was read in, so a new
  `ort` fails a test until someone looks. A function gone fails the link.
- A session on lavapipe must ask, and hear our answer, from the kernel's
  files down.

## The other platforms

- **Intel cards on Linux** without Resizable BAR stay as they were: their
  drivers have none of the files we read.
- **ARM64 Linux**: its runtime has the CPU alone, and is linked as it was.
- **macOS**: nothing done. Memory is shared on Apple silicon.
- **Windows**: nothing done. Dawn runs on Direct3D 12 there, whose rule we
  have not read, and MSVC's linker has no `--wrap`.

This goes when Dawn looks at the heap's size itself, and at what is free.
