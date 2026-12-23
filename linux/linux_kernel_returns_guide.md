# Returns in the Linux Kernel: A Complete Mental Model

**Scope.** Every way control and results come back in the kernel: CPU instruction, C ABI, error codes, error pointers, cleanup, special return types, syscall and interrupt exit, tracing, hardening and Rust.

**Baseline.** Examples assume x86-64 and a modern (6.x or later) kernel. APIs and internals change between releases, so treat your own source tree as the final authority.

**What was tested.** The two C modules in section 17 were compiled against Ubuntu 6.8.0-163 headers, but not loaded. The userspace C and Rust programs in section 18 were compiled and run. Kernel Rust snippets were **not** compiled.

## Contents

1. The core mental model
2. The CPU level: `call` and `ret`
3. The ABI level: where return values live
4. Return conventions (the contracts)
5. Error codes
6. Error pointers
7. Unwinding with `goto`
8. Scope-based cleanup
9. Callback return types
10. Waiting, locking and user-copy returns
11. System call return
12. Signals and syscall restart
13. Interrupt and exception return
14. Returns that are unusual
15. Return hardening
16. Observing and overriding returns
17. C kernel implementations
18. Runnable userspace models
19. Rust in the kernel
20. Bugs, debugging and review checklist
21. Exercises and source map

---

## 1. The core mental model

A "return" does up to four separate jobs. Ask about each one for every function you read.

```
                        return
                          |
      +-------------+-----+---------+------------------+
      |             |               |                  |
  1. CONTROL    2. VALUE       3. STATE           4. CONTEXT
  where do      what does      what is still      may I still sleep,
  we resume?    the caller     held or owned?     fault, or touch
                learn?         (locks, memory,    user memory there?
                               refs, IRQs)
```

The layers, from your C statement down to the hardware:

```
  return -ENOMEM;                      source
        |
  run scope cleanups                   compiler (__free, guard, Drop)
        |
  mov $-12,%eax                        ABI: value in rax/eax
  pop callee-saved regs, fix rsp       epilogue
  jmp __x86_return_thunk  (or ret)     control transfer
        |
  ... callers propagate ...
        |
  syscall exit work, sysret/iret       privilege change
        |
  libc: rax in [-4095,-1] => errno     userspace convention
```

**The one invariant that matters:** when a function returns, everything it acquired is either released or handed to a clearly defined new owner. Success usually means "handed over". Failure means "as if I was never called".

---

## 2. The CPU level: `call` and `ret`

`call X` pushes the address of the next instruction and jumps to `X`. `ret` pops that address and jumps to it. The CPU does not know about your return value.

```
  Kernel stack (grows down), x86-64, frame pointers enabled

  higher addresses
  +---------------------------+
  | caller's frame            |
  +---------------------------+
  | return address            |  <- pushed by CALL
  +---------------------------+
  | saved rbp                 |  <- rbp points here
  +---------------------------+
  | saved callee regs, locals |
  +---------------------------+  <- rsp
  lower addresses
```

Why this matters:

- A buffer overflow on the stack can overwrite the return address. Stack protector canaries, `FORTIFY_SOURCE` and KASAN exist partly for this.
- Stack traces in an oops are a list of return addresses.
- The CPU *predicts* `ret` using an internal Return Stack Buffer. Speculation attacks on that prediction led to return thunks (section 15).

`_RET_IP_` (that is, `__builtin_return_address(0)`) gives the caller's address. Allocators and lockdep use it to record who called them.

---

## 3. The ABI level: where return values live

| Arch    | Return value | Return address   | Return instruction | Callee-saved            |
|---------|--------------|------------------|--------------------|-------------------------|
| x86-64  | rax (rdx:rax)| on the stack     | `ret`              | rbx, rbp, r12-r15, rsp  |
| arm64   | x0 (x1:x0)   | x30 (LR)         | `ret`              | x19-x28, x29, sp        |
| riscv64 | a0 (a1:a0)   | ra               | `ret` (`jalr`)     | s0-s11, sp              |

On arm64 and RISC-V the return address arrives in a register. A non-leaf function must save it on the stack before making its own call.

**Returning structs (x86-64).** Small structs (up to 16 bytes) come back in registers. Larger ones use a hidden pointer:

```
  struct big f(int x);

  caller: reserves space;  rdi = &space,  esi = x
  callee: writes into *rdi; rax = rdi
```

This is why the kernel can cheaply return small wrapper types such as `pte_t` or `struct fd`, which buy type safety at little or no cost.

**Width matters.** An `int` return only defines `eax`. A `long`, `ssize_t` or pointer uses all of `rax`. Storing a `ssize_t` or `long` result in the wrong type truncates it:

```c
int  n = vfs_read(file, buf, count, &pos);   /* suspicious: ssize_t -> int */
u32  r = some_call();                        /* bug if it can be negative  */
if (r < 0)                                   /* never true for unsigned    */
	return r;
```

---

## 4. Return conventions (the contracts)

C cannot express "this returns an error", so the kernel relies on conventions. **Learn which family a function belongs to before you test its result.**

