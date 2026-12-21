# File Descriptors on Linux: From Mental Model to Kernel

A guide for people who want to reason about I/O correctly, with C, Go, Rust and kernel code.

## Contents

1. The mental model
2. Kernel internals
3. Standard streams and redirection
4. The core system calls
5. Flags
6. Duplication, fork, exec and threads
7. Everything that can be a file descriptor
8. Passing descriptors between processes
9. Buffering and durability
10. Blocking, non-blocking and readiness
11. select, poll, epoll and io_uring
12. Zero-copy and memory mapping
13. File locking
14. Limits and exhaustion
15. Security
16. C implementations
17. Go: runtime behavior and implementations
18. Rust: ownership and implementations
19. Kernel side: writing a driver
20. Observing and debugging
21. Bug catalogue, exercises and cheat sheet

---

## 1. The mental model

A **file descriptor (fd)** is a small non-negative integer that a process uses to name an object the kernel holds open for it. It is not the file, and it holds no data. It is an index into a per-process table. User space only ever holds the number; the kernel holds the object. That is why the kernel can check permissions once at `open`, and why a process cannot forge access by guessing numbers: an index only reaches what is already in its own table.

There are **three layers**, and nearly every surprising behavior follows from knowing which layer owns what.

```
 Process A                    Kernel (system wide)
 fd table                     open file descriptions        inodes / objects
+----+---------+             +----------------------+      +--------------------+
| 0  | CLOEXEC=0|----------->| offset, status flags |----->| /dev/pts/0         |
| 1  | CLOEXEC=0|----------->| mode, f_op, refcount |      +--------------------+
| 3  | CLOEXEC=1|------+     +----------------------+      +--------------------+
+----+---------+       +---->| offset=120, O_APPEND |----->| /var/log/app.log   |
 Process B             +---->| refcount=2           |      | size, perms, pages |
+----+---------+       |     +----------------------+      +--------------------+
| 7  | CLOEXEC=0|------+     | offset=0, O_RDONLY   |----->  (same inode)
+----+---------+             +----------------------+
```

| Layer | Created by | Holds | Shared by |
|---|---|---|---|
| Descriptor (table slot) | `open`, `dup`, `fork`... | pointer, close-on-exec bit | threads of one process |
| Open file description (`struct file`) | `open`, `socket`, `pipe`... | offset, status flags, access mode, credentials | `dup`, `fork`, fd passing |
| Inode or object | the filesystem or subsystem | data, size, ownership, locks | every opener |

Three rules to memorize:

1. **`open` makes a new description; `dup` and `fork` make new references to an existing one.** Two `open` calls on one file have independent offsets. Two `dup`ed fds share one offset.
2. **An object lives while references exist.** `close` drops one reference. A deleted file keeps its disk space while anyone holds it open, because `unlink` removes a *name*, not the inode.
3. **The number is recycled.** The kernel always hands out the lowest free number. A stale integer can silently point at something else.

A useful analogy: the fd is a coat-check ticket, the description is the slip behind the counter with notes on it (your position), and the inode is the coat. Photocopying a ticket (`dup`) still leads to the same slip.

### Questions to ask about any fd

- What object does it refer to, and can that object block?
- Who else references the same description (and can move my offset or change my flags)?
- Who is responsible for closing it, exactly once?
- Should a child program inherit it?
- What happens on a partial transfer, a signal, or a vanished peer?

---

## 2. Kernel internals

### 2.1 The structures

Simplified from the kernel source (`include/linux/fdtable.h`, `include/linux/fs.h`). Field names shift between versions.

```c
struct task_struct {            /* one per thread */
    struct files_struct *files; /* threads of a process share this */
};

struct files_struct {
    atomic_t count;              /* tasks sharing the table */
    struct fdtable __rcu *fdt;   /* current table, swapped on growth */
    spinlock_t file_lock;        /* protects updates */
    unsigned int next_fd;        /* hint for lowest free slot */
    struct file __rcu *fd_array[NR_OPEN_DEFAULT]; /* small inline table */
};

struct fdtable {
    unsigned int max_fds;
    struct file __rcu **fd;      /* fd number -> struct file */
    unsigned long *close_on_exec;/* bitmap: per descriptor */
    unsigned long *open_fds;     /* bitmap: slot in use */
};

struct file {                    /* the open file description */
    fmode_t f_mode;              /* readable, writable, ... */
    const struct file_operations *f_op;
    void *private_data;          /* per-open state of a driver */
    struct inode *f_inode;
    unsigned int f_flags;        /* O_NONBLOCK, O_APPEND, ... */
    loff_t f_pos;                /* current offset */
    struct path f_path;          /* mount + dentry */
    const struct cred *f_cred;   /* credentials captured at open */
    /* plus a reference count */
};
```

Related objects:

- **inode**: the file itself (type, permissions, size, block mapping). It has no name.
- **dentry**: a cached name-to-inode link. Directory trees are dentries.
- **page cache**: file contents cached in memory, indexed per inode.
- **VFS**: the layer that gives every filesystem and object the same interface.

### 2.2 Polymorphism through `file_operations`

"Everything is a file" really means "everything can provide a table of function pointers".

```c
struct file_operations {
    ssize_t  (*read_iter)(struct kiocb *, struct iov_iter *);
    ssize_t  (*write_iter)(struct kiocb *, struct iov_iter *);
    __poll_t (*poll)(struct file *, struct poll_table_struct *);
    long     (*unlocked_ioctl)(struct file *, unsigned int, unsigned long);
    int      (*mmap)(struct file *, struct vm_area_struct *);
    int      (*flush)(struct file *, fl_owner_t);    /* every close() */
    int      (*release)(struct inode *, struct file *); /* last reference */
    /* ... many more ... */
};
```

ext4 files, sockets, pipes and drivers each supply their own. `read(fd)` does not care which.

### 2.3 What happens on `open`

```
openat() -> do_sys_openat2()
  1. copy the path from user space
  2. get_unused_fd_flags()   reserve lowest free slot (may grow the table)
  3. do_filp_open()          walk the path component by component (dentry
                             cache), check permissions and security modules,
                             allocate struct file, call ->open
  4. fd_install()            publish the pointer in the slot
  5. return the number
```

If step 3 fails, the reserved number is released and you get `-errno`.

### 2.4 What happens on `read`

```
read(fd, buf, n)
  -> fdget_pos(fd)      look up table[fd]; EBADF if empty.
                        Takes a reference only if the table is shared.
  -> vfs_read()         check FMODE_READ, the range, LSM hooks
  -> f_op->read_iter    e.g. copy from page cache; on a miss, start disk I/O
                        and sleep. A socket sleeps on its receive queue.
  -> advance f_pos, drop the reference
```

The lookup uses RCU, so it needs no lock. This is why fd-heavy servers scale, and also why **single-threaded processes are slightly faster per call**: with a shared table the kernel must do atomic reference counting.

### 2.5 What happens on `close`

```
close(fd)
  1. clear the slot; the number is free immediately
  2. ->flush()  (errors, e.g. from NFS, are returned here)
  3. fput()     drop one reference
  4. if it was the last: __fput() runs ->release, removes epoll
     registrations and locks, drops the dentry and inode
```

Consequences:

- On Linux the fd is gone even if `close` returns `EINTR` or `EIO`. **Never retry `close`**: another thread may already own that number.
- `close` does not mean "data is on disk".
- If another thread is blocked in `read` on that fd, `close` does not reliably wake it: that call holds its own reference. To wake a socket reader use `shutdown(fd, SHUT_RDWR)`, or wake your loop through an `eventfd`.

---

## 3. Standard streams and redirection

By convention, not kernel magic: `0` is stdin, `1` is stdout, `2` is stderr. They are ordinary slots that the parent filled before `exec`.

| Shell | Effect in syscalls |
|---|---|
| `cmd > f` | `open(f, O_WRONLY\|O_CREAT\|O_TRUNC)`, `dup2` onto 1 |
| `cmd >> f` | same with `O_APPEND` |
| `cmd < f` | open read-only, `dup2` onto 0 |
| `cmd 2>&1` | `dup2(1, 2)` |
| `cmd > f 2>&1` | both go to `f` |
| `cmd 2>&1 > f` | stderr goes to the **old** stdout, only stdout to `f` |
| `a \| b` | `pipe`, then `dup2` onto a's 1 and b's 0 |
| `exec 3<>/dev/tcp/host/80` | bash-only: opens a socket as fd 3 |
| `diff <(a) <(b)` | pipes exposed as `/dev/fd/N` paths |

Redirections are applied left to right, which explains the order trap.

**Daemons and closed standard fds:** if fd 2 is closed and you then `open` a database, it receives number 2, and the next library warning is written into your database. Always point unused standard fds at `/dev/null`.

---

## 4. The core system calls

### 4.1 open, openat, openat2

```c
int open(const char *path, int flags, mode_t mode);
int openat(int dirfd, const char *path, int flags, mode_t mode);
long openat2(int dirfd, const char *path, struct open_how *how, size_t size);
```

- `openat` resolves relative paths against a directory fd instead of the process-wide current directory. It is thread-safe and resists directory renames mid-operation. `AT_FDCWD` means the current directory.
- `openat2` (Linux 5.6) adds resolution rules such as `RESOLVE_BENEATH`.
- `mode` applies only when a file is created, and is filtered by `umask`.

### 4.2 read and write

