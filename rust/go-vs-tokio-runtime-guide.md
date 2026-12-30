# Go Runtime vs Tokio Runtime: An In-Depth Guide

*Written December 2026, around Go 1.27 and Tokio 1.55. Internal constants and heuristics are implementation details that can change between releases. Learn the reasoning behind them, and check the source before relying on a number.*

## Contents

1. The problem runtimes solve
2. Foundations
3. The core split: stackful vs stackless
4. The Go scheduler
5. Rust async from first principles
6. The Tokio scheduler
7. I/O
8. Blocking and CPU-bound work
9. Preemption and fairness
10. Memory
11. Synchronization and communication
12. Timers
13. Cancellation, lifetimes and shutdown
14. Errors and panics
15. Backpressure and overload
16. Observability and testing
17. Tuning
18. Failure catalogue
19. Choosing
20. Mental models and exercises

---

## 1. The problem runtimes solve

A server may hold 100,000 connections, most of them idle. One OS thread per connection works, but each thread costs stack address space, kernel bookkeeping, and a trip through the kernel on every switch.

The answer is **M:N scheduling**: run many cheap logical tasks (M) on a few OS threads (N). When a task must wait, set it aside and run another on the same thread.

A runtime therefore needs five things:

1. A representation of a paused task.
2. A scheduler that picks what runs next.
3. A way to learn that I/O is ready.
4. Timers.
5. A way to handle work that refuses to pause.

Go builds these into every binary. Rust the language provides only `async`/`await` and the `Future` trait. Tokio is a library that supplies the rest.

## 2. Foundations

**Concurrency vs parallelism.** Concurrency is having many things in progress. Parallelism is executing several at the same instant. One thread can give you concurrency; parallelism needs several cores.

**I/O-bound vs CPU-bound.** I/O-bound work mostly waits. CPU-bound work mostly computes. Async runtimes make *waiting* cheap. They do not make computing faster.

**Context switch.** Switching OS threads goes through the kernel and disturbs CPU caches. Switching tasks in user space saves very little state and is usually much cheaper.

**Cooperative vs preemptive.** A cooperative task runs until it gives up control. A preemptive scheduler can take control away.

**Little's Law.** `tasks in flight = arrival rate × time in system`. At 10,000 requests/s and 200 ms each, you have 2,000 requests in flight. If a dependency slows to 2 s, you have 20,000. This is why slow dependencies cause memory blowups.

## 3. The core split: stackful vs stackless

This one decision explains most of the differences.

### Go: stackful coroutines

Each goroutine has its own stack. To pause, the runtime saves a few registers (stack pointer, program counter and so on). The whole call chain stays where it is.

```
goroutine stack
  handler()
    loadUser()
      db.Query()
        conn.Read()   <- paused here; frames remain intact
```

Consequences:

- Any function can pause, at any depth. No special syntax.
- The runtime must manage and grow stacks.
- A task's memory depends on how deep its stack has grown.

### Rust: stackless coroutines

The compiler turns each `async fn` into a **state machine**, an enum-like value holding exactly the variables needed across each `.await`.

```rust
async fn handle(mut s: TcpStream) -> std::io::Result<()> {
    let mut buf = [0u8; 1024];
    let n = s.read(&mut buf).await?;   // suspension point 1
    s.write_all(&buf[..n]).await?;     // suspension point 2
    Ok(())
}
```

Conceptually:

```rust
enum Handle {
    Start { s: TcpStream },
    Reading { s: TcpStream, buf: [u8; 1024] },
    Writing { s: TcpStream, buf: [u8; 1024], n: usize },
    Done,
}
```

Consequences:

- Task size is computed at compile time. Nested futures are embedded in their parents.
- When a future pauses, it *returns* up the call chain. No per-task stack is kept.
- Only `async` code can `.await`. This is "function colouring".
- Large locals held across `.await` make the task large. Here the 1 KB buffer lives inside the task.
- Recursive async functions need boxing (`Box::pin`), since the size would otherwise be infinite.

**Mental model:** a goroutine is a paused *thread*. A future is a paused *value*.

## 4. The Go scheduler

### 4.1 G, M, P

- **G** (goroutine): stack, saved registers, status.
- **M** (machine): an OS thread.
- **P** (processor): a permit to run Go code, plus local resources such as a run queue and allocation cache.

An M must hold a P to run Go code. The number of Ps is `GOMAXPROCS`. Ms can outnumber Ps, because some are stuck in system calls.

