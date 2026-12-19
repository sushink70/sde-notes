# Combinatorics & Counting in Computer Science
### A Complete Guide: Concepts, Mental Models, Proof Techniques, Algorithms

> **Goal of this guide:** not to make you memorize formulas, but to give you a *way of thinking*. Every formula here is derived from a small number of ideas. If you understand those ideas, you can re-derive any formula in seconds, and you can recognize which idea a new problem is secretly asking for.

---

## Table of Contents

0. How to Think About Counting (the meta-skill)
1. Foundations: Sets, Functions, Bijections
2. The Basic Counting Principles (sum, product, subtraction, division)
3. Permutations and Combinations
4. Counting with Repetition: Multisets, Stars and Bars, Multinomials
5. Binomial Coefficients: Identities and Proofs
6. The Pigeonhole Principle
7. Inclusion-Exclusion
8. Recurrence Relations
9. Generating Functions
10. Famous Counting Sequences (Catalan, Stirling, Bell, Partitions, Derangements)
11. Double Counting and Bijective Proofs
12. Symmetry: Burnside's Lemma and Polya Counting
13. Probability and Expected Value as Counting
14. Counting in Graphs
15. Algorithmic Counting: DP, Modular Arithmetic, Bitmasks, Matrix Exponentiation
16. Enumeration, Ranking, Unranking, Gray Codes
17. Applications in CS (complexity, hashing, crypto, information theory, testing, coding theory)
18. Computational Complexity of Counting
19. Problem-Solving Playbook and Common Pitfalls
20. Cheat Sheet
21. Practice Problems with Solutions

---

# 0. How to Think About Counting

## 0.1 What "counting" really means

To count a set `S` means to determine `|S|`, the number of elements in it. The hard part is almost never arithmetic. It is **modeling**: describing `S` in a way that makes its size computable.

There are only a handful of fundamental strategies:

| Strategy | Core idea | Typical signal |
|---|---|---|
| **Build step by step** (product rule) | Make a choice, then another, then another | "Each object is assembled in stages" |
| **Split into cases** (sum rule) | Partition the set, count each part | "Either ... or ..." with no overlap |
| **Count the complement** | Count everything, subtract the unwanted | "at least one", "not all", "none of" |
| **Overcount, then divide** | Count with labels, divide by symmetry | "order doesn't matter", identical items |
| **Bijection** | Show your set matches a simpler set 1-to-1 | Problem looks hard but has hidden structure |
| **Recurrence** | Relate size n to smaller sizes | Structure is recursive |
| **Inclusion-exclusion** | Fix overlaps among cases | "at least one of several properties" |
| **Double counting** | Count the same thing two ways | Identities, graph degree arguments |
| **Symmetry** | Count orbits under a group | Rotations, reflections, "up to equivalence" |
| **Generating functions** | Encode the sequence as a series | Complex constraints on choices |
| **Linearity of expectation** | Sum probabilities of indicators | Expected counts, no independence needed |

## 0.2 The five questions to ask on every problem

1. **What exactly is the object?** (A sequence? A set? A function? A graph? A path?)
2. **Does order matter?** (sequence vs set)
3. **Is repetition allowed?** (with vs without replacement)
4. **Are the items distinguishable?** (labeled vs unlabeled/identical)
5. **Are there constraints?** (forbidden patterns, minimums, adjacency rules)

These five questions classify 90% of counting problems. The famous "12-fold way" (Section 4.6) is literally the table of all combinations of (distinguishable or not) x (distinguishable or not) x (injective/surjective/any).

## 0.3 The golden rule: *a counting argument must be a bijection*

When you count, you are claiming: "Every object in my set corresponds to **exactly one** sequence of my choices, and every sequence of choices produces **exactly one** object."

- If an object arises from **2 different** choice sequences, you **overcounted** (fix: divide or restructure).
- If an object arises from **no** choice sequence, you **undercounted** (fix: add missing cases).

Almost every wrong answer in combinatorics is a violation of "exactly one". When you finish, test the claim: *"Given an object, can I uniquely recover my choices? Given my choices, do I get a valid object?"*

## 0.4 Sanity-check habits (what experts do automatically)

- **Test small cases** (`n = 0, 1, 2, 3`) by brute-force listing. Compare with your formula.
- **Check extremes**: `n = 0` should usually give 1 (the empty arrangement), not 0.
- **Check symmetry**: `C(n,k) = C(n, n-k)`.
- **Check magnitude**: the answer must be between 0 and the number of unconstrained objects.
- **Write a brute-force program** for small n and compare. This is the single most powerful debugging technique in counting.

---

# 1. Foundations: Sets, Functions, Bijections

## 1.1 Sets

- A **set** is an unordered collection of distinct elements. `{1,2,3} = {3,2,1}`, and `{1,1,2} = {1,2}`.
- `|A|` denotes cardinality (number of elements).
- A **subset** `B ⊆ A`: every element of B is in A. A set with n elements has **2^n** subsets (each element: in or out, 2 choices, independent -> product rule).
- **Union** `A ∪ B`, **intersection** `A ∩ B`, **difference** `A \ B`, **complement** `A^c` (relative to a universe U).
- **Cartesian product** `A × B = {(a,b) : a ∈ A, b ∈ B}`, with `|A × B| = |A|·|B|`.
- **Power set** `P(A)`: set of all subsets, `|P(A)| = 2^|A|`.
- **Disjoint** sets: `A ∩ B = ∅`.
- A **partition** of A: a collection of nonempty, pairwise disjoint subsets whose union is A.

## 1.2 Sequences, multisets, sets (the three container types)

| Container | Order matters? | Repeats allowed? | Example |
|---|---|---|---|
| **Sequence / tuple / string** | Yes | Yes | `(a,b,a)` |
| **Set** | No | No | `{a,b}` |
| **Multiset** | No | Yes | `{a,a,b}` |

Choosing the right container for your problem is half the battle. Passwords are sequences. Poker hands are sets. A bag of coins is a multiset.

## 1.3 Functions and their counts

A function `f: A -> B` assigns to each element of A exactly one element of B.

- **Injective (one-to-one):** different inputs give different outputs.
- **Surjective (onto):** every element of B is hit.
- **Bijective:** both. This forces `|A| = |B|` (for finite sets).

**Counting functions** with `|A| = n`, `|B| = m`:

- All functions: `m^n` (each of n inputs independently picks one of m outputs).
- Injective functions: `m·(m-1)·...·(m-n+1) = m!/(m-n)!` (zero if n > m).
- Bijections (n = m): `n!`.
- Surjective functions: `Σ_{k=0}^{m} (-1)^k C(m,k) (m-k)^n = m!·S(n,m)` (derived in Section 7, with Stirling numbers in Section 10).

**Why this matters in CS:** a string of length n over alphabet of size m *is* a function from `{1..n}` to the alphabet. A hash function is a function from keys to buckets. A permutation is a bijection from a set to itself. Subsets are functions `A -> {0,1}` (indicator functions), which is why there are `2^n` of them.

## 1.4 Bijections: the central tool

**Bijection principle:** if there is a bijection between finite sets A and B, then `|A| = |B|`.

This is the most important principle in the subject. Whenever a set is hard to count, try to find a bijection to an easier set.

**Example 1.** *How many subsets of `{1..n}` have even size?*
Pair each subset S with `S △ {1}` (toggle whether 1 is in S). This flips parity of size and is its own inverse, hence a bijection between even-size and odd-size subsets. Each class is half of `2^n`, so the answer is `2^(n-1)` (for n >= 1).

**Example 2.** *Binary strings of length n with exactly k ones vs. k-element subsets of `{1..n}`.*
Map string -> set of positions of ones. This is a bijection, so the number of such strings is `C(n,k)`. Memorize this link: **bitstring ↔ subset**. It underlies bitmask DP.

**Example 3.** *Number of ways to pick k items with repetition from n types ↔ binary strings with k stars and n-1 bars.* (Stars and bars, Section 4.)

---

# 2. The Basic Counting Principles

## 2.1 Sum Rule (addition principle)

If a task can be done in one of `m` ways **or** one of `n` ways, and **no way is shared**, then there are `m + n` ways in total.

Formally: for **disjoint** sets, `|A ∪ B| = |A| + |B|`. For many: `|A1 ∪ ... ∪ Ak| = Σ|Ai|` when pairwise disjoint.

**Mental model:** *"OR" with no overlap -> add.*

**Example.** A password is a single digit **or** a single lowercase letter: `10 + 26 = 36`.

**Case analysis** is the sum rule in disguise: partition the problem into mutually exclusive, collectively exhaustive cases (MECE). Count each, add.

## 2.2 Product Rule (multiplication principle)

If a procedure has `k` stages, stage `i` can be done in `n_i` ways **regardless of what happened in earlier stages**, then the total is `n_1 · n_2 · ... · n_k`.

**Critical subtlety:** the number of choices at stage `i` must not depend on *which* choice was made earlier (only the *count* may depend, and it must be the same count for every earlier path). E.g., picking a president then a vice president from 10 people: stage 1 has 10 options; stage 2 has 9 options *no matter who was chosen*. Total 90.

**Mental model:** *"AND" / sequential independent choices -> multiply.* Think of a **decision tree**: the number of leaves is the product of branching factors when every node at a given depth has the same branching.

```
Pick shirt (3)  ->  Pick pants (2)  ->  Pick shoes (2)
Total outfits = 3 * 2 * 2 = 12
```

**Example.** Number of license plates with 3 letters then 4 digits: `26^3 · 10^4`.

**Example with dependency (still product rule!).** Number of 3-digit numbers with all digits distinct:
- Hundreds digit: 9 choices (1-9).
- Tens digit: 9 choices (0-9 minus hundreds digit).
- Units digit: 8 choices.
- Total `9·9·8 = 648`.

**Order of choosing matters for convenience.** If there's a restriction, **choose the most constrained position first.** Example: 4-digit even numbers with distinct digits. Choose the units digit first (even: 0,2,4,6,8), but then thousands digit depends on whether 0 was used. Better split into cases (units = 0 vs units ≠ 0) -> sum rule combined with product rule:
- Units = 0: remaining three positions from 9 digits, distinct: `9·8·7 = 504`.
- Units ∈ {2,4,6,8}: 4 choices; thousands digit: non-zero and ≠ units -> 8 choices; hundreds: 8 choices; tens: 7. `4·8·8·7 = 1792`.
- Total `504 + 1792 = 2296`.

## 2.3 Subtraction Rule (complement counting)

`|A| = |U| - |A^c|`. Use when the "bad" set is easier than the "good" set.

**Example.** Binary strings of length 10 with **at least one** 1: total `2^10` minus the all-zero string = `1023`.

**Signal words:** "at least one", "not all", "at most" (sometimes), "not both".

## 2.4 Division Rule

If a procedure produces each outcome exactly `d` times (uniformly), then the number of distinct outcomes is `(number of procedure results) / d`.

**Example.** Seat 4 people around a circular table where rotations are considered identical. Linear seatings: `4! = 24`. Each circular arrangement corresponds to exactly 4 linear ones (4 rotations). So `24/4 = 6 = 3!`. General: **`(n-1)!`**.

**Example.** Arrangements of the letters in `AAB`: label the A's `A1, A2` -> `3! = 6`. Each real arrangement is counted `2!` times (swapping labeled A's). Answer `6/2 = 3` (`AAB, ABA, BAA`).

**Mental model:** *"Label things to make them distinct, count, then divide by the number of ways to relabel."* This is the origin of `C(n,k) = n!/(k!(n-k)!)` and multinomials.

## 2.5 Putting the rules together

Most real problems use all four:

> *How many 5-card poker hands are full houses (three of one rank, two of another)?*

1. Choose rank for the triple: 13.
2. Choose 3 of the 4 suits for it: `C(4,3) = 4`.
3. Choose a different rank for the pair: 12.
4. Choose 2 of the 4 suits: `C(4,2) = 6`.
5. Product: `13·4·12·6 = 3744`. Out of `C(52,5) = 2,598,960` hands.

Notice we did **not** divide by anything: the pair and triple are *distinguishable roles* (the triple rank vs. the pair rank), so no symmetry is present. Contrast with **two pair**: choosing ranks `{J, 5}` for the two pairs is unordered, so use `C(13,2)` not `13·12`.

## 2.6 Common traps

- **Distinguishing roles vs. unordered selection.** If the two groups play different roles (triple vs pair), ordered choice (`13·12`). If they're interchangeable (two pairs), unordered (`C(13,2)`).
- **Overlapping cases in "either/or".** Use inclusion-exclusion (Section 7).
- **Choosing then arranging, vs arranging then choosing:** both fine if the bijection holds.
- **Forgetting the zero / empty case.** Is the empty set allowed? Is 0 a valid digit in the leading position?

---

# 3. Permutations and Combinations

## 3.1 Factorial

`n! = n·(n-1)·...·2·1`, with `0! = 1`.

**Why `0! = 1`?** There is exactly one way to arrange zero objects: do nothing. It also makes `C(n,0) = C(n,n) = 1` and the recurrence `n! = n·(n-1)!` hold down to `1! = 1·0!`.

**Growth:** `10! = 3,628,800`, `20! ≈ 2.4×10^18` (fits in 64-bit signed ints barely: `20!` yes, `21!` overflows). `n!` grows faster than any exponential. This is why brute-force over permutations is feasible only up to `n ≈ 10-12`.

**Stirling's approximation:** `n! ≈ √(2πn)·(n/e)^n`. Useful: `log2(n!) ≈ n·log2(n) - 1.443·n`. This gives the sorting lower bound (Section 17).

## 3.2 Permutations (arrangements, order matters)

**Permutations of n distinct objects:** `n!`.
*Derivation:* n choices for position 1, n-1 for position 2, etc. (product rule).

**k-permutations of n (ordered selection without repetition):**

```
P(n,k) = n · (n-1) · ... · (n-k+1) = n! / (n-k)!
```

*Derivation:* fill k slots in order; n options, then n-1, ... Equivalently, injective functions from a k-set to an n-set.

**Example.** Gold/silver/bronze among 8 runners: `P(8,3) = 8·7·6 = 336`.

## 3.3 Combinations (selections, order doesn't matter)

**`C(n,k) = "n choose k"`** = number of k-element **subsets** of an n-element set.

