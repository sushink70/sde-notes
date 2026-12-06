The "pick / not pick" approach is the recursive way of thinking about 0/1 knapsack. For each item, you make a binary decision: include it or skip it. Then you take the better of the two outcomes.

**The recurrence:**

For item `i` with remaining capacity `c`:

- **Not pick:** skip the item, move on to the next one with the same capacity. Value = `f(i+1, c)`
- **Pick:** only possible if `weight[i] <= c`. Take the item, add its value, and reduce capacity. Value = `value[i] + f(i+1, c - weight[i])`

`f(i, c) = max(not_pick, pick)`

**Base case:** if `i == n` (no items left) or `c == 0`, return 0.

```python
def knapsack(i, c, weights, values):
    if i == len(weights):
        return 0

    not_pick = knapsack(i + 1, c, weights, values)

    pick = 0
    if weights[i] <= c:
        pick = values[i] + knapsack(i + 1, c - weights[i], weights, values)

    return max(pick, not_pick)
```

**Why it's slow as written:** each item branches into two calls, so the recursion tree has up to 2ⁿ leaves. But many calls repeat with the same `(i, c)` pair, which is the overlapping-subproblems property.

**Fixing it with memoization:**

```python
from functools import lru_cache

def knapsack(weights, values, W):
    n = len(weights)

    @lru_cache(maxsize=None)
    def f(i, c):
        if i == n:
            return 0
        best = f(i + 1, c)  # not pick
        if weights[i] <= c:
            best = max(best, values[i] + f(i + 1, c - weights[i]))  # pick
        return best

    return f(0, W)
```

Now there are at most `n * (W+1)` distinct states, each computed once, giving O(n·W) time.

**Relation to the bottom-up DP I showed earlier:** it's the same recurrence, just evaluated iteratively. The 1D array version is a space-optimized form of the table `dp[i][c]`, where "not pick" is `dp[i-1][c]` and "pick" is `dp[i-1][c - wt] + val`.

This pattern (decide per element: include or exclude) also underlies subset sum, partition problems, combination sums, and generating subsets/subsequences.

The knapsack problem is a classic optimization problem in computer science and combinatorics.

**The setup:** You have a knapsack with a weight capacity *W*, and a set of items, each with a weight and a value. Pick the subset of items that maximizes total value without exceeding the capacity.

**Main variants:**
- **0/1 knapsack**: each item is either taken or not (no fractions, no repeats). This is the canonical version.
- **Unbounded knapsack**: you can take any number of copies of each item.
- **Fractional knapsack**: you can take parts of items. A greedy approach (sort by value/weight ratio) solves this optimally.

**Complexity:** The decision version of 0/1 knapsack is NP-complete. But it's only *weakly* NP-hard: there's a pseudo-polynomial dynamic programming solution running in O(n·W) time, which is fast when *W* is a reasonably small integer.

**Standard DP idea (0/1):**

```python
def knapsack(weights, values, W):
    dp = [0] * (W + 1)
    for wt, val in zip(weights, values):
        for c in range(W, wt - 1, -1):  # iterate downward so each item is used once
            dp[c] = max(dp[c], dp[c - wt] + val)
    return dp[W]
```

`dp[c]` holds the best value achievable with capacity *c*. Iterating the capacity loop downward is what prevents reusing an item.

**Where it shows up:** resource allocation, budgeting, cargo loading, cutting stock, scheduling under constraints, and as a building block in cryptography (the old Merkle–Hellman knapsack cryptosystem, since broken) and approximation-algorithm theory (it admits an FPTAS).

If you meant something else by "knapsack" (a specific library, a tool, a CTF challenge, the crypto scheme), tell me the context and I'll go deeper on that.