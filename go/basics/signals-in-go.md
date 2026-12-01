# Signals in Go: A Complete, In-Depth Guide

> From the Linux kernel up through the Go runtime to `os/signal`, with equivalent implementations in **C**, **Go** and **Rust**.
>
> **Note on accuracy:** internals below are described from the Go runtime source (`runtime/signal_unix.go`, `runtime/sigqueue.go`, `runtime/sigtab*.go`, `os/signal/*.go`) as of the Go 1.2x line. Function names and small details can shift between releases; when in doubt, read `$GOROOT/src/runtime/signal_unix.go`. The architecture and semantics are stable.

---

## Table of Contents

1. [The Big Picture (read this first)](#1-the-big-picture)
2. [Unix Signal Fundamentals](#2-unix-signal-fundamentals)
3. [How the Linux Kernel Delivers a Signal](#3-how-the-linux-kernel-delivers-a-signal)
4. [Async-Signal-Safety, EINTR, SA_RESTART](#4-async-signal-safety-eintr-sa_restart)
5. [The Go Runtime Signal Architecture](#5-the-go-runtime-signal-architecture)
6. [`os/signal` Internals](#6-ossignal-internals)
7. [Synchronous Signals, Panics, Preemption, Profiling](#7-synchronous-signals-panics-preemption-profiling)
8. [cgo, c-shared, os/exec, Windows](#8-cgo-c-shared-osexec-windows)
9. [Go API Reference and Exact Semantics](#9-go-api-reference-and-exact-semantics)
10. [Go Patterns (production-grade code)](#10-go-patterns)
11. [C Implementations](#11-c-implementations)
12. [Rust Implementations](#12-rust-implementations)
13. [Side-by-Side Comparison](#13-side-by-side-comparison)
14. [Pitfalls Checklist](#14-pitfalls-checklist)
15. [Debugging and Observability](#15-debugging-and-observability)
16. [Mental-Model Summary and Exercises](#16-mental-model-summary-and-exercises)

---

## 1. The Big Picture

A **signal** is a tiny asynchronous notification delivered by the kernel to a process (or a specific thread). It carries almost no data: essentially *"signal number N happened"* plus an optional `siginfo_t` (sender PID/UID, fault address, etc.).

The core difficulty with signals is that a handler can interrupt your code **at any instruction**, on **any thread**, including in the middle of `malloc`, holding a lock, or halfway through updating a data structure. C programmers must obey severe restrictions inside handlers. Go solves this with one idea:

> **The Go runtime installs a tiny, restricted, allocation-free C-like handler. That handler does nothing but flip a bit in a lock-free bitmask and wake a goroutine. All real work happens later in ordinary goroutines, delivered over channels.**

```text
   KERNEL                 GO RUNTIME (signal context)         ORDINARY GO CODE
 ┌─────────┐   async    ┌───────────────────────────┐ wake  ┌───────────────────────┐
 │ signal  │ ─────────► │ sigtramp → sighandler     │ ────► │ os/signal.loop()      │
 │ pending │            │   → sigsend: set bit only │       │   → process()         │
 └─────────┘            │   (no malloc, no locks)   │       │   → chan <- os.Signal │
                        └───────────────────────────┘       │   → YOUR goroutine    │
                                                            └───────────────────────┘
        "dangerous, restricted world"                       "safe, normal Go world"
```

Every design decision in this document (the bitmask, the notes, the non-blocking channel send, the buffered-channel requirement, signal coalescing) follows from this: **do the minimum in the signal context, hop to a normal context as fast as possible.** The self-pipe trick in C, `signalfd`, `signal-hook` and `tokio::signal` in Rust are all the same idea.

---

## 2. Unix Signal Fundamentals

### 2.1 Signal lifecycle

```text
 GENERATED ───────► PENDING ───────► DELIVERED ───────► (handler returns / process dies / stops)
 (kill, fault,      (recorded in      (kernel runs the
  timer, tty,        a bitmask, not    disposition at the
  child exit...)     yet acted on)     next safe point)
        │                 ▲
        │                 │ stays pending while BLOCKED (masked)
        └─────────────────┘
```

- **Generated:** by `kill(2)`, `tgkill(2)`, `raise(3)`, a terminal (Ctrl-C), a CPU fault (SIGSEGV), a timer (SIGALRM), a child changing state (SIGCHLD), a broken pipe (SIGPIPE), etc.
- **Pending:** generated but not yet delivered. Standard signals are a **set** (one bit per signal), not a queue.
- **Delivered:** the kernel carries out the signal's *disposition*.
- **Blocked (masked):** delivery is postponed; the signal stays pending until unblocked.

### 2.2 The three dispositions

| Disposition | Meaning |
|---|---|
| `SIG_DFL` | Default action: terminate, terminate+core, stop, continue, or ignore (depends on the signal). |
| `SIG_IGN` | Discard the signal. |
| handler | Call a function you supplied (`sigaction`). |

**`SIGKILL` and `SIGSTOP` can never be caught, blocked or ignored.** Go's `signal.Notify(c, syscall.SIGKILL)` silently does nothing.

### 2.3 Common Linux signals

| # | Name | Default | Typical source / meaning |
|--:|---|---|---|
| 1 | SIGHUP | terminate | Terminal closed; daemons reuse it for "reload config" |
| 2 | SIGINT | terminate | Ctrl-C |
| 3 | SIGQUIT | core | Ctrl-\ ; Go prints all goroutine stacks and exits (status 2) |
| 4 | SIGILL | core | Illegal instruction |
| 5 | SIGTRAP | core | Breakpoint / debugger |
| 6 | SIGABRT | core | `abort()` |
| 7 | SIGBUS | core | Bad memory access (alignment, truncated mmap file) |
| 8 | SIGFPE | core | Arithmetic fault (integer divide by zero) |
| 9 | SIGKILL | terminate | **Uncatchable** kill |
| 10 | SIGUSR1 | terminate | User-defined |
| 11 | SIGSEGV | core | Invalid memory reference |
| 12 | SIGUSR2 | terminate | User-defined |
| 13 | SIGPIPE | terminate | Write to pipe/socket with no reader |
| 14 | SIGALRM | terminate | `alarm()` / `setitimer` |
| 15 | SIGTERM | terminate | Polite "please exit" (what `kill`, Kubernetes, systemd send first) |
| 17 | SIGCHLD | ignore | Child exited/stopped/continued |
| 18 | SIGCONT | continue | Resume a stopped process |
| 19 | SIGSTOP | stop | **Uncatchable** stop |
| 20 | SIGTSTP | stop | Ctrl-Z |
| 21/22 | SIGTTIN/SIGTTOU | stop | Background process reading/writing the tty |
| 23 | SIGURG | ignore | Urgent socket data. **Go uses it internally for goroutine preemption** |
| 26 | SIGVTALRM | terminate | Virtual timer |
| 27 | SIGPROF | terminate | Profiling timer (Go's CPU profiler) |
| 28 | SIGWINCH | ignore | Terminal resized |
| 31 | SIGSYS | core | Bad syscall (seccomp) |
| 34–64 | SIGRTMIN..SIGRTMAX | terminate | Real-time signals: **queued**, carry a payload |

Numbers shown are x86/ARM Linux. They differ on macOS/BSD (e.g. SIGUSR1 = 30). Always use names, never numbers.

### 2.4 Synchronous vs asynchronous signals

| Kind | Examples | Generated by | Delivered to |
|---|---|---|---|
| **Synchronous** (a.k.a. traps) | SIGSEGV, SIGBUS, SIGFPE, SIGILL, SIGTRAP | The faulting instruction itself | *The thread that executed it*, immediately |
| **Asynchronous** | SIGINT, SIGTERM, SIGHUP, SIGUSR1, SIGCHLD | Something external (or `kill` called by anyone) | Any eligible thread, at some point |

A SIGSEGV sent by `kill -SEGV` is *not* synchronous: it is treated as an external signal. Go distinguishes the two (`sigFromUser()` vs a real fault, see §7).

### 2.5 Process-directed vs thread-directed

```text
 kill(pid, sig)  ─────► PROCESS-directed ─► kernel picks ANY thread that does not block it
 tgkill(pid,tid) ─────► THREAD-directed  ─► that exact thread
 raise(sig)      ─────► THREAD-directed  ─► calling thread
 CPU fault       ─────► THREAD-directed  ─► the faulting thread
 pthread_kill    ─────► THREAD-directed
```

**Consequence for Go:** a process-directed SIGINT may run its handler on *any* OS thread (M) of the runtime. That is why the runtime handler must be safe on any M, and why each M has its own dedicated signal stack (§5.4).

### 2.6 Signal masks

Every **thread** has a signal mask (blocked set). Rules:

- `sigprocmask` (single-threaded) / `pthread_sigmask` (multi-threaded) change the calling thread's mask.
- A new thread **inherits the mask** of its creator.
- `fork` child inherits the mask and dispositions. `execve` resets caught handlers to `SIG_DFL`, **preserves `SIG_IGN`** and **preserves the mask**.
- While a handler runs, the signal being handled is blocked automatically (unless `SA_NODEFER`), plus anything in `sa_mask`.

The classic design: **block signals in all threads, then dedicate one thread to `sigwait`** (or use `signalfd`). Avoids handlers entirely.

### 2.7 Standard signals coalesce; real-time signals queue

```text
 Standard:   kill(SIGUSR1) x5 while blocked  ──►  pending bit set ──►  handler runs ONCE
 Real-time:  sigqueue(SIGRTMIN, v) x5        ──►  5 queued entries ──►  handler runs 5 times (with payload)
```

You **cannot count** standard signals. Design for "something happened, go look at the state". Go inherits this: the runtime's own `sig.mask` is a bitmask, so duplicates collapse again, even for real-time signals.

### 2.8 `sigaction` (the only correct API)

```c
struct sigaction {
    void (*sa_handler)(int);                         /* simple handler            */
    void (*sa_sigaction)(int, siginfo_t *, void *);  /* with SA_SIGINFO           */
    sigset_t sa_mask;                                /* extra signals to block while in handler */
    int      sa_flags;
};
```

| Flag | Effect |
|---|---|
| `SA_RESTART` | Auto-restart interrupted slow syscalls (`read`, `accept`, ...) instead of failing with `EINTR` |
| `SA_SIGINFO` | Use 3-arg handler; get `siginfo_t` (sender pid, fault address, `si_code`) and `ucontext_t` |
| `SA_ONSTACK` | Run the handler on the alternate stack from `sigaltstack` (**mandatory for Go-compatible handlers**) |
| `SA_NODEFER` | Don't block the signal during its own handler |
| `SA_RESETHAND` | One-shot: reset to `SIG_DFL` upon entry |
| `SA_NOCLDSTOP` / `SA_NOCLDWAIT` | SIGCHLD refinements |

Never use legacy `signal(2)`: its semantics differ across systems.

### 2.9 Terminal signals and process groups

```text
 Terminal (tty) ─────────────────────────────────────────────
   Ctrl-C ──► kernel tty driver ──► SIGINT to the ENTIRE FOREGROUND PROCESS GROUP
                                          │
        shell ─┬─ pgid 100 (foreground job): ./myapp ── child1 ── child2  ← all receive SIGINT
               └─ pgid 200 (background job): ... does NOT receive it

   kill -TERM 1234     → only PID 1234
   kill -TERM -100     → every process in group 100 (negative PID = group)
```

This matters when a Go program spawns children: Ctrl-C hits parent *and* children unless the child is in its own group (`SysProcAttr{Setpgid: true}`).

### 2.10 PID 1 is special

Inside a container, your app is often PID 1. The kernel does **not** apply default signal actions to PID 1 for signals sent from within its PID namespace: a signal with `SIG_DFL` is simply ignored. Therefore:

- A PID-1 process must install explicit handlers for `SIGTERM`/`SIGINT` (in Go: `signal.Notify`/`NotifyContext`), or Kubernetes' SIGTERM will be ignored, and after the grace period you get `SIGKILL`.
- PID 1 must also reap zombie children. Use an init (`docker run --init`, `tini`, `dumb-init`) or write a proper reaper.

---

## 3. How the Linux Kernel Delivers a Signal

### 3.1 Data structures and delivery path

```text
  SENDER                           KERNEL
 ──────────                 ──────────────────────────────────────────────────
 kill(pid,SIGTERM)  ─────►  send_signal()
 tgkill / raise      ───►     │
 fault in CPU        ───►     ├─ process-directed → signal_struct.shared_pending   (bitmask + queue)
 timer / tty / pipe  ───►     └─ thread-directed  → task_struct.pending            (bitmask + queue)
                              │
                              ├─ pick a thread that does not block it
                              └─ set TIF_SIGPENDING on that thread; kick it (IPI/wakeup) if sleeping

   Target thread is either:
     (a) running user code   → interrupted at the next kernel→user transition
     (b) in a syscall/blocked→ syscall aborted with -EINTR / -ERESTARTSYS
     (c) sleeping            → woken (interruptible sleep)

   On the way back to user mode (exit_to_user_mode_loop):
        if TIF_SIGPENDING  →  get_signal()  →  dequeue_signal()
                                   │
                  ┌────────────────┼──────────────────┐
              SIG_IGN           SIG_DFL             handler
              (drop)       (terminate/stop/...)   setup_rt_frame()
                                                     │
                                          builds a signal frame on the (alt) user stack,
                                          sets RIP = handler, RDI = signo, RSI = &siginfo, RDX = &ucontext,
                                          return address = sa_restorer (calls rt_sigreturn)
```

### 3.2 The signal frame (x86-64 Linux)

```text
   high addresses
 ┌───────────────────────────────────┐
 │ interrupted code's stack frames   │
 ├───────────────────────────────────┤
 │ 128-byte "red zone" (skipped!)    │  ← leaf functions may use memory below RSP; kernel steps over it
 ├───────────────────────────────────┤
 │ FP/SIMD state (xsave area)        │  ← can be several KB with AVX-512
 │ ucontext_t                        │  ← all GPRs, RIP, RSP, EFLAGS, saved sigmask, uc_stack
 │ siginfo_t                         │  ← si_signo, si_code, si_pid, si_uid, si_addr, ...
 │ return address → __restore_rt     │  ← libc/runtime stub:  mov $15,%eax ; syscall (rt_sigreturn)
 └───────────────────────────────────┘ ← RSP when handler starts
   low addresses

 handler returns → pops to stub → rt_sigreturn syscall
        → kernel restores registers + signal mask FROM ucontext → resume interrupted code
```

Two very important consequences:

1. **The handler can edit `ucontext_t`.** `rt_sigreturn` restores whatever is in it. Go exploits this: for SIGSEGV it rewrites the saved `RIP` so that, upon return from the handler, the thread "calls" `runtime.sigpanic` (§7.1). The Go profiler and async preemption use the same trick.
2. **The frame lives on a stack.** If the thread's stack is the one that overflowed or is in a weird state (Go goroutine stacks are tiny and growable), pushing a frame there would be fatal. Hence `sigaltstack` + `SA_ONSTACK`.

### 3.3 Where "pending" and "blocked" show up in `/proc`

```text
 $ grep -E 'Sig|Shd' /proc/<pid>/status
 SigQ:   0/62987             queued rt-signals / limit
 SigPnd: 0000000000000000    thread-pending set
 ShdPnd: 0000000000000000    process-wide pending set
 SigBlk: 0000000000000000    blocked mask (this thread)
 SigIgn: 0000000000001000    ignored set      (bit n-1 for signal n)
 SigCgt: 0000000180014a07    caught set (has a handler) - a Go program shows MANY bits set
```

---

## 4. Async-Signal-Safety, EINTR, SA_RESTART

### 4.1 Why handlers are dangerous

A handler interrupts arbitrary code. If the interrupted code was inside `malloc` holding the heap lock and the handler calls `malloc`: **deadlock** (non-reentrant). Same for `printf` (stdio locks), `pthread_mutex_lock`, any C++/Rust allocation, etc.

POSIX defines a short list of **async-signal-safe** functions (`man 7 signal-safety`): `write`, `read`, `_exit`, `kill`, `raise`, `sigaction`, `sigprocmask`, `signal`, `open`, `close`, `pipe`, `getpid`, `sem_post`, and a few more. Not on the list: `printf`, `malloc`, `free`, `pthread_mutex_*`, `exit`, anything that allocates.

**Rules for a C handler:**
1. Only touch `volatile sig_atomic_t` or lock-free atomics.
2. Only call async-signal-safe functions.
3. **Save and restore `errno`** (the handler may clobber the interrupted code's `errno`).
4. Do the minimum, set a flag, or `write()` one byte to a pipe, and return.

### 4.2 The check-then-sleep race

```c
while (!flag)       /* ← signal arrives HERE, flag set, but... */
    pause();        /* ...we now sleep forever waiting for the NEXT signal */
```

Fix: block the signal, test the flag, then atomically unblock-and-sleep with `sigsuspend()`; or use the self-pipe / `signalfd` / `sigwait` designs (§11).

### 4.3 `EINTR` and `SA_RESTART`

When a signal handler interrupts a blocking syscall:

- Without `SA_RESTART`: the syscall returns `-1`, `errno = EINTR`. **You must retry.**
- With `SA_RESTART`: the kernel transparently restarts *most* syscalls. Not all: `epoll_wait`, `select`, `poll`, `nanosleep`, `sleep` and some others are **never** restarted.

**Go:** the runtime installs handlers with `SA_RESTART`, and the standard library retries on `EINTR` internally (e.g. `os`/`internal/poll` use `ignoringEINTR`). Go programmers essentially never see `EINTR` unless calling raw `syscall.Syscall` directly. This is why the Go runtime requires that C code installing handlers also use `SA_RESTART` (or be prepared to see `EINTR` from Go's side).

---

## 5. The Go Runtime Signal Architecture

### 5.1 End-to-end architecture (real components)

```text
╔══════════════════════════════════════════════════════════════════════════════════════════╗
║                                       LINUX KERNEL                                       ║
║          kill/tgkill/tty/timer/fault  ──►  pending set  ──►  rt_sigframe on gsignal stack ║
╚══════════════════════════════════════════╤═══════════════════════════════════════════════╝
                                           │ handler entry (sigaction installed by runtime.initsig)
                                           ▼
 ┌─────────────────────────────────────────────────────────────────────────────────────────┐
 │  SIGNAL CONTEXT  (runs on the M's gsignal stack; no goroutine scheduling, no allocation) │
 │                                                                                         │
 │  runtime.sigtramp            (assembly: sets up ABI, calls Go)                          │
 │      └► runtime.sigtrampgo   (finds g/m via TLS; adjustSignalStack; switches g→gsignal) │
 │             └► runtime.sighandler(sig, info, ctxt, gp)                                  │
 │                    │                                                                    │
 │                    ├── SIGPROF         → sigprof()            (CPU profiler sample)     │
 │                    ├── SIGURG          → doSigPreempt()       (async preemption)        │
 │                    ├── sync fault      → set up sigpanic      (SIGSEGV/BUS/FPE → panic) │
 │                    ├── "wanted" signal → sigsend(sig)  ───────────────┐                 │
 │                    └── else per sigtable flags: ignore / die / throw  │                 │
 └───────────────────────────────────────────────────────────────────────┼─────────────────┘
                                                                         │ lock-free
                                                                         ▼
 ┌─────────────────────────────────────────────────────────────────────────────────────────┐
 │  runtime/sigqueue.go    var sig struct {                                                │
 │       note   note      // futex-like sleep/wake                                         │
 │       mask   [..]uint32// PENDING bits, set by sigsend (handler), cleared by recv       │
 │       wanted [..]uint32// signals someone called Notify for                             │
 │       ignored[..]uint32// signals set to ignore                                         │
 │       recv   [..]uint32// local copy being drained by signal_recv                       │
 │       state  atomic.Uint32 // sigIdle | sigReceiving | sigSending                       │
 │   }                                                                                     │
 │   sigsend(): if wanted: set mask bit (dup collapses), notewakeup(&sig.note) if sleeping │
 └───────────────────────────────────────────────┬─────────────────────────────────────────┘
                                                 │ signal_recv() blocks in notetsleepg
                                                 ▼
 ┌─────────────────────────────────────────────────────────────────────────────────────────┐
 │  ORDINARY GOROUTINE WORLD                                                               │
 │                                                                                         │
 │  os/signal.loop()      (one goroutine, started lazily on first Notify via sync.Once)    │
 │      for { process(syscall.Signal(signal_recv())) }                                     │
 │                                                                                         │
 │  os/signal.process(sig):                                                                │
 │      handlers.Lock()                                                                    │
 │      for c, h := range handlers.m {                                                     │
 │          if h.want(n) { select { case c <- sig:      // delivered                       │
 │                                  default: } }        // channel full → DROPPED silently │
 │                                                                                         │
 │        ┌───────────────┐  ┌───────────────┐  ┌──────────────────┐                       │
 │        │ chan os.Signal│  │ chan os.Signal│  │ NotifyContext's  │   (fan-out to every   │
 │        │ (yours, cap 1)│  │ (lib A)       │  │ chan (cap 1)     │    registered channel) │
 │        └───────┬───────┘  └───────┬───────┘  └────────┬─────────┘                       │
 │                ▼                  ▼                   ▼                                 │
 │         <-sigs in main      <-sigs in lib       ctx.Done() closes                       │
 └─────────────────────────────────────────────────────────────────────────────────────────┘
```

### 5.2 `sigtable` and per-signal flags

`runtime/sigtab_linux_generic.go` has one row per signal with behavior flags:

| Flag | Meaning |
|---|---|
| `_SigNotify` | `signal.Notify` can request this signal. |
| `_SigKill` | If nobody asked for it, **exit** (die from the signal). |
| `_SigThrow` | If nobody asked for it, **crash** with `fatal error` and a goroutine dump. |
| `_SigPanic` | If it's a real fault in program code, convert to a **Go panic**. |
| `_SigDefault` | Don't install a Go handler at startup; keep OS default unless Notify is used (job-control signals). |
| `_SigGoExit` | Exit silently with success status (used for some platform specifics). |
| `_SigSetStack` | Handler must be installed with `SA_ONSTACK`. |
| `_SigUnblock` | Always unblock the signal when running the handler (needed for sync faults). |
| `_SigIgn` | Ignore by default if nobody asked for it. |

Representative rows (Linux):

| Signal | Flags | Resulting default behavior in a Go program |
|---|---|---|
| SIGHUP | Notify, Kill | Process exits (status via signal) |
| SIGINT | Notify, Kill | Process exits |
| SIGTERM | Notify, Kill | Process exits |
| SIGQUIT | Notify, Throw | Dumps all goroutine stacks, exit status 2 |
| SIGABRT | Notify, Throw | Same dump |
| SIGILL, SIGTRAP, SIGSYS | Throw, Unblock | Crash with dump |
| SIGSEGV, SIGBUS, SIGFPE | Panic, Unblock | Go panic (`runtime error: ...`) if from Go code; otherwise crash |
| SIGPIPE | Notify | Swallowed, except for writes to fd 1/2 (see §7.4) |
| SIGUSR1, SIGUSR2, SIGALRM | Notify | **Ignored** unless `Notify`'d *(runtime handler swallows)* |
| SIGCHLD, SIGURG, SIGWINCH | Notify, Ignore | Ignored unless Notify'd |
| SIGCONT, SIGTSTP, SIGTTIN, SIGTTOU | Notify, Default, Ignore | OS default (stop/continue) unless Notify'd |
| SIGPROF | Notify, Unblock | Runtime profiler |
| SIGKILL, SIGSTOP | none | Uncatchable |

> Note: SIGUSR1/SIGUSR2 default is *terminate* at the OS level, but a Go program **ignores** them unless you `Notify`, because the runtime handler is installed and drops unwanted `_SigNotify`-only signals. A subtle but real difference from C.

### 5.3 Startup: `runtime.initsig`

At process start (before `main.main`), for every signal `i` in `sigtable`:

1. Query the current disposition (`getsig`) and remember it in `fwdSig[i]` (needed for forwarding in cgo scenarios).
2. Decide whether to install a Go handler (`sigInstallGoHandler(i)`):
   - Skip `SIGHUP`/`SIGINT` **if they were `SIG_IGN` at startup** (so `nohup ./app &` keeps working).
   - Skip `SIGPIPE` in `-buildmode=c-archive/c-shared` if the host program handles it.
   - Skip signals flagged `_SigDefault`, and signals a non-Go host already handles in shared-library mode.
3. Install with `setsig(i, sigtramp)` using flags `SA_SIGINFO | SA_ONSTACK | SA_RESTART | SA_RESTORER`, and an `sa_mask` of **all signals** (no nested signal handlers while the Go handler runs).

Result: a plain `package main` Go binary has handlers installed for dozens of signals from the first instruction of `main`. Confirm with `grep SigCgt /proc/<pid>/status`.

### 5.4 Per-thread (M) state: gsignal, sigaltstack, masks

```text
  One Go OS thread (M)
 ┌──────────────────────────────────────────────────────────────────────────┐
 │ m.g0       → system stack (scheduler, GC, cgo callbacks run here)        │
 │ m.curg     → current user goroutine (small growable stack on heap)       │
 │ m.gsignal  → dedicated 32 KB signal-handling "goroutine" and stack  ◄──── │ kernel pushes the signal
 │ m.sigmask  → saved mask                                                   │  frame here via sigaltstack
 │ sigaltstack(m.gsignal.stack)  (installed in minitSignalStack)             │
 └──────────────────────────────────────────────────────────────────────────┘

  Why? Goroutine stacks are tiny/relocatable and could be nearly full.
  The kernel switches RSP to the alt stack BEFORE building the frame (SA_ONSTACK),
  so the handler always has a safe 32 KB stack independent of whatever goroutine was running.
```

- `newm` creates threads with all signals blocked, then `minit()` sets up `gsignal` + `sigaltstack` and unblocks what is needed (`minitSignalMask`), so there is no window where a signal hits a thread without a signal stack.
- Goroutines have **no** signal mask; the mask belongs to the M. Goroutines migrate across Ms, so you cannot meaningfully "block a signal for this goroutine". (`runtime.LockOSThread` pins a goroutine to an M but still doesn't give you a safe per-goroutine mask story. Don't.)

### 5.5 The handler decision tree

```text
 sigtrampgo(sig, info, ctx)
   │  gp := sigFetchG()          // g from TLS; may be nil on a non-Go thread (cgo)
   │  adjustSignalStack(...)     // handle: signal arrived on non-gsignal stack (foreign thread)
   │  setg(gp.m.gsignal)
   ▼
 sighandler(sig, info, ctxt, gp)
   │
   ├─ sig == SIGPROF? ───────────────► sigprof(pc, sp, lr, gp, mp);  return
   │
   ├─ sig == SIGTRAP and in debug call? ► handled by debugger-call machinery
   │
   ├─ sig == SIGURG (sigPreempt) && !asyncpreemptoff
   │         └──────────────────────► doSigPreempt(gp, ctxt)         // may rewrite saved PC
   │                                  (continues to fall through: SIGURG may ALSO be Notify'd by user)
   │
   ├─ flags := sigtable[sig].flags
   │
   ├─ FAULT from program (not sigFromUser) && flags&_SigPanic ?
   │         ├─ gp.sig = sig; gp.sigcode0/1; gp.sigpc = pc
   │         └─ c.preparePanic(sig, gp)   // rewrite ctx so that on return we're "calling" sigpanic
   │            return
   │
   ├─ sigFromUser (kill/tgkill/etc.) || flags&_SigNotify ?
   │         └─ if sigsend(sig) { return }      // someone wants it: queue it, done
   │
   ├─ sigFromUser && signal_ignored(sig) ► return
   │
   ├─ flags&_SigKill  ─────► dieFromSignal(sig)  // restore SIG_DFL, unblock, raise(sig) → process dies by signal
   │
   ├─ flags&(_SigThrow|_SigPanic) == 0 ► return  // swallow (SIGUSR1, SIGPIPE, SIGWINCH, ... unwanted)
   │
   └─ else: print "fatal error: unexpected signal", PC, registers, goroutine traces → exit(2)
```

(Condensed; the real function has extra special cases for cgo, `SIGSEGV` during non-Go code, `throwsplit`, `panicking` re-entrancy, and platform quirks.)

### 5.6 The lock-free queue: `sigsend` / `signal_recv`

The handler runs in a context where it must not take ordinary locks or allocate. `runtime/sigqueue.go` communicates with the goroutine using only atomics and a `note` (a futex-style one-shot sleep/wake primitive).

```text
   state machine (sig.state):

                 sigsend() finds                      signal_recv() has nothing
                 state==Receiving                     to drain
          ┌─────────────────────────┐          ┌────────────────────────┐
          ▼                         │          │                        │
   ┌────────────┐  recv starts   ┌──┴──────────┴──┐  sigsend() while  ┌────────────┐
   │  sigIdle   │ ─────────────► │  sigReceiving  │ ◄──────────────── │ sigSending │
   │   (0)      │                │ (sleeping on   │   CAS contention   │ (handler   │
   └────────────┘ ◄───────────── │  sig.note)     │                    │  mid-send) │
          ▲        wake+drain    └───────┬────────┘                    └────────────┘
          │                              │ notewakeup(&sig.note)
          └──────────────────────────────┘

   sigsend(s):                                  signal_recv():
     if !wanted(s) return false                   for {
     for {                                           // drain local copy first
        if mask bit s already set → return true      for each bit in sig.recv: clear it, return signal
          (COALESCED: duplicate dropped)             // refill from sig.mask
        CAS-set mask bit s                           copy+clear sig.mask → sig.recv
        break                                        if nothing: sleep on sig.note
     }                                             }
     wake receiver if state==Receiving
     return true
```

Key points:
- **Bitmask, not queue:** two identical signals before `signal_recv` runs collapse into one. Combined with the kernel's own coalescing, *you can lose counts at two layers*.
- **No allocation, no mutex, no channel op in the handler:** only atomic CAS and a futex wake.
- **One reader:** `signal_recv` is `linkname`-bound into `os/signal` and called only from `os/signal.loop`.

---

## 6. `os/signal` Internals

### 6.1 Structure

```text
 os/signal package state
 ┌────────────────────────────────────────────────────────────────────┐
 │ var handlers struct {                                              │
 │     sync.Mutex                                                     │
 │     m   map[chan<- os.Signal]*handler      // per-channel wanted set │
 │     ref [numSig]int64                      // refcount per signal   │
 │     stopping []stopping                    // in-flight Stop()      │
 │ }                                                                  │
 │ type handler struct { mask [(numSig+31)/32]uint32 }                │
 └────────────────────────────────────────────────────────────────────┘
        ▲ Notify(c, sigs...)                 │ process(sig)
        │  1. watchSignalLoopOnce.Do(go loop) │  for each registered channel that wants sig:
        │  2. handlers.m[c].set(n)            │     non-blocking send
        │  3. handlers.ref[n]++               │
        │  4. if first ref: enableSignal(n)   │
        │     → runtime.signal_enable(n)      │
        │       → sigenable(n): mark wanted,  │
        │         install Go handler if the   │
        │         runtime hadn't (or restore  │
        │         from SIG_IGN)               │
```

### 6.2 Behavior details that matter

- **`Notify(c)` with no signals** means *all* signals. That includes `SIGURG` (Go's preemption signal, firing constantly under load) and `SIGCHLD`/`SIGWINCH`, so you will see surprising "noise". Filter explicitly.
- **Delivery is a non-blocking send.** If `c` is full, the signal is **dropped without notice**. Hence the rule: *always use a buffered channel*, capacity ≥ number of distinct signals you expect to arrive before you read (at least 1). `go vet` (`sigchanyzer`) flags unbuffered channels.
- **`Stop(c)`** unregisters `c`; it **waits until no signal is still being delivered to it** (`signalWaitUntilIdle`) and, if it was the last channel for a signal, calls `disableSignal`, restoring the runtime's *default* handling for that signal (e.g. SIGINT → die again). After `Stop(c)` returns, no more values arrive on `c`.
- **`Reset(sigs...)`** removes *all* channels for those signals. **`Ignore(sigs...)`** sets `SIG_IGN` semantic (runtime-level `sigignore`) and removes channels; `Ignored(sig)` queries it. A later `Notify` undoes `Ignore`.
- **Startup-ignored SIGHUP/SIGINT:** if the program was launched with those ignored (`nohup`), the Go runtime leaves them ignored. If you `Notify` for them, they become un-ignored; when the last `Stop`/`Reset` happens, they return to ignored.
- **Multiple Notify channels** each get their own copy, so independent libraries can listen without interfering.
- **`NotifyContext(parent, sigs...)`** (Go 1.16+) creates a buffered(1) channel and a context cancelled on the first signal; the returned `stop` function must be called (it `Stop`s the channel and cancels). Crucial trick: call `stop()` right after the first signal to **restore default behavior**, so a second Ctrl-C force-kills a hung shutdown.

### 6.3 Sequence of a Notify'd SIGTERM

```text
 time ─►
 kernel      : SIGTERM pending on thread M3
 M3 (signal) : sigtramp → sighandler → sigsend(15): mask bit set, notewakeup()        ~ microseconds
 M3          : sigreturn → interrupted goroutine resumes (nothing else changed)
 loop() G    : wakes (runnable) → signal_recv returns 15 → process(15)
 process     : lock handlers; for each chan: select{ case c<-sig: default: }
 main G      : <-sigs unblocks → your shutdown code runs (normal Go, can allocate, lock, log...)
```

---

## 7. Synchronous Signals, Panics, Preemption, Profiling

### 7.1 SIGSEGV/SIGBUS/SIGFPE → Go panics (`sigpanic`)

```go
var p *int
fmt.Println(*p)   // nil deref
```

```text
 CPU: MOV (%rax),%rbx with rax=0  ──► page fault ──► kernel sends SIGSEGV (thread-directed, synchronous)
   │
   ▼
 sighandler: not from user, flags&_SigPanic, running Go code
   │  gp.sig = SIGSEGV ; gp.sigpc = faulting PC ; gp.sigcode1 = fault address (0)
   │  c.preparePanic():  edit saved context:
   │        push faulting PC as if it were a CALL return address
   │        set RIP = runtime.sigpanic
   ▼  handler returns → rt_sigreturn
 thread resumes executing runtime.sigpanic ON THE GOROUTINE STACK, appearing to be called from the faulting instruction
   │
   ▼
 sigpanic(): addr < 4096 ? panicmem() ("invalid memory address or nil pointer dereference")
             else           panicmemAddr(addr)
             SIGFPE → panicdivide / panicfloat
   ▼
 normal panic machinery: deferred functions run, recover() works.
```

Consequences:
- **Nil derefs and integer divide-by-zero are recoverable panics, not process crashes.** The "signal handler" literally resumes in a panicking goroutine.
- If the fault happens in **non-Go code (cgo/C)** or while the runtime itself is in a bad state (inside `runtime` on g0, holding scheduler locks, `throwsplit`), it cannot panic safely → `fatal error: unexpected signal during runtime execution` + `[signal SIGSEGV ...]` and exit 2. Set `GOTRACEBACK=crash` to get a core dump.
- **`runtime/debug.SetPanicOnFault(true)`** (per goroutine) turns faults on *non-nil-region addresses* (e.g. unmapped/mmap'd regions, `syscall.Mmap` truncated files) into recoverable panics, instead of fatal crashes.
- **`signal.Notify(c, syscall.SIGSEGV)`** only receives SIGSEGV from `kill`, never real hardware faults (those always take the panic path).

### 7.2 Async preemption via SIGURG (Go 1.14+)

Tight loops without function calls used to be non-preemptible (GC stop-the-world could hang). Now:

```text
  sysmon / GC / scheduler wants goroutine G on M to yield
        │
        ▼ preemptM(mp)  →  tgkill(pid, tid_of_M, SIGURG)   (thread-directed)
        │
  M: handler → sighandler → sig == sigPreempt → doSigPreempt(gp, ctxt)
        │    wantAsyncPreempt(gp) && isAsyncSafePoint(gp, pc, sp, lr)?
        │       yes → ctxt.pushCall(asyncPreempt)   // rewrite saved PC to call asyncPreempt
        ▼ return from handler → thread runs asyncPreempt: saves ALL registers, calls into scheduler, G yields
```

Why SIGURG? It is almost never used by real programs, ignored by default, not used by debuggers, and doesn't interrupt syscalls in surprising ways. Disable with `GODEBUG=asyncpreemptoff=1` (diagnosis only).

**Practical impact:** if you `signal.Notify(c)` for *all* signals, you receive a stream of `SIGURG`s. Also `strace` shows a flood of `SIGURG`: that's the Go scheduler, not a bug.

### 7.3 SIGPROF and CPU profiling

`pprof.StartCPUProfile` → `setcpuprofilerate` → `setitimer(ITIMER_PROF)` (or per-thread timers on Linux, `timer_create`) → kernel sends `SIGPROF` → handler calls `sigprof()`, which walks the stack of the interrupted goroutine **from signal context** and records into a lock-free buffer. This is why stack-walking code must be allocation-free and extremely careful.

### 7.4 SIGPIPE

```text
 write() to a pipe/socket whose reader is gone
        │
        ▼ kernel sends SIGPIPE to the writing thread (and write returns EPIPE)
 Go runtime handler: SIGPIPE has _SigNotify only → swallowed (if nobody Notify'd)
        │
 os package, after write fails with EPIPE:
        ├─ fd is 1 or 2 (stdout/stderr)?  → os.sigpipe(): raise real SIGPIPE with default action → process dies   (so `./app | head` terminates, like C)
        └─ any other fd (sockets, files)? → returns error EPIPE to the caller (net/http etc. rely on this)
 If you signal.Notify(SIGPIPE): even stdout/stderr writes no longer kill the program.
```

### 7.5 Others worth knowing

- **SIGCHLD:** the runtime ignores it unless Notify'd. `os/exec` does *not* rely on SIGCHLD; it uses `wait4`/`pidfd` (Go 1.23+ uses pidfd on Linux where available).
- **SIGWINCH:** Notify to react to terminal resize (`golang.org/x/term` + `term.GetSize`).
- **SIGQUIT:** the standard "dump all goroutines" tool: `kill -QUIT <pid>`; `GOTRACEBACK=all`.
- **SIGUSR1/2:** free for your use (reload, dump state, toggle debug).

---

## 8. cgo, c-shared, os/exec, Windows

### 8.1 cgo and foreign signal handlers

When C code and Go share a process, there is exactly one handler per signal at a time. The Go runtime:

- Records the previous handler in `fwdSig[]`.
- For signals that arrive on a **non-Go thread**, or that the Go side doesn't want (e.g. SIGSEGV from C code), it **forwards** (`sigfwdgo`/`sigfwd`) to the previously installed C handler.
- Requires that any C handler installed later use **`SA_ONSTACK`** (otherwise Go's goroutine stacks, which are too small/movable, get used and crash) and preferably **`SA_RESTART`**.
- In `-buildmode=c-shared/c-archive`, Go does **not** install handlers for SIGSEGV/SIGBUS/SIGFPE/SIGPIPE if the host process already installed its own (the host owns them), and Go-side `Notify` only sees what Go chose to install.

Rule of thumb: **one library should own signals**. Mixing runtimes (Go + JVM, Go + Python in-process) requires reading each side's chaining docs.

### 8.2 `os/exec` and children

```text
 parent Go process                              child (fork + exec)
 ─────────────────                              ────────────────────
 forkAndExecInChild:
   block ALL signals (so no handler runs in the half-forked child)
   fork/clone
   child: reset signal dispositions that Go changed → SIG_DFL via exec semantics, restore sigmask
          (execve resets caught handlers to default, but SIG_IGN would persist!)
   unblock in the parent
```

- Children **do not inherit Go's handlers** (exec resets them), but **inherit ignored** signals and the signal mask the runtime arranges (cleared).
- `cmd.Process.Signal(sig)` / `syscall.Kill(pid, sig)` sends to the child; `syscall.Kill(-pgid, sig)` to the group.
- `exec.CommandContext(ctx, ...)` by default sends **SIGKILL** on ctx cancel; since Go 1.20 you can set `cmd.Cancel` (e.g. SIGTERM) and `cmd.WaitDelay` (escalate to kill).
- `SysProcAttr{Setpgid: true}` isolates the child from terminal Ctrl-C so you control shutdown order; `Pdeathsig: syscall.SIGKILL` (Linux) makes the kernel kill the child if the parent thread dies (caveat: tied to the *thread* that forked; use `runtime.LockOSThread` around creation if you depend on it).

### 8.3 Windows and other OSes

- No POSIX signals. Go's `os/signal` maps console control events: `CTRL_C_EVENT` / `CTRL_BREAK_EVENT` → `SIGINT`; `CTRL_CLOSE_EVENT`, `CTRL_LOGOFF_EVENT`, `CTRL_SHUTDOWN_EVENT` → `SIGTERM`.
- `os.Process.Signal` on Windows supports only `os.Kill` (and Interrupt is not supported for arbitrary processes).
- Plan 9 uses "notes" (strings) instead; `syscall.Note` implements `os.Signal`.
- macOS/BSD: same architecture, different numbers and a few extra signals (SIGINFO via Ctrl-T on BSD/macOS). Use `//go:build unix` and `syscall` constants by name.

---

## 9. Go API Reference and Exact Semantics

```go
package signal

func Notify(c chan<- os.Signal, sig ...os.Signal)   // start delivering to c; no sig = all signals
func Stop(c chan<- os.Signal)                       // stop delivering to c; blocks until in-flight delivery done
func Reset(sig ...os.Signal)                        // restore default handling (all channels removed)
func Ignore(sig ...os.Signal)                       // SIG_IGN semantics
func Ignored(sig os.Signal) bool
func NotifyContext(parent context.Context, sig ...os.Signal) (ctx context.Context, stop context.CancelFunc)
```

```go
package os
type Signal interface { String() string; Signal() }   // Signal() is a marker method
var Interrupt Signal = syscall.SIGINT
var Kill      Signal = syscall.SIGKILL
func (p *Process) Signal(sig Signal) error            // send a signal to that process
```

```go
package syscall
type Signal int                                       // implements os.Signal; String() gives e.g. "terminated"
const SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGUSR1, ... // per-platform constants
func Kill(pid int, sig Signal) error                  // pid<0 → process group
func Getpid() int
```

Semantics cheat sheet:

| Question | Answer |
|---|---|
| Can I catch SIGKILL/SIGSTOP? | No. |
| Is `Notify` additive? | Yes, per channel. Two channels both receive. |
| What if channel is full? | Signal silently dropped for that channel. |
| Does `Notify(c)` replace default termination? | Yes while registered; `Stop(c)` restores default. |
| Does a signal interrupt `time.Sleep`/blocking IO? | No. Goroutines aren't interrupted; the signal goroutine just wakes. |
| Can handlers run concurrently with my code? | Your reading goroutine does; the *real* handler is runtime-internal. |
| Is order preserved between different signals? | No (bitmask scanned low→high bit). |
| Count preserved? | No (coalescing). |

---

## 10. Go Patterns

All examples are `//go:build unix`-style code (Linux/macOS). Each is a complete `main` package.

### 10.1 Minimal

```go
package main

import (
	"fmt"
	"os"
	"os/signal"
	"syscall"
)

func main() {
	sigs := make(chan os.Signal, 1) // MUST be buffered
	signal.Notify(sigs, syscall.SIGINT, syscall.SIGTERM)

	fmt.Println("pid:", os.Getpid(), "- send SIGINT/SIGTERM")
	s := <-sigs
	fmt.Println("got:", s)
}
```

### 10.2 `NotifyContext` + HTTP graceful shutdown (the production default)

```go
package main

import (
	"context"
	"errors"
	"log"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"
)

func main() {
	mux := http.NewServeMux()
	mux.HandleFunc("/slow", func(w http.ResponseWriter, r *http.Request) {
		time.Sleep(5 * time.Second)
		w.Write([]byte("done\n"))
	})
	srv := &http.Server{Addr: ":8080", Handler: mux}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	errCh := make(chan error, 1)
	go func() { errCh <- srv.ListenAndServe() }()

	select {
	case err := <-errCh:
		if !errors.Is(err, http.ErrServerClosed) {
			log.Fatalf("server failed: %v", err)
		}
	case <-ctx.Done():
		log.Println("signal received, shutting down...")
	}

	// KEY TRICK: restore default signal behaviour so a SECOND Ctrl-C kills us
	// immediately if graceful shutdown hangs.
	stop()

	shutdownCtx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()

	if err := srv.Shutdown(shutdownCtx); err != nil { // stops accepting, waits for in-flight requests
		log.Printf("graceful shutdown failed: %v; forcing close", err)
		_ = srv.Close()
	}
	log.Println("bye")
}
```

Kubernetes timeline this fits: `SIGTERM` → (preStop + your shutdown within `terminationGracePeriodSeconds`) → `SIGKILL`. Keep your shutdown timeout below the grace period.

### 10.3 Long-running service: reload, dump state, shutdown, forced exit

```go
package main

import (
	"context"
	"log"
	"os"
	"os/signal"
	"runtime/pprof"
	"sync/atomic"
	"syscall"
	"time"
)

type Config struct{ Greeting string }

var cfg atomic.Pointer[Config]

func loadConfig() { cfg.Store(&Config{Greeting: "hello @ " + time.Now().Format(time.TimeOnly)}) }

func main() {
	loadConfig()

	// Capacity > 1 so a burst of different signals isn't dropped.
	sigs := make(chan os.Signal, 8)
	signal.Notify(sigs, syscall.SIGHUP, syscall.SIGUSR1, syscall.SIGINT, syscall.SIGTERM)

	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan struct{})
	go func() { // the actual service
		defer close(done)
		t := time.NewTicker(time.Second)
		defer t.Stop()
		for {
			select {
			case <-ctx.Done():
				log.Println("worker: draining...")
				time.Sleep(500 * time.Millisecond)
				return
			case <-t.C:
				log.Println(cfg.Load().Greeting)
			}
		}
	}()

	for {
		select {
		case sig := <-sigs:
			switch sig {
			case syscall.SIGHUP:
				log.Println("SIGHUP: reloading config")
				loadConfig()
			case syscall.SIGUSR1:
				log.Println("SIGUSR1: dumping goroutines")
				_ = pprof.Lookup("goroutine").WriteTo(os.Stderr, 1)
			case syscall.SIGINT, syscall.SIGTERM:
				log.Printf("%v: graceful shutdown (send again to force)", sig)
				cancel()
				// From now on, a second INT/TERM exits immediately.
				go func() {
					<-sigs
					log.Println("second signal: forcing exit")
					os.Exit(130)
				}()
				select {
				case <-done:
				case <-time.After(10 * time.Second):
					log.Println("shutdown timeout")
				}
				return
			}
		case <-done:
			return
		}
	}
}
```

Try: `go run . &` then `kill -HUP $!`, `kill -USR1 $!`, `kill -TERM $!`.

### 10.4 Supervisor: forwarding signals to a child process group

```go
//go:build unix

package main

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"os/signal"
	"syscall"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: supervise cmd [args...]")
		os.Exit(2)
	}
	cmd := exec.Command(os.Args[1], os.Args[2:]...)
	cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true} // child gets its own process group

	// Register BEFORE starting the child so no signal is missed in the gap.
	sigs := make(chan os.Signal, 32)
	signal.Notify(sigs) // everything...

	if err := cmd.Start(); err != nil {
		fmt.Fprintln(os.Stderr, "start:", err)
		os.Exit(127)
	}

	go func() {
		for s := range sigs {
			sig := s.(syscall.Signal)
			if sig == syscall.SIGURG || sig == syscall.SIGCHLD { // runtime noise / not ours to forward
				continue
			}
			_ = syscall.Kill(-cmd.Process.Pid, sig) // negative pid → whole group
		}
	}()

	err := cmd.Wait()
	signal.Stop(sigs)
	close(sigs)

	var ee *exec.ExitError
	if errors.As(err, &ee) {
		ws := ee.Sys().(syscall.WaitStatus)
		if ws.Signaled() {
			os.Exit(128 + int(ws.Signal())) // shell convention
		}
		os.Exit(ws.ExitStatus())
	}
	if err != nil {
		os.Exit(1)
	}
}
```

This is what `tini`/`dumb-init` do (plus zombie reaping), and why it is the right shape for a container entrypoint.

### 10.5 Context-driven child with escalation (SIGTERM → SIGKILL)

```go
ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
defer cancel()

cmd := exec.CommandContext(ctx, "sleep", "100")
cmd.Cancel = func() error { return cmd.Process.Signal(syscall.SIGTERM) } // polite first (Go 1.20+)
cmd.WaitDelay = 2 * time.Second                                          // then SIGKILL + close pipes
err := cmd.Run()
```

### 10.6 Sending signals to yourself (testing)

```go
func TestShutdownOnSIGTERM(t *testing.T) {
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGTERM)
	defer stop()

	if err := syscall.Kill(syscall.Getpid(), syscall.SIGTERM); err != nil {
		t.Fatal(err)
	}
	select {
	case <-ctx.Done():
	case <-time.After(time.Second):
		t.Fatal("signal not delivered")
	}
}
```

Prefer designing your shutdown logic as `func run(ctx context.Context) error` and test *that* with a plain cancellable context; keep the signal wiring in `main` thin.

### 10.7 Recovering from a synchronous signal (SIGSEGV → panic)

```go
package main

import (
	"fmt"
	"runtime/debug"
	"syscall"
	"unsafe"
)

func nilDeref() (err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("recovered: %v", r)
		}
	}()
	var p *int
	_ = *p // SIGSEGV → sigpanic → panic → recover
	return nil
}

func badMapped() (err error) {
	debug.SetPanicOnFault(true) // allow panics for non-nil-region faults on this goroutine
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("recovered: %v", r)
		}
	}()
	mem, _ := syscall.Mmap(-1, 0, 4096, syscall.PROT_READ, syscall.MAP_ANON|syscall.MAP_PRIVATE)
	_ = syscall.Munmap(mem)                    // now the pages are unmapped
	_ = *(*byte)(unsafe.Pointer(&mem[0]))      // fault at a real address → panic (not fatal) thanks to SetPanicOnFault
	return nil
}

func main() {
	fmt.Println(nilDeref())
	fmt.Println(badMapped())
}
```

### 10.8 A teaching reimplementation of the Go signal pipeline (pure Go simulation)

You cannot hook the real runtime handler from user code, but you can reproduce the **algorithm** (bitmask + wake + non-blocking fan-out) to internalize it. Here `send` plays the role of `sigsend` called from the "handler".

```go
package main

import (
	"fmt"
	"sync"
	"sync/atomic"
	"time"
)

// ---- "runtime" side: what the signal handler may do (atomics only, no locks/alloc) ----
type sigqueue struct {
	wanted atomic.Uint64
	mask   atomic.Uint64 // pending bits (a SET, not a queue → coalescing)
	wake   chan struct{} // capacity 1: acts like runtime `note`
}

func newSigqueue() *sigqueue { return &sigqueue{wake: make(chan struct{}, 1)} }

func (q *sigqueue) enable(s uint) { q.wanted.Or(1 << s) }

// sigsend: called from "signal context".
func (q *sigqueue) send(s uint) bool {
	if q.wanted.Load()&(1<<s) == 0 {
		return false // nobody wants it → runtime would apply default action
	}
	q.mask.Or(1 << s) // duplicate sets are idempotent: COALESCED
	select {
	case q.wake <- struct{}{}: // wake receiver (non-blocking, like notewakeup)
	default:
	}
	return true
}

// signal_recv: returns the pending set, blocking until non-empty.
func (q *sigqueue) recv() []uint {
	for {
		<-q.wake
		bits := q.mask.Swap(0)
		var out []uint
		for i := uint(0); i < 64; i++ {
			if bits&(1<<i) != 0 {
				out = append(out, i)
			}
		}
		if len(out) > 0 {
			return out
		}
	}
}

// ---- "os/signal" side: ordinary Go, fan-out with non-blocking sends ----
type hub struct {
	mu   sync.Mutex
	subs map[chan<- uint]uint64
	q    *sigqueue
}

func newHub() *hub {
	h := &hub{subs: map[chan<- uint]uint64{}, q: newSigqueue()}
	return h
}

func (h *hub) notify(c chan<- uint, sigs ...uint) {
	h.mu.Lock()
	defer h.mu.Unlock()
	for _, s := range sigs {
		h.subs[c] |= 1 << s
		h.q.enable(s)
	}
}

func (h *hub) loop() { // == os/signal.loop()
	for {
		for _, s := range h.q.recv() {
			h.mu.Lock()
			for c, want := range h.subs {
				if want&(1<<s) != 0 {
					select {
					case c <- s:
					default:
						fmt.Println("  [dropped: channel full] sig", s)
					}
				}
			}
			h.mu.Unlock()
		}
	}
}

func main() {
	h := newHub()
	ch := make(chan uint, 1)
	h.notify(ch, 10) // "SIGUSR1"

	// 5 identical signals arrive BEFORE the receiver goroutine runs → they coalesce into one.
	for i := 0; i < 5; i++ {
		h.q.send(10)
	}
	go h.loop()

	fmt.Println("delivered:", <-ch)
	select {
	case v := <-ch:
		fmt.Println("unexpected second delivery", v)
	case <-time.After(200 * time.Millisecond):
		fmt.Println("no second delivery: 5 signals collapsed to 1 (this is exactly what the real runtime does)")
	}
}
```

---

## 11. C Implementations

Compile with `gcc -Wall -Wextra -O2 -pthread file.c -o file`. Linux unless noted.

### 11.1 Minimal correct handler (race-free wait with `sigsuspend`)

```c
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static volatile sig_atomic_t got_signal = 0;

static void on_signal(int signo) {
    int saved = errno;      /* always preserve errno */
    got_signal = signo;     /* only async-signal-safe work */
    errno = saved;
}

int main(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_signal;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = 0;                       /* no SA_RESTART: we WANT blocking calls to wake */
    if (sigaction(SIGINT, &sa, NULL) == -1 || sigaction(SIGTERM, &sa, NULL) == -1) {
        perror("sigaction"); return 1;
    }

    /* Block signals so they can't fire between the flag check and the sleep. */
    sigset_t block, old;
    sigemptyset(&block);
    sigaddset(&block, SIGINT);
    sigaddset(&block, SIGTERM);
    if (sigprocmask(SIG_BLOCK, &block, &old) == -1) { perror("sigprocmask"); return 1; }

    printf("pid %d: waiting for SIGINT/SIGTERM\n", getpid());
    while (!got_signal) {
        sigsuspend(&old);   /* atomically: unblock + sleep; re-blocks on return. No lost wakeups. */
    }
    printf("received signal %d, shutting down\n", (int)got_signal);
    sigprocmask(SIG_SETMASK, &old, NULL);
    return 0;
}
```

### 11.2 Self-pipe trick (portable; the ancestor of Go's design)

The handler only `write()`s one byte; the main loop `poll`s the read end alongside other fds.

```c
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int selfpipe[2] = {-1, -1};

static void handler(int signo) {
    int saved = errno;
    unsigned char b = (unsigned char)signo;
    ssize_t r = write(selfpipe[1], &b, 1);  /* async-signal-safe; non-blocking so it can't hang */
    (void)r;                                 /* pipe full → drop (== coalescing) */
    errno = saved;
}

static void set_nonblock_cloexec(int fd) {
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    fcntl(fd, F_SETFD, FD_CLOEXEC);
}

int main(void) {
    if (pipe(selfpipe) == -1) { perror("pipe"); return 1; }
    set_nonblock_cloexec(selfpipe[0]);
    set_nonblock_cloexec(selfpipe[1]);

    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = handler;
    sigfillset(&sa.sa_mask);                 /* like Go: block everything while handling */
    sa.sa_flags = SA_RESTART;
    int sigs[] = {SIGINT, SIGTERM, SIGHUP, SIGUSR1};
    for (size_t i = 0; i < sizeof sigs / sizeof *sigs; i++)
        if (sigaction(sigs[i], &sa, NULL) == -1) { perror("sigaction"); return 1; }

    printf("pid %d\n", getpid());
    struct pollfd pfd = {.fd = selfpipe[0], .events = POLLIN};
    for (int running = 1; running;) {
        int n = poll(&pfd, 1, 1000 /* ms; stand-in for your real event sources */);
        if (n < 0) { if (errno == EINTR) continue; perror("poll"); return 1; }
        if (n == 0) { puts("tick"); continue; }

        unsigned char buf[64];
        ssize_t r;
        while ((r = read(selfpipe[0], buf, sizeof buf)) > 0) {
            for (ssize_t i = 0; i < r; i++) {
                switch (buf[i]) {                 /* NOW we're in normal context: printf, malloc, locks all fine */
                case SIGHUP:  puts("reload config"); break;
                case SIGUSR1: puts("dump state");    break;
                case SIGINT:
                case SIGTERM: printf("signal %d: shutting down\n", buf[i]); running = 0; break;
                }
            }
        }
    }
    return 0;
}
```

### 11.3 `signalfd` + `epoll` (Linux-native, no handlers at all)

```c
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/epoll.h>
#include <sys/signalfd.h>
#include <unistd.h>

static void die(const char *m) { perror(m); exit(1); }

int main(void) {
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGINT);
    sigaddset(&mask, SIGTERM);
    sigaddset(&mask, SIGHUP);
    sigaddset(&mask, SIGCHLD);

    /* MUST block them, or default dispositions/handlers win. In threaded programs do this
       in main BEFORE creating threads so every thread inherits the mask. */
    if (sigprocmask(SIG_BLOCK, &mask, NULL) == -1) die("sigprocmask");

    int sfd = signalfd(-1, &mask, SFD_CLOEXEC | SFD_NONBLOCK);
    if (sfd == -1) die("signalfd");

    int ep = epoll_create1(EPOLL_CLOEXEC);
    if (ep == -1) die("epoll_create1");
    struct epoll_event ev = {.events = EPOLLIN, .data.fd = sfd};
    if (epoll_ctl(ep, EPOLL_CTL_ADD, sfd, &ev) == -1) die("epoll_ctl");

    printf("pid %d\n", getpid());
    for (int running = 1; running;) {
        struct epoll_event evs[8];
        int n = epoll_wait(ep, evs, 8, -1);
        if (n == -1) { if (errno == EINTR) continue; die("epoll_wait"); }
        for (int i = 0; i < n; i++) {
            if (evs[i].data.fd != sfd) continue;
            struct signalfd_siginfo si;
            for (;;) {
                ssize_t r = read(sfd, &si, sizeof si);
                if (r == -1) { if (errno == EAGAIN) break; die("read"); }
                if (r != (ssize_t)sizeof si) break;
                printf("signal %u from pid %u uid %u\n", si.ssi_signo, si.ssi_pid, si.ssi_uid);
                if (si.ssi_signo == SIGINT || si.ssi_signo == SIGTERM) running = 0;
            }
        }
    }
    return 0;
}
```

Notes: standard signals still coalesce in `signalfd`; the sender PID/UID is available (`ssi_pid`), which handlers get only with `SA_SIGINFO`. `signalfd` is Linux-only; macOS/BSD use `kqueue` with `EVFILT_SIGNAL` (still requires the signal to be ignored/blocked).

### 11.4 Dedicated signal thread with `sigwait`

```c
#define _POSIX_C_SOURCE 200809L
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static sigset_t g_set;

static void *signal_thread(void *arg) {
    (void)arg;
    for (;;) {
        int sig;
        if (sigwait(&g_set, &sig) != 0) abort();   /* synchronous receive: normal context, anything allowed */
        printf("signal thread got %d\n", sig);
        if (sig == SIGINT || sig == SIGTERM) { puts("exiting"); _exit(0); }
    }
    return NULL;
}

static void *worker(void *arg) {
    (void)arg;
    for (;;) { sleep(1); puts("worker running (never sees signals)"); }
    return NULL;
}

int main(void) {
    sigemptyset(&g_set);
    sigaddset(&g_set, SIGINT);
    sigaddset(&g_set, SIGTERM);
    sigaddset(&g_set, SIGUSR1);
    pthread_sigmask(SIG_BLOCK, &g_set, NULL);   /* block in main BEFORE spawning: all threads inherit */

    pthread_t t1, t2;
    pthread_create(&t1, NULL, signal_thread, NULL);
    pthread_create(&t2, NULL, worker, NULL);
    pthread_join(t1, NULL);
    return 0;
}
```

This is the cleanest C analogue of "a goroutine that receives signals": signals are consumed synchronously, handlers never exist.

### 11.5 A Go-style mini signal runtime in C (bitmask + eventfd + dispatcher thread + callbacks)

This mirrors §5.6 and §6: the handler touches only an atomic bitmask and an `eventfd`; a dispatcher thread drains and fans out to subscribers in normal context.

```c
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <unistd.h>

typedef void (*minisig_cb)(int signo, void *ud);

typedef struct sub {
    minisig_cb cb;
    void *ud;
    uint64_t want;           /* bitmask of signals this subscriber wants */
    struct sub *next;
} sub;

static _Atomic uint64_t g_pending;            /* == runtime sig.mask   : SET of pending signals */
static int g_efd = -1;                        /* == runtime sig.note   : wake primitive         */
static sub *g_subs;                           /* == os/signal handlers.m                        */
static uint64_t g_installed;                  /* signals we hooked (like `wanted`)              */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

/* ---------- SIGNAL CONTEXT: atomics + write(2) only ---------- */
static void trampoline(int signo) {
    int saved = errno;
    atomic_fetch_or_explicit(&g_pending, 1ULL << signo, memory_order_release);
    uint64_t one = 1;
    ssize_t r = write(g_efd, &one, sizeof one);  /* async-signal-safe */
    (void)r;
    errno = saved;
}

/* ---------- NORMAL CONTEXT: dispatcher thread == os/signal.loop ---------- */
static void *dispatcher(void *arg) {
    (void)arg;
    for (;;) {
        uint64_t cnt;
        ssize_t r = read(g_efd, &cnt, sizeof cnt);      /* blocks until a handler wrote */
        if (r < 0) { if (errno == EINTR) continue; return NULL; }
        uint64_t bits = atomic_exchange_explicit(&g_pending, 0, memory_order_acquire);

        pthread_mutex_lock(&g_mu);    /* NOTE: callbacks run under the lock; don't call notify() from a cb */
        for (int s = 1; s < 64; s++) {
            if (!(bits & (1ULL << s))) continue;
            for (sub *p = g_subs; p; p = p->next)
                if (p->want & (1ULL << s)) p->cb(s, p->ud);
        }
        pthread_mutex_unlock(&g_mu);
    }
}

int minisig_init(void) {
    g_efd = eventfd(0, EFD_CLOEXEC);
    if (g_efd == -1) return -1;
    pthread_t t;
    if (pthread_create(&t, NULL, dispatcher, NULL) != 0) return -1;
    pthread_detach(t);
    return 0;
}

int minisig_notify(int signo, minisig_cb cb, void *ud) {
    if (signo <= 0 || signo >= 64) return -1;
    pthread_mutex_lock(&g_mu);
    sub *s = calloc(1, sizeof *s);
    if (!s) { pthread_mutex_unlock(&g_mu); return -1; }
    s->cb = cb; s->ud = ud; s->want = 1ULL << signo; s->next = g_subs; g_subs = s;

    if (!(g_installed & (1ULL << signo))) {       /* first subscriber → install handler (refcount idea) */
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = trampoline;
        sigfillset(&sa.sa_mask);                  /* like Go: mask everything during handler */
        sa.sa_flags = SA_RESTART;
        if (sigaction(signo, &sa, NULL) == -1) { pthread_mutex_unlock(&g_mu); return -1; }
        g_installed |= 1ULL << signo;
    }
    pthread_mutex_unlock(&g_mu);
    return 0;
}

/* ------------------------------- demo ------------------------------- */
static atomic_bool g_done;

static void on_usr1(int s, void *ud) { (void)ud; printf("[cb] signal %d (may be coalesced)\n", s); }
static void on_term(int s, void *ud) { (void)ud; printf("[cb] signal %d → shutdown\n", s); atomic_store(&g_done, 1); }

int main(void) {
    if (minisig_init() != 0) { perror("init"); return 1; }
    minisig_notify(SIGUSR1, on_usr1, NULL);
    minisig_notify(SIGINT,  on_term, NULL);
    minisig_notify(SIGTERM, on_term, NULL);

    printf("pid %d\n", getpid());
    for (int i = 0; i < 5; i++) kill(getpid(), SIGUSR1);   /* burst: expect 1..5 callbacks, usually fewer */

    while (!atomic_load(&g_done)) usleep(100 * 1000);
    return 0;
}
```

---

## 12. Rust Implementations

### 12.1 What Rust's runtime does by default

- **SIGPIPE is set to `SIG_IGN` before `main`** by the Rust standard library, so writes to closed pipes return `Err(BrokenPipe)` instead of killing the process (opposite of C and of Go's fd 1/2 behavior). Pipelines like `./prog | head` will see `BrokenPipe` errors from `println!` (which *panics* on write error) unless handled. Restore default with `libc::signal(SIGPIPE, SIG_DFL)` at the top of `main` for CLI tools.
- `std` installs **SIGSEGV/SIGBUS handlers on an alternate stack** to detect stack-overflow guard-page hits and print *"thread 'x' has overflowed its stack"*; this is the same `sigaltstack` machinery as Go's (§5.4).
- Rust has **no built-in portable signal API in `std`**. Options: raw `libc`/`nix`, the `signal-hook` crate (sync), or `tokio::signal` (async).

`Cargo.toml` used below:

```toml
[package]
name = "sigs"
version = "0.1.0"
edition = "2021"

[dependencies]
libc        = "0.2"
nix         = { version = "0.29", features = ["signal"] }   # APIs shown for 0.29; check docs for newer versions
signal-hook = "0.3"
tokio       = { version = "1", features = ["rt-multi-thread", "macros", "signal", "time"] }
```

### 12.2 Raw `libc::sigaction` with an atomic flag

```rust
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static STOP: AtomicBool = AtomicBool::new(false);

// Must be async-signal-safe: no allocation, no locks, no println!.
extern "C" fn on_signal(_signo: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn install(signo: libc::c_int) {
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_signal as libc::sighandler_t;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = libc::SA_RESTART;
        if libc::sigaction(signo, &sa, std::ptr::null_mut()) != 0 {
            panic!("sigaction failed: {}", std::io::Error::last_os_error());
        }
    }
}

fn main() {
    install(libc::SIGINT);
    install(libc::SIGTERM);
    println!("pid {}", std::process::id());

    // NOTE: std::thread::sleep RESTARTS after EINTR until the full duration elapses,
    // so use short sleeps (or park/condvar/self-pipe) to react promptly.
    while !STOP.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("shutting down");
}
```

### 12.3 `signal-hook`: flags, double Ctrl-C, and the iterator (a dedicated signal thread)

```rust
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGUSR1};
use signal_hook::iterator::Signals;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Variant A: flag + "second Ctrl-C force-exits" (like Go's NotifyContext + stop()).
fn flag_style() -> std::io::Result<()> {
    let term = Arc::new(AtomicBool::new(false));
    // ORDER MATTERS: register the conditional shutdown first.
    // 1st SIGINT: flag is false → nothing happens here, then the flag is set below.
    // 2nd SIGINT: flag already true → process exits with status 1 immediately.
    signal_hook::flag::register_conditional_shutdown(SIGINT, 1, Arc::clone(&term))?;
    signal_hook::flag::register(SIGINT, Arc::clone(&term))?;
    signal_hook::flag::register(SIGTERM, Arc::clone(&term))?;

    while !term.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("graceful shutdown");
    Ok(())
}

/// Variant B: a dedicated thread consumes signals synchronously (normal context; anything allowed).
fn iterator_style() -> Result<(), Box<dyn std::error::Error>> {
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGTERM, SIGUSR1])?;
    let handle = signals.handle();

    let t = std::thread::spawn(move || {
        for sig in signals.forever() {               // blocks; internally: self-pipe + signal-hook-registry
            match sig {
                SIGHUP  => println!("reload config"),
                SIGUSR1 => println!("dump state"),
                SIGINT | SIGTERM => { println!("shutdown requested"); break; }
                _ => unreachable!(),
            }
        }
    });

    t.join().unwrap();
    handle.close();                                   // unregister + wake any other iterator
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("pid {}", std::process::id());
    match std::env::args().nth(1).as_deref() {
        Some("flag") => flag_style()?,
        _ => iterator_style()?,
    }
    Ok(())
}
```

**How `signal-hook` works internally** (same architecture as Go): `signal-hook-registry` installs a single low-level `sigaction` per signal that calls a list of registered *async-signal-safe* actions; `flag::register` actions are just an atomic store; the iterator's action writes a byte to a **self-pipe** (`signal_hook::low_level::pipe`) and the reading thread wakes. Handlers are chained, so multiple libraries can coexist.

### 12.4 `tokio::signal` (async, the Go-`select` analogue)

```rust
use std::time::Duration;
use tokio::signal::unix::{signal, SignalKind};
use tokio::time::interval;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint  = signal(SignalKind::interrupt())?;
    let mut sighup  = signal(SignalKind::hangup())?;
    let mut usr1    = signal(SignalKind::user_defined1())?;
    let mut tick    = interval(Duration::from_secs(1));

    println!("pid {}", std::process::id());
    loop {
        tokio::select! {
            _ = sigterm.recv() => { println!("SIGTERM: graceful shutdown"); break; }
            _ = sigint.recv()  => { println!("SIGINT: graceful shutdown");  break; }
            _ = sighup.recv()  => println!("SIGHUP: reload config"),
            _ = usr1.recv()    => println!("SIGUSR1: dump state"),
            _ = tick.tick()    => println!("tick"),
        }
    }

    // ... drain tasks here (e.g. with a CancellationToken / JoinSet), with a timeout ...
    tokio::time::sleep(Duration::from_millis(200)).await;
    println!("bye");
    Ok(())
}
```

How it works: the first `signal()` call for a kind installs a low-level handler (via `signal-hook-registry`) that sets a per-signal *pending* flag and writes to a **mio self-pipe**; the runtime's driver reads the pipe and notifies each `Signal` receiver through a per-signal `watch`-style channel. The same layered design as §5.1.

Semantics to know (differences from Go):

| | Go `signal.Notify` | `tokio::signal::unix::signal` |
|---|---|---|
| Unregister restores default? | **Yes** (`Stop`), when last channel goes | **No**: once installed, the handler stays for the process lifetime; dropping the `Signal` doesn't restore default |
| Coalescing | Yes (bitmask) | Yes (a `Signal` yields "has it fired since last `recv`") |
| Forbidden signals | KILL/STOP silently no-op | `SIGKILL`, `SIGSTOP`, `SIGILL`, `SIGFPE`, `SIGSEGV`, `SIGBUS` return an error |
| Must run in runtime? | n/a | Needs a Tokio runtime context |

For a "second Ctrl-C forces exit" in Tokio, spawn a task after the first signal that awaits another `ctrl_c()` and calls `std::process::exit(130)`.

### 12.5 `nix`: `signalfd` and `sigwait` (no handlers)

```rust
use nix::sys::signal::{SigSet, Signal};
use nix::sys::signalfd::SignalFd;

fn main() -> nix::Result<()> {
    let mut mask = SigSet::empty();
    mask.add(Signal::SIGINT);
    mask.add(Signal::SIGTERM);
    mask.add(Signal::SIGHUP);
    mask.thread_block()?;                // block in main BEFORE spawning any thread

    // --- (a) signalfd: a readable fd, also pollable with epoll/mio ---
    let mut sfd = SignalFd::new(&mask)?;
    println!("pid {}", std::process::id());
    loop {
        match sfd.read_signal()? {       // blocks (fd is blocking by default)
            Some(info) => {
                println!("signal {} from pid {}", info.ssi_signo, info.ssi_pid);
                if info.ssi_signo == Signal::SIGINT as u32 || info.ssi_signo == Signal::SIGTERM as u32 {
                    break;
                }
            }
            None => continue,
        }
    }

    // --- (b) alternative: synchronous sigwait on a thread ---
    // let sig = mask.wait()?;   // returns Signal; normal context
    Ok(())
}
```

(`nix` APIs shift between versions; consult the docs for your pinned version.)

### 12.6 Rust safety rules for handlers

- Inside a handler: **no `println!`, no `Vec`/`String`/`Box` allocation, no `Mutex::lock`, no `panic!`** (panic = unwinding + allocation; unwinding out of `extern "C"` aborts).
- Allowed: `AtomicXxx::store/fetch_*`, `libc::write` to a pre-opened fd, `libc::_exit`.
- Prefer crates (`signal-hook`, `tokio`) which encode these rules for you.

---

## 13. Side-by-Side Comparison

| Aspect | C | Go | Rust |
|---|---|---|---|
| Handler context | Your function, restricted to async-signal-safe ops | Runtime-internal; you never write one | Raw: same as C; crates hide it |
| Idiomatic receive | `sigaction` + flag; self-pipe; `signalfd`; `sigwait` thread | `chan os.Signal` via `Notify`; `NotifyContext` | `signal-hook` iterator/flags; `tokio::signal` |
| Hop to normal context | Manual (pipe/eventfd/sigwait) | Automatic (`sigsend` → `signal_recv` → `loop` → channel) | Crate-provided (self-pipe) |
| Coalescing | Kernel level | Kernel **and** runtime bitmask | Kernel + crate-level flags |
| Counts preserved? | Only real-time signals | No | No |
| Unregister restores default | `sigaction(SIG_DFL)` manual | `signal.Stop`/`Reset` automatic | Not in tokio; `signal-hook` has `unregister`/`handle.close()` |
| Sync faults (SIGSEGV) | Crash unless you handle with `sigsetjmp`/`siglongjmp` hacks | **Recoverable panic** (`sigpanic`) | Process abort; guard-page handler prints overflow message |
| Default SIGPIPE | Kills process | Kills only for fd 1/2, `EPIPE` otherwise | **Ignored** by `std`: writes return `BrokenPipe` |
| Default SIGINT/TERM | Kill | Kill (runtime handler → `dieFromSignal`) | Kill (OS default; no runtime handler) |
| Thread selection | Any unblocked thread | Any M; unobservable to goroutines | Any unblocked thread |
| Mask management | `pthread_sigmask` | Runtime-managed per M | Manual (`nix`/`libc`) |
| Danger level | High | Low | Medium (low with crates) |

---

## 14. Pitfalls Checklist

**Go**
1. ☐ **Unbuffered channel** passed to `Notify` → signals dropped (`go vet` catches it).
2. ☐ `Notify(c)` with **no signals** → you receive `SIGURG`, `SIGCHLD`, `SIGWINCH`, `SIGPIPE`... Filter or list explicitly.
3. ☐ Not calling `stop()` / `signal.Stop` → leaks the registration and keeps the default behavior disabled.
4. ☐ **No second-signal escape hatch** → a hung shutdown can only be `SIGKILL`ed. Call `stop()` after the first signal.
5. ☐ **Shutdown timeout longer than the orchestrator's grace period** → killed mid-cleanup.
6. ☐ Calling `os.Exit` from the signal goroutine skips `defer`s. Cancel a context and return from `main` instead.
7. ☐ Assuming signals are counted or ordered. They aren't.
8. ☐ Registering `Notify` **after** starting work/child processes (race window where default action kills you). Register first.
9. ☐ Expecting `Notify(SIGSEGV)` to catch crashes. It only sees external `kill -SEGV`.
10. ☐ Running as PID 1 in a container without explicit SIGTERM handling and without an init for zombie reaping.
11. ☐ Spawning children without `Setpgid` and then double-handling Ctrl-C (parent and child both get SIGINT).
12. ☐ Blocking inside the receiving goroutine (e.g. synchronous cleanup) while more signals arrive → channel fills, later signals dropped.
13. ☐ cgo: C library installs handlers without `SA_ONSTACK` → random crashes.
14. ☐ Relying on `Process.Signal(os.Interrupt)` on Windows (unsupported for arbitrary processes).
15. ☐ Forgetting `http.Server.Shutdown` doesn't wait for hijacked connections (WebSockets). Track them yourself.

**C**
1. ☐ `printf`/`malloc`/mutex in handlers.
2. ☐ Not saving/restoring `errno`.
3. ☐ Check-then-`pause()` race; use `sigsuspend`/self-pipe.
4. ☐ `signal()` instead of `sigaction()`.
5. ☐ Non-`volatile sig_atomic_t` shared flags.
6. ☐ Forgetting to block signals *before* creating threads when using `sigwait`/`signalfd`.
7. ☐ Not handling `EINTR`.

**Rust**
1. ☐ Allocating/printing/panicking in a raw handler.
2. ☐ `thread::sleep` not waking on signal (it restarts after EINTR).
3. ☐ Assuming SIGPIPE kills your CLI (std ignores it).
4. ☐ Using `tokio::signal` outside a runtime; expecting default behavior after drop.

---

## 15. Debugging and Observability

```text
 kill -l                              list signal names/numbers on this OS
 kill -TERM <pid> | kill -s USR1 <pid>
 kill -QUIT <pid>                     Go: dump all goroutine stacks (then exit)
 pkill -HUP -f myapp
 grep -E 'Sig|Shd' /proc/<pid>/status         SigBlk/SigIgn/SigCgt bitmasks (decode with: printf '%d\n' 0x...)
 strace -f -e trace=signal -p <pid>           see rt_sigaction/rt_sigprocmask/kill/tgkill & delivered signals
 strace -f -e signal=all ./prog               include delivered signals (you'll see SIGURG spam from Go's scheduler)
 GOTRACEBACK=all|crash ./prog                 fuller stacks / core dump on fatal signals
 GODEBUG=asyncpreemptoff=1 ./prog             disable SIGURG preemption (diagnosis only)
 GODEBUG=sigpanic... (none)                   (no knob; use debug.SetPanicOnFault per goroutine)
 gdb: handle SIGURG nostop noprint pass       essential when debugging Go: otherwise gdb stops on every preempt signal
 delve (dlv): handles Go signals for you
```

Decoding `/proc` masks: bit `n-1` ↔ signal `n`. E.g. `SigIgn: 0000000000001000` → bit 12 → signal 13 → SIGPIPE ignored (typical of a Rust binary).

Useful experiment: run the §10.3 program, then `grep SigCgt /proc/$(pgrep -f myapp)/status` before and after `signal.Notify`: you'll see the Go runtime already catches most signals at startup, and `Notify` just flips `wanted` bits in user-space bookkeeping (plus `sigaction` for those the runtime hadn't installed, like `_SigDefault` ones).

---

## 16. Mental-Model Summary and Exercises

### 16.1 One-page mental model

```text
  A signal is a BIT in a pending set, attached to a process or thread.         (not an event queue)
  The kernel acts on it when a thread returns to user mode.                    (async, anywhere)
  Handler code is a hostile environment: interrupts anything, owns nothing.    (so keep it ≈ 3 lines)

  Safe designs all do:      handler / kernel  ──(atomic bit | pipe byte | fd readable)──►  NORMAL thread/goroutine
                              (minimal)                                                   (full power)

  Go:   sigtramp → sighandler → sigsend(bit) → signal_recv → loop() → process() → chan (non-blocking!) → you
  C:    sigaction → write(pipe) → poll → read → you           |  or signalfd | or sigwait thread
  Rust: signal-hook-registry → self-pipe → iterator/flag      |  or tokio driver → watch channel

  Always true:  coalescing (counts lost) · must design idempotent "go look at state" reactions
                SIGKILL/SIGSTOP uncatchable · PID 1 gets no default actions · children don't inherit handlers
  Go-specific:  SIGSEGV/SIGFPE in Go code = recoverable panic · SIGURG = scheduler preemption
                full channel = dropped signal · Stop() restores default · SIGPIPE only fatal on fd 1/2
```

### 16.2 Decision guide

| You want... | Do this |
|---|---|
| Graceful shutdown of a Go service | `signal.NotifyContext(ctx, os.Interrupt, syscall.SIGTERM)` + `stop()` after first signal + shutdown timeout |
| Config reload | `Notify(c, SIGHUP)` buffered chan, re-read config idempotently, swap via `atomic.Pointer` |
| Debug dump on demand | `Notify(c, SIGUSR1)` → `pprof.Lookup("goroutine").WriteTo(...)` |
| Wrap a child process | `Setpgid`, register `Notify` first, forward to `-pgid`, propagate exit code (128+sig) |
| Container entrypoint | Explicit SIGTERM handling + `--init`/tini for reaping |
| C daemon (single-threaded) | self-pipe or `signalfd` in your event loop |
| C multi-threaded | block in main, one `sigwait` thread or `signalfd` |
| Rust CLI | `signal-hook::flag` (+ conditional shutdown), restore SIGPIPE default if needed |
| Rust async service | `tokio::signal::unix` in a `select!` with a cancellation token |

### 16.3 Exercises (build the intuition)

1. **Coalescing:** In §10.3, run `for i in $(seq 1000); do kill -USR1 $PID; done`. How many reloads do you observe? Explain using the two layers of bitmasks. Then make the channel capacity 1 vs 64: does it change anything? (Hint: drops happen *after* the bitmask stage.)
2. **Who got it?** Run a Go program with `Notify(SIGUSR1)` and `strace -f -e trace=signal`. Observe which TID receives a process-directed `kill`. Repeat several times. Why can't a goroutine tell?
3. **Force `SIGURG` noise:** `Notify(c)` for all signals, run a CPU-bound loop with `GOMAXPROCS=2`, and count `SIGURG`s. Then set `GODEBUG=asyncpreemptoff=1`.
4. **Panic from a signal:** Reproduce §10.7. Then call the same nil-dereference from a C function via cgo and observe the *fatal* `unexpected signal` instead of a panic. Why the difference? (See §7.1, §8.1.)
5. **Second Ctrl-C:** Remove `stop()` from §10.2 and add `time.Sleep(time.Hour)` to a handler. Show that Ctrl-C no longer terminates the process; then restore the pattern.
6. **PID 1:** Run a minimal Go binary with no `Notify` as `docker run --rm -it image` (PID 1) and `docker stop`; compare with `docker run --init`. Observe the 10-second delay and `SIGKILL`.
7. **Port the runtime:** Extend §11.5 so that each subscriber has its own bounded queue with drop-on-full semantics instead of callbacks, and add `minisig_stop()` that restores `SIG_DFL` when the last subscriber leaves, exactly like Go's refcounted `enableSignal/disableSignal`.
8. **Read the source:** In `$GOROOT/src/runtime/`, read `sigqueue.go` (≈ 300 lines), then `signal_unix.go: sighandler`, then `os/signal/signal.go` and `signal_unix.go`. Map each function to the diagram in §5.1.

---

### Appendix A: Key Go source files to read

| File | What's in it |
|---|---|
| `runtime/sigtab_linux_generic.go` | `sigtable` with per-signal flags |
| `runtime/signal_unix.go` | `initsig`, `sigtrampgo`, `sighandler`, `dieFromSignal`, `sigpanic` plumbing, `doSigPreempt`, `preemptM`, cgo forwarding |
| `runtime/sigqueue.go` | `sigsend`, `signal_recv`, `signal_enable/disable/ignore`, the state machine |
| `runtime/signal_linux_amd64.go` (per-arch) | `sigctxt` accessors: `preparePanic`, `pushCall`, `sigFromUser` |
| `runtime/sys_linux_amd64.s` | `sigtramp`, `sigreturn`/restorer |
| `os/signal/signal.go` | `Notify`, `Stop`, `Reset`, `Ignore`, `process`, `NotifyContext` |
| `os/signal/signal_unix.go` | `loop()`, `signal_recv` linkname, `enableSignal` |
| `os/exec_unix.go`, `syscall/exec_linux.go` | `Process.Signal`, `forkAndExecInChild` (signal blocking around fork) |

### Appendix B: Handy constants and exit-status conventions

- Shell exit status when killed by signal `N`: `128 + N` (SIGINT → 130, SIGTERM → 143, SIGKILL → 137).
- Go uncaught panic exit status: 2. Fatal `unexpected signal`: 2.
- `syscall.WaitStatus.Signaled()` / `.Signal()` distinguish "died from signal" vs normal exit.
- Kubernetes: `SIGTERM` → wait `terminationGracePeriodSeconds` (default 30) → `SIGKILL`.
- systemd: `KillSignal=SIGTERM` (default), `TimeoutStopSec=90s`, then `SIGKILL`; `ExecReload` often sends `SIGHUP`.

*End of guide.*