| Family            | Success            | Failure            | Test                   | Examples |
|-------------------|--------------------|--------------------|------------------------|----------|
| Status `int`      | `0`                | `-errno`           | `if (ret)`             | `request_irq`, `kstrtoint`, probe |
| Count or error    | `>= 0`             | `-errno`           | `if (ret < 0)`         | `read`/`write` ops, `strscpy` |
| Pointer or NULL   | valid pointer      | `NULL`             | `if (!p)`              | `kmalloc`, `vmalloc`, `ioremap`, `alloc_pages` |
| Pointer or ERR_PTR| valid pointer      | encoded `-errno`   | `if (IS_ERR(p))`       | `kthread_run`, `filp_open`, `memdup_user`, `devm_ioremap_resource` |
| Three-way pointer | valid pointer      | `ERR_PTR`, and `NULL` = absent | both       | `*_get_optional()` APIs |
| Predicate `bool`  | `true`/`false` answers a question | not an error | `if (x())` | `schedule_work`, `refcount_dec_and_test` |
| Leftover count    | `0`                | bytes NOT done     | `if (ret)`             | `copy_to_user`, `copy_from_user` |

Naming hint from the kernel coding style: an **action** name (`add_work`) returns `0`/`-errno`. A **predicate** name (`pci_dev_present`) returns a boolean.

Special cases you should memorise:

- `platform_get_irq()` returns a positive IRQ number or `-errno`.
- `dma_map_single()` needs `dma_mapping_error()`; do not test for NULL. `dma_map_sg()` returns `0` on failure.
- `__get_free_pages()` returns `0` (an `unsigned long`) on failure.
- `kmalloc(0, ...)` returns `ZERO_SIZE_PTR`: not NULL, but it must not be dereferenced.

`__must_check` marks results that must not be ignored. The compiler warns if you drop them.

---

## 5. Error codes

Kernel functions return **negative** errno values. There is no kernel-side `errno` variable.

| Code | Value | Meaning and typical use |
|------|------:|-------------------------|
| `EPERM` | 1 | operation not permitted (privilege) |
| `ENOENT` | 2 | no such file or entry |
| `ESRCH` | 3 | no such process |
| `EINTR` | 4 | interrupted |
| `EIO` | 5 | hardware or I/O failure |
| `ENXIO` | 6 | no such device or address |
| `E2BIG` | 7 | argument or result too long |
| `EBADF` | 9 | bad file descriptor |
| `EAGAIN` | 11 | would block, try again |
| `ENOMEM` | 12 | allocation failed |
| `EACCES` | 13 | permission check denied |
| `EFAULT` | 14 | bad user address |
| `EBUSY` | 16 | resource in use |
| `EEXIST` | 17 | already exists |
| `ENODEV` | 19 | no such device; driver does not handle it |
| `EINVAL` | 22 | invalid argument |
| `ENOTTY` | 25 | unknown ioctl |
| `ENOSPC` | 28 | no space left |
| `EPIPE` | 32 | reader gone |
| `ERANGE` | 34 | result out of range |
| `ENOSYS` | 38 | no such system call (do not use for "feature unsupported") |
| `EOVERFLOW` | 75 | value too large for type |
| `EOPNOTSUPP` | 95 | operation not supported |
| `ETIMEDOUT` | 110 | timed out |

**Kernel-internal codes** (must not leak to userspace):

| Code | Value | Purpose |
|------|------:|---------|
| `ERESTARTSYS` | 512 | restart depending on `SA_RESTART` |
| `ERESTARTNOINTR` | 513 | always restart |
| `ERESTARTNOHAND` | 514 | restart only if no handler runs |
| `ENOIOCTLCMD` | 515 | this layer does not know the ioctl |
| `ERESTART_RESTARTBLOCK` | 516 | restart with adjusted arguments |
| `EPROBE_DEFER` | 517 | dependency not ready, probe again later |
| `ENOTSUPP` | 524 | internal; prefer `EOPNOTSUPP` for userspace |

**Propagation rules.**

1. Pass the callee's code up unchanged unless you have a reason to translate it.
2. Never collapse everything into `-1` (that means `-EPERM`).
3. Log once, at the level that has the context. Print symbolic names with `%pe`: `pr_err("map: %pe\n", ptr);`
4. In probe paths use `return dev_err_probe(dev, ret, "no clock\n");`. It returns `ret` and handles `-EPROBE_DEFER` quietly, recording the reason.

---

## 6. Error pointers

A function returning a pointer has one return register but sometimes needs to say *why* it failed. The kernel uses the top 4095 addresses, which are never valid objects (`MAX_ERRNO` is 4095).

```
  64-bit value space of a returned pointer

  0x0000000000000000   NULL
          ...          user / non-canonical addresses
  0xffff............   valid kernel pointers
          ...
  0xfffffffffffff000   last value that is NOT an error
  0xfffffffffffff001   ERR_PTR(-4095)   \
          ...                            > IS_ERR() true
  0xffffffffffffffff   ERR_PTR(-1)      /
```

| Helper | Meaning |
|--------|---------|
| `ERR_PTR(err)` | encode a negative errno as a pointer |
| `PTR_ERR(p)` | decode it |
| `IS_ERR(p)` | is it in the error range? |
| `IS_ERR_OR_NULL(p)` | error or NULL |
| `ERR_CAST(p)` | re-type an error pointer on purpose |
| `PTR_ERR_OR_ZERO(p)` | `-errno` if error, else `0` |

In the compiled module from section 17, `IS_ERR()` became a single comparison: `cmp $0xfffffffffffff000,%r12` followed by `ja`.

**Traps.**

