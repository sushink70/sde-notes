# **The Complete Guide to Thinking Like a Strong DSA Problem Solver**

**How to analyze a problem, recognize patterns, build algorithms, reason about recursion, choose data structures, prove correctness, and write efficient code.**

One of the biggest differences between an intermediate programmer and a strong problem solver is not how many algorithms they know.

It is how they approach an unfamiliar problem.

An intermediate programmer often thinks:

> I've seen something similar. Let me find the solution or remember the code.

A strong problem solver thinks:

> What is the problem asking? What information do I have? What information do I need? What properties can I exploit? What is the simplest correct algorithm? Can I improve it?

This is the thinking process I want you to develop.

We'll use binary trees as our starting point because they are an excellent way to learn recursion, decomposition, state, invariants, and algorithm design. Then we'll extend the same thinking techniques to arrays, strings, linked lists, graphs, dynamic programming, and other DSA topics.

# **1. The mental model: Think in problems, not code**

Before writing code, understand what you are actually solving.

Almost every algorithmic problem can be broken into five fundamental questions:

## **The five fundamental questions**

1. **What is the input?**

   Understand the data structure, constraints, and input format.
2. **What is the expected output?**

   Understand exactly what needs to be calculated or returned.
3. **What information do I need?**

   Identify the information required to solve the problem.
4. **How can I obtain that information?**

   Choose traversal, recursion, iteration, sorting, searching, or another technique.
5. **How do I combine the information into the answer?**

   Design the final calculation and determine when the answer is ready.

Let's apply this to LeetCode 110: Balanced Binary Tree.

**Problem:** Determine whether a binary tree is height-balanced.

Instead of thinking about Rust code, ask:

| Question                    | Our answer                                     |
| --------------------------- | ---------------------------------------------- |
| Input?                      | Binary tree                                    |
| Output?                     | Boolean                                        |
| What information is needed? | Left and right subtree heights                 |
| How do we obtain it?        | Recursively calculate heights                  |
| How do we combine it?       | Compare their difference and check descendants |

Now we have an algorithmic direction without writing a single line of code.

This is the first habit to develop.

# **2. Understand the problem before attempting a solution**

## **2.1 Translate the problem into your own words**

Never assume you understand a problem just because you understand its title.

For example:

**Maximum Depth of Binary Tree**

Original description: Find the maximum depth of a binary tree.

Translate it:

> Starting from the root, find the longest path going downward to any leaf, and return its length in nodes.

That translation immediately tells you:

- We need to visit the tree.
- We need to find the longest path.
- We need information from child nodes.
- We can calculate the answer recursively.

Another example:

**Diameter of Binary Tree**

Translate it:

> Find the longest path between any two nodes. The path may or may not pass through the root.

That last sentence is particularly important.

It tells you that calculating only the root's height is insufficient. You need to consider every node as a possible center of the longest path.

## **2.2 Identify keywords**

Certain words suggest particular algorithmic techniques.

| Problem wording            | Possible technique                  |
| -------------------------- | ----------------------------------- |
| Maximum / minimum          | Optimization, DP, greedy, traversal |
| Longest / shortest path    | DFS, BFS, DP                        |
| Contiguous subarray        | Sliding window, prefix sum          |
| Sorted array               | Binary search, two pointers         |
| All possible combinations  | Backtracking                        |
| Every node / every subtree | Tree traversal                      |
| Is it possible?            | Boolean state, DFS, DP              |
| Number of ways             | Dynamic programming                 |
| Top K                      | Heap, sorting, selection            |
| Repeated queries           | Preprocessing, caching              |

These are clues, not guarantees.

For example, "maximum" does not automatically mean dynamic programming. You must understand the structure of the problem.

## **2.3 Identify constraints**

Constraints often determine which algorithms are practical.

Consider:

| Input size        | Algorithms to consider                         |
| ----------------- | ---------------------------------------------- |
| \\(n \leq 20\\)   | Exponential algorithms may be possible         |
| \\(n \leq 10^3\\) | \\(O(n^2)\\) may be acceptable                 |
| \\(n \leq 10^5\\) | Usually aim for \\(O(n\log n)\\) or \\(O(n)\\) |
| \\(n \leq 10^6\\) | Usually aim for \\(O(n)\\) or near-linear      |

These are rough guidelines, not strict rules. Actual constraints, language, time limits, and operations matter.

**Important thinking habit:** Always ask yourself whether your proposed algorithm can handle the maximum input size.

# **3. Learn to decompose problems**

This is one of the most powerful techniques in software engineering and algorithm design.

Decomposition means breaking a large problem into smaller problems that are easier to solve.

For example:

```
Calculate height of a binary tree
             |
             v
     Calculate left height
             |
             v
    Calculate right height
             |
             v
       Take maximum
             |
             v
          Add 1
```

Instead of calculating the whole tree manually, solve smaller versions of the same problem.

This is the foundation of recursion and divide and conquer.

## **3.1 Think about the smallest possible problem**

Suppose we want to calculate the height of a tree.

Start with:

```
10
```

What is its height?

Zero, using the edge-count convention.

Now consider:

```
   10
  /
  5
```

The height is one.

Now:

```
     10
    /
   5
  /
 3
```

The height is two.

You can see the relationship:

\\[ H(node)=1+\max(H(left),H(right)) \\]

The formula emerges naturally when you study smaller examples.

## **3.2 Use the smallest input to discover base cases**

For almost every recursive problem, ask:

- What if the input is empty?
- What if there is only one element?
- What if there is only one node?
- What if there are no children?
- What if the input contains the minimum permitted size?

These questions help identify base cases and edge cases.

For tree height:

```
None => -1
```

For maximum depth using node counts:

```
None => 0
```

Both are valid conventions, but you must remain consistent.

## **3.3 Ask whether the problem contains smaller copies of itself**

For a tree:

- The entire tree is a problem.
- Its left subtree is a smaller version of the same problem.
- Its right subtree is another smaller version.

For an array:

- The original array is a problem.
- A smaller range may be another version of the same problem.

For a string:

\- A substring or suffix may represent a smaller problem.

This is a strong indicator that recursion or dynamic programming may be useful.

# **4. The most important skill: Define what a function means**

This is where many programmers struggle with recursion.

They start writing recursive calls without clearly understanding what the function is supposed to return.

Before implementing a recursive function, write its contract.

A function contract describes:

1. What input does it receive?
2. What does it calculate?
3. What does it return?
4. What assumptions does it make?

For example:

```
fn height(node) -> i32
```

Its contract:

> Given a node, return the height of the subtree rooted at that node.

This sentence is more important than the implementation.

It means:

```
height(root)
```

Returns the height of the entire tree.

```
height(root.left)
```

Returns the height of the left subtree.

```
height(root.right)
```

Returns the height of the right subtree.

Every call solves exactly the same kind of problem, but for a different subtree.

## **4.1 A function should have a clear responsibility**

Compare these two descriptions:

**Weak description:**

> This function recursively traverses the tree and does some calculations.

**Strong description:**

> This function returns the maximum depth of the subtree rooted at the supplied node.

The second description makes it easier to reason about correctness.

This principle applies to ordinary software engineering too.

A well-designed function should have a clear purpose and a well-defined contract.

# **5. Master the six-question recursion framework**

Whenever you encounter a recursive problem, use these six questions.

## **The recursion checklist**

1. **What does my function return?**

   Define its meaning in one sentence.
2. **What is the base case?**

   Identify the smallest input that can be answered immediately.
3. **What is the recursive subproblem?**

   Identify how to reduce the current problem.
4. **What information do I receive from recursive calls?**

   Determine what the left and right calls return.
5. **How do I combine those results?**

   Use addition, maximum, minimum, comparison, or another operation.
6. **What do I return to the caller?**

   Return the result that the parent needs.

Let's apply it to Maximum Depth.

| Question              | Answer                        |
| --------------------- | ----------------------------- |
| Function return?      | Subtree height                |
| Base case?            | Empty node returns 0          |
| Recursive subproblem? | Left and right subtree depths |
| Information received? | Two integers                  |
| Combine?              | `1 + max(left, right)`        |
| Return?               | Current subtree height        |

Rust implementation:

```
fn max_depth(
    node: Option<Rc<RefCell<TreeNode>>>
) -> i32 {
    match node {
        None => 0,

        Some(node) => {
            let node = node.borrow();

            let left = Self::max_depth(node.left.clone());
            let right = Self::max_depth(node.right.clone());

            1 + left.max(right)
        }
    }
}
```

The six questions should become automatic whenever you encounter recursion.

# **6. Understand the difference between information flowing down and up**

This is another extremely important concept.

In tree problems, information can flow in two directions.

## **6.1 Top-down: Parent gives information to children**

Suppose you want to calculate the depth of every node.

The root has depth zero.

Its children have depth one.

Their children have depth two.

The parent passes information to the child.

```
           10 (depth 0)
          /  \
     5 (1)    20 (1)
       /
    3 (2)
```

Conceptually:

```
fn dfs(node, depth) {
    if node is None {
        return;
    }

    // Process current node

    dfs(left, depth + 1);
    dfs(right, depth + 1);
}
```