```c
ssize_t read(int fd, void *buf, size_t count);
ssize_t write(int fd, const void *buf, size_t count);
```

| Return | Meaning |
|---|---|
| `n == count` | full transfer |
| `0 < n < count` | **short transfer**, normal for pipes, sockets, terminals, signals, full disks. Loop. |
| `0` from `read` | end of file, or the peer closed its write side |
| `-1`, `EINTR` | a signal arrived before any data moved. Retry. |
| `-1`, `EAGAIN` | non-blocking and not ready. Wait for readiness. |
| `-1`, `EPIPE` | writing with no reader. Also raises `SIGPIPE`, which kills by default. |
| `-1`, `EBADF` | not open, or wrong access mode |

One call transfers at most 0x7ffff000 bytes (just under 2 GiB).

**Streams have no message boundaries.** Two `write`s of 100 bytes on TCP may arrive as one `read` of 200, or as 1 and 199. Frame your protocol with delimiters or length prefixes. Datagram sockets and `SOCK_SEQPACKET` do keep boundaries.

### 4.3 Offsets: lseek, pread, pwrite

```c
off_t lseek(int fd, off_t off, int whence); /* SEEK_SET, CUR, END, DATA, HOLE */
ssize_t pread(int fd, void *buf, size_t n, off_t off);
ssize_t pwrite(int fd, const void *buf, size_t n, off_t off);
```

- Pipes and sockets are not seekable (`ESPIPE`).
- Seeking past the end then writing creates a **sparse file**; the hole reads as zeros and uses no blocks.
- `lseek` then `read` is two steps, so threads can interleave. `pread` takes the offset as an argument and ignores the shared one. Prefer it in concurrent code, such as database page reads.
- `O_APPEND` makes "seek to end and write" one atomic step on local filesystems (not NFS). On Linux, `pwrite` on an `O_APPEND` fd appends and ignores the offset.

### 4.4 Vectored I/O

`readv` and `writev` move several buffers in one call, for example a header and a body without copying them together. `preadv2` and `pwritev2` add per-call flags such as `RWF_NOWAIT` and `RWF_APPEND`.

### 4.5 Sizes, types and other operations

`fstat` (type, size, inode), `ftruncate`, `fallocate` (preallocate or punch holes), `posix_fadvise` (access pattern hints), `ioctl` (device-specific commands), `isatty`, `getdents64` (read a directory fd).

Prefer `f*` calls (`fstat`, `fchmod`, `fchown`) over path versions: they act on the object you already hold.

---

## 5. Flags

The most confused topic, because there are three kinds.

| Kind | Examples | Stored in | Change later with |
|---|---|---|---|
| Creation flags | `O_CREAT`, `O_EXCL`, `O_TRUNC`, `O_DIRECTORY`, `O_NOFOLLOW` | used once | not possible |
| File status flags | `O_APPEND`, `O_NONBLOCK`, `O_DIRECT`, `O_ASYNC`, `O_NOATIME` | **description** | `fcntl(F_SETFL)` |
| Descriptor flags | `FD_CLOEXEC` (set at open via `O_CLOEXEC`) | **descriptor** | `fcntl(F_SETFD)` |

The access mode (`O_RDONLY`, `O_WRONLY`, `O_RDWR`) is fixed at open. Extract it with `flags & O_ACCMODE`; `O_RDONLY` is 0, so it cannot be tested as a bit.

```c
/* Correct: read, modify, write. */
int fl = fcntl(fd, F_GETFL);
if (fl < 0 || fcntl(fd, F_SETFL, fl | O_NONBLOCK) < 0)
    perror("fcntl");
```

Because `O_NONBLOCK` lives in the description, setting it on an inherited stdin also changes it for your parent shell.

Other important flags:

| Flag | Meaning |
|---|---|
| `O_EXCL` with `O_CREAT` | fail if it exists: an atomic "create new" |
| `O_PATH` | a handle to a location; no read or write. Good as a `dirfd`. |
| `O_TMPFILE` | unnamed file; publish later with `linkat` |
| `O_SYNC` / `O_DSYNC` | each write waits for stable storage (with / without all metadata) |
| `O_DIRECT` | bypass the page cache; needs aligned buffer, offset and length |
| `O_NOFOLLOW` | fail if the **last** component is a symlink |
| `O_NOCTTY` | opening a terminal does not make it the controlling one |

`fcntl` also does `F_DUPFD_CLOEXEC`, `F_SETPIPE_SZ`, `F_ADD_SEALS`, `F_SETOWN` and locking.

---

## 6. Duplication, fork, exec and threads

### 6.1 dup family

```c
int dup(int old);                        /* lowest free number */
int dup2(int old, int new);              /* atomically replace new */
int dup3(int old, int new, int flags);   /* allows O_CLOEXEC */
int n = fcntl(old, F_DUPFD_CLOEXEC, 10); /* lowest free >= 10 */
```

- The copy shares offset and status flags, but has its own `FD_CLOEXEC`, which starts **clear** except with `dup3`/`F_DUPFD_CLOEXEC`.
- `dup2(x, x)` does nothing and keeps the flags.
- `dup2` silently closes `new`, discarding any close error.

### 6.2 fork

The child gets a **copy of the table** whose entries point to the **same descriptions**. Parent and child writing to an inherited log share the offset, so they append after each other instead of overwriting.

### 6.3 exec and close-on-exec

`execve` keeps descriptors open unless `FD_CLOEXEC` is set. A leaked fd can:

- give an untrusted program a database or a privileged socket;
- keep a pipe's write end open, so the reader never sees EOF;
- keep a port bound after the server exits.

**Set `O_CLOEXEC` atomically at creation.** Doing `open` then `fcntl` leaves a window where another thread can `fork` and `exec`.

| Call | Atomic flag |
|---|---|
| `open` | `O_CLOEXEC` |
| `socket`, `accept4` | `SOCK_CLOEXEC` |
| `pipe2`, `dup3` | `O_CLOEXEC` |
| `epoll_create1` | `EPOLL_CLOEXEC` |
| `eventfd`, `timerfd_create`, `signalfd` | `EFD_`, `TFD_`, `SFD_CLOEXEC` |
| `recvmsg` with passed fds | `MSG_CMSG_CLOEXEC` |

`close_range(3, ~0U, 0)` (Linux 5.9) closes everything from 3 up before an exec.

### 6.4 Threads and clone

Threads share one table (`CLONE_FILES`). One thread's `close` affects all. The classic race:

```
Thread 1: close(5)
Thread 2: fd = accept()      -> gets 5
Thread 1: write(5, secret)   -> sent to a stranger
```

The cure is **single ownership**: one component closes each fd, after all users are done.

---

## 7. Everything that can be a file descriptor

| Object | Created by | `read` gives | Pollable |
|---|---|---|---|
| Regular file | `open` | bytes | no (always "ready") |
| Directory | `open(O_DIRECTORY)` | use `getdents64` | no |
| Character device, TTY | `open` | driver defined | if driver implements it |
| Block device | `open` | blocks | no |
| Pipe / FIFO | `pipe2`, `mkfifo` | byte stream | yes |
| Socket | `socket`, `accept4`, `socketpair` | stream or datagrams | yes |
| eventfd | `eventfd` | 8-byte counter | yes |
| timerfd | `timerfd_create` | number of expirations | yes |
| signalfd | `signalfd` | signal records | yes |
| pidfd | `pidfd_open`, `clone3` | (none; readable on exit) | yes |
| epoll | `epoll_create1` | (use `epoll_wait`) | yes, can nest |
| inotify / fanotify | `inotify_init1`, `fanotify_init` | filesystem events | yes |
| memfd | `memfd_create` | anonymous memory file | no |
| io_uring | `io_uring_setup` | (shared rings) | yes |
| userfaultfd | `userfaultfd` | page fault events | yes |
| perf event | `perf_event_open` | counters | yes |
| BPF map, program, link | `bpf` | (via `bpf` calls) | some |
| Namespace | `open(/proc/PID/ns/*)` | (use `setns`) | no |
| Seccomp listener, Landlock ruleset, mount context | `seccomp`, `landlock_create_ruleset`, `fsopen` | specialised | varies |

Many of these are **anonymous inodes**: they have no path, and `/proc/PID/fd` shows `anon_inode:[eventfd]`. The point of turning a thing into an fd is uniformity: one event loop can wait for sockets, timers, signals, child exits and thread wakeups, and lifetime and permissions come for free.

### 7.1 Pipes

- A kernel ring buffer, by default 64 KiB with 4 KiB pages (`F_SETPIPE_SZ` to change).
- Writes of at most `PIPE_BUF` (4096) bytes are atomic among multiple writers.
- Full pipe: the writer blocks. This is natural backpressure.
- Empty pipe: the reader blocks; it gets EOF only when **every** write end is closed.
- **Deadlock:** a parent writes all input to a child before reading its output; both pipes fill. Use `poll` or threads.

### 7.2 Sockets

`socket -> bind -> listen -> accept4` for servers, `socket -> connect` for clients. The listening fd and each accepted fd are separate objects. `shutdown` acts on the connection for every holder; `close` only drops your reference. `send`/`recv` add flags such as `MSG_NOSIGNAL` and `MSG_DONTWAIT`.

### 7.3 pidfd

A PID can be reused; a pidfd refers to one specific process. Use `pidfd_send_signal` to signal it, `poll` to learn it exited, and `waitid(P_PIDFD, ...)` to reap it.

