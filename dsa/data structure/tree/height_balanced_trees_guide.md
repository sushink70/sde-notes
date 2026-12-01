# Height-Balanced Binary Search Trees (AVL) — The Complete Mental-Model Guide

> **Scope.** "Height-balanced" is a precise term: a binary tree where, for **every** node, the heights of its two subtrees differ by **at most 1**. The canonical data structure built on that rule is the **AVL tree** (Adelson-Velsky & Landis, 1962), the first self-balancing BST ever published. This guide teaches the idea from first principles, proves why it works, shows the real memory layout, walks through every rebalancing case, and gives **tested** implementations in **C, Go and Rust**.
>
> Everything in the code sections was compiled and run (randomized tests against reference models, invariant checkers, and a 1,048,576-key sequential-insert stress test). The program output shown in this document is real output, not hand-written.

---

## Table of contents

1. [The problem balancing solves](#1-the-problem-balancing-solves)
2. [Vocabulary and precise definitions](#2-vocabulary-and-precise-definitions)
3. [The mathematics: why height stays O(log n)](#3-the-mathematics-why-height-stays-olog-n)
4. [Architecture: layers, memory layout, call flow](#4-architecture-layers-memory-layout-call-flow)
5. [Rotations: the only primitive you need](#5-rotations-the-only-primitive-you-need)
6. [The four imbalance cases and the decision table](#6-the-four-imbalance-cases-and-the-decision-table)
7. [Insertion in depth (with a full trace)](#7-insertion-in-depth-with-a-full-trace)
8. [Deletion in depth (with a full trace)](#8-deletion-in-depth-with-a-full-trace)
9. [Queries and augmentations (order statistics, ranges, floor/ceil)](#9-queries-and-augmentations)
10. [Complexity: worst, amortized, practical](#10-complexity-worst-amortized-practical)
11. [Design variants of AVL](#11-design-variants-of-avl)
12. [The wider family: AVL vs red-black vs others](#12-the-wider-family-avl-vs-red-black-vs-others)
13. [Checking and building height-balanced trees (the interview classics)](#13-checking-and-building-height-balanced-trees)
14. [Implementations: C, Go, Rust](#14-implementations-c-go-rust)
15. [Testing strategy](#15-testing-strategy)
16. [Pitfalls and bug checklist](#16-pitfalls-and-bug-checklist)
17. [The mental model on one page, and exercises](#17-the-mental-model-on-one-page-and-exercises)

---

## 1. The problem balancing solves

A binary search tree (BST) keeps keys ordered so that for every node:

```
        all keys in left subtree  <  node.key  <  all keys in right subtree
```

Search, insert and delete all walk **one root-to-leaf path**. Their cost is therefore proportional to the **height** of the tree, not to the number of elements `n`.

The catch: the BST rules say nothing about *shape*. Shape depends on insertion order.

```
Insert 1,2,3,4,5 in order into a plain BST:

 1
  \
   2
    \
     3                height = 5 = n
      \               search cost = O(n)  <- it is a linked list
       4
        \
         5

Insert 3,1,5,2,4 (same keys, different order):

        3
      /   \
     1     5          height = 3 = floor(log2 n) + 1
      \   /           search cost = O(log n)
       2 4
```

Real inputs are often *already sorted* (timestamps, auto-increment IDs, sorted files being loaded), which is exactly the worst case. A plain BST gives you no guarantee at all.

**The idea of a self-balancing tree:** after every modification, run a small, local repair so that the shape rule is restored. The repair must be:

1. **Cheap** (preferably O(1) per level it touches), otherwise balancing costs more than it saves.
2. **Order-preserving** (the BST property must survive), which is what rotations guarantee.
3. **Sufficient** (the rule being maintained must imply `height = O(log n)`).

AVL picks the rule: *"at every node, the subtree heights differ by at most 1."* That rule is strict, so the tree is very close to perfectly balanced, which makes **lookups fast** at the price of **somewhat more rebalancing work** on updates.

**Mental model to keep:** a BST is just a sorted sequence of keys. The *shape* of the tree is only an indexing scheme over that sequence. Rotations change the indexing scheme but never the sequence (in-order traversal is invariant). Balancing is "re-indexing the same sorted list so the index tree stays shallow".

---

## 2. Vocabulary and precise definitions

| Term | Definition | Convention used in this guide |
|---|---|---|
| **Node** | `{key, height, left, right}` | |
| **Subtree** | A node together with all descendants | |
| **Depth of a node** | Number of edges from the root to it | root has depth 0 |
| **Height of a node** | Number of nodes on the longest downward path starting at that node | **leaf = 1, empty tree (NULL/nil/None) = 0** |
| **Height of the tree** | Height of the root | empty tree = 0 |
| **Balance factor (BF)** | `height(left) - height(right)` | positive = left-heavy |
| **Height-balanced node** | `|BF| <= 1` | |
| **Height-balanced tree** | *Every* node is height-balanced | this is the AVL invariant |
| **Left-heavy / right-heavy** | BF > 0 / BF < 0 | |

> **Convention warning.** Textbooks differ: some define leaf height as 0 and empty tree as -1. Balance factors are identical either way (the constant cancels), but the stored heights differ by 1. Pick one convention and never mix. This guide: **empty = 0, leaf = 1**, because it makes the NULL check free (`height(NULL) = 0`) and avoids negative numbers.

### The two invariants an AVL tree must always satisfy

```
INV-1 (BST order)   :  for every node n:  max(left subtree) < n.key < min(right subtree)
INV-2 (AVL balance) :  for every node n:  |height(n.left) - height(n.right)| <= 1
```

And one **bookkeeping** invariant for implementations that store heights:

```
INV-3 (cached height): for every node n:  n.height == 1 + max(height(n.left), height(n.right))
```

INV-3 is the one most commonly broken by bugs (forgetting to update a height after a rotation). The checkers in the code sections verify all three.

### Important subtlety: height-balanced is **not** the same as "weight-balanced" or "complete"

```
Height-balanced but NOT complete / NOT size-balanced:

            8
          /   \
         4     12
        / \      \
       2   6      14          Every node has |BF| <= 1  -> valid AVL shape.
      /                       Root's left subtree has 4 nodes (height 3),
     1                        right subtree has 2 nodes (height 2): the sizes
                              differ by a factor of two, yet the heights are within 1.
```

Height-balance only restricts **heights**, not node counts. Two subtrees can have very different numbers of nodes as long as their heights are within 1. This is what makes it cheaper to maintain than strict size balance, and also why AVL trees are *not* always perfectly compact.

---

## 3. The mathematics: why height stays O(log n)

The rule `|BF| <= 1` would be useless unless it forces logarithmic height. Here is the proof, and it is worth understanding because the same "minimum-size tree" argument is used for red-black trees and others.

### 3.1 The sparsest AVL tree of a given height

Let `N(h)` be the **minimum number of nodes** an AVL tree of height `h` can have. To be as sparse as possible, the root should have one subtree of height `h-1` and the other of height `h-2` (the largest allowed difference), each itself as sparse as possible:

```
N(0) = 0                       (empty)
N(1) = 1                       (single node)
N(h) = N(h-1) + N(h-2) + 1     for h >= 2
```

This is the Fibonacci recurrence plus one. Solving it by induction gives

```
N(h) = F(h+2) - 1              where F(1)=F(2)=1, F(3)=2, F(4)=3, F(5)=5, ...
```

Verification: `N(3) = N(2) + N(1) + 1 = 2 + 1 + 1 = 4 = F(5) - 1 = 5 - 1`. ✓

### 3.2 The sparsest trees, drawn ("Fibonacci trees")

```
h=1: N=1        h=2: N=2        h=3: N=4          h=4: N=7
                                                         
  o               o               o                  o
                 /               / \                / \
                o               o   o              o   o
                               /                  / \   \
                              o                  o   o   o
                                                /
                                               o
(Each tree of height h is a root with a height-(h-1) tree on one side
 and a height-(h-2) tree on the other. Remove any leaf at the bottom
 and the tree is no longer height h or no longer balanced.)
```

Minimum node counts:

| h | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|---|----|
| **N(h)** | 1 | 2 | 4 | 7 | 12 | 20 | 33 | 54 | 88 | 143 |

Meanwhile a *perfect* tree of height h has `2^h - 1` nodes (h=10 → 1023). So AVL trees of height 10 hold between **143 and 1023** nodes.

### 3.3 Converting to a height bound

Fibonacci numbers grow like `phi^k / sqrt(5)` where `phi = (1+sqrt(5))/2 ~ 1.618`. So `n >= N(h) = F(h+2) - 1 ~ phi^(h+2)/sqrt(5) - 1`. Taking logarithms:

```
h  <  log_phi( sqrt(5) * (n + 2) ) - 2
   =  1.4405 * log2(n + 2) - 0.3277            (Knuth, TAOCP vol. 3)
```

**Reading the result:**

| | Lower bound on height | Upper bound on height |
|---|---|---|
| Perfect/complete tree | `ceil(log2(n+1))` | same |
| **AVL tree** | `ceil(log2(n+1))` (the best case is a perfect tree) | `~ 1.44 * log2(n+2)` |
| Plain BST | `ceil(log2(n+1))` | `n` |

So an AVL tree is **at most ~44% taller** than the theoretical minimum, in the worst case. In practice, random AVL trees are only a few percent taller than `log2(n)` (an empirical observation; the 1.44 factor is a worst case that needs carefully constructed Fibonacci-shaped trees).

Concrete numbers from the implementation's stress test: 1,048,576 sequentially inserted keys produced a tree of **height 21** (a perfect tree needs 21 levels for 2^20 nodes), while the worst-case bound would allow about 28. A plain BST would have height 1,048,576.

### 3.4 Maximum recursion / stack depth is tiny

Because height ≤ ~1.44·log2(n+2):

```
n = 10^6       -> height <= ~28
n = 10^9       -> height <= ~43
n = 2^64       -> height <= ~92
```

That means **recursive implementations cannot overflow the stack** for any realistic n. This is a real advantage over unbalanced BSTs, where recursion depth can be `n`. It also means fixed-size arrays of ~100 entries are enough for explicit stacks in iterative implementations.

---

## 4. Architecture: layers, memory layout, call flow

### 4.1 Logical architecture (what the pieces are and who calls whom)

```
+------------------------------------------------------------------------+
|                         PUBLIC API (the "Tree")                        |
|   insert(key)   remove(key)   contains(key)   len()   height()         |
|   in_order()    range(lo,hi)  min()  max()    (rank/select if augmented)|
+-----------------------------+------------------------------------------+
                              |  walks one root->leaf path (recursively
                              |  or with an explicit stack)
                              v
+------------------------------------------------------------------------+
|                   MODIFICATION LAYER (BST algorithms)                  |
|   insert_rec(node,key)       delete_rec(node,key)                      |
|   - compare key, descend, attach new leaf / splice out node            |
|   - on the way BACK UP (recursion unwinding) call rebalance(node)      |
+-----------------------------+------------------------------------------+
                              |  called once per node on the path, bottom-up
                              v
+------------------------------------------------------------------------+
|                       BALANCING LAYER (the AVL part)                   |
|   rebalance(n):                                                        |
|       update(n)                  <- recompute cached height            |
|       bf = balance_factor(n)                                           |
|       if |bf| <= 1: return n     <- nothing to do                      |
|       else pick LL / LR / RR / RL, apply 1 or 2 rotations              |
+-----------------------------+------------------------------------------+
                              |
                              v
+------------------------------------------------------------------------+
|                      PRIMITIVES (O(1), order preserving)               |
|   rotate_left(x)    rotate_right(y)    update(n)    height(n)          |
+-----------------------------+------------------------------------------+
                              |
                              v
+------------------------------------------------------------------------+
|                         NODE STORAGE (memory)                          |
|   C:    malloc/free, raw pointers          Go:   GC heap, *node         |
|   Rust: Box<Node> owned uniquely, Option   (arena/slab is an option)   |
+------------------------------------------------------------------------+
```

**Why this layering matters (the key design insight):** `insert` and `delete` are *plain BST code plus one line* — `return rebalance(node)` on the way back up. All the cleverness lives in `rebalance`, and all the pointer surgery lives in two tiny rotation functions. If you understand those three pieces, you understand AVL.

### 4.2 Data-structure view: what a tree looks like in memory

A tree is a set of separately allocated nodes connected by pointers. The tree object itself holds only the root pointer (and optionally a size).

```
 Tree object (stack or heap)              Heap (addresses are illustrative)
+---------------------+
| root  --------------+----------------> 0x1000  +----------------------+
| size  = 6           |                          | key    = 30          |
+---------------------+                          | height = 3           |
                                                 | left   = 0x2000 -----+---+
                                                 | right  = 0x3000 -----+-+ |
                                                 +----------------------+ | |
                                                                          | |
                       +--------------------------------------------------+ |
                       v                                                    |
              0x3000  +----------------------+            0x2000 <---------+
                      | key    = 40          |           +----------------------+
                      | height = 2           |           | key    = 20          |
                      | left   = NULL        |           | height = 2           |
                      | right  = 0x3100 -----+--> ...    | left   = 0x2100 ---> (10)
                      +----------------------+           | right  = 0x2200 ---> (25)
                                                         +----------------------+
```

Nodes are scattered on the heap. Each step down the tree is a **pointer dereference to an unrelated address**, which is the dominant real-world cost (cache misses), not the comparison itself. Keep this in mind in section 12 when comparing trees with B-trees.

### 4.3 Node layout per language (64-bit platforms)

**C** (`int key; int height; Node *left, *right;`)

```
byte offset   0        4        8                16               24
              +--------+--------+----------------+----------------+
              |  key   | height |     left*      |     right*     |
              | (4 B)  | (4 B)  |     (8 B)      |     (8 B)      |
              +--------+--------+----------------+----------------+
              sizeof(Node) = 24 bytes  (glibc malloc rounds the chunk up, typically to 32)
```

**Go** (`key int; height int; left, right *node[int]`)

```
              +--------+--------+----------------+----------------+
              |  key   | height |     left*      |     right*     |
              | (8 B)  | (8 B)  |     (8 B)      |     (8 B)      |
              +--------+--------+----------------+----------------+
              32 bytes, a standard Go allocator size class; the GC also scans these pointers
```

**Rust** (`struct Node<i32> { key: i32, height: i32, left: Option<Box<_>>, right: Option<Box<_>> }`)

```
              +--------+--------+----------------+----------------+
              |  key   | height |  left (niche)  | right (niche)  |
              | (4 B)  | (4 B)  |   Option<Box>  |   Option<Box>  |
              +--------+--------+----------------+----------------+
              24 bytes.  Option<Box<T>> is pointer-sized: the NULL pointer value
              represents None (the "niche optimization"), so there is no tag overhead.
```

**Space optimization: store the balance factor, not the height.** The balance factor only takes values {-1, 0, +1}, which fits in **2 bits** (or 1 `int8_t`). The original AVL paper and many classic implementations store it this way, and some pack it into the low bits of a child pointer. The trade-off:

| Store | Memory | Code complexity | When useful |
|---|---|---|---|
| Full `height` (this guide) | 4 bytes/node (or 1 byte: height ≤ ~92 fits in `uint8_t`) | Simple: recompute from children, no case table | Learning, most production code |
| 2-bit `balance_factor` | 2 bits | Need a case table to update BF after double rotations | Memory-critical (embedded, huge trees) |

Even storing full heights, `uint8_t height` is enough (max ~92 even for 2^64 keys), which makes the node 24 bytes for `int` keys with padding. Don't micro-optimize before profiling.

### 4.4 Call-flow view: what actually happens during one insert

Recursive insert of a key into a tree of height 4. The stack mirrors the search path; balancing happens **while the recursion unwinds**, bottom-up:

```
call stack (grows downward)                       what happens on the way back up
---------------------------------------------     ---------------------------------------------
insert(root = N1, key)    key < N1 -> go left
  insert(N2,  key)         key > N2 -> go right
    insert(N3, key)         key < N3 -> go left
      insert(N4, key)        N4 == NULL -> allocate leaf, return it       (descent ends)
    <- N3.left = leaf;  rebalance(N3): height updated, |bf| ok, return N3
  <- N2.right = N3;     rebalance(N2): bf = +2 !! -> rotate, return NEW subtree root R
<- N1.left  = R;        rebalance(N1): its left subtree height is back to what
                        it was before the insert -> nothing changes
                        (and so on: ancestors are untouched)
```

The line `N1.left = R` is crucial: **a rotation changes which node is the subtree's root**, so the parent must re-attach whatever the recursive call returns. This is the single most common source of bugs when people first write AVL code (forgetting to assign the return value). In Rust the ownership system *forces* you to do it; in C and Go nothing stops you from forgetting.

---

## 5. Rotations: the only primitive you need

A **rotation** is a local restructuring of 2 nodes (and 3 subtrees) that
- runs in **O(1)** (a handful of pointer assignments),
- **preserves the in-order sequence** (so the BST property survives),
- **changes heights** (which is the whole point).

### 5.1 Right rotation (fixes a left-heavy node)

Let `y` be the unbalanced node and `x = y.left`. Letters `A`, `B`, `C` are whole subtrees (possibly empty).

```
          y                              x
         / \                            / \
        x   C        ------->          A   y
       / \         rotate_right(y)        / \
      A   B                              B   C

   in-order BEFORE:  A  x  B  y  C
   in-order AFTER :  A  x  B  y  C        <- identical, BST property preserved
```

Why the order is preserved: everything in `B` is `> x` (it was in x's right subtree) and `< y` (it was in y's left subtree). After the rotation `B` hangs as `y`'s left child: still `> x`, still `< y`, and now sits in the subtree where all keys are `> x`. ✓

**Pointer surgery, step by step** (this is exactly what the code does):

```
step 0 (initial)            y.left = x ;  x.right = B

step 1:  y.left  = x.right      (B is detached from x and given to y)
              y
             / \
   x.right-> B   C          x still points to B too (temporarily)
                            x
                           / \
                          A   B

step 2:  x.right = y            (y becomes x's right child)
              x
             / \
            A   y
               / \
              B   C

step 3:  update(y)   then   update(x)      <- ORDER MATTERS: y is now below x,
                                              so y's height must be right first
step 4:  return x                          <- caller re-attaches x in place of y
```

### 5.2 Left rotation (mirror image, fixes a right-heavy node)

```
        x                                y
       / \                              / \
      A   y         ------->           x   C
         / \       rotate_left(x)     / \
        B   C                        A   B

   in-order BEFORE:  A  x  B  y  C
   in-order AFTER :  A  x  B  y  C
```

### 5.3 Double rotations are compositions of two single rotations

A **left-right (LR)** fix is `rotate_left(y.left)` followed by `rotate_right(y)`. A **right-left (RL)** fix is `rotate_right(z.right)` followed by `rotate_left(z)`. Section 6 shows why single rotations are not always enough.

### 5.4 Height effect of a rotation (the reason it works)

If `y` is left-heavy by 2 and `x` (its left child) is left-heavy or balanced, then after `rotate_right(y)` the former heavy side's excess is moved to the other side. Concretely, let `h(A) = h+1`, `h(B) = h(C) = h`:

```
BEFORE:  h(x) = h+2,  h(y) = h+3,  BF(y) = (h+2) - h = +2     <- violation
AFTER :  h(y) = h+1 (children B,C), h(x) = h+2 (children A,y), BF(x) = (h+1) - (h+1) = 0   OK
```

The subtree that was `h+3` tall is now `h+2` tall. This is why a single repair after an insertion is enough (section 7) and why deletions can need repeated repairs (section 8).

---

## 6. The four imbalance cases and the decision table

When `rebalance(n)` finds `|BF(n)| = 2`, name the case by the **path from n to the deep grandchild**: first letter = which child of `n` is heavy, second letter = which child of *that* child is heavy.

Notation in diagrams: `z` is the unbalanced node, `y` is its taller child, `x` is the relevant child/grandchild; `T1..T4` are subtrees; `(+2)` means BF.

### 6.1 Case LL — left child is left-heavy (or balanced): single right rotation

```
            z (+2)                            y (0)
           / \                              /     \
          y   T4          ------->         x       z
         / \            rotate_right(z)   / \     / \
        x   T3                          T1  T2  T3  T4
       / \
      T1  T2
```

### 6.2 Case RR — right child is right-heavy (or balanced): single left rotation

```
        z (-2)                                y (0)
       / \                                  /     \
      T1  y            ------->            z       x
         / \         rotate_left(z)       / \     / \
        T2  x                            T1  T2  T3  T4
           / \
          T3  T4
```

### 6.3 Case LR — left child is *right*-heavy: double rotation (left on y, then right on z)

A single right rotation would **not** work here. Test it: rotating `z` right makes `y` the root, but the tall middle subtree `x` (y's right child) is handed over to `z`, so `z` becomes the heavy side (BF +1) and `y` ends up with BF = -2: the violation has only moved from `z` to `y`. You must first straighten the "zig-zag" into a straight line.

```
      z (+2)                z (+2)                       x (0)
     / \                   / \                         /     \
    y   T4   rotate_left  x   T4    rotate_right      y       z
   / \       (y)         / \         (z)             / \     / \
  T1  x      ------>    y   T3       ------>        T1  T2  T3  T4
     / \               / \
    T2  T3            T1  T2
   (zig-zag: left then right)   (now a straight left line = case LL)
```

The first rotation converts LR into LL; the second is the LL fix. The middle node `x` (originally the grandchild) ends up as the new subtree root.

### 6.4 Case RL — right child is *left*-heavy: double rotation (right on y, then left on z)

```
    z (-2)                z (-2)                         x (0)
   / \                   / \                           /     \
  T1  y     rotate_right T1  x      rotate_left       z       y
     / \    (y)             / \     (z)              / \     / \
    x   T4  ------>        T2  y    ------>         T1  T2  T3  T4
   / \                        / \
  T2  T3                     T3  T4
```

### 6.5 The decision table (this is the whole algorithm in one table)

| BF(n) | BF(heavy child) | Case | Action |
|---|---|---|---|
| `+2` | `+1` or `0` | **LL** | `rotate_right(n)` |
| `+2` | `-1` | **LR** | `n.left = rotate_left(n.left)`, then `rotate_right(n)` |
| `-2` | `-1` or `0` | **RR** | `rotate_left(n)` |
| `-2` | `+1` | **RL** | `n.right = rotate_right(n.right)`, then `rotate_left(n)` |
| `-1, 0, +1` | any | none | nothing (just refresh the height) |

**About the "or 0" entries.** When the heavy child has BF = 0, a *single* rotation is correct (this situation can only arise after a **deletion**, never after an insertion). Many buggy implementations treat the zero case as a double rotation or fail to handle it. The code below tests only the *strict* opposite sign (`BF(child) < 0` for left-heavy, `BF(child) > 0` for right-heavy) to decide whether a pre-rotation is needed, which handles 0 correctly with the single rotation. Section 8.3 shows the effect on height.

### 6.6 Why the balance factor is never beyond ±2 when rebalance is called

`rebalance` is called on every node on the modification path, bottom-up. Before the operation every node had `|BF| <= 1`. One insertion or deletion changes one subtree's height by at most 1, so a node on the path sees `|BF| <= 2`. Having fixed the lower nodes first (each returns a valid AVL subtree), the node being examined has two valid AVL subtrees whose heights differ by at most 2, which is exactly the precondition the four cases handle. This **bottom-up discipline** is the induction that makes the algorithm correct.

---

## 7. Insertion in depth (with a full trace)

### 7.1 Algorithm

```
insert(node, key):
    if node is empty:           return new leaf(key)          # height 1
    if key < node.key:          node.left  = insert(node.left,  key)
    elif key > node.key:        node.right = insert(node.right, key)
    else:                       return node                   # duplicate: set semantics
    return rebalance(node)                                    # refresh height, fix if |BF| = 2
```

Duplicates: this implementation has **set** semantics (ignore duplicates). For a multiset, either store a count in the node (best) or define "equal goes right" consistently, and remember that rotations then can place equal keys on either side, which breaks naive `==` searches — a count field avoids the whole problem.

### 7.2 Key theorem: at most one rebalancing step per insertion

After inserting a leaf, walk up. Heights increase only along the path. Let `z` be the **first (lowest) node with |BF| = 2**. Its taller child `y` is the one whose subtree grew, and `y` cannot have BF = 0 (a subtree that has just grown taller and sits under a node that becomes violated has a strictly non-zero BF; if it had BF 0 its height would not have increased). So only the cases LL, LR, RR, RL occur — never the "heavy child balanced" case.

After the single or double rotation the subtree rooted at the old `z` has **exactly the height it had before the insertion**. Therefore no ancestor sees any height change and the walk-up can stop (recursive code simply keeps recomputing the same values).

```
Consequence: insert does   O(log n) descent  +  at most ONE rebalance (1 or 2 rotations)
```

### 7.3 A complete trace: insert 10, 20, 30, 40, 50, 25

Heights are shown as `h`. We follow each step.

**Insert 10, then 20** — no imbalance.

```
10 (h2)         BF(10) = 0 - 1 = -1   OK
  \
   20 (h1)
```

**Insert 30** — node 10 now has BF = 0 - 2 = -2 and its right child 20 has BF = -1 → case **RR** → `rotate_left(10)`.

```
 10 (-2)                      20
   \                         /  \
    20 (-1)     ------->    10   30
      \
       30
```

**Insert 40** — goes under 30; no node is violated (BF(20) = -1).

```
      20 (h3, BF -1)
     /  \
   10    30 (h2, BF -1)
           \
            40
```

**Insert 50** — node 30 gets BF = -2, its right child 40 has BF = -1 → case **RR** at 30 → `rotate_left(30)`. Note the violation is found at 30, *not* at the root; the root's BF is still fine afterwards.

```
      20                           20
     /  \                         /  \
   10    30 (-2)      ------->  10    40
           \                          /  \
            40 (-1)                  30   50
              \
               50
```

**Insert 25** — descends 20 → 40 → 30 → left, becomes 30's left child. Now:

```
          20 (BF = 1 - 3 = -2)         <- first violated node on the way up
         /  \
       10    40 (+1)
            /  \
          30    50
         /
       25
```

The heavy child 40 has BF = +1 (the opposite sign of the root's -2) → case **RL**: first `rotate_right(40)`, then `rotate_left(20)`.

```
after rotate_right(40):             after rotate_left(20):

        20                                    30
       /  \                                  /  \
     10    30                              20    40
          /  \                            /  \     \
        25    40                        10   25    50
                \
                 50
```

**Real program output** (the C program prints trees sideways: right subtree on top, root at left margin, indentation = depth; `(hN)` is the stored height; "rotations" is a global counter):

```
--- after insert 10 (rotations so far: 0) ---
10(h1)
--- after insert 20 (rotations so far: 0) ---
      20(h1)
10(h2)
--- after insert 30 (rotations so far: 1) ---
      30(h1)
20(h2)
      10(h1)
--- after insert 40 (rotations so far: 1) ---
            40(h1)
      30(h2)
20(h3)
      10(h1)
--- after insert 50 (rotations so far: 2) ---
            50(h1)
      40(h2)
            30(h1)
20(h3)
      10(h1)
--- after insert 25 (rotations so far: 4) ---
            50(h1)
      40(h2)
30(h3)
            25(h1)
      20(h2)
            10(h1)
```

Reading the last tree sideways: root 30 with left child 20 (children 10, 25) and right child 40 (right child 50). It matches the top-down drawing above. The rotation counter confirms: 0, 0, 1 (RR), 1, 2 (RR), then 4 (a double rotation = 2 more).

### 7.4 What sequential insertion does

Inserting `1, 2, 3, ..., n` in order is the worst case for a plain BST (height n). In an AVL tree it triggers a single left rotation at almost every insertion and ends up nearly perfect. Measured with the C program for `n = 1,048,576`: **height 21 and 1,048,555 rotations** (essentially one cheap rotation per insert, which is the cost of staying balanced for sorted input).

---

## 8. Deletion in depth (with a full trace)

Deletion is the harder operation. It has two sources of complexity: *removing a node with two children*, and the fact that *repairs can cascade up the tree*.

### 8.1 Algorithm

```
delete(node, key):
    if node is empty:       return empty                     # key not present
    if key < node.key:      node.left  = delete(node.left,  key)
    elif key > node.key:    node.right = delete(node.right, key)
    else:                                                    # found the node to remove
        if node has 0 or 1 child:
            return that child (or empty)                     # splice the node out (free it)
        s = minimum node of node.right                       # in-order SUCCESSOR
        node.key = s.key                                     # copy successor's key up
        node.right = delete(node.right, s.key)               # remove the successor (it has <= 1 child)
    return rebalance(node)                                   # on the way back up
```

The three structural cases of a BST delete:

```
Case A: leaf               Case B: one child (splice the child up)

   p            p               p              p
   |     -->    |               |      -->     |
   x          (empty)           x              c
                                 \
                                  c

Case C: two children. Let s = leftmost node of x's right subtree R.
Copy s.key into x, then delete s from R (s has no left child, so
removing it is case A or B).

      x                          s   (x's node, now holding s's key)
     / \                        / \
    A   R        ====>         A   R'        R' = R without s
       /
      s
       \
        t
```

(Using the in-order **predecessor** — the maximum of the left subtree — is equally correct. Both pick the node adjacent in sorted order, so the BST property survives the key replacement.)

**Why the successor has at most one child:** it is the leftmost node of the right subtree, so it has no left child by definition. Therefore removing *it* falls into case A or B.

### 8.2 Why deletion can cascade

After an insertion that triggers a rotation, the subtree is restored to its *previous* height, so the walk-up can stop. After a **deletion**, a rotation can leave the subtree **one level shorter than before**, so the parent's balance may now be violated, and so on:

```
Heights along the path after a delete (worst case): every ancestor needs a rotation.

 level 1:   rotation, subtree height drops by 1
 level 2:   rotation, subtree height drops by 1
 ...
 level k:   up to O(log n) rotations in one delete (worst case)
```

Constructing a worst case needs Fibonacci-shaped trees, which is why it rarely happens in practice, but it is possible. The code handles it naturally because `rebalance` is called at **every** node on the path.

### 8.3 The "heavy child has BF = 0" case (only after deletion)

```
        z (+2)                                   y (-1)
       /     \                                  /     \
      y (0)    T3        rotate_right(z)       T1      z (+1)
     /   \                  ------->                  /   \
   T1     T2                                         T2    T3
   (h+1) (h+1)    (T3 has height h)       Heights: z has T2(h+1), T3(h) -> h+2, BF +1
                                                    y has T1(h+1), z(h+2)  -> h+3, BF -1
```

Here the single rotation leaves the new root with BF = -1 (still valid) and the subtree height **does not decrease** (it stays `h+3`), so the cascade stops. This is the one situation in which a rotation does *not* shrink the subtree.

### 8.4 A complete trace on a real tree

Start from the tree built by inserting `50, 30, 70, 20, 40, 60, 80, 10` (a perfect 7-node tree plus leaf 10):

```
                50 (h4)
              /         \
          30 (h3)      70 (h2)
          /     \      /     \
      20 (h2)  40    60       80
       /
     10
```

1. **Delete 60** — leaf removal. Node 70 now has only a right child 80: BF = -1 → still fine. No rotation.
2. **Delete 80** — leaf removal. Node 70 is a leaf; the root 50 now has left height 3 and right height 1 → BF = +2. Its left child 30 has BF = +1 (20 side taller) → case **LL** → `rotate_right(50)`. One rotation; this *does* shrink the subtree height (4 → 3), but there are no ancestors left to affect.
3. **Delete 30** — the new root has two children, so it is replaced by its in-order successor (40) and the successor is removed from the right subtree. No imbalance results.

```
after step 2 (rotation at the root):        after step 3 (delete 30, successor 40 promoted):

            30                                            40
          /    \                                         /  \
        20      50                                     20    50
       /       /  \                                    /       \
     10      40    70                                 10        70
```

**Real program output** (same sideways format as above):

```
--- initial (rotations=0) ---
            80(h1)
      70(h2)
            60(h1)
50(h4)
            40(h1)
      30(h3)
            20(h2)
                  10(h1)
--- after delete 60 (rotations this op: 0) ---
            80(h1)
      70(h2)
50(h4)
            40(h1)
      30(h3)
            20(h2)
                  10(h1)
--- after delete 80 (rotations this op: 1) ---
            70(h1)
      50(h2)
            40(h1)
30(h3)
      20(h2)
            10(h1)
--- after delete 30 (rotations this op: 0) ---
            70(h1)
      50(h2)
40(h3)
      20(h2)
            10(h1)
```

Check against the diagrams: after "delete 80" the root is 30 with left child 20 (child 10) and right child 50 (children 40, 70); after "delete 30" the root is 40 with left child 20 (child 10) and right child 50 (child 70). ✓

### 8.5 Why recomputing heights beats patching balance factors

Storing and updating BF values by hand needs a table of "what is the BF of each node after a double rotation, depending on the old BF of the middle node" (3 cases) and, on deletion, the extra "did the height shrink" bit propagation. **Recomputing `height = 1 + max(h(left), h(right))` in `update()` after every structural change makes all of that automatic.** The price is 4 bytes per node and a tiny amount of arithmetic. For clarity this guide (and all three implementations) takes that trade.

---

## 9. Queries and augmentations

Because an AVL tree is a BST, every BST query works unchanged, and each is **O(log n) worst case** thanks to the height bound.

### 9.1 Search (iterative, no stack needed)

```
contains(root, key):
    n = root
    while n is not empty:
        if key < n.key: n = n.left
        elif key > n.key: n = n.right
        else: return true
    return false
```

### 9.2 Minimum, maximum, successor, predecessor

```
min(n): follow .left until it is empty          max(n): follow .right until it is empty

successor of node x:
    if x has a right child:  min(x.right)
    else:                    the lowest ancestor whose LEFT subtree contains x
                             (needs a parent pointer, or track it while descending from the root)
```

### 9.3 floor / ceiling / lower_bound (the queries ordered maps exist for)

```
floor(root, key)   = greatest stored key <= key
ceil(root, key)    = smallest stored key >= key

floor(root, key):
    best = none
    n = root
    while n:
        if n.key == key: return n.key
        if n.key <  key: best = n.key ; n = n.right      # candidate, look for a closer one
        else:            n = n.left
    return best
```

This is O(log n) and is the building block of "find the nearest event/timestamp/price level" problems.

### 9.4 Range queries

To list every key in `[lo, hi]` run an in-order traversal that **prunes** subtrees:

```
range(n, lo, hi):
    if n is empty: return
    if lo < n.key:  range(n.left,  lo, hi)       # left subtree may hold keys >= lo
    if lo <= n.key <= hi: emit n.key
    if n.key < hi:  range(n.right, lo, hi)       # right subtree may hold keys <= hi
```

Cost: `O(log n + k)` where `k` is the number of reported keys: you pay one root-to-boundary descent plus the output size.

### 9.5 Augmentation: order statistics in O(log n) with one extra field

Add a field `size` = number of nodes in the subtree and extend `update()`:

```
update(n):
    n.height = 1 + max(height(n.left), height(n.right))
    n.size   = 1 + size(n.left) + size(n.right)            # size(empty) = 0
```

Since **every structural change already calls `update()` bottom-up** (rotations call it on the two moved nodes, `rebalance` calls it on the path), the new field is automatically maintained at no asymptotic cost. This pattern — *"store anything that can be computed from the two children inside `update()`"* — is what makes balanced trees a general-purpose engine.

```
rank(root, key)    = number of stored keys < key
select(root, k)    = the k-th smallest key (0-based)

select(n, k):
    ls = size(n.left)
    if k <  ls:  return select(n.left, k)
    if k == ls:  return n.key
    else:        return select(n.right, k - ls - 1)

rank(n, key):          # count keys strictly less than key
    r = 0
    while n:
        if key <= n.key: n = n.left
        else:            r += size(n.left) + 1 ; n = n.right
    return r
```

Other augmentations that work the same way (each is a function of the two children's values and the node's own data):

| Augmentation stored in node | What it enables |
|---|---|
| `size` | rank / select / "k-th element", median queries |
| `sum` of keys or values | prefix sums, range sums in O(log n) |
| `max_end` of an interval subtree | interval trees (find overlapping interval) |
| `min` / `max` of subtree | range-min queries over a dynamic sequence |
| lazy tags (propagated top-down) | range updates; needs care: push tags *before* rotating |

**Caution:** if an augmented value depends on something that changes outside the subtree (for example, an ancestor's key), the "recompute from children" trick no longer works. Only *subtree-local* aggregates are safe.

### 9.6 Implicit-key sequences

If the tree is used as a **sequence** (an ordered list with insert/delete at an index) the key can be omitted entirely: position is defined by `size` of left subtrees. This is the "rope/indexable skip-list replacement" use of balanced trees.

---

## 10. Complexity: worst, amortized, practical

| Operation | Time (worst case) | Rotations per operation | Notes |
|---|---|---|---|
| search / contains | `O(log n)` | 0 | at most ~1.44·log2(n+2) comparisons |
| min / max / floor / ceil | `O(log n)` | 0 | |
| insert | `O(log n)` | **at most 1 rebalance (1 or 2 rotations)** | proved in section 7.2 |
| delete | `O(log n)` | **up to O(log n)** in a worst case | cascading, section 8.2 |
| in-order traversal | `O(n)` | 0 | |
| build from sorted array | `O(n)` | 0 | section 13; faster than n inserts |
| build by n inserts | `O(n log n)` | | |
| space | `O(n)` | | plus `O(log n)` recursion stack |

**Amortized view.** Although a single delete may rotate `O(log n)` times, the amortized number of structural changes per update over a sequence of operations is a known constant bound in the literature on AVL trees, and the typical cost per update in practice is a small constant number of rotations. Treat the `O(log n)` worst case as a hard guarantee and the amortized constant as a bonus; do not design real-time systems around the amortized figure.

**Practical view (what actually dominates):**

1. **Cache misses.** Each node visit is a likely cache miss on large trees. A lookup in a 1M-node AVL tree touches about 20 nodes; a B-tree with fanout 64 touches about 4 cache-friendly blocks.
2. **Allocation.** One `malloc`/`new` per insert and one `free` per delete. Arena or slab allocation and index-based links reduce this noticeably.
3. **Comparisons.** For string or composite keys, comparison cost can exceed pointer-chasing cost; the AVL tree's lower height means *fewer comparisons than a red-black tree* in the worst case.
4. **Rotation cost** is tiny compared with the above (a few pointer writes in nodes already in cache because we just walked past them).

---

## 11. Design variants of AVL

| Variant | Idea | Trade-off |
|---|---|---|
| **Recursive, return-new-root** (this guide) | `node = insert(node, key)`; rebalance on unwinding | Shortest code, depth ≤ ~92, no parent pointers |
| **Iterative with explicit path stack** | Record the visited nodes in a small array (size ≥ max height ≈ 92), then unwind it | No recursion; same complexity |
| **Parent pointers** | Each node knows its parent; rebalance walks upward in a loop; successor is O(1) amortized | +8 bytes per node; more pointer updates in rotations (easy to forget one) |
| **Stored balance factor (2 bits)** | Keep BF instead of height | Smallest memory; needs the BF-after-double-rotation table |
| **Intrusive nodes (C)** | The tree node is *embedded* in the user's struct (as in Linux kernel style containers) | No separate allocation, zero-copy; needs `container_of` pattern |
| **Persistent / functional (path copying)** | Never mutate: copy the path and share the rest | `O(log n)` extra memory per update, free snapshots/undo, thread-safe reads. OCaml's standard `Map` and `Set` are height-balanced trees of this kind (a relaxed AVL variant) |
| **Arena + index links** | Nodes live in a `Vec`/array; children are `u32` indices | Half the pointer size, contiguous memory, trivial serialization, easy in Rust (no `Box` juggling) |
| **Join-based AVL** | Express everything through `join(L, k, R)` (concatenate two AVL trees with a key between them, rebalancing along one spine) | Gives `split`, `union`, `intersect`, `difference` with good parallel behavior |

**Why AVL does not do top-down insertion easily.** In a top-down scheme you would fix imbalances while *descending*, before knowing whether the insertion will make a subtree taller. With height-balance you only learn that after the new leaf exists, so AVL naturally fixes things **bottom-up** (recursion unwinding or a path stack). Some other schemes (certain red-black formulations) *can* do top-down.

---

## 12. The wider family: AVL vs red-black vs others

### 12.1 Taxonomy of "balance" notions

```
                          Balanced search structures
                                     |
        +----------------------------+-----------------------------+
        |                            |                             |
   Binary trees                 Multiway trees               Randomized / adaptive
        |                       (B-tree, B+tree,             (treap, skip list,
        |                        2-3 tree, 2-3-4)             splay tree)
        |
   +----+-------------------------+----------------------+
   |                              |                      |
 Height-balanced              Color-based            Weight-balanced
 "subtree HEIGHTS             (red-black,            "subtree SIZES stay in a
  differ by <= 1"             left-leaning RB)        ratio" (BB[alpha], used in
 -> AVL, WAVL                 "black height equal     Haskell's Data.Map/Set)
                               on every path"
```

### 12.2 Head-to-head

| | **AVL** | **Red-black** | **WAVL (weak AVL)** | **B-tree** |
|---|---|---|---|---|
| Max height | `~1.44·log2 n` | `<= 2·log2(n+1)` | `<= 2·log2 n` (AVL bound if no deletions) | `log_t n` (large base) |
| Rebalance work, insert | `<= 2` rotations | `<= 2` rotations | `<= 2` rotations | splits, `O(log n)` worst |
| Rebalance work, delete | up to `O(log n)` rotations | `<= 3` rotations | `<= 2` rotations | merges/borrows |
| Per-node overhead | height or 2-bit BF | 1 color bit | rank-parity bits | key arrays, child arrays |
| Lookup speed | **best of the binary trees** (shallowest) | slightly deeper | between the two | best for large data (cache/disk) |
| Update speed | more rotations when deleting | fewer rotations | fewer rotations | block-oriented |
| Implementation complexity | simple (recompute heights) | moderate (case-heavy) | moderate | high |
| Typical use | read-heavy in-memory indexes, teaching, persistent maps | general-purpose ordered maps | research/ new libraries | databases, filesystems, Rust `BTreeMap` |

Where you meet them in practice (widely documented): C++ `std::map`/`std::set` in the major standard libraries and Java's `TreeMap` are red-black trees; the Linux kernel provides a red-black tree; Rust's `BTreeMap` is a B-tree; Go has no ordered map in the standard library; Haskell's `Data.Map` uses weight-balanced trees; OCaml's `Map` uses a relaxed AVL variant.

### 12.3 How to choose (decision guide)

```
Is the data larger than cache / on disk?          -> B-tree / B+tree
Does it need lock-free or highly concurrent use?  -> skip list or concurrent B-tree
Is the workload mostly lookups on an in-memory
   ordered set?                                   -> AVL (shallowest binary tree)
Mostly inserts/deletes, ordered iteration needed? -> red-black or WAVL
Need immutable snapshots / undo?                  -> persistent AVL or weight-balanced
Need only unordered key -> value?                 -> a hash table (not a tree at all)
```

The honest summary: **all of these give O(log n)**. The differences are constant factors and implementation convenience. Learning AVL deeply is the best investment because the *ideas* (invariant, local repair, rotation, bottom-up unwinding, augmentation) transfer to all the others.

---

## 13. Checking and building height-balanced trees

"Height-balanced" also appears in problems that have nothing to do with maintaining an AVL tree: given an arbitrary binary tree, *is it height-balanced?* and given a sorted array, *build a height-balanced BST.*

### 13.1 Is a given binary tree height-balanced?

**Naive O(n²):** for each node compute the heights of both subtrees (each O(size)) and compare. The same subtrees are measured again and again.

**Optimal O(n) — the bottom-up trick:** compute each subtree's height *once*, and return a special value (`-1`) to mean "this subtree is already unbalanced", which short-circuits all callers.

```
height_or_fail(n):
    if n is empty: return 0
    hl = height_or_fail(n.left);   if hl == -1: return -1
    hr = height_or_fail(n.right);  if hr == -1: return -1
    if |hl - hr| > 1: return -1
    return 1 + max(hl, hr)

is_balanced(root) = (height_or_fail(root) != -1)
```

Each node is visited once: `O(n)` time, `O(h)` stack. The recurring lesson: **return an aggregate and a failure signal together** instead of calling a separate function per node.

Implementations (each tested on a balanced tree, a chain, the classic "trap" tree whose root looks balanced but a deeper node is not, and the empty tree; all three print `balanced=true chain=false trap=false empty=true`):

**C**

```c
// C: works on any binary tree (not only BSTs). Returns false if some node is unbalanced.
typedef struct T { struct T *l, *r; } T;

// height, or -1 as soon as any subtree is found unbalanced
static int height_or_fail(const T *n) {
    if (!n) return 0;
    int hl = height_or_fail(n->l);  if (hl < 0) return -1;
    int hr = height_or_fail(n->r);  if (hr < 0) return -1;
    if (abs(hl - hr) > 1) return -1;
    return 1 + (hl > hr ? hl : hr);
}
bool is_balanced(const T *root) { return height_or_fail(root) >= 0; }
```

**Go**

```go
// Go: works on any binary tree (not only BSTs).
type T struct{ L, R *T }

// heightOrFail returns the height, or -1 as soon as any subtree is unbalanced.
func heightOrFail(n *T) int {
	if n == nil {
		return 0
	}
	hl := heightOrFail(n.L)
	if hl < 0 {
		return -1
	}
	hr := heightOrFail(n.R)
	if hr < 0 {
		return -1
	}
	if d := hl - hr; d > 1 || d < -1 {
		return -1
	}
	return 1 + max(hl, hr)
}

func IsBalanced(root *T) bool { return heightOrFail(root) >= 0 }
```

**Rust**

```rust
// Rust: works on any binary tree (not only BSTs).
struct T { l: Option<Box<T>>, r: Option<Box<T>> }

/// Some(height) if the whole subtree is balanced, None as soon as any node is not.
fn height_or_fail(n: &Option<Box<T>>) -> Option<i32> {
    match n {
        None => Some(0),
        Some(b) => {
            let hl = height_or_fail(&b.l)?;          // `?` short-circuits on None
            let hr = height_or_fail(&b.r)?;
            if (hl - hr).abs() > 1 { None } else { Some(1 + hl.max(hr)) }
        }
    }
}

fn is_balanced(root: &Option<Box<T>>) -> bool { height_or_fail(root).is_some() }
```

Note the "trap" case: checking only the root's two subtree heights is **wrong**; the condition must hold at *every* node, which is exactly what the short-circuiting `-1` / `None` propagation guarantees.

### 13.2 Build a height-balanced BST from a sorted array in O(n)

Pick the middle element as the root, recurse on the left half and right half.

```
build(a[lo..hi)):
    if lo >= hi: return empty
    mid = lo + (hi - lo) / 2
    node = new(a[mid])
    node.left  = build(a[lo..mid))
    node.right = build(a[mid+1..hi))
    update(node)
    return node
```

**Why it is height-balanced:** the two halves differ in size by at most one element, and a tree built over `m` elements this way has height `floor(log2 m) + 1`, a non-decreasing function of `m` that changes by at most 1 when `m` changes by 1. Hence the two children's heights differ by at most 1, at every node, by induction. Cost: each element becomes a node once, so `O(n)` — better than `n` AVL insertions at `O(n log n)`. Verified by the tests: `from_sorted(100)` gives height 7 (`floor(log2 100) + 1 = 7`) and passes the full invariant checker in all three languages.

Related classic: **sorted linked list → balanced BST** — either copy into an array first, or build bottom-up while advancing the list pointer in-order (`O(n)` with `O(log n)` stack).

---

## 14. Implementations: C, Go, Rust

All three share the **same structure** so you can read them side by side:

```
Node { key, height, left, right }

height(n)            : 0 for empty, else n.height
update(n)            : n.height = 1 + max(height(left), height(right))
balance_factor(n)    : height(left) - height(right)
rotate_right / rotate_left       : O(1) pointer surgery + update lower node first
rebalance(n)         : update, then LL / LR / RR / RL decision table
insert(n, key)       : BST insert, then `return rebalance(n)`      -> (new root, inserted?)
delete(n, key)       : BST delete (successor replacement), then rebalance -> (new root, removed?)
contains(n, key)     : iterative search
check(n, lo, hi)     : verify order + cached height + balance in one pass (the test oracle)
from_sorted(a)       : O(n) construction
```

**Build and run**

```
C:     cc -O2 -Wall -Wextra -o avl_c avl.c && ./avl_c
Go:    go run avl.go                       (Go 1.21+ for generics + builtin max, cmp.Ordered)
Rust:  rustc -O -o avl_rs avl.rs && ./avl_rs   (no external crates; safe Rust only)
```

Each program (1) prints the narrated trace from section 7.3, (2) inserts 1,048,576 sequential keys and prints the height, (3) runs 400,000 random inserts/deletes against a reference model (bitmap / `map` / `BTreeSet`), re-validating every invariant and the full key set every ~1000 operations, and (4) builds a tree from a sorted array.

### 14.1 Language-specific design notes

**C**
- Functions return the *new subtree root*: `n->left = avl_insert(n->left, key, &inserted)`. Forgetting the assignment compiles fine and silently corrupts the tree.
- Memory is manual: `malloc` in `new_node`, `free` on delete (after saving the child pointer!) and a post-order `avl_free` for teardown. Always null-check `malloc`.
- There are no generics. Production C usually uses either `void *key` plus a comparator callback, or the **intrusive** pattern (embed the tree links in the user's struct). `int` keys are used here to keep the focus on the algorithm.
- `inserted` / `removed` use an out-parameter (`bool *`) so the size can be tracked by the caller.
- Instrumentation: a global rotation counter feeds the numbers quoted in this guide.

**Go**
- Generics (`[K cmp.Ordered]`) give one implementation for ints, floats and strings. The GC owns the nodes, so there is no `free`.
- Functions return `(newRoot, changed)`; Go's multiple returns make that natural.
- A `Tree[K]` wrapper owns the root and the size, so callers never see raw nodes.
- Struct size note: `int` fields are 8 bytes in Go, so a node is 32 bytes; use `int32` or `uint8` for `height` to shrink it if memory matters.
- The checker passes `*K` bounds to represent "no bound yet" without sentinel values.

**Rust**
- Ownership makes the tree shape explicit: `Option<Box<Node>>` means "I uniquely own my children". Rotations take **ownership** of the old root and return the new one, so it is *impossible* to forget to reattach a subtree: the old value has been moved away.
- The central idiom is `Option::take()`: `n.left.take()` moves the child out leaving `None`, letting you rewire links without fighting the borrow checker. The pattern `let (child, changed) = insert(n.left.take(), key); n.left = Some(child);` appears everywhere.
- Deleting a node with two children is done without copying keys: `remove_min` detaches the successor and returns its key by value (so `K` needs no `Clone`); the old node is destructured with `let Node { key, right, .. } = *n;`.
- `AvlTree::from_sorted` requires `K: Clone` because it copies from a slice; that is the only place cloning is needed.
- No `unsafe`, no reference counting, no `RefCell`. The same structure as C and Go, with memory safety checked at compile time.
- Recursive `Drop` of a balanced tree uses at most ~92 stack frames, so it cannot overflow the stack (this is *not* true for a degenerate unbalanced `Box` list-shaped tree, a well-known Rust gotcha).

### 14.2 C implementation (`avl.c`)

```c
/* avl.c - height-balanced (AVL) binary search tree in C
 * build: cc -O2 -Wall -Wextra -o avl_c avl.c
 */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct Node {
    int key;
    int height;               /* leaf = 1, NULL subtree = 0 */
    struct Node *left, *right;
} Node;

static long g_rotations = 0;  /* instrumentation only */

static inline int max_int(int a, int b) { return a > b ? a : b; }
static inline int height(const Node *n) { return n ? n->height : 0; }
static inline void update(Node *n) { n->height = 1 + max_int(height(n->left), height(n->right)); }
static inline int balance_factor(const Node *n) { return n ? height(n->left) - height(n->right) : 0; }

static Node *new_node(int key) {
    Node *n = malloc(sizeof *n);
    if (!n) { perror("malloc"); exit(EXIT_FAILURE); }
    n->key = key; n->height = 1; n->left = n->right = NULL;
    return n;
}

/*       y                x
 *      / \              / \
 *     x   C   ----->   A   y
 *    / \                  / \
 *   A   B                B   C        */
static Node *rotate_right(Node *y) {
    Node *x = y->left;
    y->left = x->right;       /* B moves under y */
    x->right = y;
    update(y);                /* y is now lower: update it FIRST */
    update(x);
    g_rotations++;
    return x;                 /* new subtree root */
}

/*     x                    y
 *    / \                  / \
 *   A   y     ----->     x   C
 *      / \              / \
 *     B   C            A   B          */
static Node *rotate_left(Node *x) {
    Node *y = x->right;
    x->right = y->left;
    y->left = x;
    update(x);
    update(y);
    g_rotations++;
    return y;
}

/* Restore the AVL invariant at n, assuming both subtrees are valid AVL
 * trees whose heights differ by at most 2. Returns the new subtree root. */
static Node *rebalance(Node *n) {
    update(n);
    int bf = balance_factor(n);
    if (bf > 1) {                                   /* left heavy */
        if (balance_factor(n->left) < 0)            /* LR case */
            n->left = rotate_left(n->left);
        return rotate_right(n);                     /* LL case (or finish LR) */
    }
    if (bf < -1) {                                  /* right heavy */
        if (balance_factor(n->right) > 0)           /* RL case */
            n->right = rotate_right(n->right);
        return rotate_left(n);                      /* RR case (or finish RL) */
    }
    return n;
}

Node *avl_insert(Node *n, int key, bool *inserted) {
    if (!n) { *inserted = true; return new_node(key); }
    if (key < n->key)      n->left  = avl_insert(n->left,  key, inserted);
    else if (key > n->key) n->right = avl_insert(n->right, key, inserted);
    else { *inserted = false; return n; }           /* duplicate: no change */
    return rebalance(n);
}

static Node *min_node(Node *n) { while (n->left) n = n->left; return n; }

Node *avl_delete(Node *n, int key, bool *removed) {
    if (!n) { *removed = false; return NULL; }
    if (key < n->key)      n->left  = avl_delete(n->left,  key, removed);
    else if (key > n->key) n->right = avl_delete(n->right, key, removed);
    else {
        *removed = true;
        if (!n->left || !n->right) {                /* 0 or 1 child */
            Node *child = n->left ? n->left : n->right;
            free(n);
            return child;
        }
        Node *s = min_node(n->right);               /* in-order successor */
        n->key = s->key;
        bool dummy;
        n->right = avl_delete(n->right, s->key, &dummy);
    }
    return rebalance(n);
}

bool avl_contains(const Node *n, int key) {
    while (n) {
        if (key < n->key) n = n->left;
        else if (key > n->key) n = n->right;
        else return true;
    }
    return false;
}

void avl_free(Node *n) {
    if (!n) return;
    avl_free(n->left); avl_free(n->right); free(n);
}

/* Returns the real height; sets *ok=false on ANY violation (order, stored
 * height, or balance). lo/hi are exclusive bounds (NULL = unbounded). */
static int check(const Node *n, const int *lo, const int *hi, bool *ok) {
    if (!n) return 0;
    if ((lo && n->key <= *lo) || (hi && n->key >= *hi)) *ok = false;
    int hl = check(n->left, lo, &n->key, ok);
    int hr = check(n->right, &n->key, hi, ok);
    if (abs(hl - hr) > 1) *ok = false;
    if (n->height != 1 + max_int(hl, hr)) *ok = false;
    return 1 + max_int(hl, hr);
}
bool avl_valid(const Node *root) { bool ok = true; check(root, NULL, NULL, &ok); return ok; }

static void print_sideways(const Node *n, int depth) {
    if (!n) return;
    print_sideways(n->right, depth + 1);
    printf("%*s%d(h%d)\n", depth * 6, "", n->key, n->height);
    print_sideways(n->left, depth + 1);
}

/* sorted array -> height-balanced BST (always valid AVL shape) */
Node *from_sorted(const int *a, int lo, int hi) {         /* [lo, hi) */
    if (lo >= hi) return NULL;
    int mid = lo + (hi - lo) / 2;
    Node *n = new_node(a[mid]);
    n->left = from_sorted(a, lo, mid);
    n->right = from_sorted(a, mid + 1, hi);
    update(n);
    return n;
}

static uint64_t rng_state = 88172645463325252ULL;
static uint32_t rnd(void) {                               /* xorshift64 */
    rng_state ^= rng_state << 13; rng_state ^= rng_state >> 7; rng_state ^= rng_state << 17;
    return (uint32_t)(rng_state >> 11);
}

int main(void) {
    /* 1. Narrated example */
    int seq[] = {10, 20, 30, 40, 50, 25};
    Node *t = NULL; bool ch;
    for (size_t i = 0; i < sizeof seq / sizeof *seq; i++) {
        t = avl_insert(t, seq[i], &ch);
        printf("--- after insert %d (rotations so far: %ld) ---\n", seq[i], g_rotations);
        print_sideways(t, 0);
    }
    avl_free(t); t = NULL; g_rotations = 0;

    /* 2. Sequential insert: worst case for a plain BST */
    const int N = 1 << 20;
    for (int i = 1; i <= N; i++) t = avl_insert(t, i, &ch);
    printf("sequential insert of %d keys: height=%d, floor(1.44*log2(n+2))=%d, rotations=%ld, valid=%d\n",
           N, height(t), (int)(1.4405 * 20.0), g_rotations, avl_valid(t));
    avl_free(t); t = NULL;

    /* 3. Randomised test against a reference bitmap */
    enum { RANGE = 5000 };
    static bool ref[RANGE];
    size_t ref_count = 0, size_checked = 0;
    for (int op = 0; op < 400000; op++) {
        int k = (int)(rnd() % RANGE);
        bool changed;
        if (rnd() % 2) { t = avl_insert(t, k, &changed); if (changed != !ref[k]) { puts("FAIL insert flag"); return 1; }
                         if (changed) { ref[k] = true; ref_count++; } }
        else           { t = avl_delete(t, k, &changed); if (changed != ref[k])  { puts("FAIL delete flag"); return 1; }
                         if (changed) { ref[k] = false; ref_count--; } }
        if (op % 997 == 0) {
            if (!avl_valid(t)) { puts("FAIL invariant"); return 1; }
            for (int i = 0; i < RANGE; i++)
                if (avl_contains(t, i) != ref[i]) { puts("FAIL contains"); return 1; }
            size_checked++;
        }
    }
    printf("random test passed (%zu full checks, final size %zu, height %d)\n", size_checked, ref_count, height(t));
    avl_free(t);

    /* 4. Sorted array -> balanced tree */
    int a[100]; for (int i = 0; i < 100; i++) a[i] = i;
    t = from_sorted(a, 0, 100);
    printf("from_sorted(100): height=%d valid=%d\n", height(t), avl_valid(t));
    avl_free(t);
    return 0;
}
```

### 14.3 Go implementation (`avl.go`)

```go
// avl.go - height-balanced (AVL) binary search tree in Go (generics, Go 1.21+)
// run: go run avl.go
package main

import (
	"cmp"
	"fmt"
	"math/rand"
	"strings"
)

type node[K cmp.Ordered] struct {
	key         K
	height      int // leaf = 1, nil subtree = 0
	left, right *node[K]
}

// Tree owns the root and the element count.
type Tree[K cmp.Ordered] struct {
	root *node[K]
	size int
}

func height[K cmp.Ordered](n *node[K]) int {
	if n == nil {
		return 0
	}
	return n.height
}

func update[K cmp.Ordered](n *node[K]) {
	n.height = 1 + max(height(n.left), height(n.right))
}

func balanceFactor[K cmp.Ordered](n *node[K]) int {
	if n == nil {
		return 0
	}
	return height(n.left) - height(n.right)
}

//	    y                x
//	   / \              / \
//	  x   C   ----->   A   y
//	 / \                  / \
//	A   B                B   C
func rotateRight[K cmp.Ordered](y *node[K]) *node[K] {
	x := y.left
	y.left = x.right
	x.right = y
	update(y) // y first: it is now the lower node
	update(x)
	return x
}

//	  x                    y
//	 / \                  / \
//	A   y     ----->     x   C
//	   / \              / \
//	  B   C            A   B
func rotateLeft[K cmp.Ordered](x *node[K]) *node[K] {
	y := x.right
	x.right = y.left
	y.left = x
	update(x)
	update(y)
	return y
}

func rebalance[K cmp.Ordered](n *node[K]) *node[K] {
	update(n)
	switch bf := balanceFactor(n); {
	case bf > 1: // left heavy
		if balanceFactor(n.left) < 0 { // LR
			n.left = rotateLeft(n.left)
		}
		return rotateRight(n)
	case bf < -1: // right heavy
		if balanceFactor(n.right) > 0 { // RL
			n.right = rotateRight(n.right)
		}
		return rotateLeft(n)
	}
	return n
}

func insert[K cmp.Ordered](n *node[K], key K) (*node[K], bool) {
	if n == nil {
		return &node[K]{key: key, height: 1}, true
	}
	var ins bool
	switch {
	case key < n.key:
		n.left, ins = insert(n.left, key)
	case key > n.key:
		n.right, ins = insert(n.right, key)
	default:
		return n, false // duplicate
	}
	return rebalance(n), ins
}

func minNode[K cmp.Ordered](n *node[K]) *node[K] {
	for n.left != nil {
		n = n.left
	}
	return n
}

func remove[K cmp.Ordered](n *node[K], key K) (*node[K], bool) {
	if n == nil {
		return nil, false
	}
	var removed bool
	switch {
	case key < n.key:
		n.left, removed = remove(n.left, key)
	case key > n.key:
		n.right, removed = remove(n.right, key)
	default:
		removed = true
		if n.left == nil {
			return n.right, true
		}
		if n.right == nil {
			return n.left, true
		}
		s := minNode(n.right) // in-order successor
		n.key = s.key
		n.right, _ = remove(n.right, s.key)
	}
	return rebalance(n), removed
}

func (t *Tree[K]) Insert(key K) bool {
	var ok bool
	t.root, ok = insert(t.root, key)
	if ok {
		t.size++
	}
	return ok
}

func (t *Tree[K]) Remove(key K) bool {
	var ok bool
	t.root, ok = remove(t.root, key)
	if ok {
		t.size--
	}
	return ok
}

func (t *Tree[K]) Contains(key K) bool {
	for n := t.root; n != nil; {
		switch {
		case key < n.key:
			n = n.left
		case key > n.key:
			n = n.right
		default:
			return true
		}
	}
	return false
}

func (t *Tree[K]) Height() int { return height(t.root) }
func (t *Tree[K]) Len() int    { return t.size }

// InOrder returns keys in ascending order (iterative, explicit stack).
func (t *Tree[K]) InOrder() []K {
	var out []K
	var stack []*node[K]
	for cur := t.root; cur != nil || len(stack) > 0; {
		for cur != nil {
			stack = append(stack, cur)
			cur = cur.left
		}
		cur = stack[len(stack)-1]
		stack = stack[:len(stack)-1]
		out = append(out, cur.key)
		cur = cur.right
	}
	return out
}

// check returns the real height and whether every invariant holds
// (order, stored height, balance). lo/hi are exclusive bounds.
func check[K cmp.Ordered](n *node[K], lo, hi *K) (int, bool) {
	if n == nil {
		return 0, true
	}
	if (lo != nil && n.key <= *lo) || (hi != nil && n.key >= *hi) {
		return 0, false
	}
	hl, okL := check(n.left, lo, &n.key)
	hr, okR := check(n.right, &n.key, hi)
	h := 1 + max(hl, hr)
	d := hl - hr
	return h, okL && okR && d >= -1 && d <= 1 && n.height == h
}

func (t *Tree[K]) Valid() bool { _, ok := check(t.root, nil, nil); return ok }

func (t *Tree[K]) String() string {
	var sb strings.Builder
	var walk func(n *node[K], depth int)
	walk = func(n *node[K], depth int) {
		if n == nil {
			return
		}
		walk(n.right, depth+1)
		fmt.Fprintf(&sb, "%s%v(h%d)\n", strings.Repeat(" ", depth*6), n.key, n.height)
		walk(n.left, depth+1)
	}
	walk(t.root, 0)
	return sb.String()
}

// FromSorted builds a perfectly height-balanced BST from a sorted slice.
func FromSorted[K cmp.Ordered](a []K) *Tree[K] {
	var build func(a []K) *node[K]
	build = func(a []K) *node[K] {
		if len(a) == 0 {
			return nil
		}
		mid := len(a) / 2
		n := &node[K]{key: a[mid]}
		n.left = build(a[:mid])
		n.right = build(a[mid+1:])
		update(n)
		return n
	}
	return &Tree[K]{root: build(a), size: len(a)}
}

func main() {
	// 1. Narrated example
	t := &Tree[int]{}
	for _, k := range []int{10, 20, 30, 40, 50, 25} {
		t.Insert(k)
		fmt.Printf("--- after insert %d ---\n%s", k, t)
	}

	// 2. Sequential insertion (worst case for plain BST)
	const N = 1 << 20
	s := &Tree[int]{}
	for i := 1; i <= N; i++ {
		s.Insert(i)
	}
	fmt.Printf("sequential insert of %d keys: height=%d valid=%v\n", N, s.Height(), s.Valid())

	// 3. Randomised test vs. a map
	r := rand.New(rand.NewSource(1))
	ref := map[int]bool{}
	rt := &Tree[int]{}
	for op := 0; op < 400000; op++ {
		k := r.Intn(5000)
		if r.Intn(2) == 0 {
			if rt.Insert(k) == ref[k] {
				panic("insert flag mismatch")
			}
			ref[k] = true
		} else {
			if rt.Remove(k) != ref[k] {
				panic("remove flag mismatch")
			}
			delete(ref, k)
		}
		if op%997 == 0 {
			if !rt.Valid() || rt.Len() != len(ref) {
				panic("invariant or size broken")
			}
			for i := 0; i < 5000; i++ {
				if rt.Contains(i) != ref[i] {
					panic("contains mismatch")
				}
			}
		}
	}
	keys := rt.InOrder()
	for i := 1; i < len(keys); i++ {
		if keys[i-1] >= keys[i] {
			panic("in-order not strictly increasing")
		}
	}
	fmt.Printf("random test passed (final size %d, height %d)\n", rt.Len(), rt.Height())

	// 4. Sorted slice -> balanced tree
	a := make([]int, 100)
	for i := range a {
		a[i] = i
	}
	f := FromSorted(a)
	fmt.Printf("FromSorted(100): height=%d valid=%v\n", f.Height(), f.Valid())
}
```

### 14.4 Rust implementation (`avl.rs`)

```rust
// avl.rs - height-balanced (AVL) binary search tree in safe Rust
// build: rustc -O -o avl_rs avl.rs
use std::cmp::{max, Ordering};
use std::collections::BTreeSet;
use std::fmt::{Display, Write as _};

type Link<K> = Option<Box<Node<K>>>;

struct Node<K> {
    key: K,
    height: i32, // leaf = 1, None = 0
    left: Link<K>,
    right: Link<K>,
}

fn height<K>(l: &Link<K>) -> i32 {
    l.as_ref().map_or(0, |n| n.height)
}

impl<K> Node<K> {
    fn new(key: K) -> Box<Self> {
        Box::new(Node { key, height: 1, left: None, right: None })
    }
    fn update(&mut self) {
        self.height = 1 + max(height(&self.left), height(&self.right));
    }
    fn balance_factor(&self) -> i32 {
        height(&self.left) - height(&self.right)
    }
}

//     y                x
//    / \              / \
//   x   C   ----->   A   y
//  / \                  / \
// A   B                B   C
fn rotate_right<K>(mut y: Box<Node<K>>) -> Box<Node<K>> {
    let mut x = y.left.take().expect("rotate_right needs a left child");
    y.left = x.right.take(); // B moves under y
    y.update(); // y first: it is now the lower node
    x.right = Some(y);
    x.update();
    x
}

//   x                    y
//  / \                  / \
// A   y     ----->     x   C
//    / \              / \
//   B   C            A   B
fn rotate_left<K>(mut x: Box<Node<K>>) -> Box<Node<K>> {
    let mut y = x.right.take().expect("rotate_left needs a right child");
    x.right = y.left.take();
    x.update();
    y.left = Some(x);
    y.update();
    y
}

fn rebalance<K>(mut n: Box<Node<K>>) -> Box<Node<K>> {
    n.update();
    let bf = n.balance_factor();
    if bf > 1 {
        let left = n.left.take().expect("bf > 1 implies a left child");
        n.left = Some(if left.balance_factor() < 0 { rotate_left(left) } else { left }); // LR / LL
        return rotate_right(n);
    }
    if bf < -1 {
        let right = n.right.take().expect("bf < -1 implies a right child");
        n.right = Some(if right.balance_factor() > 0 { rotate_right(right) } else { right }); // RL / RR
        return rotate_left(n);
    }
    n
}

fn insert<K: Ord>(link: Link<K>, key: K) -> (Box<Node<K>>, bool) {
    match link {
        None => (Node::new(key), true),
        Some(mut n) => {
            let inserted = match key.cmp(&n.key) {
                Ordering::Less => {
                    let (c, ins) = insert(n.left.take(), key);
                    n.left = Some(c);
                    ins
                }
                Ordering::Greater => {
                    let (c, ins) = insert(n.right.take(), key);
                    n.right = Some(c);
                    ins
                }
                Ordering::Equal => return (n, false),
            };
            (rebalance(n), inserted)
        }
    }
}

/// Detach the minimum key of this subtree; returns (remaining subtree, min key).
fn remove_min<K>(mut n: Box<Node<K>>) -> (Link<K>, K) {
    match n.left.take() {
        None => {
            let Node { key, right, .. } = *n;
            (right, key)
        }
        Some(left) => {
            let (new_left, k) = remove_min(left);
            n.left = new_left;
            (Some(rebalance(n)), k)
        }
    }
}

fn remove<K: Ord>(link: Link<K>, key: &K) -> (Link<K>, bool) {
    let mut n = match link {
        None => return (None, false),
        Some(n) => n,
    };
    let removed = match key.cmp(&n.key) {
        Ordering::Less => {
            let (c, r) = remove(n.left.take(), key);
            n.left = c;
            r
        }
        Ordering::Greater => {
            let (c, r) = remove(n.right.take(), key);
            n.right = c;
            r
        }
        Ordering::Equal => {
            let Node { left, right, .. } = *n;
            return match (left, right) {
                (None, None) => (None, true),
                (Some(c), None) | (None, Some(c)) => (Some(c), true),
                (Some(l), Some(r)) => {
                    let (new_right, succ) = remove_min(r);
                    let merged = Box::new(Node { key: succ, height: 1, left: Some(l), right: new_right });
                    (Some(rebalance(merged)), true)
                }
            };
        }
    };
    (Some(rebalance(n)), removed)
}

pub struct AvlTree<K> {
    root: Link<K>,
    len: usize,
}

impl<K: Ord> AvlTree<K> {
    pub fn new() -> Self {
        AvlTree { root: None, len: 0 }
    }
    pub fn insert(&mut self, key: K) -> bool {
        let (root, ins) = insert(self.root.take(), key);
        self.root = Some(root);
        if ins {
            self.len += 1;
        }
        ins
    }
    pub fn remove(&mut self, key: &K) -> bool {
        let (root, rem) = remove(self.root.take(), key);
        self.root = root;
        if rem {
            self.len -= 1;
        }
        rem
    }
    pub fn contains(&self, key: &K) -> bool {
        let mut cur = self.root.as_deref();
        while let Some(n) = cur {
            cur = match key.cmp(&n.key) {
                Ordering::Less => n.left.as_deref(),
                Ordering::Greater => n.right.as_deref(),
                Ordering::Equal => return true,
            };
        }
        false
    }
    pub fn height(&self) -> i32 {
        height(&self.root)
    }
    pub fn len(&self) -> usize {
        self.len
    }
    /// Keys in ascending order (iterative, explicit stack).
    pub fn in_order(&self) -> Vec<&K> {
        let mut out = Vec::new();
        let mut stack: Vec<&Node<K>> = Vec::new();
        let mut cur = self.root.as_deref();
        while cur.is_some() || !stack.is_empty() {
            while let Some(n) = cur {
                stack.push(n);
                cur = n.left.as_deref();
            }
            let n = stack.pop().unwrap();
            out.push(&n.key);
            cur = n.right.as_deref();
        }
        out
    }
    pub fn valid(&self) -> bool {
        check(&self.root, None, None).is_some()
    }
}

impl<K: Ord + Clone> AvlTree<K> {
    pub fn from_sorted(a: &[K]) -> Self {
        AvlTree { root: build(a), len: a.len() }
    }
}

fn build<K: Clone>(a: &[K]) -> Link<K> {
    if a.is_empty() {
        return None;
    }
    let mid = a.len() / 2;
    let mut n = Node::new(a[mid].clone());
    n.left = build(&a[..mid]);
    n.right = build(&a[mid + 1..]);
    n.update();
    Some(n)
}

/// Real height if every invariant holds (order, stored height, balance), else None.
fn check<K: Ord>(l: &Link<K>, lo: Option<&K>, hi: Option<&K>) -> Option<i32> {
    let n = match l {
        None => return Some(0),
        Some(n) => n,
    };
    if lo.map_or(false, |b| n.key <= *b) || hi.map_or(false, |b| n.key >= *b) {
        return None;
    }
    let hl = check(&n.left, lo, Some(&n.key))?;
    let hr = check(&n.right, Some(&n.key), hi)?;
    let h = 1 + max(hl, hr);
    if (hl - hr).abs() > 1 || n.height != h {
        return None;
    }
    Some(h)
}

fn sideways<K: Display>(l: &Link<K>, depth: usize, out: &mut String) {
    if let Some(n) = l {
        sideways(&n.right, depth + 1, out);
        let _ = writeln!(out, "{:indent$}{}(h{})", "", n.key, n.height, indent = depth * 6);
        sideways(&n.left, depth + 1, out);
    }
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

fn main() {
    // 1. Narrated example
    let mut t = AvlTree::new();
    for k in [10, 20, 30, 40, 50, 25] {
        t.insert(k);
        let mut s = String::new();
        sideways(&t.root, 0, &mut s);
        println!("--- after insert {k} ---\n{s}");
    }

    // 2. Sequential insertion
    const N: i32 = 1 << 20;
    let mut s = AvlTree::new();
    for i in 1..=N {
        s.insert(i);
    }
    println!("sequential insert of {} keys: height={} valid={}", N, s.height(), s.valid());

    // 3. Randomised test vs. BTreeSet
    let mut rng = Lcg(42);
    let mut ref_set = BTreeSet::new();
    let mut rt = AvlTree::new();
    for op in 0..400_000u32 {
        let k = (rng.next() % 5000) as i32;
        if rng.next() % 2 == 0 {
            assert_eq!(rt.insert(k), ref_set.insert(k), "insert flag");
        } else {
            assert_eq!(rt.remove(&k), ref_set.remove(&k), "remove flag");
        }
        if op % 997 == 0 {
            assert!(rt.valid(), "invariant broken");
            assert_eq!(rt.len(), ref_set.len());
            assert!(rt.in_order().into_iter().eq(ref_set.iter()), "in-order mismatch");
        }
    }
    println!("random test passed (final size {}, height {})", rt.len(), rt.height());

    // 4. Sorted slice -> balanced tree
    let a: Vec<i32> = (0..100).collect();
    let f = AvlTree::from_sorted(&a);
    println!("from_sorted(100): height={} valid={}", f.height(), f.valid());
}
```

### 14.5 Real results from running all three

C output (the trace was shown in section 7; the remaining lines):

```
sequential insert of 1048576 keys: height=21, floor(1.44*log2(n+2))=28, rotations=1048555, valid=1
random test passed (402 full checks, final size 2493, height 13)
from_sorted(100): height=7 valid=1
```

Go output (remaining lines):

```
sequential insert of 1048576 keys: height=21 valid=true
random test passed (final size 2514, height 14)
FromSorted(100): height=7 valid=true
```

Rust output (remaining lines):

```
sequential insert of 1048576 keys: height=21 valid=true
random test passed (final size 2522, height 13)
from_sorted(100): height=7 valid=true
```

Notes on the numbers: all three report **height 21** for 1,048,576 sequential keys (a perfect tree needs 21 levels for 2^20 nodes). The "final size" after the random phase differs by language only because each uses a different random-number generator; each is checked against its own reference model. The C build was also run under AddressSanitizer + UndefinedBehaviorSanitizer with no reports: the sanitizer-instrumented binary completed all phases (trace, 1,048,576 sequential inserts, 400,000 random operations, sorted build) and printed no AddressSanitizer or UBSan reports.

---

## 15. Testing strategy

A balanced tree is a perfect candidate for **invariant-based, model-based testing**: the correct behavior is fully specified by (a) a trivially correct reference container and (b) a set of structural invariants.

### 15.1 Test harness architecture

```
        +--------------------+        same operation        +---------------------+
        |  random operation  |------------------------------>|  AVL tree (under    |
        |  generator         |                               |  test)              |
        |  (insert/delete k) |        same operation         +----------+----------+
        |  seeded, repeatable|------------------------------>+----------+----------+
        +--------------------+                               |  reference model    |
                                                             |  (bitmap/map/set)   |
                                                             +----------+----------+
                                                                        |
                           every operation:   compare return flags (inserted? removed?)
                           every ~1000 ops :  +-- check(): order, cached heights, |BF| <= 1
                                              +-- size equals model size
                                              +-- contains(k) agrees for every k
                                              +-- in-order output == model in sorted order
```

### 15.2 What each check catches

| Check | Bug class it exposes |
|---|---|
| `check()` order bounds (`lo < key < hi`) | wrong rotation, wrong successor replacement |
| cached height equals recomputed height | forgot `update()` after a rotation, wrong update order (INV-3) |
| `|BF| <= 1` everywhere | missing case (LR/RL, or the "child BF = 0" case after deletion) |
| flags vs model | duplicate handling, delete of missing key |
| size vs model | size counted on wrong path (e.g. counted a duplicate) |
| in-order strictly increasing | corrupted links |
| sequential ascending / descending / zig-zag inserts | exercises single rotations repeatedly (RR/LL) and double rotations |
| delete everything, then reuse | empty-tree handling, root replaced by NULL |
| height bound `h <= 1.4405*log2(n+2)` | balance not actually being enforced |
| sanitizers (ASan/UBSan for C, `-race` for Go if concurrent) | use-after-free after `free(n)`, leaks, overflow |

### 15.3 Practical advice

- **Always make the checker independent of the code under test.** It recomputes heights from scratch; it must not trust the cached `height` field (this guide's `check` compares both).
- Seed the random generator and print the seed on failure so any failure is reproducible.
- Use a **small key range** (here 5,000 keys for 400,000 operations) to force heavy reuse: many deletes of existing keys, many duplicate inserts.
- Add tests that target **deletion with two children** and **cascading rotations** explicitly, since random tests find them only by luck on small trees.

---

## 16. Pitfalls and bug checklist

1. **Not re-attaching the rotated subtree** (`n->left = rotate(...)`). The most common bug; the rotation is correct but the parent still points at the old root.
2. **Updating heights in the wrong order after a rotation.** Update the node that moved *down* first, then the new root. The reverse reads a stale height.
3. **Forgetting to rebalance after deletion**, or rebalancing only the node where the key was found rather than **every node on the path**.
4. **Treating "heavy child BF = 0" as a double rotation.** It needs a single rotation (it only occurs after deletion). Test `balance_factor(child) < 0` strictly.
5. **Mixing height conventions** (leaf = 0 vs leaf = 1, or empty = -1 vs 0). Balance factors survive the mix, stored heights do not.
6. **Use-after-free in C**: `free(n)` then reading `n->left`. Save the child pointer first.
7. **Copying keys during deletion in a tree that hands out node pointers or iterators.** Replacing `n->key` with the successor's key invalidates anyone holding a pointer to the successor node. If you expose stable node handles, relink nodes instead of copying keys.
8. **Integer overflow in `mid = (lo + hi) / 2`**: use `lo + (hi - lo) / 2`.
9. **Comparator inconsistency** (not a strict weak ordering, NaN keys, a comparator that changes over time) silently breaks the search path and therefore every invariant.
10. **Lost augmentation updates**: if you add `size`/`sum`, every place that restructures children must call the *same* `update()`.
11. **Rust:** moving out of a `Box` field you still need; use `take()` or destructure `*n`. **Go:** shadowed variables in `switch` branches silently drop an assignment. **C:** returning a pointer to a freed node.
12. **Assuming amortized O(1) means worst-case O(1)**: a single delete can cascade `O(log n)` rotations.
13. **Using an AVL tree where a hash table is enough**, or a pointer tree where a B-tree would be 3x faster because of cache behavior.

---

## 17. The mental model on one page, and exercises

### 17.1 The model

```
 WHAT IT IS      A BST with one extra rule: |height(left) - height(right)| <= 1 at every node.
 WHY IT WORKS    The sparsest AVL tree of height h has F(h+2)-1 nodes (Fibonacci),
                 so height <= 1.44*log2(n+2). The rule forces logarithmic height.
 HOW IT IS KEPT  After every change, walk back up the path; at each node:
                     update(height) -> if |BF| == 2, apply one of 4 cases (<= 2 rotations).
 THE PRIMITIVE   Rotation: O(1), preserves in-order sequence, changes heights.
 FOUR CASES      LL -> rotate right        RR -> rotate left
                 LR -> left on child, then right      RL -> right on child, then left
                 (heavy child BF == 0 => single rotation, only after delete)
 COST            insert: <= 1 rebalance.   delete: up to O(log n) rotations.
 INVARIANT       Fix lower nodes first; each node then sees two valid AVL subtrees
                 whose heights differ by <= 2: exactly what the cases handle.
 AUGMENT         Anything computable from the two children can be stored and
                 maintained inside update() (size, sum, max, ...).
 LANGUAGE KEY    C: return new root and assign it.  Go: (root, changed) pairs + GC.
                 Rust: take() the child, rebuild, put it back; ownership prevents leaks/forgotten links.
```

### 17.2 How to think about *any* balanced structure (the transferable method)

1. **State the invariant** precisely (here: order + height difference <= 1).
2. **Prove the invariant implies the bound** you want (here: Fibonacci minimum-size argument).
3. **Find the smallest possible violation** an operation can create (here: BF = ±2 at one node, subtrees valid).
4. **Design a local, order-preserving repair** whose precondition matches that violation (rotations).
5. **Check what the repair does to the aggregate** you propagate upward (here: heights; does the subtree height shrink or not? that decides whether the repair stops or cascades).
6. **Verify by differential testing** against a trivial reference plus an independent invariant checker.

Red-black trees, WAVL, B-trees and weight-balanced trees all follow exactly these six steps with a different invariant in step 1.

### 17.3 Exercises (with hints)

1. **Hand-run:** insert `1..7` into an empty AVL tree. *Hint: the result is the perfect tree rooted at 4, and exactly 4 rotations are used.*
2. **Hand-run:** insert `50, 25, 75, 10, 30, 60, 80, 5, 15, 27, 55, 1`, then delete `80`. Identify the case at each violation.
3. **Prove** that an insertion into an AVL tree never needs more than one rebalancing step. *Hint: compare the height of the subtree before the insertion and after the rotation (section 7.2).*
4. **Find** a deletion sequence that needs two rotations at different levels. *Hint: use a Fibonacci tree with a leaf removed from the shorter side.*
5. **Implement** `rank(key)` and `select(k)` by adding a `size` field. Re-run the randomized test against a sorted array as the reference.
6. **Implement** `floor(key)` and `ceil(key)`, then `range(lo, hi)`, and test against a sorted array with binary search.
7. **Convert** the recursive insert into an iterative one with an explicit path stack of 96 entries.
8. **Replace** pointers with `u32` indices into a `Vec`/array (arena). Measure node size and lookup time.
9. **Make it persistent**: change `insert` so it never mutates, copying only the nodes on the path. Show that two versions share all other nodes.
10. **Implement `join(L, k, R)`** and derive `union` from it (advanced; see the join-based AVL row in section 11).
11. **Compare experimentally**: insert 1M random keys into your AVL tree and into the language's built-in ordered container (C++ `std::map`, Rust `BTreeMap`); compare height (or depth statistics), insert time and lookup time.
12. **Break it on purpose**: remove the `update(y)` before `update(x)` ordering in `rotate_right`, run the tests, and observe which check fires first. This is the fastest way to internalize what each invariant protects.

---

*End of guide. The code in section 14 is the exact code that was compiled and run to produce the numbers quoted above.*

