# Round Robin — The Complete In-Depth Guide

> One idea, many places: **give every participant a turn, in a fixed cyclic order, and wrap around.**
> This guide builds the mental model first, then goes deep into every major use: CPU scheduling, load balancing, network/packet scheduling, hardware arbiters, and tournaments. It ends with working **Go, C, and Rust** implementations.

---

## Table of Contents

1. [The Core Mental Model](#1-the-core-mental-model)
2. [Where Round Robin Appears](#2-where-round-robin-appears)
3. [Vocabulary and Metrics](#3-vocabulary-and-metrics)
4. [CPU Scheduling Round Robin (In Depth)](#4-cpu-scheduling-round-robin-in-depth)
5. [Kernel Architecture: How RR Really Runs](#5-kernel-architecture-how-rr-really-runs)
6. [Choosing the Time Quantum](#6-choosing-the-time-quantum)
7. [Mathematical Properties and Bounds](#7-mathematical-properties-and-bounds)
8. [Comparison With Other Schedulers](#8-comparison-with-other-schedulers)
9. [Variants of Round Robin](#9-variants-of-round-robin)
10. [Round Robin Load Balancing](#10-round-robin-load-balancing)
11. [Round Robin in Networking and Hardware](#11-round-robin-in-networking-and-hardware)
12. [Round-Robin Tournaments](#12-round-robin-tournaments)
13. [Implementations: CPU Scheduler (Go, C, Rust)](#13-implementations-cpu-scheduler)
14. [Implementations: Load Balancer (Go, C, Rust)](#14-implementations-load-balancer)
15. [Implementation: Tournament Scheduler (Go)](#15-implementation-tournament-scheduler)
16. [Pitfalls, Edge Cases, Testing](#16-pitfalls-edge-cases-testing)
17. [Mental-Model Cheat Sheet and Exercises](#17-cheat-sheet-and-exercises)

---

## 1. The Core Mental Model

Picture a circular table with `n` people and a single microphone.

```
              +-----+
         +----| P2  |----+
         |    +-----+    |
      +-----+          +-----+
      | P1  |   MIC    | P3  |
      +-----+  ----->  +-----+
         |                |
         |    +-----+     |
         +----| P4  |-----+
              +-----+

   The microphone moves P1 -> P2 -> P3 -> P4 -> P1 -> ...
   Each holder may speak for at most ONE "turn" (the quantum).
```

Three ingredients define every round robin:

| Ingredient | Meaning | Example (CPU) | Example (load balancer) |
|---|---|---|---|
| **Participants** | The set being cycled | Ready processes | Backend servers |
| **A cursor / queue** | Remembers whose turn is next | Ready queue head | Counter modulo n |
| **A turn definition** | What one "turn" means | Time quantum `q` | One request |

### Why it matters as a thinking tool

* **Fairness without knowledge.** RR needs no prediction (burst length, server speed). It simply rotates, so nobody starves.
* **Bounded waiting.** With `n` participants and turn length `q`, nobody waits more than about `(n-1)·q` between turns.
* **Simplicity.** The state is tiny: a queue or a single integer. That's why it is used in kernels, NICs, routers, and DNS.
* **The cost of fairness.** Rotation causes overhead (context switches, cache loss) and does not minimise average completion time. Every RR design is a trade-off between *turn size* and *overhead*.

---

## 2. Where Round Robin Appears

| Domain | What rotates | "Turn" | Notes |
|---|---|---|---|
| CPU scheduling | Processes/threads | Time quantum | Preemptive; classic OS topic |
| Load balancing (L4/L7) | Backend servers | One request/connection | nginx, HAProxy, Envoy, kube-proxy |
| DNS round robin | A/AAAA records | One DNS answer | Poor man's balancing, no health awareness |
| Packet scheduling | Queues/flows | One packet (or byte credit in DRR) | Routers, switches, NICs |
| Hardware arbiters | Requesters on a bus | One grant | Memory controllers, NoC, PCIe switch |
| Tournaments | Teams/players | One match | Every team plays every other |
| Message brokers | Consumers/partitions | One message | Kafka default partitioner (keyless), RabbitMQ dispatch |
| Token ring / TDMA | Stations | One slot/token hold | Medium access control |
| Database/connection pools | Connections | One checkout | Spread usage evenly |

The rest of this guide treats **CPU scheduling** as the canonical case (because it has the richest theory), then shows how the same skeleton adapts elsewhere.

---

## 3. Vocabulary and Metrics

Before RR scheduling makes sense you need exact definitions.

| Term | Symbol | Definition |
|---|---|---|
| Arrival time | `AT` | When a process enters the ready queue |
| Burst time | `BT` | Total CPU time the process needs |
| Completion time | `CT` | Wall-clock time the process finishes |
| Turnaround time | `TAT = CT − AT` | Total time in the system |
| Waiting time | `WT = TAT − BT` | Time spent ready but not running |
| Response time | `RT = FirstRun − AT` | Delay until first CPU access |
| Time quantum (slice) | `q` | Maximum continuous CPU time per turn |
| Context switch | `cs` | Cost of saving one task's state and loading another's |
| Preemption | — | Forcibly taking the CPU away (timer interrupt) |
| Throughput | — | Jobs completed per unit time |
| CPU utilisation | — | Fraction of time doing useful work, not switching |

**Key distinctions**

* *Waiting time* counts only time in the ready queue (not I/O blocking).
* *Response time* matters for interactive systems; *turnaround* matters for batch.
* RR optimises **response time and fairness**, not average turnaround.

---

## 4. CPU Scheduling Round Robin (In Depth)

### 4.1 The Rules

1. Keep a **FIFO ready queue**.
2. Pick the process at the **head**.
3. Run it for `min(q, remaining)`.
4. If it finishes, it leaves. If it still has work left (quantum expired), it goes to the **tail**.
5. If it blocks for I/O before the quantum ends, it leaves the queue and re-enters at the tail when I/O completes (it does not "use up" the rest of its quantum).
6. Repeat.

### 4.2 Flow Chart (ASCII)

```
                +------------------+
                |   Ready Queue    |
                |  (FIFO, circular)|
                +--------+---------+
                         |
                  pop head process
                         |
                         v
                +------------------+
                |  Dispatch to CPU |
                |  start timer = q |
                +--------+---------+
                         |
          +--------------+---------------+
          |              |               |
   finishes early   quantum expires   blocks on I/O
          |              |               |
          v              v               v
    +-----------+  +-------------+  +-------------+
    | terminate |  | push to TAIL|  | move to wait|
    +-----------+  | of ready Q  |  | queue; later|
                   +------+------+  | goes to TAIL|
                          |         +-------------+
                          v
                   (loop to top)
```

### 4.3 Queue Behaviour Visualised

```
 time ->   0      2      4      6
 queue:   [A B C] [B C A] [C A B] [A B C] ...
            ^ A runs, then goes to the back
```

The queue is a **conveyor belt**: head leaves, runs, rejoins at tail.

### 4.4 A Fully Worked Example

Processes, quantum `q = 2`:

| Process | Arrival | Burst |
|---|---|---|
| P1 | 0 | 5 |
| P2 | 1 | 3 |
| P3 | 2 | 1 |
| P4 | 3 | 2 |

**Tie-break convention used here (very common in textbooks and in the code below):** if a new process arrives at the exact moment a quantum expires, the **new arrival is placed in the queue before** the preempted process.

**Step-by-step trace**

```
t=0   queue=[P1]                  run P1 for 2  -> t=2, P1 rem=3
      arrivals <=2: P2, P3 join   queue=[P2,P3]; then P1 re-queued
t=2   queue=[P2,P3,P1]            run P2 for 2  -> t=4, P2 rem=1
      arrivals <=4: P4 joins      queue=[P3,P1,P4]; then P2 re-queued
t=4   queue=[P3,P1,P4,P2]         run P3 for 1  -> t=5, P3 DONE
t=5   queue=[P1,P4,P2]            run P1 for 2  -> t=7, P1 rem=1
t=7   queue=[P4,P2,P1]            run P4 for 2  -> t=9, P4 DONE
t=9   queue=[P2,P1]               run P2 for 1  -> t=10, P2 DONE
t=10  queue=[P1]                  run P1 for 1  -> t=11, P1 DONE
```

**Gantt chart**

```
| P1  | P2  | P3 | P1  | P4  | P2 | P1 |
0     2     4    5     7     9    10   11
```

**Metrics**

| Process | AT | BT | CT | TAT = CT−AT | WT = TAT−BT | First run | RT |
|---|---|---|---|---|---|---|---|
| P1 | 0 | 5 | 11 | 11 | 6 | 0 | 0 |
| P2 | 1 | 3 | 10 | 9 | 6 | 2 | 1 |
| P3 | 2 | 1 | 5 | 3 | 2 | 4 | 2 |
| P4 | 3 | 2 | 9 | 6 | 4 | 7 | 4 |

* Average TAT = (11+9+3+6)/4 = **7.25**
* Average WT = (6+6+2+4)/4 = **4.5**
* Average RT = (0+1+2+4)/4 = **1.75**
* Slices executed: 7, so **6 context switches** between them.

### 4.5 What a "Turn" Really Costs

Each time the CPU switches from one task to another the OS must:

1. Save registers, program counter, stack pointer (into the PCB/TCB).
2. Update scheduler bookkeeping.
3. Possibly switch address space (page tables, TLB flush or ASID change).
4. Load the next task's state.
5. Suffer **cache and TLB coldness** (the *hidden* and often bigger cost).

```
 Useful work |#######|       |#######|       |#######|
 Switching   |       |///////|       |///////|       |
             run A   cs      run B   cs      run C
```

Utilisation ≈ `q / (q + cs)` (ignoring cache effects). If `q = 4 ms` and `cs = 0.1 ms`, utilisation ≈ 97.6%. If `q = 0.2 ms`, it drops to ≈ 66.7%.

### 4.6 Handling I/O-Bound vs CPU-Bound Tasks

* **CPU-bound** tasks always use their full quantum and get preempted.
* **I/O-bound** tasks usually block before the quantum ends, then rejoin at the tail.

This creates a known unfairness: I/O-bound tasks do not use their whole slice, so they effectively receive less CPU share. Fixes are **virtual round robin** (a priority auxiliary queue for tasks that were blocked), **MLFQ** (multilevel feedback), and **CFS-style** accounting (see section 9).

### 4.7 Is It Starvation-Free?

Yes. Every process in the queue is guaranteed to be served within a bounded number of slices (see section 7), so RR has **no starvation**, unlike static-priority or SJF scheduling.

---

## 5. Kernel Architecture: How RR Really Runs

### 5.1 Components

```
+---------------------------------------------------------------+
|                          USER SPACE                           |
|   +--------+   +--------+   +--------+   +--------+           |
|   |  P1    |   |  P2    |   |  P3    |   |  P4    |           |
|   +---+----+   +---+----+   +---+----+   +---+----+           |
+-------|------------|------------|------------|----------------+
        |  syscalls / interrupts / blocking       |
+-------v------------v------------v------------v----------------+
|                         KERNEL SPACE                          |
|                                                               |
|  +------------------+        +-----------------------------+  |
|  | Timer interrupt  |------->|        SCHEDULER            |  |
|  | (tick, every Δt) |  "q    |  - decrement slice counter  |  |
|  +------------------+ over?" |  - decide: preempt or not   |  |
|                              +--------------+--------------+  |
|                                             |                 |
|                   +-------------------------+-----+           |
|                   |                               |           |
|        +----------v-----------+      +------------v--------+  |
|        |    READY QUEUE       |      |     WAIT QUEUES     |  |
|        | head -> [PCB][PCB].. |<-----| (I/O, locks, sleep) |  |
|        |        ..[PCB] <-tail|      +---------------------+  |
|        +----------+-----------+                              |
|                   | pick head                                |
|        +----------v-----------+                              |
|        |      DISPATCHER      |  save old context            |
|        |  (context switch)    |  load new context            |
|        +----------+-----------+  switch to user mode         |
+-------------------|-------------------------------------------+
                    v
             +-------------+
             |     CPU     |
             +-------------+
```

### 5.2 The Process Control Block (PCB) Relevant Fields

```
+------------------------------+
| PCB / task_struct (excerpt)  |
+------------------------------+
| pid, state                   |   RUNNING / READY / BLOCKED
| saved registers, PC, SP      |
| page table pointer (CR3)     |
| time_slice_remaining         |   <- RR's key field
| total_cpu_time               |
| queue links (next, prev)     |   <- intrusive list pointers
+------------------------------+
```

### 5.3 Process State Diagram

```
             admitted                 dispatch
  NEW  ----------------> READY ----------------------> RUNNING ----> TERMINATED
                          ^  ^                          |  |    exit
                          |  |   quantum expired        |  |
                          |  +--------------------------+  |
                          |        (preempt -> tail)       |
                          |                                | I/O or event wait
                          |                                v
                          +------------------------------ BLOCKED
                                  I/O or event completes
```

### 5.4 The Timer-Interrupt Path

```
  hardware timer fires every tick (e.g., 1 ms)
              |
              v
  interrupt handler: current->slice_left--
              |
      slice_left == 0 ?
         /          \
       no            yes
       |              |
   return to       set NEED_RESCHED flag
   same task            |
                        v
             on return-from-interrupt:
             schedule() -> enqueue current at TAIL,
                           dequeue HEAD, context_switch()
```

In real Linux, `SCHED_RR` (real-time class) works exactly like this: same-priority tasks share the CPU round-robin, default quantum is 100 ms (`/proc/sys/kernel/sched_rr_timeslice_ms`). Normal tasks (`SCHED_OTHER`) use CFS/EEVDF, which is a *fairness-by-virtual-time* descendant of the same idea.

### 5.5 Data Structure Choice

| Structure | Enqueue | Dequeue | Notes |
|---|---|---|---|
| Singly linked list + tail pointer | O(1) | O(1) | Classic textbook |
| Circular doubly-linked list | O(1) | O(1) | Easy removal of a blocked task |
| Ring buffer (array) | O(1) | O(1) | Cache-friendly; needs capacity bound |
| Per-priority array of queues + bitmap | O(1) | O(1) | Linux `SCHED_RR`/`SCHED_FIFO` design |

---

## 6. Choosing the Time Quantum

The quantum `q` is the only tuning knob, and it controls the entire personality of the algorithm.

```
 q -> 0      : approaches "Processor Sharing" (ideal fairness, infinite overhead)
 q small     : snappy response, high context-switch overhead
 q moderate  : good balance (typical 10-100 ms)
 q large     : fewer switches, sluggish response
 q -> infinity: degenerates to FCFS (First Come First Served)
```

### 6.1 Rules of Thumb

* `q` should be **much larger than context-switch time** (commonly `cs ≤ 1%–10%` of `q`).
* About **80% of CPU bursts should be shorter than `q`**, so most tasks finish or block within one slice (a classical guideline).
* Interactive systems: `q` of ~10–100 ms. Servers handling short requests: smaller. Batch systems: larger.

### 6.2 Effect on Metrics (Same Workload, Different `q`)

Workload: three processes arriving at 0 with bursts 24, 3, 3. (Classic example.)

```
q = 4:
| P1 | P2 | P3 | P1 | P1 | P1 | P1 | P1 |
0    4    7    10   14   18   22   26   30
  P2 finishes at 7, P3 at 10, P1 at 30.
  Waiting: P1 = 30-24 = 6, P2 = 7-3 = 4, P3 = 10-3 = 7  -> avg 5.67

q = 100 (≈ FCFS):
| P1                            | P2 | P3 |
0                               24   27   30
  Waiting: P1 = 0, P2 = 24, P3 = 27  -> avg 17
```

Small `q` rescued the short jobs from waiting behind the long one (**anti-convoy effect**).

### 6.3 The Non-Monotonic Truth

Average turnaround time does **not** always improve as `q` shrinks. It tends to be best when most jobs complete within a single quantum, and it can get worse if `q` is smaller than typical bursts (every job is chopped into many slices and all finish near the end together).

```
 Three jobs, each burst 10, all arrive at 0

 q = 1:  all interleave, finish at 28, 29, 30   -> avg TAT 29
 q = 10: run back to back, finish 10, 20, 30    -> avg TAT 20
```

This is the key surprise: for equal-length jobs, **RR with tiny `q` is worse than FCFS** for average turnaround, because nobody finishes early.

---

## 7. Mathematical Properties and Bounds

Let `n` be the number of ready processes, `q` the quantum, `cs` the switch cost.

1. **Maximum wait between turns:** a ready process waits at most `(n − 1)·(q + cs)` before it gets the CPU again.
2. **Response-time bound (for a process arriving into a queue of `n−1` others):** `RT ≤ (n − 1)·q` (plus switch costs).
3. **Number of slices a job needs:** `⌈BT / q⌉`.
4. **Context switches overhead for a job:** about `⌈BT / q⌉ · cs`.
5. **Utilisation:** `U ≈ q / (q + cs)` for CPU-bound loads.
6. **Fairness:** in any window with `n` always-ready CPU-bound tasks, each gets `1/n` of the CPU, within an error of one quantum.
7. **Completion of the last job** (all arrive at 0, total work `W`): `W + (#switches)·cs`. RR never idles the CPU while work exists, so *makespan is unchanged* vs FCFS except for switch overhead.

**Proof sketch of (1).** Between two consecutive turns of process `X`, every other of the `n−1` ready processes can run at most one slice (each goes to the tail behind `X`). So at most `(n−1)` slices of length `≤ q` happen, plus switch costs. ∎

**Processor-sharing view.** The ideal limit (`q → 0`) gives each of `n` jobs a rate `1/n`. A job with burst `B` that always faces `n` competitors completes at about `n·B`. RR approximates this with granularity `q`.

---

## 8. Comparison With Other Schedulers

| Algorithm | Preemptive | Starvation | Avg waiting | Response | Needs burst prediction | Overhead |
|---|---|---|---|---|---|---|
| FCFS | No | No | Poor (convoy) | Poor | No | Lowest |
| SJF | No | Yes (long jobs) | Optimal (non-preemptive) | Medium | **Yes** | Low |
| SRTF | Yes | Yes | Optimal overall | Good | **Yes** | Medium |
| Priority | Either | **Yes** (needs aging) | Depends | Depends | No | Low |
| **Round Robin** | **Yes** | **No** | Medium | **Good** | **No** | Medium (switches) |
| MLFQ | Yes | Mitigated | Good | Good | No (learns) | Medium-high |
| CFS/EEVDF | Yes | No | Good | Good | No | Medium |

**When RR wins:** time-sharing, interactive systems, unknown job lengths, fairness requirement.
**When RR loses:** batch jobs of equal length (turnaround), hard real-time with distinct deadlines (use EDF/RM), workloads with extreme context-switch cost.

---

## 9. Variants of Round Robin

### 9.1 Weighted Round Robin (WRR)

Participant `i` has weight `wᵢ`; it receives `wᵢ` turns per cycle.

```
 weights: A=3, B=1, C=1
 naive WRR sequence per cycle:  A A A B C
```

Weakness: **burstiness**. `A` gets three consecutive turns, which hurts latency for B and C. See *Smooth WRR* below.

### 9.2 Smooth Weighted Round Robin (nginx algorithm)

Interleaves selections smoothly. Each peer has `weight` (static) and `current` (dynamic). On every pick:

```
 1. for each peer:  current += weight
 2. chosen = peer with max current
 3. chosen.current -= total_weight
```

Example, weights A=5, B=1, C=1 (total 7):

```
 step | current after add (A,B,C) | chosen | current after subtract
 -----+---------------------------+--------+------------------------
   1  |   5,  1,  1               |   A    |  -2,  1,  1
   2  |   3,  2,  2               |   A    |  -4,  2,  2
   3  |   1,  3,  3               |   B    |   1, -4,  3
   4  |   6, -3,  4               |   A    |  -1, -3,  4
   5  |   4, -2,  5               |   C    |   4, -2, -2
   6  |   9, -1, -1               |   A    |   2, -1, -1
   7  |   7,  0,  0               |   A    |   0,  0,  0   (state resets)

 sequence: A A B A C A A   (instead of A A A A A B C)
```

Properties: exact proportionality over each cycle of `total_weight` picks, state returns to zero after a full cycle, and picks are spread out.

### 9.3 Deficit Round Robin (DRR) — for variable-size units

Used for packet scheduling where "turn = one packet" would be unfair if packet sizes differ.

```
 each queue i has:  quantum Qᵢ (bytes added per round), deficit Dᵢ (starts 0)

 each round, for each non-empty queue i:
     Dᵢ += Qᵢ
     while queue not empty and head_packet_size <= Dᵢ:
         send head packet;  Dᵢ -= size
     if queue becomes empty: Dᵢ = 0     (no hoarding credit)
```

DRR gives O(1) work per packet and byte-fair sharing.

### 9.4 Priority + Round Robin

Multiple priority levels; **strict priority between levels, round robin within a level.** This is exactly POSIX/Linux `SCHED_RR`.

```
 prio 99: [A][B]   <- RR among A,B
 prio 50: [C][D][E]
 prio  1: [F]
 Lower levels run only when all higher levels are empty/blocked.
```

### 9.5 Multilevel Feedback Queue (MLFQ)

```
  Q0 (q=8)  --- uses full slice? --> demote
  Q1 (q=16) --- uses full slice? --> demote
  Q2 (FCFS)
  I/O-bound tasks stay high; CPU hogs sink. Periodic boost prevents starvation.
```

RR is the engine inside each level.

### 9.6 Virtual Round Robin

An auxiliary queue holds processes that blocked mid-quantum; when they return they get priority and only the *unused remainder* of the quantum. Fixes the I/O-bound unfairness.

### 9.7 Stride / Lottery / CFS (Relatives)

* **Stride scheduling:** deterministic proportional share; each task has `stride = BIG / tickets`, always run the lowest `pass` value, then `pass += stride`.
* **Lottery:** probabilistic proportional share.
* **CFS/EEVDF:** run the task with the smallest *virtual runtime*; conceptually "RR with infinitely small `q` and weights".

---
## 10. Round Robin Load Balancing

### 10.1 The Idea

A load balancer holds a list of backends and a cursor. Each incoming request goes to `backends[cursor % n]`, then the cursor advances.

```
                         +-----------+
   Clients               |   LOAD    |             Backends
 +--------+   req 1      | BALANCER  |  ------->  +-----------+
 | client |  --------->  |           |            |  server 1 |
 +--------+   req 2      |  cursor   |  ------->  +-----------+
 +--------+  --------->  |  i = 0..  |            |  server 2 |
 | client |   req 3      |  % n      |  ------->  +-----------+
 +--------+  --------->  |           |            |  server 3 |
              req 4      +-----------+  ------->  +-----------+
             ---------->                 (wraps)  server 1 again
```

Pick sequence for 3 servers: `s1 s2 s3 s1 s2 s3 s1 ...`

### 10.2 Architecture in a Real Deployment

```
                        Internet
                           |
                  +--------v---------+
                  |   DNS / Anycast  |
                  +--------+---------+
                           |
                  +--------v---------+
                  |   L4/L7 Proxy    |   <- round robin lives here
                  |  (nginx/Envoy/   |
                  |   HAProxy)       |
                  |                  |
                  |  +------------+  |
                  |  | health     |  |   removes dead backends
                  |  | checker    |  |   from the rotation
                  |  +------------+  |
                  +---+-----+-----+--+
                      |     |     |
               +------v+ +--v----+ +v------+
               |app #1 | |app #2 | |app #3 |
               +-------+ +-------+ +-------+
```

### 10.3 Concurrency Design

A shared cursor must be updated safely.

| Approach | Cost | Notes |
|---|---|---|
| Mutex around cursor | Lock contention | Simple, fine at low QPS |
| **Atomic fetch-add** | One RMW instruction | Used in the plain RR code below |
| Per-thread/per-core cursor | No sharing | Distribution is only approximately even; random start offset avoids all threads hitting backend 0 first |

Key detail: `fetch_add` returns the *previous* value, so the first pick uses index 0. Use `counter % n` **after** the increment is atomic; do not read-then-write.

### 10.4 Weaknesses of Plain RR

1. **Ignores heterogeneity.** A slow or small server gets the same share as a fast one. Fix: weights.
2. **Ignores request cost.** Heavy requests may pile on one node by chance. Fix: least-connections, least-loaded, or power-of-two-choices.
3. **Ignores health.** A dead server still receives its share until removed. Fix: health checks, outlier ejection.
4. **No affinity.** Consecutive requests of one user hit different servers. Fix: sticky sessions, consistent hashing.
5. **Synchronisation (phase-lock) hazard.** If traffic has a periodic pattern that matches `n` (for example, every 3rd request is an expensive one and `n = 3`), one server receives *all* expensive requests.
6. **Cursor reset on changes.** When the server list changes, naive modulo causes reshuffle; keep the cursor and re-mod, or use a persistent iterator.

### 10.5 DNS Round Robin

A DNS name returns several A/AAAA records in rotating order:

```
 query 1:  example.com -> [10.0.0.1, 10.0.0.2, 10.0.0.3]
 query 2:  example.com -> [10.0.0.2, 10.0.0.3, 10.0.0.1]
 query 3:  example.com -> [10.0.0.3, 10.0.0.1, 10.0.0.2]
```

Limits: resolvers and OS stub caches hold answers for the TTL, so one client keeps hitting the same IP; large resolvers aggregate thousands of users behind one cache hit; there is no health awareness unless records are removed; and clients may reorder results (RFC 6724 address selection). It is coarse, cheap, global-scale distribution, not precise balancing.

### 10.6 Comparison With Other Balancing Algorithms

| Algorithm | State | Handles uneven servers | Handles uneven requests | Affinity |
|---|---|---|---|---|
| **Round robin** | 1 counter | No | No | No |
| **Weighted RR** | counter + weights | Yes | No | No |
| Random | none | No (on average even) | No | No |
| Least connections | per-server counter | Partly | **Yes** | No |
| Power of two choices | per-server load | Partly | **Yes** (near-optimal) | No |
| IP/hash | none | No | No | **Yes** |
| Consistent hashing | ring | Via vnodes | No | **Yes** (stable under changes) |

### 10.7 Weighted Variants for Load Balancers

* **Naive WRR:** expand each server `w` times in the list. Bursty (`A A A A A B C`).
* **Smooth WRR** (section 9.2): the same proportions, interleaved (`A A B A C A A`). This is what nginx uses. Implemented in section 14.
* **Dynamic weights:** weights lowered when a backend shows errors or slow latency (nginx `effective_weight`, Envoy slow-start).

---

## 11. Round Robin in Networking and Hardware

### 11.1 Packet Scheduling Architecture

A router output port holds several queues (per flow or per class). A scheduler picks which queue sends next.

```
    flows / classes                    output link
  +-----------------+
  | Q1: p p p       |--+
  +-----------------+  |   +-----------+
  | Q2: p           |--+-->| ROUND     |---> [ packet stream ]
  +-----------------+  |   | ROBIN /   |
  | Q3: p p p p p   |--+   | DRR       |
  +-----------------+      +-----------+
   one pointer cycles Q1 -> Q2 -> Q3 -> Q1 ...
```

* **Packet-by-packet RR**: fair in *packets*, unfair in *bytes* if sizes differ (a flow with 1500-byte packets beats one with 64-byte packets).
* **Deficit Round Robin** (section 9.3) fixes that using byte credits.
* **Weighted Fair Queueing** is the finer-grained but costlier cousin (`O(log n)` per packet).

### 11.2 Hardware Arbiter (Bus / Memory Controller / NoC)

Several requesters `R0..R3` compete for one resource. A **round-robin arbiter** guarantees nobody is starved by making the last winner the lowest priority next time.

```
   requests          +-----------------------+        grant
   R0 ------------>  |                       |  -----> G0
   R1 ------------>  |  Rotating-priority    |  -----> G1
   R2 ------------>  |  arbiter              |  -----> G2
   R3 ------------>  |  (pointer = last win) |  -----> G3
                     +-----------+-----------+
                                 ^
                        priority pointer
```

Example: pointer after R1 won = R2 has the highest priority next.

```
 requests: R0 R1 R2 R3 all asserted
 cycle 1: pointer=0 -> grant R0   pointer -> 1
 cycle 2: pointer=1 -> grant R1   pointer -> 2
 cycle 3: pointer=2 -> grant R2   pointer -> 3
 cycle 4: pointer=3 -> grant R3   pointer -> 0
 If only R0 and R2 request while pointer=1: scan 1,2 -> grant R2 (skip idle R1)
```

### 11.3 Other Network Uses

* **Token ring / TDMA:** stations transmit in cyclic slots.
* **Link aggregation / ECMP:** per-packet round robin across links (can reorder packets, so flow-hash is usually preferred).
* **Message queues:** competing consumers receive messages in rotation (RabbitMQ round-robin dispatch; Kafka's sticky/round-robin partitioner for keyless records).
* **Kubernetes kube-proxy (iptables/IPVS `rr`)**: backend pods selected in rotation (iptables mode actually uses random probabilities; IPVS offers `rr`, `wrr`, `lc`, and more).

---

## 12. Round-Robin Tournaments

Here "round robin" means **every competitor plays every other competitor** (single or double).

### 12.1 Counting

* Single round robin with `n` teams: matches = `n(n−1)/2`.
* Double round robin (home and away): `n(n−1)`.
* Rounds: `n−1` if `n` is even; `n` if `n` is odd (one team rests each round, via a *bye*).
* Matches per round: `⌊n/2⌋`.

| Teams | Matches | Rounds |
|---|---|---|
| 4 | 6 | 3 |
| 5 | 10 | 5 (with byes) |
| 8 | 28 | 7 |
| 20 (league) | 190 single, 380 double | 19 / 38 |

### 12.2 The Circle (Berger) Method

Fix one team, rotate the others around a circle each round, and pair across the circle.

```
 Round 1:         Round 2 (rotate):    Round 3 (rotate):

   A   B   C        A   D   B            A   C   D
   |   |   |        |   |   |            |   |   |
   D   E   F        E   F   C ...        (and so on)
```

Using 4 teams (A fixed; B, C, D rotate):

```
 positions:  0 1        pairs are (i, n-1-i)
             3 2
 Round 1:   A B   ->  A-D , B-C
            D C
 Round 2:   A D   ->  A-C , D-B
            C B
 Round 3:   A C   ->  A-B , C-D
            B D
```

After `n−1` rotations every pair has met exactly once. Odd `n`: add a dummy "BYE" team; whoever faces it rests.

### 12.3 Properties and Design Concerns

* **Fairness:** each team plays everyone once, so strength of schedule is equal at the end, but not mid-season.
* **Home/away balance:** the plain circle method can give long home or away streaks; sports leagues post-process (break minimisation) so teams alternate as much as possible. This is the "Traveling Tournament Problem", NP-hard in general.
* **Ranking:** points, head-to-head tie-breaks, goal difference. Ties are common; plan tie-break rules in advance.
* **Cost:** `O(n²)` matches, which is why large events use group stages or Swiss/knockout formats.

---

## 13. Implementations: CPU Scheduler

All three programs implement the same preemptive Round Robin simulator with the same tie rule and the same workload from section 4.4 (`q = 2`). They were compiled and run, and all three print identical results.

### 13.1 Design (ASCII)

```
        input: processes[], quantum q
                  |
                  v
   +-----------------------------+
   | sort indices by arrival     |   (stable)
   +--------------+--------------+
                  v
   +-----------------------------+      +--------------------+
   |  loop until all done        |      | clock t            |
   |   1. admit arrivals <= t    |<---->| ready queue (FIFO) |
   |   2. queue empty? t = next  |      | gantt log          |
   |      arrival, continue      |      +--------------------+
   |   3. pop head, record start |
   |   4. run = min(q, remaining)|
   |   5. t += run               |
   |   6. admit arrivals <= t    |   <- arrivals BEFORE the preempted job
   |   7. remaining>0 ? push tail|
   |      : set completion       |
   +--------------+--------------+
                  v
        gantt chart + TAT/WT/RT
```

Complexity: each slice is `O(1)`; the number of slices is `Σ⌈BTᵢ/q⌉`; sorting is `O(n log n)`. Memory is `O(n)`.

Expected output (identical in all three languages):

```
Gantt:
[0-2 P1] [2-4 P2] [4-5 P3] [5-7 P1] [7-9 P4] [9-10 P2] [10-11 P1]

PID  AT  BT  CT  TAT  WT  RT
P1    0   5  11   11   6   0
P2    1   3  10    9   6   1
P3    2   1   5    3   2   2
P4    3   2   9    6   4   4

Avg TAT=7.25  Avg WT=4.50  Avg RT=1.75  switches=6
```

### 13.2 Go (`main.go`, Go 1.21+ for built-in `min`)

```go
package main

import (
	"errors"
	"fmt"
	"sort"
)

type Process struct {
	PID        string
	Arrival    int
	Burst      int
	Remaining  int
	Start      int
	Completion int
	Started    bool
}

type Slice struct {
	PID      string
	From, To int
}

// RoundRobin simulates preemptive RR. Input is not modified.
// Tie rule: a process arriving exactly when a quantum ends is queued
// BEFORE the preempted process.
func RoundRobin(input []Process, q int) ([]Slice, []Process, error) {
	if q <= 0 {
		return nil, nil, errors.New("quantum must be > 0")
	}
	ps := make([]Process, len(input))
	copy(ps, input)
	for i := range ps {
		if ps[i].Burst <= 0 {
			return nil, nil, fmt.Errorf("process %s: burst must be > 0", ps[i].PID)
		}
		ps[i].Remaining = ps[i].Burst
	}

	// Indices sorted by arrival (stable keeps input order for ties).
	order := make([]int, len(ps))
	for i := range order {
		order[i] = i
	}
	sort.SliceStable(order, func(a, b int) bool {
		return ps[order[a]].Arrival < ps[order[b]].Arrival
	})

	var (
		queue []int // ready queue of indices into ps
		next  int   // next index into order to admit
		t     int   // simulated clock
		done  int
		gantt []Slice
	)
	admit := func() {
		for next < len(order) && ps[order[next]].Arrival <= t {
			queue = append(queue, order[next])
			next++
		}
	}

	for done < len(ps) {
		admit()
		if len(queue) == 0 { // CPU idle: jump to next arrival
			t = ps[order[next]].Arrival
			continue
		}
		i := queue[0]
		queue = queue[1:]
		p := &ps[i]

		if !p.Started {
			p.Started, p.Start = true, t
		}
		run := min(q, p.Remaining)
		gantt = append(gantt, Slice{p.PID, t, t + run})
		t += run
		p.Remaining -= run

		admit() // arrivals during/at end of the slice go first
		if p.Remaining > 0 {
			queue = append(queue, i) // back of the line
		} else {
			p.Completion = t
			done++
		}
	}
	return gantt, ps, nil
}

func main() {
	procs := []Process{
		{PID: "P1", Arrival: 0, Burst: 5},
		{PID: "P2", Arrival: 1, Burst: 3},
		{PID: "P3", Arrival: 2, Burst: 1},
		{PID: "P4", Arrival: 3, Burst: 2},
	}
	gantt, res, err := RoundRobin(procs, 2)
	if err != nil {
		panic(err)
	}

	fmt.Println("Gantt:")
	for _, s := range gantt {
		fmt.Printf("[%d-%d %s] ", s.From, s.To, s.PID)
	}
	fmt.Println()

	var sumTAT, sumWT, sumRT float64
	fmt.Println("\nPID  AT  BT  CT  TAT  WT  RT")
	for _, p := range res {
		tat := p.Completion - p.Arrival
		wt := tat - p.Burst
		rt := p.Start - p.Arrival
		sumTAT += float64(tat)
		sumWT += float64(wt)
		sumRT += float64(rt)
		fmt.Printf("%-4s %2d  %2d  %2d  %3d  %2d  %2d\n",
			p.PID, p.Arrival, p.Burst, p.Completion, tat, wt, rt)
	}
	n := float64(len(res))
	fmt.Printf("\nAvg TAT=%.2f  Avg WT=%.2f  Avg RT=%.2f  switches=%d\n",
		sumTAT/n, sumWT/n, sumRT/n, len(gantt)-1)
}
```

### 13.3 C (`rr_cpu.c`, build: `gcc -std=c11 -Wall -Wextra -O2 rr_cpu.c -o rr`)

The ring buffer needs capacity `n` only, because a process is in the queue at most once.

```c
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    const char *pid;
    int arrival, burst, remaining;
    int start, completion;
    int started;
} Process;

/* Fixed-capacity ring buffer. A process is in the queue at most once,
 * so capacity == number of processes is always enough. */
typedef struct {
    int *buf;
    size_t cap, head, len;
} Queue;

static int q_init(Queue *q, size_t cap) {
    q->buf = malloc(cap * sizeof *q->buf);
    q->cap = cap; q->head = q->len = 0;
    return q->buf != NULL;
}
static void q_free(Queue *q) { free(q->buf); }
static void q_push(Queue *q, int v) { q->buf[(q->head + q->len++) % q->cap] = v; }
static int  q_pop(Queue *q) {
    int v = q->buf[q->head];
    q->head = (q->head + 1) % q->cap;
    q->len--;
    return v;
}

typedef struct { const char *pid; int from, to; } Slice;

/* Returns number of slices written to gantt (capacity gantt_cap), or -1 on error. */
static int round_robin(Process *ps, int n, int quantum, Slice *gantt, int gantt_cap) {
    if (quantum <= 0 || n <= 0) return -1;

    int *order = malloc((size_t)n * sizeof *order);
    Queue queue;
    if (!order || !q_init(&queue, (size_t)n)) { free(order); return -1; }

    for (int i = 0; i < n; i++) {
        if (ps[i].burst <= 0) { free(order); q_free(&queue); return -1; }
        ps[i].remaining = ps[i].burst;
        ps[i].started = 0;
        order[i] = i;
    }
    /* stable insertion sort by arrival */
    for (int i = 1; i < n; i++) {
        int key = order[i], j = i - 1;
        while (j >= 0 && ps[order[j]].arrival > ps[key].arrival) {
            order[j + 1] = order[j];
            j--;
        }
        order[j + 1] = key;
    }

    int next = 0, t = 0, done = 0, ng = 0;
    while (done < n) {
        while (next < n && ps[order[next]].arrival <= t) q_push(&queue, order[next++]);
        if (queue.len == 0) { t = ps[order[next]].arrival; continue; } /* idle */

        int i = q_pop(&queue);
        Process *p = &ps[i];
        if (!p->started) { p->started = 1; p->start = t; }

        int run = p->remaining < quantum ? p->remaining : quantum;
        if (ng < gantt_cap) gantt[ng++] = (Slice){ p->pid, t, t + run };
        t += run;
        p->remaining -= run;

        while (next < n && ps[order[next]].arrival <= t) q_push(&queue, order[next++]);
        if (p->remaining > 0) q_push(&queue, i);
        else { p->completion = t; done++; }
    }
    free(order);
    q_free(&queue);
    return ng;
}

int main(void) {
    Process ps[] = {
        {"P1", 0, 5, 0, 0, 0, 0},
        {"P2", 1, 3, 0, 0, 0, 0},
        {"P3", 2, 1, 0, 0, 0, 0},
        {"P4", 3, 2, 0, 0, 0, 0},
    };
    int n = (int)(sizeof ps / sizeof ps[0]);
    Slice gantt[64];

    int ng = round_robin(ps, n, 2, gantt, 64);
    if (ng < 0) { fprintf(stderr, "invalid input\n"); return 1; }

    puts("Gantt:");
    for (int i = 0; i < ng; i++) printf("[%d-%d %s] ", gantt[i].from, gantt[i].to, gantt[i].pid);

    puts("\n\nPID  AT  BT  CT  TAT  WT  RT");
    double s_tat = 0, s_wt = 0, s_rt = 0;
    for (int i = 0; i < n; i++) {
        int tat = ps[i].completion - ps[i].arrival;
        int wt  = tat - ps[i].burst;
        int rt  = ps[i].start - ps[i].arrival;
        s_tat += tat; s_wt += wt; s_rt += rt;
        printf("%-4s %2d  %2d  %2d  %3d  %2d  %2d\n",
               ps[i].pid, ps[i].arrival, ps[i].burst, ps[i].completion, tat, wt, rt);
    }
    printf("\nAvg TAT=%.2f  Avg WT=%.2f  Avg RT=%.2f  switches=%d\n",
           s_tat / n, s_wt / n, s_rt / n, ng - 1);
    return 0;
}
```

### 13.4 Rust (`main.rs`, build: `rustc -O main.rs`)

```rust
use std::collections::VecDeque;

#[derive(Clone, Debug)]
struct Process {
    pid: &'static str,
    arrival: u32,
    burst: u32,
    remaining: u32,
    start: Option<u32>,
    completion: u32,
}

impl Process {
    fn new(pid: &'static str, arrival: u32, burst: u32) -> Self {
        Self { pid, arrival, burst, remaining: burst, start: None, completion: 0 }
    }
}

/// Move every process with arrival <= t from the sorted `order` list into the queue.
fn admit(ps: &[Process], order: &[usize], next: &mut usize, t: u32, queue: &mut VecDeque<usize>) {
    while *next < order.len() && ps[order[*next]].arrival <= t {
        queue.push_back(order[*next]);
        *next += 1;
    }
}

/// Returns (gantt, results). Tie rule: new arrivals are queued before the preempted process.
fn round_robin(input: &[Process], q: u32) -> Result<(Vec<(&'static str, u32, u32)>, Vec<Process>), String> {
    if q == 0 {
        return Err("quantum must be > 0".into());
    }
    let mut ps: Vec<Process> = input.to_vec();
    for p in ps.iter_mut() {
        if p.burst == 0 {
            return Err(format!("process {}: burst must be > 0", p.pid));
        }
        p.remaining = p.burst;
        p.start = None;
    }

    let mut order: Vec<usize> = (0..ps.len()).collect();
    order.sort_by_key(|&i| ps[i].arrival); // stable sort

    let mut queue: VecDeque<usize> = VecDeque::new();
    let (mut next, mut t, mut done) = (0usize, 0u32, 0usize);
    let mut gantt = Vec::new();

    while done < ps.len() {
        admit(&ps, &order, &mut next, t, &mut queue);
        let i = match queue.pop_front() {
            Some(i) => i,
            None => {
                t = ps[order[next]].arrival; // idle: jump ahead
                continue;
            }
        };
        if ps[i].start.is_none() {
            ps[i].start = Some(t);
        }
        let run = q.min(ps[i].remaining);
        gantt.push((ps[i].pid, t, t + run));
        t += run;
        ps[i].remaining -= run;

        admit(&ps, &order, &mut next, t, &mut queue);
        if ps[i].remaining > 0 {
            queue.push_back(i);
        } else {
            ps[i].completion = t;
            done += 1;
        }
    }
    Ok((gantt, ps))
}

fn main() {
    let procs = vec![
        Process::new("P1", 0, 5),
        Process::new("P2", 1, 3),
        Process::new("P3", 2, 1),
        Process::new("P4", 3, 2),
    ];
    let (gantt, res) = round_robin(&procs, 2).expect("invalid input");

    println!("Gantt:");
    for (pid, from, to) in &gantt {
        print!("[{}-{} {}] ", from, to, pid);
    }
    println!("\n\nPID  AT  BT  CT  TAT  WT  RT");
    let (mut s_tat, mut s_wt, mut s_rt) = (0.0, 0.0, 0.0);
    for p in &res {
        let tat = p.completion - p.arrival;
        let wt = tat - p.burst;
        let rt = p.start.unwrap() - p.arrival;
        s_tat += tat as f64;
        s_wt += wt as f64;
        s_rt += rt as f64;
        println!("{:<4} {:>2}  {:>2}  {:>2}  {:>3}  {:>2}  {:>2}", p.pid, p.arrival, p.burst, p.completion, tat, wt, rt);
    }
    let n = res.len() as f64;
    println!(
        "\nAvg TAT={:.2}  Avg WT={:.2}  Avg RT={:.2}  switches={}",
        s_tat / n, s_wt / n, s_rt / n, gantt.len() - 1
    );
}
```

### 13.5 Language Notes

| Topic | Go | C | Rust |
|---|---|---|---|
| Ready queue | slice used as FIFO (`queue[1:]`) | hand-written ring buffer | `VecDeque` |
| Memory safety | GC, bounds-checked | manual `malloc/free`, check every path | ownership + bounds checks, no `unsafe` |
| Error handling | `error` return | `-1` return code | `Result<_, String>` |
| Stable sort | `sort.SliceStable` | insertion sort | `sort_by_key` (stable) |

Extending the simulator: add I/O bursts (a process list of CPU and I/O phases and a wait queue), context-switch cost (`t += cs` between different processes), and priority levels (an array of queues, always pop the highest non-empty).

---

## 14. Implementations: Load Balancer

Two selectors per language: **plain RR** (atomic counter, lock-free) and **smooth weighted RR** (nginx algorithm, mutex in Go/Rust; single-thread in C, wrap it in a mutex to share). Each program also runs a concurrency test: 8 threads x 1000 picks over 4 backends must give exactly 2000 each.

### 14.1 Architecture of the Selector (ASCII)

```
   request threads                          selector
  +-----------+                       +--------------------+
  | thread 1  |--\                    | PLAIN RR           |
  +-----------+   \   Next()          |  counter (atomic)  |
  | thread 2  |----->-----------------|  i = fetch_add(1)  |--> backends[i % n]
  +-----------+   /                   +--------------------+
  | thread N  |--/
  +-----------+                       +--------------------+
                                      | SMOOTH WRR         |
                                      |  lock               |
                                      |  cur[i] += w[i]    |
                                      |  pick max cur      |--> peer
                                      |  cur[pick] -= Σw   |
                                      |  unlock            |
                                      +--------------------+
```

Expected output (plain RR then smooth WRR with weights A=5, B=1, C=1; the second 7-pick cycle repeats the first):

```
plain RR   : s1 s2 s3 s1 s2 s3 s1
smooth WRR : A A B A C A A A A B A C A A
concurrent : 2000 for each of a, b, c, d
```

### 14.2 Go

```go
package main

import (
	"errors"
	"fmt"
	"sync"
	"sync/atomic"
)

// ---------- Plain round robin (lock-free) ----------

type RoundRobin struct {
	backends []string
	counter  atomic.Uint64
}

func NewRoundRobin(backends []string) (*RoundRobin, error) {
	if len(backends) == 0 {
		return nil, errors.New("no backends")
	}
	return &RoundRobin{backends: append([]string(nil), backends...)}, nil
}

// Next is safe for concurrent use. Add(1)-1 returns the previous value,
// so the sequence starts at index 0. uint64 wrap-around is harmless in practice
// (2^64 picks) and, for non-power-of-two n, would only cause a one-time skip.
func (r *RoundRobin) Next() string {
	i := r.counter.Add(1) - 1
	return r.backends[i%uint64(len(r.backends))]
}

// ---------- Smooth Weighted Round Robin (nginx) ----------

type peer struct {
	name    string
	weight  int
	current int
}

type SmoothWRR struct {
	mu    sync.Mutex
	peers []*peer
	total int
}

func NewSmoothWRR(weights map[string]int, order []string) (*SmoothWRR, error) {
	s := &SmoothWRR{}
	for _, name := range order { // explicit order => deterministic output
		w, ok := weights[name]
		if !ok || w <= 0 {
			return nil, fmt.Errorf("invalid weight for %q", name)
		}
		s.peers = append(s.peers, &peer{name: name, weight: w})
		s.total += w
	}
	if len(s.peers) == 0 {
		return nil, errors.New("no backends")
	}
	return s, nil
}

func (s *SmoothWRR) Next() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	var best *peer
	for _, p := range s.peers {
		p.current += p.weight
		if best == nil || p.current > best.current { // strict > : first max wins
			best = p
		}
	}
	best.current -= s.total
	return best.name
}

func main() {
	rr, _ := NewRoundRobin([]string{"s1", "s2", "s3"})
	fmt.Print("plain RR : ")
	for i := 0; i < 7; i++ {
		fmt.Print(rr.Next(), " ")
	}
	fmt.Println()

	w, _ := NewSmoothWRR(map[string]int{"A": 5, "B": 1, "C": 1}, []string{"A", "B", "C"})
	fmt.Print("smooth WRR: ")
	for i := 0; i < 14; i++ {
		fmt.Print(w.Next(), " ")
	}
	fmt.Println()

	// Concurrency check: 8 goroutines x 1000 picks across 4 backends must split evenly.
	rr4, _ := NewRoundRobin([]string{"a", "b", "c", "d"})
	var wg sync.WaitGroup
	var mu sync.Mutex
	counts := map[string]int{}
	for g := 0; g < 8; g++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			local := map[string]int{}
			for i := 0; i < 1000; i++ {
				local[rr4.Next()]++
			}
			mu.Lock()
			for k, v := range local {
				counts[k] += v
			}
			mu.Unlock()
		}()
	}
	wg.Wait()
	fmt.Println("concurrent:", counts)
}
```

### 14.3 C (C11 with `<stdatomic.h>` and `<threads.h>`, build: `gcc -std=c11 -O2 rr_lb.c -o lb`)

```c
#include <stdio.h>
#include <stdlib.h>
#include <stdatomic.h>
#include <threads.h>

/* ---------- plain round robin: one atomic counter ---------- */
typedef struct {
    const char **backends;
    size_t n;
    atomic_size_t counter;
} RoundRobin;

static void rr_init(RoundRobin *r, const char **b, size_t n) {
    r->backends = b;
    r->n = n;
    atomic_init(&r->counter, 0);
}
static const char *rr_next(RoundRobin *r) {
    size_t i = atomic_fetch_add_explicit(&r->counter, 1, memory_order_relaxed);
    return r->backends[i % r->n];
}

/* ---------- smooth weighted round robin (single-threaded; wrap in a mutex to share) ---------- */
typedef struct { const char *name; int weight; int current; } Peer;
typedef struct { Peer *peers; size_t n; int total; } SmoothWRR;

static void swrr_init(SmoothWRR *s, Peer *peers, size_t n) {
    s->peers = peers; s->n = n; s->total = 0;
    for (size_t i = 0; i < n; i++) { peers[i].current = 0; s->total += peers[i].weight; }
}
static const char *swrr_next(SmoothWRR *s) {
    Peer *best = NULL;
    for (size_t i = 0; i < s->n; i++) {
        s->peers[i].current += s->peers[i].weight;
        if (!best || s->peers[i].current > best->current) best = &s->peers[i];
    }
    best->current -= s->total;
    return best->name;
}

/* ---------- tiny concurrency test ---------- */
static const char *names4[] = {"a", "b", "c", "d"};
static RoundRobin shared;
static atomic_int hits[4];

static int worker(void *arg) {
    (void)arg;
    for (int i = 0; i < 1000; i++) {
        const char *s = rr_next(&shared);
        atomic_fetch_add(&hits[s[0] - 'a'], 1);
    }
    return 0;
}

int main(void) {
    const char *b[] = {"s1", "s2", "s3"};
    RoundRobin rr;
    rr_init(&rr, b, 3);
    printf("plain RR   : ");
    for (int i = 0; i < 7; i++) printf("%s ", rr_next(&rr));
    printf("\n");

    Peer peers[] = {{"A", 5, 0}, {"B", 1, 0}, {"C", 1, 0}};
    SmoothWRR w;
    swrr_init(&w, peers, 3);
    printf("smooth WRR : ");
    for (int i = 0; i < 14; i++) printf("%s ", swrr_next(&w));
    printf("\n");

    rr_init(&shared, names4, 4);
    thrd_t th[8];
    for (int i = 0; i < 8; i++) thrd_create(&th[i], worker, NULL);
    for (int i = 0; i < 8; i++) thrd_join(th[i], NULL);
    printf("concurrent : [%d %d %d %d]\n", atomic_load(&hits[0]), atomic_load(&hits[1]),
           atomic_load(&hits[2]), atomic_load(&hits[3]));
    return 0;
}
```

### 14.4 Rust

```rust
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Plain round robin; lock-free and thread-safe.
struct RoundRobin {
    backends: Vec<String>,
    counter: AtomicUsize,
}

impl RoundRobin {
    fn new(backends: Vec<String>) -> Option<Self> {
        if backends.is_empty() {
            None
        } else {
            Some(Self { backends, counter: AtomicUsize::new(0) })
        }
    }

    fn next(&self) -> &str {
        // Relaxed suffices: we need atomicity of the increment, not ordering of other memory.
        let i = self.counter.fetch_add(1, Ordering::Relaxed);
        &self.backends[i % self.backends.len()]
    }
}

struct Peer {
    name: String,
    weight: i64,
    current: i64,
}

/// Smooth weighted round robin (nginx algorithm), guarded by a Mutex.
struct SmoothWrr {
    peers: Mutex<Vec<Peer>>,
    total: i64,
}

impl SmoothWrr {
    fn new(items: &[(&str, i64)]) -> Option<Self> {
        if items.is_empty() || items.iter().any(|&(_, w)| w <= 0) {
            return None;
        }
        let total = items.iter().map(|&(_, w)| w).sum();
        let peers = items
            .iter()
            .map(|&(n, w)| Peer { name: n.to_string(), weight: w, current: 0 })
            .collect();
        Some(Self { peers: Mutex::new(peers), total })
    }

    fn next(&self) -> String {
        let mut peers = self.peers.lock().unwrap();
        let mut best = 0usize;
        for i in 0..peers.len() {
            peers[i].current += peers[i].weight;
            if peers[i].current > peers[best].current {
                best = i; // strict >: first maximum wins
            }
        }
        peers[best].current -= self.total;
        peers[best].name.clone()
    }
}

fn main() {
    let rr = RoundRobin::new(vec!["s1".into(), "s2".into(), "s3".into()]).unwrap();
    print!("plain RR   : ");
    for _ in 0..7 {
        print!("{} ", rr.next());
    }
    println!();

    let w = SmoothWrr::new(&[("A", 5), ("B", 1), ("C", 1)]).unwrap();
    print!("smooth WRR : ");
    for _ in 0..14 {
        print!("{} ", w.next());
    }
    println!();

    // Concurrency check: 8 threads x 1000 picks over 4 backends => 2000 each.
    let rr4 = Arc::new(RoundRobin::new(vec!["a".into(), "b".into(), "c".into(), "d".into()]).unwrap());
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let rr = Arc::clone(&rr4);
            thread::spawn(move || {
                let mut local = [0usize; 4];
                for _ in 0..1000 {
                    let idx = (rr.next().as_bytes()[0] - b'a') as usize;
                    local[idx] += 1;
                }
                local
            })
        })
        .collect();
    let mut totals = [0usize; 4];
    for h in handles {
        let l = h.join().unwrap();
        for i in 0..4 {
            totals[i] += l[i];
        }
    }
    println!("concurrent : {:?}", totals);
}
```

### 14.5 Production Hardening Checklist

* **Health checks:** skip unhealthy backends (active probes plus passive error counting), and re-add them gradually (slow start).
* **Membership changes:** swap in an immutable snapshot (`Arc`/atomic pointer) so pickers never see a half-updated list.
* **Start offset:** initialise the counter randomly per process so many balancers do not all start at backend 0.
* **Retries:** on failure, pick the *next* backend, not the same one.
* **Metrics:** per-backend request counts, to verify the split.
* **Scaling:** when one atomic counter becomes a hot cache line (very high QPS), use per-core counters or sharded selectors.

---

## 15. Implementation: Tournament Scheduler (Go)

Circle method from section 12.2. Verified to produce exactly `n(n−1)/2` matches, all distinct, for both even and odd `n`.

```go
package main

import "fmt"

// Schedule builds a single round-robin tournament with the circle method.
// n teams (n even) => n-1 rounds of n/2 matches. Odd n gets a BYE slot.
// Team ts[0] stays fixed; all others rotate one step per round.
func Schedule(teams []string) [][][2]string {
	ts := append([]string(nil), teams...)
	if len(ts)%2 == 1 {
		ts = append(ts, "BYE")
	}
	n := len(ts)
	rounds := make([][][2]string, 0, n-1)

	for r := 0; r < n-1; r++ {
		var matches [][2]string
		for i := 0; i < n/2; i++ {
			a, b := ts[i], ts[n-1-i]
			if a == "BYE" || b == "BYE" {
				continue // that team rests this round
			}
			matches = append(matches, [2]string{a, b})
		}
		rounds = append(rounds, matches)

		// rotate positions 1..n-1 clockwise by one
		last := ts[n-1]
		copy(ts[2:], ts[1:n-1])
		ts[1] = last
	}
	return rounds
}

func main() {
	for _, teams := range [][]string{{"A", "B", "C", "D"}, {"A", "B", "C", "D", "E"}} {
		fmt.Printf("%d teams:\n", len(teams))
		seen := map[[2]string]bool{}
		total := 0
		for r, ms := range Schedule(teams) {
			fmt.Printf("  round %d: %v\n", r+1, ms)
			for _, m := range ms {
				k := m
				if k[0] > k[1] {
					k[0], k[1] = k[1], k[0]
				}
				seen[k] = true
				total++
			}
		}
		n := len(teams)
		fmt.Printf("  matches=%d expected=%d distinct=%d\n", total, n*(n-1)/2, len(seen))
	}
}
```

Output:

```
4 teams:
  round 1: [[A D] [B C]]
  round 2: [[A C] [D B]]
  round 3: [[A B] [C D]]
  matches=6 expected=6 distinct=6
5 teams:
  round 1: [[B E] [C D]]
  round 2: [[A E] [B C]]
  round 3: [[A D] [E C]]
  round 4: [[A C] [D B]]
  round 5: [[A B] [D E]]
  matches=10 expected=10 distinct=10
```

In the 5-team case, the team missing from a round (A, then B, C, D, E in turn) is the one who rests.

---

## 16. Pitfalls, Edge Cases, Testing

### 16.1 Common Bugs

| Bug | Symptom | Fix |
|---|---|---|
| `q = 0` or negative | Infinite loop, no progress | Validate `q > 0` up front |
| Burst of 0 | Zero-length slices, bogus Gantt | Reject, or complete the job on arrival |
| Forgetting idle gaps | Clock never reaches a late arrival | Jump `t` to the next arrival when the queue is empty |
| Wrong arrival/preempt ordering | Results differ from the textbook | Pick one tie rule and document it (here: arrivals first) |
| Re-queueing a finished job | Negative remaining time | Re-queue only if `remaining > 0` |
| Not admitting arrivals *during* the slice | Late arrivals jump the line wrongly | Admit after advancing the clock, before re-queueing |
| Index `counter % n` after list shrinks | Out-of-range or skewed picks | Re-read `n` under the same lock/snapshot as the list |
| Read-then-write on the shared counter | Two threads pick the same backend | Use atomic fetch-add |
| Signed overflow of counter | Negative index | Use unsigned types (or mask) |
| Phase-locking with periodic traffic | One server takes all heavy requests | Random start offset, or switch to least-loaded/P2C |
| Smooth WRR with zero weight | Division of share breaks | Reject weights `<= 0`; handle "down" with a flag |

### 16.2 Edge Cases to Test

1. Single process.
2. All processes arrive at time 0.
3. A gap with no runnable process (idle CPU).
4. `q` larger than every burst (must equal FCFS).
5. `q = 1` (maximum interleaving).
6. Arrival exactly at the moment a quantum ends (tie rule).
7. One backend only; backend removed mid-run; all backends removed.
8. Weights with a large common factor (`10:20:30` should behave like `1:2:3`).

### 16.3 Invariants and Property Checks

For the CPU simulator, assert after every run:

* Sum of all slice lengths for a process equals its burst.
* No two slices overlap; with no idle, they are contiguous.
* `CT ≥ AT + BT` for every process; `WT ≥ 0`; `RT ≤ WT`.
* Total busy time equals the sum of bursts.
* With `q ≥ max(burst)` the output equals FCFS.

For load balancers:

* Over any window of `n` consecutive picks with `n` equal-weight backends, each is selected exactly once.
* Over `Σw` consecutive smooth-WRR picks, backend `i` is selected exactly `wᵢ` times, and internal state returns to zero.

---

## 17. Cheat Sheet and Exercises

### 17.1 One-Page Mental Model

```
 ROUND ROBIN = queue + turn + wrap-around

   fairness  ........ equal turns, no starvation
   cost      ........ switching overhead + poor average turnaround for equal jobs
   knob      ........ turn size (quantum / request / byte credit)
   weights   ........ more turns per cycle  (use SMOOTH weighting to avoid bursts)
   variable-size units ... use DEFICIT credits (DRR)
   priorities ....... strict priority between levels, RR within a level
   concurrency ...... atomic counter (balancer) or per-CPU queues (scheduler)
```

### 17.2 Decision Guide

```
 Do you know job sizes in advance?
      |-- yes, and you want min average wait --> SJF / SRTF
      '-- no
          |-- need fairness + responsiveness ----> Round Robin (tune q)
          |-- servers differ in capacity -------> Weighted (smooth) RR
          |-- requests differ greatly in cost --> Least-connections / P2C
          |-- need session affinity ------------> Consistent hashing
          '-- variable-size packets ------------> Deficit Round Robin
```

### 17.3 Formula Sheet

```
 TAT = CT - AT          WT = TAT - BT          RT = FirstRun - AT
 slices per job  = ceil(BT / q)
 max wait gap    <= (n - 1) * (q + cs)
 utilisation     ~= q / (q + cs)
 tournament      : n(n-1)/2 matches, n-1 rounds (n even)
 smooth WRR      : current += weight; pick max; chosen.current -= total
 DRR             : deficit += quantum; send while head <= deficit
```

### 17.4 Exercises (with answers)

1. **Trace.** Processes (AT, BT): A(0,4), B(0,3), C(0,2), `q = 2`. Give the Gantt chart and average waiting time.
   *Answer:* `A0-2 B2-4 C4-6 A6-8 B8-9`. CT: A=8, B=9, C=6. WT: A=4, B=6, C=4, so average = 4.67.

2. **Limit behaviour.** What does RR become when `q` is greater than every burst?
   *Answer:* FCFS, because no job is ever preempted.

3. **Overhead.** `q = 5 ms`, `cs = 0.5 ms`. What fraction of CPU time is useful?
   *Answer:* `5 / 5.5 ≈ 90.9%`.

4. **Bound.** 10 ready processes, `q = 20 ms`, ignoring switch cost. Maximum wait before a process runs again?
   *Answer:* `(10 − 1) × 20 = 180 ms`.

5. **Smooth WRR.** Weights A=2, B=1. Give six picks.
   *Answer:* `A B A A B A`. (Per 3 picks A gets 2 and B gets 1; state resets every 3.)

6. **Why can small `q` hurt?** Three equal jobs of burst 10, `q = 1`, all arrive at 0.
   *Answer:* They finish at 28, 29, 30 (average TAT 29) versus 10, 20, 30 for FCFS (average 20), because nobody finishes early.

7. **Tournament.** How many matches and rounds for 7 teams, single round robin?
   *Answer:* 21 matches, 7 rounds (each team has one bye).

8. **DRR.** Queue quantum 500 bytes; head packets are 700, then 300 bytes. What happens in rounds 1 and 2?
   *Answer:* Round 1: deficit 500 < 700, nothing sent. Round 2: deficit 1000, send 700 (deficit 300), then send 300 (deficit 0).

### 17.5 Further Reading Topics

* Linux `SCHED_RR`, `sched_rr_get_interval(2)`, CFS and EEVDF design notes
* nginx `ngx_http_upstream_round_robin_module` (smooth WRR source)
* Shreedhar & Varghese, *Efficient Fair Queuing Using Deficit Round-Robin* (1995)
* Silberschatz, *Operating System Concepts*, CPU Scheduling chapter
* Traveling Tournament Problem literature (sports scheduling)

---

*End of guide.*
