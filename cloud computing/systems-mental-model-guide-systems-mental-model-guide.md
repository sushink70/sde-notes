# The Systems Mental Model Guide
### Overlapping Address Ranges → Linux Networking → Cloud → Kubernetes → Microservices → Rust & Go

> Goal: build a mental model deep enough that you can **design** a system, **specify** it precisely to an AI, and **review** what the AI produces, spotting where it is subtly wrong.
> Format: plain Markdown with ASCII diagrams only (no SVG).

---

## Table of Contents

0. How to use this guide (the mental model)
1. The whole system in one picture (real architecture)
2. Overlapping address ranges (deep dive)
3. Linux networking (the foundation)
4. Cloud networking
5. Kubernetes networking
6. Microservices (distributed behavior)
7. The "etc.": databases, distributed systems, security, containers, CI/CD, reliability
8. Rust: what to learn, why it matters here, and a review exercise with answers
9. Go: what to learn, why it matters here, and a review exercise with answers
10. Where Rust, Go and C actually sit in this stack
11. Reasoning exercise: the retry-storm chain (with answers)
12. Debugging playbook: "it can't connect / it's slow"
13. Roadmap and study order
14. Review checklists
15. Command cheat sheet and glossary

---

## 0. How to use this guide (the mental model)

Every problem in this field is one of four things:

```
 1. IDENTITY   "Who/where is this?"       addresses, names, routes, DNS
 2. PATH       "How does a packet/request get there?"   routing, NAT, LB, proxies
 3. LIMITS     "What runs out?"           ports, connections, queues, memory, tokens
 4. FAILURE    "What happens when it breaks?"  timeouts, retries, partial failure
```

Overlapping address ranges are an **identity** problem (two things claim the same address). Retry storms are a **failure** problem. Ephemeral port exhaustion is a **limits** problem. Almost every incident can be classified this way, and classifying it tells you which layer to inspect.

**The rule for AI-assisted work:**

```
 YOU                  AI                 TOOLS                  YOU
+--------------+   +----------+   +------------------+   +----------------+
| Architecture |-->|  Writes  |-->| Compiler, linter,|-->| Review logic,  |
| + precise    |   |  code /  |   | tests, terraform |   | design, failure|
| spec         |   |  config  |   | plan, race det.  |   | modes          |
+--------------+   +----------+   +------------------+   +----------------+
       ^                                                          |
       +---------------- refine the spec -------------------------+
```

Tools catch syntax and some bugs. They do **not** catch "these two networks overlap", "this retry loop amplifies 27x", or "this transfer creates money". That is your job.

**Caution:** "Senior engineers will not write code" is a forecast, not a fact. Review skill is built largely by writing things yourself. While learning, write and break these systems yourself (the labs below), then use AI as an accelerator.

---

## 1. The whole system in one picture (real architecture)

### 1.1 End-to-end request path (production-style, on a public cloud)

```
 User browser / mobile app
        |
        | 1. DNS lookup  (recursive resolver -> authoritative; returns CDN/LB IPs)
        v
 +--------------------+
 | CDN / WAF / DDoS   |  edge cache, TLS termination #1, bot/DDoS filtering
 +---------+----------+
           | 2. TCP + TLS to origin
           v
 =========================== CLOUD REGION ===========================
  VPC 10.20.0.0/16
  +-----------------------------------------------------------------+
  | Internet Gateway (IGW)                                          |
  +--------------------------+--------------------------------------+
                             |
  +--------------------------v--------------------------------------+
  | PUBLIC SUBNETS (one per AZ): 10.20.0.0/24, 10.20.1.0/24, ...    |
  |   [ L7 Load Balancer (ALB) ]   [ NAT Gateway (per AZ) ]         |
  +--------------------------+--------------------------------------+
                             | 3. LB -> targets (pod IPs or node ports)
  +--------------------------v--------------------------------------+
  | PRIVATE SUBNETS (apps): 10.20.10.0/22 (AZ-a), 10.20.14.0/22 ... |
  |                                                                 |
  |   KUBERNETES NODE (Linux VM)                                    |
  |   +-----------------------------------------------------------+ |
  |   | eth0 10.20.10.37                                          | |
  |   |  |                                                        | |
  |   |  +-- netfilter/eBPF: Service VIP -> pod IP (DNAT)         | |
  |   |  |                                                        | |
  |   |  +-- veth (host side) <==> eth0 inside pod netns          | |
  |   |        [ Pod A 10.20.10.51 ]  [ Pod B 10.20.10.52 ]       | |
  |   |         gateway/Envoy          order-service              | |
  |   +-----------------------------------------------------------+ |
  |        |  4. service-to-service: order -> payment -> bank-client|
  |        v                                                        |
  |   [ payment-service pods ]                                      |
  +--------------------------+--------------------------------------+
                             |
  +--------------------------v--------------------------------------+
  | DATA SUBNETS (no route to internet): 10.20.20.0/24 ...          |
  |   [ PostgreSQL primary ] --replicate--> [ replica (other AZ) ]  |
  |   [ Redis ]   [ Kafka brokers ]                                 |
  +-----------------------------------------------------------------+
        |  5. outbound only: private subnet -> NAT GW -> IGW -> internet
        |  6. private access to cloud APIs/S3 via VPC endpoints (no NAT cost)
        v
   External: Bank API (over internet or VPN/PrivateLink)
 ====================================================================
```

### 1.2 The layer cake (what is underneath what)

```
+-------------------------------------------------------------------+
| MICROSERVICES   order --HTTP/gRPC/queue--> payment                |
|   concerns: timeouts, retries, idempotency, consistency           |
+-------------------------------------------------------------------+
| KUBERNETES      pod -> Service(VIP) -> pod ; DNS ; policy         |
|   concerns: CNI, kube-proxy/eBPF, CoreDNS, Gateway API            |
+-------------------------------------------------------------------+
| CLOUD NETWORK   LB, subnets, route tables, SG/NACL, NAT, peering  |
|   concerns: CIDR plan, overlap, egress cost, AZ failure           |
+-------------------------------------------------------------------+
| LINUX           socket > TCP > IP/netfilter > qdisc > NIC         |
|   concerns: queues, ports, conntrack, MTU, sysctl                 |
+-------------------------------------------------------------------+
| HARDWARE / HYPERVISOR   NIC, virtual switch, SR-IOV/ENA           |
+-------------------------------------------------------------------+
```

A failure at a lower layer shows up as a confusing symptom at a higher layer. "Service A times out calling B" can be a retry bug (microservice layer), a missing endpoint (Kubernetes), a security group (cloud) or a full conntrack table (Linux). **Debug top-down by symptom, verify bottom-up by facts.**

---

## 2. Overlapping address ranges (deep dive)

This is the highlighted topic, so it comes first and in depth.

### 2.1 Foundations: what a CIDR block is

An IPv4 address is 32 bits. A CIDR block `a.b.c.d/n` fixes the first `n` bits (the **network prefix**); the remaining `32 - n` bits (the **host bits**) are free.

```
10.0.0.0/16
 00001010.00000000 . 00000000.00000000
 |<---- 16 fixed ---->|<--- 16 free --->|
 range: 10.0.0.0  to  10.0.255.255   (2^16 = 65,536 addresses)
```

Size table:

| Prefix | Addresses | Typical use |
|-------:|----------:|-------------|
| /8  | 16,777,216 | all of `10.0.0.0/8` |
| /12 | 1,048,576  | `172.16.0.0/12`, K8s default Service range `10.96.0.0/12` |
| /16 | 65,536     | a VPC |
| /20 | 4,096      | large subnet |
| /24 | 256        | typical subnet |
| /28 | 16         | smallest AWS subnet |
| /32 | 1          | single host route |

Cloud providers reserve some addresses per subnet (AWS reserves 5), so a /28 gives 11 usable.

**Private ranges (RFC 1918):** `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`.
**Other special ranges you will meet:**
`100.64.0.0/10` (carrier-grade NAT space, commonly used for secondary pod ranges), `169.254.0.0/16` (link-local; cloud metadata at `169.254.169.254`), `127.0.0.0/8` (loopback).

### 2.2 The key mathematical fact

Because CIDR blocks are **aligned powers of two**, two blocks are either:

1. **Disjoint** (no shared address), or
2. **Nested** (one fully contains the other, including identical).

They can never partially overlap. So "overlap" always means "one contains the other".

```
 10.0.0.0/16  ===================================  (65,536)
 10.0.5.0/24      ==                               (256)    nested -> overlap
 10.1.0.0/16                                  ==== disjoint -> OK
```

Overlap test (inclusive integer ranges): `start_A <= end_B AND start_B <= end_A`.

```python
import ipaddress
a = ipaddress.ip_network("10.0.0.0/16")
b = ipaddress.ip_network("10.0.5.0/24")
print(a.overlaps(b))        # True
```

### 2.3 Why overlap is a problem: the routing rule

A router (or Linux host) picks a route by **longest prefix match**: the most specific matching route wins; ties are decided by metric/priority.

```
Routing table on a laptop:
  default            via 192.168.1.1  dev wlan0      (/0)
  192.168.1.0/24     dev wlan0                       (/24)
  10.0.0.0/8         via vpn0                        (/8)   <- corporate VPN
  172.17.0.0/16      dev docker0                     (/16)  <- Docker's default bridge

Packet to 172.17.4.9:
  matches default (/0), matches 172.17.0.0/16 (/16)
  winner = /16 -> goes to the LOCAL Docker bridge, not the corporate server
  that actually owns 172.17.4.9 across the VPN.   <-- silent misrouting
```

Two failure modes:

- **Hard failure:** the system refuses to configure it (VPC peering, Transit Gateway route propagation conflicts, VPN tunnel creation).
- **Silent failure:** the system accepts it and routes to the wrong place (local route hijacks remote traffic). This is the dangerous one, and AI-generated config will happily produce it.

### 2.4 Where overlaps occur in real systems

