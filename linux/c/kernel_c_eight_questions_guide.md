# The Eight Questions of Linux Kernel Programming

A companion to *Linux Kernel C: Restrictions, Conventions, and Why They Exist*. That guide explained **what** kernel C forbids. This one explains **how to think** while writing kernel code, using the eight questions:

```
 When programming in Linux kernel C you must additionally think about:

  1. EXECUTION CONTEXT   Am I in process, interrupt, or another context?
  2. MEMORY              Is this memory physically accessible, virtually mapped, and valid?
  3. CONCURRENCY         Can another CPU access this data simultaneously?
  4. SYNCHRONIZATION     Do I need a spinlock, mutex, atomic op, or memory barrier?
  5. STACK               How much stack does this function consume?
  6. CPU                 Am I using CPU instructions and registers correctly?
  7. COMPILER            Could compiler optimizations change assumptions about my code?
  8. HARDWARE            Does this code behave correctly on different architectures?
```

> **Version note.** Kernel internals change. Numbers (stack sizes, bit layouts) are typical for x86_64 on recent 6.x kernels. Rust-for-Linux API names (`KBox`, `KVec`, `pin-init`, workqueue and IRQ abstractions) have changed across releases, so treat Rust snippets as illustrative and check `rust/kernel/` and `samples/rust/` in your tree.

---

## Table of Contents

