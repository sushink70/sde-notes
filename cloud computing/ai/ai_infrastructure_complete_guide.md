# AI Infrastructure: A Complete Mental-Model Guide

> Goal of this document: not to make you memorize product names, but to give you a **mental model** so that when you see any AI system (a training cluster, an inference API, a RAG product) you can immediately reason about *where the bottleneck is, what it costs, and what will break*.
>
> Note on numbers: hardware specs (FLOPs, bandwidth, memory) are quoted at the order-of-magnitude / "datasheet" level and change every ~12–18 months. Treat them as teaching values, and always check the vendor's current datasheet before doing real capacity planning.

---

## Table of Contents

1. [The Big Picture: What AI Infrastructure Is](#1-the-big-picture)
2. [First Principles: The Math That Drives Everything](#2-first-principles)
3. [Compute Hardware](#3-compute-hardware)
4. [Memory Hierarchy and Numerical Formats](#4-memory-and-numerics)
5. [Interconnects and Networking](#5-interconnects-and-networking)
6. [Collective Communication](#6-collective-communication)
7. [Storage and Data Infrastructure](#7-storage-and-data)
8. [Datacenter: Power, Cooling, Physical Layout](#8-datacenter)
9. [Cluster Software: OS, Drivers, Orchestration](#9-cluster-software)
10. [Compilers, Kernels, and Frameworks](#10-compilers-kernels-frameworks)
11. [Distributed Training](#11-distributed-training)
12. [The Training Pipeline End to End](#12-training-pipeline)
13. [Inference and Serving](#13-inference-and-serving)
14. [RAG, Vector Databases, Agents](#14-rag-vector-agents)
15. [MLOps / LLMOps Platform](#15-mlops-llmops)
16. [Reliability, Observability, Security, Multi-Tenancy](#16-reliability-observability-security)
17. [Economics and Capacity Planning](#17-economics)
18. [Real Architecture Diagrams (ASCII)](#18-architecture-diagrams)
19. [The Significance of Rust in AI Infrastructure](#19-rust)
20. [Worked Examples and Back-of-Envelope Cheat Sheet](#20-worked-examples)
21. [Learning Roadmap and Glossary](#21-roadmap-glossary)

---

<a id="1-the-big-picture"></a>
## 1. The Big Picture

### 1.1 What "AI infrastructure" actually means

AI infrastructure is everything between **electricity** and **a useful model output**. It is a stack of layers, each of which exists to hide the complexity of the one below and each of which has its own bottleneck.

```
┌──────────────────────────────────────────────────────────────────────────┐
│ L10  PRODUCT            Chat apps, copilots, agents, APIs                │
├──────────────────────────────────────────────────────────────────────────┤
│ L9   APPLICATION INFRA  Gateways, auth, rate limits, RAG, vector DB,     │
│                         tool execution, caching, guardrails, evals       │
├──────────────────────────────────────────────────────────────────────────┤
│ L8   MODEL SERVING /    vLLM, SGLang, TensorRT-LLM, TGI, Triton, routers │
│      TRAINING FRAMEWORKS PyTorch, JAX, Megatron, DeepSpeed, FSDP         │
├──────────────────────────────────────────────────────────────────────────┤
│ L7   COMPILERS/KERNELS  torch.compile, XLA, MLIR, Triton lang, CUTLASS,  │
│                         FlashAttention, cuDNN, cuBLAS                    │
├──────────────────────────────────────────────────────────────────────────┤
│ L6   COMM LIBRARIES     NCCL, RCCL, MPI, UCX, GPUDirect RDMA             │
├──────────────────────────────────────────────────────────────────────────┤
│ L5   CLUSTER SCHEDULING Kubernetes, Slurm, Ray, Kueue, Volcano           │
├──────────────────────────────────────────────────────────────────────────┤
│ L4   NODE SOFTWARE      Linux, GPU driver, CUDA runtime, containers,     │
│                         DCGM, fabric manager                             │
├──────────────────────────────────────────────────────────────────────────┤
│ L3   DATA PLANE         Object store, parallel FS, NVMe, dataset formats │
├──────────────────────────────────────────────────────────────────────────┤
│ L2   HARDWARE           GPUs/TPUs/ASICs, CPUs, HBM, NVLink, NICs,        │
│                         switches, optics                                 │
├──────────────────────────────────────────────────────────────────────────┤
│ L1   FACILITY           Racks, power distribution, liquid cooling, PUE   │
├──────────────────────────────────────────────────────────────────────────┤
│ L0   ENERGY             Grid, PPAs, substations, generators, nuclear/    │
│                         solar/gas                                        │
└──────────────────────────────────────────────────────────────────────────┘
```

### 1.2 The three fundamental resources

Every AI infrastructure problem is a tradeoff among exactly three scarce resources:

| Resource | Unit | What limits it |
|---|---|---|
| **Compute** | FLOP/s | Tensor-core throughput, power, chip count |
| **Memory capacity + bandwidth** | bytes, bytes/s | HBM stacks, packaging, cost |
| **Communication** | bytes/s, microseconds | Link speed, topology, protocol overhead |

A fourth, hidden resource governs all of them: **power (watts)**. At the frontier, "how many GPUs can we run?" is really "how many megawatts can we get and cool?".

### 1.3 Two workload families with opposite shapes

| Property | Training | Inference |
|---|---|---|
| Goal | Minimize loss; produce weights | Produce tokens for users |
| Metric | Time-to-train, MFU, $/model | Latency (TTFT, TPOT), throughput, $/token |
| Parallelism | Massive, synchronous, tightly coupled | Many independent requests, loosely coupled |
| Failure impact | One GPU failure can stall the whole job | One replica failure is a retry |
| Data motion | Huge all-reduce / all-to-all traffic | KV cache + weight reads, little inter-node traffic (except MoE / disaggregation) |
| Utilization | Can run near 100% for weeks | Spiky, diurnal, must hold SLO |
| Bottleneck | Usually compute + network | Usually **memory bandwidth** (decode) |

If you remember nothing else: **training is a throughput problem on a tightly-coupled supercomputer; inference is a latency/cost problem on a fleet.**

---

<a id="2-first-principles"></a>
## 2. First Principles: The Math That Drives Everything

### 2.1 What a neural network computes (infra view)

A transformer is, from an infrastructure perspective, a stack of **matrix multiplications** (GEMMs) interleaved with cheap element-wise operations (norms, activations, softmax). More than 90% of FLOPs are GEMMs. That is why hardware is built around matrix engines (tensor cores / systolic arrays).

For one transformer layer with hidden size `d`:

- Attention projections (Q, K, V, O): about `4·d²` parameters
- MLP (feed-forward): about `8·d²` parameters for a standard 4× expansion (or similar with gated MLPs)
- Roughly `12·d²` parameters per layer, so total params `N ≈ 12 · L · d²` (ignoring embeddings)

### 2.2 The two rules of thumb you must internalize

**Training FLOPs ≈ 6 · N · D**
- `N` = parameters, `D` = training tokens.
- Forward pass ≈ `2·N` FLOPs per token (one multiply + one add per parameter). Backward ≈ `4·N` (twice the forward). Total `6N` per token.

**Inference FLOPs ≈ 2 · N per generated token** (for dense models; for MoE, use *active* parameters).

### 2.3 Arithmetic intensity and the Roofline model

**Arithmetic intensity (AI)** = FLOPs performed ÷ bytes moved from memory.

```
Attainable FLOP/s = min( Peak FLOP/s ,  Memory BW × Arithmetic Intensity )

   FLOP/s
     ^
 peak|              ______________________  <- compute-bound region
     |            /
     |          /   <- slope = memory bandwidth
     |        /
     |      /      memory-bound region
     |    /
     +------------------------------------> Arithmetic intensity (FLOP/byte)
              ^
          "ridge point" = Peak FLOP/s ÷ Memory BW
```

Example (H100-class, BF16 dense ≈ 989 TFLOP/s, HBM ≈ 3.35 TB/s):
`ridge ≈ 989e12 / 3.35e12 ≈ 295 FLOP/byte`.

Any operation doing fewer than ~295 FLOPs per byte read from HBM is **memory-bound**; the tensor cores sit idle waiting for data. This one idea explains:

- Why LLM **decode** is slow (each step reads all weights to do ~2 FLOPs per weight per sequence → intensity ≈ 1–2 FLOP/byte at batch 1).
- Why **batching** helps inference (reuse the same weights for many sequences → intensity grows ∝ batch size).
- Why **FlashAttention** exists (avoid writing the N×N attention matrix to HBM; keep tiles in on-chip SRAM).
- Why **kernel fusion** matters (do several element-wise ops while data is in registers).
- Why **quantization** speeds up inference (fewer bytes per weight → less to move).

### 2.4 Amdahl, communication, and scaling efficiency

When you scale from 1 GPU to N GPUs:

```
Time_step(N) = Compute/N  +  Communication(N)  +  Serial_overhead
Scaling efficiency = Time_step(1) / (N × Time_step(N))
```

Communication does not shrink with N the way compute does; it often grows. All of distributed-training engineering is about **hiding or shrinking communication** (overlap with compute, better topology, lower precision gradients, smarter parallelism).

### 2.5 MFU: the headline efficiency metric

**Model FLOPs Utilization (MFU)** = (useful model FLOPs per second achieved) ÷ (hardware peak FLOP/s).

- Typical well-tuned large-scale LLM training: **35–55% MFU**.
- Below 25% usually signals an input-pipeline, communication, or kernel problem.
- **HFU** (Hardware FLOPs Utilization) counts recomputed FLOPs (activation checkpointing) too; MFU does not. Always ask which one is being quoted.

### 2.6 Latency vs throughput vs cost

Inference has an unavoidable three-way tension:

```
        Throughput (tokens/s/GPU)  ← bigger batch
             ▲
             │        Pick your point on the curve:
             │       *   high batch: cheap per token, slow per user
             │     *
             │   *
             │ *      low batch: fast per user, expensive per token
             └──────────────────────► Latency per user (TPOT)
```

Cost per token ≈ (GPU $/hour) ÷ (tokens/hour). Raise throughput per GPU and cost per token drops, but per-user latency usually rises. SLOs decide where you sit on the curve.

---

<a id="3-compute-hardware"></a>
## 3. Compute Hardware

### 3.1 CPU vs GPU vs ASIC: design philosophies

| | CPU | GPU | TPU / AI ASIC |
|---|---|---|---|
| Design goal | Low latency on one thread, branchy code | High throughput on massively parallel, regular work | Max matrix FLOPs per watt for specific ops |
| Cores | Tens, complex, out-of-order | Thousands of simple lanes grouped into SMs | Large systolic arrays + vector units |
| Memory | Big caches, DDR | HBM, small caches, large register files | HBM + large on-chip SRAM |
| Programmability | Anything | CUDA/ROCm, flexible | Compiler-driven (XLA etc.), less flexible |
| Role in AI | Orchestration, data loading, tokenization, networking stack | Training + inference | Training + inference at hyperscalers |

### 3.2 Inside a modern NVIDIA-style GPU

```
┌───────────────────────────────── GPU package ──────────────────────────────────┐
│                                                                                │
│  ┌────── GPC ──────┐ ┌────── GPC ──────┐  ...  (many Graphics/Compute Clusters)│
│  │ ┌─SM─┐ ┌─SM─┐   │ │ ┌─SM─┐ ┌─SM─┐   │                                       │
│  │ │    │ │    │   │ │ │    │ │    │   │                                       │
│  │ └────┘ └────┘   │ │ └────┘ └────┘   │                                       │
│  └─────────────────┘ └─────────────────┘                                       │
│                                                                                │
│  ┌───────────────────────── L2 cache (tens of MB) ───────────────────────────┐ │
│  └───────────────────────────────────────────────────────────────────────────┘ │
│                                                                                │
│  NVLink ports ◄──► other GPUs / NVSwitch        PCIe ◄──► CPU / NIC            │
└───────────┬──────────────┬───────────────┬──────────────┬──────────────────────┘
            │              │               │              │
        ┌───▼───┐      ┌───▼───┐       ┌───▼───┐      ┌───▼───┐
        │ HBM   │      │ HBM   │       │ HBM   │      │ HBM   │   (stacked DRAM
        │ stack │      │ stack │       │ stack │      │ stack │    on same interposer)
        └───────┘      └───────┘       └───────┘      └───────┘

Inside ONE Streaming Multiprocessor (SM):
┌───────────────────────────────────────────────────────────────┐
│  Warp schedulers (issue instructions for groups of 32 threads)│
│  ┌────────────┐ ┌────────────┐ ┌─────────────────────────────┐│
│  │ CUDA cores │ │ Tensor     │ │ Register file (huge, ~256KB)││
│  │ (FP32/INT) │ │ Cores      │ │ Shared memory / L1 (~228KB) ││
│  │            │ │ (matrix    │ │ Special function units, LD/ST││
│  │            │ │  multiply) │ │ Tensor Memory / TMA engines ││
│  └────────────┘ └────────────┘ └─────────────────────────────┘│
└───────────────────────────────────────────────────────────────┘
```

Key concepts:

- **Thread / warp / block / grid**: the CUDA execution hierarchy. 32 threads form a **warp** executing in lock-step (SIMT). Threads are grouped into **thread blocks** scheduled onto an SM. Many blocks form a **grid** (one kernel launch).
- **Occupancy**: how many warps are resident per SM. More resident warps hide memory latency (while one waits, another runs).
- **Tensor cores**: fixed-function matrix-multiply-accumulate units. A tensor core computes small tile GEMMs (e.g. 16×16×16) per instruction. Each generation adds lower precisions (FP16 → BF16/TF32 → FP8 → FP4).
- **Register file / shared memory**: the fast, software-managed on-chip memory. Programming high-performance kernels = orchestrating data through HBM → L2 → shared memory → registers → tensor cores.
- **HBM (High Bandwidth Memory)**: DRAM dies stacked vertically and connected to the GPU through a silicon interposer with a very wide bus (thousands of bits). This is why GPU memory bandwidth (multiple TB/s) dwarfs CPU DDR (hundreds of GB/s).
- **Asynchronous copy engines (TMA / DMA)**: move tiles between HBM and shared memory without occupying compute threads, enabling software pipelining.

### 3.3 GPU generations in brief (NVIDIA, for context)

| Generation | Typical flagship | Notable |
|---|---|---|
| Volta (2017) | V100 | First tensor cores |
| Ampere (2020) | A100 | TF32/BF16, MIG, 80GB HBM2e |
| Hopper (2022) | H100/H200 | FP8 + Transformer Engine, NVLink 4, 80–141GB HBM3/3e |
| Blackwell (2024–25) | B200/GB200 | FP4/FP6, NVLink 5, ~192GB HBM3e, rack-scale NVL72 |
| Rubin (announced for 2026 onward) | — | Next generation, HBM4; check vendor roadmap for current status |

AMD (Instinct MI300X/MI350 series, ROCm), Intel (Gaudi), and cloud ASICs (Google TPU, AWS Trainium/Inferentia, Microsoft Maia, Meta MTIA) are the alternatives. The software ecosystem (CUDA) is NVIDIA's deepest moat; compilers like XLA, Triton, and MLIR-based stacks are the main route to portability.

### 3.4 TPUs and systolic arrays

A **systolic array** is a 2D grid of multiply-accumulate units where data flows rhythmically between neighbors, so each value fetched from memory is reused many times (very high arithmetic intensity). TPUs combine large systolic arrays (MXUs), vector units, large on-chip memory, and a custom **torus** interconnect (ICI) that scales to thousands of chips in a "pod". Programming goes through XLA/JAX rather than hand-written kernels.

```
Weights stay put, activations flow →
   w11 w12 w13        a ──►[MAC]──►[MAC]──►[MAC]──► partial sums
   w21 w22 w23        a ──►[MAC]──►[MAC]──►[MAC]──►   flow
   w31 w32 w33        a ──►[MAC]──►[MAC]──►[MAC]──►   down
```

### 3.5 The CPU's role (often underestimated)

CPUs in AI nodes handle: data loading and augmentation, tokenization, launching GPU kernels (launch overhead!), network protocol stack, orchestration, and sometimes **CPU offload** of optimizer state or KV cache. Grace-style CPU–GPU superchips connect CPU and GPU with a coherent high-bandwidth link (NVLink-C2C) so the CPU's large LPDDR memory acts as an extension of GPU memory.

### 3.6 DPUs / SmartNICs

A **DPU** (e.g. NVIDIA BlueField) is a NIC with its own ARM cores that offloads networking, storage, security, and virtualization from the host CPU. In AI clouds it isolates tenants and runs the infrastructure control plane without stealing host cycles.

### 3.7 Other accelerators

- **Wafer-scale / dataflow** (Cerebras, SambaNova, Groq-style SRAM-heavy designs): put enormous on-chip SRAM so weights never leave the chip, attacking the memory-bound decode problem directly, at the cost of capacity per chip.
- **Edge NPUs**: phone/laptop accelerators for small on-device models.
- **FPGAs**: niche for low-latency inference or networking offload.

---

<a id="4-memory-and-numerics"></a>
## 4. Memory Hierarchy and Numerical Formats

### 4.1 The memory pyramid

```
Speed ▲                                              Capacity ▼ small → large
      │   Registers          ~ 10s of KB / SM, ~1 cycle
      │   Shared mem / L1    ~ 200 KB / SM, ~20-30 cycles, ~tens of TB/s aggregate
      │   L2 cache           ~ 50-100+ MB, ~200 cycles
      │   HBM (device mem)   ~ 80-200+ GB, ~3-8 TB/s, ~500+ cycles
      │   Host DRAM          ~ 0.5-2 TB, ~100-500 GB/s, PCIe/C2C to reach
      │   Local NVMe SSD     ~ 10s TB, ~10-50 GB/s
      │   Network storage    ~ PB, ~GB/s per client, ms latency
      ▼   Object store       ~ EB, high latency, cheap
```

**Rule:** moving data is far more expensive (energy and time) than computing on it. An optimized kernel is mostly a data-movement choreography.

### 4.2 What lives in GPU memory

**Training (per parameter, typical mixed-precision Adam):**

| Item | Bytes/param |
|---|---|
| BF16 weights | 2 |
| BF16 gradients | 2 |
| FP32 master weights | 4 |
| Adam first moment (m) | 4 |
| Adam second moment (v) | 4 |
| **Total (excluding activations)** | **≈ 16** |

So a 70B-parameter model needs ≈ 70e9 × 16 ≈ **1.1 TB** just for model + optimizer state. No single GPU has that; this is why sharding (ZeRO/FSDP) and model parallelism exist. **Activations** are extra and scale with batch size, sequence length, and layers (hence activation checkpointing).

**Inference:**

- Weights: `N × bytes_per_param` (e.g. 70B at FP8 = 70 GB)
- **KV cache**: `2 × layers × kv_heads × head_dim × bytes × tokens` per sequence
- Activations/workspace (small), CUDA graphs, framework overhead

### 4.3 Numerical formats

| Format | Bits | Layout (sign/exp/mantissa) | Use |
|---|---|---|---|
| FP32 | 32 | 1/8/23 | Master weights, accumulators, sensitive ops |
| TF32 | 19 (stored in 32) | 1/8/10 | Tensor-core matmul with FP32 range |
| FP16 | 16 | 1/5/10 | Needs loss scaling (narrow range) |
| **BF16** | 16 | 1/8/7 | De-facto training standard: FP32 range, less precision |
| FP8 (E4M3 / E5M2) | 8 | 1/4/3 or 1/5/2 | Training + inference on Hopper+; needs per-tensor/block scaling |
| FP6 / FP4 (and MX formats) | 6 / 4 | micro-scaled blocks | Blackwell-class inference, emerging training |
| INT8 / INT4 | 8 / 4 | integer + scale | Inference quantization (weight-only or weight+activation) |

Key ideas:

- **Dynamic range vs precision**: exponent bits give range; mantissa bits give precision. BF16 sacrificed precision to keep FP32's range, which removes most overflow headaches.
- **Mixed precision**: compute in low precision, **accumulate** in higher precision (FP32), keep master weights in FP32.
- **Scaling**: low-precision formats need scale factors (per-tensor, per-channel, or per-block "microscaling") so values fit the representable range.
- **Quantization approaches** (inference): post-training quantization (GPTQ, AWQ, SmoothQuant style), weight-only vs weight+activation, KV-cache quantization, quantization-aware training. Always validate quality with evals; low-bit can silently degrade reasoning or long-context behavior.

### 4.4 Memory bandwidth math you should be able to do in your head

Decode at batch 1 reads every weight once per token:

```
tokens/s (batch 1)  ≈  HBM bandwidth ÷ weight bytes
70B @ FP8 = 70 GB; H100 HBM ≈ 3.35 TB/s → ≈ 48 tokens/s upper bound per sequence
```

With batch `B`, you read weights once for `B` tokens, so aggregate throughput scales roughly with `B` until you hit the compute roof or run out of KV-cache memory.

---

<a id="5-interconnects-and-networking"></a>
## 5. Interconnects and Networking

Communication is organized in tiers. Each tier has ~10× less bandwidth and ~10× more latency than the one inside it.

```
Tier 0: inside the GPU            on-chip, 10s of TB/s
Tier 1: GPU ↔ GPU in a node/rack  NVLink / NVSwitch     ~0.9–1.8 TB/s per GPU
Tier 2: node ↔ node (scale-out)   InfiniBand / Ethernet ~50 GB/s per GPU (400 Gb/s NIC)
Tier 3: cluster ↔ cluster/site    Optical WAN/DCI       far lower, ms+ latency
```

### 5.1 Inside the node

- **PCIe**: general-purpose bus. Gen5 x16 ≈ 64 GB/s per direction. Used for CPU↔GPU, GPU↔NIC, NVMe. Too slow for GPU↔GPU tensor traffic.
- **NVLink**: point-to-point GPU links with far higher bandwidth, memory-semantics (one GPU can load/store another's memory).
- **NVSwitch**: switch chips that make all GPUs in an NVLink domain **fully connected** (any-to-any at full bandwidth). Domain sizes: 8 GPUs in an HGX/DGX node; up to 72 GPUs in a rack-scale NVL72-class system and larger with extended switch fabrics.
- **CXL**: cache-coherent memory-expansion/pooling over PCIe physical layer; emerging for memory tiering (e.g. KV cache offload).
- **NUMA awareness**: on multi-socket servers, a GPU and its NIC should sit on the same PCIe root/CPU socket. Misplacement silently halves performance.

### 5.2 Between nodes (scale-out fabric)

Two main families:

| | InfiniBand (IB) | Ethernet (RoCE v2 / Ultra Ethernet) |
|---|---|---|
| Loss behavior | Lossless by design (credit-based flow control) | Needs PFC/ECN/DCQCN tuning to approximate lossless |
| Ecosystem | NVIDIA Quantum switches, mature collectives offload (SHARP) | Broad vendors (Broadcom, etc.), cheaper, familiar ops |
| Direction | Dominant in many large clusters | Rapidly growing; Ultra Ethernet Consortium targets AI/HPC |

**RDMA (Remote Direct Memory Access)**: the NIC reads/writes remote memory directly, bypassing the kernel and CPU on the data path. Latency drops to microseconds and CPU use to near zero. **GPUDirect RDMA** extends this so the NIC reads/writes **GPU memory** directly (no bounce through host DRAM).

```
Without GPUDirect:  GPU HBM → PCIe → host DRAM → PCIe → NIC → network
With GPUDirect RDMA: GPU HBM ───────PCIe────────► NIC → network
```

### 5.3 Topologies

**Fat-tree / Clos**: multiple tiers of switches (leaf–spine–super-spine) giving full bisection bandwidth (any half of the nodes can talk to the other half at full rate).

```
                    ┌────────┐ ┌────────┐ ┌────────┐ ┌────────┐
        Spine/Core  │ Spine1 │ │ Spine2 │ │ Spine3 │ │ Spine4 │
                    └─┬──┬─┬─┘ └─┬──┬─┬─┘ └─┬──┬─┬─┘ └─┬──┬─┬─┘
                      │  │ │     │  │ │     │  │ │     │  │ │     (every leaf
                    ┌─▼──▼─▼─┐ ┌─▼──▼─▼─┐ ┌─▼──▼─▼─┐ ┌─▼──▼─▼─┐   connects to
        Leaf        │ Leaf1  │ │ Leaf2  │ │ Leaf3  │ │ Leaf4  │   every spine)
                    └┬──┬──┬─┘ └┬──┬──┬─┘ └┬──┬──┬─┘ └┬──┬──┬─┘
                     │  │  │    │  │  │    │  │  │    │  │  │
                    nodes...   nodes...   nodes...   nodes...
```

**Rail-optimized design**: in an 8-GPU node, GPU *k* of every node connects to the same "rail" (leaf switch group *k*). Since collectives mostly pair GPU *k* with GPU *k* on other nodes (after intra-node NVLink reduction), traffic stays within a rail and avoids the spine.

```
Node A: GPU0 GPU1 GPU2 GPU3 ... GPU7
          │    │    │    │        │
Rail 0 ───┘    │    │    │        │      Rail k = one leaf-switch plane
Rail 1 ────────┘    │    │        │      GPU k of every node plugs into rail k
Rail 2 ─────────────┘    │        │
Rail 3 ──────────────────┘        │
 ...                              │
Rail 7 ───────────────────────────┘
```

**Other topologies**: torus/mesh (TPU ICI, optical circuit switching to reconfigure), dragonfly (HPC), and **multi-plane** designs that run several independent fabrics for resilience and bandwidth.

### 5.4 Network concepts that bite in practice

- **Bandwidth vs latency**: large collectives are bandwidth-bound; small ones (pipeline hand-offs, MoE dispatch, inference TP all-reduce) are latency-bound.
- **Oversubscription**: downlink capacity ÷ uplink capacity. Training fabrics aim for 1:1 (non-blocking); storage or general fabrics may tolerate 2:1+.
- **ECMP / hash collisions**: few, huge "elephant" flows hash poorly onto equal-cost paths and congest some links while others idle. Mitigations: adaptive routing, packet spraying, multi-path transport, flow-aware load balancing.
- **Congestion control**: DCQCN, ECN marking, PFC (priority flow control) pitfalls (head-of-line blocking, PFC storms/deadlocks).
- **Stragglers and tail latency**: a synchronous collective runs at the speed of the *slowest* participant. One flaky link or thermally throttled GPU slows every GPU.
- **Optics and cabling**: at 400/800 Gb/s, transceivers (and their failure rates, power, cost) are a major part of cluster reliability and cost. Co-packaged optics is an emerging direction.

### 5.5 Front-end vs back-end networks

A real AI cluster has **separate networks**:

| Network | Purpose | Typical tech |
|---|---|---|
| **Compute / back-end fabric** | GPU↔GPU collectives | IB or RoCE, 1 NIC per GPU, non-blocking, rail-optimized |
| **Storage fabric** | Dataset reads, checkpoint writes | IB or Ethernet, to parallel FS / object store |
| **Front-end / management** | Scheduler, SSH, monitoring, user traffic | Ethernet, often with DPU |
| **Out-of-band (BMC)** | Power control, hardware health | Dedicated 1G/10G |

---

<a id="6-collective-communication"></a>
## 6. Collective Communication

Distributed training and tensor-parallel inference are built on a small vocabulary of **collective operations** across a group of `N` ranks (processes, usually one per GPU).

| Collective | Meaning | Used for |
|---|---|---|
| **Broadcast** | One rank sends to all | Initial weights |
| **Reduce** | Combine (sum) data from all to one | Rare |
| **All-Reduce** | Sum across all ranks; every rank gets result | Data-parallel gradient sync, TP activations |
| **Reduce-Scatter** | Sum, but each rank keeps only its shard of result | ZeRO/FSDP gradient sharding |
| **All-Gather** | Every rank gets everyone's shard concatenated | FSDP weight re-assembly, sequence/context parallel |
| **All-to-All** | Every rank sends a distinct chunk to every other rank | MoE expert routing, Ulysses-style sequence parallel |
| **Send/Recv (P2P)** | Pairwise transfer | Pipeline-parallel stage hand-off |

Identity: **All-Reduce = Reduce-Scatter + All-Gather**. FSDP/ZeRO exploit this by doing the two halves at different times.

### 6.1 Ring all-reduce

```
4 ranks, data split into 4 chunks. Each step each rank sends one chunk to its right neighbor.

Phase 1: REDUCE-SCATTER  (N-1 steps)       Phase 2: ALL-GATHER (N-1 steps)
   R0 ─► R1 ─► R2 ─► R3 ─► (back to R0)       same ring, circulate finished chunks
   each rank ends owning one fully-summed chunk   until all ranks have all chunks
```

Each rank sends and receives `2·(N−1)/N × S` bytes (`S` = message size), almost independent of `N`. So **ring all-reduce is bandwidth-optimal**; its weakness is latency growing linearly with `N`.

### 6.2 Tree and hierarchical algorithms

- **Tree / double-binary-tree**: log(N) depth, better latency at scale, used for smaller messages or large rank counts.
- **Hierarchical**: reduce inside the node over NVLink first, then across nodes over the network, then broadcast back. Takes advantage of the 10–20× bandwidth gap between tiers.
- **In-network reduction (SHARP)**: switches perform the summation as packets pass through, cutting traffic.

### 6.3 NCCL (and equivalents)

**NCCL** (NVIDIA Collective Communications Library; RCCL on AMD) auto-detects the topology (NVLink, PCIe, NICs), builds rings/trees, picks algorithms by message size, and uses GPU-initiated, pipelined transfers. Tuning knobs: number of channels, protocol (LL, LL128, Simple), algorithm, buffer sizes, and environment variables controlling NIC selection and GPUDirect. Failures show up as hangs ("NCCL timeout") whose root cause may be a single bad NIC or a rank that crashed earlier. Good tooling: NCCL tests (`all_reduce_perf`), flight-recorder style tracing, per-rank logging.

### 6.4 Overlap: the key trick

Backward pass produces gradients layer by layer. As soon as one bucket of gradients is ready, start its all-reduce **while the GPU keeps computing earlier layers' backward pass**. If communication time ≤ compute time, comms are fully hidden.

```
time ─────────────────────────────────────────────────────────►
compute: [bwd L8][bwd L7][bwd L6][bwd L5][bwd L4]...
comms  :        [AR L8 ][AR L7 ][AR L6 ][AR L5 ]...      ← overlapped
```

---

<a id="7-storage-and-data"></a>
## 7. Storage and Data Infrastructure

### 7.1 What data AI systems move

| Data | Size | Pattern |
|---|---|---|
| Raw corpora (web crawl, code, books) | PBs | Batch ETL, dedup, filtering |
| Tokenized training shards | 10s–100s TB | Sequential reads, streamed, shuffled |
| Checkpoints | 100s GB–10s TB each | Periodic bursty writes from all ranks, rare restart reads |
| Model artifacts (weights) | GBs–TBs | Read at server start, fan-out to many replicas |
| Embeddings / indexes | GBs–TBs | Random-read heavy (vector search) |
| Logs / traces / eval outputs | Large | Append, analytics |

### 7.2 Storage tiers

- **Object storage** (S3-style): cheap, durable, huge, high latency, great for raw data and checkpoint archive.
- **Parallel file systems** (Lustre, GPFS/Spectrum Scale, WekaFS, VAST, DAOS, BeeGFS): POSIX-like, striped across many servers/NVMe, deliver 100s GB/s–TB/s aggregate to a cluster.
- **Local NVMe** on each node: staging cache for datasets and fast first-level checkpoint target.
- **Caching layers** (Alluxio-style, node-local caches, content-addressed weight caches): avoid every replica pulling a 140 GB model from object storage at once.

### 7.3 Data loading pipeline

```
Object store ─► Shard readers (CPU workers, prefetch) ─► Decode/tokenize ─► Shuffle buffer
      ─► Pack into fixed-length sequences ─► Pinned host memory ─► Async H2D copy ─► GPU
```

Concerns:

- **Starvation**: GPUs idle if the pipeline can't keep up. Measure "dataloader wait time" per step.
- **Determinism and resume**: to resume after failure you must restore dataset position exactly (shard index + offset + RNG state), or you re-train on duplicated/skipped data.
- **Shuffling at scale**: global shuffle is impossible; use shard-level + buffer shuffling and document the compromise.
- **Sequence packing**: concatenate documents to avoid padding waste; use attention masks so documents don't attend to each other.
- **Formats**: WebDataset/tar shards, Parquet, Arrow, MosaicML Streaming (MDS), Megatron indexed binary, Lance. Chosen for sequential read efficiency, random access, and compression.
- **Data quality tooling**: dedup (MinHash/LSH, exact substring), language ID, quality classifiers, PII scrubbing, decontamination against eval sets.

### 7.4 Checkpointing

A checkpoint = weights + optimizer state + scheduler + RNG + dataloader position. For a 70B model with Adam, ~1 TB per checkpoint.

- **Why it matters**: mean time between failures (MTBF) of a 10k+ GPU cluster is hours. Checkpoint frequency trades lost work vs overhead.
- **Sharded checkpoints**: each rank writes only its shard (parallel I/O), avoiding a single-writer bottleneck. Formats must support **resharding** on load (different parallelism layout after restart).
- **Async checkpointing**: snapshot to host memory quickly (seconds), then a background thread flushes to storage while training continues.
- **Multi-tier**: GPU → host RAM → local NVMe → parallel FS → object store.
- **In-memory / peer-replicated checkpoints**: keep copies in neighbor-node RAM for sub-minute recovery.
- **Weights-only format**: `safetensors` (zero-copy, safe, memory-mappable; no arbitrary code execution unlike pickle).

### 7.5 Vector and feature stores

Covered in section 14. Key point: they are storage systems optimized for **similarity search** (approximate nearest neighbor) rather than key lookups.

---

<a id="8-datacenter"></a>
## 8. Datacenter: Power, Cooling, Physical Layout

### 8.1 Power

- A modern accelerator draws ~700 W–1.2+ kW; a full 8-GPU server ~10–14 kW; a rack-scale NVL72-class rack ~120+ kW. Traditional enterprise racks were 5–15 kW.
- **Power chain**: utility → substation → transformers → UPS/batteries → PDUs → rack busbars → server PSUs → VRMs → chip. Every conversion loses a few percent.
- **PUE (Power Usage Effectiveness)** = total facility power ÷ IT power. 1.0 is perfect; modern hyperscale ≈ 1.1–1.3.
- **Power as the real constraint**: grid interconnection queues take years. Hence multi-GW campus announcements, on-site generation, nuclear PPAs, and flexible-load / power-capped operation.
- **Transient behavior**: synchronous training causes large, simultaneous power swings (all GPUs compute, then all wait on comms). Grid operators and UPS designs must handle these swings; mitigations include power smoothing in firmware and staggered work.

### 8.2 Cooling

| Method | Density | Notes |
|---|---|---|
| Air (CRAC/CRAH, hot/cold aisle) | up to ~30 kW/rack | Legacy; insufficient for modern GPU racks |
| Rear-door heat exchangers | ~30–60 kW | Hybrid |
| **Direct-to-chip liquid cooling** | 100+ kW | Cold plates on GPU/CPU, CDUs (coolant distribution units), manifolds; the standard for new AI racks |
| Immersion (single/two-phase) | Very high | Operational complexity, niche |

Liquid loops add failure modes: leaks, pump failures, water quality, quick-disconnect reliability, and flow monitoring per rack.

### 8.3 Physical layout concepts

- **Pod / SuperPod / cluster unit**: a repeatable building block (e.g. 32 nodes with its own leaf switches) replicated and stitched via spine layers.
- **Cable plant**: cables, optics, and their lengths constrain topology. Copper (DAC) for short, active optical or fiber for longer. Rail-optimized wiring is physically intricate.
- **Failure domains**: a rack (power/cooling), a pod (switch plane), an availability zone. Scheduler and job placement should be failure-domain-aware.
- **Siting factors**: power availability, water/cooling, fiber, latency to users (for inference), regulatory/data-residency.

---

<a id="9-cluster-software"></a>
## 9. Cluster Software: OS, Drivers, Orchestration

### 9.1 Node software stack

```
┌───────────────────────────────────────────────┐
│ Application (PyTorch / JAX / vLLM ...)        │
├───────────────────────────────────────────────┤
│ Libraries: cuDNN, cuBLAS, NCCL, cuSPARSELt    │
├───────────────────────────────────────────────┤
│ CUDA runtime / driver API   (user-mode driver)│
├───────────────────────────────────────────────┤
│ Container runtime (nvidia-container-toolkit)  │
├───────────────────────────────────────────────┤
│ Kernel + GPU kernel driver + fabric manager   │
│ + IB/RDMA drivers (MOFED) + nvidia-peermem    │
├───────────────────────────────────────────────┤
│ Firmware (GPU, NIC, BMC), BIOS settings       │
└───────────────────────────────────────────────┘
```

Version compatibility matrix (driver ↔ CUDA ↔ framework ↔ NCCL ↔ NIC firmware) is a notorious source of outages. Treat it as a pinned, tested "golden image".

### 9.2 Containers

Containers package the user-space stack (CUDA libs, Python, framework) while the host provides the kernel driver. Concerns: image size (10–30 GB; use layer caching and lazy pulling), driver/CUDA forward-compat, GPU device injection (CDI / NVIDIA container toolkit), and RDMA device exposure.

### 9.3 Schedulers

| System | Strength | Typical use |
|---|---|---|
| **Slurm** | HPC batch scheduling, gang scheduling, topology plugins, mature accounting | Large training clusters, research labs |
| **Kubernetes** | Declarative, ecosystem, autoscaling, services | Inference fleets, platforms, increasingly training |
| **Ray** | Python-native distributed tasks/actors | RL, data processing, serving, orchestration inside a job |
| **Kueue / Volcano / Run:ai / YuniKorn** | Batch/queue/gang scheduling on K8s | Fair-share, quotas, preemption for AI jobs |

Important scheduler concepts:

- **Gang scheduling**: all-or-nothing allocation (a 1024-GPU job is useless with 1023).
- **Topology-aware placement**: place ranks on nodes under the same leaf/rack to minimize network hops.
- **Fair share, quotas, priorities, preemption**: balancing research, production training, and inference.
- **Backfill**: fill gaps with small jobs.
- **Elasticity**: resize jobs when nodes fail/return (hard for tightly-coupled training; easier for data parallel).
- **Health checks / node draining**: run burn-in and NCCL tests before admitting a node to a job; auto-cordon bad nodes.

### 9.4 GPU sharing and virtualization

| Mechanism | What it does | Isolation |
|---|---|---|
| **MIG** (Multi-Instance GPU) | Hardware-partition one GPU into up to 7 slices with dedicated SMs/memory | Strong |
| **MPS** (Multi-Process Service) | Share GPU among processes with concurrent kernels | Weak (shared fault domain) |
| **Time-slicing** | Context switch among processes | None (poor efficiency) |
| **vGPU / passthrough / SR-IOV** | VM-level assignment | Strong (VM level) |

### 9.5 Observability of hardware

- **DCGM** exporter metrics: SM utilization, tensor-active, memory use, power, temperature, clocks, ECC errors, XID errors, NVLink error counters.
- **Utilization lies**: "GPU-Util 100%" means a kernel was running, not that tensor cores were busy. Track **SM activity / tensor pipe active / achieved MFU**.
- **Network**: per-port counters (bytes, drops, pause frames, ECN marks), NIC error rates, link flaps.
- **Fleet health**: silent data corruption detection, ECC trends, thermal throttling, "slow node" detection by comparing per-rank step times.

---

<a id="10-compilers-kernels-frameworks"></a>
## 10. Compilers, Kernels, and Frameworks

### 10.1 The compilation stack

```
Python model code (PyTorch / JAX)
      │  trace / capture
      ▼
Graph IR (FX graph / jaxpr / StableHLO)
      │  graph-level optimization: fusion, layout, constant folding, memory planning
      ▼
Lower IR (MLIR dialects / Inductor loops / XLA HLO)
      │  tiling, vectorization, scheduling
      ▼
Kernel code (Triton / CUDA C++ / PTX / LLVM)
      │  ptxas / vendor compiler
      ▼
Machine code (SASS) launched on GPU
```

### 10.2 Why kernels matter

Frameworks call vendor libraries (cuBLAS, cuDNN) for big GEMMs/convs, but the long tail of ops (attention variants, norms, activations, quantized matmuls, MoE routing) needs custom kernels. A fused kernel can be 2–10× faster than the same ops done separately because intermediate results never touch HBM.

**FlashAttention in one paragraph**: standard attention materializes an `N×N` score matrix in HBM (O(N²) memory traffic). FlashAttention tiles Q, K, V into blocks that fit in SRAM, computes softmax **online** (running max and sum), and writes only the final output. Same math, exact result, far less HBM traffic, and O(N) extra memory.

### 10.3 Kernel authoring options

| Tool | Level | Notes |
|---|---|---|
| CUDA C++ / PTX | Lowest, full control | Hardest; peak performance |
| CUTLASS / CuTe | C++ templates for GEMM-like kernels | Vendor-grade building blocks |
| **Triton** (language) | Block-level Python DSL | Compiler handles memory coalescing, shared mem; huge productivity gain |
| Pallas (JAX), TileLang, ThunderKittens, CUDA Tile-style abstractions | Tile-level DSLs | Portable/tile-oriented, evolving |
| `torch.compile` (Inductor) | Auto-generates Triton/C++ | Graph capture + fusion with minimal user effort |
| XLA | Whole-program compiler (TPU/GPU) | Strong fusion, SPMD sharding |
| MLIR / IREE / TVM | Compiler infrastructures | Retargetable lowering |

### 10.4 Execution-level optimizations

- **CUDA Graphs**: record a sequence of kernel launches once and replay with a single launch, removing CPU launch overhead (critical for small decode kernels).
- **Streams and async execution**: overlap compute, comms, and copies.
- **Memory allocators**: caching allocators avoid `cudaMalloc` cost but cause fragmentation; paged allocators (as in vLLM) manage KV cache.
- **Persistent kernels / megakernels**: keep a kernel resident and feed it work, avoiding launch gaps.
- **Autotuning**: search tile sizes, warps, stages per shape and hardware.

### 10.5 Frameworks

- **PyTorch**: dynamic eager execution, dominant in research and increasingly production; `torch.distributed`, FSDP2, DTensor, `torch.compile`.
- **JAX**: functional, XLA-first, strong SPMD sharding (`pjit`/`shard_map`), preferred on TPUs.
- **Megatron-LM / NeMo, DeepSpeed, Colossal-AI, TorchTitan, MaxText**: large-scale training frameworks implementing 3D/4D parallelism.
- **ONNX, TensorRT, OpenVINO, ExecuTorch**: export/inference optimization for deployment (edge, CPU, specific GPUs).

---

<a id="11-distributed-training"></a>
## 11. Distributed Training

### 11.1 Why distribute

Two reasons, which lead to different strategies:

1. **The model doesn't fit** in one GPU's memory → must **partition the model**.
2. **Training takes too long** → must **partition the data/work** to use more GPUs.

### 11.2 The parallelism toolbox

#### Data Parallelism (DP / DDP)

Every GPU holds a full replica of the model; each processes a different micro-batch; gradients are all-reduced; every replica applies the same update.

```
        Batch ──split──►  [GPU0: full model] [GPU1: full model] [GPU2: full model]
                              │ grads             │ grads             │ grads
                              └────────── ALL-REDUCE ───────────────┘
                                         identical update everywhere
```

- Comm per step ≈ `2 × gradient bytes` (ring). Scales well while comm hides behind backward.
- Limit: model + optimizer must fit on each GPU.

#### ZeRO / FSDP (sharded data parallelism)

Eliminate the redundancy in DP by **sharding** state across the data-parallel group.

| Stage | Shards | Memory/param (Adam mixed) |
|---|---|---|
| DDP (baseline) | nothing | 16 B |
| ZeRO-1 | optimizer states | ≈ 4 + 12/N B |
| ZeRO-2 | + gradients | ≈ 2 + 14/N B |
| ZeRO-3 / **FSDP** | + parameters | ≈ 16/N B |

In FSDP, before a layer's forward/backward, ranks **all-gather** that layer's weights, use them, then free them; gradients are **reduce-scattered**. Cost: ~1.5× the communication of DDP in exchange for ~N× memory savings. Supports CPU/NVMe offload (ZeRO-Infinity) at a bandwidth cost.

#### Tensor Parallelism (TP, intra-layer)

Split individual weight matrices across GPUs. For an MLP `Y = GeLU(XA)B`: split `A` by **columns** and `B` by **rows**; each GPU computes independently, and a single **all-reduce** after the second matmul combines partial sums.

```
          X (replicated)
         /      \
   GPU0: X·A0   GPU1: X·A1     ← column-split A
     │ GeLU       │ GeLU
   ·B0 (row)    ·B1 (row)
      \          /
       ALL-REDUCE → Y
```

- Two all-reduces per transformer layer (forward) → **very latency/bandwidth-sensitive**, so TP is kept **inside an NVLink domain** (typically TP = 2–8, up to 72 on rack-scale systems).
- Attention: split heads across GPUs.
- **Sequence parallelism (Megatron-SP)**: also shard LayerNorm/dropout activations along the sequence dimension, turning all-reduce into reduce-scatter + all-gather and saving activation memory.

#### Pipeline Parallelism (PP, inter-layer)

Partition consecutive layers into stages on different GPUs/nodes. Micro-batches flow through the pipeline.

```
Time →
Stage0: F1 F2 F3 F4 .  .  .  B4 B3 B2 B1
Stage1:  . F1 F2 F3 F4 .  B4 B3 B2 B1 .
Stage2:  .  . F1 F2 F3 F4 B4 B3 B2 B1 .  .
Stage3:  .  .  . F1 F2 F3 F4/B4 ...                 ← "bubbles" = idle time
```

- **Bubble fraction** ≈ `(p−1)/(m+p−1)` for `p` stages, `m` micro-batches → use many micro-batches.
- Schedules: GPipe, **1F1B** (lower memory), **interleaved 1F1B** (virtual stages, smaller bubble), zero-bubble / DualPipe-style schedules overlapping forward and backward.
- Communication is only point-to-point activations between neighboring stages → tolerates slower inter-node links. This is why PP is used **across nodes**.

#### Sequence / Context Parallelism (CP)

For very long contexts, shard the sequence across GPUs. **Ring Attention / Ulysses / context-parallel attention** pass K/V blocks around the ring (or all-to-all across heads) while computing attention, so no single GPU holds the full sequence's activations.

#### Expert Parallelism (EP) for Mixture-of-Experts

In MoE, each token is routed to a few of many "expert" MLPs. Place different experts on different GPUs; tokens are dispatched via **all-to-all**, processed, and combined via another all-to-all.

```
tokens ──router──► [dispatch all-to-all] ──► experts on GPUs ──► [combine all-to-all] ──► output
```

Challenges: **load balancing** (some experts get too many tokens → auxiliary loss, capacity factors, or loss-free balancing), all-to-all latency across nodes, token dropping, and memory (total params ≫ active params).

### 11.3 Composing: 3D / 4D / 5D parallelism

```
World size = DP × TP × PP × CP × EP(sub-dimension of DP) ...

Typical mapping to hardware (fastest comm innermost):
┌─ Pod ──────────────────────────────────────────────────────────────┐
│  PP dimension  → across nodes (point-to-point, tolerant)           │
│  DP/FSDP dim   → across node groups (big all-reduce/all-gather)    │
│  ┌─ Node (NVLink domain) ─────────────────────────────────┐        │
│  │  TP dimension  → inside NVLink (latency-critical)      │        │
│  │  CP / EP       → NVLink or fast fabric                 │        │
│  └────────────────────────────────────────────────────────┘        │
└────────────────────────────────────────────────────────────────────┘
```

Example: 16,384 GPUs = TP 8 × CP 1 × PP 16 × DP 128. Choosing these is an optimization over memory fit, bubble size, communication volume on each tier, and global batch size constraints.

### 11.4 Activation memory management

- **Activation (gradient) checkpointing**: discard intermediate activations in forward; recompute them in backward. Saves memory (~√L or per-layer) for ~33% extra compute.
- **Selective recomputation**: recompute only the cheap-to-recompute, memory-hungry ops (e.g. attention softmax).
- **Offloading** activations to host memory.
- **Micro-batch size / gradient accumulation**: accumulate gradients over several micro-batches to reach a large global batch without large activation memory.

### 11.5 Optimizers and stability at scale

- **AdamW** remains default; **Muon / Shampoo / Lion** and variants are active areas.
- **LR schedule**: warmup + cosine/linear/WSD (warmup-stable-decay) schedules.
- **Large-batch scaling**: critical batch size; beyond it, more GPUs don't reduce steps.
- **Instabilities**: loss spikes, bad data batches, numerical overflow (esp. FP8), attention logit growth (QK-norm helps), optimizer-state corruption. Mitigations: gradient clipping, skipping bad batches, restart from an earlier checkpoint with data reshuffle, z-loss, careful init (μP), monitoring per-layer statistics.
- **Silent data corruption (SDC)**: a faulty GPU computes wrong values without any error. At scale it happens; defenses include periodic checksum/replica comparison and anomaly detection on loss/gradient norms.

### 11.6 Fault tolerance

At 10⁴+ GPUs, failures happen daily (GPU, HBM ECC, NIC, optics, host, power). Strategy stack:

1. **Detect fast** (watchdogs, NCCL timeouts, heartbeat).
2. **Isolate** the bad node (health scoring, auto-cordon).
3. **Restart** from the latest checkpoint onto spare nodes (keep hot spares).
4. **Minimize lost work** (frequent async checkpoints, in-memory replicas).
5. **Elastic / fault-tolerant training** (e.g. replica groups that drop and rejoin) where feasible.

Goodput = fraction of wall-clock time spent making useful training progress. Large runs report goodput of ~90–97%; the gap is restarts, checkpoint stalls, and stragglers.

### 11.7 Mixed precision and FP8 training

BF16 compute with FP32 accumulation and master weights is the baseline. FP8 training uses per-tensor or block scaling with delayed/just-in-time amax tracking (Transformer Engine style) to roughly double matmul throughput; sensitive ops (embeddings, norms, softmax, output head, optimizer) stay in higher precision.

---

<a id="12-training-pipeline"></a>
## 12. The Training Pipeline End to End

```
 ┌─────────────┐   ┌─────────────┐   ┌─────────────┐   ┌─────────────┐
 │ Data collect│──►│ Clean/dedup/│──►│ Tokenize &  │──►│ Pretraining │
 │ (crawl,     │   │ filter/mix  │   │ shard       │   │ (weeks,     │
 │  licensed,  │   │ (quality,   │   │ (BPE etc.)  │   │ 10^24+ FLOP)│
 │  synthetic) │   │  PII, safety)│  │             │   │             │
 └─────────────┘   └─────────────┘   └─────────────┘   └──────┬──────┘
                                                              │ base model
 ┌─────────────┐   ┌─────────────┐   ┌─────────────┐   ┌──────▼──────┐
 │ Deploy      │◄──│ Evals, red- │◄──│ Preference/ │◄──│ Mid-train/  │
 │ (serving,   │   │ teaming,    │   │ RL post-    │   │ SFT         │
 │  quantize)  │   │ safety      │   │ training    │   │ (instruction│
 │             │   │ gates       │   │ (RLHF, DPO, │   │  tuning)    │
 └─────────────┘   └─────────────┘   │ RLVR, GRPO) │   └─────────────┘
                                     └─────────────┘
```

### 12.1 Tokenization

Text → integer IDs using a learned subword vocabulary (BPE / Unigram / byte-level BPE). It affects sequence length (cost), multilingual fairness, and code/number handling. Tokenizers are on the hot path of both training data prep and inference serving (see Rust section: HF `tokenizers` is Rust).

### 12.2 Scaling laws and compute planning

Loss falls as a power law in compute, parameters, and data. **Chinchilla-style** analysis suggested ~20 tokens per parameter as compute-optimal for training; in practice, labs **over-train** smaller models (100–1000+ tokens/param) because inference cost dominates over a model's lifetime. Planning uses `FLOPs = 6ND`, target MFU, and cluster size to estimate wall-clock (see worked example in section 20).

### 12.3 Post-training infrastructure

- **SFT**: standard supervised fine-tuning; similar infra to pretraining but smaller.
- **RLHF / RL with verifiable rewards**: an **actor** model generates samples (inference engine inside the training loop!), a **reward model** or verifier scores them, a **learner** updates the policy. Infra consequences: you need **both** high-throughput generation (vLLM/SGLang-style) and training (FSDP/Megatron) with fast **weight synchronization** between them, plus sandboxes for code execution and tool use. Systems such as Ray-based orchestrators (veRL, OpenRLHF, TRL-style stacks) exist for this.
- **Parameter-efficient fine-tuning**: LoRA/QLoRA train small low-rank adapters; many adapters can be served over one base model (multi-LoRA serving).
- **Distillation**: train a small student from a large teacher's outputs/logits.

### 12.4 Evaluation infrastructure

Automated benchmark suites, held-out sets, LLM-as-judge, human evals, safety/red-team harnesses, regression tracking per checkpoint. Evals themselves are an inference workload; run them continuously during training, and gate releases on them. Beware contamination and benchmark saturation.

---

<a id="13-inference-and-serving"></a>
## 13. Inference and Serving

### 13.1 Autoregressive generation: the two phases

```
User prompt (N tokens)
      │
      ▼
┌──────────────┐   compute-bound; processes all N tokens in parallel;
│   PREFILL    │   builds the KV cache; determines TTFT (time to first token)
└──────┬───────┘
       ▼
┌──────────────┐   memory-bandwidth-bound; generates ONE token per step;
│   DECODE     │   each step reads all weights + the whole KV cache;
│  (loop)      │   determines TPOT (time per output token)
└──────────────┘
```

Metrics:

- **TTFT**: time to first token (prefill + queueing).
- **TPOT / ITL**: time per output token / inter-token latency (decode speed).
- **E2E latency** = TTFT + TPOT × output_tokens.
- **Throughput**: tokens/s per GPU; **goodput**: throughput that meets SLO.
- **Cost/token**, **tokens/s/W**, **concurrency**.

### 13.2 The KV cache

Attention at step *t* needs keys and values of all previous tokens. Recomputing them is wasteful, so they are cached.

```
KV bytes per token = 2 (K and V) × layers × kv_heads × head_dim × bytes_per_element
```

Llama-3-70B-like: 2 × 80 × 8 × 128 × 2 B ≈ 328 KB/token → an 8k-token sequence ≈ 2.7 GB. At 100 concurrent sequences that is ~270 GB of KV cache, more than the weights. **KV cache, not weights, usually limits concurrency.**

Techniques to shrink it:

- **GQA / MQA** (fewer KV heads than query heads) - architectural.
- **MLA** (multi-head latent attention: compress KV into a low-rank latent).
- **Sliding-window / local attention**, attention sinks.
- **KV quantization** (FP8/INT4).
- **Prefix caching**: share KV for identical prompt prefixes (system prompts, few-shot examples, shared documents).
- **KV offload / tiering**: spill to host RAM, NVMe, or remote memory pools (and reload) for long-context or idle sessions.

### 13.3 PagedAttention and continuous batching

**Problem**: contiguous per-sequence KV allocation wastes memory through fragmentation and over-reservation.

**PagedAttention** (vLLM): split KV cache into fixed-size **blocks** (pages) with a block table mapping logical to physical blocks, like OS virtual memory. Near-zero fragmentation, copy-on-write sharing for beam search / parallel sampling / prefix caching.

**Static batching** waits for a whole batch to finish; the slowest sequence holds everyone. **Continuous (in-flight) batching** schedules at **every decode iteration**: finished sequences leave, new ones join immediately. This raises GPU utilization dramatically.

**Chunked prefill**: split long prompts into chunks interleaved with decode steps so a giant prompt doesn't stall everyone's token stream (protects TPOT).

### 13.4 Speed-up techniques

| Technique | Idea | Tradeoff |
|---|---|---|
| **Quantization** (FP8/INT8/INT4/FP4) | Fewer bytes per weight/activation/KV | Possible quality loss; kernel support needed |
| **FlashAttention / FlashDecoding** | IO-aware attention; parallelize over KV length for decode | None (exact) |
| **Speculative decoding** | A small draft model (or MTP/Medusa/EAGLE heads) proposes k tokens; the big model verifies all k in one pass; accept the longest correct prefix | Extra compute; speedup depends on acceptance rate; output distribution preserved |
| **Multi-token prediction heads** | Model trained to predict several tokens | Training change |
| **Tensor parallel serving** | Split model across GPUs to cut per-token latency | All-reduce overhead; needs NVLink |
| **CUDA graphs** | Remove launch overhead | Static shapes / bucketing |
| **Prefix / radix-tree caching** (SGLang RadixAttention) | Reuse KV for shared prefixes | Memory management complexity |
| **Structured / constrained decoding** | Grammar/JSON-guided sampling | Mask computation cost (done on CPU/GPU) |
| **Sparse / MoE active-param routing** | Only a fraction of parameters per token | Total memory still large; expert-parallel comms |

### 13.5 Disaggregated serving (prefill/decode separation)

Because prefill is compute-bound and decode is bandwidth-bound, running both on the same GPU causes interference. **Disaggregation** assigns them to different GPU pools and transfers the KV cache between them over a fast fabric.

```
                       ┌────────────────────┐
 request ──► Router ──►│  PREFILL POOL      │  (compute-optimized, large batch of prompts,
                       │  GPU GPU GPU GPU   │   tuned for TTFT)
                       └─────────┬──────────┘
                                 │ KV cache transfer (NVLink/RDMA, e.g. NIXL/Mooncake-style)
                       ┌─────────▼──────────┐
                       │  DECODE POOL       │  (bandwidth/memory-optimized, big KV capacity,
                       │  GPU GPU GPU GPU   │   tuned for TPOT)
                       └─────────┬──────────┘
                                 ▼ streamed tokens
```

Benefits: independent scaling and tuning of TTFT vs TPOT, better goodput under SLOs. Costs: KV-transfer bandwidth, more complex scheduling.

### 13.6 Serving MoE and large models

Large MoE inference uses **wide expert parallelism** (e.g. EP across many GPUs/nodes) with attention data-parallel and experts sharded, relying on low-latency all-to-all (DeepEP-style kernels), load balancing of hot experts (replicate hot experts, rebalance placement), and disaggregation. Rack-scale NVLink domains reduce all-to-all cost sharply.

### 13.7 Serving engine landscape

| Engine | Notes |
|---|---|
| **vLLM** | PagedAttention, continuous batching, broad model/hardware support, very active |
| **SGLang** | RadixAttention prefix caching, structured generation, strong for agents/RL; its router is written in Rust |
| **TensorRT-LLM** | NVIDIA-optimized kernels/compile, peak performance on NVIDIA GPUs |
| **NVIDIA Dynamo / Triton Inference Server** | Orchestration, disaggregation, multi-model serving, ensembles |
| **Hugging Face TGI** | Router/launcher architecture with Rust front end |
| **llama.cpp / Ollama / MLC / ExecuTorch** | CPU/edge/consumer local inference, GGUF quantization |
| **Ray Serve, KServe, BentoML, Seldon** | General serving/orchestration layers |

### 13.8 The request path in production

```
Client
  │ HTTPS / gRPC / SSE streaming
  ▼
Edge/CDN/WAF ──► API Gateway (authN/Z, API keys, quotas, rate limits, billing meters)
  │
  ▼
Request pre-processing: input validation, moderation/guardrail classifiers,
                        prompt templating, tokenization, cache lookup (semantic/exact)
  │
  ▼
Router / Load balancer: model selection, version/canary routing, LoRA adapter affinity,
                        KV/prefix-cache-aware routing, priority queues, admission control
  │
  ▼
Inference replica (engine + GPUs)  ── streams tokens ──►
  │
  ▼
Post-processing: detokenize, stop sequences, tool-call parsing, output moderation, logging
  │
  ▼
Client (token stream)
```

Key design points:

- **Cache-aware routing**: send requests sharing a prefix to the replica that already holds its KV (consistent hashing on prefix, radix-tree aware routers).
- **Admission control / load shedding**: reject or queue when KV memory or queue depth exceeds SLO.
- **Autoscaling**: GPUs are slow to start (minutes to load weights); scale on queue depth / KV utilization / TTFT rather than CPU; keep warm pools; use weight caching and fast model loading (safetensors mmap, GPUDirect Storage, peer-to-peer weight broadcast).
- **Multi-tenancy and fairness**: per-tenant rate limits, priority tiers, noisy-neighbor isolation.
- **Streaming**: SSE/WebSocket/gRPC streams; backpressure handling; cancellation propagation (client disconnect must free the GPU slot).
- **Batch/offline APIs**: lower-priority, cheaper capacity that fills troughs in the diurnal curve.
- **Model routing / cascades**: send easy queries to small models, hard to large ones; fallbacks across providers.
- **Reliability**: replicas across zones, health checks, graceful drain, request retries (careful: duplicates cost money), hedging.

### 13.9 Capacity math (see section 20 for examples)

```
Replicas needed ≈ (peak requests/s × avg tokens per request) ÷ (tokens/s per replica at SLO)
```

where tokens/s per replica must be measured at your target latency, not at maximum batch.

---

<a id="14-rag-vector-agents"></a>
## 14. RAG, Vector Databases, Agents

### 14.1 Retrieval-Augmented Generation (RAG)

LLMs have fixed knowledge and finite context. RAG fetches relevant documents at query time and places them in the prompt.

```
        ┌────────────────────── INDEXING (offline) ──────────────────────┐
 Docs ─►│ parse → chunk → (clean/metadata) → embed (embedding model) ───► │─► Vector DB
        └────────────────────────────────────────────────────────────────┘
                                                                          │
        ┌────────────────────── QUERY (online) ──────────────────────────┐│
 Query ─►│ (rewrite) → embed → ANN search (+BM25 hybrid) → top-k ──────► ││
        │ rerank (cross-encoder) → build prompt with context ──► LLM ────►│─► Answer + citations
        └────────────────────────────────────────────────────────────────┘
```

### 14.2 Vector search internals

- **Embeddings**: dense vectors (e.g. 384–4096 dims) where semantic similarity ≈ geometric closeness (cosine / dot product / L2).
- **Exact kNN** is O(N·d) per query; too slow at 10⁸+ vectors → **ANN (approximate nearest neighbor)**.
- **HNSW**: layered proximity graph; fast, high recall, memory-hungry (graph + vectors in RAM).
- **IVF / IVF-PQ**: cluster vectors (coarse quantizer), search only nearby clusters; **PQ (product quantization)** compresses vectors 10–100×.
- **DiskANN / SPANN**: graph/cluster indexes designed for SSD-resident data.
- **GPU indexes** (cuVS/CAGRA, FAISS-GPU): very high QPS and fast index builds.
- **Hybrid search**: combine dense vectors with lexical BM25 and metadata filters; rerank with cross-encoders.
- **Systems**: pgvector, FAISS, Milvus, Qdrant (Rust), Weaviate, Pinecone, Elasticsearch/OpenSearch, LanceDB (Rust), Vespa, Chroma.
- **Operational issues**: index rebuild/update cost, filtered-search recall, sharding and replication, embedding-model versioning (changing the model means re-embedding everything), freshness, multi-tenancy isolation, cost of RAM-resident indexes.

### 14.3 Agent infrastructure

Agents run loops: LLM → tool call → tool result → LLM ... until done. Infra needs:

- **Tool execution sandboxes** (containers, gVisor, Firecracker microVMs; Firecracker is written in Rust) with network/file restrictions.
- **State & memory stores** (session state, long-term memory, vector memory).
- **Orchestration / durable execution** (workflow engines, retries, idempotency, timeouts).
- **Protocols**: tool-calling schemas, MCP-style tool servers, agent-to-agent protocols.
- **Long-running, high-fanout traffic**: many short LLM calls with large shared prefixes → prefix caching and cache-aware routing matter a lot.
- **Observability**: full traces of each step (prompts, tool I/O, latency, cost), replay and evals.
- **Safety**: permissioning, prompt-injection defenses, human-in-the-loop approvals, audit logs.

---

<a id="15-mlops-llmops"></a>
## 15. MLOps / LLMOps Platform

```
┌────────────┐  ┌────────────┐  ┌────────────┐  ┌────────────┐  ┌────────────┐
│ Data mgmt  │  │ Experiment │  │ Training   │  │ Model      │  │ Serving &  │
│ versioning │─►│ tracking   │─►│ orchestr.  │─►│ registry   │─►│ rollout    │
│ lineage    │  │ (W&B,MLflow)│ │ (Argo,     │  │ + artifacts│  │ (canary,   │
│ (DVC,      │  │            │  │ Kubeflow,  │  │ + eval     │  │ shadow,    │
│ lakeFS)    │  │            │  │ Flyte)     │  │ reports    │  │ A/B)       │
└────────────┘  └────────────┘  └────────────┘  └────────────┘  └─────┬──────┘
      ▲                                                                │
      └───────── feedback: logs, user signals, drift, eval failures ◄──┘
```

Core capabilities:

- **Reproducibility**: pin code, data version, config, container image, seed, hardware topology.
- **Experiment tracking**: metrics, hyperparameters, artifacts, comparisons.
- **Pipelines/orchestration**: DAGs of data prep → train → eval → register → deploy (Airflow, Argo Workflows, Kubeflow, Flyte, Dagster, Metaflow).
- **Model registry & governance**: versions, lineage, approvals, model cards.
- **CI/CD for models**: automated evals as gates, canary rollout, instant rollback, shadow traffic.
- **LLMOps additions**: prompt versioning, eval harnesses, LLM-as-judge pipelines, guardrails, cost dashboards, feedback loops, red-team automation, dataset curation from production traces.
- **Gateways**: unified API in front of many models/providers (routing, fallback, caching, auth, budget).

---

<a id="16-reliability-observability-security"></a>
## 16. Reliability, Observability, Security, Multi-Tenancy

### 16.1 Reliability engineering

- **SLIs/SLOs**: availability, TTFT p50/p95/p99, TPOT p99, error rate, queue time, goodput.
- **Failure modes**: GPU fell off the bus, XID errors, ECC double-bit errors, NIC/optic failures, NCCL hangs, OOM from KV growth, fragmentation, stuck CUDA contexts, thermal throttling, noisy neighbors, model-loading stampedes, cold-start latency, runaway generations (no stop token).
- **Practices**: redundancy across zones, graceful degradation (smaller model / shorter context / queue), circuit breakers, bulkheads between tenants, chaos testing, burn-in tests for new hardware, canary deploys of drivers/firmware.
- **Capacity buffers**: N+k spares; headroom for failover of an entire pool.

### 16.2 Observability (the three pillars plus AI specifics)

| Layer | Signals |
|---|---|
| Hardware | DCGM: power, temp, ECC, XIDs, clocks, SM/tensor activity, NVLink/IB counters |
| System | CPU, memory, PCIe, disk I/O, network |
| Training | Loss, grad-norm, step time, MFU, dataloader wait, comm time, per-rank skew |
| Serving | QPS, queue depth, batch size, KV-cache usage, prefix-cache hit rate, TTFT/TPOT, tokens/s, error/timeout rates |
| Product/quality | Eval scores, user feedback, hallucination/safety flags, drift |
| Cost | $/token, GPU-hours by team/model, idle GPU time |

Tools: Prometheus/Grafana, OpenTelemetry (traces across gateway → router → engine), Nsight Systems/Compute (kernel-level), PyTorch profiler, flame graphs, `nvidia-smi`/`dcgmi`, LLM-specific tracing (Langfuse/Phoenix-style).

### 16.3 Security

- **Supply chain**: container images, Python dependencies, model files (avoid pickle; use safetensors), signed artifacts, SBOMs.
- **Model weight protection**: weights are crown jewels (encryption at rest, HSM-backed keys, access control, **confidential computing / TEEs** on GPUs, network segmentation, insider-threat controls).
- **Data**: PII handling, encryption in transit (mTLS) and at rest, data residency, retention.
- **Inference-time threats**: prompt injection, jailbreaks, data exfiltration through tools, model extraction via API, membership inference, denial-of-wallet (long-prompt abuse), side channels (shared-prefix cache timing attacks on multi-tenant caches).
- **Isolation**: tenant isolation at network (VPC/VLAN/IB partition keys), runtime (containers, microVMs, MIG), and cache levels.
- **Compliance**: SOC2, ISO 27001, HIPAA, GDPR, regional AI regulation; audit logging of model and data access.

### 16.4 Multi-tenancy and fairness

Quotas and weighted fair queuing; priority classes with preemption; per-tenant KV/memory limits; LoRA adapter isolation; separate pools for latency-critical vs batch traffic; metering for chargeback.

---

<a id="17-economics"></a>
## 17. Economics and Capacity Planning

### 17.1 Cost structure

```
Total cost of ownership (TCO) per GPU-hour ≈
     amortized hardware capex   (GPU, server, network, storage; 3–5 yr)
   + power  (watts × PUE × $/kWh)
   + facility (space, cooling infrastructure, amortized)
   + network & optics
   + staff & software licenses
   + failure/downtime overhead
```

Cloud on-demand GPU pricing embeds a margin; reserved/committed capacity, spot/preemptible, and owning hardware trade flexibility vs cost.

### 17.2 Unit economics

- **Training cost** ≈ GPU-hours × $/GPU-hour (plus failed runs, ablations, data work; often 2–5× the "headline" final run).
- **Inference cost per million tokens** ≈ `($/GPU-hour ÷ tokens per GPU-hour) × 1e6`. Input (prefill) tokens are cheaper than output (decode) tokens because prefill is compute-efficient while decode is bandwidth-bound.
- **Levers**: higher batch, better utilization, quantization, prefix caching, speculative decoding, smaller/distilled models, MoE, model routing, disaggregation, newer hardware generation, cheaper power.

### 17.3 Utilization is the hidden multiplier

An idle 8-GPU node still costs the same. Training fleets chase high goodput; inference fleets chase high average utilization while holding p99 SLO. Mixed fleets reclaim troughs by running batch/eval/low-priority training jobs on inference capacity during off-peak.

### 17.4 Build vs buy vs rent

| Option | Pros | Cons |
|---|---|---|
| Use a model API | No infra, fastest start | Cost at scale, data/privacy, vendor dependence, limited control |
| Rent GPUs (cloud/neocloud) | Elastic, no capex | Premium price, availability, networking variability |
| Own/colocate | Lowest long-run cost at high utilization, full control | Capex, power/cooling lead times, ops team, hardware refresh risk |

---

<a id="18-architecture-diagrams"></a>
## 18. Real Architecture Diagrams (ASCII)

### 18.1 One 8-GPU training/inference node (HGX/DGX-style)

```
                                   ┌──────────────────────────────────────────┐
                                   │              HOST (2× CPU sockets)       │
                                   │  CPU0 ◄── UPI/Infinity Fabric ──► CPU1   │
                                   │  DDR5 DIMMs       DDR5 DIMMs             │
                                   └───┬───────────────────────┬──────────────┘
                                       │ PCIe Gen5             │ PCIe Gen5
              ┌────────────────────────┼───────────────────────┼──────────────────┐
              │          PCIe switches (2–4) fan out to GPUs, NICs, NVMe           │
              └──┬──────┬──────┬──────┬────────┬──────┬──────┬──────┬──────┬──────┘
                 │      │      │      │        │      │      │      │      │
              ┌──▼─┐ ┌──▼─┐ ┌──▼─┐ ┌──▼─┐   ┌──▼─┐ ┌──▼─┐ ┌──▼─┐ ┌──▼─┐  ┌─▼────────┐
              │GPU0│ │GPU1│ │GPU2│ │GPU3│   │GPU4│ │GPU5│ │GPU6│ │GPU7│  │ NVMe ×8  │
              └─┬──┘ └─┬──┘ └─┬──┘ └─┬──┘   └─┬──┘ └─┬──┘ └─┬──┘ └─┬──┘  │ (local   │
                │ NVLink (each GPU → every NVSwitch)                       │  cache)  │
              ┌─▼──────▼──────▼──────▼────────▼──────▼──────▼──────▼─┐     └──────────┘
              │      NVSwitch chips (4)  - full all-to-all fabric    │
              │      every GPU ↔ every GPU at full NVLink bandwidth  │
              └──────────────────────────────────────────────────────┘

   Each GPU also has its own 400/800 Gb/s scale-out NIC (CX-7/8-class) ──► Compute fabric
   (GPU_k ↔ NIC_k share a PCIe switch for GPUDirect RDMA)      Rails 0..7
   + 1–2 storage NICs/DPU ──► Storage fabric      + BMC ──► Out-of-band network
```

### 18.2 Rack-scale NVLink domain (NVL72-style) - conceptual

```
┌────────────────────────── ONE LIQUID-COOLED RACK (~120+ kW) ─────────────────────────┐
│  Compute trays ×18      each: 2 CPU(Grace-type) + 4 GPU  = 72 GPUs + 36 CPUs total   │
│  ┌──────────────┐ ┌──────────────┐        ┌──────────────┐                          │
│  │ CPU CPU      │ │ CPU CPU      │  ...   │ CPU CPU      │                          │
│  │ GPU GPU GPU  │ │ GPU GPU GPU  │        │ GPU GPU GPU  │                          │
│  │ GPU          │ │ GPU          │        │ GPU          │                          │
│  └──────┬───────┘ └──────┬───────┘        └──────┬───────┘                          │
│         │ NVLink         │ NVLink                │ NVLink                           │
│  ┌──────▼────────────────▼───────────────────────▼──────┐                           │
│  │  NVLink Switch trays ×9  (copper backplane "spine")  │ ← all 72 GPUs in ONE      │
│  │  → single 72-GPU all-to-all NVLink domain            │   coherent fast domain     │
│  └───────────────────────────────────────────────────────┘                           │
│  Power shelves + busbar │ CDU/manifolds (liquid) │ NICs/DPUs ──► scale-out fabric     │
└──────────────────────────────────────────────────────────────────────────────────────┘
Effect: TP/EP groups can span far more GPUs than an 8-GPU node, making large-MoE all-to-all
and wide tensor-parallel inference dramatically cheaper.
```

### 18.3 Large training cluster: compute fabric + storage + control plane

```
                                 ┌──────────────── Users / CI / Researchers ───────────────┐
                                 └───────────────┬─────────────────────────────────────────┘
                                                 │ (SSH, API, web)
                                 ┌───────────────▼─────────────────────────────────────────┐
                                 │ CONTROL PLANE: Slurm/K8s controllers, Kueue, auth,      │
                                 │ accounting, image registry, monitoring (Prometheus,     │
                                 │ Grafana, DCGM), logging, job DB, health-check service   │
                                 └───────┬───────────────────────────────┬─────────────────┘
                                         │ front-end Ethernet            │ OOB mgmt network
 ┌───────────────────────────────────────▼───────────────────────────────▼───────────────┐
 │                                    COMPUTE PODS                                       │
 │                                                                                       │
 │  Pod 1                       Pod 2                          Pod N                     │
 │  ┌────────────────────┐      ┌────────────────────┐        ┌────────────────────┐     │
 │  │ Node1 … Node32     │      │ Node33 … Node64    │  ...   │ ...                │     │
 │  │ (8 GPU each)       │      │                    │        │                    │     │
 │  └─┬──┬──┬──┬──┬──┬─┬─┘      └─┬──┬──┬──┬──┬──┬─┬─┘        └─┬──┬──┬──┬──┬──┬─┬─┘     │
 │    │  │  │  │  │  │ │ rails0-7  │  │  │  │  │  │ │             │  │  │  │  │  │ │      │
 │  ┌─▼──▼──▼──▼──▼──▼─▼┐        ┌─▼──▼──▼──▼──▼──▼─▼┐          ┌─▼──▼──▼──▼──▼──▼─▼┐    │
 │  │ LEAF switches     │        │ LEAF switches     │          │ LEAF switches     │    │
 │  └─────────┬─────────┘        └─────────┬─────────┘          └─────────┬─────────┘    │
 └────────────┼────────────────────────────┼──────────────────────────────┼──────────────┘
              │                            │                              │
        ┌─────▼────────────────────────────▼──────────────────────────────▼─────┐
        │          SPINE / SUPER-SPINE (non-blocking compute fabric, IB/RoCE)   │
        └───────────────────────────────────────────────────────────────────────┘

 Separate STORAGE FABRIC:  nodes ──► storage leaf/spine ──► ┌────────────────────────────┐
                                                           │ Parallel FS (Lustre/Weka/  │
                                                           │ VAST/GPFS) on NVMe servers │
                                                           └────────────┬───────────────┘
                                                                        │ tiering
                                                           ┌────────────▼───────────────┐
                                                           │ Object store (datasets,    │
                                                           │ checkpoints archive)       │
                                                           └────────────────────────────┘
```

### 18.4 How one 3D-parallel training step maps onto that hardware

```
DP groups (FSDP/all-reduce)  ────────────── across pods / node groups ──────────────►
                 DP rank 0                    DP rank 1                    DP rank 2
PP stage 0   ┌─Node A (TP=8)─┐             ┌─Node E (TP=8)─┐            ┌─Node I ─┐
   │         │ GPU0..7 NVLink│             │               │            │         │
   │ act     └──────┬────────┘             └──────┬────────┘            └────┬────┘
   ▼ P2P            │                             │                          │
PP stage 1   ┌─Node B (TP=8)─┐             ┌─Node F (TP=8)─┐            ┌─Node J ─┐
   │         └──────┬────────┘             └──────┬────────┘            └────┬────┘
   ▼                │                             │                          │
PP stage 2   ┌─Node C (TP=8)─┐             ┌─Node G        ┐            ┌─Node K ─┐
   ▼                ...                           ...                        ...
PP stage 3   Node D ...                      Node H ...                  Node L ...

 TP    = all-reduce inside a node over NVLink     (latency-critical, every layer)
 PP    = point-to-point activations between nodes (once per micro-batch per stage boundary)
 DP    = gradient reduce-scatter/all-gather across replicas over the IB/RoCE fabric,
         overlapped with backward compute
```

### 18.5 Production LLM inference architecture

```
                          Internet / Enterprise clients / SDKs
                                          │
                              ┌───────────▼────────────┐
                              │  CDN / WAF / DDoS      │
                              └───────────┬────────────┘
                              ┌───────────▼────────────┐
                              │ API GATEWAY            │  authN/Z, API keys, rate limits,
                              │ (Rust/Go/Envoy-style)  │  quotas, billing meter, TLS term.
                              └───────────┬────────────┘
                              ┌───────────▼────────────┐        ┌────────────────────┐
                              │ Guardrails / Moderation│◄──────►│ Policy / classifier│
                              │ Prompt templating      │        │ models (small GPUs)│
                              │ Tokenization           │        └────────────────────┘
                              └───────────┬────────────┘
                     ┌────────────────────▼─────────────────────┐   ┌─────────────────┐
                     │ ROUTER / SCHEDULER                       │◄─►│ Cache layer     │
                     │ • model/version/canary routing           │   │ (exact/semantic │
                     │ • prefix-cache-aware placement           │   │  response cache,│
                     │ • priority queues + admission control    │   │  KV prefix index)│
                     │ • LoRA adapter affinity                  │   └─────────────────┘
                     └─────┬──────────────────┬─────────────────┘
          ┌────────────────▼───┐      ┌───────▼────────────────────────────────┐
          │ PREFILL POOL       │ KV   │ DECODE POOL                            │
          │ ┌───────────────┐  │────► │ ┌───────────────┐ ┌───────────────┐    │
          │ │ vLLM/SGLang/  │  │RDMA  │ │ engine replica│ │ engine replica│ ...│
          │ │ TRT-LLM + GPUs│  │      │ │ TP=8, paged KV│ │               │    │
          │ └───────────────┘  │      │ └───────┬───────┘ └───────┬───────┘    │
          └────────────────────┘      │         │ token stream    │            │
                                      └─────────┼─────────────────┼────────────┘
                                                ▼                 ▼
                                      ┌─────────────────────────────────┐
                                      │ Post-process: detokenize, tool  │
                                      │ call parse, output moderation   │
                                      └─────────────────┬───────────────┘
                                                        ▼  SSE/gRPC stream
                                                      Client

   Side systems:  Model store (object storage + node-local weight cache) → fast replica start
                  Autoscaler (queue depth, KV utilization, TTFT) → K8s / cluster manager
                  Observability: metrics (Prometheus), traces (OTel), logs, eval/feedback pipeline
                  RAG / tools: Vector DB, retrievers, sandboxes (microVMs), external APIs
```

### 18.6 Lifecycle of one inference request (sequence)

```
Client      Gateway     Router      Prefill GPU        Decode GPU       Client
  │ POST /chat │           │             │                  │              │
  ├───────────►│ auth,rate │             │                  │              │
  │            ├──────────►│ pick pool,  │                  │              │
  │            │           │ prefix hit? │                  │              │
  │            │           ├────────────►│ prefill N tokens │              │
  │            │           │             │ build KV         │              │
  │            │           │             ├─ KV transfer ───►│              │
  │            │           │             │                  │ token 1 ────►│ (TTFT)
  │            │           │             │                  │ token 2 ────►│
  │            │           │             │                  │ ... until EOS│
  │            │           │◄───────────────── usage, logs ─┤              │
  │◄───────────────────────────────────── stream end ───────────────────────┤
```

### 18.7 RL post-training loop (generation + learning)

```
        ┌────────────── Weight sync (fast, e.g. NCCL/RDMA broadcast) ───────────────┐
        │                                                                           │
┌───────▼────────┐  prompts   ┌──────────────────┐ samples  ┌────────────────┐      │
│ Prompt/data    │───────────►│ ROLLOUT WORKERS  │─────────►│ Reward / verify│      │
│ service        │            │ (vLLM/SGLang     │          │ (RM, unit tests│      │
└────────────────┘            │  GPUs)           │          │  in sandboxes) │      │
                              └──────────────────┘          └───────┬────────┘      │
                                                                    │ scored       │
                                                          ┌─────────▼────────┐      │
                                                          │ Experience buffer│      │
                                                          └─────────┬────────┘      │
                                                          ┌─────────▼────────┐      │
                                                          │ LEARNER (FSDP/   │──────┘
                                                          │ Megatron GPUs)   │ updated policy
                                                          └──────────────────┘
```

---

<a id="19-rust"></a>
## 19. The Significance of Rust in AI Infrastructure

### 19.1 The short answer

**Python is the language of AI *research*; C++/CUDA is the language of AI *kernels*; Rust is increasingly the language of AI *systems plumbing*:** the servers, routers, tokenizers, data pipelines, storage engines, sandboxes, networking layers, and safety-critical components that surround the GPU math. Rust matters because that plumbing must be **fast, concurrent, long-running, and secure**, and historically you had to choose between C++ (fast but memory-unsafe) and Go/Java/Python (safe but with GC pauses or interpreter overhead).

### 19.2 Why the properties of Rust map onto AI-infra problems

| Rust property | Why infra cares |
|---|---|
| **Memory safety without a garbage collector** (ownership + borrowing checked at compile time) | No GC pause spikes hurting p99 latency in a token-streaming server; no use-after-free / buffer-overflow CVEs in code that parses untrusted prompts, model files, network packets |
| **Zero-cost abstractions, native speed** | Tokenizers, JSON/protobuf parsing, request routing, data transforms run at C++-class speed |
| **Fearless concurrency** (`Send`/`Sync`, no data races in safe code) | Routers/schedulers juggling tens of thousands of in-flight streaming requests, cancellations, and GPU worker channels are exactly where data races hide |
| **Async runtimes (Tokio) + strong ecosystem (hyper, axum, tonic, tower)** | Efficient handling of massive numbers of long-lived SSE/gRPC connections |
| **Strong type system, enums, `Result`** | Encodes protocol states, scheduler states, and error handling explicitly; fewer "impossible state" bugs in complex schedulers |
| **Predictable resource usage** (RAII, no hidden allocations if you're careful) | Tight control of memory in systems that must not OOM at 3 a.m. |
| **Single static binary, good cross-compilation** | Easy deployment of sidecars, agents, CLIs, edge/WASM targets |
| **FFI to C/C++/CUDA, PyO3 for Python** | Wrap CUDA libs and expose fast Rust code to Python (`maturin` + PyO3) |

### 19.3 Where Rust is actually used today (real examples)

| Layer | Project / use | What Rust does there |
|---|---|---|
| **Tokenization** | Hugging Face `tokenizers` | Core of fast BPE/Unigram tokenization; Python bindings call the Rust core |
| **Model file format** | `safetensors` | Safe, zero-copy tensor serialization (replacing pickle's code-execution risk) |
| **Inference serving front end** | Hugging Face Text Generation Inference (router) | Rust router/batching layer in front of Python/CUDA model workers |
| **Inference routing** | SGLang's model gateway / router; other LLM routers and gateways | High-throughput, cache-aware request routing |
| **ML frameworks** | **Candle** (Hugging Face), **Burn**, `tch-rs` (libtorch bindings), `dfdx` | Pure-Rust or Rust-first tensor/ML libraries; CPU/GPU/WASM inference |
| **GPU access from Rust** | `cudarc`, `wgpu`, Rust-GPU / Rust-CUDA efforts | CUDA driver bindings, portable WebGPU compute, experiments in writing kernels in Rust |
| **Data processing** | **Polars**, Apache **DataFusion** / Arrow-rs, Lance format, Vector (Datadog) | Fast DataFrame/SQL/columnar engines for dataset preparation and analytics |
| **Vector databases / search** | **Qdrant**, **LanceDB**, parts of other vector/search engines (e.g. Tantivy for full-text) | Memory-safe, high-QPS ANN indexing and filtering |
| **Streaming / messaging** | RisingWave, Materialize, Redpanda-adjacent tooling | Real-time data pipelines feeding feature/embedding systems |
| **Networking / proxies** | Cloudflare **Pingora**, Linkerd2-proxy, many API gateways | Replace nginx/Envoy-style proxies with memory-safe, high-throughput code |
| **Sandboxing / isolation** | AWS **Firecracker**, Cloud Hypervisor, `wasmtime`, gVisor-adjacent tools (some Rust) | Secure microVM/WASM sandboxes for running untrusted agent tools and code |
| **OS / kernel** | Rust in the Linux kernel (drivers) | Safer drivers over time, including those relevant to accelerators/DPUs |
| **Developer tooling** | `uv`, `ruff` (Python tooling written in Rust), `maturin` | Dramatically faster Python environments/linting used in ML repos and CI |
| **Observability / infra** | Vector, OpenTelemetry Rust SDK, many exporters/agents | Low-overhead agents on every GPU node |

(Always verify current maintainers/status; this ecosystem moves fast.)

### 19.4 A concrete picture: a Rust dynamic batcher

This illustrates why Rust's concurrency model is attractive: a front end collects requests, forms batches with a deadline, hands them to a GPU worker, and replies to each caller through a channel, with the compiler guaranteeing no data races.

```rust
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{timeout_at, Instant};

/// One inference request with a one-shot channel to deliver its result.
struct InferRequest {
    prompt_tokens: Vec<u32>,
    reply: oneshot::Sender<Vec<u32>>,
}

/// Collects requests into batches bounded by size OR a latency deadline.
async fn batcher(
    mut rx: mpsc::Receiver<InferRequest>,
    max_batch: usize,
    max_wait: Duration,
    gpu_tx: mpsc::Sender<Vec<InferRequest>>,
) {
    loop {
        // Block until at least one request arrives (or all senders are gone).
        let Some(first) = rx.recv().await else { return };
        let mut batch = Vec::with_capacity(max_batch);
        batch.push(first);

        let deadline = Instant::now() + max_wait;
        while batch.len() < max_batch {
            match timeout_at(deadline, rx.recv()).await {
                Ok(Some(req)) => batch.push(req), // more work arrived in time
                _ => break,                        // deadline hit, or channel closed
            }
        }

        // Ownership of the whole batch moves to the GPU worker task.
        // The compiler guarantees we can't touch it afterwards.
        if gpu_tx.send(batch).await.is_err() {
            return; // GPU worker has shut down
        }
    }
}
```

What the compiler is doing for you here: `batch` is **moved** into `gpu_tx.send`, so you cannot accidentally mutate it after handing it off; each `oneshot::Sender` can be consumed exactly once, so you cannot reply twice; and no shared mutable state exists to race on.

(In a real engine, the *continuous* batcher is more complex because it re-forms the batch every decode iteration, but the same ownership/channel discipline applies.)

### 19.5 Where Rust is NOT the answer (be honest about limits)

| Area | Reality |
|---|---|
| **GPU kernels** | Still overwhelmingly CUDA C++, PTX, Triton (Python DSL), CUTLASS. Rust GPU-kernel projects exist but are early; vendor tooling targets C++/Python |
| **Model research & training code** | Python + PyTorch/JAX dominate; the ecosystem, notebooks, and library breadth are unmatched |
| **Distributed training runtimes** | PyTorch (C++/Python), NCCL (C++/CUDA); Rust appears around the edges (data loading, tooling) |
| **Learning curve & compile times** | Borrow checker friction; long builds; smaller pool of engineers than Python/Go |
| **Ecosystem gaps** | Fewer mature numerical/ML libs vs Python; some bindings are thin or unmaintained |
| **Unsafe code still exists** | FFI to CUDA/C libs requires `unsafe`; safety guarantees cover your safe code, not the foreign code |

### 19.6 The architectural pattern that results

```
┌──────────────────────────────────────────────────────────────────────┐
│ RUST layer (control/data plane around the GPU)                       │
│  gateway · router · scheduler · tokenizer · dataloader · vector DB   │
│  sandbox/microVM · node agent · storage client · telemetry           │
│          │ FFI / IPC (gRPC, shared memory, PyO3)                     │
├──────────▼───────────────────────────────────────────────────────────┤
│ PYTHON layer (orchestration, model definition, research velocity)    │
│  PyTorch/JAX model code · engine glue (vLLM scheduler logic) · evals │
│          │ torch ops / custom ops                                    │
├──────────▼───────────────────────────────────────────────────────────┤
│ C++ / CUDA / Triton layer (hot math kernels)                         │
│  GEMM · attention · MoE · quantized kernels · NCCL                   │
└──────────────────────────────────────────────────────────────────────┘
```

**Strategic significance, summarized:**

1. **Security posture**: AI systems ingest untrusted prompts, files, and model weights, and run at huge scale; memory-safety bugs in C/C++ parsing and networking code are a real attack surface. Rust removes whole classes of them.
2. **Tail latency**: no GC means predictable p99 in streaming servers and routers.
3. **Efficiency = money**: at fleet scale, CPU overhead in the serving front end (tokenization, routing, JSON) steals cores and can leave GPUs idle; a 2–10× faster Rust component can translate directly into GPU utilization and cost savings.
4. **Correctness of concurrency**: schedulers and routers are intrinsically concurrent state machines; Rust's type system makes illegal states and races harder to express.
5. **Bridging Python's speed gap**: PyO3 lets teams keep the Python user experience while moving hot paths (tokenization, data loading, parsing, linting, packaging) to Rust, which is exactly what HF tokenizers, Polars, `uv`, and `ruff` demonstrate.
6. **Portability**: Rust compiles to WASM and small static binaries, enabling edge/in-browser inference and lightweight sandboxes.

**Practical advice**: don't rewrite your model in Rust. Do consider Rust for (a) the gateway/router/scheduler in front of GPUs, (b) data-prep and tokenization hot paths, (c) node agents and sandboxes, (d) any component that parses untrusted input at scale.

---

<a id="20-worked-examples"></a>
## 20. Worked Examples and Back-of-Envelope Cheat Sheet

### 20.1 Example A: Can this model train on my cluster, and how long?

**Question:** 70B-parameter dense model, 15T tokens, on H100-class GPUs (≈ 989 TFLOP/s BF16 dense peak) at 40% MFU.

1. Total FLOPs = `6 · N · D = 6 × 7e10 × 1.5e13 = 6.3e24`.
2. Achieved per GPU = `0.40 × 989e12 ≈ 3.96e14` FLOP/s.
3. GPU-seconds = `6.3e24 / 3.96e14 ≈ 1.59e10` → ≈ **4.4 million GPU-hours**.
4. With 16,384 GPUs: `1.59e10 / 16384 ≈ 9.7e5 s` ≈ **11 days** of pure training time (before failures and restarts; at 93% goodput ≈ 12 days).
5. Cost at, say, $2/GPU-hour ≈ **$8.8M** for the final run alone.

**Memory check:** 70B × 16 B = 1.12 TB of state. With FSDP over 128 DP ranks and TP 8 × PP 16: model state per GPU ≈ 1.12 TB / (8 × 16 × 128 / 128)... in practice, TP × PP = 128 already shards weights 128-way, so per-GPU weights+optimizer ≈ 1.12 TB / 128 ≈ 8.8 GB before activations. Activations then dominate; checkpointing and micro-batch tuning decide the rest.

### 20.2 Example B: Serving a 70B model

**Weights:** FP8 → 70 GB. On 80 GB GPUs you need at least TP=2 (leaving room for KV); on 141 GB HBM3e GPUs, a single GPU can hold weights plus some KV.

**KV cache per token** (80 layers, 8 KV heads, head_dim 128, BF16): `2 × 80 × 8 × 128 × 2 = 327,680 B ≈ 320 KB`.
For a 4k-token average context: ≈ 1.3 GB/sequence. If 8 GPUs (TP=8, 640 GB HBM total) hold 70 GB weights plus overhead, leaving ~450 GB for KV → ≈ **340 concurrent sequences**.

**Decode speed bound at batch 1:** HBM per GPU 3.35 TB/s × 8 GPUs ≈ 26.8 TB/s aggregate; each token reads 70 GB total → upper bound ≈ 380 tokens/s per sequence (real-world lower due to all-reduce latency, kernel inefficiency).

**Throughput at batch B:** aggregate ≈ B × per-step rate until compute-bound; the roofline ridge ≈ 295 FLOP/byte (BF16) implies for FP8 weights roughly B in the low hundreds before compute becomes the limiter. Reality includes attention's KV reads, which grow with context and do **not** amortize across the batch, so long contexts shift the bottleneck to KV bandwidth.

### 20.3 Example C: All-reduce time estimate

Gradient size for a 7B model in BF16 = 14 GB. Ring all-reduce over data-parallel group moves ≈ `2 × 14 GB = 28 GB` per GPU. On a 50 GB/s (400 Gb/s) NIC: `28 / 50 ≈ 0.56 s`. If step compute time is 2 s and comm overlaps with backward, it's hidden; if step compute is 0.3 s, comm dominates and scaling efficiency collapses, which is why you'd shard, use hierarchical collectives, compress, or increase per-GPU work.

### 20.4 Numbers to keep in your head (order of magnitude)

| Quantity | Value |
|---|---|
| Training FLOPs | `6 · N · D` |
| Inference FLOPs/token | `2 · N_active` |
| Mixed-precision Adam state | 16 B/param |
| Weights memory | params × bytes (BF16=2, FP8=1, INT4=0.5) |
| KV per token | `2 · L · kv_heads · head_dim · bytes` |
| H100 HBM BW / BF16 peak | ~3.35 TB/s / ~989 TFLOP/s dense (ridge ≈ 295 FLOP/B) |
| NVLink (Hopper/Blackwell) per GPU | ~0.9 / ~1.8 TB/s |
| Scale-out NIC | 400–800 Gb/s = 50–100 GB/s per GPU |
| PCIe Gen5 x16 | ~64 GB/s per direction |
| Ring all-reduce traffic per rank | `2(N−1)/N × S` |
| Pipeline bubble | `(p−1)/(m+p−1)` |
| Typical good MFU (LLM training) | 35–55% |
| Typical PUE (modern DC) | 1.1–1.3 |
| Modern AI rack power | 100+ kW |
| Typical chinchilla ratio | ~20 tokens/param (over-trained in practice) |

### 20.5 Diagnostic decision tree

```
GPU util low during TRAINING?
├─ Dataloader wait high? ───────────► more workers, prefetch, faster storage, better format
├─ Comm time > compute overlap? ────► fix topology/NCCL, bucket sizes, hierarchical collectives,
│                                      reduce DP comm via FSDP tuning, increase micro-batch
├─ Kernel launch gaps (CPU-bound)? ─► torch.compile, CUDA graphs, fuse ops, larger batch
├─ Pipeline bubbles? ───────────────► more micro-batches, interleaved/zero-bubble schedule
└─ One slow rank (straggler)? ──────► per-rank step-time skew; check thermals, ECC, NIC errors

Inference too slow / too costly?
├─ TTFT bad ────► prefill-bound: prefix caching, chunked prefill, more TP, disaggregation, shorter prompts
├─ TPOT bad ────► decode bandwidth-bound: quantize, speculative decoding, TP, smaller KV (GQA/MLA), CUDA graphs
├─ Low concurrency ► KV-limited: KV quantization, paged attention, offload, shorter contexts, more GPUs
├─ Low GPU util ──► batching too small: continuous batching, tune max batch/tokens, route for fill
└─ Tail latency spikes ► queueing: admission control, autoscale on queue depth, isolate long prompts
```

---

<a id="21-roadmap-glossary"></a>
## 21. Learning Roadmap and Glossary

### 21.1 How to build the mental model (suggested order)

1. **Math of the workload**: transformer shapes, `6ND`, KV cache math, roofline. Do the worked examples by hand for 3 different models.
2. **GPU architecture**: read about SMs, warps, memory hierarchy; write a tiled matmul in CUDA or Triton and watch it go from slow to fast.
3. **Run things**: serve a model with vLLM; benchmark TTFT/TPOT at different batch sizes; observe KV-cache limits. Fine-tune with FSDP on 2–8 GPUs.
4. **Profile**: use Nsight Systems and the PyTorch profiler; learn to read a timeline (kernels, comms, idle gaps).
5. **Networking & collectives**: run NCCL tests; measure intra-node vs inter-node bandwidth; understand ring vs tree.
6. **Cluster operations**: Slurm or Kubernetes with GPU scheduling; failure handling; checkpoint/restart drills.
7. **Parallelism strategies**: implement DDP → FSDP → TP (small scale) to feel each trade-off; read the Megatron-LM, ZeRO, FlashAttention, PagedAttention, Ring Attention, and DeepSeek-style MoE infrastructure papers.
8. **Systems around the model**: build a gateway + router + streaming server (this is where Rust is a great learning vehicle); add a RAG pipeline with a vector DB.
9. **Economics**: build a spreadsheet of $/token and $/training-run from first principles; vary utilization and batch size.
10. **Keep a "bottleneck journal"**: for every system you study, write "which of compute / memory BW / comms / power is the limit, and what does the design do about it?"

### 21.2 The core mental model in one page

```
1. Everything is matrix multiply; hardware is a machine for doing matmul fast.
2. Matmul speed is limited by MOVING DATA, not doing math (roofline).
3. Memory hierarchy: keep data as close to the compute as possible, reuse it as much as possible.
4. One chip is never enough: split MODEL (TP/PP/EP/CP) and DATA (DP/FSDP) across chips.
5. Splitting creates communication; communication has tiers (NVLink ≫ NIC ≫ WAN);
   map the chattiest parallelism onto the fastest tier.
6. Hide communication behind computation (overlap); the slowest participant sets the pace.
7. Failures are routine at scale: checkpoint, detect, isolate, restart; optimize GOODPUT.
8. Training = one huge synchronous job. Inference = a latency-constrained fleet where decode
   is memory-bandwidth-bound and KV cache is the capacity limiter.
9. Efficiency levers: batching, quantization, caching, speculation, fusion, better placement.
10. Power and cost are the ultimate constraints; utilization is the multiplier.
11. Languages: Python for research, C++/CUDA/Triton for kernels, Rust for the safe, fast systems
    plumbing around them.
```

### 21.3 Glossary

| Term | Meaning |
|---|---|
| **GEMM** | General matrix multiply, the dominant operation |
| **HBM** | High Bandwidth Memory, stacked DRAM next to the GPU |
| **SM** | Streaming Multiprocessor, GPU's basic compute block |
| **Warp** | 32 threads executing in lock-step |
| **Tensor core** | Matrix-multiply hardware unit |
| **MFU / HFU** | Model / Hardware FLOPs Utilization |
| **NVLink / NVSwitch** | GPU-to-GPU high-speed link / switch fabric |
| **RDMA / RoCE / IB** | Remote memory access / its Ethernet flavor / InfiniBand |
| **NCCL** | GPU collective communications library |
| **DDP / FSDP / ZeRO** | Data-parallel / fully sharded data parallel / sharded optimizer technique |
| **TP / PP / SP / CP / EP** | Tensor / pipeline / sequence / context / expert parallelism |
| **MoE** | Mixture of Experts |
| **KV cache** | Cached attention keys/values of previous tokens |
| **GQA / MQA / MLA** | Grouped-query / multi-query / multi-head latent attention |
| **TTFT / TPOT / ITL** | Time to first token / time per output token / inter-token latency |
| **Prefill / Decode** | Prompt-processing phase / token-generation phase |
| **PagedAttention** | Block-based KV-cache memory management |
| **Continuous batching** | Per-iteration batch re-formation |
| **Speculative decoding** | Draft-and-verify to emit multiple tokens per big-model pass |
| **Disaggregated serving** | Separate GPU pools for prefill and decode |
| **LoRA** | Low-rank adapters for parameter-efficient fine-tuning |
| **RLHF / DPO / RLVR / GRPO** | Reinforcement-learning-from-human-feedback and related post-training methods |
| **RAG** | Retrieval-Augmented Generation |
| **ANN / HNSW / IVF-PQ** | Approximate nearest neighbor / graph index / clustered-compressed index |
| **MIG / MPS** | GPU hardware partitioning / multi-process sharing |
| **DPU** | Data Processing Unit (SmartNIC with compute) |
| **PUE** | Power Usage Effectiveness |
| **Goodput** | Fraction of time/throughput that is useful work |
| **SDC** | Silent Data Corruption |
| **TEE / Confidential computing** | Hardware-isolated execution environments |
| **Gang scheduling** | Allocate all required resources simultaneously |
| **Roofline** | Performance model bounding speed by compute or memory bandwidth |

### 21.4 Papers and systems worth reading (searchable titles)

- Attention Is All You Need (Transformer)
- Megatron-LM (tensor/pipeline parallelism); Efficient Large-Scale LM Training on GPU Clusters
- ZeRO / ZeRO-Infinity; PyTorch FSDP
- FlashAttention 1/2/3; FlashDecoding
- Efficient Memory Management for LLM Serving with PagedAttention (vLLM)
- Orca (continuous batching); Sarathi-Serve (chunked prefill)
- Fast Inference from Transformers via Speculative Decoding; EAGLE; Medusa
- DistServe / Splitwise / Mooncake (disaggregated serving, KV-centric architecture)
- Ring Attention; DeepSpeed-Ulysses
- Switch Transformer, GShard, DeepSeek-V2/V3 papers (MoE, MLA, FP8 training, infra details)
- Scaling Laws (Kaplan) and Chinchilla (Hoffmann)
- Llama 3 herd-of-models paper (cluster reliability and parallelism details)
- Roofline: An Insightful Visual Performance Model
- NCCL documentation and NCCL tests; NVIDIA Dynamo and TensorRT-LLM docs

---

*End of guide. Suggested next step: pick one scenario (e.g. "serve a 70B model at 1,000 requests/second with p99 TTFT under 1 s") and design it end to end using sections 2, 13, 17, and 18, then challenge each choice with "what is the bottleneck here and why?".*