```
C(n,k) = n! / (k! · (n-k)!)
```

**Derivation by the division rule:** Count ordered selections `P(n,k)`. Each unordered subset has been counted `k!` times (all its orderings). So `C(n,k) = P(n,k)/k!`.

**Properties:**
- `C(n,0) = C(n,n) = 1`
- `C(n,1) = n`
- **Symmetry:** `C(n,k) = C(n,n-k)` (choosing the k to keep = choosing the n-k to discard).
- `C(n,k) = 0` if `k > n` or `k < 0` (by convention).
- **Pascal's rule:** `C(n,k) = C(n-1,k-1) + C(n-1,k)` (Section 5).
- Sum over k: `Σ_k C(n,k) = 2^n` (every subset has some size).

**Computing safely:** never compute `n!` then divide, since overflow occurs fast. Use the multiplicative formula:

```python
def C(n, k):
    if k < 0 or k > n: return 0
    k = min(k, n - k)
    res = 1
    for i in range(1, k + 1):
        res = res * (n - k + i) // i   # stays an integer at every step
    return res
```

Why integer at each step? After step `i`, `res = C(n-k+i, i)`, which is an integer.

## 3.4 Arrangements with identical objects (permutations of a multiset)

Letters of `MISSISSIPPI`: M×1, I×4, S×4, P×2, total 11.

```
11! / (1! · 4! · 4! · 2!) = 34,650
```

**Reasoning:** label all identical letters to make them distinct: `11!` arrangements. Each real arrangement is counted `4!·4!·2!` times (permuting the labels within each letter group). Divide.

**Alternative (choose positions):** choose positions for the I's: `C(11,4)`; then for the S's among remaining 7: `C(7,4)`; for the P's among remaining 3: `C(3,2)`; M gets the last 1. Product `= C(11,4)·C(7,4)·C(3,2)·C(1,1) = 330·35·3·1 = 34,650`. Same answer. This is the **multinomial coefficient** (Section 4.4).

## 3.5 Circular permutations

- Distinct objects, rotations equivalent: `(n-1)!` (fix one object to break the symmetry).
- If reflections are also equivalent (bracelets/necklaces of **distinct** beads, n >= 3): `(n-1)!/2`.
- If beads can repeat in color, use Burnside (Section 12).

## 3.6 Permutations with restrictions

**Adjacent objects ("glue" technique):** *Arrange n people so that A and B are adjacent.* Glue A and B into one block: `(n-1)!` arrangements of blocks, times 2 internal orders: `2·(n-1)!`.

**Non-adjacent objects (gap technique):** *Arrange so that A and B are NOT adjacent.* Complement: `n! - 2·(n-1)!`. Or **gap method**: arrange the other `n-2` people: `(n-2)!`. They create `n-1` gaps. Place A and B into two different gaps (ordered): `P(n-1, 2) = (n-1)(n-2)`. Total: `(n-2)!·(n-1)(n-2)`. Check with n=4: `2!·3·2 = 12`; complement: `24 - 2·6 = 12`. ✓

**Fixed positions / forbidden positions:** use the product rule on the constrained positions first, or inclusion-exclusion (derangements, Section 7).

**Relative order constraint:** *In how many permutations of n elements does A appear before B?* By symmetry (swap A and B is a bijection), exactly half: `n!/2`. More generally, for a chosen subset of k elements required to appear in a specified relative order: `n!/k!`.

## 3.7 Combinations with restrictions

- **Must include specific elements:** fix them, choose the rest: `C(n-j, k-j)` if j specific elements must be in.
- **Must exclude:** `C(n-j, k)`.
- **At least one of a group:** complement: `C(n,k) - C(n-g,k)` where g is group size.
- **Selecting from several groups:** *choose a committee of 5 from 6 men and 4 women with at least 2 women:* sum rule over number of women `w = 2,3,4`: `Σ C(4,w)·C(6,5-w)`. Or complement.

## 3.8 Distribution problems (a preview)

Putting `n` distinguishable balls into `m` distinguishable boxes (no limits): `m^n`. Putting `n` **identical** balls into `m` distinguishable boxes: `C(n+m-1, m-1)` (Section 4.2). These two cases are the most commonly confused: ask "are the balls distinguishable?"

---

# 4. Counting with Repetition: Multisets, Stars and Bars, Multinomials

## 4.1 Ordered selection with repetition

Choose k items in order from n types, repetition allowed: `n^k`. (Strings of length k over an n-letter alphabet.)

## 4.2 Unordered selection with repetition (multisets) - Stars and Bars

**Question:** How many multisets of size `k` can be formed from `n` types? Equivalently: how many solutions in **non-negative integers** to

```
x_1 + x_2 + ... + x_n = k
```

**Answer:** `C(k + n - 1, n - 1) = C(k + n - 1, k)`.

**Proof (the bijection):** Represent a solution as `k` stars (`*`) separated by `n-1` bars (`|`). The bars divide the stars into `n` groups; group `i` has `x_i` stars.

```
x = (2, 0, 3)  with k = 5, n = 3   ->   * * | | * * *
```

A string of `k + n - 1` symbols is determined by choosing which `n-1` positions hold bars (or which `k` hold stars): `C(k+n-1, n-1)`. The correspondence solution ↔ string is a bijection. ∎

**Examples:**
- Ways to distribute 10 identical candies among 4 children: `C(13,3) = 286`.
- Number of monomials of degree exactly `d` in `n` variables: `C(d+n-1, n-1)`.
- Number of ways to choose 6 donuts from 4 kinds: `C(9,3) = 84`.

## 4.3 Stars and bars with variations

**(a) Positive integers** (`x_i ≥ 1`): first give each variable 1 (use up `n`), then distribute the rest: `C(k-1, n-1)`. (Compositions of k into n parts.)

**(b) Lower bounds** (`x_i ≥ a_i`): substitute `y_i = x_i - a_i ≥ 0`, so `Σ y_i = k - Σ a_i`. Apply the basic formula.

**(c) Upper bounds** (`x_i ≤ u_i`): use **inclusion-exclusion** (Section 7): count all solutions, subtract those violating at least one bound (set `x_i ≥ u_i + 1` and shift).

*Example:* `x1+x2+x3 = 10`, each `0 ≤ x_i ≤ 4`.
- Total: `C(12,2) = 66`.
- Violate `x_i ≥ 5` for one specific i: set `y = x_i - 5`, sum becomes 5: `C(7,2) = 21`; three choices of i: `63`.
- Violate two at once: `x_i ≥ 5, x_j ≥ 5`: sum becomes 0: `C(2,2) = 1`; `C(3,2) = 3` pairs: `3`.
- Violate three: sum -5 <0: 0.
- Answer: `66 - 63 + 3 - 0 = 6`.
(Check: the solutions are permutations of `(4,4,2)` (3) and `(4,3,3)` (3) = 6. ✓)

**(d) Inequality** `x_1+...+x_n ≤ k`: add a slack variable `x_{n+1} ≥ 0` to make equality: `C(k+n, n)`.

**(e) Compositions of k (any number of parts, all positive):** `2^(k-1)` (each of the `k-1` gaps between `k` unit stars either has a bar or not).

## 4.4 Multinomial coefficients

**Number of ways to split `n` distinguishable items into labeled groups of sizes `k_1, ..., k_m` (with `Σk_i = n`):**

```
        n!
 ----------------- = C(n; k_1,...,k_m)
 k_1! k_2! ... k_m!
```

**Derivation:** choose group 1: `C(n,k_1)`; group 2 from the remaining: `C(n-k_1, k_2)`; ... multiply; the factorials telescope.

**Three equivalent interpretations (all the same number!):**
1. Arrangements of a multiset with `k_i` copies of type `i`.
2. Ways to partition `n` labeled items into `m` labeled groups with specified sizes.
3. Coefficient of `x_1^{k_1}...x_m^{k_m}` in `(x_1 + ... + x_m)^n` (the **multinomial theorem**).

**If groups are unlabeled and some have equal sizes**, divide additionally by the factorial of the multiplicity of each repeated size. *Example:* split 6 people into 3 unlabeled pairs: `6!/(2!2!2!)/3! = 90/6 = 15`. Also `(2n-1)!! = 1·3·5·...(2n-1)` pairings of `2n` objects: here `5!! = 15` ✓.

## 4.5 Distributing distinguishable objects into boxes

| Setting | Count |
|---|---|
| n distinguishable balls, m distinguishable boxes, any | `m^n` |
| ... each box at most one ball (injective) | `P(m,n)` |
| ... each box at least one ball (surjective) | `m!·S(n,m)` |
| n identical balls, m distinguishable boxes, any | `C(n+m-1, m-1)` |
| ... each box at least one | `C(n-1, m-1)` |
| ... each box at most one | `C(m,n)` |

## 4.6 The Twelvefold Way (the master table)

Place `n` balls into `m` boxes. Classify by: are balls distinguishable? are boxes distinguishable? what constraint (none / injective / surjective)?

| Balls | Boxes | Any | Injective (≤1 per box) | Surjective (≥1 per box) |
|---|---|---|---|---|
| Distinct | Distinct | `m^n` | `m!/(m-n)!` | `m!·S(n,m)` |
| Identical | Distinct | `C(n+m-1, n)` | `C(m,n)` | `C(n-1, m-1)` |
| Distinct | Identical | `Σ_{k≤m} S(n,k)` | `1` if `n≤m` else `0` | `S(n,m)` |
| Identical | Identical | `p_{≤m}(n)` (partitions of n into ≤ m parts) | `1` if `n≤m` else `0` | `p_m(n)` (partitions into exactly m parts) |

**How to use:** whenever a problem sounds like "assign / distribute / group / partition," identify its cell. Stirling numbers `S(n,k)` and partition numbers `p(n)` are defined in Section 10.

---

# 5. Binomial Coefficients: Identities and Proofs

Binomial coefficients are the "atoms" of counting. You should be able to prove every identity in **two ways**: algebraically and combinatorially. The combinatorial way is usually shorter and much more insightful.

## 5.1 Pascal's rule and the triangle

```
C(n,k) = C(n-1,k-1) + C(n-1,k)
```

**Combinatorial proof:** Count `k`-subsets of `{1..n}`. Those **containing** element `n`: choose the other `k-1` from `n-1`: `C(n-1,k-1)`. Those **not containing** `n`: choose all `k` from `n-1`: `C(n-1,k)`. Sum rule. ∎

```
n=0:               1
n=1:             1   1
n=2:           1   2   1
n=3:         1   3   3   1
n=4:       1   4   6   4   1
n=5:     1   5  10  10   5   1
```

*This is also a DP recurrence*: you can compute all `C(n,k)` for `n ≤ N` in `O(N^2)` with additions only (no division, great for modular arithmetic with composite modulus).

**Pattern "include/exclude the last element"** is *the* fundamental recursive decomposition for subsets and it appears in knapsack, subset-sum, and so on.

## 5.2 Binomial theorem

```
(x + y)^n = Σ_{k=0}^{n} C(n,k) x^k y^{n-k}
```

**Why:** expand the product of `n` factors `(x+y)`. From each factor pick `x` or `y`. The term `x^k y^{n-k}` arises whenever exactly `k` factors contributed `x`: choose which `k`: `C(n,k)`. ∎

**Consequences (set special values):**
- `x=y=1`: `Σ C(n,k) = 2^n` (total subsets).
- `x=1, y=-1`: `Σ (-1)^k C(n,k) = 0` for `n≥1` (equal number of even and odd subsets).
- `x=y=1` after differentiating: `Σ k·C(n,k) = n·2^{n-1}` (see 5.5).

## 5.3 Key identities (with combinatorial proofs)

| Identity | Combinatorial proof idea |
|---|---|
| `C(n,k) = C(n,n-k)` | Choose the kept ones = choose the discarded ones |
| `k·C(n,k) = n·C(n-1,k-1)` | Count (committee, chair) pairs: choose committee then chair, or choose chair then rest. **Absorption identity.** |
| `Σ_k C(n,k) = 2^n` | Every subset has some size |
| `Σ_k (-1)^k C(n,k) = 0` | Sign-reversing involution: toggle element 1 |
| **Hockey stick:** `Σ_{i=k}^{n} C(i,k) = C(n+1,k+1)` | Classify (k+1)-subsets of `{1..n+1}` by their largest element `i+1` |
| **Vandermonde:** `Σ_j C(m,j)·C(n,k-j) = C(m+n,k)` | Choose k people from m men and n women, classify by number of men `j` |
| `Σ_k C(n,k)^2 = C(2n,n)` | Vandermonde with `m=n, k=n`, using `C(n,j)=C(n,n-j)` |
| `Σ_{k} k·C(n,k) = n·2^{n-1}` | Count (subset, distinguished member) pairs two ways |
| `C(n,m)·C(m,k) = C(n,k)·C(n-k,m-k)` | Choose a committee of m then a sub-committee of k, vs. subcommittee first |
| `Σ_{j=0}^{m} C(n+j, j) = C(n+m+1, m)` | Parallel summation (hockey stick variant) |

**Hockey stick detail.** Let `S` be the (k+1)-subsets of `{1,...,n+1}`. Group by the maximum element `m+1` (where `m` ranges `k..n`): the rest, `k` elements, are chosen from `{1..m}`: `C(m,k)`. Summing over `m`: `Σ_{m=k}^{n} C(m,k) = C(n+1,k+1)`.

**Vandermonde detail:** choose `k` people from a group of `m` men and `n` women: `C(m+n,k)` ways. Classify each choice by the number `j` of men selected: `C(m,j)` ways to pick the men and `C(n,k-j)` to pick the women. Summing over `j` (sum rule) gives the left side. (A lattice-path proof also works.)

## 5.4 Lattice paths

The number of monotone paths (right/up steps) from `(0,0)` to `(a,b)` is `C(a+b, a)`: a path is a string of `a` R's and `b` U's.

**Paths with obstacles / forbidden points:** inclusion-exclusion or DP over the grid. DP: `f[i][j] = f[i-1][j] + f[i][j-1]` (Pascal again!).

**Paths that must pass through a point `P`:** `paths(start->P) · paths(P->end)` (product rule).

**Paths not crossing the diagonal (ballot / Catalan):** see Section 10.1; uses the **reflection principle**.