0. [How the eight questions fit together](#0-how-the-eight-questions-fit-together)
1. [Execution context](#1-execution-context)
2. [Memory](#2-memory)
3. [Concurrency](#3-concurrency)
4. [Synchronization](#4-synchronization)
5. [Stack](#5-stack)
6. [CPU](#6-cpu)
7. [Compiler](#7-compiler)
8. [Hardware / architectures](#8-hardware-and-architectures)
9. [Worked example: one driver, all eight questions](#9-worked-example)
10. [The review checklist](#10-the-review-checklist)
11. [Self-test with answers](#11-self-test)
12. [Where to dig deeper](#12-further-reading)

---

## 0. How the eight questions fit together

The eight questions are not independent. They form layers, from "who am I" down to "what physical machine am I on":

```
 +------------------------------------------------------------------------+
 |  LAYER A: WHO AM I, AND WHAT MAY I DO?                                  |
 |     (1) Execution context   -> decides: may I sleep? allocate? fault?    |
 +------------------------------------------------------------------------+
 |  LAYER B: WHAT DATA DO I TOUCH, AND WHO ELSE TOUCHES IT?                |
 |     (2) Memory              -> is the address real, mapped, mine, alive?  |
 |     (3) Concurrency         -> who else can touch it right now?          |
 |     (4) Synchronization     -> what mechanism makes sharing correct?     |
 +------------------------------------------------------------------------+
 |  LAYER C: WHAT RESOURCES DOES MY CODE CONSUME?                          |
 |     (5) Stack               -> how many bytes of the fixed stack?        |
 |     (6) CPU                 -> which registers/instructions/privileges?  |
 +------------------------------------------------------------------------+
 |  LAYER D: WHAT TRANSLATES MY CODE INTO REALITY?                         |
 |     (7) Compiler           -> does the generated code mean what I wrote? |
 |     (8) Hardware           -> does the machine execute it as I assume?   |
 +------------------------------------------------------------------------+
```

A useful way to see it: **questions 1 to 4 are about correctness of logic and sharing; 5 and 6 are about resource limits; 7 and 8 are about the gap between the code you wrote and what actually executes.** Every real kernel bug lives in one (usually two) of these.

How these relate to the earlier guide:

| Earlier restriction | Eight-question view |
|---|---|
| Floating point | (6) CPU state, (1) context |
| VLAs, recursion | (5) stack |
| No libc | (1) context, (2) memory |
| Dynamic allocation (GFP) | (1) context, (2) memory |
| Pointer arithmetic | (2) memory, (7) compiler |
| Integer types | (8) hardware, (7) compiler |
| Struct layout | (8) hardware, (3) concurrency (false sharing) |
| Concurrency | (3), (4) |
| Inline assembly | (6) CPU, (7) compiler, (8) hardware |

---

## 1. Execution context

> *Am I executing in process context, interrupt context, or another context?*

### 1.1 What "context" means

A context is **the environment your code was entered from**. It determines three things: *whose stack you are on*, *what state is valid* (for example, is `current` meaningful?), and *whether you may sleep*.

```
 +-----------------------------------------------------------------------------+
 |                         THE KERNEL EXECUTION CONTEXTS                       |
 +-----------------+--------------------------------------------------------- +
 |                 |                                                           |
 | PROCESS CONTEXT |  Running on behalf of a task: a syscall, a kernel thread,   |
 |  (task context) |  a workqueue worker.  `current` is valid.  CAN SLEEP        |
 |                 |  (unless you made it atomic: spinlock held, IRQs off,       |
 |                 |  preempt disabled, RCU read lock in non-preemptible RCU).   |
 +-----------------+-------------------------------------------------------------+
 | SOFTIRQ / BH    |  Deferred interrupt work: networking RX/TX, timers, tasklets,|
 | CONTEXT         |  block completions. Runs after a hardirq or in ksoftirqd.   |
 |                 |  Not tied to a task (`current` is just whoever was running). |
 |                 |  CANNOT SLEEP. Same softirq can run on many CPUs at once.    |
 +-----------------+-------------------------------------------------------------+
 | HARDIRQ         |  Top half of a device interrupt. IRQ line masked or the      |
 | CONTEXT         |  handler runs with local IRQs disabled. CANNOT SLEEP.        |
 |                 |  Must be very short. `current` meaningless.                  |
 +-----------------+-------------------------------------------------------------+
 | NMI / MCE       |  Non-maskable. Can interrupt ANYTHING, even irq-disabled     |
 |                 |  code and spinlock holders. Almost nothing is safe: no       |
 |                 |  normal locks, no allocation, special stacks.                |
 +-----------------+-------------------------------------------------------------+
 | EARLY BOOT /    |  Before scheduler or allocator is ready; __init code;        |
 | SPECIAL         |  entry code with limited state (noinstr); suspend/resume;    |
 |                 |  CPU hotplug callbacks; RCU callbacks (softirq-like).        |
 +-----------------+-------------------------------------------------------------+
```

### 1.2 How the kernel knows: `preempt_count`

```
   preempt_count (per task; saved/restored on context switch, incremented on IRQ entry)

   bit 31 ........ 24   23..20    19..16     15..8      7..0
   +----------------+---------+----------+----------+-----------+
   | flags (NEED_   |  NMI    |  HARDIRQ | SOFTIRQ  | PREEMPT   |
   |  RESCHED etc.) |  depth  |  depth   | /BH depth| disable   |
   +----------------+---------+----------+----------+-----------+

   spin_lock()       -> preempt count +1  (PREEMPT field)
   local_bh_disable()-> SOFTIRQ field +2 (offset)
   irq_enter()       -> HARDIRQ field +1
   nmi_enter()       -> NMI field +1

   Predicates (include/linux/preempt.h):
     in_nmi()            in_hardirq()          in_serving_softirq()
     in_task()           -> true if NOT in any of hardirq/softirq/NMI (modern way to test "process-ish")
     in_atomic()         -> "preempt_count != 0": can't schedule
     irqs_disabled()     -> hardware IRQ flag cleared on this CPU
```
Pitfall: `in_interrupt()` is old and ambiguous (it also returns true when BH is *disabled* in process context). Prefer `in_task()`, `in_hardirq()`, `in_nmi()`, and better still: **design APIs so callers pass the context** (a `gfp_t` argument is exactly that), rather than having a function guess.

### 1.3 The capability matrix

```
                                  PROCESS     SOFTIRQ    HARDIRQ     NMI
 -------------------------------------------------------------------------------
 may sleep / schedule()             YES         NO         NO         NO
 mutex_lock, down(), msleep         YES         NO         NO         NO
 kmalloc(GFP_KERNEL)                YES         NO         NO         NO
 kmalloc(GFP_ATOMIC)                yes         yes        yes (avoid) NO
 copy_to/from_user                  YES         NO         NO         NO
   (may fault -> may sleep)
 `current` meaningful               YES         NO         NO         NO
 spin_lock                          yes         yes        yes        DANGEROUS*
 spin_lock_irqsave                  yes         yes        yes        DANGEROUS*
 RCU read side                      yes         yes        yes        yes (special)
 printk                             yes         yes        yes        yes (deferred/NMI-safe)
 wake_up()                          yes         yes        yes        no
 schedule_work / tasklet_schedule   yes         yes        yes        no (use irq_work)
 -------------------------------------------------------------------------------
 * an NMI can interrupt code that already holds that lock => deadlock. Use only NMI-safe
   primitives (lockless data structures, irq_work, per-CPU data).
```

### 1.4 What breaks when you get it wrong

```
 You sleep in atomic context:

   spin_lock(&l);
   data = kmalloc(sz, GFP_KERNEL);    <-- may sleep: scheduler switches to another task
   ...                                 which tries spin_lock(&l) on this CPU => spins forever
                                       (holder can never run again) => HARD LOCKUP

   Debug build says:  BUG: sleeping function called from invalid context at mm/slab.h:...
                      in_atomic(): 1, irqs_disabled(): 0, pid: 1234, name: foo

 You use `current` in an IRQ handler:
   -> it names whatever task was interrupted: unrelated process. Silent logic bug.

 You touch user memory in an IRQ handler:
   -> there may be no user address space; or the fault can't be serviced => oops.
```

### 1.5 How to move work between contexts (the "top half / bottom half" pattern)

The standard design: do the **minimum** in the fast, restrictive context; push the rest to a more capable one.

```
   DEVICE
     |  interrupt
     v
 +--------------------------+   fast, atomic, can't sleep
 | HARDIRQ (top half)       |   - read/ack device status
 |  irq handler             |   - grab data into a buffer
 +------------+-------------+   - schedule the next stage
              |
      +-------+---------------------------+
      |                                   |
      v                                   v
 +---------------------+       +-------------------------------+
 | SOFTIRQ / tasklet / |       | THREADED IRQ  or  WORKQUEUE   |
 | timer (can't sleep) |       | (PROCESS CONTEXT; can sleep,  |
 | e.g. net RX         |       |  allocate with GFP_KERNEL,    |
 +---------------------+       |  take mutexes, do I2C/SPI,    |
                               |  copy to user, etc.)          |
                               +-------------------------------+
```

| Mechanism | Context it runs in | Use when |
|---|---|---|
| `request_irq()` handler | hardirq | ack hardware, tiny work |
| `request_threaded_irq()` thread fn | process (kernel thread) | work that may sleep; slow buses |
| softirq / tasklet (tasklets are being phased out) | softirq | high-rate, non-sleeping, per-CPU work (networking) |
| `timer_setup()` callback | softirq | timeouts, non-sleeping |
| `INIT_WORK` + `schedule_work()` / `queue_work()` | process (kworker) | general deferred work that may sleep |
| `kthread_run()` | process | long-running loop |
| `irq_work_queue()` | hardirq (self-IPI) | defer from NMI to a safe place |
| `wait_event()` / `completion` | process | wait for something |

### 1.6 Code

```c
struct mydev {
	void __iomem        *regs;
	spinlock_t           lock;        /* protects `pending` (shared irq <-> work) */
	struct list_head     pending;
	struct work_struct   work;
	struct mutex         cfg_lock;    /* process context only */
};

/* ---- HARDIRQ: [ctx=hardirq] no sleeping, no GFP_KERNEL, no mutex, no user access ---- */
static irqreturn_t mydev_irq(int irq, void *data)
{
	struct mydev *d = data;
	u32 st = readl(d->regs + REG_STATUS);       /* MMIO read */
	struct rx_item *it;

	if (!(st & STATUS_RX))
		return IRQ_NONE;                        /* shared line: not ours */

	writel(st & STATUS_RX, d->regs + REG_ACK);  /* ack */

	it = kmalloc(sizeof(*it), GFP_ATOMIC);      /* only atomic allocation allowed here */
	if (!it) {
		d->stats_dropped++;                      /* handle failure: drop */
		return IRQ_HANDLED;
	}
	it->val = readl(d->regs + REG_DATA);

	spin_lock(&d->lock);                         /* IRQs already off in a hardirq handler */
	list_add_tail(&it->node, &d->pending);
	spin_unlock(&d->lock);

	schedule_work(&d->work);                     /* hand off to process context */
	return IRQ_HANDLED;
}

/* ---- WORKQUEUE: [ctx=process] may sleep ---- */
static void mydev_work(struct work_struct *w)
{
	struct mydev *d = container_of(w, struct mydev, work);
	struct rx_item *it, *tmp;
	LIST_HEAD(local);

	spin_lock_irq(&d->lock);                     /* shared with hardirq -> block local IRQs */
	list_splice_init(&d->pending, &local);       /* grab everything, hold lock briefly */
	spin_unlock_irq(&d->lock);

	list_for_each_entry_safe(it, tmp, &local, node) {
		mutex_lock(&d->cfg_lock);                /* sleeping lock: fine here */
		process_item(d, it);                     /* may sleep, GFP_KERNEL, I2C, ... */
		mutex_unlock(&d->cfg_lock);
		list_del(&it->node);
		kfree(it);
	}
}
```

Debug aids: `might_sleep()` at the top of functions that can sleep (with `CONFIG_DEBUG_ATOMIC_SLEEP` it warns if called in atomic context), `lockdep_assert_irqs_disabled()`, `WARN_ON_ONCE(in_hardirq())`, `lockdep` IRQ-state tracking (finds "lock taken in IRQ but acquired with IRQs enabled elsewhere").

### 1.7 Rust

Rust does not (yet) encode "atomic vs sleepable context" in the type system; the kernel crate encodes it through **abstractions that only offer legal operations**:

```rust
use kernel::prelude::*;
use kernel::workqueue::{self, Work, WorkItem};
use kernel::sync::{Arc, SpinLock, Mutex};

#[pin_data]
struct MyDev {
    #[pin] pending: SpinLock<KVec<u32>>,   // shared irq <-> work: spinlock (non-sleeping)
    #[pin] cfg: Mutex<Config>,             // process context only: Mutex (may sleep)
    #[pin] work: Work<MyDev>,
}

impl WorkItem for MyDev {
    type Pointer = Arc<MyDev>;
    fn run(this: Arc<MyDev>) {                         // runs in process context (kworker)
        let items = core::mem::take(&mut *this.pending.lock());   // short critical section
        for v in items.iter() {
            let cfg = this.cfg.lock();                 // sleeping lock is fine here
            process_item(&cfg, *v);
        }
    }
}
// In an IRQ handler abstraction you only get access to non-sleeping operations:
// SpinLock::lock() is available, Mutex::lock() is the thing you must not call; code review and
// lockdep/DEBUG_ATOMIC_SLEEP still catch mistakes at runtime.
```
Key point: **Rust prevents data races and memory errors, not "wrong context" mistakes.** `GFP_KERNEL` in an IRQ handler is still a runtime bug (though the kernel crate steers APIs toward explicit flags so reviewers can see them).

### 1.8 Checklist for question 1

- What are **all** the contexts this function can be called from? (Trace callers; check `EXPORT_SYMBOL`s, callbacks registered with other subsystems.)
- Document it: comments like `/* Context: process, may sleep */` or kernel-doc `Context:` lines.
- If called from both atomic and process contexts, take a `gfp_t` parameter or split into two functions.
- Does any callee sleep? (`might_sleep()` is transitive: one sleeping callee makes the caller sleep.)

---

## 2. Memory

> *Is this memory physically accessible, virtually mapped, and valid?*

"Valid" has **five** separate meanings. A pointer that passes one can fail another.

```
 +---------------------------------------------------------------------------+
 |  VALID MEMORY = all five true at the same moment of use                    |
 |                                                                            |
 |  (a) ADDRESS KIND   the right kind of address for this operation           |
 |  (b) MAPPED         page tables contain a translation (present)            |
 |  (c) PERMITTED      the mapping allows this access (R/W/X, user/kernel)    |
 |  (d) ALIVE          the object has been allocated and not yet freed        |
 |  (e) INITIALIZED    and contains what you think it does (+ proper size)    |
 +---------------------------------------------------------------------------+
```

### 2.1 (a) Address kinds: never mix them

```
                    CPU side                                   DEVICE side
   +--------------------------------------+        +------------------------------+
   |  USER VIRTUAL ADDRESS  (__user)      |        |  BUS / DMA ADDRESS           |
   |   per-process, translated by MMU     |        |   (dma_addr_t)               |
   +--------------------------------------+        |   what a DEVICE puts on its  |
   |  KERNEL VIRTUAL ADDRESS              |        |   address lines; possibly    |
   |   direct map / vmalloc / stack / ... |        |   translated by an IOMMU     |
   +-------------------+------------------+        +--------------+---------------+
                       |  MMU page tables                         |  IOMMU (optional)
                       v                                          v
   +--------------------------------------------------------------------------+
   |                 PHYSICAL ADDRESS (phys_addr_t) -- real RAM / MMIO         |
   +--------------------------------------------------------------------------+

   Conversions (valid ONLY in the stated cases):
     virt_to_phys()/__pa()   kernel virtual in the DIRECT MAP (kmalloc memory, not vmalloc, not vmap stack)
     phys_to_virt()          RAM physical -> direct-map virtual
     ioremap(phys, size)     MMIO physical -> kernel virtual (uncached); access with readl/writel
     vmalloc_to_page()       vmalloc address -> struct page
     dma_map_single()/dma_map_page()   CPU memory -> dma_addr_t for a device (handles IOMMU, cache sync)
     page_to_pfn(), pfn_to_page()      struct page <-> page frame number
```
Bug patterns:

- `virt_to_phys(vmalloc_ptr)` or on a stack buffer -> garbage (not in direct map).
- Giving a device `virt_to_phys()` instead of a `dma_addr_t` -> breaks with an IOMMU or on SoCs with offsets.
- Dereferencing an `__iomem` pointer directly (`*regs`) instead of `readl(regs)` -> wrong ordering/width, may be illegal on some archs.
- Dereferencing a `__user` pointer.

### 2.2 (b) Mapped: how an address becomes data (x86_64, 4 KiB pages)

```
 64-bit virtual address (48 bits used with 4-level paging):

  63   48 47     39 38     30 29     21 20     12 11          0
 +-------+---------+---------+---------+---------+-------------+
 | sign  |  PGD    |  PUD    |  PMD    |  PTE    |  page       |
 | ext.  | idx(9b) | idx(9b) | idx(9b) | idx(9b) |  offset(12b)|
 +-------+----+----+----+----+----+----+----+----+-------------+
              |         |         |         |
  CR3 ---> [ PGD ] ---> [ PUD ] ---> [ PMD ] ---> [ PTE ] ---> physical page frame
           512 entries each, 4 KiB table, each entry: present, R/W, U/S, NX, accessed, dirty, PFN ...

  Hardware caches translations in the TLB. Changing a mapping requires a TLB flush
  (invlpg, or a CR3 reload; on SMP, other CPUs are told via IPI "TLB shootdown").

  Large pages: a PMD entry may map 2 MiB directly (skips the PTE level); PUD may map 1 GiB.
```
What can go wrong at this layer:

| Situation | Result |
|---|---|
| Address not present in the page tables | page fault. In process context the kernel may resolve it (user pages, swap). For kernel addresses it usually means **oops** |
| Page fault while in atomic context touching user memory | cannot be serviced (it may sleep) -> `copy_from_user` fails or the kernel warns; use `pagefault_disable()` knowingly |
| Stale TLB entry after you changed/freed a mapping | access to memory that was reassigned: **data corruption** |
| Mapping exists but permission denies (NX, RO, SMAP/SMEP) | protection fault -> oops |

Rules of thumb:

- **kmalloc/kzalloc/direct map memory** is always mapped and physically contiguous. Cheapest to use. Safe for DMA (with the DMA API).
- **vmalloc memory** is mapped but physically scattered. Not DMA-able as a single buffer.
- **Kernel stack** (with `VMAP_STACK`) is vmalloc-like. **Never DMA from stack buffers** and never `virt_to_phys` them.
- **User memory** is mapped only for the current process and may be non-present. Use `copy_*_user`.
- **MMIO** exists only through `ioremap`; accessing physical addresses directly is invalid.
- **Highmem** (32-bit) is not permanently mapped: use `kmap_local_page()`.

### 2.3 (c) Permitted

```
 Kernel text   : R + X, not W       (W^X enforced; CONFIG_STRICT_KERNEL_RWX)
 Kernel rodata : R
 Kernel data   : R + W, not X
 User pages    : accessible from kernel only deliberately (SMAP blocks accidental access),
                 and never executable from the kernel (SMEP)
```
Writing to `const` data, executing from data, or letting the kernel read user memory without `stac`/`clac` all fault. This is deliberate defence in depth.

### 2.4 (d) Alive: lifetime is memory validity

A perfectly mapped, perfectly aligned pointer to a **freed** object is still invalid. This is the dominant class of exploitable kernel bugs (use-after-free).

```
   time ---->
   CPU 0:  p = find_obj();   ........  use p->x   <--- p already freed? 
   CPU 1:                  kfree(obj);       ^
                                             |  (races with free: needs a reference or RCU)

   Defences:
     refcounts (kref/refcount_t)         "I hold a reference, so it can't be freed"
     RCU                                 "freed only after all readers finish"
     locks                               "freeing requires the lock I hold"
     ownership transfer discipline       "after handing it off, I don't touch it"
     debugging: KASAN, KFENCE, SLUB poisoning, kmemleak
```

```c
/* Object found in a shared table: take a reference while still protected */
rcu_read_lock();
obj = rhashtable_lookup(&tbl, &key, params);
if (obj && !refcount_inc_not_zero(&obj->ref))   /* fails if it's being freed */
	obj = NULL;
rcu_read_unlock();
if (!obj)
	return -ENOENT;
/* ... safe to use obj outside the RCU section ... */
put_obj(obj);                                   /* drops the ref; frees on last put */
```

### 2.5 (e) Initialized and correctly sized

- `kmalloc` memory contains **stale data** (possibly secrets from a prior user). Use `kzalloc` unless you overwrite every byte. Copying structs with padding to user space needs full zeroing (section 10 of the first guide).
- Size must match: `sizeof(*p)`, bounds from trusted lengths, no integer overflow in `n * size`.
- Alignment must satisfy the type (and DMA/cache requirements).

### 2.6 DMA and caches (memory that two agents share)

CPU and device both read/write the same RAM, and the CPU has caches:

```
          +---------+            +---------+
          |  CPU    |            | DEVICE  |
          | caches  |            | (DMA)   |
          +----+----+            +----+----+
               |                      |
               +----------+-----------+
                          v
                    +------------+
                    |   DRAM     |
                    +------------+

  x86: DMA is cache-coherent (hardware snoops).  Many ARM/RISC-V/MIPS SoCs: NOT coherent.
  Without proper API use, the CPU may read stale cached data after the device wrote,
  or the device may read stale RAM because the CPU's write is still in its cache.
```
```c
/* Streaming mapping (one-shot buffers) */
dma_addr_t h = dma_map_single(dev, buf, len, DMA_TO_DEVICE);
if (dma_mapping_error(dev, h))
	return -ENOMEM;
/* give `h` (NOT virt_to_phys(buf)) to the device */
...
dma_unmap_single(dev, h, len, DMA_TO_DEVICE);   /* flushes/invalidates as needed */

/* Coherent mapping (long-lived descriptor rings) */
void *ring = dma_alloc_coherent(dev, size, &ring_dma, GFP_KERNEL);
...
dma_free_coherent(dev, size, ring, ring_dma);

/* Tell the DMA API what your device can address */
dma_set_mask_and_coherent(dev, DMA_BIT_MASK(40));
```
Never DMA to/from the stack, never DMA from `vmalloc` memory as if contiguous, and respect ownership: while mapped to the device (`DMA_FROM_DEVICE`), the CPU must not touch the buffer unless you `dma_sync_single_for_cpu()`.

### 2.7 MMIO

```c
void __iomem *regs = devm_ioremap_resource(dev, res);   /* or pcim_iomap, of_iomap */
if (IS_ERR(regs))
	return PTR_ERR(regs);

u32 v = readl(regs + REG_STATUS);     /* 32-bit read, ordered w.r.t. later memory accesses */
writel(v | EN, regs + REG_CTRL);      /* 32-bit write, ordered after earlier memory writes */
writel_relaxed(...);                  /* no ordering against normal memory: you add barriers */

/* Posted writes: a write may not have reached the device when writel returns. */
writel(CMD_RESET, regs + REG_CTRL);
(void)readl(regs + REG_CTRL);         /* read back to flush the posted write before delaying */
```
Never use plain pointer dereference on `__iomem`, never `memcpy` to MMIO (use `memcpy_toio`/`memcpy_fromio`), and never assume MMIO behaves like RAM (reads can have side effects, writes may be ignored, reads can return different values each time).

### 2.8 Rust

```rust
// Ownership & lifetime validity are compile-time properties of safe Rust
fn use_buf() -> Result {
    let b = KBox::new([0u8; 256], GFP_KERNEL)?;   // alive until dropped; zero-initialized by construction
    let r: &[u8] = &b[..];                          // borrow checker: r cannot outlive b
    pr_info!("{}\n", r.len());
    Ok(())
}   // b freed here; any later use is a compile error

// MMIO: typed access object instead of raw pointers (names vary by kernel version)
fn reset(io: &kernel::io::IoMem<0x1000>) -> Result {
    io.try_write32(CMD_RESET, REG_CTRL)?;          // bounds-checked offset against the mapping size
    let _ = io.try_read32(REG_CTRL)?;              // read-back to flush the posted write
    Ok(())
}
// DMA: coherent allocations are an owned type whose Drop calls dma_free_coherent.
// Raw physical/bus addresses are not interchangeable types, which helps avoid mixing (a).
```
Rust solves (d) and (e) well in safe code (lifetimes, initialization, no UAF), part of (a) (distinct types), and bounds of (b) for typed regions. It cannot validate that a *hardware address* is correct, so MMIO/DMA setup still needs `unsafe` with justified `SAFETY` comments.

### 2.9 Checklist for question 2

- For every pointer: *what kind is it*, *who owns it*, *how long does it live*, *what guarantees it stays mapped*?
- Is any pointer crossing a boundary (user->kernel, CPU->device)? Use the matching API.
- Initialization and size: `kzalloc`, `sizeof(*p)`, overflow-checked arithmetic.
- Is it safe if the object is freed on another CPU right now? (-> question 3.)

---

## 3. Concurrency

> *Can another CPU access this data simultaneously?*

This question is about **identifying sharing**, before choosing a solution (question 4). Most concurrency bugs come from not noticing the data is shared at all.

### 3.1 The sharing taxonomy: classify every piece of data

```
                        Is this data reachable by more than one flow of execution?
                                          |
              +---------------------------+---------------------------+
              | NO                                                    | YES
              v                                                       v
   (A) EXCLUSIVELY OWNED                          Does anyone WRITE it after it's published?
        - locals on the stack                              |                     |
        - per-CPU data (this CPU only,                    NO                    YES
          with preemption disabled)                         v                     v
        - object not yet published                  (B) IMMUTABLE         How do readers/writers coordinate?
        No synchronization needed.                      after init          |
                                                    publish safely,         +-- exclusive lock       (C) LOCK-PROTECTED
                                                    then read freely         +-- read-mostly           (D) RCU / seqlock
                                                                             +-- single word counter   (E) ATOMIC
                                                                             +-- per-CPU copies        (F) PER-CPU + aggregate
                                                                             +-- single producer/consumer (G) LOCKLESS QUEUE (kfifo)
```
Each shared variable should have a **named protection rule** you can state in one sentence. Kernel convention is to document it in the struct:

```c
struct foo {
	spinlock_t lock;
	struct list_head items;   /* protected by lock */
	int count;                /* protected by lock */
	u32 flags;                /* atomic bit ops only */
	struct bar __rcu *cfg;    /* RCU: readers rcu_dereference(), writers hold lock */
	const char *name;         /* immutable after init */
};
```
If you cannot write that comment, you do not yet understand the concurrency design.

### 3.2 Where concurrent access comes from

```
 SMP parallelism            two CPUs run the same function at once
 Kernel preemption          task A is switched out mid-function; task B runs the same code
 Hardware interrupts        a handler runs between any two instructions of your code
 Softirq / tasklet / timer  same
 Sleeping                   you block (mutex, I/O, allocation); the world changes meanwhile
 Hardware agents            DMA engines & devices write to memory behind the CPU's back
 Compiler & CPU reordering  your own thread's operations appear in a different order to others
```

```
       one CPU, preemptible kernel                 two CPUs
       ---------------------------                 ---------------------------
       task A:  load x                              CPU0:  load x
       --- preempted ---                            CPU1:  load x
       task B:  load x ; store x+1                   CPU0:  store x+1
       task A:  store x+1                            CPU1:  store x+1
       (lost update, even with 1 CPU)               (lost update)
```

### 3.3 Four classic concurrency bug shapes

```
 1. DATA RACE (lost update, torn read)
      counter++  from two places                  -> atomic_t / lock

 2. CHECK-THEN-ACT (TOCTOU)
      if (!list_empty(&l))     <- another CPU empties it
          x = list_first_entry(&l, ...);          -> hold the lock across check AND act

 3. OBJECT LIFETIME RACE
      CPU0: use(obj)      CPU1: kfree(obj)         -> refcount / RCU / lock

 4. PUBLICATION RACE (incomplete initialization visible)
      obj = kmalloc(); global = obj; obj->x = 1;   -> init first, then publish with release
                                                      (rcu_assign_pointer / smp_store_release)
```

Shape 4 in a picture:

```
 WRONG:                                         RIGHT:
   p = kmalloc(sizeof(*p));                       p = kmalloc(sizeof(*p));
   gp = p;          <- publish                    p->a = 1; p->b = 2;     <- initialize FIRST
   p->a = 1;        <- reader may see a == 0      smp_store_release(&gp, p);   (or rcu_assign_pointer)
   p->b = 2;                                      reader: q = smp_load_acquire(&gp); use q->a
```

### 3.4 Subtle sharing: the things people forget

| Hidden sharing | Why it is shared |
|---|---|
| `static` local / file-scope variable in a driver | all instances/CPUs share it |
| Fields of the same cache line (**false sharing**) | not a *correctness* problem but a severe performance one |
| Reference-counted objects passed to callbacks | the callback can run on another CPU after you return |
| Work items / timers re-arming themselves | the same handler may overlap with `cancel` paths |
| Hash tables, lists, rings used by IRQ and process code | IRQ is a concurrent actor even on one CPU |
| Bitfields in the same word (`u8 a:1; u8 b:1;`) | writing `a` is a read-modify-write of the whole word: races with `b` |
| `jiffies`, `current->...`, global config | read concurrently with updates |
| Memory that devices write | DMA is concurrent with the CPU |
| Module init/exit vs running handlers | unregister before freeing; `synchronize_irq`, `cancel_work_sync` |

Bitfield example:

```c
struct s { unsigned a : 1; unsigned b : 1; };   /* a and b share ONE word */

/* CPU0: s->a = 1;     CPU1: s->b = 1;   -> each is load-modify-store of the whole word:
 * one update may be lost, even though they touch "different variables". Use separate
 * fields guarded by different locks, or set_bit()/clear_bit() on an unsigned long. */
```

### 3.5 Rust

Rust's `Send` and `Sync` traits encode the sharing taxonomy in the type system:

```
 Send : "ownership of this value may be moved to another thread"
 Sync : "a shared reference &T may be used from several threads at once"

 Rc-like non-atomic types are neither -> compile error if you try to share across threads
 Arc<Mutex<T>> is Send + Sync when T: Send
 plain `static mut` requires unsafe -> sharing is visibly dangerous
```
```rust
struct Shared {
    name: &'static CStr,                  // immutable: freely shared
    count: SpinLock<u32>,                 // shared + mutable: only reachable through the lock
    flags: core::sync::atomic::AtomicU32, // shared + mutable lock-free: atomic ops only
}

fn spawn(s: Arc<Shared>) { /* Arc<Shared> may move to other threads if Shared: Send + Sync */ }

// The compiler rejects: sharing &mut across threads; mutating through & without interior
// mutability; sending types that hold raw pointers unless you `unsafe impl Send`
// (and that unsafe impl comes with a SAFETY justification reviewers must check).
```
Rust turns **data races** into compile errors in safe code. It does **not** remove check-then-act logic errors across two separate lock acquisitions, lifetime protocols implemented in `unsafe` (RCU, intrusive lists), or deadlocks.

### 3.6 Checklist for question 3

1. For every non-local variable you read or write, list **all actors** that can touch it (CPUs, IRQ handlers, softirqs, workers, devices).
2. Assign each variable a **protection rule** (immutable, lock X, atomic, RCU, per-CPU) and write it down.
3. Check object lifetime separately from data access: who keeps this object alive while I use it?
4. Check publication order: initialize everything before making it reachable.
5. Assume the other actor runs **between any two instructions** of yours.

---

## 4. Synchronization

> *Do I need a spinlock, mutex, atomic operation, or memory barrier?*

Question 3 told you **what** is shared. Question 4 chooses **how** to make sharing correct. There are two separate problems to solve, and people often solve only one:

```
 PROBLEM 1: MUTUAL EXCLUSION / ATOMICITY       PROBLEM 2: ORDERING / VISIBILITY
 "Two actors must not interleave inside        "When actor A's writes become visible to
  this read-modify-write or this multi-         actor B, and in what order"
  field update"
        |                                              |
   locks, atomic RMW ops, per-CPU,               barriers, acquire/release, READ_ONCE/
   disabling preemption/IRQs                     WRITE_ONCE, and (implicitly) every lock
```
Locks solve **both** (lock acquire/release imply the required ordering). Bare atomics and lockless algorithms make you think about ordering explicitly.

### 4.1 Choosing a mechanism

```
 START: shared data identified (question 3).
   |
   +--> single integer/flag/refcount, simple update?
   |        YES -> atomic_t / atomic_long_t / refcount_t / set_bit()   [no ordering unless value-returning/_acquire/_release]
   |
   +--> per-CPU statistics?                    -> per-CPU variable (this_cpu_inc), aggregate on read
   |
   +--> read-mostly pointer / list, many readers, rare updates?
   |        -> RCU (readers lock-free; writers copy-update)     small scalar snapshot? -> seqlock
   |
   +--> need a multi-field invariant (several fields must change together)?
   |        |
   |        +-- shared with hardirq/softirq, or critical section must be short and non-sleeping
   |        |        -> spinlock (use _irqsave / _bh variants as needed)
   |        +-- process-context only, may sleep inside, longer
   |                 -> mutex  (rw_semaphore if many readers and sleepable)
   |
   +--> waiting for an event?                  -> completion / wait_event / waitqueue
   |
   +--> single producer + single consumer ring? -> kfifo / lockless ring + acquire/release
```

### 4.2 The primitives in detail

**Spinlock (`spinlock_t`)**

```
 CPU0: spin_lock(&l)  ---- critical section ---- spin_unlock(&l)
 CPU1:       spin_lock(&l)  .. spins (busy-waits) ..  enters after CPU0 unlocks

 Implementation (modern x86/arm64): qspinlock, 4 bytes.
   fast path:   one atomic cmpxchg 0 -> locked
   contention:  waiters form an MCS queue; each spins on ITS OWN cache line
                (avoids all CPUs hammering one cache line; gives FIFO fairness)
 spin_lock also: disables preemption (so the holder can't be scheduled out while others spin)

 Variants:
   spin_lock / spin_unlock                       data not touched from IRQ/BH
   spin_lock_irq / spin_unlock_irq               disables local IRQs (use when you KNOW they were enabled)
   spin_lock_irqsave(&l, flags) / ..._irqrestore  saves and restores previous IRQ state (safe default)
   spin_lock_bh / spin_unlock_bh                 disables softirqs on this CPU
 Rules: hold briefly; never sleep; never call something that may sleep; no recursive locking (deadlock).
 On PREEMPT_RT, spinlock_t becomes a sleeping lock; raw_spinlock_t stays a true spinning lock.
```

**Mutex (`struct mutex`)**

```
 fast path:  atomic cmpxchg on `owner` (0 -> current task)   : uncontended = a few ns
 mid path:   OPTIMISTIC SPINNING: if the owner is running on another CPU, spin briefly instead of sleeping
 slow path:  add to wait list, sleep; the unlocker wakes the first waiter
 Rules:   process context only; must be unlocked by the same task that locked it;
          not recursive; can't be held across return to user space; sleeping while holding is allowed
 API:     mutex_lock, mutex_unlock, mutex_trylock, mutex_lock_interruptible, mutex_lock_killable
```

**Other locks**

| Lock | Notes |
|---|---|
| `rwlock_t` | spinning R/W lock; writers can starve; rarely the best choice |
| `rw_semaphore` | sleeping R/W lock; used for e.g. `mmap_lock` |
| `seqlock_t` | writers take a lock; readers retry if the sequence changed. Readers must tolerate seeing inconsistent data until the retry check and cannot follow pointers that may be freed |
| `semaphore` | counting; rarely used in new code |
| `bit_spin_lock` | lock embedded in one bit of a word |
| `local_lock` | protects per-CPU data; on non-RT it just disables preemption/IRQs; on RT a real lock |

**Atomics** (`include/linux/atomic.h`)

```c
atomic_t n = ATOMIC_INIT(0);
atomic_inc(&n);                      /* RMW, no ordering guarantee beyond atomicity ("relaxed") */
if (atomic_dec_and_test(&n)) ...     /* value-returning RMW: FULL barrier on both sides */
atomic_read(&n); atomic_set(&n, 5);  /* plain reads/writes (marked once) */
atomic_fetch_add_acquire(1, &n);     /* explicit orderings: _acquire, _release, _relaxed */
atomic_cmpxchg(&n, old, new);        /* compare-and-swap */
refcount_t r; refcount_inc(&r); refcount_dec_and_test(&r);  /* saturating: overflow becomes WARN, not UAF */
set_bit(3, &flags); test_and_set_bit(3, &flags);            /* atomic bit ops on unsigned long */
```
Ordering rule of thumb: *non-value-returning* RMW ops (`atomic_inc`) are unordered; *value-returning* ones (`atomic_dec_and_test`, `atomic_cmpxchg`) are fully ordered; `_acquire`/`_release`/`_relaxed` suffixes make it explicit.

**RCU in one picture**

```
 readers:  rcu_read_lock(); p = rcu_dereference(gp); ... use p ...; rcu_read_unlock();
           (no locks, no atomics, no writes: scales perfectly; in non-preemptible RCU a reader may not sleep)

 writer:   new = copy(old); modify(new);
           rcu_assign_pointer(gp, new);      <- publish (release semantics)
           synchronize_rcu();   or   call_rcu()/kfree_rcu()   <- wait until pre-existing readers are done
           kfree(old);

  time -->
  reader A  |-----------------|            (started before the assign: may see OLD)
  reader B             |-------------|     (started before the assign: may see OLD)
  writer              ^assign ........ [grace period: A and B finish] ... free(old)
  reader C                    |------|     (started after the assign: sees NEW only)
```

### 4.3 Memory barriers and why they exist

CPUs and compilers reorder memory operations for performance. Reordering is invisible to a single thread but **visible to other CPUs**.

```
 Why reordering happens (hardware):
   +------+     +--------------+     +-------+
   | core | --> | STORE BUFFER | --> | cache | --> memory
   +------+     +--------------+     +-------+
       loads may bypass earlier stores sitting in the store buffer (x86 too!)
       weaker architectures (ARM, POWER, RISC-V) also reorder load/load, load/store, store/store
```

**Two litmus tests every kernel programmer should know.**

*Message passing (MP):* writer publishes data then a flag; reader sees the flag then reads the data.

```
 CPU0                         CPU1
 data = 1;                    r1 = flag;
 flag = 1;                    r2 = data;

 Question: can r1 == 1 and r2 == 0 ?
   x86:   NO  (stores stay in order; loads stay in order)   -> works "by accident"
   ARM64: YES (store/store or load/load reordering)          -> BUG on ARM
 Fix:    CPU0: smp_store_release(&flag, 1);      CPU1: r1 = smp_load_acquire(&flag);
         (or smp_wmb() between the stores and smp_rmb() between the loads)
```

*Store buffering (SB):* each CPU writes its variable, then reads the other's.

```
 CPU0                         CPU1
 x = 1;                       y = 1;
 r1 = y;                      r2 = x;

 Question: can r1 == 0 and r2 == 0 ?
   x86: YES (store->load reordering via the store buffer)   ARM64: YES
 Fix: smp_mb() between the store and the load on BOTH CPUs.
      (This is the pattern behind Dekker/Peterson locks and "sleep/wakeup" races.)
```

**Barrier toolbox**

| Primitive | Effect |
|---|---|
| `barrier()` | compiler-only barrier (no CPU fence) |
| `READ_ONCE(x)` / `WRITE_ONCE(x, v)` | single, untorn, non-fused, non-repeated access; **not** a CPU barrier |
| `smp_mb()` | full barrier (all loads/stores before vs after) |
| `smp_rmb()` / `smp_wmb()` | read-read / write-write barrier |
| `smp_load_acquire(p)` / `smp_store_release(p, v)` | one-way barriers: nothing after an acquire moves before it; nothing before a release moves after it |
| `smp_mb__before_atomic()` / `__after_atomic()` | upgrade unordered atomics |
| `mb()`, `rmb()`, `wmb()` | mandatory barriers, also for device (MMIO/DMA) ordering even on UP |
| `dma_wmb()` / `dma_rmb()` | ordering of normal memory writes seen by a DMA device |
| `smp_mb()` implied by | lock acquire/release (acquire/release semantics), value-returning atomics |
| `READ_ONCE` + address dependency | a pointer load followed by dereferencing it is ordered (the basis of `rcu_dereference`) |

Acquire/release picture:

```
          earlier ops                     earlier ops
              |                               |
   -------- ACQUIRE ---------     ... RELEASE store ---------
      later ops cannot move UP        earlier ops cannot move DOWN past it
              |                               |
          later ops                       later ops (may move up above a release; fine)
```

**The kernel's memory model (LKMM) is the contract** (`tools/memory-model/`, `Documentation/memory-barriers.txt`). Write to LKMM, not to x86's stronger behavior. Code that "works on my x86 box" with missing barriers is the classic ARM bug.

### 4.4 Deadlock, lock ordering, and friends

```
 ABBA:          T1: lock A -> lock B          T2: lock B -> lock A
 Recursive:     lock A -> (call that locks A again)
 IRQ-unsafe:    process takes L with IRQs on; IRQ handler takes L -> self-deadlock on that CPU
 Sleep-under-spinlock:  holder sleeps; others spin forever or scheduler recursion
 Priority inversion:    low-priority task holds lock, high-priority waits, medium preempts low
                        (mutexes on RT use priority inheritance)
 Lock held across blocking op forever: e.g. waiting for user space while holding a lock
```
Practices:

1. Define and document a **lock hierarchy**; always acquire in order.
2. Keep critical sections short; do allocation, copying and I/O **outside** them (prepare, then lock, then publish).
3. Take the locks the lowest layers need *last*.
4. Use `lockdep_assert_held()` as living documentation.
5. Unlock on all paths: use `guard()` / `scoped_guard()` from `cleanup.h`, or goto-based unwinding.
6. Test with `CONFIG_PROVE_LOCKING`, `CONFIG_DEBUG_ATOMIC_SLEEP`, `CONFIG_KCSAN`, and stress (`rcutorture`, `locktorture`).

### 4.5 Code: before and after

```c
/* BROKEN: three different mistakes */
static int ready;               /* shared flag    */
static struct cfg *g_cfg;       /* shared pointer */
static int hits;                /* shared counter */

void producer(void)
{
	g_cfg = kmalloc(sizeof(*g_cfg), GFP_KERNEL);
	g_cfg->x = 1;               /* mistake 1: published before initialized */
	ready = 1;                  /* mistake 2: plain store/load, no ordering */
}
void consumer(void)
{
	while (!ready)              /* mistake 2b: compiler may hoist the load -> infinite loop */
		;
	use(g_cfg->x);
	hits++;                     /* mistake 3: non-atomic RMW */
}

/* FIXED */
static struct cfg *g_cfg;
static atomic_t hits = ATOMIC_INIT(0);

void producer(void)
{
	struct cfg *c = kmalloc(sizeof(*c), GFP_KERNEL);
	if (!c) return;
	c->x = 1;                           /* initialize first */
	smp_store_release(&g_cfg, c);       /* publish: release */
}
void consumer(void)
{
	struct cfg *c;
	while (!(c = smp_load_acquire(&g_cfg)))   /* acquire: sees c->x == 1 */
		cpu_relax();
	use(c->x);
	atomic_inc(&hits);
}
```

A reference-counted object with the classic "dec-and-free" pattern:

```c
struct obj { refcount_t ref; /* ... */ };

static void obj_get(struct obj *o) { refcount_inc(&o->ref); }
static void obj_put(struct obj *o)
{
	if (refcount_dec_and_test(&o->ref))   /* fully ordered: all prior uses happen-before free */
		kfree(o);
}
```

### 4.6 Rust

```rust
use core::sync::atomic::{AtomicU32, Ordering};
use kernel::sync::{Arc, SpinLock, Mutex};

// Atomics: orderings are explicit parameters (same vocabulary as C11, similar to LKMM acquire/release)
static HITS: AtomicU32 = AtomicU32::new(0);
HITS.fetch_add(1, Ordering::Relaxed);                // like atomic_inc

// Release/acquire message passing
static READY: AtomicU32 = AtomicU32::new(0);
// producer:
//   write data...
READY.store(1, Ordering::Release);                    // like smp_store_release
// consumer:
//   while READY.load(Ordering::Acquire) == 0 { core::hint::spin_loop(); }   // like smp_load_acquire + cpu_relax
//   read data...

// Locks protect data by construction
struct State { a: u32, b: u32 }
let st: Arc<SpinLock<State>> = Arc::pin_init(new_spinlock!(State { a: 0, b: 0 }), GFP_KERNEL)?;
{
    let mut g = st.lock();      // guard
    g.a += 1;
    g.b += 1;                   // invariant a == b kept inside one critical section
}                               // unlock on drop; early `return`/`?` can't leak the lock
```
Notes: Rust's atomic memory model (C11-like) differs slightly from LKMM; the kernel crate has been moving toward kernel-specific atomic types so semantics match C kernel code. RCU and seqlock abstractions exist or are being added, with the unsafe core hidden behind guard types (`rcu::Guard`).

### 4.7 Checklist for question 4

- For each shared object: **which mechanism** and **where is it documented**?
- Does the protected region contain anything that sleeps? Does the lock type match the contexts that take it (IRQ-safe)?
- Is the lock order consistent with the existing hierarchy?
- If lockless: write the litmus test for it and check against LKMM (`herd7`), at minimum reason about acquire/release pairs.
- Do **both** sides of every barrier exist (a `smp_wmb()` with no matching `smp_rmb()` is almost always a bug)?

---

## 5. Stack

> *How much stack space does this function consume?*

The first guide covered VLAs and recursion. Here is the full accounting mindset.

### 5.1 The budget

```
 Task kernel stack, x86_64: 16 KiB = 16384 bytes   (arm64: 16 KiB; 32-bit x86: 8 KiB)

   16384  total
  -  ~170   struct pt_regs saved at syscall/exception entry (21 x 8 bytes = 168)
  -  ~few hundred   entry code, syscall dispatch
  -  ~1-4 KiB       typical subsystem layers: VFS -> FS -> block -> driver
  ---------------------------------------------------------------------------
  =  roughly 8-12 KiB for *your* subtree under normal conditions; far less in stacked
     configurations (dm-crypt on md on loop on ext4 over NFS, with tracing/KASAN on)
```
Interrupts do not eat your task stack on x86_64/arm64 (separate IRQ stacks), but **all nested function calls in your call chain do**.

### 5.2 What one stack frame contains

```
   high addr
   +----------------------------+
   | caller's frame ...         |
   +----------------------------+
   | argument spill (stack args)|  args beyond the register-passed ones (6 integer regs on x86_64 SysV)
   | return address        (8B) |  pushed by `call`
   | saved RBP             (8B) |  if frame pointer used (CONFIG_FRAME_POINTER / ORC unwinder avoids it)
   | callee-saved regs     (n*8)|  RBX, R12-R15 if used
   | stack protector canary(8B) |  with -fstack-protector-strong when arrays/address-taken locals exist
   | LOCAL VARIABLES            |  arrays, structs: usually the biggest part
   | compiler temporaries/spills|  grows with inlining and optimization level
   | outgoing arg area          |
   +----------------------------+ <- RSP (16-byte aligned at call sites)
   low addr
```
Things that **inflate** frames: big local arrays and structs, large structs passed/returned **by value**, aggressive inlining of many callees (each adds locals), KASAN/UBSAN instrumentation (redzones, extra temps), `-O0`, `alloca`/VLAs (banned), many simultaneously live locals.

### 5.3 Worked accounting example

```c
int handler(struct req *r)                  /* frame A */
{
	char name[256];                        /* 256 */
	struct big ctx;                        /* sizeof(struct big) = 512 */
	int ret;
	...
	ret = helper(&ctx);                    /* frame B below */
}

int helper(struct big *c)                  /* frame B */
{
	u8 tmp[1024];                          /* 1024 */
	return deeper(tmp);                    /* frame C ... */
}
```
```
 total depth at deepest point = sum of frames along the CALL PATH (not all functions):
   entry(170+) + vfs layers (~1000) + handler (~800) + helper (~1100) + deeper (...) ...
 Tools compute it, you don't have to guess.
```

### 5.4 Measuring

| When | Tool |
|---|---|
| Build | `-Wframe-larger-than=2048` (kernel default `CONFIG_FRAME_WARN`), `make checkstack`, `gcc -fstack-usage` (`.su` files), `objdump -d` look at `sub $0x...,%rsp` |
| Build (call graph) | `objtool --stackval` style checks, `scripts/stackusage`/`stackdelta` helpers, static call-graph tools (e.g. `cflow`, `egypt`) |
| Run | `CONFIG_DEBUG_STACK_USAGE` (high-water mark reported on exit/oops), stack tracer: `echo 1 > /proc/sys/kernel/stack_tracer_enabled; cat /sys/kernel/tracing/stack_trace` |
| Fault | stack canary corruption (`stack-protector: Kernel stack is corrupted in: ...`), guard page hit -> double fault / "kernel stack overflow" oops |

### 5.5 Reducing stack use

```c
/* 1. Move big objects to the heap */
struct big *ctx = kzalloc(sizeof(*ctx), GFP_KERNEL);
if (!ctx) return -ENOMEM;
...
kfree(ctx);

/* 2. Pass pointers, never large structs by value */
int f(const struct big *in, struct big *out);       /* not: struct big f(struct big in) */

/* 3. Stop inlining from stacking frames when a function has a large frame */
static noinline_for_stack int parse_chunk(struct state *s);   /* annotation for exactly this purpose */

/* 4. Reuse: unions for mutually exclusive temporaries */
union { struct a a; struct b b; } scratch;

/* 5. Preallocate per-device/per-request scratch in the object you already have */
struct req { ...; u8 scratch[256]; };

/* 6. Scope variables tightly so the compiler can overlap lifetimes (it usually does at -O2) */
```

### 5.6 Rust

- Stack frames are of the same nature: large arrays/structs on the stack in Rust count against the same 16 KiB.
- Rust *moves* values by copying bytes; moving a large struct (`let b = big;`, returning it) can create temporary copies. Prefer in-place construction through `pin-init` (`try_pin_init!`) and heap allocation (`KBox`), which is why the kernel's init API is built around constructing objects **in place**.
- `KBox::new(Big { ... }, GFP_KERNEL)` may still build the value on the stack first (before moving it into the heap) unless the optimizer elides it; for big types use `KBox::new_uninit` / `pin_init` so construction happens at the destination.
- The kernel's Rust build disables stack probes (no growable stack) and applies frame-size lints similar to C.

```rust
// avoid: let table = [0u32; 4096];            // 16 KiB: the whole stack!
let table: KVec<u32> = KVec::from_elem(0u32, 4096, GFP_KERNEL)?;   // heap
```

### 5.7 Checklist for question 5

- Largest local object in each function? Any structs by value? Any recursion/unbounded nesting?
- Does my call chain add to an already deep path (filesystem, block, network-stacking)? Treat anything above ~200-300 bytes locals with suspicion in those paths.
- Is my function reachable from stacked layers where the budget is already tight?
- Check `make checkstack` in CI for your module.

---

## 6. CPU

> *Am I using CPU instructions and registers correctly?*

This question covers the **processor as a stateful machine**: privilege levels, registers, flags, instruction semantics, and per-CPU state. Most of it is hidden behind APIs, but you must know it to use them correctly and to read oops reports.

### 6.1 Privilege, mode, and what state exists (x86_64 view)

```
 +--------------------------------------------------------------------------+
 |  RING 3 (user)   RING 0 (kernel)                                          |
 |   CS.CPL = 3      CS.CPL = 0     privileged instructions allowed only here|
 +--------------------------------------------------------------------------+
 General registers:  RAX RBX RCX RDX RSI RDI RBP RSP R8-R15   RIP   RFLAGS
 Segment/base:       FS (user TLS), GS (kernel: per-CPU base after swapgs)
 Control registers:  CR0 (WP, PG...)   CR2 (faulting address)   CR3 (page table root + PCID)
                     CR4 (SMEP, SMAP, PCIDE, OSXSAVE...)
 MSRs:               model-specific registers via rdmsr/wrmsr (LSTAR = syscall entry,
                     EFER, STAR, FS_BASE/GS_BASE, SPEC_CTRL ...)
 Descriptor tables:  IDT (interrupt/exception vectors), GDT, TSS (IST stacks), LDT
 FPU/SIMD state:     x87, XMM/YMM/ZMM, MXCSR, XCR0 (see guide 1, section 3)
 RFLAGS.IF:          interrupt-enable flag; cli/sti
 RFLAGS.AC:          allow-user-access override (SMAP): stac/clac
```

Per-CPU state through `GS`:

```
   after swapgs in kernel mode:  GS base -> this CPU's struct (per-CPU area)
   this_cpu_read(var)  ==  mov %gs:var_offset, reg        (single instruction; atomic w.r.t. IRQs on this CPU)
   `current` (current task) is stored per-CPU: this_cpu_read(current_task)
```
That is why per-CPU data is fast: no lock, no atomic, just an offset from GS, **provided preemption is disabled** (otherwise you might migrate to another CPU between reading the pointer and using it).

### 6.2 Instructions you must not use, and those with side effects

| Class | Examples | Kernel guidance |
|---|---|---|
| Privileged | `cli`, `sti`, `hlt`, `lgdt`, `lidt`, `mov cr*`, `rdmsr/wrmsr`, `invlpg`, `in/out` | only through arch APIs (`local_irq_disable()`, `native_write_cr3`, `rdmsrl`, `outb`...) |
| FP/SIMD | SSE/AVX/x87/MMX | forbidden except in `kernel_fpu_begin/end` sections |
| User-memory access | plain `mov` from a user address | only via `copy_*_user` (uses `stac`/`clac` + exception table) |
| Serializing / fences | `mfence`, `lfence`, `sfence`, `cpuid`, `lock`-prefixed ops | via barrier APIs; `lfence` also used in speculation mitigations |
| Spin hints | `pause` | `cpu_relax()` in busy-wait loops |
| Atomic RMW | `lock xadd`, `cmpxchg` | via `atomic_*`, `cmpxchg()` |
| Timestamp | `rdtsc` | `ktime_get()` / `sched_clock()`; raw TSC is not synchronized, scaled, or monotonic everywhere |
| Cache/TLB control | `clflush`, `wbinvd`, `invlpg`, `invpcid` | `flush_tlb_*`, `clflush_cache_range()`, rarely |

### 6.3 Interrupt state is CPU state

```
 local_irq_disable();   local_irq_enable();            /* unconditional: only if you KNOW the prior state */
 local_irq_save(flags); local_irq_restore(flags);      /* save/restore: nestable, correct default */
 irqs_disabled();                                       /* query */
 preempt_disable(); preempt_enable();                  /* this CPU stays yours; interrupts still happen */
 migrate_disable();                                     /* may be preempted but will not change CPU */
```
`local_irq_save` protects only against **this CPU's** interrupts and the code running on it. It does *not* exclude other CPUs. A common bug is using `local_irq_disable()` as a lock on SMP.

```
 What each protects against:
                           this CPU IRQ    this CPU preemption    OTHER CPUs
   local_irq_save             YES               YES (no IRQ => no tick/resched)   NO
   preempt_disable            no                YES                                NO
   spin_lock                  no (unless _irq)  YES                                YES
   spin_lock_irqsave          YES               YES                                YES
```

### 6.4 Calling conventions and registers across boundaries

```
 x86_64 System V (kernel uses it for C):
    args:      RDI, RSI, RDX, RCX, R8, R9   (then stack)       return: RAX (RDX:RAX for 128-bit)
    callee-saved: RBX, RBP, R12-R15          caller-saved: RAX, RCX, RDX, RSI, RDI, R8-R11
 syscall instruction ABI (user -> kernel):
    number: RAX     args: RDI, RSI, RDX, R10, R8, R9      (R10 replaces RCX, which `syscall` clobbers)
    RCX = user RIP, R11 = user RFLAGS (clobbered by the instruction)
 Inline asm must declare what it clobbers; hand-written .S code must preserve callee-saved regs
 and follow stack alignment and unwinder annotations (objtool/ORC).
```
Where registers matter to you as a C programmer:

- Reading an oops: `RIP` points to the faulting instruction (`faddr2line`, `scripts/decodecode`), `CR2` the faulting address, `RSP` the stack, `RAX..R15` values at fault. Learning to read this is part of the CPU question.
- Hand-written asm and `asm volatile` constraints (guide 1, section 12).
- Hot paths: knowing the compiler keeps hot values in registers explains why `READ_ONCE` is needed for shared values (question 7).

### 6.5 Speculation, SMEP/SMAP, and hardening hooks

```
 SMEP: kernel cannot EXECUTE user pages            (CR4.SMEP)
 SMAP: kernel cannot ACCESS user pages by accident (CR4.SMAP); stac/clac open a window
 NX:   data pages not executable
 CET/IBT/shadow stack, retpolines, IBRS/STIBP/IBPB, KPTI (page-table isolation): mitigations
 for control-flow hijack and Spectre/Meltdown classes of bugs.

 Programmer-visible consequences:
   - indirect calls may be rewritten as retpolines (slower): avoid needless function pointers in hot paths
   - array_index_nospec() for untrusted indices
   - user-copy only through helper APIs
   - `noinstr` for code that runs before/after the kernel is in a state where tracing/instrumentation is safe
```

### 6.6 TLB and cache are CPU state too

```
 Change a PTE?    Then every CPU that may cache the old translation must flush it:
   flush_tlb_range(), flush_tlb_kernel_range()  -> may send IPIs ("TLB shootdown") to other CPUs
 Executing newly written code?   flush_icache_range()  (no-op on x86, essential on ARM/RISC-V)
 Non-coherent DMA?      dma_sync_*  (cache clean/invalidate; section 2.6)
```

### 6.7 Example: correct vs. incorrect CPU-state handling

```c
/* WRONG: reads per-CPU data, then may be preempted and migrate; `p` belongs to another CPU */
struct stats *p = this_cpu_ptr(&my_stats);
do_something_that_may_preempt();
p->count++;                                   /* races with that CPU's own updates */

/* RIGHT */
preempt_disable();
p = this_cpu_ptr(&my_stats);
p->count++;
preempt_enable();
/* or simply */
this_cpu_inc(my_stats.count);                  /* single-instruction, preempt-safe on x86 */

/* WRONG: "lock" with local_irq_save on SMP */
local_irq_save(flags);  shared_list_add(...);  local_irq_restore(flags);   /* other CPUs not excluded */

/* RIGHT */
spin_lock_irqsave(&lock, flags);  shared_list_add(...);  spin_unlock_irqrestore(&lock, flags);
```

### 6.8 Rust

```rust
use core::arch::asm;

/// Read CR2 (page-fault address). Privileged: only valid in kernel mode on x86_64.
#[inline]
unsafe fn read_cr2() -> usize {
    let v: usize;
    // SAFETY: caller guarantees ring 0 on x86_64; the instruction has no memory side effects.
    unsafe { asm!("mov {}, cr2", out(reg) v, options(nomem, nostack, preserves_flags)); }
    v
}
```
- You normally never touch CPU state directly in Rust-for-Linux code; you call safe abstractions for interrupts, per-CPU, atomics and barriers. Where an abstraction is missing, the missing piece is a C helper exposed through `bindings`.
- Per-CPU and preemption control are being wrapped so that a per-CPU reference **cannot outlive** a preemption-disabled section, giving compile-time protection for the exact bug in 6.7. Verify the abstractions available in your kernel version.

### 6.9 Checklist for question 6

- Am I in a privilege level/context where this instruction is legal?
- Does my asm declare **all** clobbers (`memory`, `cc`, registers) and preserve callee-saved state?
- Per-CPU access: is preemption disabled for the whole use?
- Did I confuse "this CPU is protected" with "all CPUs are excluded"?
- Did I change a mapping or code without the matching TLB/icache flush?

---

## 7. Compiler

> *Could compiler optimizations change assumptions about my code?*

### 7.1 The mental model: you are not writing instructions, you are writing a *specification*

C describes behavior of an **abstract machine** with a single thread. The compiler may produce *any* machine code that matches that abstract behavior. Anything the abstract machine does not define (data races, undefined behavior) gives the compiler license to do anything.

```
        YOUR C CODE                    COMPILER (-O2)                   MACHINE CODE
   +---------------------+    +-------------------------------+    +----------------------+
   | reads, writes, calls| -> | assumes: single thread, no UB, | -> | reordered, merged,   |
   | in a given order    |    | memory only changes when I do  |    | hoisted, deleted,    |
   +---------------------+    | it, my objects don't alias     |    | duplicated, split    |
                              +-------------------------------+    +----------------------+
   The kernel's job: tell the compiler about everything it cannot see:
   other CPUs, interrupts, devices, hardware, and intentional UB-adjacent tricks.
```

### 7.2 The optimizations that bite (with before and after)

**(a) Load hoisting / elimination**

```c
int stop;                           /* set by another CPU or IRQ handler */

void wait(void)
{
	while (!stop)                   /* compiler: "stop is not modified in this loop, so..." */
		;
}
/* Compiled as if:   if (!stop) for (;;) ;      -> infinite loop even after stop becomes 1 */

/* Fix */
while (!READ_ONCE(stop))
	cpu_relax();
```
`READ_ONCE` forces a real memory read each iteration (it is a `volatile` access underneath, with kernel-specific handling).

**(b) Repeated loads ("invented loads") and re-fetch**

```c
if (p->len > 0 && p->len < MAX)     /* compiler may load p->len twice... */
	memcpy(buf, src, p->len);       /* ...and a third time here: value can change between! */

/* Fix: snapshot once */
u32 len = READ_ONCE(p->len);
if (len > 0 && len < MAX)
	memcpy(buf, src, len);
```
This is a TOCTOU bug *created by the compiler* from correct-looking code.

**(c) Store tearing, fusing, invented stores**

```c
p->flag = 1;                 /* compiler may use two 16-bit stores, or write 0 first then 1 ("invented store") */
WRITE_ONCE(p->flag, 1);      /* single, whole store */
```

**(d) Dead-store elimination (security-relevant)**

```c
char key[32];
use_key(key);
memset(key, 0, sizeof(key));      /* compiler: key is never read again -> DELETE the memset */
/* Fix: */ memzero_explicit(key, sizeof(key));      /* guaranteed not optimized away */
```

**(e) Reordering of independent memory operations**

```c
data = 1;
flag = 1;              /* compiler may emit flag store first (independent addresses) */
/* barrier() prevents *compiler* reordering; smp_wmb()/smp_store_release() also prevent CPU reordering */
```

**(f) Undefined behavior enabling "impossible" deletions**

```c
int v = p->x;                  /* deref implies p != NULL ... */
if (!p) return -EINVAL;        /* ...so the compiler may delete this check as dead code */
```
The kernel builds with `-fno-delete-null-pointer-checks` to weaken this specific transformation, but the lesson stands: **UB means the compiler's reasoning is no longer constrained by what you intended.**

Common UB sources and how the kernel handles them:

| UB | Compiler consequence | Kernel stance |
|---|---|---|
| Signed integer overflow | optimizer assumes it never happens (`x + 1 > x` always true) | `-fwrapv`/`-fno-strict-overflow` for wrapping; still a bug; use `check_*_overflow()` |
| Strict aliasing violation (access `float` through `int*`) | reordering/elimination across "different types" | `-fno-strict-aliasing`; still prefer `memcpy`, unions, `get_unaligned` |
| NULL / out-of-bounds pointer use | check removal, wild code motion | `-fno-delete-null-pointer-checks`; KASAN/UBSAN to find |
| Shift by >= width / negative | arbitrary result | UBSAN; use `BIT()`, masks |
| Use of uninitialized variable | arbitrary value, branches pruned | `-Wmaybe-uninitialized`, KMSAN, `-ftrivial-auto-var-init` |
| Data race on non-atomic | torn/hoisted/duplicated accesses | `READ_ONCE/WRITE_ONCE`, locks, `data_race()` annotation for intentional benign races |
| Unsequenced modifications | unspecified | avoid |
| Dereferencing `restrict`/`noalias` violations | wrong code motion | avoid `restrict` unless proven |

### 7.3 Inlining, macros, and expression evaluation

```c
#define MAX(a, b) ((a) > (b) ? (a) : (b))
int m = MAX(i++, j);                 /* i++ evaluated twice! use the kernel's max() (typeof, single evaluation) */

#define min(x, y) __careful_cmp(x, y, <)      /* kernel version: type-checked, single evaluation */
```
- `static inline` vs `__always_inline` vs `noinline`: inline decisions change stack usage (section 5), tracing, and whether `"i"` (immediate) asm constraints compile. Use `__always_inline` when correctness (not speed) depends on inlining.
- The compiler may **inline or clone** functions, change argument passing (IPA-SRA), or split cold paths; stack traces/ftrace names can differ from source.
- Statement expressions and `typeof` give macros safe temporaries.

### 7.4 What each marker really guarantees

```
 volatile (the keyword)      Compiler must perform each access as written; says nothing about CPU
                             ordering or atomicity. Not for shared data in kernel style
                             (use READ_ONCE/WRITE_ONCE); used on `asm volatile` and MMIO accessors.
 READ_ONCE / WRITE_ONCE      single, non-torn (for word-size types), non-duplicated access;
                             no CPU barrier. Also documents "this is intentionally racy-but-safe".
 barrier()                   compiler barrier: forget cached memory values, no reordering across it.
 smp_mb()/acquire/release    compiler AND CPU ordering.
 asm volatile("" ::: "memory") is how barrier() is written.
 data_race(expr)             tells KCSAN "yes, this plain access races, and it is OK".
 __always_inline / noinline  control inlining.
 __attribute__((cold/hot/noreturn/pure/const))  optimization hints: wrong ones are miscompilations.
 likely()/unlikely()         branch layout hints only; never correctness.
 unreachable()               compiler may assume control never gets here (UB if it does).
 static_assert/BUILD_BUG_ON  make the compiler verify assumptions at build time (use them!).
```

### 7.5 Compiler differences and flags

- GCC and Clang both build the kernel; behavior differs in warnings, inlining and some UB exploitation. Test with both (`make LLVM=1`).
- Optimization level: kernel needs `-O2` (or `-Os`) because it relies on inlining and dead-code elimination (e.g., `BUILD_BUG_ON`, `IS_ENABLED()` branches vanish). `-O0` kernels do not build.
- Sanitizers change codegen: KASAN, UBSAN, KCSAN, KMSAN instrument loads/stores. Bugs may appear/disappear with them: that is a signal of UB.
- Plugin/hardening flags: stack protector, `-ftrivial-auto-var-init`, `-fzero-call-used-regs`, CFI (`-fsanitize=kcfi`), randstruct.

### 7.6 Rust and the compiler

Rust compiles through LLVM, with its own set of promises:

```
 &T   : assumed immutable (noalias readonly) for its lifetime (unless interior mutability: UnsafeCell)
 &mut T: assumed to be the ONLY access path (noalias): LLVM may reorder/cache freely
 -> Violating these in `unsafe` is UB, and LLVM exploits it just as aggressively as C compilers exploit C's UB.

 Data races on non-atomic memory are UB in Rust too.
 volatile access: core::ptr::read_volatile / write_volatile (for MMIO, via kernel io abstractions)
 atomics:  core::sync::atomic with Ordering  (kernel moving to LKMM-aligned atomics)
 compiler fences: core::sync::atomic::compiler_fence(Ordering::SeqCst)
 UnsafeCell<T>: the only legal way to get interior mutability; kernel's `Opaque<T>` wraps data
                that C code may mutate behind Rust's back (so Rust must not assume immutability)
```
```rust
use core::sync::atomic::{AtomicBool, Ordering};

static STOP: AtomicBool = AtomicBool::new(false);
// Rust: a plain `static mut STOP: bool` read in a loop could be hoisted exactly like C (and is UB to race on).
while !STOP.load(Ordering::Acquire) { core::hint::spin_loop(); }
```
Rust removes most C UB sources in safe code (no uninitialized reads, no signed-overflow UB since overflow is defined as panic or wrap, no OOB UB, no data races). The residual UB lives inside `unsafe`, so "does the compiler assume something my unsafe code violates?" is the review question, and every `SAFETY:` comment is an answer to it.

### 7.7 Checklist for question 7

1. For every value that can change "behind the compiler's back" (other CPU, IRQ, device, DMA): is the access marked (`READ_ONCE`, atomic, lock-protected, `volatile` MMIO accessor)?
2. Do I read a shared value **once** into a local before checking and using it?
3. Is any code I rely on for security (zeroing, checks) deletable by dead-code analysis?
4. Any UB lurking? Run with UBSAN/KASAN/KCSAN and build with both compilers and `W=1`.
5. Macros: single evaluation? Type-checked?
6. Do I depend on inlining or on specific code layout? Then force it (`__always_inline`) and assert it.

---

## 8. Hardware and architectures

> *Does this code behave correctly on different architectures?*

Linux supports x86, arm/arm64, riscv, powerpc, s390, mips, loongarch, arc, sparc, m68k, and more. Generic kernel code must be correct on **all** of them. "It works on my x86 laptop" proves very little.

### 8.1 What differs between architectures

```
 +--------------------+----------------------+----------------------+----------------------+
 | Property           | x86_64               | arm64                | riscv64              |
 +--------------------+----------------------+----------------------+----------------------+
 | Endianness         | little               | usually little       | little               |
 |                    | (s390, some ppc/mips: BIG endian)                                    |
 | Word size          | 64 (x86-32: 32)      | 64 (arm32: 32)       | 64 (rv32: 32)        |
 | Page size          | 4 KiB (+2M,1G)       | 4/16/64 KiB          | 4 KiB (+ larger)     |
 | Memory ordering    | TSO (strong):        | WEAK: loads/stores   | RVWMO (weak), fences |
 |                    | only store->load     | reorder freely       | needed               |
 |                    | reordering visible   |                      |                      |
 | Alignment faults   | unaligned access OK  | OK for normal memory | may trap or be slow  |
 |                    | (slow); strict on    | mostly; traps on     | (platform-defined)   |
 |                    | some SIMD            | device memory        |                      |
 | Atomics            | lock-prefixed RMW    | LL/SC or LSE atomics | LR/SC or AMO         |
 | DMA coherency      | coherent             | often NOT coherent   | platform-dependent   |
 | I/O model          | MMIO + port I/O      | MMIO only            | MMIO only            |
 | Cache line         | 64 B                 | 64/128 B (varies)    | 64 B (varies)        |
 | Syscall instruction| syscall              | svc                  | ecall                |
 | char signedness    | signed in ABI        | unsigned in ABI      | unsigned in ABI      |
 +--------------------+----------------------+----------------------+----------------------+
 Kernel builds force -funsigned-char, so `char` is the same everywhere in kernel code.
```

### 8.2 Hardware reality that your C code must respect

**(a) Endianness**

```
 value 0x11223344 in memory:
   little-endian:  addr+0: 44  +1: 33  +2: 22  +3: 11
   big-endian:     addr+0: 11  +1: 22  +2: 33  +3: 44
```
```c
struct nic_desc { __le32 addr; __le16 len; __le16 flags; };    /* hardware is little-endian */

u32 a = le32_to_cpu(d->addr);          /* no-op on LE CPUs, byte swap on BE CPUs */
d->flags = cpu_to_le16(F_VALID);
/* Network headers: __be16 / __be32, ntohs(), htonl(), be32_to_cpu() */
/* sparse (make C=1) flags mixing __le32 and u32 without conversion. */
```

**(b) Page size: never write `4096`**

```c
len = ALIGN(len, PAGE_SIZE);        /* PAGE_SIZE, PAGE_SHIFT, PAGE_MASK */
order = get_order(size);
/* On arm64 with 64 KiB pages a "page" is 16x bigger: per-page stack arrays, buffers sized
 * PAGE_SIZE on the stack, or ABI structures assuming 4096 break. */
```

**(c) Word size and type sizes** (guide 1, section 9): `long` is 32 or 64 bits; pointers and `unsigned long` match; 64-bit division on 32-bit needs `div_u64()`.

**(d) Alignment**

```c
u8 *p = buf + 1;
u32 v = *(u32 *)p;                 /* may trap or be slow on non-x86 */
u32 v2 = get_unaligned_le32(p);    /* correct everywhere */
```

**(e) Memory ordering** (section 4.3). x86 hides many ordering bugs. Test on arm64 (QEMU is fine for functional errors; real weakly-ordered hardware, or `herd7`/LKMM litmus tests, for ordering).

**(f) MMIO ordering and posting**

```c
writel(a, regs + REG_ADDR);         /* writel includes the barrier needed so that earlier normal-memory
                                      writes (e.g., descriptors) are visible to the device first */
writel(GO, regs + REG_CTRL);

writel_relaxed(a, regs + REG_ADDR); /* no ordering vs memory: use in tight sequences, then wmb()/a final writel */
u32 s = readl(regs + REG_STATUS);   /* ordered w.r.t. later accesses (waits for data before later reads) */
```
Descriptor-ring pattern (all three of CPU order, device order, and DMA coherence matter):

```
  CPU:   fill descriptor in coherent DMA memory
         dma_wmb();                     <- descriptor contents visible before the ownership bit
         desc->flags = cpu_to_le16(OWN_BY_HW);   (WRITE_ONCE)
         wmb()/writel(...)  doorbell    <- device may start reading
  DEV:   reads OWN bit, then descriptor, DMA-writes completion
  CPU:   on completion: read status, dma_rmb(), then read the data fields
```

**(g) Atomicity of accesses**: aligned word-size accesses are atomic on all supported archs; 64-bit accesses on 32-bit CPUs are not (use `atomic64_t`, seqcounts). Bitfields and packed structs lose atomicity and alignment guarantees.

**(h) Hardware that lies or misbehaves**: errata workarounds (`ALTERNATIVE`, quirks tables), unreliable TSC, devices that need delays, devices that return all-ones (`0xFFFFFFFF`) when removed. Defensive checks and timeouts around hardware waits are standard:

```c
/* Poll with timeout instead of looping forever */
u32 val;
int ret = readl_poll_timeout(regs + REG_STATUS, val, val & READY, 10 /*us sleep*/, 1000 /*us timeout*/);
if (ret)
	return ret;     /* -ETIMEDOUT */
```

### 8.3 Writing portable kernel code: the rules

1. **Use the abstraction, not the architecture:** `readl/writel`, `smp_*` barriers, `atomic_*`, `PAGE_SIZE`, `cpu_to_le32`, `dma_*`, `get_unaligned_*`, `BITS_PER_LONG`, `IS_ENABLED(CONFIG_64BIT)`.
2. **No architecture `#ifdef`s in drivers/core code.** Put arch-specific code under `arch/<arch>/` and expose a generic API in `asm/` headers (the `asm-generic/` fallbacks show what the minimum contract is).
3. **Write to the LKMM**, not to x86's memory behavior.
4. **Use `static_assert(sizeof(struct x) == N)`** for ABI/HW structures.
5. **Test beyond x86:** build with `ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu-`, run in QEMU (`qemu-system-aarch64`, `-machine virt`), try big-endian (`qemu-system-ppc64` / s390x), 32-bit (`ARCH=i386`, `arm`), and kernels with 16/64 KiB pages. CI systems (0-day, KernelCI) do some of this for you after you post a patch.
6. **Respect `CONFIG_*` variability**: `PREEMPT`/`PREEMPT_RT`, `SMP=n`, `HIGHMEM`, `DEBUG_*`, `KASAN`; all change timing, stack use and locking semantics.

```
 Portable layering:

   driver / subsystem code (generic C)       <-- must be correct on all architectures
          |  calls only generic APIs
   include/linux/*.h, include/asm-generic/*  <-- contracts
          |
   arch/<arch>/include/asm/*.h, arch/<arch>/*  <-- per-architecture implementation (asm, MSRs, page tables)
          |
   hardware
```

### 8.4 Rust

```rust
// Fixed-width types and explicit endianness conversion, same discipline as C
let len = u16::from_le_bytes([buf[0], buf[1]]);       // portable: independent of host endianness
let out = len.to_le_bytes();

// Architecture-specific code is behind cfg:
#[cfg(target_arch = "x86_64")]
fn cpu_pause() { core::hint::spin_loop(); }           // lowers to PAUSE on x86, YIELD on arm64, etc.

// Layout shared with hardware: #[repr(C)] + const assertions
#[repr(C)] struct Desc { addr: u64, len: u32, flags: u32 }
const _: () = assert!(core::mem::size_of::<Desc>() == 16);
```
- Rust-for-Linux is supported on a growing but **not complete** set of architectures (x86_64, arm64, riscv, loongarch and others, as toolchain support allows). A driver in Rust runs only where Rust is enabled. Check `Documentation/rust/arch-support.rst`.
- `core::sync::atomic::Ordering` and the kernel's I/O abstractions encode the portable ordering semantics; `IoMem` read/write helpers pick the correct accessor per architecture.
- The same endianness/alignment/page-size bugs exist in Rust code that casts bytes to structs. Use explicit `from_le_bytes`, or `FromBytes`/`AsBytes`-style zero-copy traits that validate layout.

### 8.5 Checklist for question 8

- Hardware-facing structs: fixed-width, explicit endianness, `static_assert` on size/offsets?
- Any hidden x86 assumptions: strong ordering, unaligned loads, coherent DMA, 4 KiB pages, 64-bit `long`, little-endian?
- Using generic APIs for all device, DMA, barrier and atomic operations?
- Built and run on at least one other architecture (and ideally one big-endian or 32-bit target)?
- Poll loops have timeouts; error values from unplugged hardware handled?

---

## 9. Worked example

A small platform driver for a hypothetical "sensor FIFO" device. It receives samples by interrupt and lets user space read them. Each annotation `[n]` is one of the eight questions.

### 9.1 Design on one page

```
  DEVICE (MMIO regs, FIFO, IRQ)                              USER SPACE
        |                                                         ^
        | irq                                                     | read(fd, buf, n)
        v                                                         |
 +-------------------+     ring buffer      +------------------------------------+
 | hardirq handler   | --(kfifo, lockless   |  .read()  in PROCESS context       |
 | [1] hardirq       |    SPSC, no lock)--> |  wait_event_interruptible()        |
 | reads FIFO via    |                      |  copy_to_user() [2]                |
 | readl() [2][6][8] |                      |  protected by cfg mutex for config |
 | pushes samples    |                      +------------------------------------+
 | wakes reader      |
 +-------------------+     config path: ioctl in process ctx, mutex [1][4]
```

### 9.2 The C code, annotated

```c
#include <linux/module.h>
#include <linux/platform_device.h>
#include <linux/interrupt.h>
#include <linux/io.h>
#include <linux/kfifo.h>
#include <linux/miscdevice.h>
#include <linux/mutex.h>
#include <linux/uaccess.h>
#include <linux/wait.h>

#define REG_STATUS   0x00      /* [8] device register map: fixed offsets */
#define REG_DATA     0x04
#define REG_ACK      0x08
#define ST_RX        BIT(0)
#define FIFO_SAMPLES 256

struct sensor {
	void __iomem        *regs;           /* [2] MMIO pointer: only via readl/writel          */
	struct kfifo         fifo;            /* [3][4] SPSC: producer=hardirq, consumer=process: */
	                                      /*        lockless kfifo is safe for exactly 1+1    */
	wait_queue_head_t    wq;              /* [4] sleep/wakeup                                  */
	struct mutex         cfg_lock;        /* [1][4] process-context-only configuration lock    */
	u32                  cfg_rate;        /*        protected by cfg_lock                      */
	atomic_t             dropped;         /* [3][4] stat counter from hardirq: atomic          */
	struct miscdevice    misc;
};

static_assert(sizeof(u32) == 4);          /* [8] trivial here; use for descriptors/ABI structs  */

/* ---------------- HARDIRQ (top half) ---------------- */
static irqreturn_t sensor_irq(int irq, void *data)       /* [1] context: hardirq, cannot sleep */
{
	struct sensor *s = data;
	u32 st = readl(s->regs + REG_STATUS);                /* [2][6][8] MMIO read, ordered       */
	u32 sample;

	if (!(st & ST_RX))
		return IRQ_NONE;                                  /* [1] shared IRQ line                */

	sample = readl(s->regs + REG_DATA);                  /* [8] device-endian: LE regs assumed */
	writel(ST_RX, s->regs + REG_ACK);                    /* ack; posted write is fine here     */

	/* kfifo_in: copies, no allocation, no sleeping, no lock  [1][5] tiny stack use           */
	if (kfifo_in(&s->fifo, &sample, sizeof(sample)) != sizeof(sample))
		atomic_inc(&s->dropped);                          /* [3][4] shared counter -> atomic    */
	else
		wake_up_interruptible(&s->wq);                   /* [1] legal in hardirq; implies the  */
		                                                  /* barrier needed vs the waiter       */
	return IRQ_HANDLED;
}

/* ---------------- PROCESS CONTEXT: read() ---------------- */
static ssize_t sensor_read(struct file *f, char __user *ubuf,   /* [2] __user: never deref        */
			   size_t len, loff_t *off)
{
	struct sensor *s = container_of(f->private_data, struct sensor, misc);  /* [2] valid: set at open */
	unsigned int copied;
	int ret;

	len = round_down(len, sizeof(u32));                  /* [7][8] whole samples only            */
	if (!len)
		return -EINVAL;

	/* [1] may sleep: we are in process context and hold no spinlock                           */
	ret = wait_event_interruptible(s->wq, !kfifo_is_empty(&s->fifo));
	if (ret)
		return ret;                                       /* -ERESTARTSYS on signal             */

	/* kfifo_to_user handles copy_to_user() faults (-EFAULT) safely, no big stack buffer  [5][2] */
	ret = kfifo_to_user(&s->fifo, ubuf, len, &copied);
	return ret ? ret : copied;
}

/* ---------------- PROCESS CONTEXT: config via sysfs/ioctl ---------------- */
static int sensor_set_rate(struct sensor *s, u32 rate)
{
	if (rate == 0 || rate > 10000)                        /* validate untrusted input first      */
		return -EINVAL;

	guard(mutex)(&s->cfg_lock);                           /* [1][4] sleeping lock; auto-unlock    */
	s->cfg_rate = rate;
	writel(rate, s->regs + REG_RATE);                     /* [2][8] MMIO                          */
	(void)readl(s->regs + REG_RATE);                      /* [8] flush posted write               */
	return 0;
}

static const struct file_operations sensor_fops = {
	.owner = THIS_MODULE,
	.read  = sensor_read,
	.llseek = no_llseek,
};

/* ---------------- PROBE: process context, may sleep, allocate with GFP_KERNEL ---------------- */
static int sensor_probe(struct platform_device *pdev)
{
	struct sensor *s;
	int irq, ret;

	s = devm_kzalloc(&pdev->dev, sizeof(*s), GFP_KERNEL);     /* [1] GFP_KERNEL ok; [2] zeroed;
	                                                              devm: lifetime tied to device     */
	if (!s)
		return -ENOMEM;

	s->regs = devm_platform_ioremap_resource(pdev, 0);        /* [2] mapped MMIO                  */
	if (IS_ERR(s->regs))
		return PTR_ERR(s->regs);                              /* [2] ERR_PTR convention           */

	init_waitqueue_head(&s->wq);
	mutex_init(&s->cfg_lock);
	atomic_set(&s->dropped, 0);

	ret = kfifo_alloc(&s->fifo, FIFO_SAMPLES * sizeof(u32), GFP_KERNEL);   /* heap, not stack [5] */
	if (ret)
		return ret;

	irq = platform_get_irq(pdev, 0);
	if (irq < 0) {
		ret = irq;
		goto err_fifo;
	}

	/* Everything the handler touches must be initialized BEFORE the IRQ can fire [3][4].
	 * Publishing order: init data -> request_irq. Teardown order: free_irq -> free data.      */
	ret = devm_request_irq(&pdev->dev, irq, sensor_irq, IRQF_SHARED, "sensor", s);
	if (ret)
		goto err_fifo;

	s->misc.minor = MISC_DYNAMIC_MINOR;
	s->misc.name  = "sensor0";
	s->misc.fops  = &sensor_fops;
	ret = misc_register(&s->misc);                         /* after this, user space can call read() */
	if (ret)
		goto err_fifo;

	platform_set_drvdata(pdev, s);
	return 0;

err_fifo:                                                  /* unwind in reverse order of setup */
	kfifo_free(&s->fifo);
	return ret;
}
```

### 9.3 What each question caught in this example

| Q | Decision in the code | Bug it prevents |
|---|---|---|
| 1 Context | IRQ handler uses no sleeping calls; `read()`/probe may sleep; config uses mutex | sleeping in atomic context, deadlock |
| 2 Memory | `__user` + `kfifo_to_user`; MMIO via `readl/writel`; `devm_kzalloc`; `IS_ERR` | user-pointer deref, UAF after unbind, uninitialized data |
| 3 Concurrency | identified IRQ-vs-reader sharing of the FIFO, the counter, and config | lost updates, torn reads |
| 4 Synchronization | SPSC `kfifo` (lockless, one producer one consumer), `atomic_t`, mutex for config, waitqueue | wrong primitive (mutex in IRQ), missing ordering |
| 5 Stack | no big locals; FIFO on heap | stack overflow |
| 6 CPU | `readl` instead of raw loads; no FPU; no direct instructions | privileged/illegal instruction use, reordering around MMIO |
| 7 Compiler | no plain shared flags; kfifo/waitqueue include the needed barriers | hoisted loads, torn stores |
| 8 Hardware | LE register assumption stated, fixed-width `u32`, readback to flush posted writes, no `4096` | endianness/page-size/ordering bugs on other archs |

Known remaining questions to resolve in a real driver (a good review exercise): What happens on `remove()` while a reader is blocked? (`free_irq` before freeing the FIFO; wake and fail readers; `misc_deregister`). Is `kfifo` really SPSC if several processes call `read()` concurrently? (No: the consumer side needs a lock or exclusive open.) Is the rate register write in `sensor_set_rate()` serialized with other register users?

### 9.4 The same design in Rust (sketch)

```rust
// Illustrative: exact module paths and trait names differ between kernel versions.
use kernel::prelude::*;
use kernel::{platform, irq, io::IoMem, sync::{Arc, Mutex, CondVar, SpinLock}, miscdev};

#[pin_data]
struct Sensor {
    regs: IoMem<0x100>,                              // [2] typed MMIO window, bounds-checked
    #[pin] fifo: SpinLock<KVec<u32>>,                // [3][4] shared irq <-> reader: lock-protected
    #[pin] data_ready: CondVar,                      // [4] sleep/wakeup
    #[pin] rate: Mutex<u32>,                         // [1][4] process-context config
}

impl irq::Handler for Sensor {
    fn handle(this: &Sensor) -> irq::Return {        // [1] hardirq: only non-sleeping ops are available
        let st = this.regs.read32(REG_STATUS);       // [2][6][8]
        if st & ST_RX == 0 { return irq::Return::None; }
        let sample = this.regs.read32(REG_DATA);
        this.regs.write32(ST_RX, REG_ACK);
        let mut f = this.fifo.lock();                // spinlock guard; unlock on drop
        let _ = f.push(sample, GFP_ATOMIC);          // [1] atomic allocation flag, may fail: result handled
        drop(f);
        this.data_ready.notify_one();
        irq::Return::Handled
    }
}
// read(): wait on `data_ready` with the guard; copy to user through UserSliceWriter
// (fault -> Err(EFAULT) rather than UB). Dropping `Sensor` unregisters IRQ and frees everything
// in the right order: the borrow checker and Drop order encode the probe/remove teardown that
// the C version does with goto labels and devm ordering.
```
Rust removes: UAF on teardown, forgetting unlock, data race on `fifo`, uninitialized fields, integer-narrowing mistakes. Still on you: choosing `GFP_ATOMIC` in the handler, whether dropping samples is acceptable, and correct hardware register semantics.

---

## 10. The review checklist

Use this as a reading/writing ritual for every function that touches shared state or hardware.

```
 +----+--------------------------+-----------------------------------------------------------+
 | #  | Question                 | Say it out loud; verify with                              |
 +----+--------------------------+-----------------------------------------------------------+
 | 1  | Context                  | "Callers: ____. May I sleep? Which GFP flag?"              |
 |    |                          |  might_sleep(), DEBUG_ATOMIC_SLEEP, lockdep               |
 | 2  | Memory                   | "Each pointer is: kind __, owned by __, alive until __,    |
 |    |                          |  initialized by __, access via __."  KASAN, sparse C=1     |
 | 3  | Concurrency              | "Shared with: ____ (CPUs/IRQ/softirq/devices)."            |
 |    |                          |  KCSAN, field comments "protected by ____"                 |
 | 4  | Synchronization          | "Protected by ____; ordering via ____; lock order ____."   |
 |    |                          |  lockdep, PROVE_LOCKING, LKMM litmus tests                  |
 | 5  | Stack                    | "Max frame ___ B; deepest path ___ B; no recursion/VLA."   |
 |    |                          |  checkstack, -Wframe-larger-than, stack tracer              |
 | 6  | CPU                      | "Privileged ops via APIs; per-CPU with preempt off;        |
 |    |                          |  IRQ state restored; no FPU."  objdump, oops decoding       |
 | 7  | Compiler                 | "Shared reads are READ_ONCE/atomic; no UB; macros safe."   |
 |    |                          |  UBSAN, both GCC and Clang, W=1                             |
 | 8  | Hardware                 | "LE/BE, page size, alignment, ordering, DMA coherence."    |
 |    |                          |  cross-arch builds, QEMU, sparse endian checks              |
 +----+--------------------------+-----------------------------------------------------------+
```

**Triage order when debugging a mysterious crash** (what to suspect first):

```
 Oops / BUG in unrelated code, random corruption  -> (2) memory validity: UAF, overflow, uninit  (KASAN)
 "sleeping function called from invalid context"  -> (1) context
 Soft lockup / hard lockup / hang                 -> (4) deadlock, (1) sleeping under spinlock, (6) IRQs off too long
 Works on x86, fails on arm64                     -> (4) missing barrier, (8) alignment/endianness/page size
 Heisenbug, vanishes with printk or -O0           -> (7) compiler assumption / (3) race
 Stack-protector / double fault                   -> (5) stack
 Stale data from a device                         -> (2)(8) DMA sync/coherence, MMIO posting/ordering
 Fault at odd address in user copy                -> (2) user pointer handling
```

---

## 11. Self-test

1. A function is called from `ioctl()` and from a timer callback. It needs a 64-byte buffer from the heap. What are your options?
2. Why can `virt_to_phys()` on a `vmalloc()` pointer give a wrong answer, and what should be used to give a device a buffer address?
3. Two CPUs both execute `s->a = 1;` and `s->b = 1;` where `a` and `b` are adjacent 1-bit bitfields. Is there a race?
4. In the MP litmus test, why does the code "work" on x86 but fail on arm64?
5. What does `spin_lock_irqsave()` protect against that `spin_lock()` does not? When is it required?
6. A function has `char buf[2048]` and calls a helper with another `char tmp[2048]`. Both are on a path from the filesystem layer. What should you do?
7. Why isn't `local_irq_disable()` a valid lock on an SMP kernel?
8. Write the one line that makes `while (!flag) cpu_relax();` correct when `flag` is set from an IRQ handler.
9. A structure for a device descriptor is `{ u8 flags; u32 addr; u16 len; }`. List four things that can go wrong across architectures.
10. In Rust, which of the eight questions does the type system answer for you, and which does it not?

<details><summary>Answers</summary>

1. Called from both process and atomic contexts: either allocate with `GFP_ATOMIC` (can fail; handle `NULL`), pass `gfp_t` from the caller, preallocate in process context and reuse, or restructure so the buffer lives inside an existing object.
2. `vmalloc` memory is virtually contiguous but not in the direct map; physical pages are scattered. Use the DMA API (`dma_alloc_coherent`, `dma_map_single/sg`) on appropriate memory (`kmalloc`, pages), receiving a `dma_addr_t`.
3. Yes. Bitfields in the same word are updated by read-modify-write, so one update can be lost. Use separate words or atomic bit operations.
4. x86 does not reorder stores with stores or loads with loads; arm64 does. Fix with `smp_store_release`/`smp_load_acquire` (or `smp_wmb`/`smp_rmb`).
5. It also disables local interrupts, preventing an IRQ handler on the same CPU from trying to take a lock the interrupted code holds. Required when any IRQ handler (or softirq with the `_bh` variant) takes the same lock.
6. Total frame is about 4 KiB on a tight path: heap-allocate (`kmalloc`) or embed scratch space in an existing object; verify with `make checkstack`.
7. It only blocks interrupts on the current CPU; other CPUs can still enter the section.
8. `while (!READ_ONCE(flag)) cpu_relax();`
9. Padding differs/holes (`flags` then 3 bytes pad), endianness of `addr`/`len`, unaligned access if `packed`, structure size/ABI mismatches between compilers/archs, atomicity of fields, layout reordering. Fix with fixed-width + `__le*` types, explicit padding, `static_assert`.
10. It answers (2) much of lifetime/initialization validity, (3) data-race freedom in safe code (`Send`/`Sync`), parts of (4) (data only reachable through lock guards), (7) much UB in safe code, and parts of (8) (explicit conversions, layout assertions). It does not answer (1) context correctness, (5) stack budget, (6) correct hardware/CPU usage inside `unsafe`, lock ordering/deadlocks, or hardware semantics.
</details>

---

## 12. Further reading

- `Documentation/memory-barriers.txt`, `tools/memory-model/Documentation/` (LKMM explanation, recipes, litmus tests).
- `Documentation/locking/` (`lockdep-design`, `spinlocks`, `mutex-design`), `Documentation/RCU/whatisRCU.rst`.
- `Documentation/core-api/` (`memory-allocation`, `dma-api`, `dma-api-howto`, `unaligned-memory-access`, `workqueue`, `local_ops`, `this_cpu_ops`, `cleanup`).
- `Documentation/driver-api/` (`io_ordering`, `device-io`), `Documentation/process/volatile-considered-harmful.rst` (why `volatile` is the wrong tool for shared data).
- `Documentation/dev-tools/` (KASAN, KCSAN, KMSAN, UBSAN, kmemleak, sparse), `Documentation/rust/` and `rust/kernel/`.
- Paul E. McKenney, *Is Parallel Programming Hard, And, If So, What Can You Do About It?*; LWN articles "Who's afraid of a big bad optimizing compiler?", "Memory barriers: a hardware view", "Unreliable Guide to Locking" (in-tree: `Documentation/kernel-hacking/locking.rst`).
- Intel SDM / AMD APM (privilege, paging, memory ordering), Arm ARM (memory model, device memory), RISC-V privileged and memory-model specs.

---

**Closing mental model.** Before you commit any line of kernel code, run the eight questions as a loop:

```
   WHERE am I running?  -> (1)        WHAT do I touch?      -> (2)
   WHO else touches it? -> (3)        HOW do we cooperate?  -> (4)
   HOW MUCH room do I have? -> (5)    WHAT does the CPU do? -> (6)
   WHAT will the compiler do? -> (7)  WHAT will THIS machine and the NEXT one do? -> (8)
```
If you can answer all eight in one sentence each, the code is probably right. If any answer is "I'm not sure", that is exactly the line where kernel bugs live.
