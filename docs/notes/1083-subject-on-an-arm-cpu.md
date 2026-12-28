# §1083. Subject on an ARM64 CPU, with GELU fusion off (2026-12-27)

*2026-12-27*

Issue 1068: on Windows on ARM the Subject and Background masks fail to
load. The model runs there on the CPU alone, in Microsoft's ONNX Runtime
1.28, which refuses the session for want of an fp16 `Gelu` kernel.

## Why

The file holds no `Gelu`. It has 24 GELUs written out as Div, Erf, Add,
Mul, and Mul, all fp16. ONNX Runtime's `GeluFusionL2` turns each into one
`com.microsoft.Gelu`, fp16 as readily as fp32, and its CPU provider has
that op at fp32 only. The bug is microsoft/onnxruntime#32386, fixed in
1.31.

It shows on ARM64 alone because only there, Apple's processors aside,
does the CPU provider have fp16 kernels for the five ops, so only there
does it take them before the fusion looks. Elsewhere no provider has
them, the fusion passes them by, and they run at fp32 between casts. By
the same reading ARM64 Linux fails too, on a processor with fp16
arithmetic.

## What we do

We turn off that one optimizer, for Subject's two files, on the CPU, on
ARM64 other than a Mac (`unfused`, `runtime.rs`). Every other session is
built with the options it had. The name has to be exact: ONNX Runtime
says nothing of an optimizer it does not know, and 1.28's is
`GeluFusionL2`, not `GeluFusion`. A test holds the name to the runtime,
by an fp32 GELU that is fused without it and left alone with it.

We passed over three other ways:

- A lower optimization level for the model gives up every fusion for the
  sake of one.
- ONNX Runtime 1.31 is the cure, but moves every platform's runtime, and
  every model would need checking again. When it comes in, this goes.
- An fp32 Subject for the CPU is a second download of twice the size.

## The other models

- People should load, which nobody has tried. Its fp16 encoder's 33
  GELUs are the standard `Gelu` op, and by reading ONNX Runtime's source
  the CPU has an fp16 kernel for that one on ARM64
  (`cpu_execution_provider.cc`, 1.28). All rests on that kernel: on
  x86-64, which has none, ONNX Runtime writes the 33 out with Erf as it
  opens the file, and on ARM64 those would be fused as Subject's are.
  Nor does it fuse them with an Add before into `BiasGelu`, which is fp32
  only: the MatMul and Add before each of the 32 in the blocks are a Gemm
  by then, and the fp32 encoder opened on x86-64 keeps its 33 `Gelu`.
- The denoisers, X-Trans among them, are fp32 on the CPU, and their
  network has no GELU.
- Sky, Object, and Depth have Erf GELUs at fp32, which the CPU's `Gelu`
  takes, so they keep the fusion.
- The generative remove's UNet has 70 at fp16, but is not offered without
  WebGPU.

## What is measured, and what is not

On x86-64, with 1.28, Subject's answer is the same to the bit with the
optimizer off, but the fusion never touched it there. Sky, whose 16 GELUs
it does fuse, differs by at most 0.0002 in logits that run to a hundred.

Nothing here has run on ARM64. A small fp16 GELU is in the tests, opened
by Subject's id as Subject is: on an ARM64 machine it should fail without
the change and pass with it. On x86-64 the graph opens either way, and
the test holds only that the id reaches the session and turns the fusion
off.