### 7.4 memfd

A file that exists only in memory, ideal for sharing with `mmap`. With **seals** (`F_SEAL_SHRINK`, `F_SEAL_WRITE`) the receiver knows the sender cannot change or truncate it afterwards.

---

## 8. Passing descriptors between processes

An integer sent as bytes is meaningless elsewhere. The kernel must install a reference in the receiver's table.

| Method | How |
|---|---|
| Inheritance | `fork` / `exec` |
| `SCM_RIGHTS` | ancillary data on a UNIX socket |
| `pidfd_getfd` | pull an fd from a process you are allowed to ptrace |
| Socket activation | systemd passes listeners starting at fd 3 (`LISTEN_FDS`) |

The receiver gets a new number referring to the **same description**. Uses: privilege separation, zero-downtime restarts, container runtimes handing over consoles, Wayland sharing buffers. The program is in section 16.4.

`/proc/PID/fd/N` is different: opening it usually creates a **new** description of the same file (new offset), and it does not work for sockets.

---

## 9. Buffering and durability

```
your buffer -> library buffer -> kernel page cache -> device cache -> media
            fflush()          write() ends here     fsync() pushes to the end
```

- `FILE*`, `bufio.Writer` and `BufWriter` are **user-space** buffers on top of an fd.
- C stdio is line-buffered on a terminal and fully buffered otherwise, so output can "vanish" when piped and the program crashes.
- Do not mix `read(fd)` with `fread(fp)` on one stream: data may already sit in the library buffer. Likewise, `epoll` cannot see it.
- After `fork`, unflushed buffers exist twice. Use `_exit` in the child.

| Call | Guarantees |
|---|---|
| `write` | visible to other processes; lost on power failure |
| `fdatasync` | data and the metadata needed to read it |
| `fsync` | data and all metadata |
| `fsync(dirfd)` | the name (create, rename, unlink) is durable |
| `sync_file_range` | starts writeback; **not** a durability guarantee |

**If `fsync` fails, do not simply retry.** The kernel may have marked the dirty pages clean, so a second `fsync` can succeed with data lost. Treat it as fatal and recover from a log or source.

The safe replacement recipe: write a temp file in the same directory, `fsync` it, `rename` over the target, `fsync` the directory.

---

## 10. Blocking, non-blocking and readiness

- **Blocking** (default): the thread sleeps until progress is possible.
- **Non-blocking** (`O_NONBLOCK`): the call returns `EAGAIN` instead.
- **Readiness** (`epoll`): "you may now try without blocking". You still do the I/O.
- **Completion** (`io_uring`): "the I/O you asked for has finished".

Regular files are always reported ready, and `O_NONBLOCK` does not stop disk reads from blocking. That is why event loops use thread pools or `io_uring` for files. `epoll_ctl` on a regular file fails with `EPERM`.

Readiness is a hint: another thread may take the data first. Always use non-blocking fds with `epoll` and handle `EAGAIN`.

---

## 11. select, poll, epoll and io_uring

| | select | poll | epoll | io_uring |
|---|---|---|---|---|
| Model | readiness | readiness | readiness | completion |
| Interest set | passed every call | passed every call | kept in kernel | per request |
| Cost per wait | O(highest fd) | O(n fds) | O(ready events) | O(completions) |
| Limit | fd < 1024 (`FD_SETSIZE`) | none | none | ring size |
| Disk files | useless | useless | rejected | real async |

`select` with an fd of 1024 or more corrupts memory. Do not use it in new code.

### 11.1 How epoll works

The epoll object holds an **interest list** (a red-black tree) and a **ready list**. `epoll_ctl(ADD)` hooks a callback into the target's wait queue. When data arrives, the callback puts the entry on the ready list, and `epoll_wait` only walks that list.

### 11.2 Level versus edge triggering

| | Level (default) | Edge (`EPOLLET`) |
|---|---|---|
| Reports | while the condition holds | when new activity arrives |
| If you read only part | told again | may never be told again |
| Required pattern | any | non-blocking, loop until `EAGAIN` |

- `EPOLLOUT`: under level triggering a socket is almost always writable. **Enable it only while you have queued output**, or you spin at 100% CPU.
- `EPOLLONESHOT`: disarm after one event; re-arm with `MOD`. Lets worker threads share one epoll safely.
- `EPOLLEXCLUSIVE`: avoid waking every waiter for one connection. `SO_REUSEPORT` (one listener per thread) is the other answer.
- `EPOLLRDHUP`: peer closed its write side. `EPOLLHUP` and `EPOLLERR` are always reported.

### 11.3 The epoll identity trap

epoll registers the **(fd number, description)** pair, and removes it only when the last reference to the description closes. If you `dup` or `fork`, then `close` your fd, events **keep arriving**, and you can no longer delete the entry. Use `EPOLL_CTL_DEL` before closing when duplicates may exist.

A second trap: within one batch from `epoll_wait`, closing a connection and reusing its slot lets a later stale event hit the new one. The servers below defer accepts to the end of the batch.

### 11.4 io_uring

Two ring buffers shared with the kernel: you push **submission entries** (SQE), it pushes **completion entries** (CQE).

- Many operations per system call; with `SQPOLL`, sometimes none.
- Works for files, sockets, `accept`, `openat`, timeouts, linked chains.
- Buffers must stay valid until completion. This is the main source of bugs, especially in Rust.
- Completions can arrive out of order; tag each with `user_data`.
- Registered files and buffers avoid per-operation lookup costs.
- It has a history of kernel vulnerabilities, so some sandboxes disable it. Keep a fallback.

The older `linux aio` interface is only reliably asynchronous with `O_DIRECT`.

---

## 12. Zero-copy and memory mapping

Ordinary copying crosses user space twice. These stay in the kernel:

| Call | Moves |
|---|---|
| `sendfile` | file to socket or file |
| `splice` | to or from a pipe |
| `tee` | duplicates pipe data without consuming |
| `vmsplice` | user pages into a pipe |
| `copy_file_range` | file to file; may reflink or copy server-side |
| `MSG_ZEROCOPY` | socket send with completion notices; pays off for large sends |

All can transfer less than requested.

**mmap** maps a file into memory. The mapping holds its own reference, so you may `close` the fd right after. `MAP_SHARED` writes reach the file (`msync` then forces them out); `MAP_PRIVATE` is copy-on-write. Touching a page beyond the end of a truncated file raises `SIGBUS`. I/O errors also arrive as signals instead of return values.

---

## 13. File locking

| | `flock` | POSIX `fcntl(F_SETLK)` | OFD `fcntl(F_OFD_SETLK)` |
|---|---|---|---|
| Owner | description | **process** | description |
| Byte ranges | no | yes | yes |
| Between threads | only with separate `open`s | no | only with separate `open`s |
| Released | last close of the description | **any** close of that file by the process | last close of the description |

The POSIX rule is notorious: a library that opens and closes your database file silently drops your lock. Prefer OFD locks. All of these are **advisory**: they stop only programs that also lock.

```c
int fd = open("/run/myapp.lock", O_RDWR | O_CREAT | O_CLOEXEC, 0600);
if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB) < 0)
    exit(1);   /* another instance is running; keep fd open for life */
```

---

## 14. Limits and exhaustion

| Limit | Scope | Error | Inspect |
|---|---|---|---|
| `RLIMIT_NOFILE` soft / hard | per process | `EMFILE` | `ulimit -Sn`, `ulimit -Hn` |
| `fs.nr_open` | ceiling for the hard limit | `EPERM` when raising | `sysctl fs.nr_open` |
| `fs.file-max` | whole system | `ENFILE` | `cat /proc/sys/fs/file-nr` |

The soft limit is often 1024. Raise it in the service manager (`LimitNOFILE=`) or with `setrlimit`.

Handling exhaustion:

- With level-triggered epoll, a failing `accept` leaves the listener readable, so the loop spins. Keep a **spare fd** to accept and drop (16.2), or pause accepting.
- Cap concurrency yourself, below the limit, leaving room for logs, DNS and files.
- A steadily rising count in `ls /proc/PID/fd | wc -l` is a leak.

---

## 15. Security

