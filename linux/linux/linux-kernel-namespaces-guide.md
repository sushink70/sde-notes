# Linux Kernel Namespaces — The Complete Systems Guide

> Mental model first, then kernel data structures, then every namespace type in depth,
> then working C / Go / Rust code (userspace **and** kernel side), debugging, security and pitfalls.
> All diagrams are ASCII. Kernel snippets are abridged from the 5.x/6.x source tree; field names
> drift between versions, so treat them as *structural* references and verify against your tree
> (paths are given for every subsystem).

---

## Table of Contents

1. [The Mental Model](#1-the-mental-model)
2. [Taxonomy: the 8 Namespaces at a Glance](#2-taxonomy-the-8-namespaces-at-a-glance)
3. [Kernel Architecture: How Namespaces Are Wired Into a Task](#3-kernel-architecture-how-namespaces-are-wired-into-a-task)
4. [The Syscall Interface: clone, clone3, unshare, setns, ioctl_ns, pidfd](#4-the-syscall-interface)
5. [User Namespace (CLONE_NEWUSER) — the keystone](#5-user-namespace-clone_newuser--the-keystone)
6. [UTS Namespace](#6-uts-namespace-clone_newuts)
7. [IPC Namespace](#7-ipc-namespace-clone_newipc)
8. [PID Namespace](#8-pid-namespace-clone_newpid)
9. [Mount Namespace](#9-mount-namespace-clone_newns)
10. [Network Namespace](#10-network-namespace-clone_newnet)
11. [Cgroup Namespace](#11-cgroup-namespace-clone_newcgroup)
12. [Time Namespace](#12-time-namespace-clone_newtime)
13. [Ownership, Hierarchy, Lifetime and Reference Counting](#13-ownership-hierarchy-lifetime-and-reference-counting)
14. [procfs / nsfs Interfaces and Tooling](#14-procfs--nsfs-interfaces-and-tooling)
15. [How Containers Compose Namespaces (runc, pods, CNI)](#15-how-containers-compose-namespaces)
16. [What Namespaces Do NOT Isolate](#16-what-namespaces-do-not-isolate)
17. [C Implementations (userspace)](#17-c-implementations-userspace)
18. [C Implementations (kernel side)](#18-c-implementations-kernel-side)
19. [eBPF / Tracing and Namespaces](#19-ebpf--tracing-and-namespaces)
20. [Rust Implementations (userspace)](#20-rust-implementations-userspace)
21. [Go Implementation Notes](#21-go-implementation-notes)
22. [Rust in the Kernel (Rust-for-Linux)](#22-rust-in-the-kernel-rust-for-linux)
23. [Security Model, Attack Surface, Hardening](#23-security-model-attack-surface-hardening)
24. [Pitfalls and Gotchas Checklist](#24-pitfalls-and-gotchas-checklist)
25. [Version History](#25-version-history)
26. [Cheat Sheet](#26-cheat-sheet)
27. [Exercises to Cement the Mental Model](#27-exercises-to-cement-the-mental-model)
28. [References and Source Map](#28-references-and-source-map)

---

## 1. The Mental Model

### 1.1 One sentence

A **namespace** wraps a *global kernel resource* in an abstraction so that processes inside the
namespace see their own isolated instance of that resource. Changes made inside are visible to
members of the namespace and invisible to everybody else.

### 1.2 The better way to think about it: "virtual memory for names"

Virtual memory gives every process the illusion of its own address space by *indirecting every
address through a per-process page table*. Namespaces do the same for **identifiers and tables**:

| Concept            | Virtual memory                    | Namespaces                                       |
|--------------------|-----------------------------------|--------------------------------------------------|
| Thing being named  | virtual address                   | PID, hostname, interface, mount path, UID, ...   |
| Indirection object | page table (`mm_struct`)          | namespace object (`pid_namespace`, `net`, ...)   |
| Per-task pointer   | `task->mm`                        | `task->nsproxy->*_ns`, `task->cred->user_ns`     |
| Translation        | VA → PA                           | (ns, local id) → kernel object                   |
| Lifetime           | refcounted by tasks               | refcounted by tasks + files + mounts + sockets   |
| Isolation strength | protection bits                   | *view* isolation only (no resource limits!)      |

Every namespace-aware piece of kernel code follows one of **two patterns**:

1. **Per-namespace table.** The namespace *owns* the data structure
   (e.g. `ns->idr` for PIDs, `net->ipv4.fib_table_hash` for routes, `ipc_ns->ids[]`).
2. **Global table, namespace in the key.** One shared hash table, but every entry carries a
   pointer to its namespace and every lookup compares it (e.g. TCP socket hash compares
   `net_eq(sock_net(sk), net)`; the hash function mixes in the `net` pointer).

If you remember nothing else: **a namespace is a pointer that is threaded through lookups.**

### 1.3 Five invariants

1. **Namespaces are properties of *tasks* (threads), not processes.** Each `task_struct` has its
   own `nsproxy` pointer. (Threads in one process normally share it, but `unshare()`/`setns()`
   change only the *calling thread*. This is why Go needs `runtime.LockOSThread()` when
   switching netns.)
2. **Namespaces are created by `clone*()`/`unshare()` and joined with `setns()`.** There is no
   "create namespace" syscall by itself.
3. **Namespaces are reference counted objects**, not tied to the processes that created them.
   They live as long as *anything* holds a reference: a task, an open fd on `/proc/PID/ns/*`, a
   bind mount of that file, a socket (net), a mount (mnt/pid for `/proc`), a child namespace
   (user/pid).
4. **Every non-user namespace has an *owning user namespace*.** Privilege over a namespace is
   decided by `ns_capable(ns->user_ns, CAP_...)`. This is what makes *unprivileged containers*
   possible.
5. **Namespaces isolate *visibility*, not *consumption* or *privilege*.** Memory/CPU/IO limits
   are cgroups. Syscall filtering is seccomp. Mandatory access control is LSM. Capability
   dropping is credentials. A "container" is userspace glue over all of these.

### 1.4 What a namespace is NOT

* Not a VM and not a security boundary on its own (the kernel is shared; see §23).
* Not a resource controller (see cgroups).
* Not a filesystem (the *mount* namespace is the set of mounts, `/proc/PID/ns/*` are just
  handles).
* Not a process group. A process may be in many namespaces of different types independently.

---

## 2. Taxonomy: the 8 Namespaces at a Glance

| # | Name   | `CLONE_*` flag    | Hex flag      | Since  | Isolates                                                     | `/proc/PID/ns/` | Kernel struct            | Privilege to create        |
|---|--------|-------------------|---------------|--------|--------------------------------------------------------------|-----------------|--------------------------|----------------------------|
| 1 | Mount  | `CLONE_NEWNS`     | `0x00020000`  | 2.4.19 | Mount points (the mount tree seen by `/`)                    | `mnt`           | `struct mnt_namespace`   | `CAP_SYS_ADMIN`            |
| 2 | UTS    | `CLONE_NEWUTS`    | `0x04000000`  | 2.6.19 | Hostname, NIS domain name                                    | `uts`           | `struct uts_namespace`   | `CAP_SYS_ADMIN`            |
| 3 | IPC    | `CLONE_NEWIPC`    | `0x08000000`  | 2.6.19 | SysV IPC, POSIX message queues                               | `ipc`           | `struct ipc_namespace`   | `CAP_SYS_ADMIN`            |
| 4 | PID    | `CLONE_NEWPID`    | `0x20000000`  | 2.6.24 | Process IDs                                                  | `pid`, `pid_for_children` | `struct pid_namespace` | `CAP_SYS_ADMIN`     |
| 5 | Network| `CLONE_NEWNET`    | `0x40000000`  | 2.6.24 (~2.6.29 complete) | Devices, IP stacks, routes, firewall, ports, `/proc/net` | `net` | `struct net`          | `CAP_SYS_ADMIN`            |
| 6 | User   | `CLONE_NEWUSER`   | `0x10000000`  | 2.6.23 (complete in 3.8) | UID/GID/projid maps, capability scope       | `user`          | `struct user_namespace`  | **none** (unprivileged)    |
| 7 | Cgroup | `CLONE_NEWCGROUP` | `0x02000000`  | 4.6    | Root of the cgroup hierarchy seen by the task                | `cgroup`        | `struct cgroup_namespace`| `CAP_SYS_ADMIN`            |
| 8 | Time   | `CLONE_NEWTIME`   | `0x00000080`  | 5.6    | `CLOCK_MONOTONIC`, `CLOCK_BOOTTIME` offsets                  | `time`, `time_for_children` | `struct time_namespace` | `CAP_SYS_ADMIN`  |

Notes:

* `CLONE_NEWTIME` (`0x80`) overlaps the old `CSIGNAL` byte, so it is **only valid with `unshare()`
  and `clone3()`**, never with legacy `clone()`.
* "Privilege to create" means `CAP_SYS_ADMIN` in the caller's *current* user namespace. Combine
  with `CLONE_NEWUSER` and you get that capability in the **new** user namespace, which is why
  unprivileged `unshare -Urm` works.
* `pid_for_children` / `time_for_children` exist because for these two types
  `unshare()`/`setns()` **does not move the calling task**; it only changes where *future
  children* land (§8, §12).

### 2.1 Pseudo-namespaces you may hear about

* **Syslog/dmesg**, **keyring**, **device**, **LSM**, **audit** namespaces: *not* implemented as
  standalone namespaces in mainline (they have been proposed repeatedly). Containers approximate
  them with other mechanisms (`/dev/kmsg` filtering, `keyctl` session keyrings, device cgroup,
  AppArmor/SELinux namespaces, audit per-netns/loginuid rules).
* **IMA namespace**, **Landlock domains**, etc. are separate mechanisms, out of scope.

### 2.2 Initial namespaces

Every namespace type has an *initial* instance created at boot (`init_user_ns`, `init_net`,
`init_uts_ns`, `init_ipc_ns`, `init_pid_ns`, `init_cgroup_ns`, `init_time_ns`, plus the initial
mount namespace built in `init_mount_tree()`). `init_task.nsproxy = &init_nsproxy`. Typical
inode numbers you will see on a host:

```
$ ls -l /proc/1/ns
cgroup -> cgroup:[4026531835]
ipc    -> ipc:[4026531839]
mnt    -> mnt:[4026531841]
net    -> net:[4026531840]
pid    -> pid:[4026531836]
time   -> time:[4026531834]
user   -> user:[4026531837]
uts    -> uts:[4026531838]
```

These come from reserved inode constants (`PROC_UTS_INIT_INO = 0xEFFFFFFE`,
`PROC_USER_INIT_INO = 0xEFFFFFFD`, `PROC_PID_INIT_INO = 0xEFFFFFFC`, `PROC_CGROUP_INIT_INO = 0xEFFFFFFB`,
`PROC_TIME_INIT_INO = 0xEFFFFFFA`, `PROC_IPC_INIT_INO = 0xEFFFFFFF`, net = `0xF0000000`).
Namespaces created later get dynamically allocated inode numbers above that range.

---

## 3. Kernel Architecture: How Namespaces Are Wired Into a Task

### 3.1 The big picture

```
                                     +-----------------------------------------+
                                     |            struct task_struct           |
                                     |            (one per *thread*)           |
                                     |                                         |
                                     |  const struct cred   *cred  ------------+------> +------------------+
                                     |  struct nsproxy      *nsproxy ----+     |        | struct cred      |
                                     |  struct pid          *thread_pid -+--+  |        |  uid/gid/caps... |
                                     |  struct fs_struct    *fs          |  |  |        |  struct          |
                                     |  struct css_set      *cgroups     |  |  |        |  user_namespace  |
                                     |  struct files_struct *files       |  |  |        |   *user_ns ------+--+
                                     +-----------------------------------+--+--+        +------------------+  |
                                                                         |  |                                  |
        +----------------------------------------------------------------+  |                                  |
        |                                                                   v                                  v
        v                                                      +--------------------------+      +---------------------+
  +---------------------------+                                | struct pid               |      | struct              |
  | struct nsproxy            |                                |  level = N               |      | user_namespace      |
  |  refcount_t count         |                                |  numbers[0]={nr, init}   |      |  parent, level      |
  |  uts_ns   -----------------+--> struct uts_namespace       |  numbers[1]={nr, ns1}    |      |  owner kuid/kgid    |
  |  ipc_ns   -----------------+--> struct ipc_namespace       |  ...                     |      |  uid_map/gid_map    |
  |  mnt_ns   -----------------+--> struct mnt_namespace       |  numbers[N]={nr, active} |      |  ns (ns_common)     |
  |  pid_ns_for_children ------+--> struct pid_namespace       +--------------------------+      +---------------------+
  |  net_ns   -----------------+--> struct net
  |  time_ns  -----------------+--> struct time_namespace
  |  time_ns_for_children -----+--> struct time_namespace
  |  cgroup_ns ----------------+--> struct cgroup_namespace
  +---------------------------+
```

Critical observations:

1. **The user namespace is NOT in `nsproxy`.** It lives in the credentials (`task->cred->user_ns`),
   because it defines the meaning of UIDs/GIDs/capabilities, which are credential data.
2. **The PID namespace of a task is NOT in `nsproxy` either** (only `pid_ns_for_children` is).
   The task's *active* PID namespace is derived from its `struct pid`: the namespace in
   `pid->numbers[pid->level].ns` (`task_active_pid_ns(task)`).
3. **The cgroup namespace** is in `nsproxy`, but *membership in a cgroup* is in `task->cgroups`
   (`css_set`). The cgroup namespace only changes how the cgroup path is *rendered*.
4. `nsproxy` is **shared** between tasks. It is only duplicated when a task changes one of its
   namespaces (copy-on-write at the *set* level).

### 3.2 `struct nsproxy`  (`include/linux/nsproxy.h`)

```c
struct nsproxy {
    refcount_t             count;
    struct uts_namespace  *uts_ns;
    struct ipc_namespace  *ipc_ns;
    struct mnt_namespace  *mnt_ns;
    struct pid_namespace  *pid_ns_for_children;
    struct net            *net_ns;
    struct time_namespace *time_ns;
    struct time_namespace *time_ns_for_children;
    struct cgroup_namespace *cgroup_ns;
};
extern struct nsproxy init_nsproxy;
```

Sharing and copy-on-write:

```
 Before unshare(CLONE_NEWNET) in task B               After
 --------------------------------------               ----------------------------------

  task A ---+                                         task A ---+
            +--> nsproxy P (count=2) --> net0                    +--> nsproxy P (count=1) --> net0
  task B ---+                                         task B -----> nsproxy P' (count=1)
                                                                       uts_ns  = same as P
                                                                       ipc_ns  = same as P
                                                                       mnt_ns  = same as P
                                                                       net_ns  = NEW net1  <--
                                                                       ... (every other ns pointer
                                                                            gets an extra reference)
```

Access rules (`include/linux/nsproxy.h`):

* A task may read **its own** `current->nsproxy` without locking (only the task itself changes it).
* Reading **another** task's namespaces requires `task_lock(tsk)` (or RCU + `rcu_dereference`,
  see `task_nsproxy()` in recent kernels) because the target can `setns()`/`exit` concurrently.
* Changes use `switch_task_namespaces(tsk, new)` which takes `task_lock`, swaps the pointer and
  drops the old one (`put_nsproxy` → `free_nsproxy` when count hits 0).

### 3.3 `struct ns_common`  (`include/linux/ns_common.h`)

Every namespace embeds one. It is the *uniform handle* the VFS and syscalls work with:

```c
struct ns_common {
    struct dentry *stashed;                 /* cached nsfs dentry (atomic_long_t in newer kernels) */
    const struct proc_ns_operations *ops;   /* per-type vtable                                      */
    unsigned int inum;                      /* inode number shown in /proc/PID/ns/*                 */
    refcount_t count;                       /* the reference count of the namespace object          */
    /* >= 6.1x: also ns_id (64-bit unique id), ns_type, rb-tree/list nodes for ns tracking          */
};

struct proc_ns_operations {
    const char *name;                       /* "net", "mnt", "pid", ...                         */
    const char *real_ns_name;               /* "pid_for_children" etc.                          */
    int type;                               /* CLONE_NEWNET, ...                                */
    struct ns_common *(*get)(struct task_struct *task);     /* take a ref on task's ns          */
    void (*put)(struct ns_common *ns);                      /* drop ref                         */
    int  (*install)(struct nsset *nsset, struct ns_common *ns); /* setns(): validate + stage    */
    struct user_namespace *(*owner)(struct ns_common *ns);  /* NS_GET_USERNS                    */
    struct ns_common *(*get_parent)(struct ns_common *ns);  /* NS_GET_PARENT (pid, user only)   */
};
```

Each type provides one instance of the vtable, e.g.:

```c
const struct proc_ns_operations netns_operations = {
    .name      = "net",
    .type      = CLONE_NEWNET,
    .get       = netns_get,
    .put       = netns_put,
    .install   = netns_install,
    .owner     = netns_owner,
};
```

### 3.4 The nsfs filesystem — namespaces as files

`/proc/PID/ns/<type>` entries are **magic symlinks** (`proc_ns_get_link`) that resolve to an
inode in the internal pseudo-filesystem **nsfs** (`fs/nsfs.c`, `fs/proc/namespaces.c`).
Opening one yields a `struct file` whose `private_data`/inode maps back to the `ns_common`.

```
   userspace                          VFS                              kernel object
   ---------                          ---                              -------------
   open("/proc/123/ns/net")  --->  proc_ns_get_link()
                                       |  ns_ops->get(task)            task->nsproxy->net_ns
                                       |  (takes a reference)           (struct net)
                                       v
                                   ns_get_path_cb()
                                       |  ns->stashed dentry cached?   -- yes --> reuse inode
                                       v                                 no  --> alloc nsfs inode
                                   nsfs inode  <------ inode->i_private = ns_common *
                                   (st_ino == ns->inum)
                                       |
   fd  <----------------------------- struct file
       |
       +-- setns(fd, CLONE_NEWNET)  -> proc_ns_file(file)->ops->install(nsset, ns)
       +-- ioctl(fd, NS_GET_USERNS) -> ns->ops->owner(ns)
       +-- mount --bind /proc/self/ns/net /run/netns/foo   (pins the namespace)
       +-- fstat(fd) -> st_ino identifies the namespace (compare inode + st_dev)
```

Because namespace identity is an **inode**, two processes are in the same namespace iff
`stat()` of their `/proc/PID/ns/X` links returns the same `(st_dev, st_ino)`.

---

## 4. The Syscall Interface

### 4.1 The cast

| Syscall / interface | Since | Role |
|---|---|---|
| `clone(2)` / `clone3(2)` | 2.4.19 / 5.3 | Create a **new task** inside new namespaces (`CLONE_NEW*`) |
| `unshare(2)` | 2.6.16 | Move the **calling task** into new namespaces |
| `setns(2)` | 3.0 | Join an **existing** namespace through an fd |
| `ioctl_ns(2)` (`NS_GET_*`) | 4.9 | Query ownership / hierarchy / type through an ns fd |
| `pidfd_open(2)`, `clone3(CLONE_PIDFD)` | 5.3 | Handle to a process; `setns(pidfd, flags)` joins *several* namespaces of that process atomically (5.8) |
| `/proc/PID/ns/*` | 3.0 | Files representing a task's namespaces (§3.4) |
| `fsopen/fsmount/move_mount/open_tree/mount_setattr` | 5.2 / 5.12 | New mount API; relevant to mount ns, idmapped mounts |

### 4.2 Flag semantics

```c
CLONE_NEWNS     0x00020000
CLONE_NEWCGROUP 0x02000000
CLONE_NEWUTS    0x04000000
CLONE_NEWIPC    0x08000000
CLONE_NEWUSER   0x10000000
CLONE_NEWPID    0x20000000
CLONE_NEWNET    0x40000000
CLONE_NEWTIME   0x00000080   /* unshare() and clone3() only */
```

**Constraints enforced by the kernel**

| Combination / situation | Result |
|---|---|
| `CLONE_NEWIPC` + `CLONE_SYSVSEM` | `EINVAL` (can't share semaphore-undo lists across IPC namespaces) |
| `CLONE_NEWPID` + (`CLONE_THREAD` \| `CLONE_PARENT`) | `EINVAL` (a thread/sibling can't be PID 1 of a new ns) |
| `CLONE_NEWUSER` + `CLONE_FS` | `EINVAL` (clone) |
| `CLONE_NEWNS` + `CLONE_FS` | `EINVAL` (clone) |
| `unshare(CLONE_NEWUSER)` from a **multithreaded** process | `EINVAL` |
| `unshare(CLONE_NEWUSER)` when `chroot`-ed | `EPERM` (prevents chroot escape tricks) |
| `unshare(CLONE_NEWPID)` | Only `pid_ns_for_children` changes; caller stays |
| `unshare(CLONE_NEWTIME)` | Only `time_ns_for_children` changes |
| `setns(mntfd)` | Needs single-threaded fs (`current->fs->users == 1`), `CAP_SYS_CHROOT` + `CAP_SYS_ADMIN` |
| `setns(userfd)` | Single-threaded, not sharing `fs`, caller must have `CAP_SYS_ADMIN` in target; can't join own userns |
| `setns(pidfd_ns)` | Target must be same-or-descendant of caller's PID ns (can't go "up") |
| Any `CLONE_NEW*` except USER without `CAP_SYS_ADMIN` in current userns | `EPERM` |
| Exceeding `/proc/sys/user/max_*_namespaces` or nesting depth 32 | `ENOSPC` |

### 4.3 The kernel path of `clone()` with `CLONE_NEW*`

```
  clone()/clone3()                                      kernel/fork.c
       |
       v
  kernel_clone(args)
       |
       v
  copy_process()
       |
       +--> copy_creds(p, flags)            <-- CLONE_NEWUSER handled HERE (kernel/cred.c)
       |       +--> create_user_ns(new_cred)    new user_namespace; child cred gets full caps in it
       |
       +--> copy_namespaces(flags, p)       kernel/nsproxy.c
       |       |  no CLONE_NEW{NS,UTS,IPC,PID,NET,CGROUP,TIME}? -> share parent's nsproxy (get_nsproxy)
       |       |  CLONE_NEWIPC && CLONE_SYSVSEM?                -> -EINVAL
       |       |  !ns_capable(user_ns_of_child_cred, CAP_SYS_ADMIN) -> -EPERM
       |       v
       |    create_new_namespaces(flags, tsk, user_ns, tsk->fs)
       |       +--> copy_mnt_ns()      (clone_flags & CLONE_NEWNS)     fs/namespace.c
       |       +--> copy_utsname()     (CLONE_NEWUTS)                  kernel/utsname.c
       |       +--> copy_ipcs()        (CLONE_NEWIPC)                  ipc/namespace.c
       |       +--> copy_pid_ns()      (CLONE_NEWPID)  -> pid_ns_for_children
       |       +--> copy_cgroup_ns()   (CLONE_NEWCGROUP)               kernel/cgroup/namespace.c
       |       +--> copy_net_ns()      (CLONE_NEWNET)                  net/core/net_namespace.c
       |       +--> copy_time_ns()     (CLONE_NEWTIME)                 kernel/time/namespace.c
       |       (each: if flag unset -> get_*_ns(old); else create a fresh one; on error unwind)
       |
       +--> alloc_pid(p->nsproxy->pid_ns_for_children, set_tid, set_tid_size)
               (allocates one numeric id in EVERY level from the target ns up to init_pid_ns)
```

**Key ordering insight:** `copy_creds()` runs *before* `copy_namespaces()`. With
`CLONE_NEWUSER | CLONE_NEWNET`, the child's credentials already point at the *new* user
namespace and hold a full capability set in it by the time the `CAP_SYS_ADMIN` check runs, so the
unprivileged request succeeds. Without `CLONE_NEWUSER` the check is against the parent's user ns
and fails for unprivileged callers.

### 4.4 `unshare()` path

```
  ksys_unshare(flags)                                    kernel/fork.c
       |
       +--> check_unshare_flags()   expand implied flags:
       |        CLONE_NEWUSER  => implies CLONE_THREAD | CLONE_FS   (+ CLONE_VM, CLONE_SIGHAND)
       |        CLONE_NEWNS    => implies CLONE_FS
       |        multithread + CLONE_NEWUSER => EINVAL
       +--> unshare_fs()          (new fs_struct copy if CLONE_FS implied)
       +--> unshare_userns()      prepare_creds + create_user_ns   -> new_cred
       +--> unshare_nsproxy_namespaces(flags, &new_nsproxy, new_cred, new_fs)
       |        -> create_new_namespaces()    (same helper as clone)
       +--> commit:
               switch_task_namespaces(current, new_nsproxy)
               commit_creds(new_cred)        (if user ns)
```

Because `CLONE_NEWNS` implies un-sharing `fs_struct` (root, cwd, umask), the new mount ns copy
also gets a rewritten `root`/`pwd` pointing at the *copied* mounts.

### 4.5 `setns()` path

```
  SYSCALL setns(fd, nstype)                              kernel/nsproxy.c
       |
       |  fd is a pidfd?  -> flags select which of the target's namespaces to join (can be many)
       |  fd is an nsfs fd -> exactly one namespace, nstype (if non-zero) must match ops->type
       v
  prepare_nsset(flags, &nsset)        nsset = { flags, nsproxy(copy of current), fs (copy), cred }
       |
       v
  validate_ns()/validate_nsset()   for each ns:  ns->ops->install(&nsset, ns)
       |        e.g. netns_install():   ns_capable(net->user_ns, CAP_SYS_ADMIN) &&
       |                                 ns_capable(current_user_ns(), CAP_SYS_ADMIN)
       |              mntns_install():   + CAP_SYS_CHROOT, fs->users==1, sets nsset->fs root/pwd
       |              pidns_install():   sets nsset->nsproxy->pid_ns_for_children (NOT the caller!)
       |              userns_install():  replaces nsset->cred (new user_ns + full caps in it)
       |              timens_install():  sets time_ns_for_children
       v
  commit_nsset(&nsset)           switch_task_namespaces + commit_creds + set_fs_root/pwd
```

Atomicity: with a pidfd, either **all** requested namespaces are joined or none (staged in
`nsset`, committed together). With plain nsfs fds you must call `setns()` repeatedly and the
**order matters** (§4.6).

### 4.6 Correct order when joining several namespaces

```
 1. open ALL /proc/PID/ns/* fds first          (paths vanish/change after you switch mnt/pid)
 2. setns(user)    FIRST   -> gains CAP_SYS_ADMIN etc. inside the target userns so the rest succeed
 3. setns(net), setns(uts), setns(ipc), setns(cgroup), setns(time)
 4. setns(pid)             -> affects only children -> you must fork() afterwards
 5. setns(mnt)     LAST    -> changes what "/" and /proc mean; also needs fs unshared & CAP_SYS_CHROOT
 6. fork() + exec   (for pid ns to take effect)
```

If you `setns(user)` *before* the rest but the target `mnt` ns is owned by a *different* user ns
than the one you joined, the mount `install` will deny you. `nsenter(1)` has exactly this logic.

### 4.7 `ioctl_ns(2)` — navigating the hierarchy from userspace

From `<linux/nsfs.h>` (ioctl type `0xb7`):

| ioctl | Meaning | Returns |
|---|---|---|
| `NS_GET_USERNS`     (`_IO(0xb7,0x1)`) | owning user ns of this ns (or parent, for user ns fd) | new fd |
| `NS_GET_PARENT`     (`_IO(0xb7,0x2)`) | parent PID ns / parent user ns | new fd; `EPERM` if parent not reachable |
| `NS_GET_NSTYPE`     (`_IO(0xb7,0x3)`) | `CLONE_NEW*` constant of this ns | int |
| `NS_GET_OWNER_UID`  (`_IO(0xb7,0x4)`) | creator's euid for a user ns | `uid_t` in `*arg` |
| `NS_GET_MNTNS_ID`   (`_IOR(0xb7,0x5,__u64)`) | unique 64-bit mount ns id (use with `listmount`/`statmount`) | u64 |
| `NS_GET_PID_FROM_PIDNS`, `NS_GET_TGID_FROM_PIDNS`, `NS_GET_PID_IN_PIDNS`, `NS_GET_TGID_IN_PIDNS` (`0x6`..`0x9`) | translate PIDs across PID namespaces (5.x+) | pid |

(Code in §17.6.)

### 4.8 `clone3()` extras relevant to namespaces

```c
struct clone_args {
    __aligned_u64 flags;        /* CLONE_NEW* | CLONE_PIDFD | CLONE_INTO_CGROUP ... */
    __aligned_u64 pidfd;        /* out: pidfd                                       */
    __aligned_u64 child_tid, parent_tid;
    __aligned_u64 exit_signal;
    __aligned_u64 stack, stack_size, tls;
    __aligned_u64 set_tid;      /* pid_t[]: choose PID in each ns level (5.5)       */
    __aligned_u64 set_tid_size; /* number of entries (<= ns depth)                  */
    __aligned_u64 cgroup;       /* fd for CLONE_INTO_CGROUP (5.7)                   */
};
```

`set_tid` is how **CRIU** restores a process tree with the exact PIDs at every nesting level
(`set_tid[0]` is the PID in the *deepest* namespace). Needs `CAP_SYS_ADMIN` (or `CAP_CHECKPOINT_RESTORE`) in the PID ns's user ns.

---

## 5. User Namespace (`CLONE_NEWUSER`) — the keystone

Source: `kernel/user_namespace.c`, `include/linux/user_namespace.h`, `kernel/capability.c`,
`security/commoncap.c`, `kernel/ucount.c`.

### 5.1 What it virtualizes

* The **numeric UID/GID/project-ID space**: a process can be UID 0 inside while being an
  unprivileged UID outside.
* The **scope of capabilities**: a capability is always *"capability X over namespace N"*.

Every `struct cred` has `user_ns`. Every **other** namespace and many kernel objects (inodes
via superblocks, sockets via netns, IPC objects, mounts) record an *owner* user namespace.
**Permission check = capability check against the owner's user ns.**

### 5.2 The data structures

```c
struct uid_gid_extent {
    u32 first;          /* first ID INSIDE this ns       */
    u32 lower_first;    /* first ID in the PARENT ns     */
    u32 count;          /* length of the range           */
};

struct uid_gid_map {    /* up to UID_GID_MAP_MAX_EXTENTS = 340 extents */
    union {
        struct { struct uid_gid_extent extent[UID_GID_MAP_MAX_BASE_EXTENTS]; u32 nr_extents; }; /* 5 inline */
        struct { struct uid_gid_extent *forward, *reverse; };   /* sorted arrays, binary search */
    };
};

struct user_namespace {
    struct uid_gid_map uid_map;
    struct uid_gid_map gid_map;
    struct uid_gid_map projid_map;
    struct user_namespace *parent;
    int                    level;        /* init_user_ns = 0, max 32                     */
    kuid_t                 owner;        /* euid of creator, in the PARENT's view (as kuid) */
    kgid_t                 group;
    struct ns_common       ns;
    unsigned long          flags;        /* USERNS_SETGROUPS_ALLOWED ...                 */
    bool                   parent_could_setfcap;
    struct ucounts        *ucounts;      /* per-user accounting of namespace counts      */
    long                   ucount_max[UCOUNT_COUNTS];
    long                   rlimit_max[UCOUNT_RLIMIT_COUNTS];
    /* keyring, sysctls, ... */
};
```

**Kernel-internal IDs.** The kernel never stores raw `uid_t` in objects. It stores
**`kuid_t` / `kgid_t`** — an ID in the *global* (init-namespace) space — as a distinct type, so
the compiler catches mixups:

```c
typedef struct { uid_t val; } kuid_t;
kuid_t make_kuid(struct user_namespace *ns, uid_t uid);          /* ns-local  -> kernel (may be INVALID) */
uid_t  from_kuid(struct user_namespace *ns, kuid_t kuid);        /* kernel    -> ns-local (or -1)        */
uid_t  from_kuid_munged(struct user_namespace *ns, kuid_t kuid); /* same, but unmapped -> overflowuid (65534) */
```

Syscall boundary rule: **translate at the edge.** `getuid()` returns
`from_kuid_munged(current_user_ns(), current_uid())`; `chown()` does `make_kuid(current_user_ns(), uid)`
and fails with `EINVAL` if that is `INVALID_UID` (unmapped).

### 5.3 ID mapping across nested namespaces

```
        init_user_ns (level 0)                 "kuid" space (what is stored in inodes/creds)
        +------------------------------------------------------------------+
        | 0 ......... 1000 ..... 100000 ................... 165535 ........ |
        +------------------------------------------------------------------+
                         |            ^
                         |            |   userns A  (level 1)      /proc/PID/uid_map written as:
                         |            |   "0  100000  65536"       inside 0..65535  <->  outside 100000..165535
                         |            |
                         v            |
        userns A (inside IDs)  0 ................... 65535
                         |
                         |   userns B (level 2, child of A)  uid_map: "0 1000 1"  (inside 0 <-> A's 1000)
                         v
        userns B (inside IDs)  0

  Resolution of "uid 0 inside B":
     B.map_down(0)  -> 1000 in A  ->  A.map_down(1000) -> 101000 in init  => kuid = 101000
```

`map_id_down()` walks the namespace's extents (binary search when >5 extents):

```c
static u32 map_id_down(struct uid_gid_map *map, u32 id)
{
    /* find extent with first <= id < first+count */
    /* return (id - extent->first) + extent->lower_first */
}
```

`make_kuid(ns, uid)` = `map_id_down` recursively composed up the chain; `from_kuid` = `map_id_up`
(the reverse, using the `reverse` sorted array).

### 5.4 Writing `/proc/PID/uid_map`, `gid_map`, `projid_map`

Format, one extent per line:

```
<ID-inside-ns>  <ID-in-parent-view>  <length>
```

Rules (`map_write()` in `kernel/user_namespace.c`):

1. **Write once.** A map can be set exactly once (`EPERM` on later writes).
2. **Max 340 lines** (since 4.15; 5 before).
3. **Writer** must be in the target user ns or its *parent*, have `CAP_SETUID` (`CAP_SETGID`) in
   the target ns, and the **parent-side IDs** must be mapped in the *writer's* ns (the "outside"
   column is interpreted relative to the writer's userns when the writer is in the parent).
4. **Unprivileged shortcut:** a process may write a map with **one line** mapping **its own
   euid** (`0 <euid> 1` or `<anything> <euid> 1`). For gid_map, `/proc/PID/setgroups` must first be
   set to `deny` (closes the "drop group to bypass negative ACL" hole).
5. Anything wider (e.g. 65536 IDs) needs `CAP_SETUID` **in the parent**: done by the
   setuid-root helpers `newuidmap(1)`/`newgidmap(1)` consulting `/etc/subuid` and `/etc/subgid`.
6. The `setgroups` file: `allow` (default) | `deny`. Once `deny`, can never go back. Must be written **before** `gid_map` by an unprivileged writer.
7. Reading shows IDs relative to the **reader's** user namespace.

Unmapped IDs: a file owned by a kuid that has no mapping in your userns appears as
`overflowuid`/`overflowgid` (`/proc/sys/kernel/overflowuid`, default 65534, `nobody`), and you
cannot `chown` to it or `setuid()` to it.

### 5.5 Capabilities: the actual check

```c
/* security/commoncap.c  (the heart of it) */
int cap_capable(const struct cred *cred, struct user_namespace *targ_ns,
                int cap, unsigned int opts)
{
    struct user_namespace *ns = targ_ns;

    for (;;) {
        /* Do we have the necessary capabilities in ns itself? */
        if (ns == cred->user_ns)
            return cap_raised(cred->cap_effective, cap) ? 0 : -EPERM;

        /* If we're already at a lower level than the cred's ns, we can't have caps there */
        if (ns->level <= cred->user_ns->level)
            return -EPERM;

        /* The owner of a user namespace in the parent has ALL caps in the child ns */
        if ((ns->parent == cred->user_ns) && uid_eq(ns->owner, cred->euid))
            return 0;

        /* Otherwise walk up: caps in an ancestor imply caps in all descendants */
        ns = ns->parent;
    }
}
```

Reading that loop gives you the whole rule set:

1. A task has **only its effective set in its own user ns**.
2. **Caps in an ancestor user ns ⇒ the same caps in every descendant** (the loop walks `targ_ns`
   *up* until it hits `cred->user_ns`).
3. **The creator (owner euid) of a child user ns, running in the parent, gets all caps over the
   child** — this is how the parent writes `uid_map` and can `kill` its container's processes.
4. **No caps flow upward or sideways.** Root-in-container has zero power over the host's
   resources, *except* ones owned by (or delegated to) its own user ns.

Wrappers:

```c
bool capable(int cap)                         /* == ns_capable(&init_user_ns, cap)  — "real" root caps  */
bool ns_capable(struct user_namespace *ns, int cap)
bool file_ns_capable(const struct file *f, struct user_namespace *ns, int cap)  /* file opener's creds */
bool netlink_ns_capable(const struct sk_buff *skb, struct user_namespace *ns, int cap) /* sender's creds*/
bool ns_capable_noaudit(...), ns_capable_setid(...)
```

Typical kernel pattern for *namespaced* operations:

```c
/* net/core/rtnetlink.c-style */
if (!netlink_ns_capable(skb, net->user_ns, CAP_NET_ADMIN))
    return -EPERM;

/* sethostname: */
if (!ns_capable(current->nsproxy->uts_ns->user_ns, CAP_SYS_ADMIN))
    return -EPERM;

/* insmod: global resource, no ns owns it: */
if (!capable(CAP_SYS_MODULE))
    return -EPERM;
```

### 5.6 Entering a user namespace: capability sets on `execve`

* On `clone(CLONE_NEWUSER)`/`unshare(CLONE_NEWUSER)`: the **first** task gets full
  permitted/effective sets *in the new ns*.
* On `setns(userns)`: same, full caps in the target.
* On `execve()`: normal rules apply (UID 0 in the ns → caps recomputed from the bounding set).
  A non-root-in-ns exec loses them. File capabilities are namespace-aware (v3 xattrs
  carry a `rootid`, valid only for the user ns whose root maps to that kuid).
* **Setuid-root binaries** inside a userns are only "root" for files whose owner *maps* into the ns.

### 5.7 What a user-namespace-root *can* and *cannot* do

| Can (when the resource is owned by its userns or descendants) | Cannot (requires `init_user_ns` privilege) |
|---|---|
| Create all other namespaces (owned by this userns) | Load kernel modules (`CAP_SYS_MODULE` is global) |
| `CAP_NET_ADMIN` inside **its** netns (interfaces, routes, netfilter/nftables) | Change global sysctls (only namespaced ones) |
| `CAP_SYS_ADMIN`: mount `FS_USERNS_MOUNT` filesystems: `proc`, `sysfs`, `tmpfs`, `devpts`, `mqueue`, `cgroup`/`cgroup2`, `overlayfs` (5.11+), `fuse`, `ramfs`, bind mounts | `mknod` for real devices (`CAP_MKNOD` only for non-device nodes), mount block-device filesystems (ext4/xfs) |
| `sethostname` in its UTS ns, SysV IPC limits in its IPC ns | Set system time, `reboot`, `iopl`, raw `/dev/mem` access |
| `CAP_KILL`, `CAP_SETUID/GID`, `CAP_CHOWN`, `CAP_DAC_OVERRIDE`… **over objects whose owner kuids map into the ns** | Override DAC on files owned by an *unmapped* kuid |
| `setns`/`unshare` further nested namespaces | Raise rlimits above hard limits set outside; get `CAP_SYS_RESOURCE` globally |

### 5.8 Limits and accounting (`kernel/ucount.c`)

Each user (kuid) has an `ucounts` entry per user namespace; counters guard namespace creation:

```
/proc/sys/user/max_user_namespaces    max_pid_namespaces    max_net_namespaces
                max_mnt_namespaces    max_uts_namespaces    max_ipc_namespaces
                max_cgroup_namespaces max_time_namespaces   max_inotify_watches ...
```

Default for each is computed from available memory/thread limits (`max_threads / 2`). Setting
`max_user_namespaces=0` disables unprivileged (and privileged) user ns creation. User ns nesting
depth is limited to **32** (`ENOSPC`).

### 5.9 Hardening knobs for userns creation (distribution-specific)

* `user.max_user_namespaces=0` (mainline).
* `kernel.unprivileged_userns_clone=0` (Debian/Ubuntu patch; not mainline).
* `kernel.apparmor_restrict_unprivileged_userns=1` (Ubuntu 23.10+/24.04): unprivileged userns
  creation is allowed only for confined/allow-listed programs.
* LSM hook `security_create_user_ns()` (mainline since 6.1): lets SELinux/BPF-LSM veto creation.
* seccomp filters on `clone/clone3/unshare/setns` flags (Docker/Podman default profiles).

---

## 6. UTS Namespace (`CLONE_NEWUTS`)

Source: `kernel/utsname.c`, `include/linux/utsname.h`, `kernel/sys.c` (`sethostname`, `uname`).

**Virtualizes:** `nodename` (hostname) and `domainname` (NIS). Everything else in `struct
new_utsname` (`sysname`, `release`, `version`, `machine`) is **copied but read-only** in practice
— a container reports the *host kernel's* release.

```c
struct new_utsname {
    char sysname[65], nodename[65], release[65], version[65], machine[65], domainname[65];
};
struct uts_namespace {
    struct new_utsname  name;
    struct user_namespace *user_ns;     /* owner  */
    struct ucounts        *ucounts;
    struct ns_common      ns;
} __randomize_layout;
extern struct uts_namespace init_uts_ns;
```

Behavior:

* `copy_utsname()` → `clone_uts_ns()` allocates a new `uts_namespace` and **copies** the parent's
  `name` under `down_read(&uts_sem)`. After that they diverge.
* `uname(2)` → `utsname()` = `&current->nsproxy->uts_ns->name`.
* `sethostname()`/`setdomainname()` require `CAP_SYS_ADMIN` in `uts_ns->user_ns`, write under
  `down_write(&uts_sem)`, then `uts_proc_notify(UTS_PROC_HOSTNAME)` so `/proc/sys/kernel/hostname`
  pollers wake.
* `/proc/sys/kernel/{hostname,domainname}` are **per-uts-ns views** (the sysctl handler
  `proc_do_uts_string` picks `current`'s namespace).

```
   host (init_uts_ns)                         container (uts_ns #2)
   nodename = "node-7"      clone(NEWUTS)     nodename = "node-7"  (copied)
        |                  ---------------->        |
   sethostname("prod")                          sethostname("web1")
   nodename = "prod"                            nodename = "web1"      <- independent
```

---

## 7. IPC Namespace (`CLONE_NEWIPC`)

Source: `ipc/namespace.c`, `ipc/{sem,msg,shm,mqueue,util}.c`, `include/linux/ipc_namespace.h`.

**Virtualizes:**

* **System V IPC**: shared memory (`shmget`), semaphores (`semget`), message queues (`msgget`),
  *including* their key space (`ftok` keys) and ID space.
* **POSIX message queues** (`mq_open`) — the `mqueue` filesystem is mounted *per IPC ns*.
* The related **sysctls**: `/proc/sys/kernel/{shmmax,shmall,shmmni,msgmax,msgmnb,msgmni,sem,auto_msgmni}`, `/proc/sys/fs/mqueue/*`.

Not virtualized: POSIX shared memory (`shm_open`) is just files in `/dev/shm` (a tmpfs) — it's
isolated by the **mount** namespace, not the IPC namespace. Unix domain sockets: path-based ones by
mount ns, abstract ones by **network** ns.

```c
struct ipc_namespace {
    struct ipc_ids ids[3];           /* IPC_SEM_IDS, IPC_MSG_IDS, IPC_SHM_IDS: each an idr + rwsem */
    int sem_ctls[4];                 /* semmsl, semmns, semopm, semmni */
    int used_sems;
    unsigned int msg_ctlmax, msg_ctlmnb, msg_ctlmni;
    struct percpu_counter percpu_msg_bytes, percpu_msg_hdrs;
    size_t shm_ctlmax, shm_ctlall;
    unsigned long shm_tot;
    int shm_ctlmni, shm_rmid_forced;
    unsigned int mq_queues_count, mq_queues_max, mq_msg_max, mq_msgsize_max, ...;
    struct user_namespace *user_ns;
    struct ucounts *ucounts;
    struct llist_node mnt_llist;
    struct ns_common ns;
} __randomize_layout;
```

Lifetime detail: when the last reference to an IPC namespace goes away, `free_ipcs()` walks all
three `ids[]` and destroys every remaining object (`shm_destroy`, `freeary`, `freeque`) via a
deferred work item (`free_ipc_ns`). This is why a container's SysV segments vanish with it.

Key-lookup flow (pattern 1 from §1.2, per-namespace table):

```
 shmget(key, size, flags)
   -> ns = current->nsproxy->ipc_ns
   -> ipcget(ns, &shm_ids(ns), &shm_ops, ...)
   -> ipc_findkey(&shm_ids(ns), key)      /* rhashtable lookup per-ns */
```

---

## 8. PID Namespace (`CLONE_NEWPID`)

Source: `kernel/pid_namespace.c`, `kernel/pid.c`, `include/linux/pid.h`,
`include/linux/pid_namespace.h`, `fs/proc/*` (`pid_ns_prepare_proc`).

### 8.1 What it virtualizes

Process IDs (PID, TGID, PGID, SID) and everything that *names* a process by number: `kill`,
`wait`, `/proc/<n>`, `getpid`, `getppid`, `sched_setaffinity(pid)`, `SCM_CREDENTIALS`, `siginfo.si_pid`, POSIX timers' owner pid, `pidfd_open`, etc.

A process has **one PID per namespace level** it is visible in. Namespaces **nest** (max depth
`MAX_PID_NS_LEVEL = 32`); a parent sees all descendants' processes (with *different numbers*), a
child sees only its own subtree.

### 8.2 Data structures

```c
struct upid {
    int nr;                         /* numeric id at this level                */
    struct pid_namespace *ns;       /* namespace of this level                 */
};

struct pid {                         /* ONE per (thread-group/pgrp/session/thread) identity */
    refcount_t count;
    unsigned int level;              /* deepest level this pid is visible at     */
    spinlock_t lock;
    struct hlist_head tasks[PIDTYPE_MAX]; /* tasks using this pid as PID/TGID/PGID/SID */
    struct hlist_head inodes;        /* /proc inodes referencing it              */
    wait_queue_head_t wait_pidfd;    /* pidfd pollers                            */
    struct rcu_head rcu;
    struct upid numbers[];           /* flexible array: [0] = init_pid_ns ... [level] = innermost */
};

struct pid_namespace {
    struct idr idr;                  /* nr -> struct pid for THIS level          */
    struct rcu_head rcu;
    unsigned int pid_allocated;      /* count + PIDNS_ADDING flag                */
    struct task_struct *child_reaper;/* "init" of this namespace (PID 1)         */
    struct kmem_cache *pid_cachep;   /* slab sized for (level+1) upids           */
    unsigned int level;              /* 0 for init_pid_ns                        */
    struct pid_namespace *parent;
    struct user_namespace *user_ns;  /* owner                                    */
    struct ucounts *ucounts;
    int reboot;                      /* signal to send parent on reboot(2) in ns */
    struct ns_common ns;
    /* proc_mnt, bacct, memfd_noexec_scope, ... */
} __randomize_layout;
```

### 8.3 The multi-level PID — one task, many numbers

```
   init_pid_ns (level 0)                       a task T that lives in 3 nested namespaces
   ------------------------------------
   idr: 1->systemd, 2->kthreadd, ... 4210->T   struct pid of T  (level = 2)
                                                 +---------------------------------------------+
        pid_ns A (level 1, child of init)        | numbers[0] = { nr = 4210, ns = &init_pid_ns }|  host view
        -------------------------------          | numbers[1] = { nr =   37, ns = &pidns_A     }|
        idr: 1->runc-init, 37->T                 | numbers[2] = { nr =    1, ns = &pidns_B     }|  T is "init" of B
                                                 +---------------------------------------------+
             pid_ns B (level 2, child of A)
             -------------------------------
             idr: 1->T
```

Translation primitives (`kernel/pid.c`):

```c
/* pid number as seen from ns (0 if invisible) */
pid_t pid_nr_ns(struct pid *pid, struct pid_namespace *ns)
{
    if (pid && ns->level <= pid->level) {
        struct upid *upid = &pid->numbers[ns->level];
        if (upid->ns == ns)
            return upid->nr;
    }
    return 0;
}
pid_t pid_vnr(struct pid *pid)   { return pid_nr_ns(pid, task_active_pid_ns(current)); }
pid_t task_pid_nr(tsk)           { return tsk->pid;  }            /* global (init ns) number */
pid_t task_pid_vnr(tsk)          { return __task_pid_nr_ns(tsk, PIDTYPE_PID, NULL); } /* current's view */

/* number -> struct pid in ns */
struct pid *find_pid_ns(int nr, struct pid_namespace *ns)
{
    return idr_find(&ns->idr, nr);
}
struct pid *find_vpid(int nr)    { return find_pid_ns(nr, task_active_pid_ns(current)); }
```

Every syscall taking a PID does `find_vpid()` (the numbers the caller can name are *its
namespace's* numbers). This is the entire reason a container can't `kill(1234)` a host process:
`1234` simply doesn't exist in its `idr`.

### 8.4 Allocation (`alloc_pid`)

```c
struct pid *alloc_pid(struct pid_namespace *ns, pid_t *set_tid, size_t set_tid_size)
{
    struct pid *pid = kmem_cache_alloc(ns->pid_cachep, GFP_KERNEL);
    int i, nr;
    struct pid_namespace *tmp = ns;

    pid->level = ns->level;
    /* walk from innermost namespace up to init_pid_ns */
    for (i = ns->level; i >= 0; i--) {
        /* set_tid[] (clone3) selects explicit ids; otherwise: */
        nr = idr_alloc_cyclic(&tmp->idr, NULL, pid_min, pid_max /* or 1 if new ns */, GFP_ATOMIC);
        pid->numbers[i].nr = nr;
        pid->numbers[i].ns = tmp;
        tmp = tmp->parent;
    }
    if (unlikely(is_child_reaper(pid))) {         /* first process of a new ns -> it is PID 1 */
        if (pid_ns_prepare_proc(ns))              /* create the ns's internal /proc mount     */
            goto out_free;
        read_lock(&tasklist_lock);
        ns->pid_allocated = PIDNS_ADDING ...;
    }
    /* publish in every idr (idr_replace) */
    ...
}
```

Special: in `copy_process()` after allocation,
`if (is_child_reaper(pid)) ns_of_pid(pid)->child_reaper = p;` — the first task created in a PID ns (when `nr == 1` at that level) becomes its **reaper**.

### 8.5 PID 1 of a namespace (the "init" problem)

Inside the namespace the first process is PID 1 and gets special treatment:

1. **Signal protection.** Signals sent *from within the namespace* to PID 1 are ignored unless it
   installed a handler; `SIGKILL`/`SIGSTOP` from inside are dropped (`SIGNAL_UNKILLABLE`).
   Signals from an **ancestor** namespace are honored (`SIGKILL`/`SIGSTOP` always; others only if handler exists).
   This is why `docker stop` sends `SIGTERM` and your shell-script PID 1 ignores it.
2. **Reaping.** Orphans are re-parented to the namespace's `child_reaper` (not the host init).
   If PID 1 doesn't `wait()`, zombies accumulate → use `tini`, `dumb-init`, `catatonit`, or `--init`.
3. **Death of PID 1 = death of the namespace.** In `do_exit()` → `zap_pid_ns_processes()`:
   sends `SIGKILL` to **every** process in the ns (and descendants), waits until only the
   reaper is left, then clears the namespace's ability to allocate PIDs
   (`pid_allocated` lacks `PIDNS_ADDING`), so any further `fork()` in a lingering reference returns `ENOMEM`.
4. **`getppid()`** for a process whose real parent is outside the ns returns `0`.
5. **`reboot(2)`** inside a non-init PID ns doesn't reboot: `LINUX_REBOOT_CMD_RESTART/RESTART2`
   → the ns's init gets `SIGHUP`; `HALT`/`POWER_OFF` → `SIGINT`
   (`ns->reboot`; exit status reports it to the parent).
6. **Cannot be moved**: `unshare(CLONE_NEWPID)` doesn't put *you* in the new ns; your *next child*
   becomes its PID 1.

```
   shell                                       shell (still in OLD pid ns)
     |  unshare(CLONE_NEWPID)                    |  getpid() unchanged
     |                                           |  fork()
     |                                           v
     |                                    child: PID 1 in NEW ns   <-- first fork after unshare
     |                                    (pid_ns_for_children != active pid ns until then)
```

### 8.6 `/proc` and PID namespaces

`/proc` is a **per-PID-namespace view**: a procfs mount remembers the `pid_namespace` it was
created for (`proc_fs_info->pid_ns`, set at mount time from the mounter's *active* ns).
Therefore:

* After `unshare(CLONE_NEWPID)` + fork, `ps` still shows the **host's** processes because `/proc`
  is still the *old* mount. You **must** mount a new proc in the child (and be in a mount namespace so as not to disturb the host):
  `mount -t proc proc /proc`.
* `hidepid=`/`gid=` mount options: hide other users' `/proc/<pid>` entries.
* Each PID ns has an internal kernel mount (`pid_ns_prepare_proc`) used for `/proc/PID` dentry flushing (`proc_flush_pid`) when a pid dies.

Other namespaced-PID facts:

| Mechanism | Behavior |
|---|---|
| `/proc/PID/status` | `NSpid:`, `NStgid:`, `NSpgid:`, `NSsid:` list the id at **each** level, outermost first |
| `SCM_CREDENTIALS` over `AF_UNIX` | kernel **translates** `ucred.pid` to receiver's ns (0 if invisible); sender needs `CAP_SYS_ADMIN` to claim a foreign pid |
| `siginfo.si_pid` | translated into receiver's ns |
| `/proc/sys/kernel/ns_last_pid` | next PID to be allocated *in that ns* (CRIU trick; needs `CAP_SYS_ADMIN`/`CAP_CHECKPOINT_RESTORE` in owner userns) |
| `pidfd_open(pid)` | pid is interpreted in caller's ns; the pidfd keeps working even if pid numbers are reused |
| Kernel threads | belong to `init_pid_ns` only |
| `setns(pidfd or nsfd, CLONE_NEWPID)` | sets `pid_ns_for_children`; must then fork. Target must be same or descendant of caller's ns |

### 8.7 Walkthrough: `clone(CLONE_NEWPID)`

```
 copy_pid_ns(flags, user_ns, old_ns)
   |- if !(flags & CLONE_NEWPID) -> get_pid_ns(old_ns)
   |- create_pid_namespace(user_ns, parent):
   |      level = parent->level + 1; if (level > MAX_PID_NS_LEVEL) -> ENOSPC
   |      ucounts = inc_pid_namespaces(user_ns)        (-> ENOSPC beyond max_pid_namespaces)
   |      ns = kmem_cache_zalloc(pid_ns_cachep)
   |      ns->pid_cachep = create_pid_cachep(level)     (cached per level, struct pid + (level+1) upids)
   |      ns->ns.ops = &pidns_operations; ns_alloc_inum()
   |      idr_init(&ns->idr); ns->parent = get_pid_ns(parent); ns->user_ns = get_user_ns(user_ns)
   |      ns->ucounts = ucounts; ns->pid_allocated = PIDNS_ADDING;
   v
 nsproxy->pid_ns_for_children = ns
 ... later in copy_process(): alloc_pid(pid_ns_for_children) -> child gets nr=1 at the new level
```

---

## 9. Mount Namespace (`CLONE_NEWNS`)

Source: `fs/namespace.c`, `fs/mount.h`, `fs/pnode.c` (propagation), `fs/proc_namespace.c`
(`mountinfo`), `fs/pnode.h`, `include/linux/mount.h`.

### 9.1 What it virtualizes

The **set of mount points** — i.e. the tree you see from `/`. File *contents* are unaffected;
the same superblock/inode can be mounted into many namespaces simultaneously. (It is the first
namespace ever added — hence the generic flag name `NEWNS`.)

### 9.2 Data structures

```c
struct mnt_namespace {
    struct ns_common       ns;
    struct mount          *root;            /* root of this ns's mount tree              */
    struct rb_root         mounts;          /* >= 6.8: all mounts, ordered by mnt_id_unique (listmount) */
    /* older: struct list_head list; */
    struct user_namespace *user_ns;         /* owner                                     */
    struct ucounts        *ucounts;
    u64                    seq;             /* sequence number to detect mount tree changes */
    wait_queue_head_t      poll;            /* /proc/self/mounts poll() for changes      */
    u64                    event;
    unsigned int           nr_mounts;       /* limit: sysctl fs.mount-max (default 100000) */
    unsigned int           pending_mounts;
} __randomize_layout;

struct mount {                               /* the real "mount point instance"           */
    struct hlist_node  mnt_hash;             /* hash of (parent, mountpoint dentry)       */
    struct mount      *mnt_parent;
    struct dentry     *mnt_mountpoint;       /* where it is attached in the parent        */
    struct vfsmount    mnt;                  /* public part: {mnt_root, mnt_sb, mnt_flags, mnt_idmap} */
    struct list_head   mnt_mounts;           /* children                                  */
    struct list_head   mnt_child;
    struct mnt_namespace *mnt_ns;            /* the namespace this mount is in            */
    /* --- propagation --- */
    struct list_head   mnt_share;            /* circular list of peers (shared group)     */
    struct list_head   mnt_slave_list;       /* my slaves                                 */
    struct list_head   mnt_slave;            /* my entry in master's slave list           */
    struct mount      *mnt_master;           /* who I am a slave of                       */
    int                mnt_group_id;         /* peer group id (shown as shared:N)         */
    /* ... mnt_id, mnt_id_unique, expiry list, ... */
};
```

Overview:

```
 task->fs->root  = { vfsmount*, dentry* }   (what "/" is for this task: a (mount, dentry) pair)
 task->fs->pwd   = { vfsmount*, dentry* }

 mnt_namespace N1                                      mnt_namespace N2 (copied from N1)
   root mount  [ext4 /dev/sda1]  /                       root mount' [ext4 /dev/sda1]  /      (same superblock!)
        |-- /proc  [proc]                                     |-- /proc  [proc]'
        |-- /mnt   [tmpfs]                                    |-- /mnt   [tmpfs]'
        `-- /home  [bind of /data/home]                       `-- /home  [bind]'
   Different `struct mount` objects, same `super_block`, same dentries/inodes.
```

Path resolution (`path_lookupat` → `follow_mount`/`__lookup_mnt`) looks up
`(mnt_parent, mountpoint_dentry)` in a **global** mount hash (pattern 2: global table, namespace
implicit through the `struct mount` chain). A task can only reach mounts reachable from its
`fs->root`.

### 9.3 Creating a mount namespace — `copy_mnt_ns()`

```c
struct mnt_namespace *copy_mnt_ns(unsigned long flags, struct mnt_namespace *ns,
                                  struct user_namespace *user_ns, struct fs_struct *new_fs)
{
    if (!(flags & CLONE_NEWNS)) return get_mnt_ns(ns);
    new_ns = alloc_mnt_ns(user_ns, false);          /* inc_mnt_namespaces -> ENOSPC on limit */

    copy_flags = CL_COPY_UNBINDABLE | CL_EXPIRE;
    if (user_ns != ns->user_ns)                     /* new mntns owned by a different (new) userns */
        copy_flags |= CL_SHARED_TO_SLAVE;           /* shared -> slave: no propagation back to parent */
    new = copy_tree(old_root, old_root->mnt.mnt_root, copy_flags);
    new_ns->root = new;

    /* Re-point new_fs->root and ->pwd to the COPIES of what they pointed to in the old tree */
    walk old & new trees in lockstep; if (&p->mnt == new_fs->root.mnt) { new_fs->root.mnt = mntget(&q->mnt); ... }

    if (user_ns != ns->user_ns)  lock_mnt_tree(new);   /* MNT_LOCKED on all copies             */
    return new_ns;
}
```

Two security-critical points:

1. **`CL_SHARED_TO_SLAVE`**: when the new mount ns is owned by a *different* user ns, every
   shared mount becomes a **slave**, so a mount made inside the container can never propagate
   *back out* to the host (but host mounts can still flow in).
2. **`lock_mnt_tree` / `MNT_LOCKED`**: the inherited mounts become *locked* — the less privileged
   owner can't `umount` them or peek under them (to expose what a mount covers), and can't
   change their `nosuid/nodev/noexec/readonly/atime` flags to something *less* restrictive.
   This is what keeps `/proc/kcore`-masking tmpfs overlays etc. sticky in rootless containers.

### 9.4 Mount propagation — the hardest part

Each mount has a **propagation type**:

| Type | Sends events to peers/slaves? | Receives events? | Notes |
|---|---|---|---|
| `shared`     (`MS_SHARED`, `--make-shared`) | yes | yes (from its peers) | member of a **peer group**; `mountinfo` shows `shared:N` |
| `slave`      (`MS_SLAVE`) | no | yes (from master) | `master:N` in mountinfo |
| `private`    (`MS_PRIVATE`) | no | no | default for new bind mounts if parent isn't shared |
| `unbindable` (`MS_UNBINDABLE`) | no | no | private **and** can't be bind-mounted (avoids exponential `mount --rbind /`) |

Events = `mount`, `umount`, `move`. Propagation applies to *submounts created under* a shared mount.

```
  Peer group 7 (shared:7)                              After "mount --make-slave" on B's /mnt
  ---------------------                                -------------------------------------
   NS A: /mnt  [shared:7]  <========peers========>  NS B: /mnt  [shared:7]
        mount X on /mnt/x  --------propagates------->  mount X appears at /mnt/x in B
        <-------propagates--  mount Y on /mnt/y in B

   NS A: /mnt  [shared:7]   -- events flow ONE WAY -->  NS B: /mnt  [master:7]
        mount X in A appears in B                          mount Y in B does NOT appear in A
```

**The classic bug:** systemd marks `/` as **`shared`** at boot. A fresh `unshare(CLONE_NEWNS)`
copies it as shared (in the same peer group, unless user-ns-owned → slave). Mounting `proc` in the
"private" ns then **leaks into the host**. Always do this first inside the new ns:

```c
mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL);   /* recursively private */
```

(`unshare(1)` does this by default for `-m`: `--propagation private`.)

Propagation implementation (`fs/pnode.c`):

* **Peer group**: circular list through `mnt_share`, id `mnt_group_id`.
* **Slave list**: `master->mnt_slave_list` ← `slave->mnt_slave`; slave's `mnt_master`.
* `propagate_mnt(dest_mnt, dest_mp, source_mnt, tree_list)`: for each member of the dest's peer
  group, and each of their slaves (transitively), clone `source_mnt` and attach at the same
  relative mountpoint. `propagate_umount()` removes them (with a check that doing so doesn't
  break a busy mount → `EBUSY`).
* `mnt_group_id` allocated with `ida` (`mnt_alloc_group_id`).

`/proc/PID/mountinfo` format (each line):

```
36 35 98:0 /mnt1 /mnt2 rw,noatime shared:7 master:1 - ext3 /dev/root rw,errors=continue
|  |  |    |     |     |           |        |        |  |    |         |
|  |  |    |     |     |           |        |        |  |    |         +-- super options
|  |  |    |     |     |           |        |        |  |    +------------ mount source
|  |  |    |     |     |           |        |        |  +----------------- filesystem type
|  |  |    |     |     |           |        |        +-------------------- "-" separator
|  |  |    |     |     |           +--------+--------> optional fields: shared:N master:N propagate_from:N unbindable
|  |  |    |     |     +----------------------------- per-mount options
|  |  |    |     +----------------------------------- mount point (relative to process root)
|  |  |    +----------------------------------------- root of the mount within the filesystem
|  |  +---------------------------------------------- major:minor of the device (st_dev)
|  +------------------------------------------------- parent mount id
+---------------------------------------------------- mount id
```

### 9.5 Changing root: `chroot` vs `pivot_root`

* `chroot(2)` only changes `task->fs->root`. The old root remains reachable (through open fds,
  `..` tricks with a retained cwd outside, `/proc/PID/root` of other processes) → **not** an
  isolation primitive, and trivially escapable by root.
* `pivot_root(new_root, put_old)` swaps the **mount** at `/` for the whole mount namespace's
  root of the *calling task and every task whose root/cwd is the old root*; then you unmount
  `put_old` with `MNT_DETACH` and the old tree is truly **gone** from the namespace.

`pivot_root` preconditions (violations give `EINVAL`/`EBUSY`/`EPERM`):

1. `new_root` and `put_old` are directories; `put_old` at or underneath `new_root`.
2. `new_root` must be a **mount point** (the common trick: `mount(new, new, NULL, MS_BIND|MS_REC, NULL)`).
3. `new_root` must not be on the same mount as the current root.
4. The parent mount of the current root and the parent of `new_root` must **not be shared**
   (→ make `/` rprivate first).
5. The current root mount must not be `MNT_LOCKED` (in a new userns-owned mntns the inherited
   root mount is locked → that's why rootless runtimes bind-mount the rootfs *inside* the new
   namespace and pivot into **that** fresh mount).
6. Caller needs `CAP_SYS_ADMIN` in the mount ns's owning user ns.

```
  before pivot_root(".", "oldroot")  (cwd = new_root)      after
  -------------------------------------------------      ----------------------------------
   /               [host root]                              /               [new rootfs]
   /var/lib/ctr/rootfs  [bind: new rootfs]                  /oldroot        [host root]  <-- umount2(MNT_DETACH)
```

### 9.6 The new mount API (5.2+) — what modern runtimes use

```
 fsopen("overlay", FSOPEN_CLOEXEC)      -> fs context fd
 fsconfig(fd, FSCONFIG_SET_STRING, "lowerdir", "/l1:/l2", 0) ...
 fsconfig(fd, FSCONFIG_CMD_CREATE, ...)
 mfd = fsmount(fd, FSMOUNT_CLOEXEC, MOUNT_ATTR_NOSUID)      -> detached mount fd (not in any ns yet)
 move_mount(mfd, "", AT_FDCWD, "/mnt/x", MOVE_MOUNT_F_EMPTY_PATH)   -> attach

 open_tree(AT_FDCWD, "/src", OPEN_TREE_CLONE | AT_RECURSIVE)        -> detached bind clone
 mount_setattr(tfd, "", AT_EMPTY_PATH, &attr, sizeof attr)          -> change flags / propagation / IDMAP
        attr.attr_set = MOUNT_ATTR_IDMAP, attr.userns_fd = fd  =>  **idmapped mount** (6.x: also overlayfs)
 statmount()/listmount()   (6.8)   -> introspect mounts via 64-bit unique mount ids (no mountinfo parsing)
```

**Idmapped mounts** (5.12+): apply a *user-namespace id mapping to a mount*, so the same
host-owned directory appears owned by different (container) UIDs, without `chown -R`. Central to rootless images and shared volumes.

### 9.7 Filesystem types mountable by a non-init user namespace

Filesystems opt in with `FS_USERNS_MOUNT`: `proc`, `sysfs`, `tmpfs`, `ramfs`, `devpts`,
`mqueue`, `cgroup`, `cgroup2`, `overlay` (5.11+), `fuse` (and `bpf` fs in newer kernels). Block
filesystems (ext4, xfs, btrfs) require real privilege because malformed on-disk images are a
kernel attack vector.

Special rule: mounting **proc**/**sysfs** inside a user ns requires that the mount ns already
has a *fully visible* instance of that filesystem (`mount_too_revealing()`), so a container
can't mount a more revealing `/proc` than the one it was given.

### 9.8 Limits and observation

* `fs.mount-max` (default 100000) per mount ns; `max_mnt_namespaces` for count.
* `poll(2)` on `/proc/self/mountinfo` → `POLLPRI`/`POLLERR` when the tree changes (used by systemd, udisks).
* `findmnt -o+PROPAGATION`, `findmnt -R`, `lsns -t mnt`.

---

## 10. Network Namespace (`CLONE_NEWNET`)

Source: `net/core/net_namespace.c`, `include/net/net_namespace.h`, `net/core/dev.c`
(`dev_change_net_namespace`), `drivers/net/veth.c`, `net/core/rtnetlink.c`, `net/core/skbuff.c`
(`skb_scrub_packet`), `net/core/sock.c`.

### 10.1 What it virtualizes — *a complete, independent network stack*

* Network **devices** (each `net_device` belongs to exactly one netns: `dev->nd_net`).
* **IPv4/IPv6 stacks**: addresses, **routing tables & rules**, neighbor (ARP/NDP) tables, FIB.
* **Port space**: two netns can both bind `0.0.0.0:80`.
* **Netfilter/nftables/iptables** rulesets and conntrack tables, `ipvs`, `xfrm` (IPsec) state.
* **Sockets** (every `struct sock` has `sk_net`), **AF_UNIX abstract** socket names, netlink
  sockets and multicast groups, `AF_PACKET` sniffing.
* `/proc/net/*`, `/sys/class/net/*` (needs sysfs mounted **inside** the ns after joining), per-net sysctls:
  `/proc/sys/net/{ipv4,ipv6,core(some),netfilter,unix,mpls,...}`.
* eBPF attach points: per-device tc/XDP, per-netns flow dissector, `cgroup/sock*` helpers can use `bpf_get_netns_cookie()`.

A brand-new netns contains **only a down `lo`** device. No external connectivity until you add
veth/macvlan/ipvlan/physical devices.

### 10.2 `struct net` (abridged)

```c
struct net {
    refcount_t         passive;           /* keeps struct memory alive (sockets, devices)           */
    spinlock_t         rules_mod_lock;
    unsigned int       dev_base_seq;
    u32                ifindex;           /* per-net ifindex allocator                              */
    struct list_head   list;              /* link in global net_namespace_list                      */
    struct list_head   cleanup_list;      /* queued for cleanup_net()                               */
    struct list_head   exit_list;
    struct user_namespace *user_ns;       /* OWNER                                                  */
    struct ucounts    *ucounts;
    struct idr         netns_ids;         /* ids of OTHER netns as seen from this one (RTM_*NSID)   */
    struct ns_common   ns;                /* .count == "active" users; ns.inum                      */

    struct list_head   dev_base_head;     /* all net_devices in this ns                             */
    struct hlist_head *dev_name_head, *dev_index_head;
    struct proc_dir_entry *proc_net, *proc_net_stat;
    struct net_device *loopback_dev;
    struct netns_core  core;              /* net.core sysctls (somaxconn, rmem_*...)                */
    struct netns_mib   mib;               /* SNMP stats                                             */
    struct netns_packet packet;           /* AF_PACKET                                              */
    struct netns_unix  unx;               /* AF_UNIX                                                */
    struct netns_ipv4  ipv4;              /* FIB hash, tcp hashinfo ptr, sysctls, ip_forward...     */
    struct netns_ipv6  ipv6;
    struct netns_nf    nf;                /* hook lists                                             */
    struct netns_ct    ct;                /* conntrack                                              */
    struct netns_xfrm  xfrm;
    struct sock       *rtnl;              /* kernel rtnetlink socket for THIS ns                    */
    struct sock       *genl_sock;
    struct net_generic __rcu *gen;        /* per-subsystem private data (pernet_operations .id)     */
    /* ... bpf, mpls, sctp, nexthop, smc, wext ... */
} __randomize_layout;
extern struct net init_net;
```

Two reference counts: **`ns.count`** ("active": tasks, open `/proc/*/ns/net`, bind mounts) →
when it hits 0 the namespace is *dead* and gets torn down; **`passive`** keeps the memory valid
for objects (sockets, netdevices) that still hold a pointer while teardown is in progress.

### 10.3 Per-namespace subsystem state: `pernet_operations`

A subsystem that needs state per netns registers hooks (`include/net/net_namespace.h`):

```c
struct pernet_operations {
    struct list_head list;
    int  (*init)(struct net *net);               /* called for every existing + every new netns  */
    void (*pre_exit)(struct net *net);           /* before RCU grace period                      */
    void (*exit)(struct net *net);
    void (*exit_batch)(struct list_head *net_exit_list);
    unsigned int *id;                            /* index into net->gen->ptr[]                   */
    size_t size;                                 /* bytes of per-net private data (net_generic)  */
};
int register_pernet_subsys(struct pernet_operations *);   /* ordinary subsystems                  */
int register_pernet_device(struct pernet_operations *);   /* device-ish: exit runs BEFORE subsys  */
void *net_generic(const struct net *net, unsigned int id);
```

`setup_net()` runs every registered `init` in order for a new ns; teardown runs `exit` in
**reverse** order. Module load → `init` for *all existing namespaces*.
(Worked kernel-module example in §18.2.)

### 10.4 Lifecycle: creation and (asynchronous) destruction

```
 copy_net_ns(flags, user_ns, old_net)
   |- !(flags & CLONE_NEWNET) -> get_net(old_net)
   |- ucounts = inc_net_namespaces(user_ns)          (-> ENOSPC)
   |- net = net_alloc(); preinit_net(net, user_ns)   /* ns.ops = &netns_operations, ids, locks */
   |- down_read(&pernet_ops_rwsem)
   |- rv = setup_net(net)  -> for_each pernet_ops: ops_init()  -> loopback_net_init(), fib_net_init(), ...
   |- list_add_tail_rcu(&net->list, &net_namespace_list)
   `- return net

 Last active reference dropped  (put_net -> __put_net)
   |- net is queued on cleanup_list;  queue_work(netns_wq, &net_cleanup_work)
   v
 cleanup_net()    (workqueue, single worker, batches many namespaces per run)
   |- list_del_rcu(&net->list)  (remove from net_namespace_list)
   |- for each pernet ops (reverse): ops->pre_exit(); synchronize_rcu(); ops->exit(); ops->exit_batch()
   |    * default_device_exit_batch(): physical/netns-local-less devices are MOVED BACK to init_net;
   |      virtual devices (veth, bridge...) are deleted via rtnl_link_ops->dellink
   |- rcu_barrier(); net_free() once passive refs drop
```

Consequences you can observe: network namespace deletion is **asynchronous and can lag**
(`synchronize_rcu` cost, batching); a veth peer inside a dying ns disappears from the host;
physical NICs you moved in come back to the host's namespace.

### 10.5 Moving devices between namespaces

```
 dev_change_net_namespace(dev, net, "eth%d")          net/core/dev.c
   - dev must be down-able; NETIF_F_NETNS_LOCAL ("netns-local", e.g. lo, bridge, vxlan, ppp)
     devices  -> -EINVAL  (they live and die in their namespace)
   - unlist from old ns, flush addresses/routes/neighbors, unregister notifiers (NETDEV_UNREGISTER)
   - rename if the name collides in the target ns
   - dev_net_set(dev, net); register in new ns; NETDEV_REGISTER
   - ifindex re-allocated in the new ns  (ifindexes are per-namespace!)
 userspace: RTM_NEWLINK / RTM_SETLINK with IFLA_NET_NS_FD | IFLA_NET_NS_PID | IFLA_TARGET_NETNSID
            ip link set dev eth1 netns <name|pid|fd>
```

Wi-Fi PHYs move with `iw phy phyN set netns ...` (cfg80211). Anything that changes namespaces
needs `CAP_NET_ADMIN` in **both** the source and target netns' owning user namespaces.

### 10.6 Crossing namespaces: veth, skb scrubbing

```
   container netns                                   host (init) netns
 +--------------------+                           +-------------------------------+
 |  eth0 (veth1)      |<====== veth pair ========>|  vethXYZ (veth0)              |
 |  10.0.0.2/24       |   veth_xmit(): the TX of   |     |                         |
 |  default via .1    |   one end = the RX of the  |   [docker0 / cni0 bridge]    |
 +--------------------+   other (same CPU, no NIC) |     |   10.0.0.1/24           |
                                                    |   iptables MASQUERADE        |
                                                    |     |                         |
                                                    |   [eth0 physical] -----> LAN  |
                                                    +-------------------------------+
```

```c
/* drivers/net/veth.c (abridged) */
static netdev_tx_t veth_xmit(struct sk_buff *skb, struct net_device *dev)
{
    struct veth_priv *rcv_priv, *priv = netdev_priv(dev);
    struct net_device *rcv = rcu_dereference(priv->peer);
    ...
    if (likely(veth_forward_skb(rcv, skb, rq, use_napi) == NET_RX_SUCCESS)) { /* stats */ }
}
/* veth_forward_skb -> __dev_forward_skb(rcv, skb):
 *      skb_scrub_packet(skb, !net_eq(dev_net(dev), dev_net(rcv)));   <-- xnet = crossing netns
 *      skb->dev = dev; skb->protocol = eth_type_trans(skb, dev);
 * then netif_rx() / napi_gro_receive() on the peer's per-cpu queue.                         */
```

`skb_scrub_packet(skb, xnet=true)` zeroes everything that must not leak between namespaces:
`skb->mark`, `secpath`, `nf_trace`, conntrack reference (`nf_reset_ct`), `skb->tstamp`
(unless `tstamp_type` preserves it), the socket owner (`skb_orphan`), the `priority`, and
drops the dst. Hence: **iptables marks do not survive a veth hop across namespaces**; each side
re-classifies.

### 10.7 Two lookup strategies in the same stack

* **Per-namespace tables:** FIB (`net->ipv4.fib_table_hash`), neighbor tables, netfilter hook
  heads (`net->nf.hooks_ipv4`), `dev_base_head`, unix abstract table, conntrack hash keyed with `net`.
* **Global table + namespace in key:** TCP/UDP socket hashes (`tcp_hashinfo`, `udp_table`)
  are global; lookups call `net_eq(sock_net(sk), net)` and hash functions take `net`
  (`inet_ehashfn(net, ...)`, `inet_lhashfn(net, port)`). Saves memory (no per-ns 64K-entry tables).

Every kernel API that touches networking takes or derives a `struct net *`:
`dev_net(dev)`, `sock_net(sk)`, `skb->dev → dev_net`, `seq_file_net(seq)`, `current->nsproxy->net_ns`, `get_net()`, `put_net()`, `maybe_get_net()`, `netns_tracker` (ref-tracking debug in 5.x+).

### 10.8 Named namespaces and `ip netns`

`ip netns add foo` does (userspace only!):

1. `mkdir /run/netns`; make `/run/netns` a **shared** mount on itself (so the bind mounts propagate between mount namespaces).
2. `touch /run/netns/foo`
3. `unshare(CLONE_NEWNET)` in a forked child, then `mount --bind /proc/self/ns/net /run/netns/foo`.

The bind mount of the nsfs inode **pins** the namespace without any process. `ip netns exec foo CMD` = `setns(open("/run/netns/foo"), CLONE_NEWNET)` + `unshare(CLONE_NEWNS)` + remount `/sys` (so `/sys/class/net` shows the ns's devices) + bind `/etc/netns/foo/*` over `/etc/*` + exec.

**Netns IDs and cookies**

* `RTM_NEWNSID`/`RTM_GETNSID`: small per-namespace integer IDs *of peers* (`peernet2id`), used in `IFLA_LINK_NETNSID` so a veth/tunnel can reference its peer in another ns without fds.
* `SO_NETNS_COOKIE` / `bpf_get_netns_cookie()`: a stable 64-bit identity of a netns usable from sockets & eBPF (Cilium's socket-LB keys on it).

### 10.9 Namespaced sysctls

`/proc/sys/net/ipv4/ip_forward` etc. use `register_net_sysctl(net, "net/ipv4", table)` which
duplicates the ctl_table per netns (`.data` rebased with `kmemdup` + pointer arithmetic into
`struct net`). Writing needs `CAP_NET_ADMIN` in the netns's owner user ns (checked by
`net_ctl_permissions` → `ns_capable(net->user_ns, ...)`). Some `net.core.*` knobs remain **global**-only (e.g. `netdev_max_backlog`, `rmem_max` in older kernels; check the per-net table in `net/core/sysctl_net_core.c`).

---

## 11. Cgroup Namespace (`CLONE_NEWCGROUP`)

Source: `kernel/cgroup/namespace.c`, `kernel/cgroup/cgroup.c` (`cgroup_path_ns`,
`current_cgns_cgroup_from_root`), `include/linux/cgroup.h`.

### 11.1 What it virtualizes

Not resource control, only the **path view** of the cgroup hierarchy:

* `/proc/PID/cgroup` shows paths **relative to the namespace's cgroup root**.
* A cgroupfs mount made inside the ns exposes the subtree rooted at the ns root.
* Prevents leaking host cgroup layout (`/kubepods/burstable/pod…`) to the container and lets a
  container run its own nested cgroup manager (systemd-in-container, nested runtimes) that believes it is at `/`.

```c
struct cgroup_namespace {
    struct ns_common        ns;
    struct user_namespace  *user_ns;
    struct ucounts         *ucounts;
    struct css_set         *root_cset;     /* the css_set of the task that created the ns:
                                              its cgroup (per hierarchy) becomes "/"        */
};
```

### 11.2 Behavior

```
 Host view (init cgroup ns)                      Container view (new cgroup ns, root_cset = /machine/web1)
 ---------------------------                     -------------------------------------------------------
 /sys/fs/cgroup/                                 /sys/fs/cgroup/            (a cgroup2 mount made in the ns)
   machine/                                         (contents of host's machine/web1)
     web1/   <-- creator was here at unshare time      cpu.max, memory.max, ...
       app/                                             app/
 /proc/<pid>/cgroup:  0::/machine/web1/app       /proc/self/cgroup:  0::/app
```

Rules:

* The namespace root is fixed **at creation (or setns) time** = the task's *current* cgroup in
  each hierarchy. Later migrating the task doesn't change it. If the task is outside the ns root
  afterwards, its path renders with `../` components (e.g. `0::/../sibling`).
* Needs `CAP_SYS_ADMIN` (in the owner user ns) to create; mounting a cgroup fs additionally needs
  the mount ns owner's privilege; **delegation** (cgroup v2): the ns root's owner must have write access to the
  cgroup directory and `cgroup.procs`, `cgroup.subtree_control` etc. (`/sys/kernel/cgroup/delegate`).
* `cgroup.procs` writes from inside translate paths through `cgroup_path_ns()` and refuse to
  move tasks *outside* the namespace subtree.
* Doesn't limit anything by itself: you still configure limits by writing `memory.max` etc.
* `nsdelegate` mount option (v2): treats a cgroup namespace boundary as a delegation boundary
  (e.g., can't move processes across it, resource-control files not writable from inside the ns for its root cgroup).

---

## 12. Time Namespace (`CLONE_NEWTIME`)

Source: `kernel/time/namespace.c`, `include/linux/time_namespace.h`,
`arch/x86/entry/vdso/vma.c` (+ `vdso/*` `timens` hooks), `fs/proc/base.c` (`timens_offsets`).

### 12.1 What it virtualizes

Per-namespace **offsets** added to two clocks:

* `CLOCK_MONOTONIC` (+ `_COARSE`, `_RAW`) — offset `monotonic`
* `CLOCK_BOOTTIME` (+ `CLOCK_BOOTTIME_ALARM`) — offset `boottime`

`CLOCK_REALTIME` is **not** virtualized (wall-clock time is global). Used so containers that
are **checkpointed/restored/migrated** (CRIU) keep monotonic clocks continuous, and for
reproducible tests / fake uptime.

```c
struct timens_offsets {
    struct timespec64 monotonic;
    struct timespec64 boottime;
};
struct time_namespace {
    struct user_namespace  *user_ns;
    struct ucounts         *ucounts;
    struct ns_common        ns;
    struct timens_offsets   offsets;
    struct page            *vvar_page;     /* per-ns vDSO data page with offsets baked in */
    bool                    frozen_offsets;/* set once the first task has entered         */
} __randomize_layout;
```

### 12.2 The two odd things

1. **Like PID ns, `unshare`/`setns` only affects *children*.** `nsproxy` has both `time_ns` and
   `time_ns_for_children`; the active one is **immutable** for the lifetime of a task (the vDSO
   data page is mapped once, so changing it under a running process would be unsound). Join with
   `setns` and `fork`/`exec`.
2. **Offsets are write-once-before-use.** After `unshare(CLONE_NEWTIME)` (so
   `time_ns_for_children` is the new ns), write `/proc/self/timens_offsets` **before the first
   child is created**:

```
 # echo "monotonic 86400 0" > /proc/self/timens_offsets    # +1 day on CLOCK_MONOTONIC
 # echo "boottime   100 500000000" > /proc/self/timens_offsets
```
   Format: `<clock> <secs> <nsecs>`, needs `CAP_SYS_TIME` in the owning user ns. Once a task
   enters (`frozen_offsets = true`), further writes fail with `EACCES`.

### 12.3 How it is implemented (vDSO)

```
 clock_gettime(CLOCK_MONOTONIC)  (vDSO, no syscall)
       |
       v
  reads vvar page -> vdso_data[]  has `clock_mode`:
       |    VDSO_CLOCKMODE_TIMENS?  -> uses the *per-namespace* vvar page (`timens` vdso variant),
       |        result = host_clock + ns->offsets.{monotonic|boottime}
       v
  normal path otherwise
 clock_gettime(...) via real syscall (fallback): ktime_get_ts64 + timens_add_monotonic()
```

`vvar_page` is allocated per time ns; `timens_setup_vdso_data()` copies the offsets in;
the task's vDSO mapping is *re-pointed* at that page during `exec`/at ns entry (the "`timens`"
variant of the vvar mapping is a separate VMA), which is why the namespace must be set at
`fork()`/`exec()` time. Also affects `/proc/uptime`, `timerfd` with absolute timers
(`TFD_TIMER_ABSTIME` offsets are subtracted), `clock_nanosleep(TIMER_ABSTIME)`, `posix timers`.

```
 unshare --time --monotonic=+3600 sleep 1    # util-linux ≥ 2.36 wraps the steps above
```

---

## 13. Ownership, Hierarchy, Lifetime and Reference Counting

### 13.1 The ownership graph

```
                       init_user_ns  (level 0)
                      /      |       \
                     /       |        \         every namespace has exactly one OWNER user ns;
          user_ns U1      (owns init's           ownership -> `ns->user_ns`
          level 1          nets/mnts/...)
          /        \
         /          \
  user_ns U2      +-------------------------------+
  (level 2)       | namespaces created by tasks   |
        |         | whose cred->user_ns == U1:    |
        |         |   net N5, mnt M3, uts T2,     |
        |         |   ipc I2, cgroup C2, pid P3   |
        |         +-------------------------------+
        +--- owns what its tasks create (net N9, ...)

 Parent-child hierarchies exist only for:  user ns (parent) and  pid ns (parent).
 All others are FLAT sets, each "hanging" from an owner user ns.
```

Permission to operate on a namespace object N = `ns_capable(N->user_ns, CAP_X)`, which per the
`cap_capable()` loop (§5.5) succeeds if you hold CAP_X in N's owner **or any ancestor**, or you are
the *creating euid* of N's owner when running in its parent.

### 13.2 Who holds references? (why namespaces "stay alive")

```
 Namespace type | Referenced by
 ---------------+--------------------------------------------------------------------------------
 any            | tasks (via nsproxy / cred), open fds on /proc/*/ns/*, bind mounts of those files
 user           | cred of every task, child user ns (->parent), every ns it owns (->user_ns),
                | every inode/superblock/socket/mount it owns, ucounts
 pid            | `struct pid` numbers[i].ns for every pid alive in it, child pid ns (->parent),
                | the proc mount (pid_ns->proc_mnt), nsproxy->pid_ns_for_children
 mnt            | tasks, each `struct mount` (mnt->mnt_ns) lives *in* it -> namespace dies when
                | all mounts are unmounted/the tree is released and tasks gone; `ns->root`
 net            | tasks (active), sockets (passive + `sk_net_refcnt`), net devices (dev->nd_net),
                | netns ids of other namespaces, /run/netns bind mounts, veth peers
 ipc            | tasks; mqueue sb; SysV objects don't refcount it but die with it
 uts / cgroup / time | tasks (+ time vvar page, cgroup root_cset -> css_set)
```

Teardown when the last ref goes:

| Type | `put` function → what happens |
|---|---|
| uts   | `free_uts_ns()` (free; dec `ucounts`) |
| ipc   | `put_ipc_ns()` → `schedule_work(free_ipc)` → `free_ipcs()` destroys all SysV objects, unmounts mqueue |
| pid   | `put_pid_ns()` → `destroy_pid_namespace()` (when last pid + all children are gone) |
| mnt   | `free_mnt_ns()` → `umount_tree()` all mounts (`namespace_unlock`, `mntput`) |
| net   | async `cleanup_net()` (§10.4) |
| user  | `free_user_ns()` (via workqueue) — frees maps, drops parent |
| cgroup/time | free; time frees vvar page |

### 13.3 Persistence idioms

1. **Bind-mount the ns file**: `touch /run/x; mount --bind /proc/PID/ns/net /run/x` (works for any ns type).
2. **Hold an fd** (e.g. from `open()`/`pidfd_open`+`ioctl(NS_GET_*)`, or pass fds over `SCM_RIGHTS`).
3. **Keep a placeholder process** (`pause` container in Kubernetes; `sleep infinity`).
4. **Per-ns "reaper"**: the PID-1 of PID ns.

### 13.4 Identity and recent additions

Identity = `(st_dev, st_ino)` of the nsfs inode. Newer kernels (≥6.x) add **64-bit unique namespace
IDs** (`ns_id`), **nsfs file handles** (`open_by_handle_at` on namespaces, so a process can re-open
a namespace by a stable handle) and ways to enumerate namespaces systemwide (check your kernel's
`nsfs` docs: `NS_GET_ID`-style ioctls, `listns()`-style interfaces landed or are landing in the
6.1x series — verify on your version before relying on them).

---

## 14. procfs / nsfs Interfaces and Tooling

### 14.1 Files

| Path | Meaning |
|---|---|
| `/proc/PID/ns/{cgroup,ipc,mnt,net,pid,pid_for_children,time,time_for_children,user,uts}` | magic symlinks (`net:[4026531840]`), openable for `setns`/ioctl |
| `/proc/PID/uid_map`, `gid_map`, `projid_map`, `setgroups` | user ns ID mappings (§5.4) |
| `/proc/PID/timens_offsets` | time ns offsets (§12) |
| `/proc/PID/mountinfo`, `mounts`, `mountstats` | mount ns tree, propagation (§9.4) |
| `/proc/PID/status` | `NSpid`, `NStgid`, `NSpgid`, `NSsid`, `CapEff`, `CapBnd`… |
| `/proc/PID/net/*`, `/proc/net` → `self/net` | per-netns network tables (resolved by the *task's* netns) |
| `/proc/PID/cgroup` | cgroup path relative to reader's cgroup ns |
| `/proc/sys/user/max_*_namespaces` | ns count limits per user (§5.8) |
| `/proc/sys/kernel/ns_last_pid` | next PID in this PID ns |
| `/proc/sys/kernel/{hostname,domainname}`, `/proc/sys/net/*` | per-ns sysctls |
| `/proc/sys/kernel/overflowuid`, `overflowgid` | uid shown for unmapped IDs |
| `/proc/sys/fs/mount-max` | mount ns size limit |

### 14.2 Command line tools

```
 lsns                            list all namespaces (reads /proc/*/ns/*): type, NPROCS, PID, USER, COMMAND
 lsns -t net -o NS,TYPE,NPROCS,PID,COMMAND
 readlink /proc/$$/ns/pid        which pid ns am I in
 stat -L -c %i /proc/$$/ns/net   inode number only
 unshare -Urmpf --mount-proc bash   new user+mount+pid ns, map me to root, remount /proc   (-f forks so bash is PID 1)
 unshare --time --monotonic=3600 --boottime=0 cmd
 nsenter -t PID -a cmd           join ALL namespaces of PID           (-n -m -u -i -p -U -C -T selective)
 nsenter --net=/run/netns/foo ip a
 ip netns add|del|list|exec|identify|pids|monitor
 ip link set dev X netns NAME|PID
 setns-aware: ip, ss -N, iptables (inside ns), tc, conntrack -L (per ns), bpftool net
 findmnt -o TARGET,SOURCE,FSTYPE,PROPAGATION,OPTIONS
 newuidmap / newgidmap           privileged helpers for multi-id maps (/etc/subuid, /etc/subgid)
 capsh --print                   caps in current userns
 criu dump/restore               uses ns_last_pid / set_tid / timens offsets
```

---

## 15. How Containers Compose Namespaces

### 15.1 A container is *not* a kernel object

There is **no** `struct container`. A "container" = a set of tasks sharing a chosen subset of
namespaces **+** cgroup membership **+** credentials/capability bounding set **+** seccomp filter
**+** LSM label **+** a rootfs prepared via mount ns tricks. Runtimes simply orchestrate the syscalls
from §4.

### 15.2 `runc` create/start (simplified, what `runc init` does)

```
 runc (host)                                          runc init (in new namespaces)
 ------------                                         -----------------------------------------
 clone3(NEWUSER|NEWNS|NEWPID|NEWUTS|NEWIPC|NEWNET|NEWCGROUP)   [or nsexec: clone dance + setns]
      |-- parent writes /proc/<pid>/{uid_map,gid_map}    (via newuidmap for rootless)
      |-- join cgroup (CLONE_INTO_CGROUP / cgroup.procs)
      |                                                  |-- wait for "go" over a sync pipe
      |-- CNI ADD: netns path handed to plugin ---------->|
      |                                                  |-- mount(NULL,"/",NULL,MS_REC|MS_SLAVE|PRIVATE)
      |                                                  |-- bind rootfs onto itself, mount /proc,/sys,/dev,/dev/pts,
      |                                                  |   tmpfs, bind volumes, mask /proc/kcore etc (read-only/tmpfs overlays)
      |                                                  |-- pivot_root(rootfs, rootfs/.pivot) ; umount2(.pivot, MNT_DETACH)
      |                                                  |-- sethostname, set sysctls (net.*, kernel.shm*, ...)
      |                                                  |-- drop caps to bounding set, no_new_privs, apply seccomp
      |                                                  |-- set LSM label (AppArmor/SELinux)
      |                                                  `-- execve(container entrypoint)   (PID 1 in pid ns)
```

### 15.3 Sharing namespaces: pods, `--net=host`, sidecars

```
          Kubernetes Pod "web"
 +-----------------------------------------------------------------------------------+
 |  pause (sandbox) container: creates & PINS  net ns, ipc ns, uts ns (and optionally pid ns)
 |                                                                                   |
 |   +-------------------+   +-------------------+   +----------------------+        |
 |   | container: app    |   | container: proxy  |   | container: logshipper|        |
 |   |  own: mnt, cgroup |   |  own: mnt, cgroup |   |  own: mnt, cgroup    |        |
 |   |  join: net,ipc,uts|   |  join: net,ipc,uts|   |  join: net,ipc,uts   |        |
 |   +-------------------+   +-------------------+   +----------------------+        |
 |            all three see the same eth0, same 127.0.0.1, same hostname              |
 +-----------------------------------------------------------------------------------+
   host-namespaced variants:  hostNetwork: true  => no CLONE_NEWNET (shares init net)
                              hostPID: true      => shares init pid ns
                              shareProcessNamespace: true => containers share one pid ns
   Docker:  --net=container:<id>  --pid=host  --ipc=shareable|host|container:<id>  --uts=host
```

### 15.4 CNI (Container Network Interface) data path, concretely

```
 container runtime                                CNI plugin binary (bridge/ptp/calico/cilium-cni/...)
 -----------------                                ----------------------------------------------------
 1. create netns  (unshare NEWNET; bind /var/run/netns/cni-xxxx)
 2. exec plugin with env:  CNI_COMMAND=ADD, CNI_NETNS=/var/run/netns/cni-xxxx,
                           CNI_IFNAME=eth0, CNI_CONTAINERID=..., CNI_PATH=...   + JSON config on stdin
                                                  3. open CNI_NETNS; runtime.LockOSThread(); save current netns fd
                                                  4. (host ns) create veth pair  vethHOST <-> tmp
                                                  5. move peer into container netns (IFLA_NET_NS_FD),
                                                     rename to eth0, `ip link set up`
                                                  6. inside netns (setns on the locked thread):
                                                     addr add 10.0.0.2/24; route default via 10.0.0.1
                                                  7. host side: attach vethHOST to bridge / set routes /
                                                     attach eBPF (tc/XDP) / program proxy-ARP / SNAT rules
                                                  8. restore original netns; print JSON result
```

The plugin must switch netns **per-thread** (Go: `LockOSThread`) or fork a helper, because
`setns(CLONE_NEWNET)` affects only the calling thread (§1.3).

---

## 16. What Namespaces Do NOT Isolate

| Resource | Why it leaks | What fills the gap |
|---|---|---|
| Kernel version, kernel modules, `/proc/version`, `uname -r` | one kernel | VMs, gVisor, Kata |
| `CLOCK_REALTIME`, system time | not virtualized | time ns covers only monotonic/boottime |
| `dmesg` / printk ring buffer (`/dev/kmsg`) | no syslog ns | `kernel.dmesg_restrict`, mask `/dev/kmsg` |
| Kernel keyrings (`keyctl`) | UID-keyed, not namespaced (session keyrings partly) | per-container session keyring, seccomp blocks `keyctl` |
| `/proc/sys` globals, `/proc/kcore`, `/proc/sysrq-trigger`, `/sys/firmware`, `/proc/timer_list`... | global | runtimes mask/read-only them (`maskedPaths`, `readonlyPaths`) |
| `/proc/meminfo`, `/proc/cpuinfo`, `/proc/stat`, `/proc/loadavg`, `/proc/uptime` (uptime is time-ns aware) | show host values | LXCFS, cgroup-aware libraries |
| Devices (`/dev/*`) and device numbers | no device ns | device cgroup / eBPF device controller, minimal `/dev` |
| Resources: CPU, memory, I/O, pids | namespaces = visibility | **cgroups** |
| Syscall surface | shared kernel | **seccomp**, gVisor |
| Privilege (capabilities, LSM) | credentials-level | caps bounding set, AppArmor/SELinux, `no_new_privs` |
| Hardware performance counters, `perf_event_open`, BPF | global resources | `perf_event_paranoid`, `unprivileged_bpf_disabled`, caps |
| Kernel side channels / CPU caches / Spectre | hardware | mitigations |
| `/proc/PID` visibility across users | per pid-ns | `hidepid` |
| Real-time scheduling, `ulimit` | per-process/cgroup | cgroup + rlimit |
| **Audit** subsystem | partly init-ns-only | `auditd` on host |
| Netlink families, some `ioctl`s, some devices | families shared | per-family netns support varies |

---

## 17. C Implementations (userspace)

Build everything with `gcc -O2 -Wall -Wextra -o <name> <name>.c`. Programs that create
non-user namespaces without `CLONE_NEWUSER` need root (`CAP_SYS_ADMIN`). Use
`unshare -r ./prog` to try them rootless where noted. Every example begins with:

```c
#define _GNU_SOURCE
```

### 17.1 `unshare()` a UTS namespace (smallest possible example)

```c
/* uts1.c  — needs CAP_SYS_ADMIN (run as root, or `unshare -r ./uts1`) */
#define _GNU_SOURCE
#include <err.h>
#include <sched.h>
#include <stdio.h>
#include <unistd.h>

int main(void)
{
    char host[65];

    if (unshare(CLONE_NEWUTS) == -1)           /* calling task now owns a private copy */
        err(1, "unshare(CLONE_NEWUTS)");
    if (sethostname("sandbox", 7) == -1)       /* modifies OUR uts_ns->name only       */
        err(1, "sethostname");

    gethostname(host, sizeof host);
    printf("hostname inside: %s\n", host);
    execlp("hostname", "hostname", (char *)NULL);   /* children inherit the ns */
    err(1, "exec");
}
```

### 17.2 `clone(CLONE_NEWPID)` — seeing multi-level PIDs

```c
/* pidns.c — run as root, or `unshare -r ./pidns` (needs user ns to be allowed) */
#define _GNU_SOURCE
#include <err.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define STACK_SIZE (1024 * 1024)

static int child(void *arg)
{
    (void)arg;
    printf("[child ] getpid()=%d getppid()=%d\n", getpid(), getppid());  /* 1 and 0 */

    /* /proc is still the HOST's: it shows host pids. Print NSpid of ourselves from it: */
    FILE *f = fopen("/proc/self/status", "r");   /* "self" resolves via OUR pid ns */
    char line[256];
    while (f && fgets(line, sizeof line, f))
        if (!strncmp(line, "NSpid:", 6)) fputs(line, stdout);   /* e.g. "NSpid:	4210	1" */
    if (f) fclose(f);
    return 0;
}

int main(void)
{
    char *stack = mmap(NULL, STACK_SIZE, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_STACK, -1, 0);
    if (stack == MAP_FAILED) err(1, "mmap");

    /* stack grows down on x86/arm64 -> pass the TOP */
    pid_t pid = clone(child, stack + STACK_SIZE, CLONE_NEWPID | SIGCHLD, NULL);
    if (pid == -1) err(1, "clone");

    printf("[parent] child's pid as seen from parent ns: %d\n", pid);
    waitpid(pid, NULL, 0);
    return 0;
}
```

Expected output: child prints `getpid()=1 getppid()=0`; parent prints a normal big PID; `NSpid` shows
two numbers (host pid, then `1`).

### 17.3 Self-mapping user namespace, rootless (no helper binaries)

```c
/* userns.c — runs UNPRIVILEGED. Maps our own uid/gid to 0 in a new user namespace. */
#define _GNU_SOURCE
#include <err.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static void write_file(const char *path, const char *s)
{
    int fd = open(path, O_WRONLY);
    if (fd < 0) err(1, "open %s", path);
    if (write(fd, s, strlen(s)) < 0) err(1, "write %s", path);
    close(fd);
}

int main(void)
{
    uid_t uid = geteuid();
    gid_t gid = getegid();
    char map[64];

    if (unshare(CLONE_NEWUSER) == -1)  /* process must be single-threaded */
        err(1, "unshare(CLONE_NEWUSER)");

    printf("before maps: uid=%u (overflow id because unmapped)\n", getuid());

    write_file("/proc/self/setgroups", "deny");        /* MUST precede gid_map when unprivileged */
    snprintf(map, sizeof map, "0 %u 1", gid);   write_file("/proc/self/gid_map", map);
    snprintf(map, sizeof map, "0 %u 1", uid);   write_file("/proc/self/uid_map", map);

    printf("after maps : uid=%u gid=%u (we are \"root\" in our ns)\n", getuid(), getgid());
    execlp("sh", "sh", "-c", "grep Cap /proc/self/status; id", (char *)NULL);
    err(1, "exec");
}
```

`CapEff` prints all-ones: full capabilities **in the new user ns**, none outside. Try
`mount -t tmpfs x /mnt` after also `unshare(CLONE_NEWNS)`: works. Try `insmod`: fails.

### 17.4 A complete rootless mini-container (`minictr.c`)

Combines *every* namespace type except time: user, mount, UTS, IPC, PID, net, cgroup. It uses a
**sync pipe** because the parent must write the child's `uid_map` *before* the child proceeds.

```
   parent (host user, unprivileged)                         child (PID 1 in new pid ns)
   -------------------------------                          ---------------------------
   pipe(sync)
   clone(NEWUSER|NEWNS|NEWPID|NEWUTS|NEWIPC|NEWNET|NEWCGROUP) ----> child_main()
   write /proc/<child>/setgroups = deny                          read(sync) ... blocks
   write /proc/<child>/gid_map   = "0 <gid> 1"
   write /proc/<child>/uid_map   = "0 <uid> 1"
   write(sync, "1") ---------------------------------------------> unblocked: now uid 0, full caps in userns
                                                                  mount("/", MS_REC|MS_PRIVATE)
                                                                  sethostname("minictr")
                                                                  bind rootfs on itself; chdir; pivot_root
                                                                  mount proc; umount2(old, MNT_DETACH)
                                                                  lo up
   waitpid(child) <-------------------------------------------- execvp(cmd)   (becomes the container's init)
```

```c
/* minictr.c */
#define _GNU_SOURCE
#include <err.h>
#include <errno.h>
#include <fcntl.h>
#include <net/if.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define STACK_SIZE (1024 * 1024)

struct child_args {
    int          sync[2];       /* parent -> child "maps are written" */
    const char  *rootfs;
    char       **argv;
};

static int pivot_root(const char *new_root, const char *put_old)
{
    return (int)syscall(SYS_pivot_root, new_root, put_old);   /* no glibc wrapper */
}

static void write_file(const char *path, const char *s)
{
    int fd = open(path, O_WRONLY);
    if (fd < 0)                         err(1, "open %s", path);
    if (write(fd, s, strlen(s)) < 0)    err(1, "write %s", path);
    close(fd);
}

static void lo_up(void)                       /* needs CAP_NET_ADMIN over OUR netns -> we have it */
{
    struct ifreq ifr;
    int s = socket(AF_INET, SOCK_DGRAM, 0);
    if (s < 0) err(1, "socket");
    memset(&ifr, 0, sizeof ifr);
    strncpy(ifr.ifr_name, "lo", IFNAMSIZ - 1);
    if (ioctl(s, SIOCGIFFLAGS, &ifr) < 0) err(1, "SIOCGIFFLAGS");
    ifr.ifr_flags |= IFF_UP | IFF_RUNNING;
    if (ioctl(s, SIOCSIFFLAGS, &ifr) < 0) err(1, "SIOCSIFFLAGS");
    close(s);
}

static int child_main(void *p)
{
    struct child_args *a = p;
    char c;

    close(a->sync[1]);
    if (read(a->sync[0], &c, 1) != 1)           /* blocks until parent finished uid_map/gid_map */
        errx(1, "parent went away");
    close(a->sync[0]);

    /* 1. Stop mount events from propagating to/from the host (see §9.4). */
    if (mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL) == -1)
        err(1, "make / rprivate");

    /* 2. UTS */
    if (sethostname("minictr", 7) == -1) err(1, "sethostname");

    /* 3. New root: must be a mount point, so bind it onto itself (fresh, non-locked mount). */
    if (mount(a->rootfs, a->rootfs, NULL, MS_BIND | MS_REC, NULL) == -1)
        err(1, "bind rootfs");
    if (chdir(a->rootfs) == -1) err(1, "chdir rootfs");
    if (mkdir(".pivot", 0700) == -1 && errno != EEXIST) err(1, "mkdir .pivot");
    if (pivot_root(".", ".pivot") == -1) err(1, "pivot_root");
    if (chdir("/") == -1) err(1, "chdir /");

    /* 4. proc for THIS pid namespace (child is PID 1 here). Needs /proc dir in rootfs. */
    if (mount("proc", "/proc", "proc", MS_NOSUID | MS_NODEV | MS_NOEXEC, NULL) == -1)
        err(1, "mount proc");

    /* 5. Detach the old root so it's gone from our mount namespace. */
    if (umount2("/.pivot", MNT_DETACH) == -1) err(1, "umount old root");
    rmdir("/.pivot");

    /* 6. Network: only loopback exists; bring it up. */
    lo_up();

    execvp(a->argv[0], a->argv);
    err(1, "execvp %s", a->argv[0]);
}

int main(int argc, char **argv)
{
    if (argc < 3)
        errx(1, "usage: %s <rootfs-dir> <cmd> [args...]", argv[0]);

    struct child_args a = { .rootfs = argv[1], .argv = &argv[2] };
    if (pipe(a.sync) == -1) err(1, "pipe");

    char *stack = mmap(NULL, STACK_SIZE, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_STACK, -1, 0);
    if (stack == MAP_FAILED) err(1, "mmap");

    uid_t uid = geteuid();
    gid_t gid = getegid();

    int flags = CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWPID | CLONE_NEWUTS |
                CLONE_NEWIPC  | CLONE_NEWNET | CLONE_NEWCGROUP | SIGCHLD;

    pid_t pid = clone(child_main, stack + STACK_SIZE, flags, &a);
    if (pid == -1) err(1, "clone");

    /* The parent is the OWNER (euid) of the child's new userns => it has all caps over it,
       so an unprivileged parent may write a single-line map for ITS OWN uid/gid. */
    char path[64], map[64];
    snprintf(path, sizeof path, "/proc/%d/setgroups", pid);  write_file(path, "deny");
    snprintf(path, sizeof path, "/proc/%d/gid_map",   pid);  snprintf(map, sizeof map, "0 %u 1", gid);
    write_file(path, map);
    snprintf(path, sizeof path, "/proc/%d/uid_map",   pid);  snprintf(map, sizeof map, "0 %u 1", uid);
    write_file(path, map);

    close(a.sync[0]);
    if (write(a.sync[1], "1", 1) != 1) err(1, "sync write");
    close(a.sync[1]);

    int st;
    if (waitpid(pid, &st, 0) == -1) err(1, "waitpid");
    return WIFEXITED(st) ? WEXITSTATUS(st) : 128 + WTERMSIG(st);
}
```

Try it:

```
$ mkdir -p rootfs/{bin,proc,dev,tmp}
$ cp "$(command -v busybox)" rootfs/bin/ && ( cd rootfs/bin && ./busybox --install -s . )   # static busybox
$ ./minictr ./rootfs /bin/sh
/ # echo $$ ; hostname ; id ; ps ; ip link
1
minictr
uid=0(root) gid=0(root)
PID   USER     COMMAND
    1 root     /bin/sh
    2 root     ps
1: lo: <LOOPBACK,UP,LOWER_UP> ...
```

Things to explore from another terminal on the host (`PID` = host pid of `minictr`'s child):

```
 ls -l /proc/PID/ns            (all differ from /proc/self/ns except time)
 cat /proc/PID/status | grep -E 'NSpid|CapEff'
 nsenter -t PID -U -m -p -n -u -i -C /bin/sh     # hop in (needs same-uid user ns join rights)
```

### 17.5 `nsenter`-style `setns()` tool (correct ordering)

```c
/* nsjoin.c — usage: nsjoin <pid> <list> cmd...   list = comma separated: user,ipc,uts,net,cgroup,time,pid,mnt */
#define _GNU_SOURCE
#include <err.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

/* canonical safe order (§4.6): user first, mnt last, pid before mnt but needs fork() after */
static const char *order[] = { "user", "ipc", "uts", "net", "cgroup", "time", "pid", "mnt" };
#define N (sizeof order / sizeof order[0])

int main(int argc, char **argv)
{
    if (argc < 4) errx(1, "usage: %s <pid> <ns,ns,...> cmd [args]", argv[0]);

    int fds[N];
    int want[N] = { 0 };

    /* 1. Parse list. */
    char *list = strdup(argv[2]);
    for (char *tok = strtok(list, ","); tok; tok = strtok(NULL, ",")) {
        size_t i;
        for (i = 0; i < N; i++) if (!strcmp(tok, order[i])) { want[i] = 1; break; }
        if (i == N) errx(1, "unknown ns '%s'", tok);
    }

    /* 2. Open ALL fds BEFORE any setns(): after joining mnt/pid ns, /proc/<pid>/ns/... changes meaning. */
    for (size_t i = 0; i < N; i++) {
        fds[i] = -1;
        if (!want[i]) continue;
        char path[64];
        snprintf(path, sizeof path, "/proc/%s/ns/%s", argv[1], order[i]);
        fds[i] = open(path, O_RDONLY | O_CLOEXEC);
        if (fds[i] < 0) err(1, "open %s", path);
    }

    /* 3. Join in canonical order. nstype=0: accept whatever type the fd is. */
    for (size_t i = 0; i < N; i++) {
        if (fds[i] < 0) continue;
        if (setns(fds[i], 0) == -1) err(1, "setns(%s)", order[i]);
        close(fds[i]);
    }

    /* 4. pid / time ns only apply to CHILDREN -> fork before exec, otherwise they are no-ops. */
    pid_t c = fork();
    if (c == -1) err(1, "fork");
    if (c == 0) { execvp(argv[3], &argv[3]); err(1, "execvp"); }
    int st; waitpid(c, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 1;
}
```

### 17.6 Walking the ownership chain with `ioctl_ns(2)`

```c
/* nsowners.c — print owner/parent chain of a namespace fd, e.g. ./nsowners /proc/self/ns/net */
#define _GNU_SOURCE
#include <err.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/nsfs.h>
#include <sched.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <unistd.h>

int main(int argc, char **argv)
{
    const char *path = argc > 1 ? argv[1] : "/proc/self/ns/user";
    int cur = open(path, O_RDONLY | O_CLOEXEC);
    if (cur < 0) err(1, "open %s", path);

    for (int level = 0;; level++) {
        struct stat st;
        fstat(cur, &st);
        int type = ioctl(cur, NS_GET_NSTYPE);
        printf("%*s%s ns inode=%lu", level * 2, "",
               type == CLONE_NEWUSER ? "user" : "(non-user)", (unsigned long)st.st_ino);
        if (type == CLONE_NEWUSER) {
            uid_t owner;
            if (ioctl(cur, NS_GET_OWNER_UID, &owner) == 0)
                printf("  creator-euid(in our view)=%u", owner);
        }
        putchar('\n');

        /* For non-user ns: its OWNER user ns. For a user ns: its PARENT user ns. */
        int up = ioctl(cur, NS_GET_USERNS);
        if (up < 0) {
            if (errno == EPERM) puts("-- reached init user ns (or parent not visible to us) --");
            else perror("NS_GET_USERNS");
            break;
        }
        close(cur);
        cur = up;
    }
    return 0;
}
```

### 17.7 Persistent named network namespace (what `ip netns add` does)

```c
/* netns_add.c — run as root: ./netns_add foo ; then: nsenter --net=/run/netns/foo ip a */
#define _GNU_SOURCE
#include <err.h>
#include <errno.h>
#include <fcntl.h>
#include <net/if.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static void lo_up(void)
{
    struct ifreq ifr; int s = socket(AF_INET, SOCK_DGRAM, 0);
    memset(&ifr, 0, sizeof ifr); strncpy(ifr.ifr_name, "lo", IFNAMSIZ - 1);
    if (ioctl(s, SIOCGIFFLAGS, &ifr) < 0) err(1, "SIOCGIFFLAGS");
    ifr.ifr_flags |= IFF_UP;
    if (ioctl(s, SIOCSIFFLAGS, &ifr) < 0) err(1, "SIOCSIFFLAGS");
    close(s);
}

int main(int argc, char **argv)
{
    if (argc != 2) errx(1, "usage: %s <name>", argv[0]);
    char path[256];
    snprintf(path, sizeof path, "/run/netns/%s", argv[1]);

    mkdir("/run/netns", 0755);
    /* Make /run/netns a shared mount on itself so the pinning bind mount propagates to other
       mount namespaces (what ip(8) does). Ignore EINVAL if it already is a mountpoint. */
    mount("/run/netns", "/run/netns", "none", MS_BIND | MS_REC, NULL);
    if (mount("", "/run/netns", "none", MS_SHARED | MS_REC, NULL) == -1) warn("make-shared");

    int fd = open(path, O_RDONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0);   /* the mount target */
    if (fd < 0) err(1, "create %s", path);
    close(fd);

    pid_t c = fork();         /* do the unshare in a child so WE stay in the original netns */
    if (c == 0) {
        if (unshare(CLONE_NEWNET) == -1) err(1, "unshare(NEWNET)");
        lo_up();
        /* Bind the nsfs inode of OUR netns over the empty file: this pins the namespace. */
        if (mount("/proc/self/ns/net", path, "none", MS_BIND, NULL) == -1) err(1, "pin");
        _exit(0);
    }
    int st; waitpid(c, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 1;
}
```

Remove with `umount /run/netns/foo; rm /run/netns/foo` (`ip netns del`). Once the pin and all
processes/sockets are gone, `cleanup_net()` destroys it.

### 17.8 `clone3()` + pidfd + `setns(pidfd)` (atomic multi-namespace join)

```c
/* pidfd_ns.c — run as root. Child creates a UTS ns & sets a hostname; parent joins it via pidfd. */
#define _GNU_SOURCE
#include <err.h>
#include <linux/types.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef CLONE_PIDFD
#define CLONE_PIDFD 0x00001000
#endif

struct my_clone_args {            /* mirrors struct clone_args (include/uapi/linux/sched.h) */
    __aligned_u64 flags, pidfd, child_tid, parent_tid, exit_signal,
                  stack, stack_size, tls, set_tid, set_tid_size, cgroup;
};

int main(void)
{
    int pfd = -1, sync[2];
    char c, host[65];
    if (pipe(sync) == -1) err(1, "pipe");

    struct my_clone_args args = {
        .flags       = CLONE_NEWUTS | CLONE_PIDFD,
        .pidfd       = (__u64)(uintptr_t)&pfd,      /* kernel stores the pidfd here */
        .exit_signal = SIGCHLD,
    };
    long pid = syscall(SYS_clone3, &args, sizeof args);   /* fork()-like: no explicit stack needed */
    if (pid == -1) err(1, "clone3");

    if (pid == 0) {                                     /* child, in its own UTS ns */
        sethostname("from-child", 10);
        write(sync[1], "1", 1);
        pause();
        _exit(0);
    }

    read(sync[0], &c, 1);                               /* child set hostname */
    gethostname(host, sizeof host);
    printf("before setns: %s\n", host);

    if (setns(pfd, CLONE_NEWUTS) == -1) err(1, "setns(pidfd)");   /* may OR several CLONE_NEW* flags */
    gethostname(host, sizeof host);
    printf("after  setns: %s\n", host);                 /* "from-child" */

    kill((pid_t)pid, SIGTERM);
    waitpid((pid_t)pid, NULL, 0);
    return 0;
}
```

### 17.9 Time namespace: shift `CLOCK_MONOTONIC` for children

```c
/* timens.c — run as root */
#define _GNU_SOURCE
#include <err.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef CLONE_NEWTIME
#define CLONE_NEWTIME 0x00000080
#endif

int main(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    printf("parent monotonic : %ld s\n", (long)ts.tv_sec);

    if (unshare(CLONE_NEWTIME) == -1) err(1, "unshare(CLONE_NEWTIME)");  /* parent itself unaffected */

    int fd = open("/proc/self/timens_offsets", O_WRONLY);      /* MUST be before first child exists */
    if (fd < 0) err(1, "open timens_offsets");
    const char *off = "monotonic 86400 0\nboottime 0 0\n";     /* +1 day */
    if (write(fd, off, strlen(off)) < 0) err(1, "write offsets");
    close(fd);

    if (fork() == 0) {                                          /* child enters the new time ns */
        clock_gettime(CLOCK_MONOTONIC, &ts);
        printf("child  monotonic : %ld s  (~ +86400)\n", (long)ts.tv_sec);
        _exit(0);
    }
    wait(NULL);
    return 0;
}
```

---

## 18. C Implementations (kernel side)

Kernel-side code is where the **"namespace pointer threaded through lookups"** model (§1.2)
becomes concrete. Build as out-of-tree modules (`Kbuild`: `obj-m += nsinfo.o hello_ns.o`;
`make -C /lib/modules/$(uname -r)/build M=$PWD modules`). Struct layouts vary a little between
kernel versions; the *patterns* are stable.

### 18.1 `nsinfo.ko` — dump the namespaces of the task calling `init_module`

`init_module()` runs in the **context of the `insmod` process**, so `current` is that process.
Enter a container's namespaces *without* its user namespace (so you still have `CAP_SYS_MODULE`
in `init_user_ns`) and the module reports what that container sees:
`nsenter -t <PID> -n -u -i -p insmod ./nsinfo.ko`.

```c
// nsinfo.c
#include <linux/module.h>
#include <linux/sched.h>
#include <linux/cred.h>
#include <linux/nsproxy.h>
#include <linux/pid_namespace.h>
#include <linux/user_namespace.h>
#include <linux/utsname.h>
#include <linux/ipc_namespace.h>
#include <net/net_namespace.h>

MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Print namespace info of the loading task");

static int __init nsinfo_init(void)
{
    /* A task may read its OWN nsproxy without locking: only current ever changes it.
       For ANOTHER task you need task_lock()/RCU (see get_net_ns_by_pid() below).        */
    struct nsproxy *nsp = current->nsproxy;
    struct pid_namespace *active_pidns = task_active_pid_ns(current);
    struct user_namespace *uns = current_user_ns();

    pr_info("nsinfo: comm=%s  tgid(global)=%d  tgid(vnr)=%d\n",
            current->comm, task_tgid_nr(current), task_tgid_vnr(current));

    pr_info("nsinfo: pid_ns   level=%u inum=%u | pid_ns_for_children level=%u\n",
            active_pidns->level, active_pidns->ns.inum, nsp->pid_ns_for_children->level);

    pr_info("nsinfo: net_ns   inum=%u is_init_net=%d\n",
            nsp->net_ns->ns.inum, net_eq(nsp->net_ns, &init_net));

    pr_info("nsinfo: uts_ns   inum=%u nodename=%s\n",
            nsp->uts_ns->ns.inum, utsname()->nodename);        /* utsname() = &current->nsproxy->uts_ns->name */

    pr_info("nsinfo: ipc_ns   inum=%u\n", nsp->ipc_ns->ns.inum);

    /* nsp->mnt_ns is an OPAQUE type to modules: struct mnt_namespace lives in fs/mount.h, a private
       header. Subsystems choose how much of their namespace struct they export. Use the public
       API instead (e.g. vfs_* helpers, /proc/self/mountinfo from userspace).                     */

    pr_info("nsinfo: user_ns  level=%d inum=%u  euid(in ns)=%u  euid(kuid, global)=%u\n",
            uns->level, uns->ns.inum,
            from_kuid_munged(uns, current_euid()), __kuid_val(current_euid()));

    pr_info("nsinfo: capable(CAP_SYS_ADMIN)=%d  ns_capable(own userns, CAP_SYS_ADMIN)=%d\n",
            capable(CAP_SYS_ADMIN),           /* == ns_capable(&init_user_ns, ...) */
            ns_capable(uns, CAP_SYS_ADMIN));
    return 0;
}

static void __exit nsinfo_exit(void) { }
module_init(nsinfo_init);
module_exit(nsinfo_exit);
```

### 18.2 `hello_ns.ko` — a **per-network-namespace** subsystem (`pernet_operations`)

Per-ns private state via `net_generic()`, a per-ns `/proc/net/hello_ns` entry, and a per-ns
netfilter hook. Loading the module runs `init` for **every existing** netns; creating a new
netns later runs `init` again; destroying a netns runs `exit`.

```c
// hello_ns.c
#include <linux/module.h>
#include <linux/proc_fs.h>
#include <linux/seq_file.h>
#include <linux/seq_file_net.h>
#include <linux/netfilter.h>
#include <linux/netfilter_ipv4.h>
#include <net/net_namespace.h>
#include <net/netns/generic.h>

MODULE_LICENSE("GPL");

struct hello_net {                    /* private data, one instance per struct net            */
    unsigned long pkts;               /* packets seen in THIS namespace's PRE_ROUTING          */
    unsigned long born;               /* jiffies at ns creation                                */
};
static unsigned int hello_net_id;     /* index into net->gen->ptr[], assigned at registration  */

static unsigned int hello_hook(void *priv, struct sk_buff *skb,
                               const struct nf_hook_state *state)
{
    struct net *net = state->net;                     /* namespace of this packet, handed to us */
    struct hello_net *hn = net_generic(net, hello_net_id);
    hn->pkts++;                                       /* (use per-cpu counters in real code)    */
    return NF_ACCEPT;
}

static const struct nf_hook_ops hello_ops = {
    .hook     = hello_hook,
    .pf       = NFPROTO_IPV4,
    .hooknum  = NF_INET_PRE_ROUTING,
    .priority = NF_IP_PRI_FIRST,
};

static int hello_show(struct seq_file *seq, void *v)
{
    struct net *net = seq_file_single_net(seq);       /* netns of the /proc/net reader's TASK   */
    struct hello_net *hn = net_generic(net, hello_net_id);

    seq_printf(seq, "netns inum=%u pkts=%lu age_ms=%u\n",
               net->ns.inum, hn->pkts, jiffies_to_msecs(jiffies - hn->born));
    return 0;
}

static int __net_init hello_net_init(struct net *net)
{
    struct hello_net *hn = net_generic(net, hello_net_id);   /* zeroed memory of .size bytes   */
    int err;

    hn->born = jiffies;
    if (!proc_create_net_single("hello_ns", 0444, net->proc_net, hello_show, NULL))
        return -ENOMEM;
    err = nf_register_net_hook(net, &hello_ops);             /* hook list is per-net           */
    if (err)
        remove_proc_entry("hello_ns", net->proc_net);
    return err;
}

static void __net_exit hello_net_exit(struct net *net)
{
    nf_unregister_net_hook(net, &hello_ops);
    remove_proc_entry("hello_ns", net->proc_net);
}

static struct pernet_operations hello_net_ops = {
    .init = hello_net_init,
    .exit = hello_net_exit,
    .id   = &hello_net_id,
    .size = sizeof(struct hello_net),
};

static int __init hello_init(void) { return register_pernet_subsys(&hello_net_ops); }
static void __exit hello_exit(void) { unregister_pernet_subsys(&hello_net_ops); }
module_init(hello_init);
module_exit(hello_exit);
```

Test:

```
# insmod hello_ns.ko
# cat /proc/net/hello_ns                       -> netns inum=4026531840 pkts=...
# unshare -n sh -c 'cat /proc/net/hello_ns'    -> netns inum=40265322xx pkts=0 age_ms=...   (separate state)
# ip netns add t1 && ip netns exec t1 cat /proc/net/hello_ns
```

`/proc/net` is a symlink to `self/net`, and `/proc/PID/net` resolves through **`PID`'s** netns
(`proc_tgid_net_lookup` → `get_proc_task_net`), which is why a plain `cat` in a different netns shows that netns's data without remounting.

Variants: `register_pernet_device()` for device-ish state (its `exit` runs *before* subsys
exits so devices are gone first); `.exit_batch` to amortize RCU grace periods over many dying
namespaces; `.pre_exit` to stop traffic before the RCU barrier.

### 18.3 The namespace-awareness pattern catalogue (what to look for in any subsystem)

```c
/* A. Which privilege check? ---------------------------------------------------------------- */
capable(CAP_SYS_MODULE);                                  /* global resource: init_user_ns only */
ns_capable(current_user_ns(), CAP_SYS_ADMIN);             /* "within my own userns"             */
ns_capable(net->user_ns, CAP_NET_ADMIN);                  /* "over THIS netns' owner"           */
file_ns_capable(file, ns, cap);                           /* creds of the OPENER (f_cred)       */
netlink_ns_capable(skb, net->user_ns, CAP_NET_ADMIN);     /* creds of the netlink SENDER        */
/* Rule: check against the OWNER user ns of the object you're modifying, using the creds of the
   entity that initiated the action (not necessarily current: e.g. file opener, socket creator).*/

/* B. UID/GID at the user boundary -------------------------------------------------------- */
kuid_t k = current_fsuid();                               /* internal, global-space id           */
uid_t  u = from_kuid_munged(current_user_ns(), k);        /* what userspace must be shown        */
kuid_t k2 = make_kuid(current_user_ns(), user_supplied);  /* from userspace; check uid_valid(k2) */
if (!uid_valid(k2)) return -EINVAL;
/* never store uid_t in kernel objects; store kuid_t */

/* C. PIDs at the user boundary ---------------------------------------------------------- */
struct pid *p = find_vpid(user_nr);                       /* interpret in CURRENT's pid ns       */
pid_t out     = pid_vnr(p);                               /* print in CURRENT's pid ns           */
pid_t theirs  = pid_nr_ns(p, task_active_pid_ns(other));  /* translate for another viewer        */
/* store `struct pid *` (refcounted) in kernel objects — never raw pid numbers.                */

/* D. Network objects ---------------------------------------------------------------------- */
struct net *net = sock_net(sk);          dev_net(dev);        seq_file_net(seq);
net_eq(net1, net2);                      /* compare namespaces */
get_net(net) / put_net(net);             /* active refs, may keep ns alive forever if leaked!   */
maybe_get_net(net);                      /* fails if ns is already dying — use from RCU context */
get_net_track(net, &tracker, GFP_KERNEL) /* ref-tracking (debug) variants in 5.x+ */
struct net *n = get_net_ns_by_pid(pid);  struct net *n2 = get_net_ns_by_fd(fd);   /* exported helpers */

/* E. Iterating all namespaces ---------------------------------------------------------- */
rcu_read_lock();
for_each_net_rcu(net)                    /* walks net_namespace_list */
    pr_info("net inum=%u\n", net->ns.inum);
rcu_read_unlock();
/* for_each_process(p) + task_active_pid_ns(p) to discover pid namespaces (under rcu/tasklist) */

/* F. Reading ANOTHER task's namespace safely ---------------------------------------------- */
struct net *net = NULL;
task_lock(tsk);                                           /* or rcu + task_nsproxy() in new kernels */
if (tsk->nsproxy) net = get_net(tsk->nsproxy->net_ns);
task_unlock(tsk);

/* G. A sysctl or procfs file visible per ns */
register_net_sysctl(net, "net/foo", table);               /* table .data rebased into the net's private area */
proc_create_net(...), proc_create_net_single(...)         /* /proc/net/NAME bound to the netns of the reader */

/* H. Hooks/lists that live in a ns -------------------------------------------------------- */
nf_register_net_hook(net, ops);   /* NOT nf_register_hook (removed) — hooks belong to a netns  */
register_netdevice_notifier_net(net, nb);                 /* per-net netdev notifier             */
```

### 18.4 Where user-namespace awareness shows up in filesystems

```c
/* fs/super.c: a filesystem type can be mounted by a non-init userns only if it opts in:      */
static struct file_system_type tmpfs_fs_type = {
    .name       = "tmpfs",
    .init_fs_context = shmem_init_fs_context,
    .fs_flags   = FS_USERNS_MOUNT,            /* <--- opt-in; the superblock is owned by the mounter's userns */
};
/* inode permission:  inode_owner_or_capable(idmap, inode) = owner (mapped through the MOUNT's idmap
   + the sb's s_user_ns) or capable_wrt_inode_uidgid(idmap, inode, CAP_FOWNER)  — and that
   cap check is ns_capable(sb->s_user_ns?, ...) *only if* inode uid/gid are mapped in that ns.   */
```

`capable_wrt_inode_uidgid()` is the reason root-in-a-container cannot override DAC on files
owned by an unmapped host uid.

---

## 19. eBPF / Tracing and Namespaces

### 19.1 Observing namespace events

```
# who is creating namespaces?
bpftrace -e 'tracepoint:syscalls:sys_enter_unshare  { printf("%s[%d] unshare flags=0x%lx\n", comm, pid, args->unshare_flags); }
             tracepoint:syscalls:sys_enter_setns    { printf("%s[%d] setns fd=%d type=0x%x\n", comm, pid, args->fd, args->flags); }
             tracepoint:syscalls:sys_enter_clone3   { printf("%s[%d] clone3\n", comm, pid); }'

# functions on the path (names vary by kernel; use `bpftrace -l 'kprobe:*ns*'`)
bpftrace -e 'kprobe:create_new_namespaces { printf("%s -> create_new_namespaces flags=0x%lx\n", comm, arg0); }
             kprobe:copy_net_ns          { printf("copy_net_ns by %s\n", comm); }
             kprobe:setup_net            { printf("setup_net\n"); }
             kprobe:cleanup_net          { printf("cleanup_net (netns teardown)\n"); }'
```

### 19.2 CO-RE program: tag events with namespace identity

```c
// ns_trace.bpf.c   (clang -O2 -g -target bpf -c; vmlinux.h from `bpftool btf dump file /sys/kernel/btf/vmlinux format c`)
#include "vmlinux.h"
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_core_read.h>
#include <bpf/bpf_tracing.h>

char LICENSE[] SEC("license") = "GPL";

struct event {
    u32 tgid;
    u32 userns, mntns, netns, pidns_children, utsns, ipcns, cgroupns;
    u64 flags;
    char comm[16];
};

struct { __uint(type, BPF_MAP_TYPE_RINGBUF); __uint(max_entries, 1 << 20); } rb SEC(".maps");

SEC("tracepoint/syscalls/sys_enter_unshare")
int on_unshare(struct trace_event_raw_sys_enter *ctx)
{
    struct task_struct *t = (struct task_struct *)bpf_get_current_task();
    struct event *e = bpf_ringbuf_reserve(&rb, sizeof(*e), 0);
    if (!e) return 0;

    e->tgid   = bpf_get_current_pid_tgid() >> 32;       /* global (init-ns) tgid                 */
    e->flags  = ctx->args[0];
    bpf_get_current_comm(&e->comm, sizeof(e->comm));

    /* Everything below is a chain of pointer loads relocated by CO-RE (works across kernel versions) */
    e->userns         = BPF_CORE_READ(t, cred, user_ns, ns.inum);
    e->mntns          = BPF_CORE_READ(t, nsproxy, mnt_ns, ns.inum);
    e->netns          = BPF_CORE_READ(t, nsproxy, net_ns, ns.inum);
    e->utsns          = BPF_CORE_READ(t, nsproxy, uts_ns, ns.inum);
    e->ipcns          = BPF_CORE_READ(t, nsproxy, ipc_ns, ns.inum);
    e->cgroupns       = BPF_CORE_READ(t, nsproxy, cgroup_ns, ns.inum);
    e->pidns_children = BPF_CORE_READ(t, nsproxy, pid_ns_for_children, ns.inum);

    bpf_ringbuf_submit(e, 0);
    return 0;
}
```

### 19.3 Helpers worth knowing

| Helper / mechanism | Use |
|---|---|
| `bpf_get_ns_current_pid_tgid(dev, ino, &nsdata, size)` | pid/tgid **as seen in a given pid ns** (identified by `dev`+`ino` of its nsfs inode) — container-relative PIDs from BPF |
| `bpf_get_netns_cookie(ctx)` | stable 64-bit netns identity from sockets/`cgroup/sock_addr`/tc ctx; Cilium keys socket-LB maps on it |
| `bpf_get_current_cgroup_id()` / `bpf_get_current_ancestor_cgroup_id()` | usual way to identify "which container" (cgroup ids), more robust than ns inums |
| `bpf_get_current_task_btf()` | typed `task_struct *` for BTF-based direct field walks (`task->nsproxy->net_ns->ns.inum`) |
| Per-netns attach | tc/XDP attach to a device **in its netns** (enter the ns or use `ip -n`); `BPF_PROG_TYPE_FLOW_DISSECTOR` is per-netns; `cgroup/*` programs follow cgroups, not netns |
| LSM hooks | `lsm/userns_create` (6.1+) to veto user-ns creation from BPF-LSM |

A key conceptual point: **BPF maps and programs are not namespaced** (global kernel objects,
visible via `bpf()` + `CAP_BPF`/`CAP_SYS_ADMIN` in init_user_ns). Per-ns identity must be put
into map **keys** by the program (pattern 2 from §1.2).

---

## 20. Rust Implementations (userspace)

Crates: [`nix`](https://crates.io/crates/nix) (safe-ish syscall wrappers), `libc` (raw), `rtnetlink`
(netlink). Versions shown (`nix 0.29`) matter: nix's feature flags gate modules. Verify signatures against the docs of the version you pin.

```toml
# Cargo.toml
[package]
name = "rustctr"
version = "0.1.0"
edition = "2021"

[dependencies]
nix  = { version = "0.29", features = ["sched", "mount", "process", "hostname", "fs", "signal", "user"] }
libc = "0.2"
```

### 20.1 A rootless mini-container in Rust (`unshare` + `fork`)

Where the C version used `clone()` + a pipe, here we use the **`unshare(2)` then `fork`** idiom:
the process unshares everything (user ns first in the same call), writes **its own** maps via
`/proc/self/*`, and then forks so the child becomes PID 1 of the new PID namespace.

```rust
// src/main.rs
use nix::mount::{mount, umount2, MntFlags, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::sys::wait::{waitpid, WaitStatus};
use nix::unistd::{chdir, execvp, fork, getegid, geteuid, pivot_root, sethostname, ForkResult};
use std::error::Error;
use std::ffi::CString;
use std::fs;

type Res<T> = Result<T, Box<dyn Error>>;

#[repr(C)]
struct IfReq {            // layout-compatible with struct ifreq (40 bytes on 64-bit): name[16] + 24-byte union
    name: [u8; 16],
    flags: libc::c_short,
    _pad: [u8; 22],
}

fn lo_up() -> Res<()> {
    unsafe {
        let s = libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        if s < 0 { return Err(std::io::Error::last_os_error().into()); }
        let mut ifr = IfReq { name: [0; 16], flags: 0, _pad: [0; 22] };
        ifr.name[..2].copy_from_slice(b"lo");
        if libc::ioctl(s, libc::SIOCGIFFLAGS as _, &mut ifr as *mut IfReq) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ifr.flags |= (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_short;
        if libc::ioctl(s, libc::SIOCSIFFLAGS as _, &mut ifr as *mut IfReq) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        libc::close(s);
    }
    Ok(())
}

/// Runs as PID 1 inside the new pid namespace, already uid 0 (mapped) with full caps in the userns.
fn container_init(rootfs: &str, cmd: &[CString]) -> Res<()> {
    // 1. Mount propagation: nothing may leak to/from the host (see guide §9.4).
    mount(None::<&str>, "/", None::<&str>, MsFlags::MS_REC | MsFlags::MS_PRIVATE, None::<&str>)?;

    // 2. UTS
    sethostname("rust-ctr")?;

    // 3. New root: bind it on itself so it is a mount point, then pivot_root into it.
    mount(Some(rootfs), rootfs, None::<&str>, MsFlags::MS_BIND | MsFlags::MS_REC, None::<&str>)?;
    chdir(rootfs)?;
    let _ = fs::create_dir(".pivot");
    pivot_root(".", ".pivot")?;
    chdir("/")?;

    // 4. /proc for OUR pid namespace
    mount(Some("proc"), "/proc", Some("proc"),
          MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC, None::<&str>)?;

    // 5. Drop the old root completely.
    umount2("/.pivot", MntFlags::MNT_DETACH)?;
    let _ = fs::remove_dir("/.pivot");

    // 6. Network: just lo.
    lo_up()?;

    // 7. Become the workload (PID 1 keeps being this exec'd program).
    execvp(&cmd[0], cmd)?;
    Ok(())
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: {} <rootfs> <cmd> [args...]", args[0]);
        std::process::exit(2);
    }
    let rootfs = args[1].clone();
    let cmd: Vec<CString> = args[2..].iter()
        .map(|s| CString::new(s.as_str()))
        .collect::<Result<_, _>>()?;

    let (uid, gid) = (geteuid(), getegid());

    // unshare(CLONE_NEWUSER) requires a single-threaded process. A plain Rust main() is
    // single-threaded unless you (or a dependency) spawned threads before this point.
    unshare(
        CloneFlags::CLONE_NEWUSER | CloneFlags::CLONE_NEWNS  | CloneFlags::CLONE_NEWPID |
        CloneFlags::CLONE_NEWUTS  | CloneFlags::CLONE_NEWIPC | CloneFlags::CLONE_NEWNET |
        CloneFlags::CLONE_NEWCGROUP,
    )?;

    // We are now inside the new user ns with caps but unmapped ids -> write our own maps.
    fs::write("/proc/self/setgroups", "deny")?;                 // before gid_map when unprivileged
    fs::write("/proc/self/gid_map", format!("0 {} 1", gid))?;
    fs::write("/proc/self/uid_map", format!("0 {} 1", uid))?;

    // unshare(CLONE_NEWPID) moved nobody; the NEXT child becomes PID 1.
    match unsafe { fork()? } {
        ForkResult::Parent { child } => match waitpid(child, None)? {
            WaitStatus::Exited(_, code)     => std::process::exit(code),
            WaitStatus::Signaled(_, sig, _) => std::process::exit(128 + sig as i32),
            _                               => std::process::exit(1),
        },
        ForkResult::Child => container_init(&rootfs, &cmd)?,
    }
    Ok(())
}
```

Why `unshare` + `fork` also works unprivileged even though the process "was unmapped" for a
moment: opening `/proc/self/uid_map` is allowed because the process holds `CAP_SETUID` in the
*new* user ns and the single-line self-map is the unprivileged exception (§5.4).

### 20.2 Walking the ownership chain with `ioctl_ns` (raw `libc`)

`_IO(0xb7, n)` = `(0xb7 << 8) | n` — plain constants (`nix::ioctl_none!` also works for
`NS_GET_USERNS`/`PARENT`/`NSTYPE`, but `NS_GET_OWNER_UID` takes a pointer argument while being
declared `_IO`, so raw `libc::ioctl` is the honest way).

```rust
// src/bin/nsowners.rs
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::MetadataExt;

const NS_GET_USERNS: libc::c_ulong    = 0xb701;
const NS_GET_PARENT: libc::c_ulong    = 0xb702;   // not used below; for PID/user hierarchies
const NS_GET_NSTYPE: libc::c_ulong    = 0xb703;
const NS_GET_OWNER_UID: libc::c_ulong = 0xb704;

fn main() -> io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "/proc/self/ns/user".into());
    let mut cur = File::open(&path)?;
    let _ = NS_GET_PARENT;

    for level in 0.. {
        let fd = cur.as_raw_fd();
        let ino = cur.metadata()?.ino();
        let ty = unsafe { libc::ioctl(fd, NS_GET_NSTYPE as _) };
        print!("{}{} ns ino={}", "  ".repeat(level),
               if ty == libc::CLONE_NEWUSER { "user" } else { "non-user" }, ino);
        if ty == libc::CLONE_NEWUSER {
            let mut owner: libc::uid_t = 0;
            if unsafe { libc::ioctl(fd, NS_GET_OWNER_UID as _, &mut owner as *mut libc::uid_t) } == 0 {
                print!("  creator euid={owner}");
            }
        }
        println!();

        let up = unsafe { libc::ioctl(fd, NS_GET_USERNS as _) };   // owner (non-user) or parent (user)
        if up < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::EPERM) {
                println!("-- top of the chain visible to us --");
                return Ok(());
            }
            return Err(e);
        }
        cur = unsafe { File::from_raw_fd(up) };      // new fd owned by us; old one closes on drop
    }
    Ok(())
}
```

### 20.3 Run a command inside another process's namespaces (`setns` in `pre_exec`)

The idiomatic Rust way is to switch namespaces **in the child only**, between `fork` and
`exec`, so the parent (and any other threads) are untouched.

```rust
// src/bin/nsrun.rs     usage: nsrun <pid> <cmd> [args...]      (join net + uts + ipc + mnt of <pid>)
use nix::sched::{setns, CloneFlags};
use std::fs::File;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() -> io::Result<()> {
    let mut a = std::env::args().skip(1);
    let pid = a.next().expect("pid");
    let cmd: Vec<String> = a.collect();

    // Open ALL fds before any setns (§4.6).
    let open = |n: &str| File::open(format!("/proc/{pid}/ns/{n}"));
    let (net, uts, ipc, mnt) = (open("net")?, open("uts")?, open("ipc")?, open("mnt")?);

    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]);
    unsafe {
        c.pre_exec(move || {                      // runs in the forked child, before exec
            let e = |x: nix::Error| io::Error::from(x);
            setns(&net, CloneFlags::CLONE_NEWNET).map_err(e)?;
            setns(&uts, CloneFlags::CLONE_NEWUTS).map_err(e)?;
            setns(&ipc, CloneFlags::CLONE_NEWIPC).map_err(e)?;
            setns(&mnt, CloneFlags::CLONE_NEWNS ).map_err(e)?;   // last
            Ok(())
        });
    }
    std::process::exit(c.status()?.code().unwrap_or(1));
}
```

(`pre_exec` is `unsafe` because only async-signal-safe operations are allowed after `fork` in a
multithreaded parent; raw `setns` syscalls are fine, allocation is not.)

### 20.4 Key insight for netns programming: a socket belongs to the netns it was created in

A socket's namespace is fixed at `socket()` time (`sk->sk_net`) and is **not** affected by later
`setns()`. This is how every tool configures a foreign namespace without staying in it: *enter,
create the socket(s), leave, keep using the socket.*

```rust
use nix::sched::{setns, CloneFlags};
use std::fs::File;

/// Create a NETLINK_ROUTE socket whose traffic is handled by `ns_path`'s network namespace.
fn netlink_socket_in(ns_path: &str) -> nix::Result<std::os::fd::OwnedFd> {
    // Namespace switching is PER THREAD: keep this on one OS thread for the whole sequence.
    let home   = File::open("/proc/thread-self/ns/net").map_err(|_| nix::Error::EIO)?;
    let target = File::open(ns_path).map_err(|_| nix::Error::ENOENT)?;

    setns(&target, CloneFlags::CLONE_NEWNET)?;
    let sock = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_ROUTE) };
    let created = if sock >= 0 { Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(sock) }) }
                  else { Err(nix::Error::last()) };
    setns(&home, CloneFlags::CLONE_NEWNET)?;           // always go back
    created
}
```

With the `rtnetlink` crate you can do the same with `new_connection()` called between the two
`setns()` calls, then drive the returned handle from any thread:

```rust
// Cargo: rtnetlink = "0.14", tokio = { version = "1", features = ["rt", "macros"] }, futures = "0.3"
// (builder method names follow rtnetlink 0.14 — check the docs for your pinned version)
use futures::TryStreamExt;
use rtnetlink::new_connection;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let child_pid: u32 = std::env::args().nth(1).expect("pid of target netns").parse()?;

    let (conn, handle, _) = new_connection()?;      // socket created in OUR (host) netns
    tokio::spawn(conn);

    // veth pair in the host netns, then push one end into the target's netns.
    handle.link().add().veth("veth-host".into(), "veth-peer".into()).execute().await?;
    let peer = handle.link().get().match_name("veth-peer".into()).execute()
        .try_next().await?.expect("peer link");
    handle.link().set(peer.header.index).setns_by_pid(child_pid).execute().await?;  // IFLA_NET_NS_PID

    // Bring up the host end.
    let host = handle.link().get().match_name("veth-host".into()).execute()
        .try_next().await?.expect("host link");
    handle.link().set(host.header.index).up().execute().await?;
    Ok(())
}
```

To then configure `eth0` *inside* the target namespace, create a second `rtnetlink` connection
using the enter/create/leave trick above (`new_connection()` between the `setns` calls).

---

## 21. Go Implementation Notes

Go is what most of the container ecosystem is written in; its runtime adds two pitfalls.

### 21.1 Letting `os/exec` do the clone for you

```go
package main

import (
	"os"
	"os/exec"
	"syscall"
)

func main() {
	cmd := exec.Command("/bin/sh")
	cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
	cmd.SysProcAttr = &syscall.SysProcAttr{
		Cloneflags: syscall.CLONE_NEWUSER | syscall.CLONE_NEWNS | syscall.CLONE_NEWPID |
			syscall.CLONE_NEWUTS | syscall.CLONE_NEWIPC | syscall.CLONE_NEWNET,
		// Go's forkExec writes /proc/<child>/{uid_map,gid_map,setgroups} from the parent via a
		// sync pipe — exactly the protocol of §17.4.
		UidMappings:                []syscall.SysProcIDMap{{ContainerID: 0, HostID: os.Getuid(), Size: 1}},
		GidMappings:                []syscall.SysProcIDMap{{ContainerID: 0, HostID: os.Getgid(), Size: 1}},
		GidMappingsEnableSetgroups: false,                     // writes "deny" to setgroups
	}
	if err := cmd.Run(); err != nil {
		panic(err)
	}
}
```

### 21.2 Pitfall #1 — namespaces are per **thread**; goroutines hop threads

```go
import (
	"os"
	"runtime"

	"golang.org/x/sys/unix"
)

// Run fn inside the network namespace at path, then return to the original one.
func inNetns(path string, fn func() error) error {
	runtime.LockOSThread() // pin this goroutine to one OS thread for the duration

	orig, err := os.Open("/proc/thread-self/ns/net") // per-thread view, NOT /proc/self
	if err != nil { runtime.UnlockOSThread(); return err }
	defer orig.Close()

	target, err := os.Open(path)
	if err != nil { runtime.UnlockOSThread(); return err }
	defer target.Close()

	if err := unix.Setns(int(target.Fd()), unix.CLONE_NEWNET); err != nil {
		runtime.UnlockOSThread()
		return err
	}
	ferr := fn() // fn must NOT start goroutines expecting to be in the netns: they run on other threads

	if err := unix.Setns(int(orig.Fd()), unix.CLONE_NEWNET); err != nil {
		// Thread is now tainted. Deliberately DO NOT unlock: when the locked goroutine exits,
		// the runtime terminates the thread instead of reusing it for other goroutines.
		return err
	}
	runtime.UnlockOSThread()
	return ferr
}
```

### 21.3 Pitfall #2 — `setns(CLONE_NEWNS)` and `CLONE_NEWUSER` in a multithreaded process

Go threads are created with `CLONE_FS`, so `current->fs->users > 1` and `setns(mnt)` fails with `EINVAL`;
`setns(user)` requires a single thread. Solutions:

* On a locked thread, first `unix.Unshare(unix.CLONE_FS)` (gives *that thread* its own `fs_struct`), then `Setns(mnt)`.
* For user-ns changes: do it before the Go runtime starts other threads — **runc's `nsexec`** is a
  C `__attribute__((constructor))` that runs before Go's runtime initializes and does the whole
  clone/setns dance single-threaded, then hands over.
* Or do the work in a short-lived child (`exec` self with a re-exec flag, as many CNI/rootless tools do).

---

## 22. Rust in the Kernel (Rust-for-Linux)

### 22.1 What exists in-tree (and what doesn't)

Namespace support in the in-kernel Rust abstractions is **deliberately minimal** and moves fast
between releases. As of the 6.x series you will find roughly:

| Abstraction (`rust/kernel/…`) | Purpose |
|---|---|
| `task.rs`: `Task`, `CurrentTask`, `kernel::current!()` | Safe wrapper of `task_struct`; `Task::pid()`, `Task::pid_in_current_ns()`, `Task::euid()`, `Task::get_pid_ns()` (version dependent) |
| `pid_namespace.rs`: `PidNamespace` | Ref-counted wrapper over `struct pid_namespace` (`get_pid_ns`/`put_pid_ns`); added for Binder to translate PIDs |
| `cred.rs`: `Credential` | wrapper of `struct cred` (`get_cred`/`put_cred`) |
| `task.rs`: `Kuid`, `Kgid` (version dependent) | typed kernel-global uid/gid, mirrors `kuid_t` |
| `net/…` | very limited (PHY drivers); **no** `struct net` / pernet abstraction upstream |

Anything else (netns, mnt ns, user-ns maps, `ns_capable`) you must reach through `bindings::*`
(raw `unsafe`) or write your own safe wrappers. **Verify names against your tree's `rust/kernel/`
and `rust/helpers/`** — treat the code below as an annotated sketch.

### 22.2 Sketch: a module that inspects the loader's namespaces

```rust
// SPDX-License-Identifier: GPL-2.0
//! rust_nsinfo.rs — print namespace info of the task that loads the module (illustrative).

use kernel::prelude::*;

module! {
    type: NsInfo,
    name: "rust_nsinfo",
    author: "you",
    description: "Print namespaces of the loading task",
    license: "GPL",
}

struct NsInfo;

impl kernel::Module for NsInfo {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        let task = kernel::current!();

        // Safe, in-tree abstractions:
        pr_info!("tgid(global)={} pid-in-current-ns={}\n", task.pid(), task.pid_in_current_ns());

        // Raw access through bindgen'd structs (needs the headers in rust/bindings/bindings_helper.h).
        // SAFETY: `current` is valid for the call and only the task itself replaces its own
        // `nsproxy`, so reading it without `task_lock` is sound for `current` (not for other tasks).
        unsafe {
            let t = task.as_ptr();                     // *mut bindings::task_struct
            let nsp = (*t).nsproxy;
            pr_info!("net inum={}\n", (*(*nsp).net_ns).ns.inum);
            pr_info!("uts inum={}\n", (*(*nsp).uts_ns).ns.inum);
            pr_info!("ipc inum={}\n", (*(*nsp).ipc_ns).ns.inum);
        }
        Ok(NsInfo)
    }
}
```

### 22.3 Recipe: a safe, ref-counted wrapper for a namespace type

This is exactly how upstream wraps `pid_namespace`. Rust forces you to answer the questions the
C code answers by convention: *who owns a reference, is it `Send`/`Sync`, can it dangle?*

```rust
// 1) C helpers (rust/helpers/net.c): bindgen can't call `static inline` functions.
//      #include <net/net_namespace.h>
//      struct net *rust_helper_get_net(struct net *net) { return get_net(net); }
//      void        rust_helper_put_net(struct net *net) { put_net(net); }

// 2) The wrapper type (rust/kernel/net/netns.rs — hypothetical, not upstream)
use crate::{bindings, types::{ARef, AlwaysRefCounted, Opaque}};
use core::ptr::NonNull;

/// A network namespace. Always accessed through `&NetNs` or `ARef<NetNs>`.
#[repr(transparent)]
pub struct NetNs(Opaque<bindings::net>);

impl NetNs {
    /// # Safety
    /// `ptr` must be valid for `'a` (caller holds a reference or an RCU read section).
    pub unsafe fn from_ptr<'a>(ptr: *const bindings::net) -> &'a Self {
        // SAFETY: `NetNs` is `repr(transparent)` over the C struct.
        unsafe { &*ptr.cast() }
    }
    pub fn inum(&self) -> u32 {
        // SAFETY: self.0 is a valid `struct net` for as long as `&self` exists.
        unsafe { (*self.0.get()).ns.inum }
    }
    pub fn is_init(&self) -> bool {
        core::ptr::eq(self.0.get(), unsafe { core::ptr::addr_of!(bindings::init_net) })
    }
}

// SAFETY: get_net/put_net implement the refcount protocol; &NetNs is a live reference.
unsafe impl AlwaysRefCounted for NetNs {
    fn inc_ref(&self) { unsafe { bindings::rust_helper_get_net(self.0.get()) }; }
    unsafe fn dec_ref(obj: NonNull<Self>) { unsafe { bindings::rust_helper_put_net(obj.cast().as_ptr()) }; }
}
// SAFETY: struct net is refcounted and internally synchronized.
unsafe impl Send for NetNs {}
unsafe impl Sync for NetNs {}
```

### 22.4 Design sketch: a typed `pernet_operations`

```rust
/// A subsystem with state per network namespace (hypothetical API shape).
pub trait PerNet: Sized + Send + Sync {
    /// Data stored in `net_generic(net, id)` — dropped automatically when the netns exits.
    type Data: Send + Sync;
    fn init(net: &NetNs) -> Result<Self::Data>;      // maps to pernet_operations.init  (called per existing + new netns)
    fn exit(net: &NetNs, data: &mut Self::Data);     // maps to .exit
}
// The registration object would:
//   - own a `bindings::pernet_operations` (pinned, so its address is stable),
//   - set `.size = size_of::<Self::Data>()` and `.id = &mut ID`,
//   - in the C-ABI trampoline: net_generic(net, ID) -> *mut Data; ptr::write on init, drop_in_place on exit,
//   - call unregister_pernet_subsys() in Drop (which runs exit() for all live netns).
```

Rust's ownership gives you the property the C code only hopes for: **a `Data` can't outlive its
netns and can't be touched from the wrong one**, because the only way to obtain `&Data` is through
a `&NetNs` the framework hands you.

---

## 23. Security Model, Attack Surface, Hardening

### 23.1 The layered model

```
          what a "container" really stacks (each layer fails independently)
 +-------------------------------------------------------------------------------+
 | namespaces        : WHAT you can see/name          (this guide)                |
 | cgroups           : HOW MUCH you can consume       (cpu, mem, io, pids, ...)   |
 | capabilities      : WHICH privileged ops you may   (bounding set, ambient)     |
 | seccomp-bpf       : WHICH syscalls/args you may call                           |
 | LSM (AppArmor/SELinux/Landlock) : WHICH objects you may touch (label policy)    |
 | no_new_privs, read-only/masked paths, rlimits, sysctls                          |
 +-------------------------------------------------------------------------------+
                         ONE shared kernel underneath all of it
```

### 23.2 Why user namespaces are a double-edged sword

Unprivileged user namespaces **hand unprivileged users `CAP_SYS_ADMIN`/`CAP_NET_ADMIN` over
objects they own**, which exposes large kernel code paths that were previously root-only:

* **netfilter/nftables**, `act_*`/`cls_*` traffic control, `xfrm`, `AF_PACKET`, `AF_ALG`, tun/tap, `vsock`.
* **Mount code**: overlayfs, fuse, `proc`/`sysfs` quirks, bind-mount tricks.
* **`/proc/sys` namespaced sysctls**, `io_uring` (where enabled), `perf`/BPF if separately allowed.

A large fraction of recent Linux local-privilege-escalation CVEs follow the shape
*"unprivileged userns → CAP_NET_ADMIN in netns → bug in netfilter/tc/…"* or
*"→ CAP_SYS_ADMIN in mntns → overlayfs/fuse bug"*. The namespace is the **enabler**, not the bug.

### 23.3 Escape/bug classes to understand

| Class | Mechanism | Mitigation |
|---|---|---|
| Missing/incorrect `ns_capable` vs `capable` | A global resource is guarded by an ns-scoped check | code review rule (§18.3 A); `capable()` for global state |
| Namespace "leak" via fd passing | Open fd on host `/proc/1/ns/*`, mount, or directory handed into container | close-on-exec, don't mount host paths, `O_PATH` discipline |
| Host path exposure | `/proc/PID/root`, `/proc/PID/cwd`, `/proc/PID/exe` magic links to files outside the container; e.g. the runc `/proc/self/exe` overwrite (CVE-2019-5736) | `PR_SET_DUMPABLE`, re-exec from sealed memfd, `proc` `hidepid`, ptrace_scope |
| Mount propagation leaks | shared `/` copied into new mntns | `MS_REC|MS_PRIVATE` first (§9.4) |
| `pivot_root`/chroot misuse | old root still reachable | `pivot_root` + `MNT_DETACH` + close fds |
| uid-mapping confusion | setuid binaries, files owned by *mapped* IDs on shared volumes | disjoint subuid ranges per container, idmapped mounts, `nosuid` |
| `setgroups`/negative ACL bypass | dropping groups to evade group-deny permissions | `setgroups=deny` for unprivileged gid_map |
| PID namespace `/proc` leakage | wrong proc mount shows host PIDs | mount proc after unshare; `hidepid=2` |
| Time-of-check on netns teardown | races in `cleanup_net` vs per-net data | RCU + `maybe_get_net` discipline in code |
| Kernel info leaks | `/proc/kallsyms`, `dmesg`, `/sys/kernel/*` not namespaced | `kptr_restrict`, `dmesg_restrict`, masked paths |
| Resource exhaustion | namespace creation floods (each `net` ns, mount, user ns costs memory) | `/proc/sys/user/max_*_namespaces`, cgroup `pids`, `fs.mount-max` |

### 23.4 Hardening checklist

```
 [ ] user.max_user_namespaces=0 on hosts that don't need rootless containers/browsers/flatpak
 [ ] kernel.unprivileged_userns_clone=0      (Debian/Ubuntu)
 [ ] kernel.apparmor_restrict_unprivileged_userns=1   (Ubuntu 24.04+; allow-list programs)
 [ ] seccomp default profile (deny unshare/setns/clone with CLONE_NEW* for non-privileged workloads)
 [ ] drop CAP_SYS_ADMIN, CAP_NET_ADMIN, CAP_SYS_PTRACE...; keep bounding set minimal; no_new_privs
 [ ] MAC profile (AppArmor/SELinux) on every container
 [ ] mask/readonly: /proc/{kcore,keys,timer_list,sched_debug,sysrq-trigger}, /sys/firmware, /proc/sys
 [ ] kernel.kptr_restrict>=1, kernel.dmesg_restrict=1, kernel.unprivileged_bpf_disabled=1, kernel.perf_event_paranoid>=2
 [ ] rootless: disjoint /etc/subuid ranges, newuidmap trusted, fuse-overlayfs or kernel overlayfs with userxattr
 [ ] strong isolation needs? => gVisor / Kata / Firecracker (VM or user-space kernel), not just namespaces
```

---

## 24. Pitfalls and Gotchas Checklist

1. **`unshare(CLONE_NEWPID)` doesn't move you.** Only children. Fork next; PID 1 = first child.
2. **`setns(CLONE_NEWPID)` and `setns(CLONE_NEWTIME)` also only affect children.**
3. **`unshare(CLONE_NEWUSER)` fails in multithreaded processes** (`EINVAL`) — and Go/Java/Rust-with-threads
   apps are almost always multithreaded. Do it before spawning threads or in a helper process.
4. **`setns(CLONE_NEWNS)` fails if `fs_struct` is shared** (`EINVAL`) — same multithreading problem; `unshare(CLONE_FS)` first.
5. **Order of `setns`**: user first, mnt last (§4.6). Open all `/proc/PID/ns/*` fds up front.
6. **New PID ns without remounting `/proc`** → `ps` shows the host. And without a *mount ns* the remount affects the host.
7. **New mount ns without `MS_REC|MS_PRIVATE`** when `/` is shared → mounts leak to the host.
8. **`pivot_root` needs a mount point, non-shared parents, unlocked root** — bind the new root onto itself.
9. **uid_map/gid_map are write-once**; unprivileged writers must write `deny` to `setgroups` **before** `gid_map`.
10. **Maps are interpreted relative to the writer's user namespace** and the "outside" IDs must be valid there.
11. **Unmapped IDs** show as 65534; `chown` to them fails with `EINVAL`; setuid-to-unmapped fails.
12. **PID 1 ignores signals without handlers** (and `SIGKILL`/`SIGSTOP` from inside). Use an init shim; handle `SIGTERM`; reap zombies.
13. **Killing PID 1 kills the whole PID namespace** (SIGKILL to everyone).
14. **Netns lives while *anything* references it** (socket, veth peer in another ns, bind mount, `/proc/*/ns/net` fd) — leaks are invisible with `ip netns list` for unnamed ones; use `lsns -t net`.
15. **Netns teardown is asynchronous**; rapid create/delete loops can pile up in `cleanup_net`.
16. **A new netns has only a *down* `lo`.** Bring it up (`localhost` doesn't work otherwise).
17. **Sockets keep the netns of their creation** — and so do netlink sockets (§20.4). Switching your thread's netns later doesn't retarget existing fds.
18. **Per-thread namespaces** (`/proc/self/ns/*` reflects the *main thread*; use `/proc/thread-self/ns/*`).
19. **Moving devices**: netns-local devices (lo, bridge, vxlan…) can't move; physical NICs return to init_net when the ns dies; veth peers vanish with their ns.
20. **sysfs** (`/sys/class/net`) reflects the netns of the *mounter*; remount `/sys` after `setns(net)`.
21. **IPC**: `/dev/shm` is *not* an IPC-namespace resource, it's a tmpfs governed by the mount ns.
22. **AF_UNIX**: pathname sockets → mount ns; abstract sockets (`@name`) → network ns. Sharing a socket path across containers requires sharing mounts.
23. **Time ns**: only monotonic & boottime; offsets must be written **before** the first process enters; `CLOCK_REALTIME` untouched.
24. **Cgroup ns** is cosmetic; it doesn't confine. A process can still be moved by something with access to the real hierarchy.
25. **Capabilities are per-userns**: `CAP_SYS_ADMIN` in a child userns does *not* allow module loading, global sysctls, or device nodes.
26. **`/proc/sys/net`** namespaced sysctls need the netns's owner privilege; some knobs are global-only or read-only inside containers.
27. **`clone()` stack argument**: pass the *top* of the stack on x86/arm; use `clone3`/`fork`+`unshare` to avoid manual stacks.
28. **`CLONE_NEWTIME` isn't valid for `clone()`** (flag collides with `CSIGNAL`); use `unshare` or `clone3`.
29. **Resource limits for namespaces** (`ENOSPC`/`EUSERS`) come from `max_*_namespaces` and nesting depth 32 — not from memory.
30. **Containers in containers**: each nested level adds PID levels (`struct pid` grows), mount propagation subtleties, and user-ns uid-mapping composition; check `NSpid`, `uid_map` at each level.

---

## 25. Version History

| Kernel | Event |
|---|---|
| 2.4.19 (2002) | Mount namespaces (`CLONE_NEWNS`) |
| 2.6.16 (2006) | `unshare(2)` |
| 2.6.19 (2006) | UTS and IPC namespaces |
| 2.6.23–2.6.24 | PID namespace; network namespace (first versions); user namespace (incomplete) |
| 2.6.29 | Network namespace support considered complete for most subsystems |
| 3.0 | `setns(2)`, `/proc/PID/ns/*` as bind-mountable/openable files |
| 3.5–3.8 | User-namespace conversion of subsystems to `kuid_t`/`kgid_t`; **3.8**: user namespaces usable by unprivileged users (`CLONE_NEWUSER` without privilege) |
| 3.12–3.19 | Mount-ns hardening for user-ns-owned copies (`MNT_LOCKED`); **3.19**: `/proc/PID/setgroups` (`deny`) added to close the group-drop bypass |
| 4.6 | Cgroup namespace |
| 4.9 | `ioctl_ns(2)` (`NS_GET_USERNS`, `NS_GET_PARENT`, ...) |
| 4.11 | `NS_GET_NSTYPE`, `NS_GET_OWNER_UID` |
| 4.15 | `uid_map` extents raised from 5 to 340 |
| 5.2 | New mount API: `fsopen`, `fsmount`, `move_mount`, `open_tree`, `fspick` |
| 5.3 | `clone3(2)`, `pidfd_open` |
| 5.5 | `clone3(set_tid)` |
| 5.6 | **Time namespace** |
| 5.7 | `CLONE_INTO_CGROUP` |
| 5.8 | `setns()` on a pidfd (multi-namespace atomic join) |
| 5.11 | overlayfs mountable in user namespaces |
| 5.12 | Idmapped mounts (`mount_setattr`) |
| 6.1 | `security_create_user_ns` LSM hook |
| 6.8 | `statmount`/`listmount`, unique 64-bit mount IDs |
| 6.x | 64-bit namespace IDs, nsfs file handles / enumeration work (check your version) |

(Versions are approximate for the smaller items; consult `man 7 namespaces`, `man 2 unshare`, and the kernel git log for exactness.)

---

## 26. Cheat Sheet

### 26.1 One-liners

```bash
unshare -Urm                       # rootless new user+mount ns, map me to root
unshare -Urmpf --mount-proc sh     # + pid ns (forked, so sh is PID 1) with fresh /proc
unshare -n sh -c 'ip link'         # new netns (root): only lo (down)
unshare --uts sh -c 'hostname x; hostname'
unshare --time --monotonic=3600 sh -c 'cat /proc/uptime'
sudo nsenter -t <PID> -a sh        # join every ns of PID
sudo nsenter -t <PID> -n ss -tlnp  # peek at a container's sockets from the host (uses host's ss binary)
lsns -t net -o NS,NPROCS,PID,COMMAND
for f in /proc/$$/ns/*; do printf '%s -> %s\n' "$f" "$(readlink $f)"; done
ip netns add n1; ip link add v0 type veth peer name v1; ip link set v1 netns n1
ip netns exec n1 ip addr add 10.9.0.2/24 dev v1; ip netns exec n1 ip link set v1 up
cat /proc/<PID>/status | grep -E 'NSpid|NStgid|CapEff'
findmnt -o TARGET,PROPAGATION -R /
sysctl user.max_user_namespaces user.max_net_namespaces
```

### 26.2 Which namespace is the "owner" of which privilege decision?

```
 "Can I do X to object O?"  =  ns_capable( O->user_ns , CAP )   ∧ (object-specific rules)

   sethostname           -> uts_ns->user_ns       CAP_SYS_ADMIN
   mount()/umount()      -> mnt_ns->user_ns       CAP_SYS_ADMIN  (+ fs type FS_USERNS_MOUNT, sb->s_user_ns)
   netlink/ioctl on dev  -> net->user_ns          CAP_NET_ADMIN
   shmctl/msgctl limits  -> ipc_ns->user_ns       CAP_SYS_RESOURCE / CAP_IPC_OWNER
   kill(pid)             -> target cred->user_ns  CAP_KILL (+ uid match rules)
   write uid_map         -> target user ns        CAP_SETUID (unprivileged: self-map exception)
   settimeofday          -> init_user_ns ONLY     CAP_SYS_TIME   (global)
   timens_offsets        -> time_ns->user_ns      CAP_SYS_TIME
   create ANY ns         -> current user ns       CAP_SYS_ADMIN  (CLONE_NEWUSER: none)
```

### 26.3 One diagram to hold in your head

```
 task_struct ──cred──> user_ns ◄────────── owner of ───────────────┐
      │                  ▲  │parent                                │
      │                  │  ▼                                      │
      └─nsproxy─┬─ uts_ns ─┤                                       │
                ├─ ipc_ns ─┤  every ns object =                    │
                ├─ mnt_ns ─┤   { ns_common{inum,ops,count},        │
                ├─ net_ns ─┤     user_ns*(owner),  <-- ns_capable() decides privilege
                ├─ cgroup_ns┤    per-type tables/state }           │
                ├─ time_ns* ┤                                      │
                └─ pid_ns_for_children*                            │
 task_struct ──thread_pid──> struct pid{ level; numbers[level+1]={nr,pid_ns} } ──ns──> pid_ns ──parent──> ...
   (* = applies to FUTURE children only)
 nsfs inode (st_ino = ns->inum)  <-- /proc/PID/ns/*  <-- open() / setns() / ioctl_ns() / bind mount (pin)
```

---

## 27. Exercises to Cement the Mental Model

Do these; each forces one of the invariants from §1.3.

1. **Identity.** Run `readlink /proc/self/ns/net` in two terminals, then in `unshare -n`. Predict
   which values match before running. (Invariant: identity = nsfs inode.)
2. **PID levels.** Run `unshare -Urpf --mount-proc sh`; in it `cat /proc/self/status | grep NSpid`;
   from the host, find the shell PID with `pgrep` and compare. Add one more nesting (`unshare` inside) and observe three numbers.
3. **Children-only.** In C: `unshare(CLONE_NEWPID)`; print `getpid()`; `fork()`; print in both. Explain via `pid_ns_for_children`.
4. **Ownership.** `unshare -Urn`, then run `./nsowners /proc/self/ns/net` (§17.6). Count levels. Then `setns` from there into the host netns — why does it fail with `EPERM`? (Hint: `cap_capable` loop, no caps *upward*.)
5. **Propagation lab.** Create `/mnt/a`, `mount --bind /mnt/a /mnt/a`, `mount --make-shared /mnt/a`; in `unshare -m`, observe `shared:N` in `mountinfo`; `mount --make-slave /mnt/a` inside; test which direction mounts flow.
6. **Netns pin.** Use §17.7; kill every process; verify `ip netns list` still shows it and its `veth` peers; `umount` the pin; watch `cleanup_net` with `bpftrace -e 'kprobe:cleanup_net{printf("cleanup\n")}'`.
7. **Pernet module.** Build §18.2; create 100 namespaces in a loop (`ip netns add n$i`), check `dmesg`/`/proc/net/hello_ns` per ns, then delete all and confirm `.exit` ran 100 times (add a `pr_info`).
8. **Capability scope.** In `unshare -Ur`, try: `mount -t tmpfs x /mnt` (works with `-m`), `mknod /tmp/c c 1 3` (fails), `ip link add dummy0 type dummy` (needs `-n`; works), `insmod` (fails), `sysctl -w net.ipv4.ip_forward=1` (works only with `-n`). Explain each via §5.7.
9. **Time.** Reproduce §17.9; show that `date` (realtime) is unchanged but `/proc/uptime` shifts.
10. **Write your own.** Extend `minictr` (§17.4) to create a veth pair (parent side via `rtnetlink`/`ip` in the host ns, peer moved into the child's netns by PID), assign addresses, add a default route, and `ping` between host and container. Then rewrite the same in Rust with `rtnetlink` (§20.4).

---

## 28. References and Source Map

### 28.1 Man pages (authoritative, kept current by the kernel man-pages project)

`namespaces(7)`, `user_namespaces(7)`, `pid_namespaces(7)`, `mount_namespaces(7)`,
`network_namespaces(7)`, `cgroup_namespaces(7)`, `time_namespaces(7)`, `ipc_namespaces(7)`, `uts_namespaces(7)`,
`clone(2)`, `clone3(2)`, `unshare(2)`, `setns(2)`, `ioctl_ns(2)`, `pivot_root(2)`, `mount(2)`, `mount_setattr(2)`,
`pidfd_open(2)`, `capabilities(7)`, `credentials(7)`, `veth(4)`, `ip-netns(8)`, `unshare(1)`, `nsenter(1)`, `lsns(8)`.
Kernel docs: `Documentation/filesystems/sharedsubtree.rst`, `Documentation/admin-guide/namespaces/`, `Documentation/networking/netdevices.rst`.

### 28.2 Kernel source map

```
 include/linux/nsproxy.h            struct nsproxy, switch_task_namespaces, task_lock rules
 kernel/nsproxy.c                   create_new_namespaces, copy_namespaces, unshare_nsproxy_namespaces, setns()
 include/linux/ns_common.h          struct ns_common
 include/linux/proc_ns.h            struct proc_ns_operations, init inode constants
 fs/nsfs.c, fs/proc/namespaces.c    namespace files, ioctls, /proc/PID/ns/*
 include/uapi/linux/nsfs.h          NS_GET_* ioctl numbers
 include/uapi/linux/sched.h         CLONE_* flags, struct clone_args
 kernel/fork.c                      copy_process, kernel_clone, clone3, ksys_unshare
 kernel/cred.c, security/commoncap.c  creds, cap_capable()
 kernel/user_namespace.c            user ns creation, map_write, make_kuid/from_kuid, ns operations
 kernel/ucount.c                    per-user ns counters, /proc/sys/user/*
 kernel/utsname.c, kernel/utsname_sysctl.c    UTS ns
 ipc/namespace.c, ipc/util.c        IPC ns
 kernel/pid.c, kernel/pid_namespace.c, include/linux/pid_namespace.h    PID ns
 fs/namespace.c, fs/mount.h, fs/pnode.c, fs/proc_namespace.c    mount ns, propagation, mountinfo
 net/core/net_namespace.c, include/net/net_namespace.h, include/net/netns/generic.h   net ns, pernet_operations
 net/core/dev.c (dev_change_net_namespace), drivers/net/veth.c, net/core/skbuff.c (skb_scrub_packet)
 kernel/cgroup/namespace.c          cgroup ns
 kernel/time/namespace.c, kernel/time/namespace_vdso.c, arch/*/vdso/    time ns
 rust/kernel/{task,pid_namespace,cred}.rs, rust/helpers/    Rust-for-Linux wrappers
 tools/testing/selftests/{namespaces,mount_setattr,pidfd,timens,net}/   executable specs
```

### 28.3 Reading order for the source (fastest path to understanding)

1. `include/linux/nsproxy.h` → `kernel/nsproxy.c` (`create_new_namespaces`, `setns`).
2. `kernel/utsname.c` (smallest namespace: read it fully, ~150 lines).
3. `kernel/pid.c` + `kernel/pid_namespace.c` (`alloc_pid`, `zap_pid_ns_processes`).
4. `kernel/user_namespace.c` + `security/commoncap.c` (`cap_capable`).
5. `net/core/net_namespace.c` (`setup_net`, `cleanup_net`, pernet registration).
6. `fs/namespace.c` + `fs/pnode.c` (hardest; read `copy_mnt_ns`, `propagate_mnt`, `pivot_root`).
7. `kernel/time/namespace.c` and `kernel/cgroup/namespace.c` last.

---

*End of guide.*