- `if (!p)` does not catch an error pointer. It is not NULL, so you will dereference it and oops.
- `PTR_ERR(NULL)` is `0`, which looks like success.
- `IS_ERR_OR_NULL()` often signals that you do not know the callee's contract. For optional resources, NULL usually means "not present, carry on".
- `kfree()` safely ignores NULL, but in general do not pass it an `ERR_PTR`. The `__free(kfree)` definition in recent kernels skips error pointers, which is a property of that helper and not a licence to mix them up.

---

## 7. Unwinding with `goto`

C has no destructors, so resources are released in reverse order through a ladder of labels.

```
  acquire A ----fail----------------------------> return err
      |
  acquire B ----fail--------------------> undo A, return err
      |
  acquire C ----fail------------> undo B, undo A, return err
      |
  return 0   (A, B, C now owned by the object; remove() undoes C, B, A)
```

Rules:

- Name labels after **what they do** (`err_free_rx`), not where they came from.
- One label per resource. Jumping to a label must never release something not yet acquired.
- Set the error code **before** every `goto`. The classic bug:

```c
ret = step_one();          /* returns 0 */
if (ret)
	goto err;
p = kmalloc(n, GFP_KERNEL);
if (!p)
	goto err;          /* BUG: ret is still 0, caller sees success */
```

- `return` directly when there is nothing to undo.
- `devm_*` allocations are released automatically when probe fails or the driver unbinds. Do not free them again. Mixing managed and manual resources can break release order.

---

## 8. Scope-based cleanup (`linux/cleanup.h`)

The compiler's `cleanup` attribute runs a function when a variable goes out of scope, on **every** return path.

| Tool | Use |
|------|-----|
| `__free(name)` | free this variable on scope exit |
| `no_free_ptr(p)` | hand ownership away; yields `p` and NULLs the variable |
| `return_ptr(p)` | `return no_free_ptr(p)` |
| `guard(mutex)(&m)` | lock now, unlock at end of the current scope |
| `scoped_guard(mutex, &m) { }` | lock for one block |
| `DEFINE_FREE`, `DEFINE_GUARD`, `DEFINE_CLASS` | define your own |
| `CLASS(fd, f)(n)` | construct an object with automatic destruction |

Newer kernels also offer `ACQUIRE()` with `ACQUIRE_ERR()` for conditional locks.

```
  guard(mutex)(&lock);                 lock ----+
  T *x __free(kfree) = ...;            alloc x -|--+
  T *y __free(kfree) = ...;            alloc y -|--|--+
  return ...;                                   |  |  |
                                       free y <-|--|--+
          exit order is the REVERSE    free x <-|--+
          of definition order          unlock <-+
```

Rules from the kernel documentation:

- **Define and initialise in one statement**, where the resource is acquired. `T *p __free(x) = NULL;` at the top of a function can produce the wrong release order, for example freeing after the lock is already dropped.
- **Do not mix `goto` unwinding and cleanup helpers in one function.** Convert all of it or none.
- A guard inside an `if` block ends at that block's closing brace, not at the end of the function.

---

## 9. Callback return types

When you implement a callback, the return value is a message to the subsystem that called you.

| Type | Values | What the caller does |
|------|--------|----------------------|
| `irqreturn_t` | `IRQ_NONE`, `IRQ_HANDLED`, `IRQ_WAKE_THREAD` | counts spurious IRQs; wakes the threaded handler |
| notifier `int` | `NOTIFY_DONE`, `NOTIFY_OK`, `NOTIFY_STOP`, `NOTIFY_BAD` | continue or stop the chain; `notifier_from_errno()` |
| `netdev_tx_t` | `NETDEV_TX_OK`, `NETDEV_TX_BUSY` | on BUSY the stack keeps the skb and retries |
| `vm_fault_t` | `VM_FAULT_*` bit flags | retry, OOM, SIGBUS and so on |
| `blk_status_t` | `BLK_STS_*` | block I/O status; `errno_to_blk_status()` |
| `enum hrtimer_restart` | `HRTIMER_NORESTART`, `HRTIMER_RESTART` | whether to re-arm |
| `__poll_t` | `EPOLLIN`, `EPOLLOUT`, ... | a readiness mask, never an errno |
| netfilter verdict | `NF_ACCEPT`, `NF_DROP`, ... | fate of the packet |
| `.probe` | `0` or `-errno` | `-EPROBE_DEFER` queues a retry |
| initcall / `module_init` | `0` or `-errno` | a failing module is unloaded, so undo everything first |
| `.read` / `.write` | bytes, `0` = EOF (read), `-errno` | returned to userspace |
| `.unlocked_ioctl` | `>= 0` or `-errno` | unknown command: `-ENOTTY` |
| async I/O | `-EIOCBQUEUED` | completion will be reported later |

**Ownership can depend on the value.** In `ndo_start_xmit`, `NETDEV_TX_OK` means the driver took the skb (even if it dropped it). `NETDEV_TX_BUSY` means it did not, so it must not free it.

---

## 10. Waiting, locking and user-copy returns

These are the most frequently misread.

| Call | Returns |
|------|---------|
| `wait_event_interruptible()` | `0` condition true; `-ERESTARTSYS` signal |
| `wait_event_timeout()` | `0` timed out and still false; `>= 1` condition true |
| `wait_event_interruptible_timeout()` | `-ERESTARTSYS`, `0`, or `>= 1` |
| `wait_for_completion_timeout()` | `0` timeout; else jiffies left (unsigned) |
| `mutex_lock_interruptible()` | `0` locked; `-EINTR` |
| `mutex_trylock()`, `spin_trylock()` | **1 = got it** |
| `down_trylock()` | **0 = got it** (inverted!) |
| `down_read_trylock()` | 1 = got it |
| `copy_to_user()` / `copy_from_user()` | number of bytes **not** copied |
| `get_user()` / `put_user()` | `0` or `-EFAULT` |

