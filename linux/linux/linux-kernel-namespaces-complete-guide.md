# Linux Kernel Namespaces: A Comprehensive, Systems-Level Guide

> **Purpose:** Build a durable mental model of Linux namespaces: what they isolate, how the kernel represents them, how processes create and enter them, how they interact with credentials and capabilities, how containers use them, and how to reason about their security and lifecycle.
>
> **Code scope:** The C and Rust programs in this guide are **userspace programs that invoke Linux namespace syscalls**. They demonstrate the real kernel interfaces. Kernel-internal C excerpts are separately labeled. Rust-for-Linux is covered separately because a userspace Rust program calling `unshare(2)` is not the same thing as implementing namespace internals in a Rust kernel module.

---

## Table of contents

1. [Start with the correct mental model](#1-start-with-the-correct-mental-model)
2. [What a namespace is—and is not](#2-what-a-namespace-is--and-is-not)
3. [The eight namespace types](#3-the-eight-namespace-types)
4. [Kernel architecture: from task to namespace object](#4-kernel-architecture-from-task-to-namespace-object)
5. [Namespace membership, sharing, and thread semantics](#5-namespace-membership-sharing-and-thread-semantics)
6. [The namespace system calls](#6-the-namespace-system-calls)
7. [Namespace handles, nsfs, identity, and lifetime](#7-namespace-handles-nsfs-identity-and-lifetime)
8. [User namespaces, credentials, mappings, and capabilities](#8-user-namespaces-credentials-mappings-and-capabilities)
9. [PID namespaces in depth](#9-pid-namespaces-in-depth)
10. [Mount namespaces in depth](#10-mount-namespaces-in-depth)
11. [Network namespaces in depth](#11-network-namespaces-in-depth)
12. [IPC namespaces in depth](#12-ipc-namespaces-in-depth)
13. [UTS namespaces in depth](#13-uts-namespaces-in-depth)
14. [Cgroup namespaces in depth](#14-cgroup-namespaces-in-depth)
15. [Time namespaces in depth](#15-time-namespaces-in-depth)
16. [How namespaces combine to make a container](#16-how-namespaces-combine-to-make-a-container)
17. [Security model and common misconceptions](#17-security-model-and-common-misconceptions)
18. [Inspecting and debugging namespaces](#18-inspecting-and-debugging-namespaces)
19. [C implementation: create a namespace sandbox](#19-c-implementation-create-a-namespace-sandbox)
20. [Rust implementation: create the same namespace sandbox](#20-rust-implementation-create-the-same-namespace-sandbox)
21. [Joining an existing namespace: C and Rust patterns](#21-joining-an-existing-namespace-c-and-rust-patterns)
22. [Kernel-internal C and Rust-for-Linux perspective](#22-kernel-internal-c-and-rust-for-linux-perspective)
23. [Failure modes, errno, and troubleshooting](#23-failure-modes-errno-and-troubleshooting)
24. [Performance, scalability, and operational considerations](#24-performance-scalability-and-operational-considerations)
25. [A disciplined way to reason about namespace problems](#25-a-disciplined-way-to-reason-about-namespace-problems)
26. [Hands-on experiments and exercises](#26-hands-on-experiments-and-exercises)
27. [Source-code reading map](#27-source-code-reading-map)
28. [Reference material](#28-reference-material)

---

# 1. Start with the correct mental model

The most useful way to understand namespaces is this:

**A namespace is a kernel-maintained context that changes how a task observes and operates on a particular class of system resource.**

A task running in a network namespace sees one network stack. A task running in a PID namespace sees one PID-numbering hierarchy. A task in a mount namespace sees one mount tree. These are separate mechanisms. Linux does not create one indivisible object called a *container namespace*.

A container is usually a process tree whose tasks have been assigned a coordinated set of namespace contexts, plus other isolation and resource-control mechanisms.

## 1.1 Think in terms of resource views

Imagine one Linux kernel serving three groups of processes:

```text
                         ONE LINUX KERNEL
                                |
              +-----------------+-----------------+
              |                 |                 |
          Host tasks        Container A       Container B
              |                 |                 |
          host view          view A             view B
              |                 |                 |
       host network       net namespace A   net namespace B
       host mount tree    mount namespace A  mount namespace B
       host PIDs          PID namespace A    PID namespace B
       host hostname      UTS namespace A    UTS namespace B
```

All three groups still use the same kernel. The namespaces cause selected kernel subsystems to present different views and maintain separate state. They do not create separate kernels.

## 1.2 A useful equation

A simplified container model is:

```text
container isolation
    = namespace-based resource views
    + cgroup-based resource accounting and limits
    + capabilities and credentials
    + filesystem/root filesystem construction
    + seccomp and other syscall policy
    + Linux Security Module policy
    + device and mount policy
    + process supervision and lifecycle management
```

Not every container uses every feature in the same way, but this equation prevents a common conceptual mistake: **namespaces alone are not a complete container security boundary**.

## 1.3 The three questions to ask about every namespace

When studying any namespace type, answer these questions in order:

1. **What resource is namespaced?** Identify the exact kernel objects or global-looking state that become separately visible or managed.
2. **Where is the namespace membership stored?** Usually the task's namespace proxy, but user-namespace membership is tied to credentials, and PID namespaces have special active/for-children semantics.
3. **Which authority controls it?** Ask which user namespace owns the namespace and which capability is checked for the operation.

These three questions explain most namespace behavior, including surprising permission failures.

---

# 2. What a namespace is—and is not

## 2.1 Definition

A namespace wraps a class of system resources in a distinct context. Tasks that refer to the same namespace generally see the same namespaced state. Tasks in different namespaces see separate views or separate instances of that state.

Examples:

- Two processes in the same UTS namespace see the same hostname.
- Two processes in different UTS namespaces can see different hostnames.
- Two processes in different network namespaces can both have an interface named `eth0`, because the interface-name space is scoped to each network namespace.
- Two processes in different PID namespaces can each see a process with PID `1`.

The exact semantics differ by namespace type. “Isolation” does not always mean a complete copy of every related kernel object.

## 2.2 Namespace versus virtualization

A virtual machine typically virtualizes hardware and runs a separate guest kernel. A Linux namespace does not do that.

```text
VIRTUAL MACHINE                         LINUX CONTAINER

+-----------------------+               +-----------------------+
| Guest applications    |               | Container processes   |
+-----------------------+               +-----------------------+
| Guest libraries       |               | Host-shared libraries |
+-----------------------+               +-----------------------+
| Guest kernel          |               | Same host kernel       |
+-----------------------+               +-----------------------+
| Virtual hardware      |               | Host hardware          |
+-----------------------+               +-----------------------+
| Hypervisor            |               | Namespace/cgroup/etc.  |
+-----------------------+               +-----------------------+
| Host kernel           |               | Host Linux kernel      |
+-----------------------+               +-----------------------+
```

A container can have a different root filesystem, process tree, hostname, and network stack while still executing system calls against the host kernel.

## 2.3 Namespace versus cgroup

Namespaces and cgroups answer different questions.

| Mechanism | Main question | Example |
|---|---|---|
| PID namespace | Which processes and PIDs can I see? | Container-local PID 1 |
| Network namespace | Which network devices, routes, sockets, and protocol state do I see? | Separate `eth0`, routes, and firewall rules |
| Mount namespace | Which mount tree do I see? | Container-specific `/proc`, `/sys`, and root filesystem mounts |
| User namespace | Which UID/GID and capabilities do I have in this user-namespace scope? | UID 0 in a child namespace mapped to an unprivileged host UID |
| Cgroup namespace | What cgroup hierarchy path is shown to me? | A process sees its cgroup as `/` |
| Cgroups | How much CPU, memory, I/O, or other controlled resource may this process group consume? | 2 CPUs and 512 MiB memory limit |

A cgroup namespace does **not** set CPU or memory limits. Those are cgroup controller functions.

## 2.4 Namespace versus `chroot`

`chroot(2)` changes a process's filesystem-root reference. It does not create a new mount namespace, does not isolate PIDs or networking, and is not by itself a security sandbox. A mount namespace controls the mount tree a task sees. A container runtime often combines a mount namespace with a root filesystem setup (`pivot_root(2)` or a carefully arranged `chroot(2)`), but these are distinct operations.

## 2.5 Namespace versus process isolation

A namespace does not necessarily hide every resource associated with a process. For example:

- A PID namespace virtualizes PID visibility, but `/proc` must be mounted in a way that corresponds to the intended PID namespace for tools to see the expected process list.
- A cgroup namespace virtualizes cgroup paths; it does not move the process to a different cgroup.
- A network namespace isolates network stacks, but it does not automatically create a route to the outside world.
- A mount namespace isolates mount topology, not the underlying disk contents or every way those contents can be accessed.

Always read the semantics of the particular namespace rather than generalizing from the word *isolation*.

---

# 3. The eight namespace types

Linux exposes eight namespace types through the familiar `CLONE_NEW*` flags.

| Type | Clone/unshare flag | Primary isolation | Important qualification |
|---|---|---|---|
| Cgroup | `CLONE_NEWCGROUP` | Cgroup-root view in `/proc` and cgroup mount reporting | Does not change cgroup membership or impose resource limits |
| IPC | `CLONE_NEWIPC` | System V IPC objects and POSIX message queues | It does not isolate all forms of interprocess communication |
| Network | `CLONE_NEWNET` | Network devices, protocol stacks, routes, firewall state, ports, and related network state | Interfaces and connectivity must be configured |
| Mount | `CLONE_NEWNS` | Mount-point hierarchy and mount propagation relationships | Underlying filesystem data may still be shared |
| PID | `CLONE_NEWPID` | PID numbering and process visibility | Membership is fixed when a process is created; joining affects future children |
| Time | `CLONE_NEWTIME` | Selected monotonic and boot-time clock views | Does not virtualize `CLOCK_REALTIME` |
| User | `CLONE_NEWUSER` | UID/GID mappings, capabilities, and user-namespace-scoped security identity | UID 0 inside is not host root |
| UTS | `CLONE_NEWUTS` | Hostname and NIS domain name | Does not create a separate kernel or separate DNS configuration |

Approximate upstream introduction points are useful when reading older kernels: mount namespaces date to Linux 2.4.19; UTS and IPC to 2.6.19; PID and network namespace support to the 2.6.24 era (network namespace implementation matured over subsequent releases); user namespaces became generally usable in Linux 3.8; cgroup namespaces arrived in 4.6; and time namespaces arrived in 5.6. These are historical orientation points, not a substitute for checking a target kernel's configuration and man-pages.

Availability depends on kernel configuration and kernel version. A kernel can be built without a particular namespace feature. The canonical overview is [`namespaces(7)`](https://man7.org/linux/man-pages/man7/namespaces.7.html).

---

# 4. Kernel architecture: from task to namespace object

This is the central architectural section. Learn this model before memorizing individual namespace details.

## 4.1 The task is the point of association

Linux represents schedulable execution contexts using `struct task_struct`. A process with multiple threads is represented by multiple tasks (threads) grouped into a thread group.

A task has, among many other fields, a pointer to its namespace proxy:

```text
struct task_struct
    |
    +---- nsproxy ----------------------+
    |                                   |
    |                                   v
    |                             struct nsproxy
    |                                   |
    |         +-------------------------+----------------------+
    |         |            |            |          |           |
    |         v            v            v          v           v
    |       uts_ns       ipc_ns       mnt_ns     net_ns    cgroup_ns
    |                                                               
    |                         +------------------+                  
    |                         | time_ns           |                  
    |                         | time_ns_for_children                  
    |                         +------------------+                  
    |                                                               
    |                         pid_ns_for_children                   
    |                                                               
    +---- cred -----------------------------> user_ns
```

This is a conceptual view, not a complete `task_struct` layout. The important distinction is that the user namespace is associated through credentials (`struct cred`), rather than being a normal pointer field in `struct nsproxy`.

The current mainline `include/linux/nsproxy.h` defines `struct nsproxy` with pointers for UTS, IPC, mount, PID-for-children, network, time, and cgroup namespaces. Its comments explicitly describe the PID namespace as an exception and explain that the proxy is shared by tasks that share the same namespace set. See the [mainline `nsproxy.h`](https://github.com/torvalds/linux/blob/master/include/linux/nsproxy.h).

## 4.2 A more complete conceptual architecture

```text
                             USER SPACE
  -------------------------------------------------------------------
  container runtime / systemd / unshare / nsenter / custom C or Rust
                                  |
                                  | clone3(), clone(), unshare(), setns()
                                  | open('/proc/<pid>/ns/...')
                                  v
  ============================ SYSCALL BOUNDARY =====================
                                  |
                                  v
                            KERNEL SPACE
  -------------------------------------------------------------------
                           syscall entry path
                                  |
                                  v
                         namespace validation
                  +---------------+----------------+
                  |                                |
                  v                                v
           credentials checks                flag/type checks
           capability checks                 hierarchy checks
           LSM/security hooks                thread-state checks
                  |                                |
                  +---------------+----------------+
                                  |
                                  v
                       namespace orchestration
                           kernel/nsproxy.c
                                  |
                    +-------------+-------------+
                    |                           |
                    v                           v
            task->nsproxy                  task credentials
                    |                           |
             struct nsproxy                struct cred
                    |                           |
        +-----------+-----------+               +----------+
        |           |           |               |          |
        v           v           v               v          v
      mnt_ns     net_ns       ipc_ns          user_ns   capabilities
        |           |           |               |
        v           v           v               v
     VFS/mount   net core    SysV/POSIX       ID maps and
     subsystem   networking  IPC subsystem    capability scope
        |
        +---- UTS, PID, cgroup, time namespace-specific subsystem objects
                                  |
                                  v
                        namespace object lifetime
                     references / active references / nsfs
```

The syscall path validates the requested operation and then coordinates the relevant subsystem-specific object creation or association. `kernel/nsproxy.c` is an orchestration point; the actual data and behavior live in the owning subsystems.

## 4.3 `struct nsproxy`

A simplified representation of the current mainline structure is:

```c
struct nsproxy {
    refcount_t count;

    struct uts_namespace *uts_ns;
    struct ipc_namespace *ipc_ns;
    struct mnt_namespace *mnt_ns;
    struct pid_namespace *pid_ns_for_children;
    struct net *net_ns;
    struct time_namespace *time_ns;
    struct time_namespace *time_ns_for_children;
    struct cgroup_namespace *cgroup_ns;
};
```

This is shown to explain the architecture. Do not paste it into an unrelated kernel source file and expect it to compile: the real definition depends on kernel headers, configuration, and the exact source revision.

Key ideas:

- `nsproxy` is an aggregation object. It groups the namespace pointers associated with a task context.
- Multiple tasks can share one `nsproxy` if they share the same namespace set.
- A task that creates or joins a different namespace set may need a new proxy.
- The proxy is reference-counted.
- Namespace objects have their own lifetimes and references. The proxy reference count is not the reference count of every namespace object.
- The user namespace is found through the task's credentials, such as `current_user_ns()`, not through an `nsproxy->user_ns` field.
- PID membership requires special treatment: `pid_ns_for_children` records where future children are to be created. The active PID namespace of an existing task is determined through PID structures and helpers such as `task_active_pid_ns()`.

Read [`include/linux/nsproxy.h`](https://github.com/torvalds/linux/blob/master/include/linux/nsproxy.h) and [`kernel/nsproxy.c`](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c) side by side.

## 4.4 Why a proxy exists

Without a grouping structure, the kernel would have to manage a collection of namespace pointers directly in every task and duplicate more namespace-switching logic.

`nsproxy` gives the kernel a unit that can be:

1. Shared by tasks with identical namespace memberships.
2. Copied when a task needs a changed namespace set.
3. Switched atomically under the appropriate task synchronization.
4. Released when no task references the proxy.

The namespace objects can still be shared independently. For example, two tasks can have different `nsproxy` objects but point to the same network namespace while differing in mount namespace.

## 4.5 Copy-on-change intuition

Suppose two tasks initially share a proxy:

```text
Task A ----+
           +---- nsproxy X ----> UTS X, NET X, MNT X, IPC X, ...
Task B ----+
```

Task A asks to create a new network namespace. The conceptual result is:

```text
Task A -------- nsproxy Y ----> UTS X, NET Y, MNT X, IPC X, ...
                                      |
                                      +-- newly created network namespace

Task B -------- nsproxy X ----> UTS X, NET X, MNT X, IPC X, ...
```

The unchanged namespace objects remain shared. Only the relevant membership is replaced in A's new namespace set.

This is why “copy namespace” does not mean “deep-copy every kernel resource.” The subsystem decides what creating that namespace means. A mount namespace copies mount topology; a network namespace creates a distinct network stack context; a UTS namespace copies hostname/domain strings; an IPC namespace creates separate IPC object tables.

## 4.6 Namespace common infrastructure and subsystem ownership

Many namespace types use common namespace infrastructure, including `struct ns_common` and namespace filesystem support. The common layer provides identity and namespace-file operations; it does not replace the subsystem-specific object.

Relevant source locations include:

- [`include/linux/ns_common.h`](https://github.com/torvalds/linux/blob/master/include/linux/ns_common.h)
- [`include/linux/nsproxy.h`](https://github.com/torvalds/linux/blob/master/include/linux/nsproxy.h)
- [`kernel/nsproxy.c`](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c)
- [`fs/nsfs.c`](https://github.com/torvalds/linux/blob/master/fs/nsfs.c)
- [`fs/proc/namespaces.c`](https://github.com/torvalds/linux/blob/master/fs/proc/namespaces.c)

The exact structures and helper names can evolve. Treat the source tree for the kernel you are studying as authoritative.

## 4.7 Where the real implementation lives

| Area | Important source locations to explore |
|---|---|
| Namespace orchestration | `kernel/nsproxy.c`, `include/linux/nsproxy.h` |
| Common namespace objects | `include/linux/ns_common.h`, `include/linux/ns/ns_common_types.h` |
| Namespace file system | `fs/nsfs.c`, `fs/proc/namespaces.c` |
| User namespace | `kernel/user_namespace.c`, `include/linux/user_namespace.h` |
| PID namespace | `kernel/pid_namespace.c`, `include/linux/pid_namespace.h`, `kernel/pid.c` |
| Mount namespace | `fs/namespace.c`, `fs/pnode.c`, `include/linux/mount.h` |
| Network namespace | `net/core/net_namespace.c`, `include/net/net_namespace.h` |
| IPC namespace | `ipc/namespace.c`, `include/linux/ipc_namespace.h` |
| UTS namespace | `kernel/utsname.c`, `include/linux/utsname.h` |
| Cgroup namespace | `kernel/cgroup/namespace.c`, `include/linux/cgroup.h` |
| Time namespace | `kernel/time/namespace.c`, `include/linux/time_namespace.h` |

A namespace implementation is not necessarily confined to one source file. The subsystem's read/write paths must consult the correct namespace context.

---

# 5. Namespace membership, sharing, and thread semantics

## 5.1 Linux has tasks and thread groups

The kernel's fundamental schedulable entity is a task. A userspace process can contain multiple threads, each represented by a task. Namespace-changing operations are described as applying to the calling thread/task, subject to restrictions that preserve invariants across shared resources.

Do not assume every namespace-changing syscall changes every thread in a multithreaded process. Conversely, do not assume every namespace operation is permitted from a multithreaded process.

Some operations are intentionally restricted:

- Changing user namespace membership with `setns()` is not permitted for a multithreaded process.
- Changing time namespace membership with `setns()` is not permitted for a multithreaded process.
- Changing user or mount namespace membership is restricted when filesystem attributes controlled by `CLONE_FS` are shared with another task.
- PID namespace changes affect future children, not the existing calling task.

These constraints are important when writing runtimes in languages or frameworks that create worker threads early.

## 5.2 `CLONE_THREAD` is not a namespace flag

`CLONE_THREAD` requests that a new task join the caller's thread group. It is different from `CLONE_NEWPID`, `CLONE_NEWNET`, or other namespace flags.

Several namespace creation combinations are forbidden with thread-sharing flags because the kernel must maintain coherent thread-group semantics. For example, `CLONE_NEWPID` cannot be combined with `CLONE_THREAD`; `CLONE_NEWUSER` cannot be combined with `CLONE_THREAD`.

## 5.3 The user namespace is special

The task's user namespace is part of its credential context. A credential object (`struct cred`) contains a pointer to its `user_ns`. Credentials also carry UID/GID values and capability sets.

This explains an important difference:

```text
non-user namespaces: commonly grouped through task->nsproxy
user namespace:      associated through task credentials
```

Changing the user namespace is therefore also a credentials operation, not merely replacing a pointer in `nsproxy`.

## 5.4 PID namespace membership is immutable for an existing process

A task's PID namespace is determined when that task is created. You cannot move an already-running task so that its own `getpid()` suddenly returns a different PID namespace's value.

Instead, `unshare(CLONE_NEWPID)` and `setns()` for PID namespaces configure the namespace in which subsequently created children will live. The kernel exposes this distinction through:

- `/proc/<pid>/ns/pid` — the task's active PID namespace.
- `/proc/<pid>/ns/pid_for_children` — the PID namespace that future children will enter.

This is one of the most important namespace exceptions to memorize.

## 5.5 Time namespace has a similar for-children concept

Time namespaces expose:

- `/proc/<pid>/ns/time` — the time namespace of the process.
- `/proc/<pid>/ns/time_for_children` — the time namespace assigned to future children.

`unshare(CLONE_NEWTIME)` creates a time namespace for children. The caller does not immediately begin using the new time namespace. This provides an opportunity to configure time offsets before a process enters it.

---

# 6. The namespace system calls

The central interfaces are `clone(2)`, `clone3(2)`, `unshare(2)`, `setns(2)`, and namespace-related `ioctl(2)` operations.

## 6.1 `clone()` and `clone3()`: create a task with selected namespaces

`clone()` creates a child task. Namespace flags tell the kernel to create new namespace objects for the child rather than reusing the parent's membership.

Conceptually:

```c
clone(child_fn, child_stack,
      CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWPID | SIGCHLD,
      child_argument);
```

The glibc `clone()` wrapper has a callback and stack argument. The raw Linux `clone` syscall interface differs by architecture. Do not confuse the wrapper signature with the raw syscall ABI.

`clone3()` uses a `struct clone_args`, which is easier to extend and supports newer features. It also supports flags such as `CLONE_INTO_CGROUP` on supported kernels. `CLONE_INTO_CGROUP` places the child directly into a target cgroup v2 directory at creation; it is a cgroup feature, not a namespace type.

Typical creation logic:

```text
parent task
    |
    | clone3(flags = CLONE_NEWUSER | CLONE_NEWNET | CLONE_NEWPID ...)
    v
kernel validates flags and authority
    |
    +--> create new user namespace and credentials
    +--> create new network namespace
    +--> create new PID namespace for child
    +--> create/copy other requested namespace state
    |
    v
child starts in selected new namespace contexts
```

The actual internal order and helper calls are kernel implementation details. The important external rule is that the caller must satisfy the documented permission and combination constraints.

## 6.2 `unshare()`: change the caller's namespace context

`unshare(flags)` separates selected resources from resources shared with other tasks and can create new namespaces for the caller.

Example:

```c
if (unshare(CLONE_NEWNET) == -1) {
    perror("unshare");
    exit(EXIT_FAILURE);
}
```

After success, the calling task uses a new network namespace. Existing tasks sharing the old network namespace remain there.

However, PID and time namespaces are the major special cases:

```text
caller in old PID namespace
    |
    | unshare(CLONE_NEWPID)
    v
caller still in old PID namespace
future children target new PID namespace
    |
    | fork()
    v
child is PID 1 in new PID namespace
```

Similarly, `unshare(CLONE_NEWTIME)` configures the time namespace for children rather than immediately moving the caller.

`unshare()` also supports non-namespace flags, such as `CLONE_FILES` and `CLONE_FS`, which separate file-descriptor tables or filesystem attributes. These are related process-sharing primitives, not namespace types.

## 6.3 `setns()`: join an existing namespace

`setns(fd, nstype)` joins the namespace referred to by an open namespace file descriptor.

Example:

```c
int fd = open("/proc/1234/ns/net", O_RDONLY | O_CLOEXEC);
if (fd == -1)
    /* handle error */;

if (setns(fd, CLONE_NEWNET) == -1)
    /* handle error */;

close(fd);
```

With a namespace FD, one call changes one namespace membership. `nstype` is a type assertion: it ensures the FD refers to the expected namespace type.

Since Linux 5.8, `setns()` can also accept a PID file descriptor. In that form, `nstype` is a bitmask of namespace flags, and the caller can atomically join multiple namespace types associated with the target task. This is different from passing a `/proc/<pid>/ns/<type>` FD.

Important constraints:

- The caller must have the required authority in its own user namespace and in the user namespace that owns the target non-user namespace.
- Joining a user namespace requires `CAP_SYS_ADMIN` in the target user namespace. Successful entry grants capabilities in that target namespace, subject to the normal namespace model.
- A multithreaded process cannot change user namespace membership using `setns()`.
- A multithreaded process cannot change time namespace membership using `setns()`.
- Mount and user namespace joins have additional filesystem-sharing constraints.
- A PID namespace join affects future children, not the caller's active PID namespace.
- A process may only enter a descendant PID namespace; it cannot move back up to an ancestor PID namespace.

See [`setns(2)`](https://man7.org/linux/man-pages/man2/setns.2.html).

## 6.4 `ioctl()` on namespace FDs

Namespace file descriptors support operations defined in `linux/nsfs.h`, including:

| Operation | Purpose |
|---|---|
| `NS_GET_USERNS` | Obtain a file descriptor for the user namespace that owns a non-user namespace |
| `NS_GET_PARENT` | Obtain the parent of a hierarchical namespace, such as a PID or user namespace |
| `NS_GET_NSTYPE` | Identify the namespace type |
| `NS_GET_OWNER_UID` | Obtain the owner UID associated with a user namespace |

These are useful for inspection tools and runtime validation. The `NS_GET_PARENT` operation is meaningful for hierarchical namespaces; it is not a generic parent operation for every namespace type.

See [`ioctl_nsfs(2)`](https://man7.org/linux/man-pages/man2/ioctl_nsfs.2.html).

## 6.5 The usual creation APIs compared

| API | Creates new namespace? | Changes caller? | Primary use |
|---|---:|---|---|
| `clone()` with `CLONE_NEW*` | Yes | Child enters new namespace; PID namespace is naturally the child's active PID namespace | Create a child in a new namespace set |
| `clone3()` with `CLONE_NEW*` | Yes | Same general model as `clone()` | Modern extensible process creation |
| `unshare()` with `CLONE_NEW*` | Yes | Usually caller; PID and time are configured for children | Split caller from shared namespace state |
| `setns()` | No | Calling thread joins an existing namespace; PID/time have for-children semantics | Enter an existing container's namespace |
| `ioctl(NS_GET_...)` | No | No membership change | Inspect type, parent, or owner relationships |

## 6.6 Permission model: what authority is checked?

There is no single universal “namespace permission” rule. Creation and joining have different checks, and the relevant user namespace is part of the answer. The following is a practical orientation table; operation-specific restrictions and LSM/seccomp policy can add further checks.

| Operation | Typical authority requirement | Important nuance |
|---|---|---|
| Create a user namespace | Since Linux 3.8, no capability is normally required | Caller IDs must be mapped in the parent namespace; nesting/namespace limits and policy still apply |
| Create a non-user namespace | `CAP_SYS_ADMIN` in the user namespace that governs the operation | A user namespace can provide scoped authority for namespaces created/owned by it; host-global operations remain restricted |
| Join a user namespace with `setns()` | `CAP_SYS_ADMIN` in the target user namespace | Caller must be single-threaded and cannot re-enter its current user namespace |
| Join a mount namespace | `CAP_SYS_ADMIN` and `CAP_SYS_CHROOT` in caller's user namespace, plus `CAP_SYS_ADMIN` in the target mount namespace's owning user namespace | Cannot join while sharing `CLONE_FS` filesystem attributes with another task |
| Join a PID namespace | `CAP_SYS_ADMIN` in caller's user namespace and in the user namespace that owns the target PID namespace | Target must be a descendant; only future children enter it |
| Join a cgroup namespace | `CAP_SYS_ADMIN` in caller's user namespace and in the target cgroup namespace's owning user namespace | Does not change cgroup membership |
| Join network, IPC, UTS, or time namespace | Generally `CAP_SYS_ADMIN` in caller's user namespace and in the target namespace's owning user namespace | Time namespace joins have an additional multithreading restriction |

For exact checks, use the version-matched [`setns(2)`](https://man7.org/linux/man-pages/man2/setns.2.html), [`clone(2)`](https://man7.org/linux/man-pages/man2/clone.2.html), and [`user_namespaces(7)`](https://man7.org/linux/man-pages/man7/user_namespaces.7.html) documentation.

## 6.7 Ordering: user namespace first is a common pattern

A non-user namespace is owned by a user namespace. Capability checks for operations on that namespace are evaluated relative to the owning user namespace.

For an unprivileged container setup, the common sequence is:

```text
1. create or enter a new user namespace
2. write UID/GID mappings
3. create mount, PID, network, IPC, UTS, cgroup, and/or time namespaces
4. configure mount propagation and mounts
5. configure networking and other namespace-local resources
6. establish root filesystem and process environment
7. execute the container init process
```

Creating a user namespace first allows the process to gain capabilities scoped to that new user namespace. When it then creates non-user namespaces, those namespaces can be owned by that user namespace.

This does **not** grant host-wide `CAP_SYS_ADMIN`. It grants authority within the new user-namespace scope, subject to restrictions on operations involving host-global resources.

---

# 7. Namespace handles, nsfs, identity, and lifetime

## 7.1 `/proc/<pid>/ns/`

Each process has namespace entries under:

```text
/proc/<pid>/ns/
```

Common entries include:

```text
cgroup
ipc
mnt
net
pid
pid_for_children
time
time_for_children
user
uts
```

Example:

```bash
ls -l /proc/$$/ns
readlink /proc/$$/ns/net
readlink /proc/$$/ns/mnt
```

A link may look like:

```text
net:[4026531993]
```

The number is an inode-like namespace identity exposed through nsfs. It is useful for comparing namespace identity on the current system. Do not treat it as a globally permanent ID: inode numbers can be reused after an object is destroyed.

## 7.2 Opening a namespace FD

The `/proc/<pid>/ns/<type>` entry is a magic link. Opening it produces a file descriptor that refers to the namespace object.

```c
int nsfd = open("/proc/1234/ns/mnt", O_RDONLY | O_CLOEXEC);
```

Keeping the FD open pins the namespace object. The namespace can remain alive even when there are no member processes.

This allows a runtime to:

- Keep a namespace alive between process launches.
- Pass a namespace handle to another process over a UNIX domain socket.
- Re-enter the namespace later with `setns()`.
- Compare namespace identity using `fstat()`.

## 7.3 Bind-mounting a namespace handle

A namespace handle can be bind-mounted to a persistent path, for example:

```bash
mkdir -p /run/netns
mount --bind /proc/1234/ns/net /run/netns/example
```

This is one mechanism behind named network namespaces managed by `ip netns`. A persistent bind mount keeps the namespace alive and makes it easier to refer to by path.

A namespace FD or bind mount is a capability-like reference to a kernel object. Possessing the FD does **not** automatically grant permission to join it; `setns()` still performs permission checks.

## 7.4 Namespace lifetime is reference-driven

A simplified model is:

```text
last task leaves namespace
          |
          v
is there another reference/pin?
          |
    +-----+-----+
    |           |
   yes          no
    |           |
    v           v
namespace     namespace can be
remains       destroyed
alive
```

Other references can keep namespace objects alive, including:

- Open file descriptors referring to `/proc/<pid>/ns/*`.
- Bind mounts of namespace handles.
- Child user or PID namespaces for hierarchical namespace types.
- Non-user namespaces owned by a user namespace.
- A process's `pid_for_children` or `time_for_children` reference.
- A procfs mount associated with a PID namespace.
- An mqueue filesystem mount associated with an IPC namespace.

The exact lifetime rules vary by type. The rule “last process exits, therefore every namespace object is immediately destroyed” is incomplete.

## 7.5 Namespace references versus `nsproxy` references

Keep these separate:

```text
nsproxy reference count
    tracks references to the namespace-set aggregation object

namespace object references
    track references to each specific namespace object

namespace active references
    may track active users separately from passive pins

nsfs FD / bind mount
    can pin the namespace object independently of member tasks
```

The details are subsystem-specific. Read the relevant `get_*()` and `put_*()` helpers in the source code instead of assuming one universal refcount.

---

# 8. User namespaces, credentials, mappings, and capabilities

User namespaces are the most important namespace type for understanding the security model of unprivileged containers.

## 8.1 The central idea

A user namespace gives a task a user-namespace-relative view of user IDs, group IDs, and capabilities.

A process can be:

```text
Outside user namespace: UID 1000 (ordinary unprivileged account)
Inside child user namespace: UID 0 (namespace root)
```

This does not make the process root in the initial user namespace. It is root only in the child namespace's authority domain.

## 8.2 User namespaces are hierarchical

The initial user namespace is the root of a tree. A newly created user namespace has a parent: the user namespace of the creator at the time of creation.

```text
                 Initial user namespace
                    (host user namespace)
                      /             \
                     /               \
           User namespace A      User namespace B
                /                       |
               /                        |
       User namespace A1          User namespace B1
```

A task can enter a descendant user namespace if the permission requirements are met. User namespace nesting has a kernel-enforced depth limit; the long-standing documented limit is 32 levels. Creation is also subject to per-user namespace limits.

## 8.3 UID and GID mappings

A newly created user namespace starts without an effective mapping between its IDs and IDs in its parent namespace.

Two proc files define mappings:

```text
/proc/<pid>/uid_map
/proc/<pid>/gid_map
```

Each mapping line has three fields:

```text
<inside-start> <parent-start> <length>
```

Example:

```text
0 1000 1
```

This maps UID 0 inside the child user namespace to UID 1000 in the parent user namespace for a range of one ID.

A larger mapping may look like:

```text
0     100000  65536
```

This maps a range of 65,536 IDs in the child to a range beginning at 100,000 in the parent, subject to the kernel's mapping rules and the caller's authority.

Important mapping rules:

- Mapping files are normally written once for a newly created user namespace.
- Mapping ranges must obey the kernel's validity and overlap rules.
- The mapping is interpreted relative to the user namespace of the process that opens the mapping file, which matters for nested namespaces.
- The creator may need help from a process in the parent user namespace to establish broader mappings.
- A process can only use mapped IDs for operations that require those IDs.

## 8.4 The `setgroups` rule

When an unprivileged process creates a user namespace, it commonly writes `deny` to:

```text
/proc/<pid>/setgroups
```

before writing `gid_map`:

```text
deny
```

Then it writes `gid_map`.

Why? The kernel prevents a process from using a new user namespace to gain unsafe control over supplementary group membership in the parent namespace. Disabling `setgroups(2)` allows a restricted GID mapping to be installed without `CAP_SETGID` in the parent user namespace.

This denial is permanent for that user namespace and its descendants. If the design needs `setgroups(2)`, the mapping workflow must be designed accordingly and performed with the appropriate parent-namespace privilege.

## 8.5 Capabilities are scoped to a user namespace

Capabilities such as:

- `CAP_SYS_ADMIN`
- `CAP_NET_ADMIN`
- `CAP_SYS_TIME`
- `CAP_SYS_CHROOT`
- `CAP_SETUID`
- `CAP_SETGID`

are evaluated in a user-namespace context.

A task may hold `CAP_SYS_ADMIN` in a child user namespace but not in the initial user namespace. This enables it to administer resources governed by that child namespace without receiving unrestricted host administration privileges.

For example:

- A task with capabilities in the user namespace that owns its UTS namespace can change that namespace's hostname.
- A task can administer some network configuration in a network namespace owned by its child user namespace if it has the relevant capability there.
- A task with capabilities only in a child user namespace cannot automatically mount arbitrary block-device filesystems or reconfigure host-global kernel state.

The kernel checks the capability in the user namespace that owns the resource or namespace, in addition to other operation-specific checks.

## 8.6 Ownership of non-user namespaces

When a non-user namespace is created, the kernel associates it with the creator's user namespace. That owning user namespace is important for later permission checks.

Use:

```c
ioctl(namespace_fd, NS_GET_USERNS);
```

to obtain a reference to the user namespace that owns a non-user namespace, where supported and permitted.

This gives a useful model:

```text
user namespace A
      |
      +---- owns mount namespace M
      +---- owns network namespace N
      +---- owns IPC namespace I
      +---- owns UTS namespace U
      +---- owns cgroup namespace C
      +---- owns time namespace T
```

The user namespace is not the same thing as those namespaces. It defines a security authority scope for them.

## 8.7 Why “root in a container” is not host root

A process can have UID 0 and many capabilities inside a child user namespace while its mapped host identity remains an ordinary user. The kernel checks the namespace in which the operation is authorized.

However, do not overcorrect and claim user namespaces make every operation safe. Kernel vulnerabilities, incorrect ownership checks, exposed devices, dangerous mounts, overly broad capabilities, or host resources reachable through file descriptors can still create security risk.

## 8.8 User namespaces and filesystems

User namespaces interact with filesystem ownership and mount permission checks. Some filesystem operations are allowed for a process with `CAP_SYS_ADMIN` in the user namespace that owns its mount namespace; others remain restricted to a process with authority in the initial user namespace. The permitted filesystems and mount options have changed over kernel releases.

Do not assume that “CAP_SYS_ADMIN inside a user namespace” grants permission to mount every filesystem. Block-based filesystems and operations involving host-global resources have additional restrictions.

Useful references:

- [`user_namespaces(7)`](https://man7.org/linux/man-pages/man7/user_namespaces.7.html)
- [`capabilities(7)`](https://man7.org/linux/man-pages/man7/capabilities.7.html)
- [`credentials(7)`](https://man7.org/linux/man-pages/man7/credentials.7.html)

---

# 9. PID namespaces in depth

## 9.1 What is isolated?

A PID namespace isolates the PID number space and process visibility. Multiple PID namespaces can contain processes with the same numeric PID.

A process in a nested PID namespace has a PID in its own namespace and corresponding PIDs in each ancestor namespace where it is visible.

Example:

```text
Initial PID namespace

  PID 1  systemd
    |
    +-- PID 4200  container runtime
           |
           +-- PID 4210  container init
                    |
                    +-- PID 4211  app

Inside container PID namespace:

  PID 1  container init
    |
    +-- PID 2  app
```

The same task can be PID 4211 in the initial namespace and PID 2 inside the container namespace.

## 9.2 PID namespace hierarchy

PID namespaces form a tree. A process is visible in its own PID namespace and ancestor PID namespaces. A process in a child PID namespace cannot see processes that exist only in an ancestor namespace.

This means a process can descend into a child PID namespace for future children, but cannot move into an ancestor PID namespace.

## 9.3 PID 1 is special

The first process created in a new PID namespace becomes PID 1, the namespace's init process.

Its responsibilities include:

- Reaping orphaned descendant processes.
- Acting as the reparenting target for processes orphaned inside the namespace, unless a closer child subreaper applies.
- Serving as the essential init process for that PID namespace.

If the namespace's init process exits, the kernel sends `SIGKILL` to the remaining processes in that PID namespace. Subsequent attempts to create new processes in that dead namespace fail (commonly with `ENOMEM`).

PID 1 also has special signal-delivery behavior. A signal other than `SIGKILL` or `SIGSTOP` generally needs an installed handler before it can be delivered to namespace init by other namespace members or by ancestor-namespace processes, subject to the documented rules.

This is why container init processes and tiny init tools such as `tini` or `dumb-init` matter: PID 1 is not just an ordinary application process.

## 9.4 Why `unshare(CLONE_NEWPID)` does not change the caller's PID

A running task cannot change its own PID namespace membership. Otherwise `getpid()` and many assumptions made by libraries and applications would become inconsistent.

Therefore:

```text
process A: unshare(CLONE_NEWPID)
    - A stays in the current active PID namespace
    - the PID-for-children namespace changes

process A: fork()
    - child B is created in the new PID namespace
    - B sees itself as PID 1
```

The same conceptual rule applies when joining a PID namespace with `setns()`.

## 9.5 `/proc` must match the PID namespace

The process listing exposed by procfs depends on the PID namespace associated with the procfs mount. If a container has a new PID namespace but continues to use a procfs mount associated with the host PID namespace, tools inside it may show unexpected processes or PID information.

A typical container setup mounts a fresh procfs from a process in the target PID namespace after the namespace has been established:

```bash
mount -t proc proc /proc
```

This operation requires the appropriate capability in the user namespace that owns the PID namespace, as well as the mount permissions and mount namespace arrangement.

## 9.6 PID namespace and process APIs

Many kernel interfaces translate PIDs relative to the caller's PID namespace. This affects:

- `getpid()` and `getppid()`.
- `kill()` and process-directed operations.
- `/proc` process entries.
- PID-based wait and process-management operations.
- Some audit, tracing, and monitoring views.

A process may have multiple namespace-relative PID values. Never use a PID obtained in one namespace as though it were automatically meaningful in every other namespace.

## 9.7 PID namespace inspection

```bash
readlink /proc/self/ns/pid
readlink /proc/self/ns/pid_for_children
cat /proc/self/status | grep -E '^(Pid|PPid|NSpid):'
```

`NSpid` can display PID values across nested PID namespaces for a task, depending on kernel and procfs context.

Reference: [`pid_namespaces(7)`](https://man7.org/linux/man-pages/man7/pid_namespaces.7.html).

---

# 10. Mount namespaces in depth

Mount namespaces are central to container filesystem isolation, but they are also one of the easiest areas to misunderstand.

## 10.1 What is isolated?

A mount namespace isolates the mount tree seen by member tasks. It controls which filesystems are mounted at which mount points and how mount events propagate.

It does not automatically duplicate the file data. Two namespaces can have different mount trees that reference the same underlying filesystem or directory contents.

## 10.2 Mount tree model

```text
Mount namespace A                    Mount namespace B

/                                     /
|                                     |
+-- /proc (procfs A)                  +-- /proc (procfs B)
+-- /sys  (sysfs view A)              +-- /sys  (sysfs view B)
+-- /run  (tmpfs A)                   +-- /run  (tmpfs B)
+-- /app  (bind mount)                +-- /app  (different bind mount)
```

Both trees can refer to the same disk-backed data, but mount operations performed in one private tree need not appear in the other.

## 10.3 The four propagation states

Mount propagation is a property of a mount, not a property of the entire namespace.

| State | Receives mount/unmount events from peers? | Sends mount/unmount events to peers? | Bind-mountable? |
|---|---:|---:|---:|
| Shared | Yes | Yes | Yes |
| Slave | Yes, from its master peer group | No, not back to master | Yes |
| Private | No | No | Yes |
| Unbindable | No | No | No |

A mount can be both a slave of one peer group and a member of its own shared peer group. This is often described as *shared-and-slave*.

ASCII model:

```text
Shared peer group:

       +--------+      +--------+      +--------+
       | Mount A| <--> | Mount B| <--> | Mount C|
       +--------+      +--------+      +--------+
            mount/unmount events propagate both directions

Slave relationship:

       +-----------------------+
       | Shared master group   |
       +-----------------------+
                    |
                    | events flow down
                    v
              +-----------+
              | Slave     |
              +-----------+
                    |
                    X  events do not flow back to master

Private mount:

              +-----------+
              | Private   |
              +-----------+
              no propagation in or out
```

## 10.4 Why a new mount namespace may still propagate mounts

Creating a mount namespace starts with a copy of the parent's mount tree. The propagation relationships can be copied too. If the parent mount tree contains shared mounts, mount events may propagate across namespace boundaries.

This is a subtle but critical point:

**A new mount namespace does not automatically imply that all mount operations are isolated from the parent.**

On many modern Linux systems, systemd marks large portions of the host mount tree as shared. Container setup therefore commonly makes the new mount tree recursively private:

```bash
mount --make-rprivate /
```

or uses a suitable slave propagation arrangement when propagation from the host into the container is desired but propagation back is not.

The `unshare(1)` utility normally changes propagation to private in a new mount namespace unless configured otherwise. A program using the raw `unshare(2)` syscall must make the propagation decision itself.

## 10.5 Shared, slave, private, and unbindable examples

```bash
# Mark a mount shared
mount --make-shared /mnt

# Mark a mount slave
mount --make-slave /mnt

# Mark a mount private
mount --make-private /mnt

# Mark a mount unbindable
mount --make-unbindable /mnt

# Recursive variants apply to a subtree
mount --make-rshared /
mount --make-rslave /
mount --make-rprivate /
mount --make-runbindable /
```

Use `findmnt -o TARGET,PROPAGATION` or inspect `/proc/self/mountinfo` to understand the current propagation mode.

## 10.6 Mount namespace versus root filesystem

A mount namespace provides a different mount view, but it does not by itself create a minimal or secure root filesystem.

A runtime commonly performs operations such as:

1. Create or enter a mount namespace.
2. Make mount propagation private or slave as required.
3. Prepare a root filesystem directory tree.
4. Mount procfs, sysfs, tmpfs, bind mounts, and application volumes as appropriate.
5. Use `pivot_root(2)` or another carefully controlled root transition.
6. Detach the old root mount.
7. Set mount flags and read-only restrictions.
8. Drop capabilities and install syscall/security policies.

A mount namespace does not make host files inaccessible if they are still reachable through mounts, open file descriptors, or other permitted interfaces.

## 10.7 New mount API

The traditional `mount(2)` interface is still widely used. Linux also provides a newer mount API built around file descriptors, including:

- `fsopen(2)`
- `fsconfig(2)`
- `fsmount(2)`
- `open_tree(2)`
- `move_mount(2)`
- `mount_setattr(2)`

The new API enables more structured filesystem configuration and mount-tree manipulation. `mount_setattr(2)` can set mount attributes, including recursive changes, and is useful in container runtimes. It does not replace the need to understand mount namespaces and propagation.

Reference: [`mount_namespaces(7)`](https://man7.org/linux/man-pages/man7/mount_namespaces.7.html) and the kernel [shared subtree documentation](https://docs.kernel.org/filesystems/sharedsubtree.html).

---

# 11. Network namespaces in depth

## 11.1 What is isolated?

A network namespace isolates a network stack context, including the following kinds of state:

- Network devices and interface names.
- IPv4 and IPv6 protocol stacks.
- Routing tables and policy routing state.
- Neighbor tables (ARP and IPv6 neighbor discovery).
- Network firewall state, such as the namespace-local netfilter ruleset.
- Network sysctls associated with the namespace.
- Port-number space for sockets.
- Network-related `/proc` views.
- Abstract UNIX-domain socket namespace.
- Other network-stack-specific objects.

The precise set of objects is subsystem-dependent, but the key idea is that network operations resolve against the task's current network namespace.

## 11.2 Same interface name, different namespace

```text
Network namespace A                Network namespace B

lo                                lo
eth0                              eth0
vethA                             vethB
10.10.0.2/24                      10.20.0.2/24
route table A                     route table B
firewall rules A                  firewall rules B
TCP port 8080 in A                TCP port 8080 in B
```

Two processes can bind the same TCP port in different network namespaces because they do not share the same network port space.

## 11.3 A new network namespace starts with loopback down

A newly created network namespace has a loopback interface, but it is normally down. It does not automatically receive a configured external interface or Internet route.

A typical setup is:

```bash
ip netns add app
ip -n app link set lo up
```

A veth pair can connect two namespaces:

```text
        namespace A                         namespace B

      +-----------+                       +-----------+
      | veth-a    | <--------------------> | veth-b    |
      +-----------+                       +-----------+
             |                                  |
             +------------ L2 link -------------+
```

The host can connect a veth peer to a Linux bridge, configure routing/NAT, or connect it to another network namespace.

## 11.4 Physical network devices

A physical network device can reside in one network namespace at a time. When a network namespace is destroyed, physical devices assigned to it are moved back to the initial network namespace. Veth devices that belong to a namespace are destroyed when that namespace is freed.

This lifecycle distinction matters when designing host networking and container teardown.

## 11.5 Network namespace does not mean network access

Creating a network namespace gives a distinct networking context, not connectivity.

You still need to configure:

- Link state.
- IP addresses.
- Routes.
- DNS configuration and resolver access.
- Firewall rules.
- NAT or routing to an upstream network, when required.
- Bridge or veth connectivity.

An isolated network namespace with only loopback enabled is intentionally disconnected from external networks.

## 11.6 Named network namespaces

`ip netns` commonly manages named network namespace handles under `/var/run/netns` or `/run/netns`.

Examples:

```bash
ip netns list
ip netns add test-ns
ip netns exec test-ns ip link
ip netns exec test-ns ip addr
ip netns exec test-ns ip route
ip netns delete test-ns
```

The name is userspace management metadata. The kernel identity is the underlying namespace object and its nsfs reference.

Reference: [`network_namespaces(7)`](https://man7.org/linux/man-pages/man7/network_namespaces.7.html).

---

# 12. IPC namespaces in depth

## 12.1 What is isolated?

IPC namespaces isolate selected interprocess communication resources whose identity is not based on ordinary filesystem pathnames.

They include:

- System V message queues.
- System V semaphore sets.
- System V shared-memory segments.
- POSIX message queues.
- Associated IPC namespace settings and `/proc` views.

## 12.2 What is not automatically isolated?

IPC namespace isolation does not mean every IPC mechanism is private. Other mechanisms have separate access-control and namespace rules, for example:

- UNIX-domain sockets.
- Files and FIFOs.
- Shared files or `memfd` objects passed by file descriptor.
- `eventfd`, `signalfd`, and `timerfd` handles.
- Pipes.
- Shared memory obtained through mechanisms outside the IPC namespace's scope.

A file descriptor can be transferred between processes in different namespaces. Namespace isolation does not revoke authority already represented by an open FD.

## 12.3 IPC object visibility and cleanup

Objects created in one IPC namespace are visible to processes in that namespace but are not visible through the ordinary IPC lookup interfaces of other IPC namespaces.

When an IPC namespace is destroyed, its namespace-owned IPC objects are cleaned up. This helps prevent stale System V IPC objects from surviving container lifetimes.

## 12.4 Inspection

```bash
readlink /proc/self/ns/ipc
ipcs -a
cat /proc/sysvipc/msg
cat /proc/sysvipc/sem
cat /proc/sysvipc/shm
```

The relevant `/proc` views depend on the IPC namespace of the process reading them.

Reference: [`ipc_namespaces(7)`](https://man7.org/linux/man-pages/man7/ipc_namespaces.7.html).

---

# 13. UTS namespaces in depth

## 13.1 What is isolated?

A UTS namespace isolates two system identifiers:

- Hostname.
- NIS domain name.

These values are read or written using calls such as:

- `sethostname(2)`
- `gethostname(2)`
- `setdomainname(2)`
- `getdomainname(2)`
- `uname(2)`

## 13.2 Creation semantics

A new UTS namespace begins with the hostname and domain name copied from the creator's UTS namespace. A process with the appropriate capability in the user namespace that owns the UTS namespace can then change them.

Example:

```bash
unshare --uts sh -c 'hostname demo-container; hostname'
hostname
```

The child shell sees its new hostname; the host's UTS namespace hostname remains unchanged.

## 13.3 What UTS does not do

A UTS namespace does not automatically isolate:

- DNS resolver configuration files.
- Network interfaces.
- IP addresses or routes.
- Kernel version.
- The actual kernel instance.

Those are handled by other mechanisms or are shared kernel properties.

Reference: [`uts_namespaces(7)`](https://man7.org/linux/man-pages/man7/uts_namespaces.7.html).

---

# 14. Cgroup namespaces in depth

## 14.1 What is isolated?

A cgroup namespace virtualizes the view of cgroup paths shown through interfaces such as:

- `/proc/<pid>/cgroup`
- `/proc/<pid>/mountinfo`

When a new cgroup namespace is created, the process's current cgroup directories become the roots for the new namespace's view.

Example conceptual view:

```text
Host cgroup hierarchy:

/sys/fs/cgroup/
    |
    +-- system.slice/
          |
          +-- service-A/
                |
                +-- container-X/

Inside container-X's cgroup namespace:

/
```

The process did not move to a new cgroup just because it created a cgroup namespace. The namespace changed how the hierarchy is presented.

## 14.2 Cgroup namespace is not a resource controller

This distinction is essential:

```text
CLONE_NEWCGROUP  -> changes the cgroup path view
cgroup controllers -> apply CPU, memory, I/O, pids, and other limits
```

A runtime must configure the cgroup hierarchy and controllers separately.

## 14.3 `/proc/self/cgroup` is a view

The path shown in `/proc/self/cgroup` is relative to the root of the reader's cgroup namespace. It is not necessarily the absolute path that a host-level service manager sees.

This is why host-side container monitoring tools may show a different path from tools running inside the container.

Reference: [`cgroup_namespaces(7)`](https://man7.org/linux/man-pages/man7/cgroup_namespaces.7.html) and the kernel [cgroup v2 documentation](https://docs.kernel.org/admin-guide/cgroup-v2.html).

---

# 15. Time namespaces in depth

## 15.1 What is virtualized?

Time namespaces virtualize selected clock values:

- `CLOCK_MONOTONIC` and related coarse/raw variants.
- `CLOCK_BOOTTIME` and `CLOCK_BOOTTIME_ALARM`.

These clocks have per-namespace offsets relative to the initial time namespace.

## 15.2 What is not virtualized?

Time namespaces do **not** virtualize `CLOCK_REALTIME`. They are not a full virtual clock or a general-purpose wall-clock emulator.

They also do not mean a process gets a separate physical timer source. The kernel applies namespace offsets to the relevant clock views.

## 15.3 Why time namespaces exist

They are useful for checkpoint/restore and container migration. A restored process can observe monotonic or boot-time values that are consistent with its earlier execution environment, without changing the host's clock.

## 15.4 Creation and configuration

The normal creation operation is:

```c
unshare(CLONE_NEWTIME);
```

Like PID namespaces, the caller does not immediately enter the new time namespace. Future children enter it.

Offsets are exposed through:

```text
/proc/<pid>/timens_offsets
```

A new time namespace's offsets can be configured before the first process enters it. Once a process has entered the namespace, attempts to change offsets fail. Writing offsets requires `CAP_SYS_TIME` in the user namespace that owns the time namespace.

Example record format:

```text
monotonic <seconds> <nanoseconds>
boottime  <seconds> <nanoseconds>
```

Do not experiment with large offsets on a production workload: timers and timeout logic that use affected clocks will observe the shifted values.

Reference: [`time_namespaces(7)`](https://man7.org/linux/man-pages/man7/time_namespaces.7.html).

---

# 16. How namespaces combine to make a container

A container runtime coordinates many kernel features. The following diagram is a representative architecture, not a mandatory implementation sequence for every runtime.

## 16.1 Control plane and kernel data plane

```text
                       HOST / INITIAL NAMESPACES
+-------------------------------------------------------------------+
|                                                                   |
|  Container runtime (runc-like manager, systemd, custom runtime)    |
|       |                                                           |
|       | 1. resolve image/rootfs and container configuration       |
|       | 2. create cgroups and namespace contexts                  |
|       | 3. configure mounts and network                           |
|       | 4. install security policy                                |
|       v                                                           |
|  +---------------------------+                                     |
|  | clone3()/unshare()/setns()|                                     |
|  +---------------------------+                                     |
|       |                                                           |
|       v                                                           |
|  +---------------------------+                                     |
|  | Container init process    |  PID 1 inside container namespace  |
|  +---------------------------+                                     |
|       |                                                           |
|       +-- user namespace: UID/GID mapping and scoped capabilities  |
|       +-- PID namespace: process tree and PID view                 |
|       +-- mount namespace: rootfs and mount tree                   |
|       +-- network namespace: interfaces, routes, firewall          |
|       +-- IPC namespace: System V/POSIX IPC objects                |
|       +-- UTS namespace: hostname                                  |
|       +-- cgroup namespace: cgroup path view                       |
|       +-- optional time namespace: monotonic/boottime offsets       |
|                                                                   |
|  cgroup v2 hierarchy: CPU/memory/pids/I/O/resource controls       |
|  seccomp: syscall filtering                                       |
|  LSM: SELinux/AppArmor/other policy                                |
|  capabilities: reduce privileged operations                       |
+-------------------------------------------------------------------+
                                  |
                                  v
                         SHARED LINUX KERNEL
```

## 16.2 A container's process context

A representative container init task can be thought of as:

```text
container init task
  |
  +-- user namespace U
  |      +-- UID/GID maps
  |      +-- capability sets scoped to U
  |
  +-- PID namespace P
  |      +-- appears as PID 1 inside P
  |      +-- parent/child PID translation through ancestors
  |
  +-- mount namespace M
  |      +-- rootfs mount tree
  |      +-- procfs mounted for P
  |      +-- read-only and bind mounts
  |
  +-- network namespace N
  |      +-- loopback, veth, addresses, routes, firewall
  |
  +-- IPC namespace I
  +-- UTS namespace H
  +-- cgroup namespace C
  +-- optional time namespace T
  |
  +-- cgroup membership (separate from C)
  +-- seccomp filter
  +-- LSM label/profile
```

The cgroup namespace (`C`) and cgroup membership are deliberately shown as two distinct things.

## 16.3 Typical container creation sequence

A runtime often needs a parent/child handshake because an unprivileged user namespace's UID/GID maps are written after the namespace has been created. A high-level sequence is:

```text
Runtime parent                         Child / container side
-------------                          -----------------------
create child in user namespace  -----> child blocks on pipe/eventfd
write child uid_map
write child setgroups/gid_map
signal child to continue         -----> child continues
                                       create or use other namespaces
                                       make mount propagation safe
                                       prepare rootfs and mounts
                                       configure hostname
                                       configure network from host side
                                       mount procfs for target PID ns
                                       install policy / drop capabilities
                                       exec container init
```

There are multiple valid implementations. Some runtimes create namespaces in `clone3()`, others perform staged setup with `unshare()` and `setns()`. Network configuration is often performed from the host side by moving veth devices or using netlink in the target network namespace.

## 16.4 Why the host still controls the container

The host kernel still schedules the tasks, manages their memory, performs their syscalls, and enforces namespace and capability checks. The host runtime can observe and manage the processes through ancestor namespaces and host-side references.

This is why a container is a kernel isolation arrangement, not a separate operating-system instance.

---

# 17. Security model and common misconceptions

## 17.1 Namespaces are not a complete security boundary by themselves

A container with separate PID, network, mount, and UTS namespaces may still have dangerous privileges, devices, mounts, or syscalls available.

A production container design should evaluate at least:

- User namespace configuration and ID mappings.
- Effective, permitted, inheritable, ambient, and bounding capability sets.
- Seccomp syscall filtering.
- LSM policy such as SELinux or AppArmor.
- Mount flags, read-only paths, `nosuid`, `nodev`, and `noexec` where appropriate.
- Device access and device-cgroup policy.
- Cgroup resource limits and process-count limits.
- Host kernel attack surface and patch level.
- Whether sensitive file descriptors or sockets are passed into the container.
- Whether host paths, `/proc`, `/sys`, `/dev`, and runtime sockets are exposed.

## 17.2 `CAP_SYS_ADMIN` is broad, but namespace-scoped

`CAP_SYS_ADMIN` is historically broad. Its meaning depends on the user namespace in which it is held and the owner of the namespace/resource being manipulated.

A capability in a child user namespace is not automatically equivalent to that capability in the initial user namespace.

However, namespace-scoped capabilities still authorize powerful operations within their scope. A process with `CAP_SYS_ADMIN` in the user namespace owning its mount namespace may be able to perform many mount operations that affect processes sharing that mount namespace.

## 17.3 User namespaces reduce privilege; they do not eliminate risk

Unprivileged user namespaces are a powerful security feature, but they also expose more kernel functionality to unprivileged callers. That can increase the reachable kernel attack surface. Some distributions or hardened systems restrict unprivileged user namespace creation.

Security teams should evaluate the kernel version, distribution configuration, namespace limits, and threat model rather than assume one universal policy.

## 17.4 Do not leak powerful file descriptors

Namespaces do not erase authority conveyed by an open file descriptor. Examples of sensitive handles include:

- A host directory FD opened before entering a mount namespace.
- A privileged UNIX socket.
- A namespace FD that enables joining, subject to checks.
- A device FD.
- A writable file FD to a host resource.
- A cgroup directory FD.

A process may retain access to an object through an FD even if the object's pathname is no longer visible in its new mount namespace.

## 17.5 Network namespace is not a firewall by itself

A network namespace provides a separate stack. It does not necessarily prevent all communication. If the host configures a veth pair, bridge, route, or shared socket endpoint, traffic can flow according to those configurations and firewall policy.

## 17.6 Mount namespace is not a filesystem copy

A different mount tree can still expose host data through bind mounts or shared filesystems. A container runtime must carefully construct its root filesystem and decide what host paths are exposed.

## 17.7 PID namespace does not hide all process metadata from the host

Ancestor PID namespaces can see tasks in descendants. Host-level monitoring, process management, and resource accounting are expected to operate from the host's perspective.

## 17.8 Namespace limits are part of the attack-surface and reliability story

The kernel exposes per-user namespace limits under `/proc/sys/user/`, such as:

```text
max_cgroup_namespaces
max_ipc_namespaces
max_mnt_namespaces
max_net_namespaces
max_pid_namespaces
max_time_namespaces
max_user_namespaces
max_uts_namespaces
```

The exact files available depend on kernel version and configuration. These limits help prevent runaway namespace creation from exhausting kernel resources.

---

# 18. Inspecting and debugging namespaces

## 18.1 Inspect the current process

```bash
ls -l /proc/self/ns
for n in cgroup ipc mnt net pid pid_for_children time time_for_children user uts; do
    printf '%-18s ' "$n"
    readlink "/proc/self/ns/$n" 2>/dev/null || true
done
```

Compare two processes:

```bash
readlink /proc/1234/ns/net
readlink /proc/5678/ns/net
```

Matching device/inode identity indicates the same namespace object at that time. For robust programmatic comparison, use `stat()` or `fstat()` on namespace FDs rather than parsing the text form of `readlink()` output.

## 18.2 `lsns`

```bash
lsns
lsns -p 1234
lsns -t net
lsns -t pid
```

`lsns` is a util-linux tool that enumerates namespace references visible to the caller. Results depend on permissions and procfs visibility.

## 18.3 `unshare`

Useful experiments:

```bash
# UTS namespace
unshare --uts sh -c 'hostname isolated-host; hostname'

# Network namespace
unshare --net sh -c 'ip link; ip addr; ip route'

# Mount namespace
unshare --mount sh -c 'mount --make-rprivate /; findmnt'

# PID namespace: use a child process as PID 1
unshare --pid --fork --mount-proc sh -c 'echo "PID=$$"; ps -ef'

# User namespace with a simple root mapping (where permitted)
unshare --user --map-root-user id

# Multiple namespaces
unshare --user --map-root-user --mount --uts --ipc --net --pid --fork --mount-proc sh
```

`unshare(1)` is a userspace utility. Its behavior includes setup logic in addition to invoking the kernel syscall. For example, it may adjust mount propagation and handle user-ID mapping. The raw `unshare(2)` syscall does not automatically perform all of that utility-level work.

## 18.4 `nsenter`

`nsenter` enters namespaces of an existing target process:

```bash
nsenter -t 1234 -m -u -i -n -p sh
```

Options commonly include mount (`-m`), UTS (`-u`), IPC (`-i`), network (`-n`), PID (`-p`), cgroup (`-C`), and user (`-U`). The exact command behavior depends on util-linux version and whether it forks for PID namespace semantics.

## 18.5 Network namespace inspection

```bash
ip netns list
ip netns exec NAME ip link
ip netns exec NAME ip addr
ip netns exec NAME ip route
ip netns exec NAME ss -lntup
```

Also inspect from the host:

```bash
ip link
ip route
bridge link
```

## 18.6 Mount propagation inspection

```bash
findmnt -o TARGET,SOURCE,FSTYPE,PROPAGATION
cat /proc/self/mountinfo
```

In `mountinfo`, optional fields can include `shared:X`, `master:X`, `propagate_from:X`, and `unbindable`. Their presence explains propagation relationships.

## 18.7 User namespace mapping inspection

```bash
cat /proc/self/uid_map
cat /proc/self/gid_map
cat /proc/self/setgroups
cat /proc/self/status | grep -E '^(Uid|Gid|CapInh|CapPrm|CapEff|CapBnd|CapAmb):'
```

Remember that mapping files are interpreted relative to the user namespace of the process reading them. The same target mapping can appear differently to readers in different user namespaces.

## 18.8 Trace namespace syscalls

```bash
strace -f \
  -e trace=clone,clone3,unshare,setns,mount,umount2,pivot_root \
  unshare --user --map-root-user --pid --fork --mount-proc sh
```

This is an effective way to connect a runtime's command-line behavior to actual syscalls.

## 18.9 Use kernel tracing carefully

Advanced investigations can use ftrace, tracepoints, perf, BPF, or kernel debuginfo to inspect task creation, namespace switching, mount events, and networking behavior. Namespace internals are not all exposed through one stable tracepoint API, so tooling must be matched to the kernel build.

---

# 19. C implementation: create a namespace sandbox

This example demonstrates the real userspace syscall flow. It creates:

- A user namespace and a one-ID UID/GID mapping.
- UTS, IPC, network, mount, cgroup, and PID namespaces.
- A recursively private mount tree.
- A child process that becomes PID 1 in the new PID namespace.
- A fresh procfs mount for that PID namespace.
- A shell or command inside the new namespace set.

**Important limitations:** This is a learning program, not a production container runtime. It does not build a separate root filesystem, configure a veth pair, install seccomp, apply an LSM profile, configure cgroup resource limits, drop capabilities, or safely supervise a complex PID 1. The process continues to see the host's filesystem contents through its inherited root mount tree, even though its mount operations are isolated. Run it only in a disposable test environment.

## 19.1 Source: `ns_demo.c`

```c
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

static void die(const char *what)
{
    perror(what);
    exit(EXIT_FAILURE);
}

static void write_proc_file(const char *path, const char *value)
{
    int fd = open(path, O_WRONLY | O_CLOEXEC);
    if (fd == -1)
        die(path);

    size_t len = strlen(value);
    ssize_t written = write(fd, value, len);
    if (written == -1 || (size_t)written != len) {
        int saved = errno ? errno : EIO;
        close(fd);
        errno = saved;
        die("write proc file");
    }

    if (close(fd) == -1)
        die("close proc file");
}

static void map_current_user(void)
{
    uid_t outer_uid = getuid();
    gid_t outer_gid = getgid();
    char line[128];

    if (unshare(CLONE_NEWUSER) == -1)
        die("unshare(CLONE_NEWUSER)");

    /* This permanently disables setgroups() in this user namespace.
       It is the usual unprivileged setup before writing gid_map. */
    write_proc_file("/proc/self/setgroups", "deny");

    snprintf(line, sizeof(line), "0 %u 1\n", (unsigned) outer_uid);
    write_proc_file("/proc/self/uid_map", line);

    snprintf(line, sizeof(line), "0 %u 1\n", (unsigned) outer_gid);
    write_proc_file("/proc/self/gid_map", line);
}

int main(int argc, char **argv)
{
    char *default_argv[] = { "/bin/sh", NULL };
    char **child_argv = (argc > 1) ? &argv[1] : default_argv;

    map_current_user();

    /* Create other namespaces after entering the user namespace. */
    int flags = CLONE_NEWUTS | CLONE_NEWIPC | CLONE_NEWNET |
                CLONE_NEWNS | CLONE_NEWCGROUP | CLONE_NEWPID;

    if (unshare(flags) == -1)
        die("unshare(non-user namespaces)");

    /* Prevent mount events from propagating between this namespace
       and shared mounts in the parent mount namespace. */
    if (mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL) == -1)
        die("mount(MS_REC|MS_PRIVATE)");

    pid_t child = fork();
    if (child == -1)
        die("fork");

    if (child == 0) {
        if (sethostname("ns-lab", sizeof("ns-lab") - 1) == -1)
            die("sethostname");

        /* This child is PID 1 in the new PID namespace. */
        if (mount("proc", "/proc", "proc",
                  MS_NOSUID | MS_NODEV | MS_NOEXEC, NULL) == -1)
            die("mount(proc)");

        fprintf(stderr,
                "inside: pid=%ld uid=%ld gid=%ld hostname=ns-lab\n",
                (long) getpid(), (long) getuid(), (long) getgid());
        fflush(stderr);

        execvp(child_argv[0], child_argv);
        die("execvp");
    }

    int status;
    if (waitpid(child, &status, 0) == -1)
        die("waitpid");

    if (WIFEXITED(status))
        return WEXITSTATUS(status);
    if (WIFSIGNALED(status))
        return 128 + WTERMSIG(status);
    return EXIT_FAILURE;
}
```

## 19.2 Compile and run

```bash
gcc -Wall -Wextra -O2 -o ns_demo ns_demo.c

# Run an inspection command inside the namespaces
./ns_demo /bin/sh -c 'hostname; id; echo "PID=$$"; readlink /proc/self/ns/* 2>/dev/null'

# Or start a shell
./ns_demo
```

Inside the shell, inspect:

```bash
hostname
id
readlink /proc/self/ns/{user,uts,ipc,mnt,net,pid}
cat /proc/self/uid_map
cat /proc/self/gid_map
cat /proc/self/cgroup
ip link
ps -ef
```

Expected conceptual result:

- The process has UID 0 and GID 0 inside the user namespace if the mappings were installed successfully.
- `hostname` reports `ns-lab` inside the new UTS namespace.
- The first child in the new PID namespace has PID 1.
- The network namespace has its own loopback device, usually down until brought up.
- The IPC namespace has separate System V and POSIX message-queue state.
- The mount namespace has a separate mount tree, with propagation made recursively private.

## 19.3 Why the parent process is still outside the new PID namespace

The program calls `unshare(CLONE_NEWPID)` and then `fork()`. The caller's active PID namespace is unchanged. The newly forked child is the first process in the new PID namespace and therefore receives PID 1 there.

The parent waits for that child from its own PID namespace.

## 19.4 Why mapping is performed before creating the other namespaces

The example creates the user namespace first, maps the current host UID/GID into it, and then creates the other namespace types. The newly created non-user namespaces are owned by the user namespace in which they were created. This provides the process with authority scoped to those namespaces.

## 19.5 Why this is not a secure container

This example intentionally omits a separate root filesystem. It also does not apply a complete capability policy, seccomp policy, LSM policy, device policy, or cgroup limits. A mount namespace changes the mount tree; it does not make the underlying host filesystem disappear.

The example is for syscall learning, not for running untrusted workloads.

---

# 20. Rust implementation: create the same namespace sandbox

A Rust userspace program can call the same Linux syscalls. The kernel does not have a separate namespace mechanism for Rust: Rust calls `unshare(2)`, `fork(2)`, `mount(2)`, `sethostname(2)`, and `execve(2)` just as a C program does.

The example below uses the `libc` crate to make the syscall boundary explicit.

## 20.1 Project layout

```text
ns-lab-rust/
├── Cargo.toml
└── src/
    └── main.rs
```

`Cargo.toml`:

```toml
[package]
name = "ns-lab-rust"
version = "0.1.0"
edition = "2021"

[dependencies]
libc = "0.2"
```

## 20.2 Source: `src/main.rs`

```rust
use std::env;
use std::ffi::CString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::process;

fn write_proc_file(path: &str, value: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.write_all(value.as_bytes())?;
    Ok(())
}

fn check_syscall(result: libc::c_int, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    if result == -1 {
        Err(format!("{name}: {}", std::io::Error::last_os_error()).into())
    } else {
        Ok(())
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Capture host-visible IDs before entering the new user namespace.
    let outer_uid = unsafe { libc::getuid() };
    let outer_gid = unsafe { libc::getgid() };

    // Keep this program single-threaded during namespace setup.
    check_syscall(
        unsafe { libc::unshare(libc::CLONE_NEWUSER) },
        "unshare(CLONE_NEWUSER)",
    )?;

    // setgroups must be denied before an unprivileged gid_map write.
    write_proc_file("/proc/self/setgroups", "deny")?;
    write_proc_file("/proc/self/uid_map", &format!("0 {outer_uid} 1\n"))?;
    write_proc_file("/proc/self/gid_map", &format!("0 {outer_gid} 1\n"))?;

    let namespace_flags = libc::CLONE_NEWUTS
        | libc::CLONE_NEWIPC
        | libc::CLONE_NEWNET
        | libc::CLONE_NEWNS
        | libc::CLONE_NEWCGROUP
        | libc::CLONE_NEWPID;

    check_syscall(
        unsafe { libc::unshare(namespace_flags) },
        "unshare(other namespaces)",
    )?;

    let root = CString::new("/")?;
    check_syscall(
        unsafe {
            libc::mount(
                std::ptr::null(),
                root.as_ptr(),
                std::ptr::null(),
                (libc::MS_REC | libc::MS_PRIVATE) as libc::c_ulong,
                std::ptr::null(),
            )
        },
        "make mount tree recursively private",
    )?;

    // Build command arguments before fork. After fork, the child should
    // proceed directly to setup and exec rather than doing complex work.
    let args: Vec<_> = env::args_os().skip(1).collect();
    let command = if args.is_empty() {
        vec![CString::new("/bin/sh")?]
    } else {
        args.iter()
            .map(|arg| CString::new(arg.as_os_str().as_bytes()))
            .collect::<Result<Vec<_>, _>>()?
    };

    let mut argv: Vec<*const libc::c_char> =
        command.iter().map(|argument| argument.as_ptr()).collect();
    argv.push(std::ptr::null());

    let hostname = CString::new("ns-lab")?;
    let proc_source = CString::new("proc")?;
    let proc_target = CString::new("/proc")?;
    let proc_type = CString::new("proc")?;

    let child = unsafe { libc::fork() };
    if child == -1 {
        return Err(std::io::Error::last_os_error().into());
    }

    if child == 0 {
        // This is the first child after CLONE_NEWPID, so it is PID 1.
        let hostname_rc = unsafe { libc::sethostname(hostname.as_ptr(), 6) };
        if hostname_rc == -1 {
            unsafe { libc::_exit(111) };
        }

        let mount_rc = unsafe {
            libc::mount(
                proc_source.as_ptr(),
                proc_target.as_ptr(),
                proc_type.as_ptr(),
                (libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC) as libc::c_ulong,
                std::ptr::null(),
            )
        };
        if mount_rc == -1 {
            unsafe { libc::_exit(112) };
        }

        unsafe {
            libc::execvp(command[0].as_ptr(), argv.as_ptr());
            libc::_exit(127); // execvp returns only on failure
        }
    }

    let mut status: libc::c_int = 0;
    if unsafe { libc::waitpid(child, &mut status, 0) } == -1 {
        return Err(std::io::Error::last_os_error().into());
    }

    if libc::WIFEXITED(status) {
        process::exit(libc::WEXITSTATUS(status));
    }
    if libc::WIFSIGNALED(status) {
        process::exit(128 + libc::WTERMSIG(status));
    }

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("namespace setup failed: {error}");
        process::exit(1);
    }
}
```

## 20.3 Build and run

```bash
cargo build --release

# Run a command inside the namespace set
target/release/ns-lab-rust /bin/sh -c 'hostname; id; echo "PID=$$"; ps -ef'

# Start an interactive shell
target/release/ns-lab-rust
```

The program requires a Linux system with the relevant namespace features enabled, procfs mounted, the `libc` crate available, and permission to create unprivileged user namespaces. A container, CI runner, or hardened host may block these operations.

## 20.4 Rust safety notes

The `libc` calls are `unsafe` because Rust cannot prove that raw pointers, C strings, syscall flags, or process-lifecycle assumptions are correct.

Additional considerations:

- Keep the setup process single-threaded.
- Do not create async runtimes or worker threads before performing operations with multithreading restrictions.
- Avoid complex allocation, logging, or lock-taking in a post-`fork()` child of a multithreaded program. The example prepares command arguments before `fork()` and uses `_exit()` on setup failure.
- A production Rust runtime should encapsulate file descriptors in RAII types and carefully model process ownership, child termination, and namespace handle lifetime.
- Prefer a well-maintained safe wrapper where it exposes the required kernel API and semantics; still understand the underlying syscalls and restrictions.

The C and Rust examples intentionally implement the same syscall sequence. The difference is language-level error handling and ownership—not different kernel namespace semantics.

---

# 21. Joining an existing namespace: C and Rust patterns

Creating a namespace and joining a namespace are different operations. Joining normally uses an FD opened from `/proc/<pid>/ns/<type>`.

## 21.1 C: join a target network namespace

```c
#define _GNU_SOURCE
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(void)
{
    int fd = open("/proc/1234/ns/net", O_RDONLY | O_CLOEXEC);
    if (fd == -1) {
        perror("open network namespace");
        return EXIT_FAILURE;
    }

    if (setns(fd, CLONE_NEWNET) == -1) {
        perror("setns network namespace");
        close(fd);
        return EXIT_FAILURE;
    }

    close(fd);
    puts("joined target network namespace");
    return EXIT_SUCCESS;
}
```

This changes the calling thread's network namespace. If the process is multithreaded, other threads should not be assumed to have changed membership.

## 21.2 Rust: join a target network namespace

With the `libc` crate:

```rust
use std::fs::OpenOptions;
use std::os::fd::AsRawFd;

fn join_network_namespace(pid: u32) -> std::io::Result<()> {
    let path = format!("/proc/{pid}/ns/net");
    let namespace_file = OpenOptions::new().read(true).open(path)?;

    let rc = unsafe { libc::setns(namespace_file.as_raw_fd(), libc::CLONE_NEWNET) };
    if rc == -1 {
        return Err(std::io::Error::last_os_error());
    }

    // `namespace_file` is closed automatically when it leaves scope.
    Ok(())
}
```

This function must be called in a context where changing the calling thread's network namespace is appropriate. It does not move the whole Rust process or all its threads as one atomic unit.

## 21.3 PID namespace joining is different

If the target FD refers to a PID namespace:

```c
setns(pid_ns_fd, CLONE_NEWPID);
```

then the calling task's active PID namespace does not change. New children are created in the target descendant PID namespace. A runtime usually forks after the join to create a process inside it.

## 21.4 User namespace joining changes credentials

Joining a user namespace affects the caller's credentials and capability context. It has stronger restrictions than joining a network namespace, including the multithreading restriction. Treat it as a privilege-boundary transition, not a routine context switch.

---

# 22. Kernel-internal C and Rust-for-Linux perspective

The previous two sections show userspace Rust and C calling syscalls. This section explains what is different when the code itself runs inside the kernel.

## 22.1 Kernel-internal C: namespace orchestration

The core namespace orchestration is implemented in C in `kernel/nsproxy.c`.

Representative source-level operations include:

- Creating a new namespace proxy and its associated namespace references.
- Copying or sharing namespace sets during task creation.
- Preparing a namespace set for `unshare()` or `setns()`.
- Switching `task_struct->nsproxy` with task synchronization.
- Releasing references when tasks exit or change namespace sets.

A simplified sketch of the switch operation is:

```c
/* Conceptual sketch of the kernel operation, not a replacement for source. */
void switch_task_namespaces(struct task_struct *task,
                            struct nsproxy *new_nsproxy)
{
    struct nsproxy *old_nsproxy;

    /* Acquire references/active state for the new namespace set. */
    if (new_nsproxy)
        nsproxy_ns_active_get(new_nsproxy);

    task_lock(task);
    old_nsproxy = task->nsproxy;
    task->nsproxy = new_nsproxy;
    task_unlock(task);

    /* Drop the old namespace-set reference after the pointer switch. */
    if (old_nsproxy)
        put_nsproxy(old_nsproxy);
}
```

The current source contains this general pattern in `switch_task_namespaces()`. The real implementation and helper availability are revision-dependent. See [`kernel/nsproxy.c`](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c).

Why the lock matters:

- Other kernel code may inspect another task's namespace proxy.
- The pointer must not be replaced while another reader is obtaining a reference without the required synchronization.
- The kernel must acquire references to the new namespace set before it becomes visible and release the old set after the switch.

The comments in `include/linux/nsproxy.h` describe the intended access rules: the current task changes its own namespace proxy; access to another task's proxy uses task locking and reference acquisition.

## 22.2 Creation is coordinated, not one giant namespace allocation

`create_new_namespaces()` in `kernel/nsproxy.c` orchestrates the creation/copying of requested namespace components. It delegates to subsystem helpers. For example:

```text
create_new_namespaces(flags, task, user_ns, fs)
    |
    +--> create/copy mount namespace when requested
    +--> create/copy UTS namespace when requested
    +--> create/copy IPC namespace when requested
    +--> create/copy PID-for-children namespace when requested
    +--> create/copy cgroup namespace when requested
    +--> create/copy network namespace when requested
    +--> create/copy time namespace when requested
    |
    v
return new nsproxy to caller
    |
    v
caller installs it under the correct synchronization
```

The real code contains error unwinding. If creating one requested namespace fails, previously acquired references and partially created objects must be released. This is a classic kernel resource-management problem: every successful allocation/reference acquisition must have a corresponding cleanup path.

## 22.3 Why user namespace is not in `struct nsproxy`

The user namespace is part of the task's credentials. The namespace orchestration code may prepare or switch credentials when a user namespace is changed. This is necessary because user IDs and capability sets are credential properties.

A reliable source-reading habit is:

```text
nsproxy.h       -> namespace-set fields
cred.h          -> credential fields, including user_ns
user_namespace.c -> user namespace implementation and mapping rules
```

Do not assume `task->nsproxy` contains every namespace-related association.

## 22.4 Kernel-internal C: where to look next

For an implementation-level study, trace the following paths in the exact kernel tree you are using:

```text
clone()/clone3()
  -> kernel clone implementation
  -> copy_process()
  -> copy_namespaces()
  -> create_new_namespaces()
  -> subsystem namespace creation helpers
  -> attach namespace state to child task

unshare()
  -> sys_unshare / unshare syscall implementation
  -> unshare_nsproxy_namespaces()
  -> create_new_namespaces()
  -> switch_task_namespaces()

setns()
  -> setns syscall implementation
  -> resolve namespace FD / pidfd
  -> validate type and capability rules
  -> prepare namespace set and credentials
  -> commit namespace set
```

Function names and source organization can change. Start with the syscall entry points and follow calls rather than searching only for a single symbol.

## 22.5 Rust-for-Linux: what Rust can and cannot claim here

Rust-for-Linux provides a `kernel` crate containing kernel APIs that have been ported or wrapped for Rust. Its documentation explicitly says that if a required C API has not been ported or wrapped, it should be wrapped first rather than bypassing the supported abstractions.

The documented kernel crate exposes areas such as task, credentials, files, filesystem, networking, memory management, and synchronization. A general, stable, high-level Rust namespace-management API equivalent to the complete C namespace internals should **not** be assumed to exist merely because Rust kernel modules are supported.

Therefore:

- The Rust code in this guide is a **userspace Rust program** calling the Linux syscall ABI through `libc`.
- The kernel's namespace orchestration and most subsystem namespace internals are still implemented in C.
- A Rust kernel module should use documented Rust kernel abstractions where available.
- If a Rust kernel component genuinely requires an internal namespace API that is not wrapped, the proper kernel-development direction is to add and review a safe Rust wrapper around the required C API, not to reach into undocumented `task_struct` fields with ad hoc raw pointers.
- A kernel module generally should not attempt to change the current task's namespace context as an application-level container mechanism. Namespace creation and joining are process-management operations exposed through syscalls and normally orchestrated by userspace runtimes.

Useful references:

- [Rust-for-Linux kernel crate documentation](https://rust-for-linux.github.io/docs/kernel/)
- [Current kernel Rust documentation](https://rust.docs.kernel.org/)
- [`include/linux/nsproxy.h`](https://github.com/torvalds/linux/blob/master/include/linux/nsproxy.h)
- [`kernel/nsproxy.c`](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c)

## 22.6 How to write kernel code that is namespace-aware

A kernel subsystem that handles namespaced state must obtain the correct namespace context from the task or object involved in the operation. It must not accidentally use a global singleton when the state is supposed to be namespace-local.

A disciplined approach:

1. Identify the resource being accessed.
2. Identify which namespace owns or scopes that resource.
3. Obtain the correct namespace from the current task or target object using the subsystem's established helper.
4. Perform capability and ownership checks in the correct user namespace.
5. Take references and locks according to the subsystem contract.
6. Ensure teardown handles namespace destruction and concurrent access.
7. Add tests that run the same operation from two different namespace contexts.

This is the core kernel engineering lesson: namespace awareness must be implemented at the resource access point, not just at process creation.

---

# 23. Failure modes, errno, and troubleshooting

Namespace operations can fail for policy, privilege, configuration, hierarchy, or resource reasons. Do not treat every failure as “need root.”

| Error | Common namespace-related explanation |
|---|---|
| `EPERM` | Missing capability in the caller's user namespace or the target namespace's owning user namespace; blocked by policy; missing mapping; restricted environment |
| `EINVAL` | Invalid flag combination; unsupported namespace type; wrong FD type; invalid namespace transition; kernel lacks a relevant configuration option |
| `ENOSPC` | Namespace creation limit reached (including per-user namespace limits on applicable kernels) |
| `EUSERS` | Historically used for exceeding user namespace nesting limits on older kernels; errno behavior changed across versions |
| `ENOMEM` | Memory/resource allocation failure; also used in the special case of attempting to create tasks in a PID namespace whose init process has exited |
| `EBUSY` | Operation conflicts with existing mount or resource state; meaning depends on syscall and context |
| `EACCES` | Access denied by permissions or namespace configuration; time namespace offsets are no longer writable after a process enters |

## 23.1 User namespace creation fails with `EPERM`

Check:

```bash
cat /proc/sys/user/max_user_namespaces
cat /proc/self/uid_map
cat /proc/self/gid_map
```

Also check whether:

- The kernel supports user namespaces.
- The distribution has restricted unprivileged user namespace creation.
- The process is in a chroot-like environment that violates `clone()` restrictions.
- The caller's effective UID/GID are mapped in the parent namespace.
- A seccomp filter blocks `unshare`, `clone`, or `clone3`.
- An outer container has disabled namespace creation.

## 23.2 `gid_map` write fails

Check the required order:

```text
unshare(CLONE_NEWUSER)
write "deny" to /proc/self/setgroups
write uid_map
write gid_map
```

The `setgroups` step is relevant for the common unprivileged mapping path. More advanced mappings may require a helper with authority in the parent user namespace.

## 23.3 `mount()` fails inside a user namespace

Possible causes include:

- The mount namespace is not owned by the current user namespace.
- The process lacks the required capability in the owning user namespace.
- The filesystem type is not permitted for a user-namespace mount.
- Mount propagation or mount-tree state makes the operation invalid.
- A seccomp or LSM policy blocks the operation.

Do not assume every filesystem can be mounted from a user namespace.

## 23.4 PID namespace seems to show host processes

Check whether procfs was mounted from a process in the intended PID namespace. A new PID namespace with an inherited procfs mount can produce confusing observations.

## 23.5 Mounts unexpectedly appear on the host

Inspect propagation:

```bash
findmnt -o TARGET,PROPAGATION
cat /proc/self/mountinfo
```

A shared mount can propagate mount events. Use the correct `--make-rprivate` or `--make-rslave` strategy, depending on whether one-way propagation is required.

## 23.6 Network namespace has no connectivity

Check:

```bash
ip link
ip addr
ip route
ip -6 route
```

Bring up `lo`, configure an interface, add routes, and create a host-side connection such as a veth pair if connectivity is desired.

## 23.7 PID namespace cannot create another child after init exits

This is expected. Once the PID namespace's init process exits, the kernel kills the remaining processes and future process creation in that PID namespace fails. The namespace cannot be revived by keeping only an FD open.

---

# 24. Performance, scalability, and operational considerations

## 24.1 Namespace creation has costs

Creating a namespace requires allocating kernel objects and often copying or initializing subsystem state. The cost depends heavily on namespace type.

- UTS state is relatively small.
- User namespace creation requires credential and mapping state.
- PID namespaces require PID allocation and hierarchical PID structures.
- Mount namespaces involve mount-tree cloning and propagation relationships, which can be substantial on hosts with many mounts.
- Network namespaces initialize significant networking state.
- IPC namespaces initialize their own IPC bookkeeping.

Do not assume a namespace operation is equivalent to a cheap integer assignment.

## 24.2 Share when isolation is not required

Tasks can share namespaces. A runtime should create only the namespace separation it needs. Excessive namespace creation can increase kernel memory usage, complexity, and operational overhead.

## 24.3 Namespace limits protect kernel resources

The `/proc/sys/user/` limits are per-user-namespace accounting controls for the number of namespace objects. Review them when a system legitimately creates many containers or when untrusted workloads may attempt namespace exhaustion.

## 24.4 Mount namespace creation can scale with mount-tree size

A host with a large and deeply nested mount tree can make mount namespace cloning expensive. Mount propagation also adds graph relationships that the kernel must maintain correctly.

## 24.5 Network namespace creation is not free

Networking subsystems initialize per-network-namespace state and run namespace-specific teardown. Drivers and network protocols must correctly handle objects moving between or disappearing with namespaces.

## 24.6 Cleanup and leaked references

A leaked namespace FD or bind mount can keep a namespace alive after its processes exit. This may be intentional (persistent named namespace) or a resource leak.

Operationally, inspect:

- Open namespace FDs.
- Bind mounts of namespace handles.
- Named network namespace handles.
- Processes that retain namespace FDs.
- Runtime teardown paths.

---

# 25. A disciplined way to reason about namespace problems

When debugging or designing a system, use this checklist rather than jumping immediately to `unshare()` or `setns()`.

## 25.1 Identify the resource

Be exact. Is the problem about:

- Process visibility?
- Mount points?
- Network devices or routing?
- UID/GID identity?
- Capabilities?
- IPC object IDs?
- Hostname?
- Cgroup path presentation?
- Monotonic clock values?

A namespace only changes the resource class it is designed to virtualize.

## 25.2 Identify the task

Which task is performing the operation? In a multithreaded application, identify the calling thread, not just the process name.

Ask:

- Is the task part of a thread group?
- Does it share `CLONE_FS` state?
- Does it share file descriptors?
- Did a language runtime create worker threads before namespace setup?
- Is the operation allowed for a multithreaded process?

## 25.3 Identify the current and target namespace

Inspect:

```bash
readlink /proc/<pid>/ns/<type>
```

For PID and time namespaces, inspect both the active namespace and the `*_for_children` namespace.

## 25.4 Identify the owner user namespace

For a non-user namespace, determine which user namespace owns it. Capability checks often depend on that relationship.

Do not stop at “the process is UID 0.” Determine:

- Which user namespace interprets that UID?
- Which user namespace owns the target namespace?
- In which namespace is the caller's capability effective?

## 25.5 Identify the exact operation

Creation, joining, and changing a future-child namespace are different operations:

- `clone3()` creates a task with selected namespace membership.
- `unshare()` creates a new namespace set for the caller, except for PID/time for-children semantics.
- `setns()` joins an existing namespace.
- PID/time namespace operations may configure the namespace used by future children.

## 25.6 Identify side effects and lifetime

Ask:

- Does a namespace FD pin the object?
- Is a bind mount holding it alive?
- Does the namespace have child namespaces?
- Does a procfs or mqueue mount hold a reference?
- What happens to devices or IPC objects at teardown?
- Does PID namespace init exit and kill all its processes?

## 25.7 Verify with evidence

Combine:

- `/proc/<pid>/ns/*`
- `uid_map`, `gid_map`, `setgroups`
- `/proc/<pid>/status`
- `/proc/<pid>/mountinfo`
- `/proc/<pid>/cgroup`
- `ip netns` / `ip link` / `ip route`
- `lsns`
- `strace`
- Source-code inspection

Do not infer a namespace state from only one command's output.

---

# 26. Hands-on experiments and exercises

These exercises are ordered to build an accurate mental model progressively. Use a disposable Linux VM or lab machine. Some operations may be disabled by distribution policy or by an outer container.

## Exercise 1: Compare namespace identities

Open two shells. Run:

```bash
readlink /proc/self/ns/*
```

Compare the outputs. Then create a UTS namespace in one shell:

```bash
unshare --uts sh
```

Inside it, compare `/proc/self/ns/uts` and `hostname`. Exit and compare the host values again.

**Reasoning goal:** identify which namespace changed and which ones stayed shared.

## Exercise 2: PID namespace and PID 1

Run:

```bash
unshare --pid --fork --mount-proc sh
```

Then:

```bash
echo "my PID is $$"
ps -ef
readlink /proc/self/ns/pid
readlink /proc/self/ns/pid_for_children
```

**Reasoning goal:** explain why a fork is involved and why the new process tree starts at PID 1.

## Exercise 3: Network namespace

Run:

```bash
unshare --net sh
ip link
ip addr
ip route
```

Bring up loopback:

```bash
ip link set lo up
```

**Reasoning goal:** distinguish a separate network stack from actual network connectivity.

## Exercise 4: Mount propagation

Inspect the current propagation state:

```bash
findmnt -o TARGET,PROPAGATION
```

Create a mount namespace and make it private:

```bash
unshare --mount sh -c 'mount --make-rprivate /; findmnt -o TARGET,PROPAGATION'
```

In a disposable VM, test bind mounts and observe whether mount events propagate. Do not experiment on critical host mount points.

**Reasoning goal:** prove that namespace separation and propagation separation are different concepts.

## Exercise 5: UID/GID mappings

Run:

```bash
unshare --user --map-root-user sh
```

Inside:

```bash
id
cat /proc/self/uid_map
cat /proc/self/gid_map
cat /proc/self/setgroups
```

Compare the inside UID with the host mapping.

**Reasoning goal:** explain why inside UID 0 can correspond to an ordinary outer UID.

## Exercise 6: Namespace lifetime

1. Create a long-lived process in a namespace.
2. Open `/proc/<pid>/ns/net` from another process and keep the FD open.
3. Terminate the last member process.
4. Check whether the namespace remains referenced.
5. Close the FD and inspect whether the namespace can be released.

Use `lsns` and namespace inode identity as evidence.

**Reasoning goal:** understand why namespace object lifetime is reference-driven.

## Exercise 7: Join a network namespace

Start a process in a network namespace and keep it alive. From another process, open its `/proc/<pid>/ns/net` handle and call `setns()`.

Compare the caller's network namespace before and after. Repeat from a multithreaded program and observe the distinction between the calling thread and the other threads.

**Reasoning goal:** understand that `setns()` acts on the calling thread and that namespace-specific restrictions differ.

## Exercise 8: Trace a runtime

Run `strace -f` around `unshare` or a container runtime and identify:

- The process-creation syscall.
- Namespace flags.
- User namespace mapping writes.
- Mount propagation changes.
- Procfs mount.
- Network configuration.
- Capability or seccomp setup.

**Reasoning goal:** connect high-level runtime configuration to kernel syscalls.

## Exercise 9: Read the kernel source

Read in this order:

1. `include/linux/nsproxy.h`
2. `kernel/nsproxy.c`
3. `kernel/user_namespace.c`
4. `kernel/pid_namespace.c`
5. `fs/namespace.c`
6. `net/core/net_namespace.c`
7. `fs/nsfs.c`

For each function, write down:

- Who calls it?
- What references does it acquire?
- What references does it release?
- Which capability checks occur before it?
- Which lock protects the state?
- What cleanup happens on failure?

**Reasoning goal:** think like a kernel engineer, not merely a syscall user.

---

# 27. Source-code reading map

A productive way to study namespaces in the Linux source tree is to read from the public interface down to the subsystem implementation.

## 27.1 Start with the UAPI and man-pages

Look at:

```text
include/uapi/linux/sched.h
include/uapi/linux/nsfs.h
man-pages/man7/namespaces.7
man-pages/man7/user_namespaces.7
man-pages/man7/pid_namespaces.7
man-pages/man7/mount_namespaces.7
```

Understand the flag values, syscall contracts, and user-visible behavior before reading internal code.

## 27.2 Follow namespace orchestration

```text
include/linux/nsproxy.h
kernel/nsproxy.c
```

Focus on:

- `struct nsproxy`
- `copy_namespaces()`
- namespace-creation helpers
- `unshare_nsproxy_namespaces()`
- `switch_task_namespaces()`
- cleanup and reference-management paths
- setns preparation and commit logic

Function names and internal paths can change as the kernel evolves.

## 27.3 Study one subsystem at a time

### User namespaces

```text
kernel/user_namespace.c
include/linux/user_namespace.h
kernel/cred.c
include/linux/cred.h
kernel/capability.c
```

Questions to answer:

- Where is the parent user namespace recorded?
- How are UID/GID extent mappings stored and validated?
- How are capabilities interpreted relative to a user namespace?
- How do credential replacement and reference counting work?

### PID namespaces

```text
kernel/pid_namespace.c
kernel/pid.c
include/linux/pid_namespace.h
include/linux/pid.h
```

Questions:

- How are PID namespaces linked hierarchically?
- How does a task receive PID values at each ancestor level?
- How is namespace init represented and cleaned up?
- How is the PID namespace for children selected?

### Mount namespaces

```text
fs/namespace.c
fs/pnode.c
include/linux/mount.h
```

Questions:

- How is the mount tree cloned?
- How are peer groups and master/slave propagation represented?
- What synchronization protects propagation relationships?
- How do `unshare`, `mount`, bind mounts, and mount moves interact?

### Network namespaces

```text
net/core/net_namespace.c
include/net/net_namespace.h
```

Questions:

- Which per-net operations initialize and tear down state?
- How are devices associated with a network namespace?
- What happens to devices when a namespace is destroyed?
- How do network namespace references interact with sockets?

### IPC namespaces

```text
ipc/namespace.c
ipc/msg.c
ipc/sem.c
ipc/shm.c
```

Questions:

- Which IPC tables are namespace-local?
- How are IPC objects cleaned up?
- How do POSIX message queues interact with the namespace lifetime?

## 27.4 Read the proc and nsfs interfaces

```text
fs/proc/namespaces.c
fs/nsfs.c
include/linux/ns_common.h
```

Questions:

- How does `/proc/<pid>/ns/<type>` resolve to a namespace object?
- How does opening the magic link pin the namespace?
- How is namespace identity represented?
- How do `NS_GET_PARENT`, `NS_GET_USERNS`, and `NS_GET_NSTYPE` work?

## 27.5 Use source history

Namespace internals change over time. For code-level claims:

- Record the kernel tag or commit hash you are studying.
- Use `git blame` to understand why a field or lock exists.
- Read the commit message when a security check or restriction looks surprising.
- Compare the source with the man-page version shipped with the target distribution.
- Do not transplant structure layouts or helper names between kernel versions without checking.

---

# 28. Reference material

The most useful references are the kernel source and the Linux man-pages. The man-pages describe the userspace contract; the kernel source explains one implementation revision.

## 28.1 Linux man-pages

- [namespaces(7)](https://man7.org/linux/man-pages/man7/namespaces.7.html) — overview, namespace types, namespace FDs, lifetime, limits.
- [user_namespaces(7)](https://man7.org/linux/man-pages/man7/user_namespaces.7.html) — hierarchy, mappings, capabilities, setgroups, ownership.
- [pid_namespaces(7)](https://man7.org/linux/man-pages/man7/pid_namespaces.7.html) — PID hierarchy, PID 1, visibility, `pid_for_children` semantics.
- [mount_namespaces(7)](https://man7.org/linux/man-pages/man7/mount_namespaces.7.html) — mount trees and propagation.
- [network_namespaces(7)](https://man7.org/linux/man-pages/man7/network_namespaces.7.html) — network stack isolation.
- [ipc_namespaces(7)](https://man7.org/linux/man-pages/man7/ipc_namespaces.7.html) — System V IPC and POSIX message queues.
- [uts_namespaces(7)](https://man7.org/linux/man-pages/man7/uts_namespaces.7.html) — hostname and NIS domain name.
- [cgroup_namespaces(7)](https://man7.org/linux/man-pages/man7/cgroup_namespaces.7.html) — cgroup path virtualization.
- [time_namespaces(7)](https://man7.org/linux/man-pages/man7/time_namespaces.7.html) — monotonic and boot-time offsets.
- [clone(2)](https://man7.org/linux/man-pages/man2/clone.2.html) — process creation flags.
- [setns(2)](https://man7.org/linux/man-pages/man2/setns.2.html) — joining namespaces.
- [unshare(2)](https://man7.org/linux/man-pages/man2/unshare.2.html) — separating the caller from shared resources.
- [ioctl_nsfs(2)](https://man7.org/linux/man-pages/man2/ioctl_nsfs.2.html) — namespace-FD introspection operations.
- [capabilities(7)](https://man7.org/linux/man-pages/man7/capabilities.7.html) — Linux capability model.
- [credentials(7)](https://man7.org/linux/man-pages/man7/credentials.7.html) — process credentials.
- [proc(5)](https://man7.org/linux/man-pages/man5/proc.5.html) — procfs interfaces.

## 28.2 Linux kernel documentation

- [Shared Subtrees](https://docs.kernel.org/filesystems/sharedsubtree.html) — mount propagation implementation and semantics.
- [Control Group v2](https://docs.kernel.org/admin-guide/cgroup-v2.html) — cgroup resource control.
- [User namespace sysctls](https://docs.kernel.org/admin-guide/sysctl/user.html) — namespace limits under `/proc/sys/user/`.

## 28.3 Linux kernel source

- [`include/linux/nsproxy.h`](https://github.com/torvalds/linux/blob/master/include/linux/nsproxy.h)
- [`kernel/nsproxy.c`](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c)
- [`include/linux/ns_common.h`](https://github.com/torvalds/linux/blob/master/include/linux/ns_common.h)
- [`fs/nsfs.c`](https://github.com/torvalds/linux/blob/master/fs/nsfs.c)
- [`fs/proc/namespaces.c`](https://github.com/torvalds/linux/blob/master/fs/proc/namespaces.c)

The `master` links move with mainline development. For reproducible study, switch to a specific Linux tag or commit and use that tree consistently.

## 28.4 Rust-for-Linux

- [Rust-for-Linux kernel crate docs](https://rust-for-linux.github.io/docs/kernel/)
- [Current Rust kernel documentation](https://rust.docs.kernel.org/)

These document the Rust APIs actually exposed by the kernel tree. Do not infer that every C subsystem API has a safe Rust wrapper.

---

# Final mental model: the concepts to retain

If you remember only the core architecture, retain these points:

1. **A namespace is a resource-specific kernel context, not a miniature operating system.**
2. **A task is associated with several independent namespace objects.** `nsproxy` groups many of them; the user namespace is tied to credentials.
3. **Namespaces are independently shareable.** Two tasks can share a network namespace and have different mount namespaces.
4. **PID and time namespaces have for-children semantics.** A running task cannot simply move its own active PID namespace.
5. **User namespaces define authority scope.** UID 0 inside a child user namespace is not host UID 0.
6. **Capability checks depend on the user namespace that owns the target namespace/resource.**
7. **Mount namespace isolation and mount propagation are separate concerns.** A new mount namespace can inherit shared propagation relationships.
8. **Namespace FDs are object references.** They can pin namespace lifetime and can be used with `setns()`, subject to permission checks.
9. **Cgroups are not namespaces.** Cgroup namespaces change the view; cgroup controllers enforce resource limits.
10. **Containers are composed systems.** Namespaces, cgroups, credentials, mounts, seccomp, LSM policy, and runtime supervision work together.
11. **Kernel internals are subsystem-owned.** `nsproxy.c` coordinates namespace sets; each subsystem implements its own namespace-specific state and teardown.
12. **Rust userspace syscall code and Rust kernel code are different.** Rust can call the same namespace syscalls from userspace, but kernel-internal namespace APIs must be explicitly wrapped and supported before Rust kernel code should use them.

The most effective way to become fluent is to take one operation—such as creating a new network namespace—then trace it through the syscall, permission checks, `nsproxy`, subsystem initialization, task association, `/proc` visibility, and final reference release. Repeat that for each namespace type. This builds a causal model of the kernel instead of a collection of disconnected facts.