## 5.5 Differentiation trick (generating-function style)

`(1+x)^n = Σ C(n,k) x^k`. Differentiate both sides: `n(1+x)^{n-1} = Σ k·C(n,k) x^{k-1}`. Put `x=1`: `Σ k·C(n,k) = n·2^{n-1}`. Differentiating = "mark one element."

## 5.6 Parity and divisibility facts (useful in CS)

- **Lucas' theorem:** for prime `p`, write `n = Σ n_i p^i`, `k = Σ k_i p^i` in base p. Then `C(n,k) ≡ Π C(n_i, k_i) (mod p)`. In particular, `C(n,k)` is **odd iff** the binary digits of `k` are a subset of those of `n` (`k & n == k`). This gives the **Sierpinski triangle** when you shade odd entries of Pascal's triangle.
- `C(p,k) ≡ 0 (mod p)` for `0<k<p`, hence `(x+y)^p ≡ x^p + y^p (mod p)`.
- Kummer's theorem: the power of prime `p` dividing `C(n,k)` equals the number of carries when adding `k` and `n-k` in base `p`.

## 5.7 Asymptotics and bounds

- `C(n,k) ≤ (en/k)^k` and `C(n,k) ≥ (n/k)^k`.
- Central binomial: `C(2n,n) ≈ 4^n / √(πn)`.
- Entropy bound: `Σ_{i ≤ αn} C(n,i) ≤ 2^{n·H(α)}` for `α ≤ 1/2`, with `H(α) = -α log2 α - (1-α) log2(1-α)`. Fundamental in coding theory and information theory.
- `C(n,k)` is maximized at `k = ⌊n/2⌋` (unimodal, symmetric).

---

# 6. The Pigeonhole Principle

## 6.1 Statement

**Basic:** If `n+1` (or more) objects are placed into `n` boxes, some box contains at least 2 objects.

**Generalized:** If `N` objects are placed into `k` boxes, some box contains at least `⌈N/k⌉` objects.

**Proof:** Suppose every box had at most `⌈N/k⌉ - 1 < N/k` objects. Total `< k·(N/k) = N`, contradiction. ∎

**Infinite version:** if infinitely many objects go into finitely many boxes, some box contains infinitely many.

**Mental model:** *Pigeonhole is an existence tool, not a counting tool.* It tells you that something *must* happen, without telling you which.

## 6.2 How to apply it (the "find the pigeons and holes" recipe)

1. Decide what the **pigeons** are (objects you have a lot of).
2. Decide what the **holes** are (categories; the design step - the cleverness is here).
3. Show #pigeons > #holes (or use the generalized form).
4. Conclude two pigeons share a hole, and translate what "sharing a hole" implies.

## 6.3 Classic examples

1. **Birthday sharing among 367 people:** 367 pigeons, 366 possible birthdays -> two share.
2. **Hand shakes:** In any group of `n ≥ 2` people, two have the same number of acquaintances within the group. *Holes:* degree values `0..n-1`. But degrees 0 and `n-1` cannot coexist (someone knows everybody vs. someone knows nobody), so only `n-1` actual values for `n` people.
3. **Subset sums / divisibility:** Among any `n` integers, some non-empty **consecutive block** has sum divisible by `n`. *Proof:* consider prefix sums `s_0=0, s_1, ..., s_n` - that's `n+1` values mod `n`, only `n` residues. Two coincide: `s_j ≡ s_i`, so `a_{i+1}+...+a_j ≡ 0 mod n`. **This prefix-sum-mod trick appears constantly in algorithm design** (counting subarrays with sum divisible by k, etc.).
4. **Hash collisions:** inserting `m > table size` keys into a hash table guarantees a collision. More generally, any function from a large set to a small set can't be injective. **Therefore no lossless compressor can shrink *every* input**: there are `2^n` files of length n but only `2^n - 1` shorter files.
5. **Points in a square:** Place 5 points in a unit square: two are within distance `√2/2`. *Holes:* four quadrant squares of side 1/2 (diameter `√2/2`).
6. **Erdős–Szekeres theorem:** Any sequence of `rs + 1` distinct numbers contains an increasing subsequence of length `r+1` or a decreasing subsequence of length `s+1`. *Proof idea:* assign each element the pair (length of longest increasing subsequence ending there, length of longest decreasing subsequence ending there). Distinct elements get distinct pairs. If all pairs were within `[1..r]×[1..s]`, there'd be only `rs` pairs for `rs+1` elements.
7. **Friends/strangers (Ramsey `R(3,3)=6`):** among 6 people, there are 3 mutual friends or 3 mutual strangers. Pick a person `v`: 5 others, so ≥3 are friends of `v` or ≥3 are strangers (pigeonhole). Case analysis finishes it.

## 6.4 Pigeonhole in CS

- Proving impossibility of universal compression.
- Cycle detection: a deterministic process on a finite state space must repeat a state (basis for Floyd's/Brent's cycle detection; in PRNG periods; in the **pumping lemma** for regular languages: a DFA with `p` states reading a string of length ≥ `p` visits some state twice).
- Birthday-bound collisions in hashing/cryptography (Section 13).
- Lower bounds (e.g., "any comparison sort needs ≥ `log2(n!)` comparisons": leaves ≥ outcomes).

---

# 7. Inclusion-Exclusion

## 7.1 The problem

The sum rule requires disjoint sets. When sets overlap, summing sizes counts overlaps multiple times.

## 7.2 Two and three sets

```
|A ∪ B|       = |A| + |B| - |A ∩ B|
|A ∪ B ∪ C|   = |A| + |B| + |C| - |A∩B| - |A∩C| - |B∩C| + |A∩B∩C|
```

**Why it works for 3 sets:** an element in exactly two of the sets (say A and B) is counted `1+1` in the singles, `-1` in the pairs: net `1`. An element in all three: `3 - 3 + 1 = 1`. In general, an element lying in exactly `m ≥ 1` sets contributes `Σ_{j=1}^{m} (-1)^{j+1} C(m,j) = 1`, by the binomial identity `Σ (-1)^j C(m,j) = 0`.

## 7.3 General formula

```
| A_1 ∪ ... ∪ A_n | = Σ_{∅≠S⊆[n]} (-1)^{|S|+1} | ∩_{i∈S} A_i |
```

**Complement form (most useful in practice):** the number of elements in the universe having **none** of the properties `P_1..P_n`:

```
N(none) = Σ_{S⊆[n]} (-1)^{|S|} N(all properties in S hold)
```

where `N(∅) = |U|`.

**Recipe:**
1. Define the "bad" properties `P_i` (the things you want to avoid).
2. For each subset `S` of properties, compute `N(S)` = number of objects violating *at least* all of `S` (the others may or may not be violated). Usually by symmetry this depends only on `|S|`.
3. Sum with alternating signs: `Σ_j (-1)^j · C(n,j) · N_j`.

## 7.4 Classic applications

### (a) Derangements (no fixed points)

Permutations of `[n]` with `π(i) ≠ i` for all `i`. Let `P_i`: "`π(i) = i`". `N(S) = (n-|S|)!`.

```
D_n = Σ_{j=0}^{n} (-1)^j C(n,j) (n-j)!  =  n! Σ_{j=0}^{n} (-1)^j / j!
```

- `D_n ≈ n!/e` (nearest integer to `n!/e` for `n≥1`).
- Sequence: `D_0..D_8 = 1, 0, 1, 2, 9, 44, 265, 1854, 14833`.
- Recurrences: `D_n = (n-1)(D_{n-1} + D_{n-2})` and `D_n = n·D_{n-1} + (-1)^n`.
- Probability a random permutation is a derangement → `1/e ≈ 0.3679`. ("Hat check problem": the chance nobody gets own hat is about 37%, regardless of n.)
- **Partial derangements:** permutations with exactly `k` fixed points: `C(n,k)·D_{n-k}`.

### (b) Surjections

Functions `[n] -> [m]` that are onto. `P_i`: "element `i` of the codomain is missed". `N(S) = (m-|S|)^n`.

```
Surj(n,m) = Σ_{j=0}^{m} (-1)^j C(m,j) (m-j)^n  = m! · S(n,m)
```

Application: number of ways to assign `n` tasks to `m` workers so every worker has ≥1 task.

### (c) Euler's totient

`φ(N)` = count of `1 ≤ x ≤ N` coprime to `N`. With prime factors `p_1..p_r`, let `P_i`: "`p_i | x`". `N(S) = N/Π_{i∈S} p_i`.

```
φ(N) = Σ_S (-1)^{|S|} N / Π_{i∈S} p_i = N · Π_{i}(1 - 1/p_i)
```

*Example:* `φ(12) = 12·(1-1/2)(1-1/3) = 4` (1, 5, 7, 11).

### (d) Counting integers ≤ N divisible by at least one of given numbers

`#{x ≤ N : some a_i | x} = Σ_{∅≠S} (-1)^{|S|+1} ⌊N / lcm(S)⌋`. With `n` numbers, there are `2^n - 1` terms: feasible for `n ≤ ~20` via bitmask enumeration. **A very common competitive-programming pattern.**

### (e) Bounded stars-and-bars

Done in 4.3(c).

### (f) Strings avoiding patterns / forbidden positions

*Arrange 3 couples in a row so no couple sits together.* `P_i`: couple `i` adjacent. `N(S)`: glue `|S|` couples: `(6-|S|)!·2^{|S|}`.
`720 - 3·(120·2) + 3·(24·4) - 1·(6·8) = 720 - 720 + 288 - 48 = 240`.

### (g) Rook polynomials / permutations with forbidden positions

Number of permutations avoiding a set of forbidden `(i, π(i))` cells: `Σ_j (-1)^j r_j (n-j)!`, where `r_j` = number of ways to place `j` non-attacking rooks on the forbidden cells.

## 7.5 Bonferroni inequalities

Truncating inclusion-exclusion after an **odd** number of terms gives an **upper bound**; after an **even** number, a **lower bound**. E.g. `P(∪A_i) ≤ Σ P(A_i)` (the **union bound**; ubiquitous in randomized-algorithm analysis) and `P(∪A_i) ≥ Σ P(A_i) - Σ P(A_i∩A_j)`.

## 7.6 Möbius inversion (the general principle)

Inclusion-exclusion is a special case of **Möbius inversion on a poset**. On the divisor lattice: if `g(n) = Σ_{d|n} f(d)` then `f(n) = Σ_{d|n} μ(n/d) g(d)` where `μ` is the Möbius function:
- `μ(1) = 1`
- `μ(n) = (-1)^r` if `n` is a product of `r` distinct primes
- `μ(n) = 0` if `n` has a squared prime factor.

*CS uses:* counting coprime pairs `(a,b)` with `a,b ≤ N`: `Σ_{d=1}^{N} μ(d)·⌊N/d⌋^2`. Also **subset-sum / zeta transforms** over subset lattices (SOS DP, Section 15.7): the "zeta transform" computes `g(S) = Σ_{T⊆S} f(T)` and the "Möbius transform" inverts it (that's inclusion-exclusion on subsets).

## 7.7 Complexity note

Naive inclusion-exclusion costs `O(2^n)` terms. Whenever `N(S)` depends only on `|S|`, collapse to `O(n)` terms using `C(n,j)`. For `N(S)` depending on the *combination* of features, use bitmask DP or SOS DP.

---

# 8. Recurrence Relations

## 8.1 The idea

A **recurrence** expresses `a_n` in terms of earlier terms. To count objects of size `n` recursively:

1. Pick a **canonical decomposition** of a size-`n` object: look at its last/first element, its largest part, its root, etc.
2. Show each object arises from **exactly one** smaller object plus a small amount of extra data (bijection again!).
3. Write: `a_n = Σ (ways of the extra data) × (smaller counts)`.
4. State **base cases** carefully.

## 8.2 Standard examples

**Fibonacci / tilings.** Tile a `1×n` strip with `1×1` squares and `1×2` dominoes. Look at the last tile: square -> remaining `n-1`; domino -> remaining `n-2`. So `T_n = T_{n-1} + T_{n-2}`, `T_0 = 1, T_1 = 1`.
Same recurrence counts: binary strings of length `n` with no two consecutive 1s (`F_{n+2}`), compositions of `n` into 1s and 2s, ways to climb `n` stairs taking 1 or 2 steps.

**Tower of Hanoi.** `H_n = 2H_{n-1} + 1`, `H_0 = 0`, so `H_n = 2^n - 1`.

**Binary strings of length `n` with no two consecutive 0s:** look at the end. If the string ends in `1`, the first `n-1` symbols form any valid string (`a_{n-1}` ways). If it ends in `0`, the previous symbol must be `1`, and the first `n-2` symbols form any valid string (`a_{n-2}` ways). So `a_n = a_{n-1} + a_{n-2}`, with `a_0 = 1, a_1 = 2`: Fibonacci again.

**Number of regions of the plane cut by `n` lines in general position:** the `n`-th line crosses `n-1` previous lines, creating `n` new regions: `R_n = R_{n-1} + n`, `R_n = 1 + n(n+1)/2`.

**Derangements:** `D_n = (n-1)(D_{n-1} + D_{n-2})`. *Reasoning:* element `n` goes to position `i ≠ n` (`n-1` choices). Either element `i` goes to position `n` (swap; the rest is a derangement of `n-2`: `D_{n-2}`), or it doesn't (then treat position `n` as "forbidden" for element `i`, equivalent to a derangement of `n-1`: `D_{n-1}`).

**Counting binary trees:** root splits `n-1` remaining nodes into left and right subtrees of sizes `i` and `n-1-i`: `C_n = Σ_{i=0}^{n-1} C_i C_{n-1-i}` (Catalan).

## 8.3 Solving linear recurrences with constant coefficients

**Homogeneous:** `a_n = c_1 a_{n-1} + c_2 a_{n-2} + ... + c_k a_{n-k}`.

**Method (characteristic equation):**
1. Try `a_n = r^n`. Substituting gives `r^k = c_1 r^{k-1} + ... + c_k`.
2. Find roots `r_1, ..., r_k`.
3. If all roots are **distinct**: `a_n = α_1 r_1^n + ... + α_k r_k^n`.
4. If root `r` has **multiplicity** `m`: it contributes `(β_0 + β_1 n + ... + β_{m-1} n^{m-1}) r^n`.
5. Solve for constants using initial conditions.

**Fibonacci:** `r^2 = r + 1` -> `r = (1 ± √5)/2 = φ, ψ`. With `F_0 = 0, F_1 = 1`: **Binet's formula** `F_n = (φ^n - ψ^n)/√5`. Since `|ψ|<1`, `F_n ≈ φ^n/√5`: exponential growth with ratio `φ ≈ 1.618`.

**Non-homogeneous:** `a_n = (homogeneous) + g(n)`. Find a particular solution of the same *form* as `g(n)` (polynomial, exponential...), add it to the homogeneous solution, then match initial conditions. If `g(n)` resembles a homogeneous solution, multiply the guess by `n`.

*Example:* `H_n = 2H_{n-1} + 1`. Try constant `c`: `c = 2c + 1 -> c = -1`. Homogeneous: `α·2^n`. `H_n = α 2^n - 1`; `H_0 = 0 -> α = 1`. ✓

## 8.4 Divide-and-conquer recurrences (CS-specific)

Typical shape: `T(n) = a·T(n/b) + f(n)`.

**Master theorem** (let `c* = log_b a`):
- If `f(n) = O(n^{c*-ε})`: `T(n) = Θ(n^{c*})`.
- If `f(n) = Θ(n^{c*} log^k n)`: `T(n) = Θ(n^{c*} log^{k+1} n)`.
- If `f(n) = Ω(n^{c*+ε})` and regularity holds: `T(n) = Θ(f(n))`.

Intuition: compare the work at the leaves (`n^{c*}`) with the work at the root (`f(n)`). The heavier end dominates; equal -> every level contributes equally, multiply by depth `log n`. (Merge sort: `a=b=2, f=n`: `Θ(n log n)`.) For unbalanced splits use the **recursion tree** or the **Akra-Bazzi** method.

## 8.5 Matrix form (key algorithmic trick)

A linear recurrence of order `k` is a matrix-vector multiplication. For Fibonacci:

```
[F_{n+1}]   [1 1]^n [F_1]
[F_n    ] = [1 0]   [F_0]
```

Matrix exponentiation by squaring computes `a_n` in `O(k^3 log n)`. Used for counting walks of length `n` in graphs, linear-recurrence DP with huge `n` (e.g. `10^18`), etc. (Section 15.6).

---

# 9. Generating Functions

## 9.1 The idea

Encode a sequence `a_0, a_1, a_2, ...` as a formal power series:

```
A(x) = a_0 + a_1 x + a_2 x^2 + ...
```

The variable `x` is a **bookkeeping device**: the exponent tracks size. We don't care about convergence (it's *formal*). The magic: **combinatorial operations become algebra.**