```c
if (copy_to_user(ubuf, kbuf, len))
	return -EFAULT;            /* never return the leftover count as an error */

left = wait_for_completion_timeout(&done, msecs_to_jiffies(100));
if (!left)
	return -ETIMEDOUT;

if (mutex_lock_interruptible(&m))
	return -ERESTARTSYS;       /* common idiom in syscall paths */
```

---

## 11. System call return

This is the real register protocol.

| Arch | Instruction in / out | Syscall number | Arguments | Result |
|------|----------------------|----------------|-----------|--------|
| x86-64 | `syscall` / `sysret` or `iret` | rax | rdi rsi rdx r10 r8 r9 | rax |
| arm64 | `svc #0` / `eret` | x8 | x0-x5 | x0 |
| riscv64 | `ecall` / `sret` | a7 | a0-a5 | a0 |

```
 USER (ring 3)                          KERNEL (ring 0)
 -------------                          ----------------
 close(-1)
 rax=3 (__NR_close), rdi=-1
 syscall ------------------------------> entry_SYSCALL_64
   CPU: rcx=rip, r11=rflags               switch to kernel stack
                                          build struct pt_regs
                                            (orig_ax=3, ax=-ENOSYS)
                                          do_syscall_64()
                                            syscall entry work
                                              (ptrace, seccomp, audit)
                                            __x64_sys_close()  => -EBADF
                                            regs->ax = -9
                                          syscall_exit_to_user_mode()
                                            exit work loop (below)
                                          restore registers
          <------------------------------ sysretq   (or iretq)
 rax = -9
 libc: rax in [-4095,-1]?
       yes => errno = 9, return -1
```

The test program in section 18 shows exactly this: raw `rax = -9`, while libc reports `-1` with `errno = 9`.

**Exit work loop.** Before returning to userspace the kernel checks thread flags, and repeats until none remain:

```
        +--> need reschedule?        -> schedule()
        |    notify-resume?          -> task_work (e.g. final fput)
        |    signal pending?         -> set up signal frame / restart
        |    uprobe, livepatch work? -> handle
        +--- any flag still set? (re-check with IRQs disabled)
                     |
                     no --> return to user
```

**SYSRET or IRET?** `sysret` is fast but restores a restricted register state. If something changed the saved registers in an incompatible way (signal delivery, ptrace, certain addresses or flags), the kernel uses the slower, general `iret`.

**Values that look like errors.** A syscall that can legitimately return a large unsigned value (such as an address from `mmap`) must avoid the last 4095 values, because they are reserved for errors.

---

## 12. Signals and syscall restart

A sleeping syscall woken by a signal cannot just continue: the handler must run in userspace first. So the syscall returns an internal restart code, and the exit path decides.

| Internal code | No handler runs | Handler with `SA_RESTART` | Handler without |
|---------------|-----------------|---------------------------|-----------------|
| `ERESTARTSYS` | restart | restart | `EINTR` |
| `ERESTARTNOINTR` | restart | restart | restart |
| `ERESTARTNOHAND` | restart | `EINTR` | `EINTR` |
| `ERESTART_RESTARTBLOCK` | `restart_syscall` | `EINTR` | `EINTR` |

How a restart works on x86-64:

```
  user:   ... | syscall (2 bytes: 0f 05) | next insn
                                          ^ saved rip

  kernel: regs->ax  = regs->orig_ax;   /* put syscall number back  */
          regs->ip -= 2;               /* point at `syscall` again */

  return to user => the instruction executes a second time
```

`ERESTART_RESTARTBLOCK` is for calls like `nanosleep`: re-running with the original duration would sleep too long, so the kernel stores the remaining deadline in `current->restart_block`.

**Partial progress wins.** If a `write` already transferred 100 bytes, return `100`, not an error. Restarting would duplicate data.

---

## 13. Interrupt and exception return

```
  interrupted code (user OR kernel)
        |
        v   CPU pushes SS, RSP, RFLAGS, CS, RIP (and error code for some faults)
  entry stub -> handler (a C function, often void)
        |
  irqentry_exit()
        |-- from user?   -> same exit work loop as syscalls
        |-- from kernel? -> preempt now if allowed and needed
        v
  iretq   (arm64: eret, riscv: sret)
```

The interrupted code gets no "return value". All its registers must be restored exactly.

**Faults that resume somewhere else: the exception table.** This is how `copy_from_user()` returns an error when the CPU faults.

```
  1: mov (%rsi),%rax        <- user pointer is bad
          |
       #PF fault -> handler cannot resolve it
          |
       search __ex_table for this instruction address
          |
       found: regs->ip = fixup address
          |
       iret resumes in the fixup, which reports failure
  (not found: kernel oops)
```

---

## 14. Returns that are unusual

**Functions that never return.** `panic()`, `do_exit()`, `BUG()`. They are marked `__noreturn` so the compiler can drop dead code, and objtool needs to know about them too.

**One call, two returns: fork.**

```
  parent: fork() ---> kernel_clone() ---> returns child PID
                           |
                           +--> child's saved regs: ax = 0
                                child first runs at ret_from_fork
                                and "returns" 0 to userspace
```

