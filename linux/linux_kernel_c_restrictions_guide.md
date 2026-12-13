# Linux Kernel C: Restrictions, Conventions, and Why They Exist

A deep guide with mental models, ASCII architecture diagrams, and C + Rust implementations.

> **Version note.** Details such as stack sizes, flags, and Rust API names change between kernel releases.
> Treat numbers as "typical for x86_64 / recent 6.x kernels" and verify in your own tree
> (`Documentation/`, `Makefile`, `arch/*/include/asm/`). Rust-for-Linux APIs (`KBox`, `KVec`, `pin-init`, ...)
> have been renamed and reorganized several times, so the Rust snippets are illustrative; check `rust/kernel/` and `samples/rust/` in your tree.

---

## Table of Contents

0. [The one mental model that explains everything](#0-the-one-mental-model)
1. [Kernel architecture: where your C code actually runs](#1-kernel-architecture)
2. [The build environment: what "kernel C" really is](#2-the-build-environment)
3. [Floating point](#3-floating-point)
4. [Variable Length Arrays (VLAs)](#4-variable-length-arrays)
5. [Standard library: no libc](#5-no-libc)
6. [Dynamic allocation](#6-dynamic-allocation)
7. [Recursion and the kernel stack](#7-recursion-and-the-kernel-stack)
8. [Pointer arithmetic and memory safety](#8-pointer-arithmetic)
9. [Integer types](#9-integer-types)
10. [Structure layout, alignment, padding](#10-structure-layout)
11. [Concurrency](#11-concurrency)
12. [Inline assembly](#12-inline-assembly)
13. [Other conventions you must know](#13-other-conventions)
14. [Rust for Linux: architecture and how it changes each rule](#14-rust-for-linux)
15. [Debugging and tooling](#15-tooling)
16. [Hands-on labs](#16-labs)
17. [Cheat sheet and review questions](#17-cheat-sheet)
18. [Further reading](#18-further-reading)

---

## 0. The one mental model

Every restriction in the table you are studying is the kernel protecting **one of five scarce, shared resources**:

```
+--------------------------------------------------------------------------------+
|                 THE FIVE RESOURCES THE KERNEL MUST PROTECT                     |
+---------------------+----------------------------------------------------------+
| 1. CPU STATE        | registers (esp. FPU/SIMD), flags, privilege level        |
|                     |  -> floating point, inline assembly                      |
+---------------------+----------------------------------------------------------+
| 2. STACK            | small (16 KiB on x86_64), fixed, NOT growable            |
|                     |  -> VLAs, recursion, large locals                        |
+---------------------+----------------------------------------------------------+
| 3. MEMORY           | finite, fragmented, needs context-aware allocation       |
|                     |  -> no libc malloc, GFP flags, pointer validation        |
+---------------------+----------------------------------------------------------+
| 4. TIME / CONTEXT   | some code can sleep, some must never sleep               |
|                     |  -> allocation flags, locks, concurrency primitives      |
+---------------------+----------------------------------------------------------+
| 5. DATA CONTRACTS   | layout shared with hardware, userspace, other CPUs       |
|                     |  -> integer types, struct layout, ABI, endianness        |
+---------------------+----------------------------------------------------------+
```

The kernel differs from a user program in three fundamental ways:

1. **It is the program everyone else depends on.** A user program that crashes kills one process. A kernel bug can corrupt every process, leak every secret, or halt the machine.
2. **It runs with no safety net.** No libc, no dynamic linker, no automatic stack growth, no page-fault recovery for most of its own memory, no `SIGSEGV` handler.
3. **It is concurrent by nature.** Many CPUs, interrupts, and softirqs all run kernel code at the same time against shared data.

When you encounter any "can I do X in the kernel?" question, ask these five questions:

| Question | Resource |
|---|---|
| Does it touch CPU registers the kernel does not save? | CPU state |
| Does its stack usage depend on input or depth? | Stack |
| Can it allocate, and in what context? | Memory |
| Can it sleep, and am I allowed to sleep here? | Time/context |
| Does its binary layout matter to anyone else? | Data contracts |

If you can answer these five for a piece of code, you are thinking like a kernel programmer.

---

## 1. Kernel architecture

### 1.1 The big picture (monolithic kernel with loadable modules)

```
                          USER SPACE (Ring 3 / EL0)
+----------------------------------------------------------------------------+
|  bash   nginx   firefox   your_app          glibc / musl / libc           |
+------------------------------------+---------------------------------------+
                                     | system calls (syscall / svc / ecall)
==========================  KERNEL / USER BOUNDARY  ==========================
                                     v
                          KERNEL SPACE (Ring 0 / EL1)
+----------------------------------------------------------------------------+
|                    SYSTEM CALL INTERFACE (entry code, ~450 syscalls)       |
+----------------------------------------------------------------------------+
|  Process     |  Memory       |  Virtual File  |  Networking    |  IPC      |
|  scheduler   |  management   |  System (VFS)  |  stack         |  signals  |
|  (kernel/    |  (mm/)        |  (fs/)         |  (net/)        |  pipes    |
|   sched/)    |               |                |                |           |
+--------------+---------------+----------------+----------------+-----------+
|  Security (LSM, SELinux, seccomp)  |  Crypto API  |  Block layer  |  Cgroups |
+----------------------------------------------------------------------------+
|         DEVICE DRIVERS (drivers/)  - ~60-70% of the source tree             |
|   char | block | net | USB | PCI | GPU (DRM) | input | sound | ...          |
+----------------------------------------------------------------------------+
|     ARCHITECTURE-SPECIFIC CODE (arch/x86, arch/arm64, arch/riscv ...)      |
|   entry/exit, page tables, interrupts, context switch, FPU, atomics, asm   |
+----------------------------------------------------------------------------+
                                     |
=============================  HARDWARE BOUNDARY  ============================
                                     v
+----------------------------------------------------------------------------+
|   CPU cores | MMU/TLB | caches | interrupt controller | DRAM | devices     |
+----------------------------------------------------------------------------+
```

Everything in the kernel-space box shares **one address space** and **one privilege level**. There is no memory protection between the scheduler, a network driver, and your out-of-tree module. That is why the C rules are strict: **the compiler and your discipline are the only isolation.**

### 1.2 What happens on a system call (the path your kernel code is entered from)

```
 user:   write(fd, buf, n)
           |
           |  glibc wrapper puts syscall number in RAX, args in RDI,RSI,RDX,R10,R8,R9
           v
 user:   `syscall` instruction
 ---------------------------------------------------------------------------
 CPU:    switches to Ring 0, loads RIP from MSR_LSTAR, saves user RIP in RCX,
         user RFLAGS in R11. It does NOT switch stacks and does NOT save registers.
 ---------------------------------------------------------------------------
 kernel: entry_SYSCALL_64 (arch/x86/entry/entry_64.S)
           - swapgs (get per-CPU base)
           - switch to the task's KERNEL STACK
           - build struct pt_regs on that stack (saves user registers)
           v
         do_syscall_64(regs, nr)
           v
         sys_call_table[nr]  ->  __x64_sys_write -> ksys_write -> vfs_write
           v
         ...your driver's .write() callback runs here, in PROCESS CONTEXT,
         on the task's 16 KiB kernel stack, allowed to sleep...
           v
         return value placed in pt_regs->ax
           v
         syscall_exit_to_user_mode()  (signals, preemption, work flags)
           v
         `sysret` / `iret`  -> back to Ring 3
```

Key consequences, which map straight onto your table:

- The **user's FPU/SIMD registers are still live** when you enter the kernel. The kernel did not save them. If your C code used SSE, it would corrupt the user's data. -> **Floating point rule.**
- You run on a **fixed per-task kernel stack**. -> **VLA and recursion rules.**
- You were entered from untrusted input (`buf`, `n`). -> **Pointer rules.**
- You may be preempted or interrupted at almost any point. -> **Concurrency rules.**

### 1.3 Execution contexts (this decides what you may do)

```
+----------------+-----------------+----------------+--------------+-----------------------+
| Context        | Entered by      | Can sleep?     | Stack        | Typical allocation    |
+----------------+-----------------+----------------+--------------+-----------------------+
| PROCESS        | syscall, kernel | YES            | task kernel  | GFP_KERNEL            |
|                | thread, workq   |                | stack        |                       |
+----------------+-----------------+----------------+--------------+-----------------------+
| SOFTIRQ /      | irq exit,       | NO             | per-CPU IRQ  | GFP_ATOMIC            |
| TASKLET /      | ksoftirqd       |                | stack or     |                       |
| timer callback |                 |                | ksoftirqd    |                       |
+----------------+-----------------+----------------+--------------+-----------------------+
| HARDIRQ        | device          | NO             | per-CPU IRQ  | GFP_ATOMIC            |
| (top half)     | interrupt line  |                | stack        | (avoid allocating)    |
+----------------+-----------------+----------------+--------------+-----------------------+
| NMI            | non-maskable    | NO (and very   | own IST      | do not allocate       |
|                | interrupt       | restricted)    | stack        |                       |
+----------------+-----------------+----------------+--------------+-----------------------+
```

The kernel tracks this in `preempt_count`:

```
 preempt_count (32 bit)

 bits:  31 ...  24 | 23..20 | 19..16  | 15..8   | 7..0
                   |  NMI   | HARDIRQ | SOFTIRQ | PREEMPT
                   | nest   | nest    | nest    | disable
                   | depth  | depth   | depth   | depth

  in_nmi()         -> NMI bits non-zero
  in_hardirq()     -> HARDIRQ bits non-zero
  in_softirq()     -> SOFTIRQ bits non-zero
  in_interrupt()   -> any of the above
  in_atomic()      -> preempt_count != 0  (cannot sleep)
```

Everywhere below, "can I sleep here?" simply asks whether this counter is zero (and no spinlock/RCU read-side is held).

### 1.4 x86_64 virtual address space (real layout, 4-level paging)

```
 Address range (hex)                          Size     Purpose
 -------------------------------------------------------------------------------
 0000000000000000 - 00007fffffffffff        128 TB    USER SPACE (per process)
 0000800000000000 - ffff7fffffffffff        ~16M TB   non-canonical HOLE (faults)
 -------------------------------------------------------------------------------
 ffff800000000000 - ffff87ffffffffff          8 TB    guard hole (hypervisor use)
 ffff880000000000 - ffff887fffffffff        0.5 TB    LDT remap (for PTI)
 ffff888000000000 - ffffc87fffffffff         64 TB    DIRECT MAP of ALL physical RAM
                                                      (page_offset_base; kmalloc lives here)
 ffffc90000000000 - ffffe8ffffffffff         32 TB    vmalloc / ioremap space
 ffffea0000000000 - ffffeaffffffffff          1 TB    vmemmap (array of struct page)
 ffffec0000000000 - fffffbffffffffff         16 TB    KASAN shadow memory
 fffffe0000000000 - fffffe7fffffffff        0.5 TB    cpu_entry_area (IST stacks, etc.)
 ffffff0000000000 - ffffff7fffffffff        0.5 TB    espfix stacks
 ffffffef00000000 - fffffffeffffffff         64 GB    EFI runtime mappings
 ffffffff80000000 - ffffffff9fffffff        512 MB    KERNEL TEXT/DATA  (KASLR-shifted)
 ffffffffa0000000 - fffffffffeffffff       1520 MB    LOADABLE MODULES
 ffffffffff000000 -                          ~16 MB   fixmap, vsyscall
```

(Layout and sizes vary with 5-level paging, KASLR, and kernel version; see `Documentation/arch/x86/x86_64/mm.rst`.)

Why this matters for the rules:

- `kmalloc()` returns addresses in the **direct map**. Physically contiguous, fast, DMA-friendly. Size-limited.
- `vmalloc()` returns addresses in the **vmalloc area**. Virtually contiguous only. Slower (page-table setup, TLB), but can be large.
- Kernel stacks (with `CONFIG_VMAP_STACK`) live in **vmalloc space** with guard pages.
- A **user pointer** and a **kernel pointer** are both just 64-bit numbers. Only the *address range* and the *context* distinguish them. The compiler cannot tell. That is why `__user` annotations and `copy_from_user()` exist. (See section 8.)

### 1.5 Memory allocator stack (relevant to section 6)

```
   kmalloc(size, gfp)        kvmalloc()       vmalloc()      kmem_cache_alloc()
         |                       |                |                  |
         v                       |                |                  |
  +---------------+              |                |                  |
  | SLUB/slab     |<-------------+----------------|------------------+
  | per-CPU cache |   kmalloc-8, -16, -32, ... -8k size classes,
  | (freelists)   |   plus dedicated caches (task_struct, inode, ...)
  +-------+-------+                               |
          | needs more pages                      | allocates N single pages
          v                                       v (any physical location)
  +--------------------------------------------------------------+
  |        BUDDY PAGE ALLOCATOR  (alloc_pages, per zone)         |
  |  order 0: 4 KiB    order 1: 8 KiB    ...   order 10: 4 MiB   |
  |  free lists per order; split on alloc, merge on free         |
  +------------------------------+-------------------------------+
                                 |
                                 v
  +--------------------------------------------------------------+
  |   ZONES:  DMA | DMA32 | Normal | (Movable)       per NUMA node |
  +------------------------------+-------------------------------+
                                 |
                                 v
                        PHYSICAL RAM (struct page array)
```

Buddy allocator in motion (why large `kmalloc` can fail on a fragmented system):

```
  Free memory, order-2 block (16 KiB) requested, only order-3 available:

  [ order-3 free block: 32 KiB                               ]
              | split
              v
  [ 16 KiB (allocated) ][ 16 KiB (free -> order-2 free list) ]

  On free, if the "buddy" half is also free, the two merge back into order-3.
  Fragmentation = many small free blocks but no large contiguous one.
  => Big physically-contiguous allocations (kmalloc) fail sooner than vmalloc.
```

---

## 2. The build environment

### 2.1 Kernel C is "freestanding GNU C", not "ISO C with libc"

The kernel is compiled as a **freestanding environment** (C standard sense: no hosted library) with GNU extensions.

```
 userspace build:                              kernel build:
 ---------------------------------------       -----------------------------------------
 gcc -std=c17 -O2 prog.c -lc                   gcc -std=gnu11 -O2 -nostdinc -ffreestanding(-ish)
   crt1.o  -> main() -> exit()                   -fno-strict-aliasing -fno-common
   libc.so (dynamic linking)                     -fno-PIE  -mno-red-zone -mcmodel=kernel
   SSE/AVX/x87 floats allowed                    -mno-sse -mno-mmx -mno-sse2 -mno-80387 ...
   stack auto-grows (8 MiB default)              -fstack-protector-strong -Wvla
   signed overflow = UB (can be exploited        -fwrapv / -fno-strict-overflow
   by the optimizer)                             -Werror=implicit-function-declaration ...
```

Real flags from the top-level `Makefile` and `arch/x86/Makefile` (abridged, version-dependent):

| Flag | Meaning | Ties to |
|---|---|---|
| `-std=gnu11` | C11 plus GNU extensions (moved from `gnu89` in 5.18). Kernel relies on statement expressions, `typeof`, `__attribute__`, zero-length arrays, `void *` arithmetic, `asm`. | all |
| `-nostdinc` | Do not search the system include dirs: no `<stdio.h>`, `<stdlib.h>`. | libc rule |
| `-ffreestanding` / `-fno-builtin` (in places) | Do not assume the standard library exists. (GCC may still emit calls to `memcpy`, `memset`, `memmove`, `memcmp`; the kernel *must provide* those.) | libc rule |
| `-fno-strict-aliasing` | Kernel type-puns pointers all the time; disable type-based alias analysis. | pointer rule |
| `-fwrapv` / `-fno-strict-overflow` | Signed overflow wraps instead of being UB. (Still a bug, and UBSAN can flag it.) | integer rule |
| `-fno-delete-null-pointer-checks` | A dereference does not prove "ptr != NULL"; address 0 can be mapped in odd situations. | pointer rule |
| `-funsigned-char` | Plain `char` is **unsigned** on every arch. | integer rule |
| `-fshort-wchar` | `wchar_t` is 16 bit (for UEFI/NLS). | integer rule |
| `-mno-sse -mno-mmx -mno-sse2 -mno-3dnow -mno-avx -mno-80387` (x86) / `-mgeneral-regs-only` (arm64) | **Compiler may never generate FP/SIMD instructions.** | FP rule |
| `-mno-red-zone` (x86_64) | Do not use the 128-byte area *below* RSP; an interrupt would trash it. | stack rule |
| `-mcmodel=kernel` (x86_64) | Code is linked in the top 2 GiB of the address space. | layout |
| `-Wvla` | Warn (build breaks) on variable length arrays. | VLA rule |
| `-Wframe-larger-than=N` (`CONFIG_FRAME_WARN`, default 2048 on 64-bit, 1024 on 32-bit) | Warn when one function's stack frame is large. | stack rule |
| `-fstack-protector-strong` | Stack canaries against stack smashing. | stack rule |
| `-fno-PIE` / `-fPIE` + KASLR relocation | Position handling for KASLR. | layout |

**The red zone** deserves its own explanation because it is a perfect example of "why kernel C differs":

```
 x86_64 SysV ABI (user code):                 Kernel code:

     higher addresses                              higher addresses
   +------------------+                          +------------------+
   | caller frame     |                          | caller frame     |
   +------------------+                          +------------------+
   | return address   |                          | return address   |
   +------------------+ <- RSP                   +------------------+ <- RSP
   |  RED ZONE        |                          |  (nothing may be |
   |  128 bytes the   |   leaf functions may     |   stored below   |
   |  leaf function   |   use this WITHOUT       |   RSP)           |
   |  uses w/o moving |   adjusting RSP          |                  |
   |  RSP             |                          |  An interrupt can|
   +------------------+                          |  arrive any time |
     lower addresses                             |  and push its    |
                                                 |  frame right at  |
   In user space the kernel switches signal      |  RSP, destroying |
   stacks (or skips the red zone) so it's safe.  |  red-zone data.  |
                                                 +------------------+
```
In the kernel, interrupts and exceptions push onto the **current stack** at RSP, so the compiler must not use memory below RSP. Hence `-mno-red-zone`.

### 2.2 The compiler can still emit calls you did not write

Even without libc, GCC/Clang may turn loops into `memset`/`memcpy` calls and 64-bit division on 32-bit targets into `__udivdi3`. The kernel therefore:

- provides `memcpy`, `memset`, `memmove`, `memcmp` (arch-optimized, `arch/x86/lib/`, `lib/string.c`);
- does **not** link `libgcc` division helpers on many 32-bit archs: you must use `do_div()` / `div_u64()` (section 3.5);
- provides a minimal set of compiler builtins/helpers in `lib/` (`lib/ashldi3.c`, `lib/muldi3.c`...).

### 2.3 Kconfig/Kbuild in 30 seconds

```
  Kconfig (what exists)  ->  .config (what you chose)  ->  Kbuild/Makefile (how to compile)
        |                          |                                   |
  menuconfig / defconfig    CONFIG_FOO=y|m|n               obj-$(CONFIG_FOO) += foo.o
                                                           obj-m := hello.o   (out-of-tree module)
```
- `=y` built into the kernel image, `=m` built as `.ko` loadable module, `=n` not built.
- Code can test `IS_ENABLED(CONFIG_FOO)`, preferred over `#ifdef`, because the compiler still type-checks the dead branch.

---

## 3. Floating point

> **Table row:** *Floating-point | Normally prohibited | CPU register-state management*

### 3.1 The rule

Kernel code must not use `float`, `double`, or any operation that makes the compiler emit x87, MMX, SSE, AVX, or NEON/VFP instructions. The build enforces it with compiler flags; `float` arithmetic in a normal kernel file will either fail to compile or generate library calls that do not exist.

### 3.2 Why: CPU register state is a shared, expensive resource

```
 CPU register file (x86_64)

  General-purpose (always saved on kernel entry, ~16 regs, via pt_regs)
  +-----+-----+-----+-----+-----+-----+-----+-----+
  | RAX | RBX | RCX | RDX | RSI | RDI | RBP | RSP | R8..R15, RIP, RFLAGS
  +-----+-----+-----+-----+-----+-----+-----+-----+

  FPU / SIMD state (NOT saved on kernel entry)
  +--------------------------------------------------------------+
  | x87: ST0-ST7, control/status words                           |
  | SSE: XMM0-XMM15  (128 bit)                                   |
  | AVX: YMM0-YMM15  (256 bit)                                   |
  | AVX-512: ZMM0-ZMM31 (512 bit), opmask regs K0-K7             |
  | AMX tiles: up to 8 KiB of state                              |
  +--------------------------------------------------------------+
   XSAVE area can be > 2.5 KiB (AVX-512) and ~11 KiB with AMX.
```

**Design decision:** on a syscall or interrupt the kernel saves only the general-purpose registers (cheap: ~20 stores). The FPU/SIMD state is saved **lazily**, only when the scheduler switches to a different *task* that will need it.

```
 Timeline:

 user task A uses XMM0..XMM3 (live values in registers)
   |
   |--- syscall ---> kernel runs (does NOT touch XMM, so A's values stay valid)
   |<-- sysret ----
   |
 user task A continues, XMM0..3 still correct. Cheap!

 BAD: kernel code does float math (compiler uses XMM0)
   |--- syscall ---> kernel: movsd xmm0, ...   <- overwrites A's live data
   |<-- sysret ----
 user task A: XMM0 now contains garbage -> silent data corruption in an unrelated program
```

If kernel code were allowed floating point everywhere, **every** syscall and **every** interrupt would have to save and restore up to several KiB of FPU state, slowing the entire system for a feature almost nobody needs. Hence: *forbid it by default, allow it explicitly where it pays.*

Secondary reasons:

- **Determinism and safety:** FP environment (rounding mode, exceptions, denormals) is per-task state the kernel should not depend on or perturb.
- **Interrupt context:** an interrupt could arrive while the user's FPU registers are live. FP in IRQ context is unusable.
- **No libm**, and soft-float libraries are not linked.
- **Portability:** some architectures (many embedded cores) have no FPU at all.

### 3.3 The sanctioned exception: `kernel_fpu_begin()` / `kernel_fpu_end()`

Some code legitimately needs SIMD: crypto (AES-NI, SHA, ChaCha), RAID parity, checksums, CRC, AMD GPU display code. These files wrap their SIMD sections:

```c
#include <asm/fpu/api.h>        /* x86 */

static void xor_blocks_simd(u8 *dst, const u8 *src, size_t len)
{
	/* Must be in a context where it is legal (not NMI; check irq_fpu_usable()). */
	kernel_fpu_begin();     /* save user FPU state if needed, disable preemption/BH */

	/* ... hand-written asm or compiler intrinsics in a file built with
	 *     special CFLAGS (e.g., -msse2 / -mavx2) ... */

	kernel_fpu_end();       /* restore, re-enable preemption */
}
```

What `kernel_fpu_begin()` does conceptually:

```
 kernel_fpu_begin()
   1. disable preemption / bottom halves  (so nobody else uses FPU on this CPU)
   2. if the current task's user FPU state is live in registers:
         XSAVE it into task->thread.fpu   (so user state is preserved)
   3. mark the CPU "in kernel FPU use"
   -> now YOU may clobber XMM/YMM freely
 kernel_fpu_end()
   1. clear the marker
   2. (user state is lazily reloaded on return to user mode)
   3. re-enable preemption
```
Rules inside the section: **no sleeping, no long loops** (you have disabled preemption), keep it short. The files that do this are compiled with *different* flags than the rest of the kernel; look at the `Makefile` in `arch/x86/crypto/`, `lib/raid6/`, or the amdgpu `dml` directory for `CFLAGS_xxx.o += -msse2` and `CFLAGS_REMOVE_xxx.o += -mgeneral-regs-only` patterns.

- ARM64 equivalent: `kernel_neon_begin()` / `kernel_neon_end()`.
- Other archs have their own (`enable_kernel_altivec()` on PowerPC, etc.).

### 3.4 What to do instead of float

| Need | Kernel technique |
|---|---|
| Ratios, percentages | integer math with scaling: `(used * 100) / total` (watch overflow, use `mul_u64_u64_div_u64()`) |
| Fractional values | **fixed-point** (e.g., Q16.16): store `value * 65536` in a `u32`/`s32`. See `include/linux/fixp-arith.h`. |
| Time | `jiffies`, `ktime_t` (nanoseconds in `s64`), `msecs_to_jiffies()` |
| Scaling by a fraction | multiply then shift: `(x * mult) >> shift` (the pattern used by clocksource code) |
| Square root | `int_sqrt()`, `int_sqrt64()` |
| Report fractional values to user space | print integer and fractional parts separately: `"%u.%03u"` |
| Real ML/DSP math | do it in user space; the kernel exports data |

**Fixed-point worked example (Q16.16):**

```c
/* Q16.16: 16 integer bits, 16 fractional bits. 1.0 == 0x00010000 */
typedef s32 q16_16;

#define Q16_ONE        (1 << 16)
#define INT_TO_Q16(i)  ((q16_16)((i) << 16))
#define Q16_TO_INT(q)  ((q) >> 16)

static inline q16_16 q16_mul(q16_16 a, q16_16 b)
{
	return (q16_16)(((s64)a * (s64)b) >> 16);   /* widen to avoid overflow */
}

static inline q16_16 q16_div(q16_16 a, q16_16 b)
{
	return (q16_16)(div_s64((s64)a << 16, b));   /* div_s64: safe on 32-bit arch */
}

/* 3.25 * 2.5 = 8.125 */
q16_16 x = q16_mul(INT_TO_Q16(3) + Q16_ONE / 4, INT_TO_Q16(2) + Q16_ONE / 2);
pr_info("result = %d.%03d\n", Q16_TO_INT(x),
        (int)(((x & 0xFFFF) * 1000) >> 16));   /* prints 8.125 */
```

### 3.5 Related trap: 64-bit division

On 32-bit architectures `a / b` with 64-bit `a` calls `__udivdi3` from `libgcc`, which the kernel does not link. The linker will fail with *undefined reference to `__udivdi3`*. Use:

```c
#include <linux/math64.h>

u64 q   = div_u64(dividend64, divisor32);            /* 64 / 32 -> 64 */
u64 q2  = div64_u64(dividend64, divisor64);          /* 64 / 64 -> 64 */
u32 rem;
u64 q3  = div_u64_rem(dividend64, divisor32, &rem);  /* quotient and remainder */
/* legacy: do_div(n, base): n becomes the quotient, returns the remainder */
```
Even on 64-bit hosts, writing portable code with these helpers is the convention.

### 3.6 Rust

- Rust's `f32`/`f64` types exist in `core`, but the Rust-for-Linux build configures `core` **without float formatting** (`no_fp_fmt_parse`) and compiles for a target spec with SIMD/FP registers disabled (the kernel's Rust target flags mirror `-mno-sse`, `-mgeneral-regs-only`). Do not use floats in kernel Rust. The `kernel` crate offers no FP abstractions.
- Use integer types, `checked_*`/`wrapping_*`/`saturating_*` operations, and `u64::div_ceil`-style helpers. For 64-bit division on 32-bit targets, the kernel crate wraps the C helpers.

```rust
// Fixed-point in Rust (no floats). Q16.16 newtype.
#[derive(Clone, Copy)]
struct Q16(i32);

impl Q16 {
    const ONE: Q16 = Q16(1 << 16);
    fn from_int(i: i16) -> Q16 { Q16((i as i32) << 16) }
    fn mul(self, o: Q16) -> Q16 {
        Q16((((self.0 as i64) * (o.0 as i64)) >> 16) as i32)   // widen first
    }
    fn to_int(self) -> i32 { self.0 >> 16 }
}
```

### 3.7 Summary

```
 Why FP is forbidden by default
   +-- FPU state is NOT saved on kernel entry (performance)
   +-- user FP registers are live during syscalls/IRQs (correctness)
   +-- IRQ/NMI context cannot safely use FPU
   +-- no libm / libgcc helpers linked
 How to use it anyway:   kernel_fpu_begin()/end()  (short, non-sleeping, special CFLAGS)
 How to avoid it:        integers, fixed-point, scaling, user-space computation
```

---

## 4. Variable Length Arrays

> **Table row:** *Variable Length Arrays | Prohibited in kernel code | Stack overflow and security*

### 4.1 What a VLA is

```c
void f(size_t n)
{
	char buf[n];        /* VLA: size decided at RUN TIME, allocated on the stack */
	memset(buf, 0, n);
}
```
The compiler emits code that subtracts `n` (rounded) from the stack pointer at runtime. Unlike `char buf[64]`, **the frame size is not known at compile time.**

### 4.2 Why they are banned

```
 Kernel stack (16 KiB, x86_64) - not growable, no automatic overflow protection
 (without VMAP_STACK a guard page does not exist; with it, overflow = double fault)

   high  +--------------------+
         | pt_regs            |  ~168 bytes
         | syscall entry      |
         | vfs_write          |
         | ext4_...           |
         | your_function      |  <-- frame size should be known at build time
         | VLA char buf[n]    |  <-- n from user => attacker picks how deep we go
         |                    |
         | ...unused...       |
   low   +--------------------+  <-- end of stack; below = other memory / guard page
```

1. **Stack overflow.** `n` can derive from user input. A huge `n` moves the stack pointer arbitrarily far down, **past the end of the 16 KiB stack**, possibly into unrelated memory (or a guard page that traps).
2. **Stack clash / jump over guard page.** Even with a guard page, a VLA can compute an address *beyond* the guard page and skip it, then write into whatever is mapped below (another task's stack, `thread_info`, etc.). This is the classic "stack clash" attack.
3. **Unbounded, unauditable stack usage.** Static analysis (`-Wframe-larger-than`, `scripts/checkstack.pl`, `objtool`) can compute fixed frame sizes; VLAs defeat that.
4. **Code quality.** VLAs generate worse code (dynamic frame, frame pointer required, stack protector complications), and `sizeof` on them is evaluated at runtime.
5. **Bugs in the wild.** Hardening efforts (Kees Cook et al.) found that many "VLAs" had effectively constant bounds, and several were real overflows. The kernel was made VLA-free (build enforces `-Wvla`, completed around v4.20).

### 4.3 Look-alikes that are NOT forbidden

```c
char a[64];                       /* fixed: OK */
char b[CONFIG_FOO_BUF];           /* constant expression: OK */
char c[sizeof(struct foo) * 4];   /* constant: OK */

struct msg {
	u32 len;
	u8  data[];                   /* FLEXIBLE ARRAY MEMBER: NOT a VLA */
};                                /* size known only at allocation time (heap), not on the stack */
```
The compiler can fold `ARRAY_SIZE(x)` etc. into constants. If the "variable" is a `const` local, GCC may still treat it as a VLA in C (unlike C++); use `enum` or `#define`.

### 4.4 Correct alternatives

```c
/* 1. Small, bounded: fixed-size buffer + explicit check */
#define MAX_NAME 64
static int copy_name(const char __user *uname, size_t len)
{
	char name[MAX_NAME];

	if (len >= sizeof(name))
		return -EINVAL;
	if (copy_from_user(name, uname, len))
		return -EFAULT;
	name[len] = '\0';
	return 0;
}

/* 2. Size depends on input: allocate from the heap, with overflow-safe math */
struct msg *m = kmalloc(struct_size(m, data, n), GFP_KERNEL);   /* sizeof(*m)+n*sizeof(m->data[0]) w/ overflow check */
if (!m)
	return -ENOMEM;
/* ... */
kfree(m);

/* 3. Scope-based cleanup (modern, include/linux/cleanup.h) */
char *buf __free(kfree) = kmalloc(n, GFP_KERNEL);
if (!buf)
	return -ENOMEM;
/* buf is kfree()d automatically on every return path */

/* 4. Compile-time maximum with a runtime check, then stack array of max size */
BUILD_BUG_ON(MAX_ITEMS * sizeof(struct item) > 256);   /* guard the stack cost at build time */
struct item tmp[MAX_ITEMS];
if (n > MAX_ITEMS)
	return -E2BIG;

/* 5. Flexible array + counted_by (bounds hardening, UBSAN/FORTIFY aware) */
struct list { u32 count; struct item items[] __counted_by(count); };
```

Decision tree:

```
 Need a buffer whose size depends on a runtime value?
   |
   +-- Is there a small, justified upper bound (<= ~256 bytes)?
   |       YES -> fixed array of the max size + runtime bound check (+ BUILD_BUG_ON)
   |       NO  -> heap: kmalloc/kvmalloc with struct_size()/array_size()
   |
   +-- Called from atomic context?  -> GFP_ATOMIC (can fail!) or preallocate
   +-- Might be large (> a page)?   -> kvmalloc() (falls back to vmalloc)
```

### 4.5 Rust

Rust has **no VLAs** in safe code: array lengths are const generics or `usize` constants; slices are fat pointers to already-allocated memory.

```rust
// Fixed-size stack array: length is a compile-time constant
let mut buf = [0u8; 64];

// Runtime-sized data goes on the heap, with *fallible* allocation:
let mut v: KVec<u8> = KVec::with_capacity(n, GFP_KERNEL)?;   // returns Err(ENOMEM) on failure
v.extend_from_slice(src, GFP_KERNEL)?;

// Copy from user space into a runtime-sized heap buffer
let data: KVec<u8> = reader.read_all(GFP_KERNEL)?;            // via kernel::uaccess
```
The "unbounded stack growth from input" bug class simply cannot be written. (Deep recursion still can; see section 7.)

### 4.6 Summary

| Aspect | VLA | Fixed array | Heap (`kmalloc`) |
|---|---|---|---|
| Size known at build time | no | yes | no |
| Stack cost auditable | no | yes | yes (pointer only) |
| Attacker-controlled depth | **yes** | no | no |
| Can fail gracefully | no (crashes) | n/a | yes (`NULL`) |

---

## 5. No libc

> **Table row:** *Standard library | Cannot depend on libc | Kernel runs independently*

### 5.1 The rule

You cannot `#include <stdio.h>`, `<stdlib.h>`, `<string.h>` (the libc one), `<math.h>`, `<pthread.h>`, and you cannot call `printf`, `malloc`, `qsort`, `fopen`, `strtol`, `pthread_mutex_lock`, `time`, etc.

### 5.2 Why: libc is built on the kernel

```
 DEPENDENCY DIRECTION (it cannot be reversed)

   your program --> libc --> system calls --> KERNEL --> hardware
                      ^                          |
                      |                          |
                      +---- libc needs the kernel to exist; the kernel
                            cannot call back into something that
                            needs the kernel to already be running.

 What libc functions secretly require:
   malloc  -> brk()/mmap() syscalls      (the kernel IS the page provider)
   printf  -> write() syscall + stdio buffers + locale + malloc
   fopen   -> open() syscall + VFS       (the kernel IS the VFS)
   pthread -> clone()/futex() syscalls   (the kernel IS the scheduler)
   errno   -> thread-local storage       (kernel has its own conventions)
   signal  -> kernel signal delivery
```
Additional reasons:

- **Boot order.** The kernel is the first code running after the bootloader; no dynamic linker, no process, no `main()`.
- **Context rules.** libc assumes process context and may sleep, take locks, use TLS, FP registers, SSE-optimized `memcpy`... none safe in IRQ context.
- **Licensing, size, determinism.** libc is large and has implicit global state (locale, stdio buffers, `errno`).
- **Security/hardening.** The kernel's string/memory functions have hardening (FORTIFY, bounds checks) and arch-specific implementations that do not use SIMD.

### 5.3 What the kernel provides instead (cheat table)

| libc | Kernel equivalent | Notes |
|---|---|---|
| `printf` | `printk` / `pr_info`, `pr_err`, `dev_info(dev, ...)`, `seq_printf` | `%pS`, `%pK`, `%p` extensions; no `%f` |
| `snprintf` | `scnprintf()` (returns bytes actually written) | `sysfs_emit()` for sysfs show handlers |
| `malloc/free` | `kmalloc/kfree`, `kzalloc`, `kvmalloc`, `vmalloc`, `kmem_cache_*` | take **GFP flags** |
| `memcpy/memset/memmove/memcmp` | same names, kernel implementation | arch-optimized, no SIMD |
| `strcpy`, `strncpy` | **`strscpy()`** (preferred) | `strcpy` and `strncpy` are deprecated for safety |
| `strlen` | `strlen`, `strnlen` | |
| `atoi`, `strtol` | `kstrtoint()`, `kstrtol()`, `kstrtouint()`, ... | return `0` / `-errno`; reject trailing garbage |
| `qsort`, `bsearch` | `sort()`, `list_sort()`, `bsearch()` | `<linux/sort.h>` |
| `FILE *`, `fopen` | `struct file`, `filp_open` (rare), VFS ops; usually *don't* touch files from kernel | |
| `pthread_mutex_t` | `struct mutex`, `spinlock_t`, `rwlock_t`, `rw_semaphore`, ... | context-dependent (section 11) |
| `time()` | `ktime_get_real_seconds()`, `ktime_get()`, `jiffies` | |
| `sleep()` | `msleep()` (can sleep), `mdelay()` / `udelay()` (busy wait) | |
| `assert` | `BUG_ON`, `WARN_ON`, `WARN_ON_ONCE`, `BUILD_BUG_ON`, `static_assert` | prefer `WARN`; `BUG` is for unrecoverable |
| `errno` | **return negative errno** (`-ENOMEM`) | |
| `min/max` macros | `min()`, `max()`, `clamp()`, `min_t(type, a, b)` | type-checked |
| linked lists (BSD queue) | `struct list_head`, `hlist`, `llist` | intrusive; `list_for_each_entry` |
| hash map / tree | `rbtree`, `xarray`, `idr`, `hashtable.h`, `maple tree` | |
| `ARRAY_SIZE` | `ARRAY_SIZE(x)` | with type check against pointers |
| `offsetof/containerof` | `offsetof`, `container_of()` | |
| `rand()` | `get_random_u32()`, `get_random_bytes()` | CSPRNG-backed |
| `getenv`, `atexit` | none | |

### 5.4 Intrusive data structures: the kernel's replacement for generic containers

C has no templates, so the kernel embeds list nodes **inside** your struct and uses `container_of()` to get back to the owner:

```
   struct my_item {                      memory layout of one item
       int  id;                          +-------------------+
       char name[16];                    | id                |  offset 0
       struct list_head node;  ------->  | name[16]          |  offset 4
       void *private;                    | node.next | .prev |  offset 24   <-- list linkage
   };                                    | private           |
                                         +-------------------+

   list head ---> [item A].node ---> [item B].node ---> [item C].node ---> (back to head)
        ^                                                                       |
        +-----------------------------------------------------------------------+

   Given a pointer to `node`, container_of() subtracts offsetof(struct my_item, node)
   to recover the pointer to the enclosing struct my_item.
```

```c
#include <linux/list.h>
#include <linux/slab.h>

struct my_item {
	int id;
	struct list_head node;
};

static LIST_HEAD(my_list);       /* statically initialized empty list */

static int add_item(int id)
{
	struct my_item *it = kzalloc(sizeof(*it), GFP_KERNEL);
	if (!it)
		return -ENOMEM;
	it->id = id;
	list_add_tail(&it->node, &my_list);   /* needs external locking if shared! */
	return 0;
}

static void remove_all(void)
{
	struct my_item *it, *tmp;
	list_for_each_entry_safe(it, tmp, &my_list, node) {   /* _safe: allows deleting current */
		list_del(&it->node);
		kfree(it);
	}
}
```

`container_of` (simplified from `include/linux/container_of.h`):

```c
#define container_of(ptr, type, member) ({                          \
	void *__mptr = (void *)(ptr);                                   \
	static_assert(__same_type(*(ptr), ((type *)0)->member) ||       \
		      __same_type(*(ptr), void),                        \
		      "pointer type mismatch in container_of()");       \
	((type *)(__mptr - offsetof(type, member))); })
```
Note the use of **`void *` arithmetic** (a GNU extension where `sizeof(void) == 1`), a convention libc-style ISO C forbids but the kernel relies on.

### 5.5 Safe string handling (a libc replacement story)

```c
char dst[16];

strcpy(dst, src);            /* NEVER: no bound */
strncpy(dst, src, sizeof(dst));  /* DEPRECATED: may not NUL-terminate; pads with zeros (slow) */

ssize_t n = strscpy(dst, src, sizeof(dst));  /* ALWAYS NUL-terminates; returns -E2BIG on truncation */
if (n < 0)
	return -ENAMETOOLONG;

/* Formatting */
int len = scnprintf(buf, sizeof(buf), "%s:%d", name, id);   /* returns chars written, never > size-1 */
```

### 5.6 Rust

Rust kernel code is `#![no_std]`: only `core` is available, plus a kernel-customized subset of `alloc` (moved into the `kernel` crate as `kernel::alloc`, with *fallible* allocation and GFP flags). There is no `std`: no `std::fs`, `std::thread`, `std::collections::HashMap`, `println!`.

| C | Rust-for-Linux |
|---|---|
| `printk(KERN_INFO ...)` | `pr_info!("x = {}\n", x)` |
| `kmalloc` / `kfree` | `KBox::new(x, GFP_KERNEL)?`, drop frees automatically |
| `kvmalloc` array | `KVec::with_capacity(n, GFP_KERNEL)?`, `KVVec` |
| `struct mutex` | `kernel::sync::Mutex<T>` (+ `new_mutex!`) |
| `struct list_head` | `kernel::list::List` (intrusive, `unsafe` internally) |
| refcount (`kref`) | `kernel::sync::Arc<T>` |
| `copy_from_user` | `kernel::uaccess::UserSlice` / `UserSliceReader` |
| `-errno` return | `Result<T, Error>` and `?` operator |
| strings | `CStr`, `CString`, `str`, `fmt::Arguments` |

```rust
use kernel::prelude::*;

pub fn demo() -> Result {
    pr_info!("starting\n");                      // like pr_info()
    let b = KBox::new(42u32, GFP_KERNEL)?;       // returns Err(ENOMEM) if allocation fails
    pr_info!("b = {}\n", *b);
    Ok(())                                       // b is freed here automatically (Drop)
}
```

---

## 6. Dynamic allocation

> **Table row:** *Dynamic allocation | Kernel allocation APIs | Allocation context and memory management*

### 6.1 The core insight: *where you are* decides *how you may allocate*

The kernel cannot just "ask for memory". Getting memory might require:

- **reclaiming** other memory (writing dirty pages to disk, shrinking caches);
- **sleeping** while that happens;
- **calling into filesystems or block drivers** to do the writeback.

If you are in an interrupt handler or holding a spinlock, you **cannot sleep**. If you are inside the filesystem code that holds a lock the writeback path also needs, calling back into the filesystem **deadlocks**. So the allocation call carries a *permission slip*: **GFP flags** ("get free pages").

```
 kmalloc(size, GFP_xxx)
                 |
                 +--> tells the allocator WHAT IT IS ALLOWED TO DO to find memory

 +-------------------------------------------------------------------------+
 | GFP_KERNEL   may sleep, may reclaim, may start I/O, may call FS         |
 |              -> normal process context, no locks held that reclaim needs|
 +-------------------------------------------------------------------------+
 | GFP_ATOMIC   must NOT sleep; may use emergency reserves; can fail often |
 |              -> interrupt handlers, softirq, spinlocks held             |
 +-------------------------------------------------------------------------+
 | GFP_NOWAIT   no sleep, no reserves; fail quickly, silently              |
 +-------------------------------------------------------------------------+
 | GFP_NOIO     may sleep/reclaim but must NOT start block I/O             |
 |              -> storage drivers, block layer (avoid I/O recursion)      |
 +-------------------------------------------------------------------------+
 | GFP_NOFS     may sleep/do I/O but must NOT re-enter filesystems         |
 |              -> inside filesystem code (avoid FS recursion deadlock)    |
 +-------------------------------------------------------------------------+
 | GFP_USER / GFP_HIGHUSER_MOVABLE   memory for user space, accounted      |
 | GFP_DMA / GFP_DMA32                memory reachable by limited-DMA HW    |
 | GFP_KERNEL_ACCOUNT                 charge the allocation to the cgroup  |
 +-------------------------------------------------------------------------+
 Modifiers: __GFP_ZERO (zero it), __GFP_NOWARN (no failure splat),
            __GFP_RETRY_MAYFAIL, __GFP_NORETRY, __GFP_NOFAIL (never fail: use sparingly)
```

Choosing the flag:

```
 Can the code sleep here?  (process context, no spinlock, no IRQs-off, no RCU read lock)
   |
   +-- YES --> inside filesystem code that must not recurse? -> GFP_NOFS
   |           inside block/storage I/O path?                -> GFP_NOIO
   |           else                                          -> GFP_KERNEL
   |
   +-- NO  --> can you preallocate earlier (probe(), open())? -> DO THAT
               otherwise                                       -> GFP_ATOMIC  (handle NULL!)

 Modern preferred way for FS/IO paths: scope APIs
     unsigned int flags = memalloc_nofs_save();   ... use GFP_KERNEL inside ...
     memalloc_nofs_restore(flags);
```

### 6.2 The allocator family

```
 +--------------------+----------------------+------------------+-----------------------+
 | API                | Memory               | Size             | Use                   |
 +--------------------+----------------------+------------------+-----------------------+
 | kmalloc/kzalloc    | phys. contiguous,    | bytes, up to a   | small/medium objects, |
 | kcalloc/kmalloc_   | direct map, DMA-able | few MiB          | default choice        |
 | array              |                      |                  |                       |
 +--------------------+----------------------+------------------+-----------------------+
 | kvmalloc/kvzalloc  | try kmalloc, fall    | any              | arrays whose size may |
 | (kvfree)           | back to vmalloc      |                  | grow; not for DMA     |
 +--------------------+----------------------+------------------+-----------------------+
 | vmalloc/vzalloc    | virtually contiguous | any              | big buffers, module   |
 | (vfree)            | only (not DMA-able)  |                  | tables                |
 +--------------------+----------------------+------------------+-----------------------+
 | kmem_cache_create/ | slab cache of fixed  | sizeof(object)   | many same-size objects|
 | kmem_cache_alloc   | size objects         |                  | (e.g., inodes, skbs)  |
 +--------------------+----------------------+------------------+-----------------------+
 | alloc_pages/       | whole pages (buddy)  | 2^order pages    | page-granular, DMA,   |
 | __get_free_pages   |                      |                  | page tables           |
 +--------------------+----------------------+------------------+-----------------------+
 | mempool_create     | guaranteed minimum   | fixed            | I/O paths that must   |
 |                    | reserve              |                  | make forward progress |
 +--------------------+----------------------+------------------+-----------------------+
 | devm_kzalloc       | freed automatically  | bytes            | drivers: tied to the  |
 |                    | when device unbinds  |                  | device lifetime       |
 +--------------------+----------------------+------------------+-----------------------+
 | per-CPU alloc_     | one copy per CPU     | sizeof(type)     | counters, stats       |
 | percpu             |                      |                  |                       |
 +--------------------+----------------------+------------------+-----------------------+
```

### 6.3 Why not just `malloc`?

| Problem | `malloc` | kernel allocator |
|---|---|---|
| Context awareness (atomic vs process) | none | GFP flags |
| Physical contiguity (DMA) | none (virtual only) | `kmalloc`, `dma_alloc_coherent` |
| Needs a syscall to grow | yes | the kernel *is* the provider |
| Small-object speed | general heap | per-CPU slab freelists, no lock on fast path |
| Memory accounting (cgroups) | n/a | `__GFP_ACCOUNT` |
| Debuggability | valgrind | KASAN, SLUB debug, kmemleak, KFENCE |
| Overcommit / OOM | lazy, kill later | explicit failure returned, caller must handle |

**Allocation failure is a normal event.** `malloc` on Linux user space rarely returns `NULL`; kernel `kmalloc` regularly does, especially with `GFP_ATOMIC`. Every call site must handle it:

```c
struct foo *p = kzalloc(sizeof(*p), GFP_KERNEL);
if (!p)
	return -ENOMEM;       /* convention: propagate the error up */
```

### 6.4 Idioms

```c
/* sizeof(*p) rather than sizeof(struct foo): stays correct if p's type changes */
p = kmalloc(sizeof(*p), GFP_KERNEL);

/* Arrays: overflow-checked. NEVER write kmalloc(n * sizeof(*p), ...) with untrusted n */
p = kmalloc_array(n, sizeof(*p), GFP_KERNEL);        /* returns NULL on multiplication overflow */
p = kcalloc(n, sizeof(*p), GFP_KERNEL);              /* + zeroed */

/* Struct with trailing flexible array */
s = kzalloc(struct_size(s, items, n), GFP_KERNEL);   /* overflow-safe */

/* Resizing */
new = krealloc(old, new_size, GFP_KERNEL);           /* if it fails, old is STILL VALID */

/* kfree(NULL) is fine; kvfree() frees either kmalloc or vmalloc memory */
kfree(p);
p = NULL;                                            /* avoid dangling pointer if reused */

/* Cleanup with goto: the kernel's error-handling idiom */
int foo_probe(struct device *dev)
{
	struct foo *f;
	int ret;

	f = kzalloc(sizeof(*f), GFP_KERNEL);
	if (!f)
		return -ENOMEM;

	f->buf = kmalloc(4096, GFP_KERNEL);
	if (!f->buf) {
		ret = -ENOMEM;
		goto err_free_f;
	}

	ret = foo_hw_init(f);
	if (ret)
		goto err_free_buf;

	return 0;

err_free_buf:                 /* unwind in REVERSE order of acquisition */
	kfree(f->buf);
err_free_f:
	kfree(f);
	return ret;
}
```

### 6.5 Slab caches: when you create *many* objects of one type

```
   kmem_cache "my_obj"  (object size 128 B)
   +-----------------------------------------------------------+
   |  per-CPU freelist:  obj -> obj -> obj -> NULL   (no locks)  |
   +----------------------+------------------------------------+
                          | empty? refill from:
                          v
   +-----------------------------------------------------------+
   |  partial slabs (pages carved into 128 B slots, some free)   |
   +----------------------+------------------------------------+
                          | none? ask buddy allocator for a page
                          v
   +-----------------------------------------------------------+
   |  new slab page: [obj][obj][obj][obj]...[obj]  (32 per 4KiB) |
   +-----------------------------------------------------------+
   Advantages: no per-object header overhead, cache-hot reuse,
               constructor support, hardening (freelist randomization),
               exact object counts in /proc/slabinfo.
```

```c
static struct kmem_cache *my_cache;

static int __init mod_init(void)
{
	my_cache = kmem_cache_create("my_obj", sizeof(struct my_obj), 0,
				     SLAB_HWCACHE_ALIGN | SLAB_ACCOUNT, NULL);
	if (!my_cache)
		return -ENOMEM;
	return 0;
}

struct my_obj *o = kmem_cache_zalloc(my_cache, GFP_KERNEL);
...
kmem_cache_free(my_cache, o);
...
kmem_cache_destroy(my_cache);   /* all objects must have been freed first */
```

### 6.6 Lifetime and ownership (where most real bugs live)

```
  use-after-free         free-then-use     kfree(p); ... p->x = 1;       <-- KASAN catches
  double free            kfree(p); kfree(p);                              <-- SLUB debug/KASAN
  leak                   forgot kfree on an error path                    <-- kmemleak
  uninitialized use      kmalloc (not kzalloc) and read a field           <-- KMSAN, -ftrivial-auto-var-init
  info leak              kmalloc'd buffer with padding copied to user     <-- use kzalloc
```
Conventions that reduce these: `kzalloc` by default, `devm_*` for device-lifetime memory, `kref`/`refcount_t` for shared objects, goto-unwind, `__free(kfree)` scope cleanup, RCU for read-mostly shared data.

### 6.7 Rust

Rust's ownership model makes allocation lifetime a compile-time property, and the kernel's allocators are *fallible*: no `Box::new` that aborts, but one that returns `Result`.

```rust
use kernel::prelude::*;
use kernel::alloc::flags::*;

struct Foo { id: u32, buf: KVec<u8> }

fn make_foo(id: u32) -> Result<KBox<Foo>> {
    let mut buf = KVec::with_capacity(4096, GFP_KERNEL)?;  // Err(ENOMEM) on failure
    buf.push(0xAA, GFP_KERNEL)?;                           // push may need to grow -> may fail
    KBox::new(Foo { id, buf }, GFP_KERNEL)                 // returns Result<KBox<Foo>, AllocError>
}   // on any early return `?`, previously acquired values are dropped (freed) automatically

fn caller() -> Result {
    let foo = make_foo(1)?;     // no goto-unwind needed
    pr_info!("id={}\n", foo.id);
    Ok(())                      // foo (and its buf) freed here
}
```

What Rust removes: use-after-free, double free, leaks on error paths (RAII `Drop`), uninitialized reads. What it does **not** remove: choosing the wrong GFP flag (allocating with `GFP_KERNEL` inside a spinlock is still a logic bug, though `might_sleep` debugging and some abstractions catch it).

---

## 7. Recursion and the kernel stack

> **Table row:** *Recursion | Avoid unrestricted recursion | Limited kernel stack*

### 7.1 The numbers

| Arch | Typical `THREAD_SIZE` (task stack) | Notes |
|---|---|---|
| x86_64 | **16 KiB** (since 3.15; was 8 KiB) | `CONFIG_VMAP_STACK` puts it in vmalloc space with guard pages |
| x86 (32-bit) | 8 KiB (4 KiB option historically) | much tighter |
| arm64 | 16 KiB | vmap stacks supported |
| riscv64 | 16 KiB | |

The user-space main thread typically has 8 MiB that grows on demand. The kernel stack is **~500x smaller and cannot grow**.

### 7.2 Layout of one task's kernel stack

```
 One kernel stack per thread (task_struct->stack), x86_64, CONFIG_VMAP_STACK=y

   task_struct (separate slab object; thread_info is embedded in it)
        |
        | ->stack
        v
 high  +------------------------------+ <- stack base + THREAD_SIZE (16 KiB)
 addr  | struct pt_regs              |  user registers saved on syscall/interrupt entry
       +------------------------------+
       | entry frames                |  do_syscall_64, ...
       | vfs_write                   |
       | ext4_file_write_iter        |   <- stack grows DOWNWARD with each call
       | ...                         |
       | your_function               |
       |   locals, saved regs        |
       | ....                        |
       | (free space)                |
       +------------------------------+
       | STACK_END_MAGIC (0x57AC6E9D)|  canary written at the lowest address
 low   +------------------------------+
 addr  | GUARD PAGE (unmapped)       |  touching it -> page fault -> double fault -> oops
       +------------------------------+
```

Interrupts do not run on the task stack when they arrive from kernel mode; x86_64 and arm64 switch to per-CPU IRQ stacks (16 KiB on x86_64), and special exceptions use IST stacks:

```
 per-CPU:  [ task stack of the currently running task ]
           [ hard IRQ stack  ]  <- device interrupts
           [ soft IRQ stack  ]  <- softirqs (on some archs/configs)
           [ IST stacks      ]  <- NMI, double fault, machine check, debug (x86_64 only)
```

### 7.3 Why recursion is dangerous here

Stack usage = (depth of recursion) x (frame size). In user space, 8 MiB / 64 B frames = ~130,000 calls. In the kernel:

```
 16 KiB total
 - ~1 KiB  pt_regs + entry overhead
 - ~3-6 KiB   already used by VFS -> filesystem -> block -> driver call chains (stackable FS, RAID, dm, loop...)
 ---------------------------------------------------------------
 = maybe 8-10 KiB left in a *bad* path.

 A recursive function with a 100-byte frame therefore survives only ~80-100 levels.
 If depth depends on data (tree height, user-provided nesting, symlink chain,
 network encapsulation depth) an attacker can pick the depth => stack overflow => crash/exploit.
```

Overflow consequences:

- **With vmap stacks:** guard page -> double fault -> kernel oops (denial of service).
- **Without:** silent corruption of whatever lies below the stack (historically `thread_info`, giving privilege-escalation primitives).

### 7.4 Real kernel defences against deep nesting

The kernel does recurse in a few places, but each is *explicitly bounded*:

| Subsystem | Bound |
|---|---|
| symlink resolution | `MAXSYMLINKS` = 40 total, plus nesting limit 8 (`LOOKUP` recursion) |
| stacked filesystems (overlayfs, ecryptfs) | `FILESYSTEM_MAX_STACK_DEPTH` = 2 |
| networking transmit recursion (tunnels, bridges) | `dev_xmit_recursion` limit (~8) with per-CPU counter |
| device mapper / md stacking | explicit stack depth rules, bio redirection through queues instead of recursion (`generic_make_request` turns recursion into iteration) |
| BPF tail calls | limit 33 (`MAX_TAIL_CALL_CNT`) and BPF stack 512 B |
| `printk` | per-CPU nesting counter (recursion buffer limit 3-4) |
| `kernel/trace` recursion protection | `trace_recursion` bits per context (`ftrace_test_recursion_trylock`) |

**General technique: convert recursion to iteration + explicit (heap or bounded) stack, or use a work queue.**

### 7.5 Worked example: tree traversal, recursive vs iterative

```c
struct node { struct node *left, *right; int val; };

/* BAD in the kernel: depth = tree height = attacker/data dependent */
static void walk_recursive(struct node *n, void (*fn)(int))
{
	if (!n) return;
	walk_recursive(n->left, fn);
	fn(n->val);
	walk_recursive(n->right, fn);
}

/* GOOD option A: parent pointers, no stack (like rb_next() in lib/rbtree.c) */
struct node2 { struct node2 *left, *right, *parent; int val; };

static struct node2 *leftmost(struct node2 *n)
{
	while (n->left) n = n->left;
	return n;
}
static struct node2 *next_inorder(struct node2 *n)
{
	if (n->right)
		return leftmost(n->right);
	while (n->parent && n == n->parent->right)    /* climb while we are a right child */
		n = n->parent;
	return n->parent;
}
static void walk_iter(struct node2 *root, void (*fn)(int))
{
	for (struct node2 *n = root ? leftmost(root) : NULL; n; n = next_inorder(n))
		fn(n->val);
}

/* GOOD option B: explicit bounded stack, fails safely */
#define MAX_DEPTH 64
static int walk_bounded(struct node *root, void (*fn)(int))
{
	struct node *stack[MAX_DEPTH];       /* 512 bytes on the stack: bounded and auditable */
	int sp = 0;
	struct node *n = root;

	while (n || sp) {
		while (n) {
			if (sp == MAX_DEPTH)
				return -E2BIG;           /* depth exceeded: fail, don't crash */
			stack[sp++] = n;
			n = n->left;
		}
		n = stack[--sp];
		fn(n->val);
		n = n->right;
	}
	return 0;
}
```
Self-balancing trees (`rbtree`, `maple tree`) have height O(log n), so even their recursive-style code would be bounded; the kernel still prefers iterative implementations.

### 7.6 Tail recursion is not a guarantee

C compilers *may* turn tail calls into jumps at `-O2`, but the C standard never promises it. With `-fstack-protector`, KASAN stack instrumentation, sanitizers, or `-O0` debugging builds, the optimization disappears. **Do not rely on it for correctness.**

### 7.7 Measuring and limiting stack use

```
 Build time:
   -Wframe-larger-than=2048 (CONFIG_FRAME_WARN)     per-function warning
   scripts/checkstack.pl  (make checkstack)          list largest frames from objdump
   objtool / -fstack-usage                           call-graph-based analysis
 Run time:
   CONFIG_DEBUG_STACK_USAGE  -> /proc/<pid>/stack high-water, "stack used" in oops
   CONFIG_STACKPROTECTOR_STRONG -> canary
   CONFIG_VMAP_STACK         -> guard pages
   ftrace function graph + stack tracer: echo 1 > /proc/sys/kernel/stack_tracer_enabled
                                          cat /sys/kernel/tracing/stack_trace
 Large locals:  struct foo big[256] on the stack is also a bug -> kmalloc it.
```

### 7.8 Rust

- Rust offers **no guaranteed tail-call elimination** either. Recursion has the same stack-depth hazard.
- Rust adds *stack probes* concerns: the kernel build disables user-space stack-probe machinery (`-Cno-stack-check`/target features) because the kernel stack is not growable.
- Prefer iterators and explicit loops. Intrusive structures (`kernel::rbtree::RBTree`, `kernel::list::List`) are iterative.
- Large arrays on the stack are just as dangerous: `let big = [0u8; 8192];` consumes half your stack. Allocate with `KVec`/`KBox`.
- Panics in kernel Rust (`unwrap()` on `None`, out-of-bounds index, arithmetic overflow with overflow checks on) call the kernel's panic handler, which ends in `BUG()`. Write **non-panicking** code: use `get()`, `checked_*`, and `?`.

```rust
// iterative traversal with bounded explicit stack, fallible
fn walk(root: Option<&Node>, mut f: impl FnMut(i32)) -> Result {
    let mut stack: KVec<&Node> = KVec::new();
    let mut cur = root;
    loop {
        while let Some(n) = cur {
            stack.push(n, GFP_KERNEL)?;          // heap-backed: stack frame stays small
            cur = n.left.as_deref();
        }
        let Some(n) = stack.pop() else { break };
        f(n.val);
        cur = n.right.as_deref();
    }
    Ok(())
}
```

---

## 8. Pointer arithmetic

> **Table row:** *Pointer arithmetic | Requires careful validation | Memory safety*

### 8.1 Pointers in the kernel: there are really several kinds

```
 Same 64-bit number type, DIFFERENT MEANINGS:

  +-----------------------+---------------------------------------------------------+
  | kernel virtual ptr    | valid in kernel space; may point to direct map, vmalloc, |
  |                       | stack, module... Dereference directly (if valid).        |
  +-----------------------+---------------------------------------------------------+
  | user virtual ptr      | `void __user *`  - valid only in the *current process's* |
  |                       | address space; may be unmapped, swapped out, malicious,  |
  |                       | or changed by another thread. NEVER dereference directly.|
  +-----------------------+---------------------------------------------------------+
  | physical address      | `phys_addr_t` - an integer, not a pointer. Needs         |
  |                       | ioremap()/phys_to_virt() before access.                  |
  +-----------------------+---------------------------------------------------------+
  | DMA/bus address       | `dma_addr_t` - what the DEVICE sees (may differ via IOMMU)|
  +-----------------------+---------------------------------------------------------+
  | I/O memory ptr        | `void __iomem *` - MMIO; use readl()/writel(), not *p     |
  +-----------------------+---------------------------------------------------------+
  | per-CPU ptr           | `__percpu` - an offset; use this_cpu_ptr()/per_cpu_ptr()  |
  +-----------------------+---------------------------------------------------------+
  | RCU-protected ptr     | `__rcu` - use rcu_dereference() / rcu_assign_pointer()    |
  +-----------------------+---------------------------------------------------------+
  | ERR_PTR-encoded value | pointer that is secretly a negative errno                 |
  +-----------------------+---------------------------------------------------------+
```
These are tracked by **sparse** address-space attributes (`make C=1`): `__user`, `__kernel`, `__iomem`, `__percpu`, `__rcu`. They have no effect on code generation but turn category errors into warnings.

### 8.2 Hazards of pointer arithmetic

```
 buf = kmalloc(100)       ptr = buf + 100   (one-past-end: legal to form, illegal to deref)

   buf                                   buf+100
    |                                       |
    v                                       v
    +---------------------------------------+---------------------+
    | 100 allocated bytes                   | NEIGHBOR OBJECT     |
    +---------------------------------------+---------------------+
                                             ^
                          buf[100] or *(buf+100): out of bounds -> corrupts neighbor
```

| Hazard | Example | Defence |
|---|---|---|
| Off-by-one / out-of-bounds | `p[n]` where valid range is `0..n-1` | bounds checks, `array_size()`, KASAN, UBSAN-bounds, `__counted_by` |
| Integer overflow in size calc | `kmalloc(count * size)` wraps to small value | `kmalloc_array`, `size_mul()`, `check_mul_overflow()` |
| Pointer + user-controlled offset | `base + user_off` | validate `user_off < len` **first**, use `array_index_nospec()` |
| Signed/unsigned confusion | `int len` negative -> huge `size_t` | use unsigned for sizes; check `len < 0` |
| Wrong-type arithmetic | `(char*)p + n` vs `p + n` on `struct *` | be explicit; pointer arithmetic scales by element size |
| Dereferencing user pointer | `*uptr` | `copy_from_user`, `get_user` |
| Time-of-check/time-of-use | check `*uptr`, later reread | copy once into kernel memory, then validate the copy |
| Misaligned access | cast `u8*` to `u32*` on ARM | `get_unaligned_le32()`, `memcpy` |
| Use after free | pointer outlives object | ownership discipline, refcounts, RCU, KASAN |
| Spectre-v1 speculation | out-of-bounds read under mispredicted branch | `array_index_nospec()` |
| Pointer comparison across objects | relational compare of unrelated pointers | avoid; only compare within one array |
| `NULL`/error confusion | treating `ERR_PTR(-ENOMEM)` as valid | `IS_ERR()`, `PTR_ERR()` |

### 8.3 `void *` arithmetic and `container_of`

GNU C allows `void *p; p + n` to advance by `n` bytes. The kernel uses it routinely (but be aware: it is non-ISO).

```c
void *base = page_address(page);
void *end  = base + PAGE_SIZE;                    /* GNU: byte arithmetic on void* */

struct hdr *h  = base;
u8 *payload    = (u8 *)(h + 1);                   /* just past the header struct */
```

### 8.4 User pointers: the biggest memory-safety boundary

```
 USER SPACE                                   KERNEL SPACE
 +-----------------+       syscall args       +---------------------------------+
 | char buf[256]   |  ---(ptr, len)---------> | long my_write(const char __user *ubuf, size_t len)
 | (any bytes)     |                          |   1. validate len
 +-----------------+                          |   2. copy_from_user(kbuf, ubuf, len)
                                              |        |  - checks the range is user-space (access_ok)
 Hazards:                                     |        |  - may FAULT and sleep (page in)
  * ubuf may be NULL, kernel address,         |        |  - uses STAC/CLAC (SMAP) to allow access
    unmapped, or a mmap of a slow file        |        |  - handles faults via exception table
  * another thread can change the data        |        v   returns number of bytes NOT copied
    while you read it (TOCTOU)                |   3. now operate only on kbuf (a private copy)
  * CPU features: SMEP/SMAP forbid the        +---------------------------------+
    kernel from executing/accessing user
    pages unless explicitly allowed
```

```c
static ssize_t my_write(struct file *f, const char __user *ubuf,
			size_t len, loff_t *off)
{
	char kbuf[64];

	if (len == 0 || len >= sizeof(kbuf))
		return -EINVAL;
	if (copy_from_user(kbuf, ubuf, len))       /* nonzero => fault */
		return -EFAULT;
	kbuf[len] = '\0';

	/* Prefer: simple_write_to_buffer(), kstrtoint_from_user(), memdup_user() */
	...
	return len;
}

/* Fixed-size scalar */
int val;
if (get_user(val, (int __user *)uptr))
	return -EFAULT;
if (put_user(result, (int __user *)uptr))
	return -EFAULT;

/* Allocate+copy in one step */
void *p = memdup_user(ubuf, len);       /* returns ERR_PTR on failure */
if (IS_ERR(p))
	return PTR_ERR(p);
```
Never: `*(int *)ubuf`, `strcpy(kbuf, ubuf)`, `memcpy(kbuf, ubuf, n)`.

### 8.5 Error pointers: `ERR_PTR` / `IS_ERR` / `PTR_ERR`

Kernel virtual addresses in the last 4095 values of the address space are never valid, so functions returning pointers can encode `-errno` there:

```
 0x0000...                         valid pointers                          0xFFFF...FFFF
 |------------------------------- (kernel/user addresses) ----------------|=====|
                                                                          ^     ^
                                                          (unsigned long)-4095  -1
                                                          [ -MAX_ERRNO .. -1 ] = ERR_PTR(-errno)

   ERR_PTR(-ENOMEM) == (void *)-12      IS_ERR(p) is true if p >= (unsigned long)-4095
```
```c
struct clk *clk = clk_get(dev, "bus");
if (IS_ERR(clk))
	return PTR_ERR(clk);          /* convert back to int errno */
/* Do NOT test with `if (!clk)` — ERR_PTR is non-NULL! */
```

### 8.6 Spectre v1 and `array_index_nospec`

```c
if (idx >= ARRAY_SIZE(table))
	return -EINVAL;
idx = array_index_nospec(idx, ARRAY_SIZE(table));   /* clamps idx even under speculation */
val = table[idx];
```

### 8.7 Overflow-safe size math (`include/linux/overflow.h`)

```c
size_t bytes;
if (check_mul_overflow(n, sizeof(*p), &bytes))
	return -EOVERFLOW;

size_t total = size_add(sizeof(*hdr), size_mul(n, sizeof(*item)));  /* saturates to SIZE_MAX */
p = kmalloc(total, GFP_KERNEL);   /* kmalloc(SIZE_MAX) simply fails */
```

### 8.8 Alignment and unaligned access

```c
#include <linux/unaligned.h>       /* (<asm/unaligned.h> in older trees) */
u32 v = get_unaligned_le32(ptr);   /* safe on any arch for packed network/disk headers */
put_unaligned_be16(x, ptr);
/* NEVER: *(u32 *)(u8buf + 1) on strict-alignment CPUs (ARMv5, MIPS, SPARC...) -> fault */
```

### 8.9 Rust

Rust's pointer model is split, with references being the safe default:

```
 &T / &mut T      : always valid, aligned, non-aliasing guarantees checked by the compiler
 *const T/*mut T  : raw pointers, arithmetic via .add() / .offset() / .byte_add(), deref needs `unsafe`
 slices &[T]      : pointer+length, indexing is bounds-checked
 NonNull<T>       : non-null raw pointer (used inside abstractions)
 UserPtr/UserSlice: user-space addresses (cannot be dereferenced; only copied through)
```
```rust
use kernel::uaccess::UserSlice;

fn write(buf: UserSlice) -> Result<usize> {
    let mut kbuf = [0u8; 64];
    let len = buf.len().min(kbuf.len());
    let mut reader = buf.reader();
    reader.read_slice(&mut kbuf[..len])?;       // fault -> Err(EFAULT), no UB
    // kbuf is now private kernel data
    Ok(len)
}

// Raw pointer arithmetic needs unsafe and a SAFETY justification
fn nth(base: *const u32, len: usize, i: usize) -> Option<u32> {
    if i >= len { return None; }
    // SAFETY: caller guarantees `base` points to `len` valid, aligned u32s and i < len.
    Some(unsafe { *base.add(i) })
}
```
Bounds: `slice[i]` panics if out of range (which in the kernel means a crash); use `slice.get(i)` returning `Option`. Rust prevents: dangling references, aliasing violations, out-of-bounds safe indexing, use-after-free. The `unsafe` blocks are where kernel Rust still needs the same C-style care, and the project requires `// SAFETY:` comments (enforced by `clippy::undocumented_unsafe_blocks`).

---

## 9. Integer types

> **Table row:** *Integer types | Prefer appropriate fixed-width kernel types | Portability and predictable layouts*

### 9.1 Why `int`/`long` are not good enough

Sizes of C's basic types depend on the **data model** of the ABI:

```
 +------------------+--------+--------+--------+---------+---------+
 | Type             | ILP32  | LP64   | LLP64  | Notes                              |
 |                  | (32-bit| (Linux | (Windows 64)                                 |
 |                  |  Linux)| 64-bit)|        |                                    |
 +------------------+--------+--------+--------+---------+---------+
 | char             |   8    |   8    |   8    | signedness varies by arch; kernel: unsigned |
 | short            |  16    |  16    |  16    |                                    |
 | int              |  32    |  32    |  32    |                                    |
 | long             |  32    |  **64**|  32    | <-- differs between 32/64-bit Linux|
 | long long        |  64    |  64    |  64    |                                    |
 | pointer          |  32    |  64    |  64    |                                    |
 | size_t           |  32    |  64    |  64    |                                    |
 +------------------+--------+--------+--------+------------------------------------+
```
Linux guarantees `sizeof(long) == sizeof(void *)` on every supported arch, and the kernel code relies on it (e.g., storing pointers in `unsigned long`).

A structure shared with hardware, a file system, a network protocol, or user space **must not** have members whose size changes between builds.

### 9.2 The kernel type families

```
 Fixed width, internal kernel use  (<linux/types.h>):
     u8  u16  u32  u64       unsigned 8/16/32/64
     s8  s16  s32  s64       signed

 Fixed width, EXPORTED to user space (uapi headers; no kernel-only types allowed):
     __u8  __u16  __u32  __u64   __s8 ... __s64
     __aligned_u64 (forces 8-byte alignment even on i386)

 Endianness-annotated  (checked by sparse):
     __le16 __le32 __le64         little-endian on-wire/on-disk
     __be16 __be32 __be64         big-endian (network byte order)
     __sum16 __wsum               checksums
     conversions: cpu_to_le32(x), le32_to_cpu(x), cpu_to_be16(x), be16_to_cpu(x),
                  htonl()/ntohl() (network code), get_unaligned_le32()

 Semantic types (describe WHAT it is, size follows the arch):
     size_t / ssize_t       sizes and byte counts / counts-or-error
     off_t, loff_t          file offsets (loff_t is always 64-bit)
     pid_t, uid_t, gid_t    ids (use kuid_t/kgid_t inside kernel for namespaces)
     phys_addr_t            physical address (32 or 64 bit; CONFIG_PHYS_ADDR_T_64BIT)
     dma_addr_t             device-visible address
     resource_size_t        size of a resource
     gfp_t                  allocation flags
     ktime_t                s64 nanoseconds
     atomic_t / atomic64_t / atomic_long_t / refcount_t
     uintptr_t / unsigned long   integer large enough to hold a pointer
     bool                   C99 _Bool (true/false); don't use int as a boolean
     pgoff_t, sector_t, blkcnt_t, ...
```

### 9.3 Practical rules

```c
/* 1. Use u8/u16/u32/u64 for register/field widths that matter */
struct hw_desc {
	__le32 addr_lo;
	__le32 addr_hi;
	__le16 len;
	__le16 flags;
};
/* 2. Use size_t for sizes, ssize_t for "size or negative errno" */
static ssize_t foo_read(struct file *f, char __user *buf, size_t len, loff_t *off);

/* 3. Use int for return codes, status (0 / -errno) */
int do_thing(void);

/* 4. Use unsigned long for flags, bitmaps, pointer-sized values */
unsigned long flags;               /* spin_lock_irqsave */
DECLARE_BITMAP(mask, 128);

/* 5. Use bool for booleans */
static bool is_ready(const struct foo *f) { return f->state == READY; }

/* 6. Always convert endianness at the hardware/wire boundary */
u32 len = le32_to_cpu(desc->len_le);       /* no-op on LE CPUs, bswap on BE */
desc->len_le = cpu_to_le32(len);

/* 7. Printing: use the format specs that match the type */
pr_info("%zu bytes at %pa (%llu)\n", len, &phys, (unsigned long long)v);
/*   %zu size_t    %zd ssize_t   %pa phys_addr_t*   %pad dma_addr_t*
     %llu u64 (cast to unsigned long long)      %pS symbol    %px raw pointer (debug only) */
```

### 9.4 Common integer bugs

```
 1. Signed/unsigned comparison:
        int len = -1;  if (len < sizeof(buf)) ... // len converted to huge size_t; the test is FALSE... or TRUE depending

 2. Truncation:
        u16 count = n;            // n = 70000 -> 4464 silently
        u32 off = (u32)file_pos;  // 64-bit loff_t truncated

 3. Overflow in size calculation:
        kmalloc(n * sizeof(x))    // wraps; allocate small, write large -> heap overflow

 4. Shift problems:
        1 << 31                   // UB on signed int; use 1U << 31 or BIT(31), BIT_ULL(40), GENMASK()
        x >> 32 on 32-bit type    // UB if shift >= width

 5. Promotion surprises:
        u8 a = 200, b = 100;  if (a + b > 255)  // computed in int -> true (300); expected wrap?

 6. Division:
        u64 / u32 on 32-bit arch  // link error __udivdi3 -> use div_u64()
        INT_MIN / -1              // overflow/trap

 7. Sign extension:
        s8 c = 0x80; u32 x = c;   // 0xFFFFFF80
        (plain char is unsigned in kernel builds, signed in many userspace ABIs)

 8. Endianness:
        reading a __le32 field as native u32 on big-endian host
```
Helpers: `BIT()`, `BIT_ULL()`, `GENMASK()`, `FIELD_PREP()/FIELD_GET()` (`<linux/bitfield.h>`), `min_t()`, `clamp_t()`, `check_*_overflow()`, `array_size()`, `DIV_ROUND_UP()`, `ALIGN()`, `upper_32_bits()`, `lower_32_bits()`.

```c
#include <linux/bitfield.h>
#define CTRL_ENABLE   BIT(0)
#define CTRL_MODE     GENMASK(5, 2)

u32 ctrl = FIELD_PREP(CTRL_MODE, 3) | CTRL_ENABLE;   /* build register value */
u32 mode = FIELD_GET(CTRL_MODE, ctrl);               /* extract field */
```

### 9.5 Signed overflow in kernel C

The kernel builds with signed-integer wraparound semantics (`-fwrapv`/`-fno-strict-overflow`), so the optimizer does not "assume overflow never happens". **That does not make overflow acceptable:** it is still a logic bug, `UBSAN` can report it, and recent hardening work (`-fsanitize=*-overflow` experiments, `overflow.h`) pushes toward explicit checks.

### 9.6 Rust

Rust's integer types are fixed-width by name (`u8..u128`, `i8..i128`, `usize`, `isize`), and C interop uses `core::ffi` / `kernel::ffi` (`c_int`, `c_long`, `c_char`...).

```rust
use kernel::prelude::*;

// arithmetic: be explicit
let a: u32 = 4_000_000_000;
let b = a.checked_add(500_000_000);          // None on overflow
let c = a.wrapping_add(500_000_000);         // wrap explicitly
let d = a.saturating_add(500_000_000);       // clamp
// Plain `a + b` -> in kernel Rust, overflow behaviour is configurable
// (CONFIG_RUST_OVERFLOW_CHECKS: panic/BUG when enabled, wrap when disabled): avoid relying on either.

// conversions never silent:
let n: usize = len_u32 as usize;             // widening ok
let m: u16 = u16::try_from(big)?;            // fallible narrowing -> Err instead of truncation

// endianness at the boundary
let v = u32::from_le_bytes(bytes);           // bytes: [u8; 4]
let out = v.to_be_bytes();

// bit manipulation
const CTRL_ENABLE: u32 = 1 << 0;
```
Rust eliminates implicit narrowing/sign conversions, which kills bug classes 1, 2, 5, 7 from the list above at compile time. Overflow (3) and endianness (8) still require discipline, though newtype wrappers (`Le32`) help.

---

## 10. Structure layout

> **Table row:** *Structure layout | Pay attention to alignment and padding | Hardware and ABI compatibility*

### 10.1 What the compiler does to your struct

Each member must sit at an address aligned to its natural alignment (usually its size). The compiler inserts **padding** to achieve this, and pads the tail so arrays of the struct stay aligned.

```c
struct bad {
	u8  a;      /* 1 byte  */
	u64 b;      /* 8 bytes, needs 8-byte alignment */
	u8  c;      /* 1 byte  */
	u32 d;      /* 4 bytes, needs 4-byte alignment */
};
```
```
 offset:  0   1         8        16  17      20       24
          +---+---------+---------+---+-------+--------+
 BAD      | a |.padding.|    b    | c |.pad...|   d    |   sizeof = 24
          +---+---------+---------+---+-------+--------+
              ^ 7 bytes lost       ^ 3 bytes lost       => 10 bytes (42%) wasted

 struct good { u64 b; u32 d; u8 a; u8 c; };

 offset:  0                 8        12  13  14      16
          +-----------------+--------+---+---+-------+
 GOOD     |        b        |   d    | a | c |.pad...|     sizeof = 16
          +-----------------+--------+---+---+-------+
```
Rule of thumb: **sort members from largest to smallest** (unless you are deliberately grouping by access pattern or matching a hardware layout). Use `pahole -C struct_name vmlinux` to see holes:

```
$ pahole -C bad vmlinux
struct bad {
	u8      a;               /*     0     1 */
	/* XXX 7 bytes hole, try to pack */
	u64     b;               /*     8     8 */
	u8      c;               /*    16     1 */
	/* XXX 3 bytes hole, try to pack */
	u32     d;               /*    20     4 */
	/* size: 24, cachelines: 1, members: 4 */
	/* sum members: 14, holes: 2, sum holes: 10 */
};
```

### 10.2 Why layout matters (five different "customers")

```
                              struct foo
                                  |
   +-------------+----------------+-----------------+----------------+
   |             |                |                 |                |
 HARDWARE     USER SPACE       DISK / WIRE       OTHER CPUs       THE CACHE
 (DMA descr.  (ioctl structs,  (filesystem        (false sharing)  (hot/cold
  registers)   syscall args)    on-disk format,                    field grouping)
                                network headers)
 must match   must NEVER      must match         must not share   keep fields used
 bit-for-bit  change          bit-for-bit,       a cache line     together in one
              (stable ABI)    endianness fixed   if written by    64 B line
                                                 different CPUs
```

### 10.3 Controlling layout

```c
/* Exact packing (no padding). Beware: members may be misaligned => use get_unaligned_*()
 * and don't take pointers to packed members. Use for wire/disk formats. */
struct __packed eth_like {
	u8   dst[6];
	u8   src[6];
	__be16 proto;
};

/* Force alignment */
struct foo { u64 x; } __aligned(16);
struct bar { int a; } ____cacheline_aligned;                 /* start on a cache-line boundary */
struct baz { ... } ____cacheline_aligned_in_smp;             /* only on SMP builds */

/* Compile-time layout assertions: the cheapest bug-preventer */
static_assert(sizeof(struct hw_desc) == 16);
static_assert(offsetof(struct hw_desc, flags) == 14);
BUILD_BUG_ON(sizeof(struct uapi_msg) % 8 != 0);

/* Hardware register blocks: be explicit with fixed widths and endianness */
struct nic_regs {
	__le32 ctrl;      /* 0x00 */
	__le32 status;    /* 0x04 */
	__le64 ring_base; /* 0x08 */
	u8     rsvd[0x30];
};
static_assert(sizeof(struct nic_regs) == 0x40);
```

### 10.4 The ABI problem: user-visible structs

Structures in `include/uapi/` are a **promise forever** ("we do not break userspace"). Rules:

```
 1. Use only __u8/__u16/__u32/__u64 and __le/__be types: no int/long/size_t/pointers.
 2. Make the size a multiple of 8; add EXPLICIT padding fields:  __u32 pad;  (and require zero)
 3. Use __aligned_u64 for 64-bit members (see below).
 4. Pointers from user space are passed as __u64 and cast: u64_to_user_ptr().
 5. Add new fields only at the END, with a size/version field, and check unknown bits = 0.
 6. Reject non-zero padding/reserved fields (otherwise you can never use them later).
```

**Compat trap:** i386 aligns `u64` to 4 bytes; x86_64 aligns it to 8 bytes. A 32-bit process on a 64-bit kernel passes a differently-laid-out struct:

```
 struct s { __u32 a; __u64 b; };

 x86_64:                              i386 (32-bit user process on 64-bit kernel):
  0       4       8                    0       4
  +-------+-------+---------------+    +-------+---------------+
  |   a   |  pad  |      b        |    |   a   |      b        |
  +-------+-------+---------------+    +-------+---------------+
  sizeof = 16                          sizeof = 12   <-- DIFFERENT ABI!

 Fix: declare  __aligned_u64 b;   (forces 8-byte alignment everywhere), or add explicit
      __u32 pad;  before b. Otherwise compat_ioctl() translation code is required.
```

### 10.5 Padding leaks and uninitialized memory

```c
struct reply {
	u8  type;      /* 1 byte; 3 bytes of padding follow */
	u32 value;
};

static long my_ioctl(...)
{
	struct reply r;             /* stack garbage in padding!      */
	r.type = 1;
	r.value = 42;
	copy_to_user(uptr, &r, sizeof(r));   /* LEAKS 3 bytes of kernel stack to user space */
}
```
Fixes: `struct reply r = {};` (zero-init usually zeroes padding for `= {}` in GNU C practice, but the C standard does not strictly guarantee padding zeroing for all forms, so use `memset(&r, 0, sizeof(r))` where it matters), declare explicit pad fields, `kzalloc`. Hardening: `CONFIG_INIT_STACK_ALL_ZERO` (`-ftrivial-auto-var-init=zero`), `KMSAN` for detection.

### 10.6 Cache lines and false sharing

```
 CPU 0 writes counter_a                      CPU 1 writes counter_b
 (same 64-byte cache line!)

   +----------------------------------------------------------+
   | counter_a (8B) | counter_b (8B) | ... 48 more bytes ...   |   one cache line
   +----------------------------------------------------------+
        ^                    ^
     CPU0 core  <-- cache line ping-pongs between cores on every write (MESI invalidations)

 FIX: put them on separate lines, or use per-CPU variables:

   struct stats {
       u64 a ____cacheline_aligned_in_smp;
       u64 b ____cacheline_aligned_in_smp;
   };
   DEFINE_PER_CPU(u64, hits);    this_cpu_inc(hits);
```
Group **hot** read-mostly fields together at the start of the struct and write-heavy fields on their own line (`__cacheline_group_begin()` annotations exist in newer trees; `pahole` shows cacheline boundaries). Structure ordering is also randomized under `CONFIG_RANDSTRUCT` for some structs, so **never depend on field order** unless it is hardware/ABI layout (`__no_randomize_layout`).

### 10.7 Bitfields: avoid for hardware and wire formats

C leaves bitfield ordering and straddling implementation-defined (and endian-dependent). The kernel uses **masks and shifts** (`GENMASK`, `FIELD_GET`) for registers and headers instead of `struct { u32 a:3, b:5; }`.

### 10.8 Rust

```rust
// Default Rust layout is UNSPECIFIED: the compiler may reorder fields to minimize padding
struct Plain { a: u8, b: u64, c: u8, d: u32 }      // size likely 16, order not guaranteed

// For hardware / C / user ABI: demand C layout
#[repr(C)]
struct HwDesc {
    addr_lo: u32,
    addr_hi: u32,
    len: u16,
    flags: u16,
    _pad: u32,
}
const _: () = assert!(core::mem::size_of::<HwDesc>() == 16);        // compile-time check
const _: () = assert!(core::mem::offset_of!(HwDesc, flags) == 10);

#[repr(C, packed)]  struct WireHdr { dst: [u8; 6], src: [u8; 6], proto: u16 }  // refs to packed fields are restricted
#[repr(C, align(64))] struct CacheAligned(u64);                      // like ____cacheline_aligned
#[repr(transparent)]  struct Handle(u32);                            // same ABI as u32
```
- Types shared with C are generated by **bindgen** into `kernel::bindings` (`#[repr(C)]` automatically), so layout is derived from the real C headers and cannot drift.
- Zeroing: `core::mem::zeroed()` is `unsafe`; the kernel crate offers `Zeroable`/`pin_init::zeroed()` for types where all-zeros is valid. Uninitialized padding can still leak if you copy raw bytes of a struct to user space: serialize field by field or use the `AsBytes`/`FromBytes` traits (`kernel::transmute`), which only allow types with no padding.

---

## 11. Concurrency

> **Table row:** *Concurrency | Use kernel synchronization primitives | Prevent race conditions*

### 11.1 Sources of concurrency in the kernel

```
 CPU 0                CPU 1                CPU 2              (true parallelism)
 +----------+         +----------+         +----------+
 | task A   |         | task B   |         | IRQ      |  all can touch the SAME kernel data
 | (syscall)|         | (kthread)|         | handler  |
 +----------+         +----------+         +----------+
      ^  interrupted by            preempted by
      |  softirq / hardirq          higher-priority task (CONFIG_PREEMPT)
      |  even on a UNIPROCESSOR  -> concurrency exists with 1 CPU too
```
Five kinds: SMP parallelism, kernel preemption, hardware interrupts, softirqs/tasklets/timers, and sleeping (voluntary scheduling while holding data in an inconsistent state).

### 11.2 The classic race

```c
static int counter;
void inc(void) { counter++; }      /* NOT atomic: load, add, store */

 CPU0: load counter (5)        CPU1: load counter (5)
 CPU0: add 1  -> 6             CPU1: add 1  -> 6
 CPU0: store 6                 CPU1: store 6        => counter == 6, expected 7  (lost update)
```
Also the compiler may reorder, duplicate or fuse loads/stores of non-atomic data ("load tearing", "store tearing"), so even a plain flag read in a loop may be hoisted out. Hence `READ_ONCE()` / `WRITE_ONCE()`.

### 11.3 Primitive chooser

```
                         Is the data accessed from IRQ/softirq/atomic context?
                              |                                  |
                           NO (process ctx only)            YES (or lock held in atomic ctx)
                              |                                  |
              Critical section may SLEEP?                  Short, non-sleeping only
               |                    |                              |
              YES                  NO                  spin_lock_irqsave() / spin_lock_bh()
               |                    |                  raw_spinlock_t (PREEMPT_RT truly spins)
        struct mutex          spinlock_t (short)       atomic_t / bit ops / per-CPU / RCU
        rw_semaphore          or atomic / RCU
        completion / wait queue / semaphore (rare)
```

| Primitive | Sleeps? | Use for | Notes |
|---|---|---|---|
| `spinlock_t` | no (busy-waits; on PREEMPT_RT becomes sleeping lock) | short critical sections, any context | disables preemption; if also taken in IRQ, use `_irqsave` |
| `raw_spinlock_t` | no | scheduler/IRQ core, true spin on RT | rarely needed in drivers |
| `struct mutex` | **yes** | longer sections in process ctx | owner must unlock; no IRQ use; debug-checked by lockdep |
| `rw_semaphore` | yes | many readers / few writers, sleepable | |
| `rwlock_t` | no | readers/writers, short | writers can starve; usually prefer RCU/spinlock |
| `seqlock_t` / `seqcount_t` | no | small read-mostly data (e.g., time), retry on writer | readers never block writers; data must be copyable |
| **RCU** | readers: no sleep (classic) | read-mostly pointers/lists | readers lock-free; writers copy-update, defer free until grace period |
| `atomic_t`, `atomic64_t`, `refcount_t` | no | counters, flags, reference counts | `refcount_t` saturates/WARNs on overflow |
| bit ops `set_bit`, `test_and_set_bit` | no | bit flags | atomic |
| per-CPU vars | no | stats/counters | `this_cpu_inc()`; disable preemption when needed |
| `completion` | yes | wait for event | |
| `wait_queue_head_t` | yes | wait for condition | `wait_event()` |
| `local_irq_save()` | no | CPU-local protection only | doesn't protect against other CPUs! |
| `preempt_disable()` | no | per-CPU sequence | |

### 11.4 Spinlock rules (sleeping while holding one = bug)

```
 spin_lock(&l);                      /* preemption disabled; other CPUs spin */
   kmalloc(.., GFP_KERNEL);          /* BUG: may sleep -> "sleeping function called from invalid context" */
   copy_from_user(...);              /* BUG: may fault & sleep */
   mutex_lock(&m);                   /* BUG: may sleep */
   msleep(10);                       /* BUG */
 spin_unlock(&l);

 Shared with an interrupt handler?  Then process code must block the IRQ on THIS CPU, or
 the IRQ handler could interrupt it and spin forever on the same lock (self-deadlock):

 task context:  spin_lock(&l);   <-- IRQ arrives here
 IRQ handler:   spin_lock(&l);   <-- spins forever: lock holder is the interrupted code

 => task context must use  spin_lock_irqsave(&l, flags) ... spin_unlock_irqrestore(&l, flags)
    (or _bh variant for softirq-shared data)
```

### 11.5 Lock ordering and deadlock

```
 Thread 1:  lock(A); lock(B);        Thread 2:  lock(B); lock(A);       ===> AB-BA DEADLOCK

   T1 holds A --waits--> B (held by T2)
   T2 holds B --waits--> A (held by T1)

 Rule: define a global lock hierarchy and always acquire in the same order (document it
 in comments, e.g. "i_mutex -> mmap_lock"). lockdep verifies this at run time:
   CONFIG_PROVE_LOCKING, CONFIG_DEBUG_ATOMIC_SLEEP, CONFIG_LOCKDEP
   -> prints the dependency cycle the first time a violating order is ever observed (no actual deadlock needed)
```

### 11.6 Memory ordering in one picture

```
 CPU 0                           CPU 1
 data = 42;                      while (!READ_ONCE(ready)) cpu_relax();
 smp_wmb();   (or WRITE_ONCE     smp_rmb();
 ready = 1;    with release)     use(data);     // guaranteed to see 42

 Without barriers, CPUs and compilers may reorder: CPU1 may see ready==1 but data==0.

 Modern idiom (clearer):
   smp_store_release(&ready, 1);        |   if (smp_load_acquire(&ready)) use(data);
 Locks include the required barriers on acquire/release.
 Documentation: tools/memory-model/ (Linux-Kernel Memory Model), Documentation/memory-barriers.txt
```

### 11.7 Code: a driver with proper locking

```c
struct counter_dev {
	spinlock_t   lock;          /* protects total, last_ts: used in IRQ and process ctx */
	u64          total;
	ktime_t      last_ts;
	struct mutex cfg_lock;      /* protects config: only process context, may sleep */
	struct config cfg;
};

static irqreturn_t cdev_irq(int irq, void *data)
{
	struct counter_dev *d = data;
	unsigned long flags;

	spin_lock_irqsave(&d->lock, flags);          /* IRQ handlers: _irqsave is the safe default */
	d->total++;
	d->last_ts = ktime_get();
	spin_unlock_irqrestore(&d->lock, flags);
	return IRQ_HANDLED;
}

static u64 cdev_read_total(struct counter_dev *d)
{
	unsigned long flags;
	u64 v;

	spin_lock_irqsave(&d->lock, flags);          /* process ctx shared with IRQ */
	v = d->total;
	spin_unlock_irqrestore(&d->lock, flags);
	return v;
}

static int cdev_set_cfg(struct counter_dev *d, const struct config *c)
{
	int ret;

	mutex_lock(&d->cfg_lock);                    /* may sleep: fine here */
	ret = hw_apply_config(d, c);                 /* may sleep (I2C, etc.) */
	if (!ret)
		d->cfg = *c;
	mutex_unlock(&d->cfg_lock);
	return ret;
}

/* Modern scope-based locking (cleanup.h): auto-unlock on every exit path */
static int cdev_set_cfg2(struct counter_dev *d, const struct config *c)
{
	guard(mutex)(&d->cfg_lock);
	return hw_apply_config(d, c);
}
```

RCU read-mostly pointer:

```c
struct conf { int a, b; struct rcu_head rcu; };
static struct conf __rcu *gconf;
static DEFINE_SPINLOCK(conf_lock);     /* serialises WRITERS */

int reader(void)
{
	int v;
	rcu_read_lock();
	struct conf *c = rcu_dereference(gconf);        /* never use gconf directly */
	v = c ? c->a : -1;
	rcu_read_unlock();                               /* c must not be used after this */
	return v;
}

int update(int a, int b)
{
	struct conf *n = kmalloc(sizeof(*n), GFP_KERNEL), *old;
	if (!n)
		return -ENOMEM;
	n->a = a; n->b = b;
	spin_lock(&conf_lock);
	old = rcu_dereference_protected(gconf, lockdep_is_held(&conf_lock));
	rcu_assign_pointer(gconf, n);                    /* publish with release semantics */
	spin_unlock(&conf_lock);
	if (old)
		kfree_rcu(old, rcu);                         /* free after all existing readers finish */
	return 0;
}
```
```
 RCU timeline (grace period):
   Reader R1: |--rcu_read_lock---------rcu_read_unlock|
   Reader R2:        |--lock----unlock|
   Writer:   assign new ptr ---------[ wait for grace period ]--> free old
                                      ^ all readers that could have seen `old` have finished
   New readers after the assign see only `new`.
```

### 11.8 Rust

Rust turns many locking mistakes into compile errors: data is **owned by the lock**, you can only reach it through the guard, and `Send`/`Sync` traits prevent unsynchronized sharing between threads.

```rust
use kernel::prelude::*;
use kernel::sync::{new_mutex, new_spinlock, Arc, Mutex, SpinLock};

#[pin_data]
struct Counter {
    #[pin] total: SpinLock<u64>,          // data lives INSIDE the lock
    #[pin] cfg: Mutex<Config>,
}

impl Counter {
    fn new() -> Result<Arc<Self>> {
        Arc::pin_init(
            pin_init!(Counter {
                total <- new_spinlock!(0, "Counter::total"),   // pinned in place: locks can't move
                cfg <- new_mutex!(Config::default(), "Counter::cfg"),
            }),
            GFP_KERNEL,
        )
    }

    fn hit(&self) {
        let mut g = self.total.lock();    // guard; spinlock held
        *g += 1;
    }                                      // guard dropped here -> unlocked, even on early return/`?`

    fn set_cfg(&self, c: Config) -> Result {
        let mut g = self.cfg.lock();       // may sleep (Mutex)
        *g = c;
        Ok(())
    }
}
// You cannot access `total` without holding the lock: there is no field-level back door.
// Forgetting to unlock is impossible (RAII). Sharing &Counter across threads requires Sync,
// satisfied only because the interior is behind locks.
```
What Rust does *not* automatically solve: **deadlock/ordering**, sleeping in atomic context (partially mitigated through `might_sleep` checks and lockdep integration), and RCU/memory-ordering subtleties inside `unsafe` abstractions. Atomics use `core::sync::atomic` / kernel `Atomic<T>` wrappers with explicit `Ordering`.

---

## 12. Inline assembly

> **Table row:** *Inline assembly | Architecture/compiler-specific | Hardware-level operations*

### 12.1 Why the kernel needs assembly (and why it is discouraged)

C cannot express: privileged instructions (`cli`, `sti`, `hlt`, `wrmsr`, `rdmsr`, `mov cr3`, `lgdt`, `lidt`), I/O port access (`in`/`out`), memory barriers and atomics beyond the language, context-switch register juggling, CPUID, cache/TLB maintenance, entry/exit trampolines, and exact instruction sequences for speculation mitigations.

Costs: **non-portable** (x86 asm will not build on arm64), compiler-specific syntax (GCC extended asm; Clang supports it), error-prone constraints, invisible to the optimizer and sanitizers. Convention: put asm in `arch/*/` or small wrapper functions/macros in `asm/` headers, expose a **portable C API**, and prefer compiler builtins/intrinsics or existing helpers first.

```
  portable driver code ----> readl()/writel(), local_irq_save(), smp_mb(), cpu_relax()
                                     |
                      (per-arch implementation in arch/*/include/asm/)
                                     v
        x86: asm volatile("pause")   arm64: asm volatile("yield")   riscv: "pause" / fence ...
```

### 12.2 GCC extended asm anatomy

```
 asm volatile ( "template"       : outputs       : inputs        : clobbers   : goto-labels );
                  |                 |               |               |             |
         instruction text    "=r"(var) etc.   "r"(expr), "i"(imm)  "memory",   asm goto
         with %0 %1 ...                                            "cc", "rax"
```
| Piece | Meaning |
|---|---|
| `volatile` | do not delete or reorder relative to other volatiles even if outputs unused (side-effects exist) |
| Constraint `"r"` | any general register; `"m"` memory operand; `"i"` immediate; `"a"` = RAX, `"d"` = RDX (x86); `"=r"` write-only output; `"+r"` read-write |
| Clobber `"memory"` | asm may read/write arbitrary memory -> compiler must not cache memory values across it (a **compiler barrier**) |
| Clobber `"cc"` | flags register changed |
| Named regs | `"rax"`, `"rcx"`... = registers you modify beyond declared outputs |

```c
/* Compiler barrier: no instruction emitted, but compiler may not reorder memory ops across it */
#define barrier() __asm__ __volatile__("" : : : "memory")

/* x86: read the time-stamp counter */
static __always_inline u64 my_rdtsc(void)
{
	u32 lo, hi;
	asm volatile("rdtsc" : "=a"(lo), "=d"(hi));      /* EDX:EAX */
	return ((u64)hi << 32) | lo;
}

/* x86: atomic increment (like atomic_inc) */
static inline void my_atomic_inc(int *v)
{
	asm volatile("lock; incl %0"
		     : "+m"(*v)       /* read-write memory operand */
		     :                /* no pure inputs */
		     : "memory", "cc");
}

/* x86 CPU relax in spin loops */
static inline void my_cpu_relax(void) { asm volatile("pause" ::: "memory"); }

/* Read control register (privileged) */
static inline unsigned long read_cr2(void)
{
	unsigned long v;
	asm volatile("mov %%cr2, %0" : "=r"(v));
	return v;
}
```
Common errors: forgetting `"memory"`/`"cc"` clobbers, wrong constraint (compiler picks a register you assumed untouched), missing `volatile`, assuming operand sizes (`%k0`, `%q0` modifiers), writing to an input.

### 12.3 Advanced kernel uses

```
 asm goto            : branch to a C label from asm; basis of STATIC KEYS / jump labels
                       (zero-cost "if (feature)" checks patched at runtime to nop or jmp)
 ALTERNATIVE(...)    : at boot, patch instruction sequences depending on CPU features
                       (e.g., use `clac/stac` only if SMAP exists, retpoline vs lfence)
 exception tables    : _ASM_EXTABLE(label, fixup): if the instruction faults (user access),
                       jump to fixup code instead of oopsing (copy_from_user, get_user, rdmsr_safe)
 inline in .S files  : entry_64.S, head_64.S (whole functions in assembly)
 objtool             : build-time validator of stack/frame/unwind metadata for asm
```

```
 Static key (jump label) at runtime:

   source:   if (static_branch_unlikely(&my_key)) slow_path();

   key OFF:  ...  nop (5 bytes)  ...        <- zero overhead on the hot path
   key ON :  ...  jmp slow_path  ...        <- kernel text is live-patched (text_poke) on static_branch_enable()
```

### 12.4 Rules and conventions

- Put it in `arch/<arch>/` or in `asm/` headers; guard with `#ifdef CONFIG_X86`; give a C fallback.
- Prefer existing APIs: `readl/writel`, `smp_mb()`, `atomic_*`, `local_irq_*`, `cpu_relax()`, `rdmsrl()`, `cpu_feature_enabled()`.
- Use `__always_inline` for tiny asm wrappers so constraints/immediates resolve at compile time.
- Do not use FP/SIMD registers in asm unless between `kernel_fpu_begin/end`.
- Keep stack alignment and the **red-zone assumption** in mind for naked/entry asm: x86_64 kernel code must not use memory below RSP.
- Document why each clobber exists.
- `.S` files: use macros (`SYM_FUNC_START`, `SYM_CODE_START`, `ENTRY/ENDPROC` legacy) so unwinder/objtool metadata is correct.

### 12.5 Rust

```rust
use core::arch::asm;

#[inline(always)]
fn rdtsc() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: RDTSC has no memory side effects and is permitted in kernel mode.
    unsafe {
        asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags));
    }
    ((hi as u64) << 32) | lo as u64
}
```
- `asm!` is stable Rust and uses named operands and explicit **options** (`nomem`, `nostack`, `readonly`, `pure`, `preserves_flags`) instead of GCC clobber strings, so the compiler can optimize more precisely and mistakes are rarer. It must be wrapped in `unsafe`.
- In practice Rust-for-Linux code does **not** write asm in drivers: it calls C helpers/macros through `rust/helpers/*.c` (bindgen cannot import `static inline` functions and function-like macros such as `spin_lock`, `readl`, `kfree`), and these wrappers contain the arch-specific bits.
- Kernel-wide asm features (alternatives, static keys, exception tables) are used from Rust via helper functions or dedicated abstractions (e.g., `static_branch` support is implemented with arch-specific asm shims).

---

## 13. Other conventions you must know

### 13.1 Error handling: negative errno + goto unwind

```c
int foo(void)
{
	int ret;
	ret = a();  if (ret) goto out;
	ret = b();  if (ret) goto undo_a;
	ret = c();  if (ret) goto undo_b;
	return 0;
undo_b: undo_b_fn();
undo_a: undo_a_fn();
out:    return ret;                /* always return -E* on failure, 0 (or positive) on success */
}
```
Never return `-1` generically; pick a meaningful errno (`-ENOMEM`, `-EINVAL`, `-EFAULT`, `-EBUSY`, `-EAGAIN`, `-ENODEV`, `-EIO`, `-EPERM`, `-ENOTTY`...). Propagate errors from callees unchanged unless you add meaning. `__must_check` forces callers to look.

### 13.2 Assertion macros

| Macro | Behavior | Use |
|---|---|---|
| `BUILD_BUG_ON(cond)` / `static_assert` | compile error | layout/constant invariants |
| `WARN_ON(cond)` / `WARN_ON_ONCE` | log stack trace, continue | "this should never happen but we can recover" |
| `BUG_ON(cond)` / `BUG()` | oops, kills task / panics | last resort; **discouraged** (Linus: avoid) |
| `might_sleep()` | debug check "I may sleep" | functions that can sleep |
| `lockdep_assert_held(&lock)` | verifies lock held | documentation + checking |

### 13.3 Style essentials (`Documentation/process/coding-style.rst`)

- Tabs (8 columns) for indentation; 80 columns preferred, up to 100 tolerated by checkpatch if it improves readability.
- Braces: opening brace on same line for statements, on new line for **functions**. No single-statement braces unless other branch needs them.
- No typedefs for structs/enums (exceptions: opaque types, fixed-width types); use `struct foo`.
- `snake_case`; short names for locals (`i`, `tmp`, `ret`), descriptive for globals.
- Comments explain *why*, kernel-doc (`/** ... */`) for exported APIs.
- Avoid `#ifdef` in .c files; use `IS_ENABLED()` and stub inline functions in headers.
- `sizeof(*p)`, not `sizeof(struct type)`.
- Do not use C99 `inline` for non-trivial functions; `static inline` in headers.
- Use `likely()/unlikely()` sparingly (they help only for truly skewed branches).
- Variable declarations: modern tree allows mixed declarations; local scope (`for (int i...)`) is allowed since gnu11 migration.
- Run `scripts/checkpatch.pl --strict` on your patches.

### 13.4 Module lifecycle and exports

```c
#include <linux/module.h>
#include <linux/init.h>

static int __init hello_init(void)    /* __init: code freed after boot/insmod completes */
{
	pr_info("hello: loaded\n");
	return 0;                         /* nonzero => module load fails */
}
static void __exit hello_exit(void)
{
	pr_info("hello: unloaded\n");
}
module_init(hello_init);
module_exit(hello_exit);
MODULE_LICENSE("GPL");                /* non-GPL taints the kernel and loses GPL-only symbols */
MODULE_DESCRIPTION("Hello world");
MODULE_AUTHOR("You");

/* Exporting a symbol so other modules can call it */
int my_helper(int x) { return x * 2; }
EXPORT_SYMBOL_GPL(my_helper);
```
Out-of-tree `Kbuild`:

```make
# Makefile
obj-m += hello.o
KDIR ?= /lib/modules/$(shell uname -r)/build
all:    ; $(MAKE) -C $(KDIR) M=$(PWD) modules
clean:  ; $(MAKE) -C $(KDIR) M=$(PWD) clean
```
**No stable in-kernel API/ABI**: internal functions change freely; only the user-space ABI (syscalls, `/proc`, `/sys`, uapi headers) is stable.

### 13.5 Logging

```c
pr_info("value=%d\n", v);        pr_err(...);  pr_warn(...);  pr_debug(...);     /* debug: dynamic debug */
dev_info(&pdev->dev, "probed\n");   /* prefix with driver/device name: prefer in drivers */
pr_info_ratelimited(...)            /* avoid log floods from IRQ paths */
printk_once / WARN_ONCE
```
Never print raw kernel pointers carelessly: `%p` hashes the value, `%pK` obeys `kptr_restrict`, `%px` prints the raw value (debug only). Never log secrets.

### 13.6 Resource management & lifetime helpers

```
 devm_*   : device-managed allocations/IRQs/clocks/regmaps, auto-released on driver detach
 kref/refcount_t : reference counting for shared objects (release callback at zero)
 cleanup.h: __free(kfree), guard(mutex)(&m), scoped_guard(spinlock_irqsave, &l) { ... }
 notifier chains, workqueues (deferred work in process context), timers, tasklets (deprecated)
```

### 13.7 Compiler hints and attributes

`__init`, `__exit`, `__always_inline`, `noinline`, `__cold`, `__must_check`, `__printf(a,b)`, `__packed`, `__aligned(n)`, `__maybe_unused`, `__user`/`__iomem`/`__rcu`/`__percpu` (sparse), `__counted_by()`, `__releases/__acquires` (sparse lock annotations), `fallthrough;` (explicit switch fallthrough), `__no_sanitize_*`, `notrace`/`__noinstr` (code that must not be traced/instrumented, e.g., entry code).

---

## 14. Rust for Linux

### 14.1 Architecture of the Rust support

```
                         +-------------------------------+
   YOUR DRIVER (safe)    |  rust/samples, drivers/.../*.rs   (no `unsafe` ideally)  |
                         +---------------+---------------+
                                         |  uses
                         +---------------v---------------+
   SAFE ABSTRACTIONS     |  `kernel` crate  (rust/kernel/)                           |
   (the trusted layer)   |   alloc (KBox,KVec) | sync (Mutex,SpinLock,Arc)           |
                         |   device, driver, platform, pci, miscdev, fs, net, ...    |
                         |   uaccess | error (Error, Result) | prelude | print       |
                         |   types (ARef, Opaque, ForeignOwnable) | init (pin-init)   |
                         +---------------+---------------+
                                         |  calls (unsafe, wrapped & documented)
                         +---------------v---------------+
   BINDINGS              |  `bindings` crate  <-- generated by bindgen from kernel   |
                         |  C headers (rust/bindings/, rust/uapi/)                   |
                         |  + rust/helpers/*.c : C shims for static inline funcs &   |
                         |    macros that bindgen can't export (spin_lock, kfree...) |
                         +---------------+---------------+
                                         |  links against
                         +---------------v---------------+
   C KERNEL              |  vmlinux / modules: mm/, fs/, kernel/, drivers/ (C)       |
                         +-------------------------------+

   Toolchain pieces: rustc + `core` (compiled from source for the kernel target) + `compiler_builtins`,
   `macros` (proc-macros: module!, vtable, #[pin_data]), `pin-init`, clippy, rustfmt, rustdoc.
```
Principle: **unsafe is confined to the abstraction layer**. Driver authors write safe Rust; reviewers of the abstractions verify every `unsafe` block against its `// SAFETY:` justification.

### 14.2 Minimal Rust module (compare with the C one in 13.4)

```rust
// SPDX-License-Identifier: GPL-2.0
//! Hello module in Rust

use kernel::prelude::*;

module! {
    type: Hello,
    name: "hello_rust",
    author: "You",
    description: "Hello world in Rust",
    license: "GPL",
}

struct Hello {
    numbers: KVec<i32>,
}

impl kernel::Module for Hello {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        pr_info!("hello_rust: loaded\n");
        let mut numbers = KVec::new();
        numbers.push(72, GFP_KERNEL)?;           // fallible allocation, errors propagate with `?`
        numbers.push(108, GFP_KERNEL)?;
        Ok(Hello { numbers })                    // Err(..) here means the module fails to load, nothing leaks
    }
}

impl Drop for Hello {
    fn drop(&mut self) {                         // == module_exit; fields (numbers) dropped automatically
        pr_info!("hello_rust: unloaded ({} numbers)\n", self.numbers.len());
    }
}
```
Kbuild: `obj-m := hello_rust.o` with `CONFIG_RUST=y` and a matching `rustc`/`bindgen` toolchain (see `Documentation/rust/quick-start.rst`).

### 14.3 How each C-restriction row maps to Rust

| Kernel C restriction | C mechanism | Rust-for-Linux answer | Residual risk |
|---|---|---|---|
| **Floating point** | `-mno-sse`, `-mgeneral-regs-only`, `kernel_fpu_begin()` | same target flags; float formatting compiled out; no FP abstractions | `unsafe` asm could still touch FP regs |
| **VLAs** | `-Wvla` ban, `kmalloc` | no VLAs exist; slices/const generics; fallible `KVec` | large fixed arrays still blow the stack |
| **No libc** | own lib/, `printk`, `kmalloc` | `#![no_std]`, `core` + `kernel` crate | API surface still growing |
| **Dynamic allocation** | `kmalloc(gfp)` + manual `kfree` | `KBox/KVec/KVVec` with GFP flags, **RAII free**, `Result` on OOM | wrong GFP flag for the context is still possible |
| **Recursion** | manual discipline | same limits; no TCO guarantee | same stack-depth risk |
| **Pointer arithmetic** | careful validation, `__user`, `copy_from_user` | references, bounds-checked slices, `UserSlice`, `unsafe` for raw pointers | `unsafe` blocks must uphold invariants |
| **Integer types** | `u32`, `__le32`, `size_t` | strongly typed ints, no implicit conversion, `try_from`, checked ops | arithmetic overflow policy is config-dependent |
| **Structure layout** | `__packed`, `static_assert`, `pahole` | `#[repr(C)]`, `const` asserts, bindgen-generated layouts | padding leaks via raw byte views |
| **Concurrency** | locks + discipline | `Mutex<T>` guards, `Send/Sync`, `Arc` | deadlock, atomic-context violations, RCU subtleties |
| **Inline assembly** | `asm volatile` | `core::arch::asm!` with options, usually via C helpers | `unsafe` required |

### 14.4 Rules of the road for Rust in the kernel

1. **Never panic.** A panic = kernel `BUG()`. Avoid `unwrap()`, `expect()`, unchecked indexing `a[i]`, `unreachable!()` on user-controlled paths. Use `?`, `get()`, `checked_*`.
2. **Every `unsafe` needs a `// SAFETY:` comment**, and every `unsafe fn` a `# Safety` doc section.
3. **Allocation is fallible and takes `GFP_*`.**
4. **Pin when addresses matter** (locks, list nodes, work items): `#[pin_data]`, `pin_init!`.
5. **Prefer wrapping existing C subsystems** via the `kernel` crate rather than raw `bindings::` calls in drivers.
6. **Use `Result<T>` / `Error`** (`code::ENOMEM`, `EINVAL`, ...) to mirror errno semantics.
7. **Ownership across the C boundary** uses `ForeignOwnable`, `ARef<T>` (refcounted C objects), `Opaque<T>`.

---

## 15. Tooling

| Tool | Use |
|---|---|
| `make W=1` / `W=2` | extra compiler warnings |
| `make C=1` (sparse) | `__user/__iomem/__rcu/__le32` address-space and endianness checking |
| `scripts/checkpatch.pl` | style & common mistakes |
| `scripts/checkstack.pl` / `make checkstack` | biggest stack frames |
| `pahole` | struct layout / holes / cachelines |
| `coccinelle` (`make coccicheck`) | semantic patches |
| `smatch`, `clang-tidy`, `clang static analyzer` | static analysis |
| KASAN | out-of-bounds / use-after-free (compile-time instrumented shadow memory) |
| KMSAN | uninitialized memory use (clang) |
| UBSAN | bounds, shift, overflow, alignment |
| KCSAN | data races |
| KFENCE | low-overhead sampling memory-error detector (production-friendly) |
| lockdep / `CONFIG_PROVE_LOCKING` | lock ordering, IRQ-safety |
| `CONFIG_DEBUG_ATOMIC_SLEEP` | "sleeping in atomic context" |
| kmemleak | leak detection |
| `CONFIG_FORTIFY_SOURCE` | bounds checks in `memcpy`/`strcpy` family |
| `CONFIG_DEBUG_VM`, SLUB debug (`slub_debug=FZPU`) | allocator corruption detection |
| ftrace, perf, bpftrace, `crash`, `gdb` + QEMU | tracing & post-mortem |
| `rustfmt`, `clippy`, `rustdoc`, `make rustavailable`, `make LLVM=1 rust-analyzer` | Rust workflow |
| QEMU + `virtme-ng` | fast safe experimentation |

---

## 16. Labs

**Lab 1: See the FP restriction.**
In a scratch module, write `static double x = 1.5; x *= 2.0;`, build, and observe the error/`undefined reference` or compiler complaint. Then inspect flags: `make V=1 | grep -- -mno-sse`.

**Lab 2: Measure stack frames.**
`make checkstack | head -20` (or `objdump -d vmlinux | scripts/checkstack.pl x86_64`). Write a function with `char buf[3000]` and watch `-Wframe-larger-than=2048` fire.

**Lab 3: Structure layout.**
Write `struct bad`/`struct good` from section 10, add `static_assert(sizeof(...))`, then run `pahole -C bad your.ko`.

**Lab 4: Allocation contexts.**
In a module, call `kmalloc(.., GFP_KERNEL)` inside `spin_lock()` with `CONFIG_DEBUG_ATOMIC_SLEEP=y` under QEMU and read the splat: *"BUG: sleeping function called from invalid context"*. Fix with preallocation or `GFP_ATOMIC`.

**Lab 5: Lost update.**
Spawn two kthreads incrementing a shared `int` 1,000,000 times each; print the total. Then fix with `atomic_t`, then `spinlock`, and compare time. Enable KCSAN to see the report on the unlocked version.

**Lab 6: User pointer.**
Create a misc device whose `write()` casts the user pointer and dereferences it (`*(int *)ubuf`). Run it with SMAP enabled and observe the oops; fix with `copy_from_user`.

**Lab 7: Rust parity.**
Rewrite Lab 5 in Rust with `Arc<SpinLock<u64>>`; confirm that accessing the counter without the lock does not compile.

---

## 17. Cheat sheet and review questions

### Decision table

```
 Want to...                               Use...
 ---------------------------------------------------------------------------------------
 compute a ratio/percentage               integer math, mul_u64_u64_div_u64(), fixed point
 divide u64                               div_u64(), do_div(), div64_u64()
 variable-size buffer                     kmalloc/kvmalloc + struct_size()  (NOT a VLA)
 copy user data                           copy_from_user(), memdup_user(), get_user()
 duplicate string                         kstrdup()          copy string safely: strscpy()
 allocate in IRQ                          avoid; else GFP_ATOMIC and handle NULL
 allocate in filesystem path              GFP_NOFS or memalloc_nofs_save()
 walk a tree                              iterative / rb_next / bounded explicit stack
 protect IRQ-shared data                  spin_lock_irqsave()
 protect long sleepable section           mutex
 read-mostly shared pointer               RCU
 counter                                  atomic_t / percpu / refcount_t
 struct sent to hardware/user             fixed-width types, __le*, explicit pad, static_assert(sizeof)
 bit fields in registers                  BIT/GENMASK/FIELD_PREP (not C bitfields)
 CPU-specific instruction                 existing asm helper; else asm volatile in arch/ code
 error return                             -E* (int) / ERR_PTR (pointers) / Result (Rust)
```

### Review questions (answer them without looking)

1. Why does the kernel not save FPU state on syscall entry, and what does that imply for compiler flags?
2. What can a VLA do that a fixed array cannot, from an attacker's point of view? Why does a guard page not fully protect against it?
3. Name four things `printf` or `malloc` depend on that the kernel itself provides.
4. A function is called from a timer callback and needs a 128-byte object: which flag, and what must the caller do on failure?
5. Why is `GFP_NOFS` needed, and what deadlock does it prevent?
6. Compute the max depth of a recursion with a 120-byte frame if 6 KiB of stack is free.
7. What three properties distinguish a user pointer from a kernel pointer, and which API do you use to cross the boundary?
8. Why is `long` unsafe in a user-visible struct, and which type replaces it?
9. Draw the layout of `struct { u8 a; u32 b; u16 c; }` on x86_64 and give `sizeof`. Reorder it to minimize size.
10. Why can `spin_lock()` in process context deadlock when the same lock is taken in an IRQ handler?
11. Why does the kernel build with `-mno-red-zone`?
12. In Rust-for-Linux, which of the ten rows get *compile-time* protection and which still rely on review of `unsafe` or runtime tools?

<details><summary>Answers (short)</summary>

1. Saving several KiB of SIMD state on every entry would be slow; state is saved lazily at task switch, so kernel code must not clobber it -> no FP/SIMD codegen (`-mno-sse`, `-mgeneral-regs-only`) except within `kernel_fpu_begin/end`.
2. Stack pointer moves by an attacker-chosen amount, can jump over the guard page and overwrite unrelated memory (stack clash); stack use is unauditable.
3. Syscalls for memory (brk/mmap), file I/O (VFS), thread/scheduling (clone/futex), signals, time.
4. `GFP_ATOMIC` (or `GFP_NOWAIT`); it can fail, so handle `NULL` (drop the work/retry later); better: preallocate.
5. Reclaim may call back into the filesystem to write pages; if you already hold FS locks, the nested call can deadlock. `GFP_NOFS` forbids re-entering FS code.
6. 6144 / 120 = about 51 levels (minus other overhead) -> far too shallow for data-dependent depth.
7. Valid only in the current process's address space, can fault/sleep, untrusted and mutable concurrently. Use `copy_from_user/copy_to_user/get_user/put_user` (`__user` annotation, `access_ok`).
8. `long` is 4 bytes on 32-bit and 8 on 64-bit; use `__u32/__u64/__s64`.
9. `a`@0, pad 3, `b`@4, `c`@8, pad 2 -> size 12. Reorder `b, c, a` -> `b`@0, `c`@4, `a`@6, pad 1 -> size 8.
10. IRQ arrives on the CPU holding the lock; handler spins waiting for a lock whose holder cannot run until the handler returns. Use `spin_lock_irqsave()`.
11. Interrupts push frames at RSP; any data in the red zone below RSP would be clobbered.
12. Compile-time: VLA absence, integer conversions, ownership/lifetime/free, bounds-checked slices, lock-guarded data access, FP never generated (by target config). Still reliant on review/runtime: `unsafe` blocks, GFP/context correctness, deadlock ordering, stack depth, overflow policy, layout of padding leaks.
</details>

---

## 18. Further reading

- In-tree docs: `Documentation/process/coding-style.rst`, `Documentation/process/deprecated.rst` (why `strncpy`, VLAs, etc. are discouraged), `Documentation/core-api/memory-allocation.rst`, `Documentation/core-api/kernel-api.rst`, `Documentation/memory-barriers.txt`, `Documentation/RCU/`, `Documentation/locking/`, `Documentation/dev-tools/` (KASAN, KCSAN, UBSAN, sparse), `Documentation/arch/x86/x86_64/mm.rst`, `Documentation/rust/` (+ `rust/kernel/` and `samples/rust/`).
- Source landmarks: `include/linux/types.h`, `include/linux/overflow.h`, `include/linux/err.h`, `include/linux/slab.h`, `include/linux/gfp.h`, `include/linux/list.h`, `include/linux/cleanup.h`, `lib/string.c`, `mm/slub.c`, `mm/page_alloc.c`, `arch/x86/include/asm/fpu/api.h`, `arch/x86/entry/entry_64.S`, `kernel/locking/`.
- Books: *Linux Device Drivers 3* (LDD3, older APIs but great concepts), *Linux Kernel Development* (Robert Love), *Understanding the Linux Kernel* (Bovet & Cesati), *Professional Linux Kernel Architecture* (Mauerer), *The Linux Programming Interface* (user-space side), *Linux Kernel Programming* (Kaiwan N Billimoria).
- Articles/sites: LWN.net kernel index, kernelnewbies.org, Kees Cook's hardening posts (VLA removal, stack clash, `-Wvla`), Paul McKenney's *Is Parallel Programming Hard...* (RCU & memory models), Rust-for-Linux site (`rust-for-linux.com`) and its kernel documentation.

---

**Closing mental model.** Every line of kernel C answers silently: *which context am I in, what may I touch, how much stack/memory do I own, who else is running right now, and what contract does this byte layout promise?* The table you started from is simply those answers written down for ten common C features. Rust makes several of those answers *machine-checked*, but the five resources do not change.