| Combinatorial operation | Algebra |
|---|---|
| Disjoint union (either A-structure or B-structure) | `A(x) + B(x)` |
| Pair (A-structure and B-structure), sizes add | `A(x)·B(x)` |
| Sequence of A-structures | `1/(1 - A(x))` |
| Choose a set of distinct A-structures (labeled via EGF) | `exp(A(x))` |
| Shift size by one (add an atom) | `x·A(x)` |
| Mark/pointing | `x·A'(x)` |

## 9.2 Basic building blocks

| Series | Counts |
|---|---|
| `1/(1-x) = Σ x^n` | one way to have size n (e.g., a run of n identical items) |
| `1/(1-x)^k = Σ C(n+k-1, k-1) x^n` | stars and bars: n into k non-negative parts |
| `(1+x)^n = Σ C(n,k) x^k` | choose a subset |
| `1/(1-x^2)` | only even sizes |
| `x/(1-x)` | at least 1 |
| `(1-x^{m+1})/(1-x) = 1+x+...+x^m` | between 0 and m of something |

## 9.3 Counting with generating functions (OGF)

**Principle:** each "type" of item contributes a factor describing how many of it you can take. Multiply the factors; the coefficient of `x^n` is the answer.

**Example 1 (stars and bars with caps):** Number of solutions to `x_1+x_2+x_3 = 10` with `0 ≤ x_i ≤ 4`: coefficient of `x^{10}` in `(1+x+x^2+x^3+x^4)^3 = ((1-x^5)/(1-x))^3 = (1 - 3x^5 + 3x^{10} - x^{15}) · Σ C(m+2,2)x^m`. Coefficient: `C(12,2) - 3·C(7,2) + 3·C(2,2) = 66 - 63 + 3 = 6`. (This reproduces inclusion-exclusion automatically.)

**Example 2 (change-making / coin counting):** Number of ways to make `n` cents with coins `{1,5,10,25}`: coefficient of `x^n` in
`1/((1-x)(1-x^5)(1-x^{10})(1-x^{25}))`. This is exactly the unbounded-knapsack counting DP:

```python
ways = [1] + [0]*n
for c in coins:
    for v in range(c, n+1):
        ways[v] += ways[v-c]   # multiplying by 1/(1 - x^c)
```

*Each DP loop multiplies the series by `1/(1-x^c)`.* This is why DP and generating functions are the same thing in two notations.

**Example 3 (integer partitions):** `p(n)` = ways to write `n` as an unordered sum of positive integers. `Σ p(n) x^n = Π_{k≥1} 1/(1 - x^k)`. First values: `p(0..10) = 1,1,2,3,5,7,11,15,22,30,42`.

**Example 4 (partitions into distinct parts):** `Π (1 + x^k)`. **Euler:** the number of partitions of `n` into distinct parts equals the number into odd parts (`Π 1/(1-x^{2k-1})`), because `Π(1+x^k) = Π (1-x^{2k})/(1-x^k) = Π 1/(1-x^{2k-1})`.

## 9.4 Solving recurrences with generating functions

**Fibonacci:** let `F(x) = Σ F_n x^n` with `F_0=0, F_1=1`. Multiply `F_n = F_{n-1}+F_{n-2}` (valid for `n ≥ 2`) by `x^n` and sum: `F(x) - x = x F(x) + x^2 F(x)`. So `F(x) = x / (1 - x - x^2)`. Partial fractions over the roots of `1 - x - x^2` yield Binet's formula.

**Recipe:** (1) multiply the recurrence by `x^n` and sum over valid `n`; (2) express sums via `A(x)`; (3) solve for `A(x)`; (4) expand (partial fractions or known series).

## 9.5 Catalan via generating function

`C(x) = 1 + x C(x)^2` (empty tree, or root with two subtrees). Solving the quadratic: `C(x) = (1 - √(1-4x))/(2x)`. Expanding gives `C_n = C(2n,n)/(n+1)`.

## 9.6 Exponential generating functions (EGF)

For **labeled** structures where order of combining matters: `A(x) = Σ a_n x^n/n!`.

- Product of EGFs counts ways to split a labeled set of size `n` into two parts and structure each: `C(n,k) a_k b_{n-k}` -> `A(x)B(x)`.
- Permutations: `Σ n! x^n/n! = 1/(1-x)`.
- Set partitions (Bell numbers): `B(x) = exp(e^x - 1)`.
- Derangements: `e^{-x}/(1-x)`. (Permutation = set of fixed points × derangement: `1/(1-x) = e^x · D(x)`.)
- Surjections onto `m` boxes: `(e^x - 1)^m`.
- Strings of length `n` over an alphabet where letter `a` appears an even number of times, etc.: product of `cosh(x)`, `e^x` ... factors.

**Rule of thumb:** OGF for *unlabeled* (or order-irrelevant "ordered by position") counts; EGF when you're **labeling distinct items** and combining by splitting the label set.

## 9.7 Algorithmic importance

- Multiplying GFs = **polynomial multiplication**, done in `O(n log n)` with FFT/NTT. Counting problems like "number of ways to pick sums" (convolutions) use this.
- Power series operations (inverse, log, exp) can be computed in `O(n log n)`; these underlie counting trees/graphs for large `n`.
- Linear recurrences ↔ rational GFs ↔ Berlekamp–Massey finds the recurrence from terms.

---

# 10. Famous Counting Sequences

## 10.1 Catalan numbers

`C_n = C(2n,n)/(n+1) = C(2n,n) - C(2n,n+1)`

`C_0..C_10 = 1, 1, 2, 5, 14, 42, 132, 429, 1430, 4862, 16796`.

**Recurrence:** `C_{n+1} = Σ_{i=0}^{n} C_i C_{n-i}`. Asymptotically `C_n ≈ 4^n / (n^{3/2} √π)`.

**It counts (memorize these, they all show up):**
1. **Balanced parentheses** with `n` pairs.
2. **Binary trees** with `n` nodes (distinct shapes).
3. **Full binary trees** with `n+1` leaves.
4. **Monotone lattice paths** from `(0,0)` to `(n,n)` staying weakly below the diagonal (**Dyck paths**).
5. **Triangulations** of a convex `(n+2)`-gon.
6. **Ways to fully parenthesize** a product of `n+1` factors (matrix chain order).
7. **Stack-sortable permutations** of `[n]` (permutations avoiding pattern 231).
8. **Non-crossing partitions** of `[n]`; non-crossing handshakes among `2n` people around a table.
9. **Mountain ranges / ballot sequences.**

**Derivation by the reflection principle** (Dyck paths): All paths with `n` up-steps and `n` down-steps: `C(2n,n)`. A path is **bad** if it ever touches the line `y = -1`. Reflect the portion of the path *before* the first touch across `y=-1`; this gives a bijection between bad paths and *all* paths from `(0,-2)` to `(2n,0)`, i.e., with `n-1` ups and `n+1` downs: `C(2n, n+1)`. Good = `C(2n,n) - C(2n,n+1) = C_n`. ∎

**Generalization (ballot problem):** In an election where A gets `a` votes and B gets `b < a`, the probability A is strictly ahead throughout counting is `(a-b)/(a+b)`.

**Why so many structures are Catalan:** they all satisfy `X_{n+1} = Σ X_i X_{n-i}` - "split at the first return / at the root."

## 10.2 Stirling numbers of the second kind `S(n,k)` (or `{n k}`)

Number of ways to partition an `n`-element set into exactly `k` **nonempty unlabeled** blocks.

**Recurrence:** `S(n,k) = k·S(n-1,k) + S(n-1,k-1)`.
*Proof:* element `n` either joins one of the `k` existing blocks of a partition of the other `n-1` into `k` blocks (`k` choices), or forms its own singleton block (the remaining `n-1` form `k-1` blocks).

**Boundary:** `S(0,0)=1`, `S(n,0)=0` for `n>0`, `S(n,1)=1`, `S(n,n)=1`, `S(n,2)=2^{n-1}-1`.

**Explicit:** `S(n,k) = (1/k!) Σ_{j=0}^{k} (-1)^{k-j} C(k,j) j^n` (inclusion-exclusion over surjections ÷ `k!` to unlabel).

**Table:**
```
n\k  1    2    3    4    5
1    1
2    1    1
3    1    3    1
4    1    7    6    1
5    1   15   25   10    1
```

**Connections:** `x^n = Σ_k S(n,k) · x(x-1)...(x-k+1)` (converts powers to falling factorials). Surjections `= k!·S(n,k)`.

## 10.3 Bell numbers `B_n`

Total number of partitions of an `n`-set: `B_n = Σ_k S(n,k)`.

`B_0..B_9 = 1, 1, 2, 5, 15, 52, 203, 877, 4140, 21147`.

**Bell triangle / recurrence:** `B_{n+1} = Σ_{k=0}^{n} C(n,k) B_k` (choose the elements sharing a block with element `n+1`).

CS appearances: ways to assign "equivalence classes" (union-find final states), number of restricted growth strings, number of distinct ways to group variables (register allocation as set partitions), rhyme schemes.

## 10.4 Stirling numbers of the first kind `c(n,k)` (unsigned)

Number of permutations of `[n]` with exactly `k` **cycles**.

**Recurrence:** `c(n,k) = (n-1)·c(n-1,k) + c(n-1,k-1)`.
*Proof:* insert element `n` into a permutation of `[n-1]`: either after any of the `n-1` elements within an existing cycle (`n-1` choices, same number of cycles), or as a fixed point (new cycle).

**Facts:** `Σ_k c(n,k) = n!`; `Σ_k c(n,k) x^k = x(x+1)...(x+n-1)` (rising factorial). `c(n,1) = (n-1)!`. `c(n,n-1) = C(n,2)`. Expected number of cycles of a random permutation is `H_n ≈ ln n`.

## 10.5 Integer partitions `p(n)`

