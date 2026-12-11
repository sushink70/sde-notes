# Weighted Round Robin (WRR) — The Complete, In-Depth Guide

> Goal of this guide: give you a **mental model** of Weighted Round Robin that is so clear that you
> could re-derive every algorithm on a whiteboard, predict how it behaves under failure, and
> choose (or design) the right variant without looking anything up.
>
> Every code listing in this guide (Go, C, Rust) was compiled and run. The sequences, tables
> and measurements shown are real program output, not hand-waving.

---

## Table of Contents

0. [How to read this guide](#0-how-to-read-this-guide)
1. [The problem and three mental models](#1-the-problem-and-three-mental-models)
2. [Family tree: where WRR sits](#2-family-tree-where-wrr-sits)
3. [Formal definition, properties and metrics](#3-formal-definition-properties-and-metrics)
4. [Architecture: where the scheduler lives](#4-architecture-where-the-scheduler-lives)
5. [Algorithm 1 — Naive expansion](#5-algorithm-1--naive-expansion)
6. [Algorithm 2 — Classic GCD / "water level" WRR (Linux LVS)](#6-algorithm-2--classic-gcd--water-level-wrr-linux-lvs)
7. [Algorithm 3 — Smooth WRR (nginx)](#7-algorithm-3--smooth-wrr-nginx)
8. [Algorithm 4 — EDF / virtual-deadline WRR (heap based)](#8-algorithm-4--edf--virtual-deadline-wrr-heap-based)
9. [Algorithm 5 — Precomputed table (lock-free)](#9-algorithm-5--precomputed-table-lock-free)
10. [Head-to-head comparison (measured)](#10-head-to-head-comparison-measured)
11. [Why not just use weighted random?](#11-why-not-just-use-weighted-random)
12. [WRR beyond load balancers: DRR, WFQ, packet schedulers](#12-wrr-beyond-load-balancers-drr-wfq-packet-schedulers)
13. [Production concerns](#13-production-concerns)
14. [Concurrency design](#14-concurrency-design)
15. [Proofs (why the algorithms are correct)](#15-proofs-why-the-algorithms-are-correct)
16. [Implementations: Go, C, Rust](#16-implementations-go-c-rust)
17. [Testing strategy](#17-testing-strategy)
18. [Pitfalls checklist](#18-pitfalls-checklist)
19. [How real systems expose WRR](#19-how-real-systems-expose-wrr)
20. [Decision guide](#20-decision-guide)
21. [Cheat sheet](#21-cheat-sheet)
22. [Exercises (with answers)](#22-exercises-with-answers)
23. [Glossary and references](#23-glossary-and-references)

---

## 0. How to read this guide

* If you are **new** to the topic: read sections 1–3, then 6 and 7 slowly. Those four sections are the core.
* If you are **building a load balancer or proxy**: read 4, 10, 13, 14, 18 and take the code from 16.
* If you are **preparing for a systems-design interview**: sections 1, 2, 10, 11, 20, 21, 22.
* Notation used throughout:

| Symbol | Meaning |
|---|---|
| `n` | number of servers (backends) |
| `w_i` | integer weight of server `i` (`w_i >= 0`) |
| `W` | total weight, `W = w_1 + ... + w_n` |
| `g` | `gcd(w_1, ..., w_n)` |
| `maxW` | `max(w_i)` |
| *pick* | one call to `Next()` — one scheduling decision |
| *cycle* | the shortest stretch of picks after which the scheduler state repeats |

* The running example is **three servers `a`, `b`, `c` with weights 5, 1, 1** (so `W = 7`). Every
  algorithm is shown on this example so that you can compare them directly.

---

## 1. The problem and three mental models

### 1.1 The problem

You have `n` interchangeable servers that can all answer the same request, but they are **not
equally powerful** (or you do not want them to receive equal traffic). A *scheduler* must decide,
for each incoming unit of work (request, connection, packet, job), **which server gets it**.

Requirements, in rough priority order:

1. **Proportional**: over time, server `i` should receive `w_i / W` of the work.
2. **Cheap**: the decision sits on the hot path of *every* request. It must be nanoseconds to
   microseconds, and not become a lock-contention bottleneck.
3. **Smooth**: no server should receive a long uninterrupted burst, and none should go idle for
   long, even though the long-run proportion is right.
4. **Deterministic and predictable**: the same configuration gives the same sequence; easy to
   test and to reason about (a canary with weight 1 of 100 should receive *exactly* 1 of every 100).
5. **Dynamic**: weights change, servers are added, drained and marked unhealthy while traffic flows.

Plain Round Robin gives (2), (3), (4) but ignores weights. **Weighted Round Robin is Round Robin
that respects weights.** Everything interesting about WRR is *how* it respects weights while keeping
(2)–(5).

### 1.2 Why weights exist at all

| Situation | What the weight expresses |
|---|---|
| Heterogeneous hardware (4-core and 32-core machines) | relative capacity |
| Canary / progressive delivery (1% to the new version) | desired traffic fraction |
| Blue/green migration (shift 10% → 50% → 100%) | desired traffic fraction |
| Cost control (cheap spot instances vs. reserved) | preference |
| Multi-region / zone-aware routing | locality preference |
| Graceful drain | weight to 0 means "no new work" |
| Slow start of a cold server (empty caches, JIT not warm) | temporary low weight ramping up |

### 1.3 Mental model A — the *calendar of slots*

Imagine a calendar with `W` slots per cycle. Server `i` owns `w_i` of those slots. A scheduler
simply walks along the calendar, handing each request to the slot's owner. **All WRR algorithms are
different ways of laying out the `w_i` slots of each server inside the `W`-slot calendar** (or
inside a calendar of `W/g` slots, once common factors are removed).

```
  W = 7 slots, owners:  a:5  b:1  c:1

  Layout 1 (classic):  | a | a | a | a | a | b | c |      <- a's slots are contiguous (bursty)
  Layout 2 (smooth) :  | a | a | b | a | c | a | a |      <- a's slots are spread out
  Layout 3 (ideal*) :  a every 7/5 = 1.4 slots; b and c once each, far apart
```

Both layouts give exactly the same long-run proportions. They differ in *burstiness*. That single
difference — layout — is the whole story of WRR design.

### 1.4 Mental model B — the *water level* (classic WRR)

Draw each server as a vertical bar whose height is its weight. Lower a horizontal "water line"
step by step. At each water level, every bar that sticks out *above* the line gets one pick.
Tall bars stick out above the line at many levels, so they get many picks; short bars only at
the lowest levels.

```
  weight
    5 |  #
    4 |  #
    3 |  #
    2 |  #
    1 |  #     #     #
      +--a-----b-----c--
         w=5   w=1   w=1

  Lower the line from 5 down to 1.   "stick out above the line" means w_i >= level
     level 5: a                  level 2: a
     level 4: a                  level 1: a b c
     level 3: a
  Picks:  a a a a a b c           (that's exactly the classic WRR sequence)
```

### 1.5 Mental model C — the *bank account* (smooth WRR)

Every server has a bank account (`current`). On each pick:

1. **Everyone is paid their salary** — account += weight.
2. **The richest account wins** the request.
3. **The winner pays the total payroll** `W` to the house — account -= W.

Because the winner pays the *entire payroll* (more than any single salary), the money in the
system is conserved (sum of all balances is always 0 between picks) and a server that just won is
pushed far down, so it must wait for its salary to rebuild before winning again. Heavy servers
earn big salaries so they climb back quickly and win often; light servers climb slowly. The
result is naturally *interleaved* picks.

```
        +----------------------------- one pick -----------------------------+
        |                                                                     |
  start |  (1) every account += own weight     a:+5   b:+1   c:+1              |
        |  (2) richest account wins            --> winner                      |
        |  (3) winner pays total W = 7         winner: -7                      |
        |                                                                     |
        +---------------------------------------------------------------------+
         invariant after (3):  a + b + c  ==  0        (money is conserved)
```

> **Keep these three models.** Calendar = *what* we are building. Water level = *how classic WRR
> builds it*. Bank account = *how smooth WRR builds it*. Section 8's *deadline* model is the fourth.

---

## 2. Family tree: where WRR sits

```
                           LOAD BALANCING / SCHEDULING ALGORITHMS
                                          |
        +---------------+-----------------+-------------------+------------------+
        |               |                 |                   |                  |
   STATELESS /      ROTATION          LOAD-AWARE          AFFINITY /         FAIR QUEUEING
   RANDOM           (cyclic)          (feedback)          HASHING            (packet/job)
        |               |                 |                   |                  |
   Random          Round Robin (RR)   Least Connections   IP/URI hash        WRR (cells)
   Weighted        ---> WRR  <======  Weighted Least Conn  Consistent hash   DRR  (bytes)
   Random          (this guide)       (WLC), EWMA/latency  Rendezvous        WFQ / WF2Q
   Power-of-2                         Peak-EWMA            Maglev            Stride / EDF
   choices (P2C)                      Least-loaded
```

| Algorithm | Needs per-request state? | Weights? | Knows real load? | Typical use |
|---|---|---|---|---|
| Random | no | no | no | trivial, large fleets |
| Weighted random | no | yes | no | simple canaries, DNS-weighted records |
| Round Robin | 1 counter | no | no | identical, stateless backends |
| **Weighted Round Robin** | counter / credits | **yes** | **no** | heterogeneous backends, canaries, traffic shifting |
| Least connections | per-server in-flight counter | optional (WLC) | yes (connections) | long-lived/variable-cost requests |
| Power of two choices | counters | optional | yes (sampled) | huge fleets, no global state |
| Hash / consistent hash | no | via virtual nodes | no | cache affinity, sticky sessions |
| DRR / WFQ | per-queue | yes | queue length/bytes | packet and job scheduling |

**Key insight:** WRR is *oblivious* — it never looks at how busy a server actually is. It is a
**planning** algorithm (you decided in advance who gets what share), not a **feedback** algorithm.
That is its strength (predictable, cheap, no measurement noise) and its weakness (if requests have
very different costs or servers slow down, WRR cannot compensate). Section 13.7 covers combining
WRR with feedback.

---

## 3. Formal definition, properties and metrics

### 3.1 Definition

Given servers `1..n` with non-negative integer weights `w_i` and `W = sum(w_i) > 0`, a WRR
scheduler is a function `Next()` producing an infinite sequence `s_1, s_2, s_3, ...` over `{1..n}`
such that, **for every window of exactly `W/g` consecutive picks aligned to a cycle, server `i`
appears exactly `w_i/g` times**. A server with `w_i = 0` never appears.

### 3.2 Properties you should check for any WRR implementation

| # | Property | Meaning | Who gives it |
|---|---|---|---|
| P1 | **Exact proportionality** | each full cycle contains each server exactly `w_i/g` times | all algorithms here |
| P2 | **Determinism** | same weights + same start state ⇒ same sequence | all |
| P3 | **Zero-weight exclusion** | `w_i = 0` ⇒ never selected | all (needs care in code) |
| P4 | **Starvation freedom** | every server with `w_i > 0` is selected at least once per cycle | all |
| P5 | **Bounded lag (smoothness)** | at every prefix, picks of `i` stay close to `t * w_i / W` | smooth, EDF (classic is weaker) |
| P6 | **Low burstiness** | long runs of the same server are avoided | smooth, EDF-ish (classic is worst) |
| P7 | **Cost per pick** | O(1), O(n) or O(log n) | see section 10 |
| P8 | **Dynamic updates** | weights / membership change without glitches | needs rules, see 13.2 |

### 3.3 Metrics (these are what we measured in section 10)

* **Lag** of server `i` after `t` picks: `lag_i(t) = picks_i(t) - t * w_i / W`.
  It is how many picks ahead (+) or behind (−) of the ideal fluid share the server is.
  We report `max |lag|` over a run — **smaller is smoother**.
* **Max run length**: the longest streak of identical consecutive picks. A run of `k` means one
  server received `k` requests back-to-back with no break.
* **Cycle length**: `W/g` picks (classic, smooth, table) or `W` (when `g` is not removed).

```
  Lag of server a:  lag(t) = picks_a(t) - 5t/7        (one mark = 0.1 pick)
  '#' = server is AHEAD of its ideal share, '-' = BEHIND, '|' = zero line

        classic                          smooth
  t=1        |###              +0.29         |###              +0.29
  t=2        |######           +0.57         |######           +0.57
  t=3        |#########        +0.86        -|                 -0.14
  t=4        |###########      +1.14         |#                +0.14
  t=5        |##############   +1.43   ------|                 -0.57
  t=6        |#######          +0.71      ---|                 -0.29
  t=7        |                 +0.00         |                 +0.00
```

Actual numbers for the first cycle (`a` picks so far):

| t (picks) | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|
| ideal `5t/7` | 0.71 | 1.43 | 2.14 | 2.86 | 3.57 | 4.29 | 5.00 |
| classic `a` count | 1 | 2 | 3 | 4 | 5 | 5 | 5 |
| smooth `a` count | 1 | 2 | 2 | 3 | 3 | 4 | 5 |

Classic is 1.43 ahead at `t=5`; smooth never strays further than 0.57.

---

## 4. Architecture: where the scheduler lives

### 4.1 The big picture

```
                                  CONTROL PLANE  (changes rarely, seconds)
  +------------------------------------------------------------------------------------+
  |                                                                                    |
  |   +---------------------+    +----------------------+    +----------------------+  |
  |   | Config / discovery  |    | Health checker       |    | Weight controller    |  |
  |   | static file, DNS,   |    | active probes,       |    | (optional) capacity  |  |
  |   | k8s endpoints, xDS  |    | passive error counts |    | tuning, slow start,  |  |
  |   +----------+----------+    +----------+-----------+    | autoscaler feedback  |  |
  |              |                          |                +-----------+----------+  |
  |              +------------+-------------+----------------------------+             |
  |                           v                                                        |
  |              +---------------------------------+                                   |
  |              | Backend table (source of truth) |  name|addr|weight|state           |
  |              +----------------+----------------+                                   |
  +------------------------------|-----------------------------------------------------+
                                 | build NEW immutable scheduler (or snapshot)
                                 | publish with ONE atomic pointer swap
                                 v
                                  DATA PLANE  (every request, microseconds)

   clients                    LOAD BALANCER / PROXY
   +---------+          +------------------------------------+
   |  req 1  |          |  listener --> WRR SCHEDULER        |
   |  req 2  |--------->|               state: idx / credits |
   |  req 3  |          |               (lock or atomic ctr) |
   |   ...   |          +--------------------+---------------+
   +---------+                               |  Next() -> chosen backend
                                             |
                     +-----------------------+-----------------------+
                     |                       |                       |
                     v                       v                       v
               +-----------+           +-----------+           +-----------+
               | srv a w=5 |           | srv b w=1 |           | srv c w=1 |
               +-----------+           +-----------+           +-----------+
                     |                       |                       |
                     +-----------------------+-----------------------+
                                             |
                         errors / timeouts feed the health checker and may
                         trigger a retry: the caller simply calls Next() again
```

Reading guide:

* **The scheduler is a tiny component.** It owns a handful of integers and exposes one operation,
  `Next() -> backend`. Everything else (health, TLS, retries, connection pools) is *around* it.
* **Control plane vs data plane.** The data plane calls `Next()` millions of times per second.
  The control plane changes weights rarely. A very common production design is therefore
  *"build a new immutable scheduler on every change and atomically swap a pointer"*, so the hot
  path never has to handle "weights changed during Next()".
* The scheduler returns an *index/identity*. Whether that backend is actually usable (connection
  limit reached? circuit breaker open?) is decided by the caller — which may call `Next()` again.

### 4.2 Request path (sequence)

```
  Client      Listener           WRR Scheduler            Backend pool            Server X
    |  req        |                    |                        |                     |
    |------------>|                    |                        |                     |
    |             |  Next()            |                        |                     |
    |             |------------------->|                        |                     |
    |             |                    | lock                   |                     |
    |             |                    | update credits / idx   |                     |
    |             |                    | pick X                 |                     |
    |             |                    | unlock                 |                     |
    |             |  X                 |                        |                     |
    |             |<-------------------|                        |                     |
    |             |  get connection(X) |                        |                     |
    |             |------------------------------------------->|                     |
    |             |                    |                        |  forward request    |
    |             |                    |                        |-------------------->|
    |             |                    |                        |       response      |
    |             |<----------------------------------------------------------------- |
    |  response   |                    |                        |                     |
    |<------------|                    |                        |                     |
    |             |                                                                    |
    |   if X failed:  mark failure ---> health checker;  Next() again (retry budget)  |
```

### 4.3 Scheduler state, drawn as memory

**Classic (LVS) state** — immutable servers array + two mutable integers (plus two derived constants):

```
   immutable                                   mutable (guarded)
   +--------+--------+--------+                +---------------------+
   | name a | name b | name c |  servers[]     | i   : last index    |  starts at -1
   +--------+--------+--------+                | cw  : water level   |  starts at 0
   | w = 5  | w = 1  | w = 1  |                +---------------------+
   +--------+--------+--------+
   derived once:  g = gcd = 1 ,  maxW = 5
```

**Smooth state** — one mutable integer *per server*:

```
   nodes[]
   +--------+----------+-----------+
   | name   | weight   | current   |     weight: immutable config
   +--------+----------+-----------+     current: signed credit, mutable
   | a      |    5     |     0     |     invariant between picks:  sum(current) == 0
   | b      |    1     |     0     |     range:  current > -W   (proved in section 15)
   | c      |    1     |     0     |
   +--------+----------+-----------+
```

**Table state** — an array built once, plus one atomic counter (lock-free):

```
   seq[] (one smooth cycle, length W/g = 7)         ctr (atomic u64)
   +---+---+---+---+---+---+---+                   +-----------------+
   | a | a | b | a | c | a | a |  <-- seq[ctr % 7] | fetch_add(1)    |
   +---+---+---+---+---+---+---+                   +-----------------+
```

### 4.4 Where do the weights come from? (the control loop)

```
        +-------------+     capacity tests       +---------------+
        | Benchmarks  |------------------------->|               |
        +-------------+                          |   WEIGHTS     |   integers,
        +-------------+     vCPU count, price    |   (w_i)       |   small and
        | Inventory   |------------------------->|               |   gcd-reduced
        +-------------+                          |               |
        +-------------+     desired % (canary)   |               |
        | Release tool|------------------------->+-------+-------+
        +-------------+                                  |
        +-------------+     utilization/QPS              |  rebuild scheduler
        | Feedback    |--(optional, smoothed)----------->+---------------> data plane
        +-------------+
```

### 4.5 Many balancers in front of the same backends

Real deployments have *many* balancer instances (or many worker processes). Each instance runs its
own scheduler. The traffic seen by the backends is the **sum of all the sequences**.

```
  SAME PHASE (all three balancers restarted together)

   tick:      1  2  3  4  5  6  7
   LB-1:      a  a  b  a  c  a  a
   LB-2:      a  a  b  a  c  a  a
   LB-3:      a  a  b  a  c  a  a
   ---------------------------------
   a gets:    3  3  0  3  0  3  3      <- light servers b and c receive their whole share
   b gets:    0  0  3  0  0  0  0         as ONE spike of 3 simultaneous requests
   c gets:    0  0  0  0  3  0  0

  RANDOM PHASES (LB-2 starts 2 steps into the cycle, LB-3 starts 4 steps in)

   LB-1:      a  a  b  a  c  a  a
   LB-2:      b  a  c  a  a  a  a
   LB-3:      c  a  a  a  a  b  a
   ---------------------------------
   a gets:    1  3  1  3  2  2  3      <- b and c now get 1 request at a time, never 3 at once
   b gets:    1  0  1  0  0  1  0
   c gets:    1  0  1  0  1  0  0
```

The long-run share is identical in both cases (every instance is exactly proportional). What
changes is the *instantaneous* load: with synchronized instances the light servers see spikes of
`#instances` requests at once. (The heavy server `a` is busy either way: 5/7 of 3 instances is
unavoidably about 2 requests per tick.) The fix is cheap: **start every instance at a random phase
of the cycle** (random start index for a table, random initial credits for smooth).

This is why the `Table` implementation takes a `start` parameter (section 9, section 16).

---

## 5. Algorithm 1 — Naive expansion

### 5.1 Idea

Write each server into a list `w_i` times, then do plain Round Robin over that list.

```
  weights  a:5  b:1  c:1
  list  = [ a, a, a, a, a, b, c ]          <- length W = 7
  ctr   = 0
  Next():  s = list[ctr % len(list)];  ctr++;  return s
```

```
  ctr:   0  1  2  3  4  5  6 | 0  1  2  3  4  5  6 | ...
  pick:  a  a  a  a  a  b  c | a  a  a  a  a  b  c | ...
```

### 5.2 Properties

| Aspect | Value |
|---|---|
| Proportionality | exact per cycle |
| Time per pick | O(1) |
| Memory | O(W) — grows with the *sum* of weights (weights 1000/2000/3000 ⇒ 6000 entries) |
| Smoothness | **worst possible**: each server's picks are contiguous. Max run = `maxW` |
| Dynamic updates | rebuild the list |

### 5.3 When is it fine?

Small `W` (e.g. percentages that sum to 100), where a run of at most `maxW` is acceptable. You can
make it *less bursty* by **shuffling** the list (randomization) or by interleaving it
(`a b a c a a a`), which is precisely what the smoother algorithms below compute **without**
materializing a big list — or you can materialize one cycle of a smooth algorithm (section 9).

---

## 6. Algorithm 2 — Classic GCD / "water level" WRR (Linux LVS)

This is the textbook WRR, used by the Linux Virtual Server (`ipvsadm -s wrr`) and described in
countless papers. It is the "water level" mental model of section 1.4 turned into a loop.

### 6.1 State and pseudocode

State: `i` (last index returned, start `-1`), `cw` (current weight / the water level, start `0`).
Constants: `g = gcd of all weights`, `maxW = max weight`.

```
Next():
    loop forever:
        i = (i + 1) mod n
        if i == 0:                      # we just wrapped: finished a lap over the servers
            cw = cw - g                 # lower the water line by one step
            if cw <= 0:
                cw = maxW               # reached the bottom: refill to the top
        if w[i] >= cw:                  # this bar sticks out above the line
            return i
```

Why does it terminate? At every level `cw <= maxW`, so the server with `maxW` is always eligible.
Therefore after at most one extra lap an eligible server is found. Servers with `w = 0` are never
`>= cw` (because `cw >= g > 0`), so they are never selected — for free.

### 6.2 Step-by-step trace on 5:1:1  (`g = 1`, `maxW = 5`)

At the very first call `cw` is `0`; the wrap at `i == 0` computes `0 - 1 = -1 <= 0`, so `cw`
is reset to `maxW = 5`. That is why the first level is 5. Every row below is one *examination of a
server* (a call to `Next()` loops through several rows until one is eligible; rows marked `->` are
the ones that return):

```
   step   i  server   cw (after wrap rule)   w[i] >= cw ?    returns
   ----  --  ------   --------------------   -------------   -------
     1    0     a      5   (wrap, reset)      5>=5 yes        -> a     (call 1)
     2    1     b      5                      1>=5 no
     3    2     c      5                      1>=5 no
     4    0     a      4   (wrap, 5-1)        5>=4 yes        -> a     (call 2)
     5    1     b      4                      no
     6    2     c      4                      no
     7    0     a      3   (wrap)             yes             -> a     (call 3)
     8-9  1,2  b,c     3                      no, no
    10    0     a      2   (wrap)             yes             -> a     (call 4)
   11-12  1,2  b,c     2                      no, no
    13    0     a      1   (wrap)             yes             -> a     (call 5)
    14    1     b      1                      1>=1 yes        -> b     (call 6)
    15    2     c      1                      1>=1 yes        -> c     (call 7)
    16    0     a      cw 1-1 = 0 <= 0 -> reset to 5 ... the cycle restarts
```

Notice the "wasted" examinations of `b` and `c` at levels 5..2: 8 wasted steps for 7 picks. That is
the `n * maxW / W` amortized cost from section 6.5, and it is why the classic algorithm is not
strictly O(1).

The same information as a **water-level grid** (each cell shows *which pick number* that server
receives at that level):

```
                          servers  ->   a (w=5)    b (w=1)    c (w=1)
   level cw = 5   (lap 1)               [ #1 ]       .          .
   level cw = 4   (lap 2)               [ #2 ]       .          .
   level cw = 3   (lap 3)               [ #3 ]       .          .
   level cw = 2   (lap 4)               [ #4 ]       .          .
   level cw = 1   (lap 5)               [ #5 ]     [ #6 ]     [ #7 ]
                                         (a: w>=cw at every level; b,c only when cw=1)

   sequence:  a a a a a b c   | repeat
```

### 6.3 A richer example: weights 4:2:1 (`g = 1`, `maxW = 4`)

```
                          servers  ->   a (w=4)    b (w=2)    c (w=1)
   level cw = 4                         [ #1 ]       .          .
   level cw = 3                         [ #2 ]       .          .
   level cw = 2                         [ #3 ]     [ #4 ]       .
   level cw = 1                         [ #5 ]     [ #6 ]     [ #7 ]

   sequence:  a a a b a b c  | a a a b a b c | ...      (program output: aaababcaaababc)
```

Real trace of the algorithm (from an instrumented run):

```
   pick#  cw  i  server
     1     4  0    a
     2     3  0    a
     3     2  0    a
     4     2  1    b      <- same lap as #3: cw stays 2, i moves on to b
     5     1  0    a
     6     1  1    b
     7     1  2    c
```

### 6.4 Why the GCD? (it is more than an optimization)

Take weights `10:20:30`. `g = 10`, so the levels are `30, 20, 10`:

```
   level 30:  z
   level 20:  y z
   level 10:  x y z
   sequence:  z  y z  x y z        (program output: zyzxyz)   cycle length W/g = 6
```

Without the GCD you would step the level by 1: `30, 29, ..., 1` — 30 levels, and `z` would be
picked for 10 consecutive levels (30..21) *before* `y` ever appears: a run of 10 instead of 1. The
cycle becomes 60 long instead of 6 and the burstiness 10x worse, with the exact same long-run
proportions. **Lesson: always divide out common factors** (also true for the table and expansion
algorithms).

### 6.5 Complexity

* **Worst case for one call:** O(n) (scan to the next eligible server, possibly across a wrap).
* **Amortized:** each cycle performs `maxW/g` laps of `n` steps and yields `W/g` picks, so the
  average cost is `n * maxW / W` iterations per pick, which is `<= n`. For a dominant server
  (`100:1:1`) that is about 3; for equal weights it is exactly 1.
* **Memory:** O(n) weights + 2 integers of state.

### 6.6 Strengths and weaknesses

| + | − |
|---|---|
| tiny state, simple to write correctly | **bursty**: heavy servers get long runs (up to `maxW/g` consecutive picks, `100` for `100:1:1`) |
| O(1) amortized for balanced weights | lag up to ~2.3 picks in our `7:3:2:1` measurement (section 10) |
| 2-variable state is cheap to share | on membership/weight change you must recompute `g`, `maxW` and (usually) restart `i`, `cw` |
| battle-tested (Linux IPVS) | server order matters: the index order *is* the tie-breaker within a level |

---

## 7. Algorithm 3 — Smooth WRR (nginx)

Designed to fix classic WRR's burstiness while keeping exact proportionality. This is the algorithm
behind nginx's default weighted upstream balancing, and the one you should reach for first.

### 7.1 Pseudocode

```
state per server:  current = 0            (signed integer credit)
constants:         weight[i], total = sum(weight)

Next():
    best = none
    for each server s:
        s.current += s.weight              # (1) everyone is paid
        if best is none or s.current > best.current:
            best = s                       # (2) richest wins; strict '>' => FIRST wins ties
    best.current -= total                  # (3) winner pays the whole payroll
    return best
```

### 7.2 Full trace on 5:1:1  (`total = 7`)

Real output (columns are the credits of `a, b, c`):

| # | before (a,b,c) | after `+= weight` | picked | after `-= total` |
|---|---|---|---|---|
| 1 | (0, 0, 0) | (5, 1, 1) | **a** | (-2, 1, 1) |
| 2 | (-2, 1, 1) | (3, 2, 2) | **a** | (-4, 2, 2) |
| 3 | (-4, 2, 2) | (1, 3, 3) | **b** | (1, -4, 3) |
| 4 | (1, -4, 3) | (6, -3, 4) | **a** | (-1, -3, 4) |
| 5 | (-1, -3, 4) | (4, -2, 5) | **c** | (4, -2, -2) |
| 6 | (4, -2, -2) | (9, -1, -1) | **a** | (2, -1, -1) |
| 7 | (2, -1, -1) | (7, 0, 0) | **a** | (0, 0, 0) |

Observations (all provable, section 15):

* **Round 3 is a tie** between `b` and `c` (both 3). Strict `>` keeps the first, `b`. Changing the
  tie-break changes the sequence (`aabacaa` → `aacabaa`) but not any guarantee.
* **After exactly `W = 7` picks the state returns to `(0,0,0)`**, so the sequence is periodic with
  period 7, and each server was picked exactly `w_i` times: `a` 5, `b` 1, `c` 1.
* **Every row's "after `-= total`" sums to 0.** Money is conserved.
* The sequence is `a a b a c a a`. The two *non-a* picks are spread out and `a` is never picked
  more than twice in a row inside the cycle (4 across the wrap, `...a a | a a...`).

### 7.3 Another example: 4:2:1 (`total = 7`)

```
   smooth:   a b a c a b a | a b a c a b a ...      (program-checked: abacaba)
   classic:  a a a b a b c | a a a b a b c ...
```

The heavy server alternates with the others instead of firing three times in a row.

### 7.4 Weight 0, negative, and "effective weight"

* Weight `0` servers can never win (their credit stays at 0 while others are positive); drop them
  at construction (our code does) so they cost nothing.
* Production implementations (nginx) keep **two** numbers per server: the configured `weight` and a
  mutable `effective_weight` that is lowered when the server fails and slowly restored on success.
  The credit step uses `effective_weight` while the payroll `total` uses the sum of *effective*
  weights. That is how a flaky server's share fades gradually instead of switching off abruptly —
  see section 13.3.

### 7.5 Complexity and limits

* **O(n) per pick** (one pass over all servers) and O(n) memory. For tens or hundreds of backends
  this is negligible; for thousands, use the table (section 9) or EDF (section 8).
* **Credits are bounded**: `current > -W` always, and `current < n*W`, so use 64-bit integers if
  `n * W` can exceed `2^31` (section 13.12).
* **Smoothness has a floor.** With `100:1:1`, one server owns 100 of every 102 picks. With only two
  "other" picks per cycle, *some* run of at least 50 `a`s is forced by pigeonhole. Smooth WRR
  produces a run of 67 there (classic: 100). No algorithm can be smooth when one server
  dominates.

---

## 8. Algorithm 4 — EDF / virtual-deadline WRR (heap based)

### 8.1 The fourth mental model: deadlines on a time axis

Pretend one full cycle takes **1 unit of virtual time** and each server must be served `w_i`
times, evenly spread. Server `i` therefore has "appointments" at spacing `1/w_i`. The scheduler
serves whichever appointment is due **earliest** — *Earliest Deadline First*.

We center each appointment in its slot: the `k`-th pick of server `i` (`k = 0,1,2,...`) has
deadline

```
        deadline_i(k) = (k + 1/2) / w_i
```

Using the slot's *end* (`(k+1)/w_i`) makes the heavy server's picks pile up at the start and
reproduces classic bursts (`aaaaabc`) — we tested it. Using the *midpoint* is better.

```
  weights 5:1:1.  One cycle = 1 unit of virtual time.  (a = '*' marks, b/c = their letter)

      0.0       0.2       0.4       0.6       0.8       1.0
   t  |---------|---------|---------|---------|---------|
   a       *         *         *         *         *         a(.1) a(.3) a(.5) a(.7) a(.9)
   b                           b                             b(.5)
   c                           c                             c(.5)

  serve in deadline order (ties -> lower index):
       a(.1)  a(.3)  a(.5)  b(.5)  c(.5)  a(.7)  a(.9)      ==>   a a a b c a a
```

### 8.2 Exact arithmetic (no floats)

Deadlines are fractions. Compare two of them by **cross-multiplication**:

```
   (2*n_i + 1) / (2*w_i)  <  (2*n_j + 1) / (2*w_j)
        <=>   (2*n_i + 1) * w_j   <   (2*n_j + 1) * w_i
```

where `n_i` is how many times server `i` has been picked *in the current cycle*. No rounding, no
drift. After exactly `W` picks every server has `n_i = w_i`, so we **reset all counters to 0** and
the state is periodic: counters never grow beyond their weights, so there is no overflow however
long the process runs.

### 8.3 Data structure

A binary **min-heap** keyed by deadline: pop the minimum, increment that server's counter, push it
back. That is **O(log n) per pick** and, importantly, it does not need to touch *any other server*.
For `n` in the thousands, that beats O(n) smooth WRR.

```
        min-heap (by deadline)                      pick
              a (dl .1)                    1. read root  -> a
             /        \                    2. n_a += 1   -> a's deadline becomes .3
        b (.5)         c (.5)              3. sift-down  -> heap re-ordered
```

### 8.4 Real output and relatives

* Program output for 5:1:1: `aaabcaa aaabcaa` (maximum run 3 inside a cycle, 5 across the wrap —
  *less* smooth than nginx's algorithm on this example; see the numbers in section 10).
* This is the **same idea as stride scheduling** (Waldspurger & Weihl): give each client a `pass`
  value, always run the smallest `pass`, add `stride = L / w` to it. Stride uses fixed-point
  strides (rounding error accumulates); cross-multiplication is the exact version.
* It is the discrete cousin of **Weighted Fair Queueing**'s virtual finish times (section 12).
* Modern proxies and RPC frameworks use EDF-style schedulers for weighted endpoint selection
  (Envoy's round-robin balancer with endpoint weights and gRPC's weighted-round-robin policy are
  commonly cited examples). Check their current docs for exact details; the reason is always the
  same: **O(log n) selection and independent per-endpoint weight updates**.

### 8.5 When to prefer it

* Large `n`, or weights that change *per server* often (only that server's key is updated).
* You can also feed it **fractional or continuously changing weights** with a small modification:
  keep `deadline` as a stored number and add `1/weight` after each pick.

---

## 9. Algorithm 5 — Precomputed table (lock-free)

### 9.1 Idea

Run any smooth algorithm **once**, offline, for exactly one cycle (`W/g` picks) and store the
resulting server indices in an array. After that, `Next()` is just

```
   Next():   i = atomic_fetch_add(ctr, 1);   return seq[i mod len(seq)]
```

```
   build time (once per config change)               request time (hot path)
   +---------------------------+                     +-----------------------------+
   | divide weights by gcd     |                     |  i = ctr.fetch_add(1)       |
   | run smooth for W/g picks  |-----> seq[] ------> |  return seq[i % len]        |
   | record indices            |      (immutable)    |  (no lock, no loop, O(1))   |
   +---------------------------+                     +-----------------------------+
```

### 9.2 Why it is attractive

* **No lock.** The array is immutable; the only shared mutable word is one atomic counter.
  `Relaxed` memory ordering is enough because the counter publishes no other data.
* **O(1)** with one memory read — the fastest of all variants.
* **Phase control for free**: initialize `ctr` to a random number per instance (section 4.5).
* Same smoothness as the algorithm that built it.

### 9.3 Costs

* Memory `O(W/g)`. Fine for small cycles; for `W/g` in the millions, switch to smooth/EDF.
* Changes require **rebuilding and swapping a pointer** (RCU-style). Do not mutate the table in place.
* A single hot atomic counter shared by many cores can itself become a cache-line ping-pong
  bottleneck at very high rates; use one counter per thread/worker with random phases (section 14).

---

## 10. Head-to-head comparison (measured)

### 10.1 Complexity and features

| | Naive list | Classic (LVS) | Smooth (nginx) | EDF (heap) | Table |
|---|---|---|---|---|---|
| Time per pick | O(1) | O(n) worst, ~O(1) amortized | O(n) | O(log n) | **O(1)** |
| Memory | O(W) | O(n) | O(n) | O(n) | O(W/g) |
| Exact proportions per cycle | yes | yes | yes | yes | yes |
| Smoothness | worst | poor | **best in tests** | good | = builder |
| Lock needed | yes (counter) | yes | yes | yes | **no** (atomic ctr) |
| Per-server dynamic reweight | rebuild | rebuild | O(1) (+credit reset) | O(log n) | rebuild |
| Best for | tiny W | tradition/LVS parity | default choice, n small | big n | max throughput, static weights |

### 10.2 First 14 picks on 5:1:1 (real program output, 2 cycles)

```
   pick #   : 1 2 3 4 5 6 7 | 8 9 10 11 12 13 14
   classic  : a a a a a b c | a a a  a  a  b  c        max run 5
   smooth   : a a b a c a a | a a b  a  c  a  a        max run 4 (aa|aa across the wrap)
   edf      : a a a b c a a | a a a  b  c  a  a        max run 5 (aa|aaa across the wrap)
   table    : a a b a c a a | a a b  a  c  a  a        (same as smooth by construction)
```

### 10.3 Measured lag and burstiness

Method: simulate 4 full cycles, track `max_i,t |picks_i(t) - t*w_i/W|` (lag) and the longest run.
(The script is in the appendix of section 23 so you can reproduce it.)

| weights | classic: lag / max run | smooth: lag / max run | EDF: lag / max run |
|---|---|---|---|
| 5:1:1 | 1.43 / 5 | **0.57** / 4 | 0.86 / 5 |
| 4:2:1 | 1.29 / 3 | **0.43** / 2 | **0.43** / 2 |
| 3:1 | 0.75 / 3 | **0.50** / 3 | **0.50** / 3 |
| 10:10:1 | 0.95 / 1 | 0.76 / 1 | **0.71** / 1 |
| 7:3:2:1 | 2.31 / 5 | **0.62** / 2 | 0.77 / 2 |
| 50:25:25 | 1.00 / 2 | **0.50** / 2 | **0.50** / 2 |
| 100:1:1 | 1.96 / 100 | **0.67** / 67 | 0.98 / 100 |

Take-aways:

1. **Classic is consistently the least smooth** — its lag grows with the number of distinct weight
   levels (2.31 for four servers), and its burst equals `maxW/g`.
2. **Smooth WRR won every row** or tied. That, plus O(n) simplicity, is why it is the default
   recommendation.
3. **EDF is competitive** and wins when `n` is large because of O(log n); on small examples it can
   be slightly less smooth than nginx's algorithm.
4. Nobody beats the pigeonhole floor on `100:1:1` (≥ 50-long runs are unavoidable).

---

## 11. Why not just use weighted random?

Weighted random picks server `i` with probability `p_i = w_i / W` independently each time. It is
stateless, trivially thread-safe and needs no lock. But the proportions are only *statistical*.

After `N` picks, the count of server `i` is Binomial(`N`, `p_i`), with standard deviation

```
        sigma_i = sqrt( N * p_i * (1 - p_i) )
```

**Worked example — a 1% canary over 10,000 requests:** expected 100 canary requests,
`sigma = sqrt(10000 * 0.01 * 0.99) = 9.95`. Roughly 95% of runs land in 80–120. That is ±20% of
the intended exposure, and any given window can be far worse. **WRR sends exactly 100, ± 1.**

| | Weighted random | WRR |
|---|---|---|
| Error after N picks | grows like `sqrt(N)` (absolute) | bounded by ~1 pick |
| Burstiness | random streaks (geometric run lengths) | controlled |
| State / locking | none | counter or credits |
| Reproducible / testable | only statistically | exactly |
| Multi-instance behaviour | independent ⇒ naturally decorrelated | needs random phase |
| Good when | huge fleets, coarse proportions, DNS-level weighting | canaries, tests, small fleets, tight SLOs |

Weighted random *is* a legitimate choice when you have thousands of balancers and cannot share
state — its statelessness decorrelates them for free. Just do not expect it to hit a 1% target
tightly in a short window.

---

## 12. WRR beyond load balancers: DRR, WFQ, packet schedulers

WRR was born in **network switches and routers**, where the "servers" are *queues* competing for
one outgoing link. The core issue there is different: **items have different sizes.**

### 12.1 WRR for packets, and its flaw

A WRR packet scheduler serves queue `i` up to `w_i` *packets* per round. If queue 1 carries
1500-byte packets and queue 2 carries 64-byte packets, equal weights give queue 1 about 23x the
*bandwidth*. WRR is fair in **count**, not in **bytes**. (The same flaw exists in load balancers
if requests have wildly different costs — section 13.7.)

### 12.2 Deficit Round Robin (DRR)

DRR (Shreedhar & Varghese, 1995) fixes this with a per-queue **deficit counter** and a **quantum**
(in bytes) proportional to the weight.

```
   for each queue q in round-robin order (active list):
        q.deficit += q.quantum                  # q.quantum = weight * base_quantum
        while q is not empty and q.head.size <= q.deficit:
              send q.head; q.deficit -= q.head.size
        if q is empty: q.deficit = 0            # no hoarding credit while idle
```

```
        round 1                         round 2
   +-----------------+            +--------------------------+
   | Q1 quantum 500  |            | Q1: deficit 200+500 = 700|
   |  deficit 0+500  |            |   send 300 (400 left)    |
   |  send 300 -> 200|            |   send 300 (100 left)    |
   |  next 300 > 200 | wait       |   empty -> deficit = 0   |
   | Q2 quantum 500  |            | Q2: deficit 500+500=1000 |
   |  deficit 0+500  |            |   send 1000 (0 left)     |
   |  head 1000 > 500| wait       |   empty -> deficit = 0   |
   |  deficit stays  |            +--------------------------+
   +-----------------+
   Q1 holds packets 300,300,300 ; Q2 holds one 1000-byte packet
```

Per-packet cost is O(1) provided the quantum is at least the maximum packet size. Notice the
family resemblance to smooth WRR: **a credit that accumulates, is spent by service, and carries
over** — here credit is bytes, there it is picks.

### 12.3 Weighted Fair Queueing (WFQ)

WFQ approximates the idealized fluid model (GPS) by giving each packet a **virtual finish time**
`F = max(V, F_prev) + size / weight` and always sending the smallest `F`. That is the same
"earliest virtual deadline first" structure as section 8 — EDF-WRR is WFQ for unit-sized items.

| Scheduler | Fair in | Per-item cost | Notes |
|---|---|---|---|
| WRR | item count | O(1) | simple, fixed-size cells (ATM-style) |
| DRR | bytes | O(1) | variable-size packets, widely implemented |
| WFQ | bytes, tight delay bound | O(log n) | needs virtual clock; more complex |

---

## 13. Production concerns

The algorithm is the easy part. The following topics decide whether WRR behaves well in a real
system.

### 13.1 Choosing weights

* **Use small integers.** Classic WRR's burst length is `maxW/g`; the table's memory is `W/g`;
  smooth's credits scale with `n*W`. Prefer `5:1:1` to `5000:1000:1000` (and always reduce by the
  GCD — a good implementation does it for you, but your *config* should already be minimal).
* **Convert real-valued capacities to integers** by scaling and rounding: capacities
  `0.3, 0.7` → `3, 7`; `1.5, 1, 1` → `3, 2, 2`. Rounding error ≤ 0.5 / scale — pick a scale that
  makes the error acceptable (a 1% canary needs weights like `1:99`, not `0:1`).
* **Derive weights from measurement, not guesses.** Load-test one instance of each type, compare
  sustainable throughput at your latency target, and use the ratio. vCPU count is a reasonable
  first approximation but ignores memory bandwidth, network, cache sizes and noisy neighbors.
* **Weights are relative.** `2:1` and `200:100` are identical. Adding a server changes everyone's
  *fraction* (`w_i / W`), not their weight.

### 13.2 Changing weights and membership while running

| Event | Naive approach | Recommended |
|---|---|---|
| Weight change | mutate in place | build a **new** scheduler, atomic pointer swap (RCU style) |
| Server added/removed | mutate arrays under lock | same: rebuild from the immutable backend table |
| Smooth WRR, in-place weight change | keep stale credits | **reset credits to 0** (or scale them); stale credits were measured against the *old* `W` and can starve/burst a node |
| Classic WRR | change weights only | recompute `g`, `maxW`, reset `i = -1`, `cw = 0` |
| Table | edit entries | rebuild the whole table; never mutate a live one |

Two subtleties:

1. **Resetting synchronizes fleets.** If every balancer resets to phase 0 on the same config push,
   they all hammer the first server of the cycle together (section 4.5). Reset, then **randomize
   the start phase**.
2. **Rebuilding discards position in the cycle.** After a rebuild the next pick restarts the cycle.
   For *frequent* tiny changes (e.g. an autoscaler flapping a weight every second), this biases
   short-term shares toward whichever server leads the cycle. Rate-limit the changes, or use EDF
   where only one server's key changes.

### 13.3 Health: failure, ejection, recovery

```
              probe ok x N                 weight restored gradually
   +--------+ ------------> +--------------+ ----------------------> +--------+
   |  DOWN  |               | SLOW_START   |                         |   UP   |
   +--------+ <------------ +--------------+                         +--------+
        ^      probe fails        |                                       |
        |                         | probe fails                           |
        |                         v                                       |
        |                    (back to DOWN)                               |
        +-------------------------------------------------- passive: errors/timeouts
                                                         exceed threshold (eject)
              +----------+
   operator-> | DRAINING |  weight -> 0 : no NEW requests, existing ones finish
              +----------+
```

* **Ejecting a server = remove it from the scheduler** (or set its weight to 0) and rebuild. The
  remaining servers' *relative* proportions stay exactly right.
* **Do not "skip on pick"** (pick a down server, then walk to the next one) without thinking: in
  index-order schedulers like classic WRR, the next server in the list silently absorbs the whole
  share of the down server. If you must retry within a request, call `Next()` again (smooth/EDF
  then spread the retried picks according to credits) or exclude the failed server for that
  request only.
* **Effective weight (nginx-style):** on failure, temporarily scale a server's weight down; on
  success, restore it step by step. The server's share fades and recovers smoothly instead of
  flapping 0 ↔ 100%.
* **Panic mode.** If *every* server looks unhealthy, ejecting them all makes things worse. Real
  proxies fall back to routing to all of them (ignoring health) when too few healthy ones remain.

### 13.4 Slow start and draining

A freshly started server has cold caches, an unwarmed JIT, empty connection pools; sending it its
full share instantly can topple it. **Slow start** ramps the *effective weight* over `T` seconds:

```
   effective weight
      w  |                                  ____________  <- target weight
         |                           _____/
         |                    _____/
         |             _____/            linear ramp:  w_eff(t) = max(1, floor(w * t / T))
       1 |_______/
         +-------+--------+--------+-------+----> time since healthy
         0      T/4      T/2     3T/4      T
```

Every change of `w_eff` is a weight change (13.2): batch them (e.g. update once per second), and
keep a minimum weight ≥ 1 so the server still receives *some* traffic to warm up. **Draining** is the
reverse: set weight to 0 (HAProxy and Envoy both expose this), wait for in-flight requests, then
remove.

### 13.5 Canary and progressive delivery

A canary at 1% is `weights = 1 : 99`.

* WRR delivers **exactly 1 request in every 100** from each balancer instance. (Weighted random
  would give 100 ± 10 per 10,000 — section 11.)
* **Where** in the cycle does the canary land? Smooth WRR puts it mid-cycle: the canary is pick
  #51 of each 100 (`50 main, canary, 49 main`). Classic WRR puts it *last* (99 main picks, then the
  canary). Both give 1%; on a short window the two differ in *when* the first canary hit occurs.
* Each of `K` balancers sends exactly 1 canary request per 100 of *its own* requests, so the fleet
  share is 1% too. But after a synchronized restart all `K` balancers fire their canary request
  at the same instant (4.5) — randomize the phases.
* Per-balancer exactness is lost if requests are **sticky** (13.9) or **retried** (13.10).

### 13.6 Many balancers, many workers

* Multi-process proxies often keep **one scheduler copy per worker** (nginx does unless a shared
  memory zone is configured). That is fine for long-run proportions; short-term lag adds up across
  workers (`workers x < 1 pick`).
* Whether in one process or across a fleet: **randomize the initial phase**.
* If you *need* a globally exact sequence across instances, you need shared state (a central
  atomic counter) — usually not worth the latency and the new single point of failure.

### 13.7 WRR is blind to cost; add feedback when needed

WRR balances **counts**, not **work**. Two situations break it:

1. **Heterogeneous request cost**: a few requests cost 1000x the median (reports, uploads).
   Servers that happen to receive them run hot while counts are perfectly balanced.
2. **Long-lived connections** (WebSockets, gRPC streams, DB pools): WRR balances *connection
   arrivals*, but if connections live minutes/hours the *concurrent* load drifts away from the
   weights as old connections close at different times.

Remedies, in increasing sophistication:

| Technique | Idea |
|---|---|
| **Weighted least connections (WLC)** | pick the server minimizing `active_i / w_i`. Weights still express capacity; in-flight count expresses current load |
| **Peak-EWMA / latency-aware** | prefer low observed latency, weight by capacity |
| **Power of two choices** | sample 2 servers, take the less loaded; extremely robust at scale |
| **Server-reported load feedback** | servers report utilization/QPS; the balancer periodically recomputes WRR weights (the approach of gRPC's weighted round robin policy). Smooth with an EWMA, clamp the rate of change, and add hysteresis — otherwise the control loop oscillates |

A common, sound compromise: WRR (or EDF) for steady proportional routing **plus** a circuit
breaker/outlier detector for the pathological cases.

### 13.8 Layers where weights are applied

| Layer | Mechanism | Granularity / caveats |
|---|---|---|
| DNS (weighted records) | probabilistic answers | cached by resolvers; shares drift; coarse |
| L4 (IPVS, cloud NLB) | per **connection** | long-lived connections ⇒ load drift (13.7) |
| L7 (nginx, HAProxy, Envoy, ALB) | per **request** | best granularity; HTTP/2 multiplexing means one connection carries many requests |
| Service mesh sidecars | per request/endpoint | weights may come from the control plane (xDS) |

### 13.9 Sticky sessions

Session affinity (cookie, source-IP hash) overrides WRR for returning clients. WRR then only
governs *new* sessions, and the achieved traffic share equals the *session* share weighted by how
long and how heavy each session is. If you need exact traffic fractions (canary!), avoid stickiness
or apply the canary decision **at session creation** and document that the share is of sessions.

### 13.10 Retries

A retried request consumes a second `Next()`. Count it or not consciously: if you retry on a *different*
server, the retry goes through the scheduler too (usually desired). Cap retries (a retry budget) so
a sick backend cannot multiply the load.

### 13.11 Observability

Track and alert on **realized share vs intended share** per backend over a window
(`requests_i / total` vs `w_i / W`), maximum same-backend streak, scheduler lock wait time, and
config version per balancer instance. A drift between realized and intended share is the first
sign of stale configs, stickiness effects, or a bug.

### 13.12 Numeric limits (do the arithmetic once)

| Algorithm | Quantity that grows | Safe if |
|---|---|---|
| Classic | `cw <= maxW` | `maxW` fits the integer type |
| Smooth | `current` in `(-W, n*W)` | use 64-bit if `n * W` may exceed `2^31`. In C use `int64_t`, not `long` (32-bit on Windows) |
| EDF | `(2*n_i + 1) * w_j` with `n_i <= w_i` | products stay under `2^64` if each weight `< 2^31` |
| Table | index `ctr % len` | `ctr` is `u64` — it would take centuries to wrap; but **never** use a signed 32-bit counter (negative modulo!) |
| All | validation | reject negative weights; reject "all weights zero"; avoid `% 0` on empty lists |

---

## 14. Concurrency design

`Next()` is on the hot path of every request, so how you protect its state matters as much as the
algorithm.

```
  Design A: one global mutex           Design B: sharded schedulers       Design C: immutable + atomic
  ---------------------------          ---------------------------        ---------------------------
   thread 1 --\                         thread 1 --> [sched copy 1]         thread 1 --\
   thread 2 ---+--> [ MUTEX ]           thread 2 --> [sched copy 2]         thread 2 ---+--> ctr.fetch_add
   thread 3 --/      | state            thread 3 --> [sched copy 3]         thread 3 --/        |
                     v                  (each with a different phase)                           v
                 Next()                                                              seq[ctr % len]  (read-only)

   + simplest, exact global order       + no contention, scales linearly    + lock-free, one atomic word
   - contention under many cores        - proportions hold per copy;        - needs rebuild+swap on change
   - lock convoy at high QPS              global sequence not exact         - one hot cache line
```

**Design A (what the shipped smooth/classic code does).** A `Mutex`/`pthread_mutex_t` around the
critical section. The critical section is tiny (a loop over `n` integers), so an uncontended lock
costs tens of nanoseconds. Contention appears at millions of picks per second on many cores. Use
this unless you have measured a problem.

**Design B (shard per thread/worker).** Each worker owns its own scheduler with a random phase. No
locks, no sharing. Fleet-wide proportions are still exact in the long run; short-term lag is the
sum of per-shard lags. This is how multi-process proxies naturally behave.

**Design C (immutable table + atomic counter).** `Next()` = one `fetch_add` and one array read.
Memory ordering: `Relaxed` is enough, since the counter is the only mutable shared datum and the
table is published (before threads read it) by whatever synchronized the pointer swap
(`Release`/`Acquire` on the pointer, or `Arc`/atomic pointer in Rust/Go). Use one counter per
thread if a single counter's cache line becomes the bottleneck; pad counters to separate cache
lines to avoid **false sharing**.

**Config swap (RCU style):**

```
   control plane:                        data plane threads:
     new = build(weights)                  s = atomic_load(&current)    // Acquire
     atomic_store(&current, new)           pick = s.Next()
     // reclaim old after a grace period   // old scheduler stays valid until all readers left
     //  (GC languages: just drop the ref;  C: refcount / hazard pointers / epoch reclamation)
```

---

## 15. Proofs (why the algorithms are correct)

Understanding *why* these algorithms work is what lets you modify them safely.

### 15.1 Classic WRR gives exact proportions

Let `g = gcd(w_i)`; every `w_i` and `maxW` is a multiple of `g`.

* The level `cw` takes the values `maxW, maxW-g, maxW-2g, ..., g` in order, then resets. That is
  `maxW/g` levels per cycle (when `cw` reaches `0` it resets to `maxW`).
* At a given level, the algorithm makes one lap over servers `0..n-1` in index order and returns
  every server with `w_i >= cw` exactly once. (The index only wraps once the lap is complete, and
  the wrap is exactly what lowers the level.)
* Server `i` satisfies `w_i >= cw` at the levels `g, 2g, ..., w_i` — that is `w_i/g` levels.

So server `i` is returned `w_i/g` times per cycle and a cycle has `sum(w_i/g) = W/g` picks. ∎
A server with `w_i = 0` is eligible at no level. Termination: the max-weight server is eligible at
every level, so the inner loop never spins for more than one extra lap.

### 15.2 Smooth WRR: three facts

Let `c_i(t)` be server `i`'s credit **after** pick `t` (`c_i(0) = 0`), `a_i(t)` the credit **after
the salary step** of pick `t`, `p_i(t)` the number of picks of `i` among the first `t`.

**Fact 1 — money is conserved:** `sum_i c_i(t) = 0` for all `t`.
Each pick adds `sum w_i = W` in salaries and subtracts `W` from the winner. By induction from
`c(0) = 0`. ∎

**Fact 2 — credit is a ledger of lag:** `c_i(t) = t*w_i - W*p_i(t)`.
Each pick adds `w_i` to `i`, and `W` is subtracted exactly when `i` wins. ∎
Rearranged: `p_i(t) - t*w_i/W = -c_i(t)/W`. **The lag of server `i` is its credit divided by `W`.**
Bounding credit is bounding lag.

**Fact 3 — credit never drops to `-W`:** `c_i(t) > -W` for all `t`.
Credit only decreases when `i` wins. If `i` wins at pick `t`, it has the maximum `a`. Because
`sum_j a_j(t) = W` (Fact 1 before the salary step, plus `W` of salary), the maximum is at least the
average, so `a_i(t) >= W/n > 0`. After paying, `c_i(t) = a_i(t) - W > -W`. Between wins, credit only
grows. ∎

**Consequence A — exact periodicity.** After `t = W` picks, Fact 2 gives
`c_i(W) = W*w_i - W*p_i(W) = W * (w_i - p_i(W))`, a multiple of `W`. By Fact 3 it is `> -W`, hence
`>= 0`. By Fact 1 the credits sum to zero. A sum of non-negative numbers equal to zero means every
`c_i(W) = 0`, i.e. **`p_i(W) = w_i` and the state is back to all zeros.** So the sequence is
periodic with period `W`, and every cycle contains each server exactly `w_i` times. ∎
(Dividing all weights by `g` first gives period `W/g`.)

**Consequence B — never more than one pick ahead.** From Fact 2 and Fact 3,
`p_i(t) - t*w_i/W = -c_i(t)/W < 1`. In the measured data the *behind* side was also always below 1
pick (0.43–0.76 across all tests; a loose analytic bound is `< n`).

### 15.3 EDF-WRR gives exact proportions

The deadlines of server `i` are `(k + 1/2)/w_i` for `k = 0, 1, 2, ...`. Those with `k = 0..w_i - 1`
are all `< 1` (the largest is `(w_i - 1/2)/w_i < 1`); the next one, `(w_i + 1/2)/w_i`, is `> 1`.
Serving in global deadline order means the first `sum(w_i) = W` picks are *exactly* the
deadlines below 1 — server `i` appears `w_i` times. The deadlines of the next cycle are those of
the first shifted by 1 (`1 + (k + 1/2)/w_i`), and ties are broken by index in both, so the sequence is
periodic with period `W`. Resetting the counters after `W` picks implements this shift without
growing numbers. ∎

### 15.4 Table WRR

By construction it replays one period of the builder (Consequence A or 15.3), modulo the length.
GCD reduction preserves proportions because every `w_i/g` keeps the ratios. ∎

### 15.5 The pigeonhole floor on bursts

If one server `d` owns `w_d` of the `W` slots of a cyclic schedule and the other `W - w_d` slots
belong to *others*, those others cut the cycle into at most `W - w_d` runs of `d` (cyclically), so
some run has length at least `ceil(w_d / (W - w_d))`. For `100:1:1`: `ceil(100/2) = 50`. No
algorithm can do better; the gap between 50 and what an algorithm achieves (67 smooth, 100 classic)
is its inefficiency.

---

## 16. Implementations: Go, C, Rust

All three implement the same five ideas with the same behavior: **Classic**, **Smooth**,
**EDF**, **Table** and the shared helpers (validation, gcd). Every program prints the same
sequences and asserts them, so you can compare language idioms line by line.

| Concern | Go | C11 | Rust |
|---|---|---|---|
| Lock | `sync.Mutex` + `defer` | `pthread_mutex_t` | `std::sync::Mutex` |
| Lock-free counter | `atomic.Uint64` | `_Atomic uint64_t` + `atomic_fetch_add_explicit` | `AtomicU64` + `fetch_add(Relaxed)` |
| Errors | `error` values | `NULL` return | `Result<_, WrrError>` |
| Memory | GC | explicit `*_free()` | ownership / RAII |
| EDF heap | `container/heap` | O(n) scan (see note in code) | `BinaryHeap` with reversed `Ord` |
| Verified with | `go vet`, `go run -race` | `-Wall -Wextra`, ASan+UBSan, TSan | `rustc --test`, 7 unit tests |

Design decisions worth noticing:

* **Validation first** (`validate`): reject negative weights and "all zero" — otherwise classic
  would loop forever and smooth would index an empty array.
* **Zero-weight servers are dropped** in smooth/EDF/table and are naturally excluded in classic.
* **Classic keeps `i` and `cw`** exactly as in the LVS pseudocode. The Rust version emulates
  "start at `-1`" with a `first` flag because `usize` cannot be negative.
* **Strict `>` for ties** in smooth (first server wins) and "lower index wins" in EDF. Ties must be
  deterministic or your tests become flaky.
* **Rust returns `&str` tied to `&self`** — to hand out a reference while a `MutexGuard` is alive,
  names live in an immutable `Vec<String>` *outside* the mutex (the borrow checker made us
  separate "immutable identity" from "mutable state", which is the right design anyway).
* **C uses `int64_t`/`uint64_t`**, not `long`, so credits do not overflow on 32-bit-`long` platforms.
* **The table takes a `start` phase** in all three languages (section 4.5).

### 16.1 Go

File layout: `main.go` (common types, Classic, Smooth, demo/tests), `edf.go`, `table.go`
(the same package `main`). Run with:

```bash
go mod init wrr && go vet ./... && go run -race .
```

**`main.go`**

```go
// Weighted Round Robin in Go: Classic (LVS/GCD) and Smooth (nginx) schedulers.
// Run:  go run main.go
package main

import (
	"errors"
	"fmt"
	"strings"
	"sync"
	"sync/atomic"
)

// ---------------------------------------------------------------- common ----

// Server is one backend with a static, non-negative integer weight.
type Server struct {
	Name   string
	Weight int
}

// Scheduler is the contract every WRR variant satisfies.
type Scheduler interface {
	Next() (string, bool) // false => nothing selectable
}

var ErrNoCapacity = errors.New("wrr: need at least one server with weight > 0")

func validate(servers []Server) error {
	any := false
	for _, s := range servers {
		if s.Weight < 0 {
			return fmt.Errorf("wrr: negative weight for %q", s.Name)
		}
		if s.Weight > 0 {
			any = true
		}
	}
	if !any {
		return ErrNoCapacity
	}
	return nil
}

func gcd(a, b int) int {
	for b != 0 {
		a, b = b, a%b
	}
	return a
}

// --------------------------------------------------------- classic (LVS) ----

// Classic keeps a rotating index i and a "current weight" cw that sweeps
// from maxW down to gcd (step = gcd). A server is eligible while w >= cw.
// Result: heavy servers are picked in BURSTS (aaaaabc for 5:1:1).
type Classic struct {
	mu      sync.Mutex
	servers []Server
	i, cw   int
	g, maxW int
}

func NewClassic(servers []Server) (*Classic, error) {
	if err := validate(servers); err != nil {
		return nil, err
	}
	c := &Classic{servers: append([]Server(nil), servers...), i: -1}
	for _, s := range c.servers {
		c.g = gcd(c.g, s.Weight) // gcd(0,x) == x, so zero weights are harmless
		if s.Weight > c.maxW {
			c.maxW = s.Weight
		}
	}
	return c, nil
}

func (c *Classic) Next() (string, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	n := len(c.servers)
	for {
		c.i = (c.i + 1) % n
		if c.i == 0 { // completed a lap: lower the bar
			c.cw -= c.g
			if c.cw <= 0 {
				c.cw = c.maxW
			}
		}
		if c.servers[c.i].Weight >= c.cw {
			return c.servers[c.i].Name, true
		}
	}
}

// ---------------------------------------------------------- smooth (nginx) --

type node struct {
	name    string
	weight  int // configured weight (static)
	current int // running credit; sum over all nodes is always 0 between calls
}

// Smooth: every round each node earns `weight` credit, the richest node wins,
// and the winner pays the total weight. Picks are INTERLEAVED (aabacaa for 5:1:1).
type Smooth struct {
	mu    sync.Mutex
	nodes []node
}

func NewSmooth(servers []Server) (*Smooth, error) {
	if err := validate(servers); err != nil {
		return nil, err
	}
	s := &Smooth{}
	for _, sv := range servers {
		if sv.Weight > 0 { // zero-weight nodes can never win; drop them
			s.nodes = append(s.nodes, node{name: sv.Name, weight: sv.Weight})
		}
	}
	return s, nil
}

func (s *Smooth) Next() (string, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	total, best := 0, -1
	for i := range s.nodes {
		n := &s.nodes[i]
		n.current += n.weight
		total += n.weight
		if best == -1 || n.current > s.nodes[best].current { // strict >: first wins ties
			best = i
		}
	}
	s.nodes[best].current -= total
	return s.nodes[best].name, true
}

// SetWeight changes a weight at runtime. The zero-sum invariant survives any
// weight change, but stored credits were measured against the OLD total weight
// and can be far too large/small for the new one (a node could be starved or
// burst). Resetting all credits to 0 is the simple, safe choice.
func (s *Smooth) SetWeight(name string, w int) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	for i := range s.nodes {
		if s.nodes[i].name == name && w > 0 {
			s.nodes[i].weight = w
			for j := range s.nodes {
				s.nodes[j].current = 0
			}
			return true
		}
	}
	return false
}

// ---------------------------------------------------------------- helpers ---

func take(s Scheduler, n int) string {
	var b strings.Builder
	for i := 0; i < n; i++ {
		name, _ := s.Next()
		b.WriteString(name)
	}
	return b.String()
}

func maxRun(seq string) int {
	best, run := 0, 0
	for i := range seq {
		if i > 0 && seq[i] == seq[i-1] {
			run++
		} else {
			run = 1
		}
		if run > best {
			best = run
		}
	}
	return best
}

func must(cond bool, msg string) {
	if !cond {
		panic("assertion failed: " + msg)
	}
}

func main() {
	servers := []Server{{"a", 5}, {"b", 1}, {"c", 1}}

	c, _ := NewClassic(servers)
	cs := take(c, 14)
	fmt.Println("classic:", cs, "maxRun =", maxRun(cs))
	must(cs == "aaaaabcaaaaabc", "classic sequence")

	s, _ := NewSmooth(servers)
	ss := take(s, 14)
	fmt.Println("smooth :", ss, "maxRun =", maxRun(ss))
	must(ss == "aabacaaaabacaa", "smooth sequence")

	// proportionality over many full cycles (7 picks per cycle)
	for _, mk := range []func() Scheduler{
		func() Scheduler { x, _ := NewClassic(servers); return x },
		func() Scheduler { x, _ := NewSmooth(servers); return x },
	} {
		sch := mk()
		cnt := map[string]int{}
		for i := 0; i < 7000; i++ {
			n, _ := sch.Next()
			cnt[n]++
		}
		must(cnt["a"] == 5000 && cnt["b"] == 1000 && cnt["c"] == 1000, "proportions")
	}

	// zero weight server never selected; gcd reduction (10:20:30 behaves like 1:2:3)
	z, _ := NewClassic([]Server{{"x", 10}, {"y", 20}, {"z", 30}, {"off", 0}})
	zs := take(z, 12)
	fmt.Println("classic 10:20:30:0 ->", zs)
	must(!strings.Contains(zs, "off"), "zero weight")

	// concurrency smoke test (run with -race to see it is clean)
	sc, _ := NewSmooth(servers)
	var wg sync.WaitGroup
	var mu sync.Mutex
	total := map[string]int{}
	for g := 0; g < 8; g++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			local := map[string]int{}
			for i := 0; i < 7000; i++ {
				n, _ := sc.Next()
				local[n]++
			}
			mu.Lock()
			for k, v := range local {
				total[k] += v
			}
			mu.Unlock()
		}()
	}
	wg.Wait()
	must(total["a"] == 40000 && total["b"] == 8000 && total["c"] == 8000, "concurrent totals")
	fmt.Println("concurrent totals:", total)

	// EDF (heap, exact cross-multiplication)
	e, _ := NewEDF(servers)
	es := take(e, 14)
	fmt.Println("edf    :", es, "maxRun =", maxRun(es))
	must(es[:7] == es[7:], "edf periodic")
	cnt := map[byte]int{}
	for i := 0; i < 7; i++ {
		cnt[es[i]]++
	}
	must(cnt['a'] == 5 && cnt['b'] == 1 && cnt['c'] == 1, "edf cycle counts")

	// Precomputed table (lock-free); gcd-reduced cycle for 10:20:30 is only 6 long
	tb, _ := NewTable(servers, 0)
	ts := take(tb, 14)
	fmt.Println("table  :", ts)
	must(ts == "aabacaaaabacaa", "table == smooth")
	tb2, _ := NewTable([]Server{{"x", 10}, {"y", 20}, {"z", 30}}, 3)
	must(len(tb2.seq) == 6, "gcd-reduced table length")
	var wg2 sync.WaitGroup
	var hits [3]atomic.Int64
	for g := 0; g < 8; g++ {
		wg2.Add(1)
		go func() {
			defer wg2.Done()
			for i := 0; i < 7000; i++ {
				n, _ := tb.Next()
				hits[n[0]-'a'].Add(1)
			}
		}()
	}
	wg2.Wait()
	must(hits[0].Load() == 40000 && hits[1].Load() == 8000 && hits[2].Load() == 8000, "table concurrent")

	// dynamic reweight
	s2, _ := NewSmooth(servers)
	s2.SetWeight("a", 1)
	fmt.Println("smooth after a:5->1 :", take(s2, 6))

	_, err := NewClassic([]Server{{"a", 0}})
	must(err == ErrNoCapacity, "no capacity error")
	fmt.Println("OK")
}
```

**`edf.go`**

```go
package main

import (
	"container/heap"
	"sync"
)

// EDF is an exact, overflow-free "earliest virtual deadline first" WRR.
//
// Server i's k-th pick (k = 0,1,2,...) has virtual deadline (k + 1/2) / w_i
// (the MIDPOINT of its ideal slot; using k+1 instead gives bursty output).
// We always serve the smallest deadline; ties go to the lower index.
// Deadlines are compared by CROSS-MULTIPLICATION, so there is no float error:
//
//	(2n_i+1)/(2w_i) < (2n_j+1)/(2w_j)  <=>  (2n_i+1)*w_j < (2n_j+1)*w_i
//
// After exactly W = sum(w) picks every server has been picked exactly w_i
// times, so counters are reset to 0 and stay small forever.
// Cost: O(log n) per pick, and weights can be handled per-server without
// scanning all servers.
type EDF struct {
	mu    sync.Mutex
	items edfHeap
	total int // W
	done  int // picks since last reset
}

type edfItem struct {
	name   string
	weight uint64
	n      uint64 // picks in the current cycle
	idx    int    // stable tie-break (config order)
}

type edfHeap []*edfItem

func (h edfHeap) Len() int { return len(h) }
func (h edfHeap) Less(i, j int) bool {
	l := (2*h[i].n + 1) * h[j].weight
	r := (2*h[j].n + 1) * h[i].weight
	if l != r {
		return l < r
	}
	return h[i].idx < h[j].idx
}
func (h edfHeap) Swap(i, j int) { h[i], h[j] = h[j], h[i] }
func (h *edfHeap) Push(x any)   { *h = append(*h, x.(*edfItem)) }
func (h *edfHeap) Pop() any {
	old := *h
	x := old[len(old)-1]
	*h = old[:len(old)-1]
	return x
}

func NewEDF(servers []Server) (*EDF, error) {
	if err := validate(servers); err != nil {
		return nil, err
	}
	e := &EDF{}
	for i, s := range servers {
		if s.Weight > 0 {
			e.items = append(e.items, &edfItem{name: s.Name, weight: uint64(s.Weight), idx: i})
			e.total += s.Weight
		}
	}
	heap.Init(&e.items)
	return e, nil
}

func (e *EDF) Next() (string, bool) {
	e.mu.Lock()
	defer e.mu.Unlock()
	top := e.items[0]
	name := top.name
	top.n++
	heap.Fix(&e.items, 0)
	e.done++
	if e.done == e.total { // every server is exactly at n == weight: periodic reset
		for _, it := range e.items {
			it.n = 0
		}
		e.done = 0 // all keys equal-shifted, heap order still valid? re-init to be safe
		heap.Init(&e.items)
	}
	return name, true
}
```

**`table.go`**

```go
package main

import "sync/atomic"

// Table precomputes ONE full cycle of the smooth sequence (length W/g) and then
// serves picks with a single atomic increment: lock-free, O(1), cache friendly.
// Rebuild (and atomically swap the pointer) whenever weights or membership change.
type Table struct {
	names []string
	seq   []uint32 // indices into names
	ctr   atomic.Uint64
}

// NewTable builds the cycle. `start` lets each balancer instance begin at a
// different phase so a fleet restarted together does not hammer server #0.
func NewTable(servers []Server, start uint64) (*Table, error) {
	if err := validate(servers); err != nil {
		return nil, err
	}
	g := 0
	for _, s := range servers {
		g = gcd(g, s.Weight)
	}
	t := &Table{}
	var w, cur []int
	total := 0
	for _, s := range servers {
		if s.Weight > 0 {
			t.names = append(t.names, s.Name)
			w = append(w, s.Weight/g)
			total += s.Weight / g
		}
	}
	cur = make([]int, len(w))
	t.seq = make([]uint32, 0, total)
	for step := 0; step < total; step++ { // exactly one smooth cycle
		best := 0
		for i := range w {
			cur[i] += w[i]
			if cur[i] > cur[best] {
				best = i
			}
		}
		cur[best] -= total
		t.seq = append(t.seq, uint32(best))
	}
	t.ctr.Store(start)
	return t, nil
}

func (t *Table) Next() (string, bool) {
	i := t.ctr.Add(1) - 1
	return t.names[t.seq[i%uint64(len(t.seq))]], true
}
```

Program output (real):

```text
classic: aaaaabcaaaaabc maxRun = 5
smooth : aabacaaaabacaa maxRun = 4
classic 10:20:30:0 -> zyzxyzzyzxyz
concurrent totals: map[a:40000 b:8000 c:8000]
edf    : aaabcaaaaabcaa maxRun = 5
table  : aabacaaaabacaa
smooth after a:5->1 : abcabc
OK
```

### 16.2 C (C11)

Single file. Build and run with sanitizers (recommended while developing):

```bash
gcc -std=c11 -O2 -Wall -Wextra -pthread -fsanitize=address,undefined wrr.c -o wrr && ./wrr
gcc -std=c11 -O2 -Wall -Wextra -pthread -fsanitize=thread wrr.c -o wrr_tsan && ./wrr_tsan
```

**`wrr.c`**

```c
/* Weighted Round Robin in C11: Classic (LVS/GCD) and Smooth (nginx).
 * Build: gcc -std=c11 -O2 -Wall -Wextra -pthread wrr.c -o wrr && ./wrr
 */
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <assert.h>

typedef struct {
    const char *name;
    int weight;               /* static, >= 0 */
} server_t;

static int gcd_int(int a, int b) {
    while (b != 0) { int t = a % b; a = b; b = t; }
    return a;
}

/* returns 0 on success, -1 on invalid input */
static int validate(const server_t *s, size_t n) {
    int any = 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i].weight < 0) return -1;
        if (s[i].weight > 0) any = 1;
    }
    return any ? 0 : -1;
}

/* ------------------------------------------------------ classic (LVS) --- */
typedef struct {
    pthread_mutex_t mu;
    server_t *servers;
    size_t n;
    int64_t i;                /* last index returned, starts at -1 */
    int cw;                   /* current weight bar, sweeps maxw -> gcd */
    int g, maxw;
} classic_t;

classic_t *classic_new(const server_t *s, size_t n) {
    if (validate(s, n) != 0) return NULL;
    classic_t *c = calloc(1, sizeof *c);
    if (!c) return NULL;
    c->servers = malloc(n * sizeof *s);
    if (!c->servers) { free(c); return NULL; }
    memcpy(c->servers, s, n * sizeof *s);
    c->n = n; c->i = -1;
    for (size_t k = 0; k < n; k++) {
        c->g = gcd_int(c->g, s[k].weight);
        if (s[k].weight > c->maxw) c->maxw = s[k].weight;
    }
    pthread_mutex_init(&c->mu, NULL);
    return c;
}

const char *classic_next(classic_t *c) {
    const char *out;
    pthread_mutex_lock(&c->mu);
    for (;;) {
        c->i = (c->i + 1) % (int64_t)c->n;
        if (c->i == 0) {                  /* finished a lap: lower the bar */
            c->cw -= c->g;
            if (c->cw <= 0) c->cw = c->maxw;
        }
        if (c->servers[c->i].weight >= c->cw) { out = c->servers[c->i].name; break; }
    }
    pthread_mutex_unlock(&c->mu);
    return out;
}

void classic_free(classic_t *c) {
    if (!c) return;
    pthread_mutex_destroy(&c->mu);
    free(c->servers);
    free(c);
}

/* ------------------------------------------------------ smooth (nginx) --- */
typedef struct {
    const char *name;
    int64_t weight;           /* configured */
    int64_t current;          /* running credit; sums to 0 between calls */
} node_t;

typedef struct {
    pthread_mutex_t mu;
    node_t *nodes;
    size_t n;
} smooth_t;

smooth_t *smooth_new(const server_t *s, size_t n) {
    if (validate(s, n) != 0) return NULL;
    smooth_t *w = calloc(1, sizeof *w);
    if (!w) return NULL;
    w->nodes = calloc(n, sizeof *w->nodes);
    if (!w->nodes) { free(w); return NULL; }
    for (size_t k = 0; k < n; k++) {
        if (s[k].weight > 0) {            /* drop zero-weight nodes */
            w->nodes[w->n].name = s[k].name;
            w->nodes[w->n].weight = s[k].weight;
            w->n++;
        }
    }
    pthread_mutex_init(&w->mu, NULL);
    return w;
}

const char *smooth_next(smooth_t *w) {
    pthread_mutex_lock(&w->mu);
    int64_t total = 0;
    size_t best = 0;
    for (size_t k = 0; k < w->n; k++) {
        w->nodes[k].current += w->nodes[k].weight;
        total += w->nodes[k].weight;
        if (k == 0 || w->nodes[k].current > w->nodes[best].current) best = k; /* first wins ties */
    }
    w->nodes[best].current -= total;
    const char *out = w->nodes[best].name;
    pthread_mutex_unlock(&w->mu);
    return out;
}

void smooth_free(smooth_t *w) {
    if (!w) return;
    pthread_mutex_destroy(&w->mu);
    free(w->nodes);
    free(w);
}


/* ------------------------------------- EDF (virtual deadline), O(n) scan --- */
/* k-th pick (k=0,1,..) of server i has deadline (k+1/2)/w_i. Smallest wins,
 * ties -> lower index. Exact via cross-multiplication. Counters reset after W
 * picks. For large n replace the scan with a binary min-heap (O(log n)). */
typedef struct {
    pthread_mutex_t mu;
    const char **names;
    uint64_t *weight, *cnt;
    size_t n;
    uint64_t total, done;
} edf_t;

edf_t *edf_new(const server_t *s, size_t n) {
    if (validate(s, n) != 0) return NULL;
    edf_t *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->names  = calloc(n, sizeof *e->names);
    e->weight = calloc(n, sizeof *e->weight);
    e->cnt    = calloc(n, sizeof *e->cnt);
    if (!e->names || !e->weight || !e->cnt) { free(e->names); free(e->weight); free(e->cnt); free(e); return NULL; }
    for (size_t k = 0; k < n; k++) {
        if (s[k].weight > 0) {
            e->names[e->n] = s[k].name;
            e->weight[e->n] = (uint64_t)s[k].weight;
            e->total += (uint64_t)s[k].weight;
            e->n++;
        }
    }
    pthread_mutex_init(&e->mu, NULL);
    return e;
}

const char *edf_next(edf_t *e) {
    pthread_mutex_lock(&e->mu);
    size_t best = 0;
    for (size_t k = 1; k < e->n; k++) {
        uint64_t l = (2 * e->cnt[k] + 1) * e->weight[best];     /* dl_k    < dl_best ? */
        uint64_t r = (2 * e->cnt[best] + 1) * e->weight[k];
        if (l < r) best = k;                                          /* strict: lower index wins ties */
    }
    e->cnt[best]++;
    const char *out = e->names[best];
    if (++e->done == e->total) {                                      /* cycle complete: reset */
        memset(e->cnt, 0, e->n * sizeof *e->cnt);
        e->done = 0;
    }
    pthread_mutex_unlock(&e->mu);
    return out;
}

void edf_free(edf_t *e) {
    if (!e) return;
    pthread_mutex_destroy(&e->mu);
    free(e->names); free(e->weight); free(e->cnt); free(e);
}

/* ------------------------------- precomputed table (lock-free, O(1)) ------ */
typedef struct {
    _Atomic uint64_t ctr;
    const char **seq;         /* one smooth cycle of length W/g */
    size_t len;
} table_t;

table_t *table_new(const server_t *s, size_t n, uint64_t start) {
    if (validate(s, n) != 0) return NULL;
    int g = 0;
    for (size_t k = 0; k < n; k++) g = gcd_int(g, s[k].weight);
    int64_t total = 0;
    for (size_t k = 0; k < n; k++) total += s[k].weight / g;
    table_t *t = calloc(1, sizeof *t);
    if (!t) return NULL;
    t->seq = calloc((size_t)total, sizeof *t->seq);
    int64_t *cur = calloc(n, sizeof *cur);
    if (!t->seq || !cur) { free(t->seq); free(cur); free(t); return NULL; }
    t->len = (size_t)total;
    for (int64_t step = 0; step < total; step++) {
        size_t best = 0;
        for (size_t k = 0; k < n; k++) {
            cur[k] += s[k].weight / g;                /* weight 0 stays 0 and never wins */
            if (cur[k] > cur[best]) best = k;
        }
        cur[best] -= total;
        t->seq[step] = s[best].name;
    }
    free(cur);
    atomic_store(&t->ctr, start);
    return t;
}

const char *table_next(table_t *t) {
    uint64_t i = atomic_fetch_add_explicit(&t->ctr, 1, memory_order_relaxed);
    return t->seq[i % t->len];
}

void table_free(table_t *t) { if (t) { free(t->seq); free(t); } }

/* ------------------------------------------------------------ demo/test -- */
#define N_THREADS 8
#define PER_THREAD 7000

typedef struct { smooth_t *w; long a, b, c; } worker_t;

static void *worker(void *p) {
    worker_t *wk = p;
    for (int i = 0; i < PER_THREAD; i++) {
        const char *s = smooth_next(wk->w);
        if (s[0] == 'a') wk->a++; else if (s[0] == 'b') wk->b++; else wk->c++;
    }
    return NULL;
}

static void take_classic(classic_t *c, int n, char *buf) {
    for (int i = 0; i < n; i++) buf[i] = classic_next(c)[0];
    buf[n] = '\0';
}
static void take_smooth(smooth_t *w, int n, char *buf) {
    for (int i = 0; i < n; i++) buf[i] = smooth_next(w)[0];
    buf[n] = '\0';
}

int main(void) {
    server_t srv[] = {{"a", 5}, {"b", 1}, {"c", 1}};
    char buf[64];

    classic_t *c = classic_new(srv, 3);
    take_classic(c, 14, buf);
    printf("classic: %s\n", buf);
    assert(strcmp(buf, "aaaaabcaaaaabc") == 0);
    classic_free(c);

    smooth_t *s = smooth_new(srv, 3);
    take_smooth(s, 14, buf);
    printf("smooth : %s\n", buf);
    assert(strcmp(buf, "aabacaaaabacaa") == 0);
    smooth_free(s);

    edf_t *e = edf_new(srv, 3);
    for (int i = 0; i < 14; i++) buf[i] = edf_next(e)[0];
    buf[14] = '\0';
    printf("edf    : %s\n", buf);
    assert(strcmp(buf, "aaabcaaaaabcaa") == 0);
    edf_free(e);

    table_t *tbl = table_new(srv, 3, 0);
    for (int i = 0; i < 14; i++) buf[i] = table_next(tbl)[0];
    buf[14] = '\0';
    printf("table  : %s\n", buf);
    assert(strcmp(buf, "aabacaaaabacaa") == 0);
    table_free(tbl);
    server_t xyz[] = {{"x", 10}, {"y", 20}, {"z", 30}};
    table_t *t2 = table_new(xyz, 3, 3);
    assert(t2->len == 6);                              /* gcd-reduced cycle */
    table_free(t2);

    /* zero-weight is never picked */
    server_t z[] = {{"x", 10}, {"y", 20}, {"z", 30}, {"off", 0}};
    classic_t *zc = classic_new(z, 4);
    for (int i = 0; i < 600; i++) assert(strcmp(classic_next(zc), "off") != 0);
    classic_free(zc);

    /* invalid input */
    server_t bad[] = {{"a", 0}};
    assert(classic_new(bad, 1) == NULL && smooth_new(bad, 1) == NULL);

    /* concurrency: totals must be exact because picks are serialized by the mutex */
    smooth_t *cs = smooth_new(srv, 3);
    pthread_t th[N_THREADS];
    worker_t wk[N_THREADS] = {{0}};
    for (int i = 0; i < N_THREADS; i++) { wk[i].w = cs; pthread_create(&th[i], NULL, worker, &wk[i]); }
    long ta = 0, tb = 0, tc = 0;
    for (int i = 0; i < N_THREADS; i++) { pthread_join(th[i], NULL); ta += wk[i].a; tb += wk[i].b; tc += wk[i].c; }
    printf("concurrent totals: a=%ld b=%ld c=%ld\n", ta, tb, tc);
    assert(ta == 40000 && tb == 8000 && tc == 8000);
    smooth_free(cs);

    puts("OK");
    return 0;
}
```

Program output (real):

```text
classic: aaaaabcaaaaabc
smooth : aabacaaaabacaa
edf    : aaabcaaaaabcaa
table  : aabacaaaabacaa
concurrent totals: a=40000 b=8000 c=8000
OK
```

### 16.3 Rust

Single file, no dependencies:

```bash
rustc -O main.rs -o wrr && ./wrr          # demo
rustc --test main.rs -o t && ./t          # 7 unit tests
```

**`main.rs`**

```rust
//! Weighted Round Robin in Rust: Classic (LVS/GCD) and Smooth (nginx).
//! Run:  rustc -O main.rs -o wrr && ./wrr        Test: rustc --test main.rs -o t && ./t
use std::fmt;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrd};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct Server {
    pub name: String,
    pub weight: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WrrError {
    NoCapacity,
}
impl fmt::Display for WrrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "need at least one server with weight > 0")
    }
}
impl std::error::Error for WrrError {}

pub trait Scheduler {
    fn next(&self) -> &str;
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn validate(servers: &[Server]) -> Result<(), WrrError> {
    if servers.iter().any(|s| s.weight > 0) { Ok(()) } else { Err(WrrError::NoCapacity) }
}

// ------------------------------------------------------------ classic (LVS) --
struct ClassicState {
    i: usize,   // index of the *next* candidate to examine
    first: bool,
    cw: u32,    // current weight bar, sweeps max_w -> gcd
}

pub struct Classic {
    servers: Vec<Server>,
    g: u32,
    max_w: u32,
    state: Mutex<ClassicState>,
}

impl Classic {
    pub fn new(servers: Vec<Server>) -> Result<Self, WrrError> {
        validate(&servers)?;
        let g = servers.iter().fold(0, |a, s| gcd(a, s.weight));
        let max_w = servers.iter().map(|s| s.weight).max().unwrap();
        Ok(Self { servers, g, max_w, state: Mutex::new(ClassicState { i: 0, first: true, cw: 0 }) })
    }
}

impl Scheduler for Classic {
    fn next(&self) -> &str {
        let mut st = self.state.lock().unwrap();
        let n = self.servers.len();
        loop {
            // emulate "i = (i + 1) % n" starting from i = -1
            let idx = if st.first { st.first = false; 0 } else { (st.i + 1) % n };
            st.i = idx;
            if idx == 0 {
                st.cw = st.cw.saturating_sub(self.g);
                if st.cw == 0 {
                    st.cw = self.max_w;
                }
            }
            if self.servers[idx].weight >= st.cw {
                return &self.servers[idx].name;
            }
        }
    }
}

// ------------------------------------------------------------ smooth (nginx) --
struct Node {
    name: String,
    weight: i64,
    current: i64, // credit; sums to 0 between calls
}

pub struct Smooth {
    nodes: Mutex<Vec<Node>>,
    // Names are immutable after construction, so we can hand out &str safely
    // by keeping a parallel, never-mutated copy outside the lock.
    names: Vec<String>,
}

impl Smooth {
    pub fn new(servers: Vec<Server>) -> Result<Self, WrrError> {
        validate(&servers)?;
        let nodes: Vec<Node> = servers
            .into_iter()
            .filter(|s| s.weight > 0)
            .map(|s| Node { name: s.name, weight: s.weight as i64, current: 0 })
            .collect();
        let names = nodes.iter().map(|n| n.name.clone()).collect();
        Ok(Self { nodes: Mutex::new(nodes), names })
    }

    /// Change a weight at runtime. Credits were measured against the OLD total
    /// weight, so they are reset to 0 (zero-sum holds either way; this avoids
    /// starving or bursting a node under the new total).
    pub fn set_weight(&self, name: &str, w: u32) -> bool {
        if w == 0 { return false; }
        let mut nodes = self.nodes.lock().unwrap();
        match nodes.iter().position(|n| n.name == name) {
            Some(i) => {
                nodes[i].weight = w as i64;
                nodes.iter_mut().for_each(|n| n.current = 0);
                true
            }
            None => false,
        }
    }
}

impl Scheduler for Smooth {
    fn next(&self) -> &str {
        let mut nodes = self.nodes.lock().unwrap();
        let mut total = 0;
        let mut best = 0usize;
        for k in 0..nodes.len() {
            nodes[k].current += nodes[k].weight;
            total += nodes[k].weight;
            if nodes[k].current > nodes[best].current { best = k; } // strict >: first wins ties
        }
        nodes[best].current -= total;
        &self.names[best]
    }
}


// ------------------------------------------------------- EDF (virtual deadline) --
// k-th pick of server i (k = 0,1,..) has deadline (k + 1/2) / w_i. Smallest wins,
// ties go to the lower index. Compared by cross-multiplication => exact integers.
// After W picks every counter equals its weight, so we reset: counters stay tiny.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    n: u64,
    weight: u64,
    idx: usize,
}
impl Ord for Entry {
    fn cmp(&self, o: &Self) -> Ordering {
        let l = (2 * self.n + 1) * o.weight;
        let r = (2 * o.n + 1) * self.weight;
        // BinaryHeap is a MAX-heap, so reverse to pop the smallest deadline.
        l.cmp(&r).then(self.idx.cmp(&o.idx)).reverse()
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) }
}

struct EdfState {
    heap: BinaryHeap<Entry>,
    done: u64,
}

pub struct Edf {
    state: Mutex<EdfState>,
    names: Vec<String>,   // index == Entry.idx, immutable
    weights: Vec<u64>,
    total: u64,
}

impl Edf {
    pub fn new(servers: Vec<Server>) -> Result<Self, WrrError> {
        validate(&servers)?;
        let mut names = Vec::new();
        let mut weights = Vec::new();
        for s in servers.into_iter().filter(|s| s.weight > 0) {
            names.push(s.name);
            weights.push(s.weight as u64);
        }
        let total = weights.iter().sum();
        let heap = Self::fresh(&weights);
        Ok(Self { state: Mutex::new(EdfState { heap, done: 0 }), names, weights, total })
    }
    fn fresh(weights: &[u64]) -> BinaryHeap<Entry> {
        weights.iter().enumerate().map(|(idx, &weight)| Entry { n: 0, weight, idx }).collect()
    }
}

impl Scheduler for Edf {
    fn next(&self) -> &str {
        let mut st = self.state.lock().unwrap();
        let mut top = st.heap.pop().unwrap();
        let idx = top.idx;
        top.n += 1;
        st.heap.push(top);
        st.done += 1;
        if st.done == self.total {
            st.heap = Self::fresh(&self.weights);
            st.done = 0;
        }
        &self.names[idx]
    }
}

// ------------------------------------------------- precomputed table (lock-free) --
// One smooth cycle of length W/g, served with a single atomic fetch_add.
pub struct Table {
    names: Vec<String>,
    seq: Vec<usize>,
    ctr: AtomicU64,
}

impl Table {
    pub fn new(servers: Vec<Server>, start: u64) -> Result<Self, WrrError> {
        validate(&servers)?;
        let g = servers.iter().fold(0, |a, s| gcd(a, s.weight));
        let live: Vec<&Server> = servers.iter().filter(|s| s.weight > 0).collect();
        let w: Vec<i64> = live.iter().map(|s| (s.weight / g) as i64).collect();
        let total: i64 = w.iter().sum();
        let mut cur = vec![0i64; w.len()];
        let mut seq = Vec::with_capacity(total as usize);
        for _ in 0..total {
            let mut best = 0;
            for i in 0..w.len() {
                cur[i] += w[i];
                if cur[i] > cur[best] { best = i; }
            }
            cur[best] -= total;
            seq.push(best);
        }
        Ok(Self { names: live.iter().map(|s| s.name.clone()).collect(), seq, ctr: AtomicU64::new(start) })
    }
}

impl Scheduler for Table {
    fn next(&self) -> &str {
        let i = self.ctr.fetch_add(1, AtomicOrd::Relaxed);
        &self.names[self.seq[(i % self.seq.len() as u64) as usize]]
    }
}

// ----------------------------------------------------------------- demo/main --
fn take(s: &dyn Scheduler, n: usize) -> String {
    (0..n).map(|_| s.next()).collect()
}

fn servers_5_1_1() -> Vec<Server> {
    vec![
        Server { name: "a".into(), weight: 5 },
        Server { name: "b".into(), weight: 1 },
        Server { name: "c".into(), weight: 1 },
    ]
}

fn main() {
    let c = Classic::new(servers_5_1_1()).unwrap();
    println!("classic: {}", take(&c, 14));
    let s = Smooth::new(servers_5_1_1()).unwrap();
    println!("smooth : {}", take(&s, 14));
    let e = Edf::new(servers_5_1_1()).unwrap();
    println!("edf    : {}", take(&e, 14));
    let t = Table::new(servers_5_1_1(), 0).unwrap();
    println!("table  : {}", take(&t, 14));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn classic_is_bursty() {
        let c = Classic::new(servers_5_1_1()).unwrap();
        assert_eq!(take(&c, 14), "aaaaabcaaaaabc");
    }

    #[test]
    fn smooth_interleaves() {
        let s = Smooth::new(servers_5_1_1()).unwrap();
        assert_eq!(take(&s, 14), "aabacaaaabacaa");
    }

    #[test]
    fn no_capacity_is_error() {
        let z = vec![Server { name: "a".into(), weight: 0 }];
        assert_eq!(Classic::new(z.clone()).err(), Some(WrrError::NoCapacity));
        assert_eq!(Smooth::new(z).err(), Some(WrrError::NoCapacity));
    }

    #[test]
    fn zero_weight_never_picked() {
        let v = vec![
            Server { name: "x".into(), weight: 10 },
            Server { name: "y".into(), weight: 20 },
            Server { name: "off".into(), weight: 0 },
        ];
        let c = Classic::new(v).unwrap();
        assert!(!take(&c, 300).contains("off"));
    }

    #[test]
    fn concurrent_totals_exact() {
        let s = Arc::new(Smooth::new(servers_5_1_1()).unwrap());
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let s = Arc::clone(&s);
                thread::spawn(move || {
                    let mut cnt = [0usize; 3];
                    for _ in 0..7000 {
                        match s.next() { "a" => cnt[0] += 1, "b" => cnt[1] += 1, _ => cnt[2] += 1 }
                    }
                    cnt
                })
            })
            .collect();
        let mut tot = [0usize; 3];
        for h in hs { let c = h.join().unwrap(); for i in 0..3 { tot[i] += c[i]; } }
        assert_eq!(tot, [40000, 8000, 8000]);
    }

    #[test]
    fn edf_and_table() {
        let e = Edf::new(servers_5_1_1()).unwrap();
        assert_eq!(take(&e, 14), "aaabcaaaaabcaa");
        let t = Table::new(servers_5_1_1(), 0).unwrap();
        assert_eq!(take(&t, 14), "aabacaaaabacaa");
        let v = vec![
            Server { name: "x".into(), weight: 10 },
            Server { name: "y".into(), weight: 20 },
            Server { name: "z".into(), weight: 30 },
        ];
        assert_eq!(Table::new(v, 3).unwrap().seq.len(), 6); // gcd-reduced
    }

    #[test]
    fn reweight() {
        let s = Smooth::new(servers_5_1_1()).unwrap();
        assert!(s.set_weight("a", 1));
        assert_eq!(take(&s, 6), "abcabc");
    }
}
```

Program output (real):

```text
classic: aaaaabcaaaaabc
smooth : aabacaaaabacaa
edf    : aaabcaaaaabcaa
table  : aabacaaaabacaa
test tests::classic_is_bursty ... ok
test tests::edf_and_table ... ok
test tests::no_capacity_is_error ... ok
test tests::reweight ... ok
test tests::smooth_interleaves ... ok
test tests::zero_weight_never_picked ... ok
test tests::concurrent_totals_exact ... ok
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

### 16.4 Making it production-grade (what these listings deliberately leave out)

* **Swap, don't mutate** (section 13.2/14): wrap `Scheduler` in an atomic pointer
  (`atomic.Pointer[T]` in Go, `ArcSwap`/`RwLock<Arc<_>>` in Rust, an `_Atomic(T*)` plus epoch or
  refcount reclamation in C).
* **Integrate health**: the backend table owns state; every state change builds a fresh scheduler
  from the *healthy, non-zero-weight* subset.
* **Random start phase**: seed `start` (table) or pre-run `rand() % cycle` picks (smooth/classic).
* **Metrics**: per-backend counters for realized share; a gauge for the config version.
* **Weights above `2^31`/non-integers**: normalize/scale before constructing the scheduler.

---

## 17. Testing strategy

The shipped programs already assert items 1–6. Add the rest for production code.

| # | Test | What it catches |
|---|---|---|
| 1 | **Golden sequences** (`5:1:1` ⇒ `aaaaabc` / `aabacaa` / `aaabcaa`) | any behavioral regression, tie-break changes |
| 2 | **Exact counts over `k` full cycles** (`7000` picks ⇒ `5000/1000/1000`) | proportionality bugs, off-by-one at wrap |
| 3 | **Periodicity**: `seq[t] == seq[t + W/g]` | credits not returning to zero, state leaks |
| 4 | **Zero weight never selected**; **all-zero / negative ⇒ error** | infinite loops, `% 0`, negative modulo |
| 5 | **Concurrent totals** (8 threads x 7000 picks) under `-race` / TSan | missing locks, torn reads |
| 6 | **Reweight at runtime** (`5:1:1` → `1:1:1` gives `abcabc`) | stale credits |
| 7 | **Property/fuzz**: random weights (1..20, n up to 12): check counts per cycle and `lag < n` | algebra bugs that hand-picked cases miss |
| 8 | **Differential test**: classic, smooth, EDF, table must agree on per-cycle counts for the same weights | cross-validation between independent implementations |
| 9 | **Large-weight and overflow**: weights near `2^31`, `n = 1000` with 64-bit math | integer overflow |
| 10 | **Statistical test for the fleet**: `K` instances, random phases, per-tick maximum | synchronization bursts |
| 11 | **Benchmark**: single thread, then 8/32 threads, mutex vs sharded vs table | contention (measure *your* hardware; do not trust folklore) |
| 12 | **Chaos**: remove/add servers while traffic runs; check no panic, shares recover | membership races |

---

## 18. Pitfalls checklist

1. **Not dividing by the GCD** (classic and table): bursts and cycle length inflate by `g`.
2. **All weights zero** or negative weights: infinite loop / panic / wrong modulo. Validate.
3. **Rebuilding the scheduler on every request** — it destroys the cycle position and bias traffic
   toward the first server. Build on change only.
4. **Resetting all balancers to phase 0 together** — synchronized bursts (4.5).
5. **Mutating weights in place** under a running smooth scheduler without resetting credits.
6. **Skip-on-pick** for unhealthy servers in index-order schedulers (13.3).
7. **Expecting WRR to equalize load** when request cost varies or connections are long-lived (13.7).
8. **Assuming percentages hold over short windows**: exact proportions hold per *cycle*; a window
   shorter than a cycle can legitimately be 0% or 100% (e.g. five straight picks in classic).
9. **Floating-point weights/deadlines** accumulating error: use integer or cross-multiplication.
10. **32-bit `long` credits** (Windows C) or `int` counters: overflow, negative modulo.
11. **Sticky sessions plus exact canary percentages** (13.9).
12. **Returning a reference into locked state** (Rust/C): hand out stable identity (index/immutable
    name), not a pointer into data the lock protects.
13. **Hot single atomic counter on many cores**: use per-thread counters (14).
14. **Ties resolved non-deterministically** (e.g. iterating a hash map): flaky tests and
    inconsistent behavior between instances.
15. **Forgetting `weight 0` semantics**: "never choose" (drain) vs "remove": be explicit.

---

## 19. How real systems expose WRR

(Directive names are the commonly used ones; verify exact syntax against the version you run.)

**nginx** — weights on upstream servers; the default balancing is weighted round robin using the
smooth algorithm of section 7:

```nginx
upstream backend {
    server 10.0.0.1:8080 weight=5;
    server 10.0.0.2:8080 weight=1;
    server 10.0.0.3:8080 weight=1 max_fails=3 fail_timeout=30s;
    server 10.0.0.4:8080 backup;      # only used when the others are unavailable
}
```

**HAProxy** — `balance roundrobin` honors `weight` (0 means "no new traffic", commonly used for draining):

```haproxy
backend app
    balance roundrobin
    server s1 10.0.0.1:8080 weight 5 check
    server s2 10.0.0.2:8080 weight 1 check
```

**Linux IPVS / LVS** — the classic algorithm of section 6:

```bash
ipvsadm -A -t 192.0.2.10:80 -s wrr
ipvsadm -a -t 192.0.2.10:80 -r 10.0.0.1:8080 -m -w 5
ipvsadm -a -t 192.0.2.10:80 -r 10.0.0.2:8080 -m -w 1
```

**Envoy** — round-robin with per-endpoint `load_balancing_weight` (and locality weights):

```yaml
load_assignment:
  cluster_name: app
  endpoints:
  - lb_endpoints:
    - endpoint: { address: { socket_address: { address: 10.0.0.1, port_value: 8080 } } }
      load_balancing_weight: 5
    - endpoint: { address: { socket_address: { address: 10.0.0.2, port_value: 8080 } } }
      load_balancing_weight: 1
```

**Cloud and DNS** — weighted target groups on application load balancers and weighted DNS
records implement the same *idea* at different layers (L7 per request vs DNS per resolution,
the latter subject to resolver caching, so shares are only statistical).

---

## 20. Decision guide

```
   START
     |
     v
   Are all backends identical and you do not care about shares? ----yes----> plain Round Robin
     | no
     v
   Do requests have very different cost, or are connections long-lived? ----yes----> add feedback:
     |                                                       WLC / peak-EWMA / P2C (+ weights for capacity)
     | no
     v
   Do you need affinity (cache, session)? ----yes----> consistent hashing (weights via virtual nodes)
     | no
     v
   Is n tiny (<= ~100) and weights change rarely?
     |-- yes --> Smooth WRR (section 7)      <== the default answer
     |
     v  (n large, or per-server weight changes are frequent)
   EDF / heap WRR (section 8)
     |
     v  (static weights, extreme QPS, many cores)
   Precomputed table + per-thread counters + random phases (section 9, 14)

   Fleet of many balancers?  ALWAYS randomize the start phase.
   Matching Linux LVS behavior exactly?  Classic (section 6).
```

---

## 21. Cheat sheet

```
 WRR = Round Robin where server i appears w_i times per cycle of W picks.
 Reduce by gcd first. cycle length = W/g.

 CLASSIC (LVS)      i=-1, cw=0
                    loop: i=(i+1)%n; if i==0 {cw-=g; if cw<=0 {cw=maxW}}; if w[i]>=cw return i
                    water level descending; bursty (run up to maxW/g); O(n) worst, state = 2 ints

 SMOOTH (nginx)     each pick: cur_i += w_i for all; winner = argmax cur; winner.cur -= W
                    credit = bank account; sum(cur)=0; cur > -W; period W; ahead by < 1
                    O(n); best smoothness; the default choice

 EDF                deadline of k-th pick = (k+1/2)/w_i ; serve min; compare by cross-multiplying
                    O(log n); reset counters every W picks

 TABLE              precompute one smooth cycle; Next() = seq[atomic_inc % len]; O(1), lock-free
                    rebuild + pointer swap on change; random start phase per instance

 5:1:1  classic a a a a a b c     smooth a a b a c a a     edf a a a b c a a
 4:2:1  classic a a a b a b c     smooth a b a c a b a

 Rules of thumb:  small integer weights . validate input . randomize phase . swap, don't mutate
                  reset credits on weight change . WRR is blind to cost -> add feedback if needed
                  exact per CYCLE, not per arbitrary window
```

---

## 22. Exercises (with answers)

**1.** Compute the smooth WRR sequence for weights `3:2:1` (`a,b,c`) by hand. *Answer:* `a b a c b a`
(trace: credits after each pick: (-3,2,1), (0,-2,2), (-3,0,3), (0,2,-2), (3,-2,-1), (0,0,0)).
Classic gives `a a b a b c`; EDF gives `a b a c b a`.

**2.** What does `6:3:3` behave like? *Answer:* the same as `2:1:1` (GCD 3). Smooth gives `a b c a`
repeating; classic/table reduce first so the cycle is 4, not 12.

**3.** Why does the smooth winner pay `W` and not `w_i`? *Answer:* to conserve money
(`sum credits = 0`). If it paid only `w_i`, the total credit would grow by `W - w_i` every
pick, credits would diverge, and the lag would be unbounded (the invariants in 15.2 would fail).

**4.** Give the position of the canary in a `99:1` cycle for classic vs smooth. *Answer:* classic —
pick #100 (the last), after 99 consecutive main picks; smooth — pick #51, in the middle, with runs of
50 and 49 around it (measured: 0-based index 50). EDF also puts it at index 50.

**5.** Server `b` (weight 1) in `a:5, b:1, c:1` goes down. What are the new proportions and how do
you implement it? *Answer:* `a` 5/6 and `c` 1/6. Rebuild the scheduler from `{a:5, c:1}` and swap it
in; smooth then yields `a a a c a a` repeating (classic: `a a a a a c`). Do not skip-on-pick (13.3).

**6.** Without GCD reduction, `10:20:30` classic would produce how long a run of `z`? *Answer:* 10
(levels 30..21 all pick only `z`), against 1 with the reduction.

**7.** Prove that smooth WRR never lets a server be more than one pick ahead of ideal. *Answer:*
section 15.2, Fact 2 + Fact 3.

**8.** With 3 balancers, all starting in phase 0 on `5:1:1`, how many requests can `b` receive in
one tick? *Answer:* 3 (all three hit `b` at tick 3). With phases 0/2/4 it is at most 1.

**9.** Your fleet uses weighted random for a 1% canary at 2,000 requests/min per balancer. What
standard deviation do you expect per minute? *Answer:* `sqrt(2000 * 0.01 * 0.99) ≈ 4.4` requests
around a mean of 20, i.e. ±22% (1σ); WRR gives exactly 20 ± 1.

**10.** Why can't any algorithm bound the max run below 50 for `100:1:1`? *Answer:* 15.5.

---

## 23. Glossary and references

**Glossary**

* **Backend / server / endpoint** — a destination that can serve a request.
* **Weight** — relative share (an integer here). Only ratios matter.
* **Cycle / period** — shortest repeating section of the pick sequence (`W/g` picks).
* **Lag** — `picks_i(t) - t*w_i/W`: distance from the ideal fluid share.
* **Burst / run** — consecutive picks of the same server.
* **Credit / current weight** — smooth WRR's per-server running balance.
* **Effective weight** — configured weight scaled down by recent failures or slow start.
* **EDF** — Earliest Deadline First.
* **GPS / fluid model** — the idealized "infinitely divisible" scheduler fair queueing approximates.
* **RCU** — read-copy-update: publish a new immutable version via an atomic pointer swap.
* **Phase** — the starting position inside the cycle.

**References (search by title/author; no links are given on purpose so they cannot go stale)**

* Linux Virtual Server project — `ip_vs_wrr` scheduler and the `ipvsadm` manual (classic WRR, section 6).
* The nginx "smooth weighted round-robin balancing" change in the nginx upstream module (section 7).
* M. Shreedhar and G. Varghese, *Efficient Fair Queueing Using Deficit Round Robin*, 1995 (section 12).
* A. Demers, S. Keshav, S. Shenker, *Analysis and Simulation of a Fair Queueing Algorithm*, 1989 (WFQ).
* C. Waldspurger and W. Weihl, *Stride Scheduling*, 1995 (section 8).
* M. Mitzenmacher, *The Power of Two Choices in Randomized Load Balancing*, 2001 (13.7).
* The documentation of Envoy, HAProxy, nginx and gRPC for current load-balancing policy behavior.

**Appendix — reproduce the lag/burst table of section 10.3**

```python
"""Reproduce the lag / burst table of the guide (pure Python 3, no dependencies)."""
from fractions import Fraction
from functools import reduce
from math import gcd


def classic(ws, n):                       # LVS-style
    g, mx, i, cw, out = reduce(gcd, ws), max(ws), -1, 0, []
    while len(out) < n:
        i = (i + 1) % len(ws)
        if i == 0:
            cw -= g
            if cw <= 0:
                cw = mx
        if ws[i] >= cw:
            out.append(i)
    return out


def smooth(ws, n):                        # nginx-style
    cur, tot, out = [0] * len(ws), sum(ws), []
    for _ in range(n):
        for k in range(len(ws)):
            cur[k] += ws[k]
        b = 0
        for k in range(len(ws)):
            if cur[k] > cur[b]:
                b = k
        cur[b] -= tot
        out.append(b)
    return out


def edf(ws, n):                           # midpoint virtual deadlines, exact
    W, cnt, out = sum(ws), [0] * len(ws), []
    for t in range(n):
        b = min(range(len(ws)), key=lambda i: (Fraction(2 * cnt[i] + 1, 2 * ws[i]), i))
        cnt[b] += 1
        out.append(b)
        if (t + 1) % W == 0:
            cnt = [0] * len(ws)
    return out


def metrics(seq, ws):
    W, c, lag = sum(ws), [0] * len(ws), 0.0
    for t, x in enumerate(seq, 1):
        c[x] += 1
        lag = max(lag, max(abs(c[i] - t * ws[i] / W) for i in range(len(ws))))
    run = best = 0
    for i, x in enumerate(seq):
        run = run + 1 if i and x == seq[i - 1] else 1
        best = max(best, run)
    return round(lag, 2), best


if __name__ == "__main__":
    for ws in ([5, 1, 1], [4, 2, 1], [3, 1], [10, 10, 1], [7, 3, 2, 1], [50, 25, 25], [100, 1, 1]):
        n = sum(ws) * 4                   # four full cycles
        print(ws, {name: metrics(f(ws, n), ws) for name, f in
                   (("classic", classic), ("smooth", smooth), ("edf", edf))})
```

Expected output is the table in section 10.3.
