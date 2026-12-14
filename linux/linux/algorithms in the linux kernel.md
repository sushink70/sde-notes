# Algorithms in the Linux kernel

Dec 14, 2026 · @anon

The kernel uses many items from your notes, mostly trees, hashing, queues, scheduling, caching, compression, coding theory and crypto. It has essentially none of the machine learning, computational geometry, database query or application-level distributed algorithms.

This covers both lists in [your notes](https://github.com/sushink70/sde-notes/blob/main/dsa/algorithms/advanced%20algorithms.md), checked against [torvalds/linux at v7.4-rc7](https://github.com/torvalds/linux/tree/v7.4-rc7). Matches were found by source search, so a technique written without its textbook name could be missed. Paths are relative to the kernel tree. "Variant" means the kernel uses an adapted form.

## Core library (lib/)

These are the shared building blocks that other subsystems call.

| Algorithm or structure | Where | Used for / note |
| --- | --- | --- |
| Red-black tree | lib/rbtree.c | Scheduler run queues, hrtimers, many ordered sets |
| Interval tree | lib/interval\_tree.c | Augmented red-black tree for overlapping ranges, such as file mappings |
| Radix tree / XArray | lib/radix-tree.c, lib/xarray.c, lib/idr.c | Page cache index and ID allocation |
| Maple tree (B-tree family) | lib/maple\_tree.c | Process memory areas (VMAs) |
| B+ tree | lib/btree.c | Simple in-memory B+ tree for a few drivers and filesystems |
| Binary heap | lib/min\_heap.c | perf events, dm-vdo, BPF analysis |
| Heapsort | lib/sort.c | The generic sort() |
| Merge sort | lib/list\_sort.c | Sorting linked lists |
| Binary search | lib/bsearch.c, lib/extable.c | Symbol and exception table lookup |
| Hash functions (jhash, SipHash, xxHash) | include/linux/jhash.h, lib/crypto/siphash.c, lib/xxhash.c | Hash tables; SipHash resists flooding attacks |
| Resizable hash table | lib/rhashtable.c | Networking and IPC tables |
| Union-find | lib/union\_find.c | cpuset partitioning (cgroup v1) |
| KMP, Boyer-Moore, finite automaton | lib/ts\_kmp.c, lib/ts\_bm.c, lib/ts\_fsm.c | Packet payload matching via the textsearch API |
| Glob matching | lib/glob.c | Simple wildcard patterns |
| Euclidean-family GCD (binary GCD) | lib/math/gcd.c | Clock and ratio math |
| Continued fractions | lib/math/rational.c | Best rational approximation for clock dividers |
| Sieve of Eratosthenes | lib/math/prime\_numbers.c | Prime generation, mainly for tests |
| CORDIC | lib/math/cordic.c | Fixed-point trigonometry (not in your notes) |
| Lock-free list and FIFO | lib/llist.c, lib/kfifo.c | Producer-consumer queues |

## Scheduler, synchronization, time, interrupts, IPC

The default fair scheduler is now EEVDF, so the "CFS" entry in your notes is out of date.

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| EEVDF (successor to CFS) | kernel/sched/fair.c | Normal tasks, ordered in a red-black tree |
| Fixed priority and round robin | kernel/sched/rt.c | SCHED\_FIFO and SCHED\_RR, with a priority bitmap |
| Earliest deadline first (with bandwidth server) | kernel/sched/deadline.c | SCHED\_DEADLINE |
| Rate-monotonic | — | No policy of its own; userspace assigns FIFO priorities |
| Exponential moving average | kernel/sched/pelt.c | Per-task load tracking |
| Energy-aware and NUMA-aware placement, CPU affinity | kernel/sched/fair.c, topology.c | Choosing a CPU |
| Work stealing (variant) | kernel/workqueue.c, fair.c load balancing | Spreading work across CPUs |
| Priority inheritance | kernel/locking/rtmutex.c | Priority inversion handling |
| Wait-die / wound-wait | kernel/locking/ww\_mutex.h | Deadlock prevention, mainly for GPU buffers |
| Cycle detection with BFS | kernel/locking/lockdep.c | Finding lock-order deadlocks |
| MCS queue lock | kernel/locking/qspinlock.c, mcs\_spinlock.h | Spinlocks |
| Mutex, semaphore, rwsem, seqlock | kernel/locking/, include/linux/seqlock.h | Blocking and reader-writer locking |
| RCU | kernel/rcu/ | Read-mostly data without reader locks |
| Futex | kernel/futex/ | Userspace locks |
| Atomics and memory barriers | include/linux/atomic.h, arch/ | Basis of the lock-free code |
| Timer wheel (hierarchical) | kernel/time/timer.c | Coarse timeouts (not in your notes) |
| Red-black timer queue | kernel/time/hrtimer.c | High-resolution timers |
| Phase-locked loop | kernel/time/ntp.c | Clock discipline (not in your notes) |
| Context switching, preemption | kernel/sched/core.c, arch/ | Task switching |
| fork, exec, copy-on-write | kernel/fork.c, fs/exec.c, mm/memory.c | Process creation |

## Memory management

Allocation uses buddy plus slab (SLUB only now), and reclaim uses LRU approximations rather than textbook LRU.

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| Buddy system | mm/page\_alloc.c | Physical page allocation |
| Slab allocator (SLUB) | mm/slub.c | Small objects; SLAB and SLOB have been removed |
| Compressed object allocator | mm/zsmalloc.c, mm/zswap.c | Compressed swap and zram |
| LRU / clock approximation (active and inactive lists) | mm/vmscan.c | Page replacement |
| Multi-generational LRU | mm/vmscan.c | Alternative reclaim design |
| Bloom filter | mm/vmscan.c | Skipping page tables during multi-gen LRU scans |
| Working set / refault distance | mm/workingset.c | Detecting thrashing |
| Read-ahead (adaptive window) | mm/readahead.c | Prefetching |
| Demand paging, page faults, COW, mmap | mm/memory.c, mm/mmap.c | Virtual memory |
| Multi-level page tables, TLB flushing | mm/, arch/\*/mm | Address translation |
| Huge pages | mm/huge\_memory.c, mm/hugetlb.c | Fewer TLB misses |
| Compaction (two-scanner) | mm/compaction.c | Defragmentation |
| Page merging with red-black trees | mm/ksm.c | Deduplicating identical pages |
| Weighted scoring heuristic | mm/oom\_kill.c | OOM victim choice |
| Feedback control | mm/page-writeback.c | Throttling dirty-page writers |
| Adaptive region sampling with quotas | mm/damon/ | Access monitoring |
| NUMA placement | mm/mempolicy.c, mm/migrate.c | Memory locality |

LFU, ARC, 2Q and CLOCK-Pro were not found as implementations.

## Filesystems, VFS, block layer, storage

On-disk indexes are mostly B-tree variants; CFQ and noop from your notes are gone.

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| B-tree / B+ tree | fs/xfs/, fs/btrfs/, fs/hfsplus/ | Metadata indexes |
| Hashed directory tree (HTree) | fs/ext4/namei.c, hash.c | Large directories |
| Extent trees, delayed allocation | fs/ext4/extents.c, inode.c | File block mapping |
| Buddy-style block allocation, bitmaps | fs/ext4/mballoc.c, fs/xfs/libxfs/xfs\_rtbitmap.c | Free space |
| Journaling (write-ahead logging) | fs/jbd2/ | Crash recovery; not ARIES |
| Copy-on-write B-trees | fs/btrfs/ | Snapshots |
| Log-structured design, greedy and cost-benefit cleaning | fs/f2fs/gc.c, fs/nilfs2/ | Segment cleaning |
| Merkle tree | fs/verity/, drivers/md/dm-verity-target.c | File and device integrity |
| Lockless path walk (RCU + seqlock) | fs/namei.c, fs/dcache.c | Path lookup |
| Deadlock detection (wait chain) | fs/locks.c | POSIX file locks |
| Bloom filter | fs/nfsd/nfs4state.c | Recently revoked delegations |
| Quicksort | fs/xfs/scrub/xfarray.c | Sorting large repair arrays |
| Radix sort, Shannon entropy | fs/btrfs/compression.c | Guessing whether data will compress |
| Radix sort, delta index | drivers/md/dm-vdo/indexer/ | Block deduplication |
| One-way elevator (C-LOOK/C-SCAN family) | block/elevator.c, mq-deadline.c | Request ordering |
| Deadline I/O scheduling | block/mq-deadline.c | Preventing starvation |
| Weighted fair queueing (B-WF2Q+) | block/bfq-wf2q.c | BFQ scheduler |
| Latency-target token throttling | block/kyber-iosched.c | Kyber scheduler |
| Token bucket style limits, CoDel-like feedback | block/blk-throttle.c, blk-wbt.c | I/O throttling |
| SMQ / LRU cache policies | drivers/md/dm-cache-policy-smq.c, dm-bufio.c, bcache/ | Block caching |
| Quorum and heartbeat | fs/ocfs2/cluster/ | Cluster fencing |
| Distributed locking | fs/dlm/ | Cluster filesystems |
| Zero-copy, scatter-gather, direct I/O | fs/splice.c, fs/direct-io.c, lib/scatterlist.c | Data movement |
| epoll, io\_uring, AIO | fs/eventpoll.c, io\_uring/, fs/aio.c | Asynchronous I/O |

The Ceph client talks to monitors that run Paxos, but the consensus itself is not in the kernel. No LSM tree implementation was identified.

## Networking

This subsystem uses the widest range: congestion control, queueing, lookup structures and load balancing.

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| TCP congestion control: CUBIC, BBR, DCTCP, Vegas, Westwood | net/ipv4/tcp\_\*.c | CUBIC uses Newton-Raphson for cube roots |
| TCP state machine, sliding window, SACK, fast retransmit, RACK, Nagle, delayed ACK | net/ipv4/ | TCP |
| LC-trie longest prefix match | net/ipv4/fib\_trie.c | IPv4 routing |
| Radix tree longest prefix match | net/ipv6/ip6\_fib.c | IPv6 routing |
| ARP / neighbour cache | net/ipv4/arp.c, net/core/neighbour.c | Address resolution |
| IP fragmentation and reassembly | net/ipv4/ip\_fragment.c | IP |
| Spanning Tree Protocol | net/bridge/br\_stp.c | Loop-free bridging |
| Token bucket | net/sched/sch\_tbf.c, sch\_htb.c | Shaping; the policer and netfilter limits too |
| Fair queueing: DRR, SFQ, FQ, QFQ, HFSC | net/sched/ | Packet scheduling |
| AQM: CoDel, FQ-CoDel, PIE, RED, CAKE, CHOKe | net/sched/ | Controlling queue delay |
| Heavy-hitter filter (count-min-style, variant) | net/sched/sch\_hhf.c | Finding large flows |
| Stochastic Fair Blue (Bloom-like hashed bins) | net/sched/sch\_sfb.c | Penalizing unresponsive flows |
| Earliest departure time / deadline | net/sched/sch\_etf.c, sch\_taprio.c | Time-sensitive networking |
| Connection tracking hash table, NAT | net/netfilter/ | Stateful firewall |
| PIPAPO multi-field range matching | net/netfilter/nft\_set\_pipapo.c | nftables sets (not in your notes) |
| Round robin, least connection, shortest expected delay | net/netfilter/ipvs/ | Load balancing |
| Consistent hashing (Maglev) | net/netfilter/ipvs/ip\_vs\_mh.c | Load balancing |
| CRUSH (pseudo-random placement) | net/ceph/crush/ | Ceph data placement, a relative of consistent hashing |
| NAPI, ring buffers, GSO/GRO | net/core/, drivers/net/ | Packet batching |
| RSS (Toeplitz hash) | drivers/net/ethernet/ | Spreading flows across CPUs |
| XDP and AF\_XDP | net/core/filter.c, net/xdp/ | Fast path |
| Rate control (Minstrel) | net/mac80211/ | Wi-Fi bitrate choice |
| Adaptive interrupt moderation (hill climbing) | lib/dim/ | NIC interrupt tuning |

OSPF and BGP run in userspace routing daemons, so the kernel only receives the resulting routes. Dijkstra and Bellman-Ford were not found.

## Crypto, security, compression, error correction

### Cryptography

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| AES, ChaCha20-Poly1305 | crypto/, lib/crypto/ | dm-crypt, fscrypt, IPsec, TLS, WireGuard |
| SHA-1, SHA-256, SHA-3, BLAKE2, MD5, HMAC | crypto/, lib/crypto/ | Integrity and authentication |
| RSA, ECDSA | crypto/rsa.c, ecdsa.c | Module and certificate signatures |
| ML-DSA (post-quantum, lattice-based) | lib/crypto/mldsa.c | Signatures |
| Diffie-Hellman, ECDH, Curve25519 | crypto/dh.c, ecdh.c, lib/crypto/ | Key exchange |
| Modular exponentiation, big integers | lib/crypto/mpi/ | RSA and DH math |
| Montgomery and Karatsuba multiplication | lib/crypto/, arch/\*/crypto | Fast field math |
| ChaCha-based random generator | drivers/char/random.c | Kernel RNG |

### Security

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| DFA matching | security/apparmor/match.c | AppArmor path rules |
| Access vector cache | security/selinux/avc.c | SELinux decisions |
| ASLR, stack canaries, NX, CFI, shadow stack, SMEP/SMAP | arch/, mm/ | Exploit hardening |
| Spectre and Meltdown mitigations | arch/ | Hardware flaws |
| seccomp filters | kernel/seccomp.c | System call filtering |

### Compression

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| DEFLATE (LZ77 + Huffman) | lib/zlib\_deflate/, lib/zlib\_inflate/ | Filesystems, kernel image |
| Zstandard | lib/zstd/ | Includes Huffman, entropy coding, rolling hash and optimal parsing |
| LZ4, LZO, 842 | lib/lz4/, lib/lzo/, lib/842/ | Fast compression |
| LZMA / XZ (range coding) | lib/xz/ | Decompression |
| BWT, run-length, Huffman (bzip2) | lib/decompress\_bunzip2.c | Decompressing boot images |

Brotli and Snappy were not found.

### Error detection and correction

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| CRC family, internet checksum | lib/crc/, lib/checksum.c | Storage and network integrity |
| Reed-Solomon | lib/reed\_solomon/ | dm-verity FEC, pstore |
| BCH (with Gaussian elimination) | lib/bch.c | NAND flash |
| Hamming code | drivers/mtd/nand/ | NAND flash |
| Galois-field parity (RAID 5/6) | lib/raid/, drivers/md/ | Disk redundancy |
| LDPC, turbo, Viterbi | drivers/ | Mostly configuration of hardware decoders |

Polar, fountain and Raptor codes were not found. Zero-knowledge proofs, homomorphic encryption, secret sharing and ML-KEM were not found either.

## BPF, tracing, virtualization, containers, loader, build tools

Most of the compiler theory in your notes that the kernel does use is inside the BPF verifier.

### BPF

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| Control flow graph, DFS loop checks | kernel/bpf/cfg.c | Program validation |
| Tarjan's strongly connected components | kernel/bpf/cfg.c | Non-recursive variant |
| Abstract interpretation (value ranges, tristate numbers) | kernel/bpf/verifier.c, tnum.c | Safety proof |
| State pruning (path exploration) | kernel/bpf/states.c | Related to symbolic execution and model checking |
| Live variable analysis | kernel/bpf/liveness.c | Registers and stack |
| Constant folding, dead code elimination | kernel/bpf/const\_fold.c, fixups.c, verifier.c | Optimization |
| Topological ordering of subprograms | kernel/bpf/verifier.c, liveness.c | Call graph order |
| Just-in-time compilation | arch/*/net/bpf\_jit\_comp*.c | Native code |
| Bloom filter, LPM trie, LRU hash, ring buffer maps | kernel/bpf/ | Data structures for BPF programs |

### Tracing and profiling

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| Precedence-based expression parsing | kernel/trace/trace\_events\_filter.c | Event filters |
| Automata-based runtime verification | kernel/trace/rv/ | Checking kernel behaviour against models |
| perf, kprobes, ftrace | kernel/events/, kernel/trace/ | Profiling |
| Lock contention and dependency analysis | kernel/locking/ | Debugging |

### Virtualization and containers

| Technique | Where | Used for / note |
| --- | --- | --- |
| KVM with VT-x / AMD-V | virt/kvm/, arch/x86/kvm/ | Hardware virtualization |
| Shadow and two-dimensional page tables | arch/x86/kvm/mmu/ | Guest memory |
| virtio, vhost, VFIO, SR-IOV | drivers/virtio/, vhost/, vfio/, pci/ | Device I/O |
| Namespaces, cgroups, OverlayFS | kernel/, fs/overlayfs/ | Containers |
| Hierarchical weighted resource control | kernel/cgroup/, block/blk-iocost.c, mm/memcontrol.c | cgroup limits |

### Loader, modules and build

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| ELF parsing, auxv, ASLR | fs/binfmt\_elf.c | Program loading |
| Relocation, symbol lookup, symbol versioning | kernel/module/, arch/ | Module loading (your linker section) |
| LALR parsing (Bison grammars) | scripts/kconfig/, scripts/genksyms/, scripts/dtc/ | Build tools |
| Token-table compression | scripts/kallsyms.c | Shrinking the symbol table |
| Table sorting | scripts/sorttable.c | Exception tables for binary search |
| LTO and PGO | Makefile, arch/Kconfig | Done by the compiler, enabled by the build |
| Dependency cycle detection | drivers/base/core.c | Device probe order |

## Drivers, media, graphics, power, arch

Heavy signal processing usually runs in hardware or firmware; drivers mainly configure it.

| Algorithm | Where | Used for / note |
| --- | --- | --- |
| Buddy allocator for video memory | drivers/gpu/buddy.c | GPU memory |
| Fair and FIFO job scheduling | drivers/gpu/drm/scheduler/ | GPU queues |
| Rectangle clipping | drivers/gpu/drm/drm\_rect.c | Display planes; simpler than Cohen-Sutherland |
| Bresenham-style stepping | drivers/media/common/v4l2-tpg/ | Test pattern scaling |
| H.264 reference list construction | drivers/media/v4l2-core/v4l2-h264.c | Helps hardware decoders |
| JPEG header parsing | drivers/media/v4l2-core/v4l2-jpeg.c | Codec itself is in hardware |
| Walsh-Hadamard transform codec | drivers/media/test-drivers/vicodec/ | Software test codec |
| IOVA allocator (red-black tree + per-CPU caches) | drivers/iommu/iova.c | DMA addresses |
| DMA, interrupt handling, NAPI-style polling | kernel/dma/, kernel/irq/, lib/irq\_poll.c | Device I/O |
| PID controller | drivers/thermal/gov\_power\_allocator.c | Thermal power budget |
| Idle-state prediction heuristics | drivers/cpuidle/governors/menu.c, teo.c | CPU idle |
| Utilization-driven frequency selection | kernel/sched/cpufreq\_schedutil.c | CPU frequency |
| Quickselect-style median | drivers/platform/chrome/cros\_ec\_sensorhub\_ring.c | Sensor timestamp filtering |
| Vectorized (SIMD) code | arch/\*/crypto, lib/crc/, lib/raid/ | Hand-written for speed |

## What from the notes is not in the kernel

These groups belong to userspace, hardware or theory. The first column names your notes' sections.

| Group | Not found in the kernel | Exceptions |
| --- | --- | --- |
| Graph algorithms | Shortest paths, spanning-tree algorithms (Kruskal, Prim), max flow, matching, TSP, coloring, community detection | BFS, DFS, Tarjan SCC, cycle detection, union-find |
| Strings | Aho-Corasick, suffix structures, palindromes, sequence alignment | KMP, Boyer-Moore; edit distance only in scripts/checkpatch.pl |
| Dynamic programming | The classic textbook problems and DP optimizations | Optimal parsing in compressors |
| Trees | AVL, splay, treap, segment, K-D, R-tree, van Emde Boas | Red-black, B-tree, radix, interval, trie |
| Geometry, computer vision | All of it | Rectangle clipping |
| Numerical methods, advanced number theory | Linear solvers, FEM, factoring, primality tests | Newton-Raphson, modular arithmetic |
| Probabilistic and streaming | HyperLogLog, MinHash, LSH, cuckoo, Robin Hood, reservoir sampling | Bloom filter, approximate counters |
| ML, recommendation, NLP, time series, game AI | All of it | Moving averages and simple controllers |
| Distributed and blockchain | Raft, Paxos, BFT, CRDTs, vector clocks, Chord, Kademlia | Distributed locks, quorum heartbeat |
| Database query processing | Join algorithms, cost-based optimizer, MVCC, ARIES | Journaling, B-trees, locking |
| Parsing | Earley, CYK, GLR, packrat | LALR in build tools |
| Cloud and orchestration | Kubernetes, Spark, Kafka, MapReduce | None |

Some kernel tools under tools/ (perf, libbpf) use more algorithms, but they run in userspace and are excluded here.
