# Closures in Go — The Complete Mental-Model Guide

> Goal: not just to *use* closures, but to be able to **see** them: where the
> variables live, who points at whom, what the compiler generates, what the GC
> sees, and how the same idea looks in C and Rust.

Programs marked `// FILE: name.ext` are complete and runnable.

---

## Table of Contents

1. [The one-sentence definition and the core mental model](#1-the-core-mental-model)
2. [Prerequisites: functions as values in Go](#2-prerequisites-functions-as-values-in-go)
3. [Scope, free variables, bound variables](#3-scope-free-variables-bound-variables)
4. [Capture semantics: variables, not values](#4-capture-semantics-variables-not-values)
5. [Go runtime architecture: what a closure really is](#5-go-runtime-architecture-what-a-closure-really-is)
6. [Escape analysis, stack vs heap](#6-escape-analysis-stack-vs-heap)
7. [Capture by value vs by reference (compiler optimization)](#7-capture-by-value-vs-by-reference-compiler-optimization)
8. [Loop variables: the classic trap and the Go 1.22 fix](#8-loop-variables-the-classic-trap-and-the-go-122-fix)
9. [defer, named results, recover](#9-defer-named-results-recover)
10. [Closures and concurrency](#10-closures-and-concurrency)
11. [Patterns catalogue](#11-patterns-catalogue)
12. [Method values and method expressions](#12-method-values-and-method-expressions)
13. [Recursion with closures](#13-recursion-with-closures)
14. [Generics and closures](#14-generics-and-closures)
15. [Range-over-func iterators (Go 1.23+): the compiler builds closures for you](#15-range-over-func-iterators-go-123)
16. [Memory, GC, and leaks](#16-memory-gc-and-leaks)
17. [Performance: inlining, allocation, indirect calls](#17-performance-inlining-allocation-indirect-calls)
18. [Closures vs objects vs interfaces](#18-closures-vs-objects-vs-interfaces)
19. [Equality, nil, reflection, stack traces](#19-equality-nil-reflection-stack-traces)
20. [Pitfalls checklist](#20-pitfalls-checklist)
21. [Implementations: C, Go (manual), Rust](#21-implementations-c-go-manual-rust)
22. [Side-by-side architecture: Go vs Rust vs C](#22-side-by-side-architecture-go-vs-rust-vs-c)
23. [Exercises with answers](#23-exercises-with-answers)
24. [Cheat sheet](#24-cheat-sheet)

---

## 1. The core mental model

**A closure is a function value together with the variables it captured from
the scope in which it was written.**

Two things travel together:

```
          closure value
   +--------------------------+
   |  CODE   : which function |-----> machine code of the function body
   +--------------------------+
   |  CONTEXT: which variables|-----> the free variables it uses (its environment)
   +--------------------------+
```

- **Code** is shared. Ten closures made from the same function literal use the
  *same* machine code.
- **Context** is per-instance. Each time the enclosing function runs and the
  literal is evaluated, a *new* closure is created with its *own* context
  (or at least its own captured variables).

Everything in this guide follows from that picture:

| Question | Answer from the model |
|---|---|
| Why does a closure remember state after the outer function returned? | The context points at variables kept alive (on the heap in Go). |
| Why do two closures sometimes share state? | Their contexts point at the **same variable**. |
| Why do two calls of the outer function not share state? | Each call creates fresh variables, hence fresh contexts. |
| Why do loop closures misbehave (pre-1.22)? | They all pointed at the *one* loop variable. |
| Why can closures cause allocation? | Variables must outlive the stack frame → "escape" to heap. |
| Why can closures cause memory retention? | The context keeps everything it points to reachable. |

---

## 2. Prerequisites: functions as values in Go

Go has **first-class functions**: a function can be assigned to a variable,
passed as an argument, returned, stored in a struct/map/slice, and sent on a
channel.

### 2.1 Function types

```go
type BinaryOp func(a, b int) int          // a named function type
var f func(string) error                  // an unnamed function type variable
```

A function type is identified by its **parameter and result types** (not names):

```go
func(a, b int) int   ==   func(x int, y int) int   // identical types
```

### 2.2 Function declarations vs function literals

```go
func add(a, b int) int { return a + b }     // declaration: has a name, top-level

addv := func(a, b int) int { return a + b } // literal (anonymous function)
```

A **function literal** (`func(...) {...}` appearing in an expression) is the
syntax that can form a closure. A top-level declared function can only refer to
package-level identifiers, so it never captures anything.

### 2.3 Immediately-invoked literal

```go
result := func(x int) int { return x * x }(7)   // 49
```

### 2.4 Zero value

The zero value of a function type is `nil`. Calling a nil function panics:

```go
var f func()
f() // panic: invalid memory address or nil pointer dereference
```

---

## 3. Scope, free variables, bound variables

Go uses **lexical (static) scope**: a name refers to the declaration found by
looking outward through the *source text* nesting, **not** through the call
stack at runtime.

```go
x := 10                       // declared in outer scope
f := func(y int) int {        // y: BOUND variable (parameter)
    return x + y              // x: FREE variable (declared outside the literal)
}
```

- **Bound variable**: declared inside the function (parameters, locals).
- **Free variable**: used inside the function but declared outside of it.
- **Closure** = function literal + bindings for all its free variables.

A function literal with **no free variables** is not a "real" closure; Go
represents it as a static function value with no allocation (see §5.4).

### 3.1 Lexical vs dynamic scope

```go
// FILE: scope.go
package main

import "fmt"

var name = "global"

func show() { fmt.Println(name) }

func main() {
	name := "local-in-main" // shadows, but show() does NOT see it
	_ = name
	show() // prints: global   (lexical scope; dynamic scope would print local-in-main)
}
```

### 3.2 Shadowing and which variable is captured

```go
x := 1
f := func() int {
    x := 100      // NEW variable; shadows the outer x
    return x
}
x = 2
fmt.Println(f(), x) // 100 2   (the literal never touched the outer x)
```

Capture is decided by **name resolution at compile time**: the closure captures
the variable that the identifier resolves to.

---

## 4. Capture semantics: variables, not values

The most important semantic rule:

> **Go closures capture *variables*, not the values those variables had at
> creation time.**

```go
// FILE: capture.go
package main

import "fmt"

func main() {
	x := 1
	show := func() { fmt.Println("x =", x) }

	show() // x = 1
	x = 2
	show() // x = 2   <- sees the update
	func() { x = 3 }()
	show() // x = 3   <- and the closure can also write
}
```

### 4.1 Shared state between sibling closures

```go
// FILE: sibling.go
package main

import "fmt"

func newCell() (get func() int, set func(int)) {
	v := 0
	get = func() int { return v }
	set = func(n int) { v = n }
	return
}

func main() {
	get, set := newCell()
	set(42)
	fmt.Println(get()) // 42  — both closures point at the SAME v
}
```

```
 get ──► closure A { code=getFn, &v ─┐ }
                                     ├──► v (one variable on heap)
 set ──► closure B { code=setFn, &v ─┘ }
```

### 4.2 Independent state across invocations of the outer function

```go
// FILE: counter.go
package main

import "fmt"

func counter() func() int {
	n := 0 // a NEW n per call to counter()
	return func() int {
		n++
		return n
	}
}

func main() {
	a, b := counter(), counter()
	fmt.Println(a(), a(), a()) // 1 2 3
	fmt.Println(b(), b())      // 1 2    (independent)
}
```

```
 a ──► closure{ code=counter.func1, &n1 } ──► n1 = 3
 b ──► closure{ code=counter.func1, &n2 } ──► n2 = 2
         ^ same code, different environments
```

### 4.3 Capturing a copy deliberately

If you want a snapshot, make a copy:

```go
x := 1
snap := x                 // copy
f := func() int { return snap }
x = 99
fmt.Println(f())          // 1
```

or pass it as an argument at creation time:

```go
f := func(v int) func() int { return func() int { return v } }(x)
```

---

## 5. Go runtime architecture: what a closure really is

### 5.1 The `funcval` object

In the Go runtime (`runtime/runtime2.go`) a function value is a **pointer to a
`funcval`**:

```go
type funcval struct {
    fn uintptr
    // variable-size, fn-specific data here
}
```

So a `func(...)` variable is **one machine word**: a pointer to a block whose
first word is the code address, followed by the captured data.

```
   func value (1 word)             funcval block
   +-----------------+            +----------------------+
   |   pointer  ─────┼──────────► | fn  (code address)   |──► machine code
   +-----------------+            +----------------------+
                                  | captured var #1 (or pointer to it) |
                                  | captured var #2 ...               |
                                  +----------------------+
```

### 5.2 Calling convention: the closure context register

Calling a func value is an *indirect call* with a hidden "context pointer".
On amd64 (Go's internal ABI), that context pointer is passed in **`DX`**:

```
; call f()   where f is a func value
MOVQ  f, DX          ; DX = pointer to funcval  (the "closure context")
MOVQ  (DX), AX       ; AX = funcval.fn          (code address)
CALL  AX             ; callee finds its captured data via DX
```

Inside the closure body the compiler emits code that reads captured variables
as **offsets from DX** (in SSA this is `GetClosurePtr`). That is the entire
mechanism: there is no magic.

### 5.3 What the compiler does: closure conversion

The compiler rewrites each function literal into an ordinary top-level function
that takes its environment as a hidden parameter. Given:

```go
func counter() func() int {
    n := 0
    return func() int { n++; return n }
}
```

the compiler produces (conceptually):

```go
type counter_func1_ctx struct {
    fn uintptr          // = address of counter_func1
    n  *int             // captured BY REFERENCE
}

func counter_func1(ctx *counter_func1_ctx) int {   // symbol: main.counter.func1
    *ctx.n++
    return *ctx.n
}

func counter() *counter_func1_ctx {
    n := new(int)                       // "moved to heap: n"
    return &counter_func1_ctx{          // "func literal escapes to heap"
        fn: counter_func1,
        n:  n,
    }
}
```

This transformation has names in compiler theory: **closure conversion** /
**lambda lifting** (the function is "lifted" to top level; free variables
become explicit parameters/fields).

### 5.4 Three kinds of function values

| Kind | Example | Representation |
|---|---|---|
| Top-level function | `f := strings.ToUpper` | pointer to a **static, read-only** funcval (`pkg.fn·f` symbol) with only `fn`. No allocation. |
| Literal, no captures | `func(x int) int { return x+1 }` | Also a static funcval. No allocation. |
| Literal with captures | `func() int { n++; return n }` | funcval **with environment**; allocated on stack if it doesn't escape, else on heap. |

### 5.4.1 Full memory picture for `counter()`

```
 Before return                                   After return (frame popped)
 ─────────────                                   ───────────────────────────
 STACK                      HEAP                 STACK            HEAP
 +---------------------+                         +-------------+
 | counter() frame     |                         | main frame  |
 |  n  (ptr to heap)───┼──┐                      |  a ──────────────┐
 |  ret slot ──────────┼─┐│                      +-------------+    │
 +---------------------+ ││                                         ▼
                         ││   +----------------+     +--------------------------+
                         │└──►| n = 0   (int)  |     | funcval                  |
                         │    +----------------+     |  fn = main.counter.func1 |
                         │                           |  n  ───────┐             |
                         │    +--------------------+ +------------│-------------+
                         └───►| funcval            |              ▼
                              |  fn = ...func1     |        +------------+
                              |  n  ───► (above)   |        | n = 3      |
                              +--------------------+        +------------+
```

The stack frame of `counter()` is gone, but `n` lives on in the heap, kept
alive by the funcval, which is kept alive by `a` in `main`. The garbage
collector traces this chain.

### 5.5 Full pipeline: from source to running code

```
  source
    │
    ▼
 ┌────────────┐   parse            ┌──────────────────────────┐
 │  syntax    │──────────────────► │ AST with OCLOSURE nodes   │
 └────────────┘                    └─────────────┬────────────┘
                                                 ▼
                                   ┌──────────────────────────┐
                                   │ type check (types2)      │  resolves which names are
                                   │ + free-variable analysis │  free in each literal
                                   └─────────────┬────────────┘
                                                 ▼
                                   ┌──────────────────────────┐
                                   │ escape analysis          │  does the closure escape?
                                   │                          │  does the captured var escape?
                                   └─────────────┬────────────┘
                                                 ▼
                                   ┌──────────────────────────┐
                                   │ closure capture decision │  by value (small, never
                                   │                          │  reassigned) or by reference
                                   └─────────────┬────────────┘
                                                 ▼
                                   ┌──────────────────────────┐
                                   │ SSA gen: closure body    │  GetClosurePtr = DX
                                   │ becomes pkg.outer.funcN  │
                                   └─────────────┬────────────┘
                                                 ▼
                                      assembly / object code
```

### 5.6 Calling convention: direct vs indirect calls

```
 Direct call (known function)            Indirect call (func value)
 ────────────────────────────            ─────────────────────────────
 CALL main.add                            MOVQ f, DX
                                          MOVQ (DX), AX
                                          CALL AX
 - target known at compile time           - target loaded at runtime
 - can be inlined                         - usually NOT inlined (unless the
 - no context register                      compiler can prove which function
                                            it is; see §17)
```

---

## 6. Escape analysis, stack vs heap

Go decides **at compile time** where each variable lives. If a variable's
address outlives the function frame, it must go to the heap ("escapes").

### 6.1 Case A: closure escapes → captured variable moves to heap

```go
func counter() func() int {
    n := 0
    return func() int { n++; return n } // closure returned: escapes
}
```

Ask the compiler:

```
$ go build -gcflags='-m' .
./main.go:5:2: moved to heap: n
./main.go:6:9: func literal escapes to heap
```

(Typical output; line numbers and wording vary slightly by Go version.)

### 6.2 Case B: closure does not escape → everything stays on stack

```go
func sumAll(xs []int) int {
    total := 0
    add := func(v int) { total += v } // used only here
    for _, v := range xs {
        add(v)
    }
    return total
}
```

```
./main.go:4:9: func literal does not escape
```

`total` stays on the stack; the funcval itself is a stack object. Often the
compiler also **inlines** `add`. No allocation at all.

### 6.3 What makes a closure escape?

- Returned from the function.
- Stored in a heap object, global, map, slice that escapes, channel.
- Passed to a function whose parameter is analyzed as "leaks" (e.g. goroutine
  `go func(){...}()`, `defer` in some cases, interface conversion, calls through
  unknown function values).
- Captured by another closure that escapes.

Passing a closure to a function that the compiler *can see* doesn't leak its
parameter (e.g., `sort.Slice` less-func does not leak) keeps it on the stack.

### 6.4 Escape decision tree

```
   closure literal evaluated
              │
              ▼
   can the closure value outlive this frame?
        ┌─────┴─────┐
       no           yes
        │            │
        ▼            ▼
 funcval on stack   funcval on heap
        │            │
        ▼            ▼
 captured vars:      captured-by-reference vars: moved to heap
 stay on stack       captured-by-value vars: copied into the heap funcval
```

### 6.5 Tooling

```
go build -gcflags='-m'          # escape decisions
go build -gcflags='-m -m'       # reasons ("flow:" explanations)
go build -gcflags='-l'          # disable inlining (to see the un-inlined picture)
go test -bench . -benchmem      # allocs/op shows whether closures allocate
go tool objdump -s 'main\.counter' ./bin    # see the real assembly
```

---

## 7. Capture by value vs by reference (compiler optimization)

Semantically, Go closures **share the variable** (by reference). As an
optimization, the compiler may copy the value into the closure when this is
**unobservable**:

A variable is captured **by value** when all hold:

1. It is **never reassigned after being captured** (assigned only at its
   declaration),
2. Its **address is never taken**, and
3. Its size is small (**≤ 128 bytes**).

Otherwise it is captured **by reference**.

```go
func f() func() int {
    a := 10          // never modified: captured by VALUE (copied into funcval)
    b := 0           // modified inside closure: captured by REFERENCE
    return func() int {
        b++
        return a + b
    }
}
```

```
 funcval layout (conceptual)
 +---------------------+
 | fn                  |
 | a = 10   (value)    |   <- copy; no separate heap cell needed
 | &b ──────────────┐  |
 +------------------│--+
                    ▼
                 +-------+
                 | b = 0 |  (heap cell)
                 +-------+
```

Why it matters: by-value capture avoids a separate allocation for the
variable. **You cannot observe the difference semantically**; it only changes
allocation counts. So write for clarity, and verify with `-gcflags=-m`.

---

## 8. Loop variables: the classic trap and the Go 1.22 fix

### 8.1 Before Go 1.22 (the trap)

A `for` loop declared **one** variable shared across all iterations:

```go
// go.mod: go 1.21 (or older)
var fs []func()
for i := 0; i < 3; i++ {
    fs = append(fs, func() { fmt.Println(i) })
}
for _, f := range fs { f() }   // prints 3 3 3
```

```
 ONE variable i  ──────────────►  [ 3 ]   (final value after loop exit)
        ▲  ▲  ▲
        │  │  └─ closure #3
        │  └──── closure #2
        └─────── closure #1
```

Classic fixes:

```go
for i := 0; i < 3; i++ {
    i := i                      // shadow: new variable per iteration
    fs = append(fs, func() { fmt.Println(i) })
}
// or:
for i := 0; i < 3; i++ {
    fs = append(fs, func(i int) func() { return func() { fmt.Println(i) } }(i))
}
```

### 8.2 Go 1.22+ (per-iteration variables)

Since **Go 1.22**, each iteration of a `for` loop (both 3-clause and `range`
loops) has **its own copy** of the loop variable — *if* the module's `go.mod`
declares `go 1.22` or newer. The same code now prints `0 1 2`.

```go
// FILE: loopvar.go
// run with go.mod 'go 1.22' or newer (prints 0 1 2); with 'go 1.21' it prints 3 3 3
package main

import "fmt"

func main() {
	var fs []func()
	for i := 0; i < 3; i++ {
		fs = append(fs, func() { fmt.Println(i) })
	}
	for _, f := range fs {
		f()
	} // 0 1 2
}
```

```
 iteration 0: i₀ = 0 ◄── closure #1
 iteration 1: i₁ = 1 ◄── closure #2
 iteration 2: i₂ = 2 ◄── closure #3
```

How the 3-clause loop works with per-iteration copies: at the end of each
iteration, a fresh variable is created, initialized with the previous
iteration's value, **then** the post statement (`i++`) runs on the fresh one.
So a closure created during iteration *k* never sees the increment.

Important consequences:

- Behavior is gated by the **`go` directive in go.mod** (language version), not
  by the toolchain alone. An old `go 1.21` module compiled by a new toolchain
  keeps the old semantics.
- `go vet` has a `loopclosure` check for the old behavior.
- Per-iteration variables cost nothing if no closure captures them (the compiler
  only creates separate copies when a closure captures the loop variable and it
  would matter).
- `for i := range 3` (range over int, also 1.22) follows the same rules.
- Hidden bug class remains when you capture **a variable declared outside the
  loop**: that is still one shared variable.

```go
var last string
for _, s := range []string{"a", "b"} {
    last = s                              // shared outer var, updated each iteration
    defer func() { fmt.Println(last) }()  // prints "b" twice
}
```

---

## 9. defer, named results, recover

`defer` takes a call. Two different moments matter:

- **Arguments** of the deferred call are evaluated **immediately** (at the
  `defer` statement).
- A **closure body** runs later and reads captured variables **at execution
  time**.

```go
// FILE: deferdemo.go
package main

import "fmt"

func main() {
	x := 1
	defer fmt.Println("direct, arg evaluated now:", x) // prints 1
	defer func() { fmt.Println("closure, reads later:", x) }() // prints 2
	x = 2
}
```

Output order (LIFO): `closure, reads later: 2` then `direct, arg evaluated now: 1`.

### 9.1 Modifying named results

Because a deferred closure can capture *named result variables*, it can change
what the function returns:

```go
// FILE: namedresult.go
package main

import (
	"errors"
	"fmt"
)

func doWork() (err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("recovered: %v", r) // changes the returned value
		}
	}()
	panic("boom")
}

func wrap() (n int, err error) {
	defer func() {
		if err != nil {
			err = fmt.Errorf("wrap: %w", err)
		}
	}()
	return 0, errors.New("inner")
}

func main() {
	fmt.Println(doWork()) // recovered: boom
	fmt.Println(wrap())   // 0 wrap: inner
}
```

`recover()` only works when called **directly** by a deferred function (the
closure above qualifies).

### 9.2 defer in loops

```go
for _, name := range files {
    f, _ := os.Open(name)
    defer f.Close()          // runs at function end, not per iteration → fd leak for big loops
}
```

Wrap the body in a function (closure) so `defer` runs per iteration:

```go
for _, name := range files {
    func() {
        f, err := os.Open(name)
        if err != nil { return }
        defer f.Close()
        // use f
    }()
}
```

### 9.3 Cleanup-factory pattern

```go
func setup() (cleanup func()) {
    // acquire resources...
    return func() { /* release them */ }
}

cleanup := setup()
defer cleanup()
```

---

## 10. Closures and concurrency

A goroutine started with a closure **shares** captured variables with its
creator. That is powerful and dangerous.

### 10.1 The data race

```go
count := 0
var wg sync.WaitGroup
for range 100 {
    wg.Add(1)
    go func() {
        defer wg.Done()
        count++          // DATA RACE: unsynchronized access to shared 'count'
    }()
}
wg.Wait()
```

Detect with `go run -race .` / `go test -race`.

### 10.2 Fix 1: mutex inside the closure's environment

```go
// FILE: racefix.go
package main

import (
	"fmt"
	"sync"
)

func main() {
	var (
		mu    sync.Mutex
		count int
		wg    sync.WaitGroup
	)
	for range 100 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			mu.Lock()
			count++
			mu.Unlock()
		}()
	}
	wg.Wait()
	fmt.Println(count) // 100
}
```

### 10.3 Fix 2: atomic

```go
var count atomic.Int64
go func() { count.Add(1) }()
```

### 10.4 Fix 3: confine state to one goroutine (share by communicating)

```go
// FILE: confine.go
package main

import "fmt"

func main() {
	inc := make(chan struct{})
	get := make(chan int)

	go func() { // the ONLY goroutine that touches n
		n := 0
		for {
			select {
			case <-inc:
				n++
			case get <- n:
			}
		}
	}()

	for range 5 {
		inc <- struct{}{}
	}
	fmt.Println(<-get) // 5
}
```

### 10.5 Passing values instead of capturing

```go
for _, job := range jobs {
    go func(j Job) { process(j) }(job)    // explicit copy; safe on every Go version
}
```

### 10.6 Goroutine/closure lifetime picture

```
 main goroutine                    spawned goroutine
 ──────────────                    ─────────────────
 count (heap)  ◄──────────────────  closure env { &count }
      ▲                                     │
      └── both goroutines read/write this ──┘   ⇒ need synchronization
```

### 10.7 WaitGroup.Go (Go 1.25+) and errgroup

Go 1.25 added `sync.WaitGroup.Go(func())`, which wraps `Add(1)` + goroutine +
`Done`. `golang.org/x/sync/errgroup` provides `g.Go(func() error {...})` with
first-error cancellation. Both take **closures**; the same capture rules apply.

---

## 11. Patterns catalogue

### 11.1 Generators / stateful iterators

```go
// FILE: fib.go
package main

import "fmt"

func fibGen() func() int {
	a, b := 0, 1
	return func() int {
		r := a
		a, b = b, a+b
		return r
	}
}

func main() {
	next := fibGen()
	for range 10 {
		fmt.Print(next(), " ") // 0 1 1 2 3 5 8 13 21 34
	}
	fmt.Println()
}
```

### 11.2 Function factories / partial application / currying

```go
func adder(k int) func(int) int { return func(x int) int { return x + k } }
add5 := adder(5)
add5(3) // 8

func curry(f func(a, b int) int) func(int) func(int) int {
    return func(a int) func(int) int { return func(b int) int { return f(a, b) } }
}
```

### 11.3 Memoization

```go
// FILE: memo.go
package main

import (
	"fmt"
	"sync"
)

func Memoize[K comparable, V any](f func(K) V) func(K) V {
	var mu sync.Mutex
	cache := make(map[K]V)
	return func(k K) V {
		mu.Lock()
		defer mu.Unlock()
		if v, ok := cache[k]; ok {
			return v
		}
		v := f(k)
		cache[k] = v
		return v
	}
}

func main() {
	calls := 0
	slowSquare := func(n int) int { calls++; return n * n }
	fast := Memoize(slowSquare)
	fmt.Println(fast(9), fast(9), fast(9), "calls:", calls) // 81 81 81 calls: 1
}
```

Caution: a recursive function that calls its *own memoized version* while
holding a non-reentrant mutex will deadlock; use per-key `sync.Once`-style
entries or release the lock around the computation.

### 11.4 Middleware / decorators (HTTP, RPC, logging, retry)

```go
// FILE: middleware.go
package main

import (
	"fmt"
	"time"
)

type Handler func(string) string

func Logging(next Handler) Handler {
	return func(s string) string {
		start := time.Now()
		out := next(s)
		_ = time.Since(start) // measure; real code would log it
		fmt.Printf("handled %q\n", s)
		return out
	}
}

func Retry(n int, next func() error) func() error {
	return func() (err error) {
		for i := 0; i < n; i++ {
			if err = next(); err == nil {
				return nil
			}
		}
		return err
	}
}

func main() {
	h := Logging(func(s string) string { return "hello " + s })
	fmt.Println(h("gopher"))
}
```

With `net/http`:

```go
func Auth(next http.Handler) http.Handler {
    return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
        if r.Header.Get("Authorization") == "" {
            http.Error(w, "unauthorized", 401); return
        }
        next.ServeHTTP(w, r)     // 'next' is captured
    })
}
```

Chain picture: each layer is a closure holding the next layer.

```
 request ──► Auth{next ─┐}
                        ▼
                  Logging{next ─┐}
                                ▼
                            handler
```

### 11.5 Functional options

```go
// FILE: options.go
package main

import (
	"fmt"
	"time"
)

type Server struct {
	addr    string
	timeout time.Duration
	tls     bool
}

type Option func(*Server)

func WithTimeout(d time.Duration) Option { return func(s *Server) { s.timeout = d } }
func WithTLS() Option                    { return func(s *Server) { s.tls = true } }

func NewServer(addr string, opts ...Option) *Server {
	s := &Server{addr: addr, timeout: 30 * time.Second}
	for _, o := range opts {
		o(s)
	}
	return s
}

func main() {
	s := NewServer(":8080", WithTimeout(5*time.Second), WithTLS())
	fmt.Printf("%+v\n", *s)
}
```

Each `Option` is a closure capturing its configuration argument (`d`).

### 11.6 Strategy / callbacks / event handlers

```go
type Bus struct{ handlers map[string][]func(any) }
func (b *Bus) On(ev string, h func(any)) { b.handlers[ev] = append(b.handlers[ev], h) }
func (b *Bus) Emit(ev string, v any)     { for _, h := range b.handlers[ev] { h(v) } }
```

### 11.7 Lazy evaluation / thunks

```go
func Lazy[T any](f func() T) func() T {
    var once sync.Once
    var v T
    return func() T { once.Do(func() { v = f() }); return v }
}
```

(`sync.OnceValue` in the standard library does exactly this since Go 1.21.)

### 11.8 State machine as functions returning functions

```go
// FILE: statefn.go
package main

import "fmt"

type stateFn func(*machine) stateFn

type machine struct{ n int }

func start(m *machine) stateFn { m.n++; fmt.Println("start", m.n); return middle }
func middle(m *machine) stateFn {
	m.n++
	fmt.Println("middle", m.n)
	if m.n > 3 {
		return nil
	}
	return middle
}

func main() {
	m := &machine{}
	for s := stateFn(start); s != nil; {
		s = s(m)
	}
}
```

### 11.9 Test helpers and `t.Cleanup`

```go
func TestX(t *testing.T) {
    t.Cleanup(func() { /* runs after test */ })
    t.Run("case", func(t *testing.T) { /* closure over outer test state */ })
}
```

### 11.10 Table-driven tests with parallel subtests

```go
for _, tc := range cases {          // Go 1.22+: tc is per-iteration
    t.Run(tc.name, func(t *testing.T) {
        t.Parallel()
        got := f(tc.in)             // captures tc
        if got != tc.want { t.Errorf(...) }
    })
}
```

### 11.11 Sorting / slices with comparator closures

```go
sort.Slice(people, func(i, j int) bool { return people[i].Age < people[j].Age })
slices.SortFunc(people, func(a, b Person) int { return cmp.Compare(a.Age, b.Age) })
```

### 11.12 Rate limiter / token counter

```go
func newLimiter(max int) func() bool {
    var mu sync.Mutex
    used := 0
    return func() bool {
        mu.Lock(); defer mu.Unlock()
        if used >= max { return false }
        used++
        return true
    }
}
```

### 11.13 Closures as "private state" (encapsulation)

```go
func NewStack() (push func(int), pop func() (int, bool)) {
    var data []int                  // inaccessible from outside
    push = func(v int) { data = append(data, v) }
    pop = func() (int, bool) {
        if len(data) == 0 { return 0, false }
        v := data[len(data)-1]
        data = data[:len(data)-1]
        return v, true
    }
    return
}
```

---

## 12. Method values and method expressions

A **method value** `x.Method` is a closure: it binds the receiver at the time
it is evaluated.

```go
// FILE: methodval.go
package main

import "fmt"

type T struct{ n int }

func (t T) Val() int { return t.n } // value receiver
func (t *T) Inc()    { t.n++ }      // pointer receiver

func main() {
	t := T{1}
	f := t.Val // receiver t is COPIED now
	g := t.Inc // receiver &t is bound (pointer)
	t.n = 10
	fmt.Println(f())   // 1     (copy made at evaluation)
	g()                // increments the real t
	fmt.Println(t.n)   // 11
	h := T.Val         // method EXPRESSION: receiver becomes first parameter
	fmt.Println(h(t))  // 11
}
```

```
 f := t.Val      funcval{ fn=T.Val-wrapper, recv=copy of t }
 g := t.Inc      funcval{ fn=(*T).Inc-wrapper, recv=&t }
 h := T.Val      static funcval, signature func(T) int  (no binding)
```

Pitfall: `defer mu.Unlock()` on a **value** copy of a mutex silently locks a
copy. Bind pointer receivers deliberately.

---

## 13. Recursion with closures

A literal cannot refer to the variable being declared in the same statement:

```go
fib := func(n int) int {      // compile error: undefined: fib
    if n < 2 { return n }
    return fib(n-1) + fib(n-2)
}
```

Declare first, then assign:

```go
// FILE: recur.go
package main

import "fmt"

func main() {
	var fib func(int) int
	fib = func(n int) int {
		if n < 2 {
			return n
		}
		return fib(n-1) + fib(n-2)
	}
	fmt.Println(fib(20)) // 6765
}
```

```
 fib (variable, captured BY REFERENCE because it is assigned after declaration)
   │
   ▼
 funcval { fn=main.func1, &fib ─┐ }
              ▲                 │  the closure points at the variable
              └─────────────────┘  that points at the closure (a cycle; GC handles it)
```

The call goes through an indirect call each recursion; a regular named function
is generally faster for hot recursive code.

---

## 14. Generics and closures

Closures combine naturally with generics for functional helpers:

```go
// FILE: generic.go
package main

import "fmt"

func Map[T, U any](xs []T, f func(T) U) []U {
	out := make([]U, 0, len(xs))
	for _, x := range xs {
		out = append(out, f(x))
	}
	return out
}

func Filter[T any](xs []T, pred func(T) bool) []T {
	var out []T
	for _, x := range xs {
		if pred(x) {
			out = append(out, x)
		}
	}
	return out
}

func Reduce[T, A any](xs []T, init A, f func(A, T) A) A {
	acc := init
	for _, x := range xs {
		acc = f(acc, x)
	}
	return acc
}

func main() {
	limit := 3
	xs := []int{1, 2, 3, 4, 5}
	big := Filter(xs, func(x int) bool { return x > limit }) // captures limit
	sq := Map(big, func(x int) string { return fmt.Sprint(x * x) })
	sum := Reduce(xs, 0, func(a, x int) int { return a + x })
	fmt.Println(big, sq, sum) // [4 5] [16 25] 15
}
```

Notes:
- Generic functions are compiled with **GC-shape stenciling + dictionaries**,
  so closure parameters of generic functions are still ordinary func values.
- Methods cannot have their own type parameters, so closure-returning
  generic helpers are usually package-level functions.

---

## 15. Range-over-func iterators (Go 1.23+)

Go 1.23 allows `for x := range seq` where `seq` is a function
`func(yield func(T) bool)` (`iter.Seq[T]`). The loop **body is compiled into a
closure** that is passed as `yield`.

```go
// FILE: iter.go
package main

import (
	"fmt"
	"iter"
)

func Count(n int) iter.Seq[int] {
	return func(yield func(int) bool) {
		for i := 0; i < n; i++ {
			if !yield(i) { // yield returns false when the loop 'break's
				return
			}
		}
	}
}

func main() {
	sum := 0
	for v := range Count(5) {
		if v == 4 {
			break
		}
		sum += v
	}
	fmt.Println(sum) // 0+1+2+3 = 6
}
```

What the compiler does (conceptually):

```go
Count(5)(func(v int) bool {      // loop body becomes a closure
    if v == 4 { return false }   // 'break'  → return false
    sum += v                     // 'sum' captured by reference
    return true                  // end of body → continue
})
```

```
   caller frame                     iterator frame (inside Count)
   ┌────────────────┐               ┌────────────────────────┐
   │ sum            │◄──captured────│ yield(i)  ── calls ──► body-closure
   │ body-closure   │               │ for i := 0; i<n; i++   │
   └────────────────┘               └────────────────────────┘
```

Other forms: `iter.Seq2[K,V]`, pull iterators via `iter.Pull` (which uses
coroutine-like switching).

Rules: the iterator must not call `yield` after it returned false (runtime
panics), and `defer` inside the loop body still belongs to the *enclosing*
function (the compiler handles this).

---

## 16. Memory, GC, and leaks

A closure keeps **everything it captures** reachable. Typical leaks:

### 16.1 Capturing a big object to use a small part

```go
func handler(big *BigStruct) func() int {
    return func() int { return big.small }   // retains ALL of big
}
// better: copy what you need
func handler(big *BigStruct) func() int {
    small := big.small
    return func() int { return small }
}
```

### 16.2 Slices keep the whole backing array

```go
func first(xs []byte) func() byte {
    return func() byte { return xs[0] }      // pins the entire backing array
}
```

### 16.3 Long-lived registries

```go
var handlers []func()
func Register(f func()) { handlers = append(handlers, f) }   // closures live forever
```

Provide unregister functions; clear slots (`handlers[i] = nil`) when removing.

### 16.4 Goroutines that never exit

```go
go func() { for v := range ch { use(v) } }()   // leaks if ch is never closed
```

The goroutine's stack references its closure and everything captured.

### 16.5 Timers / tickers / context callbacks

`time.AfterFunc(d, f)`, `context.AfterFunc`: closure retained until fired or
stopped. Call `Stop()`.

### 16.6 GC view

```
  GC roots (stacks, globals)
        │
        ▼
  funcval ──► captured values / pointers ──► whatever those point to
  (heap object with pointer bitmap; traced like any struct)
```

Tracing GC handles cycles (the `fib` self-reference, closures stored in the
objects they capture). Contrast with reference counting in C (§21.1), where
cycles leak.

---

## 17. Performance: inlining, allocation, indirect calls

Costs, from cheapest to most expensive:

1. **Non-capturing literal**: static funcval. Free to create.
2. **Capturing, non-escaping**: funcval on stack. Cheap; often **inlined**.
3. **Capturing, escaping**: heap allocation of funcval (+ separate cells for
   by-reference variables). GC pressure.
4. **Call through func value**: indirect call; usually not inlinable; extra
   branch-predictor load; arguments/results go through ABI registers normally.

### 17.1 Inlining closures

The compiler can inline a closure call when it can prove which function is
called: calling a literal directly, or via a local variable that is assigned
exactly once. Go's inliner has become progressively better here (for example,
closures passed to small inlinable functions can be inlined into them).

```go
add := func(a, b int) int { return a + b }
x := add(1, 2)                // inlinable: 'add' never reassigned

var op func(int, int) int
if cond { op = add } else { op = sub }
x = op(1, 2)                  // indirect call; cannot inline
```

### 17.2 Measuring

```go
// FILE: closure_bench_test.go
package main

import "testing"

//go:noinline  // without this, counter() is inlined into the benchmark, the closure
//              // no longer escapes, and the allocation disappears (see note below)
func counter() func() int {
	n := 0
	return func() int { n++; return n }
}

type C struct{ n int }

func (c *C) Next() int { c.n++; return c.n }

var sink int

func BenchmarkClosure(b *testing.B) {
	next := counter()
	for i := 0; i < b.N; i++ {
		sink = next()
	}
}

func BenchmarkStructMethod(b *testing.B) {
	c := &C{}
	for i := 0; i < b.N; i++ {
		sink = c.Next()
	}
}

func BenchmarkCreateClosure(b *testing.B) {
	b.ReportAllocs()
	for i := 0; i < b.N; i++ {
		f := counter()
		sink = f()
	}
}
```

Run with `go test -bench . -benchmem` (the package needs a `main` or a
non-test file; any trivial one works). Measured on go1.24, amd64 (your numbers
will differ):

```
BenchmarkClosure-2        1.276 ns/op    0 B/op   0 allocs/op   <- indirect call through func value
BenchmarkStructMethod-2   0.532 ns/op    0 B/op   0 allocs/op   <- inlined direct call
BenchmarkCreateClosure-2  28.72 ns/op   24 B/op   2 allocs/op   <- funcval (16 B) + heap cell for n (8 B)
```

Three lessons visible in these numbers:

1. **Calling** a closure is cheap (~1 ns), but it is an indirect call, so
   the method version that the compiler inlines is about 2x faster here.
2. **Creating** an escaping closure costs two allocations: the `funcval`
   (code pointer + `&n` = 16 bytes) and the captured variable `n` (8 bytes).
   This matches the picture in §5.4.1 exactly.
3. **Inlining can erase the allocation entirely.** Before I added
   `//go:noinline` to `counter`, the compiler inlined it into the benchmark,
   proved the closure never escaped, and reported `0 allocs/op` (~0.55 ns).
   Escape analysis depends on inlining, so always check the real call site,
   and treat micro-benchmarks with suspicion.

### 17.3 Guidelines

- Don't avoid closures out of fear: for I/O, business logic, HTTP handlers the
  cost is noise.
- In hot loops, hoist closure creation out of the loop.
- Avoid creating a closure per element when a plain loop is clearer.
- Prefer passing data as arguments to avoid capture when a function is called
  millions of times and escaping.
- Use `-gcflags=-m` plus benchmarks to confirm.

---

## 18. Closures vs objects vs interfaces

> "Objects are a poor man's closures; closures are a poor man's objects."

The same counter in three styles:

```go
// FILE: three.go
package main

import "fmt"

// 1. Closure
func newClosure() func() int {
	n := 0
	return func() int { n++; return n }
}

// 2. Struct + method
type Counter struct{ n int }

func (c *Counter) Next() int { c.n++; return c.n }

// 3. Interface + implementation
type Nexter interface{ Next() int }

// func adapter: a func type that implements the interface
type NexterFunc func() int

func (f NexterFunc) Next() int { return f() }

func main() {
	a := newClosure()
	b := &Counter{}
	var c Nexter = NexterFunc(newClosure()) // closure behind an interface
	var d Nexter = b                        // struct behind an interface
	fmt.Println(a(), b.Next(), c.Next(), d.Next())
}
```

`http.HandlerFunc` is exactly the `NexterFunc` trick.

| Aspect | Closure | Struct + method |
|---|---|---|
| State visibility | Hidden | Explicit fields |
| Multiple operations | Awkward (return many funcs) | Natural (many methods) |
| Debuggability / `%+v` printing | Opaque | Easy |
| Equality / serialization | Impossible | Possible |
| One tiny behavior | Perfect | Boilerplate |

**Rule of thumb**: one behavior + small private state → closure. Several
behaviors, inspectable state, or serialization → type with methods.

---

## 19. Equality, nil, reflection, stack traces

- **Comparison**: function values are comparable **only to `nil`**. `f == g` is
  a compile error. They can't be map keys.
  (Reason: two closures with the same code but different environments, or
  different code with the same behavior, have no sensible equality.)
- **`nil` func**: calling panics. Always check optional callbacks:
  `if cb != nil { cb() }`.
- **Printing**: `fmt.Printf("%p", f)` shows the funcval pointer; `%v` prints an
  address. `reflect.ValueOf(f).Pointer()` returns the code address
  (for closures, the shared code pointer, so two closures from the same literal
  report the same value).
- **Stack traces / pprof names**: closures are named after the enclosing
  function: `main.counter.func1`, nested literals `main.counter.func1.1`;
  deferred literals may appear as `main.f.deferwrap1`; goroutine wrappers
  as `main.main.gowrap1` in recent versions. Naming details vary by Go version.
- **Recursion depth, `runtime.Caller`** work normally; closures are real
  functions.

---

## 20. Pitfalls checklist

| # | Pitfall | Fix |
|---|---|---|
| 1 | Loop variable shared (go.mod < 1.22) | `i := i`, or raise `go` directive |
| 2 | Outer variable shared by goroutines | pass as argument / mutex / channel |
| 3 | `defer` in a loop | wrap in an inner func |
| 4 | Expecting snapshot but got live variable | copy to a new variable first |
| 5 | Closure holds huge object alive | copy only needed data |
| 6 | Recursion: `f := func(){ f() }` fails to compile | `var f func(); f = ...` |
| 7 | Calling nil func | nil check |
| 8 | Forgetting deferred closure reads *later* value | know arg-eval vs body-eval timing |
| 9 | Method value copies value receiver | use pointer receiver / `&t` |
| 10 | Memoize deadlock with recursion | per-key sync / release lock |
| 11 | Closure registry never cleaned | provide unsubscribe |
| 12 | Hot-path allocation from escaping closures | `-gcflags=-m`, `-benchmem`, restructure |
| 13 | `recover()` not called directly in deferred func | call it in the deferred closure itself |
| 14 | Shadowing `err` inside the closure so outer `err` isn't set | use `=` not `:=` |

Example of #14:

```go
var err error
func() {
    _, err := doThing()   // := declares a NEW err; outer err stays nil
    _ = err
}()
```

---

## 21. Implementations: C, Go (manual), Rust

The same two programs in each language:

1. **Accumulator**: a closure with private mutable state (`acc(x)` adds `x`
   to a running total and returns it).
2. **Shared cell**: two closures (`get`, `set`) sharing one variable, like
   §4.1.

### 21.1 C: closures built by hand

C has no closures. A C "closure" is exactly the model of §1 made explicit:
**function pointer + `void *env`**. Every callback API that wants state uses
this pattern (`qsort_r`, `pthread_create(fn, arg)`, `signal` handlers with
`sigaction`, libuv, GLib...). The extra work in C is that **you** manage the
lifetime of the environment (Go's GC and Rust's ownership do this for you).

```
  C closure:
  +---------------------+
  | int (*fn)(void*,int)|──► code (a plain C function that casts env back)
  | void  *env          |──► malloc'd struct holding captured variables
  | void (*drop)(void*) |──► destructor for resources inside env (optional)
  +---------------------+
```

Shared variable (capture-by-reference) = heap cell + reference count:

```
 get = { fn=get_fn, env ─► GetEnv{ box ─┐ } }
                                        ├─► Box{ value=42, refs=2 }
 set = { fn=set_fn, env ─► SetEnv{ box ─┘ } }
```

```c
// FILE: closure.c
// Build: cc -std=c11 -Wall -Wextra -o closure closure.c
#include <stdio.h>
#include <stdlib.h>

/* ---- The generic closure type: code + environment ---- */
typedef struct Closure {
    int  (*fn)(void *env, int arg);   /* code; receives its environment */
    void  *env;                       /* captured variables */
    void (*drop)(void *env);          /* optional: release resources inside env */
} Closure;

static int closure_call(const Closure *c, int arg) { return c->fn(c->env, arg); }

static void closure_free(Closure *c) {
    if (c->drop) c->drop(c->env);
    free(c->env);
    c->fn = NULL; c->env = NULL; c->drop = NULL;
}

/* ---- Example 1: accumulator (private mutable state, "captured by value
        then mutated" -> lives in the env struct) ---- */
typedef struct { int total; } AccEnv;

static int acc_fn(void *env, int x) {
    AccEnv *e = (AccEnv *)env;
    e->total += x;
    return e->total;
}

static Closure make_acc(int start) {
    AccEnv *e = malloc(sizeof *e);
    if (!e) abort();
    e->total = start;
    return (Closure){ .fn = acc_fn, .env = e, .drop = NULL };
}

/* ---- Example 2: shared variable (capture BY REFERENCE) ----
   Two closures must see the same int. We put it in a reference-counted box. */
typedef struct { int value; int refs; } Box;

static Box *box_new(int v)       { Box *b = malloc(sizeof *b); if (!b) abort(); b->value = v; b->refs = 1; return b; }
static Box *box_retain(Box *b)   { b->refs++; return b; }
static void box_release(Box *b)  { if (--b->refs == 0) free(b); }

typedef struct { Box *box; } CellEnv;

static int get_fn(void *env, int ignored) { (void)ignored; return ((CellEnv *)env)->box->value; }
static int set_fn(void *env, int v)       { ((CellEnv *)env)->box->value = v; return v; }
static void cell_drop(void *env)          { box_release(((CellEnv *)env)->box); }

static Closure make_cell_closure(int (*fn)(void *, int), Box *b) {
    CellEnv *e = malloc(sizeof *e);
    if (!e) abort();
    e->box = box_retain(b);
    return (Closure){ .fn = fn, .env = e, .drop = cell_drop };
}

static void new_cell(Closure *get, Closure *set) {
    Box *b = box_new(0);
    *get = make_cell_closure(get_fn, b);
    *set = make_cell_closure(set_fn, b);
    box_release(b);   /* closures now own the box; refs == 2 */
}

/* ---- A callback API using the same pattern: apply closure to each element ---- */
static void for_each(const int *xs, int n, const Closure *c) {
    for (int i = 0; i < n; i++) closure_call(c, xs[i]);
}

int main(void) {
    Closure a = make_acc(0), b = make_acc(100);   /* independent environments */
    /* NOTE: C leaves argument evaluation order unspecified, so call in separate statements */
    int r1 = closure_call(&a, 1), r2 = closure_call(&a, 2), r3 = closure_call(&a, 3);
    printf("%d %d %d\n", r1, r2, r3);                 /* 1 3 6 */
    printf("%d\n", closure_call(&b, 5));              /* 105 */

    int xs[] = {10, 20, 30};
    for_each(xs, 3, &a);                          /* a keeps accumulating */
    printf("%d\n", closure_call(&a, 0));          /* 66 */

    Closure get, set;
    new_cell(&get, &set);
    closure_call(&set, 42);
    printf("%d\n", closure_call(&get, 0));        /* 42 : shared variable */

    closure_free(&a); closure_free(&b);
    closure_free(&get); closure_free(&set);       /* box freed when last ref drops */
    return 0;
}
```

What C extensions do:

- **GCC nested functions** (`-fnested-functions` / GNU C): a function defined
  inside another can reference the outer's locals. GCC implements it with a
  **trampoline** (small code stub written onto the stack, needing an executable
  stack) so a plain function pointer can find the environment. The closure is
  only valid while the outer frame is alive: *downward funargs only*.
- **Clang Blocks** (`^(int x){ ... }`, `-fblocks`): heap-copyable closures with
  `Block_copy`; `__block` variables are captured by reference. Used in Apple
  platforms.
- **C++ lambdas** (`[&]`, `[=]`): compiler-generated function objects; the
  direct analog of Rust closures (see below).
- Standard C (through C23) has none.

Why Go and Rust exist in this story: Go's runtime plus GC removes the
lifetime burden by moving captured variables to the heap automatically. Rust
makes the lifetime burden a compile-time check instead.

### 21.2 Go: the compiler's closure conversion written by hand

This is what §5.3 describes, written out manually, with the same two
examples as the C version. It shows that a Go closure *is* "funcval + env".

```go
// FILE: manual_closure.go
package main

import "fmt"

// Explicit closure: code + environment (what the compiler builds for you).
type Closure struct {
	fn  func(env any, arg int) int
	env any
}

func (c Closure) Call(arg int) int { return c.fn(c.env, arg) }

// --- accumulator ---
type accEnv struct{ total int }

func accFn(env any, x int) int {
	e := env.(*accEnv)
	e.total += x
	return e.total
}

func MakeAcc(start int) Closure {
	return Closure{fn: accFn, env: &accEnv{total: start}} // env escapes to heap
}

// --- shared cell: both closures hold a pointer to the same *int ---
func NewCell() (get, set Closure) {
	cell := new(int)
	get = Closure{fn: func(env any, _ int) int { return *env.(*int) }, env: cell}
	set = Closure{fn: func(env any, v int) int { *env.(*int) = v; return v }, env: cell}
	return
}

// --- the same accumulator using a REAL Go closure, for comparison ---
func MakeAccNative(start int) func(int) int {
	total := start
	return func(x int) int { total += x; return total }
}

func main() {
	a, b := MakeAcc(0), MakeAcc(100)
	fmt.Println(a.Call(1), a.Call(2), a.Call(3)) // 1 3 6
	fmt.Println(b.Call(5))                       // 105

	get, set := NewCell()
	set.Call(42)
	fmt.Println(get.Call(0)) // 42

	n := MakeAccNative(0)
	fmt.Println(n(1), n(2), n(3)) // 1 3 6   — identical behavior, compiler did the plumbing
}
```

Mapping between the hand-written version and the compiler's:

```
 hand-written                          compiler-generated
 ───────────────────────────────       ────────────────────────────────
 Closure{fn, env}                  ≈   funcval{fn, captured...}
 accEnv{total}                     ≈   the captured-variable block (heap cell)
 accFn(env, x)                     ≈   main.MakeAccNative.func1 (ctx in DX)
 c.fn(c.env, x)                    ≈   MOVQ f,DX; MOVQ (DX),AX; CALL AX
```

### 21.3 Rust: closures as anonymous structs + traits

In Rust every closure expression creates a **unique anonymous struct type**
holding the captures, and the compiler implements one or more of the traits
`Fn`, `FnMut`, `FnOnce` for it. Calls are usually **statically dispatched and
inlined** (zero-cost); dynamic dispatch (`Box<dyn Fn>`) is opt-in.

```
 let k = 5;
 let add_k = |x: i32| x + k;        // captures &k

 compiler-generated (conceptually):
   struct Closure1<'a> { k: &'a i32 }
   impl Fn(i32) -> i32 for Closure1<'_> { fn call(&self, x: i32) -> i32 { x + *self.k } }

 let add_k = move |x: i32| x + k;   // captures k BY VALUE (copy for i32)
   struct Closure2 { k: i32 }
```

#### Capture modes (inferred from the body, then `move` forces by-value)

| Body uses captured var by… | Captured as | Trait implemented |
|---|---|---|
| shared read (`&x`) | `&T` | `Fn` (+ `FnMut`, `FnOnce`) |
| mutation (`x += 1`) | `&mut T` | `FnMut` (+ `FnOnce`) |
| moving out (`drop(x)`, returning `x`) | `T` (by value) | `FnOnce` only |
| `move` keyword | `T` by value (copy or move) regardless of body | depends on body use |

Trait hierarchy (a closure that can be called more freely can be used where a
more restrictive one is needed):

```
    Fn      ⊂   FnMut    ⊂    FnOnce
 (&self)       (&mut self)    (self)
 callable many   callable many   callable once
 times, shared   times, mutates  (consumes captures)
```

Rust 2021+ captures **disjoint fields** (`|| println!("{}", s.a)` captures only
`s.a`, not all of `s`).

```rust
// FILE: closure.rs
// Build: rustc -O closure.rs   (edition 2021 or later: rustc --edition 2021)
use std::cell::Cell;
use std::mem::size_of_val;
use std::rc::Rc;

/// Private mutable state: `move` transfers `total` into the closure's struct.
fn make_acc(start: i32) -> impl FnMut(i32) -> i32 {
    let mut total = start;
    move |x| {
        total += x;
        total
    }
}

/// Shared variable between two closures: Rc<Cell<_>> = shared ownership.
fn new_cell() -> (impl Fn() -> i32, impl Fn(i32)) {
    let cell = Rc::new(Cell::new(0));
    let c2 = Rc::clone(&cell);
    (move || cell.get(), move |v| c2.set(v))
}

/// Dynamic dispatch: heterogeneous closures in one Vec.
fn make_ops() -> Vec<Box<dyn Fn(i32) -> i32>> {
    let k = 10;
    vec![
        Box::new(|x| x + 1),
        Box::new(move |x| x * k),
        Box::new(|x| x - 1),
    ]
}

/// FnOnce: consumes a captured String.
fn consume_once<F: FnOnce() -> String>(f: F) -> String {
    f()
}

fn main() {
    let mut a = make_acc(0);
    let mut b = make_acc(100);
    println!("{} {} {}", a(1), a(2), a(3)); // 1 3 6
    println!("{}", b(5)); // 105

    let (get, set) = new_cell();
    set(42);
    println!("{}", get()); // 42

    for op in make_ops() {
        print!("{} ", op(3)); // 4 30 2
    }
    println!();

    let s = String::from("owned");
    let once = move || s; // returns s => moves out => FnOnce only
    println!("{}", consume_once(once));
    // println!("{}", once()); // error: closure was moved/consumed

    // --- Layout: closures are structs; size = sum of captures ---
    let no_capture = |x: i32| x + 1;
    let k = 7i32;
    let cap_i32 = move |x: i32| x + k;
    let (p, q) = (1u64, 2u64);
    let cap_two = move |x: u64| x + p + q;
    println!(
        "sizes: no_capture={} cap_i32={} cap_two={} box_dyn={}",
        size_of_val(&no_capture),                          // 0 (zero-sized!)
        size_of_val(&cap_i32),                             // 4
        size_of_val(&cap_two),                             // 16
        size_of_val(&make_ops()[0])                        // 16 on 64-bit (data ptr + vtable ptr)
    );

    // A NON-capturing closure coerces to a plain fn pointer:
    let fp: fn(i32) -> i32 = |x| x * 2;
    println!("{}", fp(21)); // 42

    // Mutable borrow capture (not move): the closure borrows `n`
    let mut n = 0;
    let mut inc = || n += 1; // captures &mut n
    inc();
    inc();
    println!("{}", n); // 2   (allowed once `inc` is no longer used)
}
```

Threads: `thread::spawn` requires `F: FnOnce + Send + 'static`, so the closure
must **own** its captures (`move`) and they must be `Send`:

```rust
// FILE: threads.rs
use std::sync::{Arc, Mutex};
use std::thread;

fn main() {
    let counter = Arc::new(Mutex::new(0));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let c = Arc::clone(&counter);        // each closure owns its own Arc
            thread::spawn(move || {
                for _ in 0..1000 {
                    *c.lock().unwrap() += 1;
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    println!("{}", *counter.lock().unwrap()); // 4000
}
```

The data race of §10.1 **does not compile** in Rust: the borrow checker
rejects a `&mut` capture shared across threads. Go detects it at runtime
with `-race`; Rust forbids it at compile time.

Returning closures: three options:

```rust
fn a() -> impl Fn(i32) -> i32          { |x| x + 1 }              // one concrete type, static dispatch
fn b() -> Box<dyn Fn(i32) -> i32>      { Box::new(|x| x + 1) }    // dynamic dispatch, heap, can return different closures
fn c() -> fn(i32) -> i32               { |x| x + 1 }              // only non-capturing closures
```

---

## 22. Side-by-side architecture: Go vs Rust vs C

```
 ┌───────────────────────────┬──────────────────────────────┬──────────────────────────────┐
 │           Go              │            Rust              │             C                │
 ├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
 │ func value = 1 pointer    │ closure = anonymous struct   │ struct { fn, env }           │
 │       │                   │ (size = sum of captures)     │       │       │              │
 │       ▼                   │                              │       ▼       ▼              │
 │ funcval{fn, captures...}  │ Struct{ cap1, cap2, ... }    │   code     malloc'd env      │
 │       │                   │   + impl Fn/FnMut/FnOnce     │                              │
 │       ▼                   │                              │                              │
 │ call: DX=funcval,         │ call: static: direct call    │ call: c.fn(c.env, args)      │
 │  CALL *(DX)               │   (inlined, 0-cost)          │  (indirect)                  │
 │  (always indirect)        │ dyn: fat ptr(data,vtable)    │                              │
├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
│ Capture: variable, shared │ borrow &/&mut or move        │ manual: you copy/point       │
│ (by-ref default; compiler │ (checked at compile time)    │                              │
│ may copy if unobservable) │                              │                              │
├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
│ Lifetime: GC keeps vars   │ ownership + borrow checker;  │ manual malloc/free,          │
│ alive; escape analysis    │ 'static / lifetimes for      │ refcount for sharing         │
│ puts them on heap         │ borrowed captures            │                              │
├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
│ Alloc: only if escapes    │ none unless Box<dyn>         │ every env: malloc            │
├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
│ Data race: allowed,       │ prevented by Send/Sync +     │ unchecked, UB                │
│ found by -race            │ borrow rules                 │                              │
├───────────────────────────┼──────────────────────────────┼──────────────────────────────┤
│ Type: func(int) int       │ unique type per closure;     │ one fn-pointer type + void*  │
│ (one type for all)        │ generic F: Fn(int)->int      │ (type-unsafe)                │
└───────────────────────────┴──────────────────────────────┴──────────────────────────────┘
```

The same `counter` through all three lenses:

```
 Go    : stack: [f]──►heap: [fn|&n]──►heap: [n]
 Rust  : stack: [ n:i32 ]            (closure struct *is* the state; moved/inline)
 C     : stack: [fn|env]──►heap: [total]
```

Go's design trades some allocation for simplicity; Rust trades annotation
effort for zero-cost; C hands you the raw parts.

---

## 23. Exercises with answers

**Q1.** What does this print (go.mod `go 1.22`)? And with `go 1.21`?

```go
var fs []func() int
for i := 0; i < 3; i++ { fs = append(fs, func() int { return i * i }) }
for _, f := range fs { fmt.Print(f(), " ") }
```
**A.** `0 1 4` with 1.22+. With `go 1.21` semantics: `9 9 9`
(one shared `i`, final value 3 → 3*3).

**Q2.** What does this print?

```go
x := 10
defer fmt.Println(x)
defer func() { fmt.Println(x) }()
x = 20
```
**A.** `20` then `10`. The closure reads `x` when it runs (20); the direct call
evaluated `x` at `defer` time (10); LIFO so the closure runs first.

**Q3.** Is `f` captured by value or by reference?

```go
f := func() {}
g := func() { f() }
```
**A.** `f` is never reassigned after its declaration → compiler may capture it by value. Semantically indistinguishable.

**Q4.** Why does this fail to compile and how do you fix it?

```go
fact := func(n int) int { if n <= 1 { return 1 }; return n * fact(n-1) }
```
**A.** `fact` is not in scope inside its own initializer. Use
`var fact func(int) int; fact = func...`.

**Q5.** How many heap allocations does `counter()` need (worst case)?
**A.** Two when `counter()` is not inlined: the funcval (16 bytes) and the
heap cell for `n` (8 bytes), as measured with `-benchmem` in §17.2. If the
call gets inlined into a caller where the closure does not escape, it can be
zero.

**Q6.** Rust: why does this not compile?

```rust
let s = String::from("hi");
let f = move || s;
f(); f();
```
**A.** The closure moves `s` out when called → it is only `FnOnce`; the second
call uses a moved closure.

**Q7.** C: what breaks if `make_acc` returned a closure whose `env` pointed to a
local variable of `make_acc`?
**A.** Dangling pointer after return — the exact problem Go's escape analysis
solves by moving the variable to the heap.

**Q8.** Implement `once(f)` returning a closure that calls `f` at most once.
```go
func once(f func()) func() {
    done := false
    return func() { if !done { done = true; f() } }   // not goroutine-safe!
}
```
Goroutine-safe version: use `sync.Once` or `sync.OnceFunc(f)` (Go 1.21+).

---

## 24. Cheat sheet

**Mental model**
```
closure = code pointer + environment pointer(s)
Go: funcval { fn; captured... }, context pointer in DX, captured vars shared
```

**Rules**
1. Closures capture **variables**, not values.
2. Each evaluation of a literal makes a new closure; each call of the outer
   function makes new variables.
3. Escaping closure ⇒ captured variables live on the heap.
4. Non-capturing literals are free (static funcval).
5. Loop vars are per-iteration from Go 1.22 (module `go` directive ≥ 1.22).
6. `defer` args evaluate now; deferred closure bodies read later.
7. Method value `x.M` binds the receiver at evaluation (copy for value receivers).
8. Func values compare only to `nil`.
9. Closures + goroutines ⇒ think about races: mutex / atomic / channel.
10. Closures keep captured objects alive: watch retention and registries.

**Diagnostic commands**
```
go build -gcflags='-m -m'            # escape + inline decisions
go run -race .                       # data races
go test -bench . -benchmem           # allocations / speed
go vet ./...                         # loopclosure, copylocks, ...
go tool objdump -s 'main\.counter' bin   # real assembly
```

**Choosing a representation**
```
one small behavior + private state          → closure
many behaviors / inspectable state          → struct + methods
need to hand it to an interface-taking API  → func type with a method (HandlerFunc style)
hot path, millions of calls                 → struct method or generic function, measure first
```

**Language comparison in one line each**
- **Go**: automatic, GC-backed, shared-by-reference closures; simple, some heap use.
- **Rust**: closures are compiler-generated structs; ownership decides how
  they capture; zero-cost when static.
- **C**: no closures; you build `{fn, env}` yourself and own the lifetime.

*End of guide.*
