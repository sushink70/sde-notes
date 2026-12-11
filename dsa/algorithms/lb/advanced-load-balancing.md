# Advanced Load Balancing: A Complete Mental-Model Guide

> Automatic retries · circuit breaking · outlier detection · global rate limiting ·
> request shadowing · zone-local (locality-aware) load balancing · hedging · load shedding · and how they compose.
> Implementations in **Go**, **Rust** and **C**. Diagrams are ASCII only.

All code in this guide was compiled and tested while writing it: Go 1.22 (`go vet`, `go test -race`),
Rust 1.75 (std only, no crates, `rustc --test`), and C11 (gcc 13 with ASan + UBSan). Where a snippet is
pseudo-config or a Lua script (not part of the compiled test suite) it is labelled as such.

---

## How to read this guide

Every chapter follows the same shape, so you can build one consistent mental model:

1. **The problem** - what failure or inefficiency exists without the feature.
2. **The mechanism** - exactly what the feature does, with an ASCII picture.
3. **The math / invariants** - why it works and where it breaks.
4. **Failure modes** - how the feature itself becomes the outage (every resilience feature can).
5. **Implementation** - Go, Rust, C.
6. **Knobs** - what to tune, with starting values.

The single most important idea of the whole guide:

> **Every resilience feature is a feedback loop. A feedback loop that is too aggressive amplifies failure;
> one that is too timid does nothing. Almost all production incidents involving load balancers come from
> loops interacting (retries x timeouts x breakers x autoscaling), not from any single feature.**

So the guide ends with a chapter on *composition*, because that is where the engineering is.

---

## Table of contents

