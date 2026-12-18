# The Object Graph: A Complete Guide

> Goal: build a durable mental model so that whenever you look at code, a data model, a memory dump, or a system design, you can *see* the graph underneath and reason about it correctly.

---

## Table of Contents

1. [The Core Idea](#1-the-core-idea)
2. [Vocabulary from Graph Theory](#2-vocabulary-from-graph-theory)
3. [Anatomy of an Object Graph](#3-anatomy-of-an-object-graph)
4. [Memory Model: Where the Graph Lives](#4-memory-model-where-the-graph-lives)
5. [Identity, Equality, Aliasing, and Sharing](#5-identity-equality-aliasing-and-sharing)
6. [Types of Graph Shapes](#6-types-of-graph-shapes)
7. [Class Graph vs Object Graph](#7-class-graph-vs-object-graph)
8. [Reachability and Garbage Collection](#8-reachability-and-garbage-collection)
9. [Traversing an Object Graph](#9-traversing-an-object-graph)
10. [Copying: Shallow, Deep, and Structural Sharing](#10-copying-shallow-deep-and-structural-sharing)
11. [Serialization of Object Graphs](#11-serialization-of-object-graphs)
12. [Equality, Hashing, and toString on Graphs](#12-equality-hashing-and-tostring-on-graphs)
13. [Ownership, Lifetime, and Composition](#13-ownership-lifetime-and-composition)
14. [Object Graphs in ORMs and Persistence](#14-object-graphs-in-orms-and-persistence)
15. [Object Graphs and Dependency Injection](#15-object-graphs-and-dependency-injection)
16. [Object Graphs in UI, Documents, and Reactive Systems](#16-object-graphs-in-ui-documents-and-reactive-systems)
17. [Immutability and Updating Graphs](#17-immutability-and-updating-graphs)
18. [Concurrency and Shared Graphs](#18-concurrency-and-shared-graphs)
19. [Design Principles for Healthy Graphs](#19-design-principles-for-healthy-graphs)
20. [Design Patterns as Graph Patterns](#20-design-patterns-as-graph-patterns)
21. [Language-Specific Graph Models](#21-language-specific-graph-models)
22. [Analyzing and Debugging Graphs](#22-analyzing-and-debugging-graphs)
23. [Performance and Data-Oriented Alternatives](#23-performance-and-data-oriented-alternatives)
24. [Testing Object Graphs](#24-testing-object-graphs)
25. [Security Considerations](#25-security-considerations)
26. [Common Pitfalls Checklist](#26-common-pitfalls-checklist)
27. [Mental Model Cheat Sheet](#27-mental-model-cheat-sheet)
28. [Exercises to Cement Understanding](#28-exercises-to-cement-understanding)
29. [Glossary](#29-glossary)

---

## 1. The Core Idea

### 1.1 Definition

An **object graph** is the network of objects in a running program (or in a data model) formed by the **references** that objects hold to one another.

- **Nodes (vertices)** = objects (instances), including arrays, collections, closures, strings (in many languages), and boxed values.
- **Edges** = references (pointers) from one object to another, stored in fields, array slots, collection entries, captured variables, and so on.

When you write:

```python
class Address:
    def __init__(self, city):
        self.city = city

class Person:
    def __init__(self, name, address):
        self.name = name
        self.address = address
        self.friends = []

home = Address("Bengaluru")
alice = Person("Alice", home)
bob = Person("Bob", home)       # shares the same Address object
alice.friends.append(bob)
bob.friends.append(alice)       # creates a cycle
```

You have not just created five or six isolated things. You have created a **graph**:

```
alice ──name──────► "Alice"
  │ ├──address────► home ◄──────address── bob
  │ └──friends───► [list_A] ──[0]──► bob
  │                                    │
  │                  [list_B] ◄─friends┘
  │                     └──[0]──► alice   (cycle)
  │
bob ──name────────► "Bob"
```

(This is an ASCII sketch only; the point is the shape: **shared node** (`home`) and **cycle** (`alice ⇄ bob`).)

### 1.2 Why this concept matters

Almost every hard problem in object-oriented and reference-based programming is secretly a *graph problem*:

| Problem you encounter | Graph question underneath |
|---|---|
| Memory leak | Which path from a GC root still reaches this object? |
| Infinite recursion in `toString`/`equals`/JSON | Does the graph have a cycle I'm traversing naively? |
| Surprising mutation ("I changed A and B changed") | Do A and B share a node (aliasing)? |
| Deep copy bugs | Did I preserve sharing and cycles, or duplicate/loop? |
| ORM N+1 queries, lazy-loading errors | How much of the graph is loaded, and when is each edge followed? |
| DI "circular dependency" error | The dependency graph must be acyclic to construct |
| Thread-safety bugs | Which threads can reach which nodes? |
| Serialization failures | How do I flatten a graph into a tree/bytes and rebuild it? |
| Architecture rot | Are there cycles or too many edges between modules? |

If you can *see* the graph, you can ask the right questions.

### 1.3 Object graph vs "object"

An **object** is one node. The **graph** is the web. Programming "in objects" means you are always implicitly building and manipulating graphs. Understanding the graph means understanding **who knows about whom**, **who owns whom**, **who can change whom**, and **what stays alive because of whom**.

### 1.4 The three questions to always ask

1. **Shape**: Is it a tree, a DAG, or does it contain cycles? Where is sharing?
2. **Boundaries**: Where does one logical unit (aggregate, module, thread, transaction, request) end and another begin?
3. **Lifetime & ownership**: Who creates, owns, mutates, and releases each node?

---

## 2. Vocabulary from Graph Theory

You need a small amount of graph theory; it maps directly onto object graphs.

| Term | Meaning | In object-graph terms |
|---|---|---|
| **Vertex / Node** | A point | An object |
| **Edge / Arc** | Connection between two nodes | A reference |
| **Directed edge** | Has a direction A → B | Reference is one-way: A holds B; B may not know A |
| **Undirected edge** | No direction | Modeled as two directed references (bidirectional association) |
| **Path** | Sequence of edges | A chain like `order.customer.address.city` |
| **Length of path** | Number of edges | "Depth" of navigation |
| **Cycle** | Path that returns to start | `a → b → a`, or self-reference `a → a` |
| **Acyclic** | No cycles | Safe to traverse naively |
| **DAG** | Directed acyclic graph | Sharing allowed, cycles not |
| **Tree** | Connected, acyclic, each node has one parent | Strict ownership hierarchy |
| **Root** | Starting node | Entry object, or a GC root |
| **Reachable** | Exists a path from root to node | Alive from the GC's point of view |
| **In-degree** | Number of incoming edges | How many objects reference this one (fan-in) |
| **Out-degree** | Number of outgoing edges | How many references this object holds (fan-out) |
| **Connected component** | Maximal set mutually linked ignoring direction | An isolated cluster of objects |
| **Strongly connected component (SCC)** | Every node reaches every other following direction | A cycle cluster; must live/die together |
| **Topological order** | Ordering where edges point forward | Valid construction/initialization order (needs a DAG) |
| **Dominator** | Node D dominates N if every path from root to N passes through D | If D is freed, N is freed too; basis of "retained size" |
| **Subgraph** | Subset of nodes/edges | An aggregate, a unit of serialization |
| **Transitive closure** | All nodes reachable from a node | "Everything this object drags along" |

### 2.1 Fan-in and fan-out intuition

- **High fan-out** object (references many others): tends to be a coordinator/"god object"; hard to change; hard to test.
- **High fan-in** object (referenced by many): a shared dependency; changing it affects many; often should be stable, small, and ideally immutable.
- Healthy design: high fan-in objects are *stable and abstract*; high fan-out objects are *volatile and concrete* (Stable Dependencies Principle).

### 2.2 Why "directed" matters

In code, references are **directed**. `order.customer` does not give `customer` any knowledge of `order`. If you need both directions you must store two references and keep them **consistent** (a classic source of bugs, see §14).

---

## 3. Anatomy of an Object Graph

### 3.1 What counts as a node?

- Instances of classes (`Person`, `Order`).
- Collections: lists, sets, maps. Each is itself an object that holds references to elements. (A `List<Person>` is a node whose out-edges go to persons.)
- Arrays (also nodes with indexed out-edges).
- Strings, boxed numbers, dates (in many languages they are objects; usually immutable leaf nodes).
- Functions/closures (hold references to captured variables; edges are hidden but real).
- Class/type objects, prototypes (in dynamic languages).
- Threads, sockets, handles (nodes with external resources attached).

### 3.2 What counts as an edge?

- A **field/property** holding a reference.
- An **element** inside a collection or array.
- A **map key** or **map value**.
- A **captured variable** in a lambda/closure.
- An **inherited/prototype link** (`__proto__`, `__class__`).
- A **listener/subscription** (the publisher holds a reference to the subscriber; this is the classic hidden edge that causes leaks).
- A **stack variable** or **register** (this is a *root* edge, from outside the heap into the heap).
- A **static/global variable** (also a root edge).
- A **thread-local** (root edge from a thread).
- A **native/JNI handle** (root edge from native code).

### 3.3 Edge semantics (labels on edges)

Not all edges mean the same thing. Giving edges *meaning* is the key to good design:

| Relationship | Meaning | Lifetime | Example |
|---|---|---|---|
| **Association** | "knows about" | Independent | `Order → Customer` |
| **Aggregation** | "has-a", shared, weak whole/part | Parts outlive whole | `Team → Player` |
| **Composition** | "owns", strong whole/part | Parts die with whole | `Order → OrderLine` |
| **Dependency (uses)** | Temporary use | Per call | `Service.process(Request)` |
| **Inheritance (is-a)** | Type relationship | Type-level, not instance-level | `Dog → Animal` |
| **Observation/subscription** | "notify me" | Must be explicitly released | `Button → Listener` |
| **Back-reference/parent pointer** | Navigation upward | Must be weak/non-owning | `Child → Parent` |
| **Cache/identity-map entry** | Memoization | Should often be weak | `Map<Id, Entity>` |

> **Big insight:** Languages usually give you *one* kind of edge (a reference). The *semantics* (owning vs non-owning, strong vs weak, navigational vs dependency) live in your head, in conventions, and in design. Making them explicit (naming, types, weak references, documentation, ownership types) prevents bugs.

### 3.4 Directionality and navigability

A relationship in a domain model is **navigable** in one or both directions:

- **Unidirectional**: `Order → Customer`. Simple. Preferred by default.
- **Bidirectional**: `Order ⇄ Customer` (customer has `orders`). Two edges that must stay in sync. Costs: invariants, cycles in traversal/serialization, ownership ambiguity.

Rule of thumb: **make associations unidirectional unless you have a real navigation need**, and then choose one side as the *owner/authoritative* side.

### 3.5 Cardinality

Edges have multiplicity: one-to-one (`Person → Passport`), one-to-many (`Order → Lines`), many-to-one (`Line → Product`), many-to-many (`Student ⇄ Course`). In memory, "many" is represented by a collection node, so a 1:N is really `owner → collection → elements`. Many-to-many often becomes an explicit **association node** (`Enrollment` with `student`, `course`, `grade`) when the relationship itself has attributes.

---

## 4. Memory Model: Where the Graph Lives

### 4.1 Stack vs heap

- **Stack**: per-thread, holds local variables and call frames. Variables here are often *references* (pointers) into the heap, or small values stored inline.
- **Heap**: shared pool where objects live. This is where the graph exists.

```
 STACK (thread 1)            HEAP
 ┌──────────────┐         ┌────────────┐
 │ alice  ──────┼────────►│ Person     │
 │ bob    ──────┼───┐     └────────────┘
 └──────────────┘   │     ┌────────────┐
                    └────►│ Person     │
                          └────────────┘
```

Local variables on the stack are **roots**: they are the "entry points" into the graph.

### 4.2 References vs values

Two semantics for variables:

- **Value semantics**: the variable *is* the data (copying copies the data). C structs, Rust by-value, Go structs, C# structs, Swift structs.
- **Reference semantics**: the variable holds an *address/handle* to an object (copying copies the handle, not the data). Java/C#/Python/JS objects.

Object graphs exist because of reference semantics (and explicit pointers). Value types embedded inside objects are *part of the node*, not separate nodes.

### 4.3 Pass-by-value of references

In Java, Python, JS: arguments are passed *by value*, but the value is a **reference**. So the callee gets its own variable pointing to the **same object**. Mutating the object is visible to the caller; reassigning the parameter variable is not.

```python
def f(p):
    p.name = "X"      # visible to caller (same node mutated)
    p = Person("Y")   # NOT visible (local variable rebinding)
```

### 4.4 Null / None / optional edges

A missing edge. Every optional edge is a branch in your graph. Null pointer errors are "I followed an edge that wasn't there." Prefer making absence explicit (Optional/Option/Maybe, Null Object pattern) so the shape of the graph is honest.

### 4.5 Memory layout implications

Objects are scattered across the heap; following a reference = **pointer chasing** = potential cache miss. Graphs of many small objects are slow compared to contiguous arrays (see §23).

---

## 5. Identity, Equality, Aliasing, and Sharing

### 5.1 Identity vs equality

- **Identity**: "Are these the *same node*?" (`==` on references in Java, `is` in Python, `===` on objects in JS, `ReferenceEquals` in C#).
- **Equality**: "Do these nodes *represent the same value*?" (`.equals()`, `==` in Python on objects with `__eq__`).

Two distinct nodes can be equal. Two references to one node are identical and therefore equal.

```python
a = [1, 2]
b = [1, 2]
c = a
a == b   # True  (equal)
a is b   # False (different nodes)
a is c   # True  (same node, aliased)
```

### 5.2 Aliasing

**Aliasing** = more than one path (or reference) leads to the same node. It is the defining feature that separates a graph from a tree.

Consequences:

- **Mutation through one path is visible through all paths.** Powerful (shared state) and dangerous (spooky action at a distance).
- **Defensive copying** is often needed at boundaries.
- **Reasoning is harder**: to know what a method can change, you must know what is aliased.

```python
shared = {"theme": "dark"}
user1 = {"prefs": shared}
user2 = {"prefs": shared}
user1["prefs"]["theme"] = "light"
print(user2["prefs"]["theme"])  # "light"  ← aliasing surprise
```

### 5.3 Sharing as a feature

Sharing is not always bad:

- **Flyweight / interning**: share immutable objects to save memory (string interning, small-integer caches, enum constants).
- **Identity-based relationships**: ten orders referencing *the same* `Customer` node is exactly what you want (one customer, many orders); copying the customer would create inconsistency.
- **Structural sharing** in persistent data structures (§10.4).

The rule: **sharing immutable data is safe and efficient; sharing mutable data is a design decision that must be intentional and contained.**

### 5.4 Interior references and escaping references

- **Leaking internals**: returning a reference to an internal mutable collection lets callers mutate your private state (an "escaping reference"). Fix: return unmodifiable views, copies, or immutable types.
- **Capturing**: storing a caller-supplied mutable object keeps an alias to the caller's node. Fix: defensively copy at the boundary if you need independence.

```java
class Team {
    private final List<Player> players = new ArrayList<>();
    public List<Player> getPlayers() { return players; }              // BAD: leaks internals
    public List<Player> getPlayersSafe() { return List.copyOf(players); } // GOOD: copy/immutable view
}
```

### 5.5 Mutability matrix

|  | **Immutable node** | **Mutable node** |
|---|---|---|
| **Unshared** | trivial | safe (single owner) |
| **Shared** | safe, efficient | **danger zone**: needs discipline, synchronization, clear ownership |

Your job is to push the graph toward the safe cells.

---

## 6. Types of Graph Shapes

### 6.1 Tree (strict hierarchy)

Every node has exactly one parent. Examples: file system (ignoring links), DOM, AST, JSON documents, org chart.

- Easy to traverse, copy, serialize, reason about.
- Ownership is unambiguous.
- If you add `parent` back-pointers, you technically introduce cycles, but they are *navigational* and non-owning (the "real" structure is still a tree).

### 6.2 DAG (shared, acyclic)

Nodes may have multiple parents but no cycles. Examples: build dependency graphs, spreadsheet formulas, DI container dependency graphs, shared immutable substructures (git objects), package dependencies.

- Safe for recursion (terminates) but may **visit shared nodes multiple times** without a visited-set.
- Supports topological ordering (construct dependencies before dependents).

### 6.3 General graph with cycles

Examples: social network (friends), bidirectional ORM relations, observer registries with back-references, doubly linked lists, parent/child with back-pointers, state machines with loops.

- Traversal needs a **visited set**.
- Equality/hash/toString/serialization/deep-copy need cycle handling.
- Lifetime management is harder (reference counting fails on cycles without weak refs).

### 6.4 Dense vs sparse

Number of edges relative to nodes. Real object graphs are usually **sparse** (small fan-out) except for hubs (registries, event buses, singletons, caches).

### 6.5 Hubs and "god nodes"

A node with extreme fan-in or fan-out is a *hub*. Hubs are architectural hotspots: global state, service locators, mega-managers. They often indicate coupling problems.

### 6.6 Layered graph

Edges flow only downward through layers (UI → service → repository → DB). Violations (a lower layer referencing a higher one) are layering bugs and create cycles at the module level.

---

## 7. Class Graph vs Object Graph

Two different graphs that are frequently confused:

| | **Class (type) graph** | **Object (instance) graph** |
|---|---|---|
| Nodes | Classes/interfaces | Instances |
| Edges | Inheritance, implements, field *types*, method signatures | Actual references at runtime |
| When it exists | Compile time / design time | Runtime |
| Diagram | UML class diagram | Object/instance diagram, heap dump |
| Cardinality | "A Person has many Friends" | "alice has exactly these 3 friends" |
| Polymorphism | Declared type | Actual runtime type |

A class diagram is a **schema** (a constraint on what graphs are *allowed*); an object graph is a **specific instance** of that schema. One class graph → infinitely many possible object graphs.

### 7.1 Meta-level graph

In reflective languages (Python, Ruby, JS, Java reflection, Smalltalk), classes are themselves objects. So the object graph includes **class objects, method dictionaries, prototypes**. Each instance has an edge to its class; each class has edges to its superclass and methods. This is why "everything is an object" means the object graph reaches into the language runtime itself.

### 7.2 Module/package dependency graph

A coarser class graph: nodes are modules/packages/services, edges are "imports/depends-on". Same theory applies: avoid cycles, manage fan-in/out, keep direction toward stability.

---

## 8. Reachability and Garbage Collection

### 8.1 Reachability: the central rule

In garbage-collected languages (Java, C#, Python, JS, Go, etc.):

> An object stays alive **if and only if** it is reachable from a **GC root** by following strong references. Unreachable objects are eligible for collection.

This is *purely a graph property*. Nobody "frees" objects explicitly; you just **cut the paths**.

### 8.2 GC roots (typical)

- Local variables and parameters on active thread stacks.
- Static / global variables.
- CPU registers / JIT-compiled frames.
- Active threads themselves.
- JNI/native references, handles.
- Class loaders and loaded classes (in JVM) and their statics.
- Internal runtime structures (interned strings, finalizer queue, etc.).

### 8.3 Collection algorithms (conceptual)

**Mark-and-sweep**
1. *Mark*: traverse the graph from roots; mark every reachable node.
2. *Sweep*: reclaim all unmarked nodes.
Handles cycles naturally (an isolated cycle is unreachable).

**Mark-compact / copying**
Move survivors together to reduce fragmentation (copying collectors traverse the graph and copy reachable nodes into a fresh space, so cost ∝ live graph size, not garbage size).

**Generational**
Based on the *generational hypothesis*: most objects die young. Young objects are collected frequently and cheaply; survivors are promoted. Requires a **write barrier / remembered set** to track edges from old → young generation (otherwise a young object only referenced by an old one would be wrongly collected). This is an example of GC implementation depending on *edge direction across graph regions*.

**Reference counting** (CPython, Swift ARC, Objective-C, `shared_ptr`)
Each node tracks in-degree (strong). When it hits zero, free immediately.
- Pro: deterministic, immediate release.
- **Con: cycles never reach zero.** CPython adds a cycle detector; Swift/C++ need `weak`/`unowned`/`weak_ptr`.

**Tracing + concurrent/incremental (G1, ZGC, Shenandoah, Go's GC)**
Mark concurrently with the program running; need barriers because the graph is mutating while being traversed (tri-color invariant: white=unvisited, gray=found-but-children-unscanned, black=fully scanned; no black node may point to a white node without barrier intervention).

### 8.4 Reference strengths

| Kind | Behavior | Use |
|---|---|---|
| **Strong** | Keeps target alive | Default |
| **Weak** | Does *not* keep target alive; cleared when target otherwise unreachable | Caches, observer lists, back-pointers, canonicalizing maps |
| **Soft** (Java) | Kept until memory pressure | Memory-sensitive caches |
| **Phantom** (Java) | Notification after finalization | Resource cleanup |
| **Unowned** (Swift/Rust-ish) | Non-owning, assumed to outlive | Back-pointers when lifetime guaranteed |

Examples: Java `WeakReference`, `WeakHashMap`; Python `weakref`, `WeakValueDictionary`; JS `WeakRef`, `WeakMap`, `WeakSet`, `FinalizationRegistry`; Rust `Weak<T>`; C++ `std::weak_ptr`; Swift `weak`/`unowned`.

### 8.5 How memory leaks happen in GC languages

A "leak" in a GC language = **an object you consider dead is still reachable**. Typical retention paths:

1. **Static collections** that only grow (`static List<Foo> cache`).
2. **Listeners/callbacks never unregistered** (publisher → subscriber edge).
3. **Closures capturing large objects** unintentionally (hidden edge to the whole enclosing scope).
4. **ThreadLocals** on long-lived (pooled) threads.
5. **Caches without eviction** or with strong keys.
6. **Inner classes / lambdas capturing `this`** (hidden edge to the outer instance).
7. **Class loader leaks** (a long-lived root references a class from a redeployed module).
8. **Map keys retained** (`Map<Session, Data>` where sessions should die).
9. **Timers/scheduled tasks** referencing objects.

**Diagnosing** = finding the **shortest path from a GC root to the leaking object** (the "retention path"/"path to GC roots") in a heap snapshot.

### 8.6 Shallow size, retained size, dominators

- **Shallow size**: memory of the object itself.
- **Retained size**: memory that would be freed if this object were collected = size of everything *dominated* by it.
- **Dominator tree**: derived from the object graph; if `D` dominates `N`, every path from roots to `N` passes through `D`. Heap analyzers show the dominator tree because big retained sizes point to the *real* culprits (the one cache object retaining 800 MB).

### 8.7 Finalizers and resource cleanup

Don't rely on GC for non-memory resources (files, sockets). GC timing is non-deterministic. Use deterministic disposal (`try-with-resources`, `using`, `with`, `defer`, RAII). Finalizers can even *resurrect* objects (create new paths to a dying object), complicating the graph; avoid them.

### 8.8 Manual memory (C/C++/Rust)

- **C**: you manage edges and lifetimes yourself; dangling pointers (edge to freed node), double free, leaks (unreachable but not freed, since no GC).
- **C++**: RAII, `unique_ptr` (exclusive ownership tree), `shared_ptr` (shared ownership, ref counted), `weak_ptr` (break cycles).
- **Rust**: ownership & borrowing statically ensure each node has one owner (a tree of ownership) with controlled aliasing (`&T` many readers xor `&mut T` one writer). Cyclic/shared graphs use `Rc<RefCell<T>>`/`Arc<Mutex<T>>` + `Weak`, or **arena/index-based** graphs.

---

## 9. Traversing an Object Graph

### 9.1 Why traversal is a recurring need

Serialization, deep copy, equality, validation, visiting for transformation, search, GC marking, dependency resolution, printing, diffing. All are **graph walks**.

### 9.2 The essential traversal algorithms

**Depth-first search (DFS)**: go deep along one branch before backtracking; uses a stack or recursion. Memory ∝ depth. Risk: recursion depth/stack overflow on deep graphs (long linked lists).

**Breadth-first search (BFS)**: visit by distance layers; uses a queue. Finds *shortest* paths in edge count. Useful for "nearest" or level-limited loading (e.g., load association depth ≤ 2).

### 9.3 The visited set (critical!)

For graphs with cycles or sharing, track visited nodes **by identity** (not equality!):

```python
def walk(root):
    visited = set()          # holds id(obj)
    stack = [root]
    while stack:
        node = stack.pop()
        if id(node) in visited:
            continue
        visited.add(id(node))
        yield node
        for child in children_of(node):
            stack.append(child)
```

> Use **identity-based** sets (`id()` in Python, `IdentityHashMap` in Java, `Set` of references in JS which is identity-based for objects). An equality-based set would conflate distinct-but-equal nodes and may even recurse through `hashCode` into the cycle.

### 9.4 Reflection-based generic walker (Python)

```python
from collections.abc import Mapping, Sequence, Set

def children_of(obj):
    if isinstance(obj, Mapping):
        for k, v in obj.items():
            yield k
            yield v
    elif isinstance(obj, (Sequence, Set)) and not isinstance(obj, (str, bytes)):
        yield from obj
    elif hasattr(obj, "__dict__"):
        yield from vars(obj).values()
    # else: leaf (int, str, None, ...)
```

### 9.5 Cycle detection

Three-color DFS on a directed graph:

- **White**: unvisited. **Gray**: on the current DFS stack. **Black**: fully processed.
- Encountering a **gray** node from a node = **back edge = cycle**.

```python
def has_cycle(root):
    WHITE, GRAY, BLACK = 0, 1, 2
    color = {}
    def dfs(n):
        color[id(n)] = GRAY
        for c in children_of(n):
            s = color.get(id(c), WHITE)
            if s == GRAY: return True
            if s == WHITE and dfs(c): return True
        color[id(n)] = BLACK
        return False
    return dfs(root)
```

Why distinguish gray from black? A black node reached again is merely **shared** (a DAG diamond), not a cycle.

### 9.6 Finding all strongly connected components

Tarjan's or Kosaraju's algorithm. SCCs of size > 1 are your cycle clusters; contracting each SCC to a single node yields a DAG (the "condensation"). Useful in dependency analysis to find and break cycles.

### 9.7 Topological sort

For DAGs only; produces an order in which dependencies come before dependents. Used by DI containers, build systems, initialization ordering.

### 9.8 Visitor pattern for typed traversal

When nodes have known types, use the **Visitor** pattern (double dispatch) to separate traversal from operations (see §20).

### 9.9 Depth limits and lazy traversal

Real graphs can be enormous (the whole database via lazy associations). Use:
- Depth limits, node budgets.
- Boundaries (stop at aggregate roots / service boundaries).
- Lazy iterators/streams.

---

## 10. Copying: Shallow, Deep, and Structural Sharing

### 10.1 Shallow copy

Copy the node and its *immediate* fields; child references are **shared** (aliased).

```python
import copy
original = {"list": [1, 2, 3]}
shallow = copy.copy(original)
shallow["list"].append(4)
original["list"]  # [1, 2, 3, 4]  ← changed!
```

### 10.2 Deep copy

Copy the node and recursively everything reachable, producing an independent graph. Challenges:

1. **Cycles**: naive recursion never ends.
2. **Shared substructure**: if `a.x` and `a.y` point to the same node, a correct deep copy should produce **one** new node referenced by both `a'.x` and `a'.y` (preserve the *shape*), not two separate copies.
3. **Uncopyable things**: sockets, threads, file handles, locks, native resources.
4. **Types with special semantics**: singletons, enums, interned values, caches, parent references that should not be followed beyond the intended boundary.
5. **Cost**: copying everything reachable can be enormous.

The solution is a **memo table (identity map)** from original node → copied node:

```python
def deep_copy(node, memo=None):
    if memo is None: memo = {}
    if id(node) in memo:               # already copied (handles cycles + sharing)
        return memo[id(node)]
    if is_leaf(node):                   # immutables: share safely
        return node
    clone = allocate_like(node)
    memo[id(node)] = clone              # register BEFORE recursing (breaks cycles)
    for field, value in fields_of(node):
        set_field(clone, field, deep_copy(value, memo))
    return clone
```

The **registration before recursion** line is the crux. Python's `copy.deepcopy` uses exactly this memo approach.

### 10.3 Copy boundaries

You rarely want to copy "everything reachable" because reachability may traverse into shared infrastructure (a `Customer` pointing to a global `Config`, a DB session, a logger). Define **what is part of the value** and **what is a reference to external identity**. Aggregate boundaries (DDD) answer this: copy within the aggregate; keep references (ids) across aggregates.

### 10.4 Structural sharing / persistent data structures

Instead of copying everything to make a "new version," **copy only the path from the root to the changed node**, and share the rest. Because shared nodes are immutable, this is safe. Used in: Clojure, Scala immutable collections, Immutable.js, Immer, Git (commit/tree/blob objects), React/Redux-style state updates, functional languages.

```
Version 1:        root
                 /    \
               A        B
              / \        \
             a1  a2       b1

Update a2 -> a2':  copy only root, A  (path copying)

Version 2:        root'
                 /    \
               A'       B   (shared with v1)
              / \        \
             a1  a2'      b1 (shared)
```

Cost: O(path length) per update instead of O(graph size). Bonus: old versions remain valid snapshots (undo, time travel, safe concurrent reading).

### 10.5 Copy-on-write (COW)

Share until someone writes; then copy. Used by OS fork(), some string/collection implementations, filesystems (btrfs/ZFS), Java `CopyOnWriteArrayList`.

### 10.6 Cloning mechanisms by language

- Java: `Cloneable`/`clone()` is shallow by default and widely considered flawed; prefer copy constructors/factories, serialization-based copy, or libraries.
- Python: `copy.copy`, `copy.deepcopy`, `__copy__`, `__deepcopy__`.
- JS: spread/`Object.assign` (shallow), `structuredClone` (deep, handles cycles, shared refs, many types; not functions/class instances' prototypes), `JSON.parse(JSON.stringify(x))` (deep-ish but loses cycles → throws, drops functions/undefined, converts Dates/Maps).
- C#: `MemberwiseClone` shallow; deep requires custom code.
- Rust: `Clone` derive (deep for owned data; `Rc::clone` only bumps the count = *shallow share*).

---

## 11. Serialization of Object Graphs

### 11.1 The fundamental mismatch

Memory: a **graph** with identity and addresses. Wire/disk formats (JSON, XML, CSV, protobuf): typically **trees or flat records** with no concept of address identity. Serialization = *flattening a graph into a linear representation*; deserialization = *rebuilding the graph*.

### 11.2 Problems to solve

| Problem | Explanation |
|---|---|
| **Cycles** | `a→b→a` makes naive recursive serialization loop forever (e.g., `TypeError: Converting circular structure to JSON`, `StackOverflowError`, Jackson `JsonMappingException: Infinite recursion`). |
| **Shared references** | A tree-format output *duplicates* shared nodes; after deserialization identity is lost (two separate nodes where there was one). |
| **Polymorphism** | Need to record the concrete type (`@type`) to reconstruct the right class. |
| **Transient/derived state** | Caches, locks, handles, computed fields shouldn't be serialized. |
| **Versioning/evolution** | Class changes vs persisted data (add/remove/rename fields). |
| **Size** | Reachability may drag in the whole world. |
| **Security** | Deserialization can instantiate arbitrary classes (see §25). |
| **Object identity beyond a single payload** | Same entity referenced from two separate messages. |

### 11.3 Strategies

**A. Cut the graph into a tree (choose a spanning structure).**
Serialize the "owned" direction; for back-references or cross-aggregate links, emit only an **id**.

```json
{ "orderId": 7, "customerId": 42, "lines": [ {"productId": 9, "qty": 2} ] }
```
This is the most common and robust approach for APIs: **references by id, not by embedding**.

**B. Annotate to break cycles.**
- Jackson: `@JsonManagedReference` / `@JsonBackReference`, `@JsonIdentityInfo`, `@JsonIgnore`.
- Gson: exclusion strategies.
- Hibernate/DTO mapping: don't serialize entities directly.

**C. Reference IDs inside the payload (graph-preserving).**
Assign each node an id; second and later occurrences emit a reference marker.

```json
{
  "$id": "1", "name": "Alice",
  "friends": [ { "$id": "2", "name": "Bob", "friends": [ { "$ref": "1" } ] } ]
}
```
Used by: Jackson `@JsonIdentityInfo`, Newtonsoft `PreserveReferencesHandling`, Java native serialization (back-reference handles), Python `pickle` (memo), `structuredClone`, YAML anchors/aliases (`&a`, `*a`), XML `id/idref`.

**D. Normalize into a table of nodes + edge references** (like a database or Redux "normalized state"):

```json
{
  "people": { "1": {"name": "Alice", "friends": ["2"]}, "2": {"name": "Bob", "friends": ["1"]} }
}
```
Graph becomes: a dictionary of nodes keyed by id; edges are ids. This is the **most faithful, language-neutral** graph encoding, and it mirrors relational databases.

**E. Two-pass algorithm (conceptual).**
- *Serialize*: assign ids via traversal with visited map; emit each node once with edges as ids.
- *Deserialize*: pass 1 create all node shells; pass 2 fill in references by id lookup (so forward references and cycles work).

```python
def serialize(root):
    ids, out = {}, []
    def visit(n):
        if id(n) in ids: return ids[id(n)]
        ids[id(n)] = len(out); slot = {}; out.append(slot)
        slot.update({k: ref(v) for k, v in fields(n)})
        return ids[id(n)]
    ...
```

### 11.4 Format comparison

| Format | Cycles/sharing | Notes |
|---|---|---|
| JSON | No (without convention) | Universal, tree-shaped; use ids or `$ref` conventions |
| XML | `id/idref` | Verbose, schema-able |
| YAML | Anchors/aliases | Beware unsafe loaders |
| Protobuf/Avro/Thrift | No (tree/messages) | Reference by ids; schema evolution strong |
| Java Serializable | Yes | Fragile, security risks, avoid for untrusted data |
| Python pickle | Yes | **Unsafe for untrusted data** |
| `structuredClone` | Yes | In-memory/transfer only |
| Graph DB exports (RDF, property graph) | Native | Natural fit |

### 11.5 Design guidance

- Treat serialized form as a **separate model (DTO)**, not your internal object graph. Internal graphs optimize for behavior; wire formats for stability and clarity.
- Embed **owned** children; reference **independent** entities by id.
- Version your schema; be additive.
- Make the cut points (aggregate boundaries) explicit.

---

## 12. Equality, Hashing, and toString on Graphs

### 12.1 Structural equality on a graph

`a.equals(b)` recursing through fields is another traversal. With cycles, `Person.equals` calling `friends.equals` calling `Person.equals`... overflows the stack. Options:

- Define equality by **identity key** (e.g., id) only, not whole structure.
- Exclude back-references from `equals`/`hashCode`/`toString`.
- Use graph-isomorphism-aware comparison (rare, expensive; requires paired visited sets).

### 12.2 Hash codes and mutability

If `hashCode` depends on mutable fields and the object sits in a `HashSet`/`HashMap`, mutating the object **corrupts the container** (it's now in the wrong bucket). Hash only on immutable identity fields. In a graph with aliases, the same object may be a key in several maps; a mutation affects all of them.

### 12.3 `toString`/logging

Auto-generated `toString` (Lombok, data classes) that includes both sides of a bidirectional relationship will recurse forever or dump massive subgraphs. Exclude back-references and collections from `toString`; log ids rather than entire subgraphs. (Python's `repr` for built-in lists detects direct self-containment and prints `[...]`, but custom classes need care.)

### 12.4 Value objects vs entities

- **Value objects**: immutable, equal by value, interchangeable, safe to share, leaf-ish nodes (`Money`, `Address`, `DateRange`).
- **Entities**: have identity continuing across state changes (`Customer #42`), equal by id, often mutable, the "hubs" of the graph.

Good graphs: few entities with identity; many small immutable value objects hanging off them.

---

## 13. Ownership, Lifetime, and Composition

### 13.1 Ownership

Ownership answers: **who is responsible for creating, mutating, and destroying this node?** A reference ≠ ownership. Many references can exist; typically **one owner** is authoritative.

- **Exclusive ownership**: one owner; graph of owners is a tree. (Rust `Box`, C++ `unique_ptr`.)
- **Shared ownership**: reference counted (`Rc`, `shared_ptr`) or GC-managed. Lifetime = until last owner lets go.
- **Borrowing / non-owning**: temporary access, weak refs, parent pointers.

### 13.2 Composition vs aggregation in practice

- **Composition (strong)**: `Order` creates and owns its `OrderLine`s. Delete order → delete lines. Lines are not shared with other orders. Lines are reachable *only* via the order.
- **Aggregation (weak)**: `Department` has `Employee`s, but employees may exist independently or move.

Express this in code via constructors (parts created inside), no public setters/leaks, cascade delete rules in ORMs, and documentation.

### 13.3 Aggregate (Domain-Driven Design)

An **aggregate** is a cluster of objects treated as a unit for data changes, with one **aggregate root** as the only entry point from outside.

Rules (graph form):
1. External objects may hold references **only to the root** (by identity), never to internal nodes.
2. Invariants spanning internal nodes are enforced by the root.
3. A transaction modifies **one aggregate**.
4. Aggregates reference each other **by id**, not by direct object reference.

This is **graph partitioning**: you cut the giant global graph into small subgraphs with single entry points, and replace cross-partition edges with id-lookups. This keeps loading, locking, serialization, and reasoning bounded.

```
 ┌─────────── Order aggregate ──────────┐        ┌─ Customer aggregate ─┐
 │  Order (root) ──► OrderLine ──► qty  │ custId │  Customer (root)     │
 │         │                            │ ─────► │     └─► Address      │
 │         └──► ShippingInfo            │ (by id)│                      │
 └──────────────────────────────────────┘        └──────────────────────┘
```

### 13.4 Parent pointers and cycles

A child pointing to its parent creates a cycle (parent → child → parent). Treat the parent link as **non-owning**: weak reference, or no stored link but computed via context, or maintained by the parent's `add()` method so invariants hold.

### 13.5 Initialization order & construction

Cycles complicate construction (who is created first?). Solutions: create nodes then wire edges in a second step, builders/factories, setter/late-binding injection, or break the cycle by introducing an interface/mediator/event (see §15).

### 13.6 Disposal

When an owner is destroyed, it should release/close owned resources in reverse order of acquisition. In GC languages this is explicit disposal for resources; for memory, dropping references suffices.

---

## 14. Object Graphs in ORMs and Persistence

An ORM (Hibernate/JPA, Entity Framework, SQLAlchemy, Django ORM, ActiveRecord, TypeORM) maps a **relational graph** (rows linked by foreign keys) to an **object graph** (instances linked by references). This is the famous **object-relational impedance mismatch**:

| Relational | Object graph |
|---|---|
| Rows identified by primary keys | Objects identified by memory identity |
| Relationships via foreign keys, queried with joins | Relationships via references, navigated with `.` |
| Many-to-many via join table | Collections on each side |
| Set-oriented, declarative | Navigation-oriented, imperative |
| No inheritance | Inheritance & polymorphism |
| Whole graph "always there" | Graph partially loaded in memory |

### 14.1 Identity Map

The ORM session keeps a map `(type, id) → object` so loading the same row twice yields the **same object** (preserving graph identity). Without it you'd get duplicate nodes for one entity.

### 14.2 Unit of Work / change tracking

The session tracks which nodes in the loaded graph were modified (dirty checking) and on flush computes inserts/updates/deletes, ordering them by the **dependency graph of foreign keys** (parents inserted before children): a topological sort.

### 14.3 Lazy loading vs eager loading

Following an edge may trigger a DB query:

- **Lazy**: edge targets are *proxies/placeholders*; loaded when first touched. Saves work but risks **N+1 queries** (load N orders, then 1 query per order to get its customer) and `LazyInitializationException` when navigating after the session closed (detached graph).
- **Eager**: loads targets immediately (joins/subselects). Risk: loading far more of the graph than needed (cartesian explosions, huge payloads).

**N+1 in graph terms**: you traverse N nodes and each fetch of an out-edge costs a round trip. Fix with **fetch joins / batch fetching / projections** = deciding *which subgraph to load up front*.

### 14.4 Cascade

Cascade rules propagate operations along edges (save, delete, merge). They should follow **ownership edges (composition)**, never casual associations. Cascading delete along an association edge to a shared node deletes things other nodes still need.

### 14.5 Bidirectional relationships and the owning side

For a 1:N bidirectional association, the database stores one foreign key. The **owning side** (the one mapped to the FK column) determines what is persisted; the other side is `mappedBy`/inverse. You must keep both in-memory references consistent:

```java
public void addLine(OrderLine line) {
    lines.add(line);
    line.setOrder(this);     // keep both edges in sync
}
```
Forget one side and the in-memory graph disagrees with what gets persisted.

### 14.6 Detached / transient / persistent states

- **Transient**: new node, not tracked.
- **Persistent/managed**: attached to a session, tracked.
- **Detached**: was managed, session closed; may contain unloaded lazy edges.
Merging a detached subgraph back requires care about which parts are re-attached.

### 14.7 Entities vs DTOs

Don't expose the managed entity graph directly through APIs: it leaks lazy edges, cycles, and internal structure. Map to purpose-built DTO trees (a *projection* of the graph).

### 14.8 Graph databases and document stores

- **Document stores (MongoDB)**: embed owned subgraphs (a tree) in a document; reference others by id. An aggregate = a document.
- **Graph databases (Neo4j, property graphs)**: store nodes and edges natively; queries are traversals (Cypher, Gremlin). Good when relationships are first-class and deep.
- **RDF/knowledge graphs**: subject–predicate–object triples; global identifiers (IRIs); semantic reasoning.
- **Object databases**: persist the object graph with identity directly (persistence by reachability: anything reachable from a persistent root is persisted).

---

## 15. Object Graphs and Dependency Injection

### 15.1 What the DI container really builds

Your application at runtime is an object graph of **services** (controllers → services → repositories → clients). Dependency Injection = passing a node's out-edges *in* (constructor parameters) instead of having the node create/locate them. A DI container is an **object-graph builder**: given a description (bindings/annotations), it constructs the graph in **topological order**.

### 15.2 Composition root

The single place (usually app startup) where the entire application graph is composed. Everything else receives dependencies; nothing else calls `new` on services or uses a service locator. This keeps the *wiring* of the graph in one place, making it inspectable and replaceable.

### 15.3 Constructor injection and acyclicity

Constructor injection makes dependency edges explicit and requires an **acyclic** dependency graph: if `A(B)` and `B(A)`, neither can be constructed first. Frameworks report "circular dependency." Ways to resolve:

1. **Redesign** (best): extract the shared responsibility into a third component `C` that both depend on; or invert one dependency via an interface/event.
2. Use an **event/callback/mediator** instead of a direct reference.
3. Setter/field injection or lazy providers (`Provider<B>`, `Lazy<B>`) as a workaround; it hides the cycle rather than removing it.

### 15.4 Lifetimes (scopes)

Each node in the service graph has a lifetime:

| Lifetime | Meaning |
|---|---|
| **Singleton** | One instance for the app |
| **Scoped** | One per request/unit of work |
| **Transient/Prototype** | New instance per injection |

**Captive dependency bug**: a long-lived node (singleton) holds a reference to a short-lived node (scoped, e.g., DB context or user session). The short-lived object is now effectively immortal, shared across requests, possibly stale or not thread-safe. Rule: **edges should point from short-lived to long-lived, not the other way** (a node must not outlive what it depends on).

### 15.5 Service locator = hidden edges

Calling `Container.get(X)` inside a class creates an *invisible* dependency edge. The graph can no longer be seen from constructors; testing and reasoning suffer. Prefer explicit constructor parameters.

### 15.6 Testing benefit

Because dependencies are edges you control, you can substitute fakes/mocks for subgraphs in tests (replace one node, keep the rest).

---

## 16. Object Graphs in UI, Documents, and Reactive Systems

### 16.1 Hierarchical (tree-like) graphs

- **DOM**: tree of nodes, plus cross-edges (event listeners, `parentNode`, ids, form owners). Memory leaks: **detached DOM nodes** still referenced from JS.
- **Scene graph** (games/3D/UI toolkits): nodes with transforms; children inherit parent's transform; traversal order matters for rendering.
- **Component tree** (React/Vue/Flutter/SwiftUI): tree of components whose rendering is a function of state; props flow *down*, events flow *up*.
- **AST** (compilers): a tree with annotated cross-references (symbol tables, type links) turning it into a graph.
- **JSON/XML/YAML documents**: trees (with optional reference mechanisms).

### 16.2 Virtual DOM / diffing

Two trees (old and new) are compared; the minimal set of changes is applied. This is tree diffing with heuristics, a graph-based idea.

### 16.3 Reactive dependency graphs

Spreadsheets, signals (SolidJS, Vue's reactivity, MobX, RxJS streams, Excel):

- **Nodes**: values (sources) and computed values/effects (derived).
- **Edges**: "B depends on A."
- When a source changes, invalidation propagates along edges; recomputation proceeds in **topological order** to avoid **glitches** (seeing inconsistent intermediate state) and to compute each node **once**.
- Cycles are errors (or require iterative solving, as in spreadsheets with iterative calculation enabled).
- **Dynamic dependencies**: the edge set may change on every run (conditional reads).

### 16.4 Event/observer graphs

Publishers hold lists of subscribers. These edges are *runtime-wired* and easy to forget. Lifecycles must include **unsubscribe/dispose**, or use weak subscriptions.

### 16.5 Undo/redo and state history

Persistent (structurally shared) state graphs make snapshots cheap: each version is a root pointer.

### 16.6 State management normalization

For deeply nested, shared data (posts have authors, comments have authors), **normalize**: store entities in flat maps by id, reference by id. Benefits: single source of truth, no duplicate/stale copies, cheap updates, easy cycles (ids instead of pointers).

---

## 17. Immutability and Updating Graphs

### 17.1 Why immutability tames graphs

If nodes never change after construction:
- Aliasing is harmless (nobody can mutate shared nodes).
- Sharing across threads is safe.
- Caching/hash-consing is valid.
- No defensive copies needed.
- Reasoning is local.

### 17.2 The cycle problem for immutables

Strict immutability makes cyclic graphs hard: to build `a → b → a`, one must exist before the other. Solutions: lazy/thunk references, mutable construction phase then "freeze," builder patterns, knot-tying (in lazy languages like Haskell), or avoiding cycles by using ids/indices.

### 17.3 Updating an immutable graph

**Path copying** (see §10.4) along the path to the change:
```js
// state: { users: { 1: {name:"A", prefs:{theme:"dark"}} } }
const next = {
  ...state,
  users: { ...state.users, 1: { ...state.users[1], prefs: { ...state.users[1].prefs, theme: "light" } } }
};
```
Verbose; tools like Immer (draft proxies), lenses/optics (Haskell, Scala Monocle), `updateIn` (Clojure/Immutable.js) automate it.

### 17.4 Defensive immutability levels

- **Shallowly immutable**: fields are final/readonly but may point to mutable objects. Not enough.
- **Deeply immutable**: every node reachable is immutable. This is the property you actually need for safe sharing.
- **Effectively immutable**: never mutated after publication (must be safely published across threads).

### 17.5 Change detection by reference equality

With immutable nodes, "did this subgraph change?" = "is the root reference different?" (O(1) instead of deep compare). This underpins React memoization, Redux selectors, and incremental computation.

---

## 18. Concurrency and Shared Graphs

### 18.1 The core danger

If two threads can reach the same mutable node (aliasing across threads), you have **shared mutable state**: data races, torn reads, lost updates, inconsistent invariants across multiple nodes.

### 18.2 Reachability = potential sharing

A node is *thread-confined* if only one thread can reach it. As soon as a reference to it is stored somewhere reachable by another thread (static, shared queue, captured by a task), it **escapes**. Many concurrency bugs are "I didn't realize that this subgraph escaped."

### 18.3 Strategies

| Strategy | Idea |
|---|---|
| **Confinement** | Keep the subgraph reachable from one thread only (thread-local, actor-owned, event-loop-owned). |
| **Immutability** | Share freely; update by replacing root (copy-on-write, atomic reference swap). |
| **Ownership transfer** | Hand the whole subgraph to another thread and *give up* your references (message passing, Rust `Send`, channels). |
| **Synchronization** | Locks/monitors protect nodes; but invariants spanning multiple nodes need a lock covering the *whole aggregate* (lock granularity ≈ aggregate boundary). |
| **Lock-free / atomic** | CAS on references; good for small structures. |
| **Transactional memory / MVCC** | Optimistic multi-node updates with rollback. |
| **Actor model** | Each actor owns its state graph; communicates by messages (which should be immutable or deeply copied). |

### 18.4 Memory visibility & safe publication

Even with correct locking logic, another thread may see a **partially constructed** object unless it's *safely published* (volatile/final fields in Java, locks, atomics, channels). Immutability helps because final fields have special publication guarantees.

### 18.5 Deadlocks and lock ordering

Locks on multiple nodes form a **lock-acquisition graph**; a cycle in it is a deadlock. Prevent by imposing a global lock order (a topological order).

### 18.6 Concurrent traversal

Traversing a graph while another thread mutates it can see inconsistent state (`ConcurrentModificationException`, GC tri-color problems). Options: snapshot, lock, persistent structure, or concurrent collections with weakly consistent iterators.

---

## 19. Design Principles for Healthy Graphs

### 19.1 Prefer trees (and DAGs) over cyclic graphs

Trees are simplest to own, copy, serialize, traverse, and dispose. Introduce sharing where it models reality (many orders → one customer), cycles only with clear justification.

### 19.2 Acyclic Dependencies Principle (module-level)

No cycles in the dependency graph of packages/modules/services. Cycles make components impossible to build, test, release, or reason about independently. Break cycles via **Dependency Inversion** (depend on abstractions; the lower layer defines an interface that the higher layer implements) or by extracting a shared third component.

### 19.3 Law of Demeter ("don't talk to strangers")

A method should talk only to: itself, its parameters, objects it creates, its direct fields. Avoid long navigation chains `a.getB().getC().getD().doIt()`. A long chain means your code is coupled to the *shape* of a distant part of the graph (train wreck). Remedy: **tell, don't ask**: expose behavior at the nearest node (`a.doIt()`), hiding the path.

### 19.4 Minimize edges (coupling) and maximize cohesion

Every edge is a dependency. Fewer edges and shorter reach = easier change. Group strongly related nodes (high cohesion) in one module/aggregate; keep inter-group edges few and narrow (interfaces).

### 19.5 Encapsulate graph structure

Callers shouldn't need to know how a collection is wired internally. Provide operations (`order.addLine(...)`) that maintain invariants across edges, instead of exposing raw collections and fields.

### 19.6 Make invariants local

An invariant that spans nodes A and B is safe only if one object (a root) controls both. Cross-aggregate invariants → eventual consistency, domain events, sagas.

### 19.7 Prefer ids at boundaries

Between modules/services/aggregates/processes, reference by **identifier** not object pointer. This decouples lifetimes, enables partial loading, avoids distributed object graphs.

### 19.8 Make absence and optionality explicit

Null Object pattern, Optional types, sum types; avoid null edges that silently break traversal.

### 19.9 Keep hubs small and stable

Global registries, event buses, configuration objects: hubs by nature. Keep their interfaces minimal and immutable where possible; avoid putting mutable business state there.

### 19.10 Depth of graph vs breadth

Very deep chains → recursion risk, hard debugging. Very wide fan-out → "manager of everything." Aim for shallow, narrow, layered.

---

## 20. Design Patterns as Graph Patterns

Many classic design patterns are **prescriptions for graph shape**:

| Pattern | Graph interpretation |
|---|---|
| **Composite** | Tree where leaf and branch share an interface; operations recurse over children. |
| **Decorator** | Linear chain of wrappers around a core node; each node delegates inward. |
| **Chain of Responsibility** | Linked list of handlers; request follows edges until handled. |
| **Observer / Pub-Sub** | Hub → many subscribers; edge set is dynamic. Needs unsubscription (or weak edges). |
| **Mediator** | Replaces N² pairwise edges with N edges to a central hub (trade fan-out for a hub). |
| **Visitor** | Separates traversal/operation from the graph's structure via double dispatch. |
| **Iterator** | Encapsulates a traversal of a collection node's out-edges. |
| **Flyweight** | Many nodes share (alias) one immutable node to save memory. |
| **Proxy** | Stand-in node controlling access to a real node (lazy loading: unresolved edge). |
| **Memento / Snapshot** | Captures a subgraph's state; with persistence, a new root pointer. |
| **Prototype** | Copy a node (and appropriate subgraph) to create new ones. |
| **Builder / Factory / Abstract Factory** | Construction of a consistent subgraph in the right order. |
| **Singleton** | Global root-reachable hub (often a smell: hidden global edge). |
| **Dependency Injection** | Edges supplied from outside; composition root builds the graph. |
| **Identity Map** | Ensures one node per entity id. |
| **Unit of Work** | Tracks changes on a loaded subgraph; commits as a batch. |
| **Aggregate / Repository** | Partition the graph; access via root; load/save whole aggregates. |
| **State** | Node delegates behavior to a current state node; edge swapped on transitions. |
| **Strategy** | Node holds a pluggable edge to an algorithm node. |

Understanding these as **graph shapes + rules for edges** makes them easy to recall and to apply or critique.

### 20.1 Visitor example (typed traversal with cycle safety)

```python
class Node:
    def accept(self, v, seen):
        if id(self) in seen: return
        seen.add(id(self))
        v.visit(self)
        for c in self.children():
            c.accept(v, seen)
```

---

## 21. Language-Specific Graph Models

### 21.1 Java / JVM

- Objects on the heap; references; GC with generations (G1, ZGC, Shenandoah, Parallel).
- `==` identity, `equals`/`hashCode` equality; `IdentityHashMap`.
- Reference types: `WeakReference`, `SoftReference`, `PhantomReference`, `ReferenceQueue`.
- Inner/anonymous classes and lambdas capture `this` and locals.
- Heap analysis: `jmap`, `jcmd GC.heap_dump`, VisualVM, Eclipse MAT, JFR, YourKit.
- Serialization: `Serializable` (avoid), Jackson, Gson, protobuf.

### 21.2 C# / .NET

- Reference types (classes) vs value types (structs); boxing creates heap nodes.
- Generational GC; `WeakReference<T>`, `ConditionalWeakTable`.
- Events (delegates) are a classic leak source (publisher holds subscriber).
- `IDisposable`/`using` for deterministic resource release.
- Serialization: System.Text.Json (`ReferenceHandler.Preserve`), Newtonsoft (`PreserveReferencesHandling`).
- Tools: dotMemory, PerfView, `dotnet-gcdump`, Visual Studio diagnostic tools.

### 21.3 Python

- Everything is an object (`id()` is identity, `is`); names are *bindings* (edges) to objects, not boxes holding values.
- CPython: reference counting + cyclic GC (`gc` module, generations). `__del__` and cycles are subtle.
- Mutable default arguments are a single shared node across calls (famous aliasing bug).
- Tools: `gc.get_referrers`, `gc.get_referents`, `sys.getrefcount`, `weakref`, `tracemalloc`, `objgraph`, `pympler`.
- `copy.deepcopy`, `pickle` (unsafe on untrusted data).

```python
def f(x, acc=[]):     # BUG: one shared list node for all calls
    acc.append(x)
    return acc
```

### 21.4 JavaScript / TypeScript

- Objects, arrays, functions are heap nodes; primitives are values.
- **Prototype chain**: each object has an edge to its prototype; property lookup walks that chain (a linked path).
- **Scope chain/closures**: functions hold an edge to their lexical environment; a closure can keep an entire scope alive.
- `Map`/`Set` hold strong refs; `WeakMap`/`WeakSet`/`WeakRef` don't.
- `structuredClone` for deep copy with cycles; `JSON.stringify` fails on cycles.
- Detached DOM nodes and event listeners are classic leak sources.
- Tools: Chrome DevTools heap snapshots (retainers, distance, retained size), allocation timeline, Node `--inspect`, `heapdump`.

### 21.5 Go

- Structs by value; pointers create graph edges; slices/maps/channels hold references internally.
- Concurrent mark-sweep GC; no weak references until recent additions (`weak` package in newer versions); leaks via goroutines blocked forever (goroutine → stack → references).
- Use escape analysis awareness: values that escape go to the heap.

### 21.6 Rust

- Ownership forms a *tree of owners*; borrow checker enforces aliasing XOR mutation.
- Graphs require explicit tools: `Rc<RefCell<T>>`/`Arc<Mutex<T>>` + `Weak<T>`, or **arena allocation** (`typed-arena`, `bumpalo`) or **indices into a `Vec`** (e.g., `petgraph`-style, `NodeId(usize)`).
- This forces you to confront ownership and cycle decisions that GC languages let you ignore.

### 21.7 C / C++

- Raw pointers = edges with no safety; ownership by convention.
- C++ smart pointers encode ownership semantics in types; `weak_ptr` breaks shared_ptr cycles.
- Dangling pointer = edge to destroyed node; use-after-free is a graph-lifetime violation.

### 21.8 Swift / Objective-C

- ARC (automatic reference counting): strong edges increment counts; **retain cycles** occur with closures capturing `self` and parent↔child; fix with `weak`/`unowned` and capture lists `[weak self]`.

---

## 22. Analyzing and Debugging Graphs

### 22.1 Methodology

1. **Define the question**: leak? unexpected mutation? slow load? cycle error?
2. **Obtain the graph**: heap snapshot, debugger inspection, logging with ids, a dump to DOT/JSON.
3. **Find the nodes of interest** (by type/count/retained size).
4. **Trace paths**: from roots to the node (leaks), from node to sharers (aliasing), from the request to DB (N+1).
5. **Break or reshape the edge** that is wrong (unsubscribe, weak ref, copy, id reference, boundary).
6. **Verify** by re-measuring.

### 22.2 Heap snapshot reading guide

Look at:
- **Counts by class** (growing counts across snapshots = leak candidates).
- **Retained size** top list (dominators).
- **Path to GC root / Retainers** for a specific instance.
- **Diff between two snapshots** after repeating an action (should return to baseline).
- Common culprits: caches, listener lists, singletons, `ThreadLocal`, class loaders, detached DOM, timers.

### 22.3 Printing/logging the graph

Export to **Graphviz DOT** (text) for tools to render; generating DOT is a simple traversal:

```python
def to_dot(root):
    lines, seen = ["digraph G {"], set()
    def visit(n):
        if id(n) in seen: return
        seen.add(id(n))
        lines.append(f'  n{id(n)} [label="{type(n).__name__}"];')
        for name, c in edges_of(n):
            lines.append(f'  n{id(n)} -> n{id(c)} [label="{name}"];')
            visit(c)
    visit(root)
    lines.append("}")
    return "\n".join(lines)
```

(You can render DOT using Graphviz locally; this guide itself uses only text.)

### 22.4 Questions that diagnose bugs quickly

- "Is this object *shared*? Who else points to it?" (aliasing)
- "Is there a path from a long-lived root to it?" (leak)
- "Does the structure contain a cycle?" (recursion/serialization)
- "Which edge crosses a boundary (thread, aggregate, session, module)?" (concurrency, persistence, architecture)
- "When is this edge *populated* (constructed, lazy-loaded, injected)?" (null/lazy errors, init order)

### 22.5 Static analysis

Tools build the **class/module dependency graph** from source and flag cycles, high fan-in/out, layering violations (ArchUnit, jdeps, dependency-cruiser, Deptrac, NDepend, madge, import-linter).

---

## 23. Performance and Data-Oriented Alternatives

### 23.1 Costs of object graphs

- **Pointer chasing**: each hop may be a cache miss (~100× slower than a cache hit).
- **Per-object overhead**: headers (typically 12–16 bytes on JVM), alignment, pointers; millions of tiny objects waste memory.
- **GC pressure**: more nodes and more edges = longer marking; deep/wide graphs increase pause/throughput cost.
- **Allocation churn**: short-lived graphs cost allocations (cheap in generational GC but not free).
- **Poor locality**: logically adjacent nodes may be far apart in memory.

### 23.2 Techniques

| Technique | Idea |
|---|---|
| **Flatten into arrays (SoA/AoS)** | Store fields in contiguous arrays; edges become **indices** instead of pointers. |
| **Arena/region allocation** | Allocate a whole graph in one block; free all at once; great for ASTs/compilers/request-scoped graphs. |
| **Index-based graphs (ids)** | `Vec<Node>` with `NodeId` handles; no ownership cycles; serializable; relocatable. |
| **Struct/value types** | Embed instead of referencing; avoids a separate node. |
| **Interning/flyweight** | Share equal immutable nodes. |
| **Object pooling** | Reuse nodes (use carefully; can hurt GC and increase aliasing bugs). |
| **ECS (Entity-Component-System)** | Entities are ids; components in arrays; systems iterate linearly (games). |
| **Lazy loading / pagination** | Don't materialize the whole graph. |
| **Compression of edges** | 32-bit indices instead of 64-bit pointers; compressed oops on JVM. |

### 23.3 Trade-off

Graphs of objects are **expressive and ergonomic**; flat/indexed structures are **fast and compact** but push you to manage identity, lifetime, and integrity yourself. Choose objects for domain logic with modest scale; choose flat representations for hot paths with millions of elements.

---

## 24. Testing Object Graphs

- **Object Mother / Test Data Builder**: helper code that constructs *valid* graphs concisely (`anOrder().withLines(3).forCustomer(c).build()`). Hides wiring and invariants.
- **Test the invariants**: after operations, assert both directions of bidirectional edges agree; no orphan nodes; aggregate rules hold.
- **Equality assertions**: compare by value objects/DTOs or specific fields; avoid asserting equality on deep entity graphs with lazy proxies.
- **Cycle-safe comparison/printing** in test failure output.
- **Property-based testing**: generate random graphs, check properties (copy preserves shape; serialize→deserialize round-trips isomorphic graph; no leaks after dispose).
- **Isolation**: replace subgraphs with fakes via DI; verify interactions at boundaries only.
- **Leak tests**: create/dispose repeatedly; assert weak references get cleared after GC (`WeakReference` + `System.gc()` in tests; best-effort).
- **Snapshot tests** on DTO projections rather than raw graphs.

---

## 25. Security Considerations

### 25.1 Deserialization attacks

Deserializing untrusted data into object graphs can instantiate arbitrary classes and trigger code via constructors, `readObject`, `__reduce__`, magic methods (gadget chains: sequences of existing objects whose methods, chained along edges, achieve code execution). Mitigations:

- Never use native binary object serialization (Java `ObjectInputStream`, Python `pickle`, .NET `BinaryFormatter`, PHP `unserialize`) on untrusted input.
- Use data-only formats with explicit schemas (JSON/protobuf) mapped to known DTO types.
- Allow-list permitted classes; disable polymorphic default typing; use safe YAML loaders.

### 25.2 Resource exhaustion

- **Deeply nested** payloads → stack overflow.
- **Huge** or **self-referential** payloads (e.g., "billion laughs" style entity expansion in XML, or shared-substructure blowups) → memory/CPU blowup. Limit depth, size, and node count.

### 25.3 Information leakage via reachability

Serializing an entity may expose everything reachable (password hashes, internal ids, other users' data). Use explicit DTO projections/allow-lists, not "serialize whatever is reachable."

### 25.4 Capability thinking

In **object-capability** security, a reference *is* authority: if you can reach an object, you can use it. Security = controlling the graph's edges (who gets references to what). Leaking one reference to a powerful object (a file handle, DB connection, admin service) = leaking the power. This is a deep, useful mental model: *design the graph so that least authority is reachable.*

### 25.5 Prototype pollution (JS)

Mutating shared prototype nodes (`Object.prototype`) modifies behavior for all objects whose prototype chain reaches it: a graph-level aliasing attack. Mitigate by freezing prototypes, using `Object.create(null)`, `Map`, and validating keys like `__proto__`.

---

## 26. Common Pitfalls Checklist

**Shape & sharing**
- [ ] Mutating a shared object unintentionally (aliasing).
- [ ] Mutable default arguments / static shared state.
- [ ] Returning internal mutable collections.
- [ ] Storing caller's mutable object without copying.

**Cycles**
- [ ] `toString`/`equals`/`hashCode`/JSON recursion on bidirectional links.
- [ ] Deep copy without a memo map.
- [ ] Reference-counting leaks (Swift/C++/CPython with `__del__`).
- [ ] DI circular dependency masked by lazy/setter injection.

**Lifetime**
- [ ] Listeners/subscriptions not removed.
- [ ] Closures/lambdas capturing larger scope than needed.
- [ ] Caches without eviction; strong keys that should be weak.
- [ ] Singleton holding scoped/short-lived dependencies (captive dependency).
- [ ] ThreadLocal on pooled threads not cleaned.
- [ ] Detached DOM nodes retained by JS.

**Persistence**
- [ ] N+1 queries; lazy-loading outside session.
- [ ] Cascade along non-ownership association.
- [ ] Bidirectional association with one side out of sync.
- [ ] Exposing entity graphs directly in APIs.

**Concurrency**
- [ ] Escaped references to thread-confined data.
- [ ] Shallow immutability mistaken for deep.
- [ ] Locking single nodes while invariants span many.
- [ ] Iterating while another thread mutates.
- [ ] Unsafe publication of partially built objects.

**Design**
- [ ] Long navigation chains (Demeter violations).
- [ ] God objects with huge fan-out; hubs with mutable business state.
- [ ] Cross-aggregate direct references; transactions spanning many aggregates.
- [ ] Mixing identity and value semantics (entity equals by all fields; value object with identity).

**Security**
- [ ] Deserializing untrusted native-format data.
- [ ] Serializing everything reachable.
- [ ] No depth/size limits on parsed documents.

---

## 27. Mental Model Cheat Sheet

**Core statement**
> A running program is a graph of objects. Behavior is *navigating* and *mutating* that graph. Correctness, performance, and safety all depend on its **shape**, **sharing**, **ownership**, **lifetime**, and **boundaries**.

**Seven lenses to apply to any design or bug**

1. **Shape lens**: tree / DAG / cyclic? hubs? depth? fan-in/out?
2. **Identity lens**: same node or equal value? entity or value object?
3. **Aliasing/mutation lens**: who can reach and change this node? is it shared and mutable?
4. **Reachability lens**: from which roots? what keeps it alive? what would I free by cutting an edge?
5. **Boundary lens**: aggregate, transaction, thread, process, module, trust boundary: which edges cross it, and should they be ids/messages instead of pointers?
6. **Time lens**: when is each edge created (construction, injection, lazy load, event), and when destroyed?
7. **Traversal lens**: any operation that walks the graph (copy, equals, serialize, print, validate, GC) must handle **cycles (visited set)**, **sharing (memo)**, **depth**, and **boundaries**.

**Decision heuristics**

| Situation | Prefer |
|---|---|
| Need independence between two holders | Immutable value, or defensive/deep copy at the boundary |
| Many holders, one logical entity | Shared reference to an entity (or id + repository) |
| Parent ↔ child navigation | Owning edge down, weak/non-owning edge up |
| Cross-module/service communication | Ids/messages/DTOs, not object pointers |
| Large, nested, shared state in UI | Normalize by id |
| Hot loop over millions of items | Flat arrays/indices/arena |
| Graph shared across threads | Immutability, confinement, or ownership transfer |
| Circular dependency in DI | Redesign: extract or invert; don't just hide it |
| Cache/registry that shouldn't keep things alive | Weak references / bounded eviction |
| Serialization of cyclic data | Ids/`$ref`, DTO tree, or normalized node table |

**One-line reminders**
- *Reference ≠ ownership.*
- *Equal ≠ identical.*
- *Immutable + shared is free; mutable + shared is a contract.*
- *Alive = reachable from a root.*
- *Every traversal needs a visited set.*
- *Cut the graph at aggregate boundaries and link across them by id.*
- *Edges point from short-lived to long-lived, from concrete to abstract, from volatile to stable.*
- *A reference is authority.*

---

## 28. Exercises to Cement Understanding

1. **Draw it**: For a small domain (Blog with Authors, Posts, Comments, Tags), sketch the object graph for 2 authors, 3 posts, 4 comments, with shared tags. Mark: shared nodes, cycles (if you add `comment.post` and `post.comments`), owner edges, and the aggregate roots.
2. **Aliasing hunt**: Write code where two objects share a mutable list. Demonstrate the bug, then fix by (a) defensive copy, (b) immutable collection, (c) redesign so one owns it.
3. **Implement a generic deep copy** with a memo that handles cycles and preserves sharing. Test with `a ⇄ b`, and with a diamond (`root → x, root → y, x → shared, y → shared`) verifying that the copy has *one* `shared'`.
4. **Implement cycle detection** with three-color DFS; then Tarjan's SCC. Run on an import graph of a real project.
5. **Serialize a cyclic graph** to JSON three ways: (a) tree + ids for back-references, (b) `$id/$ref`, (c) normalized table. Write the deserializer for each and compare complexity.
6. **Create a leak** (listener not removed, static cache), take two heap snapshots, find the retention path, fix it with an unsubscribe and then with a weak reference. Explain why each works in graph terms.
7. **N+1 demo**: with an ORM, load 100 orders and print customer names; count the queries; fix with a fetch join; describe what subgraph you now load.
8. **DI cycle**: build two services that need each other; refactor by extracting a third service; draw both dependency graphs.
9. **Persistent update**: implement a small persistent tree (path copying), keep v1 and v2, show they share unchanged nodes by identity.
10. **Dominator exercise**: given a small graph on paper (10 nodes), compute dominators and retained sizes by hand; predict what GC frees when you cut a particular edge.
11. **Concurrency escape**: create a class that leaks `this` during construction to another thread; demonstrate a partially-constructed read; fix with safe publication.
12. **Flatten it**: convert a pointer-based tree of 1M nodes to an index-based array representation; benchmark traversal.

---

## 29. Glossary

| Term | Definition |
|---|---|
| **Aggregate** | Cluster of objects treated as one unit for consistency, accessed via a root. |
| **Aggregate root** | The single entity through which an aggregate is accessed. |
| **Aliasing** | Multiple references to the same object. |
| **Arena (region)** | Memory block from which many objects are allocated and freed together. |
| **Back-reference** | Reference pointing "upward" or reverse to a relationship (child→parent). |
| **BFS / DFS** | Breadth-/depth-first graph traversal. |
| **Captive dependency** | Long-lived object holding a short-lived dependency. |
| **Cascade** | Propagating an operation along relationships. |
| **Composition root** | Place where the application's object graph is assembled. |
| **Condensation** | DAG formed by contracting each SCC into a single node. |
| **Copy-on-write** | Share until mutation, then copy. |
| **Cycle** | Path starting and ending at the same node. |
| **DAG** | Directed acyclic graph. |
| **Deep copy** | Copy of an object and everything reachable from it. |
| **Deep immutability** | All reachable nodes are immutable. |
| **Dominator** | Node through which every path from the root to another node passes. |
| **DTO** | Data transfer object; a purpose-built tree for transport. |
| **Entity** | Object defined by identity continuity rather than attribute values. |
| **Escape (reference)** | A reference leaving its intended scope/thread/owner. |
| **Fan-in / Fan-out** | Number of incoming / outgoing edges. |
| **Flyweight** | Sharing immutable objects to save memory. |
| **GC root** | Reference from outside the heap (stack, static, native) from which reachability starts. |
| **Hub** | Node with very high degree. |
| **Identity map** | Registry guaranteeing one in-memory object per persistent id. |
| **Impedance mismatch** | Conceptual gap between relational and object models. |
| **Interning** | Canonicalizing equal immutable values into one shared node. |
| **Lazy loading** | Deferring loading of an edge's target until accessed. |
| **Memo table** | Map from visited original nodes to results, used in copy/serialization. |
| **N+1 problem** | One query to load N items plus N queries to load their relations. |
| **Normalization (state)** | Storing entities by id in flat maps and linking by id. |
| **Object graph** | Network of objects linked by references. |
| **Owning side** | Side of a bidirectional relationship that controls persistence. |
| **Path copying** | Copying only the nodes along the path to a change; sharing the rest. |
| **Persistent data structure** | Structure that preserves previous versions via structural sharing. |
| **Reachability** | Existence of a path from a root to a node. |
| **Retained size** | Memory freed if the object were collected (sum of what it dominates). |
| **Retention path** | Chain of references from a GC root to an object keeping it alive. |
| **SCC** | Strongly connected component. |
| **Shallow copy** | Copy of an object only; children remain shared. |
| **Structural sharing** | Reusing unchanged subgraphs between versions. |
| **Topological sort** | Linear ordering consistent with edge directions (DAG only). |
| **Unit of Work** | Tracks changes to loaded objects and commits them together. |
| **Value object** | Immutable object defined by its attribute values. |
| **Visited set** | Set of already-seen nodes (by identity) used to avoid repeats/cycles. |
| **Weak reference** | Reference that doesn't prevent garbage collection of its target. |
| **Write barrier** | Hook run on reference writes so the GC can keep its view of the graph consistent. |

---

### Closing thought

Whenever you read code, translate it mentally into nodes and edges. Ask *who points to whom, who owns whom, what can change what, what keeps what alive, and where are the boundaries*. If you can answer those five questions about a system, you understand its object graph, and you can predict its bugs, its performance, and its evolution before they happen.