Unordered ways to write `n` as sum of positive integers. Compute via DP (`O(n^2)` or `O(n√n)` with Euler's pentagonal number theorem):

```python
def partitions(n):
    p = [1] + [0]*n
    for part in range(1, n+1):        # allowed part sizes (unbounded knapsack)
        for s in range(part, n+1):
            p[s] += p[s-part]
    return p[n]
```

**Ferrers/Young diagrams** (rows = parts, as dots). Transposing gives a bijection: partitions of `n` with largest part `k` ↔ partitions of `n` with exactly `k` parts. Growth: `p(n) ~ exp(π√(2n/3)) / (4n√3)` (Hardy-Ramanujan): sub-exponential.

## 10.6 Compositions

Ordered sums. Compositions of `n`: `2^{n-1}`. With exactly `k` parts: `C(n-1,k-1)`. With parts restricted to {1,2}: Fibonacci.

## 10.7 Other must-know numbers

- **Fibonacci** `F_n`: tilings, no-consecutive-ones strings. `Σ_{k} C(n-k,k) = F_{n+1}` (diagonal sums of Pascal's triangle).
- **Derangements** `D_n` (Section 7).
- **Motzkin numbers** (paths allowing flat steps): `1,1,2,4,9,21,51`.
- **Narayana numbers**: refine Catalan by number of peaks: `N(n,k) = (1/n) C(n,k) C(n,k-1)`.
- **Eulerian numbers**: permutations with exactly `k` ascents.
- **Lah numbers**: partitions into ordered lists.
- **Number of labeled trees** (Cayley): `n^{n-2}` (Section 14).
- **Number of labeled graphs** on `n` vertices: `2^{C(n,2)}`.
- **Number of binary relations / functions / partial orders** etc.

---

# 11. Double Counting and Bijective Proofs

## 11.1 Double counting

**Principle:** count the same set of objects in two different ways; the results must be equal.

**Typical setup:** a bipartite incidence structure (rows × columns). Sum by rows = sum by columns.

**Handshake lemma:** `Σ_v deg(v) = 2|E|` (count (vertex, incident edge) pairs two ways). Corollary: the number of odd-degree vertices is even.

**Identity via double counting:** `k·C(n,k) = n·C(n-1,k-1)`: count pairs (committee of size k, chair). Left: choose committee, then chair. Right: choose chair, then fill the rest of the committee.

**Sum of subset sizes:** `Σ_S |S| = n·2^{n-1}`: count pairs (S, x∈S): each element is in half of all subsets.

**Averaging / probabilistic consequences:** if the average of something is `μ`, some object achieves `≥ μ` and some `≤ μ`. This is the **probabilistic method** in combinatorial dress (Section 13.8).

**Turán-type / Cauchy-Schwarz double counting:** counting paths of length 2 (cherries) `Σ_v C(deg v, 2)` in a graph forces dense graphs to contain 4-cycles (Kővári–Sós–Turán). Common in extremal combinatorics and in analysis of algorithms (counting triangles etc.).

## 11.2 Bijective proofs

**Principle:** prove `|A| = |B|` by constructing an explicit invertible map.

**Example: Number of subsets of `[n]` of size `k` equals the number of size `n-k`:** complement map `S -> [n]\S`.

**Example: Catalan:** bijection between Dyck paths and balanced parentheses: up = `(`, down = `)`.

**Example: Number of partitions of `n` into distinct parts = into odd parts (Glaisher's bijection):** merge equal odd parts repeatedly (each odd part `m` repeated `r` times becomes distinct parts `m·2^{i}` following the binary expansion of `r`).

**Why bijections matter for algorithms:** a bijection ⇒ an *encoding* (**ranking/unranking**). If you can map objects to `0..N-1` and back, you can enumerate, sample uniformly, store compactly, and hash them (Section 16).

## 11.3 Sign-reversing involutions

To prove `Σ_{x∈X} (-1)^{w(x)} = (some count)`: pair up elements of opposite sign through an involution `ι` (with `ι(ι(x)) = x`) except for fixed points. Remaining unpaired elements give the answer. This is the bijective version of inclusion-exclusion and cancellation proofs (e.g., `Σ(-1)^k C(n,k) = 0` by toggling element 1).

---

# 12. Symmetry: Burnside's Lemma and Pólya Counting

## 12.1 The problem

*How many distinct necklaces of 4 beads with 2 colors, where rotations are considered the same?*

Naive counting gives `2^4 = 16` colorings, but many are equivalent under rotation. We want the number of **equivalence classes (orbits)**.

## 12.2 Group actions (just the essentials)

A **group** `G` of transformations (e.g., rotations) **acts** on a set `X` (e.g., colorings). Two elements are equivalent if some `g ∈ G` maps one to the other. The equivalence classes are **orbits**. The set of elements fixed by `g` is `Fix(g) = {x : g·x = x}`.

## 12.3 Burnside's Lemma (Cauchy–Frobenius)

```
Number of orbits = (1/|G|) · Σ_{g ∈ G} |Fix(g)|
```

**Intuition:** each orbit of size `s` has `|G|/s` group elements fixing each of its points (orbit-stabilizer), so each orbit contributes exactly `|G|` to the double sum `Σ_x |Stab(x)| = Σ_g |Fix(g)|`. Divide by `|G|`: 1 per orbit.

**Recipe:**
1. List the symmetry group `G` (rotations, reflections...).
2. For each `g`, count objects unchanged by `g`. For colorings: `Fix(g) = k^{cycles(g)}`, where `cycles(g)` = number of cycles of the permutation `g` induces on positions (all positions in a cycle must share a color).
3. Average.

## 12.4 Worked example: 2-color necklaces with 4 beads (rotations only)

`G = {0°, 90°, 180°, 270°}` rotations of the 4 positions.

| Rotation | Cycle structure on positions | Cycles | Fixed colorings |
|---|---|---|---|
| 0° | (1)(2)(3)(4) | 4 | `2^4 = 16` |
| 90° | (1 2 3 4) | 1 | `2` |
| 180° | (1 3)(2 4) | 2 | `4` |
| 270° | (1 4 3 2) | 1 | `2` |

Orbits = `(16 + 2 + 4 + 2)/4 = 24/4 = 6`.

Direct check, by number of black beads: 0 (1 way), 1 (1), 2 (adjacent / opposite: 2), 3 (1), 4 (1) = 6 ✓.

**General formula (rotations only, `n` beads, `k` colors):**
`(1/n) Σ_{d | n} φ(d) · k^{n/d}`.

**With reflections too** (dihedral group, order `2n`): add the reflection fixed counts: for odd `n`, `n·k^{(n+1)/2}`; for even `n`, `(n/2)k^{n/2+1} + (n/2)k^{n/2}`. Divide the total by `2n`.

## 12.5 Pólya enumeration (with weights)

Replace `k^{cycles(g)}` by the **cycle index polynomial** `Z_G(x_1,...,x_n) = (1/|G|) Σ_g Π x_i^{c_i(g)}` and substitute `x_i = (r^i + b^i + ...)` to count orbits by number of colors used of each type.

## 12.6 CS applications

- Counting **non-isomorphic** objects (graphs, molecules, circuits), i.e., canonical forms.
- Counting distinct game boards under rotation/reflection (tic-tac-toe, Rubik's cube positions up to symmetry, chess puzzle boards).
- **Symmetry breaking** in SAT/CSP solvers: prune search by only exploring one representative per orbit (a direct consequence of orbit thinking).
- Counting distinct binary necklaces = Lyndon words; used in string algorithms (de Bruijn sequences).

---

# 13. Probability and Expected Value as Counting

## 13.1 Probability = counting (uniform case)

If all outcomes in a finite sample space `Ω` are equally likely, `P(E) = |E|/|Ω|`. So every counting skill applies directly.

Be sure the sample space is **uniform**. (Classic trap: two coins -> outcomes `HH, HT, TH, TT` are equally likely; `{two heads, one head, zero heads}` are not.) Make objects distinguishable to restore uniformity.

## 13.2 Linearity of expectation (the most powerful tool in this section)

For random variables `X_1..X_n` (**independent or not!**):

```
E[X_1 + ... + X_n] = E[X_1] + ... + E[X_n]
```

**Indicator technique:** to count how many "good events" occur, write `X = Σ I_j` where `I_j ∈ {0,1}` indicates event `j`. Then `E[X] = Σ P(event j)`. No need for independence or for understanding the full distribution.

**Examples:**

1. **Fixed points of a random permutation:** `I_i = [π(i) = i]`, `P = 1/n`. `E = n·(1/n) = 1` for every `n`.
2. **Cycles in a random permutation:** `E = H_n = 1 + 1/2 + ... + 1/n ≈ ln n`.
3. **Inversions in a random permutation:** `I_{ij} = [i<j, π(i) > π(j)]`, `P = 1/2`: `E = C(n,2)/2 = n(n-1)/4`. This is the average running time of insertion sort (up to `O(n)`).
4. **Randomized quicksort expected comparisons:** let `z_i < z_j` be elements ranked `i` and `j`. They're compared iff one of them is the *first pivot chosen* among `z_i..z_j`: probability `2/(j-i+1)`. `E = Σ_{i<j} 2/(j-i+1) = O(n log n)` (2n·H_n).
5. **Hash table with chaining:** `n` keys into `m` buckets uniformly. Expected number of colliding pairs: `C(n,2)/m`. Expected chain length: `n/m` (load factor).
6. **Records in a random sequence:** element `i` is a left-to-right maximum with probability `1/i`: `E[records] = H_n`.
7. **Max-cut / MAX-SAT approximation:** assign each variable randomly. Each clause of `k` distinct literals is satisfied with probability `1 - 2^{-k} ≥ 1/2`. Expected satisfied clauses ≥ half of all clauses -> a 1/2-approximation (derandomize by conditional expectations).

## 13.3 Variance and concentration (brief)

- `Var[X] = E[X^2] - E[X]^2`. For independent variables, variances add.
- **Markov:** `P(X ≥ a) ≤ E[X]/a` for `X ≥ 0`.
- **Chebyshev:** `P(|X-μ| ≥ t) ≤ Var(X)/t^2`.
- **Chernoff / Hoeffding:** exponentially small tail bounds for sums of independent bounded variables. These justify why randomized algorithms succeed with high probability.

## 13.4 The Birthday Problem

`m` possible values, `n` independent uniform samples. Probability all distinct:

```
P(no collision) = (m)(m-1)...(m-n+1) / m^n  =  Π_{i=0}^{n-1} (1 - i/m)  ≈  exp(-n(n-1)/(2m))
```

**Collision probability ≈ 50%** when `n ≈ 1.177·√m`. For `m=365`: `n=23`.

**Why it matters in CS:**
- **Hash tables:** collisions appear after about `√m` insertions, long before the table fills.
- **Cryptography (birthday attack):** a `b`-bit hash can be collision-attacked in about `2^{b/2}` work. This is why 128-bit hashes (MD5) are weak against collisions and why you want ≥ 256-bit hashes for 128-bit collision security.
- **UUID/random ID safety:** with 122 random bits (UUIDv4), you'd need ~`2^61` IDs for a 50% collision chance.
- **Randomized algorithms:** Pollard's rho factoring, meet-in-the-middle collision finding.

## 13.5 Coupon Collector

`n` coupon types, each draw uniform. Expected draws to see all: `n·H_n ≈ n ln n + 0.577n`.

*Derivation:* when you have `i` distinct coupons, the chance a draw is new is `(n-i)/n`; waiting time geometric with mean `n/(n-i)`. Sum over `i = 0..n-1` (linearity!): `n·(1/n + 1/(n-1) + ... + 1) = n·H_n`.

Appears in: load balancing, random testing coverage, how many random probes to touch all cache lines, how many random samples to cover all categories.

## 13.6 Balls and bins

Throw `n` balls into `n` bins randomly: the max load is `Θ(log n / log log n)` w.h.p. With the **power of two choices** (pick two bins, use the emptier one) the max load drops to `Θ(log log n)`: a dramatic exponential improvement, used in hashing schemes and load balancers.

## 13.7 Conditional probability and counting tricks

- `P(A|B) = |A∩B| / |B|` (restrict the universe to B).
- **Symmetry arguments:** "the probability that a random permutation has `A` before `B` is `1/2`."
- **Principle of deferred decisions:** reveal randomness only when needed.

## 13.8 The probabilistic method

To prove that an object with property `P` exists: choose randomly; show `P(P holds) > 0` (or that the expected count of "defects" < 1). Existence results without construction. Example: every graph with `m` edges has a bipartite subgraph with at least `m/2` edges (random 2-coloring cuts each edge with probability 1/2).

---

# 14. Counting in Graphs

## 14.1 Basic counts

- Labeled simple graphs on `n` vertices: `2^{C(n,2)}` (each potential edge in/out).
- Labeled graphs with exactly `m` edges: `C(C(n,2), m)`.
- Complete graph `K_n` has `C(n,2)` edges. Complete bipartite `K_{a,b}` has `ab` edges.
- Number of **unlabeled** graphs (up to isomorphism) is roughly `2^{C(n,2)}/n!`: counting orbits (Section 12), vastly smaller than the labeled count.
- Number of **tournaments** (orientations of `K_n`): `2^{C(n,2)}`.
- Number of **bipartite** labeled graphs with a fixed bipartition `(A, B)`: `2^{|A||B|}`.

## 14.2 Counting walks with adjacency matrices

Let `A` be the adjacency matrix of a graph. **`(A^k)_{ij}` = number of walks of length `k` from `i` to `j`.**

*Proof by induction:* `(A^{k+1})_{ij} = Σ_m (A^k)_{im} A_{mj}`: a walk of length `k+1` ends with a walk of length `k` to some `m` and then an edge `m→j` (sum rule over `m`, product rule within).

Consequences: `trace(A^3)/6` = number of triangles (undirected simple graph). Reachability within `k` steps. Counting paths of length up to `10^18` via fast matrix exponentiation. Boolean/semiring variants (min-plus) for shortest walks.

## 14.3 Cayley's formula (labeled trees)

The number of labeled trees on `n` vertices is **`n^{n-2}`**.

**Proof via Prüfer sequences (bijection):** each labeled tree ↔ a sequence of length `n-2` over `{1..n}`.
- *Encode:* repeat `n-2` times: remove the smallest-labeled leaf and record its neighbor.
- *Decode:* rebuild by repeatedly connecting the smallest vertex not present in the remaining sequence (and not yet used) to the next sequence element.
- Every vertex of degree `d` appears exactly `d-1` times in the sequence. So the number of trees with degree sequence `(d_1..d_n)` is the multinomial `(n-2)!/Π(d_i-1)!`.

Prüfer codes also give **uniform random tree generation** and compact tree encoding.

## 14.4 Matrix-Tree Theorem (Kirchhoff)

Number of spanning trees of a graph `G` = any cofactor of the Laplacian `L = D - A` (degree matrix minus adjacency). I.e., delete one row and column of `L`, take the determinant. Computed in `O(n^3)`. For `K_n` this yields `n^{n-2}` (consistent with Cayley). Used in network reliability, counting spanning structures, random spanning tree sampling.

## 14.5 Other graph counts

- **Rooted labeled trees:** `n^{n-1}`. **Rooted unlabeled** trees and unlabeled trees: no closed form (Otter's asymptotics).
- **Binary trees (shapes):** Catalan `C_n`.
- **Labeled forests, functional graphs:** the number of functions `[n]→[n]` is `n^n`; each is a set of cycles with trees hanging off (functional graph, relevant to Pollard's rho).
- **Perfect matchings of `K_{2n}`:** `(2n-1)!! = (2n)!/(2^n n!)`.
- **Perfect matchings of a bipartite graph = permanent** of its biadjacency matrix (Section 18 for hardness). For planar graphs: counted in polynomial time by Kasteleyn's FKT algorithm.
- **Hamiltonian cycles in `K_n`:** `(n-1)!/2`.
- **Eulerian circuits in a directed graph:** BEST theorem (determinant × product of `(deg-1)!`).
- **Number of independent sets / colorings:** chromatic polynomial `P(G,k)` = number of proper `k`-colorings; satisfies deletion-contraction `P(G,k) = P(G-e,k) - P(G/e,k)`. A path on `n` vertices: `k(k-1)^{n-1}`; a tree: same; `K_n`: `k(k-1)...(k-n+1)`; a cycle `C_n`: `(k-1)^n + (-1)^n (k-1)`.

## 14.6 Extremal / Ramsey flavor

- Max edges in a triangle-free graph on `n` vertices: `⌊n²/4⌋` (Mantel; Turán generalizes).
- Ramsey numbers `R(s,t)`: smallest `N` so every 2-coloring of `K_N`'s edges has a red `K_s` or blue `K_t`. `R(3,3) = 6`, `R(4,4) = 18`. Very hard in general; exponential lower bound by the probabilistic method.

---

# 15. Algorithmic Counting

This section converts everything above into **working techniques** for programs.

## 15.1 The "count, don't enumerate" principle

If the answer is a huge number, you never list objects. You count them with structure: DP over states, formulas with modular arithmetic, matrix powers, or inclusion-exclusion. **Enumeration is `O(answer)`; counting should be `O(poly(input))`.**

## 15.2 Modular arithmetic for large counts

Counts overflow 64-bit quickly. Contests and cryptographic settings ask for the answer **mod a prime `p`** (commonly `10^9+7` or `998244353`).

**Rules:**
- `(a+b) mod p`, `(a·b) mod p`, `(a-b) mod p` are safe: reduce every intermediate result. Watch negative results: `((a-b) % p + p) % p`.
- **Division** is multiplication by the **modular inverse**. For prime `p`: `a^{-1} ≡ a^{p-2} (mod p)` (**Fermat's little theorem**), computed by fast exponentiation. For general modulus use extended Euclid (inverse exists iff `gcd(a,m)=1`).

**Fast exponentiation** (`O(log e)`):
```python
def power(a, e, mod):
    result = 1
    a %= mod
    while e:
        if e & 1: result = result * a % mod
        a = a * a % mod
        e >>= 1
    return result
```

**Factorial/inverse-factorial precomputation** for many `C(n,k) mod p` queries in `O(1)` each after `O(N)` setup:

```python
MOD = 10**9 + 7
N = 10**6
fact = [1] * (N + 1)
for i in range(1, N + 1):
    fact[i] = fact[i-1] * i % MOD
inv_fact = [1] * (N + 1)
inv_fact[N] = pow(fact[N], MOD - 2, MOD)
for i in range(N, 0, -1):
    inv_fact[i-1] = inv_fact[i] * i % MOD

def nCr(n, r):
    if r < 0 or r > n: return 0
    return fact[n] * inv_fact[r] % MOD * inv_fact[n - r] % MOD
```

**Caveats:**
- This needs `n < p` (otherwise `n!` is divisible by `p` and has no inverse). For `n ≥ p` use **Lucas' theorem** (prime `p`):
```python
def nCr_lucas(n, r, p):          # fact/inv_fact precomputed up to p-1
    res = 1
    while n or r:
        ni, ri = n % p, r % p
        if ri > ni: return 0
        res = res * fact[ni] * inv_fact[ri] % p * inv_fact[ni - ri] % p
        n //= p; r //= p
    return res
```
- For **composite** moduli: use Pascal's-triangle DP (additions only), or factor the modulus and combine via the **Chinese Remainder Theorem** (with Granville's generalization for prime powers).
- Exact big integers: Python handles them natively; Java uses `BigInteger`.

## 15.3 Counting DP: the design pattern

**DP counting = recursion on a canonical decomposition + memoization.**

1. **State:** what information about a partial object is needed to know how many ways it can be completed? (Just enough: *no more*.)
2. **Transition:** sum over choices (sum rule), multiply sub-counts (product rule).
3. **Base case.**
4. **Order of evaluation / memoization.**
5. **Answer extraction.**

**Crucial correctness criterion:** each final object must correspond to **exactly one** path through the DP (unique decomposition). This is the formal version of "no double counting." When something is double-counted, the decomposition is not canonical: fix with an ordering convention (e.g., "always process the smallest unused element," "choose parts in non-decreasing order").

### Pattern A: Subset / knapsack-style counting
Number of subsets of `a[1..n]` with sum `S`:
```python
dp = [0]*(S+1); dp[0] = 1
for x in a:
    for s in range(S, x-1, -1):   # reverse: each item used at most once
        dp[s] += dp[s-x]
```
Reverse loop => **0/1** (each item once). Forward loop => **unbounded** (reuse allowed). Order of loops (items outer) counts *combinations*; target outer, items inner counts *ordered sequences (permutations of a multiset-composition)*.

*Coin-change example:* ways to make 4 from `{1,2}`: combinations = 3 (`1111, 112, 22`), sequences = 5 (`1111, 112, 121, 211, 22`).

### Pattern B: Grid / path counting
`f[i][j] = f[i-1][j] + f[i][j-1]`, zeroing blocked cells.

### Pattern C: Sequence DP with "last element" state
Binary strings of length `n` without three consecutive 1s: state = current run length of trailing 1s (0,1,2).
```python
a0, a1, a2 = 1, 0, 0        # length 0: empty string, trailing run 0
for _ in range(n):
    a0, a1, a2 = a0+a1+a2, a0, a1   # append 0 resets; append 1 extends the run
total = a0 + a1 + a2
```

### Pattern D: Interval DP
Counting binary trees / parenthesizations: `f[l][r] = Σ_{m} f[l][m]·f[m+1][r]` (Catalan-like).

### Pattern E: DP over "insertion of elements in order" (permutation counting)
Count permutations with a given pattern of `<`/`>` signs: `dp[i][j]` = number of ways where the `i`-th element is the `j`-th smallest among the first `i`. Transitions use prefix sums. Complexity `O(n^2)`. (Counts permutations with given up/down signature; Eulerian numbers appear as special cases.)

### Pattern F: Partition DP
`p(n, k)` = partitions of `n` into parts each ≤ `k`: `p(n,k) = p(n,k-1) + p(n-k,k)` (either no part of size `k`, or remove one part of size `k`).

### Pattern G: Counting with a "profile" (broken profile / SOS)
Domino tilings of an `m×n` board: process cell by cell keeping a bitmask of which cells in the "frontier" are already covered. `O(mn·2^m)`.

## 15.4 Bitmask DP

Represent a **subset of `n ≤ ~20` items as an integer bitmask**; `dp[mask]` = number of ways to build the structure using exactly the items in `mask`.

**Example: counting permutations satisfying pairwise constraints / Hamiltonian paths:**
```python
# dp[mask][last] = number of Hamiltonian paths covering 'mask' and ending at 'last'
dp = [[0]*n for _ in range(1<<n)]
for v in range(n): dp[1<<v][v] = 1
for mask in range(1<<n):
    for last in range(n):
        if not dp[mask][last]: continue
        for nxt in range(n):
            if mask >> nxt & 1: continue
            if adj[last][nxt]:
                dp[mask | 1<<nxt][nxt] += dp[mask][last]
hamiltonian_paths = sum(dp[(1<<n)-1])
```
Complexity `O(2^n n^2)` vs `O(n!)` brute force: that's the **Held-Karp** idea (TSP in `O(2^n n^2)`).

**Assigning `n` tasks to `n` workers with allowed pairs** (counting perfect matchings): `dp[mask]` where `popcount(mask)` determines which worker is being assigned next: `O(2^n · n)`.

**Bit tricks:** `mask & -mask` (lowest set bit), `mask & (mask-1)` (clear lowest), `popcount`, iterating submasks `for sub in (mask-1)&mask ...`: all submasks of all masks costs `3^n` total.

## 15.5 Digit DP

Count integers in `[0, N]` with a digit-based property (e.g., digit sum = S, no two adjacent equal digits, divisible by `m`).
State: `(position, tight_flag, property_state)`. `tight` means the prefix so far equals the prefix of `N` (next digit is limited by `N`'s digit). Count `[L, R]` as `f(R) - f(L-1)`.

```python
from functools import lru_cache
def count_digit_sum(N, S):               # integers in [0, N] with digit sum S
    digits = list(map(int, str(N)))
    @lru_cache(None)
    def go(pos, rem, tight):
        if rem < 0: return 0
        if pos == len(digits): return 1 if rem == 0 else 0
        hi = digits[pos] if tight else 9
        return sum(go(pos+1, rem-d, tight and d == hi) for d in range(hi+1))
    return go(0, S, True)
```

## 15.6 Matrix exponentiation

Any recurrence `a_n = Σ_{i=1}^k c_i a_{n-i}` is `v_n = M·v_{n-1}`. Then `v_n = M^{n-k+1} v_{k-1}`; compute `M^e` in `O(k^3 log e)`.

Also counts walks of length `L` in a graph (`A^L`), with transitions from automata: *the number of strings of length `L` accepted by a DFA* = `(start row vector) · M^L · (accept column vector)` where `M[i][j]` = number of letters moving state `i` to `j`. This is how you count strings avoiding forbidden substrings (build an Aho-Corasick automaton, then DP/matrix-power over it).

For `k` small and `n` up to `10^18`: trivial. For large `k` and large `n`: use **Kitamasa / Bostan–Mori** (`O(k log k log n)` with FFT) to get the `n`-th term of a linear recurrence.

## 15.7 Subset-sum convolutions: SOS DP (sum over subsets)

Compute `F[S] = Σ_{T⊆S} f[T]` for all `S ⊆ [n]` in `O(n 2^n)`:
```python
F = f[:]
for i in range(n):
    for mask in range(1 << n):
        if mask >> i & 1:
            F[mask] += F[mask ^ (1 << i)]
```
Applications: counting pairs/arrays with `x & y = z` constraints, inclusion-exclusion over subsets with `N(S)` computed for all `S` simultaneously (zeta transform; inverse is the Möbius transform).

## 15.8 Meet in the middle

Split `n` items in half; enumerate `2^{n/2}` choices for each; combine with sorting/hashing. Counting subsets with sum `= S` for `n ≈ 40` in `O(2^{n/2})` instead of `O(2^n)`.

## 15.9 Counting via divide-and-conquer on structure

- **Counting inversions** in `O(n log n)`: during merge sort, when an element from the right half is placed before remaining left elements, add the number of remaining left elements.
```python
def count_inversions(a):
    if len(a) <= 1: return a, 0
    mid = len(a)//2
    L, x = count_inversions(a[:mid]); R, y = count_inversions(a[mid:])
    merged, i, j, inv = [], 0, 0, x + y
    while i < len(L) and j < len(R):
        if L[i] <= R[j]: merged.append(L[i]); i += 1
        else: merged.append(R[j]); j += 1; inv += len(L) - i
    merged += L[i:] + R[j:]
    return merged, inv
```
  (Alternative: Fenwick tree / BIT.)
- **Counting pairs with property** via sorting + two pointers, or via BIT/segment tree, or hashing (`count pairs (i<j) with a_i + a_j = S` with a dictionary).

## 15.10 Counting subarrays: the prefix-sum + hash map pattern

*Number of subarrays with sum divisible by `k`:* prefix sums `s_0..s_n`; two prefixes with equal residue `r` mod `k` delimit a valid subarray. If residue `r` appears `c_r` times, add `Σ_r C(c_r, 2)`. (Pigeonhole + counting pairs.)

## 15.11 Sanity-testing counting programs

Always write the **brute-force** version first (enumerate objects with `itertools` / recursion), run for `n ≤ 8`, compare with the DP/formula for all small cases. Example:
```python
from itertools import permutations, combinations, product
# count derangements by brute force
def derangements_bf(n):
    return sum(all(p[i] != i for i in range(n)) for p in permutations(range(n)))
```
Compare with `D_n = (n-1)(D_{n-1}+D_{n-2})`. This catches off-by-one errors, double counting, missed cases.

---

# 16. Enumeration, Ranking, Unranking, Gray Codes

Counting tells you *how many*; algorithms often need to *list*, *index*, or *sample* the objects.

## 16.1 Enumeration of the basic objects

- **Subsets:** iterate `mask in range(1<<n)`.
- **k-subsets in lexicographic order:** standard "next combination": find the rightmost element that can be incremented, increment it, reset those to its right.
- **Permutations (lexicographic) via `next_permutation`:** find largest `i` with `a[i] < a[i+1]`; find largest `j > i` with `a[j] > a[i]`; swap; reverse the suffix `a[i+1:]`. Amortized `O(1)`, handles duplicates correctly (enumerates distinct multiset permutations).
- **Heap's algorithm / Steinhaus–Johnson–Trotter:** generate permutations with one swap (adjacent swap in SJT) per step.
- **Backtracking:** build partial solutions, prune early. Complexity is bounded by the count of valid *partial* objects visited.

## 16.2 Ranking and unranking permutations (Lehmer code / factorial number system)

Every permutation of `[n]` corresponds to a **Lehmer code** `(c_1..c_n)` where `c_i` = number of later elements smaller than `a_i`, with `0 ≤ c_i ≤ n-i`. The rank in lexicographic order is `Σ c_i · (n-i)!` (a number in "factoradic" base). The map is a **bijection** between permutations and mixed-radix numbers.

```python
from math import factorial
def rank_permutation(p):          # p is a permutation of 0..n-1
    n, r = len(p), 0
    for i in range(n):
        smaller = sum(1 for j in range(i+1, n) if p[j] < p[i])
        r += smaller * factorial(n-1-i)
    return r

def unrank_permutation(n, r):
    items = list(range(n)); out = []
    for i in range(n):
        f = factorial(n-1-i)
        idx, r = divmod(r, f)
        out.append(items.pop(idx))
    return out
```
(Use a Fenwick tree for `O(n log n)`.) Application: indexing the `k`-th permutation, uniform random permutation sampling (also **Fisher-Yates shuffle**, which is exactly the product rule: `n` choices, `n-1`, ..., so each of the `n!` outcomes has probability `1/n!`).

## 16.3 Ranking combinations (combinatorial number system)

Every `k`-subset `{c_1 < c_2 < ... < c_k}` of `{0..n-1}` has a unique rank `Σ C(c_i, i)` (with 1-indexed `i`). The "greedy unranking" picks the largest `c` with `C(c,k) ≤ r`, subtract, continue with `k-1`. Gives a bijection between `k`-subsets and integers `[0, C(n,k))`.

## 16.4 Uniform random sampling

- **Random permutation:** Fisher–Yates `O(n)`.
- **Random `k`-subset:** partial Fisher–Yates, or reservoir sampling (stream of unknown length: keep item `i` with probability `k/i`; every item ends up with probability `k/n`).
- **Random Dyck path / tree:** cycle lemma gives a uniform generator.
- **Uniform random object in a recursively-defined class:** compute counts bottom-up (as in DP), then sample top-down choosing each branch with probability proportional to its count. This "**count then sample**" principle is the heart of Boltzmann/recursive samplers.

## 16.5 Gray codes

A **Gray code** orders all `2^n` bitstrings so successive strings differ in exactly one bit. Reflected binary Gray code: `g(i) = i ^ (i >> 1)`. Inverse: prefix XOR. Uses: hardware encoders (no glitches), enumerating subsets with one add/remove per step (efficient incremental recomputation), Karnaugh maps, the Tower of Hanoi solution. Hamiltonian cycle on the hypercube `Q_n`.

## 16.6 De Bruijn sequences

A cyclic sequence over alphabet of size `k` in which every string of length `n` appears **exactly once** as a substring. Length `k^n`. Exists for all `k, n`; constructed via an Eulerian circuit in the De Bruijn graph (vertices = strings of length `n-1`, edges = strings of length `n`). Number of binary de Bruijn sequences of order `n`: `2^{2^{n-1}-n}`. Uses: cracking keypad locks, position encoders, DNA k-mer assembly, bit-scan tricks (finding lowest set bit via multiplication).

---

# 17. Applications in CS

## 17.1 Complexity of brute force: what "exponential" really means

| Search space | Size | Feasible brute force up to |
|---|---|---|
| Subsets | `2^n` | `n ≈ 25-30` |
| Permutations | `n!` | `n ≈ 10-12` |
| Assignments of `n` vars from `k` values | `k^n` | `3^15`, `2^30` |
| `k`-subsets | `C(n,k)` | depends, check magnitude |
| Orderings of `n` items to `n` slots with constraints | between | use DP over subsets for `n ≤ 20` |

When someone says "try all possibilities," your first act should be to **compute the count** to see if it's feasible, then to look for a counting structure (DP/inclusion-exclusion) to avoid enumeration.

A reference scale: `10^8` simple operations ≈ 1 second.

## 17.2 Lower bounds from counting (information-theoretic arguments)

**Comparison sorting needs `Ω(n log n)` comparisons.** A comparison sort is a binary decision tree whose leaves are the possible output permutations. There are `n!` permutations that must be distinguishable, so at least `n!` leaves. A binary tree of height `h` has ≤ `2^h` leaves: `h ≥ log2(n!) = n log2 n - 1.443n + O(log n) = Ω(n log n)`.

**General template:** to distinguish `N` possible answers with yes/no questions you need at least `⌈log2 N⌉` questions. Used for: searching (`log2 n`), selecting the median, 20-questions-style games, identifying a defective coin with a balance scale (`log3 N` weighings, because each weighing has 3 outcomes), and counterfeit-coin puzzles.

**Entropy view:** the minimum average number of bits to describe an object from a distribution is its Shannon entropy; for a uniform choice among `N` objects it is `log2 N`. Counting = measuring information.

**Compression impossibility:** no lossless scheme shrinks all files (pigeonhole); average-case compression requires skewed distributions.

**Succinct data structures:** the information-theoretic minimum to store a binary tree on `n` nodes is `log2 C_n ≈ 2n` bits; to store an `n`-subset of `[U]`, `log2 C(U,n)` bits. Succinct structures (e.g. LOUDS, Elias–Fano) match this minimum.

## 17.3 Hashing

- Expected collisions (`n` keys, `m` buckets): `C(n,2)/m`.
- Birthday threshold: `n ≈ √m`.
- **Bloom filters:** `m` bits, `k` hash functions, `n` inserted items. After insertion, a given bit is 0 with probability `(1 - 1/m)^{kn} ≈ e^{-kn/m}`. False positive rate `≈ (1 - e^{-kn/m})^k`; optimal `k = (m/n) ln 2`, giving rate `≈ 0.6185^{m/n}`.
- **Universal hashing:** a family where collision probability for any pair is `≤ 1/m`; analysis is pure counting.
- **Perfect hashing:** with `m = n^2` buckets, expected collisions `< 1/2`, so some random function in the family is collision-free.
- **Number of functions vs. injective functions** (Section 1.3) gives the probability that a random hash function is perfect: `Π (1 - i/m)`.

## 17.4 Cryptography and security

- **Key space size:** `k` possible symbols, length `L`: `k^L`. An 8-char password over 62 symbols: `62^8 ≈ 2.2×10^14`. Entropy `= L·log2(k)` bits.
- **Brute force time** `= (key space)/(guess rate)`, divided by 2 on average.
- **Birthday attacks** on hashes and block ciphers (collisions at `2^{b/2}`).
- **One-time pad:** each of the `2^n` keys equally likely => perfect secrecy; counting argument shows key length ≥ message length is necessary.
- **Permutation ciphers:** the keyspace of a substitution cipher over 26 letters is `26! ≈ 4×10^26` (about 88 bits), yet breakable by frequency analysis because the *distribution* is non-uniform, a reminder that raw count ≠ security.
- **Counting `φ(n)`** is fundamental to RSA: `|(Z/nZ)^*| = (p-1)(q-1)` for `n = pq`.

## 17.5 Algorithms and data structures

- Number of **BST shapes** on `n` keys: Catalan `C_n`. Random-insertion BST expected depth `O(log n)` (counting argument with indicator variables).
- Number of **heap orderings** (ways to label a heap shape with `1..n` satisfying heap order): `n!/Π_v size(v)` (hook length formula for trees).
- **Dynamic programming states** counted: complexity = (number of states) × (transition cost).
- **Number of distinct subsequences / substrings:** `dp[i] = 2·dp[i-1] - dp[last_occurrence - 1]` for distinct subsequences. Distinct substrings via suffix arrays: `n(n+1)/2 - Σ LCP`.
- **Sorting networks, permutation routing** use counting bounds for lower bounds.
- **Quickselect, randomized algorithms:** expected-value analyses (Section 13).
- **Union-Find / equivalence relations:** final configurations are set partitions (Bell number); a sequence of unions on `n` elements has at most `n-1` effective merges.
- **Parenthesization/matrix chain:** `C_{n-1}` orderings -> DP in `O(n^3)` instead.
- **Query counting in games:** minimax trees have `b^d` leaves; alpha-beta pruning reduces to about `b^{d/2}` in the best case (a counting-of-nodes argument).

## 17.6 Software testing and combinatorial design

- **Exhaustive testing explosion:** `n` boolean flags -> `2^n` configurations.
- **Pairwise (all-pairs) testing:** instead of all combos, cover every *pair* of parameter values at least once: needs about `O(log n)` tests instead of `2^n` (using covering arrays/orthogonal arrays). Most defects are triggered by ≤ 2-3 interacting parameters.
- **Test-case counting for branch/path coverage:** `k` sequential independent `if`s give `2^k` paths but only `2k` branches.
- **Fuzzing** and **random testing** use coupon-collector reasoning to estimate runs needed to hit rare states.

## 17.7 Coding theory and error correction

- **Hamming distance / ball size:** ball of radius `r` in `{0,1}^n` has `Σ_{i≤r} C(n,i)` points.
- **Hamming (sphere-packing) bound:** a binary code of length `n` correcting `t` errors with `M` codewords satisfies `M · Σ_{i≤t} C(n,i) ≤ 2^n`. Perfect codes (Hamming code `[7,4]`, `t=1`: `16·(1+7) = 128 = 2^7`) meet it with equality.
- **Singleton bound, Gilbert–Varshamov bound:** counting arguments for how many codewords are possible.
- **Parity-check/Reed-Solomon:** counting polynomials: a degree-`<k` polynomial over a field is determined by `k` points, so `q^k` codewords.

## 17.8 Networking and systems

- **IP address space:** IPv4 `2^32`, IPv6 `2^128`. Subnet sizes via counting `2^{host bits}`.
- **Number of routes / interleavings of concurrent threads:** two threads of `a` and `b` atomic steps have `C(a+b, a)` interleavings: why concurrency bugs are rare yet real, and why exhaustive schedule testing (model checking) needs partial-order reduction.
- **Cache and TLB design:** mapping addresses to sets: counting of conflict misses via pigeonhole.
- **Load balancing:** balls-and-bins (Section 13.6).

## 17.9 Formal languages and automata

- Number of strings of length `n` over `Σ`: `|Σ|^n`; number of languages (subsets of `Σ^*`) is uncountable, but programs/Turing machines are countable ⇒ **most languages are not decidable** (counting/diagonal argument).
- Counting words accepted by a DFA: matrix power / DP over states.
- **Growth rate** of a regular language = largest eigenvalue of its transition matrix.
- Number of distinct DFAs with `n` states over `k` letters: about `n^{kn}·2^n` (before accounting for isomorphism).

## 17.10 Databases and ML

- Number of possible join orderings for `n` tables: left-deep `n!`, bushy `(2n-2)!/(n-1)!`: why query optimizers need DP (Selinger) and heuristics.
- **Feature subset selection:** `2^d` subsets. Decision-tree split enumeration. Number of Boolean functions on `d` inputs: `2^{2^d}`, so unrestricted function learning is hopeless: need inductive bias. **VC dimension and the Sauer–Shelah lemma** bound the number of distinct labelings a hypothesis class can realize by `Σ_{i≤d} C(m,i) = O(m^d)`, a binomial-sum counting result at the core of learning theory.

---

# 18. Computational Complexity of Counting

- **#P** (sharp-P): counting the accepting paths of an NP machine (counting solutions). Counting versions are at least as hard as the decision versions.
- **Easy decision, hard counting:** deciding if a bipartite graph has a perfect matching is in P (Hopcroft–Karp), but **counting** perfect matchings = computing the **permanent** of a 0/1 matrix is **#P-complete** (Valiant 1979). The determinant (signed sum over permutations) is easy (`O(n^3)`), the permanent (unsigned) is not: signs allow massive cancellation exploited by Gaussian elimination.
- **#SAT**, counting independent sets, counting colorings, counting Hamiltonian cycles: #P-complete. 2-SAT is easy to decide but #2-SAT is #P-complete.
- **Toda's theorem:** the polynomial hierarchy is contained in `P^{#P}`, so counting is extremely powerful.
- **Approximate counting:** FPRAS (fully polynomial randomized approximation schemes) exist for many #P-complete problems (permanent of non-negative matrices via Markov Chain Monte Carlo: Jerrum-Sinclair-Vigoda), connecting counting with **sampling** (self-reducibility: almost-uniform sampling ⇔ approximate counting).
- **Exact exponential algorithms:** `O(2^n poly(n))` via inclusion-exclusion / DP over subsets (Ryser's formula computes the permanent in `O(2^n n)`).
- **Fixed-parameter** counting: counting `k`-paths, matchings, etc., sometimes via algebraic methods and color-coding.

**Takeaway for practice:** when a problem says "count the number of ..." and constraints look exponential, ask whether there is *structure* (tree decomposition, small width, symmetry, algebraic cancellation) that makes it polynomial, or whether the intended solution is modular DP over a small state (bitmask / profile).

---

# 19. Problem-Solving Playbook and Common Pitfalls

## 19.1 Decision flowchart (in words)

1. **Restate** the problem as "count objects of type X satisfying P." Define X formally.
2. **Small cases:** list `n = 1,2,3`. Look at the pattern; guess the formula; check what *kind* of growth (polynomial, `2^n`, `n!`, Fibonacci-like, Catalan-like).
3. **Does order matter? Repetition? Distinguishability?** Choose the model: permutation / combination / multiset / function / partition.
4. **Constraints?**
   - "at least one" / "none" → complement.
   - Overlapping conditions → inclusion-exclusion.
   - Adjacent / non-adjacent → glue / gaps.
   - Upper/lower bounds on parts → shift + inclusion-exclusion or generating functions.
   - Sum constraints → stars and bars or DP.
   - Symmetry / "up to rotation" → Burnside.
   - Recursive structure → recurrence / DP / Catalan.
   - Pairs/hidden structure → double counting / bijection.
   - Probability → count, or use linearity of expectation.
5. **Choose the order of decisions** that makes each stage's count independent of earlier choices (most-constrained first).
6. **Verify** with brute force on small inputs.
7. **Check computability**: if numbers are huge, mod arithmetic, factorial tables, matrix powers.

## 19.2 Common pitfalls

| Pitfall | Example | Fix |
|---|---|---|
| Counting ordered when unordered intended | Pairs `(a,b)` counted both `(1,2)` and `(2,1)` | Divide by symmetry or enforce `a<b` |
| Double counting via different decomposition paths | "Choose 2 pairs then ..." counts each hand multiple times | Enforce canonical choice order, or divide by symmetry |
| Forgetting cases | Leading zero in numbers; empty set | Enumerate cases systematically |
| Treating identical objects as distinct (or vice versa) | Balls in boxes | State distinguishability explicitly |
| Unjustified independence in product rule | Second stage count depends on first choice type | Split into cases first |
| Off-by-one in stars and bars | `n` boxes need `n-1` bars | Re-derive with the bijection |
| Mixing "exactly k" with "at least k" | Inclusion-exclusion with wrong `N(S)` | Define precisely whether others may also hold |
| Using `n!/(n-k)!k!` with overflow | factorials of 25+ | Multiplicative formula or modular tables |
| Mod arithmetic mistakes | negative values, division | Use inverses, normalize results |
| Assuming uniform probability when not uniform | Sum of two dice | Enumerate ordered outcomes |
| Circular arrangements: forgetting reflection and rotations | Necklaces | Burnside |
| Applying pigeonhole with wrong holes | | Be explicit about pigeons/holes |
| Overcounting in "choose a representative then ..." | | Use double counting check: how many ways does each object arise? |

## 19.3 Mental models that make you fast

1. **Everything is a string/path/function/subset.** Translate the problem to one of these immediately.
2. **Count by "how many times does each object appear in my procedure" -> divide by that number.** Overcount-then-divide is universal.
3. **Think in bijections:** if a formula looks like `C(n,k)` the answer set secretly *is* "k-subsets of an n-set." Find that subset.
4. **Complement + symmetry** solve a surprising fraction of "hard-looking" problems.
5. **Recursion = bijection with smaller objects + small extra data.** Find the "last element / root / first return."
6. **DP states are equivalence classes of partial objects** with the same future.
7. **Linearity of expectation** makes expected counts easy even when distributions are intractable.
8. **Look for invariants/symmetries:** swapping labels often shows two classes have equal size ("half of all permutations have A before B").
9. **Growth rate intuition:** polynomial <<< `c^n` <<< `n!` <<< `n^n`. Use to sanity check feasibility.
10. **Counting ↔ sampling ↔ ranking** are three faces of the same structure; if you can count, you can usually sample and index.

## 19.4 How to study this subject effectively

- For each formula: **derive** it, then **prove it a second way** (algebraic + combinatorial).
- For each technique: **solve 5 problems** where it's the *right* tool and 5 where it's *almost* right but fails (so you learn boundaries).
- **Write brute-force checkers** constantly.
- Keep an **error log**: each wrong answer labeled by which pitfall caused it.
- Practice **classifying** problems before solving them (which of the strategies in Section 0.1?).

---

# 20. Cheat Sheet

```
BASIC
  Sum rule (disjoint)              |A ∪ B| = |A| + |B|
  Product rule                     n1 * n2 * ... * nk
  Complement                       |A| = |U| - |A^c|
  Inclusion-exclusion (2 sets)     |A ∪ B| = |A| + |B| - |A ∩ B|

PERMUTATIONS / COMBINATIONS
  n!                               arrangements of n distinct objects
  P(n,k) = n!/(n-k)!               ordered k of n, no repetition
  C(n,k) = n!/(k!(n-k)!)           unordered k of n, no repetition
  n^k                              ordered k of n, repetition allowed
  C(n+k-1, k)                      unordered k of n, repetition allowed
  n!/(k1!...km!)                   arrangements of a multiset
  (n-1)!                           circular arrangements (rotation equivalence)
  2^n                              subsets of an n-set
  C(n-1,k-1)                       compositions of n into k positive parts
  C(n+k-1,k-1)                     solutions to x1+..+xk=n, xi >= 0
  2^(n-1)                          compositions of n (any number of parts)

IDENTITIES
  C(n,k) = C(n,n-k) = C(n-1,k-1) + C(n-1,k)
  k C(n,k) = n C(n-1,k-1)
  Sum_k C(n,k) = 2^n ; Sum_k (-1)^k C(n,k) = 0 (n>=1)
  Sum_k k C(n,k) = n 2^(n-1)
  Sum_{i=k..n} C(i,k) = C(n+1,k+1)       (hockey stick)
  Sum_j C(m,j) C(n,k-j) = C(m+n,k)       (Vandermonde)
  Sum_k C(n,k)^2 = C(2n,n)

SPECIAL NUMBERS
  Derangements   D_n = n! Sum (-1)^j/j! ; D_n=(n-1)(D_{n-1}+D_{n-2}) ; ~ n!/e
  Catalan        C_n = C(2n,n)/(n+1) ; 1,1,2,5,14,42,132,429
  Stirling 2nd   S(n,k) = k S(n-1,k) + S(n-1,k-1)       (set partitions, k blocks)
  Stirling 1st   c(n,k) = (n-1) c(n-1,k) + c(n-1,k-1)   (permutations, k cycles)
  Bell           B_n = Sum_k S(n,k) ; 1,1,2,5,15,52,203,877
  Surjections    m! S(n,m) = Sum (-1)^j C(m,j)(m-j)^n
  Partitions     p(n): 1,1,2,3,5,7,11,15,22,30,42
  Cayley         n^(n-2) labeled trees
  Fibonacci      F_n = F_{n-1}+F_{n-2} ; phi = 1.618..

TECHNIQUES
  Pigeonhole     ceil(N/k) in some box
  IE (none)      N(none) = Sum_S (-1)^|S| N(S)
  Burnside       #orbits = (1/|G|) Sum_g |Fix(g)|
  Linearity      E[Sum X_i] = Sum E[X_i]
  Birthday       P(collision) ~ 1 - exp(-n^2/2m); 50% at n ~ 1.177 sqrt(m)
  Coupon coll.   E[T] = n H_n
  Walks          (A^k)_{ij} = # walks of length k
  Spanning trees any cofactor of Laplacian
  Sorting LB     log2(n!) ~ n log2 n - 1.44 n

MODULAR
  inverse(a) = a^(p-2) mod p ; nCr = fact[n]*inv_fact[r]*inv_fact[n-r]
  Lucas for n >= p ; Pascal DP for composite moduli

GROWTH
  C(2n,n) ~ 4^n/sqrt(pi n) ; n! ~ sqrt(2 pi n)(n/e)^n ; C_n ~ 4^n/(n^1.5 sqrt(pi))
```

---

# 21. Practice Problems with Solutions

Try each yourself before reading the solution. For each, first name **which strategy** from Section 0.1 you intend to use.

### Problem 1
How many 8-bit strings have exactly 3 ones? How many have at least 3 ones?
**Solution.** `C(8,3) = 56`. At least 3: `2^8 - C(8,0) - C(8,1) - C(8,2) = 256 - 1 - 8 - 28 = 219`. *(complement)*

### Problem 2
How many ways to seat 6 people around a round table if two particular people must not sit next to each other?
**Solution.** Total circular: `5! = 120`. Together: glue -> 5 units circular `4! = 24` × 2 internal orders = 48. Not together: `120 - 48 = 72`. *(complement + glue + circular)*

### Problem 3
Number of solutions to `x1+x2+x3+x4 = 20` with `x_i ≥ 2`?
**Solution.** Let `y_i = x_i - 2 ≥ 0`: `Σ y_i = 12`: `C(12+3,3) = C(15,3) = 455`. *(stars and bars with lower bounds)*

### Problem 4
How many integers in `[1,1000]` are divisible by 2, 3, or 5?
**Solution.** `500+333+200 - 166 - 100 - 66 + 33 = 734`. *(inclusion-exclusion; check: `1000 - 1000·(1/2)(2/3)(4/5) = 1000-266.67`, so ≈ 733.3 -> 734 ✓ given floors).*

### Problem 5
How many permutations of `{1..n}` have exactly one fixed point?
**Solution.** `n · D_{n-1}`: choose the fixed point (`n` ways), derange the rest. *(structure + derangements)*

### Problem 6
Show that among any 5 integers there are 3 whose sum is divisible by 3.
**Solution.** Residues mod 3: 3 holes. If every residue class appears (0,1,2 each at least once): pick one of each, sum ≡ 0. Otherwise at most 2 residue classes occur among 5 numbers, so by pigeonhole some class has ≥ 3 numbers; their sum ≡ 3r ≡ 0. ∎ *(pigeonhole with case analysis)*

### Problem 7
How many ways to tile a `2×n` board with `2×1` dominoes?
**Solution.** Last column: vertical domino (leaves `2×(n-1)`) or two horizontals stacked (leaves `2×(n-2)`). `T_n = T_{n-1}+T_{n-2}`, `T_1 = 1, T_2 = 2`: Fibonacci. *(recurrence)*

### Problem 8
Expected number of heads-runs ("HH" adjacent pairs) in `n` fair coin tosses?
**Solution.** Indicator `I_i = [toss i and i+1 both heads]`, `P = 1/4`, `n-1` of them: `E = (n-1)/4`. (They're dependent, but linearity doesn't care.) *(linearity of expectation)*

### Problem 9
Number of binary strings of length `n` with no two adjacent 1s.
**Solution.** Ends in 0: `a_{n-1}`. Ends in 1: previous must be 0: `a_{n-2}`. `a_n = a_{n-1}+a_{n-2}`, `a_0 = 1, a_1 = 2` -> `F_{n+2}`. *(recurrence; also gap method: place `k` ones into `n-k+1` gaps `C(n-k+1,k)`, sum over `k`)*

### Problem 10
Count monotone lattice paths from `(0,0)` to `(5,5)` that never go above the diagonal `y = x`.
**Solution.** `C_5 = 42`. *(Catalan / reflection)*

### Problem 11
How many distinct bracelets (rotation and reflection equivalent) with 5 beads and 3 colors?
**Solution.** Dihedral `D_5`, order 10. Rotations: `Σ_{d|5} φ(d)·3^{5/d} = 3^5 + 4·3 = 255` (the total of fixed colorings over the 5 rotations). Reflections (odd n): 5 reflections each fixing `3^{3} = 27`: `135`. Total `(255+135)/10 = 39`. *(Burnside)*

### Problem 12
Show `Σ_k C(n,k)^2 = C(2n,n)`.
**Solution (combinatorial).** Choose `n` people from `n` men + `n` women: `C(2n,n)`. By number of men `k` chosen, women chosen `n-k`: `C(n,k)·C(n,n-k) = C(n,k)^2`. Sum over `k`. ∎ *(double counting / Vandermonde)*

### Problem 13
A password has 8 characters, must contain at least one digit and at least one letter (36 symbols: 26 letters + 10 digits). How many?
**Solution.** Total `36^8`, no digit `26^8`, no letter `10^8`, neither: impossible (0 overlap since an all-letter and all-digit string can't coexist with length 8). `36^8 - 26^8 - 10^8`. *(inclusion-exclusion via complement)*

### Problem 14
Count the number of subarrays of `a[1..n]` whose sum is divisible by `k` (algorithmic).
**Solution.** Prefix sums mod `k`; count residue frequencies `c_r`; answer `Σ C(c_r,2)`; `O(n)`. *(pigeonhole + counting pairs)*

### Problem 15
In a random permutation of `[n]`, what is the expected number of elements that are larger than all elements before them (left-to-right maxima)?
**Solution.** Element at position `i` is a maximum of the first `i` with probability `1/i` (by symmetry). `E = H_n ≈ ln n`. *(linearity + symmetry)*

### Problem 16
How many 5-card hands have at least one pair of the same rank (including better hands)?
**Solution.** Complement: all-distinct ranks: `C(13,5)·4^5 = 1287·1024 = 1,317,888`. Total `2,598,960`. Answer `1,281,072`. (Hands with five distinct ranks, straights and flushes included, are exactly the hands with no pair, so they form the complement here.) *(complement)*

### Problem 17
How many ways to partition 5 distinct employees into 2 non-empty teams (unlabeled)?
**Solution.** `S(5,2) = 15` (`2^{5-1} - 1`). *(Stirling)*

### Problem 18
Probability that in a group of 40 people at least two share a birthday (365 days, uniform)?
**Solution.** `1 - Π_{i=0}^{39} (1 - i/365) ≈ 1 - e^{-40·39/730} = 1 - e^{-2.137} ≈ 0.88`. *(birthday)*

### Problem 19 (coding)
Count the strings of length `n` over `{a,b,c}` that do not contain `"aa"`. Give a recurrence and an `O(log n)` method.
**Solution.** Let `e_n` end with `a`, `o_n` not. `e_n = o_{n-1}`; `o_n = 2(e_{n-1}+o_{n-1})`. Matrix `[[0,1],[2,2]]` raised to `n`. Closed form: `a_n = 2a_{n-1} + 2a_{n-2}`. *(state DP + matrix exponentiation)*

### Problem 20 (coding / design)
Count permutations of `[n]` where `p[i] ≠ i` and `p[i] ≠ i+1` (cyclically)? (Hint: ménage-type problem.)
**Solution sketch.** Inclusion-exclusion on forbidden cells (rook polynomial of a cyclic 2-diagonal board): `Σ_j (-1)^j · [2n/(2n-j)·C(2n-j, j)] · (n-j)!` (ménage numbers). Verify against brute force for `n ≤ 8`. *(IE + rook theory, brute-force validated)*

---

# Appendix A: Reading Roadmap and Further Study

- **Foundations:** *Concrete Mathematics* (Graham, Knuth, Patashnik): binomials, recurrences, generating functions, with the CS flavor.
- **Introductory:** *A Walk Through Combinatorics* (Bóna), *Applied Combinatorics* (Tucker), *Discrete Mathematics and Its Applications* (Rosen).
- **Proof-oriented:** *Proofs that Really Count* (Benjamin & Quinn), *Enumerative Combinatorics* (Stanley, advanced).
- **Algorithms:** *The Art of Computer Programming Vol. 4A* (Knuth): combinatorial generation; *Introduction to Algorithms* (CLRS): counting, probability, recurrences.
- **Generating functions:** *generatingfunctionology* (Wilf, free online).
- **Probabilistic method:** *The Probabilistic Method* (Alon & Spencer); *Probability and Computing* (Mitzenmacher & Upfal).
- **Practice:** Project Euler, Codeforces/AtCoder combinatorics tags, AtCoder Educational DP contest, OEIS (look up your small-case sequence to discover its identity: when you compute `1, 2, 5, 14, 42` search it and learn it's Catalan!).

# Appendix B: Notation Glossary

| Symbol | Meaning |
|---|---|
| `|A|` | size of set A |
| `[n]` | the set `{1, 2, ..., n}` |
| `n!` | factorial |
| `C(n,k)` or `(n choose k)` | binomial coefficient |
| `P(n,k)` | k-permutations of n |
| `S(n,k)` | Stirling number of the second kind |
| `c(n,k)` | unsigned Stirling number of the first kind |
| `B_n` | Bell number |
| `C_n` | Catalan number |
| `D_n` | derangement count |
| `p(n)` | integer partitions |
| `φ(n)` | Euler's totient |
| `μ(n)` | Möbius function |
| `H_n` | harmonic number `1 + 1/2 + ... + 1/n` |
| `A △ B` | symmetric difference |
| `Fix(g)` | fixed points of group element g |
| `E[X]` | expected value |
| `(2n-1)!!` | double factorial `1·3·5·...·(2n-1)` |

---

*End of guide. The single most useful habit: for every new problem, (1) state exactly what the objects are, (2) test small cases by brute force, (3) find the canonical decomposition or bijection that justifies your formula, (4) verify against the brute force.*