**Calling one task, returning in another: context switch.** `switch_to(prev, next)` saves registers and swaps stacks. Its `ret` pops a return address from `next`'s stack. From the point of view of `prev`, the call returns much later.

**Exec.** A successful `execve` does not return to the old program. The saved registers are rewritten to start the new one.

**Tail calls.** A function ending in `return g(x);` may compile to `jmp g`. `g` then returns directly to your caller, and your frame disappears from stack traces.

**`WARN_ON()` returns its condition**, so you can write:

```c
if (WARN_ON_ONCE(!ops))
	return -EINVAL;
```

---

## 15. Return hardening

| Mechanism | Protects against | How it changes returns |
|-----------|------------------|------------------------|
| Return thunks (`CONFIG_MITIGATION_RETHUNK`, older `CONFIG_RETHUNK`) | Retbleed, SRSO | `ret` becomes `jmp __x86_return_thunk` |
| SLS mitigation | straight-line speculation | `int3` placed after `ret` |
| Stack protector | stack smashing | canary checked before returning |
| Pointer authentication (arm64) | return address tampering | `paciasp` signs LR, `autiasp` verifies |
| Shadow Call Stack (arm64, riscv) | same | return address kept on a second stack |
| Hardware shadow stack (x86 CET) | ROP | used for **userspace** in mainline |

IBT and kCFI protect *indirect calls and jumps* (the forward edge), not returns.

```
  build:  gcc -mfunction-return=thunk-extern
              every `ret` -> `jmp __x86_return_thunk`
  objtool: records those sites (.return_sites)
  boot:   apply_returns() patches per CPU:
              vulnerable CPU    -> safe thunk
              unaffected CPU    -> plain `ret; int3`
```

The relocation `R_X86_64_PLT32 __x86_return_thunk` is visible in `objdump -dr` of the module built from section 17.

---

## 16. Observing and overriding returns

Return probes work by **swapping the return address**:

```
  caller --call--> func
                    | entry hook saves real return address,
                    | writes trampoline address in its place
                    v
                  func body ... ret
                    |
                    v
               trampoline: run exit handler(ret value)
                    |
                    v
               jump to the real return address
```

| Tool | Notes |
|------|-------|
| kretprobe | any probe-able function; `regs_return_value()`; limited instances (`nmissed`) |
| function_graph tracer | entry and exit timing through ftrace |
| fprobe | multi-function probes; recent kernels build it on function graph |
| BPF `kretprobe` / `fexit` | `fexit` also sees the arguments, with lower overhead |
| `fmod_ret`, `bpf_override_return` | change results, only on permitted functions (`ALLOW_ERROR_INJECTION`) |

Ready commands (as root):

```sh
bpftrace -e 'kretprobe:do_sys_openat2 /(int64)retval < 0/ { @[(int64)retval] = count(); }'

cd /sys/kernel/tracing
echo do_sys_openat2 > set_graph_function
echo function_graph > current_tracer
cat trace | head -40
```

Inlined functions cannot be probed this way, and a tail call changes what you see in traces.

---

## 17. C kernel implementations

### 17.1 `retdemo.c`: ERR_PTR, goto unwind, scoped cleanup

```c
// SPDX-License-Identifier: GPL-2.0
#include <linux/module.h>
#include <linux/slab.h>
#include <linux/err.h>
#include <linux/mutex.h>
#include <linux/cleanup.h>

static int fail_at;
module_param(fail_at, int, 0444);
MODULE_PARM_DESC(fail_at, "inject a failure at step 1..3 (0 = none)");

struct ctx {
	char *rx;
	char *tx;
};

static DEFINE_MUTEX(demo_lock);
static struct ctx *a, *b;
static int users;

/* Classic style: goto unwind, ERR_PTR return */
static struct ctx *ctx_create_goto(void)
{
	struct ctx *c;
	int ret;

	c = kzalloc(sizeof(*c), GFP_KERNEL);
	if (!c)
		return ERR_PTR(-ENOMEM);

	c->rx = fail_at == 1 ? NULL : kzalloc(64, GFP_KERNEL);
	if (!c->rx) {
		ret = -ENOMEM;
		goto err_free_ctx;
	}

	c->tx = fail_at == 2 ? NULL : kzalloc(64, GFP_KERNEL);
	if (!c->tx) {
		ret = -ENOMEM;
		goto err_free_rx;
	}
	return c;

err_free_rx:
	kfree(c->rx);
err_free_ctx:
	kfree(c);
	return ERR_PTR(ret);
}

static void ctx_destroy(struct ctx *c)
{
	if (IS_ERR_OR_NULL(c))
		return;
	kfree(c->tx);
	kfree(c->rx);
	kfree(c);
}

/* Scope-based style: same contract, no labels */
static struct ctx *ctx_create_scoped(void)
{
	struct ctx *c __free(kfree) = kzalloc(sizeof(*c), GFP_KERNEL);
	if (!c)
		return ERR_PTR(-ENOMEM);

	char *rx __free(kfree) = kzalloc(64, GFP_KERNEL);
	if (!rx)
		return ERR_PTR(-ENOMEM);

	char *tx __free(kfree) = fail_at == 3 ? NULL : kzalloc(64, GFP_KERNEL);
	if (!tx)
		return ERR_PTR(-ENOMEM);	/* frees rx, then c */

	c->rx = no_free_ptr(rx);	/* ownership moves into c */
	c->tx = no_free_ptr(tx);
	return_ptr(c);			/* ownership moves to caller */
}

static int demo_register(void)
{
	guard(mutex)(&demo_lock);	/* unlocked on every return */

	if (users)
		return -EBUSY;
	users++;
	return 0;
}

static int __init retdemo_init(void)
{
	int ret;

	a = ctx_create_goto();
	if (IS_ERR(a))
		return PTR_ERR(a);

	b = ctx_create_scoped();
	if (IS_ERR(b)) {
		ret = PTR_ERR(b);
		goto err_destroy_a;
	}

	ret = demo_register();
	if (ret)
		goto err_destroy_b;

	pr_info("retdemo: loaded\n");
	return 0;

err_destroy_b:
	ctx_destroy(b);
err_destroy_a:
	ctx_destroy(a);
	return ret;
}

static void __exit retdemo_exit(void)
{
	ctx_destroy(b);
	ctx_destroy(a);
}

module_init(retdemo_init);
module_exit(retdemo_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Return and unwind patterns");
```