Here, `depth` is an argument passed downward.

## **6.2 Bottom-up: Children return information to parents**

Now calculate height.

```
           10 (height 3)
          /  \
    5 (2)    20 (0)
      /
    3 (1)
```

The children calculate their answers first.

Then the parent uses them.

```
fn height(node) -> i32 {
    if node is None {
        return 0;
    }

    let left = height(left);
    let right = height(right);

    1 + left.max(right)
}
```

Here, information flows upward through return values.

## **6.3 Compare both approaches**

**Top-down**

Parent → Children

Information is passed as function arguments.

Depth, path tracking

**Bottom-up**

Children → Parent

Information is returned from recursive calls.

Height, subtree properties

Many tree problems combine both approaches.

For example, finding the maximum root-to-leaf path sum involves passing or accumulating path information while traversing downward.

Finding subtree height involves returning information upward.

# **7. Understand the difference between return values and global state**

This distinction is critical for many tree problems.

There are two common ways to maintain information.

## **7.1 Approach A: Return information**

Suppose you calculate height.

```
fn height(node) -> i32
```

Each recursive call returns a value to its parent.

This works well when the answer for a subtree is sufficient to solve the larger problem.

## **7.2 Approach B: Maintain an external answer**

Consider the Diameter of Binary Tree.

The diameter is the longest path between any two nodes.

A path might pass through the root, but it might also pass through another node.

Example:

```
          10
         /  \
        5    20
       / \
      3   7
     /
    1
```

The longest path could be:

```
1 → 3 → 5 → 10 → 20
```

Its length is four edges.

At each node, calculate:

\\[ DiameterThroughNode=H(left)+H(right) \\]

But you also need to remember the maximum diameter found anywhere in the tree.

So you use:

- A return value for subtree height.
- A shared variable for the best diameter.

Rust-style pseudocode:

```
fn height(node, answer: &mut i32) -> i32 {
    if node is None {
        return 0;
    }

    let left = height(left, answer);
    let right = height(right, answer);

    *answer = (*answer).max(left + right);

    1 + left.max(right)
}
```

Notice the two responsibilities:

| Mechanism      | Purpose                              |
| -------------- | ------------------------------------ |
| Return value   | Give parent the subtree height       |
| Mutable answer | Track best diameter across all nodes |

**Important:** The function's return value and the final problem answer do not always represent the same thing.

This is a major insight in recursive algorithm design.

# **8. Understand traversal before solving tree problems**

Traversal means visiting nodes in a particular order.

There are four fundamental binary-tree traversals.

## **8.1 Preorder: Root → Left → Right**

```
        10
       /  \
      5    20
```

Order:

```
10 → 5 → 20
```

Rust:

```
fn preorder(node) {
    if node is None {
        return;
    }

    visit(node);

    preorder(left);
    preorder(right);
}
```

Useful for:

- Copying or serializing a tree.
- Processing a parent before its children.
- Passing information downward.