- **TOCTOU** (time of check to time of use): `access(path)` then `open(path)` lets an attacker swap the path in between. Open first, then `fstat` the fd.
- **Path traversal:** string-checking for `..` misses symlinks. Use `openat2` with `RESOLVE_BENEATH` (or Go's `os.Root`).
- **Temp files:** `O_CREAT|O_EXCL`, `mkstemp` or `O_TMPFILE`. Never a predictable name without `O_EXCL`.
- **Permissions are checked at open.** Dropping privileges or `chmod` afterwards does not revoke an existing fd. This is useful (fd passing) and dangerous (leaks).
- **Capability style:** an fd is an unforgeable right. Open what you need, then sandbox with seccomp or Landlock.
- **Untrusted paths** may be FIFOs or devices that hang `open`. Use `O_NONBLOCK`, then verify `S_ISREG`.
- **Resource attacks:** idle clients pin fds. Enforce timeouts and caps.
- **Received fds:** validate type with `fstat`, check `MSG_CTRUNC`, and close any extras.

---

## 16. C implementations

Built with `gcc -O2 -Wall -Wextra` and run on Linux.

### 16.1 Durable atomic config writer

**Problem:** a crash while rewriting a config must not leave a half file.

```c
/* atomic_write.c: replace a config file so readers see old or new, never half.
 * build: gcc -O2 -Wall -Wextra atomic_write.c -o atomic_write
 * use:   ./atomic_write /etc/myapp app.conf < new.conf
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

/* write() may transfer fewer bytes than asked. Loop until done. */
static int write_all(int fd, const void *buf, size_t len)
{
    const char *p = buf;
    while (len > 0) {
        ssize_t n = write(fd, p, len);
        if (n < 0) {
            if (errno == EINTR)
                continue;
            return -1;
        }
        p += n;
        len -= (size_t)n;
    }
    return 0;
}

static int replace_file(const char *dir, const char *name)
{
    char tmp[256], buf[65536];
    int dfd = -1, fd = -1, rc = -1, created = 0;

    /* Pin the directory: every later step is relative to this object. */
    dfd = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (dfd < 0)
        goto out;

    snprintf(tmp, sizeof tmp, ".%s.%ld.tmp", name, (long)getpid());
    fd = openat(dfd, tmp, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0)
        goto out;
    created = 1;

    for (;;) {
        ssize_t n = read(STDIN_FILENO, buf, sizeof buf);
        if (n == 0)
            break;                      /* EOF */
        if (n < 0) {
            if (errno == EINTR)
                continue;
            goto out;
        }
        if (write_all(fd, buf, (size_t)n) < 0)
            goto out;
    }

    if (fchmod(fd, 0644) < 0 || fsync(fd) < 0)  /* data and inode durable */
        goto out;
    if (renameat(dfd, tmp, dfd, name) < 0)      /* atomic switch */
        goto out;
    created = 0;
    if (fsync(dfd) < 0)                         /* make the rename durable */
        goto out;
    rc = 0;
out:
    if (rc < 0)
        perror("replace_file");
    if (fd >= 0)
        close(fd);
    if (created)
        unlinkat(dfd, tmp, 0);
    if (dfd >= 0)
        close(dfd);
    return rc;
}

int main(int argc, char **argv)
{
    if (argc != 3) {
        fprintf(stderr, "usage: %s DIR NAME\n", argv[0]);
        return 2;
    }
    return replace_file(argv[1], argv[2]) ? 1 : 0;
}
```

**Read it for:** directory fd plus `openat`/`renameat`, `O_EXCL`, the short-write loop, `fsync` on both file and directory, and one cleanup path. The result has mode 0644 and is owned by the writer; copy ownership from the old file if that matters.

### 16.2 Event-driven static file server

**Problem:** serve many slow clients with one thread.

```c
/* fileserver.c: single-threaded, epoll-driven static file server.
 * Protocol: client sends "GET <path>\n"; server replies "OK <size>\n<bytes>"
 * or "ERR\n" and closes.
 * Uses: accept4, epoll, signalfd, timerfd, openat2, sendfile.
 * build: gcc -O2 -Wall -Wextra fileserver.c -o fileserver
 * run:   ./fileserver ./public 9000
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/openat2.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/sendfile.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

#define MAX_CONNS 1024
#define IDLE_SECS 10

struct conn {
    int sock;                   /* -1 when the slot is free */
    int file;                   /* -1 until a request is accepted */
    char in[512];
    size_t in_len;
    char hdr[64];
    size_t hdr_len, hdr_off;
    off_t off, size;
    time_t last;
};

static struct conn conns[MAX_CONNS];
static int epfd, rootfd, spare_fd;
/* Unique tags so epoll events can be told apart from connections. */
static char tag_listen, tag_signal, tag_timer;

static time_t now_s(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec;
}

static void die(const char *what) { perror(what); exit(1); }

static void watch(int fd, uint32_t events, void *ptr, int op)
{
    struct epoll_event ev = { .events = events, .data.ptr = ptr };
    if (epoll_ctl(epfd, op, fd, &ev) < 0)
        die("epoll_ctl");
}

static void conn_close(struct conn *c)
{
    if (c->sock < 0)
        return;
    close(c->sock);             /* last reference, so epoll forgets it too */
    if (c->file >= 0)
        close(c->file);
    c->sock = c->file = -1;
}

/* Open a client-supplied path without letting it escape the root. */
static int open_beneath(const char *path)
{
    struct open_how how = {
        .flags = O_RDONLY | O_CLOEXEC | O_NONBLOCK,
        .resolve = RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS,
    };
    return (int)syscall(SYS_openat2, rootfd, path, &how, sizeof how);
}

static void start_reply(struct conn *c)
{
    struct stat st;
    char *path = c->in + 4;

    if (strncmp(c->in, "GET ", 4) == 0) {
        c->file = open_beneath(path);
        if (c->file >= 0 &&
            (fstat(c->file, &st) < 0 || !S_ISREG(st.st_mode))) {
            close(c->file);
            c->file = -1;
        }
    }
    if (c->file >= 0) {
        c->size = st.st_size;
        c->hdr_len = (size_t)snprintf(c->hdr, sizeof c->hdr, "OK %lld\n",
                                      (long long)st.st_size);
    } else {
        c->size = 0;
        c->hdr_len = (size_t)snprintf(c->hdr, sizeof c->hdr, "ERR\n");
    }
    watch(c->sock, EPOLLOUT, c, EPOLL_CTL_MOD);
}

static void on_readable(struct conn *c)
{
    ssize_t n = read(c->sock, c->in + c->in_len, sizeof c->in - 1 - c->in_len);
    if (n < 0 && (errno == EAGAIN || errno == EINTR))
        return;
    if (n <= 0) {               /* EOF or hard error */
        conn_close(c);
        return;
    }
    c->in_len += (size_t)n;
    c->in[c->in_len] = '\0';
    c->last = now_s();

    char *nl = strchr(c->in, '\n');
    if (nl) {
        *nl = '\0';
        start_reply(c);
    } else if (c->in_len == sizeof c->in - 1) {
        conn_close(c);          /* request line too long */
    }
}

/* Resume wherever the last partial write stopped. */
static void on_writable(struct conn *c)
{
    while (c->hdr_off < c->hdr_len) {
        ssize_t n = send(c->sock, c->hdr + c->hdr_off,
                         c->hdr_len - c->hdr_off, MSG_NOSIGNAL);
        if (n < 0) {
            if (errno != EAGAIN && errno != EINTR)
                conn_close(c);
            return;
        }
        c->hdr_off += (size_t)n;
    }
    if (c->off < c->size) {
        /* One bounded chunk per event keeps one client from hogging. */
        size_t left = (size_t)(c->size - c->off);
        ssize_t n = sendfile(c->sock, c->file, &c->off,
                             left < 1 << 20 ? left : 1 << 20);
        if (n < 0 && (errno == EAGAIN || errno == EINTR))
            return;
        if (n <= 0) {           /* error, or file was truncated */
            conn_close(c);
            return;
        }
        c->last = now_s();
    }
    if (c->off >= c->size)
        conn_close(c);
}

static void on_accept(int lfd)
{
    for (;;) {
        int s = accept4(lfd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
        if (s < 0) {
            if ((errno == EMFILE || errno == ENFILE) && spare_fd >= 0) {
                /* Out of fds: free the spare, accept, drop, re-arm.
                 * Otherwise the listener stays readable and we spin. */
                close(spare_fd);
                s = accept(lfd, NULL, NULL);
                if (s >= 0)
                    close(s);
                spare_fd = open("/dev/null", O_RDONLY | O_CLOEXEC);
                continue;
            }
            return;             /* EAGAIN: queue drained */
        }
        struct conn *c = NULL;
        for (int i = 0; i < MAX_CONNS && !c; i++)
            if (conns[i].sock < 0)
                c = &conns[i];
        if (!c) {
            close(s);
            continue;
        }
        *c = (struct conn){ .sock = s, .file = -1, .last = now_s() };
        watch(s, EPOLLIN, c, EPOLL_CTL_ADD);
    }
}

int main(int argc, char **argv)
{
    if (argc != 3) {
        fprintf(stderr, "usage: %s ROOT PORT\n", argv[0]);
        return 2;
    }
    signal(SIGPIPE, SIG_IGN);   /* get EPIPE instead of dying */

    for (int i = 0; i < MAX_CONNS; i++)
        conns[i].sock = conns[i].file = -1;

    rootfd = open(argv[1], O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (rootfd < 0) die("open root");
    spare_fd = open("/dev/null", O_RDONLY | O_CLOEXEC);

    int lfd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (lfd < 0) die("socket");
    int one = 1;
    setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    struct sockaddr_in addr = {
        .sin_family = AF_INET,
        .sin_port = htons((uint16_t)atoi(argv[2])),
        .sin_addr.s_addr = htonl(INADDR_LOOPBACK),
    };
    if (bind(lfd, (struct sockaddr *)&addr, sizeof addr) < 0) die("bind");
    if (listen(lfd, SOMAXCONN) < 0) die("listen");

    /* Signals become readable data on an fd: no async handlers. */
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGINT);
    sigaddset(&mask, SIGTERM);
    sigprocmask(SIG_BLOCK, &mask, NULL);
    int sfd = signalfd(-1, &mask, SFD_NONBLOCK | SFD_CLOEXEC);
    if (sfd < 0) die("signalfd");

    int tfd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
    if (tfd < 0) die("timerfd_create");
    struct itimerspec tick = { .it_interval = {1, 0}, .it_value = {1, 0} };
    timerfd_settime(tfd, 0, &tick, NULL);

    epfd = epoll_create1(EPOLL_CLOEXEC);
    if (epfd < 0) die("epoll_create1");
    watch(lfd, EPOLLIN, &tag_listen, EPOLL_CTL_ADD);
    watch(sfd, EPOLLIN, &tag_signal, EPOLL_CTL_ADD);
    watch(tfd, EPOLLIN, &tag_timer, EPOLL_CTL_ADD);

    for (int running = 1; running;) {
        struct epoll_event ev[64];
        int sweep = 0, accept_ready = 0;
        int n = epoll_wait(epfd, ev, 64, -1);
        if (n < 0) {
            if (errno == EINTR) continue;
            die("epoll_wait");
        }
        for (int i = 0; i < n; i++) {
            void *p = ev[i].data.ptr;
            if (p == &tag_listen) {
                accept_ready = 1;
            } else if (p == &tag_signal) {
                running = 0;
            } else if (p == &tag_timer) {
                uint64_t ticks;
                if (read(tfd, &ticks, sizeof ticks) == sizeof ticks)
                    sweep = 1;
            } else {
                struct conn *c = p;
                if (c->sock < 0) continue;
                if (ev[i].events & (EPOLLERR | EPOLLHUP)) conn_close(c);
                else if (ev[i].events & EPOLLIN) on_readable(c);
                else if (ev[i].events & EPOLLOUT) on_writable(c);
            }
        }
        /* Close and reuse of slots happens only after the whole batch,
         * so a stale event can never hit a newly accepted connection. */
        if (sweep)
            for (int i = 0; i < MAX_CONNS; i++)
                if (conns[i].sock >= 0 && now_s() - conns[i].last > IDLE_SECS)
                    conn_close(&conns[i]);
        if (accept_ready)
            on_accept(lfd);
    }

    for (int i = 0; i < MAX_CONNS; i++)
        conn_close(&conns[i]);
    close(tfd); close(sfd); close(lfd); close(epfd);
    close(rootfd); close(spare_fd);
    return 0;
}
```

Try it: `printf 'GET a.txt\n' | nc 127.0.0.1 9000`

The life of one connection:

```
accept4 -> EPOLLIN -> accumulate until '\n' -> openat2 + fstat
        -> EPOLLOUT -> header -> sendfile chunks -> close both fds
```

**Design points:**

- Each connection is a state machine, because any step can be partial.
- Every event source is an fd: network, signals, timer.
- `EPOLLOUT` is requested only once there is something to send.
- The timer also reclaims idle or stalled clients.
- Disk reads inside `sendfile` can still block the loop on a cold cache. That is the limit of readiness I/O.

### 16.3 Shell-style pipeline

```c
/* pipeline.c: what a shell does for:  cmd1 | cmd2 | ... > outfile
 * build: gcc -O2 -Wall -Wextra pipeline.c -o pipeline
 * use:   ./pipeline out.txt "cat /etc/passwd" "cut -d: -f7" "sort" "uniq -c"
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static void die(const char *what) { perror(what); exit(1); }

/* Make `from` appear as descriptor number `to` in the child. */
static void move_fd(int from, int to)
{
    if (from == to) {
        /* dup2 would do nothing and leave O_CLOEXEC set. */
        if (fcntl(to, F_SETFD, 0) < 0) die("fcntl");
    } else if (dup2(from, to) < 0) {    /* the copy has CLOEXEC clear */
        die("dup2");
    }
}

static void run(char *cmd, int in, int out)
{
    char *argv[32];
    int n = 0;
    for (char *t = strtok(cmd, " "); t && n < 31; t = strtok(NULL, " "))
        argv[n++] = t;
    argv[n] = NULL;
    if (!n) _exit(2);

    move_fd(in, STDIN_FILENO);
    move_fd(out, STDOUT_FILENO);
    execvp(argv[0], argv);              /* CLOEXEC fds close here */
    perror(argv[0]);
    _exit(127);
}

int main(int argc, char **argv)
{
    if (argc < 3) {
        fprintf(stderr, "usage: %s OUT CMD...\n", argv[0]);
        return 2;
    }
    int out = open(argv[1], O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (out < 0) die(argv[1]);

    int in = STDIN_FILENO, stages = argc - 2;
    pid_t last = -1;
    for (int i = 0; i < stages; i++) {
        int p[2] = { -1, -1 };
        int is_last = i == stages - 1;
        if (!is_last && pipe2(p, O_CLOEXEC) < 0) die("pipe2");

        pid_t pid = fork();
        if (pid < 0) die("fork");
        if (pid == 0)
            run(argv[2 + i], in, is_last ? out : p[1]);
        if (is_last) last = pid;

        /* Parent must drop its copies, or readers never see EOF. */
        if (in != STDIN_FILENO) close(in);
        if (!is_last) {
            close(p[1]);
            in = p[0];
        }
    }
    close(out);

    int status, rc = 1;
    pid_t pid;
    while ((pid = wait(&status)) > 0)
        if (pid == last && WIFEXITED(status))
            rc = WEXITSTATUS(status);
    return rc;
}
```

For three commands the parent does: create pipe, fork, close the write end, keep the read end for the next child. If any process keeps a stray write end, the downstream command waits forever. Note the `dup2(x, x)` edge case in `move_fd`.

### 16.4 Privilege separation with SCM_RIGHTS

```c
/* fdpass.c: privilege separation. A broker opens a protected file and hands
 * the worker only the open descriptor, over a UNIX socket (SCM_RIGHTS).
 * build: gcc -O2 -Wall -Wextra fdpass.c -o fdpass
 * use:   sudo ./fdpass /etc/shadow
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

static void die(const char *what) { perror(what); exit(1); }

static int send_fd(int sock, int fd)
{
    char byte = 'F';                    /* at least one data byte */
    struct iovec io = { .iov_base = &byte, .iov_len = 1 };
    union { char buf[CMSG_SPACE(sizeof(int))]; struct cmsghdr align; } u;
    memset(&u, 0, sizeof u);
    struct msghdr msg = {
        .msg_iov = &io, .msg_iovlen = 1,
        .msg_control = u.buf, .msg_controllen = sizeof u.buf,
    };
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    c->cmsg_len = CMSG_LEN(sizeof fd);
    memcpy(CMSG_DATA(c), &fd, sizeof fd);
    return sendmsg(sock, &msg, 0) == 1 ? 0 : -1;
}

static int recv_fd(int sock)
{
    char byte;
    struct iovec io = { .iov_base = &byte, .iov_len = 1 };
    union { char buf[CMSG_SPACE(sizeof(int))]; struct cmsghdr align; } u;
    struct msghdr msg = {
        .msg_iov = &io, .msg_iovlen = 1,
        .msg_control = u.buf, .msg_controllen = sizeof u.buf,
    };
    if (recvmsg(sock, &msg, MSG_CMSG_CLOEXEC) != 1)
        return -1;
    if (msg.msg_flags & MSG_CTRUNC)
        return -1;
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    if (!c || c->cmsg_level != SOL_SOCKET || c->cmsg_type != SCM_RIGHTS ||
        c->cmsg_len != CMSG_LEN(sizeof(int)))
        return -1;
    int fd;
    memcpy(&fd, CMSG_DATA(c), sizeof fd);
    return fd;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 2;
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv) < 0)
        die("socketpair");

    pid_t pid = fork();
    if (pid < 0) die("fork");
    if (pid == 0) {                     /* worker */
        close(sv[0]);
        if (getuid() == 0 && (setgid(65534) || setuid(65534)))
            die("drop privileges");
        int fd = recv_fd(sv[1]);
        if (fd < 0) die("recv_fd");
        char buf[128];
        ssize_t n = read(fd, buf, sizeof buf);
        if (n < 0) die("read");
        printf("worker uid=%d got fd %d and read %zd bytes\n",
               (int)getuid(), fd, n);
        return 0;
    }
    close(sv[1]);                       /* broker */
    int fd = open(argv[1], O_RDONLY | O_CLOEXEC);
    if (fd < 0) die(argv[1]);
    if (send_fd(sv[0], fd) < 0) die("send_fd");
    close(fd);                          /* worker's reference stays valid */
    close(sv[0]);
    int status;
    waitpid(pid, &status, 0);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
```

Run with `sudo`, the unprivileged worker reads a file it could never open itself. It holds one capability, not root.

### 16.5 io_uring file copier

Needs `liburing` (`-luring`).

```c
/* uring_copy.c: copy a file with io_uring, several reads in flight.
 * build: gcc -O2 -Wall -Wextra uring_copy.c -o uring_copy -luring
 */
#include <errno.h>
#include <fcntl.h>
#include <liburing.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define QD 8
#define BS (128 * 1024)

struct req { off_t off; size_t len, done; int writing; char buf[BS]; };

static void submit(struct io_uring *ring, struct req *r, int in, int out)
{
    /* At most QD requests exist, so an SQE is always available. */
    struct io_uring_sqe *sqe = io_uring_get_sqe(ring);
    if (r->writing)
        io_uring_prep_write(sqe, out, r->buf + r->done,
                            (unsigned)(r->len - r->done),
                            (__u64)(r->off + (off_t)r->done));
    else
        io_uring_prep_read(sqe, in, r->buf + r->done,
                           (unsigned)(r->len - r->done),
                           (__u64)(r->off + (off_t)r->done));
    io_uring_sqe_set_data(sqe, r);
}

int main(int argc, char **argv)
{
    if (argc != 3) return 2;
    int in = open(argv[1], O_RDONLY | O_CLOEXEC);
    int out = open(argv[2], O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    struct stat st;
    if (in < 0 || out < 0 || fstat(in, &st) < 0) { perror("open"); return 1; }

    struct io_uring ring;
    int rc = io_uring_queue_init(QD, &ring, 0);
    if (rc < 0) { fprintf(stderr, "io_uring: %s\n", strerror(-rc)); return 1; }

    struct req *reqs = calloc(QD, sizeof *reqs);
    if (!reqs) return 1;
    off_t next = 0;
    int inflight = 0;
    for (int i = 0; i < QD && next < st.st_size; i++, inflight++) {
        reqs[i].off = next;
        reqs[i].len = st.st_size - next < BS ? (size_t)(st.st_size - next) : BS;
        next += (off_t)reqs[i].len;
        submit(&ring, &reqs[i], in, out);
    }

    while (inflight > 0) {
        struct io_uring_cqe *cqe;
        rc = io_uring_submit_and_wait(&ring, 1);
        if (rc < 0 && rc != -EINTR) return 1;
        if (io_uring_peek_cqe(&ring, &cqe) < 0) continue;
        struct req *r = io_uring_cqe_get_data(cqe);
        int res = cqe->res;             /* bytes, or -errno */
        io_uring_cqe_seen(&ring, cqe);
        if (res <= 0) { fprintf(stderr, "I/O failed: %d\n", res); return 1; }

        r->done += (size_t)res;
        if (r->done < r->len) {         /* short transfer: continue */
            submit(&ring, r, in, out);
        } else if (!r->writing) {       /* read finished: write it */
            r->writing = 1;
            r->done = 0;
            submit(&ring, r, in, out);
        } else if (next < st.st_size) { /* write finished: next block */
            r->off = next;
            r->len = st.st_size - next < BS ? (size_t)(st.st_size - next) : BS;
            r->done = 0;
            r->writing = 0;
            next += (off_t)r->len;
            submit(&ring, r, in, out);
        } else {
            inflight--;
        }
    }
    if (fsync(out) < 0) { perror("fsync"); return 1; }
    io_uring_queue_exit(&ring);
    free(reqs);
    close(in);
    close(out);
    return 0;
}
```

Up to eight blocks are in flight at once. Each request is a small read-then-write state machine, short transfers are resubmitted, and offsets are explicit so completion order does not matter. It assumes the source does not shrink during the copy.

---

## 17. Go: runtime behavior and implementations

Requires Go 1.24 (for `os.Root`).

### What the runtime does for you

- `os.File` and `net.Conn` wrap fds. The standard library opens them close-on-exec.
- Sockets and pipes are non-blocking and registered with the **netpoller** (edge-triggered epoll). A blocked `Read` parks the goroutine, not the OS thread.
- Regular file I/O **does** block an OS thread; bound your concurrency.
- `File.Close` is safe against concurrent use: the runtime counts users before releasing the number. Raw `syscall` use loses that protection.
- Finalizers eventually close forgotten files, at no predictable time. Always `defer Close()`, and **check `Close` on written files**.
- `File.Fd()` exposes the raw number and can switch the file to blocking mode. The number is invalid once the `File` is closed or collected. Prefer `SyscallConn().Control`.
- At startup Go raises the soft `RLIMIT_NOFILE` toward the hard limit.

### 17.1 File server

```go
// Static file server, same protocol as fileserver.c.
// Goroutines look blocking; the runtime netpoller runs epoll underneath.
package main

import (
	"bufio"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"net"
	"os"
	"os/signal"
	"strings"
	"sync"
	"syscall"
	"time"
)

func handle(conn net.Conn, root *os.Root) {
	defer conn.Close()
	conn.SetDeadline(time.Now().Add(30 * time.Second))

	line, err := bufio.NewReader(io.LimitReader(conn, 512)).ReadString('\n')
	if err != nil {
		return
	}
	path, ok := strings.CutPrefix(strings.TrimSuffix(line, "\n"), "GET ")
	if !ok {
		io.WriteString(conn, "ERR\n")
		return
	}
	// os.Root refuses paths and symlinks that escape the directory.
	// O_NONBLOCK stops a FIFO in the tree from hanging the open.
	f, err := root.OpenFile(path, os.O_RDONLY|syscall.O_NONBLOCK, 0)
	if err != nil {
		io.WriteString(conn, "ERR\n")
		return
	}
	defer f.Close()
	st, err := f.Stat()
	if err != nil || !st.Mode().IsRegular() {
		io.WriteString(conn, "ERR\n")
		return
	}
	if _, err := fmt.Fprintf(conn, "OK %d\n", st.Size()); err != nil {
		return
	}
	// *net.TCPConn has ReadFrom, so this can use sendfile(2) on Linux.
	if _, err := io.CopyN(conn, f, st.Size()); err != nil {
		log.Printf("send %q: %v", path, err)
	}
}

func main() {
	dir := flag.String("root", "public", "directory to serve")
	addr := flag.String("addr", "127.0.0.1:9001", "listen address")
	flag.Parse()

	root, err := os.OpenRoot(*dir)
	if err != nil {
		log.Fatal(err)
	}
	defer root.Close()

	ln, err := net.Listen("tcp", *addr)
	if err != nil {
		log.Fatal(err)
	}
	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM)
	go func() { <-sig; ln.Close() }() // unblocks Accept

	var wg sync.WaitGroup
	slots := make(chan struct{}, 1024) // bound fd usage
	for {
		slots <- struct{}{}
		conn, err := ln.Accept()
		if errors.Is(err, net.ErrClosed) {
			break
		}
		if err != nil {
			log.Print(err) // e.g. EMFILE: back off, don't spin
			<-slots
			time.Sleep(50 * time.Millisecond)
			continue
		}
		wg.Add(1)
		go func() {
			defer func() { <-slots; wg.Done() }()
			handle(conn, root)
		}()
	}
	wg.Wait()
}
```

Compare with 16.2: the same behavior, but the state machine is now the goroutine's stack.

### 17.2 Zero-downtime restart

```go
// Zero-downtime restart: on SIGHUP, hand the listening socket to a new
// copy of this program, then drain and exit.
package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"os/exec"
	"os/signal"
	"syscall"
	"time"
)

const envKey = "INHERITED_LISTENER"

func listen(addr string) (net.Listener, error) {
	if os.Getenv(envKey) == "" {
		return net.Listen("tcp", addr)
	}
	f := os.NewFile(3, "listener") // ExtraFiles[0] is always fd 3
	defer f.Close()                // FileListener makes its own dup
	return net.FileListener(f)
}

func spawn(ln net.Listener) error {
	f, err := ln.(*net.TCPListener).File() // a dup of the socket
	if err != nil {
		return err
	}
	defer f.Close()
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	cmd := exec.Command(exe, os.Args[1:]...)
	cmd.Env = append(os.Environ(), envKey+"=1")
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	cmd.ExtraFiles = []*os.File{f}
	return cmd.Start()
}

func main() {
	ln, err := listen("127.0.0.1:8080")
	if err != nil {
		log.Fatal(err)
	}
	srv := &http.Server{
		ReadHeaderTimeout: 5 * time.Second,
		Handler: http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			fmt.Fprintf(w, "served by pid %d\n", os.Getpid())
		}),
	}
	go func() {
		if err := srv.Serve(ln); !errors.Is(err, http.ErrServerClosed) {
			log.Fatal(err)
		}
	}()

	sig := make(chan os.Signal, 1)
	signal.Notify(sig, syscall.SIGHUP, syscall.SIGTERM, os.Interrupt)
	for s := range sig {
		if s == syscall.SIGHUP {
			if err := spawn(ln); err != nil {
				log.Print("restart failed, still serving: ", err)
				continue
			}
		}
		break
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		log.Print(err)
	}
}
```

Run it, `curl 127.0.0.1:8080`, send `kill -HUP <pid>`, and curl again: a new PID answers on the same socket. Both processes share one accept queue, so no connection is refused. Production code should also wait for the child to report readiness, and under systemd needs PID handover (or use socket activation).

### 17.3 Process pipeline

```go
// Count 5xx responses per path from a gzip log by wiring processes together:
//
//	gzip -dc access.log.gz | awk ... | sort | uniq -c > report.txt
package main

import (
	"context"
	"log"
	"os"
	"os/exec"
	"time"
)

func run(ctx context.Context, src, dst string) error {
	out, err := os.Create(dst)
	if err != nil {
		return err
	}
	defer out.Close()

	cmds := []*exec.Cmd{
		exec.CommandContext(ctx, "gzip", "-dc", "--", src),
		exec.CommandContext(ctx, "awk", "$9 >= 500 {print $7}"),
		exec.CommandContext(ctx, "sort"),
		exec.CommandContext(ctx, "uniq", "-c"),
	}
	var parentEnds []*os.File
	// Runs on every path: the parent must not keep pipe ends.
	closeEnds := func() {
		for _, f := range parentEnds {
			f.Close()
		}
		parentEnds = nil
	}
	defer closeEnds()

	for i := 0; i < len(cmds)-1; i++ {
		r, w, err := os.Pipe() // both ends are O_CLOEXEC
		if err != nil {
			return err
		}
		cmds[i].Stdout, cmds[i+1].Stdin = w, r
		parentEnds = append(parentEnds, r, w)
	}
	cmds[len(cmds)-1].Stdout = out

	started := 0
	for _, c := range cmds {
		c.Stderr = os.Stderr
		if err = c.Start(); err != nil {
			break
		}
		started++
	}
	// Close now, before Wait, otherwise the readers never get EOF.
	closeEnds()
	for _, c := range cmds[:started] {
		if werr := c.Wait(); werr != nil && err == nil {
			err = werr
		}
	}
	return err
}

func main() {
	if len(os.Args) != 3 {
		log.Fatal("usage: pipeline access.log.gz report.txt")
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	if err := run(ctx, os.Args[1], os.Args[2]); err != nil {
		log.Fatal(err)
	}
}
```

Using real `os.Pipe` files connects the children directly. No bytes pass through Go.

---

## 18. Rust: ownership and implementations

### I/O safety

Rust puts "who closes this?" into the type system.

| Type | Meaning |
|---|---|
| `RawFd` | a bare integer, no guarantees |
| `OwnedFd` | owns it; closes on drop |
| `BorrowedFd<'a>` | temporary use; cannot outlive the owner |
| `AsFd`, `IntoRawFd`, `FromRawFd` | borrow, give up, adopt (`unsafe`) |

`File`, `TcpStream` and friends contain an `OwnedFd`. This prevents most double-close and use-after-close bugs at compile time.

Things to know:

- `Drop` **ignores close errors** and does not `fsync`. Call `sync_all` when it matters.
- `BufWriter` also swallows errors on drop: call `flush`.
- `try_clone` is `dup`: the offset is shared.
- std opens files and sockets close-on-exec.
- Rust programs ignore `SIGPIPE`, so writing to a closed pipe returns an error, and `println!` panics on it.

Manifest (`Cargo.toml`):

```toml
[package]
name = "fdguide"
version = "0.1.0"
edition = "2021"

[dependencies]
libc = "=0.2.155"
```

Put each program in `src/bin/`.

### 18.1 Atomic write

```rust
//! Durable atomic file replacement. Ownership closes every fd automatically.
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

fn replace(dir: &Path, name: &str, src: &mut impl io::Read) -> io::Result<()> {
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    // create_new = O_CREAT | O_EXCL. std always adds O_CLOEXEC.
    // If this fails the file is not ours, so we must not delete it.
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp)?;

    let result = (|| {
        io::copy(src, &mut f)?;
        f.sync_all()?; // fsync: surface errors before the rename
        fs::rename(&tmp, dir.join(name))?;
        File::open(dir)?.sync_all() // persist the directory entry
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: atomic_write DIR NAME < data");
        std::process::exit(2);
    }
    replace(Path::new(&args[1]), &args[2], &mut io::stdin().lock())
}
```

### 18.2 Epoll log relay with backpressure

```rust
//! Log relay: every line a client sends is broadcast to all other clients.
//! Single-threaded epoll with per-client output queues and backpressure.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

const MAX_QUEUE: usize = 1 << 20; // a slower consumer gets disconnected

fn cvt(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(r)
    }
}

struct Epoll(OwnedFd);

impl Epoll {
    fn new() -> io::Result<Self> {
        let fd = cvt(unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) })?;
        // SAFETY: fd was just returned to us and nothing else owns it.
        Ok(Epoll(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn ctl(&self, op: libc::c_int, fd: BorrowedFd<'_>, events: i32) -> io::Result<()> {
        let mut ev = libc::epoll_event {
            events: events as u32,
            u64: fd.as_raw_fd() as u64,
        };
        cvt(unsafe { libc::epoll_ctl(self.0.as_raw_fd(), op, fd.as_raw_fd(), &mut ev) })?;
        Ok(())
    }

    fn wait<'a>(&self, buf: &'a mut [libc::epoll_event]) -> io::Result<&'a [libc::epoll_event]> {
        loop {
            let r = unsafe {
                libc::epoll_wait(
                    self.0.as_raw_fd(),
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    -1,
                )
            };
            match cvt(r) {
                Ok(n) => return Ok(&buf[..n as usize]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

struct Client {
    stream: TcpStream,
    input: Vec<u8>,
    output: Vec<u8>,
}

impl Client {
    /// Write as much as the socket accepts. Ok(true) means data remains.
    fn flush(&mut self) -> io::Result<bool> {
        while !self.output.is_empty() {
            match self.stream.write(&self.output) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.output.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(!self.output.is_empty())
    }

    /// Read once and return any complete lines.
    fn read_lines(&mut self) -> io::Result<Vec<u8>> {
        let mut buf = [0u8; 4096];
        match self.stream.read(&mut buf) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => self.input.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
        match self.input.iter().rposition(|&b| b == b'\n') {
            Some(i) => Ok(self.input.drain(..=i).collect()),
            None if self.input.len() > 65536 => Err(io::ErrorKind::InvalidData.into()),
            None => Ok(Vec::new()),
        }
    }
}

fn main() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:9002")?;
    listener.set_nonblocking(true)?;
    let ep = Epoll::new()?;
    ep.ctl(libc::EPOLL_CTL_ADD, listener.as_fd(), libc::EPOLLIN)?;

    let mut clients: HashMap<i32, Client> = HashMap::new();
    let mut events = [libc::epoll_event { events: 0, u64: 0 }; 64];

    loop {
        let mut accept = false;
        for ev in ep.wait(&mut events)? {
            let fd = ev.u64 as i32;
            let flags = ev.events as i32;
            if fd == listener.as_raw_fd() {
                accept = true; // after the batch, so fd numbers aren't reused inside it
                continue;
            }
            let mut dead = flags & (libc::EPOLLERR | libc::EPOLLHUP) != 0;
            let mut lines = Vec::new();
            if let Some(c) = clients.get_mut(&fd) {
                if !dead && flags & libc::EPOLLIN != 0 {
                    match c.read_lines() {
                        Ok(l) => lines = l,
                        Err(_) => dead = true,
                    }
                }
                if !dead && flags & libc::EPOLLOUT != 0 {
                    match c.flush() {
                        Ok(true) => {}
                        Ok(false) => {
                            ep.ctl(libc::EPOLL_CTL_MOD, c.stream.as_fd(), libc::EPOLLIN)?
                        }
                        Err(_) => dead = true,
                    }
                }
            }
            if dead {
                clients.remove(&fd); // drop closes the socket
            }
            if lines.is_empty() {
                continue;
            }
            let mut slow = Vec::new();
            for (&other, c) in clients.iter_mut().filter(|(&k, _)| k != fd) {
                c.output.extend_from_slice(&lines);
                match c.flush() {
                    Ok(false) => {}
                    Ok(true) if c.output.len() <= MAX_QUEUE => ep.ctl(
                        libc::EPOLL_CTL_MOD,
                        c.stream.as_fd(),
                        libc::EPOLLIN | libc::EPOLLOUT,
                    )?,
                    _ => slow.push(other),
                }
            }
            for k in slow {
                clients.remove(&k);
            }
        }
        while accept {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true)?;
                    ep.ctl(libc::EPOLL_CTL_ADD, stream.as_fd(), libc::EPOLLIN)?;
                    let key = stream.as_raw_fd();
                    let c = Client {
                        stream,
                        input: Vec::new(),
                        output: Vec::new(),
                    };
                    clients.insert(key, c);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => accept = false,
                Err(e) => {
                    eprintln!("accept: {e}"); // e.g. EMFILE: back off
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    accept = false;
                }
            }
        }
    }
}
```

Try it with two or more `nc 127.0.0.1 9002` sessions. **Backpressure** is the main lesson: a slow reader must not make the server's memory grow without bound, so its queue is capped and it is disconnected. `unsafe` is confined to a few calls behind the `Epoll` type. Production code would use `mio` or `tokio`, which wrap these same ideas.

### 18.3 Process pipeline

```rust
//! Error summary: grep ERROR app.log | sort | uniq -c > report
use std::fs::File;
use std::io;
use std::process::{Command, Stdio};

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: pipeline app.log report.txt");
        std::process::exit(2);
    }
    let report = File::create(&args[2])?;

    let mut grep = Command::new("grep")
        .args(["-h", "ERROR", "--", &args[1]])
        .stdout(Stdio::piped())
        .spawn()?;
    // take() moves the read end into the next child; the parent keeps no copy.
    let mut sort = Command::new("sort")
        .stdin(Stdio::from(grep.stdout.take().expect("piped")))
        .stdout(Stdio::piped())
        .spawn()?;
    let mut uniq = Command::new("uniq")
        .arg("-c")
        .stdin(Stdio::from(sort.stdout.take().expect("piped")))
        .stdout(report) // File -> OwnedFd -> child's fd 1
        .spawn()?;

    let g = grep.wait()?;
    let s = sort.wait()?;
    let u = uniq.wait()?;
    // grep exits 1 for "no match", which is not a failure here.
    if g.code().map_or(true, |c| c > 1) || !s.success() || !u.success() {
        return Err(io::Error::new(io::ErrorKind::Other, "pipeline failed"));
    }
    Ok(())
}
```

Moving `ChildStdout` into the next command transfers ownership, so the parent cannot accidentally keep the pipe open.

---

## 19. Kernel side: writing a driver

This character device shows what your `read` call actually reaches. It was compiled against 6.8 kernel headers but **not loaded or runtime-tested**. Load it only in a disposable VM: a kernel bug can crash the machine.

```c
// SPDX-License-Identifier: GPL-2.0
/* /dev/ringlog: a tiny in-kernel message queue. Shows what stands behind
 * an fd: file_operations, blocking, O_NONBLOCK and poll/epoll support.
 */
#include <linux/fs.h>
#include <linux/kfifo.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/poll.h>
#include <linux/uaccess.h>
#include <linux/wait.h>

static DEFINE_KFIFO(fifo, char, 4096);
static DEFINE_MUTEX(lock);
static DECLARE_WAIT_QUEUE_HEAD(readers);
static DECLARE_WAIT_QUEUE_HEAD(writers);

static ssize_t ringlog_read(struct file *f, char __user *buf,
			    size_t len, loff_t *pos)
{
	unsigned int copied;
	int ret;

	if (!len)
		return 0;
	if (mutex_lock_interruptible(&lock))
		return -ERESTARTSYS;
	while (kfifo_is_empty(&fifo)) {
		mutex_unlock(&lock);
		if (f->f_flags & O_NONBLOCK)
			return -EAGAIN;
		if (wait_event_interruptible(readers, !kfifo_is_empty(&fifo)))
			return -ERESTARTSYS;
		if (mutex_lock_interruptible(&lock))
			return -ERESTARTSYS;
	}
	ret = kfifo_to_user(&fifo, buf, len, &copied);
	mutex_unlock(&lock);
	if (ret)
		return ret;
	wake_up_interruptible(&writers);
	return copied;
}

static ssize_t ringlog_write(struct file *f, const char __user *buf,
			     size_t len, loff_t *pos)
{
	unsigned int copied;
	int ret;

	if (!len)
		return 0;
	if (mutex_lock_interruptible(&lock))
		return -ERESTARTSYS;
	while (kfifo_is_full(&fifo)) {
		mutex_unlock(&lock);
		if (f->f_flags & O_NONBLOCK)
			return -EAGAIN;
		if (wait_event_interruptible(writers, !kfifo_is_full(&fifo)))
			return -ERESTARTSYS;
		if (mutex_lock_interruptible(&lock))
			return -ERESTARTSYS;
	}
	ret = kfifo_from_user(&fifo, buf, len, &copied);
	mutex_unlock(&lock);
	if (ret)
		return ret;
	wake_up_interruptible(&readers);
	return copied;		/* may be a short write */
}

static __poll_t ringlog_poll(struct file *f, poll_table *wait)
{
	__poll_t mask = 0;

	poll_wait(f, &readers, wait);	/* registers; does not sleep */
	poll_wait(f, &writers, wait);
	if (!kfifo_is_empty(&fifo))
		mask |= EPOLLIN | EPOLLRDNORM;
	if (!kfifo_is_full(&fifo))
		mask |= EPOLLOUT | EPOLLWRNORM;
	return mask;
}

static int ringlog_open(struct inode *inode, struct file *f)
{
	return stream_open(inode, f);	/* no file position, like a pipe */
}

static const struct file_operations ringlog_fops = {
	.owner = THIS_MODULE,
	.open = ringlog_open,
	.read = ringlog_read,
	.write = ringlog_write,
	.poll = ringlog_poll,
};

static struct miscdevice ringlog_dev = {
	.minor = MISC_DYNAMIC_MINOR,
	.name = "ringlog",
	.fops = &ringlog_fops,
	.mode = 0600,
};
module_misc_device(ringlog_dev);

MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Minimal pollable character device");
```

`Makefile` (recipe lines need tabs):

```make
obj-m += ringlog.o
KDIR ?= /lib/modules/$(shell uname -r)/build
all:
	$(MAKE) -C $(KDIR) M=$(PWD) modules
clean:
	$(MAKE) -C $(KDIR) M=$(PWD) clean
```

```sh
make && sudo insmod ringlog.ko
sudo sh -c 'cat /dev/ringlog & sleep 1; echo hello > /dev/ringlog; sleep 1; kill $!'
sudo rmmod ringlog
```

How it connects to user space:

| User action | Kernel function |
|---|---|
| `open` | `ringlog_open`, after VFS creates the `struct file` |
| `read` on empty queue | sleeps on `readers`, or returns `-EAGAIN` |
| `write` | copies into the FIFO, wakes readers |
| `epoll_ctl` / `epoll_wait` | `ringlog_poll` registers on wait queues and returns a mask |
| final `close` | `.release` if provided (none needed here) |

Key rules: never dereference a user pointer directly (use `copy_to_user` and helpers); re-check conditions after waking; `-ERESTARTSYS` lets the signal code restart or report `EINTR`. `.owner` stops the module unloading while a file is open. A real driver would keep per-open state in `file->private_data`.

To return a new fd from your own code, the kernel offers `anon_inode_getfd(name, fops, priv, flags)`. That is how many of the objects in section 7 are built.

---

## 20. Observing and debugging

```sh
ls -l /proc/$PID/fd              # number -> target
cat /proc/$PID/fdinfo/3          # offset, flags (octal), mount id
grep "open files" /proc/$PID/limits
lsof -p $PID                     # detailed listing
lsof +L1                         # deleted files still held open
ss -tanp                         # sockets and owners
strace -f -y -e trace=%desc ./app   # fd syscalls with paths
strace -f -c ./app                  # syscall counts
```

Kernel tracing with `bpftrace` (root):

```sh
# Who is opening what?
bpftrace -e 'tracepoint:syscalls:sys_enter_openat
  { printf("%s %s\n", comm, str(args->filename)); }'

# Short or failed reads by process
bpftrace -e 'tracepoint:syscalls:sys_exit_read /args->ret < 0/
  { @err[comm, args->ret] = count(); }'

# Time spent inside vfs_read, as a histogram
bpftrace -e 'kprobe:vfs_read { @s[tid] = nsecs; }
  kretprobe:vfs_read /@s[tid]/ { @ns = hist(nsecs - @s[tid]); delete(@s[tid]); }'
```

| Symptom | Likely cause |
|---|---|
| Disk full, `du` shows little | deleted but open file (`lsof +L1`) |
| Reader never gets EOF | a write end is still open somewhere |
| 100% CPU in an event loop | `EPOLLOUT` left on, unhandled `HUP`, or `EMFILE` on accept |
| Many `CLOSE_WAIT` sockets | peer closed and you never did |
| "Address already in use" | a child inherited the listener, or `TIME_WAIT` without `SO_REUSEADDR` |
| Process dies silently on write | `SIGPIPE` |

---

## 21. Bug catalogue, exercises and cheat sheet

### 21.1 Common bugs

| Bug | Fix |
|---|---|
| Ignoring short reads and writes | loop |
| `if (fd)` to test success | `fd >= 0`; 0 is valid, failure is -1 |
| Retrying `close` | never |
| Double close | one owner; set the variable to -1 |
| Leaking on error paths | single cleanup label, `defer`, `OwnedFd` |
| `defer` inside a long Go loop | move the body into a function |
| Missing `O_CLOEXEC` | set at creation |
| `write` treated as durable | `fsync` file and directory |
| Assuming one `write` equals one `read` | frame messages |
| Reading `errno` after another call | save it immediately |

### 21.2 Performance thinking

1. A syscall has a fixed cost: **batch** (buffers, `writev`, `io_uring`).
2. Copies have a per-byte cost: **avoid** them (`sendfile`, `mmap`) when the data is not inspected.
3. Waiting dominates: **overlap** it (event loops, goroutines, queue depth).
4. Unbounded queues only hide overload: **apply backpressure**.
5. Measure with `strace -c` and `perf` before changing anything.

### 21.3 Exercises

Predict the answer, then run it.

1. `open` a file twice and write "AA" then "B" through the two fds. Contents? *(`BA`: separate offsets.)*
2. Same with `dup`. *(`AAB`: shared offset.)*
3. `printf("x"); fork();` with stdout piped. How many `x`? *(Two: the buffer was copied.)*
4. `unlink` an open file, then write and read it. *(Works; space is freed at last close.)*
5. Remove the parent's `close(p[1])` in `pipeline.c`. *(Downstream never sees EOF.)*
6. Run `fileserver` under `ulimit -n 12` and open many idle connections. *(Spare-fd path and timeouts.)*
7. Extend `ringlog` so each opener gets a private queue, using `private_data`.

### 21.4 Cheat sheet

```
CREATE   open openat openat2 socket accept4 pipe2 eventfd timerfd_create
         signalfd epoll_create1 memfd_create pidfd_open
USE      read write pread pwrite readv writev send recv sendmsg recvmsg
CONTROL  fcntl ioctl lseek ftruncate fstat
SHARE    dup dup3 fork SCM_RIGHTS pidfd_getfd
WAIT     poll epoll_wait io_uring_enter
PERSIST  fsync fdatasync
END      close close_range shutdown (sockets)
```

**The model in five lines**

1. An fd is an index; the object lives in the kernel.
2. Offset and status flags belong to the open file description; close-on-exec belongs to the descriptor.
3. References keep objects alive; names are separate from objects.
4. Any transfer can be partial, and any peer can vanish.
5. Every fd needs exactly one owner responsible for closing it.

### Further reading

`man 2 open`, `man 7 epoll`, `man 7 pipe`, `man 7 unix`, `man 7 signal`; *The Linux Programming Interface* by Michael Kerrisk; kernel sources `fs/file.c`, `fs/open.c`, `fs/read_write.c`, `fs/eventpoll.c`.