```
+---------------------------------------------------------------------+
| Source of overlap              | Example                            |
+--------------------------------+------------------------------------+
| Everyone uses the default      | 20 teams each create a VPC with    |
|                                | 10.0.0.0/16                        |
| Cloud <-> on-prem              | Data center uses 10.0.0.0/8, cloud |
|                                | VPC also 10.0.0.0/16               |
| Cloud <-> cloud (M&A)          | After acquisition both firms use   |
|                                | 10.0.0.0/16                        |
| Kubernetes internals           | Pod CIDR 10.244.0.0/16 or Service  |
|                                | CIDR 10.96.0.0/12 collides with    |
|                                | VPC or on-prem ranges              |
| Container runtime              | Docker bridge 172.17.0.0/16 vs     |
|                                | corporate 172.17.x.x               |
| VPN clients                    | Home Wi-Fi 192.168.0.0/24 vs office|
|                                | 192.168.0.0/24                     |
| Multiple clusters              | Two clusters with identical pod    |
|                                | CIDRs, can't be meshed/routed      |
| SaaS / partner connections     | Partner private range collides with|
|                                | yours via PrivateLink/VPN          |
+--------------------------------+------------------------------------+
```

### 2.5 Concrete scenarios and what actually happens

**A. VPC peering**

```
 VPC-A 10.0.0.0/16  <--peering-->  VPC-B 10.0.0.0/16
```
AWS rejects the peering connection when the IPv4 CIDRs overlap. Even if it were allowed, host `10.0.1.5` has two possible meanings. Peering is also **non-transitive**: A-B and B-C does not give A-C, so overlaps between A and C matter only if you try to connect them directly or via a transit hub.

**B. Transit Gateway / hub-and-spoke**

```
        +-----------+
 VPC-A--|           |--VPC-C
 10.0/16|    TGW    |10.0/16    <- both attach fine, but route tables can only
        |           |              hold one route for 10.0.0.0/16 per route table
 VPC-B--|           |
 10.1/16+-----------+
```
You may attach overlapping VPCs, but a shared route table can hold only one `10.0.0.0/16` route. One spoke becomes unreachable, or you must use separate route tables/isolation domains that prevent them from talking to each other (fine for isolation, useless for connectivity).

**C. Site-to-site VPN / Direct Connect to on-prem**

```
 On-prem 10.0.0.0/8 <==VPN==> VPC 10.0.0.0/16
 Traffic from VPC to 10.0.4.7: VPC "local" route says "that's inside me" (always wins for
 addresses inside the VPC CIDR). The on-prem host 10.0.4.7 is unreachable.
```

**D. Kubernetes**

Three ranges must be **mutually disjoint and disjoint from the outside world**:

```
 Node/VPC network : 10.20.0.0/16      (where nodes live)
 Pod CIDR         : 10.244.0.0/16     (overlay case: pods get IPs from here)
 Service CIDR     : 10.96.0.0/12      (virtual IPs, exist only in kube-proxy/eBPF rules)
```
Failure examples:
- Pod CIDR overlaps a database subnet: a pod trying to reach the DB at `10.244.3.10` is routed to a pod instead (or the CNI route captures it).
- Service CIDR overlaps an on-prem range: the Service VIP is rewritten by DNAT before it leaves the node, so traffic to the real on-prem host with that IP never leaves.
- On managed clusters that use VPC-native IPs (e.g. AWS VPC CNI, GKE VPC-native), pods consume real subnet IPs, so the problem becomes **IP exhaustion** more than overlap: a /24 subnet is eaten by one big node's pods.

**E. Docker/dev machines**

`docker network create` picks from default pools (`172.17.0.0/16`, then `172.18.0.0/16`...). A VPN to a company using `172.16.0.0/12` ranges can break dev connectivity. Fix by configuring `default-address-pools` in the Docker daemon config.

### 2.6 Strategies to solve (best to worst)

```
 1. PREVENT   central IP address plan (IPAM). Best, cheapest.
 2. RENUMBER  change one side. Painful but permanent.
 3. SECONDARY / NON-ROUTABLE RANGES for pods (e.g. 100.64.0.0/10) so the
    routable network stays small and the overlap-prone range is hidden.
 4. PRIVATE LINK / SERVICE-ENDPOINT MODEL: expose just a service, not a network.
    Consumer gets an endpoint (ENI) with an IP from ITS OWN subnet, so the
    provider's addresses never appear. Overlap-tolerant.
 5. NAT BETWEEN THE OVERLAPPING SIDES ("twice NAT"): translate A's range to a
    unique alias range, e.g. 10.0.0.0/16 appears as 172.30.0.0/16 to the peer.
    Works, but breaks protocols that embed IPs, hides source IPs from logs,
    complicates troubleshooting.
 6. PROXY / API GATEWAY at the boundary: a service on a non-overlapping address
    that forwards to the real host.
 7. IPv6: removes scarcity and makes globally unique allocation realistic.
```

```
 NAT workaround picture:

   Side A: 10.0.0.0/16                     Side B: 10.0.0.0/16
   host a1 = 10.0.0.5                      host b1 = 10.0.0.5
        |                                        |
        | A sees B as 192.168.200.0/24           | B sees A as 192.168.100.0/24
        v                                        v
   +----------+      +------------------+      +----------+
   |  NAT-A   |<---->| translation hub  |<---->|  NAT-B   |
   +----------+      +------------------+      +----------+
   a1 -> 192.168.200.5 (=b1)      b1 -> 192.168.100.5 (=a1)
```

### 2.7 Designing an address plan (the practical method)

1. **Inventory every consumer** of address space: on-prem sites, every cloud account/region/VPC, VPN client pool, every cluster's node, pod and Service ranges, partners, Docker defaults.
2. **Pick a big space** (e.g. all of `10.0.0.0/8`) and give out blocks hierarchically:

```
 10.0.0.0/8  (company)
 ├─ 10.0.0.0/12   on-prem + legacy            (10.0.0.0   - 10.15.255.255)
 ├─ 10.16.0.0/12  cloud: prod                 (10.16.0.0  - 10.31.255.255)
 │    ├─ 10.16.0.0/16  prod us-east-1   VPC
 │    ├─ 10.17.0.0/16  prod eu-west-1   VPC
 │    └─ ...
 ├─ 10.32.0.0/12  cloud: staging/dev
 ├─ 10.48.0.0/16  VPN client pool
 └─ 10.240.0.0/12 reserved for future
 100.64.0.0/10   pod secondary ranges (non-routed, reusable per cluster)
```
3. **Size for growth.** Subnets cannot be resized in place. A /24 in a pod-per-VPC-IP design is tiny. Prefer /16 VPCs (or larger) and /20-/22 for application subnets.
4. **Allocate by AZ and tier** (public / private-app / data / endpoints), same layout in every VPC so humans can read the address.
5. **Record it in an IPAM system** (cloud IPAM service, NetBox, or at minimum a reviewed repo file) and enforce it in CI.
6. **Keep spare ranges** for peering, acquisitions and new regions.

Terraform sketch that derives subnets deterministically (no hand-typed collisions):

```hcl
variable "vpc_cidr" { type = string }          # e.g. "10.16.0.0/16", from IPAM, never default

locals {
  azs = ["a", "b", "c"]
  # /16 -> /20 subnets: newbits = 4
  private_subnets = { for i, az in local.azs : az => cidrsubnet(var.vpc_cidr, 4, i) }
  public_subnets  = { for i, az in local.azs : az => cidrsubnet(var.vpc_cidr, 4, i + 8) }
}
```

### 2.8 Detecting overlap

**Before deploy (CI):**

```python
import ipaddress, itertools, sys
networks = {
  "prod-use1": "10.16.0.0/16",
  "prod-euw1": "10.17.0.0/16",
  "onprem":    "10.0.0.0/12",
  "k8s-pods":  "100.64.0.0/16",
  "k8s-svc":   "10.96.0.0/12",
}
nets = {k: ipaddress.ip_network(v) for k, v in networks.items()}
bad = [(a, b) for (a, na), (b, nb) in itertools.combinations(nets.items(), 2) if na.overlaps(nb)]
for a, b in bad: print("OVERLAP:", a, nets[a], "<->", b, nets[b])
sys.exit(1 if bad else 0)
```

**On a Linux host:**

```bash
ip route                      # all routes; look for overlapping prefixes
ip route get 10.0.4.7         # which route/interface WILL be used for this destination
ip -br addr                   # interfaces and their addresses (docker0, cni0, veth*)
```
`ip route get` is the single most useful command for diagnosing a suspected overlap; it tells you the actual decision.

