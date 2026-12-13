# Linux Kernel Development: The Seven Disciplines

### Allocation context, memory ownership, allocation failure, concurrent access, object lifetime, synchronization, memory ordering

> Scope: Linux 6.x (written against the 6.12 LTS through ~6.18 era). Kernel Rust APIs move fast, so every
> Rust snippet is marked and should be checked against `rust/kernel/` in your tree. C examples use
> long-stable APIs unless noted.

---

## Table of Contents

0. [The mental model: seven questions for every pointer](#0-the-mental-model)
1. [Execution contexts: where is my code running?](#1-execution-contexts)
2. [Memory architecture you must have in your head](#2-memory-architecture)
3. [Discipline 1: Allocation context](#3-discipline-1-allocation-context)
4. [Discipline 2: Memory ownership](#4-discipline-2-memory-ownership)
5. [Discipline 3: Allocation failure](#5-discipline-3-allocation-failure)
6. [Discipline 4: Concurrent access](#6-discipline-4-concurrent-access)
7. [Discipline 5: Object lifetime](#7-discipline-5-object-lifetime)
8. [Discipline 6: Synchronization](#8-discipline-6-synchronization)
9. [Discipline 7: Memory ordering](#9-discipline-7-memory-ordering)
10. [Everything together: a complete worked example (C and Rust)](#10-integrated-example)
11. [Debugging and verification toolbox](#11-debugging-toolbox)
12. [Anti-pattern catalogue](#12-anti-pattern-catalogue)
13. [Review checklist and reading list](#13-review-checklist-and-reading-list)

---

# 0. The mental model

The seven topics are not seven independent subjects. They are seven *views of one object's life*. Take any
`struct foo *p` in kernel code and the whole discipline reduces to seven questions:

```
 +----+----------------------------------------------+-------------------------------+
 | #  | Question                                     | Discipline                    |
 +----+----------------------------------------------+-------------------------------+
 | 1  | In what CONTEXT is this code running, and    | Allocation context (GFP,      |
 |    | what am I allowed to do there?               | sleeping rules)               |
 | 2  | WHO OWNS this memory right now? Who is       | Memory ownership              |
 |    | responsible for freeing it?                  |                               |
 | 3  | What happens if the allocation FAILS?        | Allocation failure            |
 | 4  | WHO ELSE can touch it at the same time       | Concurrent access             |
 |    | (other CPU, IRQ, softirq, preemption)?       |                               |
 | 5  | HOW LONG must it live, and what guarantees   | Object lifetime               |
 |    | nobody uses it after free?                   |                               |
 | 6  | WHAT MECHANISM serializes the accesses?      | Synchronization               |
 | 7  | In what ORDER do other CPUs OBSERVE my       | Memory ordering               |
 |    | stores and loads?                            |                               |
 +----+----------------------------------------------+-------------------------------+
```

They form a dependency chain, and that is the most useful thing to internalize:

```
   Context ----> constrains ----> which allocation flags & which locks are legal
      |
      v
   Allocation ----> may FAIL ----> so ownership must be defined for every error path
      |
      v
   Ownership ----> says who may free ----> which defines the object's LIFETIME
      |
      v
   Lifetime ----> must outlive every CONCURRENT accessor ----> so we need SYNCHRONIZATION
      |
      v
   Synchronization ----> is implemented with, or relies on ----> MEMORY ORDERING guarantees
```

The life of one kernel object, annotated with the discipline that governs each step:

```
  time ------------------------------------------------------------------------------>

  [alloc]----[init]----[publish]----[use by many]----[unpublish]----[grace]----[free]
     |          |          |             |                |            |          |
  context    ownership   ordering     concurrency      sync/lock     lifetime   ownership
  + GFP      (single     (release     + sync +         (remove from  (RCU /     ends
  + failure   owner,      store; make  ordering         lookup        refcount   (kfree)
  handling    private)    init visible) (readers/       structure)    drains)
                                       writers)
```

**Golden rules that fall out of this model:**

1. An object is *private* to its creator until it is **published**. Private objects need no locks.
2. **Initialize completely, then publish** (with release semantics). Never the other way round.
3. **Unpublish, then wait for existing users to drain, then free.** Never free something still reachable.
4. All *fallible* work happens **before** the commit point; after publish, nothing may fail.
5. Every shared access is either **protected by a lock**, **marked** (`READ_ONCE`/atomics/RCU), or a **bug**.
6. Locks give you ordering for free. Reach for explicit barriers only when you have proven you need them.

---

# 1. Execution contexts

Before choosing a GFP flag, a lock, or a barrier you must know **what kind of CPU context you are in**. The
kernel encodes this in a single per-CPU word: `preempt_count`.

## 1.1 The context stack

```
   +------------------------------------------------------------------+
   |  NMI                 perf sampling, watchdog, MCE, panic IPIs    |   highest
   |  - can interrupt anything, even irq-disabled code                |   priority
   |  - cannot take normal locks (only NMI-safe: raw/trylock/lockless)|
   +------------------------------------------------------------------+
   |  HARDIRQ             device interrupt handler (top half)         |
   |  - local IRQs off (for non-threaded handlers)                    |
   |  - cannot sleep, must be short                                   |
   +------------------------------------------------------------------+
   |  SOFTIRQ / BH        NET_RX, NET_TX, TIMER, TASKLET, BLOCK, RCU, |
   |  (incl. tasklets,    SCHED, HRTIMER                              |
   |   timers, NAPI)      - runs at irq_exit() or in ksoftirqd/N      |
   |  - cannot sleep; IRQs ON; same softirq may run on N CPUs at once |
   +------------------------------------------------------------------+
   |  PROCESS context     syscalls, kthreads, workqueue workers,      |   lowest
   |                      threaded IRQ handlers                       |   priority
   |  - may sleep (unless you made it atomic: spinlock, preempt_off,  |
   |    rcu_read_lock, irqs off, local_bh_disable)                    |
   +------------------------------------------------------------------+

   A higher level can preempt a lower level ON THE SAME CPU.
   A lower level never preempts a higher one (except via explicit preemption of process ctx).
   Different CPUs run any combination concurrently.
```

## 1.2 `preempt_count` bit layout (x86-64, `include/linux/preempt.h`)

```
   bit  31          30..24      23..20      19..16      15..8        7..0
   +---------+--------------+-----------+------------+------------+------------+
   | NEED_   |   (unused)   |   NMI     |  HARDIRQ   |  SOFTIRQ   |  PREEMPT   |
   | RESCHED |              |  nesting  |  nesting   |  count     |  count     |
   | (x86:   |              |  (4 bits) |  (4 bits)  |  (8 bits)  |  (8 bits)  |
   | inverted|              |           |            |            |            |
   +---------+--------------+-----------+------------+------------+------------+

   preempt_disable()     : += 1                       (PREEMPT_OFFSET)
   local_bh_disable()    : += 2<<8  (SOFTIRQ_DISABLE_OFFSET)
   running a softirq     : += 1<<8  (SOFTIRQ_OFFSET)  <- distinguishes "serving" from "disabled"
   irq_enter()           : += 1<<16 (HARDIRQ_OFFSET)
   nmi_enter()           : += 1<<20 (NMI_OFFSET)

   in_task()            = !(count & (NMI_MASK | HARDIRQ_MASK | SOFTIRQ_OFFSET))
   in_hardirq()         = count & HARDIRQ_MASK
   in_serving_softirq() = count & SOFTIRQ_OFFSET
   in_softirq()         = count & SOFTIRQ_MASK            (serving OR bh-disabled)
   in_nmi()             = count & NMI_MASK
   in_interrupt()       = count & (NMI|HARDIRQ|SOFTIRQ masks)    <- legacy; avoid in new code
   in_atomic()          = count != 0 (with caveats)              <- debugging only
   preemptible()        = count == 0 && !irqs_disabled()
```

> **Rule:** Do **not** call `in_interrupt()` to decide which GFP flag to use. A function must not guess its
> context; the **caller** knows and passes `gfp_t`. Guessing breaks when the function is later reached from a
> new path (this is the classic bug behind `might_sleep()` splats).

## 1.3 What is allowed where

```
 +--------------------------+---------+---------+---------+-----------+-----------------+
 | Operation                | Process | Process | SOFTIRQ | HARDIRQ   | NMI             |
 |                          | (plain) | (atomic)|         |           |                 |
 +--------------------------+---------+---------+---------+-----------+-----------------+
 | sleep / schedule()       | yes     | NO      | NO      | NO        | NO              |
 | mutex_lock, down_read    | yes     | NO      | NO      | NO        | NO              |
 | kmalloc(GFP_KERNEL)      | yes     | NO      | NO      | NO        | NO              |
 | kmalloc(GFP_ATOMIC)      | yes     | yes     | yes     | yes       | NO (see note)   |
 | kfree()                  | yes     | yes     | yes     | yes       | mostly NO       |
 | vmalloc / vfree          | yes     | NO / yes| NO/yes* | NO / yes* | NO              |
 | copy_from/to_user        | yes     | NO**    | NO      | NO        | NO              |
 | spin_lock (irq-safe var.)| yes     | yes     | yes     | yes       | NO              |
 | rcu_read_lock            | yes     | yes     | yes     | yes       | restricted      |
 | wait_event / completion  | yes     | NO      | NO      | NO        | NO              |
 | complete()/wake_up()     | yes     | yes     | yes     | yes       | no              |
 +--------------------------+---------+---------+---------+-----------+-----------------+
  *  vfree() from interrupt context is deferred internally; vmalloc() itself may sleep.
  ** copy_*_user can fault -> can sleep; legal only with pagefaults enabled, never under a spinlock.
  note: allocation in NMI is effectively impossible; use pre-reserved per-CPU buffers.
```

### PREEMPT_RT note

On `PREEMPT_RT`, `spinlock_t` and `rwlock_t` become **sleeping** `rt_mutex`-based locks, softirqs run in
threads, and most hard IRQ handlers are force-threaded. The legality table above shifts: you *can* sleep
inside `spin_lock()` sections that are `spinlock_t`, but **not** inside `raw_spinlock_t` or with real
`preempt_disable()`/`local_irq_disable()`. Writing code correct on both means: use `spinlock_t` by default,
`raw_spinlock_t` only for the scheduler/irq-core style low-level code, and never assume
`spin_lock_irqsave()` really disables IRQs.

---

# 2. Memory architecture

You cannot reason about allocation without a precise picture of what lives behind `kmalloc()`.

## 2.1 x86-64 kernel virtual address space (4-level paging, 48-bit; see `Documentation/arch/x86/x86_64/mm.rst`)

```
   0xFFFFFFFFFFFFFFFF  +--------------------------------------------+
                       | fixmap, vsyscall, EFI, ...                 |
   0xFFFFFFFFFF000000  +--------------------------------------------+
   0xFFFFFFFFFEFFFFFF  | MODULE area (~1.5 GB)                      |
   0xFFFFFFFFA0000000  |   module text/data (vmalloc-like)          |
                       +--------------------------------------------+
   0xFFFFFFFF9FFFFFFF  | KERNEL TEXT mapping (512 MB, KASLR slides) |
   0xFFFFFFFF80000000  |   .text .rodata .data .bss  (phys 0 base)  |
                       +--------------------------------------------+
   0xFFFFFE0000000000  | cpu_entry_area (per-CPU entry stacks, IDT) |
                       +--------------------------------------------+
   0xFFFFFBFFFFFFFFFF  | KASAN shadow (if enabled)  ~16 TB          |
   0xFFFFEC0000000000  |                                            |
                       +--------------------------------------------+
   0xFFFFEA0000000000  | vmemmap: array of struct page/folio        |
                       |   (1 TB window; sizeof(struct page)=64B)   |
                       +--------------------------------------------+
   0xFFFFE8FFFFFFFFFF  | vmalloc / ioremap space (32 TB)            |
   0xFFFFC90000000000  |   virtually contiguous, physically not     |
                       +--------------------------------------------+
   0xFFFFC87FFFFFFFFF  | (guard hole)                               |
                       +--------------------------------------------+
   0xFFFFC7FFFFFFFFFF  | DIRECT MAP ("linear map") of ALL physical  |
   0xFFFF888000000000  |   RAM (64 TB window, base randomized by    |
                       |   KASLR = page_offset_base).               |
                       |   virt = phys + PAGE_OFFSET                |
                       |   <-- kmalloc / alloc_pages memory lives   |
                       |       here, so virt<->phys is arithmetic   |
                       +--------------------------------------------+
   0xFFFF800000000000  | (hypervisor / guard hole, KASAN etc.)      |
   - - - - - - - - - - +- - - - - - - - - - - - - - - - - - - - - - +
                       | NON-CANONICAL HOLE (addresses invalid,     |
                       |   #GP if touched)                          |
   - - - - - - - - - - +- - - - - - - - - - - - - - - - - - - - - - +
   0x00007FFFFFFFFFFF  | USER SPACE (128 TB), per-process mm        |
   0x0000000000000000  +--------------------------------------------+
```

Consequences you must internalize:

* `kmalloc`/`alloc_pages` return **direct-map** addresses: physically contiguous, `virt_to_phys()` is trivial,
  safe for DMA (subject to zone/IOMMU constraints), TLB-friendly (huge-page mapped).
* `vmalloc` returns **virtually contiguous only**: each page is mapped individually, it cannot be passed to
  `virt_to_phys()`, needs page-table setup (slower, TLB pressure), and is **not** DMA-friendly directly.
* There is **no HIGHMEM** on 64-bit; `kmap_local_page()` compiles to `page_address()`. On 32-bit it matters.

## 2.2 From physical RAM to `kmalloc()`: the allocator stack

```
   +=====================================================================================+
   |                            CALLERS                                                  |
   |  kmalloc kzalloc kcalloc kvmalloc devm_kzalloc kmem_cache_alloc  alloc_pages vmalloc|
   +=====================================================================================+
         |                  |                       |                |            |
         v                  v                       |                |            v
   +-----------+      +-----------+                 |                |      +-----------+
   | kmalloc-N |      | kmem_cache|                 |                |      |  vmalloc  |
   | (generic  |      | (your own |                 |                |      | area+page |
   | size-class|      |  typed    |                 |                |      | tables;   |
   | caches)   |      |  cache)   |                 |                |      | pages from|
   +-----------+      +-----------+                 |                |      | buddy     |
         \                 /                        |                |      +-----------+
          \               /                         |                |            |
           v             v                          |                |            |
   +---------------------------+                    |                |            |
   |   SLUB (mm/slub.c)        |                    |                |            |
   |   per-CPU slab (lockless) |                    |                |            |
   |   per-node partial lists  |                    |                |            |
   +---------------------------+                    |                |            |
                 | needs a new slab (1..N pages)    |                |            |
                 v                                  v                |            |
   +=====================================================================================+
   |   BUDDY ALLOCATOR  (mm/page_alloc.c)   __alloc_pages(gfp, order, nid, nodemask)     |
   |   per-zone:  per-CPU page lists (pcp)  ->  free_area[order 0..10][migratetype]      |
   |   order 0 = 4 KiB ... order 10 = 4 MiB   (MAX_PAGE_ORDER = 10)                      |
   +=====================================================================================+
                 |                                                       ^
                 | slow path: wake kswapd, compaction, direct reclaim,   | free / merge buddies
                 | OOM killer                                            |
                 v                                                       |
   +=====================================================================================+
   |   PHYSICAL MEMORY:  node 0 { DMA, DMA32, NORMAL, MOVABLE }   node 1 { ... }  ...     |
   +=====================================================================================+
```

## 2.3 NUMA nodes, zones, watermarks

```
   pg_data_t (one per NUMA node)
   +---------------------------------------------------------------+
   | node_zones[]                                                  |
   |   +-----------+-----------+-----------+-----------+---------+ |
   |   | ZONE_DMA  | ZONE_DMA32| ZONE_NORMAL| ZONE_MOVABLE| DEVICE| |
   |   | <16 MiB   | <4 GiB    | rest       | hot-unplug  | pmem  | |
   |   +-----------+-----------+-----------+-----------+---------+ |
   | node_zonelists[] : fallback order (local node first, then      |
   |                    distance-ordered remote nodes)              |
   | kswapd task (one per node)                                     |
   +---------------------------------------------------------------+

   struct zone
   +----------------------------------------------------+
   | _watermark[WMARK_MIN | WMARK_LOW | WMARK_HIGH]     |
   | free_area[0..10]  each -> free_list[MIGRATE_TYPES]  |
   | per_cpu_pageset  (pcp: batch of order-0..3 pages)   |
   | lowmem_reserve[]  (protect lower zones from upper)  |
   +----------------------------------------------------+

   free pages
     ^
     |  ................................................. WMARK_HIGH : kswapd goes back to sleep
     |  ................................................. WMARK_LOW  : allocation wakes kswapd (async reclaim)
     |  ................................................. WMARK_MIN  : below this, normal allocations do
     |                                                                  DIRECT RECLAIM (caller stalls).
     |  ____________  reserves:  GFP_ATOMIC (__GFP_HIGH) may dip below MIN
     |                           PF_MEMALLOC tasks (reclaim itself) may dip further
     +------------------------------------------------------------------------>
```

## 2.4 The buddy allocator in one picture

```
   Free lists hold naturally-aligned power-of-two blocks. Allocation SPLITS, free MERGES buddies.

   Request order-1 (8 KiB) but only an order-3 (32 KiB) block is free:

   order 3:  [########################]            <- taken off list
                       |
                  split in half (buddy A, buddy B)
                       v
   order 2:  [############][############]           A kept splitting, B -> free_area[2]
                   |
              split again
                   v
   order 1:  [######][######]                       first half RETURNED to caller,
                  ^                                  second half -> free_area[1]
                  +-- buddy

   Free of that order-1 block: if its buddy (pfn ^ (1<<order)) is free and same order, MERGE -> order 2,
   repeat upward. This is why high-order allocations FAIL on a fragmented system even if lots of
   pages are free. Fix: avoid high-order, use vmalloc/kvmalloc, or use scatter-gather.

   Migratetypes group pages by mobility to resist fragmentation:
     MIGRATE_UNMOVABLE   (kmalloc, page tables)   MIGRATE_MOVABLE (user pages, page cache)
     MIGRATE_RECLAIMABLE (reclaimable slab/dentries via __GFP_RECLAIMABLE / kmalloc-rcl-*)
     MIGRATE_HIGHATOMIC, MIGRATE_CMA, MIGRATE_ISOLATE
```

## 2.5 SLUB internals (what `kmalloc(100, GFP_KERNEL)` really does)

```
   kmalloc(100)  ->  size class kmalloc-128   (size classes: 8,16,32,64,96,128,192,256,512,1k,2k,4k,8k)
                     > 8 KiB (2 pages) goes straight to the page allocator (kmalloc_large()).

   struct kmem_cache  "kmalloc-128"
   +-----------------------------------------------------------------------------+
   | size/object_size, offset (freelist ptr), oo (order+objects), flags, ctor    |
   |                                                                             |
   |  cpu_slab (percpu)                       node[nid] (struct kmem_cache_node) |
   |  +----------------------------------+    +-------------------------------+  |
   |  | freelist --> obj1 -> obj2 -> ... |    | list_lock (spinlock)          |  |
   |  | tid     (cmpxchg ABA protection) |    | partial: slab <-> slab <-> .. |  |
   |  | slab    --> current struct slab  |    | nr_partial                    |  |
   |  | partial --> slab -> slab (percpu)|    | full:    (only w/ debug)      |  |
   |  +----------------------------------+    +-------------------------------+  |
   +-----------------------------------------------------------------------------+

   struct slab  (overlays struct page; backed by 2^order contiguous pages)
   +-------------------------------------------------------------------+
   | [obj0][obj1][obj2][obj3] ... [objN]   free objects chained by a    |
   |   ^ each free object stores the NEXT-free pointer inside itself    |
   |   (XOR-obfuscated with a per-cache random + address if             |
   |    CONFIG_SLAB_FREELIST_HARDENED)                                  |
   +-------------------------------------------------------------------+

   ALLOC fast path:  read (freelist,tid) of this CPU -> this_cpu_cmpxchg_double -> done.
                     no lock, no IRQ disable, ~ a few ns.
   ALLOC slow path:  take from cpu partial -> node partial -> new slab from buddy.
   FREE  fast path:  object belongs to c->slab  -> push on freelist (cmpxchg).
   FREE  slow path:  object on other slab / other CPU -> take node list_lock, may free slab to buddy.
   (Newer kernels add per-CPU "sheaves" in front of this; the contract you see is unchanged.)
```

What this implies for you:

* `kmalloc(size)` memory is **not zeroed** (use `kzalloc`) and contains stale data (info-leak risk).
* Alignment: power-of-two sizes are naturally aligned; minimum is `ARCH_KMALLOC_MINALIGN`
  (>= 8; larger on non-coherent-DMA arches). Use `kmem_cache_create(..., align, ...)` for strict needs.
* Every kmalloc cache is split by *type*: normal, `kmalloc-cg-*` (memcg accounted, `__GFP_ACCOUNT`),
  `kmalloc-rcl-*` (reclaimable), `kmalloc-dma-*`, and, for hardening, randomized buckets.
* Free memory returns to the **owning CPU/slab**, so cross-CPU free patterns cost more.
* `ksize(p)` gives usable size (>= requested). `krealloc` can grow in place.

## 2.6 Per-CPU memory

```
   alloc_percpu(struct stats)                  per_cpu_ptr(p, cpu) = p + __per_cpu_offset[cpu]
   +---------------------------------+         
   | percpu chunk (vmalloc-backed)   |         CPU0 area   CPU1 area   CPU2 area  ...
   |  [CPU0 copy][CPU1 copy] ...     |  --->   [ stats ]   [ stats ]   [ stats ]
   +---------------------------------+         each in its own cache lines -> no bouncing

   this_cpu_inc(p->count)   : single instruction on x86 (incl gs-segment prefix), IRQ-safe, preempt-safe
   this_cpu_ptr(p)          : only valid while preemption is disabled (else you may migrate!)
   get_cpu_ptr()/put_cpu_ptr() : preempt_disable + pointer
```

Per-CPU data removes *sharing*, not *concurrency*: an interrupt on the same CPU can still interleave with your
read-modify-write. You either use `this_cpu_*` ops (atomic wrt local interrupts), disable IRQs/BH, or use
`local_lock_t` (a lock that is a no-op on non-RT but lockdep-visible, and a real per-CPU lock on RT).

---

# 3. Discipline 1: Allocation context

> **Definition.** *Allocation context* is the set of constraints under which an allocation request must be
> satisfied: **may I sleep? may I start I/O? may I re-enter the filesystem? which memory zone? which NUMA
> node? who is billed? how hard should the allocator try?** In the kernel that set is encoded in a `gfp_t`
> bitmask ("Get Free Pages" flags), plus an implicit per-task scope in `current->flags`.

## 3.1 Anatomy of `gfp_t`

```
   gfp_t = [ zone modifiers ] | [ mobility / placement ] | [ watermark ] | [ reclaim behaviour ] | [ action ]

   ZONE (where physically)         __GFP_DMA  __GFP_DMA32  __GFP_HIGHMEM  __GFP_MOVABLE
   MOBILITY / PLACEMENT            __GFP_RECLAIMABLE  __GFP_WRITE  __GFP_HARDWALL(cpuset)
                                   __GFP_THISNODE  __GFP_ACCOUNT(memcg)
   WATERMARK (how deep into        __GFP_HIGH (may use emergency reserves; GFP_ATOMIC)
   reserves)                       __GFP_MEMALLOC / __GFP_NOMEMALLOC
   RECLAIM (how hard / what is     __GFP_DIRECT_RECLAIM  (caller may sleep and reclaim itself)
   allowed during reclaim)         __GFP_KSWAPD_RECLAIM  (may wake kswapd, async)
                                   __GFP_IO   (may start physical I/O, e.g. swap-out)
                                   __GFP_FS   (may call into filesystem: shrinkers, writeback)
                                   __GFP_RETRY_MAYFAIL  __GFP_NORETRY  __GFP_NOFAIL
   ACTION                          __GFP_ZERO  __GFP_NOWARN  __GFP_COMP  __GFP_NOLOCKDEP
```

The composite flags you actually write (definitions from `include/linux/gfp_types.h`):

```
 GFP_ATOMIC   = __GFP_HIGH | __GFP_KSWAPD_RECLAIM
                 -> never sleeps; may dip into reserves; MAY FAIL; wakes kswapd.
 GFP_NOWAIT   = __GFP_KSWAPD_RECLAIM | __GFP_NOWARN
                 -> never sleeps; does NOT use reserves; MAY FAIL; quiet.
 GFP_KERNEL   = __GFP_RECLAIM | __GFP_IO | __GFP_FS            (RECLAIM = DIRECT | KSWAPD)
                 -> the default for process context; may sleep, reclaim, do I/O, enter FS.
 GFP_KERNEL_ACCOUNT = GFP_KERNEL | __GFP_ACCOUNT
                 -> same, charged to the current task's memcg (use for user-triggerable objects).
 GFP_NOFS     = __GFP_RECLAIM | __GFP_IO                       -> may sleep, no FS re-entry.
 GFP_NOIO     = __GFP_RECLAIM                                  -> may sleep, no I/O, no FS.
 GFP_USER     = GFP_KERNEL | __GFP_HARDWALL                    -> memory for userspace/kernel use.
 GFP_HIGHUSER = GFP_USER | __GFP_HIGHMEM
 GFP_HIGHUSER_MOVABLE = GFP_HIGHUSER | __GFP_MOVABLE           -> anonymous/page-cache pages.
 GFP_DMA / GFP_DMA32 -> constrain to <16MiB / <4GiB (prefer the DMA API instead).
```

## 3.2 The decision tree for choosing the flag

```
            Can this code path sleep?
            (not in irq / softirq / under spinlock / rcu_read_lock / preempt-off / irqs-off)
                       |
          +------------+-------------+
          | NO                       | YES
          v                          v
   Can failure be handled       Is the code part of a path that reclaim itself depends on?
   AND is it latency critical?  (filesystem, block layer, writeback, runtime-suspend of storage)
          |                          |
   +------+------+            +------+-------------------------+
   | yes         | no         | NO                             | YES
   v             v            v                                v
 GFP_NOWAIT   GFP_ATOMIC    GFP_KERNEL                  holding FS locks / in transaction?
 (opportunistic) (needs       (+ _ACCOUNT if                   |-- yes: memalloc_nofs_save() scope + GFP_KERNEL
                 reserves)     user-triggerable)               |-- block / device in I/O path: memalloc_noio_save()
                                                               |-- need to guarantee progress: mempool / bioset
```

## 3.3 What actually happens inside the allocator (`__alloc_pages` slow path)

```
   __alloc_pages(gfp, order)
        |
        v
   FAST PATH: get_page_from_freelist() with watermark = LOW
        |  success --------------------------------------------------------------> return page
        | fail
        v
   __alloc_pages_slowpath()
        |
        |--(1) wake kswapd (if __GFP_KSWAPD_RECLAIM)        <- GFP_ATOMIC / NOWAIT STOP HERE IF NO LUCK
        |--(2) retry freelist with watermark = MIN (+ reserves if __GFP_HIGH / ALLOC_HARDER)
        |         success --------------------------------------------------------> return page
        |--(3) if !__GFP_DIRECT_RECLAIM  ------------------------------------------> FAIL (NULL)
        |--(4) COMPACTION (for order > 0: defragment to build contiguous block)
        |--(5) DIRECT RECLAIM: this task scans LRU, shrinks slab (shrinkers need __GFP_FS),
        |         writes back (needs __GFP_IO)                         <-- THIS IS WHERE YOU SLEEP
        |--(6) retry freelist
        |--(7) __GFP_NORETRY ? ----------------------------------------------------> FAIL
        |--(8) costly order (> 3) and not __GFP_RETRY_MAYFAIL/NOFAIL? ------------> FAIL
        |--(9) OOM KILLER (only if __GFP_FS set; not for NORETRY/costly) -> kills a victim, loop
        |         no __GFP_FS => cannot OOM-kill => allocation can FAIL even when small
        v
   loop until success, or give up per the rules above (NOFAIL never gives up)
```

Practical consequences:

* **Small (order <= 3, i.e. <= 32 KiB) GFP_KERNEL allocations "practically never fail"** because the allocator
  retries and OOM-kills. This is an *implementation detail*, never a contract. You must still check for NULL:
  memcg limits, `__GFP_NORETRY` callers, fault injection, and a changed kernel all invalidate it.
* **Order > 3** allocations can fail on any fragmented system. Use `kvmalloc` or scatter lists.
* `GFP_ATOMIC` is *the* most failure-prone flag; treat its failure as normal operation (drop a packet,
  postpone, use a preallocated fallback).

## 3.4 The reclaim-recursion deadlock (why `GFP_NOFS` / `GFP_NOIO` exist)

```
   Thread A (filesystem write path)                       Reclaim (same thread A, re-entered)
   ----------------------------------                     -------------------------------------
   mutex_lock(&fs->journal_lock);   <-- holds L
   p = kmalloc(n, GFP_KERNEL);      ---> memory tight ---> direct reclaim
                                          |
                                          +--> shrinker / writeback callback into the FS
                                                    |
                                                    +--> mutex_lock(&fs->journal_lock)  <-- needs L
                                                                 |
                                         DEADLOCK: A waits for A -------+

   The same shape with I/O: a block driver, in its I/O submission path, allocates with GFP_KERNEL; reclaim
   decides to write back dirty pages to *this very device*, which is blocked waiting for the allocation.
```

Fixes, in order of preference:

1. **Scoped constraint** (preferred, modern): mark the *region*, not each call site.

```
   unsigned int nofs = memalloc_nofs_save();   /* sets PF_MEMALLOC_NOFS on current */
   ...                                          /* every allocation in here silently loses __GFP_FS */
   memalloc_nofs_restore(nofs);                 /* restore the previous state (nests correctly) */

   memalloc_noio_save()/restore()      -> clears __GFP_IO and __GFP_FS
   memalloc_noreclaim_save()/restore() -> PF_MEMALLOC: "I AM reclaim" (use only inside reclaim code)
   memalloc_pin_save()/restore()       -> long-term pinning: allocate from non-movable zone/CMA-avoid
```
   `current_gfp_context(gfp)` applies the scope to the request inside the allocator, so a library function
   that was passed `GFP_KERNEL` is automatically downgraded. Ideal for generic helpers such as `kvmalloc`.
2. Explicit `GFP_NOFS`/`GFP_NOIO` at call sites (legacy; easy to forget one site).
3. **Mempools/bio sets**: reserve objects at init so the I/O path never needs reclaim to proceed.

## 3.5 Which allocator?

```
   Need memory
     |
     +-- one typed object, created/destroyed frequently ----------> kmem_cache_create() + kmem_cache_alloc()
     |       (constructor, alignment, SLAB_HWCACHE_ALIGN, SLAB_ACCOUNT, SLAB_TYPESAFE_BY_RCU, usercopy region)
     |
     +-- small/medium, arbitrary size, physically contiguous OK --> kmalloc / kzalloc / kmalloc_array / kcalloc
     |
     +-- maybe big (>= 1 page) or size controlled by user, ------> kvmalloc / kvzalloc / kvmalloc_array
     |   physical contiguity NOT required                          (frees with kvfree; GFP_KERNEL-ish only)
     |
     +-- whole pages, page alignment, or you control the order --> alloc_pages / __get_free_pages / get_zeroed_page
     |
     +-- large, virtually contiguous, never DMA'd directly ------> vmalloc / vzalloc  (vfree)
     |
     +-- per-CPU counters/stats ---------------------------------> alloc_percpu() / free_percpu()
     |
     +-- must make progress under memory pressure ---------------> mempool_create_*() (reserve of min_nr elems)
     |
     +-- tied to a struct device's bound lifetime ---------------> devm_kzalloc() and friends
     |
     +-- device DMA ---------------------------------------------> dma_alloc_coherent / dma_pool_* / dma_map_*
     |                                                              (never use virt_to_phys for DMA)
     +-- huge, physically contiguous, boot/driver-specific ------> CMA / memblock early / hugetlb
```

| API | Contiguity | Zeroed? | Context | Free with | Notes |
|---|---|---|---|---|---|
| `kmalloc(n,gfp)` | phys+virt | no | any (gfp-dependent) | `kfree` | max `KMALLOC_MAX_SIZE` (4 MiB, order 10) |
| `kzalloc(n,gfp)` | phys+virt | yes | " | `kfree` | |
| `kmalloc_array(n,sz,gfp)` / `kcalloc` | phys+virt | no / yes | " | `kfree` | **overflow-checked** `n*sz` |
| `kmalloc_node(.., nid)` | phys+virt | no | " | `kfree` | NUMA-local |
| `kvmalloc(n,gfp)` | virt only if fallback | no | **may sleep**, no `GFP_ATOMIC` | `kvfree` | tries kmalloc (no retry) then vmalloc |
| `vmalloc(n)` | virt only | no | may sleep | `vfree` | slow, TLB pressure |
| `kmem_cache_alloc(c,gfp)` | phys+virt | opt. | any | `kmem_cache_free` | fixed-size objects |
| `alloc_pages(gfp,order)` | phys+virt | opt. `__GFP_ZERO` | any | `__free_pages` | returns `struct page *` |
| `mempool_alloc(p,gfp)` | per backend | no | sleeps if `DIRECT_RECLAIM` | `mempool_free` | **cannot fail** with `GFP_KERNEL` |
| `devm_kzalloc(dev,n,gfp)` | phys+virt | yes | process | automatic | freed at driver detach |
| `alloc_percpu(T)` | per-CPU | yes | process | `free_percpu` | |
| `struct_size(p,member,n)` | helper | | | | overflow-safe size of flexible-array struct |

## 3.6 C examples

### 3.6.1 Allocate outside the lock, publish inside it

```c
/* WRONG: GFP_KERNEL under a spinlock: may sleep while atomic -> "BUG: sleeping function called from invalid context" */
spin_lock(&tbl->lock);
e = kzalloc(sizeof(*e), GFP_KERNEL);     /* BUG */
...
spin_unlock(&tbl->lock);

/* RIGHT 1: allocate first (fallible, sleepable phase), then lock, then publish (infallible phase). */
e = kzalloc(sizeof(*e), GFP_KERNEL);
if (!e)
	return -ENOMEM;
init_entry(e, key);
spin_lock(&tbl->lock);
list_add(&e->node, &tbl->head);          /* cannot fail */
spin_unlock(&tbl->lock);

/* RIGHT 2: when you cannot know in advance (e.g. resize decision made under the lock):
 *          drop lock, allocate, retake lock, RE-VALIDATE. */
retry:
spin_lock(&tbl->lock);
if (tbl->nr == tbl->cap) {
	spin_unlock(&tbl->lock);
	new = kvmalloc_array(tbl->cap * 2, sizeof(*new), GFP_KERNEL);
	if (!new)
		return -ENOMEM;
	spin_lock(&tbl->lock);
	if (tbl->nr != tbl->cap) {           /* someone else resized */
		spin_unlock(&tbl->lock);
		kvfree(new);
		goto retry;
	}
	/* ... swap in `new`, remember `old` ... */
}
```

### 3.6.2 Letting the caller choose

```c
/* Library functions take gfp_t so the *caller*, who knows the context, decides. */
struct pkt *pkt_alloc(size_t len, gfp_t gfp)
{
	struct pkt *p = kzalloc(struct_size(p, data, len), gfp);   /* flexible array member, overflow-safe */

	if (!p)
		return NULL;
	p->len = len;
	return p;
}

/* process context: */      p = pkt_alloc(len, GFP_KERNEL);
/* NAPI/softirq/irq:  */    p = pkt_alloc(len, GFP_ATOMIC);
/* opportunistic fast path, has a slow fallback: */
                             p = pkt_alloc(len, GFP_NOWAIT);
```

### 3.6.3 Scoped context + `kvmalloc`

```c
static int fs_commit(struct fs *fs)
{
	unsigned int nofs;
	void *buf;
	int ret;

	mutex_lock(&fs->journal_lock);
	nofs = memalloc_nofs_save();                 /* from here, GFP_KERNEL means GFP_NOFS */
	buf = kvmalloc_array(fs->nr, sizeof(u64), GFP_KERNEL);   /* kvmalloc honors the scope too */
	if (!buf) {
		ret = -ENOMEM;
		goto out;
	}
	ret = do_commit(fs, buf);
	kvfree(buf);
out:
	memalloc_nofs_restore(nofs);
	mutex_unlock(&fs->journal_lock);
	return ret;
}
```

### 3.6.4 Dedicated cache with accounting

```c
static struct kmem_cache *conn_cache;

static int __init conn_init(void)
{
	conn_cache = kmem_cache_create("conn", sizeof(struct conn),
				       __alignof__(struct conn),
				       SLAB_HWCACHE_ALIGN | SLAB_ACCOUNT, /* bill the creating cgroup */
				       NULL);
	return conn_cache ? 0 : -ENOMEM;
}

struct conn *conn_new(void)
{
	return kmem_cache_zalloc(conn_cache, GFP_KERNEL_ACCOUNT);   /* user-triggerable => accounted */
}

void conn_free(struct conn *c) { kmem_cache_free(conn_cache, c); }
static void __exit conn_exit(void) { rcu_barrier(); kmem_cache_destroy(conn_cache); }
```

### 3.6.5 Context-sensitive hazards checklist

| Mistake | Symptom | Fix |
|---|---|---|
| `GFP_KERNEL` under `spin_lock`/`rcu_read_lock`/irq | `BUG: sleeping function called from invalid context` (needs `CONFIG_DEBUG_ATOMIC_SLEEP`) | preallocate, or `GFP_ATOMIC` + handle failure |
| `GFP_KERNEL` while holding an FS/IO lock | rare memory-pressure deadlock | `memalloc_nofs_save()` / `noio_save()` |
| `GFP_ATOMIC` for convenience in process ctx | spurious ENOMEM under load, drains reserves | use `GFP_KERNEL` when you can sleep |
| `in_interrupt()` to choose flags | wrong flag after refactor | take `gfp_t` from the caller |
| `kmalloc` for 1 MiB user-sized buffer | order-8 failure on fragmented systems | `kvmalloc` |
| `vmalloc` memory handed to DMA / `virt_to_phys` | corruption | `dma_alloc_*`, `kmalloc`, or map via sg list |
| `__GFP_NOFAIL` in a hot path | unbounded stall, livelock | design a failure path; use mempool |
| Missing `__GFP_ACCOUNT` on user-driven objects | cgroup memory escape / DoS | `GFP_KERNEL_ACCOUNT`, `SLAB_ACCOUNT` |
| RT: `GFP_ATOMIC` allocation under `raw_spinlock_t` | RT splat (slab locks sleep on RT) | avoid allocating under raw locks |

## 3.7 Rust: allocation context is explicit in every call

Rust-for-Linux removes the infallible allocation APIs from `alloc`. **Every allocation takes a `Flags` value
and returns `Result`**, so the context question cannot be forgotten, though *choosing the right one* is
still on you (the type system does not yet encode "atomic context"; the out-of-tree `klint` checker does
enforce "no sleeping while preempt count > 0").

> *Illustrative; targets the `kernel::alloc` module (`KBox`, `KVec`, `Flags`) of roughly 6.12+.*

```rust
use kernel::alloc::{flags, KBox, KVec, KVVec};
use kernel::prelude::*;

// GFP_KERNEL: process context, may sleep.
fn make_state() -> Result<KBox<State>> {
    // KBox::new(value, flags) -> Result<KBox<T>, AllocError>; `?` converts AllocError to Error(ENOMEM)
    let b = KBox::new(State::default(), flags::GFP_KERNEL)?;
    Ok(b)
}

// Combine flags with `|`, e.g. zeroed.
fn zeroed_buf(n: usize) -> Result<KVec<u8>> {
    let mut v = KVec::with_capacity(n, flags::GFP_KERNEL | flags::__GFP_ZERO)?;
    v.resize(n, 0, flags::GFP_KERNEL)?;          // growing is also fallible and takes flags
    Ok(v)
}

// Large / may-be-fragmented: KVVec = kvmalloc-backed vector (fallback to vmalloc).
fn big_table(n: usize) -> Result<KVVec<u64>> {
    KVVec::with_capacity(n, flags::GFP_KERNEL)
}

// Atomic context: GFP_ATOMIC, and the caller MUST handle failure; this is normal.
fn push_event(q: &mut KVec<Event>, ev: Event) -> Result {
    q.push(ev, flags::GFP_ATOMIC)?;              // Err(ENOMEM) propagates; no panic, no abort
    Ok(())
}
```

C-to-Rust mapping for this chapter:

| C | Rust (kernel crate) |
|---|---|
| `kmalloc(sizeof(T), gfp)` | `KBox::new(val, gfp)?` |
| `kzalloc` | `KBox::new(T::default(), gfp)?` or `gfp \| __GFP_ZERO` |
| `kmalloc_array` + manual growth | `KVec::with_capacity(n, gfp)?`, `push(x, gfp)?`, `reserve(n, gfp)?` |
| `kvmalloc` | `KVBox`, `KVVec` |
| `vmalloc` | `VBox`, `VVec` |
| `kmem_cache` | (no stable safe wrapper; use C helper / `bindings`) |
| `memalloc_nofs_save` | (call via bindings, keep the scope in a guard type) |
| `might_sleep()` | `klint` static check; runtime `might_sleep` debugging remains |

---

# 4. Discipline 2: Memory ownership

> **Definition.** The **owner** of a piece of memory is the entity that (a) has the right to mutate it
> exclusively *or* coordinates mutation, and (b) is **responsible for releasing it exactly once**. Everyone
> else is a **borrower**: they may use it only while the owner (or a reference they hold) keeps it alive.
> C has no compiler support for this. Ownership in kernel C lives in **conventions, naming, comments, and
> annotations**. Rust encodes it in the type system. A good kernel programmer thinks in Rust terms even when
> writing C.

## 4.1 The ownership vocabulary

```
   +-----------------+----------------------------------------------------------------------------+
   | Term            | Meaning                                                                    |
   +-----------------+----------------------------------------------------------------------------+
   | Exclusive owner | Exactly one pointer "owns" the memory. Free it when done.                  |
   | Borrower        | Uses the pointer for a bounded time; must not free; must not retain it     |
   |                 | beyond the lender's guarantee (call duration, lock hold, RCU section).     |
   | Shared owner    | Holds a counted reference (kref/refcount_t). Last one to drop frees.       |
   | Container owner | The data structure owns its elements; removing from it transfers ownership |
   |                 | to the remover (e.g. list_del -> you free it).                             |
   | Scope owner     | Lifetime bound to a lexical scope (stack, __free(), guard()).              |
   | Device owner    | Lifetime bound to driver<->device binding (devm_* / devres).               |
   | Deferred owner  | Memory handed to RCU / a workqueue / a timer, which frees it later.        |
   +-----------------+----------------------------------------------------------------------------+
```

## 4.2 The five ownership patterns in real kernel code

```
 (A) CALLER OWNS / BORROWED                       (B) CONTAINER OWNS
     int foo(const struct bar *b);                    +--------+      +------+  +------+  +------+
     callee reads, never frees, never stores.         | list   |----->| elem |->| elem |->| elem |
                                                      | head   |      +------+  +------+  +------+
                                                      +--------+   list_del(&e->node)  => YOU own e
                                                      list_add stores pointer; it does not copy
                                                      and does not take ownership semantics beyond
                                                      "reachable until removed".

 (C) REFERENCE-COUNTED (SHARED)                   (D) MANAGED (devres / cleanup scopes)
     get_device(d)  --> ref++                          devm_kzalloc(dev, ...)  -> freed on unbind
     put_device(d)  --> ref--, release() at 0          __free(kfree) p = ...   -> freed at scope exit
     Each holder owns ONE reference.                   Ownership is implicit => document lifetime!

 (E) DEFERRED (RCU, work, timers)
     call_rcu(&o->rcu, cb): ownership passes to RCU; after the grace period cb frees it.
     queue_work(wq, &o->work): the pending work "owns" a reference that the handler must drop.
```

## 4.3 Naming conventions are the ownership documentation

| Pair | Convention |
|---|---|
| `foo_alloc()` / `foo_free()` | creates / destroys the *memory* (and usually the object) |
| `foo_init()` / `foo_destroy()`/`foo_exit()` | init/teardown of **caller-provided** memory. `destroy` does **not** free the struct itself |
| `foo_create()` / `foo_destroy()` | alloc+init / teardown+free (the pair owns the memory) |
| `foo_get()` / `foo_put()` | take / drop **a reference** |
| `foo_find()` / `foo_lookup()` | **check whether it returns a counted reference**. Names with `_get` (`find_get_page`) do; plain `find` often does not |
| `foo_register()` / `foo_unregister()` | publish to / remove from a subsystem. Ownership rules vary; read the docs |
| `foo_add()` / `foo_del()` | insert/remove from a container. `del` returns ownership to caller |
| `foo_steal()` / `no_free_ptr()` / `take_*()` | explicit ownership **transfer out** |
| `__must_check`, `__free()`, `__acquires()`/`__releases()` | compiler/sparse/static-analysis visible hints |

## 4.4 Ownership transfer: write the contract down

The most common source of double-free and leak bugs is an **unstated transfer contract**. Always specify:

```
   1. On SUCCESS: who owns the object?           (callee / caller / shared)
   2. On FAILURE: who owns the object?           (almost always: caller, "state is unchanged")
   3. Does the call CONSUME or BORROW a reference?
   4. Does it RETURN a new reference (+1) or a borrowed pointer?
```

```
   Timeline of a transfer with correct failure semantics:

   caller                                   callee: registry_add(reg, obj)
   ------                                   ---------------------------------
   obj = obj_alloc();      [caller owns]
   ret = registry_add(reg, obj);  ------->  validates, allocates *its own* bookkeeping (may fail)
                                            if failure: return -E..   (obj untouched, STILL caller's)
                                            else: commit: reg->list add obj;  [registry owns]
   if (ret) { obj_free(obj); return ret; }  <-- caller frees ONLY on failure
   /* on success: obj is no longer ours. We may only touch it via a reference we took beforehand. */
```

```c
/* BUG 1: double free: callee consumed the object, then the caller frees it again on a later error */
ret = registry_add(reg, obj);       /* success: registry owns obj */
if (ret) goto err_free;
ret = other_setup(dev);
if (ret) goto err_free;             /* err_free: kfree(obj) <-- registry still points at it! UAF */

/* BUG 2: use after transfer */
registry_add(reg, obj);
obj->state = READY;                 /* registry may already have handed obj to another CPU (and freed it) */

/* BUG 3: leak: callee fails but frees nothing, caller assumes callee consumed on failure */

/* FIX for 1: undo through the *inverse API*, not by freeing */
err_unreg:
	registry_del(reg, obj);         /* returns ownership to us */
err_free:
	kfree(obj);
```

> **Rule of thumb:** once an object has been *published to something that can run concurrently or
> asynchronously* (list, hash, IRQ handler, workqueue, timer, other thread), it can only be torn down through
> **the inverse of the publishing call**, never by a bare `kfree()`.

## 4.5 Borrowing, with and without a count

A pointer you did not allocate and did not `get()` is *borrowed*. Its validity comes from something else:

```
   Borrow source                      Valid until...                            Typical API
   ---------------------------------  ----------------------------------------  --------------------------
   function argument                  the callee returns                        any
   lock held by you                   you unlock                                 list traversal under mutex
   rcu_read_lock()                    rcu_read_unlock() (object may be "dying") rcu_dereference()
   refcount you hold                  your put()                                get_device(), kref_get()
   preempt/irq disabled (per-cpu)     you re-enable (you may NOT migrate)       this_cpu_ptr()
   embedding parent's lifetime        the parent is freed                       container_of()
```

Never *store* a borrowed pointer unless you convert it to an owned reference first (`kref_get`,
`refcount_inc_not_zero`) while the borrow is still valid.

## 4.6 Annotations that encode ownership/context (sparse, lockdep, compiler)

```c
void  __user   *ubuf;          /* userspace pointer: never dereference, use copy_{from,to}_user */
void  __iomem  *regs;          /* MMIO: use readl/writel */
struct foo __rcu *global_foo;  /* protected by RCU: rcu_dereference()/rcu_assign_pointer() */
int   __percpu *stats;         /* per-cpu pointer: this_cpu_ptr()/per_cpu_ptr() */

void bar(struct x *p) __must_hold(&p->lock);       /* caller must hold the lock */
void lock_it(...)     __acquires(&p->lock);        /* returns with lock held   */
void unlock_it(...)   __releases(&p->lock);        /* returns with lock dropped*/
__must_check int register_thing(...);              /* ignoring the return value is a warning */
struct s { size_t n; u32 data[] __counted_by(n); };/* bounds for fortify/UBSAN_BOUNDS */
void *my_alloc(size_t n) __alloc_size(1) __malloc; /* aliasing / bounds info for the compiler */
```

## 4.7 Ownership across the user/kernel boundary

```
   USER SPACE                                   KERNEL
   ----------                                   -------------------------------------------------
   user pointer ptr (untrusted, can change      NEVER keep a user pointer and read it twice
   under you from another thread)               (double-fetch/TOCTOU).

   ioctl(fd, CMD, &req)  ---------------------> struct req kreq;
                                                if (copy_from_user(&kreq, ureq, sizeof(kreq)))   /* snapshot ONCE */
                                                        return -EFAULT;
                                                validate(&kreq);              /* validate the COPY */
                                                use(&kreq);                   /* use the same copy */
   variable-length:  buf = memdup_user(ubuf, len);   /* kmalloc + copy; returns ERR_PTR */
                     if (IS_ERR(buf)) return PTR_ERR(buf);   ...   kfree(buf);
```

* `copy_from_user()` returns the number of bytes **not** copied (0 on success), *not* an errno.
* Never hold a spinlock across `copy_*_user` (it can page-fault and sleep, and the fault path takes
  `mmap_lock`). Copy to a stack/heap temp, then lock.
* `access_ok()` + `__get_user()` pairs are for experts only; prefer `get_user()`/`copy_*`.

## 4.8 Embedding, `container_of`, and who owns the container

```
   struct my_dev {                 allocation:        one kzalloc() block
       struct device dev;   <---+  +------------------------------+
       struct kref   ref;       |  | struct my_dev                |
       void *buf;               |  |  +--------------+  ...       |
   };                           |  |  | struct device|            |
                                |  |  +--------------+            |
   Subsystem holds ONLY a       |  +------------------------------+
   `struct device *`. When its  |     ^
   refcount hits 0 it calls     +-----|-- container_of(dev, struct my_dev, dev)
   dev->release(dev), and the          +-> release() frees the WHOLE struct my_dev.
   *release callback* of the
   embedded object frees the container. NEVER kfree(my_dev) yourself after device_initialize().
```

## 4.9 Managed ownership: devres (`devm_*`)

```
   probe(dev)                                                          unbind / remove(dev)
   ----------                                                          ----------------------
   a = devm_kzalloc(dev, ...)        push release node A  \             run release nodes in
   b = devm_ioremap(dev, ...)        push release node B   >  stack ->  REVERSE order: C, B, A
   c = devm_request_irq(dev, ...)    push release node C  /             (so IRQ is freed first)
```

Pitfalls:

* `devm_` memory dies at **driver unbind**, **not** when the last user closes a file/fd. A character device
  whose `open` file still references `devm` memory after hot-unplug is a classic use-after-free. Use a
  refcounted object (`kref`) for anything that can outlive the binding, and let `devm_add_action_or_reset()`
  drop the driver's reference.
* Don't `kfree()` a `devm_` allocation (use `devm_kfree()` if you must); don't mix.
* Order of `devm_` calls **is** your teardown order. Put things that can trigger callbacks (IRQ, timers,
  work) *after* the memory they use.

## 4.10 Scope-based ownership: `<linux/cleanup.h>` (6.5+)

```c
#include <linux/cleanup.h>

/* __free(): destructor runs automatically at scope exit unless ownership was transferred */
static struct widget *widget_create(void)
{
	struct widget *w __free(kfree) = kzalloc(sizeof(*w), GFP_KERNEL);   /* owned by the scope */
	if (!w)
		return NULL;

	if (widget_setup(w))
		return NULL;                       /* w is kfree()d automatically */

	return_ptr(w);                         /* = return no_free_ptr(w): transfer ownership OUT */
}

/* guard(): scope-bound locking, release in reverse order of acquisition */
static int widget_poke(struct widget *w)
{
	guard(mutex)(&w->lock);                /* unlocked on every return path */
	if (w->dead)
		return -ENODEV;
	return do_poke(w);
}

static void widget_stats(struct widget *w)
{
	scoped_guard(spinlock_irqsave, &w->slock) {   /* lock only inside the braces */
		w->hits++;
	}
	/* lock already released here */
}
```

Define your own: `DEFINE_FREE(name, type, expr)` and `DEFINE_GUARD(name, type, lock_expr, unlock_expr)`.
**Do not mix `goto`-based unwinding and `__free()` variables in the same function** (jumping over an
initialized cleanup variable is a compile error with newer compilers). Use one style per function.

## 4.11 Rust: ownership as types

> *Illustrative; check `rust/kernel/{alloc,sync,types}.rs` in your tree.*

```
   C concept                         Rust type                    What the compiler enforces
   --------------------------------- ---------------------------- ---------------------------------------
   exclusive heap object             KBox<T>                      one owner; move = transfer; Drop = free
   private-until-published           UniqueArc<T>                 mutable ONLY while exclusive
   shared refcounted (own struct)    Arc<T>                       immutable shared; clone = refcount++
   borrowed, no refcount traffic     ArcBorrow<'a, T>             cannot outlive the borrowed Arc
   C-refcounted object (device,..)   ARef<T>                      AlwaysRefCounted: inc/dec via C helpers
   never-moved object (self-ptrs)    Pin<KBox<T>>, #[pin_data]    pinned: address is stable
   opaque C struct                   Opaque<T>                    interior mutability + no aliasing UB
   hand a pointer to C as void *     ForeignOwnable               into_foreign / borrow / from_foreign
   scope-exit cleanup                Drop, ScopeGuard             deterministic destructor
   device-bound resource             Devres<T>, Registration<T>   resource dies at unbind, access checked
```

```rust
use kernel::prelude::*;
use kernel::sync::{Arc, UniqueArc};
use kernel::alloc::flags::GFP_KERNEL;

struct Session { id: u32, name: KVec<u8> }

fn build() -> Result<Arc<Session>> {
    // PRIVATE phase: UniqueArc gives &mut access; nobody else can see it yet.
    let mut u = UniqueArc::new(Session { id: 0, name: KVec::new() }, GFP_KERNEL)?;
    u.id = 42;                                       // initialize completely...
    u.name.extend_from_slice(b"alpha", GFP_KERNEL)?; // ...fallible work happens HERE (before publish)

    // PUBLISH: consuming conversion. After this only shared (&) access exists.
    Ok(u.into())
}

fn use_it() -> Result {
    let s = build()?;          // owner #1
    let s2 = s.clone();        // owner #2, refcount_t++ (no allocation, cannot fail)
    drop(s);                   // refcount--
    pr_info!("id={}\n", s2.id);
    Ok(())                     // s2 dropped -> refcount hits 0 -> Session dropped -> memory freed
}
```

Handing ownership to C (callback context pointers):

```rust
// Ownership moves INTO the C subsystem as an opaque pointer.
let ptr: *mut c_void = Arc::into_foreign(session);          // refcount unchanged; Rust no longer owns it

// In a C->Rust callback: BORROW without touching the refcount.
// SAFETY: ptr came from Arc::into_foreign and has not been passed to from_foreign yet.
let borrowed = unsafe { <Arc<Session> as ForeignOwnable>::borrow(ptr) };

// At teardown: take ownership BACK exactly once.
// SAFETY: same provenance; no borrows remain (C guarantees no further callbacks).
drop(unsafe { <Arc<Session> as ForeignOwnable>::from_foreign(ptr) });
```

What Rust **does not** solve for you: *when* the C side stops calling you (the `SAFETY` comments carry that
proof), deadlocks, and ordering choices. It removes use-after-free, double free, leak-on-early-return, and
most data races in safe code.

Field drop order matters: **struct fields drop in declaration order (top to bottom)**, locals in reverse
declaration order. Put a registration handle (e.g. an IRQ/misc-device registration) *before* the data its
callbacks use only if you want it torn down *first*. This mirrors `devm` stack semantics.

---

# 5. Discipline 3: Allocation failure

> **Definition.** Allocation failure is *a normal control-flow outcome*, not an exceptional one. Your design
> must define, **for every allocation, what state the world is left in when it returns NULL**.

## 5.1 When allocations fail

```
 +--------------------------------+---------------------------------------------------------------+
 | Situation                      | Failure behaviour                                             |
 +--------------------------------+---------------------------------------------------------------+
 | GFP_ATOMIC / GFP_NOWAIT        | Fails readily. Part of normal operation under load.           |
 | GFP_KERNEL, order <= 3         | "Almost never" (retry + OOM kill). NOT a contract.            |
 | GFP_KERNEL, order > 3          | Fails when fragmented. Compaction may or may not rescue it.   |
 | GFP_NOFS / GFP_NOIO            | Can fail: no OOM kill without __GFP_FS.                       |
 | __GFP_NORETRY / RETRY_MAYFAIL  | Explicitly allowed to fail after limited effort.              |
 | __GFP_ACCOUNT, memcg at limit  | Fails / triggers memcg OOM even with plenty of global free.   |
 | vmalloc                        | Fails on VA exhaustion, page-table alloc failure, signals     |
 |                                | pending (fatal signal aborts vmalloc in newer kernels).       |
 | __GFP_NOFAIL                   | Never returns NULL; may loop forever instead (stall).         |
 | Fault injection (failslab ..)  | Fails by design, to test your error paths.                    |
 +--------------------------------+---------------------------------------------------------------+
```

## 5.2 The five strategies, from best to worst

```
   1. AVOID  (preallocate)     allocate at init / before taking locks / before the point of no return.
   2. FAIL UP (propagate)      unwind completely, return -ENOMEM; caller decides. Default for control paths.
   3. DEGRADE (fallback)       smaller buffer, slower algorithm, drop the optional feature, drop the packet.
   4. DEFER (retry later)      queue work / timer and try again in process context with GFP_KERNEL.
   5. GUARANTEE (reserve)      mempool/bioset/per-CPU reserve so forward progress cannot depend on the allocator.
   X. NOFAIL (last resort)     __GFP_NOFAIL: only when failing is unrecoverable AND short-lived AND sleepable.
```

## 5.3 The central design principle: fallible phase, commit point, infallible phase

```
   +--------------------------+     +----------------+     +--------------------------+
   |   FALLIBLE PHASE         |     |  COMMIT POINT  |     |   INFALLIBLE PHASE       |
   |  - allocate everything   | --> | (single point; | --> |  - list_add, hlist_add   |
   |  - acquire resources     |     |  often under a |     |  - pointer assignment    |
   |  - validate inputs       |     |  lock)         |     |  - counter updates       |
   |  Any failure: unwind     |     |                |     |  - nothing may fail      |
   |  private state only.     |     |                |     |  - nothing to unwind     |
   +--------------------------+     +----------------+     +--------------------------+
   Objects are PRIVATE here           publish happens          Objects are SHARED here;
   (free them with kfree)             (release semantics)      teardown goes through
                                                               the inverse of publish.
```

This is what makes "all-or-nothing" semantics possible: if you must allocate while the structure is already
partially modified, you have no clean rollback. **Preallocate everything the infallible phase will need**:

```c
/* Insert N items atomically into a list: preallocate all nodes first. */
LIST_HEAD(staged);
for (i = 0; i < n; i++) {
	e = kzalloc(sizeof(*e), GFP_KERNEL);
	if (!e) {
		ret = -ENOMEM;
		goto err_free_staged;            /* nothing public was touched */
	}
	e->val = vals[i];
	list_add_tail(&e->node, &staged);
}
spin_lock(&tbl->lock);
list_splice_tail_init(&staged, &tbl->head);   /* O(1), infallible commit */
spin_unlock(&tbl->lock);
return 0;

err_free_staged:
	list_for_each_entry_safe(e, tmp, &staged, node) {
		list_del(&e->node);
		kfree(e);
	}
	return ret;
```

## 5.4 Unwinding with the `goto` ladder (the kernel idiom)

```
   step 1 acquire A  ----------+
   step 2 acquire B  -------+  |        failure at step 3 jumps to err_b, which releases B then falls
   step 3 acquire C  --X    |  |        through to err_a, which releases A. Labels are in REVERSE order
                       |    |  |        of acquisition and each label name says WHAT IT UNDOES.
                       v    |  |
   err_b:   release B <-----+  |
   err_a:   release A <--------+
   return err;
```

```c
struct session *session_create(struct dev *d, size_t nbufs)
{
	struct session *s;
	int ret;

	s = kzalloc(sizeof(*s), GFP_KERNEL);                       /* A */
	if (!s)
		return ERR_PTR(-ENOMEM);

	spin_lock_init(&s->lock);                                   /* init BEFORE anything can use s */
	INIT_LIST_HEAD(&s->node);

	s->bufs = kvcalloc(nbufs, sizeof(*s->bufs), GFP_KERNEL);    /* B */
	if (!s->bufs) {
		ret = -ENOMEM;
		goto err_free_s;
	}

	s->wq = alloc_workqueue("sess-%s", WQ_UNBOUND, 0, dev_name(d->dev));   /* C */
	if (!s->wq) {
		ret = -ENOMEM;
		goto err_free_bufs;
	}

	ret = request_irq(d->irq, sess_irq, IRQF_SHARED, "sess", s);   /* D: ALSO a publish: handler may run NOW */
	if (ret)
		goto err_destroy_wq;

	/* ---- commit point: nothing below may fail ---- */
	spin_lock(&d->lock);
	list_add_tail(&s->node, &d->sessions);
	spin_unlock(&d->lock);
	return s;

err_destroy_wq:
	destroy_workqueue(s->wq);
err_free_bufs:
	kvfree(s->bufs);
err_free_s:
	kfree(s);
	return ERR_PTR(ret);
}
```

Notes:

* `request_irq()` is *both fallible and a publication*. Everything the handler touches must be initialized
  before it. Its undo, `free_irq()`, is synchronous: it waits for a running handler. This is the exception
  to "fallible work comes first": fallible steps that publish need a synchronous inverse.
* Return `ERR_PTR(-ENOMEM)` (not `NULL`) when callers need the errno; **be consistent**: a function returns
  *either* `NULL`-on-failure *or* `ERR_PTR`, never both (callers use `IS_ERR()` vs `!p`).
  `IS_ERR_OR_NULL()` is a smell.
* Use `goto` labels named for what they free, not `err1/err2`.

Same function using scope cleanup (transfer with `no_free_ptr` at the end):

```c
DEFINE_FREE(kvfree, void *, if (!IS_ERR_OR_NULL(_T)) kvfree(_T))   /* only if your tree lacks it */

static struct session *session_create_scoped(struct dev *d, size_t nbufs)
{
	struct session *s __free(kfree) = kzalloc(sizeof(*s), GFP_KERNEL);
	if (!s)
		return ERR_PTR(-ENOMEM);

	void *bufs __free(kvfree) = kvcalloc(nbufs, sizeof(u64), GFP_KERNEL);
	if (!bufs)
		return ERR_PTR(-ENOMEM);            /* s freed automatically */

	spin_lock_init(&s->lock);
	s->bufs = no_free_ptr(bufs);            /* ownership: scope -> s (assign at the END, after all failures) */
	return_ptr(s);                          /* ownership: scope -> caller */
}
```

## 5.5 Forward progress: mempool

When your code is *on the path that frees memory* (block I/O completion, writeback, network RX under
pressure), failing the allocation can deadlock the whole system. A **mempool** holds `min_nr` pre-allocated
elements and hands them out when the underlying allocator fails.

```
   mempool_t  { min_nr = 4, curr_nr, elements[], alloc_fn, free_fn, wait queue }

   mempool_alloc(pool, GFP_NOIO):
      1. try alloc_fn() with gfp minus (DIRECT_RECLAIM|IO)   -- fast, no stalling       -> success: return
      2. take one of the reserved elements[]                  -- guaranteed if any left -> success: return
      3. sleep on pool->wait until another user calls mempool_free()
      4. retry with full reclaim allowed
   mempool_free(elem, pool):  refill reserve first (if curr_nr < min_nr), else give back to allocator.

   GUARANTEE: with a reclaim-capable gfp, mempool_alloc() never returns NULL.
   PRECONDITION: a holder of an element must be able to finish and free it WITHOUT needing a second
                 element from the SAME pool (otherwise N holders each wait for an N+1th: deadlock).
   Size min_nr to the max number of elements simultaneously needed for ONE unit of forward progress.
```

```c
static struct kmem_cache *req_cache;
static mempool_t *req_pool;

req_pool = mempool_create_slab_pool(16, req_cache);        /* 16 reserved requests */
...
req = mempool_alloc(req_pool, GFP_NOIO);                  /* cannot fail; may sleep */
...
mempool_free(req, req_pool);
```

## 5.6 `__GFP_NOFAIL` and `__GFP_RETRY_MAYFAIL`

* `__GFP_NOFAIL`: the allocator never returns NULL (loops/reclaims/kills). Allowed only if the caller can
  sleep (`__GFP_DIRECT_RECLAIM`); warns for orders above 1; **do not** use with `__GFP_NORETRY`. Use when
  "failure here means a half-done on-disk operation we cannot unwind". Document *why* at the call site.
* `__GFP_RETRY_MAYFAIL`: "try hard, but fail rather than invoke the OOM killer". Right for **optional or
  large** allocations where failure has a fallback (e.g., try a big buffer, fall back to a small one).
* `__GFP_NORETRY`: one cheap attempt. Right for opportunistic optimizations. `kvmalloc` uses it internally for the kmalloc attempt.
* `__GFP_NOWARN`: silence the "page allocation failure" report when you *handle* failure on purpose.

```c
/* Opportunistic big buffer with graceful degradation */
buf = kvmalloc(big, GFP_KERNEL | __GFP_NOWARN | __GFP_RETRY_MAYFAIL);
if (!buf) {
	big = SMALL;                           /* degrade */
	buf = kvmalloc(big, GFP_KERNEL);
	if (!buf)
		return -ENOMEM;
}
```

## 5.7 Size arithmetic: failure that doesn't look like failure

```c
/* WRONG: n * size overflows -> small allocation -> heap overflow */
p = kmalloc(n * sizeof(*p), GFP_KERNEL);

/* RIGHT: overflow-checked; returns NULL on overflow */
p = kmalloc_array(n, sizeof(*p), GFP_KERNEL);          /* or kcalloc / kvmalloc_array / kvcalloc */

/* Flexible array member: */
struct msg { u32 len; u8 data[] __counted_by(len); };
m = kzalloc(struct_size(m, data, len), GFP_KERNEL);     /* sizeof(*m) + len, saturating on overflow */
if (m) m->len = len;   /* set the counter immediately after allocation */

/* Explicit helpers (include/linux/overflow.h): */
size_add(a,b)  size_mul(a,b)  array_size(a,b)  array3_size(a,b,c)  check_add_overflow(a,b,&r)  check_mul_overflow(...)
```

User-controlled sizes need **upper bounds before allocation** (otherwise any process can request 4 GiB of
kernel memory), and `GFP_KERNEL_ACCOUNT` to charge it.

## 5.8 Testing failure paths: fault injection

Error paths are the least-tested code in the kernel and the richest source of leaks and double frees.

```
   CONFIG_FAULT_INJECTION=y  CONFIG_FAULT_INJECTION_DEBUG_FS=y
   CONFIG_FAILSLAB=y         CONFIG_FAIL_PAGE_ALLOC=y   CONFIG_FAIL_FUTEX..  (many more)

   # make 10% of slab allocations in *this process only* fail, including sleepable ones
   echo Y   > /sys/kernel/debug/failslab/task-filter
   echo N   > /sys/kernel/debug/failslab/ignore-gfp-wait      # default Y would skip GFP_KERNEL!
   echo 10  > /sys/kernel/debug/failslab/probability          # percent
   echo 1   > /sys/kernel/debug/failslab/interval
   echo -1  > /sys/kernel/debug/failslab/times                # unlimited
   echo 2   > /sys/kernel/debug/failslab/verbose              # print stack of each injected failure
   echo 1   > /proc/self/make-it-fail
   ./exercise_my_driver

   # exhaustive systematic mode: fail exactly the Nth allocation, N = 1,2,3,... (used by syzkaller)
   echo N > /proc/self/fail-nth
```

Combine with **kmemleak** and **KASAN** to find leaks/UAF that the error paths introduce.

## 5.9 Rust: failure is in the type system

Rust removes the temptation to ignore failure: there is no `Box::new(x)` that "can't fail". The `?`
operator plus RAII *is* the goto ladder, and the compiler runs the destructors in the right order.

```rust
use kernel::prelude::*;
use kernel::alloc::{flags::GFP_KERNEL, KBox, KVec};
use kernel::sync::Arc;

struct Session { bufs: KVec<u64>, wq: Wq, irq: IrqReg }

fn session_create(d: &Dev, nbufs: usize) -> Result<Arc<Session>> {
    let mut bufs = KVec::with_capacity(nbufs, GFP_KERNEL)?;       // A  (Err => return, nothing to undo)
    bufs.resize(nbufs, 0, GFP_KERNEL)?;                            // fallible growth
    let wq = Wq::new(c_str!("sess"))?;                             // B  (if this fails, `bufs` is dropped)
    let irq = IrqReg::request(d, handler)?;                        // C  (if this fails, `wq`, then `bufs` dropped)
    // commit: all resources are already owned by locals; building the final object moves them in.
    Arc::new(Session { bufs, wq, irq }, GFP_KERNEL)                // if THIS fails: irq, wq, bufs dropped in reverse
}
// There is no err_* label to forget, no kfree() on the wrong variable, no leak on an early `return`.
```

Pinned, self-referential, or C-linked types use `try_pin_init!`: partially initialized fields are dropped
correctly if a later field's initializer fails:

```rust
#[pin_data]
struct Dev { #[pin] lock: SpinLock<State>, data: KVec<u8>, #[pin] work: Work<Dev> }

let d = KBox::try_pin_init(
    try_pin_init!(Dev {
        lock <- new_spinlock!(State::default(), "Dev::lock"),
        data: KVec::with_capacity(64, GFP_KERNEL)?,      // if this fails, `lock` is torn down automatically
        work <- new_work!("Dev::work"),
    }? Error),
    GFP_KERNEL,
)?;
```

Residual issues in Rust: choosing `GFP_ATOMIC` vs `GFP_KERNEL` (context), and designing the **commit point**
(you still must not make a half-applied change visible before a later fallible step).

---

# 6. Discipline 4: Concurrent access

> **Definition.** Two accesses are **concurrent** if nothing in the program forces one to complete before the
> other begins. A **data race** is two concurrent accesses to the same memory location, at least one a
> write, at least one *not marked* (`READ_ONCE`/`WRITE_ONCE`/atomic/lock-protected). In the Linux kernel
> memory model a data race is not "a harmless stale read": it permits the compiler and CPU to produce
> results that no interleaving of your source lines could produce.

## 6.1 Every source of concurrency in the kernel

```
   +------------------------------------------------------------------------------------------+
   |  1. OTHER CPUs         SMP: every other core runs arbitrary kernel code at the same time.    |
   |  2. PREEMPTION         CONFIG_PREEMPT: a task can be switched out between ANY two          |
   |                        instructions in process context (unless preempt_disable()d).        |
   |                        => same effect as another thread, even on one CPU.                  |
   |  3. INTERRUPTS         A hardirq handler can run between any two instructions on this CPU  |
   |                        (unless local_irq_disable()d). Same CPU, so no cache effects, but   |
   |                        full logical interleaving.                                           |
   |  4. SOFTIRQ/TASKLET/   Run at irq_exit or in ksoftirqd; interleave with process ctx on the  |
   |     TIMER/NAPI         same CPU (unless local_bh_disable()) and run in parallel elsewhere. |
   |  5. WORKQUEUES/KTHREADS Ordinary process contexts; many instances in parallel.             |
   |  6. USERSPACE          Many threads/processes call read/write/ioctl/mmap/close on ONE fd.  |
   |                        ->release can race with in-flight ioctl on a dup'd/shared file.     |
   |  7. LIFECYCLE EVENTS   module unload, device hot-unplug, CPU hotplug, memory hotplug,      |
   |                        suspend/resume, cgroup/namespace teardown, kexec, panic.             |
   |  8. THE HARDWARE       DMA engines, MMIO side effects, device writes to memory you "own".  |
   |  9. THE COMPILER/CPU   Reordering, speculation, store buffers (see chapter 9).             |
   +------------------------------------------------------------------------------------------+
```

## 6.2 Which contexts can race with which? (the lock-type table)

Derived from `Documentation/kernel-hacking/locking.rst`. Reading: "if data is touched by BOTH of these
contexts, the minimum protection you need is the entry".

```
   LEGEND:  None = cannot run concurrently with itself/each other
            SL   = spin_lock()                 (other CPU can interleave, same CPU cannot interrupt)
            SLBH = spin_lock_bh()              (must also stop softirqs on THIS cpu)
            SLI  = spin_lock_irq()/irqsave()   (must also stop hardirqs on THIS cpu)
            ML   = mutex_lock() (only process<->process)

   data shared between...                          protection
   ----------------------------------------------  -------------------------------------------
   process  <->  process (any threads)              ML  (or spin_lock if it cannot sleep)
   process  <->  softirq/tasklet/timer              SLBH
   process  <->  hardirq handler                    SLI (irqsave if caller's irq state unknown)
   softirq  <->  same softirq on other CPU          SL      (the SAME softirq runs on N CPUs)
   tasklet  <->  same tasklet                       None    (a tasklet instance never runs in parallel with itself)
   timer    <->  same timer                         None    (one CPU at a time per timer)
   tasklet  <->  other tasklet / softirq / timer    SL
   hardirq  <->  hardirq of a DIFFERENT irq line    SLI     (different lines run in parallel on different CPUs)
   hardirq  <->  same irq line                      None    (a line is masked while its handler runs; shared lines serialize)
   softirq/tasklet/timer <-> hardirq                SLI
   threaded irq handler <-> its hardirq top half    SLI / or design the split so only one touches it
```

## 6.3 What the compiler and CPU may do to your racy code

```c
int flag;                        /* shared; no annotation */
int data;

/* P0 */                         /* P1 */
data = compute();                while (!flag)         /* compiler: flag is not modified in the loop, */
flag = 1;                            ;                 /*   so load it once -> infinite loop           */
                                 use(data);            /* CPU/compiler: data may be read BEFORE flag */
```

The catalogue of "legal" transformations on an unmarked, racy access (see
`tools/memory-model/Documentation/access-marking.txt`):

```
   Load tearing        64-bit load done as two 32-bit loads (or unaligned): you see half-old/half-new.
   Store tearing       Same for stores; also a compiler may write a constant with several smaller stores.
   Load fusing         Two reads of the same variable merged into one (stale value reused, loop-hoist).
   Store fusing        Two writes merged, intermediate value never visible.
   Invented loads      Compiler re-reads a variable it already read (register pressure): after your
                       "if (x < N)" check x may have CHANGED before the "use(x)".  => TOCTOU on a ghost
   Invented stores     Compiler writes a variable speculatively, or writes a temp to your location.
   Dead-store elim.    Store to a variable "nobody reads" (in the single-threaded view) is deleted.
   Reordering          CPU or compiler reorders independent accesses (chapter 9).
```

## 6.4 Marking accesses: the three legal states of a shared variable

```
   +-----------------------------+------------------------------------------------------------------+
   | State                       | How                                                              |
   +-----------------------------+------------------------------------------------------------------+
   | 1. PROTECTED                | Every access happens with the same lock/RCU-section/exclusive    |
   |                             | ownership. Plain C accesses are then fine and optimal.           |
   | 2. MARKED                   | Lockless: READ_ONCE()/WRITE_ONCE(), atomic_t ops, smp_load_      |
   |                             | acquire/smp_store_release, rcu_dereference/assign_pointer.       |
   |                             | These stop tearing/fusing/invention. They provide NO ordering    |
   |                             | between different variables (except the acquire/release/rcu ones)|
   | 3. INTENTIONALLY RACY       | Statistics, heuristics: wrap in data_race(expr) so KCSAN knows   |
   |                             | you thought about it. Comment why a wrong value is harmless.     |
   +-----------------------------+------------------------------------------------------------------+
   Anything else is a bug even if it "works on x86".
```

```c
/* typical lockless flag + stats */
WRITE_ONCE(dev->stopping, true);                 /* writer side */
if (READ_ONCE(dev->stopping)) return;            /* reader side */

pr_info("drops=%lu\n", data_race(stats->drops)); /* diagnostic read, may be stale; documented as OK */

/* single-fetch a value that someone may change, then use only the local copy */
len = READ_ONCE(req->len);
if (len > MAX_LEN) return -EINVAL;
memcpy(dst, src, len);                           /* same len that was validated */
```

`READ_ONCE`/`WRITE_ONCE` work for naturally aligned scalars up to machine word size (and are specially
handled for larger via `__builtin_memcpy` with a warning). They are **not** a substitute for a lock when you
need a *compound* operation to be atomic.

## 6.5 Read-modify-write: nothing is atomic by default

```
   counter++;        is   LOAD r,[counter]  ;  ADD r,1  ;  STORE [counter],r
                    two CPUs both LOAD 5, both STORE 6  --> one increment LOST   (lost update)

   Fix options, ordered by cost:
     1. this_cpu_inc()/per-CPU counters, sum on read     (no sharing, ~free)
     2. atomic_inc(&v) / atomic_long_inc / atomic64      (lock-prefixed RMW; line bouncing under contention)
     3. spin_lock around the whole compound operation    (needed once the invariant spans >1 variable)
```

```c
/* Check-then-act is NEVER safe unmarked: */
if (!READ_ONCE(p->initialized)) {      /* two CPUs both see 0 ... */
	init(p);                           /* ... both run init(): double init */
	WRITE_ONCE(p->initialized, 1);
}
/* Fix: make the check-and-claim ONE atomic step: */
if (cmpxchg(&p->initialized, 0, 1) == 0)       /* exactly one winner */
	init_winner_path(p);
/* or: if (!test_and_set_bit(0, &p->flags)) ... ; or take a lock. */

/* Lock-free update loop (try_cmpxchg updates `old` on failure => no extra reload) */
int old = atomic_read(&v), new;
do {
	new = min(old + inc, LIMIT);
} while (!atomic_try_cmpxchg(&v, &old, new));
```

**ABA problem.** A cmpxchg only checks *value equality*. If the value goes A -> B -> A between your read and
your cmpxchg, the swap succeeds on state that has changed meaning (classic with lock-free stacks that pop
node A, then A is freed and reallocated at the same address). Defenses: tag/version counters (SLUB's `tid`),
RCU (memory can't be reused during the read section), hazard pointers, or locks.

## 6.6 Hardware reality: cache coherence, bouncing, false sharing

```
          CPU0                         CPU1                         CPU2
   +--------------+            +--------------+            +--------------+
   | regs         |            | regs         |            | regs         |
   | store buffer |            | store buffer |            | store buffer |
   | L1 [line:S]  |            | L1 [line:S]  |            | L1 [      ]  |
   +------+-------+            +------+-------+            +------+-------+
          |   MESI coherence over interconnect / shared L3 (snoop filter or directory)
   =======+============================+============================+========
                              shared L3 / memory

   MESI states of ONE 64-byte line in ONE core's cache:
     M odified  : only copy, dirty.          E xclusive : only copy, clean (silent upgrade to M).
     S hared    : clean, others may have it. I nvalid   : not present.
   A write needs the line in M/E: the core sends an invalidate to others (RFO), waits, then writes.
   => Contended lines "ping-pong" between cores: ~50-200 ns per transfer instead of ~1 ns.
```

```
   FALSE SHARING: unrelated variables in the SAME cache line behave as one contended variable.

   struct stats { u64 rx_cpu0;  u64 rx_cpu1;  u64 rx_cpu2; ... };    // all in one 64B line
   CPU0 writes rx_cpu0 --> invalidates CPU1's copy of the whole line --> CPU1 writes rx_cpu1 --> ...

   Fixes:  per-CPU data (alloc_percpu), ____cacheline_aligned_in_smp on hot fields,
           group read-mostly fields (__read_mostly), split hot writer fields from reader fields,
           inspect layout with `pahole -C struct_name vmlinux`.

   struct ring {
   	unsigned long head ____cacheline_aligned_in_smp;   /* producer writes */
   	unsigned long tail ____cacheline_aligned_in_smp;   /* consumer writes */
   	void *slots[];
   };
```

## 6.7 Lockless and per-CPU building blocks (and their limits)

| Primitive | Safe for | Limit |
|---|---|---|
| `this_cpu_*` ops, `per_cpu_ptr` | per-CPU counters/caches | pointer valid only while preemption off; remote CPU reads are racy (use for stats) |
| `percpu_counter` | approximate global counters | sum is approximate; `percpu_counter_sum()` is slow |
| `atomic_t`/`atomic_long_t`/`atomic64_t` | counters, flags, state machines | single-word invariant only |
| bitops `set_bit()` etc. | flag words | atomic wrt other *atomic* bitops, not `__set_bit` |
| `llist` (lock-free list) | many producers, **one** consumer (`llist_del_all`) | not a general queue (no concurrent deleters) |
| `kfifo` | **single** producer / **single** consumer without locks | exactly one of each |
| RCU | read-mostly, pointer-linked structures | updaters still need mutual exclusion |
| `seqcount`/`seqlock` | small plain-data snapshots, writer rare | readers retry; **never** deref pointers inside the read section |
| `local_lock` | per-CPU data accessed from process ctx | protects against preemption/irq on this CPU only |

## 6.8 Concurrency with the outside world: files, hotplug, unload

```
   Userspace thread T1:  ioctl(fd, CMD, ...)   ----->  my_ioctl(file, ...)    (running, may sleep)
   Userspace thread T2:  close(fd)  (last ref) --->  my_release(inode, file)   (runs when f_count==0)
   Rule: ->release runs only after all file references drop, so in-flight syscalls on THIS struct file
   are finished. BUT:
     - two different struct file for the same device (two open()s) run in parallel on shared device state;
     - the DEVICE can disappear (hot-unplug) while a file is open;
     - the MODULE can be unloaded while open (prevented by file_operations.owner ref).
   Therefore: per-open state in file->private_data (private, no sharing); per-device state is shared
   and lives in a refcounted object that outlives unbind (chapter 7).
```

## 6.9 Rust: data races are impossible in safe code

```
   Rust rule                           Kernel mapping
   ----------------------------------  ---------------------------------------------------------------
   &mut T is exclusive                 "I own the lock / the object is private" -> plain access
   &T is shared and immutable          "protected by someone else": mutation requires interior mutability
   Interior mutability types           Mutex<T>, SpinLock<T>, RwLock, Atomic, Revocable (Cell/RefCell are !Sync)
   Send                                T can be moved to another thread/CPU
   Sync                                &T can be shared between threads/CPUs
   unsafe impl Send/Sync               YOU assert the invariant; every such impl needs a SAFETY proof
   guard types                         lock guards are !Send for spinlocks: cannot be held across .await/sleep
```

```rust
use kernel::prelude::*;
use kernel::sync::{new_spinlock, Arc, SpinLock};
use kernel::sync::LockedBy;

#[pin_data]
struct Stats {
    #[pin] lock: SpinLock<u64>,             // data lives INSIDE the lock: cannot be touched without it
}

impl Stats {
    fn bump(&self) {
        let mut g = self.lock.lock();       // returns a guard; Deref/DerefMut to the u64
        *g += 1;                            // plain access is fine: proof of exclusion is the guard
    }                                       // unlock on drop (including `?` early returns)
}

// "Protected by <other lock>" (the C comment `/* protected by dev->lock */`) as a TYPE:
struct Dev { #[pin] lock: SpinLock<DevInner>, per_conn: LockedBy<ConnState, SpinLock<DevInner>> }
// per_conn.access(&guard) only compiles if you hold *that* lock's guard.
```

The compiler cannot see *ordering* mistakes in `unsafe` or in lock-ordering (deadlock). Those remain yours
(chapters 8, 9).

---

# 7. Discipline 5: Object lifetime

> **Definition.** An object's *lifetime* is the interval from the moment it is first **reachable** by
> another context to the moment its memory may be **reused**. The cardinal rule:
>
> **An object may be freed only when it is unreachable AND no one who found it earlier can still be using it.**
>
> "Unreachable" is about *publication*. "No one who found it earlier" is about *references and grace periods*.
> Separating those two is the heart of this chapter.

## 7.1 The full lifecycle (state machine)

```
                 kzalloc / kmem_cache_alloc
                           |
                           v
   +-------------------------------------------+
   | ALLOCATED / PRIVATE                       |  only the allocating thread can see it
   |  - fully initialize every field           |  no locks, plain stores
   |  - fallible setup happens here            |  failure => kfree() directly
   +-------------------------------------------+
                           | PUBLISH:  list_add_rcu / rcu_assign_pointer / hash_add / request_irq /
                           |           queue_work / register_*          (release ordering)
                           v
   +-------------------------------------------+
   | LIVE / SHARED                             |  reachable by lookups and async events
   |  - users take references or enter RCU     |  mutations under the protecting lock
   |  - state changes go through the lock      |
   +-------------------------------------------+
                           | UNPUBLISH:  list_del_rcu / hash_del_rcu / rcu_assign_pointer(NULL) /
                           |             free_irq / cancel_work_sync / timer_shutdown_sync / unregister_*
                           v
   +-------------------------------------------+
   | DYING / ZOMBIE                            |  not findable by NEW lookups; old finders may remain:
   |  - existing reference holders still use   |    (a) refcount holders  -> wait for put()
   |  - RCU readers may still dereference it   |    (b) RCU readers       -> wait for grace period
   +-------------------------------------------+
                           | last put()  and  grace period elapsed
                           v
   +-------------------------------------------+
   | RELEASED                                   |  release()/destructor runs exactly once:
   |  - free sub-resources (reverse of setup)  |  kfree(o->name); kfree(o)
   |  - kfree()/kmem_cache_free()              |  after this: any access = UAF (KASAN catches it)
   +-------------------------------------------+
```

## 7.2 Four mechanisms that keep an object alive

```
   +-----------+------------------------------+----------------------------+------------------------------+
   | Mechanism | Keeps it alive until...      | Cost                       | Use when                     |
   +-----------+------------------------------+----------------------------+------------------------------+
   | LOCK      | you unlock (object cannot be | lock contention            | short critical sections;     |
   |           | removed while lock is held)  |                            | writers mutate               |
   | REFCOUNT  | you drop YOUR reference      | atomic RMW per get/put     | long/sleeping use; ownership |
   |           |                              | (cache-line bouncing)      | passed between contexts      |
   | RCU       | rcu_read_unlock()            | ~zero for readers;         | read-mostly lookups; no      |
   |           | (+ grace period)             | deferred free for updaters | sleeping in the read section |
   | STRUCTURE | the parent/owner stays alive | none                       | embedded children, devm,     |
   |           | (hierarchy: child < parent)  |                            | module owner, ->private_data |
   +-----------+------------------------------+----------------------------+------------------------------+
   They COMBINE.  The standard high-performance pattern is  RCU (find safely)  +  refcount (keep alive
   across blocking work)  +  lock (writers/unpublish).
```

## 7.3 Reference counting: `refcount_t` and `kref`

```c
#include <linux/refcount.h>
#include <linux/kref.h>

struct conn {
	struct kref        ref;         /* kref = refcount_t + release-callback convention */
	struct hlist_node  hnode;
	struct rcu_head    rcu;
	...
};

static void conn_release(struct kref *k)         /* runs exactly once, at count 0 */
{
	struct conn *c = container_of(k, struct conn, ref);

	conn_teardown_subresources(c);               /* reverse of setup */
	kfree_rcu(c, rcu);                           /* if RCU readers may still hold a pointer */
}

static inline struct conn *conn_get(struct conn *c) { kref_get(&c->ref); return c; }
static inline void         conn_put(struct conn *c) { kref_put(&c->ref, conn_release); }
```

Key facts about `refcount_t` (vs raw `atomic_t`, see `Documentation/core-api/refcount-vs-atomic.rst`):

```
   - Saturates instead of wrapping: overflow/underflow (inc from 0, dec below 0) => WARN, value pinned at
     REFCOUNT_SATURATED. A leak is safer than a use-after-free from a wrapped counter.
   - refcount_inc()/kref_get() on a count that is ZERO is a bug (resurrecting a dying object): WARN.
     To take a ref when the object might be dying use  refcount_inc_not_zero() / kref_get_unless_zero().
   - Ordering: inc = relaxed. dec_and_test = RELEASE, plus ACQUIRE if it returns true. This gives the
     destructor a view of every store made by every previous holder before they dropped their ref.
   - refcount_dec_and_lock(&r, &lock): decrement; only if it hits 0, return true WITH the lock held.
     The idiom for "unlink from a lock-protected list when the last ref goes away":
```

```c
void obj_put(struct obj *o)
{
	if (refcount_dec_and_lock(&o->ref, &list_lock)) {   /* may take the lock only on the final put */
		list_del(&o->node);                             /* unlink atomically wrt lookups under list_lock */
		spin_unlock(&list_lock);
		kfree(o);
	}
}
/* lookups under list_lock may use plain refcount_inc() because the object cannot reach 0 while it is
   still on the list and the lock is held (the zero-transition needs list_lock) */
```

## 7.4 The central race: lookup versus free

```
   PROBLEM (no protection):
      CPU0: lookup                              CPU1: last put
      --------------------                      -----------------------
      o = find(key)        -------------------> (o found)
                                                 refcount -> 0, kfree(o)
      refcount_inc(&o->ref)                      <-- UAF: writes to freed memory
```

**Solution A: lock-protected lookup.** The free path must take the same lock to unlink, so a finder that
holds the lock can bump the count safely.

```
      CPU0: spin_lock(L); o = find(); get(o); spin_unlock(L);
      CPU1: dec_and_lock(&o->ref, L) -> only reaches 0 under L, so it cannot interleave with CPU0's window.
```

**Solution B: RCU lookup + `inc_not_zero`.** No lock for readers; memory stays valid during the read section.

```
   CPU0 (reader)                                CPU1 (remover)
   ---------------------------------------      -------------------------------------------
   rcu_read_lock();
   o = rcu_dereference / hash_for_each_possible_rcu()
                                                spin_lock(L); hash_del_rcu(&o->hnode); spin_unlock(L);
                                                conn_put(o);   -> count 0 -> release -> call_rcu(free)
   if (!refcount_inc_not_zero(&o->ref))         <-- count already 0: refuse; o is DYING
           o = NULL;                                 (memory still valid: grace period not finished)
   rcu_read_unlock();
                                                ... all readers that started before unpublish have
                                                    finished (grace period) ... free callback runs
```

Two things are required and **both** matter: `inc_not_zero` guards the *logical* life (count), RCU
guards the *physical* memory (so reading `o->ref` is not a UAF).

**Solution C: `SLAB_TYPESAFE_BY_RCU` (memory reuse allowed inside the grace period).** The cache's pages
are protected from being returned to the buddy allocator for a grace period, but *individual objects can be
freed and reallocated immediately* as the same type. A reader that found `o` might now be looking at a
**different logical object** that reused the slot. So after taking the reference you must **revalidate
identity**:

```
   rcu_read_lock();
retry:
   o = lookup_chain(key);                       /* hlist_nulls: also check the end marker for chain moves */
   if (o) {
   	if (!refcount_inc_not_zero(&o->ref))
   		goto retry;                             /* being freed: re-lookup */
   	if (unlikely(o->key != key)) {              /* slot was recycled for a different object */
   		obj_put(o);
   		goto retry;
   	}
   }
   rcu_read_unlock();
```

## 7.5 RCU as a lifetime tool: the grace period

```
   time ------------------------------------------------------------------------------>

   Reader R1:   |--rcu_read_lock---------------rcu_read_unlock|
   Reader R2:        |--rcu_read_lock----rcu_read_unlock|
   Reader R3:                                 |---lock---unlock|     (starts AFTER unpublish)
   Updater:     ..A..|unpublish(hash_del_rcu)|~~~~~ grace period ~~~~~|reclaim: kfree
                                             ^                        ^
                                             |                        +-- every CPU has passed through a
                                             |                            quiescent state since `^`
                                             +-- after this, NEW readers cannot find the object,
                                                 so R1/R2 (started before) are the only possible users;
                                                 R3 cannot see it.
   Quiescent state (classic RCU) = context switch / idle / user mode: a CPU there holds no RCU read lock.
   Therefore: you may NOT block inside rcu_read_lock(). (SRCU allows it; PREEMPT_RCU allows preemption but
   still no voluntary sleeping.)
```

```c
/* updater pattern */
spin_lock(&tbl->lock);
hash_del_rcu(&o->hnode);               /* unpublish: no new reader can find it */
spin_unlock(&tbl->lock);

kfree_rcu(o, rcu);                     /* async: free after grace period (cheap, preferred) */
/* or: call_rcu(&o->rcu, my_free_cb);  async with custom callback */
/* or: synchronize_rcu(); kfree(o);    BLOCKS for a full grace period (ms+); only in teardown paths */

/* module exit with outstanding call_rcu callbacks: */
rcu_barrier();                         /* wait for all queued callbacks to FINISH, then it is safe to
                                          destroy the kmem_cache / unload the module code they run */
```

## 7.6 Asynchronous users: the "teardown ordering" table

An asynchronous source holds a *pointer to your object* that the kernel may invoke any time. Before freeing
the object you must make each source **quiescent**. Use the synchronous variants.

| Async source | Stop it with | Notes |
|---|---|---|
| IRQ handler | `free_irq()` (waits for in-flight handler), `synchronize_irq()` | never free the dev_id object before this returns |
| Timer | `timer_delete_sync()` (old: `del_timer_sync`), `timer_shutdown_sync()` | `shutdown` also forbids re-arming; self-rearming timers need it. Must not hold a lock the timer callback takes |
| hrtimer | `hrtimer_cancel()` | |
| Work item | `cancel_work_sync()`, `cancel_delayed_work_sync()`, `disable_work_sync()` (6.10+) | work that re-queues itself needs a "stopping" flag checked before `queue_work` |
| Workqueue | `flush_workqueue()`, `destroy_workqueue()` | destroy drains pending work |
| Tasklet | `tasklet_kill()` | tasklets are deprecated; prefer threaded IRQ / workqueue |
| NAPI | `napi_disable()` then `netif_napi_del()` | |
| kthread | `kthread_stop()` | thread must check `kthread_should_stop()` |
| RCU callbacks | `rcu_barrier()` | before destroying caches or unloading the module |
| Userspace refs | `->release` only runs at last fput | device-level state must be refcounted separately |
| Netdev/other registered | `unregister_*()` then `synchronize_net()` or equivalent | |

**Rule: a pending async job owns a reference.** Take a ref *before* arming, drop it in the handler or when
cancellation succeeds:

```c
/* arming */
get_conn(c);
if (!queue_work(wq, &c->work))      /* returns false: it was ALREADY queued, that pending instance holds a ref */
	put_conn(c);                    /* so drop the one we just took */

/* handler */
static void conn_work_fn(struct work_struct *w)
{
	struct conn *c = container_of(w, struct conn, work);
	...                              /* safe: pending work held a reference */
	put_conn(c);
}

/* cancel */
if (cancel_work_sync(&c->work))     /* true: it was pending and we removed it => its ref is ours to drop */
	put_conn(c);
```

**Teardown order template** (reverse of setup, *sources first, memory last*):

```
   1. mark object dead: WRITE_ONCE(dev->dead, true)  /  remove from lookup tables (unpublish)
   2. stop EVENT SOURCES:  free_irq -> timer_shutdown_sync -> cancel_work_sync -> flush/destroy_wq -> kthread_stop
   3. wait out READERS:    synchronize_rcu() or let call_rcu/kfree_rcu defer
   4. drop refs:           put_*()   (release() runs when the last one goes)
   5. free sub-resources, then the object (in release())
```

## 7.7 Module and device lifetime

```
   MODULE: code lifetime is an object lifetime too.
     - file_operations.owner = THIS_MODULE  -> VFS holds module ref while the file is open.
     - try_module_get()/module_put() for callbacks registered into other subsystems.
     - module_exit must (1) unregister everything that can call into the module, (2) wait for in-flight
       calls and RCU callbacks (rcu_barrier), (3) free state. A callback running after rmmod = jump into
       unmapped text.

   DEVICE (struct device / kobject): lifetime = refcount on the embedded kobject.
     device_initialize(dev)   refcount = 1, DO NOT kfree() after this; use put_device()
     device_add(dev)          publish in sysfs / bus lists
     device_del(dev)          unpublish (sysfs files go away, bus removes)
     put_device(dev)          drop; release() frees container when last ref gone
     cdev_device_add()/cdev_device_del() tie a char device node to the device's lifetime.

   HOT-UNPLUG PATTERN (file handles outlive the hardware):
     struct mydev { struct kref ref; struct rw_semaphore sem; bool gone; void __iomem *regs; };
     ioctl():    down_read(&d->sem); if (d->gone) { up_read; return -ENODEV; } ... use regs ...; up_read
     disconnect(): down_write(&d->sem); d->gone = true; unmap regs; up_write(&d->sem); kref_put(...)
     -> in-flight ioctls finish before 'gone' flips; later ones fail cleanly; memory lives until last fd closes.
     (Alternatives: SRCU for sleepable readers, or Rust's Revocable<T>.)
```

## 7.8 Iteration and container lifetime traps

```c
/* deleting while iterating: use the _safe variant (it caches ->next before your body can free node) */
list_for_each_entry_safe(e, tmp, &head, node) {
	list_del(&e->node);
	kfree(e);
}
/* with RCU readers concurrently walking: unlink with list_del_rcu / hlist_del_rcu and free with kfree_rcu;
   the _safe iterators are for the ONE updater, not for concurrent readers.
   Never use list_del() (poisons ->next with LIST_POISON1) while readers may traverse: they will crash. */

/* never touch an object after you drop your ref, or after a call that consumes it */
conn_put(c);
c->state = X;                    /* UAF */
/* nor read ->field "just for a log message" after queue_work/kfree */
```

Frequent lifetime bugs, in decreasing order of occurrence:

```
   1. error path frees an object that was already published (double free/UAF)
   2. async source (timer/work/irq) still armed when the owner is freed
   3. lookup returns pointer without a reference; caller uses it after unlock
   4. refcount_inc on dying object (missing inc_not_zero under RCU)
   5. freeing RCU-visible object with kfree() instead of kfree_rcu()
   6. module unloaded with callbacks / RCU callbacks pending
   7. devm_ memory used by a file handle after unbind
   8. self-free in callback while another path still references the same object
```

## 7.9 Rust: lifetimes in two dimensions

```
   COMPILE-TIME lifetimes ('a)     borrow checker proves "this reference cannot outlive that owner".
                                   Perfect for stack data, scopes, callbacks where the framework guarantees
                                   the object lives for the call.
   RUN-TIME lifetimes              shared-ownership types make the *runtime* policy explicit:
                                   Arc<T>/ARef<T> = refcount; Devres<T>/Revocable<T> = "valid until revoked";
                                   Drop = deterministic cleanup; Pin = "never moves".
```

```rust
use kernel::prelude::*;
use kernel::sync::Arc;
use kernel::revocable::Revocable;     // access succeeds only while the resource has not been revoked

struct HwRegs { /* mapped MMIO */ }
struct Mydev { regs: Revocable<HwRegs> }

fn ioctl(d: &Arc<Mydev>) -> Result {
    // try_access() returns Some(guard) while valid; the guard holds off revocation (an RCU read section).
    let regs = d.regs.try_access().ok_or(ENODEV)?;     // hot-unplug-safe: no UAF, no manual 'gone' flag
    regs.poke();
    Ok(())
}

fn disconnect(d: &Arc<Mydev>) {
    d.regs.revoke();      // waits for in-flight accessors, then runs HwRegs::drop (unmap). Later try_access() => None
}
```

Important facts:

* `Drop` order: fields top-to-bottom as declared; locals in reverse. Encode teardown order in field order.
* `Drop` for a type that C holds a pointer to (an IRQ registration, a timer) *must* synchronously quiesce the
  C side (`free_irq`-like) before the memory is released; that is the safety obligation of the
  `unsafe impl` and the `Drop` impl.
* The borrow checker cannot see the C side. Everything that crosses `ForeignOwnable`/raw pointers is a
  manual proof burden documented in `// SAFETY:` comments.

---

# 8. Discipline 6: Synchronization

> **Definition.** Synchronization is the set of mechanisms that *impose an order or exclusion* on concurrent
> accesses so that an invariant of your data structure holds whenever anyone can observe it. Chapter 6 says
> *what can race*; this chapter says *what you use to stop it*; chapter 9 says *what those tools guarantee
> about visibility*.

## 8.1 Start from the invariant, not from the lock

```
   1. WRITE THE INVARIANT:      "head==NULL  <=>  count==0"      "sum(buf[i].len) == total"
   2. FIND THE DATA IT COVERS:  the set of variables that must be mutually consistent.
   3. ONE PROTECTOR PER INVARIANT: that set is guarded by exactly one lock / RCU scheme / atomic.
   4. DOCUMENT IT:              /* protected by foo->lock */ next to every field, __guarded_by if available.
   5. CHECK THE CONTEXTS:       every context that touches it => pick lock variant (irq/bh/plain).
   6. CHECK THE HOLD TIME:      can code under it sleep, allocate, call out, take other locks?
```

A lock protects **data**, never code. "Which lock protects this field?" must have a one-line answer.

## 8.2 Choosing a primitive

```
   Is the data per-CPU only?  ------------------ yes --> this_cpu_*, local_lock, or preempt/irq disable
          | no
   Single word, simple RMW or flag?  ----------- yes --> atomic_t / bitops / cmpxchg   (check invariant is single-word!)
          | no
   Read-mostly, readers must be very cheap, ---- yes --> RCU (+ spinlock/mutex among updaters)
   stale-for-a-grace-period reads OK?
          | no
   Small plain snapshot, writers rare, readers --- yes --> seqcount / seqlock (readers retry)
   may retry, no pointers followed?
          | no
   Can the critical section SLEEP? (alloc GFP_KERNEL, copy_*_user, I/O, wait)
          |
     +----+----+
     | no      | yes
     v         v
   spinlock_t  mutex  (or rwsem for read-mostly + sleeping;  percpu_rw_semaphore for very read-mostly)
   (+_bh / _irq / _irqsave variant by context table 6.2)
   raw_spinlock_t only for scheduler/irq-core style code that must spin even on PREEMPT_RT
```

## 8.3 The lock families

### 8.3.1 `spinlock_t` (spin_lock family)

```
   spin_lock(&l)            preempt off; other CPUs spin.  Process<->process (non-sleeping) only.
   spin_lock_bh(&l)         + disable softirqs on this CPU.  Shared with softirq/tasklet/timer/NAPI.
   spin_lock_irq(&l)        + disable local IRQs.            Shared with hardirq; you KNOW irqs were enabled.
   spin_lock_irqsave(&l,f)  + save/restore irq state.        Shared with hardirq; caller's irq state unknown.
   spin_trylock(&l)         non-blocking attempt.
   spin_lock_nested(&l, n)  tell lockdep this is a different instance of the same lock class (ordered).
```

```
   WHY the irq variants exist (self-deadlock on ONE CPU):

   process ctx:   spin_lock(&l);   <-- holds l, irqs ENABLED
                     |
                     |  hardirq fires on THIS CPU
                     v
   irq handler:   spin_lock(&l);   <-- spins forever waiting for the process ctx that it interrupted,
                                       which can never run again => hard lockup.
   Fix: process ctx uses spin_lock_irqsave(&l) so the handler cannot interleave on this CPU.
   The handler itself may use plain spin_lock (irqs already off, and it cannot be preempted by process).
```

Rules while holding a spinlock: **no sleeping** (`mutex_lock`, `GFP_KERNEL`, `copy_*_user`, `msleep`,
`schedule`, `wait_event`), **short** hold times, no calling unknown callbacks, no taking a mutex.
`CONFIG_DEBUG_ATOMIC_SLEEP` catches violations.

**qspinlock internals (x86-64 default)**: a 4-byte word that acts as an MCS queue to avoid cache-line
stampedes:

```
   bit 31                 18 17 16 15          8 7            0
   +-----------------------+-----+-------------+--------------+
   |  tail: CPU number + 1  | idx |   pending   |    locked    |
   |  (14 bits)             | (2) |   (8 bits)  |   (8 bits)   |
   +-----------------------+-----+-------------+--------------+
   locked : 1 byte, the holder.            pending: one optimistic "next in line" waiter spins on this
   tail   : queue of waiters; each waiter spins on its OWN per-CPU MCS node (cache-local), not on the lock word.
   idx    : which of the 4 per-CPU MCS nodes: 0=task, 1=softirq, 2=hardirq, 3=nmi
            (you can nest at most one wait per context level, which is why contexts matter even here).

   uncontended:  cmpxchg 0 -> locked            (1 atomic)
   1 waiter:     spin on pending bit
   >1 waiters:   queue as MCS node; only the queue head spins on the lock word
```

### 8.3.2 `mutex`

```
   struct mutex { atomic_long_t owner;   /* task_struct* | flag bits (WAITERS | HANDOFF | PICKUP) */
                  raw_spinlock_t wait_lock;  struct optimistic_spin_queue osq;  struct list_head wait_list; };

   lock:    fast path  cmpxchg(owner, 0 -> current)
            mid path   optimistic spinning while the OWNER IS RUNNING on a CPU (it will probably unlock soon)
            slow path  sleep on wait_list, woken by unlock; handoff bit prevents starvation
   unlock:  fast path  cmpxchg(owner, current -> 0)   (not allowed if flags set -> slow path wakes waiter)
```

Rules: process context only; the **owner must unlock**; no recursion; not from IRQ/softirq; the structure
must not be freed while locked or contended (`mutex_destroy` debug); `mutex_lock_interruptible()` /
`_killable()` when waiting may be long for a signalled task.

### 8.3.3 `rwlock_t`, `rw_semaphore`, `percpu_rw_semaphore`

```
   rwlock_t        spinning reader/writer. Readers may recurse in some cases; writers starve or readers
                   starve depending on arch/fairness. Mostly discouraged: prefer RCU or spinlock.
   rw_semaphore    sleeping rwlock. count = reader bias | writer bit; optimistic writer spinning.
                   good for read-mostly data with sleeping sections (e.g. mmap_lock historically).
   percpu_rw_sem   readers touch only a per-CPU counter (near-zero cost); writers pay a global
                   synchronize (RCU sync): use when writes are extremely rare (e.g. cgroup/freeze paths).
```

### 8.3.4 RCU

```
   READ  SIDE:  rcu_read_lock();  p = rcu_dereference(gp);  if (p) use(p->field);  rcu_read_unlock();
                (no blocking; p is stable for the section; may be "dying" but memory is valid)
   WRITE SIDE:  spin_lock(&upd);  new = kmalloc();  *new = *old; modify(new);        (copy)
                rcu_assign_pointer(gp, new);                                       (update/publish, release)
                spin_unlock(&upd);
                kfree_rcu(old, rcu);  /* or synchronize_rcu(); kfree(old); */         (reclaim after grace)
```

```
   Reader sees EITHER the old OR the new version, never a torn one:

   gp --> [old: a=1,b=2]                      gp --> [new: a=5,b=6]      old retained until all
              ^                                         ^                pre-existing readers finish
        reader R1 (started before)           reader R2 (started after)
```

Flavors you will meet: classic `rcu`, `SRCU` (sleepable readers, per-domain), `RCU Tasks`,
`RCU Tasks Trace` (BPF), `RCU-bh/sched` (merged into main RCU in 5.0+). Debug with `CONFIG_PROVE_RCU` and
`rcu_read_lock_held()`/`lockdep_is_held()` in `rcu_dereference_protected()`.

RCU rules to memorize:

1. Readers: `rcu_dereference()` only inside a read section (or with a documented protection condition).
2. Writers publish with `rcu_assign_pointer()` / `list_add_rcu()` / `hlist_add_head_rcu()`.
3. Writers **serialize against each other** with a normal lock; RCU does not exclude writers.
4. Never free with plain `kfree()` an object readers can reach; defer.
5. A reader may see an object *after* it was unpublished: it must tolerate "dying" state (use a flag/refcount).
6. Don't sleep in a read section (use SRCU if you must).

### 8.3.5 seqlock / seqcount

```
   writer:                          reader:
   write_seqlock(&sl);              do {
       a = x; b = y;                    seq = read_seqbegin(&sl);        /* waits while seq is ODD */
   write_sequnlock(&sl);                  ra = a; rb = b;                /* copy out under snapshot */
   (sequence: even -> odd -> even)  } while (read_seqretry(&sl, seq));   /* changed? retry */
```

Use for small plain-data snapshots (time-of-day, counters pairs). **Never** follow pointers or call functions
inside the read loop: the snapshot may be torn and the pointee freed. Writers need their own mutual
exclusion (the `seqlock_t` includes a spinlock). Variants: `seqcount_spinlock_t`, `seqcount_mutex_t`
bind the counter to its writer lock (needed for correct PREEMPT_RT behaviour and lockdep).

### 8.3.6 Wait/notify: completion, waitqueue, semaphore

```c
/* completion: "event happened" one-shot or counted */
DECLARE_COMPLETION(done);                 /* init_completion(&c) for dynamic */
/* waiter */  wait_for_completion(&done);           /* sleeps */
/* signaler */complete(&done);                      /* wakes one; legal in atomic context */
/* Beware: freeing the completion's memory right after wait_for_completion() returns races with the
   signaler still inside complete(); completion handles this (complete() finishes touching it under its
   own lock before the waiter can proceed), but only if the object lifetime covers complete(). */

/* waitqueue: condition-based */
wait_event_interruptible(wq, READ_ONCE(dev->ready) || READ_ONCE(dev->dead));   /* re-checks after each wake */
/* producer: */  WRITE_ONCE(dev->ready, 1);  wake_up_interruptible(&wq);        /* store BEFORE wake */
```

`semaphore` counting semaphores are legacy; prefer mutex/completion. `bit_spin_lock` uses one bit of a word
as a lock when you cannot afford a lock per object (hash buckets), no lockdep recursion checks.

### 8.3.7 `local_lock`

```c
static DEFINE_PER_CPU(struct local_lock_t, ...);   /* typically embedded: struct pcp { local_lock_t lock; ... } */
local_lock_irqsave(&pcp->lock, flags);             /* non-RT: disable irqs; RT: per-CPU spinlock (sleeping) */
this_cpu_ptr(pcp)->count++;
local_unlock_irqrestore(&pcp->lock, flags);
```
Gives lockdep visibility and correct RT behaviour for "per-CPU data protected by disabling preemption/irq".

## 8.4 The sleeping-vs-spinning rules, restated

```
   +-----------------------+---------------------+--------------------------------------------------+
   | While you hold...     | You may NOT...       | Because                                          |
   +-----------------------+---------------------+--------------------------------------------------+
   | spinlock_t (non-RT)   | sleep, GFP_KERNEL,   | preempt disabled; sleeping would let another     |
   |                       | mutex, copy_*_user   | task spin on a lock whose owner is not running   |
   | rcu_read_lock()       | block / sleep        | would stall grace periods; breaks quiescent state|
   | irqs/BH disabled      | sleep, wait, copy_*  | same + latency                                   |
   | any lock L            | call allocator with  | reclaim recursion deadlock (see 3.4)             |
   |                       | GFP_KERNEL if reclaim|                                                  |
   |                       | path can take L      |                                                  |
   | any lock L            | call into code that  | unbounded nesting / ABBA / re-entrancy           |
   |                       | takes L or an        |                                                  |
   |                       | "earlier" lock       |                                                  |
   | mutex                 | exit task without    | owner must release                               |
   |                       | unlock               |                                                  |
   +-----------------------+---------------------+--------------------------------------------------+
```

## 8.5 Deadlock: the catalogue and how to prevent each

```
   (1) SELF-DEADLOCK / RECURSION       lock(A); ...; lock(A)           -> fix: split into _locked() helpers
                                                                          (caller holds lock; mark with
                                                                          lockdep_assert_held()).
   (2) ABBA (lock-order inversion)
         CPU0: lock(A); lock(B);       CPU1: lock(B); lock(A);        -> fix: GLOBAL LOCK ORDER, documented:
                  \___________ each waits for the other ___________/        e.g. inode->i_rwsem < mapping->i_mmap_rwsem
                                                                          (see header comments in mm/rmap.c)
                                                                          Same-class ordering: address order,
                                                                          or mutex_lock_nested()/spin_lock_nested().
   (3) IRQ-STATE INVERSION             process takes L without irq-off; handler takes L  (see 8.3.1)
   (4) SOFTIRQ INVERSION               same with _bh
   (5) RECLAIM RECURSION               lock + GFP_KERNEL where reclaim needs the lock   (3.4)
   (6) FAULT INVERSION                 lock(L); copy_from_user() -> page fault -> mmap_lock;
                                       another path holds mmap_lock and takes L        -> never copy under L
   (7) CALLBACK RE-ENTRY               lock(L); call hook(); hook() calls us back & lock(L)
                                                                                      -> don't call out holding locks
   (8) WORKQUEUE FLUSH                 lock(L); cancel_work_sync(w); where w's handler takes L
   (9) TIMER SYNC                      lock(L); timer_delete_sync(t); where t's callback takes L
   (10) WAIT-WHILE-LOCKED              lock(L); wait_for_completion(c); signaller needs L
   (11) PRIORITY INVERSION             low-prio holds L, high-prio waits, medium preempts low -> RT: PI mutexes
```

Lock ordering diagram for a hypothetical subsystem (document something like this in the header file):

```
   (outermost / acquired first)
      +-----------------+
      | sb->s_umount    |   rwsem
      +-----------------+
               v
      +-----------------+
      | inode->i_rwsem  |   rwsem
      +-----------------+
               v
      +-----------------+
      | mapping->lock   |   spinlock (xarray)
      +-----------------+
               v
      +-----------------+
      | zone->lock      |   spinlock
      +-----------------+
   (innermost / acquired last)           Only ever acquire DOWNWARD. Never call UP while holding lower.
```

**lockdep** (`CONFIG_PROVE_LOCKING`) automates this: it groups locks into *classes* (by the static
`lock_class_key`, i.e. initialization site), records every observed acquire-while-holding edge in a graph,
and reports a **possible** deadlock on a cycle: even if the deadlock never actually happened. It also tracks
IRQ-safety (`HARDIRQ-safe -> HARDIRQ-unsafe` edges), reclaim context (`FS_RECLAIM`), and RCU/sleep misuse.
Annotate: `lockdep_assert_held(&l)`, `lockdep_assert_not_held`, `mutex_lock_nested`,
`lockdep_set_class()`, `__GFP_NOLOCKDEP` (carefully).

## 8.6 Granularity and performance

```
   COARSE (one big lock)           simple, obviously correct, contended      -> start here
   FINE (lock per object/bucket)   scales, but needs ordering rules          -> when profiles say so
   LOCKLESS (RCU, per-CPU, atomics)scales best, hardest to prove             -> only for proven hot paths

   Measure: lockstat (CONFIG_LOCK_STAT), perf lock, perf c2c (cache-line contention), ftrace.
   Shrink critical sections: allocate/copy/format OUTSIDE; compute inside only what the invariant needs.
   Cache-line effects: lock word + the data it guards should share a line if always used together; hot
   locks should not share a line with unrelated hot data (false sharing).
```

## 8.7 Complete C example: a correctly layered cache

```c
struct entry {
	u32               key;
	refcount_t        ref;            /* lifetime */
	struct hlist_node node;           /* table membership: writers hold tbl->lock; readers use RCU */
	struct rcu_head   rcu;
	spinlock_t        lock;           /* protects: state, payload (not key; key is immutable after publish) */
	int               state;
	u8                payload[64];
};

struct table {
	spinlock_t         lock;           /* protects: hash chains (updaters), nr */
	struct hlist_head  head[256];
	unsigned int       nr;
};

static struct entry *entry_find_get(struct table *t, u32 key)
{
	struct entry *e;

	rcu_read_lock();                                           /* pins MEMORY */
	hlist_for_each_entry_rcu(e, &t->head[hash_32(key, 8)], node)
		if (e->key == key && refcount_inc_not_zero(&e->ref))   /* pins LIFE (fails if dying) */
			goto out;
	e = NULL;
out:
	rcu_read_unlock();
	return e;                           /* caller owns one ref; may now sleep with it */
}

static void entry_update(struct entry *e, int st, const u8 *src)
{
	spin_lock_bh(&e->lock);             /* _bh: payload is also read from NAPI/softirq */
	e->state = st;
	memcpy(e->payload, src, sizeof(e->payload));    /* invariant: state and payload change together */
	spin_unlock_bh(&e->lock);
}

static void entry_remove(struct table *t, struct entry *e)
{
	spin_lock(&t->lock);
	hlist_del_rcu(&e->node);            /* UNPUBLISH */
	t->nr--;
	spin_unlock(&t->lock);
	entry_put(e);                       /* drop the table's own reference; release does kfree_rcu */
}
```

Three protection mechanisms for three different questions: **RCU** (is the memory valid while I look?),
**refcount** (is the object still alive while I use it?), **spinlocks** (is the multi-field invariant
consistent while I read/modify it?).

## 8.8 Rust synchronization

```
   C                                  Rust (kernel::sync)
   ---------------------------------- ---------------------------------------------------------
   spinlock_t + protected struct      SpinLock<T>        data inside; lock() -> Guard (RAII unlock)
   mutex + protected struct           Mutex<T>           may sleep; guard !Send? (mutex guard is Send-limited)
   rwsem / rwlock                     (RwLock-style types are added incrementally; check tree)
   spin_lock_irqsave                  SpinLockIrq<T> / lock_irqsave() style APIs (recent trees)
   CondVar / waitqueue                CondVar::wait(&mut guard) / notify_one / notify_all
   completion                         Completion
   RCU read section                   rcu::read_lock() -> rcu::Guard    (minimal API; mostly via C helpers)
   lockdep class keys                 new_mutex!(data, "name") creates a static LockClassKey for you
   `/* protected by X */`             LockedBy<T, U>
```

```rust
use kernel::prelude::*;
use kernel::sync::{new_mutex, new_spinlock, CondVar, Mutex, SpinLock, Arc};

#[pin_data]
struct Queue {
    #[pin] inner: Mutex<Inner>,         // inner = { items: KVec<Item>, closed: bool }
    #[pin] cv:    CondVar,
}

impl Queue {
    fn new() -> Result<Arc<Self>> {
        Arc::pin_init(
            pin_init!(Queue {
                inner <- new_mutex!(Inner { items: KVec::new(), closed: false }, "Queue::inner"),
                cv    <- kernel::new_condvar!("Queue::cv"),
            }),
            GFP_KERNEL,
        )
    }

    fn push(&self, it: Item) -> Result {
        let mut g = self.inner.lock();                 // Mutex: we are in process context
        g.items.push(it, GFP_KERNEL)?;                 // allocating under a *mutex* is fine (it may sleep)
        self.cv.notify_one();                          // wake a consumer (waker holds no lock requirement)
        Ok(())
    }

    fn pop(&self) -> Result<Item> {
        let mut g = self.inner.lock();
        while g.items.is_empty() {
            if g.closed { return Err(EPIPE); }
            if self.cv.wait_interruptible(&mut g) { return Err(ERESTARTSYS); }   // unlocks while sleeping
        }
        Ok(g.items.remove(0)?)                         // API name may differ per tree
    }
}
```

What the type system buys you here: you **cannot** read `items` without the guard; you cannot forget to
unlock (RAII, also on `?`); a `SpinLock` guard is `!Send`, so it cannot be moved into a context that might
sleep. What it does **not** buy you: lock *ordering* (ABBA), holding a spinlock while calling something
that sleeps (use **klint** + lockdep), or correct memory-ordering choices in `unsafe`/atomic code.

---

# 9. Discipline 7: Memory ordering

> **Definition.** Memory ordering answers: *if CPU A performs stores in some order, in which order may CPU B
> observe them?* On a uniprocessor the answer is "program order". On SMP the answer is: **only the order you
> force**. Every lock, atomic, RCU primitive and `smp_*` barrier in the kernel exists to force a specific
> subset of orderings, as cheaply as possible.

## 9.1 Three independent reorderers

```
   SOURCE CODE
        |
        v
  +-----------+   (1) COMPILER: reorders, fuses, hoists, caches in registers, invents/removes accesses.
  | compiler  |       Defeated by: READ_ONCE/WRITE_ONCE, barrier(), asm volatile("":::"memory"),
  +-----------+                    acquire/release, atomics, locks.
        |
        v   machine code in some order
  +----------------------------------------------------------------------------------------+
  | CORE 0                                                  CORE 1                         |
  | +---------------------------+                           +---------------------------+  |
  | | (2) OUT-OF-ORDER ENGINE   |                           | OUT-OF-ORDER ENGINE       |  |
  | |  speculative loads, early |                           |  loads executed early,    |  |
  | |  execution, branch pred.  |                           |  stores retire in order   |  |
  | +-------------+-------------+                           +-------------+-------------+  |
  | | (3) STORE BUFFER  [x=1]   |                           | STORE BUFFER  [y=1]       |  |
  | |  stores wait here after   |                           |                           |  |
  | |  retiring; loads may      |                           |                           |  |
  | |  BYPASS them              |                           |                           |  |
  | +-------------+-------------+                           +-------------+-------------+  |
  | | INVALIDATE QUEUE          |                           | INVALIDATE QUEUE          |  |
  | |  (stale line may be used  |                           |                           |  |
  | |   until queue processed)  |                           |                           |  |
  | +-------------+-------------+                           +-------------+-------------+  |
  | | L1 D-cache  |<-------- MESI coherence messages -------->|  L1 D-cache               |  |
  | +-------------+                                           +---------------------------+  |
  |             \______________  shared L2 / L3 / DRAM  _____________/                       |
  +----------------------------------------------------------------------------------------+
```

* **Store buffer** => *store->load reordering*: a core's load can complete before its own earlier store has
  become visible to others. This exists even on x86.
* **Weak architectures** (ARM64, POWER, RISC-V) additionally reorder load->load, load->store, store->store,
  and let other cores observe stores at different times (POWER: not multi-copy-atomic).
* Cache coherence guarantees that for **one location** all cores agree on one order of writes (per-variable
  coherence). It guarantees nothing between **different** locations.

## 9.2 What each architecture lets you assume

```
   Reorderings allowed by hardware (Y = may happen without barriers)

                         x86-64 (TSO)   ARM64      POWER     RISC-V (RVWMO)   Alpha
   load  -> load             -            Y          Y            Y              Y
   load  -> store            -            Y          Y            Y              Y
   store -> store            -            Y          Y            Y              Y
   store -> load             Y            Y          Y            Y              Y
   dependent load->load      -            -          -            -              Y  (needs read-dep barrier)
   other cores see stores
   at different times        -            -(MCA)     Y            -(MCA)         Y

   Kernel primitive          x86-64               ARM64                  POWER
   ------------------------- -------------------- ---------------------- ------------------
   smp_mb()                  lock; addl $0,(%rsp) dmb ish                sync
   smp_rmb()                 barrier() only       dmb ishld              lwsync
   smp_wmb()                 barrier() only       dmb ishst              lwsync
   smp_load_acquire()        plain mov (+compiler)ldar / ldapr           ld; lwsync
   smp_store_release()       plain mov (+compiler)stlr                   lwsync; st
   atomic RMW (value-ret.)   lock-prefixed (full) LSE ops w/ ordering    larx/stcx + sync
```

The kernel's memory model (**LKMM**, `tools/memory-model/`) is architecture-independent: you write to
LKMM, and the architecture backend inserts the cheapest instructions that implement it. Code that "works on
x86" only because of TSO is **broken** code.

## 9.3 Four litmus tests that cover most of what you need

Litmus tests are tiny multi-CPU programs with a question: *is this outcome possible?* They can be run through
the formal model: `herd7 -conf linux-kernel.cfg test.litmus` (tools/memory-model), or on real hardware with
`klitmus7`.

### 9.3.1 MP: Message Passing (the publish pattern)

```
C MP+pooncerelease+poacquireonce

{}

P0(int *buf, int *flag)
{
	WRITE_ONCE(*buf, 1);              /* write the payload */
	smp_store_release(flag, 1);       /* then publish: all PRIOR accesses are ordered before this store */
}

P1(int *buf, int *flag)
{
	int r0;
	int r1;

	r0 = smp_load_acquire(flag);      /* if this reads 1, all LATER accesses are ordered after it */
	r1 = READ_ONCE(*buf);
}

exists (1:r0=1 /\ 1:r1=0)             /* "saw the flag but not the data": FORBIDDEN with acquire/release */
```

```
   P0                          P1
   buf = 1  --\                          WITHOUT release/acquire (plain/READ_ONCE only) the bad outcome
   release flag = 1  ---------> flag     is allowed on ARM/POWER: the flag store can become visible first
              \_____ rf ____--> acquire  and the payload load can be satisfied early.
                                buf (must see 1)

   Equivalent barrier form (older style; the pair MUST be both present):
        P0: WRITE_ONCE(buf,1); smp_wmb(); WRITE_ONCE(flag,1);
        P1: r0 = READ_ONCE(flag); smp_rmb(); r1 = READ_ONCE(buf);
   Prefer release/acquire: states intent, ties the barrier to the variable, and is cheaper on arm64.
```

### 9.3.2 SB: Store Buffering (needs a full barrier, even on x86)

```
C SB+fencembonceonces

{}

P0(int *x, int *y)
{
	int r0;

	WRITE_ONCE(*x, 1);
	smp_mb();                         /* drains the store buffer before the next load */
	r0 = READ_ONCE(*y);
}

P1(int *x, int *y)
{
	int r1;

	WRITE_ONCE(*y, 1);
	smp_mb();
	r1 = READ_ONCE(*x);
}

exists (0:r0=0 /\ 1:r1=0)             /* both missed each other's store: forbidden ONLY with smp_mb on both sides */
```

This is the shape of **Dekker/Peterson mutual exclusion** and of "I set my flag, then check yours"
handshakes (e.g. `waitqueue_active()` after setting a condition, idle-CPU wakeup protocols). Release/acquire
is **not** enough here: a store followed by a load to a different address needs `smp_mb()`.

### 9.3.3 LB: Load Buffering (out-of-thin-air hazards)

```
C LB+poonceonces

{}

P0(int *x, int *y)
{
	int r0;

	r0 = READ_ONCE(*x);
	WRITE_ONCE(*y, 1);
}

P1(int *x, int *y)
{
	int r1;

	r1 = READ_ONCE(*y);
	WRITE_ONCE(*x, 1);
}

exists (0:r0=1 /\ 1:r1=1)             /* each load sees the OTHER's later store: allowed on ARM/POWER/RISC-V
                                         with only READ_ONCE/WRITE_ONCE; forbidden if either side uses
                                         smp_store_release, or a data/control dependency, or smp_mb */
```

### 9.3.4 IRIW: Independent Reads of Independent Writes (multi-copy atomicity)

```
   P0: x=1       P1: y=1       P2: r0=x; <fence> r1=y      P3: r2=y; <fence> r3=x
   Can P2 see x=1,y=0 while P3 sees y=1,x=0 (the two readers disagree on the order of the two writes)?
   x86, ARM64, RISC-V : no (multi-copy atomic).   POWER: yes unless the reader fences are smp_mb().
   LKMM is conservative: with smp_rmb() readers it ALLOWS it; with smp_mb() readers it forbids it.
   Lesson: ordering that must hold for >2 observers needs smp_mb() (or locks).
```

## 9.4 The kernel's ordering vocabulary

```
   COMPILER ONLY (no CPU effect):
      READ_ONCE(x) WRITE_ONCE(x,v)   one access, no tearing/fusing/invention.  NO ordering vs OTHER variables.
      barrier()                       compiler may not move memory accesses across it.
      cpu_relax()                     spin-wait hint; contains barrier() on x86.

   CPU + COMPILER:
      smp_mb()    full:     all earlier loads/stores before all later loads/stores
      smp_rmb()   loads:    earlier loads before later loads
      smp_wmb()   stores:   earlier stores before later stores
      smp_load_acquire(p)   load p; all LATER accesses stay after it
      smp_store_release(p,v)  store p; all EARLIER accesses stay before it
      smp_mb__before_atomic() / smp_mb__after_atomic()    upgrade a RELAXED RMW to full ordering
      smp_mb__after_spinlock()                             upgrade lock-acquire to full barrier (scheduler)
      smp_cond_load_acquire(p, cond)                       spin until cond, then acquire (arch-optimized)
      smp_read_barrier_depends: GONE (folded into READ_ONCE since 4.15; Alpha handled there)

   MANDATORY (also vs. devices; compile in UP builds too):  mb() rmb() wmb()
   DMA-coherent descriptors:                                dma_mb() dma_rmb() dma_wmb()
   MMIO accessors:                                          readl/writel (ordered); *_relaxed (not)
```

### 9.4.1 Atomic operation ordering table (the most commonly misremembered rule)

```
   +------------------------------------------------------+-----------------------------------------+
   | Operation                                            | Ordering                                |
   +------------------------------------------------------+-----------------------------------------+
   | atomic_read(), atomic_set()                          | RELAXED (= READ_ONCE/WRITE_ONCE)        |
   | atomic_add/sub/inc/dec/and/or/xor()  (no return)     | RELAXED                                 |
   | atomic_*_return(), atomic_fetch_*(), atomic_xchg(),  | FULLY ORDERED (smp_mb before and after) |
   |   atomic_cmpxchg(), atomic_try_cmpxchg(),            |   cmpxchg/try_cmpxchg: only if it       |
   |   atomic_{dec,inc,sub}_and_test(), add_negative()    |   SUCCEEDS; on failure: relaxed          |
   | *_relaxed / *_acquire / *_release variants           | exactly what the suffix says            |
   | set_bit/clear_bit/change_bit  (non-value)            | RELAXED                                 |
   | test_and_set_bit/clear/change (value-returning)      | FULLY ORDERED                           |
   | test_and_set_bit_lock() / clear_bit_unlock()         | ACQUIRE / RELEASE (bit-lock idiom)      |
   | refcount_inc()                                       | RELAXED                                 |
   | refcount_dec_and_test()                              | RELEASE; plus ACQUIRE if returns true   |
   | spin_lock/mutex_lock, spin_unlock/mutex_unlock       | ACQUIRE / RELEASE                       |
   | rcu_dereference() / rcu_assign_pointer()             | dependency-ordered load / RELEASE store |
   +------------------------------------------------------+-----------------------------------------+
```

```c
/* Using a RELAXED op as a publish needs an explicit barrier: */
WRITE_ONCE(obj->payload, v);
smp_mb__before_atomic();               /* order payload store before the increment */
atomic_inc(&obj->version);             /* void-return => relaxed; would be fully ordered as atomic_inc_return() */
```

### 9.4.2 Locks give ordering for free: the "roach motel"

```
          code BEFORE lock()   ---\
                                   | may move DOWN into the critical section (it only gets safer)
          spin_lock(&L)   [ACQUIRE]=====================   accesses after the acquire cannot move above it
              critical section                             (they stay inside)
          spin_unlock(&L) [RELEASE]=====================   accesses before the release cannot move below it
                                   | code AFTER unlock() may move UP into the critical section
          code AFTER unlock() ----/

   Between critical sections of the SAME lock: unlock(L) on CPU0 -> lock(L) on CPU1 forms a release/acquire
   edge, so everything CPU0 did before unlock is visible to CPU1 after lock. That is how "data protected by
   a lock" needs no READ_ONCE/barriers inside the section.

   Not guaranteed: unlock(A); lock(B) is NOT a full barrier (different locks; store->load may reorder).
   If you need it: smp_mb__after_spinlock() / smp_mb().
```

## 9.5 Dependencies: ordering without barriers

```
   ADDRESS DEPENDENCY (honored on all arches incl. ARM/POWER; this is what RCU readers rely on):
        p = READ_ONCE(gp);          /* or rcu_dereference(gp) */
        v = p->field;               /* address of 2nd load computed from 1st load => ordered after it */

   DATA DEPENDENCY (load -> store):    x = READ_ONCE(a);  WRITE_ONCE(b, x + 1);     /* store value depends on load */
   CONTROL DEPENDENCY (load -> store only!):
        if (READ_ONCE(a))   WRITE_ONCE(b, 1);  /* orders the load before the STORE; NOT before later loads */
   Control dependencies are fragile: the compiler can optimize the branch away if both arms do the same
   store; control deps never order load->load (use smp_rmb/acquire). See Documentation/memory-barriers.txt.
   Dependency chains are BROKEN by: converting the pointer to an integer and back with arithmetic that loses
   the dependency, comparing the pointer with a constant and using the constant instead, extra branches.
```

## 9.6 Reusable patterns

### 9.6.1 Publish an initialized object (RCU pointer or flag)

```c
/* writer */
o = kzalloc(sizeof(*o), GFP_KERNEL);
o->a = 1; o->b = 2;                    /* plain stores: object is still private */
rcu_assign_pointer(gp, o);             /* = smp_store_release: init stores ordered BEFORE the pointer */

/* reader */
rcu_read_lock();
p = rcu_dereference(gp);               /* = READ_ONCE + address dependency: field loads ordered AFTER it */
if (p) use(p->a, p->b);                /* guaranteed to see 1 and 2 */
rcu_read_unlock();
```

### 9.6.2 Double-checked lazy initialization (correct form)

```c
static struct foo *g_foo;
static DEFINE_MUTEX(g_lock);

struct foo *get_foo(void)
{
	struct foo *f = smp_load_acquire(&g_foo);       /* fast path: lockless, ACQUIRE */
	if (f)
		return f;                                   /* all of f's init stores are visible */

	mutex_lock(&g_lock);
	f = READ_ONCE(g_foo);                           /* recheck under the lock */
	if (!f) {
		f = kzalloc(sizeof(*f), GFP_KERNEL);
		if (f) {
			foo_init(f);
			smp_store_release(&g_foo, f);           /* RELEASE: publish after init */
		}
	}
	mutex_unlock(&g_lock);
	return f;
}
/* Classic bug: `if (g_foo) return g_foo;` with plain loads, or publishing with a plain store: another CPU
   can see the non-NULL pointer before the pointee's fields. */
```

### 9.6.3 Single-producer / single-consumer ring (lock-free)

```c
#define N 256                                   /* power of two */
struct spsc {
	unsigned long head ____cacheline_aligned_in_smp;   /* written ONLY by producer */
	unsigned long tail ____cacheline_aligned_in_smp;   /* written ONLY by consumer */
	void *slot[N];
};

bool spsc_push(struct spsc *q, void *p)             /* producer CPU */
{
	unsigned long h = q->head;                      /* own variable: plain read OK */
	unsigned long t = smp_load_acquire(&q->tail);   /* pairs with consumer's release: slot is free & consumer
	                                                   finished READING it before we overwrite */
	if (h - t == N)
		return false;                               /* full */
	q->slot[h & (N - 1)] = p;                       /* plain store into the slot */
	smp_store_release(&q->head, h + 1);             /* publish: slot store ordered before head update */
	return true;
}

void *spsc_pop(struct spsc *q)                      /* consumer CPU */
{
	unsigned long t = q->tail;
	unsigned long h = smp_load_acquire(&q->head);   /* pairs with producer's release */
	void *p;

	if (t == h)
		return NULL;                                /* empty */
	p = q->slot[t & (N - 1)];                       /* ordered after head load: sees the stored pointer */
	smp_store_release(&q->tail, t + 1);             /* our slot read is done BEFORE we free the slot */
	return p;
}
```

```
   producer                         consumer
   slot[h]=p -----+                  h' = load_acquire(head) <-----+
   store_release(head,h+1) --------->                               | release->acquire edge
                                     p = slot[t]   (sees p)  ------+
                                     store_release(tail,t+1) ---+
   t' = load_acquire(tail) <---------------------------------- +  (slot reuse is safe)
```

### 9.6.4 Seqcount, from first principles

```c
/* writer (serialized by the caller) */
seq = seq + 1;          WRITE_ONCE(c->seq, seq);        /* odd: "write in progress" */
smp_wmb();                                               /* seq store before data stores */
WRITE_ONCE(c->a, a); WRITE_ONCE(c->b, b);
smp_wmb();                                               /* data stores before final seq store */
WRITE_ONCE(c->seq, seq + 1);                             /* even: stable */

/* reader */
do {
	s = READ_ONCE(c->seq);          /* spin while odd */
	smp_rmb();                      /* seq load before data loads */
	a = READ_ONCE(c->a); b = READ_ONCE(c->b);
	smp_rmb();                      /* data loads before seq reload */
} while (s & 1 || READ_ONCE(c->seq) != s);
```

### 9.6.5 Sleep/wake without a lost wakeup

```
   WAITER                                        WAKER
   set_current_state(TASK_INTERRUPTIBLE);        WRITE_ONCE(cond, 1);
     (store + smp_mb inside)                     smp_mb();   (implicit inside wake_up() when it
   if (!READ_ONCE(cond))                                      actually wakes someone; explicit before
           schedule();                                        waitqueue_active())
   __set_current_state(TASK_RUNNING);            wake_up_process(task);

   It is SB-shaped (waiter: store state, load cond / waker: store cond, load state): without the full
   barriers, both sides can miss each other and the waiter sleeps forever.  Use wait_event()/wake_up():
   they implement this correctly.  If you write the optimization `if (waitqueue_active(&wq)) wake_up(&wq)`
   you MUST put smp_mb() between the condition store and waitqueue_active().
```

### 9.6.6 Refcount release/acquire (why `refcount_dec_and_test` is RELEASE + ACQUIRE-on-zero)

```
   CPU0: write obj->data;  refcount_dec_and_test()  [RELEASE]  -> returns false
   CPU1: write obj->more;  refcount_dec_and_test()  [RELEASE then ACQUIRE because it reached 0]
         -> destructor runs and is guaranteed to see data and more written by BOTH CPUs before they dropped.
   (A freshly "relaxed" dec would let the destructor free memory while CPU0's store is still pending.)
```

## 9.7 Device ordering: MMIO and DMA

```
   +-----------------+         +---------------------+       +----------------+
   |   CPU / cache   |  MMIO   |  PCIe root complex  | ----> |  device regs   |   uncached, posted writes
   |                 | ------> |  (posted writes)    |       +----------------+
   |                 |  DMA    |                     |       +----------------+
   |  coherent RAM   | <------ |                     | <---- |  device DMA    |   device reads/writes RAM
   +-----------------+         +---------------------+       +----------------+
```

```c
/* TX: build a descriptor in coherent DMA memory, then tell the device. */
desc->addr = cpu_to_le64(dma_addr);
desc->len  = cpu_to_le32(len);
dma_wmb();                         /* descriptor BODY visible to device before it sees OWN */
desc->flags = cpu_to_le32(DESC_OWN | DESC_LAST);
/* Doorbell: writel() orders all PRIOR normal-memory writes before the MMIO write on every arch. */
writel(ring->tail, ring->doorbell);
/* If you used writel_relaxed(), you must put wmb() before it. */

/* RX/complete: poll status written by the device, then read the rest. */
flags = le32_to_cpu(READ_ONCE(desc->flags));
if (!(flags & DESC_DONE))
	return;
dma_rmb();                         /* status load before the loads of fields the device wrote before it */
len = le32_to_cpu(desc->len);

/* readl() has acquire-like ordering vs. later normal-memory reads (so a DMA buffer is not read early).
 * Streaming DMA (dma_map_single) additionally needs dma_sync_single_for_{cpu,device} on non-coherent systems. */
```

## 9.8 Choosing the weakest correct tool (decision procedure)

```
   1. Can a LOCK protect it?           yes -> use it. Ordering is included. Stop.
   2. Is it read-mostly pointer data?   yes -> RCU (assign_pointer/dereference). Stop.
   3. Is it publish-after-init or a flag guarding data?   -> smp_store_release / smp_load_acquire.
   4. Is it "store then load of ANOTHER variable" (SB shape)? -> smp_mb() on both sides.
   5. Is it a counter whose value is not used to order other data? -> relaxed atomics/READ_ONCE.
   6. Is it refcount? -> refcount_t (already has the right ordering).
   7. Is it a device? -> readl/writel + dma_*mb() as in 9.7.
   8. Anything else? -> write a litmus test, run herd7, and explain it in a comment.

   Every barrier gets a comment of the form "pairs with <the other barrier, and where>".
   A barrier with no partner is almost certainly a bug.
```

## 9.9 Rust and the kernel memory model

Rust-for-Linux does **not** use C11's `core::sync::atomic` in kernel code: the kernel's contract is the
LKMM (dependencies, `smp_*` semantics, `READ_ONCE` semantics) which C11/Rust's model does not match. Newer
trees provide LKMM-flavoured wrappers (`kernel::sync::atomic`, `kernel::sync::barrier`); older trees go
through C helpers.

> *Illustrative sketch; the module path and exact type names are present only in recent trees. Verify in
> `rust/kernel/sync/` before relying on it.*

```rust
use kernel::sync::atomic::{Atomic, Acquire, Release, Relaxed};

struct Mailbox {
    payload: Atomic<u64>,          // data: relaxed is enough because the flag orders it
    ready:   Atomic<i32>,          // 0 = empty, 1 = full
}

impl Mailbox {
    fn send(&self, v: u64) {
        self.payload.store(v, Relaxed);
        self.ready.store(1, Release);              // = smp_store_release: payload store ordered before
    }
    fn try_recv(&self) -> Option<u64> {
        if self.ready.load(Acquire) == 1 {         // = smp_load_acquire: payload load ordered after
            Some(self.payload.load(Relaxed))
        } else {
            None
        }
    }
}
```

Most Rust kernel code never needs this: `Mutex<T>`/`SpinLock<T>` (acquire/release inside), `Arc<T>`
(`refcount_t` inside), `Revocable`/RCU wrappers cover the common patterns. Reach for explicit ordering only
when building such a primitive, and then pair every ordering argument with a `// ORDERING:` comment.

## 9.10 Verifying ordering claims

```
   herd7 -conf linux-kernel.cfg MP+pooncerelease+poacquireonce.litmus   # exhaustive: Never / Sometimes / Always
   cd tools/memory-model && ls litmus-tests/                            # hundreds of canonical tests
   klitmus7 ... -> kernel module that runs the test on THIS machine's hardware, in a loop
   CONFIG_KCSAN=y + CONFIG_KCSAN_WEAK_MEMORY=y    # detects data races and (heuristically) missing barriers
   CONFIG_PROVE_LOCKING, CONFIG_DEBUG_ATOMIC_SLEEP # not ordering, but catch protocol misuse
   Test on ARM64 (or an emulated weak machine): x86 hides most ordering bugs.
   Documentation: Documentation/memory-barriers.txt, tools/memory-model/Documentation/{explanation,recipes,
   access-marking}.txt, Documentation/atomic_t.txt, Documentation/atomic_bitops.txt.
```

---

# 10. Integrated example

One registry, all seven disciplines. Requirements: objects keyed by `u32`; created from process context;
looked up from **any** context including softirq (no sleeping); asynchronously processed by a workqueue;
survive memory pressure; unloadable module.

## 10.1 System view

```
   CONTEXTS                         OPERATIONS                       PROTECTION LAYERS
   ----------------------------     ------------------------------   ----------------------------------
   process (syscall/ioctl)  ------> obj_create()   (GFP_KERNEL)  -->  [alloc outside lock, mempool reserve]
   process                  ------> obj_remove()   (unpublish)   -->  spin_lock(obj_lock) + hash_del_rcu
   softirq / NAPI / process ------> obj_lookup_get() (RCU)       -->  rcu_read_lock + refcount_inc_not_zero
   process / softirq        ------> obj_kick()  (queue work)     -->  ref taken for the pending work
   workqueue worker (process)-----> obj_work_fn()               -->  drops the work's reference
   module exit              ------> obj_exit()   (quiesce)       -->  wq drain, rcu_barrier, then destroy caches

                +---------------------------- obj (one allocation from kmem_cache via mempool) ---------+
                |  key (immutable after publish)  ref (refcount_t)  node (hlist, RCU-linked)           |
                |  rcu_head (deferred free)       work (work_struct)  name -> kstrdup'd buffer (owned) |
                |  hits (atomic_t, relaxed stats)                                                      |
                +----------------------------------------------------------------------------------+

   OWNERSHIP:  table owns 1 ref. each lookup caller owns 1 ref. each pending work owns 1 ref.
   INVARIANT:  refcount can reach 0 only AFTER the object was removed from the table (unpublish first).
   LIFETIME:   free = call_rcu() after last put => RCU readers (who hold no ref) never see freed memory.
```

```
   time --------------------------------------------------------------------------------------------->

   CPU0 (softirq)   rcu_read_lock; find o; inc_not_zero OK ......... use(o) ........ put(o)
   CPU1 (process)                         remove(o): unpublish; put(table ref) ----------.
   CPU2 (worker)                                                        run work(o) ... put(work ref)
                                                                                           |
                                                          count -> 0 only after the LAST of the three
                                                          then call_rcu(free) -> grace period -> free
```

## 10.2 The C implementation

```c
// SPDX-License-Identifier: GPL-2.0
/* objreg: refcounted objects, RCU lookup, deferred work, guaranteed forward progress. */
#include <linux/module.h>
#include <linux/slab.h>
#include <linux/mempool.h>
#include <linux/refcount.h>
#include <linux/rcupdate.h>
#include <linux/rculist.h>
#include <linux/hashtable.h>
#include <linux/spinlock.h>
#include <linux/workqueue.h>
#include <linux/atomic.h>
#include <linux/string.h>

#define OBJ_HASH_BITS 6

struct obj {
	u32                key;       /* [SYNC] immutable after publish: readers need no lock for it           */
	refcount_t         ref;       /* [LIFE] 1 = table's ref; +1 per lookup holder; +1 per pending work      */
	struct hlist_node  node;      /* [SYNC] writers: obj_lock; readers: RCU                                 */
	struct rcu_head    rcu;       /* [LIFE] deferred free                                                    */
	struct work_struct work;      /* [LIFE] pending work owns a ref                                          */
	char              *name;      /* [OWN]  owned by obj; freed after the grace period (RCU readers may peek)*/
	atomic_t           hits;      /* [CONC] lockless stat: relaxed atomic, no ordering requirements          */
};

static DEFINE_HASHTABLE(obj_table, OBJ_HASH_BITS);
static DEFINE_SPINLOCK(obj_lock);                 /* protects: hash chains (updaters) + duplicate check */
static struct kmem_cache      *obj_cache;
static mempool_t              *obj_pool;          /* [FAIL] reserve so create can't be starved to death */
static struct workqueue_struct *obj_wq;

/* ---------------------------------------------------------------- allocation / free */

static void obj_work_fn(struct work_struct *w);

static struct obj *obj_alloc(u32 key, const char *name, gfp_t gfp)   /* [CTX] caller supplies gfp */
{
	struct obj *o;

	o = mempool_alloc(obj_pool, gfp);             /* with a sleepable gfp this cannot return NULL;     */
	if (!o)                                       /* with GFP_ATOMIC it can: stay generic and check    */
		return NULL;

	o->name = kstrdup(name, gfp);                 /* [FAIL] second allocation: undo the first on error  */
	if (!o->name) {
		mempool_free(o, obj_pool);
		return NULL;
	}

	o->key = key;                                 /* [OWN] object is PRIVATE: plain stores, no locks     */
	refcount_set(&o->ref, 1);                     /*       the table's reference (given on create)       */
	INIT_HLIST_NODE(&o->node);
	INIT_WORK(&o->work, obj_work_fn);
	atomic_set(&o->hits, 0);
	return o;                                     /* mempool memory is NOT zeroed: init EVERY field      */
}

static void obj_free_private(struct obj *o)       /* only for objects that were never published */
{
	kfree(o->name);
	mempool_free(o, obj_pool);
}

static void obj_free_rcu(struct rcu_head *head)   /* runs after a grace period: no reader can hold o */
{
	obj_free_private(container_of(head, struct obj, rcu));
}

static void obj_put(struct obj *o)                /* [LIFE] drop one reference */
{
	/* dec_and_test is RELEASE (+ACQUIRE on 0): the freeing CPU sees every holder's last stores. */
	if (refcount_dec_and_test(&o->ref))
		call_rcu(&o->rcu, obj_free_rcu);          /* any context; defers kfree past RCU readers */
}

/* ---------------------------------------------------------------- operations */

static int obj_create(u32 key, const char *name)   /* process ctx */
{
	struct obj *n, *o;
	int ret = 0;

	n = obj_alloc(key, name, GFP_KERNEL);          /* [FAIL][CTX] FALLIBLE PHASE, before any lock        */
	if (!n)
		return -ENOMEM;

	spin_lock(&obj_lock);                          /* [SYNC] COMMIT POINT                                  */
	hash_for_each_possible(obj_table, o, node, key) {
		if (o->key == key) {
			ret = -EEXIST;
			break;
		}
	}
	if (!ret)
		hash_add_rcu(obj_table, &n->node, key);    /* PUBLISH: release ordering for init stores [ORD]     */
	spin_unlock(&obj_lock);

	if (ret)
		obj_free_private(n);                       /* never published => direct free, no RCU needed     */
	return ret;
}

static struct obj *obj_lookup_get(u32 key)          /* ANY context, never sleeps */
{
	struct obj *o;

	rcu_read_lock();                                /* [LIFE] pins the MEMORY                               */
	hash_for_each_possible_rcu(obj_table, o, node, key) {
		if (o->key != key)
			continue;
		if (!refcount_inc_not_zero(&o->ref))       /* [LIFE] pins the OBJECT; fails if it is dying        */
			o = NULL;
		goto out;
	}
	o = NULL;
out:
	rcu_read_unlock();
	return o;                                       /* caller owns a reference; may now sleep with it      */
}

static int obj_remove(u32 key)                       /* process ctx */
{
	struct obj *o;
	bool found = false;

	spin_lock(&obj_lock);
	hash_for_each_possible(obj_table, o, node, key) {
		if (o->key == key) {
			hash_del_rcu(&o->node);                /* UNPUBLISH: new lookups can no longer find it         */
			found = true;
			break;
		}
	}
	spin_unlock(&obj_lock);

	if (!found)
		return -ENOENT;
	obj_put(o);                                     /* drop the table's reference                          */
	return 0;
}

static int obj_kick(u32 key)                         /* any context */
{
	struct obj *o = obj_lookup_get(key);

	if (!o)
		return -ENOENT;
	if (!queue_work(obj_wq, &o->work))               /* false: ALREADY pending; that instance has its own ref */
		obj_put(o);
	return 0;                                        /* else: our lookup ref is now the pending work's ref  */
}

static void obj_work_fn(struct work_struct *w)       /* workqueue: process ctx, may sleep */
{
	struct obj *o = container_of(w, struct obj, work);

	atomic_inc(&o->hits);                            /* relaxed RMW: a statistic, orders nothing            */
	pr_info("objreg: %u (%s) processed, hits=%d\n", o->key, o->name, atomic_read(&o->hits));
	obj_put(o);                                      /* drop the reference taken in obj_kick()              */
}

static int obj_hits(u32 key)                         /* RCU-only read: no reference needed for a peek */
{
	struct obj *o;
	int ret = -ENOENT;

	rcu_read_lock();
	hash_for_each_possible_rcu(obj_table, o, node, key)
		if (o->key == key) {
			ret = atomic_read(&o->hits);             /* memory valid thanks to RCU even if o is dying       */
			break;
		}
	rcu_read_unlock();
	return ret;
}

/* ---------------------------------------------------------------- module lifecycle */

static int __init objreg_init(void)
{
	int ret = -ENOMEM;

	obj_cache = kmem_cache_create("objreg", sizeof(struct obj), 0, SLAB_ACCOUNT | SLAB_HWCACHE_ALIGN, NULL);
	if (!obj_cache)
		return ret;

	obj_pool = mempool_create_slab_pool(8, obj_cache);
	if (!obj_pool)
		goto err_cache;

	obj_wq = alloc_workqueue("objreg", WQ_UNBOUND, 0);
	if (!obj_wq)
		goto err_pool;
	return 0;

err_pool:
	mempool_destroy(obj_pool);
err_cache:
	kmem_cache_destroy(obj_cache);
	return ret;
}

static void __exit objreg_exit(void)
{
	struct hlist_node *tmp;
	struct obj *o;
	int bkt;

	/* 1. UNPUBLISH everything (module users are gone: nobody calls create/kick any more) */
	spin_lock(&obj_lock);
	hash_for_each_safe(obj_table, bkt, tmp, o, node) {
		hash_del_rcu(&o->node);
		obj_put(o);                                  /* drop the table's ref (call_rcu is legal under a lock) */
	}
	spin_unlock(&obj_lock);

	destroy_workqueue(obj_wq);    /* 2. STOP EVENT SOURCES: drains pending work; each work drops its ref */
	rcu_barrier();                /* 3. WAIT for every queued call_rcu callback to FINISH: they use obj_pool */
	mempool_destroy(obj_pool);    /* 4. only now is it safe to destroy what the callbacks touched        */
	kmem_cache_destroy(obj_cache);
}

module_init(objreg_init);
module_exit(objreg_exit);
MODULE_LICENSE("GPL");
```

### How each discipline shows up

| Discipline | Where in the code | Rationale |
|---|---|---|
| Allocation context | `obj_alloc(.., gfp)`, `GFP_KERNEL` in `obj_create` only; lookup/kick never allocate | lookup runs in softirq |
| Ownership | table ref / lookup ref / work ref; `obj_free_private` vs `obj_put`; `name` owned by `obj` | each reference has exactly one owner and one drop site |
| Allocation failure | NULL checks; second-allocation undo; mempool reserve; goto ladder in init | `create` fails cleanly with `-ENOMEM` and no side effects |
| Concurrent access | `hits` is atomic; `key` immutable; chains guarded by lock + RCU | each field has exactly one protection scheme |
| Object lifetime | unpublish -> put -> `call_rcu`; `rcu_barrier` in exit | free only when unreachable AND drained |
| Synchronization | `obj_lock` (writers), RCU (readers), `refcount_inc_not_zero` | RCU for memory, refcount for life, lock for structure |
| Memory ordering | `hash_add_rcu` (release), `hash_for_each_possible_rcu` (dependency), `refcount_dec_and_test` (release/acquire) | no explicit barrier needed: the primitives carry them |

## 10.3 The Rust implementation

> *Illustrative: written against the `kernel` crate of roughly 6.13+ (`KVec`, `Arc`, `SpinLock`, `pin_init`,
> `workqueue`). Method names (e.g. `KVec::remove`, workqueue enqueue return type) shift between releases.
> Use it as a map of concepts, then fit it to `rust/kernel/` in your tree.*

```rust
// SPDX-License-Identifier: GPL-2.0
//! objreg in Rust: ownership/lifetime/failure are enforced by types instead of conventions.

use kernel::alloc::{flags::{GFP_ATOMIC, GFP_KERNEL}, KVec};
use kernel::prelude::*;
use kernel::sync::{new_spinlock, Arc, SpinLock};
use kernel::workqueue::{self, impl_has_work, new_work, Work, WorkItem};

module! {
    type: ObjRegMod,
    name: "objreg_rs",
    license: "GPL",
}

/// One object. Shared ownership via `Arc<Obj>` (refcount_t inside). `key`/`name` are immutable after
/// construction, so they need no lock: `&Obj` is only ever a shared, read-only view.
#[pin_data]
struct Obj {
    key: u32,
    name: KVec<u8>,          // [OWN] owned by Obj; freed by Drop when the last Arc goes away
    #[pin]
    work: Work<Obj>,         // pending work owns an Arc<Obj> (the reference in C's obj_kick)
}

impl_has_work! { impl HasWork<Self> for Obj { self.work } }

impl Obj {
    fn new(key: u32, name: &[u8]) -> Result<Arc<Self>> {
        // FALLIBLE PHASE: every step returns Result; any `?` drops what was built so far (the goto ladder).
        let mut n = KVec::with_capacity(name.len(), GFP_KERNEL)?;
        n.extend_from_slice(name, GFP_KERNEL)?;
        Arc::pin_init(
            pin_init!(Obj { key, name: n, work <- new_work!("Obj::work") }),
            GFP_KERNEL,
        )
    }
}

impl WorkItem for Obj {
    type Pointer = Arc<Obj>;                 // the work item OWNS one reference while queued/running

    fn run(this: Arc<Obj>) {
        pr_info!("objreg: {} processed\n", this.key);
        // `this` is dropped at end of scope = refcount-- (C: obj_put). Last owner frees the Obj.
    }
}

#[pin_data]
struct Registry {
    #[pin]
    table: SpinLock<KVec<Arc<Obj>>>,         // the vector lives INSIDE the lock: can't be touched without it
}

impl Registry {
    fn new() -> Result<Arc<Self>> {
        Arc::pin_init(
            pin_init!(Registry { table <- new_spinlock!(KVec::new(), "Registry::table") }),
            GFP_KERNEL,
        )
    }

    fn create(&self, key: u32, name: &[u8]) -> Result {
        let obj = Obj::new(key, name)?;                       // allocation OUTSIDE the lock, may sleep
        let mut t = self.table.lock();                         // spinlock: now atomic context
        if t.iter().any(|o| o.key == key) {
            return Err(EEXIST);                                // `obj` dropped here: private => freed directly
        }
        t.push(obj, GFP_ATOMIC)?;                              // atomic context => GFP_ATOMIC; may fail => `?`
        Ok(())                                                 // guard dropped => unlock
        // (To avoid GFP_ATOMIC: keep capacity ahead of time, e.g. reserve() under a mutex instead.)
    }

    /// Returns an OWNED reference (clone = refcount++). The caller may sleep with it.
    fn lookup(&self, key: u32) -> Option<Arc<Obj>> {
        let t = self.table.lock();
        t.iter().find(|o| o.key == key).cloned()
    }

    /// Unpublish: the table's reference moves OUT to the caller; dropping it releases the table's ownership.
    fn remove(&self, key: u32) -> Option<Arc<Obj>> {
        let mut t = self.table.lock();
        let idx = t.iter().position(|o| o.key == key)?;
        t.remove(idx).ok()
    }

    fn kick(&self, key: u32) -> Result {
        let obj = self.lookup(key).ok_or(ENOENT)?;             // +1 owned reference
        // Ownership of `obj` moves into the work queue. If the item was already queued the Arc comes back
        // as Err and is dropped here, the exact analogue of C's `if (!queue_work()) obj_put(o)`.
        let _ = workqueue::system().enqueue(obj);
        Ok(())
    }
}

struct ObjRegMod {
    reg: Arc<Registry>,
}

impl kernel::Module for ObjRegMod {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        let reg = Registry::new()?;
        reg.create(1, b"alpha")?;
        reg.kick(1)?;
        Ok(ObjRegMod { reg })
    }
}

impl Drop for ObjRegMod {
    fn drop(&mut self) {
        // Teardown order = field drop order. Before the module text can go away, no work item may still be
        // queued/running: use a dedicated owned queue and flush/destroy it here (the analogue of
        // destroy_workqueue + rcu_barrier in the C version).
    }
}
```

| Concern | C version | Rust version |
|---|---|---|
| Who frees `name`? | `kfree` in the RCU callback; you must remember | `Drop for KVec`, automatic |
| Early-return leaks | goto ladder | `?` + destructors |
| Using obj after put | possible (UAF) | cannot: `Arc` moved/dropped |
| Forgetting the lock | possible | impossible: data is *inside* `SpinLock<..>` |
| `GFP_KERNEL` under spinlock | `might_sleep` splat at runtime | still a runtime/klint issue, but every allocation visibly names its flags |
| Lock-free read path | RCU + `refcount_inc_not_zero` | uses a spinlock for lookup here; RCU lookup requires wrapper support or C helpers |
| Memory ordering | carried by `hash_add_rcu`/refcount | carried by `SpinLock`/`Arc`; no hand-written barriers |

---

# 11. Debugging toolbox

```
   +----------------------------+----------------------------------------------+--------------------------+
   | Tool / config              | Catches                                      | Notes                    |
   +----------------------------+----------------------------------------------+--------------------------+
   | KASAN (CONFIG_KASAN)       | UAF, OOB, double free (heap/stack/global)    | ~2x slowdown, 8:1 shadow;|
   |   generic / SW_TAGS / HW_TAGS (arm64 MTE)                                  | HW_TAGS is production-OK |
   | KFENCE                     | sampled UAF/OOB in production at ~0 cost     | guard pages, random      |
   | KMSAN                      | use of uninitialized memory (info leaks)     | clang only               |
   | UBSAN (+BOUNDS, SHIFT)     | UB, array bounds with __counted_by           |                          |
   | SLUB debug (slub_debug=FZPU)| redzone(Z), poison(P), sanity(F), track(U)  | boot param, per cache    |
   | init_on_alloc / init_on_free| uninitialized-heap hardening                |                          |
   | kmemleak                   | leaked allocations (error paths!)            | echo scan > .../kmemleak |
   | DEBUG_PAGEALLOC            | UAF of whole pages                           |                          |
   | CONFIG_FAULT_INJECTION     | failslab / fail_page_alloc / fail-nth        | chapter 5.8              |
   | lockdep (PROVE_LOCKING)    | deadlock cycles, IRQ/BH misuse, lock leaks   | the single most useful   |
   | DEBUG_ATOMIC_SLEEP         | might_sleep() in atomic context              | chapter 3                |
   | PROVE_RCU                  | rcu_dereference without protection, sleep    |                          |
   | DEBUG_OBJECTS_{RCU_HEAD,WORK,TIMERS} | double call_rcu/queue_work/timer init, freeing active objects|          |
   | REFCOUNT warnings (default)| inc-from-zero, overflow, underflow           | saturates, does not wrap |
   | KCSAN (+WEAK_MEMORY)       | data races, missing barriers (heuristic)     | marks: data_race()       |
   | LOCK_STAT, perf lock/c2c   | contention, false sharing                    |                          |
   | sparse (make C=1)          | __user/__rcu/__percpu/__iomem misuse, lock imbalance                    |
   | smatch / coccinelle        | error-path leaks, missing unlock, double free (static analysis)         |
   | syzkaller + KASAN/KCSAN    | fuzzing for all of the above                 |                          |
   | herd7 / klitmus7           | memory-model questions                       | chapter 9.10             |
   | Rust: klint, clippy, miri-ish docs, KUnit | atomic-context sleeping, API misuse | make LLVM=1 CLIPPY=1     |
   +----------------------------+----------------------------------------------+--------------------------+
```

How to read a KASAN use-after-free report (the three sections tell the whole story):

```
   BUG: KASAN: slab-use-after-free in obj_work_fn+0x..   Write of size 4 at addr ffff8881... by task kworker/3:1
    <stack of the BAD ACCESS>            <- who touched freed memory  (here: the work handler)
   Allocated by task 1234:
    kmem_cache_alloc / obj_alloc / obj_create ...        <- who allocated it
   Freed by task 5678:
    kmem_cache_free / obj_free_rcu / rcu_do_batch ...    <- who freed it (here: RCU callback => put too early)
   The buggy address belongs to the object at ffff8881... which belongs to the cache objreg of size 192
    ... [left redzone] [allocated object] [right redzone]

   Triage: (1) is the free path legal (refcount reached 0 legitimately)?  (2) then the bad accessor missed a
   reference (forgot get/inc_not_zero, or used after put).   (3) or the free was too early (kfree vs kfree_rcu).
```

---

# 12. Anti-pattern catalogue

| # | Anti-pattern | Discipline | Why it breaks | Fix |
|---|---|---|---|---|
| 1 | `kmalloc(GFP_KERNEL)` under `spin_lock` | context | sleeping in atomic | allocate before locking, or `GFP_ATOMIC` + handle failure |
| 2 | `in_interrupt() ? GFP_ATOMIC : GFP_KERNEL` | context | context guessing; wrong under `spin_lock`, `rcu_read_lock` | pass `gfp_t` from the caller |
| 3 | `GFP_KERNEL` in a lock-protected FS/IO path | context | reclaim recursion deadlock | `memalloc_nofs_save()`/`noio` scope |
| 4 | Using `vmalloc` memory for DMA | context | not physically contiguous / not DMA-mapped | DMA API |
| 5 | Calling the callee's `*_free()` after `*_register()` consumed it | ownership | double free / UAF | undo with `*_unregister()`, never `kfree` |
| 6 | Returning a pointer to a field protected by a lock the caller doesn't hold | ownership | borrowed pointer escapes its borrow | return a counted reference or copy |
| 7 | `devm_kzalloc` memory referenced from an open file | ownership/lifetime | freed at unbind, used after | refcounted object, `devm_add_action_or_reset` |
| 8 | Not checking `kmalloc` because "small never fails" | failure | NULL deref under memcg limit / fault injection | always check |
| 9 | `kmalloc(n * size)` | failure | overflow -> undersized buffer | `kmalloc_array`, `struct_size` |
| 10 | Half-modify structure, then allocate | failure | cannot roll back | fallible phase first, commit point, infallible phase |
| 11 | `NULL` and `ERR_PTR` mixed returns | failure | `IS_ERR_OR_NULL` confusion, missed cases | one convention per function |
| 12 | `x++` / `flag = 1` on shared data without marking | concurrency | lost update, tearing, hoisting | lock, atomic, `READ_ONCE`/`WRITE_ONCE` |
| 13 | check-then-act (`if (!p->init) init(p)`) | concurrency | two winners | `cmpxchg`, lock, or `test_and_set_bit` |
| 14 | Read user memory twice (TOCTOU) | concurrency | userspace changes it between reads | `copy_from_user` once; validate the copy |
| 15 | Per-CPU pointer used after preemption enabled | concurrency | migrated to another CPU | `get_cpu_ptr`/`this_cpu_*` or disable preemption |
| 16 | Hot fields of different CPUs in one cache line | concurrency | false sharing | per-CPU, `____cacheline_aligned_in_smp` |
| 17 | `kfree()` of RCU-visible object | lifetime | reader still dereferences | `kfree_rcu`/`call_rcu` after unpublish |
| 18 | `refcount_inc()` on a looked-up object under RCU | lifetime | resurrects dying object | `refcount_inc_not_zero()` |
| 19 | Timer/work/IRQ still armed while freeing owner | lifetime | callback runs on freed memory | `*_sync` stop calls before free |
| 20 | `module_exit` frees caches with RCU callbacks pending | lifetime | callback uses destroyed cache / unmapped text | `rcu_barrier()` first |
| 21 | Dropping the reference, then touching the object | lifetime | UAF | copy what you need before `put` |
| 22 | `list_del()` with concurrent RCU readers | lifetime/sync | poisoned `->next` crash | `list_del_rcu` |
| 23 | Taking a mutex in a context that can't sleep; or spinlock around `copy_from_user` | sync | sleep/fault in atomic | restructure, copy before lock |
| 24 | Lock A then B in one path, B then A in another | sync | ABBA deadlock | global ordering; lockdep |
| 25 | Process ctx takes `spin_lock` also taken in hardirq | sync | same-CPU self deadlock | `spin_lock_irqsave` in process ctx |
| 26 | Holding a lock while calling `cancel_work_sync`/`timer_delete_sync`/`wait_for_completion` the callee needs | sync | deadlock | drop lock, or flag + sync outside |
| 27 | `rwlock_t` everywhere "for read scalability" | sync | writer starvation, still bounces the line | RCU, or plain spinlock |
| 28 | Following pointers inside a seqlock read loop | sync | torn snapshot, UAF | use RCU for pointers; seqlock for plain data |
| 29 | Barrier with no partner; `smp_wmb()` alone | ordering | other side not ordered: no guarantee | pair `wmb`/`rmb`, or use release/acquire |
| 30 | Plain-store publish of pointer to new object | ordering | reader sees pointer before fields | `rcu_assign_pointer` / `smp_store_release` |
| 31 | "Works on x86" lock-free code | ordering | TSO hides reorderings, ARM breaks | LKMM + litmus test + arm64 testing |
| 32 | Release/acquire used for store-then-load (SB) handshakes | ordering | allowed to reorder | `smp_mb()` both sides |
| 33 | `waitqueue_active()` without a preceding `smp_mb()` | ordering | lost wakeup | `smp_mb()` or just `wake_up()` |
| 34 | `writel_relaxed()` after filling DMA descriptor without `wmb()` | ordering | device reads stale descriptor | `writel()` or add `wmb()` |
| 35 | Assuming `atomic_inc()` is a barrier | ordering | it is relaxed; `atomic_inc_return()` is full | `smp_mb__before/after_atomic` |

---

# 13. Review checklist and reading list

## 13.1 The checklist: ask for every pointer and every function

```
 CONTEXT   [ ] What contexts can reach this function? (process / softirq / hardirq / NMI / RT)
           [ ] Does it sleep? Is every caller able to? Is `might_sleep()` annotated?
           [ ] Is the gfp_t supplied by the caller? Is any lock held that reclaim could need (NOFS/NOIO)?
 OWNERSHIP [ ] For each pointer: owner, borrower, or counted reference? Written in a comment/name?
           [ ] On success and on failure, who owns each argument? Is the contract documented?
           [ ] After publishing, is teardown done via the inverse call, never bare kfree?
 FAILURE   [ ] Every allocation checked? Overflow-safe sizes? User-controlled sizes bounded and accounted?
           [ ] Fallible work -> commit point -> infallible work? Partial state unwound in reverse order?
           [ ] Need forward progress? mempool/NOFAIL? Tested with failslab / fail-nth?
 CONCURRENCY [ ] Which fields are shared? For each: lock / marked / immutable / private-until-published?
           [ ] Check-then-act sequences atomic? Per-CPU pointers pinned? False sharing considered?
           [ ] Userspace data fetched once? Hot-unplug, unload, close-vs-ioctl races handled?
 LIFETIME  [ ] Who can still hold a pointer when we free? Refcount, RCU, lock, or structure?
           [ ] Unpublish -> quiesce async sources (irq/timer/work) -> drain readers -> free?
           [ ] refcount_inc_not_zero for lookups of possibly-dying objects? kfree_rcu where readers exist?
           [ ] Module exit: rcu_barrier, flush wq, destroy caches last?
 SYNC      [ ] One protector per invariant, documented? Lock variant matches contexts (_bh/_irq)?
           [ ] Lock order documented and acyclic? No sleeping/allocation/callouts under spinlocks?
           [ ] lockdep annotations (lockdep_assert_held) present and tested with PROVE_LOCKING?
 ORDERING  [ ] Is anything published/consumed lock-free? release/acquire or RCU used?
           [ ] Any SB-shaped handshake? smp_mb on both sides? Every barrier commented with its partner?
           [ ] Device access: dma_*mb / readl / writel semantics respected? Tested on a weak-memory arch?
```

## 13.2 One-page summary

```
   +---------------------------------------------------------------------------------------------+
   |  CONTEXT       decides flags & locks.  Callers pass gfp. Scope with memalloc_*_save.          |
   |  OWNERSHIP     one owner or counted refs. Transfer contracts explicit. Undo by inverse API.   |
   |  FAILURE       normal control flow. Fallible phase -> commit -> infallible. Test with failslab.|
   |  CONCURRENCY   every shared access: locked, marked, immutable or private. x++ is not atomic.    |
   |  LIFETIME      unpublish, quiesce, drain (refcount / RCU), THEN free. Async jobs own a ref.     |
   |  SYNCHRONIZATION invariant -> one protector. lock for structure, RCU for memory, refcount for  |
   |                life. Document ordering of locks. lockdep is your friend.                       |
   |  ORDERING      locks > RCU > acquire/release > smp_mb > relaxed. Barriers come in PAIRS.       |
   |                SB needs smp_mb. x86 passing proves nothing.                                    |
   +---------------------------------------------------------------------------------------------+
   Rust: allocation = explicit Flags + Result;  ownership = KBox/Arc/ARef;  failure = `?` + Drop;
         races = Send/Sync + guards;  lifetime = Arc/Revocable/Drop order;  ordering = locks first.
```

## 13.3 Exercises (build the mental model by doing)

1. **Break it on purpose.** In the C module, replace `call_rcu` with an immediate `kfree`. Run a
   lookup-hammering thread plus `obj_remove` in a loop under KASAN. Read the report: identify access, alloc,
   free stacks.
2. **Break the ordering.** Publish a pointer with a plain store instead of `hash_add_rcu`; compile for
   arm64 (QEMU) and stress. Then write the MP litmus test and check it with `herd7`.
3. **Failure paths.** Enable `failslab` with `ignore-gfp-wait=N` and `fail-nth`; run `obj_create` in a
   loop with kmemleak on. Find (or prove absence of) leaks in every error path.
4. **Context.** Call `obj_create` from a `tasklet` under `CONFIG_DEBUG_ATOMIC_SLEEP`. Fix it two ways:
   preallocate from process context, or pass `GFP_ATOMIC` and handle failure.
5. **Deadlock.** Create an ABBA between two locks and read lockdep's report. Then move one lock acquisition
   to follow a documented order.
6. **SB.** Write the store-buffering test with `smp_store_release`/`smp_load_acquire` only and show with
   `herd7` that the bad outcome is still allowed; add `smp_mb()` and watch it disappear.
7. **Lifetime teardown.** Add a self-rearming timer to `struct obj`. Write the teardown that stops it
   safely (`timer_shutdown_sync`), including the case where the timer callback takes `obj_lock`.
8. **Rust port.** Re-implement `obj_hits()` in Rust using the tree's RCU wrapper (or a C helper), and write
   down the `SAFETY` argument for each `unsafe` block.

## 13.4 Reading list (in the kernel tree)

```
   Allocation / mm      Documentation/core-api/memory-allocation.rst   Documentation/core-api/mm-api.rst
                        Documentation/mm/slub.rst                      include/linux/gfp_types.h
                        Documentation/arch/x86/x86_64/mm.rst           Documentation/core-api/this_cpu_ops.rst
                        Documentation/process/deprecated.rst           include/linux/overflow.h
   Ownership / cleanup  include/linux/cleanup.h                        Documentation/driver-api/driver-model/devres.rst
                        Documentation/core-api/kref.rst                Documentation/core-api/refcount-vs-atomic.rst
   Fault injection      Documentation/fault-injection/fault-injection.rst
   Concurrency / locks  Documentation/kernel-hacking/locking.rst       Documentation/locking/locktypes.rst
                        Documentation/locking/lockdep-design.rst       Documentation/locking/seqlock.rst
   RCU                  Documentation/RCU/whatisRCU.rst                Documentation/RCU/rcu_dereference.rst
                        Documentation/RCU/checklist.rst                Documentation/RCU/listRCU.rst
   Lifetime             Documentation/core-api/workqueue.rst           Documentation/driver-api/basics.rst (kobject/device)
   Memory ordering      Documentation/memory-barriers.txt              Documentation/atomic_t.txt
                        Documentation/atomic_bitops.txt                tools/memory-model/Documentation/explanation.txt
                        tools/memory-model/Documentation/recipes.txt   tools/memory-model/Documentation/access-marking.txt
   Debugging            Documentation/dev-tools/{kasan,kfence,kmsan,kcsan,kmemleak,ubsan}.rst
   Rust                 Documentation/rust/   rust/kernel/{alloc,sync,types,workqueue,revocable,devres}.rs
                        rust/pin-init/        samples/rust/
   Books / papers       "Is Parallel Programming Hard, And, If So, What Can You Do About It?" (McKenney)
                        "Linux Kernel Development" (Love);  "Understanding the Linux Virtual Memory Manager"
                        LWN: "A formal kernel memory-ordering model" (parts 1 and 2); LWN on RCU, SLUB, cleanup.h
```

*End of guide.*