Failure walk-through:

| `fail_at` | Fails in | Released | `insmod` result |
|----------:|----------|----------|-----------------|
| 0 | nowhere | (at `rmmod`) | success |
| 1 | goto version, rx | `c` | `ENOMEM` |
| 2 | goto version, tx | `rx`, `c` | `ENOMEM` |
| 3 | scoped version, tx | `rx`, `c`, then `a` | `ENOMEM` |

### 17.2 `retwatch.c`: watch error returns with a kretprobe

```c
// SPDX-License-Identifier: GPL-2.0
#include <linux/module.h>
#include <linux/kprobes.h>
#include <linux/err.h>
#include <linux/ktime.h>

static char *func = "do_sys_openat2";
module_param(func, charp, 0444);

struct inst_data {
	ktime_t entry;
};

static int on_entry(struct kretprobe_instance *ri, struct pt_regs *regs)
{
	struct inst_data *d = (struct inst_data *)ri->data;

	d->entry = ktime_get();
	return 0;	/* 0 = also run the return handler */
}

static int on_return(struct kretprobe_instance *ri, struct pt_regs *regs)
{
	struct inst_data *d = (struct inst_data *)ri->data;
	long ret = regs_return_value(regs);
	s64 ns = ktime_to_ns(ktime_sub(ktime_get(), d->entry));

	if (IS_ERR_VALUE(ret))
		pr_info_ratelimited("%s -> %ld (%pe) in %lld ns\n",
				    func, ret, ERR_PTR(ret), ns);
	return 0;
}

static struct kretprobe krp = {
	.handler	= on_return,
	.entry_handler	= on_entry,
	.data_size	= sizeof(struct inst_data),
	.maxactive	= 32,
};

static int __init retwatch_init(void)
{
	krp.kp.symbol_name = func;
	return register_kretprobe(&krp);
}

static void __exit retwatch_exit(void)
{
	unregister_kretprobe(&krp);
	pr_info("retwatch: missed %d returns\n", krp.nmissed);
}

module_init(retwatch_init);
module_exit(retwatch_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("kretprobe that reports error returns");
```

### 17.3 Build and run

```make
obj-m += retdemo.o retwatch.o
```

```sh
make -C /lib/modules/$(uname -r)/build M=$PWD modules
sudo insmod retdemo.ko fail_at=3     # expect: Cannot allocate memory
sudo insmod retwatch.ko              # then: cat /no/such/file
sudo dmesg | tail
sudo rmmod retwatch
```

Use a virtual machine for module experiments. If `do_sys_openat2` cannot be probed on your kernel, pass another symbol with `func=`.

---

## 18. Runnable userspace models

### 18.1 Error pointer arithmetic

```c
#include <stdio.h>
#include <errno.h>
#include <stdint.h>

#define MAX_ERRNO 4095
#define IS_ERR_VALUE(x) ((unsigned long)(x) >= (unsigned long)-MAX_ERRNO)

static inline void *ERR_PTR(long e)        { return (void *)e; }
static inline long  PTR_ERR(const void *p) { return (long)p; }
static inline int   IS_ERR(const void *p)  { return IS_ERR_VALUE((unsigned long)p); }

int main(void)
{
	int x;
	void *cases[] = { &x, NULL, ERR_PTR(-ENOMEM), ERR_PTR(-4095), ERR_PTR(-4096) };

	for (int i = 0; i < 5; i++)
		printf("%018lx IS_ERR=%d\n", (unsigned long)cases[i], IS_ERR(cases[i]));
	return 0;
}
```

Output (the first address varies):

```
0000007ffed7cd68bc IS_ERR=0
000000000000000000 IS_ERR=0
00fffffffffffffff4 IS_ERR=1
00fffffffffffff001 IS_ERR=1
00fffffffffffff000 IS_ERR=0
```

### 18.2 The raw syscall return protocol (x86-64)

```c
#include <stdio.h>
#include <errno.h>
#include <unistd.h>
#include <sys/syscall.h>

static long raw_syscall1(long nr, long a1)
{
	long ret;
	__asm__ volatile("syscall" : "=a"(ret) : "a"(nr), "D"(a1)
			 : "rcx", "r11", "memory");
	return ret;
}

int main(void)
{
	long raw = raw_syscall1(SYS_close, -1);
	printf("raw rax = %ld\n", raw);

	errno = 0;
	int r = close(-1);
	printf("libc    = %d, errno = %d\n", r, errno);
	return 0;
}
```