**In the cloud:** inspect route tables for the subnet, peering/TGW route tables, and VPC reachability analyzers. **In Kubernetes:** compare `kubectl cluster-info dump | grep -E "cluster-cidr|service-cluster-ip-range"` (or your platform's settings) against the VPC and on-prem plan.

### 2.9 What to look for in AI-generated code/config (review checklist for overlap)

- Does it use a **default** like `10.0.0.0/16` or `172.31.0.0/16` (AWS default VPC) without checking an address plan?
- Are VPC, pod and Service CIDRs documented and non-overlapping with on-prem and **every peer**?
- Are subnets sized for the expected pod/IP count with growth?
- Does it add a **more specific route** (e.g. a /24) that silently steals traffic from a broader route?
- Does the VPN or peering design say what happens for a future acquisition or new region?
- If NAT is proposed as the fix, does it explain logging, protocol and troubleshooting impact?

### 2.10 Mini-exercise

Which pairs overlap? `10.0.0.0/16`, `10.0.128.0/17`, `10.1.0.0/16`, `10.0.0.0/8`, `172.16.0.0/12`, `172.31.0.0/16`.
**Answer:** `10.0.0.0/8` contains `10.0.0.0/16`, `10.0.128.0/17` and `10.1.0.0/16`; `10.0.0.0/16` contains `10.0.128.0/17`; `172.16.0.0/12` (172.16.0.0-172.31.255.255) contains `172.31.0.0/16`. `10.1.0.0/16` is disjoint from `10.0.0.0/16` and `10.0.128.0/17`.

---

## 3. Linux networking (the foundation)

### 3.1 The packet path

```
 SEND PATH                                    RECEIVE PATH
 ---------                                    ------------
 application: write()/send()                  NIC receives frame (DMA into ring buffer)
      |                                            |
 socket layer (send buffer)                   (optional) XDP program  <- earliest hook
      |                                            |
 TCP/UDP (segmentation, congestion,           driver / NAPI poll -> sk_buff
          retransmit timers)                       |
      |                                       tc ingress (eBPF/classifier)
 IP layer: routing decision                        |
      |                                       netfilter PREROUTING (raw, conntrack, DNAT)
 netfilter OUTPUT / POSTROUTING                    |
  (conntrack, SNAT/masquerade)                routing decision
      |                                        /            \
 qdisc (queueing: fq_codel, fq)          local?            forward?
      |                                    |                  |
 driver -> NIC TX ring                 netfilter INPUT    netfilter FORWARD
      |                                    |                  |
   on the wire                         TCP/UDP -> socket   POSTROUTING -> qdisc -> NIC
                                        receive buffer
                                             |
                                       application: read()/epoll
```

Netfilter hook order for a **forwarded** packet: PREROUTING → FORWARD → POSTROUTING. For **locally generated** traffic: OUTPUT → POSTROUTING. For **locally delivered**: PREROUTING → INPUT.

### 3.2 IP and routing

- **Interface** has addresses; **route table** maps destination prefixes to next hops/interfaces; **ARP/NDP** maps next-hop IP to MAC on the local link.
- Longest-prefix match (see §2.3). Policy routing (`ip rule`) allows multiple tables chosen by source, mark, etc. Kubernetes CNIs and cloud multi-NIC setups use this.
- `net.ipv4.ip_forward=1` makes Linux a router. Without it the box drops transit packets.
- `rp_filter` (reverse path filtering) drops packets whose source would not be routed back out the same interface. A classic cause of "packets arrive but are silently dropped" in asymmetric routing.
- **MTU:** typical Ethernet 1500 bytes. Overlays add headers (VXLAN ≈ 50 bytes, IPsec, WireGuard), so inner MTU must shrink. Symptom of MTU mismatch: small requests work, large responses hang (PMTUD blackhole). Check `ip link`, test `ping -M do -s 1472 host`.

### 3.3 TCP in depth

**Handshake and states**

```
 Client                     Server
   | ---- SYN ---------------> |   server: SYN_RECV (SYN queue / half-open)
   | <--- SYN+ACK ------------ |
   | ---- ACK ---------------> |   connection moves to ACCEPT QUEUE; ESTABLISHED
   |                           |   app calls accept() to take it off the queue
   |  ... data ...             |
   | ---- FIN ---------------> |   closer enters FIN_WAIT -> TIME_WAIT (60s on Linux)
   | <--- ACK / FIN ---------- |
   | ---- ACK ---------------> |
```

**Two queues on a listening socket** (a very common production bug):

```
 incoming SYN --> [ SYN queue: tcp_max_syn_backlog ] --handshake done--> [ ACCEPT queue: min(listen(backlog), net.core.somaxconn) ]
                                                                               |
                                                                      app accept() drains it
```
If the application is slow to `accept()`, the accept queue fills, and the kernel **drops** the final ACK or new SYNs. Clients see timeouts/retransmits (1s, 3s, 7s... SYN retry) even though the server CPU is idle. Evidence: `nstat -az TcpExtListenOverflows TcpExtListenDrops`, and `ss -ltn` (Recv-Q near Send-Q on a LISTEN socket means the queue is full).

**TIME_WAIT:** the side that closes first keeps the 4-tuple for 60 s to absorb stray packets. It is *not a leak*, but with many short outbound connections to the same destination you can run out of **ephemeral ports** (default range `32768-60999`, about 28k ports). A connection is identified by `(src IP, src port, dst IP, dst port)`; exhaustion is per destination. Fixes: connection pooling/keep-alive (best), widen `ip_local_port_range`, use `tcp_tw_reuse` for outbound, spread across more source IPs. Do not blindly enable old recycle/timestamp tricks.

**Reliability and flow control:** sequence numbers and ACKs; retransmission via RTO (minimum ≈200 ms) and fast retransmit (3 duplicate ACKs); receive window limits data in flight (window scaling for big pipes).

**Congestion control:** the sender's `cwnd` grows (slow start, then congestion avoidance) and shrinks on loss. Linux defaults to CUBIC (loss-based); BBR (model-based) can help on lossy/long links. Bandwidth-delay product = bandwidth × RTT = how much data must be in flight to fill a pipe.

**Latency gotchas:** Nagle's algorithm + delayed ACK can add ~40 ms (set `TCP_NODELAY` for request/response protocols); keepalive defaults are 2 hours (too long to detect dead peers; set app-level or lower keepalive); half-open connections after a peer crashed or a NAT dropped state.

**Timeout types you must distinguish:** connect timeout, TLS handshake timeout, request/response (read) timeout, idle timeout, overall deadline. A missing timeout is the most common AI-generated bug in network code.

### 3.4 UDP and DNS

- UDP: no connection, no retransmit, no ordering; used for DNS, QUIC/HTTP-3, syslog, metrics, VoIP. Applications must handle loss.
- **DNS resolution path:** app → stub resolver (`/etc/resolv.conf`, `nsswitch.conf`) → recursive resolver → root/TLD/authoritative. Cached by TTL. Uses UDP 53, falls back to TCP for large answers.
- Failure modes: stale TTL after failover, negative caching, `search` domains plus `ndots` multiplying queries (very visible in Kubernetes, §5), resolver single point of failure, DNS over a saturated conntrack table dropping UDP.
- Many "network" outages are DNS. Always test `dig name` and `dig @resolver name` separately.

### 3.5 TLS

- TLS 1.3: 1 round trip to establish (0-RTT optional/risky for replays). Steps: ClientHello (with SNI) → ServerHello + cert → key agreement → encrypted application data.
- **mTLS:** both sides present certificates (service-to-service identity).
- Review points: certificate expiry and rotation automation, verifying the hostname (never "skip verify"), minimum TLS version, who terminates TLS (edge vs LB vs sidecar vs app), SNI-based routing, session resumption, OCSP/CRL behavior.
- Most "random handshake failures" are expired/incorrect certs, wrong SNI, mismatched cipher/min version, or a middlebox.

### 3.6 Sockets and I/O models

```
 blocking threads   : 1 thread per connection. Simple, expensive at 10k+ connections.
 non-blocking+epoll : one thread watches many fds; kernel notifies readiness.
                      Level-triggered (re-notify until drained) vs edge-triggered (once).
 io_uring           : async submission/completion rings; fewer syscalls.
```
- **epoll** is what Nginx, Node.js (libuv), Tokio (via mio) and Go's runtime netpoller sit on. A goroutine or async task "blocking" on a socket really parks while epoll waits.
- Limits: file descriptor limit (`ulimit -n`, `fs.file-max`), `somaxconn`, memory for socket buffers (`rmem`/`wmem`), ephemeral ports.
- **Backpressure** originates here: a full send buffer makes `write` block or return `EAGAIN`; unbounded buffering above it just moves the memory problem.

### 3.7 Netfilter, iptables/nftables and connection tracking

- **netfilter** = kernel hooks; **nftables** (modern) and **iptables** (legacy front end) are rule languages on top. Tables/chains: filter, nat, mangle, raw.
- **Connection tracking (conntrack):** kernel remembers each flow (state NEW, ESTABLISHED, RELATED, INVALID) so replies are matched and NAT is consistent. The table has a max (`net.netfilter.nf_conntrack_max`). **When full: `nf_conntrack: table full, dropping packet` in `dmesg`**, new connections fail while CPU and memory look normal. Check `conntrack -S`, `cat /proc/sys/net/netfilter/nf_conntrack_count`.
- **NAT:**
  - DNAT (rewrite destination) happens in PREROUTING/OUTPUT (used by Kubernetes Services and port forwards).
  - SNAT/MASQUERADE (rewrite source) in POSTROUTING (used for private subnets reaching the internet).
- Firewall review rules: default-deny inbound; allow established/related; **never test a remote firewall change without a rollback timer** (`at`/`systemd-run` to flush rules in 5 minutes) or you lock yourself out.

```
 Example nftables (simplified, inbound):
 table inet filter {
   chain input {
     type filter hook input priority 0; policy drop;
     ct state established,related accept
     iif lo accept
     tcp dport 22 ip saddr 10.48.0.0/16 accept   # SSH only from VPN pool
     tcp dport { 80, 443 } accept
   }
 }
```

### 3.8 Network namespaces, veth, bridges (how containers get networks)

A **network namespace** is an isolated copy of the network stack (interfaces, routes, iptables, sockets). Containers are processes in their own netns. A **veth pair** is a virtual cable: one end in the container, one end on the host. A **bridge** is a virtual switch joining the host-side ends.

```
 HOST
 +--------------------------------------------------------------+
 |  netns "red"          netns "blue"                           |
 |  +-----------+        +-----------+                          |
 |  | eth0      |        | eth0      |                          |
 |  | 10.9.0.2  |        | 10.9.0.3  |                          |
 |  +-----+-----+        +-----+-----+                          |
 |        |  veth pair         |  veth pair                     |
 |  +-----+--------------------+------+                         |
 |  |  bridge br0   10.9.0.1/24       |  <- host's gateway IP   |
 |  +---------------+-----------------+                         |
 |                  | routing + NAT (MASQUERADE) via eth0       |
 |             +----+----+                                      |
 |             |  eth0   | 10.20.10.37  (real NIC)               |
 +-------------+----+----+---------------------------------------+
                    |
                 network
```

**Lab (run as root on a Linux VM; this teaches you exactly what Docker/Kubernetes automate):**

```bash
ip netns add red;  ip netns add blue
ip link add br0 type bridge;  ip addr add 10.9.0.1/24 dev br0;  ip link set br0 up
for c in red blue; do
  ip link add veth-$c type veth peer name veth-$c-br
  ip link set veth-$c netns $c
  ip link set veth-$c-br master br0;  ip link set veth-$c-br up
done
ip netns exec red  ip addr add 10.9.0.2/24 dev veth-red;  ip netns exec red  ip link set veth-red up
ip netns exec blue ip addr add 10.9.0.3/24 dev veth-blue; ip netns exec blue ip link set veth-blue up
ip netns exec red ping -c1 10.9.0.3                       # works via the bridge
# internet access: give them a default route and NAT
ip netns exec red ip route add default via 10.9.0.1
sysctl -w net.ipv4.ip_forward=1
nft add table ip nat
nft 'add chain ip nat post { type nat hook postrouting priority 100; }'
nft add rule ip nat post ip saddr 10.9.0.0/24 masquerade
```
Now try: create an overlap on purpose (`ip route add 10.9.0.0/24 dev lo` in a netns) and use `ip route get` to see the hijack. Fill conntrack deliberately with a small max and watch drops.

### 3.9 Queues and qdisc

Between IP and NIC sits a **queueing discipline** (default `fq_codel` on many systems) that schedules packets and fights bufferbloat. `tc -s qdisc show` shows drops/backlog. Latency under load is dominated by queue depth, not link speed.

### 3.10 eBPF and XDP basics

- **eBPF:** verified, sandboxed programs loaded into the kernel and attached to hooks (XDP, tc, cgroup sockets, kprobes, tracepoints). Maps share state with user space.
- **XDP:** runs at the driver before an `sk_buff` is allocated. Actions: `XDP_PASS`, `XDP_DROP`, `XDP_TX`, `XDP_REDIRECT`. Used for DDoS drop, L4 load balancing (e.g. Katran), and CNI fast paths.
- **Why you care:** Cilium replaces kube-proxy and iptables with eBPF; observability tools (bpftrace, Hubble, Pixie) use it to see packets and syscalls with low overhead.
- eBPF programs are typically written in restricted C (or Rust via Aya) with a Go/Rust/C control plane in user space.

### 3.11 sysctls (review with suspicion)

Common legitimate ones: `net.core.somaxconn`, `net.ipv4.tcp_max_syn_backlog`, `net.ipv4.ip_local_port_range`, `net.netfilter.nf_conntrack_max`, `net.ipv4.tcp_tw_reuse`, `net.ipv4.tcp_keepalive_*`, `net.core.rmem_max/wmem_max`. AI often pastes a block of "high-performance tuning" sysctls from old blog posts. Rule: **every sysctl change needs a measured symptom, a before/after metric and a rollback.** Unexplained tuning is a review rejection.

### 3.12 Linux tool map

| Question | Tool |
|---|---|
| What sockets/states/queues exist? | `ss -tanp`, `ss -s`, `ss -ltn` |
| Addresses, routes, ARP, namespaces? | `ip addr`, `ip route`, `ip route get`, `ip neigh`, `ip netns` |
| What is on the wire? | `tcpdump -ni any host X and port Y -w cap.pcap` (+ Wireshark) |
| Firewall/NAT rules and flows? | `nft list ruleset`, `conntrack -L`, `conntrack -S` |
| Drops, ring buffers, offloads? | `ethtool -S eth0`, `ethtool -g/-k eth0`, `nstat -az`, `/proc/net/softnet_stat` |
| Who is using the network? | `iftop`, `nethogs`, `bpftrace`, `perf` |
| DNS? | `dig`, `resolvectl` |
| Path/latency/MTU? | `mtr`, `traceroute`, `ping -M do -s N` |

### 3.13 What kernel-level development additionally needs

To *develop in* the kernel networking subsystem you need C, `sk_buff`, NAPI, kernel locking, RCU, and the netdev mailing-list patch process. Rust support in the kernel is arriving gradually (for example network PHY drivers and netlink-related work), but C remains the primary language. For almost every infrastructure role, you do **not** need that depth; you need to *read* the behavior described above.

---

## 4. Cloud networking

(AWS terminology shown; GCP and Azure have equivalents. GCP VPCs are global and subnets regional; Azure uses VNets.)

### 4.1 Building blocks

```
 REGION
 +---------------------------------------------------------------------+
 | VPC 10.16.0.0/16                                                    |
 |                                                                     |
 |  AZ-a                         AZ-b                         AZ-c      |
 | +------------------+  +------------------+  +------------------+    |
 | | public 10.16.0/24|  | public 10.16.1/24|  | public 10.16.2/24|    |
 | |  ALB node, NATgw |  |  ALB node, NATgw |  |  ALB node, NATgw |    |
 | +------------------+  +------------------+  +------------------+    |
 | +------------------+  +------------------+  +------------------+    |
 | | app 10.16.16/20  |  | app 10.16.32/20  |  | app 10.16.48/20  |    |
 | |  k8s nodes/pods  |  |  k8s nodes/pods  |  |  k8s nodes/pods  |    |
 | +------------------+  +------------------+  +------------------+    |
 | +------------------+  +------------------+  +------------------+    |
 | | data 10.16.64/24 |  | data 10.16.65/24 |  | data 10.16.66/24 |    |
 | |  DB primary      |  |  DB replica      |  |  DB replica      |    |
 | +------------------+  +------------------+  +------------------+    |
 |                                                                     |
 |  Route tables:                                                      |
 |   public : 10.16.0.0/16 local ; 0.0.0.0/0 -> IGW                    |
 |   app-a  : 10.16.0.0/16 local ; 0.0.0.0/0 -> NATgw-a ; S3 -> vpce   |
 |   data   : 10.16.0.0/16 local ; (no default route)                  |
 +---------------------------------------------------------------------+
```

- **VPC**: your private network with one or more CIDRs. **Subnet**: slice of the VPC tied to one AZ. A "public" subnet is simply one whose route table sends `0.0.0.0/0` to an Internet Gateway (and whose instances have public IPs).
- **Route table**: longest prefix match; the `local` route covers the VPC CIDR.
- **Security Group (SG):** *stateful*, attached to ENIs/instances, allow-rules only, can reference other SGs (best practice: allow "from SG of the app tier" instead of CIDRs). **Network ACL (NACL):** *stateless*, per-subnet, allow and deny, numbered rules; you must allow return traffic including ephemeral ports. Most designs rely on SGs and keep NACLs coarse.
- **Internet Gateway:** two-way internet access for public IPs. **NAT Gateway:** outbound-only internet for private subnets; it is **AZ-scoped** (one per AZ for resilience), has a port-allocation limit per destination (roughly tens of thousands of simultaneous connections to one destination IP), and bills per hour **and per GB processed**.
- **VPC endpoints:** *Gateway endpoints* (S3, DynamoDB; free, route-table based) and *Interface endpoints / PrivateLink* (ENI with a private IP in your subnet, billed per hour and GB). They keep traffic off NAT and the internet.
- **Peering:** one-to-one, non-transitive, no overlapping CIDRs. **Transit Gateway:** hub for many VPCs/VPNs, route-table controlled. **VPN / Direct Connect:** link to on-prem. **PrivateLink:** service-level exposure, overlap-tolerant.
- **Load balancers:**

| Type | Layer | Strengths | Gotchas |
|---|---|---|---|
| NLB | L4 (TCP/UDP/TLS) | very high throughput, static IPs, preserves client IP | no HTTP routing; health checks are TCP-level by default |
| ALB | L7 (HTTP/HTTPS/gRPC) | host/path routing, auth, WAF | idle timeout (default 60 s): if your app's keep-alive timeout is shorter, you get sporadic 502s; set app keep-alive **longer** than LB idle timeout |
| Gateway LB | L3 | inline appliances | niche |

- **Health checks and draining:** deregistration delay lets in-flight requests finish. A deploy that kills pods before the LB stops sending them traffic causes 5xx bursts.
- **Cross-AZ traffic costs money** and adds latency; designs that blindly spread chatty calls across AZs create surprise bills. Zone-aware routing reduces this.
- **DNS:** private hosted zones, split-horizon, resolver endpoints for hybrid DNS.
- **IPv6 / dual stack:** egress-only internet gateway; avoids NAT and address planning pain.

### 4.2 Infrastructure as code (Terraform) review points

- `terraform plan` shows *what will change*, not *whether the design is right*. Read it as a diff of reality.
- Red flags: SG ingress `0.0.0.0/0` on non-public ports (22, 3306, 5432, 6379, 9200), default VPC use, single NAT for a multi-AZ prod, hard-coded AMI/IDs, no remote state locking, overlapping CIDRs (§2), missing `prevent_destroy` on stateful resources, secrets in state or variables, modules pinned to `latest`.

```hcl
# BAD (typical AI output)
resource "aws_security_group_rule" "db" {
  type = "ingress"; from_port = 5432; to_port = 5432; protocol = "tcp"
  cidr_blocks = ["0.0.0.0/0"]
  security_group_id = aws_security_group.db.id
}
# GOOD
resource "aws_security_group_rule" "db_from_app" {
  type = "ingress"; from_port = 5432; to_port = 5432; protocol = "tcp"
  source_security_group_id = aws_security_group.app.id
  security_group_id        = aws_security_group.db.id
}
```

### 4.3 Cloud-networking review checklist

- [ ] CIDRs unique across org (including future peers); documented in IPAM
- [ ] Subnets per AZ and tier, sized for growth, consistent layout
- [ ] Nothing in data tier has a route to the internet
- [ ] One NAT per AZ (or documented tradeoff); endpoints used for S3/DynamoDB/ECR/etc.
- [ ] SGs reference SGs, not broad CIDRs; no `0.0.0.0/0` on admin/data ports
- [ ] LB idle timeouts vs app keep-alive; health-check path is meaningful
- [ ] Cross-AZ traffic and NAT data-processing cost estimated
- [ ] Flow logs enabled; alarms on NAT port allocation errors
- [ ] Failure of one AZ keeps the system serving

---

## 5. Kubernetes networking

### 5.1 The model

Kubernetes requires: every pod gets its own IP; pods can reach every other pod **without NAT**; nodes can reach pods. A **CNI plugin** implements this on each node.

```
 NODE 1 (10.16.16.10)                      NODE 2 (10.16.32.20)
 +--------------------------------+        +--------------------------------+
 | Pod A 10.244.1.5  Pod B .6     |        | Pod C 10.244.2.7               |
 |   |eth0     |eth0              |        |   |eth0                        |
 |  veth      veth                |        |  veth                          |
 |   +--cni0 bridge/eBPF----+     |        |   +--cni0 bridge/eBPF--+       |
 |          |                     |        |          |                     |
 |   route: 10.244.2.0/24 via     |        |   route: 10.244.1.0/24 via     |
 |          10.16.32.20 (or       |        |          10.16.16.10 (or       |
 |          VXLAN/IPIP tunnel)    |        |          VXLAN/IPIP tunnel)    |
 |        eth0 10.16.16.10        |        |        eth0 10.16.32.20        |
 +----------------+---------------+        +----------------+---------------+
                  |        VPC / underlay network           |
                  +-----------------------------------------+
```

Three **CNI styles:**
1. **Overlay (VXLAN/Geneve/IP-in-IP):** pods use a private pod CIDR, packets are encapsulated between nodes. Easy anywhere; lower MTU, extra CPU, pod IPs invisible to the VPC.
2. **Routed (BGP / cloud routes):** pod CIDRs are advertised to the network (Calico BGP). No encapsulation; needs router cooperation.
3. **VPC-native:** pods get real VPC IPs (AWS VPC CNI, GKE VPC-native, Azure CNI). Pods are directly addressable by the VPC; consumes subnet IPs; needs careful subnet sizing (overlap and exhaustion issues from §2).

### 5.2 Services: stable virtual IPs

Pods are ephemeral; a **Service** gives a stable name and virtual IP (ClusterIP) in the Service CIDR. That VIP exists *nowhere on an interface*; it is rewritten (DNAT) to a healthy pod IP chosen from **EndpointSlices**.

```
 client pod --> 10.96.12.34:80  (Service ClusterIP)
                    |
          [ kube-proxy rules: iptables / nftables / IPVS ]   or   [ eBPF (Cilium) ]
                    |   pick one backend (random/round-robin, per-connection)
                    v
          DNAT to 10.244.2.7:8080 (a Pod)  -> via CNI -> destination pod
          conntrack remembers the mapping so replies are un-NATed
```

Service types:
- **ClusterIP:** internal only.
- **NodePort:** opens a port (30000-32767) on every node.
- **LoadBalancer:** asks the cloud to create an external LB pointing at nodes or pods.
- **Headless (`clusterIP: None`):** DNS returns pod IPs directly (StatefulSets, client-side balancing).
- **ExternalName:** CNAME.
- `externalTrafficPolicy: Local` preserves client IP and avoids an extra hop but can create imbalanced load.

Consequences worth internalizing: Service load balancing is **per connection**, so long-lived HTTP/2 or gRPC connections stick to one pod (use client-side LB, a mesh, or L7 proxy); conntrack and iptables scale poorly with huge Service counts (eBPF mode helps).

### 5.3 DNS in Kubernetes

CoreDNS answers `service.namespace.svc.cluster.local`. Pods get `search` domains and `ndots:5`, so an external name like `api.bank.com` (2 dots < 5) is first tried with each search suffix: several wasted queries (and NXDOMAIN responses) before the real one. Mitigations: use a trailing dot (`api.bank.com.`), lower `ndots`, NodeLocal DNSCache. Very commonly the hidden cause of latency and DNS load.

### 5.4 NetworkPolicy

Default is **allow all** between pods. A NetworkPolicy selects pods and restricts ingress/egress, but **only works if your CNI enforces it**. Typical baseline: default-deny in each namespace, then allow explicit flows (and remember to allow DNS egress).

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata: { name: payment-allow-order, namespace: shop }
spec:
  podSelector: { matchLabels: { app: payment } }
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector: { matchLabels: { app: order } }
      ports: [ { protocol: TCP, port: 8080 } ]
```

### 5.5 North-south traffic: Gateway API vs Ingress

```
 Internet -> Cloud LB -> [ Gateway / ingress controller pods (Envoy, NGINX...) ]
                              | routes by host/path/header (HTTPRoute)
                              v
                          Service -> pods
```
- **Gateway API** (`GatewayClass`, `Gateway`, `HTTPRoute`, `GRPCRoute`, `TCPRoute`...) is the current Kubernetes-recommended model: role-oriented (platform team owns Gateway, app teams own routes), more expressive and portable.
- The older **Ingress** resource is frozen in features. The widely used **Ingress NGINX** controller's maintenance was announced to end in March 2026, so AI suggestions that default to it are stale. Check the current project status and migrate to Gateway API with a maintained implementation (Envoy Gateway, Cilium, Istio, NGINX Gateway Fabric, cloud vendors').
- Always confirm against the Kubernetes docs and your version, because this ecosystem changes quickly.

### 5.6 Service mesh (optional layer)

A mesh gives mTLS, retries/timeouts, traffic shifting and telemetry without app changes. Sidecar model: an Envoy-like proxy beside every pod. Newer "ambient"/node-proxy models reduce overhead. Costs: complexity, latency, resource use, another thing that can misconfigure retries. Remember: mesh retries stack on top of app retries (see §11).

### 5.7 Graceful shutdown and rollout (the classic 502 source)

```
 1. Pod marked Terminating
 2. In parallel: (a) EndpointSlice removal propagates to proxies/LBs  (takes time)
                 (b) SIGTERM sent to the container
 3. If app exits immediately, requests still being routed to it fail.
 Fix: preStop sleep (few seconds) -> stop accepting new -> drain in-flight -> exit
      set terminationGracePeriodSeconds > drain time; readiness probe fails first.
```
In Go: `http.Server.Shutdown(ctx)`. In Rust/Tokio: graceful shutdown signal on axum/hyper. Verify the AI code actually does this.

### 5.8 Kubernetes network review checklist

- [ ] Node/VPC, pod, Service CIDRs mutually disjoint and disjoint from on-prem/peers (§2)
- [ ] Enough IPs per subnet for max pods (VPC-native CNI)
- [ ] CNI supports NetworkPolicy; default-deny baseline exists; DNS egress allowed
- [ ] Gateway API (or a maintained controller), not a retired one
- [ ] Readiness/liveness/startup probes correct; graceful shutdown implemented
- [ ] Long-lived connections (gRPC) balanced properly
- [ ] `ndots`/DNS load considered; resource requests/limits set (CPU throttling looks like network latency)
- [ ] PodDisruptionBudgets, topology spread across AZs

---

## 6. Microservices (distributed behavior)

### 6.1 Service boundaries (and when not to)

Split by **business capability and data ownership**, not by technical layer or team politics. A microservice must own its data; a shared database makes it a distributed monolith (changes to schema break everyone, no independent deploys). A **modular monolith** is often better until you have real scaling, team-independence or fault-isolation needs. Every network call replaces a function call with latency, partial failure and versioning cost.

### 6.2 Communication styles

```
 SYNC (request/response)         ASYNC (events/queues)
 HTTP/REST, gRPC                 Kafka, SQS/SNS, RabbitMQ, NATS
 + simple, immediate result      + decouples in time, absorbs bursts, retryable
 - caller blocked, failures      - eventual consistency, ordering/duplicates,
   cascade, tight coupling         harder to debug
```
Rule of thumb: use sync for queries needing an immediate answer; use async for commands and events where eventual completion is fine. Long chains of synchronous calls multiply latency and failure probability (availability of chain = product of availabilities: 99.9% × 4 hops ≈ 99.6%).

### 6.3 The distributed-systems failure list

**Timeouts.** Every remote call needs a timeout and a **deadline propagated downstream** (gRPC deadlines, Go `context`). Downstream timeouts must be *shorter* than upstream ones, or you do work no one is waiting for.

**Retries.** Retry only **idempotent or idempotency-keyed** operations and only on retryable errors (timeouts, 503, connection reset; not 400/401/404). Use exponential backoff **with jitter**:

```
 sleep = random(0, min(cap, base * 2^attempt))        # "full jitter"
```
Cap the retry count, and use a **retry budget** (e.g. retries ≤ 10% of requests) to prevent storms. **Retry at one layer only** (usually the edge/client closest to the user); if every layer retries, load multiplies (see §11).

**Idempotency.** An operation is idempotent if repeating it has the same effect as doing it once. For non-idempotent actions (charge, send email) the client sends an **idempotency key**; the server stores `(key, request hash, result)` under a unique constraint and returns the stored result on duplicates.

```
 POST /payments   Idempotency-Key: 7f3a...   {amount: 500, order: 42}
   server: INSERT key (unique). If conflict -> return the stored response.
```

**Circuit breaker.** States: Closed (normal) → Open (fail fast after threshold) → Half-open (probe) → Closed. Prevents hammering a sick dependency and frees threads/connections.

**Bulkheads.** Separate pools/queues per dependency so one slow dependency cannot exhaust all threads or connections.

**Backpressure and load shedding.** Bounded queues, concurrency limits, `429`/`503` with `Retry-After`, drop low-priority work early. An unbounded queue is a delayed outage. Little's Law: `in-flight = arrival rate × latency`; when latency rises 10x, in-flight work rises 10x unless you cap it.

**Metastable failures.** Retries plus overload keep a system broken even after the trigger disappears. Break the loop with load shedding, budgets and circuit breakers.

### 6.4 Data consistency across services

No cross-service ACID transaction (2PC is rarely appropriate). Patterns:

**Outbox pattern** (write DB + publish event safely):

```
 BEGIN;
   UPDATE orders SET status='PAID' WHERE id=42;
   INSERT INTO outbox(event_type, payload) VALUES ('OrderPaid', '{...}');
 COMMIT;                              <- atomic: both or neither
 relay process: read outbox rows -> publish to broker -> mark sent
 delivery is AT-LEAST-ONCE => consumers must be idempotent (dedupe by event id)
```
Dual write (write DB, then publish, no outbox) loses events or phantoms when one step fails: a top AI-code bug.

**Saga** (long-running business transaction as local transactions + compensations):

```
 Orchestration:   Orchestrator -> reserve stock -> charge payment -> create shipment
                       failure at payment? -> compensate: release stock
 Choreography:    each service reacts to events and emits next events (harder to see the whole flow)
```
Compensations must be idempotent and may themselves fail, so design retry/alerting for them.

**Eventual consistency:** reads may be stale; define what staleness is acceptable (read-your-writes, monotonic reads). **CQRS/event sourcing** exist but add heavy complexity; use only with clear need.

**Ordering and duplicates:** brokers give per-partition ordering, at-least-once delivery. "Exactly once" is really "at-least-once + idempotent processing" end to end.

### 6.5 Observability

- **Logs** (structured JSON, correlation ID), **metrics** (RED for services: Rate, Errors, Duration; USE for resources: Utilization, Saturation, Errors), **traces** (W3C `traceparent` propagated across hops; OpenTelemetry).
- Define **SLIs/SLOs** and alert on symptoms (error budget burn), not every cause.
- Without trace propagation you cannot see a retry storm's shape; with it you can count attempts per hop.

### 6.6 API design and versioning

Backward-compatible changes (add optional fields), versioned contracts (protobuf/OpenAPI), consumer-driven contract tests, deprecation process, pagination, rate limiting, authn/authz at every hop (zero trust: network location is not identity).

### 6.7 Microservices review checklist

- [ ] Each service owns its data; no shared DB
- [ ] Timeouts on every call with deadline propagation; connect/read timeouts distinct
- [ ] Retries: single layer, backoff+jitter, budget, only idempotent or keyed calls
- [ ] Idempotency keys for money/side effects; dedupe store with unique constraint
- [ ] Circuit breaker/bulkhead/concurrency limits for each dependency
- [ ] Outbox or equivalent for "DB + message"; consumers idempotent
- [ ] Sagas have compensations and failure handling
- [ ] Trace/log correlation; dashboards for RED; alerts on SLO burn
- [ ] Graceful shutdown; health checks reflect real readiness

---

## 7. The "etc.": the other pillars

### 7.1 Databases

- **ACID & isolation:** read committed, repeatable read, snapshot, serializable; anomalies (lost update, write skew, phantom). The Rust `transfer` bug in §8.4 is an application-level lost update; in a DB the fix is a transaction with row locks (`SELECT ... FOR UPDATE`) or a conditional `UPDATE ... WHERE balance >= x`, plus constraints (`CHECK (balance >= 0)`).
- **Indexes, query plans (`EXPLAIN ANALYZE`), N+1 queries, pagination.**
- **Connection pools:** pool size × number of pods must stay under DB `max_connections`; use a pooler (PgBouncer). Pool exhaustion looks like network timeouts.
- **Replication:** async lag (stale reads), failover, split-brain; backups and **tested** restores; schema migrations that are backward compatible (expand → migrate → contract).
- **Choosing stores:** relational by default; key-value/cache (Redis) with TTL and stampede protection; document, wide-column, search, time-series, queue as needs dictate.

### 7.2 Distributed systems theory you actually use

- Partial failure and unreliable networks; no global clock (use logical/hybrid clocks, never trust wall-clock ordering across machines).
- **Consensus** (Raft/Paxos) for leader election and replicated state (etcd, Consul, Kafka KRaft); needs a majority quorum (3 nodes tolerate 1 failure, 5 tolerate 2).
- **CAP/PACELC:** during partitions you choose consistency or availability; otherwise latency vs consistency.
- Sharding, consistent hashing, replication factor, hot keys, rebalancing.
- Rate limiting (token bucket, leaky bucket), leader leases, fencing tokens (prevent a stale leader from writing).

### 7.3 Security

- Threat modeling (who, what asset, how); least privilege IAM; short-lived credentials/workload identity instead of static keys; secret management (never in git, images or Terraform state in plaintext).
- AuthN (OIDC/OAuth2/JWT validation: signature, `iss`, `aud`, `exp`) and AuthZ (RBAC/ABAC) at each service.
- Input validation, SQL injection, SSRF (a server fetching user-supplied URLs can hit `169.254.169.254` metadata: block it), deserialization, dependency/supply-chain risk (**verify every package an AI suggests exists and is trustworthy; slopsquatting is real**).
- Network: segmentation, default-deny, mTLS, WAF, DDoS protection, logging and audit.

### 7.4 Containers

A container = a process with namespaces (pid, net, mnt, uts, ipc, user), cgroups (CPU/memory limits) and a layered filesystem image. Not a VM; shares the host kernel. Review: run as non-root, read-only root FS, minimal base image (distroless/scratch), pinned digests, no secrets in layers, memory limits aligned with the runtime (Go `GOMEMLIMIT`, JVM flags), CPU throttling from low limits looking like latency.

### 7.5 CI/CD

Pipelines: build → test → scan (SAST, dependency, container, IaC) → sign → deploy (canary/blue-green/rolling) → verify → rollback. GitOps (Argo CD/Flux). Review: pinned actions/deps, least-privilege pipeline credentials, migrations separate from code rollout, automated rollback on SLO breach.

### 7.6 Reliability engineering

SLOs and error budgets, capacity planning, load and chaos testing, runbooks, blameless postmortems, multi-AZ then multi-region (with data-consistency costs), disaster recovery objectives (RPO/RTO) that are actually tested.

---

## 8. Rust

### 8.1 Why Rust matters in this stack

- **Memory safety without a garbage collector:** safe Rust rules out use-after-free, double free, buffer overflows and **data races** at compile time. That is why it is attractive for exactly the layers that parse untrusted network bytes: proxies, protocol parsers, data planes, agents, kernel-adjacent code.
- **Predictable performance:** no GC pauses, fine control of allocation, zero-cost abstractions. Good for tail latency in proxies and data paths.
- **Strong types as design tools:** make invalid states unrepresentable.
- **What it does not protect:** wrong business logic, deadlocks, higher-level race conditions (check-then-act across locks), panics, resource leaks via logic, bad design, and bugs inside `unsafe`.

### 8.2 What to learn (and why each item matters for review)

1. **Core language:** ownership, borrowing, slices, lifetimes; structs, enums, `match`, `Option`, `Result`, `?`; traits, generics, static (`impl Trait`/generics) vs dynamic (`dyn Trait`) dispatch; collections, iterators, closures; Cargo, crates, modules, features, editions.
2. **Memory and type design:** stack vs heap; cost of `clone` and allocation; `Box`, `Rc`, `Arc`, `RefCell`, `Mutex`, `RwLock`, and when each is justified; newtypes, typestate, enums to forbid invalid states.
3. **Concurrency and async:** `Send`/`Sync`, threads, channels, locks, atomics; `async/await` and Tokio; hazards: deadlock, **blocking inside async** (stalls the executor thread), cancellation (a dropped future stops mid-way), **holding a `std::sync::Mutex` guard across `.await`**.
4. **Architecture:** crate/module boundaries, trait-based interfaces, API design; error strategy (`thiserror` for libraries, `anyhow` for applications); transactions, retries, timeouts, backpressure, tracing, security.
5. **DSA and performance:** complexity, data structure choice, profiling (`perf`, flamegraph), benchmarking (`criterion`).
6. **Verification:** unit/integration/property tests (`proptest`), fuzzing (`cargo fuzz`), `clippy`, `rustfmt`, `cargo audit`/`cargo deny`, Miri, `loom` for concurrency models; verify that every crate an AI suggests exists, is maintained and is the one you think.
7. **`unsafe` and FFI:** enough to question every `unsafe` block: what invariant is it relying on, where is it documented, can safe code violate it?

Key ideas in small code:

```rust
// Ownership & borrowing: one owner, many shared OR one exclusive borrow
let mut v = vec![1, 2, 3];
let first = &v[0];       // shared borrow
// v.push(4);            // ERROR: cannot mutate while borrowed
println!("{first}");

// Make invalid states impossible
enum Conn { Disconnected, Connected { socket: Socket, since: Instant } }

// Errors as values
fn parse(s: &str) -> Result<u16, std::num::ParseIntError> { s.parse::<u16>() }
```

Async hazard:

```rust
// BAD: std Mutex guard held across .await -> not Send, can deadlock/stall
let g = state.lock().unwrap();
do_io(&g).await;               // guard still alive here
// GOOD: copy what you need, drop the guard, then await
let snapshot = { state.lock().unwrap().clone() };
do_io(&snapshot).await;
```

### 8.3 What to give the AI (specification)

Specify: data types; **invariants that must always hold**; error cases; concurrency model; performance limits; allowed crates; Rust edition/MSRV; required tests. Weak: "write a money transfer function". Strong: "Transfers must be atomic; the sum of all balances must never change; every failure returns a typed error; no panics on any input; self-transfers rejected; amounts are integer minor units; provide property tests for conservation."

### 8.4 Review exercise: AI-written `transfer` (with answers)

```rust
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Balances = Arc<Mutex<HashMap<String, u64>>>;

pub fn transfer(balances: &Balances, from: &str, to: &str, amount: u64) {
    let from_bal = *balances.lock().unwrap().get(from).unwrap();
    let to_bal = *balances.lock().unwrap().get(to).unwrap();

    if from_bal >= amount {
        balances.lock().unwrap().insert(from.to_string(), from_bal - amount);
        balances.lock().unwrap().insert(to.to_string(), to_bal + amount);
    }
}
```
It compiles; the compiler is satisfied because there is no memory-safety or data-race violation. These are the logic and design problems:

| # | Problem | Smallest trigger |
|---|---|---|
| 1 | **Check-then-act race / lost update.** Each `lock()` is a separate critical section, so state can change between read and write. Money is *created*. | alice=100. Thread A: alice→bob 100; thread B: alice→carol 100. Both read alice=100 and pass the check. A writes alice=0, bob=100; B writes alice=0, carol=100. Total went from 100 to 200. |
| 2 | **Missing account causes a panic** via `unwrap()` on `get`. | `transfer(&b, "ghost", "bob", 1)` |
| 3 | **Mutex poisoning cascade.** The temporary guard from `lock()` lives until the end of the statement, so the panic in #2 happens while the lock is held, **poisoning** the mutex. Every later `lock().unwrap()` panics: one bad request kills the whole service. | Call #2 once, then call any valid transfer. |
| 4 | **Integer overflow.** `to_bal + amount` panics in debug builds and **wraps silently in release** (unless overflow checks are on), destroying money. | `bob = u64::MAX`, `transfer(alice, bob, 1)` makes bob = 0. |
| 5 | **Self-transfer creates money.** Both reads see the same balance; the second insert overwrites the first. | alice=100, `transfer(alice, alice, 50)` leaves alice=150. |
| 6 | **Silent failure.** Insufficient funds returns `()`: caller cannot tell success from failure; no typed error. | `transfer(alice, bob, 1_000_000)` returns normally and nothing happened. |
| 7 | Minor: allocates two `String`s via `to_string()` per call; four lock acquisitions per call (contention); a single global lock serializes everything (fine for a demo, not for scale); no audit trail. | Any call. |

Watch out for "fix one, expose another": if you hold one lock guard (`let g = balances.lock().unwrap();`) and then call a helper that also locks, `std::sync::Mutex` is **not re-entrant** and you deadlock.

A fixed version:

```rust
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

type Balances = Arc<Mutex<HashMap<String, u64>>>;

#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    SameAccount,
    UnknownAccount(String),
    InsufficientFunds,
    Overflow,
}

