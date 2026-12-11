# Advanced Load Balancing: A Complete Engineering Guide

**Retries · Circuit Breaking · Global Rate Limiting · Request Shadowing · Zone-Local (Locality-Aware) Load Balancing · Outlier Detection · Panic Mode · Hedging · Load Shedding — with Go and Rust implementations**

> **Goal of this document.** Give you a durable *mental model* of how a modern L7 load balancer / service-mesh data plane (Envoy, Linkerd2-proxy, NGINX, HAProxy, Istio, gRPC xDS clients) makes decisions, *why* each feature exists, *how* the features interact (and fight each other), and *how to implement them yourself* in Go and Rust.
>
> **A note on code.** All Go and Rust code here is written to be read, adapted, and extended. It was written without a compiler in the loop, so treat it as a carefully reasoned reference implementation: expect to fix a stray import or type nit when you paste it into a real project. The *algorithms* and *invariants* are the point.

---

## Table of Contents

1. [The Big Picture: What a Smart Load Balancer Actually Does](#1-the-big-picture)
2. [Foundations You Must Own First](#2-foundations)
   - 2.1 L4 vs L7
   - 2.2 Data plane vs control plane
   - 2.3 Endpoint, cluster, locality, priority
   - 2.4 Core balancing algorithms
   - 2.5 Health: active, passive, outlier detection
   - 2.6 Timeouts and deadlines
3. [Automatic Retries](#3-automatic-retries)
4. [Hedged Requests](#4-hedged-requests)
5. [Circuit Breaking](#5-circuit-breaking)
6. [Outlier Detection (Passive Health Ejection)](#6-outlier-detection)
7. [Global Rate Limiting](#7-global-rate-limiting)
8. [Request Shadowing (Mirroring)](#8-request-shadowing)
9. [Zone-Local / Locality-Aware Load Balancing](#9-zone-local-load-balancing)
10. [Panic Mode, Slow Start, Subsetting, Affinity](#10-panic-mode-and-friends)
11. [Load Shedding and Adaptive Concurrency](#11-load-shedding)
12. [How It All Composes: The Request Pipeline](#12-the-pipeline)
13. [A Mini Proxy in Go (Everything Wired Together)](#13-go-mini-proxy)
14. [A Mini Proxy in Rust (Everything Wired Together)](#14-rust-mini-proxy)
15. [Observability: What to Measure](#15-observability)
16. [Failure Modes, Anti-Patterns, and Tuning Cheat Sheet](#16-failure-modes)
17. [Testing These Features](#17-testing)
18. [Glossary and Mental-Model Summary](#18-glossary)

---

<a id="1-the-big-picture"></a>
## 1. The Big Picture: What a Smart Load Balancer Actually Does

A naive load balancer answers one question: **"Which backend should get this request?"**

A *modern* load balancer answers a chain of questions, each guarding a different failure mode:

| # | Question | Mechanism | Failure mode it prevents |
|---|----------|-----------|--------------------------|
| 1 | Should I accept this request at all? | Global rate limiting, load shedding | Overload, abusive clients, noisy neighbors |
| 2 | Is the upstream allowed to take more work right now? | Circuit breaking (limits on connections / pending / requests) | Cascading failure, queue buildup |
| 3 | Which *group* of hosts should be considered? | Priority, locality / zone-aware routing | Cross-zone latency and cost, zone outages |
| 4 | Which *host* in that group? | LB algorithm (RR, least-request, P2C, ring-hash, Maglev) | Hot spots, uneven load |
| 5 | Is that host trustworthy? | Health checks, outlier detection, panic threshold | Sending traffic to dead hosts |
| 6 | The attempt failed. Try again? | Retries with budget, backoff, host-exclusion | Transient errors becoming user-visible |
| 7 | The attempt is slow. Race it? | Hedging | Tail latency |
| 8 | Should a copy go somewhere else? | Shadowing | Risky releases, unvalidated rewrites |

The deep insight: **every one of these features is a *feedback control loop* with a different time constant**, and most production outages in this area come from loops *interacting badly* (e.g., retries amplifying load into an already-overloaded service that then trips every circuit breaker and gets every host ejected, which triggers panic mode, which sends traffic to the dead hosts again).

### 1.1 High-level architecture

```
                          CONTROL PLANE
        +------------------------------------------------------+
        |  Service discovery (K8s API, Consul, xDS server)     |
        |  Config (routes, retry policy, limits, weights)      |
        |  Rate-limit rules (descriptors -> limits)            |
        +--------------------------+---------------------------+
                                   |  xDS / gRPC streams / watch
                                   v
+---------+    +-------------------------------------------------------------+    +-----------+
|         |    |                    DATA PLANE (the proxy)                   |    | Upstream  |
| Client  |--->|                                                             |--->| Cluster   |
|         |    |  Listener -> Filter chain -> Router -> Cluster Manager      |    |  hosts    |
+---------+    |     |            |             |            |              |    +-----------+
               |  TLS/HTTP     rate-limit    route match   LB + CB +         |
               |  parsing      (local/global) retry policy  outlier + pool   |
               +-----------------+-------------------------------------------+
                                 |
                                 | gRPC (ShouldRateLimit)
                                 v
                        +-------------------+        +-------------+
                        | Rate Limit Service|------->|   Redis /   |
                        | (shared counters) |        |  Memcached  |
                        +-------------------+        +-------------+
```

### 1.2 Mental model: three *layers* of protection

```
   Layer A  ADMISSION        "Should this request be allowed to exist?"
            - rate limits, quotas, load shedding, auth

   Layer B  PLACEMENT        "Where should it go?"
            - priority, locality, algorithm, health, panic, affinity

   Layer C  RESILIENCE       "What if it goes wrong or slow?"
            - timeouts, retries, hedging, circuit breaking, outlier ejection

   Orthogonal: SHADOWING     "Can we learn from it without risk?"
```

Keep these three layers in your head. When debugging, first ask *which layer* made the decision.

---

<a id="2-foundations"></a>
## 2. Foundations You Must Own First

### 2.1 L4 vs L7 load balancing

```
 L4 (TCP/UDP)                                 L7 (HTTP/gRPC)
 ------------                                 --------------
 Sees: 5-tuple, bytes                         Sees: method, path, headers, status, body
 Balances: connections                        Balances: requests (or streams)
 Cannot retry a request (no notion of one)    Can retry, hedge, shadow, rate-limit per-key
 Cheap, fast (kernel/XDP/IPVS)                Costlier (parsing, buffering)

 Client ===TCP===> LB ===TCP===> Backend      Client ==H2==> Proxy --req1--> B1
 (one conn pinned to one backend)                              \--req2--> B2
                                              (one client conn fans out to many backends)
```

**Why this matters for the features in this guide.** Retries, hedging, shadowing, per-route rate limiting, and status-code-based outlier detection are *only possible at L7*, because they require the notion of a discrete request with a discrete outcome. With HTTP/2 or gRPC, an L4 balancer is actively harmful: one long-lived connection carries many requests and sticks to a single backend, so you get severe imbalance. This is the classic "gRPC doesn't load balance behind a Kubernetes ClusterIP" problem.

### 2.2 Data plane vs control plane

- **Data plane**: the process that touches every request (Envoy, a Go/Rust proxy, a gRPC client library with xDS). Needs to be fast, mostly lock-free on the hot path, and *never block on the control plane*.
- **Control plane**: pushes *eventually consistent* config (endpoints, weights, routes, limits). Data plane keeps working if the control plane dies, using last-known-good config.

The design rule that follows: **the hot path reads immutable snapshots**. When config changes, the control plane builds a new snapshot and atomically swaps a pointer (`atomic.Pointer` in Go, `arc_swap::ArcSwap` in Rust).

### 2.3 Vocabulary: endpoint, cluster, locality, priority

```
 Cluster "payments"
 |
 +-- Priority 0 (preferred)
 |     +-- Locality region=us-east / zone=a   [ep1, ep2, ep3]
 |     +-- Locality region=us-east / zone=b   [ep4, ep5]
 |     +-- Locality region=us-east / zone=c   [ep6]
 |
 +-- Priority 1 (spillover / failover)
       +-- Locality region=us-west / zone=a   [ep7, ep8]
```

- **Endpoint (host)**: an `ip:port` plus metadata (weight, health, zone).
- **Cluster**: a logical set of endpoints for one service.
- **Locality**: `(region, zone, sub-zone)`. The failure/latency/cost domain.
- **Priority**: ordered tiers. Traffic goes to P0 until P0's *effective health* drops, then spills to P1, and so on.

### 2.4 Core balancing algorithms (recap with the "why")

| Algorithm | How it picks | Best when | Weakness |
|-----------|--------------|-----------|----------|
| Round robin | Rotate | Homogeneous, cheap, uniform requests | Ignores load; bursts align |
| Weighted RR (smooth) | Rotate with weights, interleaved | Heterogeneous capacity | Still ignores real load |
| Random | Uniform random | Many LB instances (avoids sync) | Variance |
| **Least request** | Lowest in-flight count | Variable request cost | O(n) scan; "herd" onto briefly-idle host |
| **Power of Two Choices (P2C)** | Sample 2 at random, pick less loaded | Default choice at scale | Needs a load signal |
| **P2C + EWMA latency** | As above, but load = latency × (in-flight+1) | Latency-sensitive (Linkerd, Finagle) | More state |
| Ring hash / **Maglev** | Hash key -> host | Cache affinity, session stickiness | Imbalance under skewed keys |
| Maglev | Lookup table, minimal disruption | L4/L7 consistent hashing at speed | Table rebuild cost |

**Why P2C is magical.** Picking the *best of all n* causes herding (everyone picks the same momentarily-idle host). Picking *random* leaves max load at Θ(log n / log log n). Picking the better of **two random** choices drops it to Θ(log log n) — an exponential improvement — with almost no coordination. This is the "power of two choices" result (Mitzenmacher). It is the single most useful LB trick.

#### Go: Power of Two Choices with least-request

```go
package lb

import (
	"math/rand/v2"
	"sync/atomic"
)

type Host struct {
	Addr      string
	Weight    uint32
	Zone      string
	InFlight  atomic.Int64
	Healthy   atomic.Bool
	EjectedAt atomic.Int64 // unix nanos; 0 = not ejected
}

type Picker interface {
	Pick(exclude func(*Host) bool) *Host
}

type P2C struct {
	hosts []*Host // immutable snapshot
}

func NewP2C(hosts []*Host) *P2C { return &P2C{hosts: hosts} }

// Pick samples two distinct eligible hosts and returns the one with fewer in-flight requests.
// exclude lets callers skip hosts already tried (retry host-selection predicate).
func (p *P2C) Pick(exclude func(*Host) bool) *Host {
	n := len(p.hosts)
	if n == 0 {
		return nil
	}
	// Try a bounded number of times to find eligible candidates.
	var a, b *Host
	for attempt := 0; attempt < 8 && (a == nil || b == nil); attempt++ {
		h := p.hosts[rand.IntN(n)]
		if !h.Healthy.Load() || (exclude != nil && exclude(h)) {
			continue
		}
		if a == nil {
			a = h
		} else if h != a {
			b = h
		}
	}
	switch {
	case a == nil:
		return nil
	case b == nil:
		return a
	case a.InFlight.Load() <= b.InFlight.Load():
		return a
	default:
		return b
	}
}
```

#### Rust: Power of Two Choices with least-request

```rust
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use rand::Rng;

pub struct Host {
    pub addr: String,
    pub weight: u32,
    pub zone: String,
    pub in_flight: AtomicI64,
    pub healthy: AtomicBool,
}

pub struct P2C {
    hosts: Arc<Vec<Arc<Host>>>, // immutable snapshot, swapped atomically by control plane
}

impl P2C {
    pub fn new(hosts: Vec<Arc<Host>>) -> Self {
        Self { hosts: Arc::new(hosts) }
    }

    pub fn pick(&self, exclude: &dyn Fn(&Host) -> bool) -> Option<Arc<Host>> {
        let n = self.hosts.len();
        if n == 0 {
            return None;
        }
        let mut rng = rand::thread_rng();
        let mut a: Option<Arc<Host>> = None;
        let mut b: Option<Arc<Host>> = None;
        for _ in 0..8 {
            if a.is_some() && b.is_some() {
                break;
            }
            let h = &self.hosts[rng.gen_range(0..n)];
            if !h.healthy.load(Ordering::Relaxed) || exclude(h) {
                continue;
            }
            match &a {
                None => a = Some(h.clone()),
                Some(x) if !Arc::ptr_eq(x, h) => b = Some(h.clone()),
                _ => {}
            }
        }
        match (a, b) {
            (None, _) => None,
            (Some(a), None) => Some(a),
            (Some(a), Some(b)) => {
                if a.in_flight.load(Ordering::Relaxed) <= b.in_flight.load(Ordering::Relaxed) {
                    Some(a)
                } else {
                    Some(b)
                }
            }
        }
    }
}
```

### 2.5 Health: three distinct mechanisms (people conflate these)

```
 ACTIVE health checking          PASSIVE / OUTLIER DETECTION        CIRCUIT BREAKING
 ----------------------          ---------------------------        ----------------
 LB probes hosts out-of-band     LB watches real traffic            LB caps concurrent work
 (GET /healthz every 5s)         (5xx, timeouts, resets)            to the *cluster*
 Per-HOST                        Per-HOST                           Per-CLUSTER (and priority)
 Answers: "is it alive?"         Answers: "is it misbehaving?"      Answers: "can I take more?"
 Slow to detect (interval x N)   Fast (reacts to real failures)     Instant (a counter check)
 Action: remove from rotation    Action: temporarily eject          Action: fail fast (503)
```

You almost always want **all three**. Active checking catches hosts that are dead but receive no traffic. Passive catches hosts that pass `/healthz` but fail real requests (the "zombie" or "gray failure" problem). Circuit breaking protects the *client/proxy and the upstream* from overload regardless of which hosts are healthy.

### 2.6 Timeouts and deadlines: the substrate for everything

Every feature below is meaningless without correct timeouts. Know these four:

```
 |<------------------------ route / overall timeout (e.g. 5s) ---------------------->|
 |                                                                                    |
 | per-try timeout (1s)   | backoff | per-try timeout (1s)  | backoff | per-try (1s) |
 |-----------[try 1]------|--sleep--|-----------[try 2]-----|--sleep--|----[try 3]---|
```

1. **Connect timeout**: time to establish TCP/TLS.
2. **Per-try timeout**: max time for *one attempt* (retries replace the attempt).
3. **Overall (route) timeout**: max time for the *whole request including retries*.
4. **Idle/stream timeout**: max time without bytes on a stream.

**Deadline propagation.** In a call chain `A -> B -> C`, if A has 1 s left, B must give C *less than 1 s* (minus its own processing). gRPC does this with `grpc-timeout`; Go with `context.WithDeadline`; Rust with `tokio::time::timeout` + passing a deadline `Instant`. If you don't propagate, B keeps working for a caller that already gave up — pure wasted load that makes overload worse.

**Rule:** `per_try_timeout × max_attempts + total_backoff ≲ overall_timeout`. If not, the later attempts can never run.