```
raw rax = -9
libc    = -1, errno = 9
```

### 18.3 Rust model of `Result`, `?` and `Drop`

```rust
// Userspace model of the kernel's Error / Result / Drop unwinding.
use std::num::NonZeroI32;

const MAX_ERRNO: i32 = 4095;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Error(NonZeroI32);
type Result<T = ()> = std::result::Result<T, Error>;

const ENOMEM: Error = Error(match NonZeroI32::new(-12) { Some(v) => v, None => panic!() });

impl Error {
    fn from_errno(e: i32) -> Error {
        match NonZeroI32::new(e) {
            Some(v) if (-MAX_ERRNO..0).contains(&e) => Error(v),
            _ => Error(NonZeroI32::new(-22).unwrap()), // -EINVAL
        }
    }
    fn to_errno(self) -> i32 { self.0.get() }
}

/// C int -> Result
fn to_result(ret: i32) -> Result {
    if ret < 0 { Err(Error::from_errno(ret)) } else { Ok(()) }
}

/// Result -> C int
fn from_result(f: impl FnOnce() -> Result<i32>) -> i32 {
    match f() {
        Ok(v) => v,
        Err(e) => e.to_errno(),
    }
}

struct Res(&'static str);
impl Drop for Res {
    fn drop(&mut self) { println!("  drop {}", self.0); }
}

fn acquire(name: &'static str, fail: bool) -> Result<Res> {
    if fail { return Err(ENOMEM); }
    println!("  acquire {name}");
    Ok(Res(name))
}

struct Ctx { _rx: Res, _tx: Res }

fn create(fail_at: u8) -> Result<Ctx> {
    let rx = acquire("rx", fail_at == 1)?;
    let tx = acquire("tx", fail_at == 2)?; // on error: rx dropped
    to_result(if fail_at == 3 { -5 } else { 0 })?; // on error: tx, then rx
    Ok(Ctx { _rx: rx, _tx: tx }) // ownership moves out, no drop here
}

/// Undo a side effect unless dismissed.
struct Rollback<F: FnMut()> { undo: F, armed: bool }
impl<F: FnMut()> Rollback<F> {
    fn new(undo: F) -> Self { Rollback { undo, armed: true } }
    fn dismiss(mut self) { self.armed = false; }
}
impl<F: FnMut()> Drop for Rollback<F> {
    fn drop(&mut self) { if self.armed { (self.undo)() } }
}

fn start(hw_ok: bool) -> Result {
    println!("  irq enable");
    let guard = Rollback::new(|| println!("  irq disable (rollback)"));
    to_result(if hw_ok { 0 } else { -5 })?;
    guard.dismiss();
    Ok(())
}

fn main() {
    for n in 0..4 {
        println!("fail_at={n}");
        let ret = from_result(|| create(n).map(|_ctx| 0));
        println!("  => {ret}");
    }
    println!("start(false) => {:?}", start(false));
    println!("size_of Result = {}", std::mem::size_of::<Result>());
}
```

```sh
rustc -O --edition 2021 returns.rs && ./returns
```

```
fail_at=0
  acquire rx
  acquire tx
  drop rx
  drop tx
  => 0
fail_at=1
  => -12
fail_at=2
  acquire rx
  drop rx
  => -12
fail_at=3
  acquire rx
  acquire tx
  drop tx
  drop rx
  => -5
  irq enable
  irq disable (rollback)
start(false) => Err(Error(-5))
size_of Result = 4
```

Read the output carefully:

- `fail_at=2`: only `rx` existed, so only `rx` is dropped.
- `fail_at=3`: locals drop in **reverse** declaration order (`tx`, `rx`).
- `fail_at=0`: struct **fields** drop in declaration order (`rx`, `tx`). If teardown order matters, order your fields accordingly.
- `Result` is 4 bytes: zero means `Ok`, so it costs the same as a C `int`.

---

## 19. Rust in the kernel

### 19.1 The types

```
  C                               Rust
  ------------------------        -------------------------------
  int: 0 / -errno                 Result            (= Result<()>)
  ssize_t: n / -errno             Result<usize>
  return -ENOMEM;                 return Err(ENOMEM);
  if (ret) return ret;            f()?;
  T * or ERR_PTR()                Result<T>
  T * or NULL (meaning absent)    Option<T>
  goto unwind                     Drop, ScopeGuard
```

`kernel::error::Error` wraps a non-zero `i32` that is always in `-MAX_ERRNO..0`. Constants live in `kernel::error::code` and are in the prelude.

### 19.2 Crossing the C boundary

| Helper | Direction |
|--------|-----------|
| `to_result(c_int)` | C status to `Result` |
| `from_err_ptr(ptr)` | C `ERR_PTR` to `Result<*mut T>` (does **not** reject NULL) |
| `Error::to_errno()` | `Error` to C integer |
| `from_result(closure)` | inside abstractions, turn a `Result` into the C return value |

```
  C core  --calls-->  extern "C" trampoline  --calls-->  your Rust fn -> Result<T>
  C core  <--int---   from_result()          <---------  Ok(v) / Err(e)
```

### 19.3 A sample module (not compiled here; check names against your tree)