pub fn transfer(
    balances: &Balances, from: &str, to: &str, amount: u64,
) -> Result<(), TransferError> {
    if from == to {
        return Err(TransferError::SameAccount);
    }
    // One critical section for the whole check-and-update.
    // Recovering from poison is safe HERE because we validate everything before
    // mutating, so a panic elsewhere cannot leave a half-applied transfer.
    let mut map = balances.lock().unwrap_or_else(PoisonError::into_inner);

    let from_bal = *map.get(from).ok_or_else(|| TransferError::UnknownAccount(from.to_owned()))?;
    let to_bal   = *map.get(to).ok_or_else(|| TransferError::UnknownAccount(to.to_owned()))?;

    let new_from = from_bal.checked_sub(amount).ok_or(TransferError::InsufficientFunds)?;
    let new_to   = to_bal.checked_add(amount).ok_or(TransferError::Overflow)?;

    // Both values computed and validated; now apply.
    map.insert(from.to_owned(), new_from);
    map.insert(to.to_owned(), new_to);
    Ok(())
}
```
Tests to require: property test that the sum of all balances is constant across random transfer sequences (single- and multi-threaded); error-case tests for each variant; a concurrency stress test (or `loom`). In production this lives in a **database transaction**, not an in-memory map; the Rust lesson is to recognise the same pattern there.

---

## 9. Go

### 9.1 Why Go matters in this stack

- Go is **the language of cloud infrastructure**: Kubernetes, Docker, containerd, etcd, Terraform, Prometheus, CoreDNS and many CNI plugins and operators are written in it. If you extend or debug that ecosystem you read Go.
- **Goroutines and channels** make highly concurrent network servers easy to write; the runtime multiplexes goroutines over OS threads and uses epoll under the hood. Compile times are fast, deployment is a single static binary, and the standard library has production-grade HTTP, TLS and context handling.
- Go is a **smaller language** than Rust, so less time on syntax, but the **compiler catches less**, so **your review matters more** (data races, nil, ignored errors, leaks all compile).

### 9.2 What to learn

1. **Core:** structs, methods, **value vs pointer receivers**, small interfaces, generics, packages and modules, `defer`, `panic`/`recover`, error wrapping with `errors.Is`/`errors.As`/`%w`.
2. **Memory and data behaviour:** slice length, capacity and **aliasing**; maps (not safe for concurrent writes); pointers; zero values; **nil traps**; escape analysis; the garbage collector (and `GOMEMLIMIT`, `GOGC`).
3. **Concurrency (go deepest here):** goroutines, channels (who closes?), `select`, `sync.Mutex`/`RWMutex`, `WaitGroup`, `sync/atomic`, `context` cancellation, `errgroup`, bounded concurrency, **goroutine leaks**.
4. **Architecture:** package boundaries, interfaces defined by the consumer, HTTP/gRPC servers and clients with timeouts, DB transactions and connection pools, retries, graceful shutdown, `log/slog`, metrics, security.
5. **DSA and performance:** complexity, benchmarks (`testing.B`), `pprof` (CPU, heap, goroutine, mutex, block profiles), `trace`.
6. **Verification:** table-driven tests, fuzzing (`go test -fuzz`), **`go test -race`**, `go vet`, `staticcheck`/`golangci-lint`, `govulncheck`.
7. **`unsafe` and cgo:** enough to question their use (cgo calls cost more and complicate builds).

Slice aliasing, the classic:

```go
a := []int{1, 2, 3, 4}
b := a[:2]            // len 2, cap 4, shares a's backing array
b = append(b, 99)     // fits in capacity -> overwrites a[2]
// a is now [1 2 99 4]
```
```
        +----+----+----+----+
        |  1 |  2 | 99 |  4 |    ONE shared backing array
        +----+----+----+----+
 a -->  [-------------------]  len 4
 b -->  [--------------]       len 3, cap 4