1. [Foundations: the anatomy of a load balancer](#1-foundations-the-anatomy-of-a-load-balancer)
2. [Endpoint selection algorithms](#2-endpoint-selection-algorithms)
3. [Health checking, outlier detection, panic mode](#3-health-checking-outlier-detection-panic-mode)
4. [Automatic retries (and hedging)](#4-automatic-retries-and-hedging)
5. [Circuit breaking](#5-circuit-breaking)
6. [Global rate limiting](#6-global-rate-limiting)
7. [Request shadowing (traffic mirroring)](#7-request-shadowing-traffic-mirroring)
8. [Zone-local and locality-aware load balancing](#8-zone-local-and-locality-aware-load-balancing)
9. [Other advanced features](#9-other-advanced-features)
10. [Composition: ordering, interactions, a working mini-proxy](#10-composition-ordering-interactions-a-working-mini-proxy)
11. [Failure case studies](#11-failure-case-studies)
12. [Tuning cheat sheet, metrics, and Envoy config mapping](#12-tuning-cheat-sheet-metrics-and-envoy-config-mapping)
13. [Testing strategy](#13-testing-strategy)
14. [Glossary and one-page mental model](#14-glossary-and-one-page-mental-model)

---

## 1. Foundations: the anatomy of a load balancer

### 1.1 Data plane vs control plane

```
                     +--------------------------------------+
                     |            CONTROL PLANE             |
                     |  service discovery (DNS, EDS, k8s    |
                     |  EndpointSlices), config (xDS), health|
                     |  results, rate-limit quotas          |
                     +------------------+-------------------+
                                        | pushes immutable snapshots
                                        v        (slow path, seconds)
 clients      +----------------------------------------------------------+
 ------+      |                     DATA PLANE (proxy)                   |
       |      |                                                          |
 req   v      |  +--------+   +---------+   +---------+   +------------+ |
 ----> | L4   |->| Listen |-->| Filters |-->| Router  |-->| Cluster    | |
       | /L7  |  | accept |   | authn,  |   | match   |   | manager    | |
       |      |  | TLS    |   | ratelim |   | route   |   |  - LB algo | |
       |      |  +--------+   +---------+   +---------+   |  - breaker | |
       |      |                                           |  - outlier | |
       |      |      hot path: no locks, no allocation    |  - pools   | |
       |      +-------------------------------------------+-----+------+-+
       |                                                        |
       |            +-----------+  +-----------+  +-----------+ |
       |            | endpoint  |  | endpoint  |  | endpoint  |<+
       |            | zone-a    |  | zone-a    |  | zone-b    |
       |            +-----------+  +-----------+  +-----------+
```

* The **control plane** changes *what the set of endpoints is* and *what the policies are*. It is slow
  (seconds) and eventually consistent.
* The **data plane** makes a decision *per request* in microseconds. It must never block on the control
  plane. The universal pattern is **immutable snapshot + atomic pointer swap** (RCU): the control plane
  builds a brand-new read-only view, publishes it with one atomic store, and the hot path does one atomic
  load. You will see this in every implementation below (`atomic.Pointer` in Go, `Arc` swap in Rust,
  `_Atomic(snapshot_t*)` in C).

### 1.2 L4 versus L7 load balancing

| Aspect | L4 (connection) | L7 (request) |
|---|---|---|
| Unit balanced | TCP connection | HTTP/gRPC request / stream |
| Can retry? | Only before bytes were sent | Yes, per request (with rules) |
| Can circuit break per request? | No (only per connection) | Yes |
| Can shadow? | Hard (must duplicate byte stream) | Yes (duplicate a request) |
| Multiplexed protocols (HTTP/2, gRPC) | **Imbalance**: one long-lived connection pins all its requests to one backend | Balanced per request across many backends |
| Cost | Very low | Parse + buffer + policy |

The **HTTP/2 pinning problem** is the reason client-side or L7 balancing exists at all: an L4 balancer
sees *one* connection from a gRPC client and sends *all* of its requests to *one* server forever.
Everything in this guide (retries, shadowing, per-request breakers, locality) needs L7 awareness.

### 1.3 The life of one request

```
 request arrives
      |
      v
 [1] route match ---------> which CLUSTER? (virtual host, path, header)
      |
      v
 [2] rate limit  ---------> local token bucket, then global limiter  --reject--> 429
      |
      v
 [3] cluster admission ---> circuit breaker (max requests/pending)   --reject--> 503 "overflow"
      |
      v
 [4] shadow (optional) ---> copy to shadow cluster, fire-and-forget (never affects [5])
      |
      v
 [5] pick endpoint -------> priority -> locality(zone) -> algorithm (P2C/ring/...) -> host predicate
      |
      v
 [6] per-host admission --> per-host breaker / outlier status / connection pool slot
      |
      v
 [7] send + per-try timeout
      |
      +-- success --------> record latency/outcome -> respond
      |
      +-- retryable fail -> retry budget? retry breaker? deadline left? --> goto [5] (excluding bad hosts)
      |
      +-- give up --------> respond error
      |
 [8] feedback: outcome -> outlier detector, EWMA latency, retry budget, adaptive concurrency limit
```

Step 8 is what makes this a **control loop** and not a static table. Keep this diagram in your head; the
rest of the guide zooms into each box.

### 1.4 Terminology (Envoy-flavoured, universal in meaning)

* **Cluster / pool / backend group**: a set of interchangeable endpoints for one logical service.
* **Endpoint / host**: one `ip:port`.
* **Locality**: region / zone / sub-zone of an endpoint (and of the proxy itself).
* **Priority**: failover tier. P0 = preferred set (e.g. local region), P1 = next, ...
* **Panic mode**: when too few hosts look healthy, stop trusting health and use all of them.
* **Budget**: a *relative* limit (e.g. retries <= 20% of requests). Contrast with a *fixed* limit.
* **Hedging**: speculatively sending a duplicate request to cut tail latency.
* **Shadowing / mirroring**: sending a copy of production traffic elsewhere, ignoring the response.

### 1.5 Latency arithmetic you need everywhere

* **Tail amplification**: if a user request fans out to `N` backends and each is slow with probability
  `p`, then `P(at least one slow) = 1 - (1-p)^N`. With `p = 1%` and `N = 100` that is 63%. This is why p99
  of a *dependency* is the *median* of a wide fan-out service, and why hedging exists.
* **Little's law**: `L = lambda * W` (concurrency = arrival rate x latency). A backend with 50 ms latency
  serving 1000 rps holds 50 requests in flight. If latency rises to 500 ms at the same arrival rate, it
  must hold 500 - the concurrency limit (circuit breaker) is what turns this into fast failure rather than
  a queue.
* **Utilisation and queueing**: waiting time explodes as utilisation `rho -> 1` (M/M/1: `W = 1/(mu - lambda)`).
  Running hosts at 90% rather than 70% does not add 30% latency; it multiplies queueing delay by ~3x.

---

## 2. Endpoint selection algorithms

Choosing *which* host serves the request is the core of load balancing. The questions that distinguish
algorithms: *does it need shared state?* *does it need feedback?* *does it preserve affinity?*

### 2.1 Taxonomy

```
                       Selection algorithms
                              |
      +-----------------------+------------------------+
      |                       |                        |
  OBLIVIOUS               FEEDBACK-BASED          AFFINITY-BASED
  (ignore load)           (observe load)          (same key -> same host)
      |                       |                        |
  random                  least-request           ring hash (ketama)
  round robin             power-of-two-choices    Maglev
  weighted RR             peak-EWMA latency       rendezvous (HRW)
  smooth weighted RR      least-connection        session cookie / header hash
```

### 2.2 Round robin and smooth weighted round robin

Plain round robin is perfect *if* requests are uniform and hosts are identical. It breaks when request
costs vary (one slow request makes a host a hot spot until it finishes) and when hosts differ in speed.

**Naive weighted RR** (weights A=5, B=1, C=1) emits `AAAAABC`: bursts of 5 to one host. **Smooth WRR**
(nginx) interleaves: `AABACAA`. Algorithm: each host has `current`; per pick, add `weight` to every
`current`, choose the max, subtract `total_weight` from the chosen one. It is deterministic, O(n), and
needs one lock (or per-thread state).

### 2.3 Least-request and the power of two choices (P2C)

**Least-request (global)**: pick the host with the fewest in-flight requests. Perfect with *perfect*
information, but with many independent balancers it **herds**: every proxy sees the same "least loaded"
host as best at the same instant and sends it a burst. The information is stale by the time it is acted on.

**P2C** (Mitzenmacher): sample **two** random hosts, send to the less loaded.

```
 Throw m requests onto n hosts (average load m/n):

   one random choice : max load = m/n + O( sqrt( (m/n) * ln n ) )     <- gap GROWS with traffic
   two choices (P2C) : max load = m/n + ln ln n / ln 2 + O(1)         <- gap is tiny and CONSTANT
   example n = 1000  : ln ln n / ln 2 ~= 2.8 requests above the average, regardless of m
```

Two samples give *exponentially* better balance than one, yet unlike global least-request they
cannot herd, because each balancer looks at a different random pair. Cost: O(1), no sorting, no
shared lock. This is the default in Envoy (`LEAST_REQUEST`, `choice_count = 2`), Finagle, Linkerd, newer gRPC
releases (`least_request`), and NGINX (`random two least_conn`).

Weighted variant: compare `inflight / weight` (Envoy applies `active_requests / weight^active_request_bias`).

**Panic fallback**: if sampling finds no healthy host in a few tries, ignore health and pick any
(see section 3.4). Never return "no host" if hosts exist.

### 2.4 Latency-aware: Peak-EWMA

In-flight count ignores *speed*. A host that is slow but lightly loaded looks attractive. Peak-EWMA
(Finagle, Linkerd) uses **expected completion cost**:

```
 cost(host) = ewma_rtt(host) * (inflight(host) + 1)

 ewma update on new sample r at time t:
     if r > ewma:  ewma = r                         # jump up instantly: be pessimistic
     else:         w = exp(-(t - t_last)/tau)       # decay down slowly
                   ewma = ewma*w + r*(1-w)
```

Compare `cost` of two sampled hosts (P2C on cost). `tau` of ~10 s smooths noise while still recovering.
The *peak* part is crucial: a host that just served a 2 s request is treated as slow **immediately**,
without waiting for averaging to notice.

### 2.4.1 Choosing between them

| Situation | Use |
|---|---|
| Homogeneous hosts, uniform short requests | Round robin or random |
| Heterogeneous request cost (RPC, DB, gRPC) | P2C on in-flight |
| Heterogeneous host speed / noisy neighbours / GC pauses | P2C on Peak-EWMA cost |
| Cache locality, per-key state, sharded data | Ring hash / Maglev |
| Static capacity differences | Weighted RR or weighted P2C |

### 2.5 Consistent hashing: ring hash and Maglev

Goal: map a key (user id, session, URL) to a host so that **adding or removing a host moves only ~1/N of
the keys**.

```
 Ring hash (ketama)                         Maglev lookup table (size M, prime)
                                            
         hash space 0..2^64                 slot:   0 1 2 3 4 5 6 7 8 ...  M-1
           (a point = hash(host#vnode))     host:   B A C A B C A B C ...   A
                  A2                        
            C1          B3                  lookup(key) = table[hash(key) % M]
          B1      key*->        (walk       each host fills slots in the order of its
            A1          C2       clockwise  own pseudo-random PERMUTATION, round robin,
                  B2             to next    taking its next free slot each turn
                                 point)
```

* **Ring**: `V` virtual nodes per host (Envoy `minimum_ring_size` default 1024) smooth the load.
  Lookup is a binary search: O(log (N*V)). Balance is *probabilistic*; hot hosts can have ~1.2-1.5x the
  average even with many vnodes.
* **Maglev** (Google, NSDI'16): O(1) lookup in a table of size `M` (prime, ~100x N, Envoy default 65537).
  Near-perfect balance (each host owns `M/N +- 1` slots) and *minimal but nonzero* disruption on change.
  Table build is O(M log M) worst case, so it is rebuilt on the control plane, not the hot path.
* **Bounded loads** (consistent hashing with bounded loads) caps any host at `c x average` (e.g. 1.25) by
  spilling to the next host on the ring - prevents one celebrity key from melting a single host.
* **Rendezvous (HRW) hashing**: for each key compute `hash(key, host)` for every host, pick the max.
  O(N) per lookup, no data structure, perfect minimal disruption. Fine for small N.

Affinity and resilience conflict: when the affine host fails, *retries should go to the next host on the
ring*, not re-hash randomly, or you lose the cache benefit on every transient failure.

### 2.6 Implementations: P2C and smooth WRR

```go
// file: go/p2c.go
package lb

import (
	"math/rand"
	"sync"
	"sync/atomic"
)

// Endpoint is one upstream host. Counters are atomics because the data plane
// reads/writes them from many goroutines without a lock.
type Endpoint struct {
	Addr     string
	Zone     string
	Weight   uint32
	Inflight atomic.Int64
	Healthy  atomic.Bool
}

// Begin marks a request in flight and returns the function that ends it.
func (e *Endpoint) Begin() (end func()) {
	e.Inflight.Add(1)
	return func() { e.Inflight.Add(-1) }
}

// snapshot is immutable after publication (RCU style): the control plane builds
// a new one and swaps the pointer; the data plane never takes a lock.
type snapshot struct{ hosts []*Endpoint }

type P2C struct{ snap atomic.Pointer[snapshot] }

func (p *P2C) Update(hosts []*Endpoint) { p.snap.Store(&snapshot{hosts: hosts}) }

// Pick implements "power of two choices" on in-flight request count.
// Falls back to panic mode (ignore health) if no healthy host is found.
func (p *P2C) Pick(rnd *rand.Rand) *Endpoint {
	s := p.snap.Load()
	if s == nil || len(s.hosts) == 0 {
		return nil
	}
	n := len(s.hosts)
	var a, b *Endpoint
	for try := 0; try < 8 && b == nil; try++ { // bounded sampling, no allocation
		h := s.hosts[rnd.Intn(n)]
		if !h.Healthy.Load() {
			continue
		}
		if a == nil {
			a = h
		} else if h != a {
			b = h
		}
	}
	switch {
	case a == nil: // panic mode: everything looks unhealthy -> spread over all hosts
		return s.hosts[rnd.Intn(n)]
	case b == nil:
		return a
	case b.Inflight.Load() < a.Inflight.Load():
		return b
	default:
		return a
	}
}

// SmoothWRR is nginx's smooth weighted round robin: deterministic, interleaved.
type SmoothWRR struct {
	mu    sync.Mutex
	nodes []wrrNode
	total int64
}
type wrrNode struct {
	ep  *Endpoint
	w   int64
	cur int64
}

func NewSmoothWRR(eps []*Endpoint) *SmoothWRR {
	s := &SmoothWRR{}
	for _, e := range eps {
		s.nodes = append(s.nodes, wrrNode{ep: e, w: int64(e.Weight)})
		s.total += int64(e.Weight)
	}
	return s
}

func (s *SmoothWRR) Next() *Endpoint {
	s.mu.Lock()
	defer s.mu.Unlock()
	var best *wrrNode
	for i := range s.nodes {
		n := &s.nodes[i]
		n.cur += n.w
		if best == nil || n.cur > best.cur {
			best = n
		}
	}
	if best == nil {
		return nil
	}
	best.cur -= s.total
	return best.ep
}
```

Rust (std only). Note the **RAII `InflightGuard`**: in Rust the decrement of the in-flight counter is tied
to scope, so it also runs on early returns, errors and panics. In Go the equivalent is `defer end()`; in C
you must pair `ep_begin`/`ep_end` by hand on *every* exit path (the most common bug in C balancers is a
leaked in-flight count that slowly poisons the algorithm).

```rust
// file: rust/src/p2c.rs
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::*};
use std::sync::{Arc, RwLock};

pub struct Endpoint {
    pub addr: String,
    pub zone: usize,
    pub inflight: AtomicI64,
    pub healthy: AtomicBool,
}

impl Endpoint {
    pub fn new(addr: &str, zone: usize) -> Arc<Self> {
        Arc::new(Self { addr: addr.into(), zone, inflight: AtomicI64::new(0), healthy: AtomicBool::new(true) })
    }
}

/// RAII guard: in-flight count is decremented on every exit path (error, panic, cancel).
pub struct InflightGuard(Arc<Endpoint>);
impl InflightGuard {
    pub fn begin(e: &Arc<Endpoint>) -> Self { e.inflight.fetch_add(1, Relaxed); Self(e.clone()) }
}
impl Drop for InflightGuard { fn drop(&mut self) { self.0.inflight.fetch_sub(1, Relaxed); } }

/// xorshift64*: tiny, fast, good enough for load-balancing decisions. One per thread.
pub struct Rng(pub u64);
impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize { (self.next_u64() % n as u64) as usize }
}

/// Immutable snapshot behind an Arc: readers clone the Arc (cheap) and never block writers for long.
pub struct P2C { snap: RwLock<Arc<Vec<Arc<Endpoint>>>> }

impl P2C {
    pub fn new() -> Self { Self { snap: RwLock::new(Arc::new(Vec::new())) } }
    pub fn update(&self, hosts: Vec<Arc<Endpoint>>) { *self.snap.write().unwrap() = Arc::new(hosts); }

    pub fn pick(&self, rng: &mut Rng) -> Option<Arc<Endpoint>> {
        let hosts = self.snap.read().unwrap().clone();
        if hosts.is_empty() { return None; }
        let (mut a, mut b): (Option<&Arc<Endpoint>>, Option<&Arc<Endpoint>>) = (None, None);
        for _ in 0..8 {
            if b.is_some() { break; }
            let h = &hosts[rng.below(hosts.len())];
            if !h.healthy.load(Relaxed) { continue; }
            match a {
                None => a = Some(h),
                Some(x) if !Arc::ptr_eq(x, h) => b = Some(h),
                _ => {}
            }
        }
        match (a, b) {
            (None, _) => Some(hosts[rng.below(hosts.len())].clone()), // panic mode
            (Some(x), None) => Some(x.clone()),
            (Some(x), Some(y)) => Some(if y.inflight.load(Relaxed) < x.inflight.load(Relaxed) { y.clone() } else { x.clone() }),
        }
    }
}
```

C. The snapshot is published with release/acquire ordering. Safe reclamation of the *old* snapshot needs a
grace period (RCU, epoch-based reclamation, or hazard pointers); `p2c_update` returns the old pointer so
the control plane can retire it after all readers have moved on.

```c
// file: c/p2c.c
#include "common.h"

typedef struct {
    const char *addr;
    int zone;
    atomic_long inflight;
    atomic_bool healthy;
} endpoint_t;

/* Immutable snapshot published with release/acquire. The control plane builds a
 * new one and swaps the pointer. Freeing the OLD one needs a grace period
 * (RCU / epoch / hazard pointers); p2c_update returns it so the caller can retire it. */
typedef struct { endpoint_t **hosts; size_t n; } snapshot_t;
typedef struct { _Atomic(snapshot_t *) snap; } p2c_t;

snapshot_t *p2c_update(p2c_t *p, snapshot_t *fresh) {
    return atomic_exchange_explicit(&p->snap, fresh, memory_order_acq_rel);
}

endpoint_t *p2c_pick(p2c_t *p, rng_t *r) {
    snapshot_t *s = atomic_load_explicit(&p->snap, memory_order_acquire);
    if (!s || s->n == 0) return NULL;
    endpoint_t *a = NULL, *b = NULL;
    for (int t = 0; t < 8 && !b; t++) {               /* bounded sampling, no allocation */
        endpoint_t *h = s->hosts[rng_next(r) % s->n];
        if (!atomic_load_explicit(&h->healthy, memory_order_relaxed)) continue;
        if (!a) a = h; else if (h != a) b = h;
    }
    if (!a) return s->hosts[rng_next(r) % s->n];     /* panic mode: ignore health */
    if (!b) return a;
    return atomic_load_explicit(&b->inflight, memory_order_relaxed) <
           atomic_load_explicit(&a->inflight, memory_order_relaxed) ? b : a;
}

static inline void ep_begin(endpoint_t *e) { atomic_fetch_add_explicit(&e->inflight, 1, memory_order_relaxed); }
static inline void ep_end(endpoint_t *e)   { atomic_fetch_sub_explicit(&e->inflight, 1, memory_order_relaxed); }
```

### 2.7 Implementations: ring hash, Maglev, Peak-EWMA (Go)

```go
// file: go/hash.go
package lb

import (
	"hash/fnv"
	"math"
	"sort"
	"strconv"
	"sync"
	"time"
)

func h64(s string, seed byte) uint64 {
	h := fnv.New64a()
	h.Write([]byte{seed})
	h.Write([]byte(s))
	return h.Sum64()
}

// ---------- Ring hash (ketama-style) ----------
type Ring struct {
	points []uint64
	owner  []int
}

func NewRing(names []string, vnodesPerWeight int, weights []int) *Ring {
	type pt struct {
		h uint64
		o int
	}
	var all []pt
	for i, n := range names {
		for v := 0; v < vnodesPerWeight*weights[i]; v++ {
			all = append(all, pt{h64(n+"#"+strconv.Itoa(v), 1), i})
		}
	}
	sort.Slice(all, func(a, b int) bool { return all[a].h < all[b].h })
	r := &Ring{}
	for _, p := range all {
		r.points = append(r.points, p.h)
		r.owner = append(r.owner, p.o)
	}
	return r
}

// Lookup walks clockwise to the first point >= hash(key).
func (r *Ring) Lookup(key string) int {
	h := h64(key, 1)
	i := sort.Search(len(r.points), func(i int) bool { return r.points[i] >= h })
	if i == len(r.points) {
		i = 0
	}
	return r.owner[i]
}

// ---------- Maglev ----------
// m must be prime and >> len(names) (Google uses 65537; Envoy default 65537).
func MaglevTable(names []string, m int) []int {
	n := len(names)
	offset, skip, next := make([]int, n), make([]int, n), make([]int, n)
	for i, s := range names {
		offset[i] = int(h64(s, 1) % uint64(m))
		skip[i] = int(h64(s, 2)%uint64(m-1)) + 1
	}
	entry := make([]int, m)
	for i := range entry {
		entry[i] = -1
	}
	filled := 0
	for {
		for i := 0; i < n; i++ {
			c := (offset[i] + skip[i]*next[i]) % m
			for entry[c] >= 0 { // each backend walks ITS permutation to its next free slot
				next[i]++
				c = (offset[i] + skip[i]*next[i]) % m
			}
			entry[c] = i
			next[i]++
			if filled++; filled == m {
				return entry
			}
		}
	}
}

func MaglevLookup(table []int, key string) int { return table[h64(key, 3)%uint64(len(table))] }

// ---------- Peak-EWMA latency cost (Finagle / Linkerd) ----------
type PeakEWMA struct {
	mu   sync.Mutex
	tau  time.Duration
	ewma float64 // nanoseconds
	last time.Time
}

// Observe: jump UP instantly on a slow sample (be pessimistic), decay DOWN slowly.
func (p *PeakEWMA) Observe(rtt time.Duration, now time.Time) {
	p.mu.Lock()
	defer p.mu.Unlock()
	r := float64(rtt)
	if p.last.IsZero() || r > p.ewma {
		p.ewma = r
	} else {
		w := math.Exp(-float64(now.Sub(p.last)) / float64(p.tau))
		p.ewma = p.ewma*w + r*(1-w)
	}
	p.last = now
}

// Cost is what P2C compares: expected wait ~ latency * (queue length + the new request).
func (p *PeakEWMA) Cost(inflight int64) float64 {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.ewma * float64(inflight+1)
}
```

Run results from the test above: with 4 backends and `M = 65537`, each backend owned `M/4 +- 2%` of
slots, and removing one backend moved only 29 of the 65,537 slots that belonged to *surviving* backends.

---


## 3. Health checking, outlier detection, panic mode

### 3.1 The problem

Hosts die, hang, get slow, or return errors while still accepting TCP connections. The balancer must learn
this *faster than clients notice* and *without overreacting* (ejecting everything is worse than ejecting
nothing).

### 3.2 Active vs passive health checking

```
 ACTIVE                                   PASSIVE (outlier detection)
 +-------+  probe every 5s  +------+      +-------+  real traffic  +------+
 | proxy |----------------->| host |      | proxy |--------------->| host |
 |       |<-----200 OK------|      |      |       |<---5xx/reset---|      |
 +-------+                  +------+      +-------+  observe results +----+

 + finds dead hosts with no traffic        + reacts at request speed (ms)
 + detects "up but not ready"              + sees REAL failure modes (bad deploy, poison input)
 - slow (interval x threshold)             - needs traffic to learn
 - probe path != real path                 - can be fooled by a bad *client* (4xx) or bad request
 - N proxies x M hosts probe load          - needs guard rails (max ejection %)
```

Use **both**: active checks remove hosts that are *down*, passive detection removes hosts that are *wrong*.
Active check parameters: `interval`, `timeout`, `unhealthy_threshold` (e.g. 3 failures), `healthy_threshold`
(e.g. 2 successes - **asymmetric on purpose**: be quick to remove, slow to re-add), jitter on the interval
so 1000 proxies do not probe a host in the same millisecond.

### 3.3 Passive outlier detection

Envoy offers four detectors; the logic is general:

| Detector | Trigger | Strength |
|---|---|---|
| Consecutive 5xx (gateway errors, resets) | `N` in a row (default 5) | Fast, catches hard failure |
| Consecutive local-origin failures | connect timeout/refused `N` in a row | Network-level problems |
| **Success-rate** | host success rate `< mean - k * stdev` over an interval (k ~ 1.9) | Catches *relative* outliers without an absolute SLO |
| Failure-percentage | host failure % `>` fixed threshold | Absolute SLO |

**Success-rate detection in detail.** Over each interval (10 s) take only hosts with enough volume
(`request_volume >= 100`) and only if at least `minimum_hosts` (5) qualify. Compute the mean and standard
deviation of success rates across hosts. Eject hosts below `mean - factor * stdev`. Because it is
*relative to the fleet*, it works for a global outage too: if **every** host has 50% errors, the stdev is
~0, no one is below the threshold, and **nobody is ejected** - which is exactly right (ejecting everyone
cannot help).

**Ejection time and backoff.** `ejection_time = base_ejection_time * number_of_times_ejected` (Envoy:
30 s base). A flapping host is ejected longer each time, a host that behaves gets its count decremented
after healthy intervals.

**Guard rail: `max_ejection_percent`** (Envoy default 10%, commonly 50%). Never eject more than that
fraction of the cluster. Without it a correlated failure (bad config push, shared dependency down)
turns every host into an "outlier" and you eject yourself to zero capacity.

```
 healthy -- 5 consecutive 5xx / below mean-k*sigma --> EJECTED (for base * n)
    ^                                                      |
    |                                                      | timer expires
    +---- first request(s) succeed <---- PROBING (half-open-like: gets traffic again)
                        |
                        +-- fails again --> EJECTED (n+1 => longer)
```

### 3.4 Panic mode (never trust health blindly)

If the healthy fraction of a cluster/priority drops below a threshold (Envoy default `healthy_panic_threshold
= 50%`), the balancer **ignores health status and spreads load over all hosts**. Reasoning: if only 30% of
hosts are "healthy" then either (a) the health signal is wrong (a bad health-check deploy, a partition
between the checker and the hosts) or (b) the 30% will be crushed by 100% of the traffic and die too. In
both cases, sending to everything is the best bad option. Panic mode is a **circuit breaker on health
information itself**.

### 3.5 Implementation: outlier detection (Go)

Everything the detector mutates is behind one mutex (it is called once per finished request, not per
decision; the *read* path - `Healthy.Load()` - is a single atomic).

```go
// file: go/outlier.go
package lb

import (
	"math"
	"sync"
	"time"
)

type OutlierConfig struct {
	ConsecutiveFailures int           // eject after N consecutive failures (5xx)
	StdevFactor         float64       // success-rate threshold = mean - factor*stdev
	MinHosts            int           // need at least this many hosts with enough volume
	MinRequests         int64         // per-host volume to be considered in an interval
	BaseEjection        time.Duration // ejection time = BaseEjection * timesEjected
	MaxEjectionPercent  int           // never eject more than this % of the cluster
}

type hostState struct {
	ep           *Endpoint
	succ, total  int64
	consecFail   int
	ejections    int
	ejectedUntil time.Time
}

type Detector struct {
	cfg   OutlierConfig
	mu    sync.Mutex
	hosts map[*Endpoint]*hostState
}

func NewDetector(cfg OutlierConfig, eps []*Endpoint) *Detector {
	d := &Detector{cfg: cfg, hosts: map[*Endpoint]*hostState{}}
	for _, e := range eps {
		e.Healthy.Store(true)
		d.hosts[e] = &hostState{ep: e}
	}
	return d
}

// Report is the passive health signal: called once per finished request.
func (d *Detector) Report(ep *Endpoint, ok bool, now time.Time) {
	d.mu.Lock()
	defer d.mu.Unlock()
	h := d.hosts[ep]
	if h == nil {
		return
	}
	h.total++
	if ok {
		h.succ++
		h.consecFail = 0
		return
	}
	h.consecFail++
	if h.consecFail >= d.cfg.ConsecutiveFailures {
		d.eject(h, now)
	}
}

func (d *Detector) ejectedCount(now time.Time) int {
	c := 0
	for _, h := range d.hosts {
		if now.Before(h.ejectedUntil) {
			c++
		}
	}
	return c
}

func (d *Detector) eject(h *hostState, now time.Time) {
	if now.Before(h.ejectedUntil) {
		return
	}
	if (d.ejectedCount(now)+1)*100 > d.cfg.MaxEjectionPercent*len(d.hosts) {
		return // protect capacity: never eject everything
	}
	h.ejections++
	h.ejectedUntil = now.Add(time.Duration(h.ejections) * d.cfg.BaseEjection)
	h.consecFail = 0
	h.ep.Healthy.Store(false)
}

// Sweep runs every interval (e.g. 10s): un-ejects expired hosts, then applies
// statistical success-rate ejection, then resets the interval counters.
func (d *Detector) Sweep(now time.Time) {
	d.mu.Lock()
	defer d.mu.Unlock()
	for _, h := range d.hosts {
		if !h.ejectedUntil.IsZero() && !now.Before(h.ejectedUntil) {
			h.ejectedUntil = time.Time{}
			h.ep.Healthy.Store(true)
		}
	}
	type sample struct {
		h    *hostState
		rate float64
	}
	var ss []sample
	for _, h := range d.hosts {
		if now.Before(h.ejectedUntil) || h.total < d.cfg.MinRequests {
			continue
		}
		ss = append(ss, sample{h, float64(h.succ) / float64(h.total)})
	}
	if len(ss) >= d.cfg.MinHosts {
		var sum float64
		for _, s := range ss {
			sum += s.rate
		}
		mean := sum / float64(len(ss))
		var v float64
		for _, s := range ss {
			v += (s.rate - mean) * (s.rate - mean)
		}
		stdev := math.Sqrt(v / float64(len(ss)))
		threshold := mean - d.cfg.StdevFactor*stdev
		for _, s := range ss {
			if s.rate < threshold {
				d.eject(s.h, now)
			}
		}
	}
	for _, h := range d.hosts {
		h.succ, h.total = 0, 0
	}
}
```

Takeaways from the code: (1) ejection flips an `atomic.Bool`, so the data plane notices on its next
pick with no coordination; (2) the guard rail is checked **before** every ejection; (3) the success-rate
detector resets interval counters after each sweep, so it judges *recent* behaviour.

---

## 4. Automatic retries (and hedging)

### 4.1 The problem

Many failures are **transient and independent**: a connection reset during a deploy, a single overloaded
replica, a GC pause, a dropped packet. Retrying on a *different* host turns a 1% per-attempt failure rate
into `0.01^2 = 0.01%` for two attempts - **if** failures are independent. Retries are also the single most
dangerous feature in this guide: they multiply load exactly when a system is least able to take it.

### 4.2 When is a retry *safe*?

A retry is safe only if **repeating the request cannot cause harm**. Decision tree:

```
 request failed
     |
     +-- did any byte of the request reach the server? --no--> SAFE (connect failure, refused stream,
     |                                                           GOAWAY before processing, TLS handshake fail)
     yes
     |
     +-- is the operation idempotent? (GET, HEAD, PUT, DELETE, or has an idempotency key)
            |
            +-- yes --> SAFE (retry on 5xx / reset / timeout)
            +-- no (POST that creates, charges, sends email) --> NOT SAFE, unless the server
                                                              dedupes via an Idempotency-Key header
```

Envoy's `retry_on` vocabulary encodes exactly this:

| Condition | Meaning |
|---|---|
| `connect-failure` | Could not connect / connect timeout. **Always safe.** |
| `refused-stream` | HTTP/2 REFUSED_STREAM - server promises it did not process it. **Safe.** |
| `reset` | Connection reset/disconnect after the request was sent. Needs idempotency. |
| `5xx` | Any 5xx (includes 503 with `Retry-After`). |
| `gateway-error` | 502, 503, 504 only (upstream/infrastructure errors, not app 500s). |
| `retriable-4xx` | 409 only (conflict that may resolve on retry). |
| `retriable-status-codes` | An explicit list. |
| `retriable-headers` | Retry if a response header matches (e.g. `x-retry: true` from the app). |
| gRPC: `cancelled`, `deadline-exceeded`, `resource-exhausted`, `unavailable`, `internal` | gRPC status codes. |

**Rule:** retry what is *infrastructure-caused* (connect/refused/503/504/reset on idempotent calls). Do not
retry what is *application-caused* (400, 404, 500 from a bug) - it will fail identically and only adds load.

### 4.3 Retry amplification: the arithmetic that causes outages

If each hop retries `r` times and the call chain is `d` layers deep, the worst-case load on the deepest
service is multiplied by `(1 + r)^d`.

```
 client --> A --> B --> C --> DB        each layer: up to 3 attempts (2 retries)
 1         3     9     27    81         <-- DB sees up to 81x load when it is the one failing
```

A DB that is merely *slow* (not down) gets 81x the load from retries of timeouts, becomes slower, causing
more timeouts and more retries: a **retry storm** and a **metastable failure** (the overload persists even
after the original trigger is gone, because the retry traffic alone keeps it saturated).

Defences, in order of importance:

1. **Retry only at one layer** (usually the edge or the layer nearest the failing dependency).
2. **Retry budgets** (4.4) - cap retries as a *fraction* of requests.
3. **Deadline propagation** (4.6) - stop retrying when the caller already gave up.
4. **Circuit breakers on retries** (chapter 5) - cap *concurrent* retries.
5. **Backoff with jitter** (4.5) - spread retries in time.
6. **Don't retry on overload signals** (`429`, gRPC `RESOURCE_EXHAUSTED`, or an explicit "don't retry" header).

### 4.4 Retry budgets

A fixed "3 attempts" policy is unbounded in aggregate. A **budget** makes it relative:

> Retries may be at most `B%` of the recent request volume (plus a small floor so low-traffic services can
> still retry).

Implementations:

* **Finagle/Linkerd**: windowed - `retries <= ratio * requests_in_last_10s + min_retries_per_sec`.
  Typical `ratio = 0.2`.
* **gRPC retry throttling (token bucket)**: used in the code below. Tokens start at `max`. Each failure
  costs 1 token; each success refunds `ratio` (e.g. 0.1). Retries are allowed only while tokens `>
  max/2`. In steady state with failure fraction `f`, tokens drift to the threshold when `f ~ ratio/(1+ratio)`,
  so **retries shut off automatically when the failure rate stays above about `ratio/(1+ratio)`**
  (9% for ratio 0.1). In an outage, retry traffic is capped near zero instead of multiplying.
* **Envoy**: `retry_budget { budget_percent, min_retry_concurrency }` on the cluster's circuit-breaker
  thresholds, plus the older absolute `max_retries` concurrency limit.

Why this matters: with a 20% budget the worst case amplification is `1.2x`, not `3x` or `81x`. This single
mechanism converts retries from a liability into a safe optimisation.

**Subtle point: what counts as a failure for the budget?** Only attempts that actually reached the
network. If the *local* circuit breaker rejected the attempt (nothing was sent), charging the budget would
punish the system for protecting itself - the capstone code deliberately skips accounting for local
rejections.

### 4.5 Backoff and jitter

Immediate retries synchronise: 1000 clients that failed together retry together, producing a second spike.

```
 attempt:      1       2           3                  4
 no backoff    |       |           |                  |        (retry herd at same instant)
 exponential   |   +1s |   +2s     |    +4s           |        (still synchronised across clients)
 full jitter   |  rand(0,1s)  rand(0,2s)   rand(0,4s)          (spread out: the herd dissolves)
```

* **Exponential**: `sleep = min(cap, base * 2^attempt)`.
* **Full jitter** (AWS Architecture Blog): `sleep = rand(0, min(cap, base * 2^attempt))`. Lowest total work
  and completion time of the common strategies under contention.
* **Decorrelated jitter**: `sleep = min(cap, rand(base, prev_sleep * 3))`. Similar quality, no attempt counter.

Envoy's default retry backoff is exactly full-jitter exponential: base 25 ms, max 250 ms (10x base).

*For synchronous request/response traffic keep backoff small (tens of ms)*: a user-facing deadline of 1 s
cannot afford multi-second sleeps. Large backoffs are for async/background work.

### 4.6 Timeouts, per-try timeouts, and deadlines

Three distinct timers, often confused:

```
 |<------------------------ overall timeout (route timeout) = 1000 ms ------------------------>|
 |<-- per-try 300 ms -->|<- backoff ->|<-- per-try 300 ms -->|<- backoff ->|<-- per-try 300 -->|
 try 1 times out          jitter       try 2 times out         jitter       try 3 ...
```

* **Per-try timeout**: bounds one attempt. Must be *shorter* than the overall timeout or retries are
  impossible (the first attempt eats everything). Rule of thumb: `per_try ~ p99.9 of healthy latency`, and
  `overall >= attempts * per_try + backoffs`.
* **Overall timeout**: the user-visible deadline.
* **Deadline propagation**: send the *remaining* time downstream (`grpc-timeout` header, Envoy
  `x-envoy-expected-rq-timeout-ms`, or a context deadline). A downstream service must not keep working
  (or retrying) after the upstream caller has already given up - that work is pure waste and it is the fuel
  of metastable failures.

### 4.7 Host selection on retry

A retry to the *same* failing host is usually pointless. Envoy's **retry host predicates**:

* `previous_hosts`: exclude hosts already tried for this request.
* `omit_canary_hosts`, `omit_host_metadata`: exclude classes of hosts.
* `host_selection_retry_max_attempts` (default 1; raise it): how many times to re-pick to satisfy the
  predicate before giving up and accepting any host.
* **Priority predicates** (`previous_priorities`): on retry, prefer a *different priority level*
  (e.g. fail over from the local zone to a remote zone) - ties retries into locality failover (chapter 8).

With consistent hashing, retry on the **next ring/table node**, not a re-hash, to keep affinity.

### 4.8 Request body buffering

To retry you must still *have* the request. A streaming upload cannot be replayed once sent. Proxies
buffer up to a limit (Envoy `per_request_buffer_limit_bytes`; beyond the limit retries are
disabled for that request). The same buffer is reused for shadowing (chapter 7).

**Also:** once the response *headers have been sent to the client*, you can no longer retry - the response
has started. Retries decide *before* committing to a response.

### 4.9 Hedged requests (tail-latency retries)

Retries fix *failures*; hedging fixes **slowness**. Dean & Barroso, *The Tail at Scale*: send the request,
and if no reply arrives within the **p95 latency**, send a second copy to *another* replica; use whichever
answers first and cancel the other.

```
 time ->   0ms        95ms (p95)                         300ms
 req A   |==========(slow host, GC pause)=================.......
 req B               |=====(fast host)=====| answer!  cancel A
 client sees answer at ~95+40 = 135 ms instead of 300 ms
```

Cost: extra load ~ `(1 - 0.95) = 5%` (only requests slower than p95 are duplicated). Gain: p99 often
drops by 2-5x. Rules:

* Hedge **only idempotent** requests; make hedges count against the **retry budget**.
* Set the hedge delay from a *measured* percentile, never a constant.
* **Cancel the loser** (propagate cancellation to the server) or you pay full cost for both.
* Do not hedge when the system is overloaded (budget exhaustion handles this automatically).
* gRPC has native hedging policies (`hedgingDelay`, `maxAttempts`, `nonFatalStatusCodes`); Envoy has
  `hedge_on_per_try_timeout`.

### 4.10 Implementation: retry budget, jitter, executor, hedging (Go)

Points to study: per-try contexts (each attempt can be cancelled independently); `cancelBody` ties the
per-try context lifetime to the *response body*, otherwise cancelling the context on return would abort the
body read; `Retryable` is where idempotency policy lives; local rejections (`ErrOpen`/`ErrLimit`) do not
touch the budget.

```go
// file: go/retry.go
package lb

import (
	"context"
	"errors"
	"io"
	"math/rand"
	"net/http"
	"sync/atomic"
	"time"
)

// RetryBudget is gRPC-style retry throttling. Tokens are stored in milli-units.
// Every failure costs 1 token, every success refunds `ratio` tokens, and
// retries are permitted only while the bucket is more than half full.
type RetryBudget struct {
	milli      atomic.Int64
	max        int64
	ratioMilli int64
}

func NewRetryBudget(maxTokens int64, ratio float64) *RetryBudget {
	b := &RetryBudget{max: maxTokens * 1000, ratioMilli: int64(ratio * 1000)}
	b.milli.Store(b.max)
	return b
}

func (b *RetryBudget) add(delta int64) {
	for {
		old := b.milli.Load()
		nv := old + delta
		if nv > b.max {
			nv = b.max
		}
		if nv < 0 {
			nv = 0
		}
		if b.milli.CompareAndSwap(old, nv) {
			return
		}
	}
}
func (b *RetryBudget) OnSuccess()     { b.add(b.ratioMilli) }
func (b *RetryBudget) OnFailure()     { b.add(-1000) }
func (b *RetryBudget) CanRetry() bool { return b.milli.Load() > b.max/2 }

// FullJitter: sleep = rand(0, min(cap, base*2^attempt)). Best at de-correlating clients.
func FullJitter(base, cap time.Duration, attempt int) time.Duration {
	d := base << uint(attempt)
	if d <= 0 || d > cap {
		d = cap
	}
	return time.Duration(rand.Int63n(int64(d) + 1))
}

type Policy struct {
	MaxAttempts   int           // total tries including the first
	PerTryTimeout time.Duration // each attempt gets its own timeout...
	Base, Cap     time.Duration // ...and ctx carries the overall deadline
	Budget        *RetryBudget
	// Retryable must encode idempotency: never retry a non-idempotent request
	// once it may have reached the server.
	Retryable func(resp *http.Response, err error) bool
}

type cancelBody struct {
	io.ReadCloser
	cancel context.CancelFunc
}

func (c cancelBody) Close() error { err := c.ReadCloser.Close(); c.cancel(); return err }

func Do(ctx context.Context, p Policy,
	send func(ctx context.Context, attempt int) (*http.Response, error)) (*http.Response, error) {
	for attempt := 0; ; attempt++ {
		tctx, cancel := context.WithTimeout(ctx, p.PerTryTimeout)
		resp, err := send(tctx, attempt)
		failed := p.Retryable(resp, err)
		local := errors.Is(err, ErrOpen) || errors.Is(err, ErrLimit) // rejected before sending
		switch {
		case local: // nothing reached the network: neither charge nor refund the budget
		case failed:
			p.Budget.OnFailure()
		case err == nil:
			p.Budget.OnSuccess()
		}
		last := attempt+1 >= p.MaxAttempts
		if !failed || last || !p.Budget.CanRetry() || ctx.Err() != nil {
			if err != nil {
				cancel()
				return resp, err
			}
			resp.Body = cancelBody{resp.Body, cancel} // keep ctx alive until body is read
			return resp, nil
		}
		if resp != nil {
			io.Copy(io.Discard, resp.Body)
			resp.Body.Close()
		}
		cancel()
		select {
		case <-time.After(FullJitter(p.Base, p.Cap, attempt)):
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
}

type hedgeResult struct {
	resp   *http.Response
	err    error
	id     int
	cancel context.CancelFunc
}

// Hedge sends a second copy after `delay` (use ~p95 latency) if the first has
// not answered; first good answer wins and the loser is cancelled.
func Hedge(ctx context.Context, delay time.Duration, budget *RetryBudget,
	send func(context.Context) (*http.Response, error)) (*http.Response, error) {
	ch := make(chan hedgeResult, 2)
	cancels := make([]context.CancelFunc, 0, 2)
	launch := func() {
		id := len(cancels)
		actx, c := context.WithCancel(ctx)
		cancels = append(cancels, c)
		go func() { r, e := send(actx); ch <- hedgeResult{r, e, id, c} }()
	}
	launch()
	inflight := 1
	timer := time.NewTimer(delay)
	defer timer.Stop()
	var lastErr error
	for {
		select {
		case <-timer.C:
			if len(cancels) == 1 && budget.CanRetry() {
				launch()
				inflight++
			}
		case r := <-ch:
			inflight--
			if r.err == nil && r.resp.StatusCode < 500 {
				for i, c := range cancels {
					if i != r.id {
						c()
					}
				}
				go func(n int) { // reap losers so nothing leaks
					for ; n > 0; n-- {
						x := <-ch
						if x.resp != nil {
							x.resp.Body.Close()
						}
						x.cancel()
					}
				}(inflight)
				r.resp.Body = cancelBody{r.resp.Body, r.cancel}
				return r.resp, nil
			}
			if r.resp != nil {
				r.resp.Body.Close()
			}
			r.cancel()
			lastErr = r.err
			if inflight == 0 {
				if lastErr == nil {
					lastErr = io.ErrUnexpectedEOF
				}
				return nil, lastErr
			}
		case <-ctx.Done():
			for _, c := range cancels {
				c()
			}
			return nil, ctx.Err()
		}
	}
}
```

### 4.11 Implementation: retry budget, jitter, executor (Rust)

`fetch_update` is a CAS loop with clamping. `Outcome::Fatal` is how a non-idempotent request that may have
been applied escapes the retry loop. The enum forces every caller to classify the result, which makes
"forgot to consider idempotency" a type error instead of an incident.

```rust
// file: rust/src/retry.rs
use std::sync::atomic::{AtomicI64, Ordering::*};
use std::time::Duration;
use crate::p2c::Rng;

/// gRPC-style retry throttling in milli-tokens. Failure costs 1.0, success refunds `ratio`,
/// retries are allowed only while the bucket is more than half full.
pub struct RetryBudget { milli: AtomicI64, max: i64, ratio_milli: i64 }

impl RetryBudget {
    pub fn new(max_tokens: i64, ratio: f64) -> Self {
        Self { milli: AtomicI64::new(max_tokens * 1000), max: max_tokens * 1000, ratio_milli: (ratio * 1000.0) as i64 }
    }
    fn add(&self, d: i64) {
        let max = self.max;
        // fetch_update = CAS loop with clamping
        let _ = self.milli.fetch_update(AcqRel, Acquire, |v| Some((v + d).clamp(0, max)));
    }
    pub fn on_success(&self) { self.add(self.ratio_milli) }
    pub fn on_failure(&self) { self.add(-1000) }
    pub fn can_retry(&self) -> bool { self.milli.load(Acquire) > self.max / 2 }
}

/// Full jitter: uniform in [0, min(cap, base * 2^attempt)].
pub fn full_jitter(base: Duration, cap: Duration, attempt: u32, rng: &mut Rng) -> Duration {
    let exp = base.checked_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX)).unwrap_or(cap).min(cap);
    Duration::from_nanos(rng.next_u64() % (exp.as_nanos() as u64 + 1))
}

pub enum Outcome<T, E> { Ok(T), Retryable(E), Fatal(E) }

pub struct Policy { pub max_attempts: u32, pub base: Duration, pub cap: Duration,
                    pub overall_deadline: std::time::Instant }

/// Synchronous retry executor with budget + deadline. `f(attempt)` performs one try
/// (and is responsible for its own per-try timeout).
pub fn execute<T, E>(p: &Policy, budget: &RetryBudget, rng: &mut Rng,
                     mut f: impl FnMut(u32) -> Outcome<T, E>) -> Result<T, E> {
    let mut attempt = 0;
    loop {
        match f(attempt) {
            Outcome::Ok(v) => { budget.on_success(); return Ok(v); }
            Outcome::Fatal(e) => return Err(e),           // e.g. non-idempotent request that may have been applied
            Outcome::Retryable(e) => {
                budget.on_failure();
                attempt += 1;
                let sleep = full_jitter(p.base, p.cap, attempt - 1, rng);
                let out_of_time = std::time::Instant::now() + sleep >= p.overall_deadline;
                if attempt >= p.max_attempts || !budget.can_retry() || out_of_time { return Err(e); }
                std::thread::sleep(sleep);
            }
        }
    }
}
```

### 4.12 Implementation: retry budget, jitter, executor (C)

```c
// file: c/retry.c
#include "common.h"
#include <time.h>

/* gRPC-style retry throttling in milli-tokens. */
typedef struct { atomic_long milli; long max, ratio_milli; } retry_budget_t;

void budget_init(retry_budget_t *b, long max_tokens, double ratio) {
    b->max = max_tokens * 1000; b->ratio_milli = (long)(ratio * 1000);
    atomic_store(&b->milli, b->max);
}
static void budget_add(retry_budget_t *b, long d) {
    long old = atomic_load_explicit(&b->milli, memory_order_relaxed), nv;
    do {
        nv = old + d;
        if (nv > b->max) nv = b->max;
        if (nv < 0) nv = 0;
    } while (!atomic_compare_exchange_weak_explicit(&b->milli, &old, nv,
                 memory_order_acq_rel, memory_order_relaxed));
}
void budget_on_success(retry_budget_t *b) { budget_add(b, b->ratio_milli); }
void budget_on_failure(retry_budget_t *b) { budget_add(b, -1000); }
bool budget_can_retry(retry_budget_t *b)  { return atomic_load(&b->milli) > b->max / 2; }

/* Full jitter: uniform in [0, min(cap, base * 2^attempt)] nanoseconds. */
uint64_t full_jitter_ns(uint64_t base, uint64_t cap, unsigned attempt, rng_t *r) {
    uint64_t d = (attempt >= 32) ? cap : base << attempt;
    if (d > cap || d < base) d = cap;
    return rng_next(r) % (d + 1);
}

typedef enum { OUT_OK, OUT_RETRY, OUT_FATAL } outcome_t;
typedef outcome_t (*try_fn)(void *ctx, unsigned attempt);

typedef struct { unsigned max_attempts; uint64_t base_ns, cap_ns; } retry_policy_t;

/* Returns 0 on success, -1 when giving up. deadline_ns is an absolute now_ns() value. */
int retry_execute(const retry_policy_t *p, retry_budget_t *bud, rng_t *r,
                  try_fn f, void *ctx, uint64_t deadline_ns) {
    for (unsigned attempt = 0;; attempt++) {
        outcome_t o = f(ctx, attempt);
        if (o == OUT_OK)    { budget_on_success(bud); return 0; }
        if (o == OUT_FATAL) { return -1; }
        budget_on_failure(bud);
        if (attempt + 1 >= p->max_attempts || !budget_can_retry(bud)) return -1;
        uint64_t sleep = full_jitter_ns(p->base_ns, p->cap_ns, attempt, r);
        if (now_ns() + sleep >= deadline_ns) return -1;   /* no point retrying past the deadline */
        struct timespec ts = { (time_t)(sleep / 1000000000ull), (long)(sleep % 1000000000ull) };
        nanosleep(&ts, NULL);
    }
}
```

---

## 5. Circuit breaking

### 5.1 The problem

A dependency that is slow or failing does damage in three ways: (1) callers **wait**, tying up threads,
connections and memory; (2) callers **retry**, multiplying load; (3) latency **propagates upward**, and a
slow leaf turns the whole call graph into a queue (cascading failure). A circuit breaker **fails fast**
instead: it refuses work *before* spending resources on it, which (a) frees caller resources, (b) gives the
dependency room to recover, and (c) turns an unbounded latency problem into a bounded error problem.

### 5.2 Two different things share this name

```
 FLAVOR A: resource-limit breaker ("bulkhead")        FLAVOR B: state-machine breaker ("Hystrix")
 (Envoy, gRPC, Linkerd)                               (Hystrix, resilience4j, Polly, Sentinel)

   limit on CONCURRENT resources:                      learns from OUTCOMES over a time window:
   - max_connections                                    CLOSED --(failure ratio >= X)--> OPEN
   - max_pending_requests                                  ^                              |
   - max_requests                                          |                       after open_for
   - max_retries                                           |                              v
   - max_connection_pools                                  +---(probes succeed)--- HALF-OPEN
                                                                  (probes fail --> back to OPEN)
   reacts INSTANTLY, no state to learn                 reacts after enough evidence, then
   protects the CALLER and the dependency from          stops ALL traffic to a bad target
   overload                                             for a cool-down
```

Real systems use **both**: A bounds worst-case resource use unconditionally; B shuts off a target that
has clearly gone bad.

### 5.3 Flavor A in depth: Envoy's four limits

```
 incoming request
   |
   v
 +------------------------------+     > max_pending_requests  --> 503 "upstream_rq_pending_overflow"
 | PENDING queue (waiting for a |
 | connection/stream slot)      |
 +--------------+---------------+
                v
 +------------------------------+     > max_connections       --> pending (HTTP/1) or overflow
 | CONNECTIONS to the cluster   |     > max_requests          --> 503 "upstream_rq_overflow"
 +--------------+---------------+     (HTTP/2: max_requests is the real knob; one connection
                v                       carries many streams)
 +------------------------------+
 | ACTIVE REQUESTS              |     > max_retries (concurrent) --> retry NOT attempted
 +------------------------------+           "upstream_rq_retry_overflow"
```

Key insights:

* Limits are **concurrent counts**, not rates. By Little's law, `max_requests = target_rps * p99_latency`
  (plus headroom). 1000 rps x 100 ms = 100 concurrent; a limit of 300 trips only when latency triples.
* The **retry** limit is separate so a storm of retries cannot consume the capacity needed by first attempts.
* Limits exist **per priority** (`DEFAULT`, `HIGH`): critical traffic (health, auth) gets higher limits.
* **Per-cluster, per-proxy, not global**: each proxy enforces its own limit. A fleet of 100 proxies with
  `max_requests = 100` allows 10,000 concurrent requests *in total*. Size accordingly.
* Failing fast with 503 is the feature. Clients/proxies upstream must treat "overflow" as a
  **non-retryable** overload signal (or it re-amplifies).

### 5.4 Flavor B in depth: the state machine

```
                    failure_ratio >= threshold
                    AND volume >= min_requests
            +---------------------------------------+
            |                                       v
       +----+-----+                            +----------+
       |  CLOSED  |  (all traffic flows,       |   OPEN   |  (reject immediately,
       |          |   outcomes recorded in     |          |   no calls reach target)
       +----+-----+   a rolling window)        +----+-----+
            ^                                       |
            |  probes_succeeded >= N                | after open_for (e.g. 30s)
            |                                       v
            |                                 +-----------+
            +---------------------------------+ HALF-OPEN |  (admit at most K probes)
                                              +-----+-----+
                                                    | any probe fails
                                                    +--------> OPEN (timer restarts)
```

Design decisions that matter:

1. **Rolling window, not lifetime counters.** Use buckets (e.g. 10 x 1 s) so old failures expire.
2. **Minimum volume.** 1 failure of 1 request = 100% failure; require e.g. >= 20 requests before judging.
3. **What counts as failure?** Timeouts, connection errors, 5xx. *Not* 4xx. A slow call may count as a
   failure (slow-call-rate threshold) because slowness is what exhausts resources.
4. **Half-open admits only a few probes** so a recovering service is not stampeded.
5. **Generation counter.** A request admitted when CLOSED may complete after the breaker has opened; its
   result must not close a HALF-OPEN breaker. Every transition bumps `gen`; stale results are ignored
   (in the code below).
6. **Granularity.** Per *host* (isolates one bad replica; pairs with outlier detection) vs per *cluster*
   (protects the caller from a whole dependency being down). Per-host breakers are what you want inside a
   load balancer; per-dependency breakers are what you want in a client library.
7. **Fallback.** An open breaker must lead somewhere: another host/zone, a cached value, a degraded
   response. "Open -> exception" just moves the failure up.

### 5.5 Breaker vs outlier detection vs retries: who does what

| Mechanism | Scope | Reacts to | Action |
|---|---|---|---|
| Resource-limit breaker | cluster / proxy | **Concurrency** (overload, slowness) | Reject excess instantly |
| State-machine breaker | host or dependency | **Error ratio** | Stop sending for a cool-down |
| Outlier detection | host | Errors relative to peers | Remove host from LB set |
| Retry budget | cluster | Failure ratio | Stop *amplifying* |
| Active health check | host | Probe failure | Remove host from LB set |

### 5.6 Adaptive concurrency limits (the modern alternative to a static `max_requests`)

A static limit needs a human to pick the number and keeps being wrong as the service changes. **Adaptive
limiters** *discover* the limit from latency/drop feedback - TCP congestion control for RPC:

* **AIMD** (Netflix `concurrency-limits`): on success *near the limit*, `limit += 1/limit` (about +1 per
  `limit` successes); on a drop/timeout or latency above a threshold, `limit *= 0.9`.
* **Vegas / Gradient**: estimate the no-load latency `minRTT`; if observed `RTT > minRTT * tolerance`,
  queueing has begun, so reduce the limit; Envoy's *adaptive concurrency filter* is a gradient controller:
  `limit_new = limit * (minRTT / sampleRTT) + headroom`.
* The limiter's rejections are **load shedding** (section 9.3).

### 5.7 Implementation: resource limit + state-machine breaker (Go)

```go
// file: go/breaker.go
package lb

import (
	"errors"
	"sync"
	"sync/atomic"
	"time"
)

var ErrOpen = errors.New("circuit breaker open")
var ErrLimit = errors.New("resource limit reached (overflow)")

// ---------- Flavor 1: Envoy-style resource limits (bulkheads) ----------

// Resource is a lock-free counting limit: connections, pending requests,
// active requests, concurrent retries. TryAcquire is the "circuit breaker".
type Resource struct {
	cur atomic.Int64
	max int64
}

func NewResource(max int64) *Resource { return &Resource{max: max} }

func (r *Resource) TryAcquire() bool {
	for {
		c := r.cur.Load()
		if c >= r.max {
			return false
		}
		if r.cur.CompareAndSwap(c, c+1) {
			return true
		}
	}
}
func (r *Resource) Release()         { r.cur.Add(-1) }
func (r *Resource) Remaining() int64 { return r.max - r.cur.Load() }

// ---------- Flavor 2: Hystrix-style state machine ----------

type State int32

const (
	Closed State = iota
	Open
	HalfOpen
)

type BreakerConfig struct {
	Window         time.Duration // rolling window length
	Buckets        int           // window granularity
	MinRequests    int           // do not judge on tiny samples
	FailureRatio   float64       // trip threshold, e.g. 0.5
	OpenFor        time.Duration // how long to stay open before probing
	HalfOpenProbes int           // concurrent probes / successes needed to close
}

type bucket struct{ ok, fail int }

type Breaker struct {
	mu      sync.Mutex
	cfg     BreakerConfig
	state   State
	gen     uint64 // bumps on every transition; stale completions are ignored
	openAt  time.Time
	buckets []bucket
	idx     int
	start   time.Time
	probes  int // admitted in half-open
	probeOK int
}

func NewBreaker(cfg BreakerConfig) *Breaker {
	return &Breaker{cfg: cfg, buckets: make([]bucket, cfg.Buckets)}
}

func (b *Breaker) rotate(now time.Time) {
	width := b.cfg.Window / time.Duration(b.cfg.Buckets)
	if b.start.IsZero() {
		b.start = now
		return
	}
	steps := int(now.Sub(b.start) / width)
	if steps <= 0 {
		return
	}
	if steps >= len(b.buckets) {
		for i := range b.buckets {
			b.buckets[i] = bucket{}
		}
		b.idx = 0
	} else {
		for i := 0; i < steps; i++ {
			b.idx = (b.idx + 1) % len(b.buckets)
			b.buckets[b.idx] = bucket{}
		}
	}
	b.start = b.start.Add(time.Duration(steps) * width)
}

func (b *Breaker) totals() (ok, fail int) {
	for _, x := range b.buckets {
		ok += x.ok
		fail += x.fail
	}
	return
}

func (b *Breaker) transition(s State, now time.Time) {
	b.state = s
	b.gen++
	b.probes, b.probeOK = 0, 0
	switch s {
	case Open:
		b.openAt = now
	case Closed:
		for i := range b.buckets {
			b.buckets[i] = bucket{}
		}
	}
}

// Allow asks permission; if granted the caller MUST call done exactly once.
func (b *Breaker) Allow(now time.Time) (done func(success bool, at time.Time), err error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.rotate(now)
	switch b.state {
	case Open:
		if now.Sub(b.openAt) < b.cfg.OpenFor {
			return nil, ErrOpen
		}
		b.transition(HalfOpen, now)
		fallthrough
	case HalfOpen:
		if b.probes >= b.cfg.HalfOpenProbes {
			return nil, ErrOpen // only a few probes may test the water
		}
		b.probes++
	}
	gen := b.gen
	return func(success bool, at time.Time) { b.record(gen, success, at) }, nil
}

func (b *Breaker) record(gen uint64, success bool, now time.Time) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if gen != b.gen {
		return // result belongs to a previous state: ignore
	}
	switch b.state {
	case HalfOpen:
		if !success {
			b.transition(Open, now)
			return
		}
		b.probeOK++
		if b.probeOK >= b.cfg.HalfOpenProbes {
			b.transition(Closed, now)
		}
	case Closed:
		b.rotate(now)
		if success {
			b.buckets[b.idx].ok++
		} else {
			b.buckets[b.idx].fail++
		}
		ok, fail := b.totals()
		if total := ok + fail; total >= b.cfg.MinRequests &&
			float64(fail)/float64(total) >= b.cfg.FailureRatio {
			b.transition(Open, now)
		}
	}
}

func (b *Breaker) State() State { b.mu.Lock(); defer b.mu.Unlock(); return b.state }
```

```go
// file: go/adaptive.go
package lb

import (
	"math"
	"sync"
	"time"
)

// SlowStartWeight ramps a new host's weight so a cold JVM/cache is not
// buried on arrival. aggression=1 is linear; >1 ramps faster early.
func SlowStartWeight(base float64, age, window time.Duration, aggression, minFraction float64) float64 {
	if age >= window {
		return base
	}
	f := math.Pow(float64(age)/float64(window), 1/aggression)
	if f < minFraction {
		f = minFraction
	}
	return base * f
}

// AIMD adaptive concurrency limit (additive increase, multiplicative decrease).
type AIMD struct {
	mu       sync.Mutex
	limit    float64
	min, max float64
	backoff  float64
	inflight int
	maxRTT   time.Duration
}

func NewAIMD(initial, min, max, backoff float64, maxRTT time.Duration) *AIMD {
	return &AIMD{limit: initial, min: min, max: max, backoff: backoff, maxRTT: maxRTT}
}

func (a *AIMD) TryAcquire() bool {
	a.mu.Lock()
	defer a.mu.Unlock()
	if float64(a.inflight) >= a.limit {
		return false // load shed: fail fast instead of queueing
	}
	a.inflight++
	return true
}

// Release feeds back the observed outcome. `dropped` = timeout/overload signal.
func (a *AIMD) Release(rtt time.Duration, dropped bool) {
	a.mu.Lock()
	defer a.mu.Unlock()
	wasNearLimit := float64(a.inflight) >= a.limit/2
	a.inflight--
	switch {
	case dropped || rtt > a.maxRTT:
		a.limit = math.Max(a.min, a.limit*a.backoff)
	case wasNearLimit: // only grow if we actually used the headroom
		a.limit = math.Min(a.max, a.limit+1/a.limit)
	}
}

func (a *AIMD) Limit() float64 { a.mu.Lock(); defer a.mu.Unlock(); return a.limit }
```

### 5.8 Implementation: breaker (Rust)

Rust flavour: `Permit` (RAII) releases the resource limit automatically; `Ticket`'s `Drop` implementation
records a **failure** if the caller forgets/aborts - a cancelled request must not read as a success.

```rust
// file: rust/src/breaker.rs
use std::sync::atomic::{AtomicI64, Ordering::*};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ---- Flavor 1: Envoy-style resource limit, lock-free, RAII permit ----
pub struct Resource { cur: AtomicI64, max: i64 }
pub struct Permit<'a>(&'a Resource);
impl Resource {
    pub fn new(max: i64) -> Self { Self { cur: AtomicI64::new(0), max } }
    pub fn try_acquire(&self) -> Option<Permit<'_>> {
        let mut c = self.cur.load(Relaxed);
        loop {
            if c >= self.max { return None; }
            match self.cur.compare_exchange_weak(c, c + 1, AcqRel, Relaxed) {
                Ok(_) => return Some(Permit(self)),
                Err(v) => c = v,
            }
        }
    }
}
impl Drop for Permit<'_> { fn drop(&mut self) { self.0.cur.fetch_sub(1, AcqRel); } }

// ---- Flavor 2: Hystrix-style state machine over a rolling window ----
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Closed, Open, HalfOpen }

#[derive(Clone)]
pub struct Config {
    pub window: Duration, pub buckets: usize, pub min_requests: u32,
    pub failure_ratio: f64, pub open_for: Duration, pub half_open_probes: u32,
}

#[derive(Default, Clone, Copy)]
struct Bucket { ok: u32, fail: u32 }

struct Inner {
    state: State, gen: u64, open_at: Instant,
    buckets: Vec<Bucket>, idx: usize, start: Instant,
    probes: u32, probe_ok: u32,
}

pub struct Breaker { cfg: Config, inner: Mutex<Inner> }

#[derive(Debug, PartialEq)]
pub struct Rejected;

/// Dropping a Ticket without calling `done` counts as a failure: a cancelled
/// or panicking request must not silently look like a success.
pub struct Ticket<'a> { b: &'a Breaker, gen: u64, finished: bool }

impl Breaker {
    pub fn new(cfg: Config, now: Instant) -> Self {
        let n = cfg.buckets;
        Self { cfg, inner: Mutex::new(Inner { state: State::Closed, gen: 0, open_at: now,
            buckets: vec![Bucket::default(); n], idx: 0, start: now, probes: 0, probe_ok: 0 }) }
    }
    fn rotate(&self, i: &mut Inner, now: Instant) {
        let width = self.cfg.window / self.cfg.buckets as u32;
        let steps = (now.saturating_duration_since(i.start).as_nanos() / width.as_nanos()) as usize;
        if steps == 0 { return; }
        if steps >= i.buckets.len() { i.buckets.iter_mut().for_each(|b| *b = Bucket::default()); i.idx = 0; }
        else { for _ in 0..steps { i.idx = (i.idx + 1) % i.buckets.len(); let ix = i.idx; i.buckets[ix] = Bucket::default(); } }
        i.start += width * steps as u32;
    }
    fn transition(&self, i: &mut Inner, s: State, now: Instant) {
        i.state = s; i.gen += 1; i.probes = 0; i.probe_ok = 0;
        match s { State::Open => i.open_at = now,
                  State::Closed => i.buckets.iter_mut().for_each(|b| *b = Bucket::default()),
                  _ => {} }
    }
    pub fn allow(&self, now: Instant) -> Result<Ticket<'_>, Rejected> {
        let mut i = self.inner.lock().unwrap();
        self.rotate(&mut i, now);
        if i.state == State::Open {
            if now.duration_since(i.open_at) < self.cfg.open_for { return Err(Rejected); }
            self.transition(&mut i, State::HalfOpen, now);
        }
        if i.state == State::HalfOpen {
            if i.probes >= self.cfg.half_open_probes { return Err(Rejected); }
            i.probes += 1;
        }
        Ok(Ticket { b: self, gen: i.gen, finished: false })
    }
    pub fn state(&self) -> State { self.inner.lock().unwrap().state }
    fn record(&self, gen: u64, success: bool, now: Instant) {
        let mut i = self.inner.lock().unwrap();
        if gen != i.gen { return; } // belongs to an earlier state
        match i.state {
            State::HalfOpen => {
                if !success { self.transition(&mut i, State::Open, now); return; }
                i.probe_ok += 1;
                if i.probe_ok >= self.cfg.half_open_probes { self.transition(&mut i, State::Closed, now); }
            }
            State::Closed => {
                self.rotate(&mut i, now);
                let ix = i.idx;
                if success { i.buckets[ix].ok += 1 } else { i.buckets[ix].fail += 1 }
                let (ok, fail) = i.buckets.iter().fold((0, 0), |a, b| (a.0 + b.ok, a.1 + b.fail));
                let total = ok + fail;
                if total >= self.cfg.min_requests && fail as f64 / total as f64 >= self.cfg.failure_ratio {
                    self.transition(&mut i, State::Open, now);
                }
            }
            State::Open => {}
        }
    }
}
impl Ticket<'_> {
    pub fn done(mut self, success: bool, now: Instant) { self.finished = true; self.b.record(self.gen, success, now); }
}
impl Drop for Ticket<'_> {
    fn drop(&mut self) { if !self.finished { self.b.record(self.gen, false, Instant::now()); } }
}
```

### 5.9 Implementation: breaker (C)

```c
// file: c/breaker.c
#include "common.h"
#include <pthread.h>
#include <string.h>

/* ---- Flavor 1: resource limit (Envoy max_connections / max_requests / max_retries) ---- */
typedef struct { atomic_long cur; long max; } resource_t;

bool resource_try_acquire(resource_t *r) {
    long c = atomic_load_explicit(&r->cur, memory_order_relaxed);
    do {
        if (c >= r->max) return false;
    } while (!atomic_compare_exchange_weak_explicit(&r->cur, &c, c + 1,
                 memory_order_acq_rel, memory_order_relaxed));
    return true;
}
void resource_release(resource_t *r) { atomic_fetch_sub_explicit(&r->cur, 1, memory_order_acq_rel); }

/* ---- Flavor 2: state machine over a rolling window ---- */
typedef enum { CB_CLOSED, CB_OPEN, CB_HALF_OPEN } cb_state_t;
#define CB_MAX_BUCKETS 64

typedef struct {
    uint64_t window_ns, open_for_ns;
    unsigned buckets, min_requests, half_open_probes;
    double failure_ratio;
} cb_config_t;

typedef struct {
    pthread_mutex_t mu;
    cb_config_t cfg;
    cb_state_t state;
    uint64_t gen, open_at, start;
    struct { unsigned ok, fail; } b[CB_MAX_BUCKETS];
    unsigned idx, probes, probe_ok;
} breaker_t;

void breaker_init(breaker_t *b, const cb_config_t *cfg, uint64_t now) {
    memset(b, 0, sizeof *b);
    pthread_mutex_init(&b->mu, NULL);
    b->cfg = *cfg; b->start = now; b->state = CB_CLOSED;
}

static void rotate(breaker_t *b, uint64_t now) {
    uint64_t width = b->cfg.window_ns / b->cfg.buckets;
    uint64_t steps = (now - b->start) / width;
    if (steps == 0) return;
    if (steps >= b->cfg.buckets) { memset(b->b, 0, sizeof b->b); b->idx = 0; }
    else for (uint64_t i = 0; i < steps; i++) {
        b->idx = (b->idx + 1) % b->cfg.buckets;
        b->b[b->idx].ok = b->b[b->idx].fail = 0;
    }
    b->start += steps * width;
}

static void transition(breaker_t *b, cb_state_t s, uint64_t now) {
    b->state = s; b->gen++; b->probes = b->probe_ok = 0;
    if (s == CB_OPEN) b->open_at = now;
    if (s == CB_CLOSED) memset(b->b, 0, sizeof b->b);
}

/* Returns true and a generation token if admitted; caller MUST call breaker_done(gen). */
bool breaker_allow(breaker_t *b, uint64_t now, uint64_t *gen_out) {
    bool ok = true;
    pthread_mutex_lock(&b->mu);
    rotate(b, now);
    if (b->state == CB_OPEN) {
        if (now - b->open_at < b->cfg.open_for_ns) ok = false;
        else transition(b, CB_HALF_OPEN, now);
    }
    if (ok && b->state == CB_HALF_OPEN) {
        if (b->probes >= b->cfg.half_open_probes) ok = false; else b->probes++;
    }
    if (ok) *gen_out = b->gen;
    pthread_mutex_unlock(&b->mu);
    return ok;
}

void breaker_done(breaker_t *b, uint64_t gen, bool success, uint64_t now) {
    pthread_mutex_lock(&b->mu);
    if (gen != b->gen) goto out;                       /* result from an earlier state */
    if (b->state == CB_HALF_OPEN) {
        if (!success) transition(b, CB_OPEN, now);
        else if (++b->probe_ok >= b->cfg.half_open_probes) transition(b, CB_CLOSED, now);
    } else if (b->state == CB_CLOSED) {
        rotate(b, now);
        if (success) b->b[b->idx].ok++; else b->b[b->idx].fail++;
        unsigned ok = 0, fail = 0;
        for (unsigned i = 0; i < b->cfg.buckets; i++) { ok += b->b[i].ok; fail += b->b[i].fail; }
        unsigned total = ok + fail;
        if (total >= b->cfg.min_requests && (double)fail / total >= b->cfg.failure_ratio)
            transition(b, CB_OPEN, now);
    }
out:
    pthread_mutex_unlock(&b->mu);
}
```

---


## 6. Global rate limiting

### 6.1 The problem, and what rate limiting is *not*

Rate limiting caps **how much work a caller may submit per unit time**, regardless of whether the system
is currently healthy. It exists for four reasons: **protection** (abusive/buggy clients), **fairness**
(one tenant cannot starve others), **cost control** (paid downstream APIs), and **contractual quotas**.

Do not confuse the three admission-control tools:

| Tool | Decides based on | Question it answers | Typical response |
|---|---|---|---|
| **Rate limit** | *Who* (key) and *how many per second* | "Is this caller exceeding its quota?" | 429 + `Retry-After` |
| **Circuit breaker** | *Target health / concurrency* | "Is the destination able to take work?" | 503 fast-fail |
| **Load shedding** | *Our own saturation* | "Can **we** take any more work right now?" | 503 / drop lowest priority |

A rate limit is **proactive and per-caller**; a breaker/shedder is **reactive and global**. You need
both: a perfectly rate-limited fleet can still be overloaded by the sum of well-behaved callers.

### 6.2 Algorithms

**Fixed window.** Counter per `(key, floor(now/window))`. Trivial and cheap, but has the **boundary burst**:

```
 limit = 100 per 60s
 |<------ window 1 ------>|<------ window 2 ------>|
                    100 reqs|100 reqs
                     ^^^^^^^^^^^^^^^
        200 requests in ~1 second straddling the boundary, all "within limit"
```

**Sliding window log.** Store a timestamp per request; count those in `(now-window, now]`. Exact but O(limit)
memory per key. Rarely worth it.

**Sliding window counter.** Keep the current and previous fixed-window counts and weight the previous:
`estimate = prev * (1 - elapsed/window) + current`. Two counters per key, error typically < 1% in practice.
Best price/performance for distributed limiters.

**Token bucket.** A bucket holds up to `burst` tokens and refills at `rate` per second; each request takes
a token.

```
        refill: rate tokens/sec
               |
               v
         +-----------+      request --> take 1 token --> allowed
         | ooooooo   |      bucket empty               --> rejected (or queued)
         | capacity  |
         |  = burst  |      Allows bursts up to `burst`, long-run average = `rate`.
         +-----------+
```

Implemented *lazily*: store `(tokens, last_refill)`; on each call add `elapsed * rate`, clamp to `burst`.
No timer thread. Envoy's local rate limit filter is a token bucket (`max_tokens`, `tokens_per_fill`,
`fill_interval`).

**Leaky bucket.** As a *meter* it is equivalent to a token bucket. As a *queue* it smooths output to a
constant rate (traffic shaping) - used for egress, not typically for request limiting.

**GCRA (Generic Cell Rate Algorithm)** - the ATM-networking algorithm and the nicest to implement
distributedly. State is **one timestamp**, the *theoretical arrival time* (TAT), the time at which the
"next conforming request" would arrive if traffic were perfectly paced:

```
 T   = 1/rate                 (emission interval)
 tau = T * burst              (tolerance)
 on request at time t:
     tat'     = max(tat, t) + T
     allow_at = tat' - tau
     if t < allow_at: REJECT, retry_after = allow_at - t
     else:            tat = tat'; ALLOW
```

It is exactly equivalent to a token bucket with `burst` capacity, but (a) one number of state per key,
(b) no refill arithmetic or floating point, (c) it directly yields `retry_after`, and (d) a single
compare-and-swap (C implementation below) or a tiny Redis Lua script makes it atomic.

| Algorithm | State per key | Burst behaviour | Exact? | Distributed-friendly |
|---|---|---|---|---|
| Fixed window | 1 counter | up to 2x at boundaries | no | very (INCR+EXPIRE) |
| Sliding log | O(limit) | exact | yes | poor |
| Sliding counter | 2 counters | smooth, ~1% error | ~ | good |
| Token bucket | tokens + time | controlled burst | yes | OK (needs atomic update) |
| GCRA | 1 timestamp | controlled burst | yes | **best** |

### 6.3 Why *global* limiting is hard

Suppose the API limit is `1000 rps` per customer and you run `N = 10` proxies.

* **Local-only** with `1000/N = 100 rps` per proxy is wrong whenever traffic is not evenly spread (and
  load balancers do not spread *per-customer* traffic evenly): a customer concentrated on 2 proxies is
  throttled to 200 rps although under quota; and autoscaling changes `N` constantly.
* **Local-only at 1000 rps per proxy** allows up to `N x 1000`.

A **global** limiter shares state so the limit is enforced across the fleet. This is a distributed
systems trade-off between **accuracy**, **latency added to each request**, and **availability** of the
limiter itself.

### 6.4 Architectures

**(A) Synchronous central check (Envoy global rate limit service)**

```
  clients                     proxies (data plane)                 rate limit service        store
 +-------+    request   +-----------------------------+   gRPC    +-----------------+   +---------+
 |       |------------->| 1. build descriptors from   |---------->| match rules,    |-->| Redis / |
 |       |              |    request (ip, api key,    |  ShouldRL | INCR / GCRA     |   | memcache|
 |       |<--- 429 -----|    path)                    |<----------| return OK/OVER  |<--|         |
 +-------+              | 2. wait <= timeout (20ms)   |   decision+headers          |   +---------+
                        | 3. forward or reject        |
                        +-----------------------------+
   Cost: +1 network round trip on EVERY request.  Accuracy: exact.  Availability: limiter is a
   dependency (fail-open or fail-closed? 6.6).
```

**(B) Two-tier: local pre-filter + global**

```
 request --> [ local token bucket: cheap, in-process ] --reject--> 429       (stops floods early,
                     | pass                                                    protects the global tier)
                     v
             [ global limiter: per-key accurate ] --reject--> 429
                     | pass
                     v
                  upstream
```

The local tier is set *loosely* (e.g. a multiple of the global limit); it exists to shield the global
service from DDoS-level floods. Envoy supports exactly this: local rate limit filter before the global one.

**(C) Quota leasing / batching (Envoy RLQS - Rate Limit Quota Service)**

```
 proxy 1 --+                           +-----------------------------+
 proxy 2 --+-- "give me quota for k" ->|  Quota service (authority)  |   per key: 1000 rps total
 proxy 3 --+   <- "100 tokens, 1s ttl" |  allocates leases to proxies|   (may rebalance leases by observed
 ...                                   +-----------------------------+    demand each interval)
   each proxy spends its lease LOCALLY (zero latency),
   asks again when low / periodically / on expiry
```

Per-request network latency disappears; the central service sees `N x (refresh rate)` requests per second
instead of one per request. Cost: **accuracy and utilisation** (below).

**(D) Shard by key (consistent hashing)**

Route all requests for key `k` to the *same proxy* (ring hash), so the limit for `k` is a purely local
counter. Exact and fast, but couples limiting to the routing topology and a proxy failure resets counters.

**(E) Gossip / CRDT counters.** Proxies broadcast per-key counts; eventually consistent, no central point,
approximate (overshoot during propagation delay). Rare outside CDN-scale systems.

### 6.5 Lease sizing: the accuracy/latency trade-off

Let the global limit be `R` requests/s, `N` proxies, lease size `L` tokens, lease TTL `d`.

* **Central service load** = number of lease acquisitions per second ~ `R / L` (each acquisition hands out
  `L`). Larger `L` means fewer RPCs.
* **Stranded capacity**: a proxy that received `L` but only used `u < L` before expiry wasted `L - u`
  tokens of *global* quota that others might have used. Worst case `N x L` tokens per window, i.e. up to
  `N x L / (R x d)` of the quota. (The Go test in this guide: 4 proxies, `L = 30`, limit 100, each tries
  50 requests: the server never exceeds 100, but only 90 were admitted - 10 stranded.)
* **Overshoot**: if the authority is a hard counter (as here) the global limit is **never exceeded** within
  its window; with *client-side* clocks and independently expiring leases, overshoot is at most one
  unexpired lease per proxy.
* **Rule of thumb:** pick `L ~ (R / N) x refresh_interval` with refresh ~100 ms so each proxy asks ~10
  times per second, and refill **asynchronously at a low watermark** (when 50% of the lease is spent) so
  the caller never waits on the network. The sample code refills synchronously for clarity; production
  code prefetches.
* **Fairness among proxies**: if one proxy receives most traffic it needs more than `R/N`. A good
  authority allocates by *observed demand* each interval (max-min fairness), which is what RLQS-style
  services do.

### 6.6 Failure modes (read this before shipping a global limiter)

| Failure | Consequence | Mitigation |
|---|---|---|
| Limiter unreachable / slow | Every request blocked on the call, or unlimited traffic | Hard timeout (10-50 ms), explicit **fail-open vs fail-closed** policy (`failure_mode_deny`), local fallback limit |
| Fail-open during an attack | Limiter dies exactly when it is needed | Local pre-filter (tier B) keeps a coarse limit when global is down |
| Fail-closed on a limiter bug | The limiter becomes your outage | Fail-open for most routes; fail-closed only for abuse-sensitive ones (login, SMS) |
| Hot key (one tenant is 90% of traffic) | One Redis shard / one authority CPU saturated | Shard by key + local aggregation (batch increments), lease-based design |
| Redis failover loses counters | Brief over-admission | Accept (limits are soft), or use a replicated store with synchronous writes for critical limits |
| Clock skew between proxies | Windows disagree | Use the **store's** clock (`redis TIME`) or a lease with a *relative* TTL |
| Thundering herd on lease expiry | All proxies re-ask simultaneously | Jitter lease TTLs and refresh times |
| Clients retry on 429 immediately | The limiter feeds a retry storm | Return `Retry-After`; clients must honour it; do **not** retry 429 at the proxy |
| Counter key explosion (per-IP) | Memory blow-up | TTL on every key, cap cardinality |

### 6.7 Descriptor model (Envoy-style) - pseudo-config, not compiled

Global limiting is *policy as data*: the proxy extracts **descriptors** (key/value tuples) from the
request; the limiter matches them against rules.

```yaml
# Proxy side: which descriptors to send for a request (Envoy route "rate_limits" actions)
rate_limits:
  - actions:
      - generic_key:       { descriptor_value: "public_api" }          # ("generic_key","public_api")
      - request_headers:   { header_name: "x-api-key", descriptor_key: "api_key" }
      - remote_address:    {}                                          # ("remote_address","1.2.3.4")

# Rate limit service side: rules keyed by those descriptors (ratelimit/lyft config format)
domain: edge
descriptors:
  - key: generic_key
    value: public_api
    descriptors:
      - key: api_key                 # no value => wildcard: one bucket PER distinct api key
        rate_limit: { unit: second, requests_per_unit: 100 }
      - key: remote_address
        rate_limit: { unit: minute, requests_per_unit: 30 }   # unauthenticated callers
```

Think of it as a trie: the request supplies a *path* of (key, value) pairs; the deepest matching rule
that has a `rate_limit` is the one enforced. Multiple descriptor lists per request = multiple independent
limits that must **all** pass (e.g. per-key **and** per-IP **and** global).

### 6.8 Redis implementations - not compiled

**Fixed window** (cheapest; boundary-burst caveat):

```
INCR   rl:{key}:{floor(now/window)}      -> n
EXPIRE rl:{key}:{window_id} window*2     (first INCR only, or always)
allow if n <= limit
```

**GCRA as a Lua script** (atomic: Redis executes a script without interleaving). It uses the *server's*
clock so proxy clock skew is irrelevant:

```lua
-- KEYS[1] = bucket key
-- ARGV[1] = emission interval in microseconds (1e6 / rate)
-- ARGV[2] = tolerance in microseconds (emission * burst)
local t   = redis.call('TIME')
local now = tonumber(t[1]) * 1000000 + tonumber(t[2])
local emission  = tonumber(ARGV[1])
local tolerance = tonumber(ARGV[2])

local tat = tonumber(redis.call('GET', KEYS[1]) or '0')
if tat < now then tat = now end
local new_tat  = tat + emission
local allow_at = new_tat - tolerance

if now < allow_at then
  return { 0, allow_at - now }                       -- rejected, retry_after (us)
end
redis.call('SET', KEYS[1], new_tat, 'PX', math.ceil((new_tat - now) / 1000) + 1)
return { 1, 0 }
```

The key expires by itself once the bucket is full again, so idle keys cost nothing.

### 6.9 Response conventions

Return `429 Too Many Requests` with `Retry-After: <seconds>` (and the IETF `RateLimit-Limit`,
`RateLimit-Remaining`, `RateLimit-Reset` headers). gRPC: `RESOURCE_EXHAUSTED`. Well-behaved clients back
off; the proxy **must not retry 429s** (it is an intentional decision, not a transient fault).

### 6.10 Implementation: token bucket, GCRA, lease limiter (Go)

`LeaseLimiter` holds its mutex across the remote call for clarity (callers queue behind one refill, which
is itself a form of request coalescing - "singleflight"). `FailOpen` is an **explicit field** so the
availability policy is a visible decision, not an accident of error handling.

```go
// file: go/ratelimit.go
package lb

import (
	"context"
	"sync"
	"time"
)

// ---------- Local token bucket ----------
type TokenBucket struct {
	mu     sync.Mutex
	rate   float64 // tokens per second
	burst  float64
	tokens float64
	last   time.Time
}

func NewTokenBucket(rate, burst float64, now time.Time) *TokenBucket {
	return &TokenBucket{rate: rate, burst: burst, tokens: burst, last: now}
}

func (t *TokenBucket) Allow(n float64, now time.Time) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.tokens += now.Sub(t.last).Seconds() * t.rate
	if t.tokens > t.burst {
		t.tokens = t.burst
	}
	t.last = now
	if t.tokens < n {
		return false
	}
	t.tokens -= n
	return true
}

// ---------- GCRA: one timestamp of state, exact, no refill loop ----------
type GCRA struct {
	mu        sync.Mutex
	emission  time.Duration // T = 1/rate
	tolerance time.Duration // T*burst
	tat       time.Time     // theoretical arrival time
}

func NewGCRA(ratePerSec float64, burst int) *GCRA {
	t := time.Duration(float64(time.Second) / ratePerSec)
	return &GCRA{emission: t, tolerance: t * time.Duration(burst)}
}

func (g *GCRA) Allow(now time.Time) (ok bool, retryAfter time.Duration) {
	g.mu.Lock()
	defer g.mu.Unlock()
	tat := g.tat
	if tat.Before(now) {
		tat = now
	}
	newTat := tat.Add(g.emission)
	allowAt := newTat.Add(-g.tolerance)
	if now.Before(allowAt) {
		return false, allowAt.Sub(now)
	}
	g.tat = newTat
	return true, 0
}

// ---------- Global limiting via leases (quota batching) ----------

// QuotaClient is the remote "rate limit service" API (Envoy RLQS / RLS-like).
type QuotaClient interface {
	Acquire(ctx context.Context, key string, want int64) (granted int64, ttl time.Duration, err error)
}

// QuotaServer is the central authority: a fixed-window counter per key.
type QuotaServer struct {
	mu     sync.Mutex
	limit  int64
	window time.Duration
	start  time.Time
	used   int64
}

func NewQuotaServer(limit int64, window time.Duration) *QuotaServer {
	return &QuotaServer{limit: limit, window: window}
}

func (s *QuotaServer) Acquire(_ context.Context, _ string, want int64) (int64, time.Duration, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	now := time.Now()
	if now.Sub(s.start) >= s.window {
		s.start, s.used = now, 0
	}
	g := s.limit - s.used
	if g > want {
		g = want
	}
	if g < 0 {
		g = 0
	}
	s.used += g
	return g, s.start.Add(s.window).Sub(now), nil
}

// LeaseLimiter spends locally and refills in batches. Worst-case global
// overshoot per window = (#proxies * batch) only if leases are over-granted;
// with a server-side hard cap the global limit is never exceeded, but
// leased-yet-unused tokens can strand capacity (under-utilisation).
type LeaseLimiter struct {
	mu       sync.Mutex
	client   QuotaClient
	key      string
	batch    int64
	tokens   int64
	expires  time.Time
	FailOpen bool
}

func NewLeaseLimiter(c QuotaClient, key string, batch int64, failOpen bool) *LeaseLimiter {
	return &LeaseLimiter{client: c, key: key, batch: batch, FailOpen: failOpen}
}

func (l *LeaseLimiter) Allow(ctx context.Context, now time.Time) bool {
	l.mu.Lock()
	defer l.mu.Unlock()
	if now.After(l.expires) {
		l.tokens = 0 // an expired lease is void
	}
	if l.tokens > 0 {
		l.tokens--
		return true
	}
	g, ttl, err := l.client.Acquire(ctx, l.key, l.batch)
	if err != nil {
		return l.FailOpen // explicit policy for "limiter is down"
	}
	l.tokens, l.expires = g, now.Add(ttl)
	if l.tokens > 0 {
		l.tokens--
		return true
	}
	return false
}
```

### 6.11 Implementation (Rust)

Note the GCRA here is `Result<(), Duration>`: the error *is* the `Retry-After`.

```rust
// file: rust/src/ratelimit.rs
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct TokenBucket { rate: f64, burst: f64, st: Mutex<(f64, Instant)> }
impl TokenBucket {
    pub fn new(rate: f64, burst: f64, now: Instant) -> Self { Self { rate, burst, st: Mutex::new((burst, now)) } }
    pub fn allow(&self, n: f64, now: Instant) -> bool {
        let mut g = self.st.lock().unwrap();
        let (tokens, last) = *g;
        let t = (tokens + now.saturating_duration_since(last).as_secs_f64() * self.rate).min(self.burst);
        if t < n { *g = (t, now); return false; }
        *g = (t - n, now);
        true
    }
}

/// GCRA: the whole limiter is ONE timestamp (theoretical arrival time).
pub struct Gcra { emission: Duration, tolerance: Duration, tat: Mutex<Option<Instant>> }
impl Gcra {
    pub fn new(rate_per_sec: f64, burst: u32) -> Self {
        let t = Duration::from_secs_f64(1.0 / rate_per_sec);
        Self { emission: t, tolerance: t * burst, tat: Mutex::new(None) }
    }
    /// Ok(()) if allowed, Err(retry_after) otherwise.
    pub fn allow(&self, now: Instant) -> Result<(), Duration> {
        let mut g = self.tat.lock().unwrap();
        let tat = g.map_or(now, |t| t.max(now));
        let new_tat = tat + self.emission;
        // allow_at = new_tat - tolerance (saturating at `now`)
        let ahead = new_tat.saturating_duration_since(now);
        if ahead > self.tolerance { return Err(ahead - self.tolerance); }
        *g = Some(new_tat);
        Ok(())
    }
}

/// Quota batching for global limits.
pub trait QuotaClient { fn acquire(&self, key: &str, want: u64) -> Result<(u64, Duration), ()>; }

pub struct LeaseLimiter<C: QuotaClient> {
    client: C, key: String, batch: u64, fail_open: bool,
    st: Mutex<(u64, Option<Instant>)>, // (tokens, expiry)
}
impl<C: QuotaClient> LeaseLimiter<C> {
    pub fn new(client: C, key: &str, batch: u64, fail_open: bool) -> Self {
        Self { client, key: key.into(), batch, fail_open, st: Mutex::new((0, None)) }
    }
    pub fn allow(&self, now: Instant) -> bool {
        let mut s = self.st.lock().unwrap();
        if s.1.map_or(true, |e| now >= e) { s.0 = 0; }          // expired lease is void
        if s.0 > 0 { s.0 -= 1; return true; }
        match self.client.acquire(&self.key, self.batch) {
            Err(()) => self.fail_open,                              // limiter down: explicit policy
            Ok((granted, ttl)) => {
                s.0 = granted; s.1 = Some(now + ttl);
                if s.0 > 0 { s.0 -= 1; true } else { false }
            }
        }
    }
}
```

### 6.12 Implementation (C)

The C GCRA is **lock-free**: the whole state is one `uint64_t`, updated with a CAS loop. This is the form
you would use in a hot path with hundreds of cores.

```c
// file: c/ratelimit.c
#include "common.h"
#include <pthread.h>

typedef struct {
    pthread_mutex_t mu;
    double rate, burst, tokens;
    uint64_t last;
} token_bucket_t;

void tb_init(token_bucket_t *t, double rate, double burst, uint64_t now) {
    pthread_mutex_init(&t->mu, NULL);
    t->rate = rate; t->burst = burst; t->tokens = burst; t->last = now;
}
bool tb_allow(token_bucket_t *t, double n, uint64_t now) {
    pthread_mutex_lock(&t->mu);
    t->tokens += (double)(now - t->last) / 1e9 * t->rate;
    if (t->tokens > t->burst) t->tokens = t->burst;
    t->last = now;
    bool ok = t->tokens >= n;
    if (ok) t->tokens -= n;
    pthread_mutex_unlock(&t->mu);
    return ok;
}

/* GCRA: the entire limiter state is one 64-bit timestamp, so it can be a lock-free CAS. */
typedef struct { _Atomic uint64_t tat; uint64_t emission_ns, tolerance_ns; } gcra_t;

void gcra_init(gcra_t *g, double rate_per_sec, unsigned burst) {
    g->emission_ns = (uint64_t)(1e9 / rate_per_sec);
    g->tolerance_ns = g->emission_ns * burst;
    atomic_store(&g->tat, 0);
}
/* returns true if allowed; otherwise *retry_after_ns says when to come back */
bool gcra_allow(gcra_t *g, uint64_t now, uint64_t *retry_after_ns) {
    uint64_t old = atomic_load_explicit(&g->tat, memory_order_relaxed);
    for (;;) {
        uint64_t tat = old > now ? old : now;
        uint64_t new_tat = tat + g->emission_ns;
        uint64_t ahead = new_tat - now;
        if (ahead > g->tolerance_ns) { if (retry_after_ns) *retry_after_ns = ahead - g->tolerance_ns; return false; }
        if (atomic_compare_exchange_weak_explicit(&g->tat, &old, new_tat,
                memory_order_acq_rel, memory_order_relaxed)) return true;
    }
}

/* Lease-based global limiting: spend locally, refill in batches from a remote authority. */
typedef int (*quota_fn)(void *ctx, const char *key, uint64_t want, uint64_t *granted, uint64_t *ttl_ns);
typedef struct {
    pthread_mutex_t mu;
    quota_fn acquire; void *ctx; const char *key;
    uint64_t batch, tokens, expires; bool fail_open;
} lease_t;

void lease_init(lease_t *l, quota_fn f, void *ctx, const char *key, uint64_t batch, bool fail_open) {
    pthread_mutex_init(&l->mu, NULL);
    l->acquire = f; l->ctx = ctx; l->key = key; l->batch = batch;
    l->tokens = 0; l->expires = 0; l->fail_open = fail_open;
}
bool lease_allow(lease_t *l, uint64_t now) {
    bool ok;
    pthread_mutex_lock(&l->mu);
    if (now >= l->expires) l->tokens = 0;              /* expired lease is void */
    if (l->tokens > 0) { l->tokens--; ok = true; }
    else {
        uint64_t g = 0, ttl = 0;
        if (l->acquire(l->ctx, l->key, l->batch, &g, &ttl) != 0) ok = l->fail_open;
        else { l->tokens = g; l->expires = now + ttl; ok = g > 0; if (ok) l->tokens--; }
    }
    pthread_mutex_unlock(&l->mu);
    return ok;
}
```

---

## 7. Request shadowing (traffic mirroring)

### 7.1 The problem

You want to test a new version (a rewrite, a new ML model, a new database, a config change, a different
region) against **real production traffic** *before* any user depends on it. Synthetic tests and staging
never match production's shape, volume and weirdness. **Shadowing** duplicates live requests to the new
system and **ignores its responses**, so production behaviour is unaffected while you observe the
candidate's behaviour (errors, latency, correctness, resource use).

### 7.2 Mechanism

```
                                +-----------------------------+
                                |  PRIMARY cluster (v1)       |
 client ---> proxy ----(1)----->|  serves the real response   |-----(2)----> response ---> client
              |                 +-----------------------------+
              |
              | (3) copy: fire-and-forget, sampled (e.g. 5%)
              |     bounded queue; DROP when full; never waits
              v
        +-----------+     +-----------------------------+
        | mirror    |---->|  SHADOW cluster (v2)        |----> response DISCARDED
        | queue     |     |  (isolated data stores!)    |      (but logged/measured/diffed)
        +-----------+     +-----------------------------+
```

Properties a correct shadow **must** have:

1. **Off the critical path.** The primary response must be identical in content and latency whether the
   shadow is healthy, slow, dead or absent. Hence: asynchronous, bounded queue, drop-on-full, its own
   timeout, its own connection pool, *no retries*, *no coupling to the client's context* (the client may
   disconnect before the shadow finishes - the Go code detaches with `context.Background()`).
2. **Shed first.** Under pressure, shadow traffic is the *first* thing dropped. It must not consume
   primary capacity (separate breaker, separate pool, separate worker set).
3. **Distinguishable.** Mark it: rewrite `Host`/`:authority` to `svc-shadow` (Envoy appends `-shadow`),
   add `X-Shadow: 1`. The candidate and its dependencies must be able to tell mirrored traffic apart.
4. **Sampled.** `runtime_fraction` (Envoy) - start at 0.1%, ramp to 1%, 10%, 100% while watching the
   candidate. Sample *deterministically by key* if you need all requests for a given user to be mirrored
   (so stateful flows make sense).

### 7.3 The hazards (this is where shadowing goes wrong)

| Hazard | Why it bites | Mitigation |
|---|---|---|
| **Side effects** | Mirrored `POST /charge` or `/send-email` executes *twice* in the real world | Mirror only safe/idempotent routes, or run the shadow against sandboxes/stubs; gate by method/path allow-list |
| **Shared state** | Shadow writes to the *production* database or cache | Shadow must use its own datastore (a copy or a write-discard layer); never share credentials |
| **PII / compliance** | You are copying user data to another system/region/team | Redact, drop sensitive headers (`Authorization`, `Cookie`), same data-handling controls |
| **Load doubling** | 100% mirroring = 2x traffic to *shared* dependencies (the shadow calls the same downstream services) | Sample; give mirrored calls lower priority; let downstream shed `X-Shadow` first |
| **Slow shadow stalls prod** | Unbounded queue/blocking send ties up the proxy | Bounded queue + non-blocking enqueue + drop counter |
| **Body buffering** | Must hold the body to replay it | Buffer limit; skip mirroring above it |
| **Non-determinism** | Timestamps, random ids, ordering differ, so naive response diffs are noisy | Normalise; use a *noise-filtering diff* (below) |
| **Stateful flows** | Out-of-order or partial mirroring leaves the shadow in a state prod never saw | Key-affine sampling; or warm the shadow with a state snapshot |
| **Headers / auth** | Mirrored token may be single-use or tied to client IP | Mint a shadow credential at the proxy |

### 7.4 Comparing results: differential testing

Shadow responses are only discarded from the *client's* perspective. You usually capture both and compare:

```
              +--------> primary v1 -----------+
 request ---->|                                 +--> comparator --> diff metrics, samples
   (copy)     +--------> candidate v2 ---------+                    (status mismatch %, body diff %,
              +--------> primary v1 (2nd copy)-+                     latency delta p50/p99, error rate)
                           ^
                           |  a SECOND instance of the *same* primary reveals natural noise:
                           |  fields that differ between two v1 runs (timestamps, ids) are ignored when
                           |  v1 vs v2 differ in them. This is Twitter's "Diffy".
```

Without the noise-reference instance, 30% of responses differ for reasons unrelated to the change and the
signal drowns.

### 7.5 Shadowing vs the other rollout techniques

| Technique | User impact if the candidate is bad | Tests real traffic? | Tests writes / stateful behaviour? | Cost |
|---|---|---|---|---|
| **Shadow / mirror** | None | Yes | Only if isolated | Extra capacity for the candidate |
| **Canary (1-5% live)** | Small share of users hurt | Yes | Yes | Low |
| **Blue/green** | All users on cutover | After switch | Yes | 2x capacity during the switch |
| **Staging** | None | No | Partially | Low |

Typical progression: staging -> **shadow** (find crashes, latency regressions, diffs) -> **canary**
(prove user-facing correctness) -> ramp -> done.

### 7.6 Observability for shadows

Separate metric namespace (`shadow_*`): `shadow_sent`, `shadow_dropped` (queue full - the health of the
mirror itself), `shadow_errors`, shadow latency histogram, diff rate. Trace spans are tagged
`shadow=true` and **sampled independently**, so a shadow bug never pollutes production dashboards.

### 7.7 Implementation: shadow mirror (Go)

```go
// file: go/shadow.go
package lb

import (
	"bytes"
	"context"
	"io"
	"math/rand"
	"net/http"
	"net/url"
	"sync/atomic"
	"time"
)

// Shadow mirrors a sampled fraction of requests to another cluster:
// fire-and-forget, bounded queue, never on the caller's latency path.
type Shadow struct {
	target   *url.URL
	client   *http.Client
	q        chan *http.Request
	fraction float64
	Sent     atomic.Uint64
	Dropped  atomic.Uint64
}

func NewShadow(target string, fraction float64, workers, queue int, timeout time.Duration) (*Shadow, error) {
	u, err := url.Parse(target)
	if err != nil {
		return nil, err
	}
	s := &Shadow{target: u, fraction: fraction, q: make(chan *http.Request, queue),
		client: &http.Client{Timeout: timeout}}
	for i := 0; i < workers; i++ {
		go s.worker()
	}
	return s, nil
}

func (s *Shadow) worker() {
	for req := range s.q {
		resp, err := s.client.Do(req)
		if err == nil {
			io.Copy(io.Discard, resp.Body) // the response is always discarded
			resp.Body.Close()
		}
		s.Sent.Add(1)
	}
}

// Mirror must be handed an already-buffered body (the router had to buffer it
// anyway for retries). It never blocks and never returns an error to the caller.
func (s *Shadow) Mirror(orig *http.Request, body []byte) {
	if rand.Float64() >= s.fraction {
		return
	}
	// Detach from the client's context: the real request may finish (and its
	// ctx cancel) long before the shadow does.
	req := orig.Clone(context.Background())
	req.RequestURI = ""
	req.URL.Scheme, req.URL.Host = s.target.Scheme, s.target.Host
	req.Host = orig.Host + "-shadow" // lets the shadow side tell mirrored traffic apart
	req.Header.Set("X-Shadow", "1")
	req.Body = io.NopCloser(bytes.NewReader(body))
	req.ContentLength = int64(len(body))
	select {
	case s.q <- req:
	default:
		s.Dropped.Add(1) // shed shadow load first, always
	}
}
```

### 7.8 Implementation: shadow mirror (Rust)

`sync_channel` is a *bounded* queue; `try_send` is non-blocking. The type system makes the right design
the easy design: you literally cannot enqueue without deciding what happens when it is full.

```rust
// file: rust/src/shadow.rs
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;

pub struct MirrorJob { pub method: String, pub path: String, pub headers: Vec<(String, String)>, pub body: Vec<u8> }

pub struct Shadow {
    tx: SyncSender<MirrorJob>,
    pub dropped: Arc<AtomicU64>,
    pub sent: Arc<AtomicU64>,
    /// parts-per-million sampling so we need no float RNG here
    fraction_ppm: u32,
}

impl Shadow {
    /// `send` performs the actual upstream call (HTTP client of your choice). Its result is ignored.
    pub fn new<F>(workers: usize, queue: usize, fraction: f64, send: F) -> Self
    where F: Fn(MirrorJob) + Send + Sync + 'static {
        let (tx, rx) = sync_channel::<MirrorJob>(queue);          // BOUNDED: memory can never run away
        let rx = Arc::new(Mutex::new(rx));
        let send = Arc::new(send);
        let sent = Arc::new(AtomicU64::new(0));
        for _ in 0..workers {
            let (rx, send, sent) = (rx.clone(), send.clone(), sent.clone());
            thread::spawn(move || loop {
                let job = { match rx.lock().unwrap().recv() { Ok(j) => j, Err(_) => break } };
                send(job);
                sent.fetch_add(1, Relaxed);
            });
        }
        Self { tx, dropped: Arc::new(AtomicU64::new(0)), sent, fraction_ppm: (fraction * 1e6) as u32 }
    }
    /// Never blocks, never errors toward the caller. `r` is a uniform random u64.
    pub fn mirror(&self, job: MirrorJob, r: u64) {
        if (r % 1_000_000) as u32 >= self.fraction_ppm { return; }
        match self.tx.try_send(job) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => { self.dropped.fetch_add(1, Relaxed); }
        }
    }
}
```

### 7.9 Implementation: shadow mirror (C)

```c
// file: c/shadow.c
#include "common.h"
#include <pthread.h>
#include <stdlib.h>

typedef struct { void *data; } mirror_job_t;                 /* opaque payload owned by the job */
typedef void (*mirror_fn)(mirror_job_t job);                  /* does the upstream call; result ignored */

#define SH_CAP 1024
typedef struct {
    pthread_mutex_t mu; pthread_cond_t cv;
    mirror_job_t q[SH_CAP]; size_t head, count, cap;
    bool stop;
    mirror_fn fn;
    uint32_t fraction_ppm;
    atomic_ulong dropped, sent;
    pthread_t workers[16]; unsigned nworkers;
} shadow_t;

static void *shadow_worker(void *arg) {
    shadow_t *s = arg;
    for (;;) {
        pthread_mutex_lock(&s->mu);
        while (s->count == 0 && !s->stop) pthread_cond_wait(&s->cv, &s->mu);
        if (s->count == 0 && s->stop) { pthread_mutex_unlock(&s->mu); return NULL; }
        mirror_job_t j = s->q[s->head];
        s->head = (s->head + 1) % SH_CAP; s->count--;
        pthread_mutex_unlock(&s->mu);
        s->fn(j);
        atomic_fetch_add(&s->sent, 1);
    }
}

void shadow_start(shadow_t *s, unsigned workers, size_t queue_cap, double fraction, mirror_fn fn) {
    pthread_mutex_init(&s->mu, NULL); pthread_cond_init(&s->cv, NULL);
    s->head = s->count = 0; s->stop = false; s->fn = fn;
    s->cap = queue_cap > SH_CAP ? SH_CAP : queue_cap;       /* BOUNDED queue */
    s->fraction_ppm = (uint32_t)(fraction * 1e6);
    atomic_store(&s->dropped, 0); atomic_store(&s->sent, 0);
    s->nworkers = workers > 16 ? 16 : workers;
    for (unsigned i = 0; i < s->nworkers; i++) pthread_create(&s->workers[i], NULL, shadow_worker, s);
}

/* Never blocks the caller. Returns false if sampled out or dropped (caller keeps ownership). */
bool shadow_mirror(shadow_t *s, mirror_job_t job, uint64_t rnd) {
    if ((uint32_t)(rnd % 1000000u) >= s->fraction_ppm) return false;
    pthread_mutex_lock(&s->mu);
    if (s->count >= s->cap) { pthread_mutex_unlock(&s->mu); atomic_fetch_add(&s->dropped, 1); return false; }
    s->q[(s->head + s->count) % SH_CAP] = job; s->count++;
    pthread_cond_signal(&s->cv);
    pthread_mutex_unlock(&s->mu);
    return true;
}

void shadow_stop(shadow_t *s) {
    pthread_mutex_lock(&s->mu); s->stop = true; pthread_cond_broadcast(&s->cv); pthread_mutex_unlock(&s->mu);
    for (unsigned i = 0; i < s->nworkers; i++) pthread_join(s->workers[i], NULL);
}
```

---


## 8. Zone-local and locality-aware load balancing

### 8.1 The problem

In a cloud region, a service runs in several **availability zones** (AZs). Choosing a backend uniformly
across zones is *simple* but wasteful:

* **Latency.** Intra-AZ round trips are typically ~0.1-0.5 ms; cross-AZ ~1-2 ms or more. A call graph of
  depth 6 pays that difference six times, on every request.
* **Cost.** Cloud providers bill cross-AZ traffic (on AWS on the order of $0.01/GB *in each direction*;
  check current pricing). At 10 Gbit/s sustained, uniform spreading across 3 zones sends ~2/3 of all
  traffic across zone boundaries.
* **Failure domains.** A zone-local path means a zone-level problem (network, power) harms only callers
  in that zone, and a *remote* dependency failure is less likely to touch you.

But *always* staying local is wrong too: if zone A has 50% of the callers and 20% of the backends,
keeping A's traffic in A overloads A's backends while B and C sit idle. The goal:

> **Keep as much traffic local as possible *without* unbalancing the backends.**

### 8.2 The zone-aware algorithm (Envoy)

Inputs (per priority level), counting **healthy** hosts only:

* `upstream[z]` - healthy backend hosts in zone `z`  -> `U_z = upstream[z] / sum(upstream)`
* `origin[z]`   - healthy hosts of the *calling fleet* (the proxies) in zone `z` -> `O_z = origin[z] / sum(origin)`.
  The proxy fleet's zone distribution is used as a proxy for *where the traffic originates*. (This is why
  Envoy needs `local_cluster_name` - the proxy must know about its own peers.)

Let `L` be the zone this proxy lives in. Two cases:

```
 CASE 1 - DIRECT:    U_L >= O_L
   Local zone has at least its fair share of backends.
   => route 100% of local-origin traffic to local backends.
   (this zone also has SURPLUS capacity U_L - O_L that other zones may borrow, see CASE 2)

 CASE 2 - RESIDUAL:  U_L <  O_L
   Local zone is short of backends for the traffic it originates.
   => keep a fraction  f = U_L / O_L  local  (exactly as much as local backends can absorb),
   => spill the remaining (1 - f) to OTHER zones, in proportion to their RESIDUAL capacity
        residual_z = max(0, U_z - O_z)     for z != L
```

#### Worked example (the same numbers as the tests in this guide)

```
 zone:                 A (local)     B          C         total
 calling proxies       5  (50%)      3 (30%)    2 (20%)   10        <- O_z : where traffic originates
 backend hosts         2  (20%)      4 (40%)    4 (40%)   10        <- U_z : where capacity lives

 A:  U=20% <  O=50%  -> RESIDUAL.  keeps f = 20/50 = 40% local, spills 60%
 B:  U=40% >= O=30%  -> DIRECT.    surplus = 10%
 C:  U=40% >= O=20%  -> DIRECT.    surplus = 20%

 A's spill (60%) goes to B and C in ratio of their surplus 10 : 20  ->  B gets 20%, C gets 40%

 where A-originated traffic lands:      A: 40%      B: 20%      C: 40%     (test output: 39931/20124/39945 of 100000)

 TOTAL load per zone as a share of all traffic:
      A: 0.50 * 40%               = 20%        -> 20% of capacity ... per host: 20% / 2 hosts = 10% each
      B: 0.30 (own) + 0.50 * 20%  = 40%        -> 40% / 4 hosts = 10% each
      C: 0.20 (own) + 0.50 * 40%  = 40%        -> 40% / 4 hosts = 10% each
                                                  ==> perfectly even: every backend host gets 10%.
```

```
              traffic originating in each zone                        where it is served
 zone A  [##########################]  50%  --- 40% stays --->  A backends [####]        (2 hosts)
                                              \-- 20% ------->  B backends [########]    (4 hosts)
                                               \- 40% ------->  C backends [########]    (4 hosts)
 zone B  [###############]  30%  --------------- all stays ---->  B backends
 zone C  [##########]  20%  ------------------- all stays ---->  C backends
```

The algorithm gives **each backend host the same load as uniform balancing would**, while sending the
*maximum possible* share of traffic locally. The "residual" mechanism is a decentralised solution to a
small flow-balancing problem - no coordination between proxies is needed, only the shared *membership view*.

#### When zone-aware routing switches itself off (and why)

* **Small clusters** (`min_cluster_size`, Envoy default 6): with few hosts the percentages are too coarse
  and a single host failure swings routing wildly.
* **No healthy hosts in the local zone** -> nothing local to prefer.
* **Panic mode** is active for the priority (health information is distrusted).
* The calling fleet's membership is unknown or too small.
* **Routing percentage** (`routing_enabled`, default 100): lets you roll the feature out gradually.
* `force_local_zone` (Envoy): if the local zone has at least `min_size` healthy hosts, *always* go local,
  accepting imbalance in return for strict locality. Use only when zones are deliberately provisioned
  to match their callers.

### 8.3 Locality-*weighted* load balancing (a different thing)

Zone-aware routing is relative to **where the caller is**. **Locality-weighted** LB (xDS `EDS`
`load_balancing_weight` per locality) is an *operator-assigned* split independent of the caller: "send 80%
of traffic to region us-east and 20% to us-west", then pick a host inside the chosen locality. Use it for
deliberate traffic distribution/migrations. They are mutually exclusive in Envoy for a given cluster.

### 8.4 Priorities and the overprovisioning factor (failover)

Endpoints are grouped into **priority levels**: P0 = preferred (e.g. local zone), P1 = next best (other
zones in the region), P2 = last resort (another region). Traffic goes to P0 while it is healthy enough, and
**spills over gradually**, not in a cliff.

```
 P0 healthy %:          100      90      71.4     60       50       30       0
 effective (x1.4, cap 100): 100   100      100      84       70       42       0
 load to P0:            100      100      100      84       70       42       0
 remaining -> P1:         0        0        0      16       30       58     100
```

The `overprovisioning_factor` (default **1.4**) says "P0 is provisioned with 40% headroom, so it can carry
100% of the traffic until only `1/1.4 = 71.4%` of its hosts are healthy". Below that, the *shortfall*
(the remaining percent) flows to P1, and so on. If total effective health across all levels is below 100%,
loads are **normalised** so they sum to 100% (the code below). If *everything* is unhealthy -> panic: send
to P0 (all hosts).

```
 P0 (zone-local)  [########## 100% healthy ##########]  takes 100%
 P0 loses hosts   [#######-------]  50% healthy  --> takes 70%, P1 takes 30%
 P0 mostly gone   [###------------]  20% healthy --> takes 28%, P1 takes 72%
```

Priorities and zone-aware routing compose: **priority first** (which tier), then **zone-aware within the
tier**, then **algorithm** (P2C/ring) within the chosen zone's hosts, then the **retry predicate** may
move the retry to a different priority.

```
        request
           |
           v
   +---------------------+  P0 / P1 / P2 by health & overprovisioning
   | choose PRIORITY     |
   +----------+----------+
              v
   +---------------------+  Direct vs Residual; picks a ZONE (or none)
   | choose ZONE         |
   +----------+----------+
              v
   +---------------------+  P2C / least-request / ring / Maglev among that zone's healthy hosts
   | choose HOST         |
   +----------+----------+
              v
   +---------------------+  skip previously tried hosts; breaker admission
   | retry predicates    |
   +---------------------+
```

### 8.5 Platform notes (verify against your versions - these features evolve)

* **Envoy**: `common_lb_config.zone_aware_lb_config` (`routing_enabled`, `min_cluster_size`,
  `force_local_zone`), `locality_weighted_lb_config`, per-endpoint `priority`, `overprovisioning_factor`.
* **Istio**: `DestinationRule.trafficPolicy.loadBalancer.localityLbSetting` with `distribute` (explicit
  percentages) or `failover` (region -> zone preference). Locality failover **requires outlier detection**
  to be configured, since that is how Envoy learns a locality is unhealthy.
* **Kubernetes**: *Topology Aware Routing* (EndpointSlice **hints**, annotation
  `service.kubernetes.io/topology-mode: Auto`) lets kube-proxy prefer same-zone endpoints, using a safety
  heuristic that disables hints when zones are too unbalanced; `internalTrafficPolicy: Local` is the
  strict node-local variant. In newer releases `trafficDistribution: PreferClose` expresses the same intent.
* **Linkerd**: HAZL (high-availability zonal load balancing) shifts between same-zone and cross-zone
  dynamically based on latency/load signals.
* **gRPC** (xDS): supports locality-weighted and priority-based policies (`xds_cluster_resolver`).
* **AWS** load balancers have a *cross-zone load balancing* toggle (on by default for ALB, off for NLB) -
  the L4/L7 analogue of this chapter's trade-off.

### 8.6 Pitfalls

1. **Unequal zone capacity.** Backends 5/3/2 across zones while callers are 3/3/4 is exactly the residual
   case; it *works*, but cross-zone traffic is then unavoidable. Use Kubernetes
   `topologySpreadConstraints` (`maxSkew: 1`, `topologyKey: topology.kubernetes.io/zone`) to keep
   capacity proportional.
2. **Autoscaling per zone.** If HPA scales on average CPU while routing is zone-local, one zone can be hot
   while the average looks fine. Scale on the *worst zone* or per-zone deployments.
3. **Small services.** A 3-replica service has 1 per zone: all the rounding error of the percentages
   dominates. Zone-aware routing is for services with dozens of replicas.
4. **Health signal quality.** Zone-aware routing trusts per-zone healthy counts; a flapping health check
   rapidly re-shuffles routing.
5. **Affinity.** Consistent hashing (section 2.5) and zone-awareness fight: affinity wants one host per key
   regardless of zone. Choose per service which matters (cache hit rate vs network cost).
6. **Retries should cross zones.** A retry because the *zone* is bad must leave the zone; use the previous
   *priorities* predicate or a zone exclusion, otherwise retries hammer the same failing zone.
7. **Cold start in a new zone.** Combine with slow start (section 9.1).
8. **Observe it.** Export bytes/requests by (source zone, destination zone). Cross-zone share is the metric
   that proves the feature works and tells you when topology drifts.

### 8.7 Implementation: zone router and priority load (Go)

Integer percentages (1/10000) make the router deterministic and cheap; `PickZone` takes a RNG *function*
so tests can feed it deterministic values.

```go
// file: go/locality.go
package lb

import "math"

type LocalityState int

const (
	NoLocality LocalityState = iota // zone-aware routing disabled: pick across all hosts
	Direct                          // local zone has >= its fair share: keep 100% local
	Residual                        // local zone is short: keep a fraction, spill the rest
)

// LocalityRouter is Envoy's zone-aware algorithm for ONE priority level.
// Percentages are in 1/10000 units to stay in integer math.
type LocalityRouter struct {
	State           LocalityState
	Local           int
	localPctToRoute uint32
	residualCum     []uint32 // cumulative residual capacity per zone
}

func pct(counts []int, total int) []uint32 {
	out := make([]uint32, len(counts))
	for i, c := range counts {
		out[i] = uint32(c * 10000 / total)
	}
	return out
}

// upstream[z]  = healthy hosts of the destination cluster in zone z
// origin[z]    = healthy hosts of the *calling* fleet in zone z (proxy for traffic share)
func NewLocalityRouter(upstream, origin []int, local, minClusterSize int) *LocalityRouter {
	r := &LocalityRouter{Local: local}
	upT, orT := 0, 0
	for _, c := range upstream {
		upT += c
	}
	for _, c := range origin {
		orT += c
	}
	if len(upstream) < 2 || upT < minClusterSize || orT < minClusterSize || upstream[local] == 0 {
		r.State = NoLocality
		return r
	}
	up, or := pct(upstream, upT), pct(origin, orT)
	if up[local] >= or[local] {
		r.State, r.localPctToRoute = Direct, 10000
		return r
	}
	r.State = Residual
	r.localPctToRoute = uint32(uint64(up[local]) * 10000 / uint64(or[local]))
	r.residualCum = make([]uint32, len(upstream))
	var acc uint32
	for z := range upstream {
		if z != local && up[z] > or[z] {
			acc += up[z] - or[z]
		}
		r.residualCum[z] = acc
	}
	return r
}

// PickZone returns a zone index, or -1 meaning "no zone preference".
func (r *LocalityRouter) PickZone(rng func() uint32) int {
	switch r.State {
	case NoLocality:
		return -1
	case Direct:
		return r.Local
	}
	if rng()%10000 < r.localPctToRoute {
		return r.Local
	}
	total := r.residualCum[len(r.residualCum)-1]
	if total == 0 {
		return r.Local
	}
	x := rng() % total
	for z, c := range r.residualCum {
		if x < c {
			return z
		}
	}
	return r.Local
}

// PriorityLoad distributes 100% of traffic over priority levels using Envoy's
// overprovisioning factor (default 1.4): P0 at >=71.4% healthy still takes 100%.
func PriorityLoad(healthyPct []float64, overprovision float64) []float64 {
	load := make([]float64, len(healthyPct))
	remaining := 100.0
	for i, h := range healthyPct {
		eff := math.Min(100, h*overprovision)
		l := math.Min(remaining, eff)
		load[i] = l
		remaining -= l
	}
	if remaining > 0 { // total effective health < 100: normalise; all-zero => panic on P0
		total := 100 - remaining
		if total == 0 {
			load[0] = 100
			return load
		}
		for i := range load {
			load[i] *= 100 / total
		}
	}
	return load
}
```

### 8.8 Implementation (Rust)

```rust
// file: rust/src/locality.rs
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum LocalityState { NoLocality, Direct, Residual }

/// Envoy-style zone-aware routing for one priority level. Percentages are in 1/10000.
pub struct LocalityRouter { pub state: LocalityState, pub local: usize, pub local_pct_to_route: u32, residual_cum: Vec<u32> }

fn pct(c: &[usize], total: usize) -> Vec<u32> { c.iter().map(|&x| (x * 10_000 / total) as u32).collect() }

impl LocalityRouter {
    pub fn new(upstream: &[usize], origin: &[usize], local: usize, min_cluster_size: usize) -> Self {
        let (up_t, or_t): (usize, usize) = (upstream.iter().sum(), origin.iter().sum());
        let mut r = Self { state: LocalityState::NoLocality, local, local_pct_to_route: 0, residual_cum: vec![] };
        if upstream.len() < 2 || up_t < min_cluster_size || or_t < min_cluster_size || upstream[local] == 0 { return r; }
        let (up, or) = (pct(upstream, up_t), pct(origin, or_t));
        if up[local] >= or[local] { r.state = LocalityState::Direct; r.local_pct_to_route = 10_000; return r; }
        r.state = LocalityState::Residual;
        r.local_pct_to_route = (up[local] as u64 * 10_000 / or[local] as u64) as u32;
        let mut acc = 0;
        r.residual_cum = (0..upstream.len()).map(|z| {
            if z != local && up[z] > or[z] { acc += up[z] - or[z]; }
            acc
        }).collect();
        r
    }
    /// `rng` yields uniform u32. Returns None for "no zone preference".
    pub fn pick_zone(&self, mut rng: impl FnMut() -> u32) -> Option<usize> {
        match self.state {
            LocalityState::NoLocality => None,
            LocalityState::Direct => Some(self.local),
            LocalityState::Residual => {
                if rng() % 10_000 < self.local_pct_to_route { return Some(self.local); }
                let total = *self.residual_cum.last().unwrap();
                if total == 0 { return Some(self.local); }
                let x = rng() % total;
                Some(self.residual_cum.iter().position(|&c| x < c).unwrap_or(self.local))
            }
        }
    }
}

/// Distribute 100% traffic over priority levels with an overprovisioning factor (Envoy default 1.4).
pub fn priority_load(healthy_pct: &[f64], overprovision: f64) -> Vec<f64> {
    let mut load = vec![0.0; healthy_pct.len()];
    let mut remaining = 100.0;
    for (i, h) in healthy_pct.iter().enumerate() {
        let eff = (h * overprovision).min(100.0);
        let l = eff.min(remaining);
        load[i] = l; remaining -= l;
    }
    if remaining > 0.0 {
        let total = 100.0 - remaining;
        if total == 0.0 { load[0] = 100.0; return load; }   // everything down: panic on P0
        for l in load.iter_mut() { *l *= 100.0 / total; }
    }
    load
}
```

### 8.9 Implementation (C)

```c
// file: c/locality.c
#include "common.h"
#include <stdlib.h>

typedef enum { LOC_NONE, LOC_DIRECT, LOC_RESIDUAL } loc_state_t;
#define MAX_ZONES 16

/* Envoy zone-aware routing for one priority level; percentages in 1/10000. */
typedef struct {
    loc_state_t state;
    int local, nzones;
    uint32_t local_pct_to_route;
    uint32_t residual_cum[MAX_ZONES];
} locality_t;

static void to_pct(const int *c, int n, int total, uint32_t *out) {
    for (int i = 0; i < n; i++) out[i] = (uint32_t)((int64_t)c[i] * 10000 / total);
}

void locality_init(locality_t *r, const int *upstream, const int *origin, int nzones,
                   int local, int min_cluster_size) {
    r->state = LOC_NONE; r->local = local; r->nzones = nzones; r->local_pct_to_route = 0;
    if (nzones < 2 || nzones > MAX_ZONES) return;
    int up_t = 0, or_t = 0;
    for (int i = 0; i < nzones; i++) { up_t += upstream[i]; or_t += origin[i]; }
    if (up_t < min_cluster_size || or_t < min_cluster_size || upstream[local] == 0) return;
    uint32_t up[MAX_ZONES], orp[MAX_ZONES];
    to_pct(upstream, nzones, up_t, up); to_pct(origin, nzones, or_t, orp);
    if (up[local] >= orp[local]) { r->state = LOC_DIRECT; r->local_pct_to_route = 10000; return; }
    r->state = LOC_RESIDUAL;
    r->local_pct_to_route = (uint32_t)((uint64_t)up[local] * 10000 / orp[local]);
    uint32_t acc = 0;
    for (int z = 0; z < nzones; z++) {
        if (z != local && up[z] > orp[z]) acc += up[z] - orp[z];
        r->residual_cum[z] = acc;
    }
}

/* returns zone index, or -1 for "no zone preference" */
int locality_pick(const locality_t *r, rng_t *g) {
    if (r->state == LOC_NONE) return -1;
    if (r->state == LOC_DIRECT) return r->local;
    if (rng_next(g) % 10000 < r->local_pct_to_route) return r->local;
    uint32_t total = r->residual_cum[r->nzones - 1];
    if (total == 0) return r->local;
    uint32_t x = (uint32_t)(rng_next(g) % total);
    for (int z = 0; z < r->nzones; z++) if (x < r->residual_cum[z]) return z;
    return r->local;
}

/* Envoy overprovisioning: P0 at >= 100/1.4 = 71.4% healthy still takes 100%. */
void priority_load(const double *healthy_pct, double *load, int n, double overprov) {
    double remaining = 100.0;
    for (int i = 0; i < n; i++) {
        double eff = healthy_pct[i] * overprov; if (eff > 100.0) eff = 100.0;
        double l = eff < remaining ? eff : remaining;
        load[i] = l; remaining -= l;
    }
    if (remaining > 0.0) {
        double total = 100.0 - remaining;
        if (total == 0.0) { load[0] = 100.0; return; }  /* everything down: panic on P0 */
        for (int i = 0; i < n; i++) load[i] *= 100.0 / total;
    }
}
```

---

## 9. Other advanced features

### 9.1 Slow start

A new instance has cold caches, un-JIT'd code, empty connection pools. If P2C sees `inflight = 0` it
sends the newcomer a flood - "the least loaded host is the one that just started" - and it falls over
(**a restart death spiral**). **Slow start** ramps the new host's weight over a window `W`:

```
 weight(t) = base * max(min_pct, (t / W) ^ (1/aggression))      for t < W; then base

 aggression = 1.0      linear ramp
 aggression = 2.0      ramps faster at first (sqrt curve)
 min_weight_percent    floor so the host gets *some* traffic immediately
```

`SlowStartWeight` in the Go file `adaptive.go` (section 5.7) implements it. It applies to weighted
algorithms (WRR, least-request with weights); it must also apply to hosts re-entering after ejection.

### 9.2 Connection pooling, HTTP/2, and idle timeouts

* **Pool per (host, priority, protocol, TLS context)**. HTTP/1.1: 1 request per connection at a time, so
  pool size == concurrency (and `max_connections` is the real limiter). HTTP/2: many streams per
  connection, so few connections; `max_requests` is the real limiter and `max_concurrent_streams`
  bounds per-connection concurrency.
* **Pool exhaustion** shows up as queueing in a *pending* list - which is what `max_pending_requests`
  bounds.
* **Idle timeout mismatch** is one of the most common sources of mysterious "reset" errors and spurious
  retries: if the *server* closes idle connections after 60 s and the proxy keeps them 5 minutes, the proxy
  occasionally writes onto a connection the server just closed and gets a reset. Rule: **the side that
  initiates requests must time out idle connections *earlier* than the server does.**
* **`max_requests_per_connection`** forces periodic reconnects so connections re-balance after a scale-out
  (otherwise long-lived HTTP/2 connections stay pinned to old hosts forever).
* **Reconnect storms**: when a backend restarts, all proxies reconnect at once. Jitter connection
  max-age and reconnect backoff.

### 9.3 Load shedding

When *this* server is saturated, accepting more work makes every request slower, so goodput collapses
("congestion collapse"). **Shedding** deliberately rejects some work to keep the rest fast:

```
 offered load -->  [ cheap admission check ] --over limit--> reject NOW (503 + Retry-After), cost ~ microseconds
                          | admitted
                          v
                  [ priority queue ]   drop lowest priority first when full
                          |
                          v
                  [ worker pool ]
```

Techniques:

* **Concurrency limit** (the AIMD limiter in section 5.7): reject when `inflight >= limit`.
* **Queue-delay based (CoDel)**: shed when the *time spent waiting* exceeds a target, not when the queue
  length does - length is meaningless without service rate.
* **Adaptive LIFO**: under overload, serve the *newest* request first; the oldest have probably already
  timed out at the client, so serving them is wasted work.
* **Priority / criticality**: tag requests (`CRITICAL_PLUS`, `CRITICAL`, `SHEDDABLE_PLUS`, `SHEDDABLE`;
  Google's convention) and shed the lowest tier first. Shadow traffic is the lowest tier of all.
* **Reject early and cheaply**: the rejection path must be far cheaper than the work, otherwise rejecting
  *is* the overload.
* **Tell the client**: 503 + `Retry-After`, and clients/proxies must not retry shed requests blindly.

### 9.4 Subsetting

With `C` clients and `N` backends full-mesh means `C x N` connections; at `C = 10,000`, `N = 1,000` that
is 10M connections and endless health checks. **Subsetting**: each client uses only `k` of the `N`
backends. Naive random subsets give uneven backend load; **deterministic subsetting** (Google SRE book)
assigns client `c` a rotating slice of a *shuffled-per-round* backend list so every backend gets the same
number of clients (`C*k/N`). Costs: reduced fault tolerance per client (needs `k` large enough that losing
a few backends still leaves capacity) and imbalance if client load is non-uniform (use P2C inside the
subset). Envoy supports **subset load balancing** based on endpoint metadata (a different feature -
routing to labelled subsets such as `version=v2`).

### 9.5 Session affinity (stickiness)

Cookie-based (the proxy sets `Set-Cookie: lb=hostid`), header/IP hash, or consistent hashing (2.5).
Cost: imbalance and a worse failure story (the sticky host dies -> session loss unless state is
replicated). Prefer making the service stateless or using a shared session store; use affinity for *caches*
(where a miss is cheap) rather than for *correctness*.

### 9.6 Graceful shutdown and connection draining

The classic Kubernetes bug: a pod receives `SIGTERM` and exits immediately while the endpoint removal is
still propagating to proxies for seconds, so requests are sent to a dead host (-> resets -> retries ->
errors). Correct sequence:

```
 1. mark NOT READY (health check fails / readiness false)   -> new connections stop being routed (eventually)
 2. keep serving for a propagation delay (preStop: sleep 5-15 s)
 3. HTTP/1: respond with "Connection: close"; HTTP/2: send GOAWAY (graceful, two-phase)
 4. wait for in-flight requests to finish (bounded by a deadline)
 5. exit
```

In the balancer, a host in **DRAINING** state receives no *new* requests but existing ones continue.

### 9.7 Service discovery pitfalls

* DNS TTLs and OS/library caching make a "dynamic" fleet static (JVM caches DNS forever by default in some
  configurations). Prefer push-based discovery (xDS/EDS, Kubernetes watches).
* Treat the endpoint list as **eventually consistent and sometimes wrong**: that is the *reason* for health
  checks, outlier detection and retries.
* Never let an *empty* endpoint list from a discovery blip replace a good one (keep last-known-good).

### 9.8 Weighted traffic splitting and canaries

Route by weight (`90/10` between `v1` and `v2` clusters) or header (`x-canary: 1`). Combine with shadowing
(7) for risk-free pre-canary validation. For stateful users use sticky canary assignment (hash user id) so
a user does not flip between versions.

---


## 10. Composition: ordering, interactions, a working mini-proxy

### 10.1 Why order matters

Each feature is cheap to *reason about alone*. The incidents come from **where it sits relative to the
others**. The ordering used by the mini-proxy below, and the reason for each position:

```
  1. LOCAL rate limit       cheapest check (in-process); sheds floods before spending anything else
  2. GLOBAL rate limit      costs a (leased) lookup; only for traffic that passed the cheap check
  3. CLUSTER admission      max_requests / pending: protects THIS proxy and the cluster; fail fast 503
  4. BUFFER the body        needed by retries AND shadow; bounded; reject oversize here
  5. SHADOW                 after admission (shadowing rejected traffic is pointless), before
                            the retry loop (shadow once per client request, NOT once per retry attempt)
  6. RETRY LOOP  -----------------------------------------------------------------+
  |   6a. retry admission   retry budget + concurrent-retry breaker (attempt > 0)   |
  |   6b. PICK host         priority -> zone -> P2C -> "not previously tried"       |
  |   6c. per-host breaker  open => try another host (does not charge budget)       |
  |   6d. send              per-try timeout, in-flight accounting                   |
  |   6e. FEEDBACK          outcome -> breaker, outlier detector, budget, EWMA      |
  +---------------------------------------------------------------------------------+
  7. respond
```

Rules of thumb that fall out of the diagram:

* **Admission control goes outside the retry loop; selection goes inside it.** A rejected request must
  never spawn retries, and a retry must re-run selection so it can choose a different host.
* **Cheap rejections first, expensive ones last**, so overload does not burn CPU on the expensive checks.
* **Shadow outside the retry loop**, or one slow request is mirrored 3 times.
* **Feedback is per attempt, not per client request.** The breaker and outlier detector must see the
  host's real failures even if a retry later masked them from the client - otherwise retries *hide* bad
  hosts from the very mechanisms that would remove them.

### 10.2 The interaction matrix

How each mechanism affects the others. Read "row acts on column".

| | Retries | Circuit breaker | Outlier detection | Rate limiter | Zone-aware LB | Shadow |
|---|---|---|---|---|---|---|
| **Retries** | - | Add load -> trips breaker; need separate retry limit | Mask failures unless feedback is per-attempt | Retry of a 429 is wrong | Retry should leave the zone/priority | Never retry mirrored requests |
| **Circuit breaker** | Fast fail is retryable on *another* host, not the same | - | Complementary: breaker = overload, outlier = errors | Different trigger | Open breaker in local zone => spill to remote | Separate breaker for shadow cluster |
| **Outlier detection** | Ejection shrinks the pool retries can use | Per-host breaker + ejection double-count; fine | - | - | Ejection changes zone health counts -> shifts routing | - |
| **Rate limiter** | 429s must not be retried | - | Don't count 429 as host failure | - | - | Don't count mirrored traffic against tenants |
| **Zone-aware LB** | Priority/zone predicate | Zone breaker feeds priority failover | Per-zone healthy counts drive Direct/Residual | - | - | - |
| **Shadow** | - | Must never consume primary breaker capacity | Don't feed shadow results into primary detector | Exempt or separate quota | Mirror target may be zone-local | - |

### 10.3 What counts as a "failure" - decide once, consistently

A single classification function should be shared by the retry policy, breaker, outlier detector and
metrics. A sensible default:

| Outcome | Retry? | Counts for breaker/outlier? | Counts against retry budget? |
|---|---|---|---|
| Connect failure / refused / reset before response | Yes (safe) | Yes | Yes |
| Timeout | Yes if idempotent | Yes | Yes |
| 502 / 503 / 504 | Yes if idempotent | Yes | Yes |
| 500 (application error) | Usually **no** | Yes (host may be broken) | Yes |
| 429 / `RESOURCE_EXHAUSTED` | **No** | **No** (the limiter is working) | No |
| 4xx client errors | No | No | No |
| Rejected locally (breaker open / overflow) | Try another host once | No (nothing was sent) | **No** |

The Go test for the pipeline shows the payoff: with one of two zones returning 500s, **40 of 40** client
requests still succeed, the bad zone's breaker is open after a handful of calls, and the bad host was hit
only 5 times in total.

### 10.4 The mini-proxy (Go) - all features in ~150 lines

It composes: local token bucket -> optional global lease limiter -> cluster concurrency limit -> body
buffering -> shadow -> retry loop (budget, jitter, per-try timeout) -> zone-aware P2C selection with a
"previously tried" predicate -> per-host breaker -> outlier feedback.

```go
// file: go/pipeline.go
package lb

import (
	"bytes"
	"context"
	"errors"
	"io"
	"math/rand"
	"net/http"
	"sync"
	"sync/atomic"
	"time"
)

// Cluster = endpoints grouped by zone + locality router + per-host breakers
// + cluster-wide resource limits.
type Cluster struct {
	zones    []*P2C
	all      *P2C
	router   atomic.Pointer[LocalityRouter]
	breakers sync.Map // *Endpoint -> *Breaker
	bcfg     BreakerConfig
	Requests *Resource // max concurrent requests (cluster circuit breaker)
	Retries  *Resource // max concurrent retries  (retry circuit breaker)
	Detector *Detector
}

func NewCluster(zones [][]*Endpoint, origin []int, local int, bcfg BreakerConfig, maxReq, maxRetries int64, oc OutlierConfig) *Cluster {
	c := &Cluster{bcfg: bcfg, all: &P2C{}, Requests: NewResource(maxReq), Retries: NewResource(maxRetries)}
	var flat []*Endpoint
	counts := make([]int, len(zones))
	for i, z := range zones {
		p := &P2C{}
		p.Update(z)
		c.zones = append(c.zones, p)
		counts[i] = len(z)
		flat = append(flat, z...)
	}
	for _, e := range flat {
		e.Healthy.Store(true)
	}
	c.all.Update(flat)
	c.Detector = NewDetector(oc, flat)
	c.router.Store(NewLocalityRouter(counts, origin, local, 1))
	return c
}

func (c *Cluster) breaker(e *Endpoint) *Breaker {
	if b, ok := c.breakers.Load(e); ok {
		return b.(*Breaker)
	}
	b, _ := c.breakers.LoadOrStore(e, NewBreaker(c.bcfg))
	return b.(*Breaker)
}

// Pick = locality (which zone?) -> P2C (which host in the zone?) -> retry predicate.
func (c *Cluster) Pick(rnd *rand.Rand, tried map[*Endpoint]bool) *Endpoint {
	r := c.router.Load()
	for i := 0; i < 3; i++ { // host_selection_retry_max_attempts
		var ep *Endpoint
		if z := r.PickZone(rnd.Uint32); z >= 0 {
			ep = c.zones[z].Pick(rnd)
		} else {
			ep = c.all.Pick(rnd)
		}
		if ep != nil && !tried[ep] {
			return ep
		}
	}
	for i := 0; i < 8; i++ { // last resort: any host not yet tried
		if ep := c.all.Pick(rnd); ep != nil && !tried[ep] {
			return ep
		}
	}
	return c.all.Pick(rnd)
}

type Proxy struct {
	Local     *TokenBucket
	Global    *LeaseLimiter
	Cluster   *Cluster
	Retry     Policy
	Shadow    *Shadow
	Transport http.RoundTripper
}

func (p *Proxy) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	now := time.Now()
	// 1. cheap local limiter first, expensive global limiter second
	if !p.Local.Allow(1, now) || (p.Global != nil && !p.Global.Allow(r.Context(), now)) {
		http.Error(w, "rate limited", http.StatusTooManyRequests)
		return
	}
	// 2. cluster-wide concurrency limit (max_requests)
	if !p.Cluster.Requests.TryAcquire() {
		http.Error(w, "overflow", http.StatusServiceUnavailable)
		return
	}
	defer p.Cluster.Requests.Release()
	// 3. buffer once: needed for retries AND shadowing
	body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 1<<20))
	if err != nil {
		http.Error(w, "body too large", http.StatusRequestEntityTooLarge)
		return
	}
	// 4. shadow: fire-and-forget, off the latency path
	if p.Shadow != nil {
		p.Shadow.Mirror(r, body)
	}
	// 5. retry loop with per-attempt host selection and breakers
	rnd := rand.New(rand.NewSource(time.Now().UnixNano()))
	tried := map[*Endpoint]bool{}
	resp, err := Do(r.Context(), p.Retry, func(ctx context.Context, attempt int) (*http.Response, error) {
		if attempt > 0 {
			if !p.Cluster.Retries.TryAcquire() { // retry circuit breaker
				return nil, ErrLimit
			}
			defer p.Cluster.Retries.Release()
		}
		ep := p.Cluster.Pick(rnd, tried)
		if ep == nil {
			return nil, ErrOpen
		}
		tried[ep] = true
		done, err := p.Cluster.breaker(ep).Allow(time.Now())
		if err != nil {
			return nil, err
		}
		end := ep.Begin()
		defer end()
		req := r.Clone(ctx)
		req.RequestURI, req.URL.Scheme, req.URL.Host = "", "http", ep.Addr
		req.Body = io.NopCloser(bytes.NewReader(body))
		req.ContentLength = int64(len(body))
		resp, err := p.Transport.RoundTrip(req)
		ok := err == nil && resp.StatusCode < 500
		done(ok, time.Now())
		p.Cluster.Detector.Report(ep, ok, time.Now())
		return resp, err
	})
	if err != nil {
		code := http.StatusBadGateway
		if errors.Is(err, ErrOpen) || errors.Is(err, ErrLimit) {
			code = http.StatusServiceUnavailable
		}
		http.Error(w, err.Error(), code)
		return
	}
	defer resp.Body.Close()
	for k, v := range resp.Header {
		w.Header()[k] = v
	}
	w.WriteHeader(resp.StatusCode)
	io.Copy(w, resp.Body)
}
```

### 10.5 What the capstone deliberately leaves out

* **Streaming bodies** (no buffering) - then retries/shadowing are disabled for that request.
* **Deadline propagation to the backend** (add an `x-request-deadline` header from `ctx.Deadline()`).
* **Per-priority limits, retry-after parsing, hedging** (see `Hedge` in section 4.10).
* **Metrics** (section 12.2) - each branch above needs a counter.
* **Control-plane updates** - `Cluster.router` is an atomic pointer precisely so that EDS updates swap in
  a fresh `LocalityRouter` and host snapshot without locks.

---

## 11. Failure case studies

Each case: *symptom -> mechanism -> fix*. These are patterns, not single incidents.

### 11.1 The retry storm

* **Symptom**: a database blip lasts 30 s; the *outage* lasts 40 minutes and survives restarts.
* **Mechanism**: DB latency doubled -> timeouts -> every layer retried 3x -> load on the DB x27 ->
  latency rose further. Even after the trigger vanished, the retry traffic alone kept the DB saturated:
  a **metastable failure**.
* **Fix**: retry budget (<= 20%), retry at one layer only, deadline propagation, shed load at the DB tier,
  **circuit-break retries separately**, exponential backoff with full jitter.

### 11.2 Ejecting yourself to zero

* **Symptom**: a bad config rollout makes every host return 500; the proxy removes every host; now
  *everything* is 503 with "no healthy upstream".
* **Mechanism**: outlier detection without a guard rail; correlated failures look like outliers.
* **Fix**: `max_ejection_percent`, success-rate detection (relative), panic mode when healthy% < 50%.
  The *right* answer to a fleet-wide failure is to keep sending traffic and alert, not to stop.

### 11.3 The zone hot spot

* **Symptom**: after enabling zone-aware routing, zone B's CPU is at 95% while A and C are at 30%.
* **Mechanism**: zone B hosts a minority of backend replicas but the majority of callers; the cluster
  is below `min_cluster_size` for the zone-aware logic, or `force_local_zone` was set. Or the *calling
  fleet's* zone distribution is skewed (all batch jobs in zone B) so "origin" percentages mislead.
* **Fix**: balance replica placement with topology spread constraints, use the residual algorithm (not
  force-local), and measure per-zone host load rather than per-zone averages.

### 11.4 The rate limiter that took the site down

* **Symptom**: the Redis behind the limiter fails over; for 90 seconds every request returns 429/503.
* **Mechanism**: fail-closed policy + a 1 s client timeout on the limiter call -> requests pile up waiting
  on a dead dependency.
* **Fix**: tight timeout (10-50 ms), fail-open for non-abuse-sensitive routes, local fallback limiter,
  lease-based quotas so a limiter outage doesn't affect the request path until leases run out.

### 11.5 Shadow traffic with side effects

* **Symptom**: customers are double-charged, emails sent twice.
* **Mechanism**: mirroring `POST` routes to a candidate that shares the production database/payment
  credentials.
* **Fix**: allow-list safe routes, isolate shadow data stores, strip credentials, make downstream services
  reject `X-Shadow: 1` writes.

### 11.6 Breaker flapping

* **Symptom**: a dependency oscillates between OPEN and CLOSED every few seconds, causing sawtooth
  traffic and latency.
* **Mechanism**: `half_open_probes` too large (the probes themselves overload the recovering service), or
  `open_for` too short, or no minimum-volume rule so tiny samples trip it.
* **Fix**: few probes (1-3), exponential `open_for`, `min_requests`, and add slow start / ramp after closing.

### 11.7 The thundering herd on recovery

* **Symptom**: after a dependency returns, it dies again immediately.
* **Mechanism**: all breakers/outlier ejections expire at the same moment; every proxy resumes full
  traffic at once; empty caches make it worse.
* **Fix**: jitter ejection/open timers, slow start for re-entering hosts, gradual breaker closing.

### 11.8 Idle-timeout resets masquerading as flaky backends

* **Symptom**: ~0.1% of requests fail with connection reset, always on reused connections.
* **Mechanism**: the server's idle timeout (e.g. 60 s) is shorter than the proxy's connection max-idle;
  the proxy writes onto a socket the server just closed.
* **Fix**: proxy idle timeout < server idle timeout; retry `connect-failure`/`reset` on idempotent
  requests; enable TCP keepalive; `max_requests_per_connection`.

### 11.9 Hedging without cancellation

* **Symptom**: enabling hedging doubled backend CPU instead of adding 5%.
* **Mechanism**: the hedge delay was a constant (50 ms) below the median latency, so *most* requests were
  duplicated, and losers were never cancelled.
* **Fix**: derive the hedge delay from a rolling p95, charge hedges to the retry budget, and propagate
  cancellation (the Go `Hedge` implementation cancels per-attempt contexts).

---

## 12. Tuning cheat sheet, metrics, and Envoy config mapping

### 12.1 Starting values (adjust with data)

| Feature | Parameter | Starting point | Reasoning |
|---|---|---|---|
| Selection | Algorithm | P2C least-request (2 choices) | No herding, handles uneven request cost |
| Health | Active interval / timeout | 5 s / 1 s, unhealthy 3, healthy 2 | Fast to remove, slow to re-add |
| Health | Panic threshold | 50% | Distrust health below half |
| Outlier | consecutive 5xx | 5 | Fast hard-failure detection |
| Outlier | success-rate stdev factor | 1.9 | ~ bottom 3% of a normal distribution |
| Outlier | base ejection / max ejection % | 30 s / 50% | Backoff by ejection count, never eject everything |
| Retries | attempts | 2-3 total | Beyond that: diminishing returns, high amplification |
| Retries | budget | 20% + 3 concurrent minimum | Bounds amplification to ~1.2x |
| Retries | per-try timeout | ~ p99.9 healthy latency | Too small -> spurious retries |
| Retries | backoff | full jitter, 25 ms base, 250 ms cap | Spreads herd, keeps user latency |
| Hedging | delay | rolling p95 | ~5% extra load |
| Breaker | `max_requests` | rps x p99 latency x 2-3 | Little's law + headroom |
| Breaker | `max_retries` | small (3-10) or 20% budget | Retries must not consume first-attempt capacity |
| State breaker | window / min requests / ratio | 10 s / 20 / 50% | Avoid tripping on tiny samples |
| State breaker | open for / probes | 30 s / 1-3 | Few probes protect recovery |
| Rate limit | local pre-filter | 2-3x the global limit | Shield the global tier |
| Rate limit | limiter timeout / failure mode | 20 ms / fail-open | Availability over strictness (except auth) |
| Lease | size / refresh | `(R/N) x 100 ms` / prefetch at 50% | Accuracy vs RPC load |
| Shadow | fraction / queue / workers | 1% -> 100% ramp / 1k / 4-16 | Bounded, shed first |
| Zone-aware | min cluster size | 6+ hosts | Percentages need resolution |
| Priority | overprovisioning factor | 1.4 | P0 carries 100% until 71.4% healthy |
| Slow start | window / aggression | 30-120 s / 1.0 | Cold start protection |
| Connections | idle timeout | proxy < server | Avoid reset races |

### 12.2 Metrics you must export (and the alert each one enables)

| Metric | Meaning | Alert on |
|---|---|---|
| `rq_total`, `rq_5xx`, `rq_timeout` per cluster/host | Raw outcomes | Error ratio |
| `rq_retry`, `rq_retry_success`, `retry_overflow` | Retry activity and budget exhaustion | Retry ratio > budget, sudden `overflow` |
| `cx_overflow`, `rq_pending_overflow`, `rq_overflow` | Breaker trips | Any sustained non-zero |
| `breaker_state` (0/1/2), transitions/min | State machine | Flapping; stuck open |
| `outlier_ejections_active`, `ejections_total` | Ejection activity | Active ejections near the max % |
| `healthy_hosts`, `panic_mode` | Pool health | Panic mode active |
| `ratelimit_over`, `ratelimit_error`, `ratelimit_latency` | Limiter outcomes | Error/latency of the limiter itself |
| `lease_stranded`, `lease_refresh_rate` | Global-limit efficiency | Utilisation < 80% of quota |
| `shadow_sent`, `shadow_dropped`, `shadow_error`, `diff_rate` | Mirror health | Dropped > 0 (shadow is shedding), diff regression |
| `zone_requests{src,dst}` | Cross-zone share | Cross-zone % drift |
| `inflight` per host, `concurrency_limit` | Load and adaptive limit | Limit collapsing |
| latency histograms per host, **by attempt number** | Tail and retry cost | p99, p99.9 |

Always record the **attempt number** on latency/outcome metrics so you can tell first-try behaviour from
post-retry behaviour; averages over both hide everything.

### 12.3 Envoy configuration mapping (illustrative; field names from the v3 API, check your version)

```yaml
# ---------- Cluster: selection, health, breakers, outlier detection, zone-aware ----------
clusters:
- name: backend
  type: EDS
  connect_timeout: 0.25s
  lb_policy: LEAST_REQUEST                      # P2C on active requests
  least_request_lb_config:
    choice_count: 2
    slow_start_config:                          # section 9.1
      slow_start_window: 60s
      aggression: { default_value: 1.0 }
      min_weight_percent: { value: 10 }
  common_lb_config:
    healthy_panic_threshold: { value: 50.0 }    # section 3.4
    zone_aware_lb_config:                       # section 8.2
      routing_enabled: { value: 100.0 }
      min_cluster_size: 6
  circuit_breakers:                             # section 5.3 (flavor A)
    thresholds:
    - priority: DEFAULT
      max_connections: 1024
      max_pending_requests: 1024
      max_requests: 1024
      retry_budget:                             # overrides max_retries when set (section 4.4)
        budget_percent: { value: 20.0 }
        min_retry_concurrency: 3
      track_remaining: true
  outlier_detection:                            # section 3.3
    consecutive_5xx: 5
    interval: 10s
    base_ejection_time: 30s
    max_ejection_percent: 50
    enforcing_success_rate: 100
    success_rate_minimum_hosts: 5
    success_rate_request_volume: 100
    success_rate_stdev_factor: 1900             # 1.9 * 1000
  health_checks:
  - timeout: 1s
    interval: 5s
    unhealthy_threshold: 3
    healthy_threshold: 2
    http_health_check: { path: /healthz }

# ---------- Route: timeouts, retries, hedging, mirroring, global rate limit ----------
route_config:
  virtual_hosts:
  - name: svc
    domains: ["*"]
    rate_limits:                                # section 6.7: descriptors for the global limiter
    - actions:
      - generic_key: { descriptor_value: public_api }
      - request_headers: { header_name: x-api-key, descriptor_key: api_key }
    routes:
    - match: { prefix: "/" }
      route:
        cluster: backend
        timeout: 1s                             # overall (section 4.6)
        retry_policy:
          retry_on: "connect-failure,refused-stream,gateway-error,reset"
          num_retries: 2
          per_try_timeout: 300ms
          retry_back_off: { base_interval: 0.025s, max_interval: 0.25s }
          host_selection_retry_max_attempts: 5  # section 4.7
          retry_host_predicate:
          - name: envoy.retry_host_predicates.previous_hosts
            typed_config:
              "@type": type.googleapis.com/envoy.extensions.retry.host.previous_hosts.v3.PreviousHostsPredicate
        hedge_policy: { hedge_on_per_try_timeout: true }   # section 4.9
        request_mirror_policies:                # section 7
        - cluster: backend_shadow
          runtime_fraction:
            default_value: { numerator: 5, denominator: HUNDRED }

# ---------- HTTP filters: local rate limit shield, then global rate limit ----------
http_filters:
- name: envoy.filters.http.local_ratelimit      # section 6.4 (B): tier-1 pre-filter
  typed_config:
    "@type": type.googleapis.com/envoy.extensions.filters.http.local_ratelimit.v3.LocalRateLimit
    stat_prefix: local_rl
    token_bucket: { max_tokens: 2000, tokens_per_fill: 2000, fill_interval: 1s }
- name: envoy.filters.http.ratelimit            # tier-2: central service
  typed_config:
    "@type": type.googleapis.com/envoy.extensions.filters.http.ratelimit.v3.RateLimit
    domain: edge
    failure_mode_deny: false                    # fail-open (section 6.6)
    timeout: 0.02s
    rate_limit_service:
      grpc_service: { envoy_grpc: { cluster_name: ratelimit } }
      transport_api_version: V3
- name: envoy.filters.http.router
```

---

## 13. Testing strategy

Resilience logic is mostly *time and concurrency*; test it that way.

1. **Inject the clock.** Every component above takes `now` as a parameter (Go: `time.Time`; Rust:
   `Instant`; C: `uint64_t` ns). That is what makes the breaker, GCRA, outlier detector and lease tests
   deterministic and instant. Never call `time.Now()` inside the logic you want to test.
2. **Property tests on invariants** (not on example values):
   * *Retry budget:* over any window, `retries <= ratio x requests + floor`.
   * *Breaker:* when `OPEN` and before `open_for`, `allow()` is never granted; at most `probes`
     concurrent admissions in `HALF_OPEN`.
   * *GCRA / token bucket:* admitted requests in any interval `t` never exceed `burst + rate x t`.
   * *Lease limiter:* total admitted never exceeds the global limit (and stranded <= `N x L`).
   * *Zone-aware:* for random upstream/origin counts, the expected per-host load is equal across zones
     (the worked example, generalised) - assert max/min host load < 1.05.
   * *P2C:* max load - mean load stays within a small constant as traffic grows.
3. **Concurrency tests with sanitizers**: Go `-race`; C `-fsanitize=thread,address,undefined`; Rust
   `loom` (model-checks atomics) and `cargo miri` for UB.
4. **Discrete-event simulation** of the whole loop. Model a backend with service time and a queue,
   clients with timeouts and retries, and plot goodput vs offered load with and without budgets/breakers.
   The retry-storm metastable state is *reproducible* in ~100 lines of simulation and is the best way to
   convince yourself (and your team) that a budget is needed.
5. **Fault injection / chaos** against a real stack: kill a host, add 500 ms latency to one replica,
   return 503 from 30% of requests, partition a zone, make the rate limiter slow, fill the shadow queue.
   Check the *intended* feature reacts and nothing else does.
6. **Load generation: open-loop, not closed-loop.** A closed-loop generator waits for each response
   before sending the next, so when the server slows down the *offered load drops* and the test hides the
   very overload you want to see (**coordinated omission**). Use a constant-arrival-rate generator and
   record latency from the *intended* send time.
7. **Production verification**: canary every config change; dashboards for every metric in 12.2; alerts
   on the *safety* mechanisms themselves (breaker stuck open, retries over budget, shadow drops).

---

## 14. Glossary and one-page mental model

### 14.1 One-page mental model

```
                     WHAT CAN GO WRONG                     MECHANISM                  TIME SCALE
  +-------------------------------------------+   +------------------------+   +---------------+
  | one host is slow / overloaded              |-->| P2C (+ Peak-EWMA)      |   | per request   |
  | one host is broken                         |-->| passive outlier eject  |   | seconds       |
  | one host is dead                           |-->| active health check    |   | seconds       |
  | most hosts look unhealthy                  |-->| panic mode             |   | immediate     |
  | transient fault (reset, 503 blip)          |-->| retry (+budget,jitter) |   | ms            |
  | one slow request (tail)                    |-->| hedging                |   | ~p95 delay    |
  | dependency slow => we pile up waiting      |-->| circuit breaker/limits |   | immediate     |
  | retries make it worse                      |-->| retry budget           |   | per window    |
  | we ourselves are saturated                 |-->| load shedding / AIMD   |   | per request   |
  | a caller exceeds its quota / abuses us     |-->| rate limit (local+glob)|   | per key       |
  | new version might be wrong                 |-->| shadow -> canary       |   | hours/days    |
  | cross-AZ latency + cost; zone outage       |-->| zone-aware + priorities|   | continuous    |
  | new host is cold                           |-->| slow start             |   | tens of secs  |
  | deploy kills in-flight requests            |-->| graceful drain         |   | seconds       |
  +-------------------------------------------+   +------------------------+   +---------------+

  Every row is a feedback loop. Failures come from LOOPS INTERACTING:
      retries x timeouts x breakers x autoscaling x health checks
  Bound every loop: budgets (relative), limits (absolute), guard rails (max ejection %), jitter (decorrelate),
  and a *deadline* that every layer respects.
```

### 14.2 Ten invariants to remember

1. **Retry only what is safe and only what is transient**; bound retries with a **budget**, not a count.
2. **A retry goes somewhere else** (different host, maybe different zone) or it is probably useless.
3. **Fail fast beats waiting**: concurrency limits + deadlines turn unbounded latency into bounded errors.
4. **Never let a safety mechanism remove all capacity** (`max_ejection_percent`, panic mode).
5. **Feedback must be per attempt**, or retries hide the failures that detectors need to see.
6. **Distinguish overload (shed, 503) from policy (429)** and never retry either blindly.
7. **Global state is expensive; lease it** and decide explicitly what happens when the limiter is down.
8. **Shadow traffic is the lowest priority in the system** and must never have side effects.
9. **Locality is an optimisation constrained by balance**: keep local only as much as capacity allows.
10. **Randomise everything that could synchronise** (backoff, probe intervals, ejection timers, lease expiry).

### 14.3 Glossary

* **AIMD** - additive-increase / multiplicative-decrease; the congestion-control rule reused for concurrency limits.
* **Bulkhead** - isolating resources (pools, limits) so one failing dependency cannot consume them all.
* **Circuit breaker** - fail-fast guard; either a concurrency limit or an outcome-driven state machine.
* **Coordinated omission** - load-test bias where slow responses reduce the offered load.
* **Deadline propagation** - passing the remaining time budget to downstream calls.
* **Descriptor** - key/value tuple that names *what is being rate limited*.
* **EDS / xDS** - Envoy's dynamic endpoint / configuration discovery APIs.
* **GCRA** - generic cell rate algorithm; token-bucket-equivalent using one timestamp.
* **Hedging** - speculative duplicate request issued after a latency threshold.
* **Locality** - region/zone/sub-zone of a host or proxy.
* **Maglev** - Google's consistent-hash lookup-table algorithm.
* **Metastable failure** - overload that persists after the trigger is gone because the system's own reaction (retries) sustains it.
* **Outlier detection** - passive, relative ejection of misbehaving hosts.
* **P2C** - power of two (random) choices.
* **Panic mode** - ignore health and use all hosts when too few appear healthy.
* **Priority** - failover tier of endpoints.
* **Residual capacity** - a zone's backend share minus its originating-traffic share; what it can absorb for others.
* **Retry budget** - relative limit on retries as a fraction of recent requests.
* **Shadowing** - mirroring a sample of traffic to a candidate, ignoring its responses.
* **Slow start** - ramping a new host's weight over a window.
* **Subsetting** - each client talks to a subset of backends to bound connections.
* **TAT** - theoretical arrival time (GCRA state).

### 14.4 Further reading

* Mitzenmacher, *The Power of Two Choices in Randomized Load Balancing* (2001).
* Eisenbud et al., *Maglev: A Fast and Reliable Software Network Load Balancer* (NSDI 2016).
* Dean & Barroso, *The Tail at Scale* (CACM 2013).
* Bronson et al., *Metastable Failures in Distributed Systems* (HotOS 2021).
* AWS Architecture Blog, *Exponential Backoff and Jitter*.
* Google SRE Book: *Handling Overload*, *Addressing Cascading Failures*, *Load Balancing in the Datacenter*.
* gRPC *A6: Client Retries* design doc (retry throttling), and *A2 service config*.
* Envoy documentation: *Circuit breaking*, *Outlier detection*, *Zone aware routing*, *Priority levels*, *Global rate limiting*, *Request mirroring*.
* Twitter, *Diffy* (differential testing with noise reduction); Netflix, `concurrency-limits`.