```rust
// SPDX-License-Identifier: GPL-2.0
//! Return and cleanup patterns in Rust.

use kernel::prelude::*;

module! {
    type: RetDemo,
    name: "rust_retdemo",
    authors: ["you"],
    description: "Return patterns",
    license: "GPL",
}

struct RetDemo {
    rx: KVec<u8>,
}

fn make_buf(len: usize) -> Result<KVec<u8>> {
    if len == 0 {
        return Err(EINVAL);
    }
    let mut v = KVec::new();
    for _ in 0..len {
        v.push(0u8, GFP_KERNEL)?; // AllocError converts into Error (ENOMEM)
    }
    Ok(v) // ownership moves to the caller
}

impl kernel::Module for RetDemo {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        let rx = make_buf(64)?; // early return needs no labels
        pr_info!("loaded\n");
        Ok(RetDemo { rx })
    }
}

impl Drop for RetDemo {
    fn drop(&mut self) {
        pr_info!("unloading, {} bytes\n", self.rx.len());
    }
}
```

### 19.4 Rollback and pinned initialisation

For side effects with no owning type, the kernel provides `ScopeGuard`:

```rust
use kernel::types::ScopeGuard;

fn start(dev: &Dev) -> Result {          // `Dev` is illustrative
    dev.enable_irq();
    let guard = ScopeGuard::new(|| dev.disable_irq());
    dev.configure()?;                    // error => closure runs
    guard.dismiss();                     // success => keep IRQ enabled
    Ok(())
}
```

Objects that must not move (they contain a `Mutex`, list heads and so on) are built in place with `try_pin_init!`. If a later field fails, the fields already initialised are dropped for you.

### 19.5 What Rust does and does not solve

- `Result` is `#[must_use]`, so silently ignoring it warns.
- `?` cannot forget to set the error code.
- Ownership makes double free and use after move compile errors in safe code.
- Leaks are still possible (`core::mem::forget`, reference cycles).
- Rust does not prevent deadlock or choosing the wrong errno.
- **A kernel panic does not unwind.** `Drop` runs on normal returns, not on `panic!`, `unwrap()` failure or out-of-bounds indexing, which end in `BUG()`. Do not use `unwrap()` on fallible kernel paths.
- Inside `unsafe` FFI code you still have to know the C contract.

---

## 20. Bugs, debugging and review checklist

| Bug | Symptom | Catch it with |
|-----|---------|---------------|
| `!p` test on an ERR_PTR API | oops near `0xffff...fff4` | smatch, coccinelle |
| `ret` still 0 at `goto` | silent "success", later crash | smatch |
| positive errno returned | caller treats it as a count | review |
| return with lock held | hang; lockdep splat | lockdep, sparse `__must_hold` |
| return to userspace holding a lock | "lock held when returning to user space" | lockdep |
| missing unwind step | leak | kmemleak, fault injection |
| returning address of a local | stack corruption | compiler warning, KASAN |
| freeing a returned object (missing `no_free_ptr`) | use after free | KASAN |
| unsigned variable holding errno | check never fires | `-W` warnings, smatch |
| internal code (512+) reaching user | strange errno in apps | strace, review |

**Test the failure paths**, which normal runs never execute: `CONFIG_FAILSLAB`, `CONFIG_FAIL_PAGE_ALLOC`, function error injection, and KASAN plus kmemleak while you do it.

**Decoding an oops.** A faulting address like `fffffffffffffff4` is `-12`: someone dereferenced `ERR_PTR(-ENOMEM)` (possibly plus a field offset). `./scripts/faddr2line vmlinux func+0x1a/0x80` maps a trace entry to a source line.

**Checklist for any function**

1. What family is each callee's return (section 4)?
2. Is every failure checked with the right test?
3. Does every exit release exactly what is held at that point?
4. On success, who owns each resource now?
5. Is the error code meaningful, negative and not internal-only?
6. Is partial progress reported correctly?
7. May the caller's context handle it (atomic, IRQ, user memory)?

---

## 21. Exercises and source map

**Exercises**

1. Run `retdemo` with each `fail_at` value under KASAN and kmemleak.
2. Delete one `no_free_ptr()` and predict the bug before testing.
3. Write a misc device whose `read` sleeps on a wait queue. Test with signals, with and without `SA_RESTART`.
4. `strace` a program interrupted during `read` and `nanosleep`; find the restart codes.
5. Compare `objdump -dr` output of a function with `goto` and with `__free`.

**Where to read**

| Topic | Path |
|-------|------|
| errno values | `include/uapi/asm-generic/errno*.h`, `include/linux/errno.h` |
| error pointers | `include/linux/err.h` |
| cleanup | `include/linux/cleanup.h`, `Documentation/core-api/cleanup.rst` |
| style | `Documentation/process/coding-style.rst` |
| syscall entry (x86) | `arch/x86/entry/` |
| generic exit work | `kernel/entry/common.c`, `include/linux/irq-entry-common.h` or `entry-common.h` |
| signals and restart | `arch/x86/kernel/signal.c`, `kernel/signal.c` |
| return probes | `kernel/kprobes.c`, `kernel/trace/fgraph.c` |
| Rust errors | `rust/kernel/error.rs` |

## The model in five lines

1. A return moves control, delivers a value, settles ownership and restores context.
2. Know the callee's contract before testing its result.
3. Failure leaves no trace; success has a named owner.
4. Release in reverse order of acquisition.
5. The user boundary translates: `-errno` in a register becomes `errno` in libc, with signals and restarts decided on the way out.