```

The nil-interface trap:

```go
func get() error {
    var e *MyErr = nil
    return e            // non-nil interface holding a nil pointer!
}
if get() != nil { /* TRUE: surprise */ }
```

Other review staples: `defer` inside a loop (runs at function end, not iteration end); `for ... range` copies values; closing a channel twice or sending on a closed channel panics; unbuffered channel sends block; `time.After` in loops allocates timers; `http.Client` without `Timeout`; not draining/closing `resp.Body`; `context` stored in structs; unrecovered panic in a goroutine crashes the whole process.

### 9.3 Review burden: Rust vs Go

| Risk | Safe Rust | Go |
|---|---|---|
| Data race | Rejected at compile time | Compiles; `-race` only detects races in code that actually ran |
| Missing value | `Option` forces handling | `nil` dereference panics |
| Ignored error | `#[must_use]` on `Result`: compiler warns | Can compile silently (linters like `errcheck` help) |
| Deadlock / wrong logic | Your job | Your job |
| Memory management | Ownership/borrowing | Garbage collector (pauses small, memory overhead) |
| Goroutine/task leaks | Possible (forgotten tasks) | Common and easy |

### 9.4 What to give the AI

State the Go version (and the `go` directive in `go.mod`; loop-variable semantics depend on it), who closes each channel, how **every** goroutine stops, the concurrency limit, the timeout and error rules, and the allowed dependencies. Newer releases add features and diagnostics (earlier notes mention generic methods and a goroutine-leak profile in recent versions); models may not know them, so **verify against the official release notes** for the version you use.

