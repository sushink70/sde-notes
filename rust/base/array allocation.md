In Rust, **an array is stored wherever its owning value is stored**. It is not inherently stack-allocated or heap-allocated.

Let's look at examples.

## **1. Array on the stack (typical case)**

```
fn main() {
    let a: [i32; 5] = [10, 20, 30, 40, 50];
}
```

Here, `a` is a local variable, so its array data is typically stored on the stack.

**Stack memory**

**10**

**20**

**30**

**40**

**50**

Five i32 values, typically 20 bytes total.

## **2. Array on the heap**

You can allocate an array on the heap using `Box`.

```
fn main() {
    let a: Box<[i32; 5]> = Box::new([10, 20, 30, 40, 50]);
}
```

Now the array itself is heap-allocated.

**Stack memory**

`a` — Box pointer

**Heap memory**

**10**

**20**

**30**

**40**

**50**

## **3. What about Vec?**

A `Vec<T>` stores its elements in heap memory.

```
let v: Vec<i32> = vec![10, 20, 30, 40, 50];
```

The `Vec` metadata (pointer, length, capacity) is typically on the stack when it's a local variable. Its elements are on the heap.

## **4. Comparing the three**

| Type            | Metadata / owner      | Element storage |
| --------------- | --------------------- | --------------- |
| `[i32; 5]`      | Stack (typical local) | Stack           |
| `Box<[i32; 5]>` | Stack (Box pointer)   | Heap            |
| `Vec<i32>`      | Stack (Vec metadata)  | Heap            |

## **5. What about your original slice?**

```
let a = [10, 20, 30, 40, 50];
let s: &[i32] = &a[1..4];
```

Typically:

- `a`: array data on the stack.
- `s`: a fat pointer (data pointer + length), typically on the stack.
- `s` points into `a`; it doesn't allocate another array.

**Important takeaway:**

Rust does not define stack versus heap placement simply based on the type. Placement depends on how the value is stored, ownership, and compiler implementation choices.

If you want to go deeper, the next important topic is understanding **fat pointers, thin pointers, and how&#x20;**`&[T]`**,&#x20;**`&str`**,&#x20;**`Vec<T>`**, and&#x20;**`String`**&#x20;are represented in memory.**