LeetCode: [144. Binary Tree Preorder Traversal](https://leetcode.com/problems/binary-tree-preorder-traversal/?utm_source=chatgpt.com).

## **8.2 Inorder: Left → Root → Right**

Order:

```
5 → 10 → 20
```

Rust:

```
fn inorder(node) {
    if node is None {
        return;
    }

    inorder(left);

    visit(node);

    inorder(right);
}
```

Useful for:

- Binary Search Trees.
- Retrieving BST values in sorted order.
- Checking BST ordering properties.

LeetCode: [94. Binary Tree Inorder Traversal](https://leetcode.com/problems/binary-tree-inorder-traversal/?utm_source=chatgpt.com).

## **8.3 Postorder: Left → Right → Root**

Order:

```
5 → 20 → 10
```

Rust:

```
fn postorder(node) {
    if node is None {
        return;
    }

    postorder(left);
    postorder(right);

    visit(node);
}
```

Useful for:

- Calculating subtree heights.
- Deleting trees.
- Combining information from children.
- Checking subtree properties.

LeetCode: [145. Binary Tree Postorder Traversal](https://leetcode.com/problems/binary-tree-postorder-traversal/?utm_source=chatgpt.com).

## **8.4 Level order: Level by level**

```
        10
       /  \
      5    20
     / \
    3   7
```

Order:

```
10 → 5 → 20 → 3 → 7
```

This uses a queue, rather than recursive DFS.

Rust-style pseudocode:

```
let mut queue = VecDeque::new();

queue.push_back(root);

while let Some(node) = queue.pop_front() {
    visit(node);

    if left exists {
        queue.push_back(left);
    }

    if right exists {
        queue.push_back(right);
    }
}
```

Useful for:

- Shortest paths in unweighted trees and graphs.
- Processing nodes by level.
- Finding maximum width.
- Level averages.

LeetCode: [102. Binary Tree Level Order Traversal](https://leetcode.com/problems/binary-tree-level-order-traversal/?utm_source=chatgpt.com).

## **8.5 How to choose a traversal**

| What do you need?              | Natural approach         |
| ------------------------------ | ------------------------ |
| Process parent before children | Preorder                 |
| Process children before parent | Postorder                |
| Sorted BST values              | Inorder                  |
| Process by distance from root  | Level order              |
| Calculate height               | Postorder                |
| Pass depth/path information    | Preorder or top-down DFS |

Don't memorize that a particular problem always requires a particular traversal.

Understand *why* that traversal matches the information flow you need.

# **9. Learn the major algorithmic thinking patterns**

Now let's go beyond binary trees.

There are recurring patterns across DSA problems. Learning to recognize their underlying structures is much more valuable than memorizing individual solutions.

## **The algorithmic pattern library**

These are the patterns worth learning and recognizing.

**1. Brute force**

Try all possible candidates. Establish a simple correct baseline before optimizing.

Example: Try every pair of array elements.

**2. Two pointers**

Maintain two indices and move them based on conditions.

Examples: Two Sum II, Container With Most Water.

**3. Sliding window**

Maintain a contiguous range and adjust its boundaries.

Examples: Longest Substring Without Repeating Characters, Minimum Size Subarray Sum.

**4. Prefix sum**

Precompute cumulative information to answer range queries efficiently.

Examples: Subarray Sum Equals K, Range Sum Query.

**5. Hashing**

Store previously encountered information for fast lookup.

Examples: Two Sum, Group Anagrams, Contains Duplicate.

**6. Binary search**

Eliminate half of the search space based on a monotonic condition.

Examples: Search in Rotated Sorted Array, First Bad Version.

**7. DFS**

Explore deeply before backtracking.

Examples: Tree traversals, Number of Islands, graph connectivity.

**8. BFS**

Explore level by level using a queue.

Examples: Binary Tree Level Order Traversal, Shortest Path in an Unweighted Graph.

**9. Backtracking**

Build a candidate solution, explore possibilities, and undo choices.

Examples: Permutations, Subsets, Combination Sum.

**10. Greedy**

Make a locally optimal choice, supported by a correctness argument.

Examples: Jump Game, Activity Selection.

**11. Dynamic programming**

Solve overlapping subproblems and reuse their results.

Examples: Climbing Stairs, House Robber, Coin Change.

**12. Heap / Priority Queue**

Maintain access to the smallest or largest elements efficiently.

Examples: Kth Largest Element, Top K Frequent Elements.

**13. Union-Find**

Maintain groups of connected elements and efficiently merge components.

Examples: Number of Provinces, Redundant Connection.

**14. Monotonic Stack**

Maintain elements in increasing or decreasing order to answer next-greater/smaller questions.

Examples: Daily Temperatures, Largest Rectangle in Histogram.

**15. Divide and conquer**

Split a problem into independent smaller problems and combine the results.

Examples: Merge Sort, Binary Tree algorithms.

The key is learning the signals that suggest a pattern.

## **9.1 How to recognize a pattern**

Consider this problem:

> Given an array of integers, find the maximum sum of any contiguous subarray.

Think:

1. Does contiguous mean neighboring elements? Yes.
2. Do I need to examine every possible subarray? Not necessarily.
3. Can I reuse information from previous positions? Yes.
4. Can I maintain the best sum ending at the current position? Yes.

This leads to Kadane's algorithm.

The recurrence:

\\[ current=\max(nums[i],current+nums[i]) \\]

\\[ best=\max(best,current) \\]

You didn't need to memorize the problem to discover the underlying idea.

You identified what information was necessary at each position.

That is algorithmic thinking.

# **10. Learn to identify state**

State is one of the most important concepts in algorithms.

State means the information you maintain at a particular point in the computation.

For example:

| Problem             | State                                     |
| ------------------- | ----------------------------------------- |
| Tree depth          | Current depth                             |
| Tree height         | Height returned by subtree                |
| Tree diameter       | Maximum diameter found                    |
| Sliding window      | Left/right boundaries and window data     |
| Binary search       | Search boundaries                         |
| BFS                 | Queue and visited information             |
| DFS                 | Current node and visited/path information |
| Dynamic programming | Previously calculated subproblem results  |
| Backtracking        | Current partial solution                  |

## **10.1 Ask: What must I remember?**

Consider the problem of finding the maximum path sum in a binary tree.

At every node, you might need:

- Maximum path sum extending downward from this node.
- Maximum complete path sum found anywhere.

These are different pieces of state.

One is returned to the parent.

The other is maintained globally.

This is similar to the tree diameter problem.

## **10.2 State should contain only necessary information**

Too much state makes algorithms difficult to reason about.

Too little state makes it impossible to solve the problem correctly.

A useful exercise:

Before implementing a function, write down every variable and explain why it exists.

If you cannot explain what a variable represents, reconsider whether you need it.

# **11. Understand invariants: The hidden foundation of correctness**

An invariant is a property that remains true throughout an algorithm's execution.

This is one of the most important ideas in computer science.

It helps you prove that an algorithm works, not merely observe that it passes examples.

## **11.1 Binary search invariant**

Suppose you search a sorted array.

You maintain:

```
let mut left = 0;
let mut right = nums.len() - 1;
```

The invariant might be:

> If the target exists, it must be inside the current search interval.

Every iteration must preserve this property.

When you eliminate the left or right half, you must be certain that the target cannot exist in the discarded region.

## **11.2 Sliding window invariant**

Suppose you need the longest substring without repeated characters.

Your invariant:

> The current window contains no repeated characters.

When you discover a duplicate, adjust the left boundary until the invariant becomes true again.

## **11.3 BST invariant**

For a valid Binary Search Tree:

> Every node in the left subtree must be smaller than the node, and every node in the right subtree must be greater, subject to the problem's duplicate-value convention.

Notice that this is stronger than checking only immediate children.

Example:

```
        10
       /
      5
       \
        12
```

Node 12 is greater than 5, but it violates the constraint imposed by ancestor 10.

This is why BST validation often uses lower and upper bounds.

## **11.4 How to use invariants in practice**

Whenever you write an algorithm, ask:

1. What property should always remain true?
2. Is it true before the first iteration or recursive step?
3. Does each operation preserve it?
4. Does it guarantee the answer when the algorithm finishes?

This is how you move from writing code that seems to work to writing code you can reason about.

# **12. Learn to distinguish similar-looking algorithmic techniques**

Many DSA concepts overlap. Understanding their differences prevents incorrect pattern selection.

| Techniques               | Important distinction                                                                          |
| ------------------------ | ---------------------------------------------------------------------------------------------- |
| DFS vs BFS               | Depth-first exploration vs level-by-level exploration                                          |
| Recursion vs iteration   | Function calls vs explicit control flow                                                        |
| Divide and conquer vs DP | Independent subproblems vs overlapping subproblems                                             |
| Greedy vs DP             | Local choices with proof vs exploring/reusing multiple choices                                 |
| Backtracking vs DFS      | Backtracking explores candidate choices and undoes them; DFS describes an exploration strategy |
| Stack vs queue           | LIFO vs FIFO                                                                                   |
| Tree vs graph            | A tree has no cycles and has a unique path between connected nodes                             |
| Height vs depth          | Distance downward to a deepest leaf vs distance from the root                                  |
| Subarray vs subsequence  | Contiguous vs order-preserving but potentially noncontiguous                                   |

## **12.1 Recursion is not the same as dynamic programming**

This distinction is especially important.

Consider Fibonacci:

\\[ F(n)=F(n-1)+F(n-2) \\]

A naive recursive implementation:

```
fn fib(n: usize) -> u64 {
    if n <= 1 {
        return n as u64;
    }

    fib(n - 1) + fib(n - 2)
}
```

Calculates the same values repeatedly.

Dynamic programming avoids redundant work by saving results.

```
fn fib(n: usize) -> u64 {
    let mut dp = vec![0; n + 1];

    if n >= 1 {
        dp[1] = 1;
    }

    for i in 2..=n {
        dp[i] = dp[i - 1] + dp[i - 2];
    }

    dp[n]
}
```

The important idea:

- Recursion is a way to express a solution.
- Dynamic programming is a technique for reusing overlapping subproblem results.

You can have recursive DP (memoization) or iterative DP (tabulation).

## **12.2 DFS is not necessarily recursive**

DFS can be implemented with:

- Recursion.
- An explicit stack.

BFS is usually implemented with a queue.

Choosing recursion versus iteration is an implementation decision, not a completely different problem-solving principle.

# **13. Learn to dry-run algorithms systematically**

A dry run is manually executing your algorithm on an example.

This is one of the best ways to discover mistakes.

Don't just look at the final output. Track the internal state.

## **13.1 Use a trace table**

Suppose you have:

```
fn calculate(n: i32) -> i32 {
    if n == 0 {
        return 0;
    }

    n + calculate(n - 1)
}
```

Input:

```
calculate(3)
```

Trace:

| Call           | Operation        | Result |
| -------------- | ---------------- | ------ |
| `calculate(3)` | 3 + calculate(2) | 6      |
| `calculate(2)` | 2 + calculate(1) | 3      |
| `calculate(1)` | 1 + calculate(0) | 1      |
| `calculate(0)` | Base case        | 0      |

The return sequence is:

```
0 → 1 → 3 → 6
```

## **13.2 For tree problems, draw two diagrams**

Always draw:

1. The original tree.
2. The recursion call tree.

These represent different things.

Original tree:

```
       10
      /  \
     5    20
```

Recursion call tree:

```
height(10)
├── height(5)
│   ├── height(None)
│   └── height(None)
└── height(20)
    ├── height(None)
    └── height(None)
```

The original tree represents the input.

The recursion tree represents how the function executes.

Confusing these two makes recursion much harder to understand.

# **14. Learn to discover edge cases**

A solution that works on one example is not necessarily correct.

Strong problem solvers actively search for inputs that can break their algorithms.

For binary trees, always test:

**Case 1: Empty tree**

```
None
```

Tests your base case.

**Case 2: Single node**

```
    10
```

Tests leaf handling.

**Case 3: Only left children**

```
    10
   /
  5
 /
3
```

Tests skewed trees.

**Case 4: Only right children**

```
10
  \
   5
    \
     3
```

Tests the opposite direction.

**Case 5: Balanced tree**

```
      10
     /  \
    5    20
```

Tests ordinary behavior.

**Case 6: Unbalanced internal subtree**

```
       10
      /  \
     5    20
    /
   3
  /
 1
```

Tests whether you check every node, not only the root.

For arrays and strings, use similar strategies:

- Empty input.
- One element.
- Duplicate elements.
- Negative numbers.
- All identical elements.
- Already sorted input.
- Reverse-sorted input.
- Maximum permitted input size.

**A good question to ask yourself: What is the smallest input that could break my algorithm?**

# **15. Learn to optimize without sacrificing correctness**

Never start by trying to write the most optimized algorithm.

Start with a correct solution.

Then optimize.

This is a very important engineering habit.

## **15.1 The three-stage optimization process**

Stage 1

**Brute force**

Find a straightforward solution and understand why it works.

Stage 2

**Identify repeated work**

Look for repeated calculations, unnecessary loops, repeated searches, or redundant storage.

Stage 3

**Optimize**

Introduce hashing, memoization, better traversal, a heap, or another suitable technique.

## **15.2 Example: Balanced Binary Tree**

A straightforward implementation might calculate the height separately for every node.

```
For each node:
    Calculate left height
    Calculate right height
    Check balance
```

The problem is that the same subtree is calculated repeatedly.

Optimization:

```
Calculate left height once
Calculate right height once
Check balance
Return height to parent
```

The complexity improves from worst-case \\(O(n^2)\\) to \\(O(n)\\).

The optimization came from recognizing repeated work, not from memorizing a trick.

# **16. Learn to reason about time and space complexity**

Complexity analysis is not just something you add after writing code.

It should influence your algorithm selection from the beginning.

## **16.1 Understand the common complexities**

| Complexity       | General interpretation |
| ---------------- | ---------------------- |
| \\(O(1)\\)       | Constant               |
| \\(O(\log n)\\)  | Logarithmic            |
| \\(O(n)\\)       | Linear                 |
| \\(O(n\log n)\\) | Linearithmic           |
| \\(O(n^2)\\)     | Quadratic              |
| \\(O(2^n)\\)     | Exponential            |
| \\(O(n!)\\)      | Factorial              |

## **16.2 Ask these questions**

For every solution:

1. How many times does each element get processed?
2. Are there nested loops?
3. Does recursion revisit the same subproblem?
4. Do I allocate additional data structures?
5. What is the maximum recursion depth?
6. Does the algorithm use input-dependent auxiliary memory?

## **16.3 Time and space are different**

For tree height:

- Time: \\(O(n)\\).
- Recursive stack: \\(O(h)\\).

For iterative BFS:

- Time: \\(O(n)\\).
- Queue: Up to \\(O(w)\\), where \\(w\\) is maximum tree width.

Both can have the same time complexity but different memory characteristics.

This matters in production systems too, especially when input size or memory limits are large.

# **17. Rust-specific problem-solving habits**

Since you're learning DSA with Rust, there are some language-specific concepts you should develop alongside algorithmic thinking.

Don't let ownership and borrowing distract you from the algorithm itself.

Separate the two problems:

1. What is the correct algorithm?
2. How do I express that algorithm safely in Rust?

## **17.1 Understand ownership versus algorithmic logic**

For example:

```
let left = Self::max_depth(node.left.clone());
```

The `.clone()` is needed here because the recursive function takes ownership of an `Option<Rc<RefCell<TreeNode>>>`.

But the algorithm itself is simply:

```
Calculate left subtree depth.
```

Don't confuse the Rust ownership mechanism with the algorithm.

## **17.2 Learn the following Rust concepts for DSA**

| Rust concept     | Why it matters                           |
| ---------------- | ---------------------------------------- |
| `Vec<T>`         | Arrays and dynamic collections           |
| `HashMap<K,V>`   | Frequency counting and lookup            |
| `HashSet<T>`     | Duplicate detection and visited nodes    |
| `VecDeque<T>`    | Queues and BFS                           |
| `BinaryHeap<T>`  | Priority queues                          |
| `Option<T>`      | Missing values and optional nodes        |
| `Result<T,E>`    | Error handling                           |
| References       | Avoid unnecessary ownership transfers    |
| Borrowing        | Safe access to data                      |
| `Rc<RefCell<T>>` | Shared mutable tree nodes                |
| `Box<T>`         | Owned recursive data structures          |
| Iterators        | Expressing collection operations         |
| Closures         | Custom sorting and callbacks             |
| Enums            | Modeling states and recursive structures |

## **17.3 Use a simple Rust implementation before optimizing**

For example, practice tree recursion using an ordinary reference-based tree representation:

```
struct Node {
    value: i32,
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}
```

This is useful for learning because ownership of child nodes is straightforward.

Then move to LeetCode's:

```
Option<Rc<RefCell<TreeNode>>>
```

This separates understanding recursive algorithms from understanding LeetCode's tree representation.

## **17.4 Build your own DSA utilities**

Create reusable functions and data structures:

```
dsa-rust/
│
├── arrays/
│   ├── two_pointers.rs
│   ├── sliding_window.rs
│   └── prefix_sum.rs
│
├── trees/
│   ├── node.rs
│   ├── traversals.rs
│   ├── height.rs
│   ├── diameter.rs
│   └── balanced.rs
│
├── graphs/
│   ├── bfs.rs
│   ├── dfs.rs
│   └── union_find.rs
│
├── dynamic_programming/
│   ├── fibonacci.rs
│   └── knapsack.rs
│
└── tests/
```

This gives you a personal reference library instead of depending on LeetCode solutions.

# **18. Develop the ability to prove your solution is correct**

This is a skill that separates someone who can solve examples from someone who can confidently solve unfamiliar problems.

There are three useful techniques.

## **18.1 Proof by induction**

Recursion and tree algorithms are particularly suited to induction.

Suppose we want to prove that our height function returns the correct height.

**Base case:**

An empty subtree has height -1 under the edge-count convention.

Our function returns -1.

Correct.

**Inductive assumption:**

Assume the function correctly calculates the heights of the left and right subtrees.

**Inductive step:**

The current node's height is:

\\[ 1+\max(H(left),H(right)) \\]

Our function uses exactly this formula.

Therefore, assuming the child results are correct, the current node's result is also correct.

By induction, the function correctly calculates the height of every subtree.

This is a formal way to reason about recursive algorithms.

## **18.2 Loop invariants**

For iterative algorithms, define what remains true after each iteration.

Example: Binary search.

> If the target exists, it remains inside the current search interval.

Every iteration must preserve this.

## **18.3 Test against a reference implementation**

For more complex problems, create:

- A simple brute-force implementation.
- An optimized implementation.
- Random small test cases.

Compare their results.

If they disagree, you have discovered a bug.

This technique is called differential testing and is widely useful in algorithm development.

# **19. Learn to ask better questions when stuck**

When you cannot solve a problem, avoid immediately searching for the solution.

Instead, diagnose where you are stuck.

**Situation 1: I don't understand the problem.**

Ask: What does the problem require? Can I construct an example?

**Situation 2: I understand the problem but don't know the algorithm.**

Ask: What information is needed? What is the brute-force approach? Can I reuse information?

**Situation 3: I understand the algorithm but cannot implement it.**

Ask: What are the function contracts? What are the data types? What should the base case return?

**Situation 4: My code works on some examples but fails on others.**

Ask: Which invariant is being violated? What edge case did I miss? Can I trace the failing input?

**Situation 5: My solution is too slow.**

Ask: Am I repeating calculations? Can I preprocess? Can I use a better data structure?

**Situation 6: I know the solution but cannot reproduce it.**

Ask: Did I understand the reasoning, or did I memorize the code? Can I derive it again from the problem statement?

This makes learning much more deliberate.

# **20. A practical problem-solving workflow**

Here is the complete workflow I recommend using for every LeetCode problem.

## **Your DSA problem-solving protocol**

1. **Read and understand**

   Read the description and examples. Rewrite the problem in your own words.
2. **Study constraints**

   Determine input size, allowed values, duplicates, and special conditions.
3. **Manually solve examples**

   Work through small inputs without code.
4. **Identify the necessary information**

   What must be remembered, calculated, or compared?
5. **Find a brute-force solution**

   Establish a correct baseline.
6. **Recognize the pattern**

   Consider recursion, DFS, BFS, hashing, sliding window, DP, and other relevant techniques.
7. **Define state and invariants**

   Write down what your variables mean and what must remain true.
8. **Write pseudocode**

   Explain the algorithm without worrying about Rust syntax.
9. **Implement in Rust**

   Translate the pseudocode into correct Rust.
10. **Dry-run**

    Trace function calls, return values, and variable changes.
11. **Test edge cases**

    Test empty, smallest, largest, and unusual inputs.
12. **Analyze complexity**

    Determine time and auxiliary space.
13. **Optimize and prove**

    Remove redundant work and explain why the final solution is correct.
14. **Reimplement from memory**

    Close the solution and reproduce it without looking.

You don't have to spend equal time on every step. Simple problems may take only a few minutes, while difficult problems may require substantial investigation.

# **21. How to study a problem instead of merely solving it**

I recommend keeping a problem-solving notebook.

For every problem, record the following:

## **DSA problem analysis template**

Problem

Concepts and patterns

Tree recursion, postorder, subtree height

Core algorithmic idea

Calculate left and right subtree heights, then check their difference at every node.

Base case

An empty subtree returns height 0 using node-count convention.

State and return values

Return subtree height; return -1 if unbalanced.

Complexity

Mistakes and lessons learned

Checking only the root; recalculating subtree heights repeatedly.

&#x20;Copy problem notes

The most valuable section is **mistakes and lessons learned**.

For example:

- I forgot to check internal subtrees.
- I used the wrong height convention.
- I returned the diameter instead of subtree height.
- I calculated the same subtree repeatedly.
- I misunderstood the recursion return value.

These lessons become reusable knowledge.

# **22. A 30-day training plan to develop algorithmic thinking**

I would recommend training by concept rather than randomly solving LeetCode problems.

The following progression builds from fundamental reasoning to advanced problem-solving.

## **30-day DSA training roadmap**

Suggested daily commitment: 1.5–2 hours.

**Week 1 — Fundamentals and recursion**

Foundation

- Day 1: Big-O time and space complexity.
- Day 2: Arrays, indexing, references.
- Day 3: Functions, recursion, call stack.
- Day 4: Base cases and recursive return values.
- Day 5: Binary tree terminology, height and depth.
- Day 6: Preorder, inorder and postorder.
- Day 7: Level-order traversal and revision.

**Week 2 — Binary tree problem solving**

Decomposition

- Day 8: Maximum Depth (104).
- Day 9: Minimum Depth (111).
- Day 10: Balanced Binary Tree (110).
- Day 11: Diameter of Binary Tree (543).
- Day 12: Same Tree (100) and Symmetric Tree (101).
- Day 13: Path Sum (112).
- Day 14: Lowest Common Ancestor (236).

**Week 3 — Core algorithmic patterns**

Pattern recognition

- Day 15: Two pointers.
- Day 16: Sliding window.
- Day 17: HashMap and HashSet.
- Day 18: Prefix sums.
- Day 19: Binary search.
- Day 20: Stack and monotonic stack.
- Day 21: Queue, BFS and heap.

**Week 4 — Advanced problem solving**

Advanced

- Day 22: Backtracking.
- Day 23: Divide and conquer.
- Day 24: Greedy algorithms.
- Day 25: Dynamic programming fundamentals.
- Day 26: Graph DFS and BFS.
- Day 27: Union-Find.
- Day 28: Mixed pattern problems.
- Day 29: Timed problem-solving practice.
- Day 30: Reimplement previously solved problems without references.

## **23. How to measure whether you're actually improving**

Don't measure progress only by the number of problems solved.

Measure these skills:

| Skill                 | Beginner                | Strong                                   |
| --------------------- | ----------------------- | ---------------------------------------- |
| Problem understanding | Needs solution hints    | Independently translates problem         |
| Pattern recognition   | Guesses randomly        | Identifies relevant techniques           |
| Recursion             | Memorizes templates     | Explains every call and return           |
| Implementation        | Copies code             | Implements from pseudocode               |
| Debugging             | Randomly changes code   | Finds the violated assumption            |
| Complexity            | Knows Big-O definitions | Predicts complexity before coding        |
| Correctness           | Tests sample cases      | Reasons about invariants and edge cases  |
| Optimization          | Looks for solutions     | Identifies and eliminates redundant work |

A useful personal target:

You should eventually be able to take an unfamiliar medium-level problem, explain the algorithmic idea, construct a brute-force approach, derive an optimized approach, and implement it independently.

# **24. Additional concepts worth learning beyond LeetCode**

If your goal is to become a strong software engineer, DSA should not be isolated from computer science fundamentals.

These concepts make your algorithmic thinking considerably stronger.

| Area                 | What to study                                        |
| -------------------- | ---------------------------------------------------- |
| Discrete mathematics | Sets, relations, functions, induction                |
| Combinatorics        | Permutations, combinations, counting                 |
| Graph theory         | Paths, cycles, connectivity, trees                   |
| Number theory        | GCD, primes, modular arithmetic                      |
| Probability          | Expected value, randomized algorithms                |
| Data structures      | Memory layout, pointers, allocation                  |
| Operating systems    | Stack, heap, memory management                       |
| Compilers            | Recursion, call frames, execution                    |
| Parallel computing   | Synchronization, atomics, concurrent data structures |
| Databases            | Indexes, B-trees, hashing, query complexity          |

For example, when you learn tree height, you are also learning concepts that appear in:

- Database B-trees and B+ trees.
- Filesystem directory structures.
- Compiler abstract syntax trees.
- Expression evaluation.
- Search indexes.
- Hierarchical configuration systems.

This is where DSA begins connecting to real-world software engineering.

# **25. The mental checklist I want you to internalize**

Keep this as your permanent problem-solving checklist.

## **The problem solver's mental model**

**Understand**

- What exactly is being asked?
- What are the constraints?
- What does the output represent?

**Decompose**

- Can I break the problem into smaller problems?
- What is the smallest possible input?
- Are there overlapping subproblems?

**Model**

- What information do I need?
- What is my state?
- What are my invariants?
- What should my function return?

**Design**

- What is the brute-force approach?
- Which algorithmic pattern fits?
- Can I eliminate repeated work?

**Implement**

- What are the base cases?
- What are the recursive or iterative steps?
- How should results be combined?

**Verify**

- Does the algorithm work on edge cases?
- Can I prove it is correct?
- What are the time and space complexities?

**Improve**

- Can I simplify the solution?
- Can I reduce memory or execution time?
- Can I reproduce it without looking?

## **My final recommendation**

For your current stage, I would concentrate particularly on these five abilities:

1. **Decomposition:** Breaking unfamiliar problems into smaller problems.
2. **Recursive reasoning:** Understanding function contracts, base cases, call stacks, and return values.
3. **State management:** Knowing what information to pass, return, or maintain globally.
4. **Pattern recognition:** Recognizing when to use DFS, BFS, hashing, binary search, DP, and other techniques.
5. **Correctness reasoning:** Using invariants, induction, and edge cases to verify your algorithms.

Don't rush through these.

A programmer who understands why an algorithm works can adapt it to new problems. A programmer who only remembers the implementation struggles as soon as the problem changes slightly.

**The objective is to become someone who can derive algorithms, not someone who can recall solutions.**

One particularly valuable next step is to take the binary-tree problems 104, 110, 543, and 124 and analyze all four using the same six-question recursion framework. You'll see how one fundamental way of thinking produces four different algorithms.

A **height-balanced Binary Search Tree (BST)** is a Binary Search Tree in which the heights of the left and right subtrees are kept approximately equal at every node.

The purpose is to prevent the tree from becoming too tall or skewed, so searching, inserting, and deleting remain efficient.

Let's understand it step by step.

## **1. First, understand a normal BST**

A Binary Search Tree follows these rules:

- Values smaller than the current node go to the left.
- Values greater than the current node go to the right.

Example:

[Medium](https://images.openai.com/static-rsc-4/WsmbfyKWmLLEpqNyZTEqCLp6qHi_4v508TtpfpddLrMotnHGt8wsDgIe4FD9NHE3LDHgATlhyQow-Jh9mqC01pQvz60slg6AWhFblHW89IaIL2x27Og9Smg_TGEqPcIH0IVajL-PywrASs9e1O4PUX0G7HzXuIdkgtDWnPAoKN4?purpose=inline)

```
        10
       /  \
      5    15
     / \   / \
    3   7 12 18
```

This is a balanced BST.

But a BST doesn't always look like this.

## **2. What happens when a BST becomes unbalanced?**

Imagine inserting these numbers in this order:

`10, 20, 30, 40, 50`

The resulting BST looks like this:

```
10
  \
   20
     \
      30
        \
         40
           \
            50
```

[Red-Black Tree (Python Code with Examples) | FavTutor](https://images.openai.com/static-rsc-4/0rRSx04pMpwORp7fsgOsugjXvHF0ceR5NYjBwG4gaZ2_EABqBeZoKJMmrrvVrk3tQ0I5P25JW8RtD122xuBDQFLV36X80UegzrV9Kq2y7t0aUKwh7wfcVUoq-vO4l5PDPt1ARgJjr3Z0NwegAyVww2wO0nmpb5JtCPlJ6-9j3V4?purpose=inline)

This is called a **skewed BST**.

Notice something interesting:

Searching for 50 requires traversing almost every node.

Its performance becomes similar to a linked list.

| Operation | Balanced BST | Skewed BST |
| --------- | ------------ | ---------- |
| Search    | O(log n)     | O(n)       |
| Insert    | O(log n)     | O(n)       |
| Delete    | O(log n)     | O(n)       |

## **3. What exactly does height-balanced mean?**

A commonly used definition is:

For every node:

\\[ |H(left)-H(right)| \leq 1 \\]

Where:

- `H(left)` = height of the left subtree.
- `H(right)` = height of the right subtree.
- `| |` = absolute difference.

Let's see an example.

Height-balanced

```
        10
       /  \
      5    20
     /      \
    3        25
```

At root 10:

- Left subtree height = 2
- Right subtree height = 2
- Difference = 0

0 ≤ 1 — balanced

Not height-balanced

```
        10
       /
      5
     /
    3
   /
  1
```

At root 10:

- Left subtree height = 4
- Right subtree height = 0
- Difference = 4

4 > 1 — not balanced

**Important:** The condition must hold at EVERY node, not just the root.

## **4. What is an AVL tree?**

An AVL tree is a special type of height-balanced BST.

It automatically performs rotations when necessary to maintain the height-balance property.

For example:

Before rotation:

```
    30
   /
  20
 /
10
```

After rotation:

```
    20
   /  \
  10   30
```

The tree automatically restructures itself to maintain balance.

## **5. LeetCode connection**

If you encounter this problem:

**110. Balanced Binary Tree**

[LeetCode 110 – Balanced Binary Tree](https://leetcode.com/problems/balanced-binary-tree/?utm_source=chatgpt.com)

You need to determine whether a binary tree is height-balanced.

Remember this condition:

\\[ |height(left)-height(right)| \leq 1 \\]

And it must be true for every node.

## **Test your understanding**

**Is this tree height-balanced?**

```
        10
       /  \
      5    20
     /
    3
   /
  1
```

Yes, it is balanced

No, it is not balanced

Check answer

**&#x20;Correct!**

At node 10, the left subtree is taller than the right subtree by more than 1.

My recommendation: Understand tree height, recursion, and subtree height calculations before implementing LeetCode 110. These concepts are fundamental to solving many binary-tree problems in Rust and Go.

# **Complete Guide: Tree Height, Recursion, and Subtree Height Calculations**

This is one of the most important foundations for solving Binary Tree problems on LeetCode.

If you understand these three concepts deeply, many problems that initially look complicated become much easier:

- Maximum Depth of Binary Tree (104)
- Minimum Depth of Binary Tree (111)
- Balanced Binary Tree (110)
- Diameter of Binary Tree (543)
- Same Tree (100)
- Invert Binary Tree (226)
- Binary Tree Maximum Path Sum (124)
- Lowest Common Ancestor (236)

We'll learn these concepts from the ground up, using diagrams, examples, recursion call stacks, and Rust implementations.

**The goal is not just to memorize code. It's to understand how the computer traverses a tree, how recursive calls return values, and how to calculate information about subtrees.**

# **Part 1. Understand the structure of a binary tree**

## **1. What is a binary tree?**

A binary tree is a data structure in which each node can have at most two children:

- Left child
- Right child

Example:

## **Binary tree**

Each node has zero, one, or two children.

A node can be represented as:

```
struct TreeNode {
    val: i32,
    left: Option<Rc<RefCell<TreeNode>>>,
    right: Option<Rc<RefCell<TreeNode>>>,
}
```

You will commonly see this structure in Rust LeetCode binary-tree problems.

Let's understand the terminology first.

## **2. Important tree terminology**

Consider this tree:

```
             10          ← Root
            /  \
           5    20        ← Children of 10
          / \     \
         3   7     25
        /
       1
```

| Term    | Meaning                         | Example             |
| ------- | ------------------------------- | ------------------- |
| Root    | Topmost node                    | 10                  |
| Parent  | Node having children            | 5                   |
| Child   | Node connected below a parent   | 3                   |
| Leaf    | Node with no children           | 1, 7, 25            |
| Sibling | Nodes with the same parent      | 3 and 7             |
| Subtree | A node and all its descendants  | Subtree rooted at 5 |
| Depth   | Distance from root to a node    | Depth of 1 = 3      |
| Height  | Longest downward path to a leaf | Height of 5 = 2     |

Two concepts are particularly important:

**Depth** measures how far a node is from the root.

**Height** measures how far a node is from its deepest descendant leaf.

Don't confuse these two.

# **Part 2. Understand tree height**

## **3. What exactly is height?**

Height is the number of edges in the longest path from a node to a leaf.

Consider:

```
          10
         /  \
        5    20
       / \
      3   7
     /
    1
```

Let's calculate the height of each node.

## **Height of individual nodes**

Green labels show the height of each node, counting edges.

Let's manually calculate:

| Node | Longest downward path | Height |
| ---- | --------------------- | ------ |
| 1    | No edges              | 0      |
| 3    | 3 → 1                 | 1      |
| 7    | No edges              | 0      |
| 20   | No edges              | 0      |
| 5    | 5 → 3 → 1             | 2      |
| 10   | 10 → 5 → 3 → 1        | 3      |

Notice something:

- A leaf node has height 0.
- A node with one leaf child has height 1.
- The root's height is the height of the entire tree.

### **3.1 The height formula**

Here is the most important formula:

\\[ H(node)=1+\max(H(left),H(right)) \\]

For a missing child, use height -1.

\\[ H(None)=-1 \\]

Why -1?

Because a leaf node has no children:

\\[ H(leaf)=1+\max(-1,-1)=0 \\]

This makes the formula consistent.

**Important:** Some textbooks and LeetCode explanations define height using the number of nodes instead of edges. In that convention, an empty tree has height 0 and a leaf has height 1. Both are valid. You must use one convention consistently.

## **4. Why do we use&#x20;**`max()`**?**

Suppose a node has two subtrees:

```
          10
         /  \
        5    20
       /      \
      3        25
     /
    1
```

The left subtree has height 2.

The right subtree has height 1.

We want the longest path, so we choose the maximum:

\\[ H(10)=1+\max(2,1)=3 \\]

Why not add the heights?

Because the path from a node goes either left or right. It cannot simultaneously go down both subtrees.

This is why `max()` is essential in tree-height calculations.

# **Part 3. Understand recursion**

This is probably the most important part of this guide.

## **5. What is recursion?**

Recursion means a function calls itself to solve a smaller version of the same problem.

For example:

```
fn countdown(n: i32) {
    if n == 0 {
        return;
    }

    println!("{n}");

    countdown(n - 1);
}
```

Calling:

```
countdown(3);
```

Produces:

```
3
2
1
```

But how does this actually work?

Every recursive function needs two important things:

1. **Base case:** When should recursion stop?
2. **Recursive case:** How should the function break the problem into smaller problems?

Let's understand what happens internally.

## **6. How recursion works internally: Call Stack**

Consider:

```
fn calculate(n: i32) -> i32 {
    if n == 0 {
        return 0;
    }

    return n + calculate(n - 1);
}
```

Call:

```
let result = calculate(3);
```

The computer executes these calls:

**Phase 1: Going deeper**

1. `calculate(3)`

   Needs the result of `calculate(2)`.
2. `calculate(2)`

   Needs the result of `calculate(1)`.
3. `calculate(1)`

   Needs the result of `calculate(0)`.
4. `calculate(0)`

   Base case reached. Returns `0`.

**Phase 2: Returning**

1. `calculate(0)` returns `0`.
2. `calculate(1)` returns `1 + 0 = 1`.
3. `calculate(2)` returns `2 + 1 = 3`.
4. `calculate(3)` returns `3 + 3 = 6`.

Final result: 6

This is the key insight:

**Recursive calls go deeper first. Once the base case is reached, results return upward through the call stack.**

You will use this exact behavior when calculating tree heights.

## **7. Recursion has two directions**

Think of recursion as two phases.

**Going down**

Function calls itself with smaller problems.

```
3
↓
2
↓
1
↓
0
```

**Coming back**

Functions return their calculated results.

```
0 → 0
1 → 1
2 → 3
3 → 6
```

This distinction is important for binary trees:

- Going down: Visit left and right children.
- Coming back: Calculate the answer using the children's results.

# **Part 4. Apply recursion to binary trees**

## **8. How do we calculate tree height recursively?**

Remember our formula:

\\[ H(node)=1+\max(H(left),H(right)) \\]

And:

\\[ H(None)=-1 \\]

Let's convert this into an algorithm.

```
fn height(node) -> i32 {

    // 1. Base case
    if node is None {
        return -1;
    }

    // 2. Calculate left subtree height
    let left_height = height(left);

    // 3. Calculate right subtree height
    let right_height = height(right);

    // 4. Calculate current node height
    1 + max(left_height, right_height)
}
```

Notice what is happening.

We don't need to manually calculate the height of every node.

We simply ask:

- How tall is my left subtree?
- How tall is my right subtree?

The recursive function answers both questions.

Then the current node calculates its own height.

This is a very powerful pattern.

## **9. Let's trace an actual binary tree**

Consider:

```
          10
         /  \
        5    20
       / \
      3   7
     /
    1
```

We call:

```
height(root)
```

### **Step 1: Start at node 10**

```
          10
         /  \
        5    20
```

Node 10 cannot calculate its height yet.

It needs the heights of its children.

So it calls:

```
height(5)
height(20)
```

### **Step 2: Process node 5**

```
        5
       / \
      3   7
     /
    1
```

Node 5 needs the heights of nodes 3 and 7.

So it calls:

```
height(3)
height(7)
```

### **Step 3: Process node 3**

```
    3
   /
  1
```

Node 3 needs the height of node 1 and its missing right child.

### **Step 4: Process node 1**

```
1
```

Node 1 is a leaf.

Its left and right children are both `None`.

Therefore:

\\[ H(1)=1+\max(-1,-1)=0 \\]

Node 1 returns `0`.

### **Step 5: Return to node 3**

Node 3 receives:

```
Left height  = 0
Right height = -1
```

Therefore:

\\[ H(3)=1+\max(0,-1)=1 \\]

Node 3 returns `1`.

### **Step 6: Return to node 7**

Node 7 is also a leaf.

\\[ H(7)=1+\max(-1,-1)=0 \\]

Node 7 returns `0`.

### **Step 7: Return to node 5**

Node 5 now has both answers:

```
Left height  = 1
Right height = 0
```

Therefore:

\\[ H(5)=1+\max(1,0)=2 \\]

Node 5 returns `2`.

### **Step 8: Process node 20**

Node 20 is a leaf:

\\[ H(20)=0 \\]

### **Step 9: Finally return to node 10**

Now we have:

```
Left height  = 2
Right height = 0
```

Therefore:

\\[ H(10)=1+\max(2,0)=3 \\]

Final tree height = 3

## **10. Visualize the entire recursion**

Here is the same execution as a call tree:

```
height(10)
│
├── height(5)
│   │
│   ├── height(3)
│   │   ├── height(1)
│   │   │   ├── height(None) → -1
│   │   │   └── height(None) → -1
│   │   │
│   │   │   returns 0
│   │   │
│   │   └── height(None) → -1
│   │
│   │   returns 1
│   │
│   └── height(7)
│       ├── height(None) → -1
│       └── height(None) → -1
│
│       returns 0
│
│   returns 2
│
└── height(20)
    ├── height(None) → -1
    └── height(None) → -1

    returns 0

height(10) returns 3
```

Notice something important:

**The function calculates the children first and then calculates the parent.**

This is called *postorder processing*.

The traversal order is:

1. Left subtree
2. Right subtree
3. Current node

This pattern is extremely common in binary-tree problems.

# **Part 5. Understand subtree calculations**

## **11. What is a subtree?**

A subtree is a tree formed by choosing any node and including all its descendants.

Consider:

```
             10
            /  \
           5    20
          / \     \
         3   7     25
        /
       1
```

The subtree rooted at node 5 is:

```
        5
       / \
      3   7
     /
    1
```

The subtree rooted at node 20 is:

```
    20
      \
       25
```

The subtree rooted at node 3 is:

```
    3
   /
  1
```

Every node can be considered the root of its own subtree.

This gives us a powerful way of thinking:

Instead of solving a problem for the entire tree at once, solve it for each subtree.

## **12. How does recursion calculate subtree information?**

Suppose you want to know:

- Height of each subtree.
- Number of nodes in each subtree.
- Sum of values in each subtree.
- Whether each subtree is balanced.

All these problems can be solved using the same general structure.

```
fn solve(node) -> ResultType {

    if node is None {
        return base_value;
    }

    let left_result = solve(left);
    let right_result = solve(right);

    let current_result = combine(
        left_result,
        right_result
    );

    current_result
}
```

This is a recursive tree-processing pattern.

Let's see how it works in different problems.

## **13. Example A: Calculate the number of nodes**

Formula:

\\[ Count(node)=1+Count(left)+Count(right) \\]

For an empty node:

\\[ Count(None)=0 \\]

Example:

```
        10
       /  \
      5    20
     /
    3
```

Calculations:

```
Count(3)  = 1
Count(5)  = 1 + 1 + 0 = 2
Count(20) = 1
Count(10) = 1 + 2 + 1 = 4
```

Rust:

```
fn count_nodes(node: Option<&TreeNode>) -> i32 {
    match node {
        None => 0,

        Some(node) => {
            1 + count_nodes(node.left.as_deref())
              + count_nodes(node.right.as_deref())
        }
    }
}
```

## **14. Example B: Calculate the sum of all nodes**

Formula:

\\[ Sum(node)=node.val+Sum(left)+Sum(right) \\]

For an empty node:

\\[ Sum(None)=0 \\]

Example:

```
        10
       /  \
      5    20
```

Calculations:

```
Sum(5)  = 5
Sum(20) = 20
Sum(10) = 10 + 5 + 20 = 35
```

Rust:

```
fn sum_nodes(node: Option<&TreeNode>) -> i32 {
    match node {
        None => 0,

        Some(node) => {
            node.val
                + sum_nodes(node.left.as_deref())
                + sum_nodes(node.right.as_deref())
        }
    }
}
```

## **15. Example C: Calculate the maximum height**

Formula:

\\[ Height(node)=1+\max(Height(left),Height(right)) \\]

For an empty node:

\\[ Height(None)=-1 \\]

Rust:

```
fn height(node: Option<&TreeNode>) -> i32 {
    match node {
        None => -1,

        Some(node) => {
            let left = height(node.left.as_deref());
            let right = height(node.right.as_deref());

            1 + left.max(right)
        }
    }
}
```

See the similarity?

The recursive structure is almost identical.

Only the calculation and base case change.

# **Part 6. Understand depth vs height**

This is a common source of confusion in interviews.

## **16. Depth and height are different**

Consider:

```
             10
            /  \
           5    20
          /
         3
        /
       1
```

Let's calculate both.

| Node | Depth | Height |
| ---- | ----- | ------ |
| 10   | 0     | 3      |
| 5    | 1     | 2      |
| 20   | 1     | 0      |
| 3    | 2     | 1      |
| 1    | 3     | 0      |

### **Depth calculation**

Depth is calculated from the root downwards.

\\[ Depth(child)=Depth(parent)+1 \\]

For example:

```
Depth(10) = 0
Depth(5)  = 1
Depth(3)  = 2
Depth(1)  = 3
```

### **Height calculation**

Height is calculated from the bottom upwards.

\\[ Height(node)=1+\max(H(left),H(right)) \\]

For example:

```
Height(1)  = 0
Height(3)  = 1
Height(5)  = 2
Height(10) = 3
```

**Remember this distinction**

**Depth**

Root → Node

Top to bottom

**Height**

Node → Leaf

Bottom to top

## **17. Why does this matter?**

Different tree problems require different approaches.

| Problem                     | Main concept                   |
| --------------------------- | ------------------------------ |
| Maximum Depth (104)         | Height                         |
| Minimum Depth (111)         | Minimum distance to a leaf     |
| Balanced Binary Tree (110)  | Left and right subtree heights |
| Diameter (543)              | Subtree heights                |
| Level Order Traversal (102) | Depth / levels                 |

For example, in Maximum Depth, we calculate the height of the root.

In Balanced Binary Tree, we calculate the heights of the left and right subtrees at every node.

# **Part 7. Implement these concepts in Rust**

Now let's connect everything to actual LeetCode code.

## **18. Understand Rust's binary-tree node structure**

LeetCode generally provides this structure:

```
use std::rc::Rc;
use std::cell::RefCell;

#[derive(Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub val: i32,
    pub left: Option<Rc<RefCell<TreeNode>>>,
    pub right: Option<Rc<RefCell<TreeNode>>>,
}
```

Let's understand the important parts.

| Rust type    | Purpose                                      |
| ------------ | -------------------------------------------- |
| `Option`     | A child might not exist                      |
| `Rc`         | Allows multiple shared references            |
| `RefCell`    | Allows interior mutability                   |
| `borrow()`   | Gets an immutable borrow                     |
| `as_deref()` | Gets an optional reference to the inner node |

For example:

```
node.left.as_deref()
```

Allows us to pass a reference to the left child without transferring ownership.

You don't need to fully master `Rc` and `RefCell` before learning tree recursion. For now, understand how to access the children.

## **19. LeetCode 104: Maximum Depth of Binary Tree**

[LeetCode 104](https://leetcode.com/problems/maximum-depth-of-binary-tree/?utm_source=chatgpt.com)

Problem: Find the maximum number of nodes along the longest root-to-leaf path.

Example:

```
        3
       / \
      9   20
         /  \
        15   7
```

The longest path is:

```
3 → 20 → 15
```

It contains 3 nodes.

Answer: 3

### **Important difference in height conventions**

For this LeetCode problem, we'll use the number-of-nodes convention:

\\[ H(None)=0 \\]

\\[ H(leaf)=1 \\]

The formula becomes:

\\[ H(node)=1+\max(H(left),H(right)) \\]

### **Rust solution**

```

use std::rc::Rc;
use std::cell::RefCell;

impl Solution {
    pub fn max_depth(
        root: Option<Rc<RefCell<TreeNode>>>
    ) -> i32 {
        match root {
            None => 0,

            Some(node) => {
                let node = node.borrow();

                let left_height =
                    Self::max_depth(node.left.clone());

                let right_height =
                    Self::max_depth(node.right.clone());

                1 + left_height.max(right_height)
            }
        }
    }
}

```

### **Understand each line**

**1. Base case**

```
None => 0
```

If the node doesn't exist, its height is zero.

**2. Borrow the current node**

```
let node = node.borrow();
```

We access its value and children.

**3. Calculate left subtree height**

```
let left_height = Self::max_depth(node.left.clone());
```

We recursively calculate the left subtree.

**4. Calculate right subtree height**

```
let right_height = Self::max_depth(node.right.clone());
```

We recursively calculate the right subtree.

**5. Calculate current height**

```
1 + left_height.max(right_height)
```

We take the taller subtree and add the current node.

### **Complexity**

- Time: \\(O(n)\\), because every node is visited once.
- Auxiliary recursion space: \\(O(h)\\), where \\(h\\) is tree height.

For a balanced tree, recursion space is \\(O(\log n)\\). For a skewed tree, it is \\(O(n)\\).

# **Part 8. Apply subtree height to Balanced Binary Tree**

## **20. LeetCode 110: Balanced Binary Tree**

[LeetCode 110](https://leetcode.com/problems/balanced-binary-tree/?utm_source=chatgpt.com)

Now we can solve the problem that started this entire discussion.

A tree is height-balanced if:

\\[ |H(left)-H(right)|\leq 1 \\]

This condition must be true for every node.

Consider:

```
        3
       / \
      9   20
         /  \
        15   7
```

At node 3:

```
Left height  = 1
Right height = 2

Difference = |1 - 2| = 1
```

At node 20:

```
Left height  = 1
Right height = 1

Difference = |1 - 1| = 0
```

Both are balanced.

Therefore, the answer is `true`.

## **21. The important algorithmic insight**

There are two possible approaches.

**Approach A: Calculate height repeatedly**

For every node:

1. Calculate the left subtree height.
2. Calculate the right subtree height.
3. Check the difference.
4. Repeat for all nodes.

This can take \\(O(n^2)\\) time in a skewed tree.

**Approach B: Calculate height and check balance together**

This is better.

We use one recursive function that:

1. Calculates the left subtree height.
2. Calculates the right subtree height.
3. Checks whether their difference exceeds 1.
4. Returns the current height if balanced.
5. Returns a special value `-1` if unbalanced.

Why `-1`?

Because a valid height in our node-count convention is always zero or greater.

Therefore, `-1` can indicate that a subtree is already unbalanced.

This avoids recalculating heights.

## **22. Rust solution: Optimal approach**

```

use std::rc::Rc;
use std::cell::RefCell;

impl Solution {
    pub fn is_balanced(
        root: Option<Rc<RefCell<TreeNode>>>
    ) -> bool {
        Self::check_height(&root) != -1
    }

    fn check_height(
        node: &Option<Rc<RefCell<TreeNode>>>
    ) -> i32 {
        match node {
            None => 0,

            Some(node) => {
                let node = node.borrow();

                // Calculate left subtree height
                let left =
                    Self::check_height(&node.left);

                // Already unbalanced?
                if left == -1 {
                    return -1;
                }

                // Calculate right subtree height
                let right =
                    Self::check_height(&node.right);

                // Already unbalanced?
                if right == -1 {
                    return -1;
                }

                // Check current node balance
                if (left - right).abs() > 1 {
                    return -1;
                }

                // Return current subtree height
                1 + left.max(right)
            }
        }
    }
}

```

### **23. Dry run the algorithm**

Consider:

```
          10
         /  \
        5    20
       /
      3
     /
    1
```

We start at node 10.

**Step 1:** Calculate the left subtree.

```
        5
       /
      3
     /
    1
```

The function goes all the way down to node 1.

Then it returns:

```
Height(1) = 1
Height(3) = 2
Height(5) = 3
```

**Step 2:** Calculate the right subtree.

```
20
```

Returns:

```
Height(20) = 1
```

**Step 3:** Check node 10.

\\[ |3-1|=2 \\]

Since:

\\[ 2>1 \\]

Node 10 is unbalanced.

The function returns `-1`.

The final result:

```
false
```

Time complexity: O(n)

Every node is processed at most once.

Auxiliary recursion space is \\(O(h)\\).

# **Part 9. Understand common recursion patterns**

You will encounter these patterns repeatedly in LeetCode.

## **24. Four important patterns**

**Pattern 1: Return a value from children**

Example: Maximum depth.

```
1 + left.max(right)
```

Calculate something using child results.

**Pattern 2: Combine both subtrees**

Example: Number of nodes.

```
1 + left + right
```

Aggregate information from both sides.

**Pattern 3: Compare child results**

Example: Balanced Binary Tree.

```
(left - right).abs() <= 1
```

Check a condition using both subtrees.

**Pattern 4: Propagate special results**

Example: Balanced Binary Tree.

```
if left == -1 {
    return -1;
}
```

Stop further processing when a subtree fails.

## **25. How to think when solving a tree problem**

Whenever you see a binary-tree problem, ask yourself these five questions:

1. What information do I need from the left subtree?
2. What information do I need from the right subtree?
3. What should I return for an empty node?
4. How do I combine the left and right results?
5. What should I return to the parent node?

For example, in Maximum Depth:

| Question                   | Answer                 |
| -------------------------- | ---------------------- |
| Left subtree information?  | Left height            |
| Right subtree information? | Right height           |
| Empty node?                | 0                      |
| Combine?                   | `1 + max(left, right)` |
| Return?                    | Current subtree height |

This is a much more useful way to approach tree problems than memorizing solutions.

# **Part 10. Common mistakes you should avoid**

## **26. Mistake 1: Forgetting the base case**

Incorrect:

```
fn height(node) {
    height(left);
    height(right);
}
```

Without a base case, recursion never knows when to stop.

Correct:

```
match node {
    None => 0,
    Some(node) => {
        // recursive calls
    }
}
```

## **27. Mistake 2: Using addition instead of maximum**

Incorrect:

```
1 + left_height + right_height
```

This calculates something closer to a node-count aggregation, not height.

Correct:

```
1 + left_height.max(right_height)
```

## **28. Mistake 3: Checking only the root**

Consider:

```
          10
         /  \
        5    20
       /
      3
     /
    1
```

You might check the root and notice that the left and right heights differ.

But even if the root is balanced, one of its internal subtrees might not be balanced.

You must check every node.

## **29. Mistake 4: Confusing recursion with iteration**

Iteration uses loops:

```
for i in 0..10 {
    println!("{i}");
}
```

Recursion uses function calls:

```
fn solve(n: i32) {
    if n == 0 {
        return;
    }

    solve(n - 1);
}
```

In tree problems, recursion naturally follows the tree structure.

## **30. Mistake 5: Not understanding what a recursive function returns**

This is especially important.

When you write:

```
let left = height(node.left.clone());
```

You aren't receiving the entire left subtree.

You are receiving the result calculated for that subtree.

For example:

```
         10
        /
       5
      / \
     3   7
```

`height(5)` returns `2` using the node-count convention.

That single integer represents the height of the entire subtree rooted at 5.

This is the fundamental idea behind recursive tree algorithms.

# **Part 11. Complexity analysis**

You should understand how to analyze the time and space complexity of recursive tree algorithms.

## **31. Time complexity**

Suppose a tree contains `n` nodes.

For maximum depth:

```
height(node)
```

Each node is visited exactly once.

Therefore:

\\[ T(n)=O(n) \\]

For balanced binary trees, the height is approximately:

\\[ h=O(\log n) \\]

For a completely skewed tree:

\\[ h=O(n) \\]

## **32. Space complexity**

Every recursive call occupies space on the call stack.

The maximum number of simultaneously active calls depends on the tree height.

\\[ Space=O(h) \\]

**Balanced tree**

```
        8
      /   \
     4     12
    / \   / \
   2   6 10 14
```

O(log n) stack space

**Skewed tree**

```
1
 \
  2
   \
    3
     \
      4
       \
        5
```

O(n) stack space

One practical point: deeply skewed trees can cause stack overflow in recursive implementations. Iterative traversal may be preferable when tree depth can become extremely large.

# **Part 12. Your practical learning exercises**

Don't skip these exercises. The goal is to become comfortable calculating results without looking at the code.

## **Exercise 1: Calculate height manually**

Use the following tree:

```
          10
         /  \
        5    20
       / \
      3   7
     /
    1
```

Calculate the height of:

- Node 1
- Node 3
- Node 5
- Node 20
- Node 10

Use the edge-count convention for this exercise.

## **Exercise 2: Understand recursion return values**

Given:

```
fn height(node) -> i32 {
    match node {
        None => -1,
        Some(node) => {
            let left = height(node.left);
            let right = height(node.right);

            1 + left.max(right)
        }
    }
}
```

What will this function return?

```
       10
      /  \
     5    20
```

## **Exercise 3: Implement node counting**

Implement:

```
fn count_nodes(node: Option<&TreeNode>) -> i32
```

Expected result:

```
       10
      /  \
     5    20
```

Output:

```
3
```

## **Exercise 4: Implement maximum depth**

Solve:

[104. Maximum Depth of Binary Tree](https://leetcode.com/problems/maximum-depth-of-binary-tree/?utm_source=chatgpt.com)

Try implementing it without looking at the solution above.

## **Exercise 5: Implement balanced binary tree**

Solve:

[110. Balanced Binary Tree](https://leetcode.com/problems/balanced-binary-tree/?utm_source=chatgpt.com)

Try to implement the optimized solution with \\(O(n)\\) time complexity.

## **Exercise 6: Challenge yourself**

Solve:

[543. Diameter of Binary Tree](https://leetcode.com/problems/diameter-of-binary-tree/?utm_source=chatgpt.com)

Hint: At each node, calculate:

\\[ DiameterThroughNode=H(left)+H(right) \\]

Then maintain the maximum diameter found across all nodes.

This problem uses the same subtree-height concept you just learned.

# **Part 13. Recommended learning sequence**

Follow this progression rather than jumping directly into difficult tree problems.

## **Binary tree mastery roadmap**

1. **Tree fundamentals**

   Root, leaf, parent, child, subtree, depth and height.

   Start here
2. **Recursion fundamentals**

   Base cases, recursive calls, call stack and return values.
3. **Tree traversals**

   Preorder, inorder, postorder and level order.

   Practice: LeetCode 144, 94, 145, 102.
4. **Tree height and subtree calculations**

   Maximum depth, minimum depth, subtree aggregation.

   Practice: LeetCode 104, 111.
5. **Tree properties**

   Balanced trees, symmetry, equality and diameter.

   Practice: LeetCode 110, 101, 100, 543.
6. **Advanced binary trees**

   Path sums, lowest common ancestor, construction and BST operations.

   Practice: LeetCode 112, 124, 236, 105.

## **My advice: Develop the recursive thinking habit**

When solving a tree problem, don't immediately start writing Rust code.

First write this on paper:

```
1. What does my function calculate?

2. What is the base case?

3. What do I need from the left child?

4. What do I need from the right child?

5. How do I combine those results?

6. What do I return to my parent?
```

If you can answer these six questions, you can solve a surprisingly large number of binary-tree problems.

## **Let's test your understanding before moving forward**

**Knowledge check**

0/5 answered

**1. Using edge-count height, what is the height of a leaf node?**

-1

0

1

2

**2. What is the height of a node with left height 2 and right height 4?**

2

4

5

6

**3. When does a recursive height function stop?**

When it reaches the root

When both children exist

When it reaches None

When height equals 1

**4. Why do we calculate the left and right subtree heights first?**

Because the parent needs their results

To sort the tree

To avoid recursion

Because Rust requires it

**5. What is the time complexity of calculating tree height when every node is visited once?**

O(1)

O(log n)

O(n)

O(n²)

Check my answers

Once these concepts are clear, the next milestone is solving **LeetCode 104 → 110 → 543 in Rust without looking at solutions**. Those three problems will build a strong foundation in recursive binary-tree algorithms.