### 9.5 Review exercise: AI-written `FetchAll` (with answers)

```go
package fetch

import (
	"context"
	"sync"
)

type Fetcher func(ctx context.Context, id string) (int, error)

func FetchAll(ctx context.Context, ids []string, fetch Fetcher) (map[string]int, error) {
	results := map[string]int{}
	errs := make(chan error)
	var wg sync.WaitGroup

	for _, id := range ids {
		go func() {
			wg.Add(1)
			defer wg.Done()

			v, err := fetch(context.Background(), id)
			if err != nil {
				errs <- err
				return
			}
			results[id] = v
		}()
	}

	wg.Wait()

	select {
	case err := <-errs:
		return nil, err
	default:
		return results, nil
	}
}
```
It builds and `go vet` is quiet. Problems:

| # | Problem | Trigger |
|---|---|---|
| 1 | **`wg.Add(1)` inside the goroutine** races with `wg.Wait()`. Wait can see counter 0 and return before any goroutine registered. The function returns an **empty map and nil error** (wrong result, no panic). | Any non-empty `ids`; scheduling where main reaches `wg.Wait()` before goroutines start (very likely). |
| 2 | **Unbuffered `errs` + `wg.Wait()` before reading it = deadlock.** A failing goroutine blocks on `errs <- err`, never reaches `defer wg.Done()`, so `Wait` never returns. (Hidden by #1 until you fix #1: fixing one exposes another.) | After fixing #1, make one `fetch` return an error. Every failing goroutine leaks, and the caller hangs forever. |
| 3 | **Concurrent map write**: `results[id] = v` from many goroutines. Go's runtime detects this and crashes with `fatal error: concurrent map writes`, which **cannot be recovered**. | Two ids whose fetches succeed at about the same time. |
| 4 | **Ignores the caller's context:** `context.Background()` instead of `ctx`. Cancellation/timeouts/deadlines do not propagate; work continues after the caller gave up. | Call with a 1 s timeout against a fetcher taking 10 s. |
| 5 | **Unbounded concurrency:** one goroutine per id. Large inputs overwhelm the downstream service, file descriptors and memory. | `len(ids) = 1_000_000`. |
| 6 | **Poor error semantics:** only one error is ever observable; no fail-fast cancel of siblings after the first error; the `select`/`default` is racy and can miss an error that has not been sent yet; error carries no `id` context. | Several ids fail; the caller sees at most one, with no indication which id. |
| 7 | **Panics inside `fetch` crash the process** (a panic in a goroutine is not caught by the caller). | `fetch` indexes out of range for some id. |
| 8 | **Loop variable capture (pre-Go 1.22 bug):** `id` was a single variable shared by all iterations, so goroutines often saw the *last* id. | Module with `go 1.21` or lower in `go.mod`. |

**Bonus answer:** #8 is what used to be a bug and no longer is: since Go 1.22, each iteration gets its own copy of the loop variable, **if the module's `go` directive is 1.22 or higher**. Old modules keep old semantics.

Fixed version:

```go
package fetch

import (
	"context"
	"fmt"
	"sync"

	"golang.org/x/sync/errgroup"
)

type Fetcher func(ctx context.Context, id string) (int, error)

func FetchAll(ctx context.Context, ids []string, fetch Fetcher, limit int) (map[string]int, error) {
	g, ctx := errgroup.WithContext(ctx) // ctx is cancelled on first error
	g.SetLimit(limit)                   // bounded concurrency

	var mu sync.Mutex
	results := make(map[string]int, len(ids))

	for _, id := range ids {
		g.Go(func() error { // Go >= 1.22 per-iteration id; else add: id := id
			v, err := fetch(ctx, id) // propagate caller's ctx
			if err != nil {
				return fmt.Errorf("fetch %q: %w", id, err)
			}
			mu.Lock()
			results[id] = v
			mu.Unlock()
			return nil
		})
	}
	if err := g.Wait(); err != nil {
		return nil, err
	}
	return results, nil
}
```
Required checks: `go test -race` with concurrent cases; a test with a cancelled context; a goroutine-leak check (e.g. count goroutines before/after, or a leak-detection helper); a test for failing fetchers; a table-driven test over sizes, including empty input. Decide and document whether partial results should be returned on error.

---

## 10. Where Rust, Go and C actually sit in this stack

```
 LAYER                        TYPICAL IMPLEMENTATION LANGUAGES
 ---------------------------  ------------------------------------------------
 Kernel networking, drivers   C (primary). Rust arriving for some drivers.
 eBPF/XDP programs            Restricted C (also Rust via Aya). Control plane
                              in Go (cilium/ebpf, Cilium agent) or Rust.
 L4/L7 proxies, data planes   C (Nginx, HAProxy), C++ (Envoy), Rust (Linkerd2-
                              proxy, Cloudflare Pingora). Rust suits new
                              performance-critical, untrusted-input code.
 Kubernetes control plane     Go (kube-apiserver, scheduler, controllers, etcd,
                              kubelet, CoreDNS, most CNI/CSI plugins, operators)
 Service-mesh control planes  Go (e.g. Istio, Linkerd's control plane is Go,
                              its proxy is Rust)
 IaC / cloud tooling          Go (Terraform and providers, many CLIs)
 Observability                Go (Prometheus, many agents), plus Rust/C++ agents
 Application microservices    Go, Java/Kotlin, Python, TypeScript, Rust, C#
```

How to think about it:

- **Go is where you operate and extend the platform** and write most network services where developer speed, simple concurrency and operational uniformity matter. Its weakness: GC overhead/latency tails in extreme cases, fewer compile-time guarantees.
- **Rust is where you build the parts that must be both fast and safe**: proxies, parsers, agents, storage engines, anything exposed to hostile bytes. Its cost: steeper learning curve and slower iteration; async Rust has sharp edges.
- **C remains essential** for kernel work and legacy infrastructure; you need to read it, even if you do not write it.
- A good generalist ladder: learn TCP/IP and Linux first (language-independent), then Go for services and cloud tooling, then Rust for performance/safety-critical components, with C reading skills when you inspect kernel or proxy internals.
- In every language the review questions are the same: **limits, timeouts, cancellation, error handling, ownership of resources (who closes/stops this?), and invariants.** The language only changes which of these the compiler checks for you.

---

## 11. Reasoning exercise: the retry-storm chain (with answers)

AI built: `Gateway → Order → Payment → Bank`. Gateway, Order and Payment each make up to **3 attempts per call, immediately**, with **no idempotency key**.

```
 1 user click
   Gateway  --(3 attempts)--> Order
      each Order attempt --(3 attempts)--> Payment
         each Payment attempt --(3 attempts)--> Bank

 Worst case calls reaching Bank:   3 x 3 x 3 = 27
```

**Q1. How many calls reach Bank in the worst case for one click?**
**27.** Each layer multiplies: Gateway's 3 attempts × Order's 3 × Payment's 3. (Gateway makes 3 calls to Order; each of those can trigger 3 calls to Payment = 9; each of those can trigger 3 calls to Bank = 27.) Worse: when upstream times out and retries, the downstream work from the earlier attempt is often *still running*, so Bank is hit by both zombie and fresh requests. And because the retries are immediate (no backoff or jitter), many users produce synchronized waves that keep a recovering Bank down (a retry storm / metastable failure). If a mesh or HTTP client library also retries, the multiplier grows again.

**Q2. Payment times out waiting for Bank. Was the customer charged?**
**Unknown.** A timeout means "no answer", not "did not happen": the bank may have processed the charge and the response was lost. With retries and no idempotency key, **the customer may be charged up to several times**. Correct design:
1. Create a payment record with a **unique idempotency key** (client-supplied or derived from order id + attempt purpose) *before* calling Bank, in state `PENDING`.
2. Send the key to Bank (if the Bank API supports idempotency keys) so a retry returns the original result instead of charging again.
3. On timeout, do **not** assume failure: keep `PENDING`/`UNKNOWN`, then **query Bank by key** (or reconcile via webhook/statement) with backoff until resolved.
4. Tell the user "processing", not "failed"; let them retry safely (same key returns the same result).
5. Run a **reconciliation job** comparing internal records to Bank settlements; add compensation (refund) for duplicates.
6. Retry at **one** layer only (e.g. Payment → Bank, with backoff+jitter and a budget); other layers pass failures upward, propagating deadlines. Add a circuit breaker on Bank calls and a bounded concurrency limit.

**Q3. New connections to Bank start failing, but CPU and memory look normal. Which two places on the network path would you check, and how?**

1. **The client-side / NAT path: ephemeral-port, SNAT-port or conntrack exhaustion** (limits problem; fits "CPU fine, new connections fail"):
   - On the Payment node/pod host: `ss -s` (huge `timewait` count?), `ss -tan state time-wait | wc -l`, `sysctl net.ipv4.ip_local_port_range`, `cat /proc/sys/net/netfilter/nf_conntrack_count` vs `nf_conntrack_max`, `conntrack -S` (insert_failed, drop), and `dmesg | grep conntrack` for "table full".
   - On the cloud NAT gateway (Bank is external): check the NAT gateway's port-allocation error metric and its active-connection and destination counts; many connections to a single Bank IP exhaust its per-destination port budget. Fixes: connection pooling/keep-alive, more NAT IPs/gateways, reduce retries.
2. **The server/listener path or the path controls in front of Bank:** accept-queue/SYN-queue overflow and connection limits: `nstat -az TcpExtListenOverflows TcpExtListenDrops`, `ss -ltn` (Recv-Q vs Send-Q) if you control Bank's side; if Bank is external, run `tcpdump -ni any host <bank-ip> and tcp[tcpflags] & (tcp-syn|tcp-rst) != 0` on the caller to see whether SYNs go **unanswered** (silent drop: firewall/SG/NACL/backlog) vs **RST** (nothing listening or explicit reject) vs **SYN-ACK arrives but ACK never completes** (asymmetric path/NAT).
   - Also check recent changes: security group/NACL/firewall rules, route table or NAT changes, DNS answers (did Bank's IP change? `dig`), TLS certificate expiry (handshake failures look like connection failures), and the HTTP client's connection pool limits.

Why the symptom fits: these limits are not CPU/memory, so dashboards look healthy while new flows fail.

---

## 12. Debugging playbook: "it can't connect / it's slow"

```
 Step 1  Is it DNS?        dig name ; dig @resolver name ; resolvectl status
 Step 2  Is there a route? ip route get <ip> ; check for overlap/hijack (section 2)
 Step 3  Is the port reachable?  nc -vz host port ; curl -v --connect-timeout 3
         result meanings:  timeout = silent drop (firewall/SG/NACL/route/backlog)
                           refused = host reachable, nothing listening / REJECT
                           reset mid-stream = proxy/idle-timeout/LB/app crash
 Step 4  Look at the wire  tcpdump on both ends; compare what left vs what arrived
 Step 5  Check limits      ss -s ; conntrack -S ; ulimit -n ; accept queue ; pool
 Step 6  Check policy      security group, NACL, nft rules, NetworkPolicy, mesh policy
 Step 7  Check app layer   timeouts, retries, TLS, certs, health checks, logs, traces
 Step 8  Check capacity    CPU throttling (cgroups), GC, DB pool, queue depth, saturation
```
Kubernetes variant: `kubectl get endpointslices`, `kubectl exec -it pod -- nslookup svc`, `kubectl describe svc/pod`, `kubectl logs`, check readiness, NetworkPolicy, CNI logs; ephemeral debug container: `kubectl debug`.

Classify first (identity, path, limits, failure), then test that class.

---

## 13. Roadmap and study order

1. **TCP/IP fundamentals + Linux networking** (§3) with the netns lab. Weeks 1-4.
2. **Address planning and cloud networking** (§2, §4): build a VPC with Terraform, with deliberate overlap experiments. Weeks 4-7.
3. **Go**: build a concurrent HTTP service with timeouts, graceful shutdown, `-race` tests; then redo the `FetchAll` exercise from scratch. Weeks 4-10.
4. **Kubernetes networking** (§5): run kind/minikube, inspect iptables/eBPF rules, write NetworkPolicies, migrate Ingress to Gateway API. Weeks 8-12.
5. **Microservices patterns** (§6): build order/payment with idempotency keys, outbox and a retry-storm load test; observe with tracing. Weeks 10-16.
6. **Rust**: ownership then concurrency; build a TCP echo server, then a small async proxy with Tokio; redo the `transfer` exercise. Weeks 12-24.
7. **Depth**: databases, security, distributed systems, reliability (§7) throughout.
8. Choose a **specialty**: platform/SRE (Go + K8s + cloud), networking/data plane (C/Rust + Linux + eBPF), backend/distributed systems (Go/Rust + databases).

Practice rule: for each topic do **read → build → break → fix → write the postmortem**. Weekly: at least one deliberate failure injection.

---

## 14. Review checklists (print these)

**Identity / addressing:** unique CIDRs; documented plan; pods/services/VPC disjoint; no default ranges; growth room.
**Path:** route tables correct; no unintended more-specific routes; NAT per AZ; endpoints for cloud APIs; LB timeouts consistent; MTU for overlays.
**Limits:** connection pools bounded; ephemeral ports/conntrack considered; file descriptors; queues bounded; concurrency capped; resource limits set.
**Failure:** timeouts everywhere with deadlines; retries single-layer with backoff/jitter/budget; idempotency; circuit breaker; graceful shutdown; AZ failure tolerated; backups restore-tested.
**Security:** least privilege; no `0.0.0.0/0` on sensitive ports; secrets managed; TLS verified; dependencies verified; SSRF and metadata access blocked.
**Code (Rust/Go):** every `unwrap`/`panic`/`nil` path justified; every goroutine/task has an owner and a stop; every lock scope covers the whole check-and-update; every channel has a defined closer; every external call has a timeout and honors cancellation; tests cover failures and concurrency; race detector/clippy/vet/audit pass.

---

## 15. Command cheat sheet and glossary

```bash
# addressing & routing
ip -br addr ; ip route ; ip route get 10.0.4.7 ; ip neigh ; ip rule
# sockets & TCP
ss -tanp ; ss -s ; ss -ltn ; nstat -az | grep -E "Listen|Retrans|Timeout"
# capture
tcpdump -ni any host 10.0.4.7 and port 443 -w /tmp/c.pcap
# firewall/NAT/conntrack
nft list ruleset ; conntrack -L | head ; conntrack -S
cat /proc/sys/net/netfilter/nf_conntrack_{count,max}
# NIC and path
ethtool -S eth0 ; mtr -rw host ; ping -M do -s 1472 host
# DNS & TLS
dig +trace name ; openssl s_client -connect host:443 -servername host </dev/null
# Kubernetes
kubectl get svc,endpointslices,networkpolicy,gateway,httproute -A
kubectl exec -it POD -- sh ; kubectl debug -it POD --image=nicolaka/netshoot
# Go
go test -race ./... ; go vet ./... ; govulncheck ./... ; go tool pprof
# Rust
cargo clippy -- -D warnings ; cargo test ; cargo audit ; cargo +nightly miri test
```

**Glossary (selected):**
- **CIDR:** prefix notation for address blocks. **Overlap:** one block contains another. **LPM:** longest prefix match.
- **VPC:** virtual private network in a cloud region. **SG/NACL:** stateful/stateless firewalls. **NAT GW:** managed outbound NAT.
- **CNI:** plugin providing pod networking. **Service/VIP:** stable virtual IP for pods. **EndpointSlice:** list of backend pod IPs.
- **conntrack:** kernel flow table for NAT/firewall state. **TIME_WAIT:** closer-side state lasting 60 s on Linux.
- **epoll:** scalable readiness notification. **eBPF/XDP:** in-kernel programmable hooks / earliest packet hook.
- **Idempotency key:** token making a retried request safe. **Outbox:** atomic DB-write-plus-event pattern. **Saga:** sequence of local transactions with compensations.
- **Backpressure:** pushing back on producers when consumers are saturated. **Metastable failure:** overload sustained by retries after the trigger is gone.
- **Data race (Rust prevents in safe code):** unsynchronized concurrent access with at least one write. **Race condition (still possible):** wrong behavior from interleaving, e.g. check-then-act.

---

### Final thought

The unifying skill is **asking the same questions at every layer**: *What identity does this have? What path does it take? What limit will it hit? What happens when it fails?* Learn the layers deeply enough that you can answer those questions about any AI-generated design, and use Rust and Go as the lenses that show you how those answers get enforced (or silently ignored) in code.