```
 global run queue: [G G G]

 P0: runnext[G] local[G G G]     P1: runnext[ ] local[ ]
  |                               |
 M0 (running G)                  M1 (looking for work)
```

**Why have P at all?** It keeps run queues and caches tied to execution slots rather than threads. When a thread blocks, its P and all that queued work move to another thread.

### 4.2 Goroutine states

- **Runnable:** waiting in a queue.
- **Running:** on an M with a P.
- **Waiting:** parked on a channel, lock, timer or network.
- **Syscall:** inside the kernel.
- **Dead:** finished, and reusable.

### 4.3 Finding work

A simplified order:

1. Now and then (every 61st schedule), check the global queue first so it cannot starve.
2. Take `runnext`.
3. Take from the local queue (256 slots).
4. Take from the global queue.
5. Poll the network for ready goroutines.
6. **Steal** half of another P's local queue.
7. Otherwise, sleep the thread.

The runtime also interleaves GC work with this.

**`runnext`** favours the goroutine just woken. In request/reply patterns the data is still hot in cache, so running the receiver next cuts latency.

**Spinning threads.** A few idle Ms actively look for work before sleeping. This spends a little CPU to avoid slow thread wake-ups.

### 4.4 System calls

When a goroutine enters a blocking syscall, its M blocks with it. If the call takes long, the P is handed to another M so other goroutines keep running. When the call returns, the G tries to get a P, or else joins a queue.

**cgo** calls are treated much like syscalls. They cost more than normal Go calls, so avoid very chatty boundaries.

### 4.5 sysmon

A monitor thread that runs without a P. It:

- preempts goroutines that have run for about 10 ms,
- retakes Ps from long syscalls,
- polls the network if nobody has recently,
- prompts a GC if one is overdue.

## 5. Rust async from first principles

### 5.1 The Future trait

```rust
trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}
```

`poll` returns `Ready(value)` or `Pending`.

**Futures are lazy.** Calling an `async fn` runs none of its body. It runs only when awaited or spawned.

### 5.2 Wakers

Returning `Pending` carries a promise: "I have arranged for someone to call the waker." The waker tells the executor to poll this task again.

```
executor -> poll(task) -> socket not ready
                          store waker, return Pending
   ... executor runs other tasks ...
kernel says readable -> reactor calls waker.wake()
                        -> task queued -> polled again -> Ready
```

A future that returns `Pending` without arranging a wake hangs forever. A wake is only a hint; a future must tolerate spurious polls.

### 5.3 Pinning

A state machine may hold a reference to one of its own fields across an `.await`. Moving it would leave that reference dangling. `Pin` guarantees the value will not move once polled.

You meet it when polling a future by reference:

```rust
let work = do_work();
tokio::pin!(work);
loop {
    tokio::select! {
        out = &mut work => break out,
        _ = heartbeat.tick() => ping().await,
    }
}
```

`Unpin` marks types that are safe to move anyway, which covers most ordinary types.

### 5.4 Tasks vs futures

A **future** is a computation. A **task** is a top-level future the runtime schedules independently.

```rust
// One task, two futures: concurrent, not parallel
let (a, b) = tokio::join!(fetch_a(), fetch_b());

// Separate tasks: may run in parallel
let h1 = tokio::spawn(fetch_a());
let h2 = tokio::spawn(fetch_b());
```

If `fetch_a` blocks inside `join!`, `fetch_b` cannot progress.

### 5.5 Send and 'static

`tokio::spawn` requires `Send + 'static`.

- **`Send`**: work stealing may move the task between threads at any `.await`, so everything held across it must be safe to move. `Rc` and `std::sync::MutexGuard` fail this.
- **`'static`**: the task may outlive its caller, so it cannot borrow the caller's locals. Move owned data in, or share it with `Arc`.

For `!Send` tasks, use `LocalSet` or `LocalRuntime`.

## 6. The Tokio scheduler

### 6.1 Flavours

**Multi-thread** (default for `#[tokio::main]`): one worker per core, with work stealing.

**Current-thread:** everything runs on the thread calling `block_on`. No stealing and less overhead. Good for tests, CLIs and thread-per-core designs.

```rust
let rt = tokio::runtime::Builder::new_multi_thread()
    .worker_threads(4)
    .max_blocking_threads(64)
    .enable_all()
    .build()?;
rt.block_on(serve());
```

### 6.2 Queues

Each worker has:

- a **LIFO slot** for the most recently woken task (like Go's `runnext`),
- a bounded **local queue** (256 entries),

and all workers share an **injection queue** for overflow and for tasks scheduled from outside the workers.

Workers check the injection queue and the I/O driver periodically so neither starves. When idle, they steal from peers, then park.

The LIFO slot shows how subtle scheduler tuning is: Tokio 1.51 allowed other workers to steal from it, and patch releases reverted that because of performance cost.

### 6.3 Reactor and drivers

Tokio has no separate sysmon-style monitor. Idle workers, and busy workers at intervals, drive the I/O and timer drivers themselves.

**Key implication:** if every worker is stuck in blocking code, nobody polls I/O or fires timers. Even your timeouts stop working.

### 6.4 `block_on`

`block_on` bridges sync to async by driving a future on the current thread. Calling it from inside an async context panics. Use `spawn_blocking` or `block_in_place` to cross back to sync code, and `Handle::block_on` from there.

## 7. I/O

### 7.1 Readiness

Both use the operating system's readiness or completion facilities: epoll on Linux, kqueue on BSD and macOS, IOCP on Windows. You ask the kernel to watch many sockets and report which are ready.

### 7.2 Go's netpoller

```go
n, err := conn.Read(buf) // looks blocking
```

Underneath: try a non-blocking read. If it would block, park the goroutine and register interest. When the socket is ready, make the goroutine runnable. The code reads as blocking, but no thread blocks.

### 7.3 Tokio's reactor

```rust
let n = stream.read(&mut buf).await?;
```

Built on the `mio` crate. If the read would block, the future stores its waker and returns `Pending`.

### 7.4 Files

Readiness polling does not help with ordinary disk files.

- **Go:** file reads are blocking syscalls; the P hand-off covers for them.
- **Tokio:** `tokio::fs` mostly sends the work to the blocking pool. `io_uring` support exists for some operations behind unstable flags.

Many tiny `tokio::fs` calls are expensive. Batch them inside one `spawn_blocking`.

## 8. Blocking and CPU-bound work

### 8.1 Go

Usually just write the code. Syscalls hand off the P, and long loops get preempted. You still need to **limit** CPU concurrency, since a million CPU-bound goroutines will not finish faster.

```go
var wg sync.WaitGroup
sem := make(chan struct{}, runtime.GOMAXPROCS(0))
for _, job := range jobs {
    sem <- struct{}{}
    wg.Go(func() {
        defer func() { <-sem }()
        process(job)
    })
}
wg.Wait()
```

### 8.2 Tokio

The rule: **do not hold a worker thread for long without reaching an `.await`.** A rough guide is tens to hundreds of microseconds, depending on your latency goals.

```rust
// Bad: stalls the worker
std::thread::sleep(Duration::from_secs(1));

// Good: yields
tokio::time::sleep(Duration::from_secs(1)).await;

// Good: blocking work goes elsewhere
let hash = tokio::task::spawn_blocking(move || expensive_hash(data)).await?;
```

| Tool | Use for | Watch out |
|---|---|---|
| `spawn_blocking` | Blocking I/O, sync libraries | Large default cap (512 threads); cannot be aborted once running |
| `block_in_place` | Blocking in the current task | Multi-thread only; stalls other futures in the same task |
| Dedicated thread | Long-lived loops | Communicate with channels |
| Rayon | Heavy parallel CPU work | Return results through a `oneshot` |

## 9. Preemption and fairness

### 9.1 Go

Early Go could only preempt at function calls, so a tight loop could freeze the program. Since Go 1.14, **asynchronous preemption** uses signals (`SIGURG` on Unix) to interrupt such loops.

Preemption does not make shared data safe. A goroutine can be interrupted, or run in parallel, between any two operations.

### 9.2 Tokio

Tokio cannot interrupt your code. It only regains control when `poll` returns.

A subtler problem: a task whose socket *always* has data never returns `Pending`. Tokio handles this with a **cooperative budget**: each task gets a number of operations per turn, after which Tokio's own resources return `Pending`. It does not protect against your pure CPU loop.

```rust
for (i, item) in items.iter().enumerate() {
    crunch(item);
    if i % 1000 == 0 {
        tokio::task::yield_now().await;
    }
}
```

## 10. Memory

### 10.1 Goroutine stacks

Stacks start small (around 2 KB; the runtime may adjust this). Each function checks for space on entry. If there is not enough, the runtime allocates a larger stack, copies the old one, and fixes up pointers into it. The GC can shrink underused stacks.

A goroutine that once recursed deeply can hold a large stack for a while.

### 10.2 Escape analysis

The Go compiler decides whether a value lives on the stack or heap.

```go
func a() int  { x := 1; return x }   // stack
func b() *int { x := 1; return &x }  // x normally escapes to heap
```

Inspect with `go build -gcflags=-m`. Fewer escapes mean less GC work.

### 10.3 Go's allocator

Based on size classes: each P has a local cache (`mcache`), backed by central lists (`mcentral`) and a page heap (`mheap`). Most small allocations need no global lock.

### 10.4 Go's garbage collector

A **concurrent, tri-colour, mark-and-sweep** collector. It is non-moving and non-generational.

- **White:** not yet seen. **Grey:** seen, children unscanned. **Black:** fully scanned.
- A **write barrier** records pointer changes during marking so live objects are not missed.
- Brief stop-the-world pauses start and end marking; most work runs alongside your code.
- **Mark assist:** goroutines that allocate quickly are made to help, which shows up as latency.

**Green Tea**, the default since Go 1.26, scans small objects in a way that has better memory locality and CPU scaling. The Go team expected roughly 10–40% lower GC overhead for GC-heavy programs.

Controls:

- `GOGC` (default 100): the heap may grow about 100% over the live heap before the next cycle. Higher trades memory for CPU.
- `GOMEMLIMIT`: a soft memory limit. In containers, leave headroom below the hard limit.

### 10.5 Rust and Tokio

Memory is freed deterministically when its owner is dropped. Each spawned task is normally one heap allocation holding the future and its metadata.

You can still have trouble:

- **Oversized futures:** move big buffers to the heap (`Vec`, `Box`).
- **Leaks:** `Arc` cycles, unbounded queues, tasks that never end.
- **Allocator fragmentation:** some services do better with jemalloc or mimalloc. Measure first.

## 11. Synchronization and communication

### 11.1 Go channels

A channel is a lock-protected structure with an optional ring buffer and queues of waiting senders and receivers.

| Operation | nil channel | open | closed |
|---|---|---|---|
| Send | blocks forever | sends or blocks | panics |
| Receive | blocks forever | receives or blocks | remaining values, then zero value |
| Close | panics | closes | panics |

- **Unbuffered:** sender and receiver meet. It is a synchronization point.
- **Buffered:** sender blocks only when full.

```go
select {
case v := <-in:
    handle(v)
case <-ctx.Done():
    return ctx.Err()
}
```

If several cases are ready, one is chosen at random.

### 11.2 Tokio channels

| Channel | Shape | Use |
|---|---|---|
| `mpsc` | many → one, bounded or unbounded | Work queues, actors |
| `oneshot` | one value | Replies |
| `broadcast` | every receiver sees each message | Events; slow receivers lag and lose messages |
| `watch` | latest value only | Config, shutdown flags |

### 11.3 Locks

Go's `sync.Mutex` parks goroutines, not threads. It has a starvation mode so long waiters eventually get the lock. It is not reentrant.

In Tokio you choose:

- **`std::sync::Mutex`**: right for short critical sections with no `.await` inside. This is the common case.
- **`tokio::sync::Mutex`**: use when the guard must live across `.await`. Fair, but more expensive.

```rust
let value = {
    let guard = state.lock().unwrap();
    guard.value.clone()
}; // released before awaiting
send(value).await;
```

Other tools: `RwLock`, `Semaphore` (limit concurrency), `Notify` (signal), atomics. Go equivalents include `sync.RWMutex`, `WaitGroup`, `Once`, `Cond`, `Pool`, `sync/atomic` and `errgroup`.

### 11.4 Safety guarantees

Safe Rust rejects **data races** at compile time through ownership, `Send` and `Sync`. Go detects them at run time with `-race`, and only on paths that execute.

Neither prevents deadlocks, logic races or starvation.

The Go memory model and Rust's atomics both rest on **happens-before**: without synchronization, do not assume one thread sees another's writes in order.

### 11.5 The actor pattern

One task owns the state and receives messages. It works well in both.

```rust
enum Msg { Get { key: String, reply: oneshot::Sender<Option<String>> } }

async fn store(mut rx: mpsc::Receiver<Msg>, map: HashMap<String, String>) {
    while let Some(Msg::Get { key, reply }) = rx.recv().await {
        let _ = reply.send(map.get(&key).cloned());
    }
}
```

## 12. Timers

**Go** keeps timers in per-P heaps, checked by the scheduler. Since Go 1.23, unreferenced timers can be garbage collected even if never stopped.

**Tokio** uses a hierarchical **timing wheel** with millisecond granularity. Like clock hands, coarse levels hold distant timers and cascade them into finer levels. Insert and cancel are cheap, which suits the many timeouts that never fire.

Neither promises exact timing. A busy scheduler fires timers late.

In periodic loops, decide what a missed tick means. Tokio's `interval` lets you set a `MissedTickBehavior`.

## 13. Cancellation, lifetimes and shutdown

This is where the two differ most in daily practice.

### 13.1 Go: cooperative, via context

You cannot kill a goroutine. You ask it to stop.

```go
ctx, cancel := context.WithTimeout(parent, 2*time.Second)
defer cancel()

req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
```

Rules: pass `ctx` as the first parameter, do not store it in structs, always call `cancel`, and make every blocking loop watch `ctx.Done()`.

**Goroutine leak:**

```go
func first() int {
    ch := make(chan int) // fix: make(chan int, 2)
    go func() { ch <- query1() }()
    go func() { ch <- query2() }()
    return <-ch // the loser blocks forever
}
```

Go 1.27 made the `goroutineleak` pprof profile generally available. It finds many, but not all, permanently blocked goroutines.

### 13.2 Tokio: drop the future

Dropping a future cancels it. Destructors run, and it is never polled again.

```rust
match tokio::time::timeout(Duration::from_secs(2), fetch()).await {
    Ok(result) => { /* finished */ }
    Err(_) => { /* fetch was dropped */ }
}
```

- Dropping a `JoinHandle` **does not** cancel the task; it detaches it.
- `abort()` takes effect when the task next yields.
- Dropping a `JoinSet` aborts its tasks.
- `CancellationToken` (from `tokio-util`) gives cooperative shutdown.

### 13.3 Cancellation safety

Any `.await` may be the last line that runs. In `select!`, losing branches are dropped.

```rust
loop {
    tokio::select! {
        r = stream.read_exact(&mut frame) => { /* ... */ }
        _ = tick.tick() => { /* may discard a partial read */ }
    }
}
```

`mpsc::Receiver::recv` is cancel-safe. `read_exact` and `write_all` are not. Fixes: check the documentation, keep progress in state outside the future, pin the future and reuse it, or give the operation its own task.

**Ask at each `.await`: "If execution stops here, is my state still consistent?"**

### 13.4 Graceful shutdown

The same steps in both:

1. Catch the signal.
2. Stop accepting new work.
3. Tell tasks to finish.
4. Wait, with a deadline.
5. Flush and close.

```rust
let token = CancellationToken::new();
let tracker = TaskTracker::new();
loop {
    tokio::select! {
        _ = tokio::signal::ctrl_c() => break,
        res = listener.accept() => {
            let (sock, _) = res?;
            tracker.spawn(serve(sock, token.child_token()));
        }
    }
}
token.cancel();
tracker.close();
tokio::time::timeout(Duration::from_secs(30), tracker.wait()).await.ok();
```

## 14. Errors and panics

**Go:** an unrecovered panic in *any* goroutine ends the process. `recover` works only in a deferred function on the same goroutine. `net/http` recovers handler panics, but not those in goroutines your handler starts. Some faults, such as concurrent map writes, cannot be recovered.

**Tokio:** with the default unwinding setting, a panic in a spawned task is caught and returned as a `JoinError`. If you never await the handle, you may miss it. With `panic = "abort"`, the process ends. A panic while holding a `std::sync::Mutex` poisons it.

## 15. Backpressure and overload

Cheap tasks make it easy to accept more work than you can finish. **A runtime does not protect you from overload.**

- Use bounded queues.
- Limit concurrency with semaphores.
- Set deadlines on every remote call.
- Shed load early rather than queue without limit.
- Retry with exponential backoff, jitter and a retry budget.

```rust
let permit = limit.clone().acquire_owned().await?;
tokio::spawn(async move {
    handle(req).await;
    drop(permit);
});
```

Acquire the permit **before** spawning. Otherwise you still create unlimited waiting tasks.

## 16. Observability and testing

| Need | Go | Rust/Tokio |
|---|---|---|
| CPU profile | `pprof` | `perf`, flamegraph, samply |
| Heap | `pprof` | heaptrack, allocator profilers |
| Stuck tasks | goroutine dump, leak profile | `tokio-console`, task dumps (limited support) |
| Scheduling trace | `go tool trace`, flight recorder | `tracing`, `tokio-console` |
| Runtime metrics | `runtime/metrics`, `GODEBUG=schedtrace=1000` | `Handle::metrics()`, `tokio-metrics` |
| Data races | `go test -race` | Compiler; Miri for unsafe code |
| Concurrency tests | `testing/synctest` | `start_paused = true`, `loom` |

Some Tokio tooling needs unstable build flags.

Measure latency **percentiles**, not averages. Watch queue depth and scheduling delay. Beware load generators that slow down when the server does, which hides bad latency (coordinated omission).

## 17. Tuning

**Go**

1. Profile first.
2. Cut allocations: preallocate slices, reuse buffers, consider `sync.Pool`.
3. Adjust `GOGC` and `GOMEMLIMIT`.
4. Reduce lock contention by sharding.
5. Try profile-guided optimization (PGO).

Since Go 1.25, the default `GOMAXPROCS` takes Linux container CPU limits into account.

**Tokio**

1. Build in release mode.
2. Find long polls and move blocking work out.
3. Watch future sizes and avoid needless `spawn`.
4. Buffer I/O (`BufReader`, `BufWriter`), and flush.
5. Reduce shared-state contention.
6. Set worker and blocking thread counts to suit the container, then measure.

For extreme cases, consider thread-per-core: one current-thread runtime per core with data partitioned between them. You gain locality and lose automatic load balancing.

## 18. Failure catalogue

| Symptom | Likely Go cause | Likely Tokio cause |
|---|---|---|
| Memory climbs steadily | Goroutine leak, retained slices, growing maps | Unbounded channel, detached tasks, `Arc` cycle |
| Latency spikes | GC assist, lock contention, CPU throttling | Blocking in async, lock contention |
| Everything freezes | Deadlock | All workers blocked, async deadlock |
| Low CPU, low throughput | Small pool, serialized lock | Same, or sequential `.await`s |
| High CPU when idle | Busy `select` with `default` | Self-waking future, loop on a closed channel |

Go reports "all goroutines are asleep" only when the *whole* program is stuck. One live server goroutine hides a partial deadlock.

A common Tokio surprise:

```rust
for url in &urls { fetch(url).await; }                 // sequential
futures::future::join_all(urls.iter().map(fetch)).await; // concurrent
```

For large lists, bound it with `buffer_unordered(n)`.

## 19. Choosing

| Priority | Lean towards |
|---|---|
| Fast delivery, easy onboarding | Go |
| CRUD APIs, control planes, CLIs | Go |
| Strict tail latency, small memory footprint | Tokio |
| Proxies, databases, embedded-adjacent services | Tokio |
| Compile-time data race protection | Tokio |
| Mixed blocking code with little ceremony | Go |

Very constrained embedded targets usually use other Rust executors, such as Embassy.

Be sceptical of benchmarks. "Spawn a million tasks" measures little about a service limited by its database. Benchmark your own workload, with realistic payloads and concurrency.

## 20. Mental models and exercises

### Seven ideas to keep

1. **A runtime makes waiting cheap, not work free.**
2. **A goroutine is a paused stack. A future is a paused value.**
3. **Go can take control back. Tokio waits for you to return it.**
4. **Every task needs an owner and an exit.**
5. **Every queue needs a bound.**
6. **Every wait needs a deadline.**
7. **Shared resources set the limit.** Ten thousand tasks behind ten database connections run ten queries at once.

### Questions for any design

- What is the task waiting on, and who wakes it?
- What stays in memory while it waits?
- What happens if it never wakes?
- What happens at 10× load?
- Is this CPU work or waiting?

### Exercises (do each in both languages)

1. An echo server. Hold 10,000 idle connections and measure memory.
2. Add CPU work to one request path. Observe the latency of the others.
3. Create a deliberate task leak, then find it with the tools.
4. Add a bounded worker pool and overload it.
5. Implement graceful shutdown with a 10-second deadline.
6. In Rust, write a `Delay` future by hand, including the waker.
7. Write a tiny single-threaded executor. This teaches more than any other exercise.

### Where to go deeper

- Go source: `src/runtime/proc.go` (start with its opening comment), `chan.go`, `netpoll.go`, `mgc.go`
- The Go memory model and the official GC guide on go.dev
- The Tokio tutorial on tokio.rs and the `tokio::runtime` documentation
- *Asynchronous Programming in Rust* (the official async book)
